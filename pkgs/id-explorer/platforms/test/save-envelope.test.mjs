import test from "node:test";
import assert from "node:assert/strict";

import {
  SAVE_SCHEMA,
  buildSaveKey,
  createMemorySaveStore,
  createSaveEnvelope,
  migrateSaveEnvelope,
  validateSaveEnvelope,
} from "../save-envelope.mjs";

const SHA_A = "a".repeat(64);
const SHA_B = "b".repeat(64);

test("buildSaveKey produces exact canonical key and blocks colon injection (oracle: Contract #4)", () => {
  assert.equal(
    buildSaveKey("wasm4", "wasm4-v1", SHA_A),
    `id:vm:v1:wasm4:wasm4-v1:${SHA_A}`
  );
  assert.throws(() => buildSaveKey("wasm4:evil", "wasm4-v1", SHA_A));
  assert.throws(() => buildSaveKey("wasm4", "wasm4:v1", SHA_A));
  assert.throws(() => buildSaveKey("wasm4", "wasm4-v1", "not-a-sha"));
  assert.throws(() => buildSaveKey("wasm4", "wasm4-v1", "A".repeat(64)));
});

test("save store isolates saves across systemId, profileId, and sha256 (oracle: Contract #4)", () => {
  const store = createMemorySaveStore();
  const envA = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/a",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { count: 1 },
  });
  const envB = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/b",
    sha256: SHA_B,
    stateVersion: 1,
    payload: { count: 99 },
  });
  assert.equal(store.put(envA).ok, true);
  assert.equal(store.put(envB).ok, true);
  assert.equal(store.size(), 2);
  assert.equal(store.get("wasm4", "wasm4-v1", SHA_A)?.payload.count, 1);
  assert.equal(store.get("wasm4", "wasm4-v1", SHA_B)?.payload.count, 99);
  assert.equal(store.get("wasm4", "other-profile", SHA_A), null);
});

test("validateSaveEnvelope rejects identity mismatch and prototype-pollution keys (oracle: Contract #4)", () => {
  const env = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/a",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { ok: true },
  });
  assert.equal(env.schema, SAVE_SCHEMA);
  assert.equal(validateSaveEnvelope(env, { systemId: "chip8" }).code, "system_mismatch");
  assert.equal(validateSaveEnvelope(env, { profileId: "wasm4-v2" }).code, "profile_mismatch");
  assert.equal(validateSaveEnvelope(env, { sha256: SHA_B }).code, "digest_mismatch");

  const polluted = JSON.parse(
    `{"schema":"${SAVE_SCHEMA}","systemId":"wasm4","profileId":"wasm4-v1","cartId":"wasm4/a","sha256":"${SHA_A}","stateVersion":1,"payload":{"__proto__":{"polluted":true}}}`
  );
  const res = validateSaveEnvelope(polluted);
  assert.equal(res.ok, false);
  assert.equal(res.code, "forbidden_key");
});

test("migrateSaveEnvelope migrates step-by-step and refuses future versions without mutation (oracle: Contract #4)", () => {
  const v1 = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/a",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { score: 5 },
  });
  const migrated = migrateSaveEnvelope(v1, {
    currentVersion: 3,
    migrations: {
      1: (p) => ({ score: p.score, lives: 3 }),
      2: (p) => ({ ...p, versionTag: "v3" }),
    },
  });
  assert.equal(migrated.ok, true);
  assert.equal(migrated.value.stateVersion, 3);
  assert.deepEqual(migrated.value.payload, { score: 5, lives: 3, versionTag: "v3" });
  // Original untouched.
  assert.equal(v1.stateVersion, 1);

  const future = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/a",
    sha256: SHA_A,
    stateVersion: 99,
    payload: { futureData: "keep-me" },
  });
  const refused = migrateSaveEnvelope(future, { currentVersion: 3, migrations: {} });
  assert.equal(refused.ok, false);
  assert.equal(refused.code, "future_state_version");
  // Non-destructive check: future object completely intact.
  assert.equal(future.stateVersion, 99);
  assert.equal(future.payload.futureData, "keep-me");
});

test("property loop: buildSaveKey stays bijective across random valid ids and digests (oracle: delimiter isolation)", () => {
  const keys = new Set();
  const hexChars = "0123456789abcdef";
  let seed = 1337;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed;
  };
  for (let i = 0; i < 64; i++) {
    const sys = `sys-${i}`;
    const prof = `prof-${i % 7}`;
    let sha = "";
    for (let j = 0; j < 64; j++) sha += hexChars[next() & 15];
    const key = buildSaveKey(sys, prof, sha);
    const parts = key.split(":");
    assert.equal(parts.length, 6);
    assert.deepEqual(parts.slice(0, 3), ["id", "vm", "v1"]);
    assert.equal(parts[3], sys);
    assert.equal(parts[4], prof);
    assert.equal(parts[5], sha);
    assert.equal(keys.has(key), false);
    keys.add(key);
  }
});

test("save-envelope accepts non-circular DAG payloads, validates maxEntries, and freezes validated output (oracle: Contract #4 hardening)", () => {
  const shared = { x: 1, y: 2 };
  const dagPayload = { left: shared, right: shared };
  const env = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/dag",
    sha256: SHA_A,
    stateVersion: 1,
    payload: dagPayload,
  });
  assert.deepEqual(env.payload, { left: { x: 1, y: 2 }, right: { x: 1, y: 2 } });

  const mutable = {
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/dag",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { nested: { count: 1 } },
  };
  const checked = validateSaveEnvelope(mutable);
  assert.equal(checked.ok, true);
  assert.equal(Object.isFrozen(checked.value), true);
  assert.equal(Object.isFrozen(checked.value.payload), true);
  assert.equal(Object.isFrozen(checked.value.payload.nested), true);
  assert.throws(() => {
    checked.value.payload.nested.count = 999;
  }, TypeError);

  assert.throws(() => createMemorySaveStore({ maxEntries: 0 }), RangeError);
  assert.throws(() => createMemorySaveStore({ maxEntries: -5 }), RangeError);
  assert.throws(() => createMemorySaveStore({ maxEntries: 1.5 }), RangeError);
});

test("save-envelope handles depth-25 DAG payloads fast without hanging and supports Uint8Array payloads (oracle: bounded DAG traversal and typed-array safety)", () => {
  let dag = { leaf: 1 };
  for (let i = 0; i < 25; i++) {
    dag = { a: dag, b: dag };
  }
  const t0 = performance.now();
  assert.throws(
    () =>
      createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/dag-bomb",
        sha256: SHA_A,
        stateVersion: 1,
        payload: dag,
      }),
    RangeError
  );
  const validateRes = validateSaveEnvelope({
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/dag-bomb",
    sha256: SHA_A,
    stateVersion: 1,
    payload: dag,
  });
  const elapsedMs = performance.now() - t0;
  assert.equal(validateRes.ok, false);
  assert.equal(validateRes.code, "payload_too_complex");
  assert.ok(elapsedMs < 100, `depth-25 DAG took too long: ${elapsedMs}ms`);

  const rawBytes = new Uint8Array([1, 2, 3, 4]);
  const env = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/bytes",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { disk: rawBytes },
  });
  assert.deepEqual(Array.from(env.payload.disk), [1, 2, 3, 4]);
  assert.notEqual(env.payload.disk, rawBytes);
});
