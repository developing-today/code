// Scale and cache-coherence regressions for BridgeRevocationRegistry (#19800).
import { test } from "node:test";
import assert from "node:assert/strict";
import { BridgeRevocationRegistry, type B02BridgeRevocation } from "../src/bridge-admission.ts";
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
    corrupt(key: string, raw: string): void {
      map.set(key, raw);
    },
  };
}

function makeRevocation(i: number, kind: "peer" | "key" = "key"): B02BridgeRevocation {
  return {
    recordId: `rec-${String(i).padStart(4, "0")}`,
    subject: { kind, value: `${kind}-${i}` },
    effectiveFromMs: 1_000,
    effectiveUntilMs: null,
    reason: kind === "peer" ? "peer_compromise" : "key_compromise",
    recordedAtMs: 1_000,
  };
}

test("BridgeRevocationRegistry indexed cache serves 500 revocations and stays coherent across updates", () => {
  const journal = memoryJournal();
  const registry = new BridgeRevocationRegistry(journal);
  const records: B02BridgeRevocation[] = [];
  for (let i = 0; i < 500; i++) {
    records.push(makeRevocation(i, i % 5 === 0 ? "peer" : "key"));
  }
  registry.install(
    {
      bindingId: "tenant-a",
      sequence: 1,
      issuedAtMs: 1_000,
      expiresAtMs: 100_000,
      records,
    },
    "tenant-a",
    2_000,
  );

  // Repeated checks hit the indexed cache without mutating it.
  for (let i = 0; i < 200; i++) {
    registry.check("peer-clean", ["key-clean-1", "key-clean-2"], 5_000, "tenant-a");
  }

  assert.throws(
    () => registry.check("peer-0", [], 5_000, "tenant-a"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_peer_revoked",
  );
  assert.throws(
    () => registry.check("peer-clean", ["key-clean", "key-499"], 5_000, "tenant-a"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_author_revoked",
  );

  // Mutating the array returned by records() must not poison the internal cache.
  const leaked = registry.records();
  leaked.length = 0;
  assert.equal(registry.records().length, 500);

  // Incremental record() updates raw storage and immediately invalidates the cache.
  registry.record(makeRevocation(999, "key"));
  assert.throws(
    () => registry.check("peer-clean", ["key-999"], 5_000, "tenant-a"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_author_revoked",
  );

  // External corruption in storage must fail closed immediately on the next check.
  journal.corrupt("bridge:b02:revocations:v1", "{not-json");
  assert.throws(
    () => registry.check("peer-clean", [], 5_000, "tenant-a"),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_revocation_state_unavailable",
  );
});
