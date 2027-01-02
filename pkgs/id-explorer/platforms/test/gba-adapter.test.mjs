import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  GBA_SYSTEM_DESCRIPTOR,
  GBA_WIDTH,
  GBA_HEIGHT,
  GBA_FB_BYTES,
  GBA_MAX_CORE_WASM_BYTES,
  GBA_MAX_FUEL_PER_FRAME,
  GBA_BUTTON,
  GBA_ROM_BASE,
  isCanonicalBase64,
  validateGbaRom,
  validateGbaCoreWasm,
  createGbaAdapter,
  createAdapter,
} from "../adapters/gba.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { buildSaveKey, createSaveEnvelope } from "../save-envelope.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(HERE, "../fixtures/gba");
const CORE_WASM_PATH = path.join(FIXTURES_DIR, "core/gba_core.wasm");

const coreWasmBytes = new Uint8Array(fs.readFileSync(CORE_WASM_PATH));
const homebrewBytes = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.gba")));
const manifest = JSON.parse(fs.readFileSync(path.join(FIXTURES_DIR, "manifest.json"), "utf8"));

function readPixel(rgba, x, y) {
  const i = (y * GBA_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

function bgr555ToRgbaExpected(c) {
  const r5 = c & 0x1f;
  const g5 = (c >> 5) & 0x1f;
  const b5 = (c >> 10) & 0x1f;
  return [(r5 << 3) | (r5 >> 2), (g5 << 3) | (g5 >> 2), (b5 << 3) | (b5 >> 2), 255];
}

function rgb555(r5, g5, b5) {
  return ((b5 & 0x1f) << 10) | ((g5 & 0x1f) << 5) | (r5 & 0x1f);
}

// Helper: minimal ARM assembler for direct CPU/SWI/PPU oracle tests.
function encodeArmImm(val) {
  const u = val >>> 0;
  for (let rot = 0; rot < 16; rot++) {
    const r = rot * 2;
    const rotated = r === 0 ? u : ((u << r) | (u >>> (32 - r))) >>> 0;
    if (rotated <= 0xff) return { imm8: rotated, rot };
  }
  throw new Error(`cannot encode imm 0x${u.toString(16)}`);
}

const enc = {
  movImm: (rd, v) => {
    const { imm8, rot } = encodeArmImm(v);
    return (0xe3a00000 | (rd << 12) | (rot << 8) | imm8) >>> 0;
  },
  addImm: (rd, rn, v, s = 0) => {
    const { imm8, rot } = encodeArmImm(v);
    return (0xe2800000 | (s << 20) | (rn << 16) | (rd << 12) | (rot << 8) | imm8) >>> 0;
  },
  subImm: (rd, rn, v, s = 0) => {
    const { imm8, rot } = encodeArmImm(v);
    return (0xe2400000 | (s << 20) | (rn << 16) | (rd << 12) | (rot << 8) | imm8) >>> 0;
  },
  addReg: (rd, rn, rm, st = 0, si = 0) =>
    (0xe0800000 | (rn << 16) | (rd << 12) | (si << 7) | (st << 5) | rm) >>> 0,
  mul: (rd, rm, rs) => (0xe0000090 | (rd << 16) | (rs << 8) | rm) >>> 0,
  mla: (rd, rm, rs, rn) => (0xe0200090 | (rd << 16) | (rn << 12) | (rs << 8) | rm) >>> 0,
  umull: (rdLo, rdHi, rm, rs) =>
    (0xe0800090 | (rdHi << 16) | (rdLo << 12) | (rs << 8) | rm) >>> 0,
  smull: (rdLo, rdHi, rm, rs) =>
    (0xe0c00090 | (rdHi << 16) | (rdLo << 12) | (rs << 8) | rm) >>> 0,
  cmpImm: (rn, v) => {
    const { imm8, rot } = encodeArmImm(v);
    return (0xe3500000 | (rn << 16) | (rot << 8) | imm8) >>> 0;
  },
  orrImm: (rd, rn, v) => {
    const { imm8, rot } = encodeArmImm(v);
    return (0xe3800000 | (rn << 16) | (rd << 12) | (rot << 8) | imm8) >>> 0;
  },
  strImm: (rd, rn, off = 0) =>
    (0xe5000000 | ((off >= 0 ? 1 : 0) << 23) | (rn << 16) | (rd << 12) | (Math.abs(off) & 0xfff)) >>>
    0,
  ldrImm: (rd, rn, off = 0) =>
    (0xe5100000 | ((off >= 0 ? 1 : 0) << 23) | (rn << 16) | (rd << 12) | (Math.abs(off) & 0xfff)) >>>
    0,
  strbImm: (rd, rn, off = 0) => (0xe5c00000 | (rn << 16) | (rd << 12) | (off & 0xfff)) >>> 0,
  ldrbImm: (rd, rn, off = 0) => (0xe5d00000 | (rn << 16) | (rd << 12) | (off & 0xfff)) >>> 0,
  strhImm: (rd, rn, off = 0) =>
    (0xe1c000b0 | (rn << 16) | (rd << 12) | (((off >> 4) & 0xf) << 8) | (off & 0xf)) >>> 0,
  ldrhImm: (rd, rn, off = 0) =>
    (0xe1d000b0 | (rn << 16) | (rd << 12) | (((off >> 4) & 0xf) << 8) | (off & 0xf)) >>> 0,
  ldrsbImm: (rd, rn, off = 0) =>
    (0xe1d000d0 | (rn << 16) | (rd << 12) | (((off >> 4) & 0xf) << 8) | (off & 0xf)) >>> 0,
  ldrshImm: (rd, rn, off = 0) =>
    (0xe1d000f0 | (rn << 16) | (rd << 12) | (((off >> 4) & 0xf) << 8) | (off & 0xf)) >>> 0,
  stmia: (rn, rlist, wb = 0) => (0xe8800000 | (wb << 21) | (rn << 16) | rlist) >>> 0,
  ldmia: (rn, rlist, wb = 0) => (0xe8900000 | (wb << 21) | (rn << 16) | rlist) >>> 0,
  mrs: (rd) => (0xe10f0000 | (rd << 12)) >>> 0,
  msrFlags: (rm) => (0xe128f000 | rm) >>> 0,
  bx: (rm) => (0xe12fff10 | rm) >>> 0,
  swi: (n) => (0xef000000 | ((n & 0xff) << 16)) >>> 0,
  b: (from, to) => (0xea000000 | (((to - (from + 8)) >> 2) & 0x00ffffff)) >>> 0,
};

function buildTestRom(words, { literalPool = [] } = {}) {
  const headerSize = 0xc0;
  const totalWords = words.length + literalPool.length;
  const buf = new Uint8Array(headerSize + totalWords * 4);
  const view = new DataView(buf.buffer);
  view.setUint32(0, enc.b(0, headerSize), true);
  buf[0xb2] = 0x96;
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - buf[i]) & 0xff;
  chk = (chk - 0x19) & 0xff;
  buf[0xbd] = chk;
  words.forEach((w, idx) => view.setUint32(headerSize + idx * 4, w >>> 0, true));
  literalPool.forEach((w, idx) =>
    view.setUint32(headerSize + (words.length + idx) * 4, w >>> 0, true)
  );
  return buf;
}

function loadRawCoreForOracle(romBytes) {
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const romPtr = ex.gba_get_rom_ptr() >>> 0;
  new Uint8Array(ex.memory.buffer).set(romBytes, romPtr);
  assert.equal(ex.gba_load_rom(romBytes.length), 0);
  return { ex, mem: new Uint8Array(ex.memory.buffer), view: new DataView(ex.memory.buffer) };
}

// ---------- 1. Contract & Licensing Tests ----------

test("Contract #1-#3: GBA descriptor, adapter contract, createAdapter parity, and manifest validate cleanly", () => {
  // Oracle: validateSystemDescriptor, assertAdapterContract, validateDiagnostics, and validateCartridgeManifest all pass.
  assert.equal(typeof createAdapter, "function");
  for (const args of [
    [],
    [undefined],
    [null],
    [{}],
    [{ seed: 99 }],
    [{ systemId: "gba" }],
    [{ coreWasmBytes }],
    [{ descriptor: GBA_SYSTEM_DESCRIPTOR }],
    [GBA_SYSTEM_DESCRIPTOR],
  ]) {
    assert.equal(assertAdapterContract(createAdapter(...args)).systemId, "gba");
  }
  assert.throws(() => createAdapter({ systemId: "nes" }), /Unsupported systemId/);
  assert.throws(() => createAdapter({ wasmBytes: coreWasmBytes }), /Unknown createGbaAdapter option/);
  assert.throws(() => createAdapter({ coreWasmBytes, extraOpt: true }), /Unknown createGbaAdapter option/);
  const descRes = validateSystemDescriptor(GBA_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.errors?.join("; "));
  assert.equal(GBA_SYSTEM_DESCRIPTOR.systemId, "gba");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.profileId, "gba-hle-homebrew");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/gba/");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.license.spdx, "MIT");

  const adapter = createGbaAdapter({ coreWasmBytes });
  const validated = assertAdapterContract(adapter);
  assert.equal(validated.systemId, "gba");
  assert.equal(validated.capabilities.stepMode, "instruction");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(diag.instructionStep, true);
  assert.equal(diag.loaded, false);

  assert.equal(Array.isArray(manifest), true);
  assert.equal(manifest.length, 1);
  const manRes = validateCartridgeManifest(manifest[0], GBA_SYSTEM_DESCRIPTOR);
  assert.equal(manRes.ok, true, manRes.errors?.join("; "));
});

test("Sandbox policy: gba.mjs contains zero ambient Node/process/dynamic-code/network/nondeterminism APIs", () => {
  // Oracle: source text of adapters/gba.mjs must match none of the forbidden sandbox patterns.
  const src = fs.readFileSync(path.resolve(HERE, "../adapters/gba.mjs"), "utf8");
  const forbidden = [
    ["node:", /node:/],
    ["getBuiltinModule", /getBuiltinModule/],
    ["readFileSync", /readFileSync/],
    ["require(", /\brequire\(/],
    ["eval(", /\beval\(/],
    ["new Function(", /new\s+Function\(/],
    ["child_process", /child_process/],
    ["fetch(", /\bfetch\(/],
    ["Math.random(", /Math\.random\(/],
    ["Date.now(", /Date\.now\(/],
    ["process.", /\bprocess\./],
    ["globalThis.process", /globalThis\.process/],
  ];
  for (const [label, re] of forbidden) {
    assert.equal(re.test(src), false, `adapters/gba.mjs must not contain forbidden pattern: ${label}`);
  }
});

test("Explicit coreWasmBytes policy: missing/invalid rejected, caller buffers cloned, resetSameRom preserves per-load core", () => {
  // Oracle:
  // 1. Omitted coreWasmBytes returns missing_core_wasm.
  // 2. Invalid coreWasmBytes type throws on create or returns invalid_input on load().
  // 3. Unknown option key throws clearly.
  // 4. External mutation of coreWasmBytes after create/load does not break load() or resetSameRom().
  // 5. eject() clears pinned core bytes so subsequent resetSameRom() returns not_loaded.
  const bare = createGbaAdapter();
  const miss = bare.load(homebrewBytes);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");

  assert.throws(() => createGbaAdapter({ coreWasmBytes: 123 }), /invalid_input/);
  assert.throws(() => createGbaAdapter({ wasmBytes: coreWasmBytes }), /Unknown createGbaAdapter option/);
  assert.throws(() => createGbaAdapter({ coreWasmBytes, extraOpt: true }), /Unknown createGbaAdapter option/);

  const badTypeLoad = bare.load(homebrewBytes, { coreWasmBytes: "not-bytes" });
  assert.equal(badTypeLoad.ok, false);
  assert.equal(badTypeLoad.code, "invalid_input");

  // Cloning at createGbaAdapter time
  const mutableCreateCore = new Uint8Array(coreWasmBytes);
  const clonedAdapter = createGbaAdapter({ coreWasmBytes: mutableCreateCore });
  mutableCreateCore.fill(0);
  assert.equal(clonedAdapter.load(homebrewBytes).ok, true);

  // Per-load coreWasmBytes + mutation + resetSameRom + eject
  const mutableLoadCore = new Uint8Array(coreWasmBytes);
  const perLoad = createGbaAdapter();
  assert.equal(perLoad.load(homebrewBytes, { coreWasmBytes: mutableLoadCore }).ok, true);
  mutableLoadCore.fill(0);
  assert.equal(perLoad.runFrame().ok, true);
  assert.equal(perLoad.getDiagnostics().frameCount, 1);

  const badOverride = perLoad.load(homebrewBytes, { coreWasmBytes: 42 });
  assert.equal(badOverride.ok, false);
  assert.equal(badOverride.code, "invalid_input");
  assert.equal(perLoad.getDiagnostics().loaded, true);

  const rst = perLoad.resetSameRom();
  assert.equal(rst.ok, true, rst.reason);
  assert.equal(perLoad.getDiagnostics().frameCount, 0);

  perLoad.eject();
  assert.equal(perLoad.resetSameRom().code, "not_loaded");
});

test("WASM core binary is strictly import-free and exposes Plaza ABI v1 metadata", () => {
  // Oracle: validateGbaCoreWasm passes, WebAssembly.Module.imports(mod) === [], plaza_abi_version() === 1.
  const check = validateGbaCoreWasm(coreWasmBytes);
  assert.equal(check.ok, true, check.reason);
  assert.equal(check.definedMemory, true);
  assert.equal(check.declaredPages, 64); // 4 MiB bounded

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.deepEqual(WebAssembly.Module.imports(mod), []);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.equal(inst.exports.gba_get_fb_len(), GBA_FB_BYTES);
  assert.equal(inst.exports.gba_get_rom_cap(), GBA_SYSTEM_DESCRIPTOR.limits.maxRomBytes);
});

// ---------- 2. Negative WASM & ROM Security Fixtures ----------

test("Negative WASM fixtures are rejected pre-compile", () => {
  // Oracle: bad-import.wasm -> imports_forbidden, oversized-mem.wasm -> memory_too_large,
  // start-section.wasm -> start_section_forbidden, truncated bytes -> truncated_header.
  const badImport = fs.readFileSync(path.join(FIXTURES_DIR, "bad-import.wasm"));
  const r1 = validateGbaCoreWasm(badImport);
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "imports_forbidden");

  const oversized = fs.readFileSync(path.join(FIXTURES_DIR, "oversized-mem.wasm"));
  const r2 = validateGbaCoreWasm(oversized);
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "memory_too_large");

  const startSec = fs.readFileSync(path.join(FIXTURES_DIR, "start-section.wasm"));
  const r3 = validateGbaCoreWasm(startSec);
  assert.equal(r3.ok, false);
  assert.equal(r3.code, "start_section_forbidden");

  assert.equal(validateGbaCoreWasm(new Uint8Array([0x00, 0x61])).code, "truncated_header");
  assert.throws(() => createGbaAdapter({ coreWasmBytes: badImport }));

  // Malformed WASM section/limits checks
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 13, 0])).code,
    "invalid_section_id"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 2, 1, 0])).code,
    "imports_forbidden"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 5, 1, 0])).code,
    "empty_memory_section"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 5, 4, 1, 0xff, 1, 1])).code,
    "invalid_memory_flags"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 5, 5, 1, 1, 1, 1, 0])).code,
    "corrupt_section"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 1, 0x80, 0x80, 0x80, 0x80, 0x10])).code,
    "overflow_leb128"
  );
});

test("Negative .gba ROM fixtures are rejected cleanly with exact error codes", () => {
  // Oracle: zero Nintendo logo bytes in homebrew.gba passes; each negative fixture fails with its exact code.
  const logoSlice = homebrewBytes.subarray(0x04, 0xa0);
  assert.equal(logoSlice.every((b) => b === 0), true, "homebrew.gba must contain zero Nintendo logo bytes");

  const ok = validateGbaRom(homebrewBytes);
  assert.equal(ok.ok, true, ok.reason);
  assert.equal(ok.title, "ID GBA HB");
  assert.equal(ok.gameCode, "IDHB");

  const adapter = createGbaAdapter({ coreWasmBytes });
  for (const [file, expectedCode] of [
    ["bad-checksum.gba", "bad_header_checksum"],
    ["bad-fixed-byte.gba", "bad_fixed_byte"],
    ["truncated.gba", "truncated_rom"],
    ["bad-entry.gba", "invalid_entry_branch"],
  ]) {
    const bytes = fs.readFileSync(path.join(FIXTURES_DIR, file));
    const v = adapter.validate(bytes);
    assert.equal(v.ok, false, `${file} should fail`);
    assert.equal(v.code, expectedCode, `${file} error code mismatch`);
    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false);
    assert.equal(loadRes.code, expectedCode);
  }

  // Conditional branch (0x0A..., 0x1A..., 0x3A...) and BLX (0xFA...) entry words must be rejected in JS & WASM.
  for (const badEntry of [0x0a00002e, 0x1a00002e, 0x3a00002e, 0xfa00002e]) {
    const copy = new Uint8Array(homebrewBytes);
    new DataView(copy.buffer).setUint32(0, badEntry, true);
    let chk = 0;
    for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - copy[i]) & 0xff;
    copy[0xbd] = (chk - 0x19) & 0xff;
    assert.equal(
      validateGbaRom(copy).code,
      "invalid_entry_branch",
      `JS validator must reject entry 0x${badEntry.toString(16)}`
    );
    const mod = new WebAssembly.Module(coreWasmBytes);
    const inst = new WebAssembly.Instance(mod, {});
    const ex = inst.exports;
    new Uint8Array(ex.memory.buffer).set(copy, ex.gba_get_rom_ptr() >>> 0);
    assert.equal(
      ex.gba_load_rom(copy.length),
      -5,
      `WASM validator must reject entry 0x${badEntry.toString(16)}`
    );
  }

  // Entry branch pointing past ROM end must fail with entry_out_of_bounds.
  const oob = new Uint8Array(homebrewBytes);
  new DataView(oob.buffer).setUint32(0, enc.b(0, 0x10000), true);
  assert.equal(validateGbaRom(oob).code, "entry_out_of_bounds");
});

// ---------- 3. Genuine homebrew.gba Execution, Input, Thumb BX, IRQ & SRAM ----------

test("homebrew.gba executes instruction-by-instruction, renders Mode 3 BGR555, responds to KEYINPUT, and writes SRAM", () => {
  // Oracle:
  // 1. step() advances PC and cycles by 1 instruction (not whole frame).
  // 2. Frame 1 renders deep navy background (rgb555(2,5,11)), cyan-blue border (rgb555(6,18,28)),
  //    and amber-gold 16x16 marker (rgb555(31,24,4)) centered at (112, 72).
  // 3. Holding RIGHT moves marker right (+2 px/frame); old left edge returns to navy.
  // 4. Pressing A executes Thumb BX color-mask subroutine, switches marker to emerald (rgb555(4,30,16)),
  //    and persists ("G", "B", count=1, x, y, colorIdx=1) in SRAM 0x0E000000.
  const adapter = createGbaAdapter({ coreWasmBytes });
  const loadRes = adapter.load(homebrewBytes, { cartId: "gba/homebrew-beacon" });
  assert.equal(loadRes.ok, true, loadRes.reason);

  const pc0 = adapter.getDiagnostics().pc;
  assert.equal(pc0, GBA_ROM_BASE);
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.ran, true);
  assert.notEqual(s1.pc, pc0);
  assert.ok(s1.cycles > 0);
  assert.equal(s1.frameCount, 0);

  const s2 = adapter.step();
  assert.equal(s2.ok, true);
  assert.ok(s2.cycles > s1.cycles);

  // Run first full frame.
  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.ran, true);
  assert.equal(f1.frameCount, 1);

  const expectedBg = bgr555ToRgbaExpected(rgb555(2, 5, 11));
  const expectedBorder = bgr555ToRgbaExpected(rgb555(6, 18, 28));
  const expectedAmber = bgr555ToRgbaExpected(rgb555(31, 24, 4));
  const expectedEmerald = bgr555ToRgbaExpected(rgb555(4, 30, 16));
  const expectedCoral = bgr555ToRgbaExpected(rgb555(31, 9, 14));

  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, GBA_WIDTH);
  assert.equal(frame1.height, GBA_HEIGHT);
  assert.equal(frame1.rgba.length, GBA_FB_BYTES);
  assert.deepEqual(readPixel(frame1.rgba, 10, 0), expectedBorder);
  assert.deepEqual(readPixel(frame1.rgba, 10, 20), expectedBg);
  assert.deepEqual(readPixel(frame1.rgba, 112, 72), expectedAmber);
  assert.deepEqual(readPixel(frame1.rgba, 127, 87), expectedAmber);
  assert.deepEqual(readPixel(frame1.rgba, 128, 72), expectedBg);

  // Hold RIGHT for 5 frames -> marker moves +10 px to x = 122!
  assert.equal(adapter.keyDown("ArrowRight"), true);
  for (let i = 0; i < 5; i++) {
    assert.equal(adapter.runFrame().ok, true);
  }
  assert.equal(adapter.keyUp("ArrowRight"), true);

  const frameRight = adapter.getFrame();
  assert.deepEqual(readPixel(frameRight.rgba, 112, 72), expectedBg, "old marker position erased");
  assert.deepEqual(readPixel(frameRight.rgba, 122, 72), expectedAmber, "marker moved right to x=122");
  assert.deepEqual(readPixel(frameRight.rgba, 137, 72), expectedAmber, "right edge of marker at x=137");

  // Initial SRAM header written by ROM ("GB", counter = 0).
  const sramBeforeA = adapter.getSramBytes();
  assert.equal(sramBeforeA[0], 0x47);
  assert.equal(sramBeforeA[1], 0x42);
  assert.equal(sramBeforeA[2], 0);

  // Press A -> cycles color via Thumb subroutine and persists to SRAM!
  adapter.setInput({ buttons: GBA_BUTTON.A });
  assert.equal(adapter.runFrame().ok, true);
  const frameA1 = adapter.getFrame();
  assert.deepEqual(readPixel(frameA1.rgba, 122, 72), expectedEmerald);
  const sramA1 = adapter.getSramBytes();
  assert.equal(sramA1[2], 1); // count = 1
  assert.equal(sramA1[3], 122); // x = 122
  assert.equal(sramA1[4], 72); // y = 72
  assert.equal(sramA1[5], 1); // colorIdx = 1

  // Release A then press A again -> count = 2, coral rose!
  adapter.setInput({ buttons: 0 });
  assert.equal(adapter.runFrame().ok, true);
  adapter.setInput({ buttons: GBA_BUTTON.A });
  assert.equal(adapter.runFrame().ok, true);
  const frameA2 = adapter.getFrame();
  assert.deepEqual(readPixel(frameA2.rgba, 122, 72), expectedCoral);
  const sramA2 = adapter.getSramBytes();
  assert.equal(sramA2[2], 2);
  assert.equal(sramA2[5], 2);

  // Pause prevents frame advance; sendText reports unsupported; eject clears state.
  const fcPaused = adapter.getDiagnostics().frameCount;
  adapter.pause();
  const pausedRes = adapter.runFrame();
  assert.equal(pausedRes.ran, false);
  assert.equal(adapter.getDiagnostics().frameCount, fcPaused);
  adapter.resume();
  assert.equal(adapter.sendText("hi").ok, false);

  const resetRes = adapter.resetSameRom();
  assert.equal(resetRes.ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
  adapter.eject();
  assert.equal(adapter.getDiagnostics().loaded, false);
});

// ---------- 4. Save / Restore Isolation & Non-Destructive Refusal ----------

test("Save envelope id.vm-save/v1 round-trips CPU/VRAM/SRAM and refuses mismatches non-destructively", () => {
  // Oracle: snapshot at emerald (x=112, count=1), advance to coral (count=2),
  // confirm wrong systemId/profileId/sha256/future stateVersion=99 leave live state intact,
  // then restore valid snapshot and confirm pixel + SRAM + frameCount match exactly.
  const adapter = createGbaAdapter({ coreWasmBytes });
  const loaded = adapter.load(homebrewBytes, { cartId: "gba/homebrew-beacon" });
  assert.equal(loaded.ok, true);
  adapter.runFrame();
  adapter.setInput({ buttons: GBA_BUTTON.A });
  adapter.runFrame();

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const env = snap.envelope;
  assert.equal(env.schema, "id.vm-save/v1");
  assert.equal(buildSaveKey(env.systemId, env.profileId, env.sha256), `id:vm:v1:gba:gba-hle-homebrew:${loaded.digest}`);
  const sramSnap = adapter.getSramBytes();
  const frameSnap = adapter.getFrame().rgba;
  const fcSnap = adapter.getDiagnostics().frameCount;

  // Advance to a different state.
  adapter.setInput({ buttons: 0 });
  adapter.runFrame();
  adapter.setInput({ buttons: GBA_BUTTON.A });
  adapter.runFrame();
  const liveBeforeRefuse = adapter.getDiagnostics().frameCount;
  assert.equal(adapter.getSramBytes()[2], 2);

  // Wrong systemId
  const wrongSys = createSaveEnvelope({
    ...env,
    systemId: "gb",
  });
  assert.equal(adapter.restore(wrongSys).code, "system_mismatch");
  assert.equal(adapter.getSramBytes()[2], 2);
  assert.equal(adapter.getDiagnostics().frameCount, liveBeforeRefuse);

  // Wrong profileId
  const wrongProf = createSaveEnvelope({
    ...env,
    profileId: "other-profile",
  });
  assert.equal(adapter.restore(wrongProf).code, "profile_mismatch");

  // Wrong sha256
  const wrongSha = createSaveEnvelope({
    ...env,
    sha256: "0".repeat(64),
  });
  assert.equal(adapter.restore(wrongSha).code, "digest_mismatch");

  // Future stateVersion 99 -> non-destructive refusal
  const futureEnv = createSaveEnvelope({
    ...env,
    stateVersion: 99,
  });
  const futRes = adapter.restore(futureEnv);
  assert.equal(futRes.ok, false);
  assert.equal(futRes.code, "future_state_version");
  assert.equal(adapter.getSramBytes()[2], 2);
  assert.equal(adapter.getDiagnostics().frameCount, liveBeforeRefuse);

  // Tampered sramSha256 and malformed sramSha256/inputMask rejected non-destructively.
  const badSramSha = createSaveEnvelope({
    ...env,
    payload: { ...env.payload, sramSha256: "f".repeat(64) },
  });
  assert.equal(adapter.restore(badSramSha).code, "digest_mismatch");
  assert.equal(adapter.getSramBytes()[2], 2);
  assert.equal(adapter.getDiagnostics().frameCount, liveBeforeRefuse);

  const malformedSramSha = createSaveEnvelope({
    ...env,
    payload: { ...env.payload, sramSha256: "not-hex" },
  });
  assert.equal(adapter.restore(malformedSramSha).code, "invalid_payload");

  const badInputMask = createSaveEnvelope({
    ...env,
    payload: { ...env.payload, inputMask: "oops" },
  });
  assert.equal(adapter.restore(badInputMask).code, "invalid_payload");
  assert.equal(adapter.getSramBytes()[2], 2);

  // Valid restore rolls back cleanly!
  assert.equal(adapter.restore(env).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, fcSnap);
  assert.deepEqual(adapter.getSramBytes().subarray(0, 6), sramSnap.subarray(0, 6));
  assert.deepEqual(adapter.getFrame().rgba, frameSnap);
});

// ---------- 5. Direct ARM7TDMI CPU, Thumb, HLE SWI, DMA & PPU Oracle Tests ----------

test("ARM7TDMI oracle: ALU, barrel shift, MUL/MLA/UMULL/SMULL, memory widths, LDM/STM, MRS/MSR", () => {
  // Oracle: execute exact ARM instruction sequence and verify registers/memory match ARMv4T spec.
  const rom = buildTestRom(
    [
      enc.movImm(0, 10),
      enc.movImm(1, 3),
      enc.addReg(2, 0, 1, 0, 2), // r2 = 10 + (3 << 2) = 22
      enc.mul(3, 0, 1), // r3 = 30
      enc.mla(4, 0, 1, 2), // r4 = 30 + 22 = 52
      enc.umull(5, 6, 0, 1), // r6:r5 = 30
      enc.ldrImm(7, 15, 0), // patch below!
      enc.ldrImm(8, 15, 0), // patch below!
      enc.smull(9, 10, 7, 8), // (-5) * 4 = -20 -> r9 = 0xFFFFFFEC, r10 = 0xFFFFFFFF
      enc.movImm(11, 0x03000000),
      enc.stmia(11, (1 << 2) | (1 << 3) | (1 << 4)), // store 22, 30, 52
      enc.ldmia(11, (1 << 0) | (1 << 1) | (1 << 12)), // load into r0, r1, r12
      enc.movImm(7, 0xff),
      enc.strhImm(7, 11, 0x20),
      enc.strbImm(7, 11, 0x24),
      enc.ldrsbImm(8, 11, 0x24), // sign-extended -1 (0xFFFFFFFF)
      enc.ldrImm(7, 15, 0), // 0x00008001
      enc.strhImm(7, 11, 0x28),
      enc.ldrshImm(9, 11, 0x28), // sign-extended 0xFFFF8001
      enc.mrs(10), // read CPSR
      enc.cmpImm(2, 22), // Z=1, C=1
      enc.mrs(12), // read CPSR with Z=1, C=1
      enc.movImm(11, 0xb0000000), // N=1, Z=0, C=1, V=1
      enc.msrFlags(11),
      enc.mrs(12), // read CPSR after MSR
      enc.b(0xc0 + 25 * 4, 0xc0 + 25 * 4), // self-loop
    ],
    {
      literalPool: [0xfffffffb, 4, 0x00008001], // -5, 4, 0x8001
    }
  );
  // Patch PC-relative literal pool offsets (words 6, 7, 16)
  const view = new DataView(rom.buffer);
  const poolOff = 0xc0 + 26 * 4;
  view.setUint32(0xc0 + 6 * 4, enc.ldrImm(7, 15, poolOff - (0xc0 + 6 * 4 + 8)), true);
  view.setUint32(0xc0 + 7 * 4, enc.ldrImm(8, 15, poolOff + 4 - (0xc0 + 7 * 4 + 8)), true);
  view.setUint32(0xc0 + 16 * 4, enc.ldrImm(7, 15, poolOff + 8 - (0xc0 + 16 * 4 + 8)), true);

  const { ex } = loadRawCoreForOracle(rom);
  // Step entry B + first 9 body instructions -> stop right after SMULL before r9/r10 are overwritten!
  for (let i = 0; i < 10; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(9) >>> 0, 0xffffffec, "SMULL low word");
  assert.equal(ex.gba_get_reg(10) >>> 0, 0xffffffff, "SMULL high word");

  // Step through MRS(12) right after CMP (13 more instructions: idx 9..21)
  for (let i = 0; i < 13; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(0) >>> 0, 22);
  assert.equal(ex.gba_get_reg(1) >>> 0, 30);
  assert.equal(ex.gba_get_reg(2) >>> 0, 22);
  assert.equal(ex.gba_get_reg(3) >>> 0, 30);
  assert.equal(ex.gba_get_reg(4) >>> 0, 52);
  assert.equal(ex.gba_get_reg(5) >>> 0, 30);
  assert.equal(ex.gba_get_reg(6) >>> 0, 0);
  assert.equal(ex.gba_get_reg(8) >>> 0, 0xffffffff);
  assert.equal(ex.gba_get_reg(9) >>> 0, 0xffff8001);
  assert.equal(ex.gba_get_reg(10) >>> 0, 0x1f); // SYS mode
  assert.equal((ex.gba_get_reg(12) >>> 30) & 1, 1); // Z=1
  assert.equal((ex.gba_get_reg(12) >>> 29) & 1, 1); // C=1

  // Step MOV r11, #0xB0000000; MSR CPSR_f, r11; MRS r12, CPSR
  for (let i = 0; i < 3; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(12) >>> 0, 0xb000001f, "MSR updated N=1, Z=0, C=1, V=1 while preserving SYS mode");
});

test("HLE SWI oracle: Div, DivArm, Sqrt, CpuSet, CpuFastSet, and div-by-zero safety", () => {
  // Oracle: SWI 0x06(100, 7) -> q=14, r=2, |q|=14; SWI 0x07(7, 100) -> q=14, r=2, |q|=14;
  // SWI 0x08(144) -> 12; SWI 0x06(144, 0) -> r0=0xFFFFFFFF, r1=144, r3=1 (no trap);
  // SWI 0x0B fill 4 words; SWI 0x0C fast fill 8 words.
  const words = [
    enc.movImm(0, 100),
    enc.movImm(1, 7),
    enc.swi(0x06), // r0=14, r1=2, r3=14
    enc.movImm(0, 7),
    enc.movImm(1, 100),
    enc.swi(0x07), // DivArm: r1/r0 = 100/7 -> r0=14, r1=2, r3=14
    enc.movImm(0, 144),
    enc.swi(0x08), // r0=12
    enc.movImm(0, 144),
    enc.movImm(1, 0),
    enc.swi(0x06), // div by zero: r0=0xFFFFFFFF, r1=144, r3=1
    // SWI 0x0B fill 4 words at 0x02000000 with 0xAB
    enc.movImm(6, 0x03000000),
    enc.movImm(7, 0xab),
    enc.strImm(7, 6, 0),
    enc.addImm(0, 6, 0),
    enc.movImm(1, 0x02000000),
    enc.movImm(2, 4),
    enc.orrImm(2, 2, 1 << 26),
    enc.orrImm(2, 2, 1 << 24),
    enc.swi(0x0b),
    enc.ldrImm(8, 1, 12), // 4th filled word = 0xAB
    // SWI 0x0C fast fill 8 words at 0x02000100 with 0xAB
    enc.movImm(1, 0x02000000),
    enc.orrImm(1, 1, 0x100),
    enc.movImm(2, 8),
    enc.orrImm(2, 2, 1 << 24),
    enc.swi(0x0c),
    enc.ldrImm(9, 1, 28), // 8th word = 0xAB
    enc.b(0xc0 + 27 * 4, 0xc0 + 27 * 4),
  ];

  const rom = buildTestRom(words);
  const { ex } = loadRawCoreForOracle(rom);
  ex.gba_step_instruction(); // entry B
  ex.gba_step_instruction(); // r0=100
  ex.gba_step_instruction(); // r1=7
  ex.gba_step_instruction(); // SWI 0x06
  assert.equal(ex.gba_get_reg(0) >>> 0, 14);
  assert.equal(ex.gba_get_reg(1) >>> 0, 2);
  assert.equal(ex.gba_get_reg(3) >>> 0, 14);

  ex.gba_step_instruction(); // r0=7
  ex.gba_step_instruction(); // r1=100
  ex.gba_step_instruction(); // SWI 0x07 (DivArm)
  assert.equal(ex.gba_get_reg(0) >>> 0, 14);
  assert.equal(ex.gba_get_reg(1) >>> 0, 2);
  assert.equal(ex.gba_get_reg(3) >>> 0, 14);

  ex.gba_step_instruction(); // r0=144
  ex.gba_step_instruction(); // SWI 0x08
  assert.equal(ex.gba_get_reg(0) >>> 0, 12);

  ex.gba_step_instruction(); // r0=144
  ex.gba_step_instruction(); // r1=0
  ex.gba_step_instruction(); // SWI 0x06 div-by-zero
  assert.equal(ex.gba_get_reg(0) >>> 0, 0xffffffff);
  assert.equal(ex.gba_get_reg(1) >>> 0, 144);
  assert.equal(ex.gba_get_reg(3) >>> 0, 1);

  for (let i = 0; i < 20; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(8) >>> 0, 0xab);
  assert.equal(ex.gba_get_reg(9) >>> 0, 0xab);
});

test("Thumb + ARM BX round-trip and Mode 4 / Mode 0 / Forced Blank PPU oracles", () => {
  // Oracle 1: ARM enters Thumb via BX (CPSR.T === 1), runs MOV/ADD/LSL/PUSH/POP/SWI(Sqrt), returns to ARM (CPSR.T === 0).
  const buf = new Uint8Array(0x200);
  const view = new DataView(buf.buffer);
  view.setUint32(0, enc.b(0, 0xc0), true);
  buf[0xb2] = 0x96;
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - buf[i]) & 0xff;
  chk = (chk - 0x19) & 0xff;
  buf[0xbd] = chk;

  // ARM at 0xC0: jump to Thumb at 0x080000E1
  view.setUint32(0xc0, enc.ldrImm(0, 15, 0x0c), true); // [0xD4] = 0x080000E1
  view.setUint32(0xc4, enc.movImm(14, 0x08000000), true);
  view.setUint32(0xc8, enc.orrImm(14, 14, 0xd0), true); // return addr = 0x080000D0
  view.setUint32(0xcc, enc.bx(0), true);
  view.setUint32(0xd0, enc.b(0xd0, 0xd0), true);
  view.setUint32(0xd4, 0x080000e1, true);

  // Thumb at 0xE0:
  view.setUint16(0xe0, 0x2009, true); // MOV r0, #9
  view.setUint16(0xe2, 0x3007, true); // ADD r0, #7 -> 16
  view.setUint16(0xe4, 0xb401, true); // PUSH {r0}
  view.setUint16(0xe6, 0x2000, true); // MOV r0, #0
  view.setUint16(0xe8, 0xbc01, true); // POP {r0} -> 16
  view.setUint16(0xea, 0xdf08, true); // SWI 0x08 (Sqrt) -> 4
  view.setUint16(0xec, 0x00c0, true); // LSL r0, r0, #3 -> 32
  view.setUint16(0xee, 0x4770, true); // BX lr -> back to ARM at 0x080000D0

  const { ex } = loadRawCoreForOracle(buf);
  ex.gba_step_instruction(); // entry B
  ex.gba_step_instruction(); // LDR r0
  ex.gba_step_instruction(); // MOV lr
  ex.gba_step_instruction(); // ORR lr
  ex.gba_step_instruction(); // BX r0 -> enters Thumb!
  assert.equal((ex.gba_get_cpsr() & (1 << 5)) !== 0, true, "must enter Thumb mode");
  for (let i = 0; i < 8; i++) ex.gba_step_instruction();
  assert.equal((ex.gba_get_cpsr() & (1 << 5)) === 0, true, "must return to ARM mode");
  assert.equal(ex.gba_get_reg(0) >>> 0, 32);

  // Oracle 2: Mode 4 paletted bitmap (page 1 via DISPCNT bit 4) renders exact BGR555 palette entry.
  const palColor = rgb555(5, 25, 31);
  const mode4Rom = buildTestRom([
    enc.movImm(0, 0x04000000),
    enc.movImm(1, 0x14), // Mode 4 + page 1
    enc.orrImm(1, 1, 0x0400), // + BG2 enable = 0x0414
    enc.strhImm(1, 0, 0),
    enc.movImm(2, 0x05000000),
    enc.movImm(3, palColor & 0xff),
    enc.orrImm(3, 3, palColor & 0xff00),
    enc.strhImm(3, 2, 2), // palette index 1
    enc.movImm(4, 0x06000000),
    enc.orrImm(4, 4, 0xa000), // page 1 = 0x0600A000
    enc.movImm(5, 0x01),
    enc.orrImm(5, 5, 0x0100), // pixels (0,0) and (1,0) = index 1
    enc.strhImm(5, 4, 0),
    enc.b(0xc0 + 13 * 4, 0xc0 + 13 * 4),
  ]);
  const m4 = loadRawCoreForOracle(mode4Rom);
  m4.ex.gba_run_frame(400_000);
  const m4Fb = new Uint8Array(m4.ex.memory.buffer, m4.ex.gba_get_fb_ptr(), GBA_FB_BYTES);
  assert.deepEqual(readPixel(m4Fb, 0, 0), bgr555ToRgbaExpected(palColor));
  assert.deepEqual(readPixel(m4Fb, 1, 0), bgr555ToRgbaExpected(palColor));

  // Oracle 3: Mode 0 4bpp tiled BG0 with BG0HOFS=1 renders tile pixel shifted left by 1.
  const tileColor = rgb555(31, 0, 31);
  const backdropColor = rgb555(0, 0, 4);
  const mode0Rom = buildTestRom([
    enc.movImm(0, 0x04000000),
    enc.movImm(1, 0x0100), // Mode 0 + BG0 enable
    enc.strhImm(1, 0, 0),
    enc.movImm(1, 16 << 8), // BG0CNT: char base 0, screen base 16 (0x06008000)
    enc.strhImm(1, 0, 8), // BG0CNT
    enc.movImm(1, 1),
    enc.strhImm(1, 0, 0x10), // BG0HOFS = 1
    enc.movImm(2, 0x05000000),
    enc.movImm(3, backdropColor),
    enc.strhImm(3, 2, 0), // pal[0]
    enc.movImm(3, tileColor & 0xff),
    enc.orrImm(3, 3, tileColor & 0xff00),
    enc.strhImm(3, 2, 2), // pal[1]
    enc.movImm(4, 0x06000000),
    enc.movImm(5, 0x11), // tile 1 row 0 pixels 0 & 1 = color 1
    enc.strhImm(5, 4, 32),
    enc.movImm(4, 0x06000000),
    enc.orrImm(4, 4, 0x8000), // screen base 16 = 0x06008000
    enc.movImm(5, 1), // map[0] = tile 1
    enc.strhImm(5, 4, 0),
    enc.b(0xc0 + 20 * 4, 0xc0 + 20 * 4),
  ]);
  const m0 = loadRawCoreForOracle(mode0Rom);
  m0.ex.gba_run_frame(400_000);
  const m0Fb = new Uint8Array(m0.ex.memory.buffer, m0.ex.gba_get_fb_ptr(), GBA_FB_BYTES);
  // With BG0HOFS=1, pixel (0,0) samples tile px=1 (tileColor) and pixel (1,0) samples px=2 (backdropColor)
  assert.deepEqual(readPixel(m0Fb, 0, 0), bgr555ToRgbaExpected(tileColor));
  assert.deepEqual(readPixel(m0Fb, 1, 0), bgr555ToRgbaExpected(backdropColor));

  // Oracle 4: Forced blank (DISPCNT=0x0080) fills screen with white (255,255,255,255).
  const blankRom = buildTestRom([enc.b(0xc0, 0xc0)]);
  const blk = loadRawCoreForOracle(blankRom);
  blk.ex.gba_run_frame(400_000);
  const blkFb = new Uint8Array(blk.ex.memory.buffer, blk.ex.gba_get_fb_ptr(), GBA_FB_BYTES);
  assert.deepEqual(readPixel(blkFb, 100, 80), [255, 255, 255, 255]);
});

test("DMA3 immediate copy oracle moves 32-bit words from IWRAM into EWRAM", () => {
  // Oracle: write 0x00001234 -> 0x03000200, trigger DMA3 immediate 32-bit copy of 1 word to 0x02000200, read back.
  const rom = buildTestRom([
    enc.movImm(0, 0x03000000),
    enc.orrImm(0, 0, 0x200), // 0x03000200
    enc.movImm(1, 0x1200),
    enc.orrImm(1, 1, 0x34),
    enc.strImm(1, 0, 0),
    enc.movImm(2, 0x04000000),
    enc.addImm(2, 2, 0xd4), // DMA3SAD
    enc.strImm(0, 2, 0), // SAD = 0x03000200
    enc.movImm(3, 0x02000000),
    enc.orrImm(3, 3, 0x200), // 0x02000200
    enc.strImm(3, 2, 4), // DAD = 0x02000200
    enc.movImm(4, 1),
    enc.strhImm(4, 2, 8), // CNT_L = 1
    enc.movImm(4, 0x8400), // Enable + 32-bit immediate
    enc.strhImm(4, 2, 10), // CNT_H
    enc.ldrImm(5, 3, 0), // r5 = [0x02000200]
    enc.b(0xc0 + 16 * 4, 0xc0 + 16 * 4),
  ]);
  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 18; i++) ex.gba_step_instruction(); // 1 entry B + 17 body instructions
  assert.equal(ex.gba_get_reg(5) >>> 0, 0x1234);
});

// ---------- 6. Round 2 Regression Tests ----------

test("Regression: DMA3 self-triggering write does not recurse or crash", () => {
  // Oracle: DMA3 copies 0x84008400 onto IO_DMA3CNT_L/H (0x040000DC); re-entrancy guard prevents stack overflow.
  const rom = buildTestRom(
    [
      enc.movImm(0, 0x03000000),
      enc.orrImm(0, 0, 0x200),
      enc.ldrImm(1, 15, 0), // patched to literalPool[0] = 0x84008400
      enc.strImm(1, 0, 0),
      enc.movImm(2, 0x04000000),
      enc.addImm(2, 2, 0xd4), // DMA3SAD
      enc.strImm(0, 2, 0), // SAD = 0x03000200
      enc.addImm(3, 2, 8), // DAD = 0x040000DC (DMA3CNT_L/H)
      enc.strImm(3, 2, 4),
      enc.movImm(4, 1),
      enc.strhImm(4, 2, 8), // CNT_L = 1
      enc.movImm(4, 0x8400), // Enable + 32-bit immediate
      enc.strhImm(4, 2, 10), // trigger self-writing DMA3
      enc.movImm(5, 0x55), // must still execute cleanly!
      enc.b(0xc0 + 14 * 4, 0xc0 + 14 * 4),
    ],
    { literalPool: [0x84008400] }
  );
  const poolOff = 0xc0 + 15 * 4;
  new DataView(rom.buffer).setUint32(
    0xc0 + 2 * 4,
    enc.ldrImm(1, 15, poolOff - (0xc0 + 2 * 4 + 8)),
    true
  );

  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 16; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(5) >>> 0, 0x55);
});

test("Regression: 8-bit IO_IF write-1-to-clear preserves untouched byte", () => {
  // Oracle: VBlank IRQ raises IF bit 0 (0x0001) and DMA3 IRQ raises IF bit 11 (0x0800) -> IF=0x0801.
  // Byte write 0x01 to 0x04000202 clears bit 0 only (IF=0x0800).
  // Byte write 0x08 to 0x04000203 clears bit 11 only (IF=0x0000).
  // Note: SWI 0x02 Halt wakes on (IE & IF) != 0, so enable IE = 1 before Halt.
  const rom = buildTestRom([
    enc.movImm(0, 0x04000000),
    enc.addImm(6, 0, 0x200), // r6 = 0x04000200
    enc.movImm(1, 0x0001),
    enc.strhImm(1, 6, 0), // IE = VBlank (0x0001)
    enc.movImm(1, 0x0008),
    enc.strhImm(1, 0, 0x04), // DISPSTAT VBlank IRQ enable
    enc.addImm(2, 0, 0xd4),
    enc.movImm(3, 0x03000000),
    enc.strImm(3, 2, 0),
    enc.movImm(3, 0x02000000),
    enc.strImm(3, 2, 4),
    enc.movImm(4, 1),
    enc.strhImm(4, 2, 8),
    enc.movImm(4, 0xc400), // DMA3 IRQ -> IF |= 0x0800
    enc.strhImm(4, 2, 10),
    enc.swi(0x02), // Halt until VBlank sets IF |= 0x0001 -> IF == 0x0801
    enc.ldrhImm(7, 6, 2), // r7 = 0x0801
    enc.movImm(4, 0x01),
    enc.strbImm(4, 6, 2), // clear low byte bit 0 only
    enc.ldrhImm(8, 6, 2), // r8 = 0x0800
    enc.movImm(4, 0x08),
    enc.strbImm(4, 6, 3), // clear high byte bit 11 only
    enc.ldrhImm(9, 6, 2), // r9 = 0x0000
    enc.b(0xc0 + 23 * 4, 0xc0 + 23 * 4),
  ]);
  const r = loadRawCoreForOracle(rom);
  assert.equal(r.ex.gba_run_frame(400_000), 1);
  assert.equal(r.ex.gba_get_reg(7) >>> 0, 0x0801);
  assert.equal(r.ex.gba_get_reg(8) >>> 0, 0x0800);
  assert.equal(r.ex.gba_get_reg(9) >>> 0, 0x0000);
});

test("Regression: Thumb UDF (0xDE00) sets last_error=10 instead of branching as BAL", () => {
  // Oracle: Thumb 0xDE00 must set last_error=10 (invalid_instruction) and advance PC by 2 (0x080000E2).
  const buf = new Uint8Array(0x100);
  const view = new DataView(buf.buffer);
  view.setUint32(0, enc.b(0, 0xc0), true);
  buf[0xb2] = 0x96;
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - buf[i]) & 0xff;
  buf[0xbd] = (chk - 0x19) & 0xff;

  view.setUint32(0xc0, enc.ldrImm(0, 15, 0x04), true); // [0xCC] = 0x080000E1
  view.setUint32(0xc4, enc.bx(0), true);
  view.setUint32(0xc8, 0, true);
  view.setUint32(0xcc, 0x080000e1, true);
  view.setUint16(0xe0, 0xdefe, true); // UDF #-2 (would infinite-loop if treated as BAL!)

  const { ex } = loadRawCoreForOracle(buf);
  ex.gba_step_instruction(); // entry B
  ex.gba_step_instruction(); // LDR r0
  ex.gba_step_instruction(); // BX r0 -> Thumb at 0x080000E0
  ex.gba_step_instruction(); // UDF 0xDEFE
  assert.equal(ex.gba_get_last_error() >>> 0, 10);
  assert.equal(ex.gba_get_pc() >>> 0, 0x080000e2);
});

test("Regression: ARM LDM/STM empty rlist and non-lowest STM base writeback", () => {
  // Oracle:
  // 1. STMIA r1!, {} stores orig_pc+12 and advances r1 by +0x40.
  // 2. STMIA r1!, {r0, r1} (r1 NOT lowest) stores updated base (base+8).
  // 3. STMIA r0!, {r0, r1} (r0 IS lowest) stores old base.
  const rom = buildTestRom([
    enc.movImm(1, 0x03000000),
    enc.orrImm(1, 1, 0x100), // r1 = 0x03000100
    enc.stmia(1, 0, 1), // empty rlist: stores PC+12 at 0x03000100, r1 -> 0x03000140
    enc.movImm(0, 0x11),
    enc.stmia(1, (1 << 0) | (1 << 1), 1), // r1 non-lowest -> stores 0x03000148 at 0x03000144
    enc.ldrImm(2, 1, -4), // r2 = [0x03000144] (updated base 0x03000148)
    enc.movImm(0, 0x03000000),
    enc.orrImm(0, 0, 0x200), // r0 = 0x03000200
    enc.stmia(0, (1 << 0) | (1 << 1), 1), // r0 lowest -> stores OLD base 0x03000200 at 0x03000200
    enc.ldrImm(3, 0, -8), // r3 = [0x03000200] (old base 0x03000200)
    enc.b(0xc0 + 10 * 4, 0xc0 + 10 * 4),
  ]);
  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 12; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(2) >>> 0, 0x03000148);
  assert.equal(ex.gba_get_reg(3) >>> 0, 0x03000200);
  // Check empty STMIA stored (orig_pc + 12) = (0x080000C8 + 12) = 0x080000D4 at 0x03000100
  const romLoad = buildTestRom([
    enc.movImm(1, 0x03000000),
    enc.orrImm(1, 1, 0x100),
    enc.stmia(1, 0, 1), // stores 0x080000D4 at 0x03000100, r1 -> 0x03000140
    enc.ldrImm(4, 1, -0x40), // read back stored PC+12
    enc.b(0xc0 + 4 * 4, 0xc0 + 4 * 4),
  ]);
  const r2 = loadRawCoreForOracle(romLoad);
  for (let i = 0; i < 6; i++) r2.ex.gba_step_instruction();
  assert.equal(r2.ex.gba_get_reg(1) >>> 0, 0x03000140);
  assert.equal(r2.ex.gba_get_reg(4) >>> 0, 0x080000d4);
});

test("Regression: gba_load_state rejects invalid line_cycles/vcount without mutating last_error; gba_run_frame(0) & -1", () => {
  // Oracle:
  // 1. Tampered line_cycles=1232 and vcount=228 return -8 without mutating last_error.
  // 2. gba_run_frame(0) returns 0 with last_error=9 (fuel_exhausted).
  // 3. gba_run_frame(-1) is capped to 2_000_000 and completes safely without hanging.
  const rom = buildTestRom([enc.b(0xc0, 0xc0)]);
  const { ex, mem, view } = loadRawCoreForOracle(rom);

  assert.equal(ex.gba_get_last_error(), 0);
  const stateLen = ex.gba_save_state() >>> 0;
  const statePtr = ex.gba_get_state_ptr() >>> 0;
  const savedCopy = new Uint8Array(mem.subarray(statePtr, statePtr + stateLen));

  // Tampered line_cycles == 1232
  mem.set(savedCopy, statePtr);
  view.setUint32(statePtr + 116, 1232, true);
  assert.equal(ex.gba_load_state(stateLen), -8);
  assert.equal(ex.gba_get_last_error(), 0, "rejected gba_load_state must not mutate live last_error");

  // Tampered vcount == 228
  mem.set(savedCopy, statePtr);
  view.setUint32(statePtr + 112, 228, true);
  assert.equal(ex.gba_load_state(stateLen), -8);
  assert.equal(ex.gba_get_last_error(), 0);

  // gba_run_frame(0) must NOT silently substitute 400_000
  assert.equal(ex.gba_run_frame(0), 0);
  assert.equal(ex.gba_get_last_error(), 9);

  // gba_run_frame(-1) (0xFFFFFFFF) must be capped cleanly and complete on self-loop ROM
  assert.equal(ex.gba_run_frame(-1), 1);
});

// ---------- 7. Round 2 Consolidated Audit Regression Tests (Findings #1-#11) ----------

function makeMulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0);
  };
}

function encodeLebU32(val) {
  const out = [];
  let v = val >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}

function makeWasmSection(id, body) {
  return [id, ...encodeLebU32(body.length), ...body];
}

function makeWasmString(str) {
  const bytes = Array.from(Buffer.from(str, "utf8"));
  return [...encodeLebU32(bytes.length), ...bytes];
}

function recomputeHeaderChecksum(rom) {
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) chk = (chk - rom[i]) & 0xff;
  rom[0xbd] = (chk - 0x19) & 0xff;
}

test("Regression #1: IO region 0x04 does not mirror past 0x400 and SWI 0x0B/0x0C cannot amplify DMA", () => {
  // Oracle:
  // 1. Reads from 0x04000530 (mirrored KEYINPUT offset +0x400) return 0, not 0x03FF.
  // 2. Writes to 0x04000400 do not alter DISPCNT at 0x04000000.
  // 3. SWI 0x0C (CpuFastSet) & SWI 0x0B (CpuSet) filling 0x20000 words of 0x84000000 into 0x040000B0 / 0x040000DC
  //    trigger zero DMA amplification, advance <= CYCLES_PER_FRAME cycles in 1 step, and finish well under 200ms.
  const rom = buildTestRom(
    [
      // Test non-mirroring read/write above 0x040003FF
      enc.movImm(0, 0x04000000),
      enc.movImm(1, 0x0400),
      enc.orrImm(1, 1, 0x0003), // Mode 3 + BG2 = 0x0403
      enc.strhImm(1, 0, 0), // write DISPCNT = 0x0403
      enc.movImm(2, 0x04000000),
      enc.orrImm(2, 2, 0x400), // 0x04000400 (out of 1 KiB IO range)
      enc.movImm(3, 0x0080),
      enc.strhImm(3, 2, 0), // must be no-op, NOT clobber DISPCNT!
      enc.ldrhImm(4, 0, 0), // r4 = DISPCNT (must remain 0x0403)
      enc.orrImm(2, 2, 0x100), // 0x04000500
      enc.ldrhImm(5, 2, 0x30), // r5 = [0x04000530] (must be 0, not mirrored KEYINPUT 0x03FF)
      enc.orrImm(0, 0, 0x100), // 0x04000100
      enc.ldrhImm(6, 0, 0x30), // r6 = [0x04000130] (must be valid KEYINPUT 0x03FF)
      // Set up CpuFastSet amplification payload (0x84000000) in IWRAM 0x03000200
      enc.movImm(7, 0x03000000),
      enc.orrImm(7, 7, 0x200),
      enc.ldrImm(8, 15, 0), // idx 15: patched to literalPool[0] = 0x84000000
      enc.strImm(8, 7, 0),
      // SWI 0x0C: r0=src, r1=0x040000B0, r2=(1<<24)|0x20000
      enc.addImm(0, 7, 0),
      enc.movImm(1, 0x04000000),
      enc.orrImm(1, 1, 0xb0),
      enc.ldrImm(2, 15, 0), // idx 20: patched to literalPool[1] = 0x01020000
      enc.swi(0x0c), // idx 21
      // SWI 0x0B: r0=src, r1=0x040000DC, r2=(1<<26)|(1<<24)|0x20000
      enc.addImm(0, 7, 0),
      enc.movImm(1, 0x04000000),
      enc.orrImm(1, 1, 0xdc),
      enc.ldrImm(2, 15, 0), // idx 25: patched to literalPool[2] = 0x05020000
      enc.swi(0x0b), // idx 26
      enc.b(0xc0 + 27 * 4, 0xc0 + 27 * 4), // idx 27
    ],
    { literalPool: [0x84000000, 0x01020000, 0x05020000] }
  );
  const view = new DataView(rom.buffer);
  const poolOff = 0xc0 + 28 * 4;
  view.setUint32(0xc0 + 15 * 4, enc.ldrImm(8, 15, poolOff - (0xc0 + 15 * 4 + 8)), true);
  view.setUint32(0xc0 + 20 * 4, enc.ldrImm(2, 15, poolOff + 4 - (0xc0 + 20 * 4 + 8)), true);
  view.setUint32(0xc0 + 25 * 4, enc.ldrImm(2, 15, poolOff + 8 - (0xc0 + 25 * 4 + 8)), true);

  const { ex } = loadRawCoreForOracle(rom);
  // Step entry B + first 21 instructions (idx 0..20, stopping right before SWI 0x0C at idx 21)
  for (let i = 0; i < 22; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(4) >>> 0, 0x0403, "write to 0x04000400 must not mirror into DISPCNT");
  assert.equal(ex.gba_get_reg(5) >>> 0, 0, "read from 0x04000530 must return 0 (no IO mirror)");
  assert.equal(ex.gba_get_reg(6) >>> 0, 0x03ff, "valid KEYINPUT read at 0x04000130 must still work");

  const cycBefore0C = ex.gba_get_cycles() >>> 0;
  const t0 = performance.now();
  ex.gba_step_instruction(); // SWI 0x0C
  const dt0C = performance.now() - t0;
  const delta0C = ((ex.gba_get_cycles() >>> 0) - cycBefore0C) >>> 0;
  assert.ok(delta0C <= 280_896, `SWI 0x0C must not amplify cycles (got ${delta0C})`);
  assert.ok(dt0C < 200, `SWI 0x0C must finish rapidly without DoS stall (took ${dt0C.toFixed(1)}ms)`);

  for (let i = 0; i < 4; i++) ex.gba_step_instruction();
  const cycBefore0B = ex.gba_get_cycles() >>> 0;
  const t1 = performance.now();
  ex.gba_step_instruction(); // SWI 0x0B
  const dt0B = performance.now() - t1;
  const delta0B = ((ex.gba_get_cycles() >>> 0) - cycBefore0B) >>> 0;
  assert.ok(delta0B <= 280_896, `SWI 0x0B must not amplify cycles (got ${delta0B})`);
  assert.ok(dt0B < 200, `SWI 0x0B must finish rapidly without DoS stall (took ${dt0B.toFixed(1)}ms)`);
});

test("Regression #2: ARM LDM S=1 + R15 writeback ordering and User-bank LDM/STM S=1", () => {
  // Oracle:
  // 1. In MODE_IRQ (sp_irq=0x03007F9C, sp_usr=0x03007F00, spsr_irq=MODE_SYS),
  //    STMIA r0, {sp, lr}^ stores sp_usr & lr_usr (NOT sp_irq/lr_irq).
  // 2. LDMIA r1, {sp, lr}^ updates sp_usr & lr_usr without altering sp_irq/lr_irq.
  // 3. LDMFD sp!, {pc}^ updates sp_irq -> 0x03007FA0 BEFORE restoring MODE_SYS (preserving sp_usr).
  // 4. Empty-rlist LDMFD sp!, {}^ also updates sp_irq (+0x40) BEFORE restoring MODE_SYS.
  const msrCpsrC = (imm8) => (0xe321f000 | (imm8 & 0xff)) >>> 0;
  const msrSpsrC = (imm8) => (0xe361f000 | (imm8 & 0xff)) >>> 0;
  const stmiaUser = (rn, rlist) => (0xe8c00000 | (rn << 16) | rlist) >>> 0;
  const ldmiaUser = (rn, rlist) => (0xe8d00000 | (rn << 16) | rlist) >>> 0;
  const ldmfdS = (rn, rlist, wb = 1) => (0xe8d00000 | (wb << 21) | (rn << 16) | rlist) >>> 0;

  const afterRetAddr = 0x080000c0 + 21 * 4;
  const afterEmptyAddr = 0x080000c0 + 30 * 4;

  const rom = buildTestRom(
    [
      // In MODE_SYS: set lr_usr = 0x11000000, keep sp_usr = 0x03007F00
      enc.movImm(14, 0x11000000),
      // Prepare new usr {sp, lr} values at 0x03000120: [0x03007E80, 0x22000000]
      enc.movImm(1, 0x03000000),
      enc.orrImm(1, 1, 0x120),
      enc.ldrImm(2, 15, 0), // literalPool[0] = 0x03007E80
      enc.movImm(3, 0x22000000),
      enc.strImm(2, 1, 0),
      enc.strImm(3, 1, 4),
      // Switch to MODE_IRQ (0x12), set SPSR_irq = MODE_SYS (0x1F)
      msrCpsrC(0x12),
      msrSpsrC(0x1f),
      enc.movImm(14, 0x44000000), // lr_irq
      // 1) STMIA r0, {sp, lr}^ into 0x03000100 -> must store sp_usr (0x03007F00) & lr_usr (0x11000000)
      enc.movImm(0, 0x03000000),
      enc.orrImm(0, 0, 0x100),
      stmiaUser(0, (1 << 13) | (1 << 14)),
      enc.ldrImm(4, 0, 0), // r4 = stored sp_usr (0x03007F00)
      enc.ldrImm(5, 0, 4), // r5 = stored lr_usr (0x11000000)
      // 2) LDMIA r1, {sp, lr}^ -> updates sp_usr=0x03007E80, lr_usr=0x22000000; sp_irq remains 0x03007FA0
      ldmiaUser(1, (1 << 13) | (1 << 14)),
      // 3) Push afterRetAddr onto sp_irq (0x03007F9C) and run LDMFD sp!, {pc}^
      enc.subImm(13, 13, 4), // sp_irq = 0x03007F9C
      enc.ldrImm(6, 15, 0), // literalPool[1] = afterRetAddr
      enc.strImm(6, 13, 0),
      ldmfdS(13, 1 << 15, 1), // returns to MODE_SYS at afterRetAddr, sp_irq -> 0x03007FA0
      enc.movImm(0, 0), // skipped slot (index 20)
      // Index 21 (afterRetAddr): back in MODE_SYS! Capture r7 = sp_usr, r8 = lr_usr
      enc.addImm(7, 13, 0),
      enc.addImm(8, 14, 0),
      // Switch to MODE_IRQ to inspect sp_irq (must be 0x03007FA0!) and test empty-rlist LDMFD sp!, {}^
      msrCpsrC(0x12),
      msrSpsrC(0x1f),
      enc.addImm(9, 13, 0), // r9 = sp_irq after normal LDMFD^ (0x03007FA0)
      enc.ldrImm(6, 15, 0), // literalPool[2] = afterEmptyAddr
      enc.strImm(6, 13, 0), // store at [0x03007FA0]
      ldmfdS(13, 0, 1), // empty rlist LDMIA sp!, {}^ -> sp_irq += 0x40 (0x03007FE0), returns to MODE_SYS
      enc.movImm(0, 0), // skipped slot (index 29)
      // Index 30 (afterEmptyAddr): back in MODE_SYS! r10 = sp_usr (still 0x03007E80)
      enc.addImm(10, 13, 0),
      msrCpsrC(0x12),
      enc.addImm(11, 13, 0), // r11 = sp_irq (0x03007FE0)
      enc.b(0xc0 + 33 * 4, 0xc0 + 33 * 4),
    ],
    { literalPool: [0x03007e80, afterRetAddr, afterEmptyAddr] }
  );
  const view = new DataView(rom.buffer);
  const poolOff = 0xc0 + 34 * 4;
  view.setUint32(0xc0 + 3 * 4, enc.ldrImm(2, 15, poolOff - (0xc0 + 3 * 4 + 8)), true);
  view.setUint32(0xc0 + 17 * 4, enc.ldrImm(6, 15, poolOff + 4 - (0xc0 + 17 * 4 + 8)), true);
  view.setUint32(0xc0 + 26 * 4, enc.ldrImm(6, 15, poolOff + 8 - (0xc0 + 26 * 4 + 8)), true);

  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 40; i++) ex.gba_step_instruction();
  assert.equal(ex.gba_get_reg(4) >>> 0, 0x03007f00, "STMIA {sp,lr}^ must store sp_usr");
  assert.equal(ex.gba_get_reg(5) >>> 0, 0x11000000, "STMIA {sp,lr}^ must store lr_usr");
  assert.equal(ex.gba_get_reg(7) >>> 0, 0x03007e80, "LDMFD sp!, {pc}^ must preserve sp_usr loaded by LDMIA^");
  assert.equal(ex.gba_get_reg(8) >>> 0, 0x22000000, "LDMIA {sp,lr}^ must load lr_usr");
  assert.equal(ex.gba_get_reg(9) >>> 0, 0x03007fa0, "LDMFD sp!, {pc}^ must writeback sp_irq before switching mode");
  assert.equal(ex.gba_get_reg(10) >>> 0, 0x03007e80, "empty-rlist LDMFD sp!, {}^ must preserve sp_usr");
  assert.equal(ex.gba_get_reg(11) >>> 0, 0x03007fe0, "empty-rlist LDMFD sp!, {}^ must writeback sp_irq by +0x40");
});

test("Regression #3: Architecturally undefined ARMv4T & Thumb opcodes set last_error=10 without corrupting memory", () => {
  // Oracle:
  // 1. ARM 0xE7C01012 & 0xE7F000F0 (UDF space) set last_error=10 and do NOT store to [0x03000300].
  // 2. ARM undefined multiply/extra-load-store (0xE0400090, 0xE1200090, 0xE1400190, ARMv5E LDRD 0xE14000D0),
  //    ARMv5 BKPT (0xE1200070), and TST S=0 (0xE1100000) all set last_error=10.
  // 3. Valid ARMv4T SWPB (0xE1400090) still executes without setting last_error.
  // 4. Thumb 0x4780 (ARMv5 BLX r0) sets last_error=10 and advances PC by 2 without branching.
  const rom = buildTestRom([
    enc.movImm(0, 0x03000000),
    enc.orrImm(0, 0, 0x300), // r0 = 0x03000300
    enc.movImm(1, 0x77),
    enc.movImm(2, 0),
    0xe7c01012, // undefined (would STRB r1,[r0,r2] if mis-decoded!)
    enc.ldrbImm(3, 0, 0), // r3 must still be 0!
    enc.b(0xc0 + 6 * 4, 0xc0 + 6 * 4),
  ]);

  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 5; i++) ex.gba_step_instruction(); // entry B + 4 setup
  assert.equal(ex.gba_get_last_error() >>> 0, 0);
  ex.gba_step_instruction(); // 0xE7C01012
  assert.equal(ex.gba_get_last_error() >>> 0, 10, "0xE7C01012 must set ERR_INVALID_INSTRUCTION");
  ex.gba_step_instruction(); // LDRB r3, [0x03000300]
  assert.equal(ex.gba_get_reg(3) >>> 0, 0, "0xE7C01012 must NOT corrupt IWRAM");

  for (const [label, instrWord] of [
    ["UDF #0", 0xe7f000f0],
    ["undef mul-ext 0xE0400090", 0xe0400090],
    ["undef swp-ext 0xE1200090", 0xe1200090],
    ["undef swpb-bits11:8 0xE1400190", 0xe1400190],
    ["ARMv5E LDRD 0xE14000D0", 0xe14000d0],
    ["BKPT 0xE1200070", 0xe1200070],
    ["TST S=0 0xE1000000", 0xe1000000],
    ["CMP S=0 0xE1400000", 0xe1400000],
    ["TST imm S=0 0xE3000000", 0xe3000000],
  ]) {
    const singleRom = buildTestRom([instrWord, enc.b(0xc4, 0xc4)]);
    const r = loadRawCoreForOracle(singleRom);
    r.ex.gba_step_instruction(); // entry B
    r.ex.gba_step_instruction(); // undefined opcode
    assert.equal(r.ex.gba_get_last_error() >>> 0, 10, `${label} must set ERR_INVALID_INSTRUCTION (10)`);
    assert.equal(r.ex.gba_get_pc() >>> 0, 0x080000c4, `${label} must advance PC by 4`);
  }

  // Valid ARMv4T SWPB r0, r0, [r0] (0xE1400090) and TST r0, r0 (0xE1100000, S=1) execute cleanly with last_error=0
  const validEdgeRom = buildTestRom([enc.movImm(0, 0x03000000), 0xe1400090, 0xe1100000, enc.b(0xcc, 0xcc)]);
  const ve = loadRawCoreForOracle(validEdgeRom);
  ve.ex.gba_step_instruction(); // entry B
  ve.ex.gba_step_instruction(); // MOV r0
  ve.ex.gba_step_instruction(); // SWPB
  ve.ex.gba_step_instruction(); // TST r0, r0 (S=1)
  assert.equal(ve.ex.gba_get_last_error() >>> 0, 0, "valid ARMv4T SWPB and TST (S=1) must not error");

  // Thumb BLX r0 (0x4780)
  const buf = new Uint8Array(0x100);
  const view = new DataView(buf.buffer);
  view.setUint32(0, enc.b(0, 0xc0), true);
  buf[0xb2] = 0x96;
  recomputeHeaderChecksum(buf);
  view.setUint32(0xc0, enc.ldrImm(0, 15, 0x04), true); // [0xCC] = 0x080000E1
  view.setUint32(0xc4, enc.bx(0), true);
  view.setUint32(0xc8, 0, true);
  view.setUint32(0xcc, 0x080000e1, true);
  view.setUint16(0xe0, 0x4780, true); // BLX r0 (ARMv5, undefined in ARMv4T)
  const th = loadRawCoreForOracle(buf);
  th.ex.gba_step_instruction(); // entry B
  th.ex.gba_step_instruction(); // LDR r0
  th.ex.gba_step_instruction(); // BX r0 -> Thumb at 0x080000E0
  th.ex.gba_step_instruction(); // 0x4780
  assert.equal(th.ex.gba_get_last_error() >>> 0, 10, "Thumb BLX r0 (0x4780) must set ERR_INVALID_INSTRUCTION");
  assert.equal(th.ex.gba_get_pc() >>> 0, 0x080000e2, "Thumb BLX r0 must advance PC by 2 without branching");
});

test("Regression #4: gba_load_state rejects invalid CPU/HLE header fields and wraps near-max counters safely", () => {
  // Oracle:
  // 1. gba_load_state before gba_load_rom returns -8.
  // 2. Invalid rom_len=0, invalid CPSR modes, unaligned/unmapped PCs, HLE return addr with depth=0,
  //    last_error>10, key_state>0x03FF, non-boolean bytes 148..153, and irq_hle_depth>16 all return -8
  //    without mutating live state or last_error.
  // 3. Valid EWRAM/IWRAM/HLE-trampoline PCs and u64::MAX/u32::MAX counters load and step/run cleanly.
  const unloadedMod = new WebAssembly.Module(coreWasmBytes);
  const unloadedInst = new WebAssembly.Instance(unloadedMod, {});
  const unloadedEx = unloadedInst.exports;
  assert.equal(unloadedEx.gba_load_state(unloadedEx.gba_get_state_len() >>> 0), -8);

  const rom = buildTestRom([enc.b(0xc0, 0xc0)]);
  const { ex, mem, view } = loadRawCoreForOracle(rom);
  const stateLen = ex.gba_save_state() >>> 0;
  const statePtr = ex.gba_get_state_ptr() >>> 0;
  const validCopy = new Uint8Array(mem.subarray(statePtr, statePtr + stateLen));

  const badMutations = [
    ["rom_len=0", () => view.setUint32(statePtr + 8, 0, true)],
    ["cpsr mode 0x00", () => view.setUint32(statePtr + 12, 0x00000000, true)],
    ["cpsr mode 0x05", () => view.setUint32(statePtr + 12, 0x00000005, true)],
    ["cpsr mode 0x15", () => view.setUint32(statePtr + 12, 0x00000015, true)],
    ["ARM unaligned pc", () => view.setUint32(statePtr + 76, 0x08000001, true)],
    ["ARM pc half-aligned", () => view.setUint32(statePtr + 76, 0x08000002, true)],
    ["Thumb odd pc", () => { view.setUint32(statePtr + 12, 0x3f, true); view.setUint32(statePtr + 76, 0x08000001, true); }],
    ["unmapped pc 0xDEADBEEF", () => view.setUint32(statePtr + 76, 0xdeadbef0, true)],
    ["BIOS pc 0x00000000", () => view.setUint32(statePtr + 76, 0x00000000, true)],
    ["ROM tail pc <4B fit", () => view.setUint32(statePtr + 76, 0x08000000 + rom.length, true)],
    ["HLE IRQ return with depth=0", () => { view.setUint32(statePtr + 76, 0x00000138, true); view.setUint32(statePtr + 156, 0, true); }],
    ["last_error=11", () => view.setUint32(statePtr + 140, 11, true)],
    ["last_error=9999", () => view.setUint32(statePtr + 140, 9999, true)],
    ["key_state=0x0400", () => view.setUint16(statePtr + 144, 0x0400, true)],
    ["halted=0xFF", () => { mem[statePtr + 148] = 0xff; }],
    ["waiting_irq=2", () => { mem[statePtr + 149] = 2; }],
    ["resume_irq_wait=0x02", () => { mem[statePtr + 153] = 2; }],
    ["irq_hle_depth=17", () => view.setUint32(statePtr + 156, 17, true)],
    ["irq_hle_depth=0xFFFFFFFF", () => view.setUint32(statePtr + 156, 0xffffffff, true)],
  ];
  for (const [label, mutate] of badMutations) {
    mem.set(validCopy, statePtr);
    mutate();
    assert.equal(ex.gba_load_state(stateLen), -8, `gba_load_state must reject: ${label}`);
    assert.equal(ex.gba_get_last_error() >>> 0, 0, `rejected state (${label}) must preserve last_error`);
    assert.equal(ex.gba_get_pc() >>> 0, GBA_ROM_BASE, `rejected state (${label}) must preserve live PC`);
  }

  // Valid EWRAM, IWRAM, and HLE IRQ return trampoline (MODE_IRQ, ARM, depth=1) PCs accepted.
  for (const [label, apply] of [
    ["EWRAM pc", () => view.setUint32(statePtr + 76, 0x02000000, true)],
    ["IWRAM pc", () => view.setUint32(statePtr + 76, 0x03000000, true)],
    [
      "HLE IRQ trampoline",
      () => {
        view.setUint32(statePtr + 12, 0x92, true); // MODE_IRQ | FLAG_I, ARM (!FLAG_T)
        view.setUint32(statePtr + 76, 0x00000138, true);
        view.setUint32(statePtr + 156, 1, true);
      },
    ],
  ]) {
    mem.set(validCopy, statePtr);
    apply();
    assert.equal(ex.gba_load_state(stateLen), 0, `gba_load_state must accept valid: ${label}`);
  }

  // Wrapping counter test: total_cycles = u64::MAX - 2, frame_count = u32::MAX, budget_misses = u32::MAX
  mem.set(validCopy, statePtr);
  view.setUint32(statePtr + 120, 0xffffffff, true); // frame_count
  view.setUint32(statePtr + 124, 0xfffffffd, true); // total_cycles lo
  view.setUint32(statePtr + 128, 0xffffffff, true); // total_cycles hi
  view.setUint32(statePtr + 132, 0xffffffff, true); // fuel_used
  view.setUint32(statePtr + 136, 0xffffffff, true); // budget_misses
  assert.equal(ex.gba_load_state(stateLen), 0);
  assert.equal(ex.gba_run_frame(400_000), 1, "frame must wrap total_cycles & frame_count cleanly");
  assert.equal(ex.gba_get_frame_count() >>> 0, 0, "frame_count wrapped u32::MAX -> 0");
});

test("Regression #5: DMA0-2 14-bit count mask, immediate repeat clear, entry 4-byte fit, sticky last_error & SWI 0x00", () => {
  // Oracle 1: DMA0CNT_L = 0x4001 (14-bit mask -> 1 word) with immediate+repeat (0x8600) copies 1 word only & clears enable bit.
  const dma0Rom = buildTestRom([
    enc.movImm(0, 0x03000000),
    enc.orrImm(0, 0, 0x200),
    enc.movImm(1, 0xaa),
    enc.strImm(1, 0, 0),
    enc.movImm(1, 0xbb),
    enc.strImm(1, 0, 4),
    enc.movImm(2, 0x04000000),
    enc.addImm(2, 2, 0xb0), // DMA0SAD
    enc.strImm(0, 2, 0),
    enc.movImm(3, 0x02000000),
    enc.orrImm(3, 3, 0x200),
    enc.strImm(3, 2, 4), // DMA0DAD
    enc.movImm(4, 0x4000),
    enc.orrImm(4, 4, 1), // 0x4001 -> masked & 0x3FFF === 1!
    enc.strhImm(4, 2, 8),
    enc.movImm(4, 0x8600), // Enable + 32-bit + Repeat + Immediate timing (0)
    enc.strhImm(4, 2, 10),
    enc.ldrImm(5, 3, 0), // word 0 must be 0xAA
    enc.ldrImm(6, 3, 4), // word 1 must remain 0x00 (NOT 0xBB!)
    enc.ldrhImm(7, 2, 10), // DMA0CNT_H must have bit 15 cleared
    enc.b(0xc0 + 20 * 4, 0xc0 + 20 * 4),
  ]);
  const d0 = loadRawCoreForOracle(dma0Rom);
  for (let i = 0; i < 22; i++) d0.ex.gba_step_instruction();
  assert.equal(d0.ex.gba_get_reg(5) >>> 0, 0xaa);
  assert.equal(d0.ex.gba_get_reg(6) >>> 0, 0x00, "DMA0 14-bit mask must copy 1 word, not 16385");
  assert.equal((d0.ex.gba_get_reg(7) & 0x8000) === 0, true, "immediate DMA must clear enable bit even when repeat=1");

  // Oracle 2: 193-byte ROM targeting 0x080000C0 rejected in JS & WASM; 196-byte ROM accepted in both.
  const rom193 = new Uint8Array(193);
  new DataView(rom193.buffer).setUint32(0, enc.b(0, 0xc0), true);
  rom193[0xb2] = 0x96;
  recomputeHeaderChecksum(rom193);
  assert.equal(validateGbaRom(rom193).code, "entry_out_of_bounds");
  const mod = new WebAssembly.Module(coreWasmBytes);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  new Uint8Array(ex.memory.buffer).set(rom193, ex.gba_get_rom_ptr() >>> 0);
  assert.equal(ex.gba_load_rom(rom193.length), -6);

  const rom196 = new Uint8Array(196);
  new DataView(rom196.buffer).setUint32(0, enc.b(0, 0xc0), true);
  new DataView(rom196.buffer).setUint32(0xc0, enc.b(0xc0, 0xc0), true);
  rom196[0xb2] = 0x96;
  recomputeHeaderChecksum(rom196);
  assert.equal(validateGbaRom(rom196).ok, true);
  new Uint8Array(ex.memory.buffer).set(rom196, ex.gba_get_rom_ptr() >>> 0);
  assert.equal(ex.gba_load_rom(rom196.length), 0);

  // Oracle 3: gba_run_frame clears sticky last_error when max_fuel > 0.
  assert.equal(ex.gba_run_frame(0), 0);
  assert.equal(ex.gba_get_last_error() >>> 0, 9);
  assert.equal(ex.gba_run_frame(400_000), 1);
  assert.equal(ex.gba_get_last_error() >>> 0, 0, "subsequent clean frame must clear sticky fuel_exhausted");

  // Oracle 4: SWI 0x00 SoftReset clears irq_hle_depth & resume_irq_wait.
  const softResetRom = buildTestRom([enc.swi(0x00), enc.b(0xc4, 0xc4)]);
  const sr = loadRawCoreForOracle(softResetRom);
  const sLen = sr.ex.gba_save_state() >>> 0;
  const sPtr = sr.ex.gba_get_state_ptr() >>> 0;
  // Load state with irq_hle_depth=1, resume_irq_wait=1, PC=0x080000C0 (SWI 0x00)
  sr.view.setUint32(sPtr + 76, 0x080000c0, true);
  sr.mem[sPtr + 153] = 1;
  sr.view.setUint32(sPtr + 156, 1, true);
  assert.equal(sr.ex.gba_load_state(sLen), 0);
  sr.ex.gba_step_instruction(); // executes SWI 0x00
  assert.equal(sr.ex.gba_get_pc() >>> 0, GBA_ROM_BASE);
  assert.equal(sr.ex.gba_save_state() >>> 0, sLen);
  assert.equal(sr.mem[sPtr + 153], 0, "SoftReset must clear resume_irq_wait");
  assert.equal(sr.view.getUint32(sPtr + 156, true), 0, "SoftReset must clear irq_hle_depth");
});

test("Regression #6 & #10: Strict RFC 4648 base64, pre-decode size bound, TOCTOU, mandatory fields, sync & diagnostics atomicity", () => {
  // Oracle:
  // 1. Whitespace, missing padding, and non-zero trailing padding bits fail with invalid_payload.
  // 2. Oversized or wrong-length canonical base64 fails with invalid_payload_size before atob.
  // 3. Getter TOCTOU on envelope.stateVersion cannot bypass validation.
  // 4. Omitting sramSha256 / uppercase sramSha256 / omitting inputMask / out-of-range inputMask fail with invalid_payload.
  // 5. Failed restore() & failed load() (while loaded) NEVER mutate live getDiagnostics().lastErrorCode.
  // 6. Restoring a fuel_exhausted snapshot syncs lastErrorCode === "fuel_exhausted".
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, { cartId: "gba/homebrew-beacon" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot().envelope;
  const origB64 = snap.payload.stateBase64;
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);

  // Non-canonical base64 cases -> invalid_payload (and live lastErrorCode stays null!)
  for (const [label, badB64] of [
    ["leading space", " " + origB64],
    ["trailing CRLF", origB64 + "\r\n"],
    ["embedded newline+tab", origB64.slice(0, 16) + "\n\t" + origB64.slice(16)],
    ["unpadded AA", "AA"],
    ["truncated pad", origB64.slice(0, -1)],
    ["non-zero 4-bit pad AB==", "AB=="],
    ["non-zero 2-bit pad AAB=", "AAB="],
  ]) {
    const res = adapter.restore({ ...snap, payload: { ...snap.payload, stateBase64: badB64 } });
    assert.equal(res.ok, false, `${label} must fail`);
    assert.equal(res.code, "invalid_payload", `${label} must fail with invalid_payload`);
    assert.equal(adapter.getDiagnostics().lastErrorCode, null, `failed restore (${label}) must not mutate live lastErrorCode`);
  }

  // Size-bound cases -> invalid_payload_size
  const hugeRes = adapter.restore({ ...snap, payload: { ...snap.payload, stateBase64: "A".repeat(2_000_000) } });
  assert.equal(hugeRes.code, "invalid_payload_size");
  const shortRes = adapter.restore({ ...snap, payload: { ...snap.payload, stateBase64: "AAAA" } });
  assert.equal(shortRes.code, "invalid_payload_size");
  const shortByOneB64 = Buffer.alloc(462143).toString("base64");
  const shortByOneRes = adapter.restore({ ...snap, payload: { ...snap.payload, stateBase64: shortByOneB64 } });
  assert.equal(shortByOneRes.code, "invalid_payload_size");

  // Mandatory / strict sramSha256 & inputMask checks
  const noSramSha = { ...snap, payload: { stateBase64: origB64, paused: false, inputMask: 0 } };
  assert.equal(adapter.restore(noSramSha).code, "invalid_payload");
  const upperSramSha = { ...snap, payload: { ...snap.payload, sramSha256: snap.payload.sramSha256.toUpperCase() } };
  assert.equal(adapter.restore(upperSramSha).code, "invalid_payload");
  const noInputMask = { ...snap, payload: { stateBase64: origB64, paused: false, sramSha256: snap.payload.sramSha256 } };
  assert.equal(adapter.restore(noInputMask).code, "invalid_payload");
  assert.equal(adapter.restore({ ...snap, payload: { ...snap.payload, inputMask: -1 } }).code, "invalid_payload");
  assert.equal(adapter.restore({ ...snap, payload: { ...snap.payload, inputMask: 0x0400 } }).code, "invalid_payload");

  // TOCTOU getter on stateVersion is rejected upfront before any getter executes
  let svReads = 0;
  const toctouEnv = {
    schema: snap.schema,
    systemId: snap.systemId,
    profileId: snap.profileId,
    cartId: snap.cartId,
    sha256: snap.sha256,
    get stateVersion() {
      svReads += 1;
      return svReads <= 1 ? 1 : 99;
    },
    payload: { ...snap.payload },
  };
  const svToctouRes = adapter.restore(toctouEnv);
  assert.equal(svToctouRes.ok, false);
  assert.equal(svToctouRes.code, "invalid_envelope");
  assert.equal(svReads, 0, "accessor getter on save envelope must never be invoked");
  assert.equal(adapter.restore({ ...snap, stateVersion: 99 }).code, "future_state_version");

  // Failed load() on already-loaded adapter must NOT mutate live lastErrorCode
  assert.equal(adapter.load(new Uint8Array([1, 2, 3])).code, "truncated_rom");
  assert.equal(adapter.getDiagnostics().lastErrorCode, null, "failed load while loaded must preserve lastErrorCode");

  // Sync lastErrorCode from restored WASM state (fuel_exhausted -> reset -> restore -> fuel_exhausted -> clean frame -> null)
  const lowFuelDesc = {
    ...GBA_SYSTEM_DESCRIPTOR,
    limits: { ...GBA_SYSTEM_DESCRIPTOR.limits, maxFuelPerFrame: 10 },
  };
  const loopRom = buildTestRom([enc.b(0xc0, 0xc0)]);
  const lowAdapter = createGbaAdapter({ systemDescriptor: lowFuelDesc, coreWasmBytes });
  assert.equal(lowAdapter.load(loopRom).ok, true);
  assert.equal(lowAdapter.runFrame().code, "fuel_exhausted");
  assert.equal(lowAdapter.getDiagnostics().lastErrorCode, "fuel_exhausted");
  const fuelSnap = lowAdapter.snapshot().envelope;
  assert.equal(lowAdapter.resetSameRom().ok, true);
  assert.equal(lowAdapter.getDiagnostics().lastErrorCode, null);
  assert.equal(lowAdapter.restore(fuelSnap).ok, true);
  assert.equal(lowAdapter.getDiagnostics().lastErrorCode, "fuel_exhausted");
});

test("Regression #7, #8, #9 & #11: Atomic load(bytes,null), safe setInput, hostile WASM bounds, validator checks, prototype keys & fuel limits", () => {
  // Oracle:
  // 1. load(homebrewBytes, null) succeeds cleanly; load(badBytes, null) preserves live state.
  // 2. setInput(null) & NaN/Infinity inputs do not throw or corrupt held inputMask.
  // 3. keyDown/keyUp ignore Object.prototype keys ("toString", "constructor", "__proto__").
  // 4. createGbaAdapter rejects non-integer / out-of-range maxFuelPerFrame (0.5, 0x100000000, >2_000_000).
  // 5. validateGbaCoreWasm rejects >4 MiB, out-of-order sections, duplicate sections, and missing memory section.
  // 6. Hostile import-free WASMs (OOB data segment, trapping plaza_abi_version, OOB rom ptr) return structured errors without throwing.
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, null).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const frameBefore = adapter.getFrame().rgba;
  assert.equal(adapter.load(new Uint8Array([0]), null).code, "truncated_rom");
  assert.deepEqual(adapter.getFrame().rgba, frameBefore);
  assert.equal(adapter.getDiagnostics().loaded, true);

  // setInput null / NaN / Infinity safety + prototype key rejection
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.doesNotThrow(() => adapter.setInput(null));
  assert.doesNotThrow(() => adapter.setInput({ buttons: Number.NaN }));
  assert.doesNotThrow(() => adapter.setInput({ activeLow: Number.NaN }));
  assert.doesNotThrow(() => adapter.setInput({ buttons: Number.POSITIVE_INFINITY }));
  assert.equal(adapter.keyDown("toString"), false);
  assert.equal(adapter.keyDown("constructor"), false);
  assert.equal(adapter.keyDown("__proto__"), false);
  assert.equal(adapter.keyUp("toString"), false);
  assert.equal(adapter.keyUp("constructor"), false);
  // Confirm held ArrowRight is intact (snapshot reflects inputMask === GBA_BUTTON.RIGHT === 16)
  assert.equal(adapter.snapshot().envelope.payload.inputMask, GBA_BUTTON.RIGHT);

  // Fuel bound validation
  for (const badFuel of [0, -1, 0.5, Number.NaN, 0x100000000, GBA_MAX_FUEL_PER_FRAME + 1]) {
    assert.throws(
      () =>
        createGbaAdapter({
          systemDescriptor: {
            ...GBA_SYSTEM_DESCRIPTOR,
            limits: { ...GBA_SYSTEM_DESCRIPTOR.limits, maxFuelPerFrame: badFuel },
          },
          coreWasmBytes,
        }),
      /Invalid GBA system descriptor/,
      `maxFuelPerFrame=${String(badFuel)} must be rejected`
    );
  }

  // Pre-compile WASM validator hardening
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  assert.equal(validateGbaCoreWasm(new Uint8Array(wasmHdr)).code, "missing_memory_section");
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 10, 1, 0, 1, 1, 0])).code,
    "invalid_section_order"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 1, 1, 0, 1, 1, 0])).code,
    "duplicate_section"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array([...wasmHdr, 5, 4, 1, 1, 1, 1, 5, 4, 1, 1, 1, 1])).code,
    "duplicate_memory"
  );
  assert.equal(
    validateGbaCoreWasm(new Uint8Array(GBA_MAX_CORE_WASM_BYTES + 1)).code,
    "core_too_large"
  );

  // Hostile import-free WASM #1: OOB active data segment at offset 65536 (1-page memory) -> wasm_instantiate_error
  const oobDataWasm = new Uint8Array([
    ...wasmHdr,
    ...makeWasmSection(5, [1, 1, 1, 1]), // memory min=1 max=1 (65536 bytes)
    ...makeWasmSection(11, [1, 0, 0x41, ...encodeLebU32(65536), 0x0b, 1, 0xaa]), // active data @ 65536
  ]);
  assert.equal(validateGbaCoreWasm(oobDataWasm).ok, true);
  const oobDataRes = adapter.load(homebrewBytes, { coreWasmBytes: oobDataWasm });
  assert.equal(oobDataRes.ok, false);
  assert.equal(oobDataRes.code, "wasm_instantiate_error");
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);

  // Hostile import-free WASM #2: trapping plaza_abi_version() -> abi_error
  const trapAbiWasm = new Uint8Array([
    ...wasmHdr,
    ...makeWasmSection(1, [1, 0x60, 0, 1, 0x7f]), // type 0: () -> i32
    ...makeWasmSection(3, [1, 0]), // func 0: type 0
    ...makeWasmSection(5, [1, 1, 1, 1]), // memory 1..1
    ...makeWasmSection(7, [
      2,
      ...makeWasmString("memory"), 0x02, 0,
      ...makeWasmString("plaza_abi_version"), 0x00, 0,
    ]),
    ...makeWasmSection(10, [1, 3, 0, 0x00, 0x0b]), // unreachable; end
  ]);
  const trapAbiRes = adapter.load(homebrewBytes, { coreWasmBytes: trapAbiWasm });
  assert.equal(trapAbiRes.ok, false);
  assert.equal(trapAbiRes.code, "abi_error");

  // Hostile import-free WASM #3: all 23 Plaza ABI exports present, gba_get_rom_ptr() returns 0x100000 (OOB) -> abi_bounds_error
  const abiFuncs = [
    ["plaza_abi_version", 1],
    ["gba_reset", 0],
    ["gba_load_rom", 0],
    ["gba_step_instruction", 0],
    ["gba_run_frame", 0],
    ["gba_set_input", 0],
    ["gba_get_fb_ptr", 0],
    ["gba_get_fb_len", GBA_FB_BYTES],
    ["gba_get_sram_ptr", 0],
    ["gba_get_sram_len", 65536],
    ["gba_get_rom_ptr", 0x100000], // OOB!
    ["gba_get_rom_cap", 1024],
    ["gba_get_state_ptr", 0],
    ["gba_get_state_len", 65536],
    ["gba_save_state", 0],
    ["gba_load_state", 0],
    ["gba_get_pc", 0],
    ["gba_get_cpsr", 0],
    ["gba_get_cycles", 0],
    ["gba_get_frame_count", 0],
    ["gba_get_halted", 0],
    ["gba_get_last_error", 0],
    ["gba_get_fuel_used", 0],
  ];
  const fnIndices = abiFuncs.map(() => 0);
  const exportsBody = [
    ...encodeLebU32(abiFuncs.length + 1),
    ...makeWasmString("memory"), 0x02, 0,
  ];
  const codeBody = [...encodeLebU32(abiFuncs.length)];
  abiFuncs.forEach(([name, retVal], idx) => {
    exportsBody.push(...makeWasmString(name), 0x00, ...encodeLebU32(idx));
    // Signed SLEB128 for positive i32.const
    const sleb = [];
    let v = retVal;
    while (true) {
      const b = v & 0x7f;
      v >>= 7;
      if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
        sleb.push(b);
        break;
      }
      sleb.push(b | 0x80);
    }
    const body = [0, 0x41, ...sleb, 0x0b];
    codeBody.push(...encodeLebU32(body.length), ...body);
  });
  const oobPtrWasm = new Uint8Array([
    ...wasmHdr,
    ...makeWasmSection(1, [1, 0x60, 0, 1, 0x7f]), // () -> i32
    ...makeWasmSection(3, [...encodeLebU32(fnIndices.length), ...fnIndices]),
    ...makeWasmSection(5, [1, 1, 8, 8]), // 8 pages = 512 KiB (fits fb+sram, but rom_ptr=1MiB is OOB!)
    ...makeWasmSection(7, exportsBody),
    ...makeWasmSection(10, codeBody),
  ]);
  const oobPtrRes = adapter.load(homebrewBytes, { coreWasmBytes: oobPtrWasm });
  assert.equal(oobPtrRes.ok, false);
  assert.equal(oobPtrRes.code, "abi_bounds_error");
});

// ---------- 8. Deterministic Seeded Property-Based Tests (PBT — Testing Doctrine) ----------

test("PBT (seed=0x517cc1b7): validateGbaRom & validateGbaCoreWasm totality, determinism & parity invariants", () => {
  // Oracle:
  // 1. validateGbaRom never throws, is deterministic, and agrees 100% with WASM gba_load_rom on entry-fit & checksum.
  // 2. validateGbaCoreWasm never throws, is deterministic, accepts all canonical single-memory modules,
  //    and rejects every out-of-order or duplicate non-custom section.
  const rand = makeMulberry32(0x517cc1b7);
  const mod = new WebAssembly.Module(coreWasmBytes);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const mem = new Uint8Array(ex.memory.buffer);
  const romPtr = ex.gba_get_rom_ptr() >>> 0;

  // 120 seeded ROM property trials
  for (let t = 0; t < 120; t++) {
    const len = 192 + (rand() % 1024);
    const rom = new Uint8Array(len);
    for (let i = 0; i < len; i++) rom[i] = rand() & 0xff;
    rom[0xb2] = 0x96;
    const targetOff = (rand() % (len + 16)) & ~3;
    new DataView(rom.buffer).setUint32(0, enc.b(0, targetOff), true);
    recomputeHeaderChecksum(rom);

    const expectedValid = targetOff + 4 <= len;
    const r1 = validateGbaRom(rom);
    const r2 = validateGbaRom(rom);
    assert.deepEqual(r1, r2, `validateGbaRom must be deterministic (trial ${t})`);
    assert.equal(r1.ok, expectedValid, `JS ROM entry-fit oracle mismatch (len=${len}, targetOff=${targetOff})`);
    if (!expectedValid) assert.equal(r1.code, "entry_out_of_bounds");

    mem.set(rom, romPtr);
    const wasmRc = ex.gba_load_rom(rom.length);
    assert.equal(wasmRc === 0, expectedValid, `WASM/JS ROM parity mismatch (trial ${t})`);

    // Flip 1 random bit in checksummed header range 0xA0..0xBD (excluding 0xB2) -> bad_header_checksum / -4
    if (expectedValid) {
      let idx = 0xa0 + (rand() % 0x1e);
      if (idx === 0xb2) idx = 0xb3;
      const mutated = new Uint8Array(rom);
      mutated[idx] ^= 1 << (rand() % 8);
      assert.equal(validateGbaRom(mutated).code, "bad_header_checksum");
      mem.set(mutated, romPtr);
      assert.equal(ex.gba_load_rom(mutated.length), -4);
    }
  }

  // 120 seeded WASM validator property trials
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const orderedIds = [1, 3, 4, 5, 6, 7, 9, 12, 10, 11];
  for (let t = 0; t < 120; t++) {
    // Valid canonical WASM with random subset of non-custom sections (always including 5) + random custom sections
    const minPages = 1 + (rand() % 32);
    const maxPages = minPages + (rand() % (256 - minPages + 1));
    const bytes = [...wasmHdr];
    for (const id of orderedIds) {
      if ((rand() & 3) === 0) {
        bytes.push(...makeWasmSection(0, [1, 0x61])); // custom section allowed anywhere
      }
      if (id === 5) {
        bytes.push(...makeWasmSection(5, [1, 1, ...encodeLebU32(minPages), ...encodeLebU32(maxPages)]));
      } else if ((rand() & 1) === 0) {
        bytes.push(...makeWasmSection(id, [0]));
      }
    }
    const validRes = validateGbaCoreWasm(new Uint8Array(bytes));
    assert.equal(validRes.ok, true, `canonical WASM trial ${t} failed: ${validRes.reason}`);
    assert.equal(validRes.declaredPages, maxPages);

    // Random out-of-order pair -> invalid_section_order
    const hiIdx = 1 + (rand() % (orderedIds.length - 1));
    const loIdx = rand() % hiIdx;
    const ooo = new Uint8Array([
      ...wasmHdr,
      ...makeWasmSection(orderedIds[hiIdx], orderedIds[hiIdx] === 5 ? [1, 1, 1, 1] : [0]),
      ...makeWasmSection(orderedIds[loIdx], orderedIds[loIdx] === 5 ? [1, 1, 1, 1] : [0]),
    ]);
    assert.equal(validateGbaCoreWasm(ooo).code, "invalid_section_order");

    // Random duplicate non-custom section -> duplicate_section / duplicate_memory
    const dupId = orderedIds[rand() % orderedIds.length];
    const secBody = dupId === 5 ? [1, 1, 1, 1] : [0];
    const dup = new Uint8Array([
      ...wasmHdr,
      ...makeWasmSection(dupId, secBody),
      ...makeWasmSection(dupId, secBody),
    ]);
    assert.equal(
      validateGbaCoreWasm(dup).code,
      dupId === 5 ? "duplicate_memory" : "duplicate_section"
    );

    // Pure random noise bytes -> never throws
    const noiseLen = rand() % 64;
    const noise = new Uint8Array(noiseLen);
    for (let i = 0; i < noiseLen; i++) noise[i] = rand() & 0xff;
    const n1 = validateGbaCoreWasm(noise);
    const n2 = validateGbaCoreWasm(noise);
    assert.deepEqual(n1, n2);
  }
});

test("PBT (seed=0x9e3779b9): SWI 0x06 (Div) & SWI 0x08 (Sqrt) mathematical invariants", () => {
  // Oracle:
  // 1. SWI 0x06(a, b) with b != 0 and (a,b) != (INT32_MIN, -1): q*b + r === a, |r| < |b|, sign(r) in {0, sign(a)}, r3 === |q|.
  // 2. SWI 0x08(n) for any u32 n: s^2 <= n < (s+1)^2 (exact BigInt integer square root).
  const rand = makeMulberry32(0x9e3779b9);

  // Build tiny reusable ROMs that load operands from IWRAM 0x03000000 / 0x03000004 and execute SWI
  const divRom = buildTestRom([
    enc.movImm(4, 0x03000000),
    enc.ldrImm(0, 4, 0),
    enc.ldrImm(1, 4, 4),
    enc.swi(0x06),
    enc.b(0xc0, 0xc0),
  ]);
  const sqrtRom = buildTestRom([
    enc.movImm(4, 0x03000000),
    enc.ldrImm(0, 4, 0),
    enc.swi(0x08),
    enc.b(0xc0, 0xc0),
  ]);

  const divCore = loadRawCoreForOracle(divRom);
  const divStateLen = divCore.ex.gba_save_state() >>> 0;
  const divStatePtr = divCore.ex.gba_get_state_ptr() >>> 0;
  const divBase = new Uint8Array(divCore.mem.subarray(divStatePtr, divStatePtr + divStateLen));
  const iwramOffInState = 320 + 256 * 1024;

  const edgeDivPairs = [
    [0, 1], [0, -1], [0, 0], [42, 0], [-42, 0],
    [-2147483648, -1], [-2147483648, 1], [-2147483648, 2], [2147483647, -1], [2147483647, 2147483647],
  ];
  for (let i = 0; i < 80; i++) {
    const a = rand() | 0;
    const b = (i % 5 === 0) ? ((rand() % 17) - 8) : (rand() | 0);
    edgeDivPairs.push([a, b]);
  }
  for (const [a, b] of edgeDivPairs) {
    divCore.mem.set(divBase, divStatePtr);
    divCore.view.setInt32(divStatePtr + iwramOffInState, a, true);
    divCore.view.setInt32(divStatePtr + iwramOffInState + 4, b, true);
    assert.equal(divCore.ex.gba_load_state(divStateLen), 0);
    for (let s = 0; s < 5; s++) divCore.ex.gba_step_instruction(); // B + MOV + LDR + LDR + SWI 0x06
    const q = divCore.ex.gba_get_reg(0) | 0;
    const r = divCore.ex.gba_get_reg(1) | 0;
    const absQ = divCore.ex.gba_get_reg(3) >>> 0;
    if (b === 0) {
      assert.equal(divCore.ex.gba_get_reg(1) | 0, a);
      assert.equal(absQ, 1);
    } else if (a === -2147483648 && b === -1) {
      assert.equal(divCore.ex.gba_get_reg(0) >>> 0, 0x80000000);
      assert.equal(r, 0);
      assert.equal(absQ, 0x80000000);
    } else {
      const A = BigInt(a), B = BigInt(b), Q = BigInt(q), R = BigInt(r);
      assert.equal(Q * B + R, A, `Div identity failed for (${a}, ${b})`);
      assert.ok((R < 0n ? -R : R) < (B < 0n ? -B : B), `Div remainder bound failed for (${a}, ${b})`);
      if (R !== 0n) assert.equal(R < 0n, A < 0n, `Div remainder sign failed for (${a}, ${b})`);
      assert.equal(BigInt(absQ), Q < 0n ? -Q : Q, `Div |q| failed for (${a}, ${b})`);
    }
  }

  const sqrtCore = loadRawCoreForOracle(sqrtRom);
  const sqrtStateLen = sqrtCore.ex.gba_save_state() >>> 0;
  const sqrtStatePtr = sqrtCore.ex.gba_get_state_ptr() >>> 0;
  const sqrtBase = new Uint8Array(sqrtCore.mem.subarray(sqrtStatePtr, sqrtStatePtr + sqrtStateLen));

  const sqrtInputs = [0, 1, 2, 3, 4, 8, 9, 15, 16, 65535 * 65535 - 1, 65535 * 65535, 0xfffffffe, 0xffffffff];
  for (let i = 0; i < 80; i++) sqrtInputs.push(rand() >>> 0);
  for (const n of sqrtInputs) {
    sqrtCore.mem.set(sqrtBase, sqrtStatePtr);
    sqrtCore.view.setUint32(sqrtStatePtr + iwramOffInState, n >>> 0, true);
    assert.equal(sqrtCore.ex.gba_load_state(sqrtStateLen), 0);
    for (let s = 0; s < 4; s++) sqrtCore.ex.gba_step_instruction(); // B + MOV + LDR + SWI 0x08
    const s = BigInt(sqrtCore.ex.gba_get_reg(0) >>> 0);
    const N = BigInt(n >>> 0);
    assert.ok(s * s <= N && N < (s + 1n) * (s + 1n), `Sqrt invariant failed for n=${n}, s=${s}`);
  }
});

test("PBT (seed=0x243f6a88): Canonical RFC 4648 Base64 alphabet, whitespace & padding-bit invariants", () => {
  // Oracle:
  // 1. Every Buffer.from(bytes).toString("base64") for lengths 0..97 passes isCanonicalBase64 === true.
  // 2. Any ASCII whitespace injection, stripped '=' padding, or non-zero unused trailing padding bits fails isCanonicalBase64 === false.
  const rand = makeMulberry32(0x243f6a88);
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const wsChars = [" ", "\t", "\n", "\r", "\f"];

  for (let t = 0; t < 300; t++) {
    const len = t < 98 ? t : (rand() % 98);
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i++) bytes[i] = rand() & 0xff;
    const b64 = Buffer.from(bytes).toString("base64");
    assert.equal(isCanonicalBase64(b64), true, `canonical b64 must pass (len=${len})`);

    // Whitespace injection at random index
    const ws = wsChars[rand() % wsChars.length];
    const pos = rand() % (b64.length + 1);
    assert.equal(isCanonicalBase64(b64.slice(0, pos) + ws + b64.slice(pos)), false);

    // Stripped padding & non-zero padding bits when len % 3 !== 0
    if (len % 3 === 1) {
      assert.equal(b64.endsWith("=="), true);
      assert.equal(isCanonicalBase64(b64.slice(0, -1)), false);
      assert.equal(isCanonicalBase64(b64.slice(0, -2)), false);
      const c1Idx = alphabet.indexOf(b64[b64.length - 3]);
      const badLow4 = 1 + (rand() % 15); // non-zero low 4 bits
      const badChar = alphabet[(c1Idx & ~0x0f) | badLow4];
      const badB64 = b64.slice(0, -3) + badChar + "==";
      assert.equal(isCanonicalBase64(badB64), false, `non-zero 4-bit padding '${badB64}' must fail`);
    } else if (len % 3 === 2) {
      assert.equal(b64.endsWith("=") && !b64.endsWith("=="), true);
      assert.equal(isCanonicalBase64(b64.slice(0, -1)), false);
      const c2Idx = alphabet.indexOf(b64[b64.length - 2]);
      const badLow2 = 1 + (rand() % 3); // non-zero low 2 bits
      const badChar = alphabet[(c2Idx & ~0x03) | badLow2];
      const badB64 = b64.slice(0, -2) + badChar + "=";
      assert.equal(isCanonicalBase64(badB64), false, `non-zero 2-bit padding '${badB64}' must fail`);
    }
  }
});

// ---------- 9. Round 3 Adversarial Hardening Regression Tests (Tests 28-30) ----------

function encodeSlebI32(val) {
  const out = [];
  let v = val | 0;
  while (true) {
    const b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      out.push(b);
      break;
    }
    out.push(b | 0x80);
  }
  return out;
}

function makeHostileCoreWasm({
  overrides = {},
  memPages = 8,
  initialData = null,
} = {}) {
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const baseFuncs = [
    ["plaza_abi_version", { kind: "const", value: 1 }],
    ["gba_reset", { kind: "const", value: 0 }],
    ["gba_load_rom", { kind: "const", value: 0 }],
    ["gba_step_instruction", { kind: "const", value: 1 }],
    ["gba_run_frame", { kind: "const", value: 1 }],
    ["gba_set_input", { kind: "const", value: 0 }],
    ["gba_get_fb_ptr", { kind: "const", value: 0 }],
    ["gba_get_fb_len", { kind: "const", value: GBA_FB_BYTES }],
    ["gba_get_sram_ptr", { kind: "const", value: 0 }],
    ["gba_get_sram_len", { kind: "const", value: 65536 }],
    ["gba_get_rom_ptr", { kind: "const", value: 0x30000 }],
    ["gba_get_rom_cap", { kind: "const", value: 0x20000 }],
    ["gba_get_state_ptr", { kind: "const", value: 0 }],
    ["gba_get_state_len", { kind: "const", value: 65536 }],
    ["gba_save_state", { kind: "const", value: 65536 }],
    ["gba_load_state", { kind: "const", value: 0 }],
    ["gba_get_pc", { kind: "const", value: GBA_ROM_BASE }],
    ["gba_get_cpsr", { kind: "const", value: 0x1f }],
    ["gba_get_cycles", { kind: "const", value: 0 }],
    ["gba_get_frame_count", { kind: "const", value: 0 }],
    ["gba_get_halted", { kind: "const", value: 0 }],
    ["gba_get_last_error", { kind: "const", value: 0 }],
    ["gba_get_fuel_used", { kind: "const", value: 1 }],
  ];

  let globalCount = 0;
  const globalDecls = [];
  const fnIndices = [];
  const exportsBody = [
    ...encodeLebU32(baseFuncs.length + 1),
    ...makeWasmString("memory"),
    0x02,
    0,
  ];
  const codeBody = [...encodeLebU32(baseFuncs.length)];

  baseFuncs.forEach(([name, defaultSpec], idx) => {
    const spec = overrides[name] || defaultSpec;
    fnIndices.push(0);
    exportsBody.push(...makeWasmString(name), 0x00, ...encodeLebU32(idx));
    let body;
    if (spec.kind === "const") {
      body = [0, 0x41, ...encodeSlebI32(spec.value), 0x0b];
    } else if (spec.kind === "trap") {
      body = [0, 0x00, 0x0b];
    } else if (spec.kind === "second_call_const") {
      const g = globalCount++;
      globalDecls.push(0x7f, 0x01, 0x41, 0x00, 0x0b); // (global (mut i32) (i32.const 0))
      body = [
        0,
        0x23, ...encodeLebU32(g), // global.get g
        0x45, // i32.eqz
        0x04, 0x7f, // if (result i32)
        0x41, 0x01, 0x24, ...encodeLebU32(g), // global.set g = 1
        0x41, ...encodeSlebI32(spec.first),
        0x05, // else
        0x41, ...encodeSlebI32(spec.after),
        0x0b, // end if
        0x0b, // end func
      ];
    } else if (spec.kind === "second_call_trap") {
      const g = globalCount++;
      globalDecls.push(0x7f, 0x01, 0x41, 0x00, 0x0b);
      body = [
        0,
        0x23, ...encodeLebU32(g),
        0x45,
        0x04, 0x7f,
        0x41, 0x01, 0x24, ...encodeLebU32(g),
        0x41, ...encodeSlebI32(spec.first ?? 0),
        0x05,
        0x00, // unreachable
        0x0b,
        0x0b,
      ];
    } else {
      throw new Error(`unknown spec kind ${spec.kind}`);
    }
    codeBody.push(...encodeLebU32(body.length), ...body);
  });

  const sections = [
    ...wasmHdr,
    ...makeWasmSection(1, [1, 0x60, 0, 1, 0x7f]), // type 0: () -> i32
    ...makeWasmSection(3, [...encodeLebU32(fnIndices.length), ...fnIndices]),
    ...makeWasmSection(5, [1, 1, ...encodeLebU32(memPages), ...encodeLebU32(memPages)]),
  ];
  if (globalCount > 0) {
    sections.push(...makeWasmSection(6, [...encodeLebU32(globalCount), ...globalDecls]));
  }
  sections.push(...makeWasmSection(7, exportsBody));
  sections.push(...makeWasmSection(10, codeBody));
  if (initialData) {
    sections.push(
      ...makeWasmSection(11, [
        1,
        0,
        0x41,
        ...encodeSlebI32(initialData.offset),
        0x0b,
        ...encodeLebU32(initialData.bytes.length),
        ...initialData.bytes,
      ])
    );
  }
  return new Uint8Array(sections);
}

test("Regression R3-1 (R2-F1 + R2-B2): Banked SPSR mode validation, HLE IRQ mode guard, MSR mode preservation, GBA mirror round-trip & sp_irq DMA safety", () => {
  // Oracle:
  // 1. gba_load_state rejects invalid 5-bit ARM mode (0x05) in ALL 5 banked SPSRs (offsets 96, 108, 216, 228, 240)
  //    with -8 without mutating live last_error or PC.
  // 2. gba_load_state rejects HLE_IRQ_RETURN_ADDR (0x00000138) when mode != MODE_IRQ or Thumb (FLAG_T) is set
  //    or depth == 0; accepts ONLY (depth > 0 && !is_thumb && mode == MODE_IRQ).
  // 3. Guest MSR CPSR_c (#0x05, #0x14, reg 0x94) & MSR SPSR_c (#0x05) preserve valid ARM mode bits so live
  //    snapshot() -> restore() always succeeds.
  // 4. Legitimate GBA execution in ROM Wait-State 1 (0x0A0000CC), Wait-State 2 (0x0C0000CC), IWRAM mirror
  //    (0x03008000), and EWRAM mirror (0x02040000) round-trips through snapshot() -> restore() cleanly.
  // 5. Contrived sp_irq inside DMA3 MMIO during IRQ dispatch does not trigger DMA or leave line_cycles >= 1232.
  const rom = buildTestRom([enc.b(0xc0, 0xc0)]);
  const { ex, mem, view } = loadRawCoreForOracle(rom);
  const stateLen = ex.gba_save_state() >>> 0;
  const statePtr = ex.gba_get_state_ptr() >>> 0;
  const validCopy = new Uint8Array(mem.subarray(statePtr, statePtr + stateLen));

  // 1) All 5 banked SPSRs with invalid mode 0x05 rejected atomically
  for (const [name, off] of [
    ["spsr_irq", 96],
    ["spsr_svc", 108],
    ["spsr_fiq", 216],
    ["spsr_abt", 228],
    ["spsr_und", 240],
  ]) {
    mem.set(validCopy, statePtr);
    view.setUint32(statePtr + off, 0x00000005, true);
    assert.equal(ex.gba_load_state(stateLen), -8, `${name}=0x05 must be rejected with -8`);
    assert.equal(ex.gba_get_last_error() >>> 0, 0, `${name} rejection must not mutate last_error`);
    assert.equal(ex.gba_get_pc() >>> 0, GBA_ROM_BASE, `${name} rejection must preserve live PC`);
  }

  // 2) HLE_IRQ_RETURN_ADDR mode/Thumb/depth gating
  for (const [label, cpsrVal, depthVal, expectedRc] of [
    ["MODE_SYS ARM depth=1", 0x1f, 1, -8],
    ["MODE_SYS Thumb depth=1", 0x3f, 1, -8],
    ["MODE_IRQ Thumb depth=1", 0x32, 1, -8],
    ["MODE_SVC ARM depth=1", 0x13, 1, -8],
    ["MODE_IRQ ARM depth=0", 0x92, 0, -8],
    ["MODE_IRQ ARM depth=1 (valid)", 0x92, 1, 0],
  ]) {
    mem.set(validCopy, statePtr);
    view.setUint32(statePtr + 12, cpsrVal, true);
    view.setUint32(statePtr + 76, 0x00000138, true);
    view.setUint32(statePtr + 156, depthVal, true);
    assert.equal(ex.gba_load_state(stateLen), expectedRc, `HLE return ${label}`);
  }

  // 3) Guest MSR CPSR_c & MSR SPSR_c with invalid modes preserve valid mode bits and allow snapshot -> restore
  const msrCpsrImm = (imm8) => (0xe321f000 | (imm8 & 0xff)) >>> 0;
  const msrCpsrReg = (rm) => (0xe121f000 | (rm & 0xf)) >>> 0;
  const msrSpsrImm = (imm8) => (0xe361f000 | (imm8 & 0xff)) >>> 0;
  const msrRom = buildTestRom([
    msrCpsrImm(0x05), // invalid mode 0x05 -> must keep MODE_SYS (0x1F)
    msrCpsrImm(0x14), // invalid mode 0x14 -> must keep MODE_SYS (0x1F)
    enc.movImm(0, 0x94), // I=1 + invalid mode 0x14
    msrCpsrReg(0), // must apply I=1 and keep MODE_SYS -> 0x9F
    msrCpsrImm(0x12), // switch to valid MODE_IRQ
    msrSpsrImm(0x05), // attempt to corrupt SPSR_irq to 0x05 -> must keep MODE_SYS (0x1F)
    enc.b(0xc0 + 6 * 4, 0xc0 + 6 * 4),
  ]);
  const msrAdapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(msrAdapter.load(msrRom).ok, true);
  msrAdapter.step(); // entry B
  const s1 = msrAdapter.step(); // MSR CPSR_c, #0x05
  assert.equal(s1.cpsr & 0x1f, 0x1f);
  const s2 = msrAdapter.step(); // MSR CPSR_c, #0x14
  assert.equal(s2.cpsr & 0x1f, 0x1f);
  msrAdapter.step(); // MOV r0, #0x94
  const s4 = msrAdapter.step(); // MSR CPSR_c, r0 -> I=1, mode=0x1F
  assert.equal(s4.cpsr, 0x9f);
  msrAdapter.step(); // MSR CPSR_c, #0x12 (MODE_IRQ)
  msrAdapter.step(); // MSR SPSR_c, #0x05 (sanitized to keep MODE_SYS)
  const msrSnap = msrAdapter.snapshot();
  assert.equal(msrSnap.ok, true);
  assert.equal(msrAdapter.restore(msrSnap.envelope).ok, true);

  // 4) ROM Wait-State 1/2 mirrors (0x0A, 0x0C) and IWRAM/EWRAM mirrors (0x03008000, 0x02040000) round-trip
  for (const [label, targetAddr] of [
    ["ROM WS1 mirror 0x0A0000CC", 0x0a0000cc],
    ["ROM WS2 mirror 0x0C0000CC", 0x0c0000cc],
  ]) {
    const mirrorRom = buildTestRom(
      [
        enc.ldrImm(0, 15, 4), // load literalPool[0] at 0xCC+4? No: pc+8 = 0xC8; +4 = 0xCC? Patch cleanly below.
        enc.bx(0),
        enc.movImm(1, 0), // pad at 0xC8
        enc.b(0xcc, 0xcc), // infinite loop at 0xCC (executed via 0x0A0000CC / 0x0C0000CC!)
      ],
      { literalPool: [targetAddr] }
    );
    const mv = new DataView(mirrorRom.buffer);
    const poolOff = 0xc0 + 4 * 4;
    mv.setUint32(0xc0, enc.ldrImm(0, 15, poolOff - (0xc0 + 8)), true);
    recomputeHeaderChecksum(mirrorRom);
    const a = createGbaAdapter({ coreWasmBytes });
    assert.equal(a.load(mirrorRom).ok, true);
    a.step(); // entry B -> 0x080000C0
    a.step(); // LDR r0, =targetAddr
    const jumped = a.step(); // BX r0 -> targetAddr
    assert.equal(jumped.pc, targetAddr, `${label}: PC must enter mirror`);
    const snap = a.snapshot();
    assert.equal(snap.ok, true);
    const rst = a.restore(snap.envelope);
    assert.equal(rst.ok, true, `${label}: snapshot -> restore failed: ${rst.code} ${rst.reason}`);
    assert.equal(a.step().pc, targetAddr, `${label}: restored mirror PC must keep executing`);
  }

  for (const [label, writeAddr, jumpAddr] of [
    ["IWRAM mirror 0x03008000", 0x03000000, 0x03008000],
    ["EWRAM mirror 0x02040000", 0x02000000, 0x02040000],
  ]) {
    const ramMirrorRom = buildTestRom(
      [
        enc.ldrImm(0, 15, 0), // pool[0] = writeAddr
        enc.ldrImm(1, 15, 0), // pool[1] = B . (0xEAFFFFFE)
        enc.strImm(1, 0, 0),
        enc.ldrImm(2, 15, 0), // pool[2] = jumpAddr
        enc.bx(2),
      ],
      { literalPool: [writeAddr, 0xeafffffe, jumpAddr] }
    );
    const rv = new DataView(ramMirrorRom.buffer);
    const poolOff = 0xc0 + 5 * 4;
    rv.setUint32(0xc0 + 0 * 4, enc.ldrImm(0, 15, poolOff + 0 - (0xc0 + 0 * 4 + 8)), true);
    rv.setUint32(0xc0 + 1 * 4, enc.ldrImm(1, 15, poolOff + 4 - (0xc0 + 1 * 4 + 8)), true);
    rv.setUint32(0xc0 + 3 * 4, enc.ldrImm(2, 15, poolOff + 8 - (0xc0 + 3 * 4 + 8)), true);
    recomputeHeaderChecksum(ramMirrorRom);
    const a = createGbaAdapter({ coreWasmBytes });
    assert.equal(a.load(ramMirrorRom).ok, true);
    for (let i = 0; i < 6; i++) a.step(); // entry B + 5 insns -> BX jumpAddr
    assert.equal(a.getDiagnostics().pc, jumpAddr, `${label}: PC must be at RAM mirror`);
    const snap = a.snapshot();
    assert.equal(snap.ok, true);
    const rst = a.restore(snap.envelope);
    assert.equal(rst.ok, true, `${label}: snapshot -> restore failed: ${rst.code} ${rst.reason}`);
    assert.equal(a.step().pc, jumpAddr);
  }

  // 5) sp_irq inside DMA3 MMIO (0x040000DC + 24 = 0x040000F4) cannot trigger DMA or corrupt line_cycles on IRQ dispatch
  const irqHandlerOff = 0xc0 + 18 * 4;
  const irqDmaRom = buildTestRom(
    [
      // Install IRQ handler at 0x03007FFC -> ROM + irqHandlerOff
      enc.ldrImm(4, 15, 0), // idx 0: pool[0] = 0x03007FFC
      enc.ldrImm(5, 15, 0), // idx 1: pool[1] = 0x08000000 + irqHandlerOff
      enc.strImm(5, 4, 0), // idx 2
      // Switch to MODE_IRQ and point sp_irq to 0x040000F4 (so sp_irq - 24 == 0x040000DC == DMA3CNT_L/H)
      msrCpsrImm(0x12), // idx 3
      enc.ldrImm(13, 15, 0), // idx 4: pool[2] = 0x040000F4
      msrCpsrImm(0x1f), // idx 5: back to MODE_SYS (I=0)
      // Enable VBlank IRQ in DISPSTAT, IE, IME
      enc.movImm(6, 0x04000000), // idx 6
      enc.movImm(7, 0x0008), // idx 7
      enc.strhImm(7, 6, 0x04), // idx 8: DISPSTAT VBlank IRQ
      enc.addImm(8, 6, 0x200), // idx 9: 0x04000200
      enc.movImm(7, 0x0001), // idx 10
      enc.strhImm(7, 8, 0), // idx 11: IE = VBlank
      enc.strhImm(7, 8, 8), // idx 12: IME = 1
      // Load r0 = 0x84000000 (DMA3 enable + 32-bit + count 0 = 65536 words if DMA triggered!)
      enc.ldrImm(0, 15, 0), // idx 13: pool[3] = 0x84000000
      enc.swi(0x02), // idx 14: Halt until VBlank IRQ dispatches and writes r0 to [0x040000DC]
      enc.b(0xc0 + 15 * 4, 0xc0 + 15 * 4), // idx 15
      enc.movImm(1, 0), // idx 16 pad
      enc.movImm(1, 0), // idx 17 pad
      // IRQ handler at idx 18: spin cleanly so we can snapshot while in IRQ
      enc.b(irqHandlerOff, irqHandlerOff), // idx 18
    ],
    { literalPool: [0x03007ffc, GBA_ROM_BASE + irqHandlerOff, 0x040000f4, 0x84000000] }
  );
  const dv = new DataView(irqDmaRom.buffer);
  const dmaPoolOff = 0xc0 + 19 * 4;
  dv.setUint32(0xc0 + 0 * 4, enc.ldrImm(4, 15, dmaPoolOff + 0 - (0xc0 + 0 * 4 + 8)), true);
  dv.setUint32(0xc0 + 1 * 4, enc.ldrImm(5, 15, dmaPoolOff + 4 - (0xc0 + 1 * 4 + 8)), true);
  dv.setUint32(0xc0 + 4 * 4, enc.ldrImm(13, 15, dmaPoolOff + 8 - (0xc0 + 4 * 4 + 8)), true);
  dv.setUint32(0xc0 + 13 * 4, enc.ldrImm(0, 15, dmaPoolOff + 12 - (0xc0 + 13 * 4 + 8)), true);
  recomputeHeaderChecksum(irqDmaRom);
  const irqAdapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(irqAdapter.load(irqDmaRom).ok, true);
  // Step until VBlank IRQ dispatches (entry B + 15 setup insns -> Halt, then VBlank wake)
  for (let i = 0; i < 400; i++) {
    const st = irqAdapter.step();
    assert.equal(st.ok, true);
    if (st.pc === GBA_ROM_BASE + irqHandlerOff) break;
  }
  assert.equal(irqAdapter.getDiagnostics().pc, GBA_ROM_BASE + irqHandlerOff, "IRQ handler must be reached");
  const irqSnap = irqAdapter.snapshot();
  assert.equal(irqSnap.ok, true);
  const irqRaw = Buffer.from(irqSnap.envelope.payload.stateBase64, "base64");
  const lineCyclesAfterIrq = irqRaw.readUInt32LE(116);
  assert.ok(lineCyclesAfterIrq < 1232, `line_cycles must remain < 1232 (got ${lineCyclesAfterIrq})`);
  assert.equal(irqAdapter.restore(irqSnap.envelope).ok, true, "snapshot after sp_irq-in-DMA3-MMIO IRQ must restore cleanly");
});

test("Regression R3-2 (R2-F2): restore() blocks TOCTOU identity getters, __proto__ smuggling, throwing getters & hostile Proxies without mutating state", () => {
  // Oracle:
  // 1. Stateful getters on systemId/sha256 (flipping on read 5) are rejected without invoking getters or mutating live state.
  // 2. Stateful payload getter flipping to JSON.parse('{"__proto__": ...}') on read 2 is rejected without mutating live state.
  // 3. Direct JSON.parse('{"__proto__": ...}') payload is rejected as forbidden_key; Object.create(payload) as invalid_payload.
  // 4. Throwing getter on envelope.payload returns { ok: false, code: "invalid_envelope" } without throwing.
  // 5. Hostile Proxy faking data descriptors cannot bypass single-read isolation or defense-in-depth identity checks.
  // 6. Null-prototype plain-data envelope & payload still restore cleanly.
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, { cartId: "gba/toctou-r3" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot().envelope;
  assert.equal(adapter.runFrame().ok, true);
  const liveDiagBefore = adapter.getDiagnostics();
  const liveFrameBefore = adapter.getFrame().rgba;
  const liveSramBefore = adapter.getSramBytes();

  // 1) TOCTOU identity getter (systemId & sha256 flipping on read 5)
  let sysReads = 0;
  let shaReads = 0;
  const toctouIdEnv = {
    schema: snap.schema,
    get systemId() {
      sysReads += 1;
      return sysReads <= 4 ? snap.systemId : "nes";
    },
    profileId: snap.profileId,
    cartId: snap.cartId,
    get sha256() {
      shaReads += 1;
      return shaReads <= 4 ? snap.sha256 : "0".repeat(64);
    },
    stateVersion: 1,
    payload: { ...snap.payload },
  };
  const rId = adapter.restore(toctouIdEnv);
  assert.equal(rId.ok, false);
  assert.equal(rId.code, "invalid_envelope");
  assert.equal(sysReads, 0);
  assert.equal(shaReads, 0);

  // 2) TOCTOU __proto__ smuggling getter on payload (flipping on read 2)
  let payloadReads = 0;
  const smuggledPayload = JSON.parse(`{"__proto__":${JSON.stringify(snap.payload)}}`);
  const toctouProtoEnv = {
    schema: snap.schema,
    systemId: snap.systemId,
    profileId: snap.profileId,
    cartId: snap.cartId,
    sha256: snap.sha256,
    stateVersion: 1,
    get payload() {
      payloadReads += 1;
      return payloadReads === 1 ? {} : smuggledPayload;
    },
  };
  const rProtoGetter = adapter.restore(toctouProtoEnv);
  assert.equal(rProtoGetter.ok, false);
  assert.equal(rProtoGetter.code, "invalid_envelope");
  assert.equal(payloadReads, 0);

  // 3) Direct __proto__ own key & Object.create prototype-inherited payload
  const directProtoRes = adapter.restore({ ...snap, payload: smuggledPayload });
  assert.equal(directProtoRes.ok, false);
  assert.equal(directProtoRes.code, "forbidden_key");

  const inheritedPayload = Object.create(snap.payload);
  const inheritedRes = adapter.restore({ ...snap, payload: inheritedPayload });
  assert.equal(inheritedRes.ok, false);
  assert.equal(inheritedRes.code, "invalid_payload");

  // 4) Throwing getter on envelope.payload
  const throwingEnv = {
    schema: snap.schema,
    systemId: snap.systemId,
    profileId: snap.profileId,
    cartId: snap.cartId,
    sha256: snap.sha256,
    stateVersion: 1,
    get payload() {
      throw new Error("hostile getter boom");
    },
  };
  const rThrow = adapter.restore(throwingEnv);
  assert.equal(rThrow.ok, false);
  assert.equal(rThrow.code, "invalid_envelope");

  // 5) Hostile Proxy: throwing trap & multi-read fake-descriptor Proxy
  const throwingProxy = new Proxy(
    {},
    {
      getOwnPropertyDescriptor() {
        throw new Error("hostile proxy trap");
      },
      ownKeys() {
        return ["schema"];
      },
    }
  );
  assert.equal(adapter.restore(throwingProxy).code, "invalid_envelope");

  let proxyDescReads = 0;
  const flippingProxy = new Proxy(
    { ...snap, payload: { ...snap.payload } },
    {
      getOwnPropertyDescriptor(target, prop) {
        if (prop === "systemId") {
          proxyDescReads += 1;
          return {
            value: proxyDescReads === 1 ? "nes" : snap.systemId,
            enumerable: true,
            writable: true,
            configurable: true,
          };
        }
        return Object.getOwnPropertyDescriptor(target, prop);
      },
    }
  );
  const rProxyFlip = adapter.restore(flippingProxy);
  assert.equal(rProxyFlip.ok, false);
  assert.equal(rProxyFlip.code, "system_mismatch");
  assert.equal(proxyDescReads, 1, "Proxy property descriptor must be read strictly once");

  // Live state and diagnostics must remain 100% unmodified after all failed restore attempts
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.equal(adapter.getDiagnostics().frameCount, liveDiagBefore.frameCount);
  assert.deepEqual(adapter.getFrame().rgba, liveFrameBefore);
  assert.deepEqual(adapter.getSramBytes(), liveSramBefore);

  // 6) Legitimate null-prototype plain-data envelope & payload restores cleanly
  const nullProtoPayload = Object.assign(Object.create(null), snap.payload);
  const nullProtoEnv = Object.assign(Object.create(null), { ...snap, payload: nullProtoPayload });
  assert.equal(adapter.restore(nullProtoEnv).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
});

test("Regression R3-3 (R2-B1 + R2-B3): Runtime hostile WASM traps/OOB bounds with restore rollback & detached ArrayBuffer safety", () => {
  // Oracle:
  // 1. Hostile import-free WASM trapping in gba_run_frame / gba_step_instruction returns { ok: false, code: "wasm_trap", halted: true }.
  // 2. Hostile WASM with gba_save_state returning 0x200000 returns { ok: false, code: "abi_bounds_error" } in snapshot().
  // 3. Hostile WASM trapping in gba_load_state returns { ok: false, code: "wasm_trap" }, preserves lastErrorCode === null,
  //    AND rolls back state_buf bytes inside linear memory.
  // 4. Stateful hostile WASM returning OOB fb_ptr on call 2 returns { ok: false, code: "abi_bounds_error" } in runFrame();
  //    OOB sram_ptr on call 2 returns zeroed 64 KiB in getSramBytes() and abi_bounds_error in snapshot().
  // 5. Detached ArrayBuffer (and Uint8Array backed by detached ArrayBuffer) returns { ok: false, code: "invalid_input" }
  //    in validateGbaRom, validateGbaCoreWasm, and adapter.load without throwing.

  // 1) Trapping gba_run_frame
  const trapRunWasm = makeHostileCoreWasm({ overrides: { gba_run_frame: { kind: "trap" } } });
  const a1 = createGbaAdapter({ coreWasmBytes: trapRunWasm });
  assert.equal(a1.load(homebrewBytes).ok, true);
  const rfTrap = a1.runFrame();
  assert.equal(rfTrap.ok, false);
  assert.equal(rfTrap.code, "wasm_trap");
  assert.equal(rfTrap.halted, true);
  assert.equal(rfTrap.cycles, 0);
  assert.equal(rfTrap.frameDirty, false);
  assert.equal(a1.getDiagnostics().lastErrorCode, "wasm_trap");

  // 2) Trapping gba_step_instruction
  const trapStepWasm = makeHostileCoreWasm({ overrides: { gba_step_instruction: { kind: "trap" } } });
  const a2 = createGbaAdapter({ coreWasmBytes: trapStepWasm });
  assert.equal(a2.load(homebrewBytes).ok, true);
  const stTrap = a2.step();
  assert.equal(stTrap.ok, false);
  assert.equal(stTrap.code, "wasm_trap");
  assert.equal(stTrap.halted, true);
  assert.equal(a2.getDiagnostics().lastErrorCode, "wasm_trap");

  // 3) Stateless OOB gba_save_state => 0x200000
  const oobSaveWasm = makeHostileCoreWasm({
    overrides: { gba_save_state: { kind: "const", value: 0x200000 } },
  });
  const a3 = createGbaAdapter({ coreWasmBytes: oobSaveWasm });
  assert.equal(a3.load(homebrewBytes).ok, true);
  const snapOob = a3.snapshot();
  assert.equal(snapOob.ok, false);
  assert.equal(snapOob.code, "abi_bounds_error");

  // 4) Trapping gba_load_state with verified state_buf rollback and untouched lastErrorCode
  const sentinel = [0x5a, 0xa5, 0x3c, 0xc3];
  const trapLoadWasm = makeHostileCoreWasm({
    overrides: { gba_load_state: { kind: "trap" } },
    initialData: { offset: 0, bytes: sentinel },
  });
  const a4 = createGbaAdapter({ coreWasmBytes: trapLoadWasm });
  assert.equal(a4.load(homebrewBytes).ok, true);
  const baseSnap = a4.snapshot();
  assert.equal(baseSnap.ok, true);
  const baseRaw = Buffer.from(baseSnap.envelope.payload.stateBase64, "base64");
  assert.deepEqual(Array.from(baseRaw.subarray(0, 4)), sentinel);
  const altCoreWasm = makeHostileCoreWasm({
    initialData: { offset: 0, bytes: [0x11, 0x22, 0x33, 0x44] },
  });
  const a4Helper = createGbaAdapter({ coreWasmBytes: altCoreWasm });
  assert.equal(a4Helper.load(homebrewBytes).ok, true);
  const altSnap = a4Helper.snapshot().envelope;
  const rstTrap = a4.restore(altSnap);
  assert.equal(rstTrap.ok, false);
  assert.equal(rstTrap.code, "wasm_trap");
  assert.equal(a4.getDiagnostics().lastErrorCode, null, "trapping restore must not mutate live lastErrorCode");
  // Confirm rollback restored original sentinel bytes inside linear memory!
  const afterRollbackSnap = a4.snapshot();
  assert.equal(afterRollbackSnap.ok, true);
  const afterRollbackRaw = Buffer.from(afterRollbackSnap.envelope.payload.stateBase64, "base64");
  assert.deepEqual(Array.from(afterRollbackRaw.subarray(0, 4)), sentinel, "trapping gba_load_state must roll back state_buf");

  // 5) Dynamic 2nd-call OOB gba_get_fb_ptr => abi_bounds_error on runFrame()
  const oobFb2Wasm = makeHostileCoreWasm({
    overrides: { gba_get_fb_ptr: { kind: "second_call_const", first: 0, after: 0x200000 } },
  });
  const a5 = createGbaAdapter({ coreWasmBytes: oobFb2Wasm });
  assert.equal(a5.load(homebrewBytes).ok, true);
  const rfOob = a5.runFrame();
  assert.equal(rfOob.ok, false);
  assert.equal(rfOob.code, "abi_bounds_error");
  assert.equal(rfOob.halted, true);

  // 6) Dynamic 2nd-call OOB gba_get_sram_ptr => zeroed 64 KiB on getSramBytes() & abi_bounds_error on snapshot()
  const oobSram2Wasm = makeHostileCoreWasm({
    overrides: { gba_get_sram_ptr: { kind: "second_call_const", first: 0, after: 0x200000 } },
  });
  const a6 = createGbaAdapter({ coreWasmBytes: oobSram2Wasm });
  assert.equal(a6.load(homebrewBytes).ok, true);
  const sramFallback = a6.getSramBytes();
  assert.equal(sramFallback.length, 65536);
  assert.equal(sramFallback.every((b) => b === 0), true);
  const snapSramOob = a6.snapshot();
  assert.equal(snapSramOob.ok, false);
  assert.equal(snapSramOob.code, "abi_bounds_error");

  // 7) Trapping gba_set_input & gba_get_pc after load() do not throw
  const trapInputPcWasm = makeHostileCoreWasm({
    overrides: {
      gba_set_input: { kind: "second_call_trap", first: 0 },
      gba_get_pc: { kind: "trap" },
    },
  });
  const a7 = createGbaAdapter({ coreWasmBytes: trapInputPcWasm });
  assert.equal(a7.load(homebrewBytes).ok, true);
  assert.doesNotThrow(() => a7.setInput({ buttons: GBA_BUTTON.A }));
  assert.equal(a7.keyDown("ArrowRight"), false);
  assert.equal(a7.keyUp("ArrowRight"), false);
  const trapDiag = a7.getDiagnostics();
  assert.equal(trapDiag.halted, true);
  assert.equal(validateDiagnostics(trapDiag).ok, true);

  // 8) Detached ArrayBuffer (R2-B3)
  const romAb = homebrewBytes.slice().buffer;
  const romU8View = new Uint8Array(romAb);
  structuredClone(romAb, { transfer: [romAb] });
  assert.equal(romAb.detached, true);

  const wasmAb = coreWasmBytes.slice().buffer;
  const wasmU8View = new Uint8Array(wasmAb);
  structuredClone(wasmAb, { transfer: [wasmAb] });
  assert.equal(wasmAb.detached, true);

  assert.equal(validateGbaRom(romAb).code, "invalid_input");
  assert.equal(validateGbaRom(romU8View).code, "invalid_input");
  assert.equal(validateGbaCoreWasm(wasmAb).code, "invalid_input");
  assert.equal(validateGbaCoreWasm(wasmU8View).code, "invalid_input");

  const liveAdapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(liveAdapter.load(homebrewBytes).ok, true);
  assert.equal(liveAdapter.load(romAb).code, "invalid_input");
  assert.equal(liveAdapter.load(romU8View).code, "invalid_input");
  assert.equal(liveAdapter.load(homebrewBytes, { coreWasmBytes: wasmAb }).code, "invalid_input");
  assert.equal(liveAdapter.getDiagnostics().loaded, true);
  assert.equal(liveAdapter.getDiagnostics().lastErrorCode, null);
});

// ---------- 10. Round 4 Adversarial Hardening Regression Test (Test 31) ----------

test("Regression R4-1 (R3-F1 + R3-F2): Bounded restore() slot/key expansion, Array subclass rejection & spoofed/Proxy buffer fail-closed safety", () => {
  // Oracle:
  // 1. Sparse-array DAG (1,000 x 10,000) inside a valid envelope AND inside schema-less { payload }
  //    is rejected immediately (< 50 ms) with { ok: false, code: "payload_too_complex" }.
  // 2. Flat object with 10,001 keys (top-level and nested) and pure nested 200 x 5,000 array
  //    are rejected immediately (< 50 ms) with { ok: false, code: "payload_too_complex" }.
  // 3. Custom Array subclass (`class MyArray extends Array {}`) is rejected with { ok: false, code: "invalid_envelope" }.
  // 4. Proxy-wrapped, Object.create-spoofed, prototype-mutated, and throwing-subclass Uint8Array/ArrayBuffer
  //    inputs return { ok: false, code: "invalid_input" } across ALL 4 entry points (validateGbaRom,
  //    validateGbaCoreWasm, adapter.validate, adapter.load) with zero uncaught exceptions and untouched live state.
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, { cartId: "gba/r4-hardening" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot().envelope;
  assert.equal(adapter.runFrame().ok, true);

  const diagBeforeF1 = adapter.getDiagnostics();
  const frameBeforeF1 = adapter.getFrame().rgba;
  const sramBeforeF1 = adapter.getSramBytes();

  // --- R3-F1: Complexity / amplification bounds & Array subclass rejection ---
  const sparseRow = new Array(10_000);
  const sparseDag = new Array(1_000).fill(sparseRow);

  const tDagValid0 = performance.now();
  const dagValidRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, dag: sparseDag },
  });
  const dagValidMs = performance.now() - tDagValid0;
  assert.equal(dagValidRes.ok, false);
  assert.equal(dagValidRes.code, "payload_too_complex");
  assert.ok(dagValidMs < 50, `sparse-array DAG inside valid envelope took ${dagValidMs.toFixed(2)} ms (>= 50 ms)`);

  const tDagRaw0 = performance.now();
  const dagRawRes = adapter.restore({ payload: sparseDag });
  const dagRawMs = performance.now() - tDagRaw0;
  assert.equal(dagRawRes.ok, false);
  assert.equal(dagRawRes.code, "payload_too_complex");
  assert.ok(dagRawMs < 50, `sparse-array DAG inside schema-less object took ${dagRawMs.toFixed(2)} ms (>= 50 ms)`);

  const flatObj = {};
  for (let i = 0; i < 10_001; i++) flatObj[`k${i}`] = i;

  const tFlatTop0 = performance.now();
  const flatTopRes = adapter.restore(flatObj);
  const flatTopMs = performance.now() - tFlatTop0;
  assert.equal(flatTopRes.ok, false);
  assert.equal(flatTopRes.code, "payload_too_complex");
  assert.ok(flatTopMs < 50, `10,001-key flat envelope took ${flatTopMs.toFixed(2)} ms (>= 50 ms)`);

  const tFlatNested0 = performance.now();
  const flatNestedRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, flat: flatObj },
  });
  const flatNestedMs = performance.now() - tFlatNested0;
  assert.equal(flatNestedRes.ok, false);
  assert.equal(flatNestedRes.code, "payload_too_complex");
  assert.ok(flatNestedMs < 50, `10,001-key nested object took ${flatNestedMs.toFixed(2)} ms (>= 50 ms)`);

  const pureNested = Array.from({ length: 200 }, () => new Array(5_000).fill(0));
  const tNested0 = performance.now();
  const nestedRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, matrix: pureNested },
  });
  const nestedMs = performance.now() - tNested0;
  assert.equal(nestedRes.ok, false);
  assert.equal(nestedRes.code, "payload_too_complex");
  assert.ok(nestedMs < 50, `pure nested 200x5,000 array took ${nestedMs.toFixed(2)} ms (>= 50 ms)`);

  const tNestedRaw0 = performance.now();
  const nestedRawRes = adapter.restore({ payload: pureNested });
  const nestedRawMs = performance.now() - tNestedRaw0;
  assert.equal(nestedRawRes.ok, false);
  assert.equal(nestedRawRes.code, "payload_too_complex");
  assert.ok(nestedRawMs < 50, `schema-less 200x5,000 array took ${nestedRawMs.toFixed(2)} ms (>= 50 ms)`);

  class MyArray extends Array {}
  const subArrNestedRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, extra: new MyArray(1, 2, 3) },
  });
  assert.equal(subArrNestedRes.ok, false);
  assert.equal(subArrNestedRes.code, "invalid_envelope");

  const subArrTopRes = adapter.restore(new MyArray(1, 2, 3));
  assert.equal(subArrTopRes.ok, false);
  assert.equal(subArrTopRes.code, "invalid_envelope");

  // Confirm zero live state mutation after all R3-F1 rejections and legitimate restore still works.
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.equal(adapter.getDiagnostics().frameCount, diagBeforeF1.frameCount);
  assert.deepEqual(adapter.getFrame().rgba, frameBeforeF1);
  assert.deepEqual(adapter.getSramBytes(), sramBeforeF1);
  assert.equal(adapter.restore(snap).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // --- R3-F2: Proxy, prototype-spoofed & throwing-subclass Uint8Array/ArrayBuffer inputs ---
  assert.equal(adapter.runFrame().ok, true);
  const diagBeforeF2 = adapter.getDiagnostics();
  const frameBeforeF2 = adapter.getFrame().rgba;
  const sramBeforeF2 = adapter.getSramBytes();

  class ThrowingBufferU8 extends Uint8Array {
    get buffer() {
      throw new Error("hostile Uint8Array.buffer getter");
    }
  }
  class ThrowingOffsetU8 extends Uint8Array {
    get byteOffset() {
      throw new Error("hostile Uint8Array.byteOffset getter");
    }
  }
  class ThrowingDetachedAB extends ArrayBuffer {
    get detached() {
      throw new Error("hostile ArrayBuffer.detached getter");
    }
  }

  const hostileBuffers = [
    ["Proxy(Uint8Array)", new Proxy(new Uint8Array(256), {})],
    ["Proxy(ArrayBuffer)", new Proxy(new ArrayBuffer(256), {})],
    [
      "Proxy(ArrayBuffer) forged detached=false",
      new Proxy(new ArrayBuffer(256), {
        get(target, prop) {
          if (prop === "detached") return false;
          return Reflect.get(target, prop, target);
        },
      }),
    ],
    ["Object.create(Uint8Array.prototype)", Object.create(Uint8Array.prototype)],
    ["Object.create(ArrayBuffer.prototype)", Object.create(ArrayBuffer.prototype)],
    [
      "Object.create(ArrayBuffer.prototype) forged detached=false",
      Object.create(ArrayBuffer.prototype, { detached: { value: false } }),
    ],
    ["ThrowingBufferU8 subclass", new ThrowingBufferU8(256)],
    ["ThrowingOffsetU8 subclass", new ThrowingOffsetU8(256)],
    ["ThrowingDetachedAB subclass", new ThrowingDetachedAB(256)],
    ["Prototype-mutated Int8Array", Object.setPrototypeOf(new Int8Array(256), Uint8Array.prototype)],
  ];

  for (const [label, badInput] of hostileBuffers) {
    const rRom = validateGbaRom(badInput);
    assert.equal(rRom.ok, false, `validateGbaRom(${label}) must fail`);
    assert.equal(rRom.code, "invalid_input", `validateGbaRom(${label}) code mismatch`);

    const rWasm = validateGbaCoreWasm(badInput);
    assert.equal(rWasm.ok, false, `validateGbaCoreWasm(${label}) must fail`);
    assert.equal(rWasm.code, "invalid_input", `validateGbaCoreWasm(${label}) code mismatch`);

    const rVal = adapter.validate(badInput);
    assert.equal(rVal.ok, false, `adapter.validate(${label}) must fail`);
    assert.equal(rVal.code, "invalid_input", `adapter.validate(${label}) code mismatch`);

    const rLoad = adapter.load(badInput);
    assert.equal(rLoad.ok, false, `adapter.load(${label}) must fail`);
    assert.equal(rLoad.code, "invalid_input", `adapter.load(${label}) code mismatch`);

    const rCoreOverride = adapter.load(homebrewBytes, { coreWasmBytes: badInput });
    assert.equal(rCoreOverride.ok, false, `adapter.load(rom, {coreWasmBytes:${label}}) must fail`);
    assert.equal(rCoreOverride.code, "invalid_input");

    assert.throws(
      () => createGbaAdapter({ coreWasmBytes: badInput }),
      /invalid_input/,
      `createGbaAdapter({coreWasmBytes:${label}}) must throw invalid_input`
    );
  }

  // Live state, diagnostics, framebuffer & SRAM must remain 100% untouched after all R3-F2 attempts.
  assert.equal(adapter.getDiagnostics().loaded, true);
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.equal(adapter.getDiagnostics().frameCount, diagBeforeF2.frameCount);
  assert.deepEqual(adapter.getFrame().rgba, frameBeforeF2);
  assert.deepEqual(adapter.getSramBytes(), sramBeforeF2);

  // Genuine ArrayBuffer & Node Buffer remain fully supported.
  const realRomAb = homebrewBytes.slice().buffer;
  const realCoreAb = coreWasmBytes.slice().buffer;
  assert.equal(validateGbaRom(realRomAb).ok, true);
  assert.equal(validateGbaCoreWasm(realCoreAb).ok, true);
  assert.equal(validateGbaRom(Buffer.from(homebrewBytes)).ok, true);
  const freshFromAb = createGbaAdapter({ coreWasmBytes: realCoreAb });
  assert.equal(freshFromAb.load(realRomAb).ok, true);
});

// ---------- 11. Round 5 Adversarial Hardening Regression Test (Test 32) ----------

function makeStatefulRollbackCoreWasm(failMode) {
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const STATE_PTR = 0x00000;
  const SRAM_PTR = 0x10000;
  const FB_PTR = 0x20000;
  const ROM_PTR = 0x50000;
  const ROM_CAP = 0x20000;

  // Type 0: () -> i32; Type 1: (i32) -> i32
  const typeSection = makeWasmSection(1, [
    2,
    0x60, 0, 1, 0x7f,
    0x60, 1, 0x7f, 1, 0x7f,
  ]);

  // Globals:
  // g0 = $pc (init 0x080000c0)
  // g1 = $input (init 0)
  // g2 = $setInputCalls (init 0)
  // g3 = $fbPtrCalls (init 0)
  // g4 = $lastErrCalls (init 0)
  const globalsSection = makeWasmSection(6, [
    5,
    0x7f, 0x01, 0x41, ...encodeSlebI32(0x080000c0), 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
  ]);

  const constBody = (v) => [0, 0x41, ...encodeSlebI32(v), 0x0b];

  // gba_save_state(): writes $pc to state_buf[0..4] and sram[0..4] to state_buf[4..8], returns 65536
  const saveStateBody = [
    0,
    0x41, ...encodeSlebI32(STATE_PTR),
    0x23, 0x00, // global.get $pc
    0x36, 0x02, 0x00, // i32.store
    0x41, ...encodeSlebI32(STATE_PTR + 4),
    0x41, ...encodeSlebI32(SRAM_PTR),
    0x28, 0x02, 0x00, // i32.load
    0x36, 0x02, 0x00, // i32.store
    0x41, ...encodeSlebI32(65536),
    0x0b,
  ];

  // gba_load_state(len): loads $pc from state_buf[0..4], copies state_buf[4..8] -> sram[0..4],
  // overwrites fb[0..4] with 0xffbadcfe (so test proves rgbaOut is NOT torn on finalization trap), returns 0.
  const loadStateBody = [
    0,
    0x41, ...encodeSlebI32(STATE_PTR),
    0x28, 0x02, 0x00,
    0x24, 0x00, // global.set $pc
    0x41, ...encodeSlebI32(SRAM_PTR),
    0x41, ...encodeSlebI32(STATE_PTR + 4),
    0x28, 0x02, 0x00,
    0x36, 0x02, 0x00,
    0x41, ...encodeSlebI32(FB_PTR),
    0x41, ...encodeSlebI32(0xffbadcfe | 0),
    0x36, 0x02, 0x00,
    0x41, 0x00,
    0x0b,
  ];

  // gba_set_input(mask): increments g2; if failMode === "set_input_trap" && g2 >= 3 -> unreachable; else g1 = mask.
  const setInputBody = [
    0,
    0x23, 0x02, 0x41, 0x01, 0x6a, 0x24, 0x02, // g2 += 1
    ...(failMode === "set_input_trap"
      ? [0x23, 0x02, 0x41, 0x03, 0x4f, 0x04, 0x40, 0x00, 0x0b] // if (g2 >= 3) unreachable
      : []),
    0x20, 0x00, 0x24, 0x01, // global.set $input (local.get 0)
    0x41, 0x00,
    0x0b,
  ];

  // gba_get_fb_ptr(): increments g3; if failMode === "fb_oob" && g3 == 3 -> 0xFFFFFFF0; else FB_PTR.
  const getFbPtrBody = [
    0,
    0x23, 0x03, 0x41, 0x01, 0x6a, 0x24, 0x03, // g3 += 1
    ...(failMode === "fb_oob"
      ? [
          0x23, 0x03, 0x41, 0x03, 0x46, // g3 == 3
          0x04, 0x7f,
          0x41, ...encodeSlebI32(0xfffffff0 | 0),
          0x05,
          0x41, ...encodeSlebI32(FB_PTR),
          0x0b,
        ]
      : [0x41, ...encodeSlebI32(FB_PTR)]),
    0x0b,
  ];

  // gba_get_last_error(): increments g4; if failMode === "last_err_trap" && g4 >= 2 -> unreachable; else 0.
  const getLastErrorBody = [
    0,
    0x23, 0x04, 0x41, 0x01, 0x6a, 0x24, 0x04, // g4 += 1
    ...(failMode === "last_err_trap"
      ? [0x23, 0x04, 0x41, 0x02, 0x4f, 0x04, 0x40, 0x00, 0x0b] // if (g4 >= 2) unreachable
      : []),
    0x41, 0x00,
    0x0b,
  ];

  const funcs = [
    ["plaza_abi_version", 0, constBody(1)],
    ["gba_reset", 0, constBody(0)],
    ["gba_load_rom", 1, constBody(0)],
    ["gba_step_instruction", 0, constBody(1)],
    ["gba_run_frame", 1, constBody(1)],
    ["gba_set_input", 1, setInputBody],
    ["gba_get_fb_ptr", 0, getFbPtrBody],
    ["gba_get_fb_len", 0, constBody(GBA_FB_BYTES)],
    ["gba_get_sram_ptr", 0, constBody(SRAM_PTR)],
    ["gba_get_sram_len", 0, constBody(65536)],
    ["gba_get_rom_ptr", 0, constBody(ROM_PTR)],
    ["gba_get_rom_cap", 0, constBody(ROM_CAP)],
    ["gba_get_state_ptr", 0, constBody(STATE_PTR)],
    ["gba_get_state_len", 0, constBody(65536)],
    ["gba_save_state", 0, saveStateBody],
    ["gba_load_state", 1, loadStateBody],
    ["gba_get_pc", 0, [0, 0x23, 0x00, 0x0b]],
    ["gba_get_cpsr", 0, constBody(0x1f)],
    // Expose state_buf[0..4] directly via gba_get_cycles to inspect sentinel rollback without calling gba_save_state.
    ["gba_get_cycles", 0, [0, 0x41, ...encodeSlebI32(STATE_PTR), 0x28, 0x02, 0x00, 0x0b]],
    ["gba_get_frame_count", 0, constBody(1)],
    ["gba_get_halted", 0, constBody(0)],
    ["gba_get_last_error", 0, getLastErrorBody],
    // Expose live $input via gba_get_fuel_used to verify inputMask rollback in WASM core.
    ["gba_get_fuel_used", 0, [0, 0x23, 0x01, 0x0b]],
  ];

  const fnTypeIndices = funcs.map(([, typeIdx]) => typeIdx);
  const exportsBody = [
    ...encodeLebU32(funcs.length + 1),
    ...makeWasmString("memory"),
    0x02,
    0,
  ];
  const codeBody = [...encodeLebU32(funcs.length)];
  funcs.forEach(([name, , body], idx) => {
    exportsBody.push(...makeWasmString(name), 0x00, ...encodeLebU32(idx));
    codeBody.push(...encodeLebU32(body.length), ...body);
  });

  const dataSection = makeWasmSection(11, [
    3,
    // Segment 0: state_buf[0..4] sentinel = 0xdeadbeef LE
    0, 0x41, ...encodeSlebI32(STATE_PTR), 0x0b, 4, 0xef, 0xbe, 0xad, 0xde,
    // Segment 1: sram[0..4] = [0xaa, 0xbb, 0xcc, 0xdd]
    0, 0x41, ...encodeSlebI32(SRAM_PTR), 0x0b, 4, 0xaa, 0xbb, 0xcc, 0xdd,
    // Segment 2: fb[0..4] = [0x10, 0x20, 0x30, 0xff]
    0, 0x41, ...encodeSlebI32(FB_PTR), 0x0b, 4, 0x10, 0x20, 0x30, 0xff,
  ]);

  return new Uint8Array([
    ...wasmHdr,
    ...typeSection,
    ...makeWasmSection(3, [...encodeLebU32(fnTypeIndices.length), ...fnTypeIndices]),
    ...makeWasmSection(5, [1, 1, 10, 10]), // 10 pages = 640 KiB
    ...globalsSection,
    ...makeWasmSection(7, exportsBody),
    ...makeWasmSection(10, codeBody),
    ...dataSection,
  ]);
}

test("Regression R5-1 (R4-1-F1..F3 + R4-2-F1..F2 + O1/O2): Pure-JSON schema guard, unstringifiable errors, hostile meta/setInput, atomic restore rollback, buffer subclasses & Symbol/non-index array guards", () => {
  // Oracle:
  // 1. R4-2-F1: Pure-JSON non-string schema objects (e.g. {"schema":{"toString":null,"valueOf":null}})
  //    return { ok: false, code: "schema_mismatch" } with zero throw and untouched live state.
  // 2. R4-2-F2: Hostile Proxy traps throwing unstringifiable errors (Object.create(null), throwing .message
  //    getter, { message: Symbol("x") }) return { ok: false, code: "invalid_envelope" } with zero throw.
  // 3. R4-1-F1: Hostile meta Proxies/getters in load() fail closed as invalid_input without mutating live
  //    state/lastErrorCode; hostile setInput() Proxies/getters and non-string keyDown/keyUp never throw
  //    or corrupt inputMask.
  // 4. R4-1-F2: Stateful hostile WASM returning 0 from gba_load_state followed by (a) gba_set_input trap,
  //    (b) OOB gba_get_fb_ptr (0xFFFFFFF0), or (c) gba_get_last_error trap atomically rolls back live
  //    PC, live SRAM, state_buf sentinel (0xdeadbeef), and leaves JS rgbaOut/paused/inputMask/lastErrorCode intact.
  // 5. R4-1-F3: ArrayBuffer/Uint8Array subclasses with throwing/spoofing .byteLength, [Symbol.toStringTag],
  //    .subarray, or .slice carrying valid payloads fail closed as invalid_input across all 6 entry points,
  //    while genuine Uint8Array, sliced subarray (byteOffset > 0), ArrayBuffer, Node Buffer & sliced Node Buffer pass.
  // 6. R4-2-O1/O2: Arrays with non-index properties and objects/arrays with own Symbol properties fail closed
  //    as invalid_envelope without invoking getters, while legitimate snapshots restore cleanly.
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, { cartId: "gba/r5-hardening" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot().envelope;
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.keyDown("ArrowRight"), true);

  const diagBefore = adapter.getDiagnostics();
  const frameBefore = adapter.getFrame().rgba;
  const sramBefore = adapter.getSramBytes();

  // --- 1) R4-2-F1: Pure-JSON non-string schema objects ---
  for (const [label, env] of [
    ["JSON null toString/valueOf", JSON.parse('{"schema":{"toString":null,"valueOf":null}}')],
    ["JSON numeric toString/valueOf", JSON.parse('{"schema":{"toString":1,"valueOf":1}}')],
    ["JSON string toString/valueOf", JSON.parse('{"schema":{"toString":"x","valueOf":"y"}}')],
    ["null-proto schema object", { schema: Object.create(null) }],
  ]) {
    const res = adapter.restore(env);
    assert.equal(res.ok, false, `${label} must fail`);
    assert.equal(res.code, "schema_mismatch", `${label} must fail with schema_mismatch`);
  }

  // --- 2) R4-2-F2: Unstringifiable thrown values from hostile Proxy traps ---
  const hostileThrownValues = [
    ["Object.create(null)", () => Object.create(null)],
    ["{ toString: null, valueOf: null }", () => ({ toString: null, valueOf: null })],
    [
      "throwing .message getter",
      () => ({
        get message() {
          throw new Error("nested-boom");
        },
      }),
    ],
    ["{ message: Symbol('x') }", () => ({ message: Symbol("x") })],
    [
      "{ message: { toString: null, valueOf: null } }",
      () => ({ message: { toString: null, valueOf: null } }),
    ],
  ];
  for (const [label, makeErr] of hostileThrownValues) {
    const proxyEnv = new Proxy(
      {},
      {
        getPrototypeOf() {
          throw makeErr();
        },
      }
    );
    const res = adapter.restore(proxyEnv);
    assert.equal(res.ok, false, `unstringifiable throw (${label}) must fail closed`);
    assert.equal(res.code, "invalid_envelope", `unstringifiable throw (${label}) code mismatch`);
  }

  // --- 3) R4-1-F1: Hostile meta in load(), hostile input in setInput(), non-string keyDown/keyUp ---
  const hostileMetas = [
    [
      "throwing cartId getter",
      {
        get cartId() {
          throw new Error("boom cartId");
        },
      },
    ],
    [
      "throwing coreWasmBytes getter",
      {
        get coreWasmBytes() {
          throw new Error("boom coreWasmBytes");
        },
      },
    ],
    [
      "throwing unstringifiable meta error",
      {
        get cartId() {
          throw Object.create(null);
        },
      },
    ],
    [
      "throwing meta Proxy",
      new Proxy(
        {},
        {
          get() {
            throw new Error("boom meta proxy");
          },
        }
      ),
    ],
  ];
  for (const [label, meta] of hostileMetas) {
    const res = adapter.load(homebrewBytes, meta);
    assert.equal(res.ok, false, `load(${label}) must fail closed`);
    assert.equal(res.code, "invalid_input", `load(${label}) code mismatch`);
  }

  // Hostile setInput Proxies & throwing getters must never throw or mutate inputMask
  assert.doesNotThrow(() =>
    adapter.setInput(
      new Proxy(
        {},
        {
          get() {
            throw new Error("boom input proxy");
          },
        }
      )
    )
  );
  assert.doesNotThrow(() =>
    adapter.setInput({
      get buttons() {
        throw new Error("boom buttons");
      },
    })
  );
  assert.doesNotThrow(() =>
    adapter.setInput({
      get activeLow() {
        throw new Error("boom activeLow");
      },
    })
  );
  assert.equal(adapter.keyDown(Symbol("z")), false);
  assert.equal(adapter.keyUp(Symbol("z")), false);
  assert.equal(
    adapter.keyDown(
      new Proxy(
        {},
        {
          get() {
            throw new Error("boom key proxy");
          },
        }
      )
    ),
    false
  );
  assert.equal(adapter.snapshot().envelope.payload.inputMask, GBA_BUTTON.RIGHT);

  // Confirm live state/diagnostics/frame/SRAM remained 100% untouched after items 1-3
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.equal(adapter.getDiagnostics().frameCount, diagBefore.frameCount);
  assert.deepEqual(adapter.getFrame().rgba, frameBefore);
  assert.deepEqual(adapter.getSramBytes(), sramBefore);

  // --- 4) R4-1-F2: Atomic restore() finalization rollback across all 3 failure points ---
  for (const [failMode, expectedCode] of [
    ["set_input_trap", "wasm_trap"],
    ["fb_oob", "abi_bounds_error"],
    ["last_err_trap", "wasm_trap"],
  ]) {
    const hostileCore = makeStatefulRollbackCoreWasm(failMode);
    const a = createGbaAdapter({ coreWasmBytes: hostileCore });
    assert.equal(a.load(homebrewBytes, { cartId: `gba/rollback-${failMode}` }).ok, true);
    a.setInput({ buttons: GBA_BUTTON.A });
    assert.equal(a.runFrame().ok, true);

    // Preconditions: live PC=0x080000c0, SRAM=[0xaa,0xbb,0xcc,0xdd], state_buf sentinel=0xdeadbeef,
    // rgbaOut[0..4]=[0x10,0x20,0x30,0xff], paused=false, live $input=GBA_BUTTON.A.
    assert.equal(a.getDiagnostics().pc, 0x080000c0);
    assert.equal(a.getDiagnostics().cycles, 0xdeadbeef);
    assert.equal(a.getDiagnostics().fuelUsed, GBA_BUTTON.A);
    assert.deepEqual(Array.from(a.getSramBytes().subarray(0, 4)), [0xaa, 0xbb, 0xcc, 0xdd]);
    assert.deepEqual(Array.from(a.getFrame().rgba.subarray(0, 4)), [0x10, 0x20, 0x30, 0xff]);

    // Build a valid restore envelope attempting to overwrite PC -> 0x44332211, SRAM -> [0x11,0x22,0x33,0x44],
    // paused -> true, inputMask -> GBA_BUTTON.B (while gba_load_state also overwrites fb[0..4] -> 0xffbadcfe).
    const newRawState = new Uint8Array(65536);
    new DataView(newRawState.buffer).setUint32(0, 0x44332211, true);
    newRawState.set([0x11, 0x22, 0x33, 0x44], 4);
    const helperAdapter = createGbaAdapter({ coreWasmBytes: makeStatefulRollbackCoreWasm("none") });
    assert.equal(helperAdapter.load(homebrewBytes, { cartId: `gba/rollback-${failMode}` }).ok, true);
    const baseEnv = helperAdapter.snapshot().envelope;
    const stateB64 = Buffer.from(newRawState).toString("base64");
    const envToRestore = createSaveEnvelope({
      systemId: baseEnv.systemId,
      profileId: baseEnv.profileId,
      cartId: baseEnv.cartId,
      sha256: baseEnv.sha256,
      stateVersion: 1,
      payload: {
        stateBase64: stateB64,
        sramSha256: sha256Hex(newRawState),
        paused: true,
        inputMask: GBA_BUTTON.B,
      },
    });

    const rst = a.restore(envToRestore);
    assert.equal(rst.ok, false, `${failMode}: restore must fail`);
    assert.equal(rst.code, expectedCode, `${failMode}: expected ${expectedCode}, got ${rst.code}`);

    // Verify 100% atomic rollback of live WASM state, state_buf sentinel, and JS adapter fields!
    assert.equal(a.getDiagnostics().pc, 0x080000c0, `${failMode}: live PC must roll back`);
    assert.deepEqual(
      Array.from(a.getSramBytes().subarray(0, 4)),
      [0xaa, 0xbb, 0xcc, 0xdd],
      `${failMode}: live SRAM must roll back`
    );
    assert.equal(
      a.getDiagnostics().cycles,
      0xdeadbeef,
      `${failMode}: state_buf sentinel must roll back`
    );
    if (failMode !== "set_input_trap") {
      assert.equal(
        a.getDiagnostics().fuelUsed,
        GBA_BUTTON.A,
        `${failMode}: live WASM input mask must roll back`
      );
    }
    assert.deepEqual(
      Array.from(a.getFrame().rgba.subarray(0, 4)),
      [0x10, 0x20, 0x30, 0xff],
      `${failMode}: JS rgbaOut must remain untouched`
    );
    assert.equal(a.getDiagnostics().paused, false, `${failMode}: JS paused must remain untouched`);
    assert.equal(
      a.getDiagnostics().lastErrorCode,
      null,
      `${failMode}: JS lastErrorCode must remain untouched`
    );
    assert.equal(
      a.snapshot().envelope.payload.inputMask,
      GBA_BUTTON.A,
      `${failMode}: JS inputMask must remain untouched`
    );
  }

  // --- 5) R4-1-F3: Complete toBytes() subclass spoofing guard with valid payloads ---
  class ThrowingByteLengthAB extends ArrayBuffer {
    get byteLength() {
      throw new Error("boom AB.byteLength");
    }
  }
  class SpoofByteLengthAB extends ArrayBuffer {
    get byteLength() {
      return 999_999;
    }
  }
  class ThrowingTagAB extends ArrayBuffer {
    get [Symbol.toStringTag]() {
      throw new Error("boom AB.toStringTag");
    }
  }
  class ThrowingSliceAB extends ArrayBuffer {
    get slice() {
      throw new Error("boom AB.slice");
    }
  }
  class ThrowingTagU8 extends Uint8Array {
    get [Symbol.toStringTag]() {
      throw new Error("boom U8.toStringTag");
    }
  }
  class ThrowingSubarrayU8 extends Uint8Array {
    get subarray() {
      throw new Error("boom U8.subarray");
    }
  }
  class ThrowingSliceU8 extends Uint8Array {
    get slice() {
      throw new Error("boom U8.slice");
    }
  }

  function fillSubAb(SubAbCtor, srcBytes) {
    const ab = new SubAbCtor(srcBytes.length);
    new Uint8Array(ab).set(srcBytes);
    return ab;
  }
  function makeSubU8(SubU8Ctor, srcBytes) {
    const u = new SubU8Ctor(srcBytes.length);
    u.set(srcBytes);
    return u;
  }

  const makeEvilPairs = (srcBytes) => [
    ["ThrowingByteLengthAB", fillSubAb(ThrowingByteLengthAB, srcBytes)],
    ["SpoofByteLengthAB", fillSubAb(SpoofByteLengthAB, srcBytes)],
    ["ThrowingTagAB", fillSubAb(ThrowingTagAB, srcBytes)],
    ["ThrowingSliceAB", fillSubAb(ThrowingSliceAB, srcBytes)],
    ["Uint8Array(ThrowingByteLengthAB)", new Uint8Array(fillSubAb(ThrowingByteLengthAB, srcBytes))],
    ["Uint8Array(SpoofByteLengthAB)", new Uint8Array(fillSubAb(SpoofByteLengthAB, srcBytes))],
    ["Uint8Array(ThrowingTagAB)", new Uint8Array(fillSubAb(ThrowingTagAB, srcBytes))],
    ["Uint8Array(ThrowingSliceAB)", new Uint8Array(fillSubAb(ThrowingSliceAB, srcBytes))],
    ["ThrowingTagU8", makeSubU8(ThrowingTagU8, srcBytes)],
    ["ThrowingSubarrayU8", makeSubU8(ThrowingSubarrayU8, srcBytes)],
    ["ThrowingSliceU8", makeSubU8(ThrowingSliceU8, srcBytes)],
  ];

  const evilRomInputs = makeEvilPairs(homebrewBytes);
  const evilWasmInputs = makeEvilPairs(coreWasmBytes);
  for (let i = 0; i < evilRomInputs.length; i++) {
    const [label, evilRom] = evilRomInputs[i];
    const [, evilWasm] = evilWasmInputs[i];

    assert.equal(validateGbaRom(evilRom).code, "invalid_input", `validateGbaRom(${label})`);
    assert.equal(validateGbaCoreWasm(evilWasm).code, "invalid_input", `validateGbaCoreWasm(${label})`);
    assert.equal(adapter.validate(evilRom).code, "invalid_input", `adapter.validate(${label})`);
    assert.equal(adapter.load(evilRom).code, "invalid_input", `adapter.load(${label})`);
    assert.equal(
      adapter.load(homebrewBytes, { coreWasmBytes: evilWasm }).code,
      "invalid_input",
      `adapter.load(rom, { coreWasmBytes: ${label} })`
    );
    assert.throws(
      () => createGbaAdapter({ coreWasmBytes: evilWasm }),
      /invalid_input/,
      `createGbaAdapter({ coreWasmBytes: ${label} })`
    );
  }

  // Live adapter state must remain untouched after all R4-1-F3 attacks
  assert.equal(adapter.getDiagnostics().frameCount, diagBefore.frameCount);
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.deepEqual(adapter.getFrame().rgba, frameBefore);
  assert.deepEqual(adapter.getSramBytes(), sramBefore);

  // Genuine Uint8Array, sliced subarray (byteOffset > 0), ArrayBuffer, Node Buffer, and sliced Node Buffer MUST pass!
  const paddedRom = new Uint8Array(homebrewBytes.length + 32);
  paddedRom.set(homebrewBytes, 16);
  const slicedRomU8 = paddedRom.subarray(16, 16 + homebrewBytes.length);
  assert.equal(slicedRomU8.byteOffset, 16);

  const paddedCore = new Uint8Array(coreWasmBytes.length + 32);
  paddedCore.set(coreWasmBytes, 16);
  const slicedCoreU8 = paddedCore.subarray(16, 16 + coreWasmBytes.length);
  assert.equal(slicedCoreU8.byteOffset, 16);

  const slicedRomNodeBuf = Buffer.from(paddedRom).subarray(16, 16 + homebrewBytes.length);
  const slicedCoreNodeBuf = Buffer.from(paddedCore).subarray(16, 16 + coreWasmBytes.length);

  for (const [label, romIn, coreIn] of [
    ["Uint8Array", new Uint8Array(homebrewBytes), new Uint8Array(coreWasmBytes)],
    ["sliced Uint8Array (offset=16)", slicedRomU8, slicedCoreU8],
    ["ArrayBuffer", homebrewBytes.slice().buffer, coreWasmBytes.slice().buffer],
    ["Node Buffer", Buffer.from(homebrewBytes), Buffer.from(coreWasmBytes)],
    ["sliced Node Buffer (offset=16)", slicedRomNodeBuf, slicedCoreNodeBuf],
  ]) {
    assert.equal(validateGbaRom(romIn).ok, true, `legit validateGbaRom(${label})`);
    assert.equal(validateGbaCoreWasm(coreIn).ok, true, `legit validateGbaCoreWasm(${label})`);
    const legitAdapter = createGbaAdapter({ coreWasmBytes: coreIn });
    assert.equal(legitAdapter.load(romIn).ok, true, `legit load(${label})`);
    assert.equal(legitAdapter.runFrame().ok, true, `legit runFrame(${label})`);
  }

  // --- 6) R4-2-O1 & R4-2-O2: Non-index array properties & own Symbol keys rejected ---
  const arrWithProp = [1, 2];
  arrWithProp.foo = 2;
  const nonIdxRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, extra: arrWithProp },
  });
  assert.equal(nonIdxRes.ok, false);
  assert.equal(nonIdxRes.code, "invalid_envelope");

  let arrGetterFired = false;
  const arrWithGetter = [1, 2];
  Object.defineProperty(arrWithGetter, "foo", {
    get() {
      arrGetterFired = true;
      return 1;
    },
  });
  const arrGetterRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, extra: arrWithGetter },
  });
  assert.equal(arrGetterRes.ok, false);
  assert.equal(arrGetterRes.code, "invalid_envelope");
  assert.equal(arrGetterFired, false, "non-index array getter must never be invoked");

  // Forbidden key on array still prioritized as forbidden_key over non-index property
  const arrWithProtoAndProp = [1];
  arrWithProtoAndProp.foo = 2;
  Object.defineProperty(arrWithProtoAndProp, "__proto__", { value: { polluted: true } });
  const arrProtoRes = adapter.restore({
    ...snap,
    payload: { ...snap.payload, extra: arrWithProtoAndProp },
  });
  assert.equal(arrProtoRes.ok, false);
  assert.equal(arrProtoRes.code, "forbidden_key");

  let objSymGetterFired = false;
  const objWithSym = { ...snap };
  Object.defineProperty(objWithSym, Symbol("x"), {
    get() {
      objSymGetterFired = true;
      return 1;
    },
  });
  const objSymRes = adapter.restore(objWithSym);
  assert.equal(objSymRes.ok, false);
  assert.equal(objSymRes.code, "invalid_envelope");
  assert.equal(objSymGetterFired, false, "own Symbol getter on envelope must never be invoked");

  const payloadWithSym = { ...snap.payload, [Symbol("y")]: 123 };
  const payloadSymRes = adapter.restore({ ...snap, payload: payloadWithSym });
  assert.equal(payloadSymRes.ok, false);
  assert.equal(payloadSymRes.code, "invalid_envelope");

  const arrWithSym = [1, 2];
  arrWithSym[Symbol("z")] = 456;
  const arrSymRes = adapter.restore({ ...snap, payload: { ...snap.payload, extra: arrWithSym } });
  assert.equal(arrSymRes.ok, false);
  assert.equal(arrSymRes.code, "invalid_envelope");

  // Legitimate snapshot still restores cleanly after all R5 rejections!
  assert.equal(adapter.restore(snap).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
});

// ---------- 12. Round 6 Adversarial Hardening Regression Test (Test 33) ----------

function makeStatefulRollbackCoreWasmR6(caseId) {
  const wasmHdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const STATE_PTR = 0x00000;
  const SRAM_PTR = 0x10000;
  const FB_PTR = 0x20000;
  const ROM_PTR = 0x50000;
  const ROM_CAP = 0x20000;

  // Type 0: () -> i32; Type 1: (i32) -> i32; Type 2: () -> i64
  const typeSection = makeWasmSection(1, [
    3,
    0x60, 0, 1, 0x7f,
    0x60, 1, 0x7f, 1, 0x7f,
    0x60, 0, 1, 0x7e,
  ]);

  // Globals:
  // g0 = $pc (init 0x080000c0)
  // g1 = $input (init 0)
  // g2 = $fbPtrCalls (init 0)
  // g3 = $lastErrCalls (init 0)
  // g4 = $loadStateCalls (init 0)
  const globalsSection = makeWasmSection(6, [
    5,
    0x7f, 0x01, 0x41, ...encodeSlebI32(0x080000c0), 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
    0x7f, 0x01, 0x41, 0x00, 0x0b,
  ]);

  const constBody = (v) => [0, 0x41, ...encodeSlebI32(v), 0x0b];
  const clobberStateBufOps = [
    0x41, ...encodeSlebI32(STATE_PTR),
    0x41, ...encodeSlebI32(0x11223344),
    0x36, 0x02, 0x00, // state_buf[0..4] = 0x11223344
  ];

  let saveStateType = 0;
  let saveStateBody;
  if (caseId === "4F-save-trap+fb_oob" || caseId === "4F-save-trap+last_err_trap") {
    saveStateBody = [0, ...clobberStateBufOps, 0x00, 0x0b];
  } else if (caseId === "4F-save-badlen+fb_oob") {
    saveStateBody = [0, ...clobberStateBufOps, 0x41, ...encodeSlebI32(1234), 0x0b];
  } else if (caseId === "4F-save-i64+fb_oob") {
    saveStateType = 2;
    saveStateBody = [0, ...clobberStateBufOps, 0x42, ...encodeSlebI32(65536), 0x0b];
  } else {
    // Normal stateful save: $pc -> state_buf[0..4], sram[0..4] -> [4..8], fb[0..4] -> [8..12]
    saveStateBody = [
      0,
      0x41, ...encodeSlebI32(STATE_PTR),
      0x23, 0x00,
      0x36, 0x02, 0x00,
      0x41, ...encodeSlebI32(STATE_PTR + 4),
      0x41, ...encodeSlebI32(SRAM_PTR),
      0x28, 0x02, 0x00,
      0x36, 0x02, 0x00,
      0x41, ...encodeSlebI32(STATE_PTR + 8),
      0x41, ...encodeSlebI32(FB_PTR),
      0x28, 0x02, 0x00,
      0x36, 0x02, 0x00,
      0x41, ...encodeSlebI32(65536),
      0x0b,
    ];
  }

  // gba_load_state(len): increments g4 ($loadStateCalls), loads $pc, sram[0..4], fb[0..4] from state_buf.
  // In 4A-mut, call #1 also mutates $input=0x1ff then traps (call #2 succeeds to heal live state).
  // In 4A-mut-nonzero, call #1 also mutates $input=0x1ff then returns -8 (call #2 succeeds).
  const loadStateCommon = [
    0,
    0x23, 0x04, 0x41, 0x01, 0x6a, 0x24, 0x04, // g4 += 1
    0x41, ...encodeSlebI32(STATE_PTR),
    0x28, 0x02, 0x00,
    0x24, 0x00, // global.set $pc
    0x41, ...encodeSlebI32(SRAM_PTR),
    0x41, ...encodeSlebI32(STATE_PTR + 4),
    0x28, 0x02, 0x00,
    0x36, 0x02, 0x00,
    0x41, ...encodeSlebI32(FB_PTR),
    0x41, ...encodeSlebI32(STATE_PTR + 8),
    0x28, 0x02, 0x00,
    0x36, 0x02, 0x00,
  ];
  let loadStateBody;
  if (caseId === "4A-mut") {
    loadStateBody = [
      ...loadStateCommon,
      0x23, 0x04, 0x41, 0x01, 0x46, // g4 == 1
      0x04, 0x40,
      0x41, ...encodeSlebI32(0x1ff), 0x24, 0x01, // mutate $input
      0x00, // unreachable on call #1
      0x0b,
      0x41, 0x00,
      0x0b,
    ];
  } else if (caseId === "4A-mut-nonzero") {
    loadStateBody = [
      ...loadStateCommon,
      0x23, 0x04, 0x41, 0x01, 0x46, // g4 == 1
      0x04, 0x7f,
      0x41, ...encodeSlebI32(0x1ff), 0x24, 0x01, // mutate $input
      0x41, ...encodeSlebI32(-8),
      0x05,
      0x41, 0x00,
      0x0b,
      0x0b,
    ];
  } else {
    loadStateBody = [...loadStateCommon, 0x41, 0x00, 0x0b];
  }

  const setInputBody = [0, 0x20, 0x00, 0x24, 0x01, 0x41, 0x00, 0x0b];

  const hasFbOob = caseId.endsWith("+fb_oob");
  const getFbPtrBody = [
    0,
    0x23, 0x02, 0x41, 0x01, 0x6a, 0x24, 0x02, // g2 += 1
    ...(hasFbOob
      ? [
          0x23, 0x02, 0x41, 0x03, 0x46, // g2 == 3
          0x04, 0x7f,
          0x41, ...encodeSlebI32(0xfffffff0 | 0),
          0x05,
          0x41, ...encodeSlebI32(FB_PTR),
          0x0b,
        ]
      : [0x41, ...encodeSlebI32(FB_PTR)]),
    0x0b,
  ];

  const hasLastErrTrap = caseId === "4F-save-trap+last_err_trap";
  const getLastErrorBody = [
    0,
    0x23, 0x03, 0x41, 0x01, 0x6a, 0x24, 0x03, // g3 += 1
    ...(hasLastErrTrap
      ? [0x23, 0x03, 0x41, 0x02, 0x4f, 0x04, 0x40, 0x00, 0x0b] // if (g3 >= 2) unreachable
      : []),
    0x41, 0x00,
    0x0b,
  ];

  const funcs = [
    ["plaza_abi_version", 0, constBody(1)],
    ["gba_reset", 0, constBody(0)],
    ["gba_load_rom", 1, constBody(0)],
    ["gba_step_instruction", 0, constBody(1)],
    ["gba_run_frame", 1, constBody(1)],
    ["gba_set_input", 1, setInputBody],
    ["gba_get_fb_ptr", 0, getFbPtrBody],
    ["gba_get_fb_len", 0, constBody(GBA_FB_BYTES)],
    ["gba_get_sram_ptr", 0, constBody(SRAM_PTR)],
    ["gba_get_sram_len", 0, constBody(65536)],
    ["gba_get_rom_ptr", 0, constBody(ROM_PTR)],
    ["gba_get_rom_cap", 0, constBody(ROM_CAP)],
    ["gba_get_state_ptr", 0, constBody(STATE_PTR)],
    ["gba_get_state_len", 0, constBody(65536)],
    ["gba_save_state", saveStateType, saveStateBody],
    ["gba_load_state", 1, loadStateBody],
    ["gba_get_pc", 0, [0, 0x23, 0x00, 0x0b]],
    ["gba_get_cpsr", 0, constBody(0x1f)],
    // Expose state_buf[0..4] sentinel via gba_get_cycles.
    ["gba_get_cycles", 0, [0, 0x41, ...encodeSlebI32(STATE_PTR), 0x28, 0x02, 0x00, 0x0b]],
    ["gba_get_frame_count", 0, constBody(1)],
    ["gba_get_halted", 0, constBody(0)],
    ["gba_get_last_error", 0, getLastErrorBody],
    // Expose live $input via gba_get_fuel_used.
    ["gba_get_fuel_used", 0, [0, 0x23, 0x01, 0x0b]],
    // Expose live fb[0..4] via gba_get_vcount.
    ["gba_get_vcount", 0, [0, 0x41, ...encodeSlebI32(FB_PTR), 0x28, 0x02, 0x00, 0x0b]],
    // Expose $loadStateCalls via gba_get_budget_misses.
    ["gba_get_budget_misses", 0, [0, 0x23, 0x04, 0x0b]],
  ];

  const fnTypeIndices = funcs.map(([, typeIdx]) => typeIdx);
  const exportsBody = [
    ...encodeLebU32(funcs.length + 1),
    ...makeWasmString("memory"),
    0x02,
    0,
  ];
  const codeBody = [...encodeLebU32(funcs.length)];
  funcs.forEach(([name, , body], idx) => {
    exportsBody.push(...makeWasmString(name), 0x00, ...encodeLebU32(idx));
    codeBody.push(...encodeLebU32(body.length), ...body);
  });

  const dataSection = makeWasmSection(11, [
    3,
    // Segment 0: state_buf[0..4] sentinel = 0xdeadbeef LE
    0, 0x41, ...encodeSlebI32(STATE_PTR), 0x0b, 4, 0xef, 0xbe, 0xad, 0xde,
    // Segment 1: sram[0..4] = [0xaa, 0xbb, 0xcc, 0xdd]
    0, 0x41, ...encodeSlebI32(SRAM_PTR), 0x0b, 4, 0xaa, 0xbb, 0xcc, 0xdd,
    // Segment 2: fb[0..4] = [0x10, 0x20, 0x30, 0xff] (0xff302010 LE)
    0, 0x41, ...encodeSlebI32(FB_PTR), 0x0b, 4, 0x10, 0x20, 0x30, 0xff,
  ]);

  return new Uint8Array([
    ...wasmHdr,
    ...typeSection,
    ...makeWasmSection(3, [...encodeLebU32(fnTypeIndices.length), ...fnTypeIndices]),
    ...makeWasmSection(5, [1, 1, 10, 10]), // 10 pages = 640 KiB
    ...globalsSection,
    ...makeWasmSection(7, exportsBody),
    ...makeWasmSection(10, codeBody),
    ...dataSection,
  ]);
}

test("Regression R6-1 (R5-1-F1 + R5-1-O1): Pre-restore gba_save_state fail-closed guard, 4A-mut partial-mutation rollback, and non-string meta.cartId validation", () => {
  // Oracle:
  // 1. R5-1-F1 (4F cases): When gba_save_state() traps, returns a mismatched length (1234 != 65536),
  //    or returns an i64 BigInt (65536n), restore() MUST fail closed BEFORE calling gba_load_state()
  //    (loadStateCalls === 0), restore state_buf sentinel (0xdeadbeef), and leave live WASM PC, SRAM,
  //    FB (0xff302010), $input, and JS rgbaOut/paused/inputMask/lastErrorCode 100% intact.
  // 2. R5-1-F1 (4A-mut & 4A-mut-nonzero): When gba_load_state() partially mutates live PC/SRAM/FB/$input
  //    and then traps or returns non-zero on call #1, rollbackRestore(true) MUST heal live WASM PC,
  //    SRAM, FB, $input, and state_buf sentinel via call #2 + gba_set_input + prevStateBuf copy-back,
  //    leaving all JS state intact.
  // 3. R5-1-O1: Non-string non-nullish meta.cartId (Symbol, null-proto/null-toString object, number)
  //    returns { ok: false, code: "invalid_input" } with live state untouched when loaded (and sets
  //    lastErrorCode="invalid_input" when unloaded), while meta=null and cartId=null/undefined still
  //    succeed and default cartId to "gba/custom".
  const r6Cases = [
    ["4F-save-trap+fb_oob", "wasm_trap", 0],
    ["4F-save-trap+last_err_trap", "wasm_trap", 0],
    ["4F-save-badlen+fb_oob", "abi_bounds_error", 0],
    ["4F-save-i64+fb_oob", "wasm_trap", 0],
    ["4A-mut", "wasm_trap", 2],
    ["4A-mut-nonzero", "bad_state_header", 2],
  ];

  for (const [caseId, expectedCode, expectedLoadCalls] of r6Cases) {
    const hostileCore = makeStatefulRollbackCoreWasmR6(caseId);
    const a = createGbaAdapter({ coreWasmBytes: hostileCore });
    assert.equal(a.load(homebrewBytes, { cartId: `gba/r6-${caseId}` }).ok, true);
    a.setInput({ buttons: GBA_BUTTON.A });
    assert.equal(a.runFrame().ok, true);

    // Verify preconditions before restore()
    assert.equal(a.getDiagnostics().pc, 0x080000c0, `${caseId}: pre PC`);
    assert.equal(a.getDiagnostics().cycles, 0xdeadbeef, `${caseId}: pre state_buf sentinel`);
    assert.equal(a.getDiagnostics().fuelUsed, GBA_BUTTON.A, `${caseId}: pre live $input`);
    assert.equal(a.getDiagnostics().timers, 0xff302010, `${caseId}: pre live WASM FB`);
    assert.equal(a.getDiagnostics().budgetMisses, 0, `${caseId}: pre loadStateCalls`);
    assert.deepEqual(Array.from(a.getSramBytes().subarray(0, 4)), [0xaa, 0xbb, 0xcc, 0xdd]);
    assert.deepEqual(Array.from(a.getFrame().rgba.subarray(0, 4)), [0x10, 0x20, 0x30, 0xff]);

    const newRawState = new Uint8Array(65536);
    const dv = new DataView(newRawState.buffer);
    dv.setUint32(0, 0x44332211, true);
    newRawState.set([0x11, 0x22, 0x33, 0x44], 4);
    dv.setUint32(8, 0xffbadcfe, true);

    const helperAdapter = createGbaAdapter({ coreWasmBytes: makeStatefulRollbackCoreWasmR6("none") });
    assert.equal(helperAdapter.load(homebrewBytes, { cartId: `gba/r6-${caseId}` }).ok, true);
    const baseEnv = helperAdapter.snapshot().envelope;
    const envToRestore = createSaveEnvelope({
      systemId: baseEnv.systemId,
      profileId: baseEnv.profileId,
      cartId: baseEnv.cartId,
      sha256: baseEnv.sha256,
      stateVersion: 1,
      payload: {
        stateBase64: Buffer.from(newRawState).toString("base64"),
        sramSha256: sha256Hex(newRawState),
        paused: true,
        inputMask: GBA_BUTTON.B,
      },
    });

    const rst = a.restore(envToRestore);
    assert.equal(rst.ok, false, `${caseId}: restore must fail`);
    assert.equal(rst.code, expectedCode, `${caseId}: expected ${expectedCode}, got ${rst.code}`);

    const postDiag = a.getDiagnostics();
    assert.equal(postDiag.budgetMisses, expectedLoadCalls, `${caseId}: gba_load_state call count`);
    assert.equal(postDiag.pc, 0x080000c0, `${caseId}: live PC must remain 0x080000c0`);
    assert.deepEqual(
      Array.from(a.getSramBytes().subarray(0, 4)),
      [0xaa, 0xbb, 0xcc, 0xdd],
      `${caseId}: live SRAM must remain [0xaa,0xbb,0xcc,0xdd]`
    );
    assert.equal(postDiag.timers, 0xff302010, `${caseId}: live WASM FB must remain 0xff302010`);
    assert.equal(postDiag.fuelUsed, GBA_BUTTON.A, `${caseId}: live WASM $input must remain GBA_BUTTON.A`);
    assert.equal(postDiag.cycles, 0xdeadbeef, `${caseId}: state_buf sentinel must remain 0xdeadbeef`);
    assert.deepEqual(
      Array.from(a.getFrame().rgba.subarray(0, 4)),
      [0x10, 0x20, 0x30, 0xff],
      `${caseId}: JS rgbaOut must remain untouched`
    );
    assert.equal(postDiag.paused, false, `${caseId}: JS paused must remain false`);
    assert.equal(postDiag.lastErrorCode, null, `${caseId}: JS lastErrorCode must remain null`);

    if (caseId.startsWith("4A-")) {
      assert.equal(
        a.snapshot().envelope.payload.inputMask,
        GBA_BUTTON.A,
        `${caseId}: JS inputMask must remain GBA_BUTTON.A`
      );
    } else {
      // Pressing B ("x") ORs into JS inputMask: proves JS inputMask remained A (not torn to B).
      assert.equal(a.keyDown("x"), true, `${caseId}: keyDown("x") succeeds`);
      assert.equal(
        a.getDiagnostics().fuelUsed,
        GBA_BUTTON.A | GBA_BUTTON.B,
        `${caseId}: JS inputMask must have remained GBA_BUTTON.A`
      );
    }
  }

  // --- R5-1-O1: Non-string meta.cartId fails closed cleanly while null/undefined still default ---
  const unloadedAdapter = createGbaAdapter({ coreWasmBytes });
  const badUnloaded = unloadedAdapter.load(homebrewBytes, { cartId: 12345 });
  assert.equal(badUnloaded.ok, false);
  assert.equal(badUnloaded.code, "invalid_input");
  assert.equal(unloadedAdapter.getDiagnostics().loaded, false);
  assert.equal(unloadedAdapter.getDiagnostics().lastErrorCode, "invalid_input");

  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(homebrewBytes, { cartId: "gba/r6-cart-id" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.keyDown("ArrowRight"), true);

  const diagBefore = adapter.getDiagnostics();
  const frameBefore = adapter.getFrame().rgba;
  const sramBefore = adapter.getSramBytes();

  for (const [label, badCartId] of [
    ["Symbol", Symbol("x")],
    ["null-toString object", { toString: null, valueOf: null }],
    ["number", 12345],
  ]) {
    const res = adapter.load(homebrewBytes, { cartId: badCartId });
    assert.equal(res.ok, false, `load({ cartId: ${label} }) must fail`);
    assert.equal(res.code, "invalid_input", `load({ cartId: ${label} }) code mismatch`);
  }

  // Live state, diagnostics, frame, SRAM & cartId must remain 100% untouched.
  assert.equal(adapter.getDiagnostics().loaded, true);
  assert.equal(adapter.getDiagnostics().lastErrorCode, null);
  assert.equal(adapter.getDiagnostics().frameCount, diagBefore.frameCount);
  assert.deepEqual(adapter.getFrame().rgba, frameBefore);
  assert.deepEqual(adapter.getSramBytes(), sramBefore);
  assert.equal(adapter.snapshot().envelope.cartId, "gba/r6-cart-id");

  // meta=null, cartId=null, and cartId=undefined still succeed and default to "gba/custom".
  assert.equal(adapter.load(homebrewBytes, null).ok, true);
  assert.equal(adapter.snapshot().envelope.cartId, "gba/custom");
  assert.equal(adapter.load(homebrewBytes, { cartId: null }).ok, true);
  assert.equal(adapter.snapshot().envelope.cartId, "gba/custom");
  assert.equal(adapter.load(homebrewBytes, { cartId: undefined }).ok, true);
  assert.equal(adapter.snapshot().envelope.cartId, "gba/custom");
});

// ---------- 13. Round 7 Real-Core Rejected-Restore Rollback Fidelity Regression Test (Test 34) ----------

test("Regression R7-1 (R6-2-F1): real gba_core.wasm rejected restore (-8) preserves live fb_rgba & frame_dirty across step() and mid-frame runFrame()", () => {
  // Oracle:
  // 1. Reproducer 1 (post-load -8 reject across bad magic, all 5 banked SPSRs, invalid CPSR mode,
  //    unaligned ARM PC, and invalid HLE trampoline): rejecting an invalid save state on the real
  //    gba_core.wasm + homebrew.gba MUST NOT reload prevLiveState or invoke renderFrame()/frame_dirty=true;
  //    the subsequent step() MUST match an untouched control adapter bit-for-bit (frameDirty === false,
  //    all 153,600 RGBA bytes identical and [0,0,0,0] rather than forced-blank [255,255,255,255]).
  // 2. Reproducer 2 (mid-frame homebrew.gba stepped to vcount >= 150 pre-VBlank -> -8 reject -> runFrame()):
  //    rejecting bad_state_header MUST NOT prematurely overwrite WASM fb_rgba; the subsequent runFrame()
  //    MUST still report frameDirty === true (along with getFrame().dirty === true and
  //    getDiagnostics().frameDirty === true), matching the untouched control bit-for-bit in all
  //    153,600 RGBA bytes and 64 KiB SRAM.
  // 3. Static-frame check: after a steady-state frame where runFrame() reports frameDirty === false,
  //    rejecting bad_state_header MUST keep the next step().frameDirty === false matching control.
  const makeMutatedHeaderEnv = (baseEnv, mutator) => {
    const raw = new Uint8Array(Buffer.from(baseEnv.payload.stateBase64, "base64"));
    const dv = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
    mutator(raw, dv);
    const sramSha256 = sha256Hex(raw.subarray(raw.length - 65536));
    return createSaveEnvelope({
      systemId: baseEnv.systemId,
      profileId: baseEnv.profileId,
      cartId: baseEnv.cartId,
      sha256: baseEnv.sha256,
      stateVersion: 1,
      payload: {
        stateBase64: Buffer.from(raw).toString("base64"),
        sramSha256,
        paused: true,
        inputMask: GBA_BUTTON.B,
      },
    });
  };

  // --- 1) Reproducer 1: Post-load -8 reject across all 9 header invariants -> step() parity ---
  const snapHelper1 = createGbaAdapter({ coreWasmBytes });
  assert.equal(snapHelper1.load(homebrewBytes, { cartId: "gba/r7-repro1" }).ok, true);
  const baseEnv1 = snapHelper1.snapshot().envelope;

  const badHeaderCases = [
    ["bad_magic", (_b, dv) => dv.setUint32(0, 0xdeadbeef, true)],
    ["bad_spsr_irq", (_b, dv) => dv.setUint32(96, 0x00, true)],
    ["bad_spsr_svc", (_b, dv) => dv.setUint32(108, 0x00, true)],
    ["bad_spsr_fiq", (_b, dv) => dv.setUint32(216, 0x00, true)],
    ["bad_spsr_abt", (_b, dv) => dv.setUint32(228, 0x00, true)],
    ["bad_spsr_und", (_b, dv) => dv.setUint32(240, 0x00, true)],
    ["bad_cpsr_mode", (_b, dv) => dv.setUint32(12, dv.getUint32(12, true) & ~0x1f, true)],
    ["unaligned_arm_pc", (_b, dv) => dv.setUint32(76, dv.getUint32(76, true) | 1, true)],
    [
      "invalid_hle_trampoline",
      (_b, dv) => {
        dv.setUint32(76, 0x00000138, true);
        dv.setUint32(156, 0, true);
      },
    ],
  ];

  for (const [label, mutator] of badHeaderCases) {
    const a = createGbaAdapter({ coreWasmBytes });
    const b = createGbaAdapter({ coreWasmBytes });
    assert.equal(a.load(homebrewBytes, { cartId: "gba/r7-repro1" }).ok, true);
    assert.equal(b.load(homebrewBytes, { cartId: "gba/r7-repro1" }).ok, true);

    const badEnv = makeMutatedHeaderEnv(baseEnv1, mutator);
    const rst = a.restore(badEnv);
    assert.equal(rst.ok, false, `${label}: restore must fail`);
    assert.equal(rst.code, "bad_state_header", `${label}: expected bad_state_header, got ${rst.code}`);
    assert.equal(a.getDiagnostics().lastErrorCode, null, `${label}: lastErrorCode must stay null`);
    assert.equal(a.getDiagnostics().frameDirty, false, `${label}: diagnostics.frameDirty before step`);

    const stepA = a.step();
    const stepB = b.step();
    assert.equal(stepA.ok, true, `${label}: stepA ok`);
    assert.equal(stepB.ok, true, `${label}: stepB ok`);
    assert.equal(stepB.frameDirty, false, `${label}: control stepB.frameDirty must be false`);
    assert.equal(stepA.frameDirty, false, `${label}: stepA.frameDirty must remain false`);
    assert.equal(a.getFrame().dirty, false, `${label}: a.getFrame().dirty must remain false`);
    assert.equal(b.getFrame().dirty, false, `${label}: b.getFrame().dirty must remain false`);

    const fbA = a.getFrame().rgba;
    const fbB = b.getFrame().rgba;
    assert.equal(fbA.length, GBA_FB_BYTES, `${label}: framebuffer length`);
    assert.deepEqual(Array.from(fbA.subarray(0, 4)), [0, 0, 0, 0], `${label}: pixel(0,0) must remain [0,0,0,0]`);
    assert.deepEqual(fbA, fbB, `${label}: full 153,600-byte framebuffer must match control`);
  }

  // --- 2) Reproducer 2: Mid-frame homebrew.gba (vcount >= 150) -> -8 reject -> runFrame() ---
  const snapHelper2 = createGbaAdapter({ coreWasmBytes });
  assert.equal(snapHelper2.load(homebrewBytes, { cartId: "gba/r7-repro2" }).ok, true);
  const badEnv2 = makeMutatedHeaderEnv(snapHelper2.snapshot().envelope, (_b, dv) => {
    dv.setUint32(96, 0x00, true); // invalid spsr_irq mode -> -8
  });

  const midA = createGbaAdapter({ coreWasmBytes });
  const midB = createGbaAdapter({ coreWasmBytes });
  assert.equal(midA.load(homebrewBytes, { cartId: "gba/r7-repro2" }).ok, true);
  assert.equal(midB.load(homebrewBytes, { cartId: "gba/r7-repro2" }).ok, true);

  let steps = 0;
  while (midA.getDiagnostics().timers < 150 && steps < 50_000) {
    assert.equal(midA.step().ok, true);
    assert.equal(midB.step().ok, true);
    steps += 1;
  }
  assert.ok(midA.getDiagnostics().timers >= 150 && midA.getDiagnostics().timers < 160, "reached mid-frame vcount");
  assert.equal(midA.getDiagnostics().frameCount, 0, "still pre-VBlank before Frame 1 completes");
  assert.deepEqual(Array.from(midA.getFrame().rgba.subarray(0, 4)), [0, 0, 0, 0]);

  const rstMid = midA.restore(badEnv2);
  assert.equal(rstMid.ok, false);
  assert.equal(rstMid.code, "bad_state_header");
  assert.equal(midA.getDiagnostics().lastErrorCode, null);

  const f1a = midA.runFrame();
  const f1b = midB.runFrame();
  assert.equal(f1a.ok, true);
  assert.equal(f1b.ok, true);
  assert.equal(f1b.frameDirty, true, "control mid-frame runFrame() must report frameDirty: true");
  assert.equal(f1a.frameDirty, true, "rejected restore mid-frame must NOT drop runFrame().frameDirty to false");
  assert.equal(midA.getFrame().dirty, true, "midA.getFrame().dirty must match control (true)");
  assert.equal(midB.getFrame().dirty, true, "midB.getFrame().dirty must be true");
  assert.equal(midA.getDiagnostics().frameDirty, true, "midA.getDiagnostics().frameDirty must be true");
  assert.equal(midB.getDiagnostics().frameDirty, true, "midB.getDiagnostics().frameDirty must be true");
  assert.deepEqual(midA.getFrame().rgba, midB.getFrame().rgba, "153,600-byte RGBA framebuffer must match control");
  assert.equal(midA.getFrame().rgba[3], 255, "rendered Mode 3 frame has opaque alpha");
  assert.deepEqual(midA.getSramBytes(), midB.getSramBytes(), "64 KiB SRAM must match control");

  // --- 3) Bonus check: Static steady-state frame -> -8 reject -> step() keeps frameDirty === false ---
  const snapHelper3 = createGbaAdapter({ coreWasmBytes });
  assert.equal(snapHelper3.load(homebrewBytes, { cartId: "gba/r7-repro3" }).ok, true);
  const badEnv3 = makeMutatedHeaderEnv(snapHelper3.snapshot().envelope, (_b, dv) => {
    dv.setUint32(0, 0xbad00bad, true); // bad magic -> -8
  });

  const stA = createGbaAdapter({ coreWasmBytes });
  const stB = createGbaAdapter({ coreWasmBytes });
  assert.equal(stA.load(homebrewBytes, { cartId: "gba/r7-repro3" }).ok, true);
  assert.equal(stB.load(homebrewBytes, { cartId: "gba/r7-repro3" }).ok, true);

  // Frame 1 renders initial screen (dirty=true); Frame 2 with no input is steady-state (dirty=false).
  assert.equal(stA.runFrame().frameDirty, true);
  assert.equal(stB.runFrame().frameDirty, true);
  assert.equal(stA.runFrame().frameDirty, false);
  assert.equal(stB.runFrame().frameDirty, false);

  const rstStatic = stA.restore(badEnv3);
  assert.equal(rstStatic.ok, false);
  assert.equal(rstStatic.code, "bad_state_header");

  const stepStA = stA.step();
  const stepStB = stB.step();
  assert.equal(stepStA.ok, true);
  assert.equal(stepStB.ok, true);
  assert.equal(stepStB.frameDirty, false, "control static step must report frameDirty: false");
  assert.equal(stepStA.frameDirty, false, "rejected restore after static frame must preserve step().frameDirty: false");
  assert.equal(stA.getFrame().dirty, false);
  assert.equal(stA.getDiagnostics().frameDirty, false);
  assert.deepEqual(stA.getFrame().rgba, stB.getFrame().rgba);
  assert.deepEqual(stA.getSramBytes(), stB.getSramBytes());
});

// ---------- 7. Round 8 PPU Modes 1/2/5, Affine BG2/BG3 & Affine OBJ Oracles ----------

function emitLoadImm32(words, rd, val) {
  const u = val >>> 0;
  words.push(enc.movImm(rd, u & 0xff));
  if (u & 0xff00) words.push(enc.orrImm(rd, rd, u & 0xff00));
  if (u & 0xff0000) words.push(enc.orrImm(rd, rd, u & 0xff0000));
  if (u & 0xff000000) words.push(enc.orrImm(rd, rd, u & 0xff000000));
}

test("GBA PPU Mode 1: regular BG0 + scaled/rotated affine BG2 with priority & save/load roundtrip", () => {
  // Oracle: Mode 1 composites regular BG0 (prio 0) over affine BG2 (prio 1, 2x zoom PA=0x0080, PD=0x0080,
  //         latched BG2X/BG2Y = (4.0, 0.0)), and save/load preserves latched affine reference points.
  const backdrop = rgb555(1, 1, 2);
  const bg0Col = rgb555(31, 0, 0);  // red (pal index 1)
  const bg2Col = rgb555(0, 31, 0);  // green (pal index 2)
  const bg2Col2 = rgb555(0, 0, 31); // blue (pal index 3)

  const w = [];
  emitLoadImm32(w, 0, 0x04000000); // IO base
  emitLoadImm32(w, 1, 0x0501);     // DISPCNT: Mode 1 + BG0 (0x100) + BG2 (0x400)
  w.push(enc.strhImm(1, 0, 0x00));

  // BG0CNT (regular 4bpp): prio 0, char base 0 (0x06000000), screen base 16 (0x06008000)
  emitLoadImm32(w, 1, 16 << 8);
  w.push(enc.strhImm(1, 0, 0x08));

  // BG2CNT (affine 8bpp): prio 1, char base 1 (0x06004000), screen base 18 (0x06009000), size 0 (128x128), no wrap
  emitLoadImm32(w, 1, 1 | (1 << 2) | (18 << 8));
  w.push(enc.strhImm(1, 0, 0x0c));

  // BG2 affine matrix: 2x zoom -> PA = 0x0080 (0.5), PB = 0, PC = 0, PD = 0x0080 (0.5)
  emitLoadImm32(w, 1, 0x0080);
  w.push(enc.strhImm(1, 0, 0x20)); // BG2PA
  emitLoadImm32(w, 1, 0x0000);
  w.push(enc.strhImm(1, 0, 0x22)); // BG2PB
  w.push(enc.strhImm(1, 0, 0x24)); // BG2PC
  emitLoadImm32(w, 1, 0x0080);
  w.push(enc.strhImm(1, 0, 0x26)); // BG2PD

  // BG2X = 4.0 (0x00000400), BG2Y = 0.0
  emitLoadImm32(w, 1, 0x00000400);
  w.push(enc.strImm(1, 0, 0x28));
  emitLoadImm32(w, 1, 0x00000000);
  w.push(enc.strImm(1, 0, 0x2c));

  // Palette entries 0..3
  emitLoadImm32(w, 2, 0x05000000);
  emitLoadImm32(w, 3, backdrop); w.push(enc.strhImm(3, 2, 0));
  emitLoadImm32(w, 3, bg0Col);   w.push(enc.strhImm(3, 2, 2));
  emitLoadImm32(w, 3, bg2Col);   w.push(enc.strhImm(3, 2, 4));
  emitLoadImm32(w, 3, bg2Col2);  w.push(enc.strhImm(3, 2, 6));

  // BG0 tile 1 (4bpp at 0x06000020): row 0 pixels 0..1 = color 1 (byte 0x11)
  emitLoadImm32(w, 4, 0x06000000);
  emitLoadImm32(w, 5, 0x0011);
  w.push(enc.strhImm(5, 4, 32));
  // BG0 screen base 16 (0x06008000): tile (0,0) = 1
  emitLoadImm32(w, 4, 0x06008000);
  emitLoadImm32(w, 5, 1);
  w.push(enc.strhImm(5, 4, 0));

  // BG2 affine tile 1 (8bpp at char base 1 + 64 = 0x06004040):
  // pixels (4,0)=color 2 (green), (5,0)=color 3 (blue), (4,1)=color 2
  emitLoadImm32(w, 4, 0x06004040);
  emitLoadImm32(w, 5, 0x0302); // bytes 4=2, 5=3
  w.push(enc.strhImm(5, 4, 4));
  emitLoadImm32(w, 5, 0x0002); // row 1 col 4 = 2 (offset 8+4=12)
  w.push(enc.strhImm(5, 4, 12));

  // BG2 affine tilemap at screen base 18 (0x06009000): byte 0 = tile 1
  emitLoadImm32(w, 4, 0x06009000);
  emitLoadImm32(w, 5, 0x0001);
  w.push(enc.strhImm(5, 4, 0));

  const loopOff = 0xc0 + w.length * 4;
  w.push(enc.b(loopOff, loopOff));

  const rom = buildTestRom(w);
  const adapter = createGbaAdapter({ coreWasmBytes });
  assert.equal(adapter.load(rom, { cartId: "gba/mode1-affine" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const fb = adapter.getFrame().rgba;

  // At (0,0): BG0 (prio 0, red) wins over affine BG2 (prio 1, green)
  assert.deepEqual(readPixel(fb, 0, 0), bgr555ToRgbaExpected(bg0Col), "Mode 1 regular BG0 prio 0 occludes affine BG2");
  // At (1,0): BG0 still red
  assert.deepEqual(readPixel(fb, 1, 0), bgr555ToRgbaExpected(bg0Col));
  // At (2,0): BG0 is transparent; affine BG2 samples tex_x = (4.0 + 2*0.5) = 5, tex_y = 0 -> bg2Col2 (blue)!
  assert.deepEqual(readPixel(fb, 2, 0), bgr555ToRgbaExpected(bg2Col2), "Mode 1 affine BG2 2x zoom + ref X=4 -> blue at x=2");
  // At (3,0): affine BG2 samples tex_x = floor(4.0 + 3*0.5) = 5 -> still blue (2x zoom)!
  assert.deepEqual(readPixel(fb, 3, 0), bgr555ToRgbaExpected(bg2Col2), "Mode 1 affine BG2 2x zoom holds pixel across x=3");
  // At (0,2): BG0 is transparent; affine BG2 samples tex_x = 4, tex_y = floor(2*0.5) = 1 -> bg2Col (green)!
  assert.deepEqual(readPixel(fb, 0, 2), bgr555ToRgbaExpected(bg2Col), "Mode 1 affine BG2 2x vertical zoom -> green at (0,2)");
  // Outside 128x128 with wrap=0: (250? wait x=239 -> tex_x = 4 + 119 = 123 inside; y=159, x=239 -> tile 0 = transparent -> backdrop)
  assert.deepEqual(readPixel(fb, 200, 150), bgr555ToRgbaExpected(backdrop), "Mode 1 transparent region shows backdrop");

  // Save/load roundtrip preserves Mode 1 affine output identically
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  const fb2 = adapter.getFrame().rgba;
  assert.equal(sha256Hex(fb2), sha256Hex(fb), "Mode 1 save/load roundtrip matches exact RGBA hash");
});

test("GBA PPU Mode 2: dual affine BG2 + affine BG3 with 90-degree rotation & wraparound", () => {
  // Oracle: Mode 2 renders affine BG2 (prio 0, rotated 90 deg: PA=0, PB=-256, PC=256, PD=0)
  //         over affine BG3 (prio 1, wraparound enabled with negative ref point BG3X = -8.0).
  const backdrop = rgb555(0, 0, 0);
  const colBg2 = rgb555(31, 31, 0); // yellow (pal 1)
  const colBg3 = rgb555(0, 24, 31); // cyan (pal 2)

  const w = [];
  emitLoadImm32(w, 0, 0x04000000);
  emitLoadImm32(w, 1, 0x0c02); // Mode 2 + BG2 (0x400) + BG3 (0x800)
  w.push(enc.strhImm(1, 0, 0x00));

  // BG2CNT: prio 0, char base 0 (0x06000000), screen base 16 (0x06008000), size 0 (128x128), no wrap
  emitLoadImm32(w, 1, (16 << 8) | 0);
  w.push(enc.strhImm(1, 0, 0x0c));
  // BG3CNT: prio 1, char base 0 (0x06000000), screen base 17 (0x06008800), size 0 (128x128), wrap=1 (0x2000)
  emitLoadImm32(w, 1, 0x2000 | (17 << 8) | 1);
  w.push(enc.strhImm(1, 0, 0x0e));

  // BG2 matrix: 90-deg rotation: PA=0, PB=-1.0 (0xFF00), PC=1.0 (0x0100), PD=0; ref BG2X=3.0, BG2Y=0.0
  // -> tex_x = 3 - y, tex_y = x! So pixel (x=2, y=1) samples tex=(2, 2)!
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 0, 0x20)); // PA=0
  emitLoadImm32(w, 1, 0xff00); w.push(enc.strhImm(1, 0, 0x22)); // PB=-1.0
  emitLoadImm32(w, 1, 0x0100); w.push(enc.strhImm(1, 0, 0x24)); // PC=+1.0
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 0, 0x26)); // PD=0
  emitLoadImm32(w, 1, 0x00000300); w.push(enc.strImm(1, 0, 0x28)); // BG2X = 3.0
  emitLoadImm32(w, 1, 0x00000000); w.push(enc.strImm(1, 0, 0x2c)); // BG2Y = 0.0

  // BG3 matrix: identity PA=0x0100, PD=0x0100; negative 28-bit ref BG3X = -8.0 (0x0FFFF800 -> wraps to 120!)
  emitLoadImm32(w, 1, 0x0100); w.push(enc.strhImm(1, 0, 0x30)); // PA=1.0
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 0, 0x32)); // PB=0
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 0, 0x34)); // PC=0
  emitLoadImm32(w, 1, 0x0100); w.push(enc.strhImm(1, 0, 0x36)); // PD=1.0
  emitLoadImm32(w, 1, 0x0ffff800); w.push(enc.strImm(1, 0, 0x38)); // BG3X = -8.0 (28-bit signed)
  emitLoadImm32(w, 1, 0x00000000); w.push(enc.strImm(1, 0, 0x3c)); // BG3Y = 0.0

  // Palette
  emitLoadImm32(w, 2, 0x05000000);
  emitLoadImm32(w, 3, backdrop); w.push(enc.strhImm(3, 2, 0));
  emitLoadImm32(w, 3, colBg2);   w.push(enc.strhImm(3, 2, 2));
  emitLoadImm32(w, 3, colBg3);   w.push(enc.strhImm(3, 2, 4));

  // Tile 1 (BG2, at 0x06000040): pixel (2,2) -> offset 2*8+2=18 = color 1
  emitLoadImm32(w, 4, 0x06000040);
  emitLoadImm32(w, 5, 0x0001);
  w.push(enc.strhImm(5, 4, 18));
  // Tile 2 (BG3, at 0x06000080): pixel (0,0) = color 2
  emitLoadImm32(w, 4, 0x06000080);
  emitLoadImm32(w, 5, 0x0002);
  w.push(enc.strhImm(5, 4, 0));

  // BG2 map (0x06008000): tile (0,0) = 1
  emitLoadImm32(w, 4, 0x06008000);
  emitLoadImm32(w, 5, 0x0001);
  w.push(enc.strhImm(5, 4, 0));
  // BG3 map (0x06008800): tile (15,0) (px 120..127 -> wrapped from -8!) -> byte 15 = tile 2
  emitLoadImm32(w, 4, 0x06008800);
  emitLoadImm32(w, 5, 0x0200); // byte 14=0, byte 15=2
  w.push(enc.strhImm(5, 4, 14));

  const loopOff = 0xc0 + w.length * 4;
  w.push(enc.b(loopOff, loopOff));

  const m2 = loadRawCoreForOracle(buildTestRom(w));
  m2.ex.gba_run_frame(400_000);
  const fb = new Uint8Array(m2.ex.memory.buffer, m2.ex.gba_get_fb_ptr(), GBA_FB_BYTES);

  // BG2 rotated: (x=2, y=1) -> tex_x = 3-1 = 2, tex_y = 2 -> colBg2 (yellow)
  assert.deepEqual(readPixel(fb, 2, 1), bgr555ToRgbaExpected(colBg2), "Mode 2 rotated affine BG2 hits (2,1)");
  // BG2 non-wrapped negative tex_x at y=5 -> transparent
  assert.deepEqual(readPixel(fb, 2, 5), bgr555ToRgbaExpected(backdrop), "Mode 2 BG2 without wrap clips negative tex_x");
  // BG3 wrapped negative BG3X=-8.0: at (0,0), tex_x = (-8) & 127 = 120 (tile 15, px 0) -> colBg3 (cyan)!
  assert.deepEqual(readPixel(fb, 0, 0), bgr555ToRgbaExpected(colBg3), "Mode 2 affine BG3 negative 28-bit ref wraps to tile 15");
});

test("GBA PPU Mode 5: 160x128 BGR555 double-buffered page 0 & page 1 flip + backdrop outside", () => {
  // Oracle: Mode 5 draws 160x128 direct BGR555 from 0x06000000 (page 0) or 0x0600A000 (page 1),
  //         rendering palette[0] backdrop outside (x >= 160 || y >= 128).
  const backdrop = rgb555(3, 6, 9);
  const p0Color = rgb555(31, 10, 0);
  const p1Color = rgb555(0, 15, 31);

  const makeMode5Rom = (pageBit) => {
    const w = [];
    emitLoadImm32(w, 0, 0x04000000);
    emitLoadImm32(w, 1, 0x0405 | (pageBit ? 0x0010 : 0)); // Mode 5 + BG2 + optional page 1
    w.push(enc.strhImm(1, 0, 0x00));
    emitLoadImm32(w, 2, 0x05000000);
    emitLoadImm32(w, 3, backdrop);
    w.push(enc.strhImm(3, 2, 0));
    // Write p0Color at (10, 5) on page 0: (5*160+10)*2 = 1620 = 0x654
    emitLoadImm32(w, 4, 0x06000654);
    emitLoadImm32(w, 5, p0Color);
    w.push(enc.strhImm(5, 4, 0));
    // Write p1Color at (10, 5) on page 1: 0x0600A000 + 0x654 = 0x0600A654
    emitLoadImm32(w, 4, 0x0600a654);
    emitLoadImm32(w, 5, p1Color);
    w.push(enc.strhImm(5, 4, 0));
    const loopOff = 0xc0 + w.length * 4;
    w.push(enc.b(loopOff, loopOff));
    return buildTestRom(w);
  };

  const m5p0 = loadRawCoreForOracle(makeMode5Rom(0));
  m5p0.ex.gba_run_frame(400_000);
  const fb0 = new Uint8Array(m5p0.ex.memory.buffer, m5p0.ex.gba_get_fb_ptr(), GBA_FB_BYTES);
  assert.deepEqual(readPixel(fb0, 10, 5), bgr555ToRgbaExpected(p0Color), "Mode 5 page 0 pixel at (10,5)");
  assert.deepEqual(readPixel(fb0, 160, 5), bgr555ToRgbaExpected(backdrop), "Mode 5 x=160 outside 160x128 uses backdrop");
  assert.deepEqual(readPixel(fb0, 10, 128), bgr555ToRgbaExpected(backdrop), "Mode 5 y=128 outside 160x128 uses backdrop");

  const m5p1 = loadRawCoreForOracle(makeMode5Rom(1));
  m5p1.ex.gba_run_frame(400_000);
  const fb1 = new Uint8Array(m5p1.ex.memory.buffer, m5p1.ex.gba_get_fb_ptr(), GBA_FB_BYTES);
  assert.deepEqual(readPixel(fb1, 10, 5), bgr555ToRgbaExpected(p1Color), "Mode 5 page 1 pixel at (10,5)");
  assert.deepEqual(readPixel(fb1, 200, 140), bgr555ToRgbaExpected(backdrop), "Mode 5 page 1 outside uses backdrop");
});

test("GBA Affine OBJ: normal rotated sprite & double-size (0x0200) 2x scaled sprite", () => {
  // Oracle: Affine OBJ reads PA/PB/PC/PD from OAM group (attr1 bits 9..13), transforms around
  //         center, and with double-size flag (attr0 |= 0x0200) renders into 2*w x 2*h bounding box.
  const bg = rgb555(0, 0, 0);
  const spr1Col = rgb555(31, 0, 31); // magenta (OBJ pal 1)
  const spr2Col = rgb555(31, 20, 0); // orange  (OBJ pal 2)

  const w = [];
  emitLoadImm32(w, 0, 0x04000000);
  emitLoadImm32(w, 1, 0x1040); // Mode 0 + OBJ enable (0x1000) + 1D OBJ mapping (0x0040)
  w.push(enc.strhImm(1, 0, 0x00));

  // Palette: BG[0]=bg, OBJ[1]=spr1Col (0x05000202), OBJ[2]=spr2Col (0x05000204)
  emitLoadImm32(w, 2, 0x05000000);
  emitLoadImm32(w, 3, bg); w.push(enc.strhImm(3, 2, 0));
  emitLoadImm32(w, 2, 0x05000200);
  emitLoadImm32(w, 3, spr1Col); w.push(enc.strhImm(3, 2, 2));
  emitLoadImm32(w, 3, spr2Col); w.push(enc.strhImm(3, 2, 4));

  // OBJ tile 0 (4bpp at 0x060010000): pixel (6, 4) = color 1 (row 4 -> offset 16, col 6 -> byte 19 low nibble = 0x01)
  emitLoadImm32(w, 4, 0x06010000);
  emitLoadImm32(w, 5, 0x0100); // byte 18=0, byte 19=0x01
  w.push(enc.strhImm(5, 4, 18));

  // OBJ tile 1 (4bpp at 0x06010020): solid 8x8 color 2 (0x22222222 for all 8 rows)
  emitLoadImm32(w, 4, 0x06010020);
  emitLoadImm32(w, 5, 0x22222222);
  for (let row = 0; row < 8; row++) {
    w.push(enc.strImm(5, 4, row * 4));
  }

  // OAM base = 0x07000000
  emitLoadImm32(w, 6, 0x07000000);

  // Sprite 0 (normal affine 8x8 at (20, 20), group 0, tile 0):
  // Matrix group 0: 90-deg rotation PA=0, PB=0x0100, PC=0xFF00 (-1.0), PD=0
  // -> tex_x = dy + 4, tex_y = -dx + 4. For pixel (dx=0, dy=2) => screen (20+4+0=24, 20+4+2=26), tex=(6, 4) -> spr1Col!
  emitLoadImm32(w, 1, 0x0100 | 20); w.push(enc.strhImm(1, 6, 0));  // attr0: Y=20, affine (0x0100), 4bpp, square
  emitLoadImm32(w, 1, 20);          w.push(enc.strhImm(1, 6, 2));  // attr1: X=20, group 0, size 0 (8x8)
  emitLoadImm32(w, 1, 0);           w.push(enc.strhImm(1, 6, 4));  // attr2: tile 0, prio 0
  // Group 0 params at OAM offsets 6, 14, 22, 30
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 6, 6));  // PA=0
  emitLoadImm32(w, 1, 0x0100); w.push(enc.strhImm(1, 6, 14)); // PB=+1.0
  emitLoadImm32(w, 1, 0xff00); w.push(enc.strhImm(1, 6, 22)); // PC=-1.0
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 6, 30)); // PD=0

  // Sprite 1 (double-size affine 8x8 -> 16x16 bbox at (60, 40), group 1, tile 1):
  // Matrix group 1: 2x scale -> PA=0x0080 (0.5), PB=0, PC=0, PD=0x0080 (0.5)
  // -> fills entire 16x16 bbox (60..75, 40..55), proving pixels beyond 8x8 (e.g. (74, 54)) render!
  emitLoadImm32(w, 1, 0x0300 | 40);          w.push(enc.strhImm(1, 6, 8));  // attr0: Y=40, affine+double (0x0300)
  emitLoadImm32(w, 1, (1 << 9) | 60);        w.push(enc.strhImm(1, 6, 10)); // attr1: X=60, group 1, size 0 (8x8)
  emitLoadImm32(w, 1, 1);                    w.push(enc.strhImm(1, 6, 12)); // attr2: tile 1, prio 0
  // Group 1 params at OAM offsets 32+6=38, 32+14=46, 32+22=54, 32+30=62
  emitLoadImm32(w, 1, 0x0080); w.push(enc.strhImm(1, 6, 38)); // PA=0.5
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 6, 46)); // PB=0
  emitLoadImm32(w, 1, 0x0000); w.push(enc.strhImm(1, 6, 54)); // PC=0
  emitLoadImm32(w, 1, 0x0080); w.push(enc.strhImm(1, 6, 62)); // PD=0.5

  // Disable remaining sprites 2..127 (attr0 = 0x0200) - wait: default OAM is 0 (which is regular tile 0 at (0,0)!)
  // So disable sprites 2..7 just in case, or note tile 0 is at (0,0) away from (20,20) and (60,40).
  const loopOff = 0xc0 + w.length * 4;
  w.push(enc.b(loopOff, loopOff));

  const objTest = loadRawCoreForOracle(buildTestRom(w));
  objTest.ex.gba_run_frame(400_000);
  const fb = new Uint8Array(objTest.ex.memory.buffer, objTest.ex.gba_get_fb_ptr(), GBA_FB_BYTES);

  // Sprite 0 rotated 90 deg: (24, 26) must be spr1Col (magenta), original unrotated (26, 24) must be bg!
  assert.deepEqual(readPixel(fb, 24, 26), bgr555ToRgbaExpected(spr1Col), "Affine OBJ rotated 90 deg renders at (24,26)");
  assert.deepEqual(readPixel(fb, 26, 24), bgr555ToRgbaExpected(bg), "Unrotated pixel position (26,24) is transparent");

  // Sprite 1 double-size 2x scaled 8x8 -> 16x16 bbox at (60..75, 40..55):
  assert.deepEqual(readPixel(fb, 60, 40), bgr555ToRgbaExpected(spr2Col), "Double-size affine OBJ top-left (60,40)");
  assert.deepEqual(readPixel(fb, 74, 54), bgr555ToRgbaExpected(spr2Col), "Double-size affine OBJ extends beyond 8x8 to (74,54)");
  assert.deepEqual(readPixel(fb, 76, 54), bgr555ToRgbaExpected(bg), "Double-size affine OBJ clips cleanly at x=76");
});

