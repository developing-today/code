// Routing for the hosted data plane (#5199; design
// doc/2026-11-01_jurisdiction_aware_user_store_design.md as reconciled
// with the binding_id contract of #2258 / #3811 /
// pkgs/id/src/hosted_binding.rs).
//
// One routing module owns the raw USERS namespace. Objects are named by
// the stable binding_id minted by the binding ceremony (32 lowercase
// hex chars, random_hex_id in hosted_binding.rs) — never by email,
// never by a provider subject (no "google:<sub>" derivation), and the
// ID and the stub always come from the SAME jurisdiction-restricted
// namespace. There is no unrestricted fallback: any failure to obtain
// the restricted namespace fails closed before any object is touched.

import { tenantWorkerScriptName } from "./tenant-worker-binding.ts";
import type { TenantWorkerLimits } from "./tenant-worker-limits.ts";

export const SUPPORTED_JURISDICTIONS = ["us", "eu", "fedramp"] as const;
export type Jurisdiction = (typeof SUPPORTED_JURISDICTIONS)[number];

const SUPPORTED_JURISDICTION_SET: ReadonlySet<string> = new Set(SUPPORTED_JURISDICTIONS);

/** Required production R2 binding for each jurisdiction (#3401). */
export const BLOBS_BINDING_FOR_JURISDICTION = {
  us: "BLOBS_US",
  eu: "BLOBS_EU",
  fedramp: "BLOBS_FEDRAMP",
} as const satisfies Record<Jurisdiction, string>;

const BINDING_ID_RE = /^[0-9a-f]{32}$/;
const BLOB_HOLDER_SHARD_RE = /^[0-9a-f]{2}$/;

export class FailClosed extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "FailClosed";
    this.status = status;
    this.code = code;
  }
}

export function parseBindingId(raw: string | null): string {
  if (typeof raw !== "string" || raw === "") {
    throw new FailClosed(401, "missing_binding", "no resolved binding for this request");
  }
  if (!BINDING_ID_RE.test(raw)) {
    throw new FailClosed(401, "invalid_binding", "binding_id is not a minted binding id");
  }
  return raw;
}

export function parseJurisdiction(raw: string | null): Jurisdiction {
  if (typeof raw !== "string" || raw === "") {
    throw new FailClosed(403, "missing_jurisdiction", "account jurisdiction is missing; failing closed");
  }
  if (!SUPPORTED_JURISDICTION_SET.has(raw)) {
    throw new FailClosed(403, "unsupported_jurisdiction", "account jurisdiction is not supported; failing closed");
  }
  return raw as Jurisdiction;
}

/** Minimal structural shape of an R2 bucket binding (the package
 * carries no workers-types dependency; workerd satisfies this). */
export interface R2BucketLike {
  head(key: string): Promise<{ size: number } | null>;
  get(key: string): Promise<{ body: ReadableStream; size: number } | null>;
  put(key: string, value: ArrayBuffer | Uint8Array): Promise<unknown>;
  delete(key: string): Promise<void>;
}

/** One immutable R2 bucket per supported jurisdiction (#3401;
 * design doc/2026-11-01_jurisdiction_aware_user_store_design.md §5–6).
 * The binding is chosen strictly from the authoritative jurisdiction
 * HERE, in the routing module, never inline at a call site. Unknown or
 * missing binding is a fail-closed error; there is no fallback and no
 * cross-jurisdiction sharing: dedup and GC stay within each bucket. */
export interface BlobsEnv {
  BLOBS_US?: R2BucketLike;
  BLOBS_EU?: R2BucketLike;
  BLOBS_FEDRAMP?: R2BucketLike;
}

export function blobsBindingFor(env: BlobsEnv, jurisdiction: Jurisdiction): R2BucketLike {
  if (!Object.prototype.hasOwnProperty.call(BLOBS_BINDING_FOR_JURISDICTION, jurisdiction)) {
    throw new FailClosed(403, "unsupported_jurisdiction", "account jurisdiction is not supported; failing closed");
  }
  const binding = BLOBS_BINDING_FOR_JURISDICTION[jurisdiction];
  const bucket = env?.[binding];
  if (!bucket) {
    throw new FailClosed(
      503,
      "blobs_unavailable",
      `no blob bucket binding ${binding} is configured for jurisdiction ${jurisdiction}; failing closed`,
    );
  }
  return bucket;
}

export interface ObjectNamespaceLike {
  jurisdiction(j: string): ObjectNamespaceLike;
  idFromName(name: string): unknown;
  get(id: unknown): { fetch(req: Request): Promise<Response> };
}

/** A Workers for Platforms dispatch namespace. Each script carries
 * only its tenant's D1 binding. */
export interface TenantWorkerNamespaceLike {
  get(
    scriptName: string,
    args?: Record<string, unknown>,
    options?: { limits?: TenantWorkerLimits },
  ): { fetch(req: Request): Promise<Response> };
}

/** Select the tenant User Worker only from the D1 id read from the
 * central tenancy registry. There is no shared-UserDO fallback when
 * a D1 Worker is missing. */
export function tenantWorkerStub(
  ns: TenantWorkerNamespaceLike | undefined,
  databaseId: string,
  limits: TenantWorkerLimits | null = null,
): { fetch(req: Request): Promise<Response> } {
  let scriptName: string;
  try {
    scriptName = tenantWorkerScriptName(databaseId);
  } catch {
    throw new FailClosed(503, "invalid_tenant_database_id", "tenant D1 database id is invalid; failing closed");
  }
  if (!ns || typeof ns.get !== "function") {
    throw new FailClosed(
      503,
      "tenant_worker_unavailable",
      "tenant D1 Worker namespace is not configured; failing closed",
    );
  }
  try {
    // #30975: the deploy's per-request limits, when set, ride every
    // dispatch as Workers for Platforms custom limits.
    const stub = limits === null ? ns.get(scriptName) : ns.get(scriptName, {}, { limits: { ...limits } });
    if (!stub || typeof stub.fetch !== "function") throw new Error("missing fetch stub");
    return stub;
  } catch {
    throw new FailClosed(503, "tenant_worker_unavailable", "tenant D1 Worker binding is unavailable; failing closed");
  }
}

// Obtain the stub for (bindingId, jurisdiction) from the restricted
// namespace only. jurisdiction() throwing (e.g. local workerd, which
// does not implement jurisdiction restrictions) is a fail-closed
// error, never a reason to use the unrestricted namespace.
function restrictedStub(
  ns: ObjectNamespaceLike,
  objectName: string,
  jurisdiction: Jurisdiction,
  unavailableMessage: string,
): { fetch(req: Request): Promise<Response> } {
  const checkedJurisdiction = parseJurisdiction(jurisdiction);
  let restricted: ObjectNamespaceLike;
  try {
    restricted = ns.jurisdiction(checkedJurisdiction);
  } catch {
    throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
  }
  if (!restricted || typeof restricted.idFromName !== "function" || typeof restricted.get !== "function") {
    throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
  }
  try {
    const id = restricted.idFromName(objectName);
    const stub = restricted.get(id);
    if (!stub || typeof stub.fetch !== "function") {
      throw new Error("missing fetch stub");
    }
    return stub;
  } catch {
    throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
  }
}

export function userStub(
  ns: ObjectNamespaceLike,
  bindingId: string,
  jurisdiction: Jurisdiction,
): { fetch(req: Request): Promise<Response> } {
  const checkedBinding = parseBindingId(bindingId);
  return restrictedStub(
    ns,
    checkedBinding,
    jurisdiction,
    "jurisdiction-restricted namespace unavailable; failing closed",
  );
}

// Obtain the public plane stub for one jurisdiction from the
// restricted namespace only (#12807). The public plane is a single
// object per jurisdiction — the public partition is shared, not
// per-tenant — so the object is named by the jurisdiction itself.
// Same boundary as userStub(): only this routing module may derive
// IDs or stubs from a raw namespace binding.
export function publicPlaneStub(
  ns: ObjectNamespaceLike,
  jurisdiction: Jurisdiction,
): { fetch(req: Request): Promise<Response> } {
  return restrictedStub(
    ns,
    jurisdiction,
    jurisdiction,
    "jurisdiction-restricted public plane namespace unavailable; failing closed",
  );
}

// Obtain the plaintext blob holder ledger stub for one shard of one
// jurisdiction (#29536), from the restricted namespace only. The name
// is `<jurisdiction>:<shard>`; BlobHolderDO parses it back.
export function blobHolderStub(
  ns: ObjectNamespaceLike,
  jurisdiction: Jurisdiction,
  shard: string,
): { fetch(req: Request): Promise<Response> } {
  const checkedJurisdiction = parseJurisdiction(jurisdiction);
  if (!BLOB_HOLDER_SHARD_RE.test(shard)) {
    throw new FailClosed(400, "holder_invalid_shard", "shard must be two lowercase hex characters");
  }
  return restrictedStub(
    ns,
    `${checkedJurisdiction}:${shard}`,
    checkedJurisdiction,
    "jurisdiction-restricted blob holder namespace unavailable; failing closed",
  );
}

// Obtain the per-tenant operations stub for (bindingId, jurisdiction)
// from the restricted namespace only (#15481). Same boundary as
// userStub(): the TENANT_OPS namespace is jurisdiction-restricted,
// and only this routing module may derive IDs or stubs from a raw
// namespace binding — the front door calls this helper.
export function tenantOpsStub(
  ns: ObjectNamespaceLike,
  bindingId: string,
  jurisdiction: Jurisdiction,
): { fetch(req: Request): Promise<Response> } {
  const checkedBinding = parseBindingId(bindingId);
  return restrictedStub(
    ns,
    checkedBinding,
    jurisdiction,
    "jurisdiction-restricted tenancy namespace unavailable; failing closed",
  );
}

/** Fast non-throwing predicate for a minted 32-char lowercase hex binding_id. */
export function isValidBindingId(raw: string | null | undefined): boolean {
  return typeof raw === "string" && BINDING_ID_RE.test(raw);
}

/** Fast non-throwing type guard for a supported hosted jurisdiction. */
export function isSupportedJurisdiction(raw: string | null | undefined): raw is Jurisdiction {
  return typeof raw === "string" && SUPPORTED_JURISDICTION_SET.has(raw);
}

/** Fast non-throwing predicate for a 2-char lowercase hex blob-holder shard. */
export function isValidBlobHolderShard(raw: string | null | undefined): boolean {
  return typeof raw === "string" && BLOB_HOLDER_SHARD_RE.test(raw);
}

/** Type guard for FailClosed routing errors on hot error-handling paths. */
export function isFailClosed(err: unknown): err is FailClosed {
  return err instanceof FailClosed;
}

export interface RoutingCacheStats {
  namespaceCacheHits: number;
  namespaceCacheMisses: number;
  failClosedCount: number;
}

/** Opt-in per-isolate cache of jurisdiction-restricted namespace handles.
 * Keeps the exact fail-closed boundary of `restrictedStub` (never caches
 * throwing or invalid handles) while avoiding repeated `ns.jurisdiction()`
 * lookups on hot front-door paths. */
export class RestrictedNamespaceCache {
  private readonly cache = new WeakMap<ObjectNamespaceLike, Map<Jurisdiction, ObjectNamespaceLike>>();
  private hits = 0;
  private misses = 0;
  private failClosed = 0;

  getStats(): RoutingCacheStats {
    return {
      namespaceCacheHits: this.hits,
      namespaceCacheMisses: this.misses,
      failClosedCount: this.failClosed,
    };
  }

  /** Reset telemetry counters for a new reporting window without evicting warm handles. */
  resetStats(): void {
    this.hits = 0;
    this.misses = 0;
    this.failClosed = 0;
  }

  /** Fraction of namespace lookups served from cache (`0` when no lookups have occurred). */
  hitRate(): number {
    const total = this.hits + this.misses;
    return total === 0 ? 0 : this.hits / total;
  }

  /** Evict cached jurisdiction handles for a single namespace binding. */
  invalidateNamespace(ns: ObjectNamespaceLike): boolean {
    return this.cache.delete(ns);
  }

  /** Non-mutating check for whether a jurisdiction handle is warm in cache. */
  hasCachedJurisdiction(ns: ObjectNamespaceLike, jurisdiction: Jurisdiction): boolean {
    return this.cache.get(ns)?.has(jurisdiction) ?? false;
  }

  /** Return currently cached jurisdictions for `ns` in canonical SUPPORTED_JURISDICTIONS order. */
  cachedJurisdictions(ns: ObjectNamespaceLike): Jurisdiction[] {
    const byJurisdiction = this.cache.get(ns);
    if (!byJurisdiction) return [];
    return SUPPORTED_JURISDICTIONS.filter((j) => byJurisdiction.has(j));
  }

  /** Evict a single cached jurisdiction handle while keeping other regions warm. */
  evictJurisdiction(ns: ObjectNamespaceLike, jurisdiction: Jurisdiction): boolean {
    const byJurisdiction = this.cache.get(ns);
    if (!byJurisdiction) return false;
    const deleted = byJurisdiction.delete(jurisdiction);
    if (byJurisdiction.size === 0) this.cache.delete(ns);
    return deleted;
  }

  /** Pre-warm jurisdiction-restricted namespace handles on isolate startup. */
  warmJurisdictions(
    ns: ObjectNamespaceLike,
    jurisdictions: readonly Jurisdiction[] = SUPPORTED_JURISDICTIONS,
  ): Jurisdiction[] {
    const warmed: Jurisdiction[] = [];
    for (const j of jurisdictions) {
      this.resolveRestricted(ns, j, "jurisdiction-restricted namespace unavailable; failing closed");
      warmed.push(j);
    }
    return warmed;
  }

  private validateBinding(bindingId: string): string {
    try {
      return parseBindingId(bindingId);
    } catch (err) {
      this.failClosed += 1;
      throw err;
    }
  }

  private validateJurisdiction(jurisdiction: Jurisdiction): Jurisdiction {
    try {
      return parseJurisdiction(jurisdiction);
    } catch (err) {
      this.failClosed += 1;
      throw err;
    }
  }

  private resolveRestricted(
    ns: ObjectNamespaceLike,
    jurisdiction: Jurisdiction,
    unavailableMessage: string,
  ): ObjectNamespaceLike {
    const checkedJurisdiction = this.validateJurisdiction(jurisdiction);
    let byJurisdiction = this.cache.get(ns);
    const cached = byJurisdiction?.get(checkedJurisdiction);
    if (cached) {
      this.hits += 1;
      return cached;
    }
    this.misses += 1;
    let restricted: ObjectNamespaceLike;
    try {
      restricted = ns.jurisdiction(checkedJurisdiction);
    } catch {
      this.failClosed += 1;
      throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
    }
    if (!restricted || typeof restricted.idFromName !== "function" || typeof restricted.get !== "function") {
      this.failClosed += 1;
      throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
    }
    if (!byJurisdiction) {
      byJurisdiction = new Map();
      this.cache.set(ns, byJurisdiction);
    }
    byJurisdiction.set(checkedJurisdiction, restricted);
    return restricted;
  }

  private stub(
    ns: ObjectNamespaceLike,
    objectName: string,
    jurisdiction: Jurisdiction,
    unavailableMessage: string,
  ): { fetch(req: Request): Promise<Response> } {
    const restricted = this.resolveRestricted(ns, jurisdiction, unavailableMessage);
    try {
      const id = restricted.idFromName(objectName);
      const stub = restricted.get(id);
      if (!stub || typeof stub.fetch !== "function") {
        throw new Error("missing fetch stub");
      }
      return stub;
    } catch {
      this.failClosed += 1;
      throw new FailClosed(503, "jurisdiction_unavailable", unavailableMessage);
    }
  }

  userStub(
    ns: ObjectNamespaceLike,
    bindingId: string,
    jurisdiction: Jurisdiction,
  ): { fetch(req: Request): Promise<Response> } {
    const checkedBinding = this.validateBinding(bindingId);
    return this.stub(ns, checkedBinding, jurisdiction, "jurisdiction-restricted namespace unavailable; failing closed");
  }

  publicPlaneStub(ns: ObjectNamespaceLike, jurisdiction: Jurisdiction): { fetch(req: Request): Promise<Response> } {
    const checkedJurisdiction = this.validateJurisdiction(jurisdiction);
    return this.stub(
      ns,
      checkedJurisdiction,
      checkedJurisdiction,
      "jurisdiction-restricted public plane namespace unavailable; failing closed",
    );
  }

  blobHolderStub(
    ns: ObjectNamespaceLike,
    jurisdiction: Jurisdiction,
    shard: string,
  ): { fetch(req: Request): Promise<Response> } {
    const checkedJurisdiction = this.validateJurisdiction(jurisdiction);
    if (!BLOB_HOLDER_SHARD_RE.test(shard)) {
      this.failClosed += 1;
      throw new FailClosed(400, "holder_invalid_shard", "shard must be two lowercase hex characters");
    }
    return this.stub(
      ns,
      `${checkedJurisdiction}:${shard}`,
      checkedJurisdiction,
      "jurisdiction-restricted blob holder namespace unavailable; failing closed",
    );
  }

  tenantOpsStub(
    ns: ObjectNamespaceLike,
    bindingId: string,
    jurisdiction: Jurisdiction,
  ): { fetch(req: Request): Promise<Response> } {
    const checkedBinding = this.validateBinding(bindingId);
    return this.stub(
      ns,
      checkedBinding,
      jurisdiction,
      "jurisdiction-restricted tenancy namespace unavailable; failing closed",
    );
  }
}

/** Non-throwing readiness diagnostic listing jurisdictions with configured R2 blob bindings. */
export function configuredBlobsJurisdictions(env: BlobsEnv | null | undefined): Jurisdiction[] {
  return SUPPORTED_JURISDICTIONS.filter((j) => Boolean(env?.[BLOBS_BINDING_FOR_JURISDICTION[j]]));
}

/** Non-throwing readiness diagnostic listing jurisdictions missing R2 blob bindings. */
export function missingBlobsJurisdictions(env: BlobsEnv | null | undefined): Jurisdiction[] {
  return SUPPORTED_JURISDICTIONS.filter((j) => !env?.[BLOBS_BINDING_FOR_JURISDICTION[j]]);
}
