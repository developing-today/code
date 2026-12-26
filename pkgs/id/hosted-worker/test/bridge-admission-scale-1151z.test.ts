// Scale wire-envelope and revocation-record validation tests for bridge-admission (#19800, #20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  B02_SNAPSHOT_MAX_BYTES,
  B02_SNAPSHOT_MAX_SKEW_MS,
  B02_SNAPSHOT_MAX_TTL_MS,
  parseB02SnapshotWire,
} from "../src/bridge-admission.ts";
import { FailClosed } from "../src/routing.ts";

test("parseB02SnapshotWire rejects oversize payloads, invalid UTF-8, bad version, and malformed records", () => {
  assert.equal(B02_SNAPSHOT_MAX_BYTES, 256 * 1024);
  assert.equal(B02_SNAPSHOT_MAX_TTL_MS, 24 * 3600 * 1000);
  assert.equal(B02_SNAPSHOT_MAX_SKEW_MS, 5 * 60 * 1000);

  const oversize = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1).fill(0x20);
  assert.throws(
    () => parseB02SnapshotWire(oversize),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 413 && err.code === "bridge_revocation_snapshot_too_large",
  );

  // Invalid UTF-8 byte sequence fails closed with 400.
  const badUtf8 = new Uint8Array([0xff, 0xfe, 0xfd]);
  assert.throws(
    () => parseB02SnapshotWire(badUtf8),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );

  const badVersion = new TextEncoder().encode(
    JSON.stringify({
      version: 2,
      binding_id: "tenant-1151z",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(badVersion),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation_snapshot",
  );

  const badReason = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-1151z",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "rev-001",
          subject: { kind: "key", value: "key-abc" },
          effective_from_ms: 10_000,
          effective_until_ms: 20_000,
          reason: "unknown_reason",
          recorded_at_ms: 10_000,
        },
      ],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(badReason),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 400 && err.code === "invalid_bridge_revocation",
  );
});

test("parseB02SnapshotWire parses 500 canonical B02 revocation records under the 256 KiB cap", () => {
  const reasons = ["key_compromise", "peer_compromise", "administrative_disable"] as const;
  const records = [];
  for (let i = 0; i < 500; i++) {
    records.push({
      record_id: `rev-${String(i).padStart(4, "0")}`,
      subject: {
        kind: i % 2 === 0 ? "key" : "peer",
        value: `subj-${String(i).padStart(4, "0")}`,
      },
      effective_from_ms: 1_700_000_000_000 + i * 1000,
      effective_until_ms: i % 3 === 0 ? null : 1_700_000_000_000 + i * 1000 + 60_000,
      reason: reasons[i % reasons.length],
      recorded_at_ms: 1_700_000_000_000,
    });
  }

  const body = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-scale-1151z",
      sequence: 42,
      issued_at_ms: 1_700_000_000_000,
      expires_at_ms: 1_700_000_000_000 + B02_SNAPSHOT_MAX_TTL_MS,
      records,
    }),
  );
  assert.ok(body.byteLength <= B02_SNAPSHOT_MAX_BYTES, `body size ${body.byteLength} exceeds cap`);

  const parsed = parseB02SnapshotWire(body);
  assert.equal(parsed.bindingId, "tenant-scale-1151z");
  assert.equal(parsed.sequence, 42);
  assert.equal(parsed.records.length, 500);
  assert.equal(parsed.records[0]?.recordId, "rev-0000");
  assert.equal(parsed.records[499]?.recordId, "rev-0499");
});
