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

export const SUPPORTED_JURISDICTIONS = ["us", "eu", "fedramp"] as const;
export type Jurisdiction = (typeof SUPPORTED_JURISDICTIONS)[number];

/** Required production R2 binding for each jurisdiction (#3401). */
export const BLOBS_BINDING_FOR_JURISDICTION = {
  us: "BLOBS_US",
  eu: "BLOBS_EU",
  fedramp: "BLOBS_FEDRAMP",
} as const satisfies Record<Jurisdiction, string>;

const BINDING_ID_RE = /^[0-9a-f]{32}$/;

export class FailClosed extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export function parseBindingId(raw: string | null): string {
  if (raw === null || raw === "") {
    throw new FailClosed(401, "missing_binding", "no resolved binding for this request");
  }
  if (!BINDING_ID_RE.test(raw)) {
    throw new FailClosed(401, "invalid_binding", "binding_id is not a minted binding id");
  }
  return raw;
}

export function parseJurisdiction(raw: string | null): Jurisdiction {
  if (raw === null || raw === "") {
    throw new FailClosed(403, "missing_jurisdiction", "account jurisdiction is missing; failing closed");
  }
  if (!(SUPPORTED_JURISDICTIONS as readonly string[]).includes(raw)) {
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
  const binding = BLOBS_BINDING_FOR_JURISDICTION[jurisdiction];
  const bucket = env[binding];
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
  get(scriptName: string): { fetch(req: Request): Promise<Response> };
}

/** Select the tenant User Worker only from the D1 id read from the
 * central tenancy registry. There is no shared-UserDO fallback when
 * a D1 Worker is missing. */
export function tenantWorkerStub(
  ns: TenantWorkerNamespaceLike | undefined,
  databaseId: string,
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
    const stub = ns.get(scriptName);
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
export function userStub(
  ns: ObjectNamespaceLike,
  bindingId: string,
  jurisdiction: Jurisdiction,
): { fetch(req: Request): Promise<Response> } {
  let restricted: ObjectNamespaceLike;
  try {
    restricted = ns.jurisdiction(jurisdiction);
  } catch {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted namespace unavailable; failing closed",
    );
  }
  if (!restricted || typeof restricted.idFromName !== "function" || typeof restricted.get !== "function") {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted namespace unavailable; failing closed",
    );
  }
  const id = restricted.idFromName(bindingId);
  return restricted.get(id);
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
  let restricted: ObjectNamespaceLike;
  try {
    restricted = ns.jurisdiction(jurisdiction);
  } catch {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted public plane namespace unavailable; failing closed",
    );
  }
  if (!restricted || typeof restricted.idFromName !== "function" || typeof restricted.get !== "function") {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted public plane namespace unavailable; failing closed",
    );
  }
  const id = restricted.idFromName(jurisdiction);
  return restricted.get(id);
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
  let restricted: ObjectNamespaceLike;
  try {
    restricted = ns.jurisdiction(jurisdiction);
  } catch {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted tenancy namespace unavailable; failing closed",
    );
  }
  if (!restricted || typeof restricted.idFromName !== "function" || typeof restricted.get !== "function") {
    throw new FailClosed(
      503,
      "jurisdiction_unavailable",
      "jurisdiction-restricted tenancy namespace unavailable; failing closed",
    );
  }
  const id = restricted.idFromName(bindingId);
  return restricted.get(id);
}
