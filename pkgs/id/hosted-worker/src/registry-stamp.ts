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
import { FailClosed } from "./routing.ts";

/** Internal header: the stamp of the registry row the front door
 * routed on. The front door strips any client-supplied copy. */
export const HDR_REGISTRY_STAMP = "x-hosted-registry-stamp";

const STAMP = /^[0-9a-f]{32}$/;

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
    if (stamp === this.verified) return;
    const row = await read();
    const fresh = row === null ? null : await registryStamp(row);
    if (fresh !== stamp) {
      this.verified = fresh;
      throw new FailClosed(409, "registry_stale", "the request was routed on a stale registry row; retry");
    }
    this.verified = fresh;
  }
}
