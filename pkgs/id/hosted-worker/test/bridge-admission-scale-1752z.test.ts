// Scale and revocation lifecycle regression tests for bridge-admission (#19800).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  B02_SNAPSHOT_MAX_BYTES,
  B02_SNAPSHOT_MAX_SKEW_MS,
  B02_SNAPSHOT_MAX_TTL_MS,
  BridgeRevocationRegistry,
  parseB02SnapshotWire,
  type B02BridgeRevocation,
} from "../src/bridge-admission.ts";
import { FailClosed } from "../src/routing.ts";

function memoryJournal() {
  const meta = new Map<string, string>();
  return {
    metaGet(key: string): string | null {
      return meta.get(key) ?? null;
    },
    metaSet(key: string, value: string): void {
      meta.set(key, value);
    },
  };
}

function makeWire(overrides: Record<string, unknown> = {}): Uint8Array {
  const payload = {
    version: 1,
    binding_id: "binding-alpha",
    sequence: 1,
    issued_at_ms: 1_000_000,
    expires_at_ms: 1_000_000 + 3_600_000,
    records: [
      {
        record_id: "rec-b",
        subject: { kind: "key", value: "author-key-2" },
        effective_from_ms: 1_000_000,
        effective_until_ms: 2_000_000,
        reason: "key_compromise",
        recorded_at_ms: 1_000_000,
      },
      {
        record_id: "rec-a",
        subject: { kind: "peer", value: "peer-1" },
        effective_from_ms: 1_000_000,
        effective_until_ms: null,
        reason: "administrative_disable",
        recorded_at_ms: 1_000_000,
      },
    ],
    ...overrides,
  };
  return new TextEncoder().encode(JSON.stringify(payload));
}

test("parseB02SnapshotWire enforces size cap, canonical sorting, and duplicate conflicts", () => {
  const oversized = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1);
  assert.throws(
    () => parseB02SnapshotWire(oversized),
    (err: unknown) => err instanceof FailClosed && err.status === 413,
  );

  const parsed = parseB02SnapshotWire(makeWire());
  assert.equal(parsed.bindingId, "binding-alpha");
  assert.deepEqual(
    parsed.records.map((r) => r.recordId),
    ["rec-a", "rec-b"],
  );

  const dup = makeWire({
    records: [
      {
        record_id: "dup-1",
        subject: { kind: "peer", value: "peer-1" },
        effective_from_ms: 100,
        effective_until_ms: null,
        reason: "peer_compromise",
        recorded_at_ms: 100,
      },
      {
        record_id: "dup-1",
        subject: { kind: "peer", value: "peer-2" },
        effective_from_ms: 100,
        effective_until_ms: null,
        reason: "peer_compromise",
        recorded_at_ms: 100,
      },
    ],
  });
  assert.throws(
    () => parseB02SnapshotWire(dup),
    (err: unknown) => err instanceof FailClosed && err.status === 409,
  );
});

test("BridgeRevocationRegistry enforces monotonic install, idempotency, and non-dropping updates", () => {
  const registry = new BridgeRevocationRegistry(memoryJournal());
  assert.throws(
    () => registry.check("peer-ok", [], 1_000_000, "binding-alpha"),
    (err: unknown) => err instanceof FailClosed && err.status === 503,
  );

  const snap1 = parseB02SnapshotWire(makeWire());
  assert.deepEqual(registry.install(snap1, "binding-alpha", 1_000_000), { installed: true, sequence: 1 });
  // Exact resend is idempotent.
  assert.deepEqual(registry.install(snap1, "binding-alpha", 1_000_500), { installed: false, sequence: 1 });

  // Foreign tenant binding refused.
  assert.throws(
    () => registry.install(snap1, "binding-other", 1_000_000),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );
  // Excessive future skew refused.
  const futureSnap = parseB02SnapshotWire(
    makeWire({
      sequence: 2,
      issued_at_ms: 1_000_000 + B02_SNAPSHOT_MAX_SKEW_MS + 10_000,
      expires_at_ms: 1_000_000 + B02_SNAPSHOT_MAX_SKEW_MS + 60_000,
    }),
  );
  assert.throws(
    () => registry.install(futureSnap, "binding-alpha", 1_000_000),
    (err: unknown) => err instanceof FailClosed && err.status === 400,
  );
  // Dropping an installed revocation refused.
  const dropped = parseB02SnapshotWire(makeWire({ sequence: 2, records: [] }));
  assert.throws(
    () => registry.install(dropped, "binding-alpha", 1_000_000),
    (err: unknown) => err instanceof FailClosed && err.status === 409,
  );
  // TTL beyond B02_SNAPSHOT_MAX_TTL_MS refused.
  assert.throws(
    () => parseB02SnapshotWire(makeWire({ expires_at_ms: 1_000_000 + B02_SNAPSHOT_MAX_TTL_MS + 1 })),
    (err: unknown) => err instanceof FailClosed && err.status === 400,
  );
});

test("BridgeRevocationRegistry check, status, activeRecordsAt, and incremental record follow half-open windows", () => {
  const registry = new BridgeRevocationRegistry(memoryJournal());
  const snap = parseB02SnapshotWire(makeWire());
  registry.install(snap, "binding-alpha", 1_000_000);

  // Active peer and author key refused at 1_500_000.
  assert.throws(
    () => registry.check("peer-1", [], 1_500_000, "binding-alpha"),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );
  assert.throws(
    () => registry.check("peer-clean", ["author-key-2"], 1_500_000, "binding-alpha"),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );
  // Once rec-b reaches effectiveUntilMs (2_000_000), author-key-2 is no longer active.
  registry.check("peer-clean", ["author-key-2"], 2_000_000, "binding-alpha");

  const st = registry.status(1_500_000);
  assert.equal(st.sequence, 1);
  assert.equal(st.expired, false);
  assert.equal(st.totalRecords, 2);
  assert.equal(st.activeRecords, 2);
  assert.equal(st.activeRevokedPeers, 1);
  assert.equal(st.activeRevokedKeys, 1);
  assert.equal(registry.activeRecordsAt(2_000_000).length, 1);

  const extra: B02BridgeRevocation = {
    recordId: "rec-c",
    subject: { kind: "key", value: "author-key-3" },
    effectiveFromMs: 1_000_000,
    effectiveUntilMs: null,
    reason: "key_compromise",
    recordedAtMs: 1_100_000,
  };
  registry.record(extra);
  assert.equal(registry.snapshot().sequence, 2);
  assert.equal(registry.records().length, 3);

  // Past snapshot expiry fails closed with 503.
  assert.throws(
    () => registry.check("peer-clean", [], 1_000_000 + 3_600_000, "binding-alpha"),
    (err: unknown) => err instanceof FailClosed && err.status === 503,
  );
});
