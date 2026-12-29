// Tier 5 (challenger B) — System adapter robustness: malformed ROMs, hostile arguments,
// null/primitive option bags, lifecycle misuse and corrupted snapshot restore.
// All 20 Epic #31813 cartridge machine profiles, through the public Contract #3 surface only.

import assert from "node:assert/strict";
import test from "node:test";
import { createSeededRng, getRepoRoot, oracleName } from "../helpers/env.mjs";
import {
  ALL_20_SYSTEMS,
  CHIP8_FAMILY_SYSTEMS,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

const root = getRepoRoot();
const NON_CHIP8 = ALL_20_SYSTEMS.filter((id) => !CHIP8_FAMILY_SYSTEMS.includes(id));

function isResult(r) {
  return r !== null && typeof r === "object" && typeof r.ok === "boolean";
}

function mutatedCorpus(pos, rng) {
  const cases = [
    ["empty", new Uint8Array(0)],
    ["one-zero-byte", new Uint8Array([0])],
    ["all-ff-4k", new Uint8Array(4096).fill(0xff)],
    ["all-zero-4k", new Uint8Array(4096)],
  ];
  for (let i = 0; i < 6; i += 1) {
    const n = 1 + Math.floor(rng() * pos.length);
    cases.push([`truncate-${n}`, pos.slice(0, n)]);
  }
  for (let i = 0; i < 12; i += 1) {
    const c = pos.slice();
    for (let k = 0; k <= i; k += 1) c[Math.floor(rng() * c.length)] ^= 1 << Math.floor(rng() * 8);
    cases.push([`bitflip-${i}`, c]);
  }
  for (let i = 0; i < 4; i += 1) {
    const c = new Uint8Array(Math.floor(rng() * 3000));
    for (let k = 0; k < c.length; k += 1) c[k] = Math.floor(rng() * 256);
    cases.push([`random-${i}`, c]);
  }
  const grown = new Uint8Array(pos.length + 64);
  grown.set(pos);
  cases.push(["trailing-garbage", grown]);
  return cases;
}

for (const systemId of ALL_20_SYSTEMS) {
  test(
    oracleName(
      "ORA-ADAPT-CONTRACT3",
      `${systemId}: validate/load never throw on mutated, truncated or random ROMs; verdicts agree; accepted ROMs run bounded frames`,
    ),
    async () => {
      const fixtures = loadSystemFixtures(root, systemId);
      const pos = fixtures.positive[0].bytes;
      const rng = createSeededRng(0xb5 + systemId.length);
      for (const [name, bytes] of mutatedCorpus(pos, rng)) {
        const { adapter } = await loadSystemAdapter(root, systemId);
        const t0 = Date.now();
        let v;
        let l;
        assert.doesNotThrow(() => { v = adapter.validate(bytes); }, `${systemId}/${name} validate`);
        assert.ok(isResult(v), `${systemId}/${name} validate result shape`);
        assert.doesNotThrow(() => { l = adapter.load(bytes, { cartId: `${systemId}/fuzz` }); }, `${systemId}/${name} load`);
        assert.ok(isResult(l), `${systemId}/${name} load result shape`);
        if (!v.ok) assert.equal(l.ok, false, `${systemId}/${name}: load must not accept what validate refused`);
        if (l.ok) {
          for (let f = 0; f < 3; f += 1) {
            let r;
            assert.doesNotThrow(() => { r = adapter.runFrame(); }, `${systemId}/${name} runFrame`);
            assert.ok(isResult(r));
          }
          assert.doesNotThrow(() => adapter.getFrame());
          assert.doesNotThrow(() => adapter.snapshot());
        } else {
          assert.equal(typeof l.code, "string", `${systemId}/${name}: refusal must carry a code`);
        }
        assert.doesNotThrow(() => adapter.getDiagnostics());
        assert.ok(Date.now() - t0 < 5000, `${systemId}/${name} took too long`);
      }
    },
  );

  test(
    oracleName(
      "ORA-ADAPT-CONTRACT3",
      `${systemId}: non-binary ROM inputs (null, strings, arrays, plain objects, wrong-width views) are refused, not thrown`,
    ),
    async () => {
      const { adapter } = await loadSystemAdapter(root, systemId);
      const inputs = [null, undefined, "abc", [1, 2, 3], {}, 42, true, new ArrayBuffer(8), new Uint16Array(8), new Float64Array(2)];
      for (const x of inputs) {
        let v;
        assert.doesNotThrow(() => { v = adapter.validate(x); }, `${systemId} validate(${Object.prototype.toString.call(x)})`);
        assert.ok(isResult(v));
        if (v.ok) continue; // a profile may legitimately accept an ArrayBuffer/view; load must then also work
        let l;
        assert.doesNotThrow(() => { l = adapter.load(x, { cartId: `${systemId}/x` }); });
        assert.equal(l.ok, false);
      }
    },
  );
}

for (const systemId of NON_CHIP8) {
  test(
    oracleName(
      "ORA-ADAPT-CONTRACT3",
      `${systemId}: null / primitive option bags (setInput, load meta, resetSameRom) are tolerated like undefined`,
    ),
    async () => {
      const pos = loadSystemFixtures(root, systemId).positive[0].bytes;
      for (const bag of [null, 0, "", "str", false, 7, []]) {
        const { adapter } = await loadSystemAdapter(root, systemId);
        let l;
        assert.doesNotThrow(() => { l = adapter.load(pos, bag); }, `${systemId} load(bytes, ${JSON.stringify(bag)})`);
        assert.equal(l.ok, true, `${systemId}: positive fixture must load with option bag ${JSON.stringify(bag)}`);
        assert.doesNotThrow(() => adapter.setInput(bag), `${systemId} setInput(${JSON.stringify(bag)})`);
        assert.doesNotThrow(() => adapter.resetSameRom(bag), `${systemId} resetSameRom(${JSON.stringify(bag)})`);
        assert.doesNotThrow(() => adapter.runFrame());
        assert.doesNotThrow(() => adapter.getDiagnostics());
      }
    },
  );

  test(
    oracleName(
      "ORA-ADAPT-CONTRACT3",
      `${systemId}: every method survives hostile scalar/object arguments before and after load, and the adapter still runs`,
    ),
    async () => {
      const pos = loadSystemFixtures(root, systemId).positive[0].bytes;
      const junk = [undefined, null, NaN, Infinity, -1, 2 ** 53, "", "x".repeat(70000), {}, [], () => 1, Symbol("s"), 1n, { __proto__: { a: 1 } }];
      const methods = [
        "setInput", "keyDown", "keyUp", "sendText", "tickTimer", "restore", "step",
        "load", "validate", "runFrame", "getFrame", "pause", "resume", "resetSameRom", "eject", "snapshot",
      ];
      for (const m of methods) {
        for (const loaded of [false, true]) {
          for (const j of junk) {
            const { adapter } = await loadSystemAdapter(root, systemId);
            if (loaded) assert.equal(adapter.load(pos, { cartId: `${systemId}/p` }).ok, true);
            const t0 = Date.now();
            assert.doesNotThrow(
              () => adapter[m](j, j),
              `${systemId}.${m}(${typeof j}) loaded=${loaded}`,
            );
            assert.ok(Date.now() - t0 < 3000, `${systemId}.${m} too slow`);
            assert.doesNotThrow(() => adapter.getDiagnostics());
            if (loaded) assert.doesNotThrow(() => adapter.runFrame(), `${systemId}: runFrame after ${m}(${typeof j})`);
          }
        }
      }
    },
  );

  test(
    oracleName(
      "ORA-ADAPT-CONTRACT3",
      `${systemId}: lifecycle misuse (run before load, double load, use after eject, double eject, pause/resume spam) stays fail-closed`,
    ),
    async () => {
      const pos = loadSystemFixtures(root, systemId).positive[0].bytes;
      const { adapter } = await loadSystemAdapter(root, systemId);
      for (const call of [() => adapter.runFrame(), () => adapter.step(), () => adapter.snapshot(), () => adapter.resetSameRom()]) {
        let r;
        assert.doesNotThrow(() => { r = call(); });
        if (r && typeof r === "object" && "ok" in r) assert.equal(r.ok, false, `${systemId}: op before load must not succeed`);
      }
      assert.equal(adapter.load(pos, { cartId: `${systemId}/a` }).ok, true);
      assert.equal(adapter.load(pos, { cartId: `${systemId}/b` }).ok, true, "reload over a loaded cart");
      for (let i = 0; i < 20; i += 1) {
        adapter.pause();
        adapter.pause();
        adapter.resume();
      }
      assert.doesNotThrow(() => adapter.runFrame());
      assert.doesNotThrow(() => adapter.eject());
      assert.doesNotThrow(() => adapter.eject());
      const after = adapter.runFrame();
      if (after && typeof after === "object" && "ok" in after) assert.equal(after.ok, false, `${systemId}: runFrame after eject must refuse`);
      const snapAfter = adapter.snapshot();
      if (snapAfter && typeof snapAfter === "object" && "ok" in snapAfter) assert.equal(snapAfter.ok, false);
      // Adapter is reusable after eject.
      assert.equal(adapter.load(pos, { cartId: `${systemId}/c` }).ok, true);
      assert.equal(adapter.runFrame().ok, true);
    },
  );

  test(
    oracleName(
      "ORA-SAV-CONTRACT4",
      `${systemId}: restore() of corrupted/mismatched snapshots never throws and a refusal leaves adapter state untouched`,
    ),
    async () => {
      const pos = loadSystemFixtures(root, systemId).positive[0].bytes;
      const { adapter } = await loadSystemAdapter(root, systemId);
      assert.equal(adapter.load(pos, { cartId: `${systemId}/s` }).ok, true);
      for (let i = 0; i < 5; i += 1) adapter.runFrame();
      const wrapped = adapter.snapshot();
      assert.equal(wrapped.ok, true);
      const snap = wrapped.envelope;
      assert.equal(snap.schema, "id.vm-save/v1");
      const stateOf = () => JSON.stringify(adapter.snapshot());
      const baseline = stateOf();
      const rng = createSeededRng(0x51ab + systemId.length);

      // Structural tampering with identity fields must always be refused.
      for (const [field, value] of [
        ["schema", "id.vm-save/v2"],
        ["systemId", "nes-not-me"],
        ["systemId", systemId === "nes" ? "gb" : "nes"],
        ["sha256", "0".repeat(64)],
        ["sha256", "zz"],
        ["stateVersion", 9999],
        ["stateVersion", -1],
        ["payload", null],
        ["payload", "garbage"],
      ]) {
        const bad = structuredClone(snap);
        bad[field] = value;
        let r;
        assert.doesNotThrow(() => { r = adapter.restore(bad); }, `${systemId} restore tamper ${field}`);
        assert.equal(r.ok, false, `${systemId}: tampered ${field}=${String(value)} must be refused`);
        assert.equal(stateOf(), baseline, `${systemId}: refused restore (${field}) mutated adapter state`);
      }
      for (const x of [null, undefined, 5, "x", [], {}, new Uint8Array(4)]) {
        let r;
        assert.doesNotThrow(() => { r = adapter.restore(x); });
        assert.equal(r.ok, false);
        assert.equal(stateOf(), baseline);
      }

      // Random leaf mutations of the payload: no throw, no corruption on refusal, still runnable.
      for (let i = 0; i < 40; i += 1) {
        const c = structuredClone(snap);
        const slots = [];
        (function walk(o) {
          if (o && typeof o === "object" && !ArrayBuffer.isView(o)) {
            for (const k of Object.keys(o)) {
              slots.push([o, k]);
              walk(o[k]);
            }
          }
        })(c.payload);
        if (!slots.length) break;
        const [obj, key] = slots[Math.floor(rng() * slots.length)];
        const choices = [null, undefined, -1, 2 ** 40, "x", {}, [], NaN, true];
        const v = obj[key];
        obj[key] = typeof v === "number" && rng() < 0.5 ? v ^ (1 << Math.floor(rng() * 30)) : choices[Math.floor(rng() * choices.length)];
        const before = stateOf();
        let r;
        assert.doesNotThrow(() => { r = adapter.restore(c); }, `${systemId} restore mutate ${key}`);
        assert.ok(isResult(r));
        if (!r.ok) assert.equal(stateOf(), before, `${systemId}: refused restore (payload key ${key}) mutated state`);
        assert.doesNotThrow(() => adapter.runFrame(), `${systemId}: runFrame after restore of mutated ${key}`);
        assert.doesNotThrow(() => adapter.getDiagnostics());
        assert.equal(adapter.restore(snap).ok, true, `${systemId}: pristine snapshot must restore again`);
      }
    },
  );
}
