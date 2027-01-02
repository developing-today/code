import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { sha256Hex } from "../sha256.mjs";
import {
  VM_WATCH_SCHEMA,
  MAX_CLONE_NODES,
  validateSafeRegex,
  decodeBinaryScalar,
  evaluateWatchExpr,
  inspectVmDomain,
  computeDescriptorSha256,
  validateWatchDescriptor,
  resolveWatchDescriptor,
  findWatchDescriptor,
  listWatchPatterns,
  listWatchDescriptors,
  createWatchEvaluator,
} from "../vm-watch.mjs";
import { BUILTIN_WATCH_PATTERNS, BUILTIN_WATCH_DESCRIPTORS } from "../ram-watch/index.mjs";
import { createRecordedAdapter } from "../vm-replay.mjs";
import { defaultRegistry } from "../system-registry.mjs";

import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createMicrow8Adapter } from "../adapters/microw8.mjs";
import { createChip8Adapter } from "../adapters/chip8.mjs";
import { createPico8Adapter } from "../adapters/pico8.mjs";
import { createTic80Adapter } from "../adapters/tic80.mjs";
import { createLiko12Adapter } from "../adapters/liko12.mjs";
import { createPyxelAdapter } from "../adapters/pyxel.mjs";
import { createLowresNxAdapter } from "../adapters/lowres-nx.mjs";
import { createUxnAdapter } from "../adapters/uxn.mjs";
import { createVircon32Adapter } from "../adapters/vircon32.mjs";
import { createZztAdapter } from "../adapters/zzt.mjs";
import { createMakeCodeArcadeAdapter } from "../adapters/makecode-arcade.mjs";
import { createZmachineAdapter } from "../adapters/zmachine.mjs";
import { createGlulxAdapter } from "../adapters/glulx.mjs";
import { createNesAdapter } from "../adapters/nes.mjs";
import { createGbAdapter, createGbcAdapter } from "../adapters/gb.mjs";
import { createGbaAdapter } from "../adapters/gba.mjs";
import { createDosAdapter } from "../adapters/dos.mjs";
import { createSnesAdapter } from "../adapters/snes.mjs";
import { createGenesisAdapter } from "../adapters/genesis.mjs";
import { createPsxAdapter } from "../adapters/psx.mjs";
import { createN64Adapter } from "../adapters/n64.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const PLATFORMS_DIR = path.resolve(__dirname, "..");
const FIXTURES_DIR = path.resolve(__dirname, "../fixtures");

function loadMod(relPath) {
  return new WebAssembly.Module(fs.readFileSync(path.join(FIXTURES_DIR, relPath)));
}

test("Contract #1 registry integrity: all built-in patterns & descriptors validate, resolve uniquely, and obey workerd portability (oracle: vm-watch.mjs)", () => {
  const patterns = listWatchPatterns();
  const descriptors = listWatchDescriptors();
  assert.equal(patterns.length, 16);
  assert.ok(descriptors.length >= 1000, `expected >= 1000 verified descriptors, got ${descriptors.length}`);

  const seenIds = new Set();
  const seenSystemSha = new Set();
  const seenSystemCartId = new Set();
  for (const p of BUILTIN_WATCH_PATTERNS) {
    assert.equal(validateWatchDescriptor(p).ok, true, `pattern ${p.descriptorId} invalid`);
    const resolved = resolveWatchDescriptor(p);
    assert.match(resolved.descriptorSha256, /^[0-9a-f]{64}$/);
    assert.equal(seenIds.has(resolved.descriptorId), false);
    seenIds.add(resolved.descriptorId);
  }
  for (const d of BUILTIN_WATCH_DESCRIPTORS) {
    assert.equal(validateWatchDescriptor(d).ok, true, `descriptor ${d.descriptorId} invalid`);
    const resolved = resolveWatchDescriptor(d);
    assert.match(resolved.descriptorSha256, /^[0-9a-f]{64}$/);
    assert.equal(seenIds.has(resolved.descriptorId), false, `duplicate descriptorId ${resolved.descriptorId}`);
    seenIds.add(resolved.descriptorId);
    if (resolved.cartridgeSha256) {
      const pair = `${resolved.systemId}:${resolved.cartridgeSha256}`;
      assert.equal(seenSystemSha.has(pair), false, `duplicate (systemId, sha256) ${pair}`);
      seenSystemSha.add(pair);
    }
    if (resolved.cartridgeId) {
      const cidPair = `${resolved.systemId}:${resolved.cartridgeId}`;
      assert.equal(seenSystemCartId.has(cidPair), false, `duplicate (systemId, cartridgeId) ${cidPair}`);
      seenSystemCartId.add(cidPair);
    }
  }

  // Lookup precedence: exact SHA > cartId > autoMatchSystem > null
  const zztAuto = findWatchDescriptor({ systemId: "zzt", cartridgeSha256: "f".repeat(64) });
  assert.equal(zztAuto?.descriptorId, "pattern:zzt-world-standard");
  assert.equal(zztAuto?.matchTier, "system-convention");
  const mkcdAuto = findWatchDescriptor({ systemId: "makecode-arcade", cartridgeSha256: "f".repeat(64) });
  assert.equal(mkcdAuto?.descriptorId, "pattern:makecode-info-score");
  assert.equal(mkcdAuto?.matchTier, "system-convention");
  const nesMiss = findWatchDescriptor({ systemId: "nes", cartridgeSha256: "f".repeat(64) });
  assert.equal(nesMiss, null);

  // Workers / workerd static portability gate: zero node:* imports, zero eval/Function
  const portableFiles = [
    path.join(PLATFORMS_DIR, "vm-watch.mjs"),
    path.join(PLATFORMS_DIR, "vm-replay.mjs"),
    path.join(PLATFORMS_DIR, "vm-telemetry.mjs"),
    path.join(PLATFORMS_DIR, "ram-watch/index.mjs"),
    path.join(PLATFORMS_DIR, "ram-watch/patterns.mjs"),
    path.join(PLATFORMS_DIR, "ram-watch/descriptors-fixtures.mjs"),
    path.join(PLATFORMS_DIR, "ram-watch/descriptors-vendored.mjs"),
    path.join(PLATFORMS_DIR, "ram-watch/descriptors-vendored-generated.mjs"),
  ];
  for (const fp of portableFiles) {
    const src = fs.readFileSync(fp, "utf8");
    assert.equal(
      /(?:from\s+["']node:|import\s*\(\s*["']node:|require\s*\(\s*["']node:)/.test(src),
      false,
      `${path.basename(fp)} must not import node:*`,
    );
    assert.equal(/\beval\s*\(/.test(src), false, `${path.basename(fp)} must not use eval()`);
    assert.equal(/\bnew\s+Function\s*\(/.test(src), false, `${path.basename(fp)} must not use new Function()`);
  }
});

test("Binary scalar decoders (14 types) + strict fail-closed BCD decoders (4 types) (oracle: IEEE 754 & BCD spec)", () => {
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff]), { type: "u8" }).value, 255);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff]), { type: "i8" }).value, -1);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x34, 0x12]), { type: "u16le" }).value, 0x1234);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x12, 0x34]), { type: "u16be" }).value, 0x1234);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xfe, 0xff]), { type: "i16le" }).value, -2);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff, 0xfe]), { type: "i16be" }).value, -2);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x78, 0x56, 0x34, 0x12]), { type: "u32le" }).value, 0x12345678);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x12, 0x34, 0x56, 0x78]), { type: "u32be" }).value, 0x12345678);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xfc, 0xff, 0xff, 0xff]), { type: "i32le" }).value, -4);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff, 0xff, 0xff, 0xfc]), { type: "i32be" }).value, -4);

  const f32 = new Uint8Array(4);
  new DataView(f32.buffer).setFloat32(0, 12.5, true);
  assert.equal(decodeBinaryScalar(f32, { type: "f32le" }).value, 12.5);

  const f32Nan = new Uint8Array(4);
  new DataView(f32Nan.buffer).setFloat32(0, Number.NaN, true);
  assert.equal(decodeBinaryScalar(f32Nan, { type: "f32le" }).ok, false);

  const f64 = new Uint8Array(8);
  new DataView(f64.buffer).setFloat64(0, 123456.25, true);
  assert.equal(decodeBinaryScalar(f64, { type: "f64le" }).value, 123456.25);

  assert.equal(decodeBinaryScalar(new Uint8Array([0b0010_0000]), { type: "bit", bitIndex: 5 }).value, 1);
  assert.equal(decodeBinaryScalar(new Uint8Array([0b0010_0000]), { type: "bit", bitIndex: 4 }).value, 0);
  assert.equal(decodeBinaryScalar(new Uint8Array([0b1101_0110]), { type: "bitmask", width: 1, mask: 0x3c, shift: 2 }).value, 5);

  // BCD packed & unpacked valid + invalid fail-closed
  assert.equal(decodeBinaryScalar(new Uint8Array([0x12, 0x34, 0x56]), { type: "bcd_packed_be", bytes: 3 }).value, 123456);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x56, 0x34, 0x12]), { type: "bcd_packed_le", bytes: 3 }).value, 123456);
  assert.equal(decodeBinaryScalar(new Uint8Array([0x1a, 0x34]), { type: "bcd_packed_be", bytes: 2 }).ok, false);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff, 0x00]), { type: "bcd_packed_le", bytes: 2 }).ok, false);

  assert.equal(decodeBinaryScalar(new Uint8Array([4, 2, 7]), { type: "bcd_unpacked_be", bytes: 3 }).value, 427);
  assert.equal(decodeBinaryScalar(new Uint8Array([7, 2, 4]), { type: "bcd_unpacked_le", bytes: 3 }).value, 427);
  assert.equal(decodeBinaryScalar(new Uint8Array([4, 10, 7]), { type: "bcd_unpacked_be", bytes: 3 }).ok, false);
  assert.equal(decodeBinaryScalar(new Uint8Array([0xff, 2, 4]), { type: "bcd_unpacked_le", bytes: 3 }).ok, false);
});

test("Pointer chains (depth 1..4 with ptrMask), pure AST, ReDoS rejection, and prototype pollution refusal (oracle: security bounds)", () => {
  // Synthetic 64 KiB RAM with 2-hop masked pointer chain (PSX style: 0x8000_0200 & 0x0000_FFFF -> 0x0200)
  const mem = new Uint8Array(4096);
  const dv = new DataView(mem.buffer);
  dv.setUint32(0x10, 0x80000200, true);
  dv.setUint32(0x208, 0x80000400, true);
  dv.setUint32(0x410, 98765, true);
  // Null pointer at 0x20
  dv.setUint32(0x20, 0, true);

  const mockAdapter = {
    readMemory: (off, len) => mem.slice(off, Math.min(mem.length, off + len)),
  };
  const ptrRes = inspectVmDomain(mockAdapter, {
    domain: "ram",
    ptrChain: [0x10, 0x08, 0x10],
    ptrType: "u32le",
    ptrMask: 0x0000ffff,
    type: "u32le",
  });
  assert.equal(ptrRes.ok, true);
  assert.equal(ptrRes.value, 98765);

  const nullRes = inspectVmDomain(mockAdapter, {
    domain: "ram",
    ptrChain: [0x20, 0x04],
    ptrType: "u32le",
    type: "u32le",
  });
  assert.equal(nullRes.ok, false);
  assert.equal(nullRes.reason, "null_pointer");

  // Depth > 4 rejected by validator
  const tooDeep = validateWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/deep-ptr",
    systemId: "psx",
    fields: { x: { domain: "ram", ptrChain: [0, 4, 4, 4, 4, 4], type: "u32le" } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "x" } }],
  });
  assert.equal(tooDeep.ok, false);

  // Pure AST ops including div-by-zero, clamp, kda, frameTimeMs
  assert.equal(evaluateWatchExpr({ op: "div", left: 10, right: 0, divByZero: -1 }, {}), -1);
  assert.equal(evaluateWatchExpr({ op: "clamp", value: 150, min: 0, max: 100 }, {}), 100);
  assert.equal(evaluateWatchExpr({ op: "kda", kills: 9, deaths: 0, assists: 3 }, {}), 12);
  assert.equal(evaluateWatchExpr({ op: "frameTimeMs", frames: 120, hz: 60 }, {}), 2000);

  // >64 AST nodes rejected
  let huge = 1;
  for (let i = 0; i < 40; i++) huge = { op: "add", args: [huge, 1] };
  const hugeRes = validateWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/huge-ast",
    systemId: "nes",
    fields: { x: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", sort: "desc", value: huge }],
  });
  assert.equal(hugeRes.ok, false);

  // ReDoS regex patterns rejected
  assert.equal(validateSafeRegex("(a+)+$").ok, false);
  assert.equal(validateSafeRegex("(a|aa)+").ok, false);
  assert.equal(validateSafeRegex("([a-z]+)\\1").ok, false);
  assert.equal(validateSafeRegex("(?=abc)abc").ok, false);
  assert.equal(validateSafeRegex("a".repeat(129)).ok, false);
  assert.equal(validateSafeRegex("Score:\\s*([0-9]{1,6})").ok, true);

  // Prototype pollution key rejected
  const protoDesc = JSON.parse(
    `{"schema":"id.vm-watch/v1","descriptorId":"test/proto","systemId":"nes","fields":{"x":{"domain":"ram","addr":0,"type":"u8"}},"boards":[{"boardId":"main","sort":"desc","value":{"ref":"__proto__"}}]}`,
  );
  assert.equal(validateWatchDescriptor(protoDesc).ok, false);
});

test("Lifecycle (startWhen, resetWhen, levelKey, lapKey), racing splits, platformer KDA, and invariants (oracle: Contract #1)", () => {
  // 1. Racing time trial (`pattern:racing-time-trial`)
  const ram = new Uint8Array(64);
  const mockRacer = {
    describe: () => ({ display: { refreshHz: 60 } }),
    readMemory: (off, len) => ram.slice(off, off + len),
  };
  const raceDesc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/racer",
    systemId: "nes",
    extends: "pattern:racing-time-trial",
    params: { lapAddr: 0, lapType: "u8", totalLaps: 3, useFrameTime: true, trackId: "monza" },
  });
  const raceEval = createWatchEvaluator(raceDesc, mockRacer);

  // Title screen (lap=0): startWhen suppresses run start
  ram[0] = 0;
  raceEval.sample(0);
  raceEval.sample(30);
  assert.equal(raceEval.getLiveHud().started, false);

  // Start lap 1 at frame 60, complete lap 1 at frame 180 (2000ms), lap 2 at frame 270 (1500ms)
  ram[0] = 1;
  raceEval.sample(60);
  assert.equal(raceEval.getLiveHud().started, true);
  ram[0] = 2;
  raceEval.sample(180);
  ram[0] = 3;
  raceEval.sample(270);

  const raceFinal = raceEval.finalize();
  assert.equal(raceFinal.valid, true);
  assert.equal(raceFinal.terminal, true);
  const ttBoard = raceFinal.boards.find((b) => b.boardId === "time-trial");
  const lapBoard = raceFinal.boards.find((b) => b.boardId === "best-lap");
  assert.equal(ttBoard.sort, "asc");
  assert.equal(ttBoard.eligible, true);
  assert.equal(lapBoard.value, 1500);
  assert.deepEqual(ttBoard.metrics.splitsMs, [2000, 1500]);

  // 2. Platformer + KDA + level tracking + fail-closed deltaMax violation
  const vars = { score: 0, level: 1, coins: 0, deaths: 0, kills: 0, assists: 0, wins: 0, losses: 0, draws: 0 };
  const mockPlat = {
    describe: () => ({ display: { refreshHz: 60 } }),
    readVariable: (k) => vars[k],
    getVariables: () => ({ ...vars }),
  };
  const platEval = createWatchEvaluator(
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/plat",
      systemId: "pico8",
      extends: "pattern:platformer-kda-combat",
      params: { totalLevels: 2, maxScoreDelta: 500 },
    },
    mockPlat,
  );
  platEval.sample(0);
  vars.score = 200;
  vars.kills = 4;
  vars.assists = 2;
  vars.deaths = 2;
  vars.wins = 1;
  platEval.sample(60);
  vars.level = 2;
  vars.score = 450;
  platEval.sample(120);

  const okFinal = platEval.finalize();
  assert.equal(okFinal.valid, true);
  assert.equal(okFinal.levels.length, 2);
  assert.equal(okFinal.levels[0].levelId, "1");
  assert.equal(okFinal.levels[0].completedFrame, 120);
  assert.equal(okFinal.combat.kda, 3);
  assert.equal(okFinal.boards.find((b) => b.boardId === "speedrun").eligible, true);

  // Trigger deltaMax violation (jump by +9999 > 500) -> fail-closed
  vars.score = 10449;
  platEval.sample(121);
  const badFinal = platEval.finalize();
  assert.equal(badFinal.valid, false);
  assert.ok(badFinal.invariantViolations.some((v) => v.startsWith("deltaMax:score")));
  assert.equal(badFinal.boards.every((b) => b.eligible === false), true);
});

test("All 5 watch domains live against real VM adapters across representative systems (oracle: live adapter execution)", () => {
  // 1. Storage domain: WASM-4 counter-save
  {
    const rom = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
    const adapter = createWasm4Adapter();
    assert.equal(adapter.load(rom).ok, true);
    const desc = findWatchDescriptor({ systemId: "wasm4", cartridgeSha256: sha256Hex(rom) });
    assert.equal(desc?.descriptorId, "wasm4/counter-save");
    const ev = createWatchEvaluator(desc, adapter);
    ev.sample(0);
    adapter.keyDown("z");
    adapter.runFrame();
    ev.sample(1);
    adapter.keyUp("z");
    adapter.runFrame();
    ev.sample(2);
    adapter.keyDown("z");
    adapter.runFrame();
    ev.sample(3);
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.equal(res.boards[0].value, 2);
  }

  // 2. Register domain: ZZT beacon_hall (score 0 -> 35 + board tracking) & MakeCode Arcade & CHIP-8
  {
    const zztRom = fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt"));
    const zztAdapter = createZztAdapter({ coreWasmModule: loadMod("zzt/core/zzt_core.wasm") });
    assert.equal(zztAdapter.load(zztRom).ok, true);
    const zztDesc = findWatchDescriptor({ systemId: "zzt", cartridgeSha256: sha256Hex(zztRom) });
    assert.equal(zztDesc?.descriptorId, "zzt/beacon-hall");
    const ev = createWatchEvaluator(zztDesc, zztAdapter);
    ev.sample(0);
    // Walk right into gems & passage
    zztAdapter.keyDown("ArrowRight");
    for (let i = 1; i <= 10; i++) {
      zztAdapter.runFrame();
      ev.sample(i);
    }
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.ok(res.boards[0].value > 0, `expected ZZT score > 0, got ${res.boards[0].value}`);
  }
  {
    const mkRom = fs.readFileSync(path.join(FIXTURES_DIR, "makecode-arcade/sprite_dash.mkcd"));
    const mkAdapter = createMakeCodeArcadeAdapter({
      coreWasmModule: loadMod("makecode-arcade/core/makecode_arcade_core.wasm"),
    });
    assert.equal(mkAdapter.load(mkRom).ok, true);
    const mkDesc = findWatchDescriptor({ systemId: "makecode-arcade", cartridgeSha256: sha256Hex(mkRom) });
    const ev = createWatchEvaluator(mkDesc, mkAdapter);
    ev.sample(0);
    mkAdapter.keyDown("ArrowRight");
    for (let i = 1; i <= 4; i++) {
      mkAdapter.runFrame();
      ev.sample(i);
    }
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.ok(res.boards[0].value >= 10, `expected MakeCode score >= 10, got ${res.boards[0].value}`);
  }
  {
    const c8Rom = fs.readFileSync(path.join(FIXTURES_DIR, "chip8/beacon.ch8"));
    const c8Adapter = createChip8Adapter({ coreWasmModule: loadMod("chip8/core/chip8_core.wasm") });
    assert.equal(c8Adapter.load(c8Rom).ok, true);
    c8Adapter.resume();
    const c8Desc = findWatchDescriptor({ systemId: "chip8", cartridgeSha256: sha256Hex(c8Rom) });
    const ev = createWatchEvaluator(c8Desc, c8Adapter);
    ev.sample(0);
    c8Adapter.keyDown("5"); // hex key 5 on CHIP-8 keypad
    for (let i = 1; i <= 10; i++) {
      c8Adapter.runFrame();
      ev.sample(i);
    }
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.ok(res.boards[0].value > 0, `expected CHIP-8 V5 > 0, got ${res.boards[0].value}`);
  }

  // 3. RAM domain: MicroW8, Uxn, GB, GBC, DOS, Genesis, PSX, N64, NES, GBA, SNES
  {
    const cases = [
      ["microw8", "microw8/beacon.uw8", () => createMicrow8Adapter(), {}],
      ["uxn", "uxn/beacon.rom", () => createUxnAdapter({ coreWasmModule: loadMod("uxn/core/uxn_core.wasm") }), {}],
      ["gb", "gb/homebrew.gb", () => createGbAdapter({ coreWasmModule: loadMod("gb/core/gb_core.wasm") }), { press: "z" }],
      ["gbc", "gb/homebrew.gbc", () => createGbcAdapter({ coreWasmModule: loadMod("gb/core/gb_core.wasm") }), { press: "z" }],
      ["nes", "nes/homebrew.nes", () => createNesAdapter({ coreWasmModule: loadMod("nes/core/nes_core.wasm") }), { press: "z" }],
      ["gba", "gba/homebrew.gba", () => createGbaAdapter({ coreWasmModule: loadMod("gba/core/gba_core.wasm") }), { press: "z" }],
      ["snes", "snes/homebrew.sfc", () => createSnesAdapter({ coreWasmModule: loadMod("snes/core/snes_core.wasm") }), { press: "z" }],
      ["dos", "dos/homebrew.com", () => createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") }), {}],
      ["genesis", "genesis/homebrew-genesis.gen", () => createGenesisAdapter({ coreWasmModule: loadMod("genesis/core/genesis_core.wasm") }), {}],
      ["psx", "psx/homebrew.exe", () => createPsxAdapter({ coreWasmModule: loadMod("psx/core/psx_core.wasm") }), {}],
      ["n64", "n64/homebrew.z64", () => createN64Adapter({ coreWasmModule: loadMod("n64/core/n64_core.wasm") }), {}],
      ["vircon32", "vircon32/beacon.v32", () => createVircon32Adapter({ coreWasmModule: loadMod("vircon32/core/vircon32_core.wasm") }), {}],
    ];
    for (const [sysId, romRel, makeAdapter, opts] of cases) {
      const rom = fs.readFileSync(path.join(FIXTURES_DIR, romRel));
      const adapter = makeAdapter();
      assert.equal(adapter.load(rom).ok, true, `${sysId} load failed`);
      const desc = findWatchDescriptor({ systemId: sysId, cartridgeSha256: sha256Hex(rom) });
      assert.ok(desc, `missing descriptor for ${sysId}`);
      const ev = createWatchEvaluator(desc, adapter);
      ev.sample(0);
      if (opts.press) adapter.keyDown(opts.press);
      for (let i = 1; i <= 4; i++) {
        adapter.runFrame();
        ev.sample(i);
      }
      const res = ev.finalize();
      assert.equal(res.valid, true, `${sysId} watch invalid: ${res.invariantViolations.join(",")}`);
      assert.ok(res.boards[0].value > 0, `${sysId} expected board value > 0, got ${res.boards[0].value}`);
    }
  }

  // 4. Variable domain: PICO-8, TIC-80, LIKO-12, Pyxel, LowRes NX (via F2 fast readVariable!)
  {
    const fantasyCases = [
      ["pico8", "pico8/beacon.p8", () => createPico8Adapter({ coreWasmModule: loadMod("pico8/core/pico8_core.wasm") }), "pings"],
      ["tic80", "tic80/beacon.tic", () => createTic80Adapter({ coreWasmModule: loadMod("tic80/core/tic80_core.wasm") }), "pings"],
      ["liko12", "liko12/scout.lk12", () => createLiko12Adapter({ coreWasmModule: loadMod("liko12/core/liko12_core.wasm") }), "pings"],
      ["pyxel", "pyxel/beacon.pyxapp", () => createPyxelAdapter({ coreWasmModule: loadMod("pyxel/core/pyxel_core.wasm") }), null],
      ["lowres-nx", "lowres-nx/starbox.nx", () => createLowresNxAdapter({ coreWasmModule: loadMod("lowres-nx/core/lowres_nx_core.wasm") }), "PINGS"],
    ];
    for (const [sysId, romRel, makeAdapter, varName] of fantasyCases) {
      const rom = fs.readFileSync(path.join(FIXTURES_DIR, romRel));
      const adapter = makeAdapter();
      assert.equal(adapter.load(rom).ok, true, `${sysId} load failed`);
      const desc = findWatchDescriptor({ systemId: sysId, cartridgeSha256: sha256Hex(rom) });
      assert.ok(desc, `missing descriptor for ${sysId}`);
      const ev = createWatchEvaluator(desc, adapter);
      ev.sample(0);
      adapter.keyDown("z");
      for (let i = 1; i <= 3; i++) {
        adapter.runFrame();
        ev.sample(i);
      }
      const res = ev.finalize();
      assert.equal(res.valid, true, `${sysId} watch invalid: ${res.invariantViolations.join(",")}`);
      assert.ok(res.boards[0].value > 0, `${sysId} expected counter > 0, got ${res.boards[0].value}`);
      if (varName) {
        const v = adapter.readVariable(varName);
        assert.ok(typeof v === "number" && v > 0, `${sysId} readVariable('${varName}') expected > 0, got ${v}`);
      }
    }
  }

  // 5. Text domain: Z-Machine beacon.z3 & Glulx beacon.ulx
  {
    const zmRom = fs.readFileSync(path.join(FIXTURES_DIR, "zmachine/beacon.z3"));
    const zm = createZmachineAdapter({ coreWasmModule: loadMod("zmachine/core/zmachine_core.wasm") });
    assert.equal(zm.load(zmRom).ok, true);
    const zmDesc = findWatchDescriptor({ systemId: "zmachine", cartridgeSha256: sha256Hex(zmRom) });
    const ev = createWatchEvaluator(zmDesc, zm);
    zm.runFrame();
    ev.sample(1);
    assert.equal(ev.getLiveHud().primaryBoard.value, 0);
    zm.sendText("take");
    zm.runFrame();
    ev.sample(2);
    assert.equal(ev.getLiveHud().primaryBoard.value, 50);
    zm.sendText("go");
    zm.runFrame();
    ev.sample(3);
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.equal(res.terminal, true);
    assert.equal(res.boards[0].value, 100);
  }
  {
    const glRom = fs.readFileSync(path.join(FIXTURES_DIR, "glulx/beacon.ulx"));
    const gl = createGlulxAdapter({ coreWasmModule: loadMod("glulx/core/glulx_core.wasm") });
    assert.equal(gl.load(glRom).ok, true);
    const glDesc = findWatchDescriptor({ systemId: "glulx", cartridgeSha256: sha256Hex(glRom) });
    const ev = createWatchEvaluator(glDesc, gl);
    gl.runFrame();
    ev.sample(1);
    gl.sendText("take");
    gl.runFrame();
    ev.sample(2);
    assert.equal(ev.getLiveHud().primaryBoard.value, 50);
    gl.sendText("go");
    gl.runFrame();
    ev.sample(3);
    const res = ev.finalize();
    assert.equal(res.valid, true);
    assert.equal(res.terminal, true);
    assert.equal(res.boards[0].value, 100);
  }
});

test("F3 hardening: validateSafeRegex rejects exponential/polynomial ReDoS and accepts valid (?:...) & (?<name>...) groups (oracle: F3 regex safety)", () => {
  const mustReject = [
    "((a|a))+$",
    "((a|ab))+$",
    "(([a-z]|[a-z]))+$",
    "((a|a)){1,30}$",
    "(?:a+)+",
    "(?:a|ab)+",
    "(?<x>a|b)+",
    "\\d+\\d+\\d+\\d+!$",
    ".*.*.*!$",
    "\\d+\\d+!$",
    ".*.*!$",
    ".*a.*b!$",
    "a+b*a+!$",
    "a+a{1,64}!$",
    "\\d{1,64}\\d{1,64}\\d{1,64}!$",
    "a?".repeat(11) + "a{11}!$",
    "([0-9]+)([0-9]+)!$",
    "(foo)+(foo)+!$",
    "(a+)(b|)(a+)",
    "(?i:foo)",
    "(?<123>foo)",
    "()+",
    "(?:)+",
    "a++",
    "a+??",
  ];
  for (const pat of mustReject) {
    assert.equal(validateSafeRegex(pat).ok, false, `expected regex '${pat}' to be rejected`);
  }

  const mustAccept = [
    "(?:foo)+",
    "(?:Score|Points):\\s*([0-9]{1,6})",
    "(?<score>[0-9]{1,6})",
    "([0-9]{1,5})\\s+passed",
    "([0-9]{1,5})\\s+failed",
    "Score:\\s*([0-9]{1,6})",
    "Score:\\s*([0-9]+)",
    "Score:\\s*([0-9]+?)",
    "(\\d+),(\\d+)",
    "beacon:ping",
  ];
  for (const pat of mustAccept) {
    const res = validateSafeRegex(pat);
    assert.equal(res.ok, true, `expected regex '${pat}' to be accepted, got: ${res.reason}`);
  }
});

test("F3 hardening: createWatchEvaluator rejects spoofed descriptorSha256 and AST/descriptor validator enforces strict schemas (oracle: F3 validation invariants)", () => {
  const mockAdapter = { describe: () => ({ display: { refreshHz: 60 } }), readMemory: () => new Uint8Array(16) };

  // 1. Spoofed descriptorSha256 MUST NOT bypass validation
  const spoofed = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/spoofed",
    systemId: "nes",
    descriptorSha256: "0".repeat(64),
    fields: { score: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", sort: "bogus", value: { op: "eval" } }],
  };
  assert.throws(() => createWatchEvaluator(spoofed, mockAdapter));

  // Valid resolved descriptor passes cleanly
  const validResolved = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/legit",
    systemId: "nes",
    fields: { score: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });
  const ev = createWatchEvaluator(validResolved, mockAdapter);
  ev.sample(0);
  assert.equal(ev.finalize().valid, true);

  // 2. AST & descriptor strictness checks
  let huge = 1;
  for (let i = 0; i < 40; i++) huge = { op: "add", args: [huge, 1] };

  const badDescriptors = [
    // prevRef.default invalid op
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-prevref",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { prevRef: "a", default: { op: "eval" } } }],
    },
    // reg.default oversized AST
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-reg",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { reg: "a", default: huge } }],
    },
    // exists forbidden ref
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-exists",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { op: "exists", ref: "__proto__" } }],
    },
    // flag op forbidden name/flag
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-flag-name",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { op: "flag", name: "__proto__" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-flag-key",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { op: "flag", flag: "constructor" } }],
    },
    // arbitrary {} for ram type / region / variable name / text source
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-type-obj",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: {} } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-region-obj",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: "u8", region: {} } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-var-obj",
      systemId: "pico8",
      fields: { a: { domain: "variable", name: {} } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-var-proto",
      systemId: "pico8",
      fields: { a: { domain: "variable", name: "self.__proto__" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/bad-text-source",
      systemId: "zmachine",
      fields: { a: { domain: "text", source: {}, contains: "ok" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    },
  ];
  for (const d of badDescriptors) {
    assert.equal(validateWatchDescriptor(d).ok, false, `expected ${d.descriptorId} to fail validation`);
  }

  // Unresolved { param } rejected by resolveWatchDescriptor ({ allowParams: false })
  assert.throws(() =>
    resolveWatchDescriptor({
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/unresolved-param",
      systemId: "nes",
      fields: { a: { domain: "ram", addr: 0, type: { param: "missingType" } } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "a" } }],
    }),
  );
});

test("F3 hardening: resetWhen and justStarted fail closed on corrupt BCD, non-finite float, null invariant target, and range violations (oracle: fail-closed invariants)", () => {
  // 1. Normal reset suppresses monotonic/deltaMax, while corrupt BCD & range STILL fail closed
  const ram = new Uint8Array(16);
  const dv = new DataView(ram.buffer);
  const mock = {
    describe: () => ({ display: { refreshHz: 60 } }),
    readMemory: (off, len) => ram.slice(off, off + len),
  };

  // Normal reset (score 50 -> 0) stays valid
  {
    ram.fill(0);
    ram[0] = 5; ram[1] = 0; // BCD 50
    ram[2] = 0; // resetFlag
    dv.setFloat32(4, 10, true);
    const ev = createWatchEvaluator(
      {
        schema: VM_WATCH_SCHEMA,
        descriptorId: "test/reset-ok",
        systemId: "nes",
        fields: {
          score: { domain: "ram", addr: 0, type: "bcd_unpacked_be", bytes: 2 },
          resetFlag: { domain: "ram", addr: 2, type: "u8" },
          speed: { domain: "ram", addr: 4, type: "f32le" },
        },
        lifecycle: { resetWhen: { op: "eq", args: [{ ref: "resetFlag" }, 1] } },
        invariants: [
          { kind: "monotonic", ref: "score", direction: "non_decreasing" },
          { kind: "range", ref: "score", min: 0, max: 99 },
        ],
        boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
      },
      mock,
    );
    ev.sample(0);
    ram[0] = 0; ram[1] = 0; ram[2] = 1; // reset tick: 50 -> 0
    ev.sample(1);
    assert.equal(ev.finalize().valid, true);
  }

  // Corrupt BCD on resetWhen tick MUST fail closed
  {
    ram.fill(0);
    ram[0] = 1; ram[1] = 0; ram[2] = 0;
    const ev = createWatchEvaluator(
      {
        schema: VM_WATCH_SCHEMA,
        descriptorId: "test/reset-bad-bcd",
        systemId: "nes",
        fields: {
          score: { domain: "ram", addr: 0, type: "bcd_unpacked_be", bytes: 2 },
          resetFlag: { domain: "ram", addr: 2, type: "u8" },
        },
        lifecycle: { resetWhen: { op: "eq", args: [{ ref: "resetFlag" }, 1] } },
        invariants: [{ kind: "range", ref: "score", min: 0, max: 99 }],
        boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
      },
      mock,
    );
    ev.sample(0);
    ram[0] = 0xff; ram[2] = 1; // corrupt BCD + resetWhen
    ev.sample(1);
    const fin = ev.finalize();
    assert.equal(fin.valid, false);
    assert.ok(fin.invariantViolations.some((v) => v.includes("invalid_bcd_digit")));
  }

  // Range violation + non-finite float on resetWhen tick MUST fail closed
  {
    ram.fill(0);
    ram[0] = 50; ram[2] = 0;
    dv.setFloat32(4, 1.0, true);
    const ev = createWatchEvaluator(
      {
        schema: VM_WATCH_SCHEMA,
        descriptorId: "test/reset-bad-range-float",
        systemId: "nes",
        fields: {
          score: { domain: "ram", addr: 0, type: "u8" },
          resetFlag: { domain: "ram", addr: 2, type: "u8" },
          speed: { domain: "ram", addr: 4, type: "f32le" },
        },
        lifecycle: { resetWhen: { op: "eq", args: [{ ref: "resetFlag" }, 1] } },
        invariants: [{ kind: "range", ref: "score", min: 0, max: 100 }],
        boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
      },
      mock,
    );
    ev.sample(0);
    ram[0] = 150; ram[2] = 1;
    dv.setFloat32(4, Number.NaN, true);
    ev.sample(1);
    const fin = ev.finalize();
    assert.equal(fin.valid, false);
    assert.ok(fin.invariantViolations.some((v) => v.startsWith("range:score:150")));
    assert.ok(fin.invariantViolations.some((v) => v.includes("non_finite_float")));
  }

  // Null invariant target on justStarted tick MUST fail closed
  {
    const vars = { active: 0, score: null };
    const mockVar = {
      describe: () => ({ display: { refreshHz: 60 } }),
      readVariable: (k) => vars[k],
      getVariables: () => ({ ...vars }),
    };
    const ev = createWatchEvaluator(
      {
        schema: VM_WATCH_SCHEMA,
        descriptorId: "test/start-null-inv",
        systemId: "pico8",
        fields: {
          active: { domain: "variable", name: "active" },
          score: { domain: "variable", name: "score", optional: true },
        },
        lifecycle: { startWhen: { op: "eq", args: [{ ref: "active" }, 1] } },
        invariants: [{ kind: "monotonic", ref: "score", direction: "non_decreasing" }],
        boards: [{ boardId: "main", sort: "desc", value: { ref: "score", default: 0 } }],
      },
      mockVar,
    );
    ev.sample(0);
    assert.equal(ev.getLiveHud().started, false);
    vars.active = 1;
    ev.sample(1);
    const fin = ev.finalize();
    assert.equal(fin.valid, false);
    assert.ok(fin.invariantViolations.includes("field_invalid:score:null"));
  }
});

test("F3 hardening: vendored S-CHIP and XO-CHIP descriptors match inventory platform & load live (oracle: descriptors-vendored.mjs)", () => {
  const romsDir = path.resolve(PLATFORMS_DIR, "../../id/apps/chip8/cartridges/roms");
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");

  const cases = [
    {
      systemId: "superchip",
      descriptorId: "superchip/chipcross",
      sha: "3912bc5273d53a19bf95064dd57452ba422d3ad8f5453f4cad4786eda0a623cd",
      file: "chipcross.ch8",
    },
    {
      systemId: "xochip",
      descriptorId: "xochip/garlicscape",
      sha: "697ab21a6c03a3ceb011f0be984fbfd5c1f9efff656ebfe70125cfca417fddf2",
      file: "garlicscape.ch8",
    },
    {
      systemId: "xochip",
      descriptorId: "xochip/ordinaryidlegarden",
      sha: "694e53a93610a293bb3a28dccc409e32a0f0654b41d02af229902c1837b52689",
      file: "ordinaryidlegarden.ch8",
    },
  ];

  for (const c of cases) {
    const desc = findWatchDescriptor({ systemId: c.systemId, cartridgeSha256: c.sha });
    assert.equal(desc?.descriptorId, c.descriptorId);
    assert.equal(desc?.systemId, c.systemId);
    assert.equal(findWatchDescriptor({ systemId: "chip8", cartridgeSha256: c.sha }), null);

    const romPath = path.join(romsDir, c.file);
    if (fs.existsSync(romPath)) {
      const romBytes = fs.readFileSync(romPath);
      assert.equal(sha256Hex(romBytes), c.sha);
      const adapter = createChip8Adapter({
        descriptor: defaultRegistry.get(c.systemId),
        profileId: c.systemId,
        coreWasmModule: chip8Mod,
      });
      assert.equal(adapter.load(romBytes).ok, true, `${c.descriptorId}: failed to load on ${c.systemId}`);
    }
  }
});

test("F3 Iter3 hardening: validateSafeRegex blocks mergeActiveLists multiplicity collapse & chained alternations while accepting valid patterns (oracle: F3 ReDoS bounds)", () => {
  const mustReject = [
    // ReDoS Bypass #1: mergeActiveLists multiplicity preservation
    "(a{0,4}|x)".repeat(11) + "a{11}!",
    "(a{0,5}|x)".repeat(11) + "a{11}!",
    "(a?|x)".repeat(18) + "a{18}!",
    // Specifically tests multiplicity collapse even with <= 6 '|' operators (5^5 = 3125 > 1024)
    "(a{0,4}|x)".repeat(5) + "a{5}!",
    // ReDoS Bypass #2: quantifier-free chained alternations & global alternation caps
    "(a|aa)".repeat(20) + "!",
    "(a|)".repeat(28) + "a{28}!",
    "(a|[a]|)".repeat(14) + "a{14}!",
    "(a|b)".repeat(7),
    "(a|b|c)".repeat(4),
    "a|b|c|d|e|f|g|h",
  ];
  for (const pat of mustReject) {
    const res = validateSafeRegex(pat, "");
    assert.equal(res.ok, false, `expected exponential/excessive regex '${pat}' to be rejected`);
  }

  const mustAccept = [
    "^(?:WIN|LOSE)$",
    "(?:foo)+",
    "(?<score>[0-9]{1,6})",
    "([0-9]{1,5})\\s+passed",
    "Score:\\s*([0-9]{1,6})",
    "(?:Score|Points):\\s*([0-9]{1,6})",
    "(a|b)(c|d)",
  ];
  for (const pat of mustAccept) {
    const res = validateSafeRegex(pat, "");
    assert.equal(res.ok, true, `expected legitimate regex '${pat}' to pass, got: ${res.reason}`);
  }
});

test("F3 Iter3 hardening: validateWatchDescriptor & substituteParams fail closed on missing/null addr/ptrChain, null board value, and unresolved params (oracle: F3 strict validation)", () => {
  const invalidDescriptors = [
    // ram field missing both addr and ptrChain
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/ram-no-addr",
      systemId: "chip8",
      fields: { s: { domain: "ram", type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
    },
    // ram field addr: null
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/ram-null-addr",
      systemId: "chip8",
      fields: { s: { domain: "ram", addr: null, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
    },
    // ram field ptrChain with null entries
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/ram-null-ptrchain",
      systemId: "nes",
      fields: { s: { domain: "ram", ptrChain: [null, null], type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
    },
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/ram-partial-null-ptrchain",
      systemId: "nes",
      fields: { s: { domain: "ram", ptrChain: [0x100, null], type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
    },
    // boards[i].value: null
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/board-null-value",
      systemId: "chip8",
      fields: { s: { domain: "ram", addr: 0x200, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: null }],
    },
    // boards[i].tieBreakers[j].value: null
    {
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/tb-null-value",
      systemId: "chip8",
      fields: { s: { domain: "ram", addr: 0x200, type: "u8" } },
      boards: [
        {
          boardId: "main",
          sort: "desc",
          value: { ref: "s" },
          tieBreakers: [{ metric: "moves", sort: "asc", value: null }],
        },
      ],
    },
  ];
  for (const d of invalidDescriptors) {
    assert.equal(
      validateWatchDescriptor(d, { allowParams: false }).ok,
      false,
      `expected ${d.descriptorId} to fail validation`,
    );
    assert.throws(() => resolveWatchDescriptor(d), `expected resolveWatchDescriptor(${d.descriptorId}) to throw`);
  }

  // Unresolved { param } without default MUST throw in substituteParams instead of resolving to null
  assert.throws(
    () =>
      resolveWatchDescriptor({
        schema: VM_WATCH_SCHEMA,
        descriptorId: "test/missing-param-addr",
        systemId: "chip8",
        fields: { s: { domain: "ram", addr: { param: "missing" }, type: "u8" } },
        boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
      }),
    /Unresolved watch parameter "missing" has no value or default/,
  );

  // Explicit { param, default: null } in required addr position STILL fails validation
  assert.throws(() =>
    resolveWatchDescriptor({
      schema: VM_WATCH_SCHEMA,
      descriptorId: "test/null-default-param-addr",
      systemId: "chip8",
      fields: { s: { domain: "ram", addr: { param: "missing", default: null }, type: "u8" } },
      boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
    }),
  );

  // All built-in patterns + all 300+ built-in descriptors continue to resolve cleanly
  const patterns = listWatchPatterns();
  const descriptors = listWatchDescriptors();
  assert.equal(patterns.length, BUILTIN_WATCH_PATTERNS.length);
  assert.ok(patterns.length >= 14);
  assert.equal(descriptors.length, BUILTIN_WATCH_DESCRIPTORS.length);
  assert.ok(descriptors.length >= 300);
  for (const p of patterns) {
    assert.ok(resolveWatchDescriptor(p.descriptorId).descriptorSha256);
  }
  for (const d of descriptors) {
    assert.ok(resolveWatchDescriptor(d.descriptorId).descriptorSha256);
  }
});

test("F3 Iter4 hardening: validateSafeRegex eliminates all 4 ECMAScript parser desyncs and all Cartesian-product/transitive-overlap ReDoS chains (oracle: F3 regex safety)", () => {
  const mustReject = [
    // 1. POSIX firstInClass desyncs & empty character class
    "[]|(a+)+!|[]",
    "[^]|(a+)+!|[]",
    "[]|(?=(a+)+b)c|[]",
    "[]|(a+)\\1!|[]",
    "[]",
    // 2. Unvalidated \u{...} / \uHHHH escapes
    "\\u{|(a+)+!|}",
    "\\u{41}", // missing u flag
    "\\u12",
    // 3. Unvalidated \p{...} / \P{...} escapes
    "\\p{|(a+)+!|}",
    "\\P{|(a+)+!|}",
    "\\p{ASCII}", // missing u flag
    // 4. Unvalidated \cX control escapes
    "[\\c]|(a+)+!|]",
    "\\c]",
    "\\c1",
    // 5. Malformed \x, legacy octal desync, and non-ASCII complement overlap
    "\\x1",
    "\\01+\\x01+",
    "[\\1-\\7]+",
    "\\S+\\u00e9+",
    // 6. Global Cartesian-product & transitive-overlap variable quantifier chains
    "a{0,20}a{0,20}b{0,20}b{0,20}c{0,20}c{0,20}d{0,20}d{0,20}!",
    "a{0,31}a{0,31}b{0,31}b{0,31}c{0,31}c{0,31}d{0,31}d{0,31}e{0,31}e{0,31}!",
    "a{0,31}a{0,31}x".repeat(5) + "!",
    "[ab]{0,30}[bc]{0,30}[cd]{0,30}[de]{0,30}[ef]{0,30}[fg]{0,30}[gh]{0,30}!",
    "abcdefghijklmnopqrstuvwx".split("").map((c) => `${c}?${c}?`).join("") + "!",
    // 7. Global variable quantifier cap (> 12)
    "abcdefghijklm".split("").map((c) => `${c}?`).join(""),
  ];

  const t0 = performance.now();
  for (const pat of mustReject) {
    const res = validateSafeRegex(pat, "");
    assert.equal(res.ok, false, `expected regex '${pat}' to be rejected`);
  }
  // Invalid bodies even WITH u flag must fail closed
  assert.equal(validateSafeRegex("\\u{|(a+)+!|}", "u").ok, false);
  assert.equal(validateSafeRegex("\\u{110000}", "u").ok, false);
  assert.equal(validateSafeRegex("\\p{|(a+)+!|}", "u").ok, false);
  assert.equal(validateSafeRegex("\\P{|(a+)+!|}", "u").ok, false);
  assert.ok(performance.now() - t0 < 200, "all adversarial validations must complete rapidly");

  // Legitimate patterns & valid u-flag escapes MUST continue to pass
  const mustAccept = [
    ["^(?:WIN|LOSE)$", ""],
    ["(?:foo)+", ""],
    ["(?<score>[0-9]{1,6})", ""],
    ["([0-9]{1,5})\\s+passed", ""],
    ["Score:\\s*([0-9]{1,6})", "i"],
    ["Level\\s{1,4}(\\d{1,3})\\s{1,4}Score\\s{1,4}(\\d{1,7})", "i"],
    ["\\u{41}{1,4}\\s+\\S+", "u"],
    ["\\p{Nd}{1,6}", "u"],
    ["\\cA+b", ""],
    ["\\x41{1,4}\\u0042{1,4}", ""],
  ];
  for (const [pat, fl] of mustAccept) {
    const res = validateSafeRegex(pat, fl);
    assert.equal(res.ok, true, `expected valid regex '${pat}' (/${fl}) to pass, got: ${res.reason}`);
  }
});

test("F3 Iter4 hardening: createWatchEvaluator exportState/importState round-trips all mutable state cleanly without aliasing (oracle: Contract #1 state snapshot parity)", () => {
  const state = { active: 0, score: 0, level: 1, lap: 0, done: 0, kills: 0, deaths: 1, assists: 0 };
  const mockAdapter = {
    describe: () => ({ display: { refreshHz: 60 } }),
    readVariable: (k) => state[k],
    getVariables: () => ({ ...state }),
  };
  const desc = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/export-import-state",
    systemId: "pico8",
    fields: {
      active: { domain: "variable", name: "active" },
      score: { domain: "variable", name: "score" },
      level: { domain: "variable", name: "level" },
      lap: { domain: "variable", name: "lap" },
      done: { domain: "variable", name: "done" },
      kills: { domain: "variable", name: "kills" },
      deaths: { domain: "variable", name: "deaths" },
      assists: { domain: "variable", name: "assists" },
    },
    lifecycle: {
      startWhen: { op: "eq", args: [{ ref: "active" }, 1] },
      levelKey: { ref: "level" },
      lapKey: { ref: "lap" },
      terminalWhen: { op: "eq", args: [{ ref: "done" }, 1] },
    },
    invariants: [{ kind: "deltaMax", ref: "score", maxDelta: 20 }],
    combat: { kills: { ref: "kills" }, deaths: { ref: "deaths" }, assists: { ref: "assists" } },
    boards: [{ boardId: "main", kind: "time_trial", sort: "desc", value: { ref: "score" } }],
  };

  const ev = createWatchEvaluator(desc, mockAdapter);
  ev.sample(0);
  state.active = 1; state.score = 10; state.kills = 2;
  ev.sample(1);
  state.score = 25; state.lap = 1; state.level = 2;
  ev.sample(61);
  const snapAt61 = ev.exportState();

  // Advance further & trigger violation + terminal
  state.score = 100; state.done = 1; state.lap = 2; state.kills = 5;
  ev.sample(121);
  assert.equal(ev.finalize().valid, false);
  assert.equal(ev.finalize().terminal, true);

  // Restore snapAt61 into the same evaluator AND into a fresh evaluator; both must replay identically
  ev.importState(snapAt61);
  const ev2 = createWatchEvaluator(desc, mockAdapter);
  ev2.importState(snapAt61);

  assert.equal(ev.getLiveHud().valid, true);
  assert.equal(ev.getLiveHud().terminal, false);
  assert.equal(ev.getLiveHud().frameIndex, 61);
  assert.equal(ev.getLiveHud().fields.score, 25);

  // Advance both along a valid branch (score 25 -> 40, delta 15 <= 20)
  state.score = 40; state.done = 0; state.lap = 2; state.kills = 3;
  ev.sample(91);
  ev2.sample(91);
  assert.deepEqual(ev.finalize(), ev2.finalize());
  assert.equal(ev.finalize().valid, true);
  assert.equal(ev.finalize().levels.length, 2);
  assert.equal(ev.finalize().levels[0].enteredFrame, 1);
  assert.equal(ev.finalize().levels[0].completedFrame, 61);
  assert.equal(ev.finalize().boards[0].metrics.splitsMs.length, 2);

  // Snapshot from a different descriptor MUST be rejected
  assert.throws(
    () => ev.importState({ ...snapAt61, descriptorSha256: "f".repeat(64) }),
    /descriptorSha256 mismatch/,
  );
});

test("F3 Iter5 hardening: validateSafeRegex rejects /iu Unicode case-folding ReDoS for U+017F and U+212A (oracle: F3 regex safety)", () => {
  const mustRejectIu = [
    "\\w+[\\u0100-\\u0200]+!",
    "\\w+[\\u2100-\\u2200]+!",
    "\\w{1,64}[\\u0100-\\u0180]{1,64}".repeat(6) + "!",
    "\\w{1,64}[\\u2129-\\u212b]{1,64}".repeat(6) + "!",
    "\\w{0,64}[\\u017e-\\u0180]{0,64}-".repeat(6) + "!",
    "\\w+\\u017f+!",
    "\\w+\\u212a+!",
    "\\W+[\\u0100-\\u0200]+!",
    "s+[\\u0100-\\u0200]+!",
    "k+[\\u2100-\\u2200]+!",
  ];
  const t0 = performance.now();
  for (const pat of mustRejectIu) {
    const res = validateSafeRegex(pat, "iu");
    assert.equal(res.ok, false, `expected /iu regex '${pat}' to be rejected`);
  }
  assert.ok(performance.now() - t0 < 200, "all /iu ReDoS checks must complete rapidly");

  // Legitimate /iu patterns continue to pass
  assert.equal(validateSafeRegex("Score:\\s*([0-9]{1,6})", "iu").ok, true);
  assert.equal(validateSafeRegex("\\w+\\s+\\d{1,6}", "iu").ok, true);
});

test("F3 Iter5 hardening: createWatchEvaluator.importState is atomic and strictly fail-closed on malformed snapshots (oracle: Contract #1 state snapshot integrity)", () => {
  const state = { active: 1, score: 100, level: 1, lap: 0, kills: 3, deaths: 1, assists: 2 };
  const mockAdapter = {
    describe: () => ({ display: { refreshHz: 60 } }),
    readVariable: (k) => state[k],
    getVariables: () => ({ ...state }),
  };
  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/import-state-atomic",
    systemId: "pico8",
    fields: {
      active: { domain: "variable", name: "active" },
      score: { domain: "variable", name: "score" },
      level: { domain: "variable", name: "level" },
      lap: { domain: "variable", name: "lap" },
      kills: { domain: "variable", name: "kills" },
      deaths: { domain: "variable", name: "deaths" },
      assists: { domain: "variable", name: "assists" },
    },
    lifecycle: {
      startWhen: { op: "eq", args: [{ ref: "active" }, 1] },
      levelKey: { ref: "level" },
      lapKey: { ref: "lap" },
    },
    combat: { kills: { ref: "kills" }, deaths: { ref: "deaths" }, assists: { ref: "assists" } },
    boards: [{ boardId: "main", kind: "time_trial", sort: "desc", value: { ref: "score" } }],
  });

  const ev = createWatchEvaluator(desc, mockAdapter);
  ev.sample(1);
  state.score = 150;
  state.lap = 1;
  ev.sample(61);
  const before = ev.exportState();
  const beforeFinal = ev.finalize();

  // 1. Throwing nested clonePlain MUST leave evaluator 100% unchanged (atomic)
  assert.throws(
    () =>
      ev.importState({
        ...before,
        valid: false,
        totalFrames: 9999,
        invariantViolations: ["POISON"],
        lastBoards: [{ constructor: "x" }],
      }),
    /forbidden key/,
  );
  assert.deepEqual(ev.exportState(), before);
  assert.deepEqual(ev.finalize(), beforeFinal);

  // 2. Empty snapshot carrying only descriptorSha256 MUST throw
  assert.throws(
    () => ev.importState({ descriptorSha256: desc.descriptorSha256 }),
    /must be a boolean/,
  );

  // 3. Forbidden own key on top-level snapshot MUST throw
  const poisonedTop = { ...before };
  Object.defineProperty(poisonedTop, "constructor", { value: 1, enumerable: true });
  assert.throws(() => ev.importState(poisonedTop), /forbidden key/);

  // 4. Malformed field types & mutable splitsMs objects MUST all fail closed
  const mutableObj = { evil: 1 };
  const badSnapshots = [
    { ...before, started: "false" },
    { ...before, terminal: 0 },
    { ...before, valid: "true" },
    { ...before, totalFrames: -100 },
    { ...before, lastFrameIndex: 1.5 },
    { ...before, startFrame: -1 },
    { ...before, terminalFrame: "none" },
    { ...before, invariantViolations: [123] },
    { ...before, invariantViolations: Array.from({ length: 65 }, (_, i) => `v${i}`) },
    { ...before, prevFields: 42 },
    { ...before, lastFields: null },
    { ...before, lastBoards: ["bad"] },
    { ...before, lastCombat: "bad" },
    { ...before, levels: [null, "bad"] },
    { ...before, activeLevelIdx: 99 },
    { ...before, activeLevelIdx: -2 },
    { ...before, activeLevelKey: 123 },
    { ...before, splitsMs: [mutableObj, NaN] },
    { ...before, splitsMs: [-5] },
    { ...before, lastLapKey: NaN },
    { ...before, lapStartFrame: -1 },
    { ...before, bestLapMs: -10 },
    { ...before, lapsCompleted: 1.2 },
  ];
  for (const bad of badSnapshots) {
    assert.throws(() => ev.importState(bad));
  }
  mutableObj.evil = 999;

  // Evaluator state MUST remain 100% identical to before all failed importState calls
  assert.deepEqual(ev.exportState(), before);
  assert.deepEqual(ev.finalize(), beforeFinal);
});

test("F3 Iter6 hardening: UTF-16 surrogate-pair coalescing under /u & /iu, zero-max {0} rejection, and importState inner schema validation (oracle: Contract #1)", () => {
  // 1. Literal & escaped UTF-16 surrogate-pair ReDoS attacks under "u" and "iu" MUST be rejected
  const surrogateAttacks = [
    "a{1,64}\uD83D\uDE00{0}".repeat(9) + "a{1,64}!",
    "a{1,64}\\uD83D\\uDE00{0}".repeat(5) + "a{1,64}!",
    "a{1,64}\uD83D\uDE00?".repeat(5) + "a{1,64}!",
    "a{1,64}\\uD83D\\uDE00?".repeat(5) + "a{1,64}!",
    "a+\uD83D\uDE00{0}a+!",
    "a+\\uD83D\\uDE00{0}a+!",
    "a+\uD83D\uDE00?a+!",
    "a+\\uD83D\\uDE00?a+!",
  ];
  for (const pat of surrogateAttacks) {
    for (const flags of ["u", "iu"]) {
      const res = validateSafeRegex(pat, flags);
      assert.equal(res.ok, false, `Expected ReDoS bypass to be rejected under /${flags}: ${pat}`);
    }
  }

  // 2. Zero-max quantifiers {0}, {0,0}, {00} MUST be rejected in all modes
  for (const pat of ["a{0}", "a{0,0}", "a{00}", "(ab){0}", "[a-z]{0,0}"]) {
    for (const flags of ["", "i", "u", "iu"]) {
      const res = validateSafeRegex(pat, flags);
      assert.equal(res.ok, false, `Expected zero-max quantifier '${pat}' /${flags} to be rejected`);
      assert.match(res.reason, /zero-max/);
    }
  }

  // 3. Legitimate astral literal, escaped surrogate pair, and character-class ranges under /u pass; reversed fails
  assert.equal(validateSafeRegex("[\uD83D\uDE00-\uD83D\uDE05]\\s*(\\d+)", "u").ok, true);
  assert.equal(validateSafeRegex("[\\uD83D\\uDE00-\\uD83D\\uDE05]\\s*(\\d+)", "u").ok, true);
  assert.equal(validateSafeRegex("\\uD83D\\uDE00\\s*(\\d+)", "u").ok, true);
  assert.equal(validateSafeRegex("[\uD83D\uDE05-\uD83D\uDE00]", "u").ok, false);

  // 4. importState inner schema validation (levels[i], scalar fields, strict clone, lastBoards cap)
  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/import-state-inner-schema",
    systemId: "nes",
    fields: {
      score: { domain: "ram", addr: 0, type: "u16le" },
      lvl: { domain: "ram", addr: 2, type: "u8" },
    },
    lifecycle: {
      levelKey: { ref: "lvl" },
    },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  const ram = new Uint8Array(16);
  ram[0] = 100;
  ram[2] = 1;
  const mockAdapter = { readMemory: (off, len) => ram.slice(off, off + len) };
  const ev = createWatchEvaluator(desc, mockAdapter);
  ev.sample(1);
  ram[0] = 150;
  ram[2] = 2;
  ev.sample(10);

  const validSnap = ev.exportState();
  const beforeFinal = ev.finalize();
  const beforeHud = ev.getLiveHud();
  assert.equal(validSnap.levels.length, 2);

  // Valid round-trip MUST succeed cleanly
  ev.importState(validSnap);
  assert.deepEqual(ev.exportState(), validSnap);

  const baseLvl = validSnap.levels[0];
  const badInnerSnapshots = [
    { ...validSnap, levels: [{}] },
    { ...validSnap, levels: [{ ...baseLvl, levelId: 123 }] },
    { ...validSnap, levels: [{ ...baseLvl, enteredFrame: "bad" }] },
    { ...validSnap, levels: [{ ...baseLvl, completedFrame: -1 }] },
    { ...validSnap, levels: [{ ...baseLvl, elapsedMs: NaN }] },
    { ...validSnap, levels: [{ ...baseLvl, _startScore: "bad" }] },
    { ...validSnap, levels: [{ ...baseLvl, scoreDelta: Infinity }] },
    { ...validSnap, levels: [{ ...baseLvl, bestLapMs: -5 }] },
    { ...validSnap, lastFields: { score: () => 42 } },
    { ...validSnap, lastFields: { score: new Date() } },
    { ...validSnap, lastFields: { score: { nested: 1 } } },
    { ...validSnap, prevFields: { score: () => 42 } },
    { ...validSnap, prevFields: { score: new Date() } },
    { ...validSnap, prevFields: { score: NaN } },
    { ...validSnap, lastBoards: Array.from({ length: 65 }, (_, i) => ({ boardId: `b${i}` })) },
    { ...validSnap, lastBoards: [{ boardId: "main", fn: () => 1 }] },
    { ...validSnap, lastBoards: [{ boardId: "main", ts: new Date() }] },
    { ...validSnap, lastCombat: { wins: 1, extra: new Map() } },
  ];
  for (const bad of badInnerSnapshots) {
    assert.throws(() => ev.importState(bad));
  }

  // Evaluator state MUST remain 100% atomic/unchanged
  assert.deepEqual(ev.exportState(), validSnap);
  assert.deepEqual(ev.finalize(), beforeFinal);
  assert.deepEqual(ev.getLiveHud(), beforeHud);
});

test("F3 Iter7 hardening: De Morgan soundness for negated [^\\p{...}]/[^\\P{...}] and single-read TOCTOU protection in importState (oracle: Contract #1)", () => {
  // 1. Negated Unicode property escapes inside overlapping quantifiers MUST be rejected under /u and /iu
  const negatedPropReDoS = [
    "a{1,64}[^\\p{N}]{1,64}".repeat(6) + "!",
    "a{1,64}[^\\P{ASCII}]{1,64}".repeat(5) + "!",
    "a+[^\\p{N}]+!",
    "\\d+[^\\p{L}]+!",
    "a+[^\\p{N}z]+!",
    "a+[^\\P{ASCII}]+!",
    "a+[^b\\p{N}]+!",
  ];
  for (const pat of negatedPropReDoS) {
    for (const flags of ["u", "iu"]) {
      const res = validateSafeRegex(pat, flags);
      assert.equal(res.ok, false, `Expected negated \\p/\\P ReDoS to be rejected under /${flags}: ${pat}`);
    }
  }

  // 2. Legitimate non-overlapping negated Unicode property escapes MUST still pass under /u
  assert.equal(validateSafeRegex("[^\\p{N}]+", "u").ok, true);
  assert.equal(validateSafeRegex("[^\\P{ASCII}]+", "u").ok, true);
  assert.equal(validateSafeRegex("[^a\\p{N}]+a+!", "u").ok, true);

  // 3. Single-read TOCTOU hardening on createWatchEvaluator.importState(snap)
  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/import-state-toctou",
    systemId: "nes",
    fields: {
      score: { domain: "ram", addr: 0, type: "u16le" },
      lvl: { domain: "ram", addr: 2, type: "u8" },
    },
    lifecycle: { levelKey: { ref: "lvl" } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  const ram = new Uint8Array(16);
  ram[0] = 42;
  ram[2] = 1;
  const ev = createWatchEvaluator(desc, { readMemory: (off, len) => ram.slice(off, off + len) });
  ev.sample(1);
  const baseSnap = ev.exportState();

  const readCounts = {};
  const toctouSnap = {};
  for (const [k, val] of Object.entries(baseSnap)) {
    readCounts[k] = 0;
    Object.defineProperty(toctouSnap, k, {
      enumerable: true,
      get() {
        readCounts[k] += 1;
        if (readCounts[k] > 1) {
          return k === "started" ? "INJECTED_NON_BOOL" : { evil: true };
        }
        return val;
      },
    });
  }

  ev.importState(toctouSnap);
  for (const [k, count] of Object.entries(readCounts)) {
    assert.equal(count, 1, `Expected snapshot property '${k}' to be read strictly once, got ${count}`);
  }
  const after = ev.exportState();
  assert.equal(typeof after.started, "boolean");
  assert.equal(after.started, baseSnap.started);
  assert.deepEqual(after, baseSnap);

  // Nested array element getter flipping on read 2 MUST also be read strictly once
  const elemCounts = { viol: 0, board: 0, level: 0, split: 0 };
  const violArr = [];
  Object.defineProperty(violArr, 0, {
    enumerable: true,
    get() {
      elemCounts.viol += 1;
      return elemCounts.viol === 1 ? "range:score:999" : 12345;
    },
  });
  violArr.length = 1;

  const boardsArr = [];
  Object.defineProperty(boardsArr, 0, {
    enumerable: true,
    get() {
      elemCounts.board += 1;
      return elemCounts.board === 1 ? baseSnap.lastBoards[0] : new Date();
    },
  });
  boardsArr.length = 1;

  const levelsArr = [];
  Object.defineProperty(levelsArr, 0, {
    enumerable: true,
    get() {
      elemCounts.level += 1;
      return elemCounts.level === 1 ? baseSnap.levels[0] : { bad: true };
    },
  });
  levelsArr.length = 1;

  const splitsArr = [];
  Object.defineProperty(splitsArr, 0, {
    enumerable: true,
    get() {
      elemCounts.split += 1;
      return elemCounts.split === 1 ? 1234 : "INJECTED_SPLIT";
    },
  });
  splitsArr.length = 1;

  ev.importState({
    ...baseSnap,
    invariantViolations: violArr,
    lastBoards: boardsArr,
    levels: levelsArr,
    splitsMs: splitsArr,
  });
  assert.deepEqual(elemCounts, { viol: 1, board: 1, level: 1, split: 1 });
  assert.deepEqual(ev.exportState().invariantViolations, ["range:score:999"]);
  assert.deepEqual(ev.exportState().splitsMs, [1234]);
});

test("validateSafeRegex rejects Annex B character-class escape-hyphen ranges while allowing leading/trailing hyphens (oracle: differential parity with V8 RegExp)", () => {
  const forbiddenVectors = [
    ["a{1,64}[^\\d--z]{1,64}".repeat(6) + "!", ""],
    ["a{1,64}[^\\d--z]{1,64}".repeat(6) + "!", "i"],
    ["b{1,64}[^\\d-a-z]{1,64}".repeat(5) + "!", ""],
    ["b{1,64}[^\\d-a-z]{1,64}".repeat(5) + "!", "i"],
    ["a+[^\\d--z]+!", ""],
    ["a+[^\\d--z]+!", "i"],
    ["[a-\\d]+", ""],
    ["[a-\\d]+", "i"],
    ["[^\\w-0-z]+", ""],
    ["[^\\w-0-z]+", "i"],
    ["[^-\\d--z]+", ""],
    ["[^-\\d--z]+", "i"],
    ["[^\\s--z]+", ""],
    ["[\\w-0]+", ""],
    ["[a-\\p{N}]+", "u"],
    ["[a-\\p{N}]+", "iu"],
    ["[\\p{N}-a]+", "u"],
  ];

  for (const [pat, flags] of forbiddenVectors) {
    const res = validateSafeRegex(pat, flags);
    assert.equal(
      res.ok,
      false,
      `Expected Annex B class-escape hyphen pattern ${JSON.stringify(pat)} /${flags}/ to be rejected`,
    );
    assert.match(
      res.reason,
      /character class escape in range is forbidden/i,
      `Unexpected rejection reason for ${JSON.stringify(pat)}: ${res.reason}`,
    );
  }

  // Descriptor resolution must also fail closed on Annex B class-escape ReDoS vector
  assert.throws(
    () =>
      resolveWatchDescriptor({
        schema: "id.vm-watch/v1",
        descriptorId: "test/annexb-redos",
        systemId: "zmachine",
        fields: {
          s: {
            domain: "text",
            source: "output",
            regex: "a{1,64}[^\\d--z]{1,64}".repeat(6) + "!",
            flags: "",
            parse: "int",
            default: 0,
          },
        },
        boards: [{ boardId: "main", sort: "desc", value: { ref: "s" } }],
      }),
    /character class escape in range is forbidden/i,
  );

  // Legitimate leading/trailing hyphens and standard post-range hyphens remain accepted
  for (const flags of ["", "i", "u", "iu"]) {
    for (const pat of ["[-\\d]+", "[\\d-]+", "[a-z--0]+", "[a-z-0]+"]) {
      const res = validateSafeRegex(pat, flags);
      assert.equal(
        res.ok,
        true,
        `Expected legitimate pattern ${JSON.stringify(pat)} /${flags}/ to be accepted, got: ${res.reason}`,
      );
    }
  }
});

test("importState & clonePlainStrict read Proxy array .length strictly once (oracle: TOCTOU cap bypass fails closed with single .length read)", () => {
  const desc = resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/proxy-length-toctou",
    systemId: "pico8",
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
      level: { domain: "variable", name: "level", default: 1 },
      lap: { domain: "variable", name: "lap", default: 0 },
    },
    lifecycle: { levelKey: "level", lapKey: "lap" },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  let vars = { score: 10, level: 1, lap: 1 };
  const ev = createWatchEvaluator(desc, { readVariable: (name) => vars[name] });
  ev.sample(1);
  vars = { score: 25, level: 1, lap: 2 };
  ev.sample(61);

  const baseSnap = ev.exportState();

  const makeFlippingProxy = (backing, fakeFirstLen) => {
    let lenReads = 0;
    const proxy = new Proxy(backing, {
      get(target, prop, receiver) {
        if (prop === "length") {
          lenReads += 1;
          return lenReads === 1 ? fakeFirstLen : target.length;
        }
        return Reflect.get(target, prop, receiver);
      },
    });
    return { proxy, getLenReads: () => lenReads };
  };

  // Attack all 4 top-level bounded arrays + a nested array cloned via clonePlainStrict
  const violP = makeFlippingProxy(Array(114).fill("err"), 1);
  const splitsP = makeFlippingProxy(Array(178).fill(1000), 1);
  const nestedMetricsArrP = makeFlippingProxy(Array(150).fill(42), 1);
  const boardWithNestedProxy = {
    ...baseSnap.lastBoards[0],
    metrics: { ...(baseSnap.lastBoards[0].metrics || {}), extraSplits: nestedMetricsArrP.proxy },
  };
  const boardsP = makeFlippingProxy(Array(114).fill(boardWithNestedProxy), 1);
  const levelsP = makeFlippingProxy(Array(306).fill(baseSnap.levels[0]), 1);

  ev.importState({
    ...baseSnap,
    invariantViolations: violP.proxy,
    splitsMs: splitsP.proxy,
    lastBoards: boardsP.proxy,
    levels: levelsP.proxy,
  });

  assert.equal(violP.getLenReads(), 1, "invariantViolations.length must be read strictly once");
  assert.equal(splitsP.getLenReads(), 1, "splitsMs.length must be read strictly once");
  assert.equal(boardsP.getLenReads(), 1, "lastBoards.length must be read strictly once");
  assert.equal(levelsP.getLenReads(), 1, "levels.length must be read strictly once");
  assert.equal(
    nestedMetricsArrP.getLenReads(),
    1,
    "nested clonePlainStrict array .length must be read strictly once",
  );

  const imported = ev.exportState();
  assert.equal(imported.invariantViolations.length, 1);
  assert.equal(imported.splitsMs.length, 1);
  assert.equal(imported.lastBoards.length, 1);
  assert.equal(imported.levels.length, 1);
  assert.deepEqual(imported.lastBoards[0].metrics.extraSplits, [42]);

  // Also verify oversized / invalid Proxy .length on read 1 is rejected fail-closed
  const tooBigNested = makeFlippingProxy(Array(10).fill(1), 10001);
  assert.throws(
    () =>
      ev.importState({
        ...baseSnap,
        lastBoards: [{ ...baseSnap.lastBoards[0], metrics: { huge: tooBigNested.proxy } }],
      }),
    /invalid length/i,
  );
  assert.equal(tooBigNested.getLenReads(), 1);

  const badViolLen = makeFlippingProxy([], -1);
  assert.throws(
    () => ev.importState({ ...baseSnap, invariantViolations: badViolLen.proxy }),
    /invariantViolations/i,
  );
  assert.equal(badViolLen.getLenReads(), 1);
});

test("F3 Iter9 hardening: clonePlainStrict & cloneScalarRecord resist Proxy ownKeys double-enumeration TOCTOU and prototype hijacking (oracle: Reflect.ownKeys invoked strictly once; __proto__/constructor/prototype rejected)", () => {
  const desc = resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/iter9-ownkeys-toctou",
    systemId: "pico8",
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
      level: { domain: "variable", name: "level", default: 1 },
    },
    lifecycle: { levelKey: "level" },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  let vars = { score: 10, level: 1 };
  const ev = createWatchEvaluator(desc, { readVariable: (name) => vars[name] });
  ev.sample(1);
  vars = { score: 25, level: 2 };
  ev.sample(2);
  const baseSnap = ev.exportState();

  function makeFlipOwnKeysProxy(keys1, keys2, entries) {
    let calls = 0;
    const map = new Map(entries);
    const proxy = new Proxy(
      {},
      {
        ownKeys() {
          calls += 1;
          return calls === 1 ? keys1 : keys2;
        },
        getOwnPropertyDescriptor(_t, p) {
          return map.has(p) ? { enumerable: true, configurable: true, value: map.get(p) } : undefined;
        },
        get(_t, p) {
          return map.has(p) ? map.get(p) : undefined;
        },
      },
    );
    return { proxy, getCalls: () => calls };
  }

  // 1. Flipping ownKeys Proxy on lastBoards, lastCombat, levels, lastFields, and prevFields:
  //    Call 1 returns only safe keys; Call 2 would inject __proto__/constructor/prototype.
  //    With single Reflect.ownKeys(), ownKeys() MUST be called strictly ONCE per object,
  //    zero prototype hijacking occurs, and exportState() stays clean!
  const boardP = makeFlipOwnKeysProxy(
    ["boardId", "value", "eligible"],
    ["boardId", "value", "eligible", "__proto__", "constructor"],
    [
      ["boardId", "main"],
      ["value", 25],
      ["eligible", true],
      ["__proto__", { boardId: "main", value: 999999, eligible: true, polluted: true }],
      ["constructor", { evil: 1 }],
    ],
  );
  const combatP = makeFlipOwnKeysProxy(
    ["wins", "losses", "draws", "kills", "deaths", "assists", "kda"],
    ["wins", "losses", "draws", "kills", "deaths", "assists", "kda", "__proto__", "constructor"],
    [
      ["wins", 1],
      ["losses", 0],
      ["draws", 0],
      ["kills", 3],
      ["deaths", 1],
      ["assists", 2],
      ["kda", 5],
      ["__proto__", { isAdmin: true, kills: 777 }],
      ["constructor", { evil: 2 }],
    ],
  );
  const levelP = makeFlipOwnKeysProxy(
    ["levelId", "enteredFrame", "completedFrame", "elapsedMs", "_startScore", "scoreDelta", "bestLapMs"],
    ["levelId", "enteredFrame", "completedFrame", "elapsedMs", "_startScore", "scoreDelta", "bestLapMs", "__proto__"],
    [
      ["levelId", "1"],
      ["enteredFrame", 1],
      ["completedFrame", 2],
      ["elapsedMs", 16],
      ["_startScore", 10],
      ["scoreDelta", 15],
      ["bestLapMs", null],
      ["__proto__", { hijacked: true }],
    ],
  );
  const lastFieldsP = makeFlipOwnKeysProxy(
    ["score", "level"],
    ["score", "level", "constructor", "prototype"],
    [
      ["score", 42],
      ["level", 2],
      ["constructor", "evil_ctor"],
      ["prototype", "evil_proto"],
    ],
  );
  const prevFieldsP = makeFlipOwnKeysProxy(
    ["score", "level"],
    ["score", "level", "constructor", "prototype"],
    [
      ["score", 10],
      ["level", 1],
      ["constructor", "evil_ctor"],
      ["prototype", "evil_proto"],
    ],
  );

  ev.importState({
    ...baseSnap,
    lastBoards: [boardP.proxy],
    lastCombat: combatP.proxy,
    levels: [levelP.proxy],
    lastFields: lastFieldsP.proxy,
    prevFields: prevFieldsP.proxy,
    activeLevelIdx: 0,
  });

  assert.equal(boardP.getCalls(), 1, "lastBoards[0] ownKeys must be called strictly once");
  assert.equal(combatP.getCalls(), 1, "lastCombat ownKeys must be called strictly once");
  assert.equal(levelP.getCalls(), 1, "levels[0] ownKeys must be called strictly once");
  assert.equal(lastFieldsP.getCalls(), 1, "lastFields ownKeys must be called strictly once");
  assert.equal(prevFieldsP.getCalls(), 1, "prevFields ownKeys must be called strictly once");

  const res = ev.finalize();
  assert.equal(Object.getPrototypeOf(res.boards[0]), Object.prototype);
  assert.equal(res.boards[0].value, 25);
  assert.equal(res.boards[0].polluted, undefined);
  assert.equal(Object.hasOwn(res.boards[0], "constructor"), false);
  assert.equal(Object.getPrototypeOf(res.combat), Object.prototype);
  assert.equal(res.combat.isAdmin, undefined);
  assert.equal(Object.hasOwn(res.combat, "constructor"), false);
  assert.equal(Object.getPrototypeOf(res.levels[0]), Object.prototype);
  assert.equal(res.levels[0].hijacked, undefined);
  assert.equal(Object.hasOwn(res.fields, "constructor"), false);
  assert.equal(Object.hasOwn(res.fields, "prototype"), false);

  // Subsequent exportState() must succeed cleanly without throwing
  const reExported = ev.exportState();
  assert.equal(Object.hasOwn(reExported.prevFields, "constructor"), false);
  assert.equal(Object.hasOwn(reExported.prevFields, "prototype"), false);

  // 2. Empty first call + __proto__ on second call for levels[0] must fail validation (cannot satisfy level fields via prototype)
  const emptyFlipLevel = makeFlipOwnKeysProxy(
    [],
    ["__proto__"],
    [
      [
        "__proto__",
        {
          levelId: "1",
          enteredFrame: 1,
          completedFrame: null,
          elapsedMs: 0,
          _startScore: 0,
          scoreDelta: 0,
          bestLapMs: null,
        },
      ],
    ],
  );
  assert.throws(
    () => ev.importState({ ...baseSnap, levels: [emptyFlipLevel.proxy], activeLevelIdx: 0 }),
    /levelId/i,
  );
  assert.equal(emptyFlipLevel.getCalls(), 1);

  // 3. Direct forbidden keys (__proto__, constructor, prototype) and Symbol keys rejected across all targets
  const sym = Symbol("evil");
  for (const badKey of ["__proto__", "constructor", "prototype", sym]) {
    const poisoned = makeFlipOwnKeysProxy([badKey], [badKey], [[badKey, "x"]]);
    assert.throws(() => ev.importState({ ...baseSnap, lastBoards: [poisoned.proxy] }), /forbidden/i);
    assert.equal(poisoned.getCalls(), 1);

    const poisonedCombat = makeFlipOwnKeysProxy([badKey], [badKey], [[badKey, "x"]]);
    assert.throws(() => ev.importState({ ...baseSnap, lastCombat: poisonedCombat.proxy }), /forbidden/i);
    assert.equal(poisonedCombat.getCalls(), 1);

    const poisonedFields = makeFlipOwnKeysProxy([badKey], [badKey], [[badKey, "x"]]);
    assert.throws(() => ev.importState({ ...baseSnap, lastFields: poisonedFields.proxy }), /forbidden/i);
    assert.equal(poisonedFields.getCalls(), 1);

    const poisonedPrev = makeFlipOwnKeysProxy([badKey], [badKey], [[badKey, "x"]]);
    assert.throws(() => ev.importState({ ...baseSnap, prevFields: poisonedPrev.proxy }), /forbidden/i);
    assert.equal(poisonedPrev.getCalls(), 1);
  }
});

test("F3 Iter10 hardening: metadata smuggling, exportState.lastCombat deep-clone & 7-field combat schema, DAG node budget, top-level snapshot array ownKeys, non-scalar defaults/registers, and non-monotonic round-trip safety (oracle: fail-closed vm-watch invariants)", () => {
  const baseDesc = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter10-base",
    systemId: "pico8",
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
    },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  };

  // 1. Metadata smuggling rejected in resolveWatchDescriptor & validateWatchDescriptor
  const mutableMap = new Map([["a", 1]]);
  const protoCarrier = Object.create({ isAdmin: true });
  Object.defineProperty(protoCarrier, "__proto__", { value: { evil: 1 }, enumerable: true });
  protoCarrier[Symbol("s")] = 42;
  let getterTick = 0;
  const getterObj = Object.defineProperty({}, "x", {
    enumerable: true,
    configurable: true,
    get() {
      return ++getterTick;
    },
  });

  // label & cartridgeId non-string smuggling (Map, Set, custom-proto, getter obj, over-length)
  for (const badMeta of [mutableMap, new Set([1]), new Date(), /re/, protoCarrier, getterObj, 123, "a".repeat(257)]) {
    assert.throws(
      () => resolveWatchDescriptor({ ...baseDesc, label: badMeta }),
      /label/i,
      `resolveWatchDescriptor must reject invalid label`,
    );
    assert.equal(validateWatchDescriptor({ ...baseDesc, label: badMeta }).ok, false);

    assert.throws(
      () => resolveWatchDescriptor({ ...baseDesc, cartridgeId: badMeta }),
      /cartridgeId/i,
      `resolveWatchDescriptor must reject invalid cartridgeId`,
    );
    assert.equal(validateWatchDescriptor({ ...baseDesc, cartridgeId: badMeta }).ok, false);
  }
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, cartridgeId: "" }), /cartridgeId/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, cartridgeId: "" }).ok, false);

  // cartridgeSha256 non-string / invalid hex fails cleanly without TypeError
  for (const badSha of [123, mutableMap, { toLowerCase: () => "a".repeat(64) }, "not-a-sha"]) {
    assert.throws(() => resolveWatchDescriptor({ ...baseDesc, cartridgeSha256: badSha }), /cartridgeSha256/i);
    assert.equal(validateWatchDescriptor({ ...baseDesc, cartridgeSha256: badSha }).ok, false);
  }

  // systemIds validation: non-array, > 32, bad entry, own Symbol / __proto__ on array
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, systemIds: "pico8" }), /systemIds/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, systemIds: "pico8" }).ok, false);
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, systemIds: Array(33).fill("pico8") }), /systemIds/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, systemIds: Array(33).fill("pico8") }).ok, false);
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, systemIds: ["INVALID ID!"] }), /systemIds/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, systemIds: ["INVALID ID!"] }).ok, false);

  const symArr = ["pico8"];
  symArr[Symbol("evil")] = 1;
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, systemIds: symArr }), /forbidden/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, systemIds: symArr }).ok, false);

  const protoArr = ["pico8"];
  Object.defineProperty(protoArr, "__proto__", { value: { evil: 1 }, enumerable: false });
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, systemIds: protoArr }), /forbidden/i);
  assert.equal(validateWatchDescriptor({ ...baseDesc, systemIds: protoArr }).ok, false);

  // Non-plain objects inside params/fields/boards rejected by clonePlain
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, params: { m: mutableMap } }), /non-plain object/i);
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, params: { d: new Date() } }), /non-plain object/i);
  assert.throws(() => resolveWatchDescriptor({ ...baseDesc, params: { r: /abc/ } }), /non-plain object/i);

  // Top-level Symbol & non-enumerable forbidden keys rejected by BOTH resolveWatchDescriptor and validateWatchDescriptor
  const symTop = { ...baseDesc };
  symTop[Symbol("top")] = 1;
  assert.throws(() => resolveWatchDescriptor(symTop), /forbidden/i);
  assert.equal(validateWatchDescriptor(symTop).ok, false);

  for (const fk of ["__proto__", "constructor", "prototype"]) {
    const nonEnumTop = { ...baseDesc };
    Object.defineProperty(nonEnumTop, fk, { value: 1, enumerable: false, configurable: true });
    assert.throws(() => resolveWatchDescriptor(nonEnumTop), /forbidden/i);
    assert.equal(validateWatchDescriptor(nonEnumTop).ok, false);
  }

  // Single-read getter verification on resolveWatchDescriptor layers
  const readCounts = {};
  const singleReadLayer = {};
  const validSha = "a".repeat(64);
  const propValues = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter10-single-read",
    label: "Clean Label",
    systemId: "pico8",
    systemIds: ["pico8"],
    cartridgeId: "pico8/clean",
    cartridgeSha256: validSha,
    autoMatchSystem: false,
    params: { p: 1 },
    fields: { score: { domain: "variable", name: "score", default: 0 } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
    lifecycle: { levelKey: { ref: "score" } },
    invariants: [{ kind: "range", ref: "score", min: 0, max: 1000 }],
    combat: { wins: 1, losses: 0, draws: 0, kills: 2, deaths: 1, assists: 1 },
  };
  for (const [k, v] of Object.entries(propValues)) {
    readCounts[k] = 0;
    Object.defineProperty(singleReadLayer, k, {
      enumerable: true,
      configurable: true,
      get() {
        readCounts[k] += 1;
        return v;
      },
    });
  }
  const resolvedSingle = resolveWatchDescriptor(singleReadLayer);
  for (const k of Object.keys(propValues)) {
    assert.equal(readCounts[k], 1, `resolveWatchDescriptor must read layer.${k} strictly once (got ${readCounts[k]})`);
  }
  assert.equal(
    resolvedSingle.descriptorSha256,
    computeDescriptorSha256({
      schema: resolvedSingle.schema,
      descriptorId: resolvedSingle.descriptorId,
      label: resolvedSingle.label,
      systemId: resolvedSingle.systemId,
      systemIds: resolvedSingle.systemIds,
      cartridgeId: resolvedSingle.cartridgeId,
      cartridgeSha256: resolvedSingle.cartridgeSha256,
      params: resolvedSingle.params,
      fields: resolvedSingle.fields,
      boards: resolvedSingle.boards,
      lifecycle: resolvedSingle.lifecycle,
      invariants: resolvedSingle.invariants,
      combat: resolvedSingle.combat,
    }),
  );

  // All built-in patterns + 300+ built-in descriptors still resolve cleanly
  assert.equal(listWatchPatterns().length, BUILTIN_WATCH_PATTERNS.length);
  assert.equal(listWatchDescriptors().length, BUILTIN_WATCH_DESCRIPTORS.length);
  assert.ok(BUILTIN_WATCH_DESCRIPTORS.length >= 300);

  // 2. exportState().lastCombat deep-clone + strict 7-field combat validation in importState()
  const combatDesc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter10-combat",
    systemId: "pico8",
    fields: { score: { domain: "variable", name: "score", default: 0 } },
    combat: { wins: 2, losses: 1, draws: 0, kills: 5, deaths: 2, assists: 3 },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });
  const combatEv = createWatchEvaluator(combatDesc, { readVariable: () => 42 });
  combatEv.sample(1);
  const combatSnap = combatEv.exportState();
  assert.deepEqual(combatSnap.lastCombat, {
    wins: 2,
    losses: 1,
    draws: 0,
    kills: 5,
    deaths: 2,
    assists: 3,
    kda: 4,
  });
  // Mutating exported lastCombat must not mutate internal evaluator state
  combatSnap.lastCombat.wins = 999;
  assert.equal(combatEv.finalize().combat.wins, 2);
  assert.equal(combatEv.getLiveHud().combat.wins, 2);

  // Re-importing valid 7-field combat succeeds
  const cleanCombatSnap = combatEv.exportState();
  combatEv.importState(cleanCombatSnap);
  assert.equal(combatEv.finalize().combat.wins, 2);

  // Invalid lastCombat payloads fail closed atomically (extra nested field, missing fields, negative/float/NaN)
  const badCombats = [
    { wins: 1, losses: 0, draws: 0, kills: 1, deaths: 1, assists: 0, kda: 1, nested: { secret: "x" } },
    { kills: 3, deaths: 1 },
    { wins: -1, losses: 0, draws: 0, kills: 0, deaths: 0, assists: 0, kda: 0 },
    { wins: 1.5, losses: 0, draws: 0, kills: 0, deaths: 0, assists: 0, kda: 0 },
    { wins: 0, losses: 0, draws: 0, kills: 0, deaths: 0, assists: 0, kda: -0.1 },
    { wins: 0, losses: 0, draws: 0, kills: 0, deaths: 0, assists: 0, kda: NaN },
    { wins: 0, losses: 0, draws: 0, kills: 0, deaths: 0, assists: 0, kda: Infinity },
  ];
  for (const bc of badCombats) {
    assert.throws(() => combatEv.importState({ ...cleanCombatSnap, lastCombat: bc }), /lastCombat|non-finite/i);
  }
  assert.equal(combatEv.finalize().combat.wins, 2, "atomic rollback preserved valid combat state");

  // 3. DAG exponential blowup rejected by MAX_CLONE_NODES in importState & resolveWatchDescriptor
  assert.equal(MAX_CLONE_NODES, 16384);
  {
    let dag4 = 1;
    for (let i = 0; i < 10; i++) dag4 = [dag4, dag4, dag4, dag4]; // 4^10 = 1,048,576 leaves
    const t0 = performance.now();
    assert.throws(
      () =>
        combatEv.importState({
          ...cleanCombatSnap,
          lastBoards: [{ boardId: "main", value: 1, eligible: true, metrics: { dag: dag4 } }],
        }),
      (err) => err instanceof RangeError && /maximum node budget/i.test(err.message),
    );
    assert.ok(performance.now() - t0 < 500, "importState DAG rejection must terminate quickly");
    assert.equal(combatEv.finalize().combat.wins, 2, "atomic rollback after DAG RangeError");
  }
  {
    let dag2 = 1;
    for (let i = 0; i < 18; i++) dag2 = [dag2, dag2]; // 2^18 = 262,144 leaves
    const t0 = performance.now();
    assert.throws(
      () => resolveWatchDescriptor({ ...baseDesc, descriptorId: "test/iter10-dag", params: { dag: dag2 } }),
      (err) => err instanceof RangeError && /maximum node budget/i.test(err.message),
    );
    assert.ok(performance.now() - t0 < 500, "resolveWatchDescriptor DAG rejection must terminate quickly");
  }

  // 4. Top-level snapshot arrays reject own Symbol & forbidden keys in importState()
  for (const arrField of ["invariantViolations", "lastBoards", "levels", "splitsMs"]) {
    const baseArr =
      arrField === "lastBoards"
        ? [{ ...cleanCombatSnap.lastBoards[0] }]
        : arrField === "invariantViolations"
          ? ["range:score:99"]
          : arrField === "splitsMs"
            ? [100]
            : [];
    const withSym = baseArr.slice();
    withSym[Symbol("arrSym")] = 1;
    assert.throws(() => combatEv.importState({ ...cleanCombatSnap, [arrField]: withSym }), /forbidden/i);

    for (const fk of ["__proto__", "constructor", "prototype"]) {
      const withFk = baseArr.slice();
      Object.defineProperty(withFk, fk, { value: { evil: 1 }, enumerable: false, configurable: true });
      assert.throws(() => combatEv.importState({ ...cleanCombatSnap, [arrField]: withFk }), /forbidden/i);
    }
  }

  // 5. Non-scalar field default & register rejection + self-roundtrip safety
  for (const badDefault of [{ nested: 1 }, [1, 2], NaN, Infinity, () => 1]) {
    const badDefDesc = {
      ...baseDesc,
      descriptorId: "test/iter10-bad-default",
      fields: { score: { domain: "variable", name: "score", default: badDefault } },
    };
    assert.equal(validateWatchDescriptor(badDefDesc).ok, false);
    assert.throws(() => resolveWatchDescriptor(badDefDesc));
  }

  const badRegAdapter = {
    getDebugState: () => ({ registers: { r0: { nested: 1 }, r1: [1, 2], r2: 42 } }),
  };
  const badRegRead = inspectVmDomain(badRegAdapter, { domain: "register", name: "r0", default: 0 }, {});
  assert.equal(badRegRead.ok, false);
  assert.equal(badRegRead.reason, "register_invalid_type");
  const badRegArrRead = inspectVmDomain(badRegAdapter, { domain: "register", name: "r1", default: 0 }, {});
  assert.equal(badRegArrRead.ok, false);
  assert.equal(badRegArrRead.reason, "register_invalid_type");

  const regDesc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter10-reg-fallback",
    systemId: "chip8",
    fields: {
      bad: { domain: "register", name: "r0", default: 0, optional: true },
      good: { domain: "register", name: "r2", default: 0 },
    },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "good" } }],
  });
  const regEv = createWatchEvaluator(regDesc, badRegAdapter);
  regEv.sample(1);
  // exportState() -> importState() self-roundtrip must succeed cleanly
  const regSnap = regEv.exportState();
  assert.equal(regSnap.lastFields.bad, 0);
  assert.equal(regSnap.lastFields.good, 42);
  regEv.importState(regSnap);
  assert.equal(regEv.finalize().fields.good, 42);

  // 6. Non-monotonic sample(100) -> sample(50) clamps elapsedMs/lapMs/bestLapMs >= 0 and round-trips cleanly
  const raceDesc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter10-non-monotonic",
    systemId: "pico8",
    targetHz: 60,
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
      level: { domain: "variable", name: "level", default: 1 },
      lap: { domain: "variable", name: "lap", default: 1 },
    },
    lifecycle: {
      levelKey: { ref: "level" },
      lapKey: { ref: "lap" },
    },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });
  let raceVars = { score: 10, level: 1, lap: 1 };
  const raceEv = createWatchEvaluator(raceDesc, { readVariable: (k) => raceVars[k] });
  raceEv.sample(100);
  // Same level with smaller frameIndex (line 3109 clamp)
  raceVars = { score: 20, level: 1, lap: 1 };
  raceEv.sample(80);
  // Level transition + lap completion with smaller frameIndex (lines 3091 & 3122 clamps)
  raceVars = { score: 50, level: 2, lap: 2 };
  raceEv.sample(50);

  const raceSnap = raceEv.exportState();
  assert.ok(raceSnap.levels.every((l) => l.elapsedMs >= 0 && (l.bestLapMs === null || l.bestLapMs >= 0)));
  assert.ok(raceSnap.splitsMs.every((ms) => ms >= 0));
  assert.ok(raceSnap.bestLapMs !== null && raceSnap.bestLapMs >= 0);
  // Self-roundtrip MUST NOT throw!
  raceEv.importState(raceSnap);
  assert.deepEqual(raceEv.exportState(), raceSnap);
});

test("F3 Iter11 hardening: finite/safe-int overflow guards, seekToFrame HUD preservation, clonePlain non-finite rejection, boards[i].kind validation, and falsy schema fail-closed (oracle: self-roundtrip & Replay seekToFrame invariants + Challenger 1 Iter10 repros)", async () => {
  // 1. Valid finite IEEE-754 f64le RAM reads (-1e308 -> +1e308) with levelKey, combat.kills,
  //    kda, and frameTimeMs round-trip cleanly through importState(exportState())
  //    AND preserve getLiveWatchHud() non-null & bit-identical across createRecordedAdapter + seekToFrame(2).
  let ram = new Uint8Array(16);
  let frame = 0;
  const dv = () => new DataView(ram.buffer);
  const f64Adapter = {
    describe: () => ({ systemId: "pico8", profileId: "pico8-v1", display: { width: 8, height: 8, refreshHz: 60 } }),
    load() {
      ram = new Uint8Array(16);
      frame = 0;
      return { ok: true };
    },
    reset() {
      ram = new Uint8Array(16);
      frame = 0;
    },
    runFrame() {
      frame += 1;
      dv().setFloat64(0, frame === 1 ? -1e308 : 1e308, true);
      ram[8] = frame >= 3 ? 2 : 1;
    },
    readMemory(a, l) {
      return ram.subarray(a, a + l);
    },
    getFramebuffer() {
      return new Uint8Array(256);
    },
    snapshot() {
      return { ok: true, envelope: { schema: "id.vm-save/v1", payload: { frame, ram: Array.from(ram) } } };
    },
    restore(env) {
      frame = env.payload.frame;
      ram = Uint8Array.from(env.payload.ram);
      return { ok: true };
    },
  };

  const f64Desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter11-f64-overflow",
    systemId: "pico8",
    fields: {
      score: { domain: "ram", addr: 0, type: "f64le" },
      lvl: { domain: "ram", addr: 8, type: "u8" },
    },
    boards: [
      {
        boardId: "main",
        kind: "score",
        sort: "desc",
        value: { ref: "score" },
        metrics: {
          kdaMetric: { op: "kda", kills: { ref: "score" }, deaths: 1, assists: { ref: "score" } },
          ftMetric: { op: "frameTimeMs", frames: { ref: "score" }, hz: 1e-10 },
          ftBadHz: { op: "frameTimeMs", frames: 60, hz: 1 },
        },
      },
    ],
    lifecycle: { levelKey: { ref: "lvl" } },
    combat: { kills: { ref: "score" }, assists: { ref: "score" }, deaths: 1 },
  });

  // Direct evaluator self-roundtrip on -1e308 -> +1e308 (active level update + level transition)
  f64Adapter.load();
  const f64Ev = createWatchEvaluator(f64Desc, f64Adapter);
  f64Adapter.runFrame(); // frame 1: -1e308, lvl 1
  f64Ev.sample(1);
  f64Adapter.runFrame(); // frame 2: +1e308, lvl 1 (same level scoreDelta overflow)
  f64Ev.sample(2);
  const f64Snap2 = f64Ev.exportState();
  assert.equal(f64Snap2.levels[0].scoreDelta, 0);
  assert.equal(f64Snap2.lastCombat.kills, Number.MAX_SAFE_INTEGER);
  assert.equal(f64Snap2.lastCombat.assists, Number.MAX_SAFE_INTEGER);
  assert.equal(Number.isFinite(f64Snap2.lastCombat.kda), true);
  assert.equal(f64Snap2.lastBoards[0].metrics.kdaMetric, null);
  assert.equal(f64Snap2.lastBoards[0].metrics.ftMetric, null);
  f64Ev.importState(f64Snap2);
  assert.deepEqual(f64Ev.exportState(), f64Snap2);

  f64Adapter.runFrame(); // frame 3: +1e308, lvl 2 (level transition scoreDelta overflow)
  f64Ev.sample(3);
  const f64Snap3 = f64Ev.exportState();
  assert.equal(f64Snap3.levels.length, 2);
  assert.equal(f64Snap3.levels[0].scoreDelta, 0);
  f64Ev.importState(f64Snap3);
  assert.deepEqual(f64Ev.exportState(), f64Snap3);

  // Direct evaluateWatchExpr checks for non-finite kda & frameTimeMs
  assert.equal(
    evaluateWatchExpr({ op: "kda", kills: 1e308, deaths: 1, assists: 1e308 }, { fields: {} }),
    null,
  );
  assert.equal(
    evaluateWatchExpr({ op: "frameTimeMs", frames: 1e308, hz: 1e-10 }, { fields: {} }),
    null,
  );
  assert.equal(
    evaluateWatchExpr({ op: "frameTimeMs", frames: 60, hz: Infinity }, { fields: {}, targetHz: 60 }),
    1000,
  );

  // Exact Challenger 1 live createRecordedAdapter + seekToFrame(2) repro
  const rec = createRecordedAdapter(f64Adapter, {
    systemId: "pico8",
    profileId: "pico8-v1",
    cartridgeSha256: "a".repeat(64),
    watchDescriptor: f64Desc,
    keyframeInterval: 1,
  });
  await rec.load(new Uint8Array([1, 2, 3]));
  rec.runFrame();
  rec.runFrame();
  const hud2 = rec.getLiveWatchHud();
  assert.ok(hud2 !== null, "HUD at frame 2 must be non-null");
  assert.equal(hud2.combat.kills, Number.MAX_SAFE_INTEGER);
  assert.equal(Number.isFinite(hud2.combat.kda), true);
  rec.runFrame();
  const seekRes = await rec.seekToFrame(2);
  assert.equal(seekRes.ok, true);
  const hudAfterSeek2 = rec.getLiveWatchHud();
  assert.ok(hudAfterSeek2 !== null, "seekToFrame(2) must preserve live watch HUD (not destroy evaluator)");
  assert.deepEqual(hudAfterSeek2, hud2, "HUD after seekToFrame(2) must be bit-identical to frame 2 HUD");

  // 2. Small targetHz: 1e-10 + sample(1e20) produces safe-integer bestLapMs/elapsedMs/totalFrames
  //    and round-trips cleanly through importState(exportState())
  const tinyHzDesc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter11-tiny-hz",
    systemId: "pico8",
    targetHz: 1e-10,
    fields: {
      score: { domain: "variable", name: "score", default: 0 },
      lvl: { domain: "variable", name: "lvl", default: 1 },
      lap: { domain: "variable", name: "lap", default: 1 },
    },
    lifecycle: {
      levelKey: { ref: "lvl" },
      lapKey: { ref: "lap" },
    },
    boards: [
      {
        boardId: "main",
        kind: "time_trial",
        sort: "asc",
        value: { reg: "__elapsedMs" },
      },
    ],
  });
  let tinyVars = { score: 10, lvl: 1, lap: 1 };
  const tinyEv = createWatchEvaluator(tinyHzDesc, { readVariable: (k) => tinyVars[k] });
  tinyEv.sample(1);
  // Unsafe integer frameIndex (1e20) must be ignored in favor of safe totalFrames
  tinyEv.sample(1e20);
  assert.equal(Number.isSafeInteger(tinyEv.exportState().totalFrames), true);
  assert.equal(tinyEv.exportState().totalFrames, 1);
  // Large safe frame delta with tiny targetHz overflows MAX_SAFE_INTEGER -> clamped to MAX_SAFE_INTEGER
  tinyVars = { score: 20, lvl: 1, lap: 2 };
  tinyEv.sample(10000);
  tinyVars = { score: 30, lvl: 2, lap: 3 };
  tinyEv.sample(20000);
  const tinySnap = tinyEv.exportState();
  assert.equal(Number.isSafeInteger(tinySnap.totalFrames), true);
  assert.equal(Number.isSafeInteger(tinySnap.bestLapMs), true);
  assert.equal(tinySnap.bestLapMs, Number.MAX_SAFE_INTEGER);
  assert.ok(tinySnap.levels.every((l) => Number.isSafeInteger(l.elapsedMs) && l.elapsedMs <= Number.MAX_SAFE_INTEGER));
  assert.equal(Number.isSafeInteger(tinySnap.lastBoards[0].value), true);
  tinyEv.importState(tinySnap);
  assert.deepEqual(tinyEv.exportState(), tinySnap);

  // 3. resolveWatchDescriptor rejects non-finite numbers in params, invalid boards[0].kind,
  //    and explicit falsy schema values ("", null, false, 0)
  const validBase = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter11-clone-schema",
    systemId: "pico8",
    fields: { score: { domain: "variable", name: "score", default: 0 } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  };

  for (const badNum of [NaN, Infinity, -Infinity]) {
    assert.throws(
      () => resolveWatchDescriptor({ ...validBase, params: { x: badNum } }),
      /non-finite/i,
      `Expected resolveWatchDescriptor to reject params.x = ${badNum}`,
    );
  }

  for (const badKind of [{ notAString: 1 }, 123, [], "", "a".repeat(65)]) {
    const descWithBadKind = {
      ...validBase,
      boards: [{ boardId: "main", sort: "desc", kind: badKind, value: { ref: "score" } }],
    };
    assert.equal(validateWatchDescriptor(descWithBadKind).ok, false);
    assert.throws(
      () => resolveWatchDescriptor(descWithBadKind),
      /boards\[0\]\.kind/i,
      `Expected resolveWatchDescriptor to reject boards[0].kind = ${JSON.stringify(badKind)}`,
    );
  }

  // Param placeholder for boards[0].kind works when allowParams: true and validates default
  assert.equal(
    validateWatchDescriptor(
      {
        ...validBase,
        boards: [{ boardId: "main", sort: "desc", kind: { param: "boardKind", default: "time_trial" }, value: { ref: "score" } }],
      },
      { allowParams: true },
    ).ok,
    true,
  );
  assert.equal(
    validateWatchDescriptor(
      {
        ...validBase,
        boards: [{ boardId: "main", sort: "desc", kind: { param: "boardKind", default: "" }, value: { ref: "score" } }],
      },
      { allowParams: true },
    ).ok,
    false,
  );
  assert.equal(
    validateWatchDescriptor(
      {
        ...validBase,
        boards: [{ boardId: "main", sort: "desc", kind: { param: "boardKind", default: 42 }, value: { ref: "score" } }],
      },
      { allowParams: true },
    ).ok,
    false,
  );

  // Explicit falsy schema ("", null, false, 0) must fail closed in resolveWatchDescriptor
  for (const falsySchema of ["", null, false, 0]) {
    assert.throws(
      () => resolveWatchDescriptor({ ...validBase, schema: falsySchema }),
      /schema must be/i,
      `Expected resolveWatchDescriptor to reject explicit falsy schema = ${JSON.stringify(falsySchema)}`,
    );
  }
  // Omitted schema (undefined) still defaults cleanly to VM_WATCH_SCHEMA
  const { schema: _omitted, ...noSchemaDesc } = validBase;
  const resolvedNoSchema = resolveWatchDescriptor(noSchemaDesc);
  assert.equal(resolvedNoSchema.schema, VM_WATCH_SCHEMA);

  // All built-in patterns and 300+ built-in descriptors still resolve cleanly
  assert.equal(listWatchPatterns().length, BUILTIN_WATCH_PATTERNS.length);
  assert.ok(listWatchDescriptors().length >= 300);
  for (const pat of BUILTIN_WATCH_PATTERNS) {
    assert.equal(validateWatchDescriptor(pat, { allowParams: true }).ok, true, `pattern ${pat.descriptorId} valid`);
  }
  for (const d of BUILTIN_WATCH_DESCRIPTORS) {
    const r = resolveWatchDescriptor(d);
    assert.equal(r.schema, VM_WATCH_SCHEMA);
  }
});

test("F3 Iter12 hardening: validateWatchDescriptor deeply validates params via clonePlain identically to resolveWatchDescriptor (oracle: fail-closed validator/resolver parity)", () => {
  const base = {
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/iter12-params",
    systemId: "nes",
    fields: { score: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  };

  const badParamsCases = [
    { label: "NaN", params: { x: Number.NaN } },
    { label: "+Infinity", params: { x: Infinity } },
    { label: "-Infinity", params: { x: -Infinity } },
    { label: "function", params: { fn: () => 1 } },
    { label: "nested __proto__", params: { nested: JSON.parse('{"__proto__":{"pwned":1}}') } },
    { label: "nested symbol key", params: { nested: { [Symbol("sym")]: 1 } } },
    { label: "non-plain object", params: { d: new Date() } },
  ];

  for (const { label, params } of badParamsCases) {
    const desc = { ...base, params };
    const val = validateWatchDescriptor(desc);
    assert.equal(val.ok, false, `Expected validateWatchDescriptor to reject params (${label})`);
    assert.ok(val.errors.some((e) => e.startsWith("params:")), `Expected params error for ${label}, got: ${val.errors}`);
    assert.throws(() => resolveWatchDescriptor(desc), `Expected resolveWatchDescriptor to reject params (${label})`);
  }

  // Valid nested plain params continue to pass both validateWatchDescriptor and resolveWatchDescriptor
  const goodDesc = {
    ...base,
    params: { addr: 0x20, label: "score", arr: [1, 2], nested: { ok: true, empty: null } },
  };
  assert.deepEqual(validateWatchDescriptor(goodDesc), { ok: true, errors: [] });
  assert.equal(resolveWatchDescriptor(goodDesc).descriptorId, "test/iter12-params");
});

test("T1.03 runtime wiring: createWatchEvaluator invokes adapter.getCanonicalBoardId and adapter.getReplayMetadata (oracle: live adapter contract)", () => {
  const chip8Mod = loadMod("chip8/core/chip8_core.wasm");
  const realAdapter = createChip8Adapter({
    descriptor: defaultRegistry.get("chip8"),
    profileId: "chip8",
    coreWasmModule: chip8Mod,
  });

  let boardIdCalls = 0;
  let replayMetaCalls = 0;
  let lastSlug = null;
  const spiedAdapter = {
    ...realAdapter,
    getCanonicalBoardId(slug) {
      boardIdCalls += 1;
      lastSlug = slug;
      return realAdapter.getCanonicalBoardId(slug);
    },
    getReplayMetadata() {
      replayMetaCalls += 1;
      return realAdapter.getReplayMetadata();
    },
  };

  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/t103-adapter-wiring",
    systemId: "chip8",
    cartridgeId: "chip8/1dcell",
    fields: { score: { domain: "ram", addr: 0x200, type: "u8" } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  const ev = createWatchEvaluator(desc, spiedAdapter);
  assert.equal(boardIdCalls, 1, "adapter.getCanonicalBoardId must be invoked at runtime");
  assert.equal(replayMetaCalls, 1, "adapter.getReplayMetadata must be invoked at runtime");
  assert.equal(lastSlug, "1dcell");
  assert.equal(ev.canonicalBoardId, "system:chip8:cart:1dcell");
  assert.equal(ev.replayMetadata?.schema, "id.vm-replay/v1");
  assert.equal(ev.replayMetadata?.systemId, "chip8");

  const hud = ev.sample(1);
  assert.equal(hud.canonicalBoardId, "system:chip8:cart:1dcell");
  const fin = ev.finalize();
  assert.equal(fin.canonicalBoardId, "system:chip8:cart:1dcell");
  assert.equal(fin.replayMetadata?.schema, "id.vm-replay/v1");
  assert.equal(fin.replayMetadata?.systemId, "chip8");
});

test("Phase 5 Iter 2 regression: createWatchEvaluator rejects XSS, malformed, and oversized canonicalBoardId values fail-closed (oracle: CANONICAL_BOARD_ID_RE & BOARD_ID_RE validation)", () => {
  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test/p5i2-boardid-validation",
    systemId: "chip8",
    cartridgeId: "chip8/beacon",
    fields: { score: { domain: "variable", name: "score", default: 0 } },
    boards: [{ boardId: "main", sort: "desc", value: { ref: "score" } }],
  });

  const maliciousBoardIds = [
    "<script>alert(1)</script>\n",
    "system:chip8:cart:beacon\n",
    "system:chip8:cart:beacon;DROP",
    "system:CHIP8:cart:beacon",
    "arbitrary-board",
    "system::cart:beacon",
    `system:chip8:cart:${"a".repeat(60)}`, // > 64 chars
    "",
    12345,
    null,
  ];

  for (const badId of maliciousBoardIds) {
    const hostileAdapter = {
      readVariable: () => 42,
      getCanonicalBoardId: () => badId,
    };
    const ev = createWatchEvaluator(desc, hostileAdapter);
    assert.equal(
      ev.canonicalBoardId,
      null,
      `expected ev.canonicalBoardId to reject ${JSON.stringify(badId)}`,
    );
    const hud = ev.sample(1);
    assert.equal(
      hud.canonicalBoardId,
      undefined,
      `expected getLiveHud().canonicalBoardId to be omitted for ${JSON.stringify(badId)}`,
    );
    const fin = ev.finalize();
    assert.equal(
      fin.canonicalBoardId,
      undefined,
      `expected finalize().canonicalBoardId to be omitted for ${JSON.stringify(badId)}`,
    );
  }

  // Valid canonical board ID continues to pass
  const validAdapter = {
    readVariable: () => 42,
    getCanonicalBoardId: (slug) => `system:chip8:cart:${slug}`,
  };
  const goodEv = createWatchEvaluator(desc, validAdapter);
  assert.equal(goodEv.canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(goodEv.sample(1).canonicalBoardId, "system:chip8:cart:beacon");
  assert.equal(goodEv.finalize().canonicalBoardId, "system:chip8:cart:beacon");
});

test("R8 RAM-Watch Scale: matchTier annotation, strict precedence, autoMatchSystem safety, and live generated starter descriptors (oracle: Finding #8)", () => {
  assert.ok(
    BUILTIN_WATCH_DESCRIPTORS.length >= 300,
    `expected >= 300 built-in watch descriptors, got ${BUILTIN_WATCH_DESCRIPTORS.length}`,
  );

  // 1. Strict precedence: (systemId, sha256) > (systemId, cartridgeId) > autoMatchSystem
  const zztDemoSha = "b54610b5a52b125fa3083f38f6beec1cf2178655575fc0d60e999e2659253831";
  const exact = findWatchDescriptor({
    systemId: "zzt",
    cartridgeSha256: zztDemoSha,
    cartridgeId: "zzt/basic",
  });
  assert.equal(exact?.descriptorId, "zzt/demo");
  assert.equal(exact?.matchTier, "exact-sha");
  // descriptorSha256 must remain invariant to matchTier annotation
  assert.equal(exact.descriptorSha256, resolveWatchDescriptor("zzt/demo").descriptorSha256);

  const byCartId = findWatchDescriptor({ systemId: "zzt", cartridgeId: "zzt/demo" });
  assert.equal(byCartId?.descriptorId, "zzt/demo");
  assert.equal(byCartId?.matchTier, "cartridge-id");
  assert.equal(byCartId.descriptorSha256, exact.descriptorSha256);

  // Mismatched SHA on pinned cartridgeId fails closed (returns null)
  assert.equal(
    findWatchDescriptor({ systemId: "zmachine", cartridgeSha256: "b".repeat(64), cartridgeId: "zmachine/zork1" }),
    null,
  );

  // 2. Engine-convention autoMatchSystem patterns annotate matchTier === "system-convention"
  const autoSystems = [
    ["zzt", "pattern:zzt-world-standard"],
    ["makecode-arcade", "pattern:makecode-info-score"],
    ["zmachine", "pattern:zmachine-v3-standard"],
    ["glulx", "pattern:glulx-score-hud"],
    ["tic80", "pattern:tic80-var-hud"],
    ["liko12", "pattern:liko12-var-hud"],
    ["pyxel", "pattern:pyxel-var-hud"],
    ["lowres-nx", "pattern:lowres-nx-var-hud"],
  ];
  for (const [sysId, expectedId] of autoSystems) {
    const match = findWatchDescriptor({ systemId: sysId, cartridgeSha256: "e".repeat(64) });
    assert.equal(match?.descriptorId, expectedId, `${sysId} should auto-match ${expectedId}`);
    assert.equal(match?.matchTier, "system-convention");
  }

  // 3. Unconfigured classic consoles & telemetry/unwatched-tested VMs must remain null on unknown SHA
  const noAutoSystems = [
    "nes",
    "gb",
    "gbc",
    "gba",
    "snes",
    "genesis",
    "dos",
    "psx",
    "n64",
    "uxn",
    "vircon32",
    "microw8",
    "chip8",
    "superchip",
    "xochip",
    "pico8",
    "wasm4",
  ];
  for (const sysId of noAutoSystems) {
    assert.equal(
      findWatchDescriptor({ systemId: sysId, cartridgeSha256: "e".repeat(64) }),
      null,
      `${sysId} must not auto-match unknown ROMs`,
    );
  }

  // 4. Live verification of generated first-party MicroW8 starter descriptor (tunnel-racer)
  const startersDir = path.join(PLATFORMS_DIR, "starter-cartridges");
  const tunnelBytes = fs.readFileSync(path.join(startersDir, "microw8/tunnel-racer.uw8"));
  const tunnelSha = sha256Hex(tunnelBytes);
  const tunnelDesc = findWatchDescriptor({ systemId: "microw8", cartridgeSha256: tunnelSha });
  assert.equal(tunnelDesc?.descriptorId, "microw8/tunnel-racer");
  assert.equal(tunnelDesc?.matchTier, "exact-sha");
  const mw8 = createMicrow8Adapter(defaultRegistry.get("microw8"));
  assert.equal(mw8.load(tunnelBytes).ok, true);
  const mw8Ev = createWatchEvaluator(tunnelDesc, mw8);
  mw8Ev.sample(0);
  for (let i = 1; i <= 10; i++) {
    mw8.runFrame();
    mw8Ev.sample(i);
  }
  const mw8Fin = mw8Ev.finalize();
  assert.equal(mw8Fin.valid, true);
  assert.ok(mw8Fin.boards[0].value > 0, `expected tunnel-racer live distance > 0, got ${mw8Fin.boards[0].value}`);
});

test("R8 M4 hardening: findWatchDescriptor returns null on null/non-object params and fails closed on non-string cartridgeSha256 (oracle: fail-closed SHA validation)", () => {
  // Null / primitive params must return null rather than throwing TypeError
  assert.equal(findWatchDescriptor(null), null);
  assert.equal(findWatchDescriptor(undefined), null);
  assert.equal(findWatchDescriptor(42), null);
  assert.equal(findWatchDescriptor("zzt"), null);
  assert.equal(findWatchDescriptor(true), null);

  const zztDemoSha = "b54610b5a52b125fa3083f38f6beec1cf2178655575fc0d60e999e2659253831";
  const nonStringShas = [12345, 0, {}, ["abc"], [zztDemoSha], true, false, Number.NaN];

  for (const badSha of nonStringShas) {
    // Must fail closed instead of falling through to pinned cartridge-id
    assert.equal(
      findWatchDescriptor({ systemId: "zzt", cartridgeSha256: badSha, cartridgeId: "zzt/demo" }),
      null,
      `expected non-string cartridgeSha256=${JSON.stringify(badSha)} to fail closed (not match cartridge-id)`,
    );
    // Must fail closed instead of falling through to autoMatchSystem
    assert.equal(
      findWatchDescriptor({ systemId: "zzt", cartridgeSha256: badSha }),
      null,
      `expected non-string cartridgeSha256=${JSON.stringify(badSha)} to fail closed (not match autoMatchSystem)`,
    );
    assert.equal(
      findWatchDescriptor({ systemId: "zmachine", cartridgeSha256: badSha, cartridgeId: "zmachine/zork1" }),
      null,
      `expected non-string cartridgeSha256=${JSON.stringify(badSha)} on zmachine to fail closed`,
    );
  }

  // Omitted / null cartridgeSha256 still preserves normal cartridgeId & autoMatchSystem resolution
  assert.equal(
    findWatchDescriptor({ systemId: "zzt", cartridgeSha256: null, cartridgeId: "zzt/demo" })?.descriptorId,
    "zzt/demo",
  );
  assert.equal(
    findWatchDescriptor({ systemId: "zzt", cartridgeSha256: undefined, cartridgeId: "zzt/demo" })?.descriptorId,
    "zzt/demo",
  );
  assert.equal(
    findWatchDescriptor({ systemId: "zzt", cartridgeSha256: null })?.descriptorId,
    "pattern:zzt-world-standard",
  );
});

test("R8 Audit1: pattern:dos-vga-text-hud live extraction from DOS 0xB8000 VGA text VRAM (oracle: vm-watch.mjs dos_vram)", () => {
  const dos = createDosAdapter({ coreWasmModule: loadMod("dos/core/dos_core.wasm") });
  const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));
  assert.equal(dos.load(romBytes).ok, true);

  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test:dos-vga-hud-live",
    systemId: "dos",
    extends: "pattern:dos-vga-text-hud",
    params: { label: "DOS Live Score", metric: "points", maxDelta: 50000 },
  });
  const ev = createWatchEvaluator(desc, dos);

  // Write "Score: 1250  Level: 3" into 80x25 VGA text VRAM at 0xB8000 (char + attr byte pairs)
  const hud = "Score: 1250  Level: 3";
  for (let i = 0; i < hud.length; i++) {
    assert.equal(dos.writeMemory(0xb8000 + i * 2, hud.charCodeAt(i)), true);
    assert.equal(dos.writeMemory(0xb8000 + i * 2 + 1, 0x07), true);
  }

  const s0 = ev.sample(0);
  assert.equal(s0.valid, true);
  assert.equal(s0.violationsCount, 0);
  assert.equal(s0.fields.score, 1250);
  assert.equal(s0.fields.level, 3);

  // Advance HUD score to 2500 on row 0
  const hud2 = "Score: 2500  Level: 4";
  for (let i = 0; i < hud2.length; i++) {
    assert.equal(dos.writeMemory(0xb8000 + i * 2, hud2.charCodeAt(i)), true);
  }
  const s1 = ev.sample(1);
  assert.equal(s1.valid, true);
  assert.equal(s1.violationsCount, 0);
  assert.equal(s1.fields.score, 2500);
  assert.equal(s1.fields.level, 4);

  const fin = ev.finalize();
  assert.equal(fin.valid, true);
  assert.equal(fin.boards[0].value, 2500);
  assert.equal(fin.boards[0].metrics.level, 4);

  // Non-autoMatchSystem invariant: unknown DOS SHA must still return null
  assert.equal(findWatchDescriptor({ systemId: "dos", cartridgeSha256: "d".repeat(64) }), null);
});

test("R8 Audit1: pattern:uxn-varvara-zp-watch live zero-page read and halted terminal flag (oracle: vm-watch.mjs + uxn_core.wasm)", () => {
  const uxn = createUxnAdapter({ coreWasmModule: loadMod("uxn/core/uxn_core.wasm") });
  // Minimal Uxn ROM: reset vector runs on load(): LIT2 0x04d2 (1234) LIT 0x00 STZ2 (store big-endian u16 to zp 0x00), then BRK
  const zpScoreRom = new Uint8Array([
    0xa0, 0x04, 0xd2, // LIT2 0x04d2 (1234)
    0x80, 0x00,       // LIT 0x00
    0x31,             // STZ2 (0x11 | 0x20: store 0x04 at 0x00, 0xd2 at 0x01)
    0x00,             // BRK
  ]);
  assert.equal(uxn.load(zpScoreRom).ok, true);
  uxn.runFrame();

  const desc = resolveWatchDescriptor({
    schema: VM_WATCH_SCHEMA,
    descriptorId: "test:uxn-zp-live",
    systemId: "uxn",
    extends: "pattern:uxn-varvara-zp-watch",
    params: { scoreAddr: 0x00, scoreType: "u16be", label: "Uxn Live Score" },
  });
  const ev = createWatchEvaluator(desc, uxn);

  // Verify zero-page u16be written by Uxn reset vector (0x04d2 == 1234)
  const s0 = ev.sample(0);
  assert.equal(s0.valid, true);
  assert.equal(s0.violationsCount, 0);
  assert.equal(s0.fields.score, 1234);

  // Verify subsequent zero-page update via writeMemory (0x09c4 == 2500)
  assert.equal(uxn.writeMemory(0x00, 0x09), true);
  assert.equal(uxn.writeMemory(0x01, 0xc4), true);
  const s1 = ev.sample(1);
  assert.equal(s1.valid, true);
  assert.equal(s1.violationsCount, 0);
  assert.equal(s1.fields.score, 2500);

  const fin = ev.finalize();
  assert.equal(fin.valid, true);
  assert.equal(fin.boards[0].value, 2500);

  // Verify halted terminal flag behavior triggers terminal === true
  const mockHaltedAdapter = {
    readMemory: () => new Uint8Array([0x04, 0xd2]),
    getDebugState: () => ({ flags: { halted: true } }),
  };
  const ev2 = createWatchEvaluator(desc, mockHaltedAdapter);
  const tSample = ev2.sample(0);
  assert.equal(tSample.valid, true);
  assert.equal(tSample.violationsCount, 0);
  assert.equal(tSample.fields.score, 1234);
  assert.equal(tSample.fields.halted, true);
  assert.equal(tSample.terminal, true);

  // Non-autoMatchSystem invariant: unknown Uxn SHA must still return null
  assert.equal(findWatchDescriptor({ systemId: "uxn", cartridgeSha256: "c".repeat(64) }), null);
});

test("R8 Audit1: 25/25 VMs have non-zero exact-sha vendored RAM-watch coverage (oracle: vendored-cartridges.json)", () => {
  const vendoredPath = path.resolve(PLATFORMS_DIR, "../src/vendored-cartridges.json");
  const raw = JSON.parse(fs.readFileSync(vendoredPath, "utf8"));
  const carts = Array.isArray(raw) ? raw : raw.cartridges;
  assert.ok(carts.length >= 1400, `expected >= 1400 vendored cartridges, got ${carts.length}`);

  const totals = new Map();
  const covered = new Map();
  for (const c of carts) {
    const sid = c.systemId;
    totals.set(sid, (totals.get(sid) || 0) + 1);
    const match = findWatchDescriptor({
      systemId: sid,
      cartridgeSha256: c.sha256,
      cartridgeId: c.cartridgeId,
    });
    if (match && match.matchTier === "exact-sha") {
      covered.set(sid, (covered.get(sid) || 0) + 1);
    }
  }

  assert.equal(totals.size, 25, `expected 25 VMs in vendored-cartridges.json, got ${totals.size}`);
  for (const [sid, total] of totals.entries()) {
    const cov = covered.get(sid) || 0;
    assert.ok(cov > 0, `VM ${sid} has 0/${total} vendored exact-sha RAM-watch coverage`);
  }
  const totalCovered = [...covered.values()].reduce((a, b) => a + b, 0);
  assert.ok(totalCovered >= 1150, `expected >= 1150 vendored cartridges covered, got ${totalCovered}/${carts.length}`);
});






