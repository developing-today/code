import test from "node:test";
import assert from "node:assert/strict";

import {
  SAVE_SCHEMA,
  buildSaveKey,
  createMemorySaveStore,
  createPersonalBestEnvelope,
  createSaveEnvelope,
  migrateSaveEnvelope,
  upsertPersonalBestRecord,
  validatePersonalBestEnvelope,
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

test("save-envelope enforces single-read TOCTOU safety across validate, migrate, and store.put (oracle: M7 single-read snapshot)", () => {
  let sysReads = 0;
  let scoreReads = 0;
  const toctouBlob = {
    schema: SAVE_SCHEMA,
    get systemId() {
      sysReads += 1;
      return sysReads === 1 ? "wasm4" : "evil-system";
    },
    profileId: "wasm4-v1",
    cartId: "wasm4/toctou",
    sha256: SHA_A,
    stateVersion: 1,
    payload: {
      get score() {
        scoreReads += 1;
        return scoreReads === 1 ? 42 : 9999;
      },
    },
  };

  const valid = validateSaveEnvelope(toctouBlob, { systemId: "wasm4" });
  assert.equal(valid.ok, true);
  assert.equal(sysReads, 1);
  assert.equal(scoreReads, 1);
  assert.equal(valid.value.systemId, "wasm4");
  assert.equal(valid.value.payload.score, 42);

  let migReads = 0;
  const migBlob = {
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/toctou-mig",
    sha256: SHA_A,
    get stateVersion() {
      migReads += 1;
      return migReads === 1 ? 1 : 99;
    },
    payload: { v: 1 },
  };
  const migRes = migrateSaveEnvelope(migBlob, {
    currentVersion: 2,
    migrations: { 1: (p) => ({ v: p.v + 1 }) },
  });
  assert.equal(migRes.ok, true);
  assert.equal(migReads, 1);
  assert.equal(migRes.value.stateVersion, 2);
  assert.equal(migRes.value.payload.v, 2);

  let putReads = 0;
  const storeBlob = {
    schema: SAVE_SCHEMA,
    get systemId() {
      putReads += 1;
      return putReads === 1 ? "wasm4" : "other";
    },
    profileId: "wasm4-v1",
    cartId: "wasm4/toctou-store",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { ok: true },
  };
  const store = createMemorySaveStore();
  const putRes = store.put(storeBlob);
  assert.equal(putRes.ok, true);
  assert.equal(putReads, 1);
  assert.equal(store.get("wasm4", "wasm4-v1", SHA_A)?.systemId, "wasm4");
});

test("save-envelope handles 15,000-deep nesting iteratively and safe-formats null-toString/Symbol fields (oracle: iterative stack safety & safe error formatting)", () => {
  const deep = {};
  let cur = deep;
  for (let i = 0; i < 15_000; i += 1) {
    cur.n = {};
    cur = cur.n;
  }
  const t0 = performance.now();
  const res = validateSaveEnvelope({
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/deep15k",
    sha256: SHA_A,
    stateVersion: 1,
    payload: deep,
  });
  const dt = performance.now() - t0;
  assert.equal(res.ok, false);
  assert.equal(res.code, "payload_too_complex");
  assert.doesNotMatch(res.reason, /Maximum call stack/i);
  assert.ok(dt < 250, `15k deep check took ${dt}ms`);

  assert.throws(
    () =>
      createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/deep15k",
        sha256: SHA_A,
        stateVersion: 1,
        payload: deep,
      }),
    RangeError
  );

  // Null-toString and null-prototype schema values must never throw TypeError.
  const nullToStringSchema = {
    schema: { toString: null, valueOf: null },
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/bad-schema",
    sha256: SHA_A,
    stateVersion: 1,
    payload: {},
  };
  const badSchemaRes = validateSaveEnvelope(nullToStringSchema);
  assert.equal(badSchemaRes.ok, false);
  assert.equal(badSchemaRes.code, "schema_mismatch");

  const nullProtoSchema = Object.create(null);
  const badSchemaRes2 = validateSaveEnvelope({
    schema: nullProtoSchema,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/bad-schema-2",
    sha256: SHA_A,
    stateVersion: 1,
    payload: {},
  });
  assert.equal(badSchemaRes2.ok, false);
  assert.equal(badSchemaRes2.code, "schema_mismatch");

  // buildSaveKey with Symbol or null-proto must throw Error, never TypeError from String().
  assert.throws(() => buildSaveKey(Symbol("s"), "wasm4-v1", SHA_A), /Invalid systemId/);
  assert.throws(() => buildSaveKey("wasm4", Object.create(null), SHA_A), /Invalid profileId/);
  assert.throws(
    () => buildSaveKey("wasm4", "wasm4-v1", { toString: null, valueOf: null }),
    /Invalid sha256/
  );
});

test("save-envelope rejects Array/TypedArray/DataView dangerous keys and non-data primitives (oracle: prototype & value-domain boundary)", () => {
  const base = {
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/danger",
    sha256: SHA_A,
    stateVersion: 1,
  };

  // Array own dangerous key.
  const badArr = [1, 2];
  Object.defineProperty(badArr, "__proto__", { value: { polluted: true }, enumerable: true });
  assert.equal(validateSaveEnvelope({ ...base, payload: badArr }).code, "forbidden_key");

  const badArrCtor = [1];
  Object.defineProperty(badArrCtor, "constructor", { value: {}, enumerable: false });
  assert.equal(validateSaveEnvelope({ ...base, payload: badArrCtor }).code, "forbidden_key");

  // TypedArray own dangerous key & extra own key.
  const badTa = new Int16Array([1, 2]);
  Object.defineProperty(badTa, "__proto__", { value: {}, enumerable: true });
  assert.equal(validateSaveEnvelope({ ...base, payload: { v: badTa } }).code, "forbidden_key");

  const extraTa = new Float32Array([1.5]);
  extraTa.extra = 1;
  assert.equal(validateSaveEnvelope({ ...base, payload: { v: extraTa } }).code, "invalid_envelope");

  // DataView own dangerous key.
  const badDv = new DataView(new ArrayBuffer(8));
  Object.defineProperty(badDv, "prototype", { value: {}, enumerable: true });
  assert.equal(validateSaveEnvelope({ ...base, payload: { v: badDv } }).code, "forbidden_key");

  // Non-data primitives: function, symbol, bigint.
  for (const badVal of [() => {}, Symbol("tok"), 123n]) {
    const r = validateSaveEnvelope({ ...base, payload: { badVal } });
    assert.equal(r.ok, false);
    assert.equal(r.code, "invalid_envelope");
  }
});

test("save-envelope preserves all TypedArray/DataView types, rejects detached buffers, and catches migrateSaveEnvelope RangeError (oracle: typed-view & migration safety)", () => {
  const i16Buf = new ArrayBuffer(12);
  const fullI16 = new Int16Array(i16Buf);
  fullI16.set([10, -20, 30, -40, 50, -60]);
  const subI16 = new Int16Array(i16Buf, 2, 3); // [-20, 30, -40]
  const f32 = new Float32Array([1.25, -2.5, 3.75]);
  const dvBuf = new ArrayBuffer(8);
  const dv = new DataView(dvBuf, 2, 4);
  dv.setUint32(0, 0xdeadbeef, false);

  const env = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/views",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { subI16, f32, dv },
  });

  assert.ok(env.payload.subI16 instanceof Int16Array);
  assert.notEqual(env.payload.subI16, subI16);
  assert.deepEqual(Array.from(env.payload.subI16), [-20, 30, -40]);
  assert.ok(env.payload.f32 instanceof Float32Array);
  assert.deepEqual(Array.from(env.payload.f32), [1.25, -2.5, 3.75]);
  assert.ok(env.payload.dv instanceof DataView);
  assert.equal(env.payload.dv.byteLength, 4);
  assert.equal(env.payload.dv.getUint32(0, false), 0xdeadbeef);

  // Mutating original buffers does not mutate cloned envelope views.
  subI16[0] = 0;
  f32[0] = 0;
  dv.setUint32(0, 0, false);
  assert.equal(env.payload.subI16[0], -20);
  assert.equal(env.payload.f32[0], 1.25);
  assert.equal(env.payload.dv.getUint32(0, false), 0xdeadbeef);

  // Detached ArrayBuffer rejected cleanly.
  const detachBuf = new ArrayBuffer(8);
  const detachView = new Uint8Array(detachBuf);
  detachBuf.transfer();
  const detachRes = validateSaveEnvelope({
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/detached",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { v: detachView },
  });
  assert.equal(detachRes.ok, false);
  assert.equal(detachRes.code, "invalid_envelope");

  // migrateSaveEnvelope catches RangeError both thrown and via oversized return DAG.
  const v1 = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/mig-range",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { count: 1 },
  });
  const thrownRange = migrateSaveEnvelope(v1, {
    currentVersion: 2,
    migrations: {
      1: () => {
        throw new RangeError("simulated migration overflow");
      },
    },
  });
  assert.equal(thrownRange.ok, false);
  assert.equal(thrownRange.code, "payload_too_complex");

  const bombDag = migrateSaveEnvelope(v1, {
    currentVersion: 2,
    migrations: {
      1: () => {
        let d = { leaf: 1 };
        for (let i = 0; i < 20; i += 1) d = { a: d, b: d };
        return d;
      },
    },
  });
  assert.equal(bombDag.ok, false);
  assert.equal(bombDag.code, "payload_too_complex");
});

test("seeded PBT: TypedArray and plain payload cloning preserves values and isolates buffers across 32 trials (oracle: pure clone isolation)", () => {
  let seed = 0x51a7c0de;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed;
  };
  for (let trial = 0; trial < 32; trial += 1) {
    const len = 1 + (next() % 16);
    const i16 = new Int16Array(len);
    const u32 = new Uint32Array(len);
    for (let i = 0; i < len; i += 1) {
      i16[i] = ((next() % 65536) - 32768);
      u32[i] = next();
    }
    const i16Before = Array.from(i16);
    const u32Before = Array.from(u32);
    const env = createSaveEnvelope({
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartId: `wasm4/pbt-${trial}`,
      sha256: SHA_A,
      stateVersion: 1,
      payload: { trial, i16, u32 },
    });
    const validated = validateSaveEnvelope(env, { systemId: "wasm4", sha256: SHA_A });
    assert.equal(validated.ok, true);
    i16.fill(0);
    u32.fill(0);
    assert.deepEqual(Array.from(validated.value.payload.i16), i16Before);
    assert.deepEqual(Array.from(validated.value.payload.u32), u32Before);
  }
});

test("save-envelope fails closed on revoked Proxy, hostile migrateSaveEnvelope opts/migrations/errors, store.get() mutation, and cumulative binary DAG bombs (oracle: R2 fail-closed boundary)", () => {
  // 1. Top-level revoked Proxy must fail closed in validate, migrate, and store.put.
  const { proxy: revokedBlob, revoke: revokeBlob } = Proxy.revocable({}, {});
  revokeBlob();
  assert.equal(validateSaveEnvelope(revokedBlob).ok, false);
  assert.equal(validateSaveEnvelope(revokedBlob).code, "invalid_envelope");
  assert.equal(migrateSaveEnvelope(revokedBlob, { currentVersion: 1 }).ok, false);
  assert.equal(createMemorySaveStore().put(revokedBlob).ok, false);

  // 2. migrateSaveEnvelope crash paths: null/revoked opts, hostile migrations Proxy, throwing error.message getter.
  const baseEnv = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/mig-hardening",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { x: 1 },
  });
  assert.equal(migrateSaveEnvelope(baseEnv, null).ok, false);
  assert.equal(migrateSaveEnvelope(baseEnv, "bad-opts").ok, false);

  const { proxy: revokedOpts, revoke: revokeOpts } = Proxy.revocable({ currentVersion: 2 }, {});
  revokeOpts();
  assert.equal(migrateSaveEnvelope(baseEnv, revokedOpts).ok, false);

  const hostileMigrations = new Proxy(
    {},
    {
      getOwnPropertyDescriptor() {
        throw new Error("boom");
      },
    },
  );
  const hostileMigRes = migrateSaveEnvelope(baseEnv, {
    currentVersion: 2,
    migrations: hostileMigrations,
  });
  assert.equal(hostileMigRes.ok, false);
  assert.equal(hostileMigRes.code, "migration_failed");

  const hostileThrowRes = migrateSaveEnvelope(baseEnv, {
    currentVersion: 2,
    migrations: {
      1: () => {
        throw {
          get message() {
            throw new Error("msg boom");
          },
        };
      },
    },
  });
  assert.equal(hostileThrowRes.ok, false);
  assert.equal(hostileThrowRes.code, "migration_failed");

  // 3. createMemorySaveStore.get() returns defensive clones isolating stored TypedArrays & DataViews.
  const store = createMemorySaveStore();
  const dv = new DataView(new ArrayBuffer(4));
  dv.setUint32(0, 0x11223344, false);
  const binEnv = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/store-clone",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { ram: new Uint8Array([11, 22]), dv },
  });
  assert.equal(store.put(binEnv).ok, true);
  const fetched1 = store.get("wasm4", "wasm4-v1", SHA_A);
  fetched1.payload.ram[0] = 0xff;
  fetched1.payload.dv.setUint32(0, 0xdeadbeef, false);
  const fetched2 = store.get("wasm4", "wasm4-v1", SHA_A);
  assert.equal(fetched2.payload.ram[0], 11);
  assert.equal(fetched2.payload.dv.getUint32(0, false), 0x11223344);
  assert.notEqual(fetched1.payload.ram, fetched2.payload.ram);

  // 4. Cumulative binary clone byte cap defeats DAG amplification bombs without OOM.
  const oneMiB = new Uint8Array(1024 * 1024);
  const bombList = [];
  for (let i = 0; i < 65; i += 1) {
    bombList.push(oneMiB);
  }
  const bombRes = validateSaveEnvelope({
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/bin-bomb",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { chunks: bombList },
  });
  assert.equal(bombRes.ok, false);
  assert.equal(bombRes.code, "payload_too_complex");
  assert.throws(
    () =>
      createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/bin-bomb",
        sha256: SHA_A,
        stateVersion: 1,
        payload: { chunks: bombList },
      }),
    RangeError,
  );
});

test("save-envelope reads opts.migrations strictly once and handles revoked Proxy in expected fields (oracle: R3 TOCTOU & formatSafeValue hardening)", () => {
  const env = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/r3-toctou",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { score: 10 },
  });

  // 1. migrateSaveEnvelope must read opts.migrations strictly once.
  let migReads = 0;
  const migRes = migrateSaveEnvelope(env, {
    currentVersion: 2,
    get migrations() {
      migReads += 1;
      return migReads === 1 ? { 1: () => ({ clean: true }) } : { 1: () => ({ poisoned: true }) };
    },
  });
  assert.equal(migReads, 1, "opts.migrations must be read strictly once");
  assert.equal(migRes.ok, true);
  assert.deepEqual(migRes.value.payload, { clean: true });

  // 2. Revoked Proxy inside expected.systemId must fail closed via formatSafeValue without throwing.
  const { proxy: revokedSysId, revoke } = Proxy.revocable({}, {});
  revoke();
  const valRes = validateSaveEnvelope(env, { systemId: revokedSysId });
  assert.equal(valRes.ok, false);
  assert.equal(valRes.code, "system_mismatch");
});

test("save-envelope rejects unsafe integer stateVersion, currentVersion, and maxEntries immediately without infinite loop (oracle: Contract #4 safe-integer DoS guard)", () => {
  const unsafeStart = Number.MAX_SAFE_INTEGER + 1; // 9007199254740992 (2**53)
  const unsafeTarget = Number.MAX_SAFE_INTEGER + 3; // 9007199254740994 (2**53 + 2)

  assert.throws(
    () =>
      createSaveEnvelope({
        systemId: "wasm4",
        profileId: "wasm4-v1",
        cartId: "wasm4/unsafe-ver",
        sha256: SHA_A,
        stateVersion: unsafeStart,
        payload: { ok: true },
      }),
    /safe integer/i,
  );

  const unsafeBlob = {
    schema: SAVE_SCHEMA,
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/unsafe-ver",
    sha256: SHA_A,
    stateVersion: unsafeStart,
    payload: { ok: true },
  };
  const valRes = validateSaveEnvelope(unsafeBlob);
  assert.equal(valRes.ok, false);
  assert.equal(valRes.code, "invalid_state_version");

  const t0 = performance.now();
  let calls = 0;
  const migFromUnsafe = migrateSaveEnvelope(unsafeBlob, {
    currentVersion: unsafeTarget,
    migrations: {
      [String(unsafeStart)]: (p) => {
        calls += 1;
        return p;
      },
    },
  });
  assert.equal(migFromUnsafe.ok, false);
  assert.equal(migFromUnsafe.code, "invalid_state_version");
  assert.equal(calls, 0);

  const safeEnv = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/safe-ver",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { ok: true },
  });
  const migToUnsafe = migrateSaveEnvelope(safeEnv, {
    currentVersion: unsafeTarget,
    migrations: {},
  });
  const elapsedMs = performance.now() - t0;
  assert.equal(migToUnsafe.ok, false);
  assert.equal(migToUnsafe.code, "invalid_target_version");
  assert.ok(elapsedMs < 100, `safe-integer rejection took too long: ${elapsedMs}ms`);

  assert.throws(() => createMemorySaveStore({ maxEntries: unsafeStart }), RangeError);
});

test("T1.03 runtime wiring: createSaveEnvelope and createPersonalBestEnvelope invoke adapter.getCanonicalBoardId and validate canonicalBoardId (oracle: live adapter contract)", () => {
  let boardIdCalls = 0;
  const mockAdapter = {
    getCanonicalBoardId(slug) {
      boardIdCalls += 1;
      return `system:wasm4:cart:${slug}`;
    },
  };

  const saveEnv = createSaveEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/snake-demo",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { score: 42 },
    adapter: mockAdapter,
  });
  assert.equal(boardIdCalls, 1, "createSaveEnvelope must invoke adapter.getCanonicalBoardId");
  assert.equal(saveEnv.canonicalBoardId, "system:wasm4:cart:snake-demo");
  assert.equal(validateSaveEnvelope(saveEnv).ok, true);

  const badSaveVal = validateSaveEnvelope({ ...saveEnv, canonicalBoardId: "not-a-canonical-board" });
  assert.equal(badSaveVal.ok, false);
  assert.equal(badSaveVal.code, "invalid_board_id");

  const pbEnv = createPersonalBestEnvelope({
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartId: "wasm4/snake-demo",
    sha256: SHA_A,
    adapter: mockAdapter,
    records: [{ value: 100, metric: "points", sort: "desc", recordedAt: 10 }],
  });
  assert.equal(boardIdCalls, 2, "createPersonalBestEnvelope must invoke adapter.getCanonicalBoardId");
  assert.equal(pbEnv.canonicalBoardId, "system:wasm4:cart:snake-demo");
  assert.equal(pbEnv.records[0].boardId, "system:wasm4:cart:snake-demo");
  assert.equal(validatePersonalBestEnvelope(pbEnv).ok, true);

  const upserted = upsertPersonalBestRecord(pbEnv, {
    boardId: "system:wasm4:cart:snake-demo",
    value: 250,
    metric: "points",
    sort: "desc",
    recordedAt: 20,
  });
  assert.equal(upserted.ok, true);
  assert.equal(upserted.envelope.canonicalBoardId, "system:wasm4:cart:snake-demo");

  const badPbVal = validatePersonalBestEnvelope({ ...pbEnv, canonicalBoardId: "bad:board" });
  assert.equal(badPbVal.ok, false);
  assert.equal(badPbVal.code, "invalid_board_id");
});

test("Phase 5 Iter 2 regression: migrateSaveEnvelope preserves canonicalBoardId and upsertPersonalBestRecord defaults omitted boardId to env.canonicalBoardId (oracle: canonicalBoardId round-trip & PB upsert parity)", () => {
  const mockAdapter = {
    getCanonicalBoardId(slug) {
      return `system:chip8:cart:${slug}`;
    },
  };

  // 1. migrateSaveEnvelope preserves canonicalBoardId across both 0-step and multi-step migrations
  const saveV1 = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/beacon",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { score: 10 },
    adapter: mockAdapter,
  });
  assert.equal(saveV1.canonicalBoardId, "system:chip8:cart:beacon");

  const migSame = migrateSaveEnvelope(saveV1, { currentVersion: 1 });
  assert.equal(migSame.ok, true);
  assert.equal(migSame.value.canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(validateSaveEnvelope(migSame.value).ok, true);

  const migV2 = migrateSaveEnvelope(saveV1, {
    currentVersion: 2,
    migrations: { 1: (p) => ({ ...p, migrated: true }) },
  });
  assert.equal(migV2.ok, true);
  assert.equal(migV2.value.stateVersion, 2);
  assert.equal(migV2.value.canonicalBoardId, "system:chip8:cart:beacon");
  assert.deepEqual(migV2.value.payload, { score: 10, migrated: true });
  assert.equal(validateSaveEnvelope(migV2.value).ok, true);

  // Envelopes without canonicalBoardId remain without canonicalBoardId after migration
  const plainV1 = createSaveEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/beacon",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { score: 5 },
  });
  const plainV2 = migrateSaveEnvelope(plainV1, {
    currentVersion: 2,
    migrations: { 1: (p) => p },
  });
  assert.equal(plainV2.ok, true);
  assert.equal(Object.hasOwn(plainV2.value, "canonicalBoardId"), false);

  // 2. upsertPersonalBestRecord defaults omitted record.boardId to env.canonicalBoardId
  const pb0 = createPersonalBestEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/beacon",
    sha256: SHA_A,
    adapter: mockAdapter,
    records: [{ metric: "score", sort: "desc", value: 100, recordedAt: 10 }],
  });
  assert.equal(pb0.canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(pb0.records[0].boardId, "system:chip8:cart:beacon");

  // Upserting a better record without boardId defaults to env.canonicalBoardId
  const up1 = upsertPersonalBestRecord(pb0, {
    metric: "score",
    sort: "desc",
    value: 200,
    recordedAt: 20,
    trust: "self_reported",
  });
  assert.equal(up1.ok, true, `expected omitted boardId upsert to succeed, got ${up1.code}: ${up1.reason}`);
  assert.equal(up1.improved, true);
  assert.equal(up1.envelope.canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(up1.envelope.records.length, 1);
  assert.equal(up1.envelope.records[0].boardId, "system:chip8:cart:beacon");
  assert.equal(up1.envelope.records[0].value, 200);

  // Explicit boardId on upsert still takes precedence over env.canonicalBoardId
  const up2 = upsertPersonalBestRecord(up1.envelope, {
    boardId: "bonus-board",
    metric: "score",
    sort: "desc",
    value: 50,
    recordedAt: 30,
  });
  assert.equal(up2.ok, true);
  assert.equal(up2.envelope.records.length, 2);
  assert.ok(up2.envelope.records.some((r) => r.boardId === "bonus-board" && r.value === 50));

  // Envelope without canonicalBoardId still fails closed when record.boardId is omitted
  const pbNoCanonical = createPersonalBestEnvelope({
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/beacon",
    sha256: SHA_A,
    records: [{ boardId: "main", metric: "score", sort: "desc", value: 100, recordedAt: 10 }],
  });
  const badUp = upsertPersonalBestRecord(pbNoCanonical, {
    metric: "score",
    sort: "desc",
    value: 200,
    recordedAt: 20,
  });
  assert.equal(badUp.ok, false);
  assert.equal(badUp.code, "invalid_board_id");
});


