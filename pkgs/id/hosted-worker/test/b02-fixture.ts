// Shared setup for tests that push Bridge batches through a UserDO.
//
// Bridge admission fails closed until the tenant has an installed B02
// revocation snapshot (#19800), so a test that only exercises some
// other behaviour installs an empty one first.
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { BridgeStore } from "../src/bridge-store.ts";

/** Install an empty B02 snapshot valid for an hour, unless one is already readable. */
export function installEmptyB02Snapshot(sql: unknown, bindingId: string, nowMs = Date.now()): void {
  const registry = new BridgeRevocationRegistry(new BridgeStore(sql as never));
  try {
    registry.snapshot();
    return;
  } catch {
    // None installed yet.
  }
  registry.synchronize([], {
    bindingId,
    sequence: 1,
    issuedAtMs: nowMs - 1_000,
    expiresAtMs: nowMs + 3_600_000,
  });
}
