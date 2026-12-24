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

const STAMP = /^[0-9a-f]{32}$/;

/** How long a destination trusts a stamp it verified before it reads
 * the central row again (#29625). This is the longest a changed row
 * can go unnoticed by an object that no writer told to drop it. */
export const REGISTRY_VERIFY_MAX_AGE_MS = 10_000;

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

/** The stamp a destination last verified against the central row.
 * Memory only: an evicted object starts with none and verifies its
 * first stamped request. */
export class RegistryStampCheck {
  private verified: string | null = null;
  private verifiedAt = 0;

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
  }

  /** Check a request's stamp. A match is served without a read; any
   * other stamp is read against the central row, and refused unless
   * the fresh row has that same stamp. A missing row also refuses. */
  async check(stamp: string, read: () => Promise<RegistryBinding | null>): Promise<void> {
    if (!STAMP.test(stamp)) {
      throw new FailClosed(400, "invalid_registry_stamp", "registry stamp is malformed");
    }
    if (stamp === this.verified && this.now() - this.verifiedAt < this.maxAgeMs) return;
    const readAt = this.now();
    const row = await read();
    const fresh = row === null ? null : await registryStamp(row);
    this.verified = fresh;
    this.verifiedAt = readAt;
    if (fresh !== stamp) {
      throw new FailClosed(409, "registry_stale", "the request was routed on a stale registry row; retry");
    }
  }
}

/** The front door's cache of registry rows (#29625), off unless
 * `REGISTRY_CACHE_TTL_MS` is set. Only rows that passed every check
 * and route to a UserDO are kept, and the UserDO verifies each
 * forwarded stamp, so a cached row can be stale for at most the
 * object's verify age before a request is refused and reread. */
export class RegistryRowCache {
  private rows = new Map<string, { binding: RegistryBinding; stamp: string; at: number }>();

  constructor(
    private readonly maxEntries = 10_000,
    private readonly now: () => number = Date.now,
  ) {}

  get(bindingId: string, ttlMs: number): { binding: RegistryBinding; stamp: string } | null {
    const hit = this.rows.get(bindingId);
    if (!hit) return null;
    if (this.now() - hit.at >= ttlMs) {
      this.rows.delete(bindingId);
      return null;
    }
    return hit;
  }

  set(bindingId: string, binding: RegistryBinding, stamp: string): void {
    this.rows.delete(bindingId);
    if (this.rows.size >= this.maxEntries) {
      const oldest = this.rows.keys().next();
      if (!oldest.done) this.rows.delete(oldest.value);
    }
    this.rows.set(bindingId, { binding, stamp, at: this.now() });
  }

  delete(bindingId: string): void {
    this.rows.delete(bindingId);
  }

  get size(): number {
    return this.rows.size;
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
