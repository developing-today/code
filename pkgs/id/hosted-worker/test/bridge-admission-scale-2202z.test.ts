// Scale wire parsing, TTL, and interval-boundary tests for bridge-admission (#19800, #20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  B02_SNAPSHOT_MAX_BYTES,
  B02_SNAPSHOT_MAX_TTL_MS,
  BridgeRevocationRegistry,
  parseB02SnapshotWire,
  type B02BridgeRevocation,
} from "../src/bridge-admission.ts";
import { FailClosed } from "../src/routing.ts";

function memoryJournal() {
  const map = new Map<string, string>();
  return {
    metaGet(key: string): string | null {
      return map.get(key) ?? null;
    },
    metaSet(key: string, value: string): void {
      map.set(key, value);
    },
  };
}

test("parseB02SnapshotWire enforces byte cap, TTL cap, and duplicate record_id rejection", () => {
  const oversize = new Uint8Array(B02_SNAPSHOT_MAX_BYTES + 1).fill(0x20);
  assert.throws(
    () => parseB02SnapshotWire(oversize),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 413 && err.code === "bridge_revocation_snapshot_too_large",
  );

  const badTtl = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-scale",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 10_000 + B02_SNAPSHOT_MAX_TTL_MS + 1,
      records: [],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(badTtl),
    // The header check, not the version gate: the payload is a
    // well-formed version 1 snapshot whose validity is one ms too long.
    (err: unknown) =>
      err instanceof FailClosed &&
      err.status === 400 &&
      err.code === "invalid_bridge_revocation_snapshot" &&
      err.message.includes("header is malformed"),
  );

  const dupRecords = new TextEncoder().encode(
    JSON.stringify({
      version: 1,
      binding_id: "tenant-scale",
      sequence: 1,
      issued_at_ms: 10_000,
      expires_at_ms: 20_000,
      records: [
        {
          record_id: "dup-1",
          subject: { kind: "key", value: "k1" },
          effective_from_ms: 10_000,
          effective_until_ms: null,
          reason: "key_compromise",
          recorded_at_ms: 10_000,
        },
        {
          record_id: "dup-1",
          subject: { kind: "key", value: "k2" },
          effective_from_ms: 10_000,
          effective_until_ms: null,
          reason: "key_compromise",
          recorded_at_ms: 10_000,
        },
      ],
    }),
  );
  assert.throws(
    () => parseB02SnapshotWire(dupRecords),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "bridge_revocation_conflict",
  );
});

test("BridgeRevocationRegistry handles 1000 revocations with exact interval boundaries and sequence monotonicity", () => {
  const registry = new BridgeRevocationRegistry(memoryJournal());
  const records: B02BridgeRevocation[] = [];
  for (let i = 0; i < 1000; i++) {
    records.push({
      recordId: `r-${String(i).padStart(4, "0")}`,
      subject: { kind: i % 10 === 0 ? "peer" : "key", value: `${i % 10 === 0 ? "peer" : "key"}-${i}` },
      effectiveFromMs: 5_000,
      effectiveUntilMs: i === 1 ? 10_000 : null,
      reason: i % 10 === 0 ? "peer_compromise" : "key_compromise",
      recordedAtMs: 5_000,
    });
  }

  registry.install(
    {
      bindingId: "tenant-scale",
      sequence: 2,
      issuedAtMs: 4_000,
      expiresAtMs: 50_000,
      records,
    },
    "tenant-scale",
    5_000,
  );

  // Before effectiveFromMs (4_999) is allowed; at effectiveFromMs (5_000) is revoked;
  // at effectiveUntilMs (10_000) for bounded record key-1 is allowed again.
  registry.check("peer-clean", ["key-1"], 4_999, "tenant-scale");
  assert.throws(
    () => registry.check("peer-clean", ["key-1"], 5_000, "tenant-scale"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_author_revoked",
  );
  registry.check("peer-clean", ["key-1"], 10_000, "tenant-scale");

  // Unbounded revocation stays active across the snapshot window.
  assert.throws(
    () => registry.check("peer-990", [], 25_000, "tenant-scale"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_peer_revoked",
  );

  // Regressing snapshot sequence must be rejected.
  assert.throws(
    () =>
      registry.install(
        {
          bindingId: "tenant-scale",
          sequence: 1,
          issuedAtMs: 6_000,
          expiresAtMs: 50_000,
          records: [],
        },
        "tenant-scale",
        6_000,
      ),
    (err: unknown) => err instanceof FailClosed,
  );
});
