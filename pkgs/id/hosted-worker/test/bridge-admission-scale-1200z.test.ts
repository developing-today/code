// Scale B02 revocation snapshot wire parsing and BridgeRevocationRegistry lifecycle tests (Refs #5199).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  B02_SNAPSHOT_MAX_BYTES,
  B02_SNAPSHOT_MAX_SKEW_MS,
  B02_SNAPSHOT_MAX_TTL_MS,
  BridgeRevocationRegistry,
  parseB02SnapshotWire,
  type B02BridgeRevocation,
  type B02Snapshot,
} from "../src/bridge-admission.ts";
import { FailClosed } from "../src/routing.ts";

function makeMemoryJournal() {
  const store = new Map<string, string>();
  let gets = 0;
  let sets = 0;
  return {
    journal: {
      metaGet(key: string): string | null {
        gets += 1;
        return store.get(key) ?? null;
      },
      metaSet(key: string, value: string): void {
        sets += 1;
        store.set(key, value);
      },
    },
    rawStore: store,
    stats: () => ({ gets, sets }),
  };
}

function makeRevocation(
  idx: number,
  kind: "peer" | "key",
  effectiveFromMs: number,
  effectiveUntilMs: number | null,
): B02BridgeRevocation {
  const reasons = ["key_compromise", "peer_compromise", "administrative_disable"] as const;
  return {
    recordId: `rev-${String(idx).padStart(4, "0")}`,
    subject: { kind, value: `${kind}-subject-${String(idx).padStart(4, "0")}` },
    effectiveFromMs,
    effectiveUntilMs,
    reason: reasons[idx % reasons.length]!,
    recordedAtMs: effectiveFromMs,
  };
}

test("parseB02SnapshotWire enforces size cap, UTF-8, version, duplicate IDs, and interval invariants", () => {
  assert.equal(B02_SNAPSHOT_MAX_BYTES, 256 * 1024);
  assert.equal(B02_SNAPSHOT_MAX_TTL_MS, 24 * 3600 * 1000);
  assert.equal(B02_SNAPSHOT_MAX_SKEW_MS, 5 * 60 * 1000);

  const oversize = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1).fill(0x20);
  assert.throws(
    () => parseB02SnapshotWire(oversize),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 413 && err.code === "bridge_revocation_snapshot_too_large",
  );

  assert.throws(
    () => parseB02SnapshotWire(new Uint8Array([0xff, 0xfe, 0xfd])),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );

  const dupWire = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1200z",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "dup-1",
          subject: { kind: "peer", value: "peer-a" },
          effective_from_ms: 10_000,
          effective_until_ms: 20_000,
          reason: "peer_compromise",
          recorded_at_ms: 10_000,
        },
        {
          record_id: "dup-1",
          subject: { kind: "peer", value: "peer-b" },
          effective_from_ms: 10_000,
          effective_until_ms: 20_000,
          reason: "peer_compromise",
          recorded_at_ms: 10_000,
        },
      ],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(dupWire),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_conflict",
  );

  const badInterval = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1200z",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "rev-bad-window",
          subject: { kind: "key", value: "key-1" },
          effective_from_ms: 20_000,
          effective_until_ms: 20_000,
          reason: "key_compromise",
          recorded_at_ms: 10_000,
        },
      ],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(badInterval),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation",
  );
});

test("BridgeRevocationRegistry fails closed when empty or corrupt and validates install constraints", () => {
  const { journal, rawStore } = makeMemoryJournal();
  const registry = new BridgeRevocationRegistry(journal);
  const now = 1_750_000_000_000;

  assert.throws(
    () => registry.snapshot(),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 503 && err.code === "bridge_revocation_state_unavailable",
  );

  rawStore.set("bridge:b02:revocations:v1", "{not-json");
  assert.throws(
    () => registry.records(),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 503 && err.code === "bridge_revocation_state_unavailable",
  );

  rawStore.delete("bridge:b02:revocations:v1");
  const baseSnap: B02Snapshot = {
    bindingId: "binding-1200z",
    sequence: 2,
    issuedAtMs: now,
    expiresAtMs: now + 3_600_000,
    records: [],
  };

  assert.throws(
    () => registry.install(baseSnap, "other-binding", now),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 403 && err.code === "bridge_revocation_snapshot_foreign",
  );

  assert.throws(
    () =>
      registry.install(
        { ...baseSnap, issuedAtMs: now + B02_SNAPSHOT_MAX_SKEW_MS + 1, expiresAtMs: now + 3_600_000 },
        "binding-1200z",
        now,
      ),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );

  assert.throws(
    () => registry.install({ ...baseSnap, expiresAtMs: now }, "binding-1200z", now),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );
  assert.throws(
    () => registry.install({ ...baseSnap, issuedAtMs: now - 1, expiresAtMs: now }, "binding-1200z", now),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_snapshot_stale",
  );

  const first = registry.install(baseSnap, "binding-1200z", now);
  assert.deepEqual(first, { installed: true, sequence: 2 });

  // Exact resend is an idempotent no-op.
  const resend = registry.install(baseSnap, "binding-1200z", now);
  assert.deepEqual(resend, { installed: false, sequence: 2 });

  // Older sequence fails closed with 409 superseded.
  assert.throws(
    () => registry.install({ ...baseSnap, sequence: 1 }, "binding-1200z", now),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_snapshot_superseded",
  );
});

test("BridgeRevocationRegistry scales across 400 peer and key revocations with exact time windows", () => {
  const { journal } = makeMemoryJournal();
  const registry = new BridgeRevocationRegistry(journal);
  const now = 1_750_000_000_000;

  const records: B02BridgeRevocation[] = [];
  for (let i = 0; i < 400; i++) {
    const kind = i % 2 === 0 ? "peer" : "key";
    const until = i % 5 === 0 ? null : now + 60_000;
    records.push(makeRevocation(i, kind, now, until));
  }

  const res = registry.install(
    {
      bindingId: "binding-scale-1200z",
      sequence: 1,
      issuedAtMs: now,
      expiresAtMs: now + B02_SNAPSHOT_MAX_TTL_MS,
      records,
    },
    "binding-scale-1200z",
    now,
  );
  assert.deepEqual(res, { installed: true, sequence: 1 });
  assert.equal(registry.records().length, 400);
  assert.equal(registry.activeRecordsAt(now).length, 400);
  // After bounded windows close at now + 60_000, only the 80 open-ended (i % 5 === 0) remain active.
  assert.equal(registry.activeRecordsAt(now + 60_000).length, 80);

  // Unrevoked peer + key passes cleanly.
  registry.check("peer-clean", ["key-clean"], now, "binding-scale-1200z");

  // Revoked peer fails closed during active window.
  assert.throws(
    () => registry.check("peer-subject-0002", ["key-clean"], now, "binding-scale-1200z"),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );

  // Bounded peer revocation expires at exact effectiveUntilMs boundary.
  registry.check("peer-subject-0002", ["key-clean"], now + 60_000, "binding-scale-1200z");

  // Open-ended key revocation remains active past now + 60_000.
  assert.throws(
    () => registry.check("peer-clean", ["key-subject-0005"], now + 60_000, "binding-scale-1200z"),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );
});
