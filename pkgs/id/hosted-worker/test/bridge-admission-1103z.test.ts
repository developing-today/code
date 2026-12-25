import test from "node:test";
import assert from "node:assert/strict";
import { BridgeRevocationRegistry, type B02BridgeRevocationSnapshot, type BridgeStore } from "../src/bridge-admission.ts";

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

function sampleSnapshot(): B02BridgeRevocationSnapshot {
  return {
    version: 1,
    bindingId: "tenant-alpha",
    sequence: 7,
    issuedAtMs: 1_000,
    expiresAtMs: 10_000,
    records: [
      {
        id: "rev-peer-active",
        kind: "peer_disabled",
        subjectId: "peer-1",
        keyHex: null,
        effectiveFromMs: 1_500,
        effectiveUntilMs: 8_000,
        reason: "compromised",
      },
      {
        id: "rev-key-active",
        kind: "author_key_revoked",
        subjectId: null,
        keyHex: KEY_A,
        effectiveFromMs: 2_000,
        effectiveUntilMs: null,
        reason: "rotated",
      },
      {
        id: "rev-key-future",
        kind: "author_key_revoked",
        subjectId: null,
        keyHex: KEY_B,
        effectiveFromMs: 9_000,
        effectiveUntilMs: null,
        reason: "scheduled",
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
    registry.activeRecordsAt(1_500).map((r) => r.id),
    ["rev-peer-active"],
  );
  assert.deepEqual(
    registry.activeRecordsAt(8_000).map((r) => r.id),
    ["rev-key-active"],
  );
  assert.throws(() => registry.status(-1), /nonnegative safe integer/);
});
