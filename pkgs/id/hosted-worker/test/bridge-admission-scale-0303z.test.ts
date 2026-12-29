import assert from "node:assert/strict";
import test from "node:test";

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

function makeJournal() {
  const store = new Map<string, string>();
  return {
    metaGet(key: string): string | null {
      return store.get(key) ?? null;
    },
    metaSet(key: string, value: string): void {
      store.set(key, value);
    },
    raw: store,
  };
}

function makeRecord(overrides: Partial<B02BridgeRevocation> = {}): B02BridgeRevocation {
  return {
    recordId: "rev-001",
    subject: { kind: "peer", value: "peer-alpha" },
    effectiveFromMs: 1_000,
    effectiveUntilMs: 5_000,
    reason: "peer_compromise",
    recordedAtMs: 900,
    ...overrides,
  };
}

test("parseB02SnapshotWire canonicalizes sorted records and rejects oversized or duplicate payloads", () => {
  const wire = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1",
      sequence: 2,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "rev-b",
          subject: { kind: "key", value: "key-2" },
          effective_from_ms: 10_000,
          effective_until_ms: null,
          reason: "key_compromise",
          recorded_at_ms: 9_500,
        },
        {
          record_id: "rev-a",
          subject: { kind: "peer", value: "peer-1" },
          effective_from_ms: 10_000,
          effective_until_ms: 15_000,
          reason: "administrative_disable",
          recorded_at_ms: 9_000,
        },
      ],
    }),
  );

  const parsed = parseB02SnapshotWire(wire);
  assert.equal(parsed.bindingId, "tenant-1");
  assert.equal(parsed.sequence, 2);
  assert.deepEqual(
    parsed.records.map((r) => r.recordId),
    ["rev-a", "rev-b"],
  );

  const oversized = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1);
  assert.throws(
    () => parseB02SnapshotWire(oversized),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 413 && err.code === "bridge_revocation_snapshot_too_large",
  );

  const dupWire = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "dup-1",
          subject: { kind: "peer", value: "p1" },
          effective_from_ms: 1_000,
          effective_until_ms: null,
          reason: "peer_compromise",
          recorded_at_ms: 900,
        },
        {
          record_id: "dup-1",
          subject: { kind: "peer", value: "p2" },
          effective_from_ms: 1_000,
          effective_until_ms: null,
          reason: "peer_compromise",
          recorded_at_ms: 900,
        },
      ],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(dupWire),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_conflict",
  );

  const ttlExceeded = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1",
      sequence: 1,
      issued_at_ms: 1_000,
      expires_at_ms: 1_000 + B02_SNAPSHOT_MAX_TTL_MS + 1,
      records: [],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(ttlExceeded),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );
});

test("BridgeRevocationRegistry enforces monotonicity, anti-drop, and foreign/clock guards", () => {
  const journal = makeJournal();
  const registry = new BridgeRevocationRegistry(journal);
  const now = 10_000;

  assert.throws(
    () => registry.check("peer-1", [], now, "tenant-a"),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 503 && err.code === "bridge_revocation_state_unavailable",
  );

  const snap1: B02Snapshot = {
    bindingId: "tenant-a",
    sequence: 1,
    issuedAtMs: now,
    expiresAtMs: now + 60_000,
    records: [makeRecord({ recordId: "rev-1", subject: { kind: "peer", value: "peer-bad" } })],
  };

  assert.deepEqual(registry.install(snap1, "tenant-a", now), { installed: true, sequence: 1 });
  // Exact resend is idempotent.
  assert.deepEqual(registry.install(snap1, "tenant-a", now + 100), { installed: false, sequence: 1 });

  // Foreign tenant binding refused.
  assert.throws(
    () => registry.install(snap1, "tenant-b", now),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 403 && err.code === "bridge_revocation_snapshot_foreign",
  );

  // Future skew past B02_SNAPSHOT_MAX_SKEW_MS refused.
  assert.throws(
    () =>
      registry.install(
        {
          ...snap1,
          sequence: 2,
          issuedAtMs: now + B02_SNAPSHOT_MAX_SKEW_MS + 1,
          expiresAtMs: now + B02_SNAPSHOT_MAX_SKEW_MS + 10_000,
        },
        "tenant-a",
        now,
      ),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );

  // Dropping an existing revocation in a newer sequence refused.
  assert.throws(
    () => registry.install({ ...snap1, sequence: 2, records: [] }, "tenant-a", now + 500),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_dropped",
  );

  // Same sequence with different payload refused.
  assert.throws(
    () => registry.install({ ...snap1, sequence: 1, expiresAtMs: now + 70_000 }, "tenant-a", now),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_conflict",
  );
});

test("BridgeRevocationRegistry check, record, status, and activeRecordsAt honor half-open intervals at scale", () => {
  const journal = makeJournal();
  const registry = new BridgeRevocationRegistry(journal);
  const now = 50_000;

  const bulkRecords: B02BridgeRevocation[] = [];
  for (let i = 0; i < 60; i++) {
    bulkRecords.push(
      makeRecord({
        recordId: `rev-peer-${String(i).padStart(3, "0")}`,
        subject: { kind: "peer", value: `peer-${i}` },
        effectiveFromMs: 40_000,
        effectiveUntilMs: i < 40 ? 60_000 : 45_000,
      }),
    );
  }
  registry.synchronize(bulkRecords, {
    bindingId: "tenant-scale",
    sequence: 1,
    issuedAtMs: now,
    expiresAtMs: now + 100_000,
  });

  // Incremental record() bumps sequence and is idempotent on exact repeat.
  const keyRev = makeRecord({
    recordId: "rev-key-001",
    subject: { kind: "key", value: "author-key-compromised" },
    effectiveFromMs: 50_000,
    effectiveUntilMs: null,
    reason: "key_compromise",
  });
  registry.record(keyRev);
  registry.record(keyRev);
  assert.equal(registry.snapshot().sequence, 2);

  // Active peer and active key are rejected; expired peer (peer-45) and clean peer pass.
  assert.throws(
    () => registry.check("peer-0", ["author-clean"], 50_000, "tenant-scale"),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "bridge_peer_revoked",
  );
  assert.throws(
    () => registry.check("peer-45", ["author-key-compromised"], 50_000, "tenant-scale"),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "bridge_author_revoked",
  );
  registry.check("peer-45", ["author-clean"], 50_000, "tenant-scale");

  // Snapshot expiry fails closed with 503.
  assert.throws(
    () => registry.check("peer-clean", [], now + 100_000, "tenant-scale"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "bridge_revocation_state_stale",
  );

  const st = registry.status(50_000);
  assert.equal(st.bindingId, "tenant-scale");
  assert.equal(st.sequence, 2);
  assert.equal(st.expired, false);
  assert.equal(st.remainingValidityMs, 100_000);
  assert.equal(st.totalRecords, 61);
  assert.equal(st.activeRecords, 41);
  assert.equal(st.activeRevokedPeers, 40);
  assert.equal(st.activeRevokedKeys, 1);
  assert.equal(registry.activeRecordsAt(50_000).length, 41);
  assert.equal(registry.activeRecordsAt(60_000).length, 1);
});
