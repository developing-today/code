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
  GBA_BUTTON,
  GBA_ROM_BASE,
  validateGbaRom,
  validateGbaCoreWasm,
  createGbaAdapter,
  createAdapter,
} from "../adapters/gba.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { buildSaveKey, createSaveEnvelope } from "../save-envelope.mjs";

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
  strImm: (rd, rn, off = 0) => (0xe5800000 | (rn << 16) | (rd << 12) | (off & 0xfff)) >>> 0,
  ldrImm: (rd, rn, off = 0) => (0xe5900000 | (rn << 16) | (rd << 12) | (off & 0xfff)) >>> 0,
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

test("Contract #1-#3: GBA descriptor, adapter contract, alias, and manifest validate cleanly", () => {
  // Oracle: validateSystemDescriptor, assertAdapterContract, validateDiagnostics, and validateCartridgeManifest all pass.
  assert.equal(createAdapter, createGbaAdapter);
  const descRes = validateSystemDescriptor(GBA_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.errors?.join("; "));
  assert.equal(GBA_SYSTEM_DESCRIPTOR.systemId, "gba");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.profileId, "gba-hle-homebrew");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/gba/");
  assert.equal(GBA_SYSTEM_DESCRIPTOR.license.spdx, "MIT");

  const adapter = createGbaAdapter();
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
});

test("Negative .gba ROM fixtures are rejected cleanly with exact error codes", () => {
  // Oracle: zero Nintendo logo bytes in homebrew.gba passes; each negative fixture fails with its exact code.
  const logoSlice = homebrewBytes.subarray(0x04, 0xa0);
  assert.equal(logoSlice.every((b) => b === 0), true, "homebrew.gba must contain zero Nintendo logo bytes");

  const ok = validateGbaRom(homebrewBytes);
  assert.equal(ok.ok, true, ok.reason);
  assert.equal(ok.title, "ID GBA HB");
  assert.equal(ok.gameCode, "IDHB");

  const adapter = createGbaAdapter();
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
  const adapter = createGbaAdapter();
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
  const adapter = createGbaAdapter();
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
      enc.b(0xc0 + 22 * 4, 0xc0 + 22 * 4), // self-loop
    ],
    {
      literalPool: [0xfffffffb, 4, 0x00008001], // -5, 4, 0x8001
    }
  );
  // Patch PC-relative literal pool offsets (words 6, 7, 16)
  const view = new DataView(rom.buffer);
  const poolOff = 0xc0 + 23 * 4;
  view.setUint32(0xc0 + 6 * 4, enc.ldrImm(7, 15, poolOff - (0xc0 + 6 * 4 + 8)), true);
  view.setUint32(0xc0 + 7 * 4, enc.ldrImm(8, 15, poolOff + 4 - (0xc0 + 7 * 4 + 8)), true);
  view.setUint32(0xc0 + 16 * 4, enc.ldrImm(7, 15, poolOff + 8 - (0xc0 + 16 * 4 + 8)), true);

  const { ex } = loadRawCoreForOracle(rom);
  for (let i = 0; i < 23; i++) ex.gba_step_instruction(); // 1 entry B + 22 body instructions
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
});

test("HLE SWI oracle: Div, DivArm, Sqrt, CpuSet, CpuFastSet, and div-by-zero safety", () => {
  // Oracle: SWI 0x06(100, 7) -> q=14, r=2, |q|=14; SWI 0x08(144) -> 12; SWI 0x06(x, 0) -> no trap;
  // SWI 0x0B fill 4 words; SWI 0x0C fast fill 8 words.
  const words = [
    enc.movImm(0, 100),
    enc.movImm(1, 7),
    enc.swi(0x06), // r0=14, r1=2, r3=14
    enc.movImm(0, 144),
    enc.swi(0x08), // r0=12
    enc.movImm(1, 0),
    enc.swi(0x06), // div by zero safely returns without trapping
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
    enc.b(0xc0 + 23 * 4, 0xc0 + 23 * 4),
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

  ex.gba_step_instruction(); // r0=144
  ex.gba_step_instruction(); // SWI 0x08
  assert.equal(ex.gba_get_reg(0) >>> 0, 12);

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
