// Scale, monotonicity, fail-closed, and telemetry tests for B02 bridge
// revocation snapshots and BridgeRevocationRegistry (Refs #19800, Refs #5199).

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

function memoryJournal(): { metaGet(key: string): string | null; metaSet(key: string, value: string): void } {
  const store = new Map<string, string>();
  return {
    metaGet(key: string): string | null {
      return store.get(key) ?? null;
    },
    metaSet(key: string, value: string): void {
      store.set(key, value);
    },
  };
}

function makeRecord(
  id: string,
  kind: "peer" | "key",
  value: string,
  effectiveFromMs: number,
  effectiveUntilMs: number | null = null,
): B02BridgeRevocation {
  return {
    recordId: id,
    subject: { kind, value },
    effectiveFromMs,
    effectiveUntilMs,
    reason: kind === "peer" ? "peer_compromise" : "key_compromise",
    recordedAtMs: effectiveFromMs,
  };
}

function assertFailClosed(fn: () => unknown, status: number, code: string): void {
  assert.throws(fn, (err: unknown) => {
    assert.ok(err instanceof FailClosed, `expected FailClosed for ${code}`);
    assert.equal(err.status, status);
    assert.equal(err.code, code);
    return true;
  });
}

test("parseB02SnapshotWire enforces size cap, version, TTL, duplicate IDs, and canonical sorting", () => {
  const oversized = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1);
  assertFailClosed(() => parseB02SnapshotWire(oversized), 413, "bridge_revocation_snapshot_too_large");

  const enc = new TextEncoder();
  assertFailClosed(() => parseB02SnapshotWire(enc.encode("{bad json")), 400, "invalid_bridge_revocation_snapshot");
  assertFailClosed(
    () =>
      parseB02SnapshotWire(
        enc.encode(
          JSON.stringify({
            version: 2,
            binding_id: "b1",
            sequence: 1,
            issued_at_ms: 10,
            expires_at_ms: 20,
            records: [],
          }),
        ),
      ),
    400,
    "invalid_bridge_revocation_snapshot",
  );

  // Exceeding 24h TTL fails closed.
  assertFailClosed(
    () =>
      parseB02SnapshotWire(
        enc.encode(
          JSON.stringify({
            version: 1,
            binding_id: "b1",
            sequence: 1,
            issued_at_ms: 1000,
            expires_at_ms: 1000 + B02_SNAPSHOT_MAX_TTL_MS + 1,
            records: [],
          }),
        ),
      ),
    400,
    "invalid_bridge_revocation_snapshot",
  );

  // Duplicate record IDs -> 409 bridge_revocation_conflict.
  assertFailClosed(
    () =>
      parseB02SnapshotWire(
        enc.encode(
          JSON.stringify({
            version: 1,
            binding_id: "b1",
            sequence: 1,
            issued_at_ms: 1000,
            expires_at_ms: 5000,
            records: [
              {
                record_id: "dup",
                subject: { kind: "peer", value: "p1" },
                effective_from_ms: 100,
                effective_until_ms: null,
                reason: "peer_compromise",
                recorded_at_ms: 100,
              },
              {
                record_id: "dup",
                subject: { kind: "key", value: "k1" },
                effective_from_ms: 100,
                effective_until_ms: null,
                reason: "key_compromise",
                recorded_at_ms: 100,
              },
            ],
          }),
        ),
      ),
    409,
    "bridge_revocation_conflict",
  );

  // Unsorted valid records are canonicalized in recordId order.
  const parsed = parseB02SnapshotWire(
    enc.encode(
      JSON.stringify({
        version: 1,
        binding_id: "b1",
        sequence: 1,
        issued_at_ms: 1000,
        expires_at_ms: 1000 + B02_SNAPSHOT_MAX_TTL_MS,
        records: [
          {
            record_id: "r-z",
            subject: { kind: "peer", value: "p-z" },
            effective_from_ms: 500,
            effective_until_ms: null,
            reason: "peer_compromise",
            recorded_at_ms: 500,
          },
          {
            record_id: "r-a",
            subject: { kind: "key", value: "k-a" },
            effective_from_ms: 400,
            effective_until_ms: 9000,
            reason: "key_compromise",
            recorded_at_ms: 400,
          },
        ],
      }),
    ),
  );
  assert.deepEqual(
    parsed.records.map((r) => r.recordId),
    ["r-a", "r-z"],
  );
});

test("BridgeRevocationRegistry.install enforces tenant binding, clock skew, monotonicity, and non-dropping", () => {
  const reg = new BridgeRevocationRegistry(memoryJournal());
  const now = 10_000;
  const r1 = makeRecord("rev-1", "peer", "peer-1", 5_000);
  const snap1: B02Snapshot = {
    bindingId: "bind-0544z",
    sequence: 1,
    issuedAtMs: now,
    expiresAtMs: now + 60_000,
    records: [r1],
  };

  // Foreign tenant -> 403.
  assertFailClosed(() => reg.install(snap1, "other-bind", now), 403, "bridge_revocation_snapshot_foreign");
  // Issued too far in future -> 400.
  assertFailClosed(
    () =>
      reg.install(
        {
          ...snap1,
          issuedAtMs: now + B02_SNAPSHOT_MAX_SKEW_MS + 1,
          expiresAtMs: now + B02_SNAPSHOT_MAX_SKEW_MS + 10_000,
        },
        "bind-0544z",
        now,
      ),
    400,
    "invalid_bridge_revocation_snapshot",
  );
  // Already expired -> 409 stale.
  assertFailClosed(() => reg.install(snap1, "bind-0544z", snap1.expiresAtMs), 409, "bridge_revocation_snapshot_stale");

  // First install succeeds; exact resend is idempotent no-op.
  assert.deepEqual(reg.install(snap1, "bind-0544z", now), { installed: true, sequence: 1 });
  assert.deepEqual(reg.install(snap1, "bind-0544z", now), { installed: false, sequence: 1 });

  // Conflicting resend at same sequence -> 409 conflict.
  const r2 = makeRecord("rev-2", "key", "key-2", 6_000);
  assertFailClosed(
    () => reg.install({ ...snap1, records: [r1, r2] }, "bind-0544z", now),
    409,
    "bridge_revocation_conflict",
  );

  // Sequence 2 dropping r1 -> 409 dropped.
  assertFailClosed(
    () => reg.install({ ...snap1, sequence: 2, records: [r2] }, "bind-0544z", now),
    409,
    "bridge_revocation_dropped",
  );

  // Sequence 2 keeping r1 and adding r2 succeeds; sequence 1 afterwards -> 409 superseded.
  assert.deepEqual(reg.install({ ...snap1, sequence: 2, records: [r1, r2] }, "bind-0544z", now), {
    installed: true,
    sequence: 2,
  });
  assertFailClosed(() => reg.install(snap1, "bind-0544z", now), 409, "bridge_revocation_snapshot_superseded");
});

test("BridgeRevocationRegistry check, status, and activeRecordsAt scale cleanly across 500 records", () => {
  const reg = new BridgeRevocationRegistry(memoryJournal());
  assertFailClosed(() => reg.check("p0", [], 10_000, "bind-scale"), 503, "bridge_revocation_state_unavailable");

  const records: B02BridgeRevocation[] = [];
  for (let i = 0; i < 500; i += 1) {
    const kind = i % 2 === 0 ? "peer" : "key";
    // 0..199 active at t=10_000, 200..349 expired before t=10_000, 350..499 future after t=10_000
    const from = i < 350 ? 1_000 : 20_000;
    const until = i >= 200 && i < 350 ? 5_000 : null;
    records.push(makeRecord(`rec-${String(i).padStart(4, "0")}`, kind, `${kind}-${i}`, from, until));
  }

  reg.synchronize(records, {
    bindingId: "bind-scale",
    sequence: 1,
    issuedAtMs: 10_000,
    expiresAtMs: 50_000,
  });

  // Active peer and active key are rejected; expired/future/unlisted subjects pass.
  assertFailClosed(() => reg.check("peer-0", ["key-999"], 10_000, "bind-scale"), 403, "bridge_peer_revoked");
  assertFailClosed(() => reg.check("peer-999", ["key-1"], 10_000, "bind-scale"), 403, "bridge_author_revoked");
  reg.check("peer-200", ["key-201", "key-351"], 10_000, "bind-scale");

  // Expired snapshot fails closed with 503.
  assertFailClosed(() => reg.check("peer-999", [], 50_000, "bind-scale"), 503, "bridge_revocation_state_stale");

  const st = reg.status(10_000);
  assert.equal(st.totalRecords, 500);
  assert.equal(st.activeRecords, 200);
  assert.equal(st.activeRevokedPeers, 100);
  assert.equal(st.activeRevokedKeys, 100);
  assert.equal(st.remainingValidityMs, 40_000);
  assert.equal(st.expired, false);
  assert.equal(reg.activeRecordsAt(10_000).length, 200);
});
