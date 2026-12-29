// Tier 5 (challenger B) — Save envelope id.vm-save/v1 adversarial hardening:
// corruption, hostile payloads, migration abuse, store isolation, key stability.

import assert from "node:assert/strict";
import test from "node:test";
import { createSeededRng, importRepoModule, oracleName } from "../helpers/env.mjs";

const SHA_A = "a".repeat(64);
const SHA_B = "b".repeat(64);
const MOD = "pkgs/id-explorer/platforms/save-envelope.mjs";

function base(over = {}) {
  return {
    schema: "id.vm-save/v1",
    systemId: "chip8",
    profileId: "chip8",
    cartId: "chip8/x",
    sha256: SHA_A,
    stateVersion: 1,
    payload: { a: 1, nested: { b: [1, 2, 3] } },
    ...over,
  };
}

test(
  oracleName("ORA-SAV-CONTRACT4", "golden save key format id:vm:v1:<system>:<profile>:<sha> is byte-stable"),
  async () => {
    const { buildSaveKey, SAVE_SCHEMA } = await importRepoModule(MOD);
    assert.equal(SAVE_SCHEMA, "id.vm-save/v1");
    assert.equal(
      buildSaveKey("makecode-arcade", "makecode-arcade", SHA_A),
      `id:vm:v1:makecode-arcade:makecode-arcade:${SHA_A}`,
    );
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "buildSaveKey refuses colon/newline/path/proto/case/short-digest injection"),
  async () => {
    const { buildSaveKey } = await importRepoModule(MOD);
    const badIds = ["chip8:x", "chip8\n", "a/b", "../x", "", "CHIP8", "__proto__ ", " chip8", "chip8\0", "a:b:c", 5, null, undefined, {}];
    for (const bad of badIds) {
      assert.throws(() => buildSaveKey(bad, "p", SHA_A), `systemId ${String(bad)}`);
      assert.throws(() => buildSaveKey("s", bad, SHA_A), `profileId ${String(bad)}`);
    }
    const badDigests = [SHA_A.toUpperCase(), SHA_A + "\n", SHA_A.slice(1), SHA_A + "a", "g".repeat(64), "", null, 5, `${SHA_A}:x`];
    for (const bad of badDigests) assert.throws(() => buildSaveKey("s", "p", bad), `digest ${String(bad)}`);
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "validateSaveEnvelope rejects every malformed top-level field and never throws (seeded mutation PBT)"),
  async () => {
    const { validateSaveEnvelope } = await importRepoModule(MOD);
    assert.equal(validateSaveEnvelope(base()).ok, true);
    const rng = createSeededRng(0x5a5e);
    const junk = [undefined, null, NaN, Infinity, -1, 1.5, 2 ** 53, "", " ", "X!", {}, [], true, () => 1, Symbol("s"), 1n];
    const fields = ["schema", "systemId", "profileId", "cartId", "sha256", "stateVersion"];
    for (let i = 0; i < 400; i += 1) {
      const env = base();
      const f = fields[Math.floor(rng() * fields.length)];
      const j = junk[Math.floor(rng() * junk.length)];
      if (f === "cartId" && typeof j === "string" && j.trim()) continue; // any non-blank string is a legal cartId
      env[f] = j;
      let res;
      assert.doesNotThrow(() => {
        res = validateSaveEnvelope(env);
      }, `${f}=${String(typeof j)}`);
      assert.equal(res.ok, false, `field ${f} junk ${typeof j}/${String(j?.toString?.() ?? j)} must be rejected`);
      assert.equal(typeof res.code, "string");
      assert.equal(typeof res.reason, "string");
    }
    for (const f of fields) {
      const env = base();
      delete env[f];
      assert.equal(validateSaveEnvelope(env).ok, false, `missing ${f}`);
    }
    const noPayload = base();
    delete noPayload.payload;
    assert.equal(validateSaveEnvelope(noPayload).code, "missing_payload");
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "non-object envelopes (null, primitives, arrays, typed arrays, hostile proxies) fail closed without throwing"),
  async () => {
    const { validateSaveEnvelope, migrateSaveEnvelope, createMemorySaveStore } = await importRepoModule(MOD);
    const hostile = new Proxy({}, { get() { throw new Error("trap"); }, ownKeys() { throw new Error("trap"); }, getPrototypeOf() { throw new Error("trap"); } });
    const getterBomb = { get schema() { throw new Error("getter"); } };
    const inputs = [null, undefined, 0, "", "id.vm-save/v1", [], [base()], new Uint8Array(8), new Map(), hostile, getterBomb, () => base()];
    const store = createMemorySaveStore();
    for (const x of inputs) {
      let v;
      assert.doesNotThrow(() => { v = validateSaveEnvelope(x); });
      assert.equal(v.ok, false);
      assert.doesNotThrow(() => { v = migrateSaveEnvelope(x, { currentVersion: 2 }); });
      assert.equal(v.ok, false);
      assert.doesNotThrow(() => { v = store.put(x); });
      assert.equal(v.ok, false);
    }
    assert.equal(store.size(), 0);
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "prototype-pollution keys at any depth are refused and Object.prototype stays clean"),
  async () => {
    const { validateSaveEnvelope } = await importRepoModule(MOD);
    for (const frag of ['"__proto__":{"polluted":1}', '"constructor":{"prototype":{"polluted":1}}', '"prototype":{"polluted":1}']) {
      const json = `{"schema":"id.vm-save/v1","systemId":"chip8","profileId":"chip8","cartId":"c","sha256":"${SHA_A}","stateVersion":1,"payload":{"deep":[{"x":{${frag}}}]}}`;
      const res = validateSaveEnvelope(JSON.parse(json));
      // Either refused outright or sanitized — but never pollutes.
      assert.equal(({}).polluted, undefined, `Object.prototype polluted by ${frag}`);
      if (frag.startsWith('"__proto__"')) assert.equal(res.ok, false);
      if (res.ok) {
        assert.equal(Object.getPrototypeOf(res.value.payload.deep[0].x), Object.prototype);
        assert.equal(res.value.payload.deep[0].x.polluted, undefined);
      }
    }
    const topProto = JSON.parse(
      `{"__proto__":{"systemId":"evil"},"schema":"id.vm-save/v1","systemId":"chip8","profileId":"chip8","cartId":"c","sha256":"${SHA_A}","stateVersion":1,"payload":1}`,
    );
    assert.equal(validateSaveEnvelope(topProto).ok, false);
    // Inherited (non-own) identity fields must not satisfy validation.
    const inherited = Object.create(base());
    assert.equal(validateSaveEnvelope(inherited).ok, false);
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "payload complexity bombs (deep, wide, circular, shared-DAG, huge typed array) are bounded and refused"),
  async () => {
    const { validateSaveEnvelope, createSaveEnvelope } = await importRepoModule(MOD);
    let deep = {};
    let cur = deep;
    for (let i = 0; i < 200000; i += 1) {
      cur.n = {};
      cur = cur.n;
    }
    const t0 = Date.now();
    assert.equal(validateSaveEnvelope(base({ payload: deep })).code, "payload_too_complex");
    assert.equal(validateSaveEnvelope(base({ payload: new Array(2_000_000).fill(0) })).code, "payload_too_complex");
    const cyc = { a: [] };
    cyc.a.push(cyc);
    assert.equal(validateSaveEnvelope(base({ payload: cyc })).code, "circular_payload");
    // exponential DAG: 2^40 paths but only 40 distinct nodes — must terminate quickly with a bounded verdict.
    let dag = { leaf: 1 };
    for (let i = 0; i < 40; i += 1) dag = { l: dag, r: dag };
    const dagRes = validateSaveEnvelope(base({ payload: dag }));
    assert.equal(dagRes.ok, false);
    assert.ok(Date.now() - t0 < 10_000, "complexity bombs must be refused in bounded time");
    assert.throws(() => createSaveEnvelope({ systemId: "chip8", profileId: "chip8", cartId: "c", sha256: SHA_A, payload: cyc }));
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "validated envelopes are deep-frozen snapshots decoupled from caller mutation (TOCTOU)"),
  async () => {
    const { validateSaveEnvelope, createSaveEnvelope } = await importRepoModule(MOD);
    const src = base();
    const res = validateSaveEnvelope(src);
    assert.equal(res.ok, true);
    src.payload.a = 999;
    src.payload.nested.b.push(4);
    assert.equal(res.value.payload.a, 1);
    assert.deepEqual([...res.value.payload.nested.b], [1, 2, 3]);
    assert.ok(Object.isFrozen(res.value));
    assert.ok(Object.isFrozen(res.value.payload.nested.b));
    assert.throws(() => {
      "use strict";
      res.value.payload.a = 2;
    }, TypeError);
    const created = createSaveEnvelope({ systemId: "nes", profileId: "nes", cartId: "nes/x", sha256: SHA_B, payload: { k: new Uint8Array([1, 2, 3]) } });
    assert.ok(Object.isFrozen(created));

    // A getter that changes its answer between reads must not split-brain the verdict.
    let reads = 0;
    const flip = {
      ...base(),
      get systemId() {
        reads += 1;
        return reads === 1 ? "chip8" : "../../evil";
      },
    };
    const v = validateSaveEnvelope(flip);
    if (v.ok) assert.equal(v.value.systemId, "chip8");
    assert.ok(reads <= 1, "systemId getter must be read at most once");
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "expected-identity mismatches are classified precisely and non-destructively"),
  async () => {
    const { validateSaveEnvelope } = await importRepoModule(MOD);
    const env = base();
    const frozen = JSON.stringify(env);
    assert.equal(validateSaveEnvelope(env, { systemId: "nes" }).code, "system_mismatch");
    assert.equal(validateSaveEnvelope(env, { profileId: "superchip" }).code, "profile_mismatch");
    assert.equal(validateSaveEnvelope(env, { sha256: SHA_B }).code, "digest_mismatch");
    assert.equal(validateSaveEnvelope(env, { cartId: "chip8/other" }).code, "cart_mismatch");
    assert.equal(validateSaveEnvelope(env, { systemId: "chip8", profileId: "chip8", sha256: SHA_A, cartId: "chip8/x" }).ok, true);
    for (const exp of [null, undefined, 5, "x", [], {}]) {
      assert.doesNotThrow(() => validateSaveEnvelope(env, exp));
    }
    assert.equal(JSON.stringify(env), frozen, "input envelope must not be mutated");
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "migration: future/negative/garbage target versions, missing steps, throwing/bogus steps never mutate input"),
  async () => {
    const { migrateSaveEnvelope } = await importRepoModule(MOD);
    const env = base({ stateVersion: 2 });
    const before = JSON.stringify(env);
    assert.equal(migrateSaveEnvelope(env, { currentVersion: 1 }).code, "future_state_version");
    for (const cv of [-1, 1.5, NaN, Infinity, "2", null, undefined, 2 ** 53, {}, []]) {
      const r = migrateSaveEnvelope(env, { currentVersion: cv });
      assert.equal(r.ok, false, `currentVersion ${String(cv)}`);
      assert.equal(r.code, "invalid_target_version");
    }
    for (const opts of [null, undefined, 5, "x", [], new Uint8Array(1)]) {
      assert.equal(migrateSaveEnvelope(env, opts).ok, false);
    }
    // Same version is an identity migration.
    const same = migrateSaveEnvelope(env, { currentVersion: 2 });
    assert.equal(same.ok, true);
    assert.deepEqual(same.value.payload, env.payload);
    assert.equal(migrateSaveEnvelope(env, { currentVersion: 3 }).code, "missing_migration");
    assert.equal(
      migrateSaveEnvelope(env, { currentVersion: 3, migrations: { 2: () => { throw new Error("boom"); } } }).code,
      "migration_failed",
    );
    assert.equal(
      migrateSaveEnvelope(env, { currentVersion: 3, migrations: { 2: () => { throw new RangeError("deep"); } } }).code,
      "payload_too_complex",
    );
    assert.equal(
      migrateSaveEnvelope(env, { currentVersion: 3, migrations: { 2: () => () => 1 } }).ok,
      false,
      "migration returning a function must be refused",
    );
    const cyc = {};
    cyc.self = cyc;
    assert.equal(migrateSaveEnvelope(env, { currentVersion: 3, migrations: { 2: () => cyc } }).ok, false);
    // Inherited / prototype-chain handlers must not count as defined migrations.
    const inheritedMigs = Object.create({ 2: () => ({}) });
    assert.equal(migrateSaveEnvelope(env, { currentVersion: 3, migrations: inheritedMigs }).code, "missing_migration");
    // Migration that mutates its argument cannot corrupt the original envelope.
    const mutating = migrateSaveEnvelope(env, {
      currentVersion: 3,
      migrations: { 2: (p) => { p.a = "mutated"; return p; } },
    });
    assert.equal(mutating.ok, true);
    assert.equal(mutating.value.stateVersion, 3);
    assert.equal(env.payload.a, 1);
    assert.equal(JSON.stringify(env), before);
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "chained migration v0 -> v5 applies each step exactly once in order and a mid-chain failure preserves the original"),
  async () => {
    const { migrateSaveEnvelope } = await importRepoModule(MOD);
    const env = base({ stateVersion: 0, payload: { trail: [] } });
    const calls = [];
    const migrations = {};
    for (let v = 0; v < 5; v += 1) {
      migrations[v] = (p) => {
        calls.push(v);
        return { trail: [...p.trail, v] };
      };
    }
    const ok = migrateSaveEnvelope(env, { currentVersion: 5, migrations });
    assert.equal(ok.ok, true);
    assert.deepEqual(calls, [0, 1, 2, 3, 4]);
    assert.deepEqual([...ok.value.payload.trail], [0, 1, 2, 3, 4]);
    assert.equal(ok.value.stateVersion, 5);
    assert.deepEqual(env.payload.trail, []);

    const broken = { ...migrations, 3: () => { throw new Error("step 3 failed"); } };
    const bad = migrateSaveEnvelope(env, { currentVersion: 5, migrations: broken });
    assert.equal(bad.ok, false);
    assert.equal(bad.code, "migration_failed");
    assert.deepEqual(env.payload.trail, []);
    assert.equal(env.stateVersion, 0);
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "memory store: bounded, isolated per (system,profile,sha), overwrite-in-place at capacity, refusals never clobber"),
  async () => {
    const { createMemorySaveStore, createSaveEnvelope } = await importRepoModule(MOD);
    for (const bad of [0, -1, 1.5, NaN, "3", Infinity]) {
      assert.throws(() => createMemorySaveStore({ maxEntries: bad }), `maxEntries ${String(bad)}`);
    }
    const store = createMemorySaveStore({ maxEntries: 2 });
    const e1 = createSaveEnvelope({ systemId: "chip8", profileId: "chip8", cartId: "c1", sha256: SHA_A, payload: { n: 1 } });
    const e2 = createSaveEnvelope({ systemId: "nes", profileId: "nes", cartId: "c2", sha256: SHA_A, payload: { n: 2 } });
    const e3 = createSaveEnvelope({ systemId: "gb", profileId: "gb", cartId: "c3", sha256: SHA_A, payload: { n: 3 } });
    assert.equal(store.put(e1).ok, true);
    assert.equal(store.put(e2).ok, true);
    assert.equal(store.put(e3).code, "store_full");
    assert.equal(store.size(), 2);
    assert.equal(store.get("gb", "gb", SHA_A), null);
    // Same system, same sha, different profile is a different key.
    assert.equal(store.get("chip8", "superchip", SHA_A), null);
    assert.equal(store.get("chip8", "chip8", SHA_B), null);
    // Overwrite at capacity succeeds.
    const e1b = createSaveEnvelope({ systemId: "chip8", profileId: "chip8", cartId: "c1", sha256: SHA_A, payload: { n: 11 } });
    assert.equal(store.put(e1b).ok, true);
    assert.equal(store.get("chip8", "chip8", SHA_A).payload.n, 11);
    // A refused put leaves prior saves intact.
    assert.equal(store.put({ ...e1b, schema: "id.vm-save/v2", payload: { n: 666 } }).ok, false);
    assert.equal(store.put({ ...e1b, sha256: "zz" }).ok, false);
    assert.equal(store.get("chip8", "chip8", SHA_A).payload.n, 11);
    // Mutating a returned value can't change the stored save.
    const got = store.get("chip8", "chip8", SHA_A);
    assert.throws(() => { "use strict"; got.payload.n = 0; }, TypeError);
    assert.equal(store.get("chip8", "chip8", SHA_A).payload.n, 11);
    assert.equal(store.delete("chip8", "chip8", SHA_A), true);
    assert.equal(store.delete("chip8", "chip8", SHA_A), false);
    assert.deepEqual([...store.keys()], [`id:vm:v1:nes:nes:${SHA_A}`]);
    assert.ok(Object.isFrozen(store));
  },
);

test(
  oracleName("ORA-SAV-CONTRACT4", "random store op sequences match a reference Map model (model-based test)"),
  async () => {
    const { createMemorySaveStore, createSaveEnvelope } = await importRepoModule(MOD);
    const rng = createSeededRng(0xb0b);
    const systems = ["chip8", "nes", "gb", "gba"];
    const shas = [SHA_A, SHA_B];
    const cap = 5;
    const store = createMemorySaveStore({ maxEntries: cap });
    const model = new Map();
    for (let i = 0; i < 600; i += 1) {
      const sys = systems[Math.floor(rng() * systems.length)];
      const sha = shas[Math.floor(rng() * shas.length)];
      const key = `id:vm:v1:${sys}:${sys}:${sha}`;
      const op = rng();
      if (op < 0.5) {
        const val = Math.floor(rng() * 1000);
        const env = createSaveEnvelope({ systemId: sys, profileId: sys, cartId: `${sys}/c`, sha256: sha, payload: { val } });
        const res = store.put(env);
        if (!model.has(key) && model.size >= cap) {
          assert.equal(res.code, "store_full");
        } else {
          assert.equal(res.ok, true);
          model.set(key, val);
        }
      } else if (op < 0.75) {
        assert.equal(store.delete(sys, sys, sha), model.delete(key));
      } else {
        const got = store.get(sys, sys, sha);
        if (model.has(key)) assert.equal(got.payload.val, model.get(key));
        else assert.equal(got, null);
      }
      assert.equal(store.size(), model.size);
      assert.deepEqual([...store.keys()], [...model.keys()].sort());
    }
  },
);
