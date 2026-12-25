// Comprehensive contract, SM83 oracle, DMG/CGB rendering, isolation & negative tests
// for Game Boy & Game Boy Color Homebrew Profiles (Epic #31813, issue #31717).
// Every test names its oracle.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  GB_SYSTEM_DESCRIPTOR,
  GBC_SYSTEM_DESCRIPTOR,
  validateGbRom,
  validateGbCoreWasm,
  decodeStrictBase64,
  createGbAdapter,
  createGbcAdapter,
  createAdapter,
} from "../adapters/gb.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixtureDir = path.resolve(here, "../fixtures/gb");
const readFixture = (rel) => new Uint8Array(fs.readFileSync(path.join(fixtureDir, rel)));

const coreWasmBytes = readFixture("core/gb_core.wasm");
const homebrewGb = readFixture("homebrew.gb");
const homebrewGbc = readFixture("homebrew.gbc");
const manifest = JSON.parse(fs.readFileSync(path.join(fixtureDir, "manifest.json"), "utf8"));

// Helper to build a minimal valid 32 KiB DMG/CGB ROM running custom SM83 code at 0x0100.
function makeTestRom(code, { cgbFlag = 0x00, cartType = 0x00, romSizeCode = 0x00, ramSizeCode = 0x00, totalBytes = 32768 } = {}) {
  const rom = new Uint8Array(totalBytes);
  rom.set(code, 0x0100);
  rom[0x0143] = cgbFlag;
  rom[0x0147] = cartType;
  rom[0x0148] = romSizeCode;
  rom[0x0149] = ramSizeCode;
  let x = 0;
  for (let i = 0x0134; i <= 0x014c; i++) x = (x - rom[i] - 1) & 0xff;
  rom[0x014d] = x;
  return rom;
}

function instantiateRawCore(rom, mode = 0) {
  const mod = new WebAssembly.Module(coreWasmBytes);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  new Uint8Array(ex.memory.buffer).set(rom, ex.gb_get_rom_ptr());
  const rc = ex.gb_load_rom(rom.length, mode);
  assert.equal(rc, 0, `gb_load_rom failed with code ${rc}`);
  return ex;
}

// =========================================================================
// 1. Contract #1-#3, Manifest & WASM Pre-Compile Security Validation
// =========================================================================

test("oracle: Contract #1/#3 — descriptors, adapters, and diagnostics conform", () => {
  assert.equal(validateSystemDescriptor(GB_SYSTEM_DESCRIPTOR).ok, true);
  assert.equal(validateSystemDescriptor(GBC_SYSTEM_DESCRIPTOR).ok, true);

  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  const gbc = createGbcAdapter({ coreWasm: coreWasmBytes });
  assertAdapterContract(gb);
  assertAdapterContract(gbc);
  assertAdapterContract(createAdapter({ systemId: "gb", coreWasm: coreWasmBytes }));
  assertAdapterContract(createAdapter({ systemId: "gbc", coreWasm: coreWasmBytes }));

  const gbDiag = gb.getDiagnostics();
  assert.equal(validateDiagnostics(gbDiag).ok, true);
  assert.equal(gbDiag.stepMode, "instruction");
  assert.equal(gbDiag.instructionStep, true);
  assert.equal(gbDiag.systemId, "gb");
  assert.equal(gbDiag.profileId, "dmg-homebrew");

  const gbcDiag = gbc.getDiagnostics();
  assert.equal(validateDiagnostics(gbcDiag).ok, true);
  assert.equal(gbcDiag.systemId, "gbc");
  assert.equal(gbcDiag.profileId, "cgb-homebrew");

  assert.throws(() => createAdapter({ systemId: "unknown" }));
});

test("oracle: Contract #2 — manifest.json matches actual ROM files and schemas", () => {
  assert.equal(manifest.length, 2);
  const gbEntry = manifest.find((e) => e.systemId === "gb");
  const gbcEntry = manifest.find((e) => e.systemId === "gbc");
  assert.ok(gbEntry);
  assert.ok(gbcEntry);

  const gbRes = validateCartridgeManifest(gbEntry, GB_SYSTEM_DESCRIPTOR);
  assert.equal(gbRes.ok, true, JSON.stringify(gbRes));
  assert.equal(gbEntry.sha256, sha256Hex(homebrewGb));
  assert.equal(gbEntry.sizeBytes, homebrewGb.length);

  const gbcRes = validateCartridgeManifest(gbcEntry, GBC_SYSTEM_DESCRIPTOR);
  assert.equal(gbcRes.ok, true, JSON.stringify(gbcRes));
  assert.equal(gbcEntry.sha256, sha256Hex(homebrewGbc));
  assert.equal(gbcEntry.sizeBytes, homebrewGbc.length);
});

test("oracle: WASM core is import-free, bounded, Plaza ABI v1, and rejects bad WASMs", () => {
  const check = validateGbCoreWasm(coreWasmBytes);
  assert.equal(check.ok, true, JSON.stringify(check));
  assert.ok(check.maxPages <= 256);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.equal(inst.exports.gb_get_fb_len(), 160 * 144 * 4);

  assert.equal(validateGbCoreWasm(readFixture("bad-import.wasm")).code, "forbidden_wasm_import");
  assert.equal(validateGbCoreWasm(readFixture("oversized-mem.wasm")).code, "wasm_memory_exceeds_cap");
  assert.equal(validateGbCoreWasm(readFixture("start-section.wasm")).code, "forbidden_wasm_start");
  assert.equal(validateGbCoreWasm(new Uint8Array([0x00, 0x61])).code, "truncated_wasm");
  assert.equal(validateGbCoreWasm(new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8])).code, "bad_wasm_magic");

  // Duplicate memory section rejected
  const dupMem = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x04, 0x01, 0x01, 0x01, 0x01,
    0x05, 0x04, 0x01, 0x01, 0x01, 0x01,
  ]);
  assert.equal(validateGbCoreWasm(dupMem).code, "duplicate_wasm_memory");

  // Unbounded memory section rejected
  const unboundedMem = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x03, 0x01, 0x00, 0x01,
  ]);
  assert.equal(validateGbCoreWasm(unboundedMem).code, "unbounded_wasm_memory");
});

test("oracle: firmware-free header — zero Nintendo logo bytes in both homebrew ROMs", () => {
  for (const [name, rom] of [["homebrew.gb", homebrewGb], ["homebrew.gbc", homebrewGbc]]) {
    const logoArea = rom.subarray(0x0104, 0x0134);
    assert.equal(logoArea.every((b) => b === 0), true, `${name} must have zero logo bytes`);
  }
});

// =========================================================================
// 2. Real Sharp SM83 CPU & Hardware Oracle Tests
// =========================================================================

test("oracle: Pan Docs firmware-free post-boot registers (DMG & CGB)", () => {
  const rom = makeTestRom([0x00]);
  const dmg = instantiateRawCore(rom, 0);
  assert.equal(dmg.gb_get_af(), 0x01b0);
  assert.equal(dmg.gb_get_bc(), 0x0013);
  assert.equal(dmg.gb_get_de(), 0x00d8);
  assert.equal(dmg.gb_get_hl(), 0x014d);
  assert.equal(dmg.gb_get_sp(), 0xfffe);
  assert.equal(dmg.gb_get_pc(), 0x0100);
  assert.equal(dmg.gb_get_mode(), 0);

  const cgb = instantiateRawCore(rom, 1);
  assert.equal(cgb.gb_get_af(), 0x1180);
  assert.equal(cgb.gb_get_bc(), 0x0000);
  assert.equal(cgb.gb_get_de(), 0xff56);
  assert.equal(cgb.gb_get_hl(), 0x000d);
  assert.equal(cgb.gb_get_sp(), 0xfffe);
  assert.equal(cgb.gb_get_pc(), 0x0100);
  assert.equal(cgb.gb_get_mode(), 1);
});

test("oracle: SM83 ALU + DAA BCD arithmetic", () => {
  // 0x15 + 0x27 = 0x3C -> DAA -> 0x42 (C=0, Z=0, H=0)
  // 0x99 + 0x01 = 0x9A -> DAA -> 0x00 (C=1, Z=1, H=0)
  // 0x42 - 0x15 = 0x2D -> DAA -> 0x27 (C=0, N=1, Z=0, H=0)
  const code = [
    0x3e, 0x15, // LD A, 0x15
    0xc6, 0x27, // ADD A, 0x27
    0x27,       // DAA -> A=0x42
    0x47,       // LD B, A
    0x3e, 0x99, // LD A, 0x99
    0xc6, 0x01, // ADD A, 0x01
    0x27,       // DAA -> A=0x00, Z=1, C=1
    0x4f,       // LD C, A
    0xf5,       // PUSH AF
    0xd1,       // POP DE (E = flags)
    0x3e, 0x42, // LD A, 0x42
    0xd6, 0x15, // SUB 0x15
    0x27,       // DAA -> A=0x27
    0x76,       // HALT
  ];
  const ex = instantiateRawCore(makeTestRom(code), 0);
  for (let i = 0; i < 13; i++) ex.gb_step_instruction();
  assert.equal((ex.gb_get_bc() >> 8) & 0xff, 0x42);
  assert.equal(ex.gb_get_bc() & 0xff, 0x00);
  const f = ex.gb_get_de() & 0xff;
  assert.equal(f & 0x90, 0x90); // Z=1, C=1
  assert.equal(f & 0x20, 0x00); // H=0
  assert.equal((ex.gb_get_af() >> 8) & 0xff, 0x27);
});

test("oracle: SM83 0xCB rotate/shift/swap/bit/res/set opcodes", () => {
  const code = [
    0x3e, 0x81, // LD A, 0x81
    0xcb, 0x37, // SWAP A -> 0x18
    0x47,       // LD B, A
    0xcb, 0x00, // RLC B -> 0x30, C=0
    0xcb, 0x48, // BIT 1, B -> bit 1 is 0 -> Z=1
    0xcb, 0xc0, // SET 0, B -> 0x31
    0xcb, 0xa8, // RES 5, B -> 0x11
    0xcb, 0x28, // SRA B -> 0x08, C=1
    0xcb, 0x38, // SRL B -> 0x04
    0x76,
  ];
  const ex = instantiateRawCore(makeTestRom(code), 0);
  for (let i = 0; i < 10; i++) ex.gb_step_instruction();
  assert.equal((ex.gb_get_bc() >> 8) & 0xff, 0x04);
});

test("oracle: SM83 ADD SP, e8 & LD HL, SP+e8 half-carry/carry from low byte", () => {
  const code = [
    0x31, 0xf8, 0x0f, // LD SP, 0x0FF8
    0xf8, 0x08,       // LD HL, SP+8 -> 0x1000, H=1 (0x8+0x8=0x10), C=1 (0xF8+8=0x100)
    0xf5,             // PUSH AF (note: saves flags!)
    0xe8, 0xf8,       // ADD SP, -8 -> 0x0FF8 (e_u8=0xF8: H=0, C=1)
    0x76,
  ];
  const ex = instantiateRawCore(makeTestRom(code), 0);
  ex.gb_step_instruction(); // LD SP
  ex.gb_step_instruction(); // LD HL, SP+8
  assert.equal(ex.gb_get_hl(), 0x1000);
  assert.equal(ex.gb_get_af() & 0xf0, 0x30); // Z=0, N=0, H=1, C=1
  ex.gb_step_instruction(); // PUSH AF (SP: 0x0FF8 -> 0x0FF6)
  ex.gb_step_instruction(); // ADD SP, -8 (0x0FF6 - 8 = 0x0FEE)
  assert.equal(ex.gb_get_sp(), 0x0fee);
  assert.equal(ex.gb_get_af() & 0xf0, 0x10); // 0xF6 + 0xF8 = 0x1EE -> H=0 (6+8=14), C=1
});

test("oracle: SM83 EI has 1-instruction delay before dispatching pending IRQ", () => {
  const rom = makeTestRom([
    0x3e, 0x01, // LD A, 1
    0xe0, 0xff, // LDH (IE), A (enable VBlank)
    0xe0, 0x0f, // LDH (IF), A (force pending VBlank)
    0xfb,       // EI (delay: next instr must run first!)
    0x06, 0x42, // LD B, 0x42 (MUST run before ISR!)
    0x76,       // HALT
  ]);
  // VBlank ISR at 0x0040: LD C, 0x99; HALT
  rom.set([0x0e, 0x99, 0x76], 0x0040);
  const ex = instantiateRawCore(rom, 0);
  ex.gb_step_instruction(); // LD A, 1
  ex.gb_step_instruction(); // LDH (IE), A
  ex.gb_step_instruction(); // LDH (IF), A
  ex.gb_step_instruction(); // EI
  assert.equal(ex.gb_get_pc(), 0x0107, "IRQ must NOT fire immediately after EI");
  ex.gb_step_instruction(); // LD B, 0x42
  assert.equal((ex.gb_get_bc() >> 8) & 0xff, 0x42, "instruction after EI must run first");
  ex.gb_step_instruction(); // IRQ dispatch -> PC=0x0040
  assert.equal(ex.gb_get_pc(), 0x0040);
  ex.gb_step_instruction(); // LD C, 0x99
  assert.equal(ex.gb_get_bc() & 0xff, 0x99);
});

test("oracle: Timer DIV/TIMA/TMA overflow + OAM DMA + MBC1/MBC5 banking", () => {
  // Timer test: TMA=0xAB, TIMA=0xFE, TAC=0x05 (enabled, 16 T-cycle clock)
  const code = [
    0x3e, 0xab, 0xe0, 0x06, // TMA = 0xAB
    0x3e, 0xfe, 0xe0, 0x05, // TIMA = 0xFE
    0xe0, 0x04,             // reset DIV = 0
    0x3e, 0x05, 0xe0, 0x07, // TAC = 0x05 (enable, bit 3)
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
    0x76,
  ];
  const ex = instantiateRawCore(makeTestRom(code), 0);
  // 7 setup instructions (LDH (TAC), A ticks 12 T-cycles) + 5 NOPs (20 T-cycles) = 32 T-cycles:
  // falling edges at 16 (TIMA 0xFE->0xFF) and 32 (overflow reload 0xAB + IF bit 2)
  for (let i = 0; i < 12; i++) ex.gb_step_instruction();
  assert.equal(ex.gb_read_byte(0xff05), 0xab, "TIMA must reload TMA on overflow");
  assert.equal((ex.gb_read_byte(0xff0f) & 0x04) !== 0, true, "Timer IF bit 2 must be set");

  // OAM DMA test: write 0x5A at 0xC000 and 0xA5 at 0xC09F, DMA 0xFF46 = 0xC0
  const dmaCode = [
    0x3e, 0x5a, 0xea, 0x00, 0xc0,
    0x3e, 0xa5, 0xea, 0x9f, 0xc0,
    0x3e, 0xc0, 0xe0, 0x46,
    0x76,
  ];
  const dma = instantiateRawCore(makeTestRom(dmaCode), 0);
  for (let i = 0; i < 7; i++) dma.gb_step_instruction();
  assert.equal(dma.gb_read_byte(0xfe00), 0x5a);
  assert.equal(dma.gb_read_byte(0xfe9f), 0xa5);

  // MBC1 bank 2 switch oracle using homebrew.gb
  const mbc1 = instantiateRawCore(homebrewGb, 0);
  assert.equal(mbc1.gb_get_mapper(), 1);
  // Switch to ROM bank 2 at runtime: load tiny test ROM with MBC1 type 0x03
  const mbc1Rom = makeTestRom(
    [0x3e, 0x02, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0x76],
    { cartType: 0x03, romSizeCode: 0x01, ramSizeCode: 0x02, totalBytes: 65536 }
  );
  mbc1Rom[0x8000] = 0x5a;
  const ex1 = instantiateRawCore(mbc1Rom, 0);
  for (let i = 0; i < 4; i++) ex1.gb_step_instruction();
  assert.equal((ex1.gb_get_af() >> 8) & 0xff, 0x5a, "MBC1 must map bank 2 into 0x4000");

  // MBC5 bank 2 switch oracle
  const mbc5Rom = makeTestRom(
    [0x3e, 0x02, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0x76],
    { cgbFlag: 0xc0, cartType: 0x1b, romSizeCode: 0x01, ramSizeCode: 0x03, totalBytes: 65536 }
  );
  mbc5Rom[0x8000] = 0xc5;
  const ex5 = instantiateRawCore(mbc5Rom, 1);
  assert.equal(ex5.gb_get_mapper(), 5);
  for (let i = 0; i < 4; i++) ex5.gb_step_instruction();
  assert.equal((ex5.gb_get_af() >> 8) & 0xff, 0xc5, "MBC5 must map bank 2 into 0x4000");
});

// =========================================================================
// 3. Real DMG (homebrew.gb) & CGB (homebrew.gbc) Execution & Input/SRAM
// =========================================================================

test("oracle: DMG homebrew.gb steps instructions, renders, moves sprite, persists SRAM", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  const loadRes = gb.load(homebrewGb, { cartId: "gb/homebrew-beacon" });
  assert.equal(loadRes.ok, true, JSON.stringify(loadRes));
  assert.equal(loadRes.mapper, "mbc1");
  assert.equal(loadRes.cgbMode, "dmg");
  assert.equal(loadRes.sramSizeBytes, 8192);

  // Genuine single-instruction stepping
  const pc0 = gb.getDiagnostics().pc;
  const cyc0 = gb.getDiagnostics().cycles;
  const s1 = gb.step();
  assert.equal(s1.ok, true);
  assert.ok(s1.cycles > 0);
  assert.notEqual(s1.pc, pc0);
  assert.ok(s1.totalCycles > cyc0);

  // Run 4 frames -> non-blank 160x144 RGBA8888 frame
  for (let i = 0; i < 4; i++) assert.equal(gb.runFrame().ok, true);
  const frame0 = gb.getFrame();
  assert.equal(frame0.width, 160);
  assert.equal(frame0.height, 144);
  assert.equal(frame0.rgba.length, 160 * 144 * 4);
  const uniqueColors0 = new Set();
  for (let i = 0; i < frame0.rgba.length; i += 4) {
    uniqueColors0.add(`${frame0.rgba[i]},${frame0.rgba[i + 1]},${frame0.rgba[i + 2]}`);
  }
  assert.ok(uniqueColors0.size >= 3, `expected >=3 DMG shades, got ${uniqueColors0.size}`);
  const hash0 = sha256Hex(frame0.rgba);

  // Hold Right -> sprite moves visibly
  gb.keyDown("ArrowRight");
  for (let i = 0; i < 6; i++) gb.runFrame();
  gb.keyUp("ArrowRight");
  const frame1 = gb.getFrame();
  assert.notEqual(sha256Hex(frame1.rgba), hash0, "D-pad Right must change rendered pixels");

  // Press A -> toggles sprite tile & increments battery SRAM counter (0xA000)
  gb.keyDown("z");
  gb.runFrame();
  gb.runFrame();
  gb.keyUp("z");
  const snapBeforeReset = gb.snapshot();
  assert.equal(snapBeforeReset.ok, true);
  const sramBefore = Buffer.from(snapBeforeReset.envelope.payload.sramBase64, "base64");
  assert.equal(sramBefore[0], 1, "A button press must increment SRAM counter at 0xA000");

  // Soft reset preserves battery SRAM
  assert.equal(gb.resetSameRom().ok, true);
  gb.runFrame();
  gb.runFrame();
  const snapAfterReset = gb.snapshot();
  const sramAfter = Buffer.from(snapAfterReset.envelope.payload.sramBase64, "base64");
  assert.equal(sramAfter[0], 1, "battery SRAM must survive resetSameRom()");

  // DMG-only ROM explicitly runs on gbc adapter in dmg-compat mode
  const gbc = createGbcAdapter({ coreWasm: coreWasmBytes });
  const compatRes = gbc.load(homebrewGb);
  assert.equal(compatRes.ok, true);
  assert.equal(compatRes.cgbMode, "dmg-compat");
  for (let i = 0; i < 3; i++) assert.equal(gbc.runFrame().ok, true);
  assert.equal(gbc.getFrame().rgba.length, 160 * 144 * 4);
});

test("oracle: CGB homebrew.gbc renders genuine RGB555 multi-palette colors & responds to input", () => {
  const gbc = createGbcAdapter({ coreWasm: coreWasmBytes });
  const loadRes = gbc.load(homebrewGbc, { cartId: "gbc/homebrew-prism" });
  assert.equal(loadRes.ok, true, JSON.stringify(loadRes));
  assert.equal(loadRes.mapper, "mbc5");
  assert.equal(loadRes.cgbMode, "cgb-only");
  assert.equal(loadRes.sramSizeBytes, 32768);

  for (let i = 0; i < 4; i++) assert.equal(gbc.runFrame().ok, true);
  const frame0 = gbc.getFrame();

  const px = (x, y) => {
    const i = (y * 160 + x) * 4;
    return [frame0.rgba[i], frame0.rgba[i + 1], frame0.rgba[i + 2]];
  };

  // Sample 4 quadrants (avoiding border & center sprite) — must show distinct RGB palettes!
  const q0 = px(32, 32);   // top-left: navy/cyan (B dominant)
  const q1 = px(128, 32);  // top-right: crimson/gold (R dominant)
  const q2 = px(32, 112);  // bot-left: emerald (G dominant)
  const q3 = px(128, 112); // bot-right: violet/magenta (R & B > G)
  const distinct = new Set([q0.join(","), q1.join(","), q2.join(","), q3.join(",")]);
  assert.equal(distinct.size, 4, `expected 4 distinct CGB RGB555 quadrant colors, got ${JSON.stringify({ q0, q1, q2, q3 })}`);
  assert.ok(q0[2] > q0[0], `Q0 should be blue-tinted, got ${q0}`);
  assert.ok(q1[0] > q1[2], `Q1 should be red-tinted, got ${q1}`);
  assert.ok(q2[1] > q2[0], `Q2 should be green-tinted, got ${q2}`);

  const hash0 = sha256Hex(frame0.rgba);
  gbc.keyDown("ArrowDown");
  gbc.keyDown("z");
  for (let i = 0; i < 4; i++) gbc.runFrame();
  gbc.keyUp("ArrowDown");
  gbc.keyUp("z");
  const frame1 = gbc.getFrame();
  assert.notEqual(sha256Hex(frame1.rgba), hash0, "CGB input must change rendered RGB frame");

  const snap = gbc.snapshot();
  const sram = Buffer.from(snap.envelope.payload.sramBase64, "base64");
  assert.equal(sram[0], 1, "CGB A button must increment SRAM counter");
});

// =========================================================================
// 4. Cross-Profile Save Isolation & Negative Fixtures
// =========================================================================

test("oracle: strict cross-profile save isolation & non-destructive rejection", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  const gbc = createGbcAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  assert.equal(gbc.load(homebrewGbc).ok, true);

  for (let i = 0; i < 3; i++) {
    gb.runFrame();
    gbc.runFrame();
  }
  const gbSnap = gb.snapshot();
  const gbcSnap = gbc.snapshot();
  assert.equal(gbSnap.ok, true);
  assert.equal(gbcSnap.ok, true);

  const gbBeforeHash = sha256Hex(gb.getFrame().rgba);
  const gbcBeforeHash = sha256Hex(gbc.getFrame().rgba);

  // Cross-profile rejects without corrupting live state
  assert.equal(gb.restore(gbcSnap.envelope).ok, false);
  assert.equal(gbc.restore(gbSnap.envelope).ok, false);
  assert.equal(sha256Hex(gb.getFrame().rgba), gbBeforeHash);
  assert.equal(sha256Hex(gbc.getFrame().rgba), gbcBeforeHash);

  // Future stateVersion 99 rejected non-destructively
  const futureEnv = { ...gbSnap.envelope, stateVersion: 99 };
  const futureRes = gb.restore(futureEnv);
  assert.equal(futureRes.ok, false);
  assert.equal(futureRes.code, "future_state_version");
  assert.equal(sha256Hex(gb.getFrame().rgba), gbBeforeHash);

  // SHA-256 mismatch rejected non-destructively
  const badShaEnv = { ...gbSnap.envelope, sha256: "0".repeat(64) };
  const badShaRes = gb.restore(badShaEnv);
  assert.equal(badShaRes.ok, false);
  assert.equal(badShaRes.code, "digest_mismatch");
  assert.equal(sha256Hex(gb.getFrame().rgba), gbBeforeHash);

  // Round-trip valid snapshot restores exact frameCount & pixels
  gb.runFrame();
  gb.runFrame();
  assert.notEqual(gb.getDiagnostics().frameCount, gbSnap.envelope.payload.frameCount);
  assert.equal(gb.restore(gbSnap.envelope).ok, true);
  assert.equal(gb.getDiagnostics().frameCount, gbSnap.envelope.payload.frameCount);
});

test("oracle: negative ROM fixtures rejected fail-closed without destroying live state", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  const liveHash = sha256Hex(gb.getFrame().rgba);

  assert.equal(validateGbRom(readFixture("bad-checksum.gb")).code, "bad_header_checksum");
  assert.equal(validateGbRom(readFixture("unsupported-mapper.gb")).code, "unsupported_mapper");
  assert.equal(validateGbRom(readFixture("truncated.gb")).code, "truncated_rom");
  assert.equal(validateGbRom(readFixture("bad-rom-size.gb")).code, "invalid_rom_size");
  assert.equal(validateGbRom(homebrewGbc, { profileId: "dmg-homebrew" }).code, "profile_mismatch");

  // Attempt loading negative fixtures into live gb adapter — must preserve prior state
  assert.equal(gb.load(readFixture("bad-checksum.gb")).code, "bad_header_checksum");
  assert.equal(gb.load(readFixture("unsupported-mapper.gb")).code, "unsupported_mapper");
  assert.equal(gb.load(readFixture("truncated.gb")).code, "truncated_rom");
  assert.equal(gb.load(readFixture("bad-rom-size.gb")).code, "invalid_rom_size");
  assert.equal(gb.load(homebrewGbc).code, "profile_mismatch");
  assert.equal(gb.load(homebrewGb, { coreWasm: readFixture("bad-import.wasm") }).code, "forbidden_wasm_import");
  assert.equal(gb.load(homebrewGb, { coreWasm: readFixture("oversized-mem.wasm") }).code, "wasm_memory_exceeds_cap");
  assert.equal(gb.load(homebrewGb, { coreWasm: readFixture("start-section.wasm") }).code, "forbidden_wasm_start");

  assert.equal(gb.getDiagnostics().loaded, true);
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);
});

// =========================================================================
// 5. Round 2 Security, Sandbox, SM83 Edge-Case & State Validation Oracles
// =========================================================================

function fnv1a32(data) {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < data.length; i++) {
    h = Math.imul((h ^ data[i]) >>> 0, 16777619) >>> 0;
  }
  return h >>> 0;
}

function resignState(stateBuf) {
  const crcOff = stateBuf.length - 4;
  const crc = fnv1a32(stateBuf.subarray(0, crcOff));
  stateBuf[crcOff] = crc & 0xff;
  stateBuf[crcOff + 1] = (crc >>> 8) & 0xff;
  stateBuf[crcOff + 2] = (crc >>> 16) & 0xff;
  stateBuf[crcOff + 3] = (crc >>> 24) & 0xff;
}

// Minimal WASM binary builder for negative export/ABI tests.
function encodeUleb(n) {
  const out = [];
  let v = n >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}
function encStr(s) {
  const bytes = Buffer.from(s, "utf8");
  return [...encodeUleb(bytes.length), ...bytes];
}
function encSec(id, payload) {
  return [id, ...encodeUleb(payload.length), ...payload];
}

test("oracle: adapters/gb.mjs is sandbox-clean (zero ambient Node/host globals)", () => {
  const src = fs.readFileSync(path.resolve(here, "../adapters/gb.mjs"), "utf8");
  const forbidden = [
    /node:/,
    /require\(/,
    /eval\(/,
    /new Function\(/,
    /child_process/,
    /fetch\(/,
    /Math\.random\(/,
    /Date\.now\(/,
    /\bprocess\./,
  ];
  for (const re of forbidden) {
    assert.equal(re.test(src), false, `adapters/gb.mjs must not match ${re}`);
  }
});

test("oracle: explicit coreWasm required and pinnedCoreWasm clone survives mutation/reset", () => {
  const gbNoCore = createGbAdapter();
  const res = gbNoCore.load(homebrewGb);
  assert.equal(res.ok, false);
  assert.equal(res.code, "missing_core_wasm");

  const mutableCore = coreWasmBytes.slice();
  const gb = createGbAdapter({ coreWasm: mutableCore });
  mutableCore.fill(0); // Mutate caller buffer after construction
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  assert.equal(gb.resetSameRom().ok, true);
  gb.eject();
  assert.equal(gb.load(homebrewGb).ok, true);
});

test("oracle: SM83 EI; DI keeps interrupts disabled", () => {
  const rom = makeTestRom([
    0x3e, 0x01, // LD A, 1
    0xe0, 0xff, // LDH (IE), A
    0xe0, 0x0f, // LDH (IF), A
    0xfb,       // EI
    0xf3,       // DI (must cancel pending IME enable!)
    0x06, 0x42, // LD B, 0x42
    0x76,       // HALT
  ]);
  rom.set([0x0e, 0x99, 0x76], 0x0040); // ISR sets C=0x99
  const ex = instantiateRawCore(rom, 0);
  for (let i = 0; i < 6; i++) ex.gb_step_instruction(); // up through LD B, 0x42
  assert.equal((ex.gb_get_bc() >> 8) & 0xff, 0x42);
  assert.equal(ex.gb_get_bc() & 0xff, 0x13, "ISR must NOT fire after EI; DI (C stays DMG post-boot 0x13)");
  assert.equal(ex.gb_get_pc(), 0x010a);
});

test("oracle: SM83 EI; HALT dispatches pending IRQ cleanly without halt_bug", () => {
  const rom = makeTestRom([
    0x3e, 0x01, // LD A, 1
    0xe0, 0xff, // LDH (IE), A
    0xe0, 0x0f, // LDH (IF), A
    0xfb,       // EI
    0x76,       // HALT (must NOT trigger halt_bug!)
    0x06, 0x77, // LD B, 0x77 (return target after RETI)
    0x76,       // HALT
  ]);
  rom.set([0x0e, 0x55, 0xd9], 0x0040); // ISR: LD C, 0x55; RETI
  const ex = instantiateRawCore(rom, 0);
  ex.gb_step_instruction(); // LD A, 1
  ex.gb_step_instruction(); // LDH (IE), A
  ex.gb_step_instruction(); // LDH (IF), A
  ex.gb_step_instruction(); // EI
  ex.gb_step_instruction(); // HALT
  ex.gb_step_instruction(); // IRQ dispatch -> PC=0x0040
  assert.equal(ex.gb_get_pc(), 0x0040, "EI; HALT must dispatch pending IRQ");
  ex.gb_step_instruction(); // LD C, 0x55
  ex.gb_step_instruction(); // RETI -> PC=0x0108
  assert.equal(ex.gb_get_pc(), 0x0108, "RETI must return cleanly to instruction after HALT");
  ex.gb_step_instruction(); // LD B, 0x77 (no doubled opcode from halt_bug!)
  assert.equal((ex.gb_get_bc() >> 8) & 0xff, 0x77);
  assert.equal(ex.gb_get_bc() & 0xff, 0x55);
  assert.equal(ex.gb_get_pc(), 0x010a);
});

test("oracle: immutable profile_mode on gb_reset and strict gb_load_state validation", () => {
  const rom = makeTestRom([0x00], { cgbFlag: 0x00 });
  const dmg = instantiateRawCore(rom, 0);
  assert.equal(dmg.gb_reset(1), 10, "DMG session must reject gb_reset(CGB) with ERR_STATE_MODE_MISMATCH");
  assert.equal(dmg.gb_get_mode(), 0);

  const cgbRom = makeTestRom([0x00], { cgbFlag: 0xc0, cartType: 0x1b, ramSizeCode: 0x02 });
  const cgb = instantiateRawCore(cgbRom, 1);
  assert.equal(cgb.gb_reset(0), 10, "CGB session must reject gb_reset(DMG) with ERR_STATE_MODE_MISMATCH");
  assert.equal(cgb.gb_get_mode(), 1);

  const stateLen = dmg.gb_save_state();
  const statePtr = dmg.gb_get_state_ptr();
  const saved = new Uint8Array(dmg.memory.buffer).slice(statePtr, statePtr + stateLen);
  assert.equal(stateLen, 82547);

  // expected_mode = 0x100 must NOT truncate to 0
  assert.equal(dmg.gb_load_state(stateLen, 0x100), 12, "expected_mode=0x100 must return ERR_INVALID_MODE");

  // Tamper state_buf[6] = 2 (out of range) with valid CRC -> ERR_BAD_STATE (9)
  const badFlag = saved.slice();
  badFlag[6] = 2;
  resignState(badFlag);
  new Uint8Array(dmg.memory.buffer).set(badFlag, statePtr);
  assert.equal(dmg.gb_load_state(stateLen, 0), 9);

  // Tamper state_buf[6] = 1 on DMG with valid CRC -> ERR_STATE_MODE_MISMATCH (10)
  const dmgWithCgbFlag = saved.slice();
  dmgWithCgbFlag[6] = 1;
  resignState(dmgWithCgbFlag);
  new Uint8Array(dmg.memory.buffer).set(dmgWithCgbFlag, statePtr);
  assert.equal(dmg.gb_load_state(stateLen, 0), 10);

  // Tamper state_buf[7] (mapper_type) with valid CRC -> ERR_BAD_STATE (9)
  const badMapper = saved.slice();
  badMapper[7] = 5;
  resignState(badMapper);
  new Uint8Array(dmg.memory.buffer).set(badMapper, statePtr);
  assert.equal(dmg.gb_load_state(stateLen, 0), 9);

  // Valid CGB-only snapshot tampered to cgb_mode_active = 0 -> ERR_STATE_MODE_MISMATCH (10)
  const cgbStateLen = cgb.gb_save_state();
  const cgbStatePtr = cgb.gb_get_state_ptr();
  const cgbSaved = new Uint8Array(cgb.memory.buffer).slice(cgbStatePtr, cgbStatePtr + cgbStateLen);
  const cgbClearedFlag = cgbSaved.slice();
  cgbClearedFlag[6] = 0;
  resignState(cgbClearedFlag);
  new Uint8Array(cgb.memory.buffer).set(cgbClearedFlag, cgbStatePtr);
  assert.equal(cgb.gb_load_state(cgbStateLen, 1), 10);
});

test("oracle: DMG-compat mode on CGB locks out CGB-only registers and banking", () => {
  // Write 0x01 to VBK (0xFF4F), 0x02 to SVBK (0xFF70), 0x01 to KEY1 (0xFF4D),
  // 0x80 to BCPS (0xFF68), 0x80 to OCPS (0xFF6A), then write distinct bytes to VRAM/WRAM.
  const code = [
    0x3e, 0x01, 0xe0, 0x4f, // VBK = 1
    0x3e, 0x02, 0xe0, 0x70, // SVBK = 2
    0x3e, 0x01, 0xe0, 0x4d, // KEY1 = 1
    0x3e, 0x80, 0xe0, 0x68, // BCPS = 0x80
    0x3e, 0x80, 0xe0, 0x6a, // OCPS = 0x80
    0x3e, 0xaa, 0xea, 0x00, 0x80, // VRAM[0] = 0xAA (must still hit bank 0)
    0x3e, 0xbb, 0xea, 0x00, 0xd0, // WRAM[0xD000] = 0xBB (must still hit bank 1)
    0x76,
  ];
  const dmgCompat = instantiateRawCore(makeTestRom(code, { cgbFlag: 0x00 }), 1);
  for (let i = 0; i < 15; i++) dmgCompat.gb_step_instruction();
  assert.equal(dmgCompat.gb_read_byte(0xff4f), 0xff, "VBK must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0xff70), 0xff, "SVBK must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0xff4d), 0xff, "KEY1 must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0xff68), 0xff, "BCPS must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0xff6a), 0xff, "OCPS must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0xff55), 0xff, "HDMA5 must read 0xFF in DMG-compat");
  assert.equal(dmgCompat.gb_read_byte(0x8000), 0xaa);
  assert.equal(dmgCompat.gb_read_byte(0xd000), 0xbb);
});

test("oracle: sramSizeBytes parity on no-RAM cart type with nonzero ramSizeCode", () => {
  const rom = makeTestRom([0x00], { cartType: 0x00, ramSizeCode: 0x02 });
  const jsVal = validateGbRom(rom, { profileId: "dmg-homebrew" });
  assert.equal(jsVal.ok, true);
  assert.equal(jsVal.sramSizeBytes, 0);

  const ex = instantiateRawCore(rom, 0);
  assert.equal(ex.gb_get_sram_len(), 0);
});

test("oracle: gb_run_frame(0) fails honestly and huge budget is capped", () => {
  // LCD off so frame_complete never triggers (tests cap on -1 / 0xFFFFFFFF without hanging)
  const code = [
    0x3e, 0x00, 0xe0, 0x40, // LCDC = 0 (LCD off)
    0x18, 0xfe,             // JR -2
  ];
  const ex = instantiateRawCore(makeTestRom(code), 0);
  assert.equal(ex.gb_run_frame(0), 0);
  assert.equal(ex.gb_get_fuel_used(), 0);
  assert.equal(ex.gb_get_last_error(), 13, "gb_run_frame(0) must set ERR_FUEL_EXHAUSTED");

  assert.equal(ex.gb_run_frame(0xffffffff), 0);
  assert.ok(ex.gb_get_fuel_used() <= 2_000_024, `expected capped fuel, got ${ex.gb_get_fuel_used()}`);
  assert.equal(ex.gb_get_last_error(), 13);
});

test("oracle: detached ArrayBuffer, overflowing LEB128, bad section/memory flags rejected", () => {
  const detached = new ArrayBuffer(32768);
  structuredClone(detached, { transfer: [detached] });
  assert.equal(validateGbRom(detached).code, "invalid_input");
  assert.equal(validateGbCoreWasm(detached).code, "invalid_input");

  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(detached).code, "invalid_input");
  assert.equal(gb.load(homebrewGb, { coreWasm: detached }).code, "invalid_input");

  // 5-byte LEB128 overflow: bit 32 set (0x80,0x80,0x80,0x80,0x10)
  const lebOverflow = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x80, 0x80, 0x80, 0x80, 0x10,
  ]);
  assert.equal(validateGbCoreWasm(lebOverflow).code, "malformed_wasm");

  // Invalid section id > 12 (13)
  const badSecId = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    13, 0x00,
  ]);
  assert.equal(validateGbCoreWasm(badSecId).code, "malformed_wasm");

  // Invalid memory flags > 0x01 (0x04)
  const badMemFlags = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x04, 0x01, 0x04, 0x01, 0x01,
  ]);
  assert.equal(validateGbCoreWasm(badMemFlags).code, "forbidden_wasm_memory");
});

test("oracle: incomplete WASM exports and wrong plaza_abi_version rejected", () => {
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  // Valid minimal module exporting only memory + plaza_abi_version() -> 1
  const missingExports = new Uint8Array([
    ...header,
    ...encSec(1, [1, 0x60, 0, 1, 0x7f]), // type () -> i32
    ...encSec(3, [1, 0]),                // func 0
    ...encSec(5, [1, 0x01, 1, 1]),       // memory min=1 max=1
    ...encSec(7, [2, ...encStr("memory"), 0x02, 0, ...encStr("plaza_abi_version"), 0x00, 0]),
    ...encSec(10, [1, 4, 0, 0x41, 1, 0x0b]), // i32.const 1; end
  ]);
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb, { coreWasm: missingExports }).code, "invalid_core_exports");

  // Module exporting all 24 functions + memory, but plaza_abi_version() returns 2
  const names = [
    "plaza_abi_version", "gb_load_rom", "gb_get_rom_ptr", "gb_get_rom_cap",
    "gb_get_fb_ptr", "gb_get_fb_len", "gb_get_sram_ptr", "gb_get_sram_len",
    "gb_get_state_ptr", "gb_get_state_len", "gb_save_state", "gb_load_state",
    "gb_reset", "gb_step_instruction", "gb_run_frame", "gb_set_input",
    "gb_get_pc", "gb_get_cycles", "gb_get_frame_count", "gb_get_halted",
    "gb_get_fuel_used", "gb_get_frame_dirty", "gb_get_mode", "gb_get_last_error",
  ];
  const wrongAbiExports = [names.length + 1, ...encStr("memory"), 0x02, 0];
  names.forEach((n) => wrongAbiExports.push(...encStr(n), 0x00, 0));
  const wrongAbiWasm = new Uint8Array([
    ...header,
    ...encSec(1, [1, 0x60, 0, 1, 0x7f]),
    ...encSec(3, [1, 0]),
    ...encSec(5, [1, 0x01, 1, 1]),
    ...encSec(7, wrongAbiExports),
    ...encSec(10, [1, 4, 0, 0x41, 2, 0x0b]), // i32.const 2; end
  ]);
  assert.equal(gb.load(homebrewGb, { coreWasm: wrongAbiWasm }).code, "invalid_abi_version");
});

test("oracle: restore() rejects tampered or invalid sramBase64 without mutating state", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  const snap = gb.snapshot();
  assert.equal(snap.ok, true);
  const liveHash = sha256Hex(gb.getFrame().rgba);

  // Flip one byte in sramBase64
  const sramBytes = Buffer.from(snap.envelope.payload.sramBase64, "base64");
  sramBytes[0] ^= 0xff;
  const tamperedEnv = {
    ...snap.envelope,
    payload: { ...snap.envelope.payload, sramBase64: sramBytes.toString("base64") },
  };
  assert.equal(gb.restore(tamperedEnv).code, "bad_state");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);

  // Invalid base64 characters
  const badB64Env = {
    ...snap.envelope,
    payload: { ...snap.envelope.payload, sramBase64: "!!!invalid!!!" },
  };
  assert.equal(gb.restore(badB64Env).code, "bad_state");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);

  // Wrong sramLen
  const badLenEnv = {
    ...snap.envelope,
    payload: { ...snap.envelope.payload, sramLen: 2048 },
  };
  assert.equal(gb.restore(badLenEnv).code, "bad_state");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);
});

// =========================================================================
// 6. Strict RFC 4648 Section 3.5 Canonical Base64 Padding-Bit Oracles
// =========================================================================

const RFC4648_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function isCanonicalRfc4648Oracle(s) {
  if (typeof s !== "string" || s.length % 4 !== 0) return false;
  if (!/^[A-Za-z0-9+/]*={0,2}$/.test(s)) return false;
  const decoded = Buffer.from(s, "base64");
  return decoded.toString("base64") === s;
}

test("oracle: RFC 4648 Section 3.5 canonical base64 invariant — exhaustive == and = padding-bit checks", () => {
  // 1. Exhaustive check of all 64 alphabet chars before "==" (must have low 4 bits = 0 -> [AQgw])
  const validTwoPad = new Set(["A", "Q", "g", "w"]);
  for (const prefix of ["A", "/", "ABCDQ"]) {
    let accepted = 0;
    let rejected = 0;
    for (let i = 0; i < RFC4648_ALPHABET.length; i++) {
      const ch = RFC4648_ALPHABET[i];
      const candidate = `${prefix}${ch}==`;
      const oracleValid = isCanonicalRfc4648Oracle(candidate);
      assert.equal(oracleValid, validTwoPad.has(ch), `oracle mismatch for ${candidate}`);
      const decoded = decodeStrictBase64(candidate);
      if (oracleValid) {
        assert.notEqual(decoded, null, `expected canonical ${candidate} to decode`);
        assert.equal(Buffer.from(decoded).toString("base64"), candidate);
        accepted += 1;
      } else {
        assert.equal(decoded, null, `expected non-zero == padding bits in ${candidate} to be rejected`);
        rejected += 1;
      }
    }
    assert.equal(accepted, 4);
    assert.equal(rejected, 60);
  }

  // Confirm Node's permissive Buffer.from silently accepts non-zero padding bits that decodeStrictBase64 rejects
  assert.deepEqual(new Uint8Array(Buffer.from("AB==", "base64")), new Uint8Array([0x00]));
  assert.equal(decodeStrictBase64("AB=="), null);

  // 2. Exhaustive check of all 64 alphabet chars before "=" (must have low 2 bits = 0 -> [AEIMQUYcgkosw048])
  const validOnePad = new Set("AEIMQUYcgkosw048".split(""));
  for (const prefix of ["AA", "//", "ABCDgH"]) {
    let accepted = 0;
    let rejected = 0;
    for (let i = 0; i < RFC4648_ALPHABET.length; i++) {
      const ch = RFC4648_ALPHABET[i];
      const candidate = `${prefix}${ch}=`;
      const oracleValid = isCanonicalRfc4648Oracle(candidate);
      assert.equal(oracleValid, validOnePad.has(ch), `oracle mismatch for ${candidate}`);
      const decoded = decodeStrictBase64(candidate);
      if (oracleValid) {
        assert.notEqual(decoded, null, `expected canonical ${candidate} to decode`);
        assert.equal(Buffer.from(decoded).toString("base64"), candidate);
        accepted += 1;
      } else {
        assert.equal(decoded, null, `expected non-zero = padding bits in ${candidate} to be rejected`);
        rejected += 1;
      }
    }
    assert.equal(accepted, 16);
    assert.equal(rejected, 48);
  }

  // 3. Round-trip invariant across byte lengths 0..64 (all length mod 3 classes + boundary patterns)
  let seed = 0x12345678;
  const nextByte = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 24) & 0xff;
  };
  for (let len = 0; len <= 64; len++) {
    const patterns = [
      new Uint8Array(len).fill(0x00),
      new Uint8Array(len).fill(0xff),
      Uint8Array.from({ length: len }, () => nextByte()),
    ];
    for (const raw of patterns) {
      const b64 = Buffer.from(raw).toString("base64");
      const decoded = decodeStrictBase64(b64);
      assert.deepEqual(decoded, raw, `round-trip failed for len=${len}`);
      assert.deepEqual(decodeStrictBase64(b64, len), raw);
      assert.equal(decodeStrictBase64(b64, len + 1), null);
      if (len > 0) assert.equal(decodeStrictBase64(b64, len - 1), null);
    }
  }

  // 4. Reject non-canonical syntax: bad length mod 4, misplaced "=", whitespace, base64url, non-strings
  const invalidCases = [
    "A", "AA", "AAA", "AAAAA", "AA=", "AAA==",
    "AA==AAAA", "=AAA", "A=AA", "AA=A", "A===", "====",
    " AA==", "AA== ", "AA==\n", "AA==\r\n", "AA\t==", "AA ==", "AAAA\nAAAA",
    "AA-=", "AA_=", "!AAA", "AAA\0", "AAB=", "AAC=", "AAD=",
  ];
  for (const bad of invalidCases) {
    assert.equal(decodeStrictBase64(bad), null, `expected invalid base64 ${JSON.stringify(bad)} to be rejected`);
  }
  assert.deepEqual(decodeStrictBase64("AAA="), new Uint8Array([0x00, 0x00]));

  for (const nonStr of [null, undefined, 0, 123, {}, [], new Uint8Array([0])]) {
    assert.equal(decodeStrictBase64(nonStr), null);
  }
  assert.equal(decodeStrictBase64("AA==", -1), null);
  assert.equal(decodeStrictBase64("AA==", 1.5), null);
  assert.equal(decodeStrictBase64("AA==", Number.NaN), null);
});

test("oracle: restore() rejects non-zero base64 padding bits in stateBase64 and sramBase64 without corrupting live VM state", () => {
  const cases = [
    { name: "DMG", adapter: createGbAdapter({ coreWasm: coreWasmBytes }), rom: homebrewGb },
    { name: "CGB", adapter: createGbcAdapter({ coreWasm: coreWasmBytes }), rom: homebrewGbc },
  ];

  for (const { name, adapter, rom } of cases) {
    assert.equal(adapter.load(rom).ok, true);
    adapter.runFrame();
    adapter.runFrame();
    const snap0 = adapter.snapshot();
    assert.equal(snap0.ok, true);

    // Mutate live state so it differs visibly from snap0 (frameCount, sprite pos, SRAM counter)
    adapter.keyDown("ArrowRight");
    adapter.keyDown("z");
    for (let i = 0; i < 4; i++) adapter.runFrame();
    adapter.keyUp("ArrowRight");
    adapter.keyUp("z");

    const liveFrameHash = sha256Hex(adapter.getFrame().rgba);
    const liveDiag = adapter.getDiagnostics();
    const liveSnap = adapter.snapshot();
    assert.notEqual(liveDiag.frameCount, snap0.envelope.payload.frameCount);

    const assertStateIntact = (label) => {
      assert.equal(sha256Hex(adapter.getFrame().rgba), liveFrameHash, `${name} ${label}: framebuffer mutated`);
      const d = adapter.getDiagnostics();
      assert.equal(d.frameCount, liveDiag.frameCount, `${name} ${label}: frameCount mutated`);
      assert.equal(d.pc, liveDiag.pc, `${name} ${label}: pc mutated`);
      assert.equal(d.cycles, liveDiag.cycles, `${name} ${label}: cycles mutated`);
      assert.equal(
        adapter.snapshot().envelope.payload.sramBase64,
        liveSnap.envelope.payload.sramBase64,
        `${name} ${label}: SRAM mutated`
      );
    };

    // Both stateBase64 (82547 % 3 === 2) and sramBase64 (8192/32768 % 3 === 2) end with single "="
    for (const field of ["stateBase64", "sramBase64"]) {
      const origB64 = snap0.envelope.payload[field];
      assert.equal(origB64.endsWith("="), true, `${name} ${field} must end with '='`);
      assert.equal(origB64.endsWith("=="), false, `${name} ${field} must not end with '=='`);

      const padChar = origB64[origB64.length - 2];
      const padIdx = RFC4648_ALPHABET.indexOf(padChar);
      assert.equal(padIdx & 0x03, 0, `${name} ${field} canonical char must have low 2 bits = 0`);

      // Test all 3 non-zero low-2-bit siblings: Buffer.from decodes them to identical valid bytes,
      // yet restore() MUST reject them strictly without mutating live VM state!
      const origDecoded = Buffer.from(origB64, "base64");
      for (const delta of [1, 2, 3]) {
        const badChar = RFC4648_ALPHABET[padIdx + delta];
        const mutatedB64 = origB64.slice(0, -2) + badChar + "=";
        assert.deepEqual(
          Buffer.from(mutatedB64, "base64"),
          origDecoded,
          `${name} ${field} sibling delta=${delta} must decode identically under permissive base64`
        );
        const env = {
          ...snap0.envelope,
          payload: { ...snap0.envelope.payload, [field]: mutatedB64 },
        };
        const res = adapter.restore(env);
        assert.equal(res.ok, false, `${name} ${field} delta=${delta} must be rejected`);
        assert.equal(res.code, "bad_state");
        assertStateIntact(`${field} non-zero padding delta=${delta}`);
      }

      // Also reject whitespace, misplaced "=", and non-zero "==" padding in restore()
      const malformedVariants = [
        `${origB64}\n`,
        ` ${origB64}`,
        `${origB64.slice(0, -2)}==`,
        `AB==`,
        `AA==${origB64.slice(4)}`,
      ];
      for (const badB64 of malformedVariants) {
        const env = {
          ...snap0.envelope,
          payload: { ...snap0.envelope.payload, [field]: badB64 },
        };
        const res = adapter.restore(env);
        assert.equal(res.ok, false);
        assert.equal(res.code, "bad_state");
        assertStateIntact(`${field} malformed`);
      }
    }

    // Finally confirm the unmodified canonical snap0 restores cleanly
    const okRes = adapter.restore(snap0.envelope);
    assert.equal(okRes.ok, true, `${name}: canonical snapshot must still restore cleanly`);
    assert.equal(adapter.getDiagnostics().frameCount, snap0.envelope.payload.frameCount);
  }
});
