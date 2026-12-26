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
  GB_MAX_FUEL_PER_FRAME,
  GBC_MAX_FUEL_PER_FRAME,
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
  assert.equal(stateLen, 174707);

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

    // Both stateBase64 (174707 % 3 === 2) and sramBase64 (8192/32768 % 3 === 2) end with single "="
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

// =========================================================================
// 7. Round 4 Regression Oracles (Determinism, CGB Double-Speed, CPU Lock,
//    State Range/Mode Validation, Base64 Linear Scaling, Adapter Hardening)
// =========================================================================

test("oracle: snapshot/restore preserves exact framebuffer and cur_fb_hash immediately, at VBlank, mid-frame, and with LCD off", () => {
  // 1. Immediate post-restore framebuffer fidelity (no stale mutated pixels)
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  assert.equal(gb.getDiagnostics().memBytes, 4 * 1024 * 1024, "WASM memory must stay within 4 MiB initial allocation");
  for (let i = 0; i < 5; i++) assert.equal(gb.runFrame().ok, true);
  const frameAt5Hash = sha256Hex(gb.getFrame().rgba);
  const snap5 = gb.snapshot();
  assert.equal(snap5.ok, true);

  gb.keyDown("ArrowRight");
  gb.keyDown("ArrowDown");
  gb.keyDown("z");
  for (let i = 0; i < 20; i++) assert.equal(gb.runFrame().ok, true);
  gb.keyUp("ArrowRight");
  gb.keyUp("ArrowDown");
  gb.keyUp("z");
  const frameAt25Hash = sha256Hex(gb.getFrame().rgba);
  assert.notEqual(frameAt25Hash, frameAt5Hash);

  assert.equal(gb.restore(snap5.envelope).ok, true);
  const restoredImmediate = gb.getFrame();
  assert.equal(restoredImmediate.dirty, true);
  assert.equal(
    sha256Hex(restoredImmediate.rgba),
    frameAt5Hash,
    "getFrame() immediately after restore() must match restored snapshot pixels, not stale frame 25"
  );
  assert.equal(gb.getDiagnostics().memBytes, 4 * 1024 * 1024);

  // 2. VBlank snapshot determinism even after mid-frame cur_fb_hash mutation
  const refB = createGbAdapter({ coreWasm: coreWasmBytes });
  const mutB = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(refB.load(homebrewGb).ok, true);
  assert.equal(mutB.load(homebrewGb).ok, true);
  for (let i = 0; i < 5; i++) {
    refB.runFrame();
    mutB.runFrame();
  }
  const snapB = refB.snapshot();
  assert.equal(snapB.ok, true);

  mutB.keyDown("ArrowRight");
  for (let i = 0; i < 20; i++) mutB.runFrame();
  mutB.keyUp("ArrowRight");
  for (let i = 0; i < 4000; i++) mutB.step(); // dirty cur_fb_hash mid-frame
  assert.equal(mutB.restore(snapB.envelope).ok, true);

  const rRef = refB.runFrame();
  const rMut = mutB.runFrame();
  assert.equal(rMut.frameDirty, rRef.frameDirty, "frameDirty after restore must match clean reference");
  assert.equal(sha256Hex(mutB.getFrame().rgba), sha256Hex(refB.getFrame().rgba));
  assert.equal(
    mutB.snapshot().envelope.payload.stateBase64,
    refB.snapshot().envelope.payload.stateBase64,
    "post-restore full state (including prev_fb_hash & cur_fb_hash) must match reference bit-for-bit"
  );

  // 3. Mid-frame snapshot (~LY 72) determinism — no torn top scanlines
  const refC = createGbAdapter({ coreWasm: coreWasmBytes });
  const mutC = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(refC.load(homebrewGb).ok, true);
  assert.equal(mutC.load(homebrewGb).ok, true);
  for (let i = 0; i < 5; i++) {
    refC.runFrame();
    mutC.runFrame();
  }
  for (let i = 0; i < 8500; i++) {
    refC.step();
    mutC.step();
  }
  const snapC = refC.snapshot();
  assert.equal(snapC.ok, true);
  const midRefHash = sha256Hex(refC.getFrame().rgba);

  mutC.keyDown("ArrowRight");
  mutC.keyDown("z");
  for (let i = 0; i < 20; i++) mutC.runFrame();
  mutC.keyUp("ArrowRight");
  mutC.keyUp("z");
  assert.equal(mutC.restore(snapC.envelope).ok, true);
  assert.equal(sha256Hex(mutC.getFrame().rgba), midRefHash, "mid-frame restore must match immediate FB");

  const finRef = refC.runFrame();
  const finMut = mutC.runFrame();
  assert.equal(finMut.frameDirty, finRef.frameDirty);
  assert.equal(sha256Hex(mutC.getFrame().rgba), sha256Hex(refC.getFrame().rgba), "finished mid-frame FB must not tear");
  assert.equal(
    mutC.snapshot().envelope.payload.stateBase64,
    refC.snapshot().envelope.payload.stateBase64,
    "mid-frame snapshot->restore->finish must match reference bit-for-bit"
  );

  // 4. LCD-off snapshot restore preserves framebuffer indefinitely without needing a new scanline render
  const lcdOffRom = makeTestRom([
    0x3e, 0xff, 0xe0, 0x47, // BGP = 0xFF (all darkest shade)
    0x00, 0x00, 0x18, 0xfe, // loop with LCD on
  ]);
  const lcdGb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(lcdGb.load(lcdOffRom).ok, true);
  assert.equal(lcdGb.runFrame().ok, true);
  const darkFrameHash = sha256Hex(lcdGb.getFrame().rgba);
  const darkSnap = lcdGb.snapshot();
  // Reset back to post-boot bright frame, then restore darkSnap
  assert.equal(lcdGb.resetSameRom().ok, true);
  assert.notEqual(sha256Hex(lcdGb.getFrame().rgba), darkFrameHash);
  assert.equal(lcdGb.restore(darkSnap.envelope).ok, true);
  assert.equal(sha256Hex(lcdGb.getFrame().rgba), darkFrameHash);
});

test("oracle: CGB double-speed mode (KEY1 + STOP) completes 100% of frames with budgetMisses === 0", () => {
  assert.equal(GB_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, GB_MAX_FUEL_PER_FRAME);
  assert.equal(GB_MAX_FUEL_PER_FRAME, 100000);
  assert.equal(GBC_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, GBC_MAX_FUEL_PER_FRAME);
  assert.equal(GBC_MAX_FUEL_PER_FRAME, 200000);

  // CGB-only ROM: prepare KEY1=1, execute STOP to enter 2x speed, spin with LCD on
  const dsRom = makeTestRom(
    [
      0x3e, 0x01, 0xe0, 0x4d, // LDH (KEY1), A (prepare speed switch)
      0x10, 0x00,             // STOP -> toggles double_speed = true
      0x18, 0xfe,             // JR -2
    ],
    { cgbFlag: 0xc0 }
  );
  const gbc = createGbcAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gbc.load(dsRom).ok, true);
  for (let i = 1; i <= 6; i++) {
    const r = gbc.runFrame();
    assert.equal(r.ok, true);
    assert.equal(r.completed, true, `frame ${i} must complete in CGB double-speed mode`);
    assert.equal(r.frameCount, i);
    assert.equal(r.cycles, r.fuelUsed);
    // Frame 1 starts at LY=0 (144 lines -> ~131,316 T-cycles); full frames 2..6 cover 154 lines (~140,448 T-cycles)
    const minExpected = i === 1 ? 130000 : 140000;
    assert.ok(r.cycles >= minExpected, `frame ${i}: expected >= ${minExpected} CPU T-cycles in 2x speed, got ${r.cycles}`);
  }
  const diag = gbc.getDiagnostics();
  assert.equal(diag.budgetMisses, 0);
  assert.equal(diag.lastErrorCode, null);
});

test("oracle: all 11 illegal SM83 opcodes permanently lock CPU across VBlank/joypad/snapshot, and STOP isolates interrupts", () => {
  const illegalOps = [0xd3, 0xdb, 0xdd, 0xe3, 0xe4, 0xeb, 0xec, 0xed, 0xf4, 0xfc, 0xfd];
  for (const op of illegalOps) {
    const rom = makeTestRom([
      0x3e, 0x01, // LD A, 1
      0xe0, 0xff, // LDH (IE), A (enable VBlank)
      0xfb,       // EI
      op,         // Illegal SM83 opcode -> permanent cpu_locked
      0x3e, 0x99, // sentinel LD A, 0x99 (MUST NEVER execute!)
      0x18, 0xfe,
    ]);
    // VBlank ISR at 0x0040: LD B, 0x77; RETI
    rom.set([0x06, 0x77, 0xd9], 0x0040);
    const gb = createGbAdapter({ coreWasm: coreWasmBytes });
    assert.equal(gb.load(rom).ok, true);

    gb.step(); // LD A, 1
    gb.step(); // LDH (IE), A
    gb.step(); // EI
    const lockStep = gb.step(); // illegal opcode
    assert.equal(lockStep.halted, true, `illegal 0x${op.toString(16)} must set halted/locked`);
    const lockedPc = lockStep.pc;

    // VBlank IRQs + joypad press must NEVER wake cpu_locked
    assert.equal(gb.runFrame().completed, true);
    assert.equal(gb.runFrame().completed, true);
    gb.keyDown("ArrowRight");
    gb.keyDown("z");
    const afterWakeAttempt = gb.step();
    assert.equal(afterWakeAttempt.halted, true, `illegal 0x${op.toString(16)} must NOT wake on VBlank or joypad`);
    assert.equal(afterWakeAttempt.pc, lockedPc, `PC must stay frozen after illegal 0x${op.toString(16)}`);

    // Snapshot & restore must preserve cpu_locked; resetSameRom must unlock
    if (op === 0xd3) {
      gb.keyUp("ArrowRight");
      gb.keyUp("z");
      const lockedSnap = gb.snapshot();
      assert.equal(lockedSnap.ok, true);
      assert.equal(gb.resetSameRom().ok, true);
      assert.equal(gb.getDiagnostics().halted, false, "resetSameRom() must clear cpu_locked");
      assert.equal(gb.restore(lockedSnap.envelope).ok, true);
      assert.equal(gb.getDiagnostics().halted, true, "restore() must preserve cpu_locked");
      gb.runFrame();
      gb.keyDown("ArrowRight");
      const postRestoreStep = gb.step();
      assert.equal(postRestoreStep.halted, true);
      assert.equal(postRestoreStep.pc, lockedPc);
    }
  }

  // STOP must NOT dispatch VBlank IRQs or mutate PC/SP while stopped; joypad wakes STOP
  const stopRom = makeTestRom([
    0xaf,       // XOR A
    0xe0, 0x0f, // LDH (IF), A
    0x3e, 0x01, // LD A, 1
    0xe0, 0xff, // LDH (IE), A (enable VBlank)
    0xfb,       // EI
    0x00,       // NOP (IME now active)
    0x10, 0x00, // STOP
    0x3e, 0x55, // LD A, 0x55 (runs only after joypad wake)
    0x18, 0xfe,
  ]);
  stopRom.set([0x3c, 0xd9], 0x0040); // VBlank ISR: INC A; RETI
  const ex = instantiateRawCore(stopRom, 0);
  for (let i = 0; i < 7; i++) ex.gb_step_instruction(); // through STOP
  assert.equal(ex.gb_get_halted(), 1);
  const pcStopped = ex.gb_get_pc();
  const spStopped = ex.gb_get_sp();

  // Run 2 full frames (VBlank fires twice) + extra steps — PC and SP must NOT change while stopped
  assert.equal(ex.gb_run_frame(100000), 1);
  assert.equal(ex.gb_run_frame(100000), 1);
  ex.gb_step_instruction();
  assert.equal(ex.gb_get_pc(), pcStopped, "STOP must not dispatch VBlank IRQ into 0x0040");
  assert.equal(ex.gb_get_sp(), spStopped, "STOP must not push PC to stack on VBlank");
  assert.equal(ex.gb_get_halted(), 1);

  // Joypad press wakes STOP cleanly
  ex.gb_set_input(0x01); // Right
  ex.gb_step_instruction();
  assert.equal(ex.gb_get_halted(), 0, "joypad press must wake STOP");
});

test("oracle: runFrame() sets lastErrorCode='fuel_exhausted', returns error & cycles on budget miss, clears on success", () => {
  const lcdOffSpin = makeTestRom([
    0x3e, 0x00, 0xe0, 0x40, // LCDC = 0
    0x18, 0xfe,             // JR -2
  ]);
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(lcdOffSpin).ok, true);

  const failFrame = gb.runFrame();
  assert.equal(failFrame.ok, true);
  assert.equal(failFrame.completed, false);
  assert.equal(failFrame.error, "fuel_exhausted");
  assert.equal(failFrame.cycles, failFrame.fuelUsed);
  assert.ok(failFrame.fuelUsed >= GB_MAX_FUEL_PER_FRAME);

  const diagFail = gb.getDiagnostics();
  assert.equal(diagFail.budgetMisses, 1);
  assert.equal(diagFail.lastErrorCode, "fuel_exhausted");
  assert.equal(validateDiagnostics(diagFail).ok, true);

  // Completing a frame on an LCD-on ROM clears lastErrorCode and reports exact cycles
  const lcdOnSpin = makeTestRom([0x18, 0xfe]);
  assert.equal(gb.load(lcdOnSpin).ok, true);
  // Force an error state via bad restore, then confirm completing a frame clears lastErrorCode
  gb.restore(null);
  assert.notEqual(gb.getDiagnostics().lastErrorCode, null);
  const okFrame = gb.runFrame();
  assert.equal(okFrame.ok, true);
  assert.equal(okFrame.completed, true);
  assert.equal(okFrame.error, undefined);
  assert.equal(okFrame.cycles, okFrame.fuelUsed);
  assert.ok(okFrame.cycles > 0);
  assert.equal(gb.getDiagnostics().lastErrorCode, null);
});

test("oracle: resetSameRom() clears volatile non-battery SRAM (0x02/0x12/0x1A/0x1D) and preserves battery SRAM (0x03/0x13/0x1B/0x1E)", () => {
  const sramIncCode = [
    0x3e, 0x0a, 0xea, 0x00, 0x00, // enable RAM (0x0A -> 0x0000)
    0xfa, 0x00, 0xa0,             // LD A, (0xA000)
    0x3c,                         // INC A
    0xea, 0x00, 0xa0,             // LD (0xA000), A
    0x76,                         // HALT
  ];
  for (const cartType of [0x02, 0x12, 0x1a, 0x1d]) {
    const rom = makeTestRom(sramIncCode, { cartType, ramSizeCode: 0x02 });
    const gb = createGbAdapter({ coreWasm: coreWasmBytes });
    assert.equal(gb.load(rom).ok, true);
    gb.runFrame();
    const s1 = Buffer.from(gb.snapshot().envelope.payload.sramBase64, "base64");
    assert.equal(s1[0], 1, `non-battery 0x${cartType.toString(16)} initial write`);
    assert.equal(gb.resetSameRom().ok, true);
    gb.runFrame();
    const s2 = Buffer.from(gb.snapshot().envelope.payload.sramBase64, "base64");
    assert.equal(s2[0], 1, `non-battery 0x${cartType.toString(16)} SRAM must clear on resetSameRom()`);
  }

  for (const cartType of [0x03, 0x13, 0x1b, 0x1e]) {
    const rom = makeTestRom(sramIncCode, { cartType, ramSizeCode: 0x02 });
    const gb = createGbAdapter({ coreWasm: coreWasmBytes });
    assert.equal(gb.load(rom).ok, true);
    gb.runFrame();
    const s1 = Buffer.from(gb.snapshot().envelope.payload.sramBase64, "base64");
    assert.equal(s1[0], 1);
    assert.equal(gb.resetSameRom().ok, true);
    gb.runFrame();
    const s2 = Buffer.from(gb.snapshot().envelope.payload.sramBase64, "base64");
    assert.equal(s2[0], 2, `battery 0x${cartType.toString(16)} SRAM must persist across resetSameRom()`);
  }
});

test("oracle: gb_load_state strictly rejects out-of-range scalars, reserved flags2 bits, and DMG/DMG-compat CGB-only flags/banks", () => {
  const rom = makeTestRom([0x18, 0xfe], { cgbFlag: 0x00 });
  const dmg = instantiateRawCore(rom, 0);
  dmg.gb_run_frame(100000);
  const len = dmg.gb_save_state();
  const ptr = dmg.gb_get_state_ptr();
  const baseDmg = new Uint8Array(dmg.memory.buffer).slice(ptr, ptr + len);

  const tryLoad = (ex, mode, buf) => {
    const copy = buf.slice();
    resignState(copy);
    new Uint8Array(ex.memory.buffer).set(copy, ex.gb_get_state_ptr());
    return ex.gb_load_state(copy.length, mode);
  };

  // Scalar range violations -> ERR_BAD_STATE (9)
  const badRangeCases = [
    ["ppu_ly=154", (b) => { b[16 + 37] = 154; }],
    ["ppu_mode=4", (b) => { b[16 + 38] = 4; }],
    ["ppu_dot=456", (b) => { new DataView(b.buffer).setUint32(16 + 40, 456, true); }],
    ["ppu_dot=0xFFFFFFFD", (b) => { new DataView(b.buffer).setUint32(16 + 40, 0xfffffffd, true); }],
    ["vram_bank=2", (b) => { b[16 + 20] = 2; }],
    ["wram_bank=0", (b) => { b[16 + 21] = 0; }],
    ["wram_bank=8", (b) => { b[16 + 21] = 8; }],
    ["mbc1_mode=2", (b) => { b[16 + 19] = 2; }],
    ["hdma_remaining=2064", (b) => { new DataView(b.buffer).setUint16(16 + 28, 2064, true); }],
    ["flags2 reserved bit 0x20", (b) => { b[16 + 30] |= 0x20; }],
    ["flags2 reserved bit 0x80", (b) => { b[16 + 30] |= 0x80; }],
  ];
  for (const [label, mutate] of badRangeCases) {
    const buf = baseDmg.slice();
    mutate(buf);
    assert.equal(tryLoad(dmg, 0, buf), 9, `${label} must return ERR_BAD_STATE (9)`);
  }

  // DMG & DMG-compat reject CGB-only flags and banks -> ERR_STATE_MODE_MISMATCH (10)
  const dmgCompat = instantiateRawCore(rom, 1);
  dmgCompat.gb_run_frame(100000);
  const compatLen = dmgCompat.gb_save_state();
  const baseCompat = new Uint8Array(dmgCompat.memory.buffer).slice(
    dmgCompat.gb_get_state_ptr(),
    dmgCompat.gb_get_state_ptr() + compatLen
  );

  const cgbOnlyMutations = [
    ["double_speed", (b) => { b[16 + 12] |= 0x40; }],
    ["key1_prep", (b) => { b[16 + 12] |= 0x80; }],
    ["hdma_active", (b) => { b[16 + 30] |= 0x01; }],
    ["vram_bank=1", (b) => { b[16 + 20] = 1; }],
    ["wram_bank=2", (b) => { b[16 + 21] = 2; }],
  ];
  for (const [label, mutate] of cgbOnlyMutations) {
    const bDmg = baseDmg.slice();
    mutate(bDmg);
    assert.equal(tryLoad(dmg, 0, bDmg), 10, `DMG ${label} must return ERR_STATE_MODE_MISMATCH (10)`);

    const bCompat = baseCompat.slice();
    mutate(bCompat);
    assert.equal(tryLoad(dmgCompat, 1, bCompat), 10, `DMG-compat ${label} must return ERR_STATE_MODE_MISMATCH (10)`);
  }
});

test("oracle: stack-free decodeStrictBase64 decodes 4.5M+ chars linearly without RangeError", () => {
  const bigValid = "A".repeat(4_500_000);
  const out = decodeStrictBase64(bigValid, 3_375_000);
  assert.ok(out instanceof Uint8Array);
  assert.equal(out.length, 3_375_000);
  assert.equal(out[0], 0);
  assert.equal(out[out.length - 1], 0);

  // Non-zero padding bits at tail of 4.5M-char string still rejected cleanly without throwing
  const bigBadTail = "A".repeat(4_499_996) + "AB==";
  assert.equal(decodeStrictBase64(bigBadTail), null);
});

test("oracle: restore() uses frozen check.value exclusively, rejects Array payload, getter TOCTOU, and inputMask tampering", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  gb.runFrame();
  const snap = gb.snapshot();
  assert.equal(snap.ok, true);
  const liveHash = sha256Hex(gb.getFrame().rgba);
  const liveDiag = gb.getDiagnostics();

  // 1a. Array payload with own __proto__ and save properties must be rejected fail-closed as forbidden_key
  const arrPayload = [];
  arrPayload.mode = 0;
  arrPayload.stateBase64 = snap.envelope.payload.stateBase64;
  arrPayload.sramBase64 = snap.envelope.payload.sramBase64;
  arrPayload.sramLen = snap.envelope.payload.sramLen;
  Object.defineProperty(arrPayload, "__proto__", { value: { evil: true }, enumerable: true });
  const arrRes = gb.restore({ ...snap.envelope, payload: arrPayload });
  assert.equal(arrRes.ok, false);
  assert.equal(arrRes.code, "forbidden_key");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);

  // 1b. Plain Array payload (without forbidden keys) must be rejected as bad_state
  const plainArrPayload = [];
  plainArrPayload.mode = 0;
  plainArrPayload.stateBase64 = snap.envelope.payload.stateBase64;
  const plainArrRes = gb.restore({ ...snap.envelope, payload: plainArrPayload });
  assert.equal(plainArrRes.ok, false);
  assert.equal(plainArrRes.code, "bad_state");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);

  // 2. Stateful getter TOCTOU on stateVersion (999 on read 1, 1 afterwards)
  let verReads = 0;
  const toctouVerEnv = { ...snap.envelope };
  Object.defineProperty(toctouVerEnv, "stateVersion", {
    enumerable: true,
    get() {
      verReads += 1;
      return verReads === 1 ? 999 : 1;
    },
  });
  const verRes = gb.restore(toctouVerEnv);
  assert.equal(verRes.ok, false);
  assert.equal(verRes.code, "future_state_version");
  assert.equal(verReads, 1, "restore() single-read pre-snapshot must read stateVersion from raw envelope at most once");

  // 3. Stateful getter TOCTOU on payload (clean on read 1, own-__proto__ on read 2)
  let payloadReads = 0;
  const toctouPayloadEnv = { ...snap.envelope };
  Object.defineProperty(toctouPayloadEnv, "payload", {
    enumerable: true,
    get() {
      payloadReads += 1;
      if (payloadReads === 1) return { ...snap.envelope.payload };
      const evil = { ...snap.envelope.payload };
      Object.defineProperty(evil, "__proto__", { value: { evil: true }, enumerable: true });
      return evil;
    },
  });
  const payloadRes = gb.restore(toctouPayloadEnv);
  assert.equal(payloadRes.ok, true);
  assert.equal(payloadReads, 1, "restore() single-read pre-snapshot must read payload from raw envelope at most once");

  // 4. Tampered/invalid payload.inputMask rejected without mutating live state
  for (const badMask of [0x01, 0xff, -1, 1.5, 256, Number.NaN, "0", null]) {
    const res = gb.restore({
      ...snap.envelope,
      payload: { ...snap.envelope.payload, inputMask: badMask },
    });
    assert.equal(res.ok, false, `bad inputMask ${String(badMask)} must be rejected`);
    assert.equal(res.code, "bad_state");
    assert.equal(gb.getDiagnostics().frameCount, liveDiag.frameCount);
  }

  // 5. Omitted payload.inputMask authoritatively syncs JS inputMask from WASM state joypad_state
  gb.keyDown("ArrowRight"); // mask 0x01
  const heldSnap = gb.snapshot();
  assert.equal(heldSnap.envelope.payload.inputMask, 0x01);
  gb.keyUp("ArrowRight"); // mask 0x00
  const omittedPayload = { ...heldSnap.envelope.payload };
  delete omittedPayload.inputMask;
  assert.equal(gb.restore({ ...heldSnap.envelope, payload: omittedPayload }).ok, true);
  const upRes = gb.keyUp("ArrowRight");
  assert.equal(upRes.ok, true);
  assert.equal(upRes.inputMask, 0x00, "restored JS inputMask must be synced to WASM joypad_state=0x01 so keyUp yields 0x00");
});

test("oracle: load(), validators, and inputs harden null options, validator limits/profiles, trapping/i64 WASM, ROM TOCTOU, cartId, and prototype keys", () => {
  const oversizedMem = readFixture("oversized-mem.wasm");

  // 1. Validator limit & profile hardening + null options
  for (const badLimit of [Number.NaN, -1, 0, 65535, Number.POSITIVE_INFINITY, "16777216", null]) {
    assert.equal(
      validateGbCoreWasm(oversizedMem, { maxMemoryBytes: badLimit }).code,
      "invalid_limit",
      `maxMemoryBytes=${String(badLimit)} must return invalid_limit`
    );
  }
  assert.equal(validateGbCoreWasm(coreWasmBytes, null).ok, true);

  for (const badProfile of ["gb", "gbc", "", "dmg", 42, null, Object.create(null)]) {
    assert.equal(
      validateGbRom(homebrewGbc, { profileId: badProfile }).code,
      "invalid_profile",
      `profileId=${typeof badProfile === "string" ? badProfile : typeof badProfile} must return invalid_profile`
    );
  }
  assert.equal(validateGbRom(homebrewGb, { maxRomBytes: Number.NaN }).code, "invalid_limit");
  assert.equal(validateGbRom(homebrewGb, null).ok, true);

  // 2. Null options to factories and load() never throw TypeError
  const nullGb = createGbAdapter(null);
  const nullGbc = createGbcAdapter(null);
  const nullDefault = createAdapter(null);
  assert.equal(nullGb.load(homebrewGb, null).code, "missing_core_wasm");
  assert.equal(nullGbc.load(homebrewGbc, null).code, "missing_core_wasm");
  assert.equal(nullDefault.load(homebrewGb, null).code, "missing_core_wasm");

  // 3. Whitespace/non-string cartId falls back cleanly so snapshot() never throws
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  const wsLoad = gb.load(homebrewGb, { cartId: "   " });
  assert.equal(wsLoad.ok, true);
  assert.ok(wsLoad.cartId.startsWith("gb/cart-"));
  assert.equal(gb.snapshot().ok, true);
  gb.runFrame();
  const priorHash = sha256Hex(gb.getFrame().rgba);

  // 4. Trapping and i64-returning custom coreWasm exports fail closed with wasm_runtime_error without corrupting live state
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const exportNames = [
    "plaza_abi_version", "gb_load_rom", "gb_get_rom_ptr", "gb_get_rom_cap",
    "gb_get_fb_ptr", "gb_get_fb_len", "gb_get_sram_ptr", "gb_get_sram_len",
    "gb_get_state_ptr", "gb_get_state_len", "gb_save_state", "gb_load_state",
    "gb_reset", "gb_step_instruction", "gb_run_frame", "gb_set_input",
    "gb_get_pc", "gb_get_cycles", "gb_get_frame_count", "gb_get_halted",
    "gb_get_fuel_used", "gb_get_frame_dirty", "gb_get_mode", "gb_get_last_error",
  ];
  const makeHostileCore = (romPtrTypeIdx, romPtrBody) => {
    const expSec = [exportNames.length + 1, ...encStr("memory"), 0x02, 0];
    for (const n of exportNames) {
      const fnIdx = n === "gb_get_rom_ptr" ? 1 : 0;
      expSec.push(...encStr(n), 0x00, fnIdx);
    }
    return new Uint8Array([
      ...header,
      // type 0: () -> i32, type 1: () -> i64
      ...encSec(1, [2, 0x60, 0, 1, 0x7f, 0x60, 0, 1, 0x7e]),
      ...encSec(3, [2, 0, romPtrTypeIdx]),
      ...encSec(5, [1, 0x01, 1, 1]),
      ...encSec(7, expSec),
      ...encSec(10, [2, 4, 0, 0x41, 1, 0x0b, romPtrBody.length + 1, 0, ...romPtrBody]),
    ]);
  };
  const trappingWasm = makeHostileCore(0, [0x00, 0x0b]); // unreachable; end
  const i64Wasm = makeHostileCore(1, [0x42, 0x00, 0x0b]); // i64.const 0; end

  assert.equal(gb.load(homebrewGb, { coreWasm: trappingWasm }).code, "wasm_runtime_error");
  assert.equal(gb.load(homebrewGb, { coreWasm: i64Wasm }).code, "wasm_runtime_error");
  assert.equal(sha256Hex(gb.getFrame().rgba), priorHash, "hostile WASM load failure must preserve prior live state");

  // 5. ROM TOCTOU mutation/detach during opts.coreWasm getter cannot poison loaded bytes
  const refGb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(refGb.load(homebrewGb).ok, true);
  for (let i = 0; i < 3; i++) refGb.runFrame();
  const refToctouHash = sha256Hex(refGb.getFrame().rgba);

  const mutRom = homebrewGb.slice();
  const expectedDigest = sha256Hex(mutRom);
  const toctouOpts = {
    get coreWasm() {
      mutRom[0x0150] ^= 0xff;
      return coreWasmBytes;
    },
  };
  const toctouLoad = gb.load(mutRom, toctouOpts);
  assert.equal(toctouLoad.ok, true);
  assert.equal(toctouLoad.digest, expectedDigest);
  for (let i = 0; i < 3; i++) gb.runFrame();
  assert.equal(
    sha256Hex(gb.getFrame().rgba),
    refToctouHash,
    "post-snapshot ROM mutation must not alter executed cartridge bytes"
  );

  // Detach during opts.coreWasm getter also succeeds cleanly on snapshotted bytes
  const detBuf = homebrewGb.slice().buffer;
  const detView = new Uint8Array(detBuf);
  const detachLoad = gb.load(detView, {
    get coreWasm() {
      structuredClone(detBuf, { transfer: [detBuf] });
      return coreWasmBytes;
    },
  });
  assert.equal(detachLoad.ok, true);
  assert.equal(detachLoad.digest, expectedDigest);
  for (let i = 0; i < 3; i++) gb.runFrame();
  assert.equal(sha256Hex(gb.getFrame().rgba), refToctouHash);

  // 6. Prototype-safe input maps reject Object.prototype keys and non-string keys
  for (const protoKey of ["toString", "constructor", "__proto__", "valueOf", "hasOwnProperty", Object.create(null), 123]) {
    const down = gb.keyDown(protoKey);
    assert.equal(down.ok, false, `keyDown(${typeof protoKey}) must be unmapped_key`);
    assert.equal(down.code, "unmapped_key");
    assert.equal(down.inputMask, 0);

    const up = gb.keyUp(protoKey);
    assert.equal(up.ok, false, `keyUp(${typeof protoKey}) must be unmapped_key`);
    assert.equal(up.code, "unmapped_key");
    assert.equal(up.inputMask, 0);
  }
  assert.equal(gb.setInput(["toString", "constructor", "__proto__"]).inputMask, 0);
});

// =========================================================================
// 8. Round 5 Security Regression Oracles (Envelope Pre-Snapshot, Option
//    Single-Read, CGB HDMA Alignment, Strict WASM Memory Section)
// =========================================================================

test("oracle: restore() defeats payload/identity getter TOCTOU, 20k-deep DoS, throwing getters, and Array/Int8Array __proto__ without mutating live VM", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  const snap0 = gb.snapshot();
  assert.equal(snap0.ok, true);

  // Advance live VM so any unintended overwrite is immediately observable
  gb.keyDown("ArrowRight");
  gb.keyDown("z");
  for (let i = 0; i < 6; i++) gb.runFrame();
  gb.keyUp("ArrowRight");
  gb.keyUp("z");
  const liveHash = sha256Hex(gb.getFrame().rgba);
  const liveDiag = gb.getDiagnostics();
  const liveSram = gb.snapshot().envelope.payload.sramBase64;

  const assertLiveIntact = (label) => {
    assert.equal(({}).polluted, undefined, `${label}: Object.prototype must not be polluted`);
    assert.equal(sha256Hex(gb.getFrame().rgba), liveHash, `${label}: live framebuffer mutated`);
    const d = gb.getDiagnostics();
    assert.equal(d.frameCount, liveDiag.frameCount, `${label}: frameCount mutated`);
    assert.equal(d.pc, liveDiag.pc, `${label}: pc mutated`);
    assert.equal(d.cycles, liveDiag.cycles, `${label}: cycles mutated`);
    assert.equal(gb.snapshot().envelope.payload.sramBase64, liveSram, `${label}: SRAM mutated`);
  };

  // 1a. Finding #1: payload getter TOCTOU ({} on read 1, JSON __proto__ payload on read 2)
  let payloadReads = 0;
  const protoToctouEnv = { ...snap0.envelope };
  Object.defineProperty(protoToctouEnv, "payload", {
    enumerable: true,
    get() {
      payloadReads += 1;
      if (payloadReads === 1) return {};
      return JSON.parse(`{"__proto__":${JSON.stringify(snap0.envelope.payload)}}`);
    },
  });
  const protoToctouRes = gb.restore(protoToctouEnv);
  assert.equal(protoToctouRes.ok, false);
  assert.equal(payloadReads, 1, "payload getter must only be read once");
  assertLiveIntact("payload getter TOCTOU ({} -> __proto__)");

  // 1b. Direct __proto__ payload on read 1 rejected as forbidden_key
  const directProtoRes = gb.restore({
    ...snap0.envelope,
    payload: JSON.parse(`{"__proto__":${JSON.stringify(snap0.envelope.payload)}}`),
  });
  assert.equal(directProtoRes.ok, false);
  assert.equal(directProtoRes.code, "forbidden_key");
  assertLiveIntact("direct __proto__ payload");

  // 1c. Finding #1: identity getter TOCTOU (systemId/profileId/sha256 flipping after read 1)
  let rSys = 0;
  let rProf = 0;
  let rSha = 0;
  const idToctouMismatch = { ...snap0.envelope };
  Object.defineProperty(idToctouMismatch, "systemId", {
    enumerable: true,
    get() {
      return ++rSys === 1 ? "gbc" : "gb";
    },
  });
  Object.defineProperty(idToctouMismatch, "profileId", {
    enumerable: true,
    get() {
      return ++rProf === 1 ? "cgb-homebrew" : "dmg-homebrew";
    },
  });
  Object.defineProperty(idToctouMismatch, "sha256", {
    enumerable: true,
    get() {
      return ++rSha === 1 ? "f".repeat(64) : snap0.envelope.sha256;
    },
  });
  const idMismatchRes = gb.restore(idToctouMismatch);
  assert.equal(idMismatchRes.ok, false);
  assert.equal(idMismatchRes.code, "system_mismatch");
  assert.equal(rSys, 1);
  assert.equal(rProf, 1);
  assert.equal(rSha, 1);
  assertLiveIntact("identity getter TOCTOU (evil read 1)");

  // Identity getters flipping on read 2 cannot cause validated identity drift because read 2 never happens
  let rSys2 = 0;
  let rProf2 = 0;
  let rSha2 = 0;
  const idSingleRead = { ...snap0.envelope };
  Object.defineProperty(idSingleRead, "systemId", {
    enumerable: true,
    get() {
      return ++rSys2 === 1 ? "gb" : "gbc";
    },
  });
  Object.defineProperty(idSingleRead, "profileId", {
    enumerable: true,
    get() {
      return ++rProf2 === 1 ? "dmg-homebrew" : "cgb-homebrew";
    },
  });
  Object.defineProperty(idSingleRead, "sha256", {
    enumerable: true,
    get() {
      return ++rSha2 === 1 ? snap0.envelope.sha256 : "f".repeat(64);
    },
  });
  // Verify on a separate clone adapter so live state on gb stays untouched
  const gbCopy = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gbCopy.load(homebrewGb).ok, true);
  assert.equal(gbCopy.restore(idSingleRead).ok, true);
  assert.equal(rSys2, 1, "systemId getter must be read exactly once");
  assert.equal(rProf2, 1, "profileId getter must be read exactly once");
  assert.equal(rSha2, 1, "sha256 getter must be read exactly once");

  // 2a. Finding #2: 20,000-deep nested object bomb returns payload_too_complex (no RangeError)
  let deep = { leaf: 1 };
  for (let i = 0; i < 20000; i++) deep = { n: deep };
  const deepRes = gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, deep } });
  assert.equal(deepRes.ok, false);
  assert.equal(deepRes.code, "payload_too_complex");
  assertLiveIntact("20k-deep object bomb");

  // 2b. Finding #2: throwing getters (TypeError & null-proto thrown object) return invalid_envelope
  const throwEnv = { ...snap0.envelope };
  Object.defineProperty(throwEnv, "payload", {
    enumerable: true,
    get() {
      throw new TypeError("boom");
    },
  });
  const throwRes = gb.restore(throwEnv);
  assert.equal(throwRes.ok, false);
  assert.equal(throwRes.code, "invalid_envelope");
  assertLiveIntact("throwing getter");

  const nullThrowEnv = { ...snap0.envelope };
  Object.defineProperty(nullThrowEnv, "payload", {
    enumerable: true,
    get() {
      throw Object.create(null);
    },
  });
  const nullThrowRes = gb.restore(nullThrowEnv);
  assert.equal(nullThrowRes.ok, false);
  assert.equal(nullThrowRes.code, "invalid_envelope");
  assertLiveIntact("null-proto throwing getter");

  // 2c. Circular ref, wide flat object bomb, and diamond DAG rejected cleanly
  const circ = {};
  circ.self = circ;
  assert.equal(gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, circ } }).code, "circular_payload");

  const wide = {};
  for (let i = 0; i < 2000; i++) wide[`k${i}`] = i;
  assert.equal(gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, wide } }).code, "payload_too_complex");

  let dag = { leaf: 1 };
  for (let i = 0; i < 12; i++) dag = { l: dag, r: dag };
  assert.equal(gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, dag } }).code, "payload_too_complex");
  assertLiveIntact("circular/wide/dag bombs");

  // 3a. Finding #3: nested Array with own __proto__ / constructor / prototype / expando nested __proto__
  const arrWithProto = [];
  Object.defineProperty(arrWithProto, "__proto__", { value: { polluted: true }, enumerable: true });
  assert.equal(
    gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, extra: arrWithProto } }).code,
    "forbidden_key"
  );
  assert.equal(gb.restore({ ...snap0.envelope, extraArr: arrWithProto }).code, "forbidden_key");

  const arrWithExpando = [];
  arrWithExpando.nested = JSON.parse('{"__proto__":{"polluted":true}}');
  assert.equal(
    gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, extra: arrWithExpando } }).code,
    "forbidden_key"
  );
  assertLiveIntact("nested Array with __proto__");

  // 3b. Finding #3: Int8Array payload with nested __proto__ and clean Int8Array payload
  const taEvil = new Int8Array(0);
  Object.assign(taEvil, snap0.envelope.payload);
  taEvil.nested = JSON.parse('{"__proto__":{"polluted":true}}');
  assert.equal(gb.restore({ ...snap0.envelope, payload: taEvil }).code, "forbidden_key");

  const taClean = new Int8Array(0);
  Object.assign(taClean, snap0.envelope.payload);
  const taCleanRes = gb.restore({ ...snap0.envelope, payload: taClean });
  assert.equal(taCleanRes.ok, false);
  assert.equal(taCleanRes.code, "invalid_envelope");

  // Custom class instance payload also rejected
  class CustomPayload {}
  const customP = Object.assign(new CustomPayload(), snap0.envelope.payload);
  assert.equal(gb.restore({ ...snap0.envelope, payload: customP }).code, "invalid_envelope");
  assertLiveIntact("Int8Array & custom class payloads");
});

test("oracle: load(), factories, and validators perform single-read option extraction and fast-fail oversized ROMs", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });

  // 1a. Finding #4: opts.cartId TOCTOU ("gb/ok" on read 1, "   " afterwards) commits cleanly without crashing snapshot()
  let n1 = 0;
  const r1 = gb.load(homebrewGb, {
    get cartId() {
      return ++n1 === 1 ? "gb/ok" : "   ";
    },
  });
  assert.equal(r1.ok, true);
  assert.equal(r1.cartId, "gb/ok");
  assert.equal(n1, 1, "opts.cartId must be read exactly once");
  assert.equal(gb.snapshot().ok, true);

  // 1b. Finding #4: opts.cartId TOCTOU ("gb/ok" on read 1, null afterwards) never throws TypeError
  let n2 = 0;
  const r2 = gb.load(homebrewGb, {
    get cartId() {
      return ++n2 === 1 ? "gb/ok" : null;
    },
  });
  assert.equal(r2.ok, true);
  assert.equal(r2.cartId, "gb/ok");
  assert.equal(n2, 1, "opts.cartId must be read exactly once");

  // 1c. Throwing option getters in load() fail closed without mutating live VM
  gb.runFrame();
  const liveHash = sha256Hex(gb.getFrame().rgba);
  const throwCartRes = gb.load(homebrewGb, {
    get cartId() {
      throw new Error("cartId boom");
    },
  });
  assert.equal(throwCartRes.ok, false);
  assert.equal(throwCartRes.code, "invalid_options");
  const throwCoreRes = gb.load(homebrewGb, {
    get coreWasm() {
      throw new Error("coreWasm boom");
    },
  });
  assert.equal(throwCoreRes.ok, false);
  assert.equal(throwCoreRes.code, "invalid_options");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);

  // 2. Single-read options in makeProfiledAdapter, validateGbCoreWasm, and validateGbRom
  let coreReads = 0;
  const pinnedGb = createGbAdapter({
    get coreWasm() {
      return ++coreReads === 1 ? coreWasmBytes : null;
    },
  });
  assert.equal(coreReads, 1, "makeProfiledAdapter must read options.coreWasm once");
  assert.equal(pinnedGb.load(homebrewGb).ok, true);

  let memReads = 0;
  const wasmVal = validateGbCoreWasm(coreWasmBytes, {
    get maxMemoryBytes() {
      return ++memReads === 1 ? 16 * 1024 * 1024 : -1;
    },
  });
  assert.equal(wasmVal.ok, true);
  assert.equal(memReads, 1, "validateGbCoreWasm must read opts.maxMemoryBytes once");
  assert.equal(
    validateGbCoreWasm(coreWasmBytes, {
      get maxMemoryBytes() {
        throw new Error("boom");
      },
    }).code,
    "invalid_options"
  );

  let profReads = 0;
  let romLimReads = 0;
  const romVal = validateGbRom(homebrewGb, {
    get profileId() {
      return ++profReads === 1 ? "dmg-homebrew" : "invalid";
    },
    get maxRomBytes() {
      return ++romLimReads === 1 ? 2 * 1024 * 1024 : 0;
    },
  });
  assert.equal(romVal.ok, true);
  assert.equal(profReads, 1, "validateGbRom must read opts.profileId once");
  assert.equal(romLimReads, 1, "validateGbRom must read opts.maxRomBytes once");
  assert.equal(
    validateGbRom(homebrewGb, {
      get profileId() {
        throw new Error("boom");
      },
    }).code,
    "invalid_options"
  );

  // 3. Oversized ROM fails closed immediately with rom_too_large while preserving live VM
  const oversizedRom = new Uint8Array(2 * 1024 * 1024 + 1);
  const oversizeRes = gb.load(oversizedRom);
  assert.equal(oversizeRes.ok, false);
  assert.equal(oversizeRes.code, "rom_too_large");
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash);
});

test("oracle: gb_load_state rejects non-16-aligned CGB hdma_remaining while accepting 16-aligned 16..2048", () => {
  const cgb = instantiateRawCore(homebrewGbc, 1);
  cgb.gb_run_frame(200000);
  const stateLen = cgb.gb_save_state();
  const statePtr = cgb.gb_get_state_ptr();
  const baseState = new Uint8Array(cgb.memory.buffer).slice(statePtr, statePtr + stateLen);

  const loadMutated = (hdmaActive, hdmaRemaining) => {
    const copy = baseState.slice();
    if (hdmaActive) copy[16 + 30] |= 0x01;
    else copy[16 + 30] &= ~0x01;
    new DataView(copy.buffer).setUint16(16 + 28, hdmaRemaining, true);
    resignState(copy);
    new Uint8Array(cgb.memory.buffer).set(copy, statePtr);
    return cgb.gb_load_state(copy.length, 1);
  };

  // Unaligned values (active or inactive) MUST return ERR_BAD_STATE (9) so FF55 never underflows to 0xFF
  for (const unaligned of [1, 2, 7, 15, 17, 31, 2047]) {
    assert.equal(loadMutated(true, unaligned), 9, `active hdma_remaining=${unaligned} must fail with ERR_BAD_STATE`);
    assert.equal(loadMutated(false, unaligned), 9, `inactive hdma_remaining=${unaligned} must fail with ERR_BAD_STATE`);
  }

  // Active with 0 remaining still rejected
  assert.equal(loadMutated(true, 0), 9);

  // Valid 16-aligned values 16..2048 accepted and FF55 reports exact (remaining >> 4) - 1 (never 0xFF)
  for (const aligned of [16, 32, 256, 2048]) {
    assert.equal(loadMutated(true, aligned), 0, `active hdma_remaining=${aligned} must succeed`);
    const ff55 = cgb.gb_read_byte(0xff55);
    assert.equal(ff55, (aligned >> 4) - 1, `FF55 for remaining=${aligned} must be ${(aligned >> 4) - 1}`);
    assert.notEqual(ff55, 0xff, "active HDMA must never underflow FF55 to inactive sentinel 0xFF");
  }

  // End-to-end restore() rejects unaligned HDMA state without mutating live CGB adapter
  const gbcAdapter = createGbcAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gbcAdapter.load(homebrewGbc).ok, true);
  gbcAdapter.runFrame();
  const snap = gbcAdapter.snapshot();
  const liveHash = sha256Hex(gbcAdapter.getFrame().rgba);
  const rawState = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));
  rawState[16 + 30] |= 0x01;
  new DataView(rawState.buffer).setUint16(16 + 28, 1, true);
  resignState(rawState);
  const badRes = gbcAdapter.restore({
    ...snap.envelope,
    payload: { ...snap.envelope.payload, stateBase64: Buffer.from(rawState).toString("base64") },
  });
  assert.equal(badRes.ok, false);
  assert.equal(badRes.code, "bad_state");
  assert.equal(sha256Hex(gbcAdapter.getFrame().rgba), liveHash);
});

test("oracle: validateGbCoreWasm rejects trailing memory-section garbage and missing memory section; createAdapter formats non-string systemId safely", () => {
  // 1. Finding #6: trailing garbage bytes inside WASM memory section rejected as malformed_wasm
  const trailingMemWasm = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x06, 0x01, 0x01, 0x01, 0x02, 0xde, 0xad,
  ]);
  assert.equal(validateGbCoreWasm(trailingMemWasm).code, "malformed_wasm");

  // 2. Header-only WASM with no memory section rejected as missing_memory
  const noMemWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
  assert.equal(validateGbCoreWasm(noMemWasm).code, "missing_memory");

  // 3. Finding #6: createAdapter({ systemId: Object.create(null) }) throws Error (not TypeError)
  assert.throws(
    () => createAdapter({ systemId: Object.create(null) }),
    (err) => err instanceof Error && !(err instanceof TypeError) && /Unsupported GB\/GBC systemId: object/.test(err.message)
  );
  assert.throws(
    () => createAdapter({ systemId: Symbol("bad") }),
    (err) => err instanceof Error && !(err instanceof TypeError) && /Unsupported GB\/GBC systemId: symbol/.test(err.message)
  );

  // 4. createAdapter single-read on options.systemId
  let sysReads = 0;
  const adapter = createAdapter({
    get systemId() {
      return ++sysReads === 1 ? "gb" : "gbc";
    },
    coreWasm: coreWasmBytes,
  });
  assert.equal(sysReads, 1, "createAdapter must read options.systemId once");
  assert.equal(adapter.describe().systemId, "gb");
});

// =========================================================================
// 9. Round 6 Security Regression Oracles (Envelope Function/Symbol/BigInt
//    Rejection, Intrinsic toBytes Brand Checks & Proxy TOCTOU Defense)
// =========================================================================

test("oracle: restore() rejects functions, symbols, bigints, and toString/valueOf callbacks pre-validation without mutating live VM (R5-F1)", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  const snap0 = gb.snapshot();
  assert.equal(snap0.ok, true);

  // Advance live VM so any unintended mutation is immediately observable
  gb.keyDown("ArrowRight");
  gb.keyDown("z");
  for (let i = 0; i < 4; i++) gb.runFrame();
  gb.keyUp("ArrowRight");
  gb.keyUp("z");
  const liveHash = sha256Hex(gb.getFrame().rgba);
  const liveDiag = gb.getDiagnostics();
  const liveSram = gb.snapshot().envelope.payload.sramBase64;

  const assertLiveIntact = (label) => {
    assert.equal(({}).polluted, undefined, `${label}: Object.prototype must not be polluted`);
    assert.equal(sha256Hex(gb.getFrame().rgba), liveHash, `${label}: live framebuffer mutated`);
    const d = gb.getDiagnostics();
    assert.equal(d.frameCount, liveDiag.frameCount, `${label}: frameCount mutated`);
    assert.equal(d.pc, liveDiag.pc, `${label}: pc mutated`);
    assert.equal(d.cycles, liveDiag.cycles, `${label}: cycles mutated`);
    assert.equal(gb.snapshot().envelope.payload.sramBase64, liveSram, `${label}: SRAM mutated`);
  };

  // 1. Function carrying own enumerable __proto__ and standard own prototype must be rejected
  const evilFn = function () {};
  Object.defineProperty(evilFn, "__proto__", { value: { polluted: true }, enumerable: true });
  const r1 = gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, evil: evilFn } });
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "invalid_envelope");
  assertLiveIntact("function with own __proto__ & prototype");

  // 2. Arrow function (direct & nested in array), symbol, and bigint must be rejected
  const arrowFn = () => {};
  for (const [label, badVal] of [
    ["arrow function in payload", arrowFn],
    ["arrow function in nested array", [arrowFn]],
    ["symbol in payload", Symbol("evil")],
    ["bigint in payload", 123456789n],
  ]) {
    const res = gb.restore({ ...snap0.envelope, payload: { ...snap0.envelope.payload, bad: badVal } });
    assert.equal(res.ok, false, `${label} must be rejected`);
    assert.equal(res.code, "invalid_envelope", `${label} must return invalid_envelope`);
    assertLiveIntact(label);
  }
  assert.equal(gb.restore(evilFn).code, "invalid_envelope");
  assert.equal(gb.restore({ ...snap0.envelope, extra: Symbol("top") }).code, "invalid_envelope");
  assert.equal(gb.restore({ ...snap0.envelope, extra: 42n }).code, "invalid_envelope");
  assertLiveIntact("top-level function/symbol/bigint");

  // 3. Untrusted toString() / valueOf() callbacks (enumerable & non-enumerable) must NOT execute
  let attackerExecuted = false;
  const rEnumToStr = gb.restore({
    ...snap0.envelope,
    schema: {
      toString() {
        attackerExecuted = true;
        return "id.vm-save/v1";
      },
    },
  });
  assert.equal(rEnumToStr.ok, false);
  assert.equal(rEnumToStr.code, "invalid_envelope");
  assert.equal(attackerExecuted, false, "enumerable schema.toString() must never execute");

  const nonEnumObj = {};
  Object.defineProperty(nonEnumObj, "toString", {
    value() {
      attackerExecuted = true;
      return "id.vm-save/v1";
    },
    enumerable: false,
  });
  const rNonEnumToStr = gb.restore({ ...snap0.envelope, schema: nonEnumObj });
  assert.equal(rNonEnumToStr.ok, false);
  assert.equal(rNonEnumToStr.code, "invalid_envelope");
  assert.equal(attackerExecuted, false, "non-enumerable schema.toString() must never execute");

  const rValueOf = gb.restore({
    ...snap0.envelope,
    schema: {
      valueOf() {
        attackerExecuted = true;
        return "id.vm-save/v1";
      },
    },
  });
  assert.equal(rValueOf.ok, false);
  assert.equal(rValueOf.code, "invalid_envelope");
  assert.equal(attackerExecuted, false, "schema.valueOf() must never execute");

  const rSymPrim = gb.restore({
    ...snap0.envelope,
    schema: {
      [Symbol.toPrimitive]() {
        attackerExecuted = true;
        return "id.vm-save/v1";
      },
    },
  });
  assert.equal(rSymPrim.ok, false);
  assert.equal(attackerExecuted, false, "schema[Symbol.toPrimitive]() must never execute");
  assertLiveIntact("toString/valueOf/Symbol.toPrimitive callbacks");

  // 4. Future stateVersion with non-plain payload cleanly returns future_state_version
  //    while stateVersion 1 with non-plain payload still returns bad_state
  const futureArr = gb.restore({ ...snap0.envelope, stateVersion: 2, payload: ["v2-format"] });
  assert.equal(futureArr.ok, false);
  assert.equal(futureArr.code, "future_state_version");
  const futureStr = gb.restore({ ...snap0.envelope, stateVersion: 2, payload: "v2-binary" });
  assert.equal(futureStr.ok, false);
  assert.equal(futureStr.code, "future_state_version");
  const v1Arr = gb.restore({ ...snap0.envelope, stateVersion: 1, payload: ["not-plain"] });
  assert.equal(v1Arr.ok, false);
  assert.equal(v1Arr.code, "bad_state");
  assertLiveIntact("future_state_version precedence");
});

test("oracle: toBytes() defeats spoofed Uint8Array/DataView/ArrayBuffer, hijacked .slice(), Proxy TOCTOU, and SharedArrayBuffer (R5-F2)", () => {
  const gb = createGbAdapter({ coreWasm: coreWasmBytes });
  assert.equal(gb.load(homebrewGb).ok, true);
  gb.runFrame();
  const liveHash = sha256Hex(gb.getFrame().rgba);

  // 1. Spoofed Object.create(Uint8Array.prototype / DataView.prototype / ArrayBuffer.prototype)
  const fakeU8 = Object.create(Uint8Array.prototype);
  Object.defineProperties(fakeU8, {
    buffer: { value: { detached: false, byteLength: 65536 }, enumerable: true },
    byteOffset: { value: 0, enumerable: true },
    byteLength: { value: 65536, enumerable: true },
    length: { value: 65536, enumerable: true },
  });
  const fakeDv = Object.create(DataView.prototype);
  const fakeAb = Object.create(ArrayBuffer.prototype);
  for (const [label, spoof] of [
    ["Object.create(Uint8Array.prototype)", fakeU8],
    ["Object.create(DataView.prototype)", fakeDv],
    ["Object.create(ArrayBuffer.prototype)", fakeAb],
  ]) {
    assert.equal(validateGbRom(spoof).code, "invalid_input", `validateGbRom(${label}) must fail closed`);
    assert.equal(validateGbCoreWasm(spoof).code, "invalid_input", `validateGbCoreWasm(${label}) must fail closed`);
    assert.equal(gb.validate(spoof).code, "invalid_input", `adapter.validate(${label}) must fail closed`);
    assert.equal(gb.load(spoof).code, "invalid_input", `adapter.load(${label}) must fail closed`);
    assert.equal(
      gb.load(homebrewGb, { coreWasm: spoof }).code,
      "invalid_input",
      `adapter.load(rom, { coreWasm: ${label} }) must fail closed`
    );
    const badPinned = createGbAdapter({ coreWasm: spoof });
    assert.equal(
      badPinned.load(homebrewGb).code,
      "invalid_input",
      `createGbAdapter({ coreWasm: ${label} }).load() must fail closed`
    );
  }
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash, "spoofed inputs must preserve live VM");

  // 2. Real Uint8Array with hijacked throwing .slice() succeeds cleanly across load() and createGbAdapter()
  let hijackedSliceCalls = 0;
  const evilSliceRom = new Uint8Array(homebrewGb);
  Object.defineProperty(evilSliceRom, "slice", {
    value() {
      hijackedSliceCalls += 1;
      throw new Error("hijacked-rom-slice");
    },
  });
  const evilSliceWasm = new Uint8Array(coreWasmBytes);
  Object.defineProperty(evilSliceWasm, "slice", {
    value() {
      hijackedSliceCalls += 1;
      throw new Error("hijacked-wasm-slice");
    },
  });

  const pinnedAdapter = createGbAdapter({ coreWasm: evilSliceWasm });
  assert.equal(pinnedAdapter.load(evilSliceRom).ok, true, "load() with hijacked .slice() on real Uint8Array must succeed");
  assert.equal(
    pinnedAdapter.load(homebrewGb, { coreWasm: evilSliceWasm }).ok,
    true,
    "load() override coreWasm with hijacked .slice() must succeed"
  );
  assert.equal(hijackedSliceCalls, 0, "caller's overridden .slice() must never be invoked");

  // 3. Proxy(Uint8Array) byte-level TOCTOU cannot bypass DMG CGB-only rejection or forge WASM SHA-256
  let romReads = 0;
  const proxyCgb = new Proxy(new Uint8Array(homebrewGbc), {
    get(target, prop) {
      if (prop === String(0x0143)) {
        romReads += 1;
        return romReads === 2 ? 0x00 : 0xc0;
      }
      const v = Reflect.get(target, prop, target);
      return typeof v === "function" ? v.bind(target) : v;
    },
  });
  assert.equal(validateGbRom(proxyCgb, { profileId: "dmg-homebrew" }).code, "invalid_input");
  assert.equal(gb.load(proxyCgb).code, "invalid_input");

  let wasmReads = 0;
  const proxyWasm = new Proxy(new Uint8Array(coreWasmBytes), {
    get(target, prop) {
      if (prop === "0") {
        wasmReads += 1;
        return wasmReads === 1 ? 0x00 : 0xff;
      }
      const v = Reflect.get(target, prop, target);
      return typeof v === "function" ? v.bind(target) : v;
    },
  });
  assert.equal(validateGbCoreWasm(proxyWasm).code, "invalid_input");
  assert.equal(gb.load(homebrewGb, { coreWasm: proxyWasm }).code, "invalid_input");

  // 4. Proxy(ArrayBuffer), Proxy(DataView), and SharedArrayBuffer views rejected cleanly
  const proxyAb = new Proxy(homebrewGb.slice().buffer, {});
  const proxyDv = new Proxy(new DataView(homebrewGb.slice().buffer), {});
  assert.equal(validateGbRom(proxyAb).code, "invalid_input");
  assert.equal(validateGbCoreWasm(proxyAb).code, "invalid_input");
  assert.equal(validateGbRom(proxyDv).code, "invalid_input");
  assert.equal(validateGbCoreWasm(proxyDv).code, "invalid_input");

  if (typeof SharedArrayBuffer !== "undefined") {
    const sab = new SharedArrayBuffer(homebrewGb.length);
    new Uint8Array(sab).set(homebrewGb);
    assert.equal(validateGbRom(sab).code, "invalid_input");
    assert.equal(validateGbRom(new Uint8Array(sab)).code, "invalid_input");
    assert.equal(validateGbRom(new DataView(sab)).code, "invalid_input");
    assert.equal(validateGbCoreWasm(new Uint8Array(sab)).code, "invalid_input");
  }
  assert.equal(sha256Hex(gb.getFrame().rgba), liveHash, "Proxy/SAB rejections must preserve live VM");

  // 5. Valid ArrayBuffer and DataView (including non-zero byteOffset and spoofed Symbol.toStringTag / null prototype)
  const paddedBuf = new ArrayBuffer(homebrewGb.length + 16);
  new Uint8Array(paddedBuf, 8, homebrewGb.length).set(homebrewGb);
  const validDv = new DataView(paddedBuf, 8, homebrewGb.length);
  const dvVal = validateGbRom(validDv, { profileId: "dmg-homebrew" });
  assert.equal(dvVal.ok, true, JSON.stringify(dvVal));
  assert.equal(dvVal.digest, sha256Hex(homebrewGb));

  // Real DataView with overridden Symbol.toStringTag & null prototype still works via internal slot brand check
  const nullProtoDv = new DataView(paddedBuf, 8, homebrewGb.length);
  Object.defineProperty(nullProtoDv, Symbol.toStringTag, { value: "NotADataView" });
  Object.setPrototypeOf(nullProtoDv, null);
  assert.equal(validateGbRom(nullProtoDv, { profileId: "dmg-homebrew" }).ok, true);

  const validCoreDv = new DataView(coreWasmBytes.slice().buffer);
  assert.equal(validateGbCoreWasm(validCoreDv).ok, true);
  const validAbAdapter = createGbAdapter({ coreWasm: coreWasmBytes.slice().buffer });
  assert.equal(validAbAdapter.load(homebrewGb.slice().buffer).ok, true);
  assert.equal(validAbAdapter.load(validDv, { coreWasm: validCoreDv }).ok, true);
});

test("oracle: restore() rollback uses fresh memView() if custom coreWasm grows memory during failing gb_load_state", () => {
  // Minimal valid WASM module: memory min=3 max=4 (192 KiB..256 KiB),
  // fb_len = 92160 at ptr 0, state_len = 49232 at ptr 92160, sram_len = 0,
  // gb_load_rom = 0, plaza_abi_version = 1, gb_save_state = 49232,
  // gb_load_state executes (drop (memory.grow (i32.const 1))) then returns 9 (ERR_BAD_STATE).
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  // Funcs:
  // 0: () -> 0 (i32)
  // 1: () -> 1 (i32)
  // 2: () -> 92160 (fb_len & state_ptr)
  // 3: () -> 49232 (state_len & save_state)
  // 4: () -> 65536 (rom_cap)
  // 5: (i32, i32) -> 0 (gb_load_rom)
  // 6: (i32, i32) -> memory.grow(1); return 9 (gb_load_state)
  // 7: (i32) -> 0 (gb_reset, gb_run_frame, gb_set_input)
  const fnMap = {
    plaza_abi_version: 1,
    gb_load_rom: 5,
    gb_get_rom_ptr: 0,
    gb_get_rom_cap: 4,
    gb_get_fb_ptr: 0,
    gb_get_fb_len: 2,
    gb_get_sram_ptr: 0,
    gb_get_sram_len: 0,
    gb_get_state_ptr: 2,
    gb_get_state_len: 3,
    gb_save_state: 3,
    gb_load_state: 6,
    gb_reset: 7,
    gb_step_instruction: 0,
    gb_run_frame: 7,
    gb_set_input: 7,
    gb_get_pc: 0,
    gb_get_cycles: 0,
    gb_get_frame_count: 0,
    gb_get_halted: 0,
    gb_get_fuel_used: 0,
    gb_get_frame_dirty: 0,
    gb_get_mode: 0,
    gb_get_last_error: 0,
  };
  const expEntries = Object.entries(fnMap);
  const expSec = [expEntries.length + 1, ...encStr("memory"), 0x02, 0];
  for (const [name, idx] of expEntries) {
    expSec.push(...encStr(name), 0x00, idx);
  }
  const encodeSleb = (n) => {
    const out = [];
    let more = true;
    let v = n;
    while (more) {
      let b = v & 0x7f;
      v >>= 7;
      if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) more = false;
      else b |= 0x80;
      out.push(b);
    }
    return out;
  };
  const body = (ops) => {
    const bytes = [0, ...ops, 0x0b]; // 0 locals + ops + end
    return [...encodeUleb(bytes.length), ...bytes];
  };
  const growingCoreWasm = new Uint8Array([
    ...header,
    // Types: 0: ()->i32, 1: (i32,i32)->i32, 2: (i32)->i32
    ...encSec(1, [
      3,
      0x60, 0, 1, 0x7f,
      0x60, 2, 0x7f, 0x7f, 1, 0x7f,
      0x60, 1, 0x7f, 1, 0x7f,
    ]),
    // Function type indices for funcs 0..7
    ...encSec(3, [8, 0, 0, 0, 0, 0, 1, 1, 2]),
    // Memory min=3 max=4 (192 KiB .. 256 KiB)
    ...encSec(5, [1, 0x01, 3, 4]),
    ...encSec(7, expSec),
    ...encSec(10, [
      8,
      ...body([0x41, ...encodeSleb(0)]),
      ...body([0x41, ...encodeSleb(1)]),
      ...body([0x41, ...encodeSleb(92160)]),
      ...body([0x41, ...encodeSleb(49232)]),
      ...body([0x41, ...encodeSleb(65536)]),
      ...body([0x41, ...encodeSleb(0)]),
      // memory.grow(1); drop; i32.const 9
      ...body([0x41, 1, 0x40, 0x00, 0x1a, 0x41, ...encodeSleb(9)]),
      ...body([0x41, ...encodeSleb(0)]),
    ]),
  ]);

  const gb = createGbAdapter({ coreWasm: growingCoreWasm });
  const loadRes = gb.load(homebrewGb);
  assert.equal(loadRes.ok, true, JSON.stringify(loadRes));
  const snap = gb.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(gb.getDiagnostics().memBytes, 3 * 65536);

  // restore() invokes gb_load_state which grows linear memory (detaching the prior ArrayBuffer)
  // before returning ERR_BAD_STATE (9); rollback MUST use fresh memView() without throwing TypeError!
  const restoreRes = gb.restore(snap.envelope);
  assert.equal(restoreRes.ok, false);
  assert.equal(restoreRes.code, "bad_state");
  assert.match(restoreRes.reason, /gb_load_state failed with code 9/);
  assert.equal(gb.getDiagnostics().memBytes, 4 * 65536);
});


