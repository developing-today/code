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

  const gb = createGbAdapter();
  const gbc = createGbcAdapter();
  assertAdapterContract(gb);
  assertAdapterContract(gbc);
  assertAdapterContract(createAdapter({ systemId: "gb" }));
  assertAdapterContract(createAdapter({ systemId: "gbc" }));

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
  const gb = createGbAdapter();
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
  const gbc = createGbcAdapter();
  const compatRes = gbc.load(homebrewGb);
  assert.equal(compatRes.ok, true);
  assert.equal(compatRes.cgbMode, "dmg-compat");
  for (let i = 0; i < 3; i++) assert.equal(gbc.runFrame().ok, true);
  assert.equal(gbc.getFrame().rgba.length, 160 * 144 * 4);
});

test("oracle: CGB homebrew.gbc renders genuine RGB555 multi-palette colors & responds to input", () => {
  const gbc = createGbcAdapter();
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
  const gb = createGbAdapter();
  const gbc = createGbcAdapter();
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
  const gb = createGbAdapter();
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
