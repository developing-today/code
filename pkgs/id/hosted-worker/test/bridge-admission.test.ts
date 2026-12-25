import { test } from "node:test";
import assert from "node:assert/strict";
import { BridgeRevocationRegistry } from "../src/bridge-admission.ts";
import { FailClosed } from "../src/routing.ts";

function memoryJournal() {
  const meta = new Map<string, string>();
  return {
    metaGet: (key: string) => meta.get(key) ?? null,
    metaSet: (key: string, value: string) => {
      meta.set(key, value);
    },
  };
}

const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

test("BridgeRevocationRegistry.install and check fail closed on non-finite or negative clocks", () => {
  const registry = new BridgeRevocationRegistry(memoryJournal());
  const snapshot = {
    bindingId: BINDING,
    sequence: 1,
    issuedAtMs: 1000,
    expiresAtMs: 10_000,
    records: [
      {
        recordId: "rev-1",
        subject: { kind: "peer" as const, value: "peer-bad" },
        effectiveFromMs: 1000,
        effectiveUntilMs: null,
        reason: "peer_compromise" as const,
        recordedAtMs: 1000,
      },
    ],
  };
  for (const badNow of [Number.NaN, Number.POSITIVE_INFINITY, -1, 1.5]) {
    assert.throws(
      () => registry.install(snapshot, BINDING, badNow),
      (err: unknown) => err instanceof FailClosed && err.code === "invalid_bridge_clock",
    );
  }
  assert.deepEqual(registry.install(snapshot, BINDING, 2000), { installed: true, sequence: 1 });
  for (const badAt of [Number.NaN, Number.POSITIVE_INFINITY, -1, 2.5]) {
    assert.throws(
      () => registry.check("peer-bad", [], badAt, BINDING),
      (err: unknown) => err instanceof FailClosed && err.code === "bridge_revocation_clock_invalid",
    );
  }
  assert.throws(
    () => registry.check("peer-bad", [], 2000, BINDING),
    (err: unknown) => err instanceof FailClosed && err.code === "bridge_peer_revoked",
  );
  registry.check("peer-good", [], 2000, BINDING);
});
