import assert from "node:assert/strict";
import test from "node:test";
import {
  AdmissionGate,
  ScopeBindingAuthorizer,
  StaticSignerDirectory,
} from "../src/admission-gate.ts";

test("StaticSignerDirectory supports registration, lookup, unregister, and sorted listing", () => {
  const dir = new StaticSignerDirectory();
  assert.equal(dir.size(), 0);
  assert.equal(dir.has("alice"), false);

  const keyA = new Uint8Array(32).fill(1);
  const keyB = new Uint8Array(32).fill(2);
  dir.register("zeta", keyB);
  dir.register("alice", keyA);
  assert.equal(dir.size(), 2);
  assert.equal(dir.has("alice"), true);
  assert.deepEqual(dir.signerIds(), ["alice", "zeta"]);

  assert.equal(dir.unregister("alice"), true);
  assert.equal(dir.unregister("alice"), false);
  assert.equal(dir.size(), 1);
  assert.deepEqual(dir.signerIds(), ["zeta"]);
});

test("AdmissionGate keyCacheHitRate, evictKey, and resetKeyCacheStats behave cleanly on cold cache", () => {
  const dir = new StaticSignerDirectory();
  const gate = new AdmissionGate({}, dir, new ScopeBindingAuthorizer(), { maxKeyCacheSize: 8 });

  assert.equal(gate.keyCacheHitRate(), 0);
  assert.equal(gate.evictKey(new Uint8Array(32).fill(7)), false);

  gate.resetKeyCacheStats();
  assert.deepEqual(gate.keyCacheStats(), {
    size: 0,
    maxSize: 8,
    hits: 0,
    misses: 0,
    evictions: 0,
    coalescedImports: 0,
  });
});
