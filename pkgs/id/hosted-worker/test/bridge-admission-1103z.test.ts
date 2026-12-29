import test from "node:test";
import assert from "node:assert/strict";
import { BridgeRevocationRegistry, type B02Snapshot } from "../src/bridge-admission.ts";
import type { BridgeStore } from "../src/bridge-store.ts";

function memoryStore(): BridgeStore {
  const meta = new Map<string, string>();
  return {
    metaGet(key: string): string | null {
      return meta.get(key) ?? null;
    },
    metaSet(key: string, value: string): void {
      meta.set(key, value);
    },
  } as unknown as BridgeStore;
}

const KEY_A = "a".repeat(64);
const KEY_B = "b".repeat(64);

function sampleSnapshot(): B02Snapshot {
  return {
    bindingId: "tenant-alpha",
    sequence: 7,
    issuedAtMs: 1_000,
    expiresAtMs: 10_000,
    records: [
      {
        recordId: "rev-peer-active",
        subject: { kind: "peer", value: "peer-1" },
        effectiveFromMs: 1_500,
        effectiveUntilMs: 8_000,
        reason: "peer_compromise",
        recordedAtMs: 1_000,
      },
      {
        recordId: "rev-key-active",
        subject: { kind: "key", value: KEY_A },
        effectiveFromMs: 2_000,
        effectiveUntilMs: null,
        reason: "key_compromise",
        recordedAtMs: 1_000,
      },
      {
        recordId: "rev-key-future",
        subject: { kind: "key", value: KEY_B },
        effectiveFromMs: 9_000,
        effectiveUntilMs: null,
        reason: "key_compromise",
        recordedAtMs: 1_000,
      },
    ],
  };
}

test("BridgeRevocationRegistry.status reports freshness and active counts", () => {
  const registry = new BridgeRevocationRegistry(memoryStore());
  registry.install(sampleSnapshot(), "tenant-alpha", 1_000);

  const live = registry.status(5_000);
  assert.equal(live.bindingId, "tenant-alpha");
  assert.equal(live.sequence, 7);
  assert.equal(live.remainingValidityMs, 5_000);
  assert.equal(live.expired, false);
  assert.equal(live.totalRecords, 3);
  assert.equal(live.activeRecords, 2);
  assert.equal(live.activeRevokedPeers, 1);
  assert.equal(live.activeRevokedKeys, 1);

  const expired = registry.status(12_000);
  assert.equal(expired.expired, true);
  assert.equal(expired.remainingValidityMs, 0);
  assert.equal(expired.activeRecords, 2);
  assert.equal(expired.activeRevokedPeers, 0);
  assert.equal(expired.activeRevokedKeys, 2);
});

test("BridgeRevocationRegistry.activeRecordsAt respects half-open windows", () => {
  const registry = new BridgeRevocationRegistry(memoryStore());
  registry.install(sampleSnapshot(), "tenant-alpha", 1_000);

  assert.deepEqual(
    registry.activeRecordsAt(1_500).map((r) => r.recordId),
    ["rev-peer-active"],
  );
  assert.deepEqual(
    registry.activeRecordsAt(8_000).map((r) => r.recordId),
    ["rev-key-active"],
  );
  assert.throws(() => registry.status(-1), /nonnegative safe integer/);
});
