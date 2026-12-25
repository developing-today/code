// Registry stamps (#29625, design
// doc/2026-12-24T00-20-00Z_design_hosted_front_door_registry_cache,
// revision of 2026-12-24T00:50Z).
//
// The front door routes on one central registry row per request. A
// stamp is a hash of the facts it takes from that row. The front door
// forwards the stamp of the row it routed on, and the destination
// UserDO checks it against the last stamp it verified. On a mismatch,
// or when it has verified none, the object reads the central row
// itself: a request routed on a stale row is refused with
// `409 registry_stale`, and the front door rereads and retries.
//
// That check is what later lets the front door serve from a cached
// row. While it reads fresh on every request, the stamp only costs
// one central read each time an object wakes.

import type { RegistryBinding } from "./tenancy-registry.ts";
import { FailClosed, type ObjectNamespaceLike, parseJurisdiction, userStub } from "./routing.ts";

/** Internal header: the stamp of the registry row the front door
 * routed on. The front door strips any client-supplied copy. */
export const HDR_REGISTRY_STAMP = "x-hosted-registry-stamp";

/** Internal header on the worker's own call that tells a UserDO to
 * drop its verified stamp. The front door strips it from client
 * requests; a forged drop would only cost one central read. */
export const HDR_REGISTRY_DROP = "x-hosted-registry-drop";
export const REGISTRY_DROP_PATH = "/v1/registry/drop";
/** Set by a UserDO on its answer when it verified the request's
 * registry stamp (#30203). The front door caches a tenant Worker's
 * row only after its script has shown it verifies stamps, so a script
 * uploaded before this never serves a cached route unverified. */
export const HDR_REGISTRY_VERIFIED = "x-hosted-registry-verified";
/** The TenantOpsDO route a tenant Worker's UserDO reads its central
 * registry stamp from, having no TENANCY_DB of its own (#30203). */
export const REGISTRY_STAMP_PATH = "/v1/tenant/registry-stamp";

/** Internal header the front door sets when it routed a request on a
 * cached row rather than a fresh read (#30040). The UserDO then holds
 * a write to the shorter verify age. The front door strips any
 * client-supplied copy. */
export const HDR_REGISTRY_CACHED = "x-hosted-registry-cached";

const STAMP = /^[0-9a-f]{32}$/;

/** True when `stamp` matches the canonical 32-character lowercase hex stamp format. */
export function isValidRegistryStamp(stamp: string): boolean {
  return STAMP.test(stamp);
}

/** Effective destination verify max-age for a request based on write/cache routing. */
export function effectiveVerifyMaxAgeMs(isWrite: boolean, isCachedRoute: boolean): number {
  return isWrite && isCachedRoute ? REGISTRY_WRITE_VERIFY_MAX_AGE_MS : REGISTRY_VERIFY_MAX_AGE_MS;
}

/** How long a destination trusts a stamp it verified before it reads
 * the central row again (#29625). This is the longest a changed row
 * can go unnoticed by an object that no writer told to drop it. */
export const REGISTRY_VERIFY_MAX_AGE_MS = 10_000;

/** How long a destination trusts a verified stamp for a write that
 * the front door routed on a cached row (#30040). Such a write read
 * nothing central on its way in, so this is how long a suspension or
 * an export-only switch can take to reach a tenant's writes. */
export const REGISTRY_WRITE_VERIFY_MAX_AGE_MS = 1_000;

/** The largest declared body the front door reads into memory so a
 * write can route on a cached row and be sent again if that row turns
 * out stale (#30040). Larger bodies, and bodies of unknown length,
 * read the registry fresh and stream. */
export const REGISTRY_REPLAY_BODY_MAX = 1024 * 1024;

/** A stable hash of every fact the front door takes from the row, in
 * a fixed order, so a change to any of them changes the stamp. */
export async function registryStamp(binding: RegistryBinding): Promise<string> {
  const facts = [
    binding.bindingId,
    binding.bindingStatus,
    binding.accountState,
    binding.irohId ?? null,
    binding.tenantState ?? null,
    binding.tenantJurisdiction ?? null,
    binding.tenantDatabaseId ?? null,
    binding.tenantBackend ?? null,
    binding.tenantWorkerActivation ?? null,
  ];
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(facts)));
  return Array.from(new Uint8Array(digest).slice(0, 16), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Counters for observing `RegistryStampCheck` hit rate and coalescing. */
export interface RegistryStampCheckStats {
  verifiedHits: number;
  centralReads: number;
  coalescedReads: number;
  staleRejections: number;
  drops: number;
}

/** The stamp a destination last verified against the central row.
 * Memory only: an evicted object starts with none and verifies its
 * first stamped request. */
export class RegistryStampCheck {
  private verified: string | null = null;
  private verifiedAt = 0;
  private dropEpoch = 0;
  private inflight: { epoch: number; promise: Promise<string | null> } | null = null;
  private verifiedHits = 0;
  private centralReads = 0;
  private coalescedReads = 0;
  private staleRejections = 0;
  private drops = 0;

  /** A verified stamp is trusted for at most `maxAgeMs`; after that
   * the next stamped request is read against the central row again.
   * This bounds how long a stale route can be served even when no
   * writer drops the stamp. */
  constructor(
    private readonly maxAgeMs = REGISTRY_VERIFY_MAX_AGE_MS,
    private readonly now: () => number = Date.now,
  ) {}

  /** Forget the verified stamp, so the next stamped request is read
   * against the central row. Writers call this after they commit. */
  drop(): void {
    this.verified = null;
    this.dropEpoch++;
    this.inflight = null;
    this.drops++;
  }

  /** Snapshot of verification hit, read, coalescing, rejection, and drop counters. */
  stats(): RegistryStampCheckStats {
    return {
      verifiedHits: this.verifiedHits,
      centralReads: this.centralReads,
      coalescedReads: this.coalescedReads,
      staleRejections: this.staleRejections,
      drops: this.drops,
    };
  }

  /** Check a request's stamp. A match no older than `maxAgeMs` (never
   * more than the object's own maximum) is served without a read; any
   * other stamp is read against the central row, and refused unless
   * the fresh row has that same stamp. Concurrent misses coalesce onto
   * a single central read while `drop()` fences stale completions. */
  async check(stamp: string, read: () => Promise<RegistryBinding | null>, maxAgeMs = this.maxAgeMs): Promise<void> {
    return this.checkStamp(
      stamp,
      async () => {
        const row = await read();
        return row === null ? null : await registryStamp(row);
      },
      maxAgeMs,
    );
  }

  /** `check`, given the central row's stamp rather than the row: a
   * tenant Worker's UserDO reads it from TenantOpsDO (#30203). */
  async checkStamp(stamp: string, readStamp: () => Promise<string | null>, maxAgeMs = this.maxAgeMs): Promise<void> {
    if (!STAMP.test(stamp)) {
      throw new FailClosed(400, "invalid_registry_stamp", "registry stamp is malformed");
    }
    const age = this.now() - this.verifiedAt;
    if (stamp === this.verified && age >= 0 && age < Math.min(maxAgeMs, this.maxAgeMs)) {
      this.verifiedHits++;
      return;
    }
    const epoch = this.dropEpoch;
    let pending = this.inflight;
    if (!pending || pending.epoch !== epoch) {
      this.centralReads++;
      const readAt = this.now();
      const promise = (async () => {
        const fresh = await readStamp();
        if (this.dropEpoch === epoch) {
          this.verified = fresh;
          this.verifiedAt = readAt;
        }
        return fresh;
      })().finally(() => {
        if (this.inflight?.promise === promise) this.inflight = null;
      });
      pending = { epoch, promise };
      this.inflight = pending;
    } else {
      this.coalescedReads++;
    }
    const fresh = await pending.promise;
    if (fresh !== stamp) {
      this.staleRejections++;
      throw new FailClosed(409, "registry_stale", "the request was routed on a stale registry row; retry");
    }
  }
}

/** The front door's cache of registry rows (#29625), off unless
 * `REGISTRY_CACHE_TTL_MS` is set. Only rows that passed every check
 * and route to a UserDO are kept, and the UserDO verifies each
 * forwarded stamp, so a cached row can be stale for at most the
 * object's verify age before a request is refused and reread. */
export interface RegistryRowCacheStats {
  hits: number;
  misses: number;
  evictions: number;
  expirations: number;
  size: number;
  maxEntries: number;
}

export class RegistryRowCache {
  private rows = new Map<string, { binding: RegistryBinding; stamp: string; at: number }>();
  private hits = 0;
  private misses = 0;
  private evictions = 0;
  private expirations = 0;

  constructor(
    private readonly maxEntries = 10_000,
    private readonly now: () => number = Date.now,
  ) {}

  get(bindingId: string, ttlMs: number): { binding: RegistryBinding; stamp: string } | null {
    if (ttlMs <= 0) {
      this.misses++;
      return null;
    }
    const hit = this.rows.get(bindingId);
    if (!hit) {
      this.misses++;
      return null;
    }
    if (this.now() - hit.at >= ttlMs) {
      this.rows.delete(bindingId);
      this.expirations++;
      this.misses++;
      return null;
    }
    // Promote hit to most-recently-used position so hot bindings survive eviction.
    this.rows.delete(bindingId);
    this.rows.set(bindingId, hit);
    this.hits++;
    return hit;
  }

  set(bindingId: string, binding: RegistryBinding, stamp: string): void {
    if (this.maxEntries <= 0) return;
    this.rows.delete(bindingId);
    if (this.rows.size >= this.maxEntries) {
      const oldest = this.rows.keys().next();
      if (!oldest.done) {
        this.rows.delete(oldest.value);
        this.evictions++;
      }
    }
    this.rows.set(bindingId, { binding, stamp, at: this.now() });
  }

  delete(bindingId: string): void {
    this.rows.delete(bindingId);
  }

  /** Remove all cached rows without resetting cumulative hit/miss counters. */
  clear(): void {
    this.rows.clear();
  }

  /** Sweep entries older than `ttlMs` in a single pass and return how many were expired. */
  pruneExpired(ttlMs: number): number {
    if (ttlMs <= 0) {
      const removed = this.rows.size;
      this.rows.clear();
      this.expirations += removed;
      return removed;
    }
    const cutoff = this.now() - ttlMs;
    let removed = 0;
    for (const [key, entry] of this.rows) {
      if (entry.at <= cutoff) {
        this.rows.delete(key);
        this.expirations++;
        removed++;
      }
    }
    return removed;
  }

  /** Cache hit ratio in `[0, 1]`, or `0` when no lookups have been recorded. */
  hitRate(): number {
    const lookups = this.hits + this.misses;
    return lookups === 0 ? 0 : this.hits / lookups;
  }

  get size(): number {
    return this.rows.size;
  }

  stats(): RegistryRowCacheStats {
    return {
      hits: this.hits,
      misses: this.misses,
      evictions: this.evictions,
      expirations: this.expirations,
      size: this.rows.size,
      maxEntries: this.maxEntries,
    };
  }
}

/** Parse `REGISTRY_CACHE_TTL_MS`: absent, empty or 0 is off; anything
 * else must be a whole number of milliseconds, at most an hour. */
export function registryCacheTtl(raw: string | undefined): number {
  if (raw === undefined || raw.trim() === "") return 0;
  const value = raw.trim();
  if (!/^\d+$/.test(value) || Number(value) > 3_600_000) {
    throw new FailClosed(
      503,
      "invalid_registry_cache_ttl",
      "REGISTRY_CACHE_TTL_MS must be milliseconds, at most 3600000",
    );
  }
  return Number(value);
}

/** Tell a binding's UserDO to drop its verified stamp, after a writer
 * committed a change to its registry row. Best effort: a failure
 * leaves the verify age as the bound, and the write stands. Call it
 * only with the jurisdiction the tenant lives in, so no object is
 * created anywhere else. */
export async function dropRegistryStamp(
  users: ObjectNamespaceLike | undefined,
  bindingId: string,
  jurisdiction: string | null | undefined,
): Promise<void> {
  if (!users || !jurisdiction) return;
  try {
    await userStub(users, bindingId, parseJurisdiction(jurisdiction)).fetch(
      new Request(`https://user.internal${REGISTRY_DROP_PATH}`, {
        method: "POST",
        headers: { [HDR_REGISTRY_DROP]: "1" },
      }),
    );
  } catch (e) {
    console.error("registry stamp drop failed", e instanceof Error ? e.message : String(e));
  }
}
