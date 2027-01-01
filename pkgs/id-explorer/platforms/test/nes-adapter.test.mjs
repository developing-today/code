// NES (Homebrew) adapter, WASM core, 6502 CPU/PPU oracle & fixture tests (#31719).
// Every test names its explicit oracle.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { buildSaveKey } from "../save-envelope.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  NES_BUTTON,
  NES_FB_BYTES,
  NES_HEIGHT,
  NES_MAX_FUEL_PER_FRAME,
  NES_MAX_MEMORY_BYTES,
  NES_MAX_ROM_BYTES,
  NES_SRAM_BYTES,
  NES_SYSTEM_DESCRIPTOR,
  NES_WIDTH,
  createAdapter,
  createNesAdapter,
  validateNesCoreWasm,
  validateNesRom,
} from "../adapters/nes.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES = path.resolve(HERE, "../fixtures/nes");
const CORE_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "core/nes_core.wasm")));
const HOMEBREW_ROM = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "homebrew.nes")));

function readFixture(name) {
  return new Uint8Array(fs.readFileSync(path.join(FIXTURES, name)));
}

// Helper: build a minimal valid iNES 1.0 ROM containing real 6502 machine code at $C000 (or $8000 for 32K).
function makeTestRom({
  prgBanks = [],
  chrBanks = [],
  mapper = 0,
  vertical = false,
  battery = false,
  nes2 = false,
  resetAddr = 0xc000,
  irqAddr = 0xc000,
  nmiAddr = 0xc000,
} = {}) {
  const numPrg = prgBanks.length || 1;
  const prg = new Uint8Array(numPrg * 16384).fill(0xea); // NOP fill
  for (let i = 0; i < prgBanks.length; i += 1) {
    prg.set(prgBanks[i], i * 16384);
  }
  // Write vectors at end of LAST 16 KiB PRG bank ($FFFA-$FFFF)
  const vecBase = prg.length - 6;
  prg[vecBase + 0] = nmiAddr & 0xff;
  prg[vecBase + 1] = (nmiAddr >> 8) & 0xff;
  prg[vecBase + 2] = resetAddr & 0xff;
  prg[vecBase + 3] = (resetAddr >> 8) & 0xff;
  prg[vecBase + 4] = irqAddr & 0xff;
  prg[vecBase + 5] = (irqAddr >> 8) & 0xff;

  const numChr = chrBanks.length;
  const chr = new Uint8Array(numChr * 8192);
  for (let i = 0; i < numChr; i += 1) {
    chr.set(chrBanks[i], i * 8192);
  }

  const flags6 = ((mapper & 0x0f) << 4) | (vertical ? 0x01 : 0) | (battery ? 0x02 : 0);
  const flags7 = (mapper & 0xf0) | (nes2 ? 0x08 : 0);
  const header = Uint8Array.from([
    0x4e, 0x45, 0x53, 0x1a,
    numPrg & 0xff,
    numChr & 0xff,
    flags6,
    flags7,
    nes2 ? (mapper >> 8) & 0x0f : 0,
    nes2 ? ((numChr >> 8) << 4) | (numPrg >> 8) : 0,
    0, 0, 0, 0, 0, 0,
  ]);
  const out = new Uint8Array(16 + prg.length + chr.length);
  out.set(header, 0);
  out.set(prg, 16);
  out.set(chr, 16 + prg.length);
  return out;
}

function stepN(adapter, n) {
  let last = null;
  for (let i = 0; i < n; i += 1) {
    last = adapter.step();
    if (!last.ok) return last;
  }
  return last;
}

function countDistinctRgb(rgba) {
  const seen = new Set();
  for (let i = 0; i < rgba.length; i += 4) {
    seen.add((rgba[i] << 16) | (rgba[i + 1] << 8) | rgba[i + 2]);
  }
  return seen.size;
}

test("Contract #1/#2/#3: descriptor, manifest, and adapter contract", () => {
  // Oracle: validateSystemDescriptor, assertAdapterContract, validateDiagnostics, validateCartridgeManifest
  assert.equal(createAdapter, createNesAdapter);
  const descRes = validateSystemDescriptor(NES_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.errors?.join("; "));
  assert.equal(NES_SYSTEM_DESCRIPTOR.capabilities.audio, "pcm");
  assert.equal(NES_SYSTEM_DESCRIPTOR.capabilities.stepMode, "instruction");
  assert.equal(NES_SYSTEM_DESCRIPTOR.status, "experimental");

  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  const checked = assertAdapterContract(adapter);
  assert.equal(checked.systemId, "nes");
  assert.equal(checked.profileId, "ntsc-nrom-homebrew");
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, true);
  assert.equal(diag.stepMode, "instruction");
  assert.equal(diag.loaded, false);
  assert.equal(diag.audioEvents, 0);

  const manifest = JSON.parse(fs.readFileSync(path.join(FIXTURES, "manifest.json"), "utf8"));
  assert.equal(Array.isArray(manifest), true);
  assert.equal(manifest.length, 1);
  const mRes = validateCartridgeManifest(manifest[0], NES_SYSTEM_DESCRIPTOR);
  assert.equal(mRes.ok, true, mRes.errors?.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(HOMEBREW_ROM));
  assert.equal(manifest[0].sizeBytes, HOMEBREW_ROM.length);
});

test("WASM core validator: accepts import-free nes_core.wasm and rejects negative WASM fixtures", () => {
  // Oracle: W3C WASM binary section rules + WebAssembly.Module.imports() === []
  const okRes = validateNesCoreWasm(CORE_WASM);
  assert.equal(okRes.ok, true, okRes.reason);
  assert.ok(okRes.maxPages * 65536 <= NES_SYSTEM_DESCRIPTOR.limits.maxMemoryBytes);

  const mod = new WebAssembly.Module(CORE_WASM);
  assert.deepEqual(WebAssembly.Module.imports(mod), []);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  assert.equal(validateNesCoreWasm(readFixture("bad-import.wasm")).code, "disallowed_import");
  assert.equal(validateNesCoreWasm(readFixture("oversized-mem.wasm")).code, "memory_too_large");
  assert.equal(validateNesCoreWasm(readFixture("start-section.wasm")).code, "disallowed_start_section");
  assert.equal(validateNesCoreWasm(new Uint8Array([0, 1, 2])).code, "truncated_header");
  assert.equal(validateNesCoreWasm(new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8])).code, "invalid_wasm_header");

  // Unbounded memory section (flags = 0x00)
  const unbounded = Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x03, 0x01, 0x00, 0x01,
  ]);
  assert.equal(validateNesCoreWasm(unbounded).code, "unbounded_memory");

  // Duplicate memory section
  const dupMem = Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x04, 0x01, 0x01, 0x01, 0x01,
    0x05, 0x04, 0x01, 0x01, 0x01, 0x01,
  ]);
  assert.equal(validateNesCoreWasm(dupMem).code, "duplicate_memory_section");

  // Adapter fails closed if supplied a bad WASM core
  const badAdapter = createNesAdapter({ wasmBytes: readFixture("bad-import.wasm") });
  const loadBad = badAdapter.load(HOMEBREW_ROM);
  assert.equal(loadBad.ok, false);
  assert.equal(loadBad.code, "disallowed_import");
});

test("ROM validator: accepts homebrew.nes & valid NES 2.0, rejects all negative .nes fixtures", () => {
  // Oracle: iNES 1.0 / NES 2.0 specification + allowlist {0, 2, 3}
  const hb = validateNesRom(HOMEBREW_ROM);
  assert.equal(hb.ok, true);
  assert.equal(hb.format, "ines1");
  assert.equal(hb.mapper, 0);
  assert.equal(hb.mirroring, "vertical");
  assert.equal(hb.hasBattery, true);
  assert.equal(hb.prgBytes, 16384);
  assert.equal(hb.chrBytes, 8192);
  assert.equal(hb.digest, sha256Hex(HOMEBREW_ROM));

  // Valid NES 2.0 Mapper 2 ROM
  const nes2Rom = makeTestRom({ mapper: 2, nes2: true });
  const n2 = validateNesRom(nes2Rom);
  assert.equal(n2.ok, true);
  assert.equal(n2.format, "nes2");
  assert.equal(n2.mapper, 2);

  // Negative fixtures
  assert.equal(validateNesRom(readFixture("bad-magic.nes")).code, "invalid_magic");
  assert.equal(validateNesRom(readFixture("unsupported-mapper.nes")).code, "unsupported_mapper");
  assert.equal(validateNesRom(readFixture("truncated.nes")).code, "truncated_rom");
  assert.equal(validateNesRom(readFixture("trainer-flag.nes")).code, "unsupported_trainer");

  // VS Unisystem flag (byte 7 bit 0)
  const vsRom = new Uint8Array(HOMEBREW_ROM);
  vsRom[7] = 0x01;
  assert.equal(validateNesRom(vsRom).code, "unsupported_flags");

  // NES 2.0 exponent-multiplier bomb guard (prgMsb = 0x0F, exp = 40)
  const bomb = new Uint8Array(HOMEBREW_ROM);
  bomb[7] = 0x08; // NES 2.0
  bomb[9] = 0x0f; // exponent-multiplier
  bomb[4] = 40 << 2; // exp = 40 (> 19)
  assert.equal(validateNesRom(bomb).code, "nes2_unsupported_size");

  // Oversized ROM (> 1 MiB)
  const oversized = new Uint8Array(NES_SYSTEM_DESCRIPTOR.limits.maxRomBytes + 1);
  assert.equal(validateNesRom(oversized).code, "rom_too_large");
});

test("6502 CPU oracle: Ricoh 2A03 ignores decimal mode (D flag) and computes exact V/C/N/Z flags", () => {
  // Oracle: Ricoh 2A03 hardware spec — SED sets D flag (0x08), ADC/SBC remain binary.
  const code = Uint8Array.from([
    0xf8,       // SED (set D flag)
    0x18,       // CLC
    0xa9, 0x09, // LDA #$09
    0x69, 0x01, // ADC #$01 -> A = $0A (NOT BCD $10!), C=0, V=0, N=0, Z=0
    0x38,       // SEC
    0xe9, 0x01, // SBC #$01 -> A = $09, C=1
    0x18,       // CLC
    0xa9, 0x7f, // LDA #$7F
    0x69, 0x01, // ADC #$01 -> A = $80, V=1, N=1, C=0, Z=0
    0x38,       // SEC
    0xe9, 0x01, // SBC #$01 -> A = $7F, V=1, N=0, C=1, Z=0
    0x18,       // CLC
    0xa9, 0xff, // LDA #$FF
    0x69, 0x01, // ADC #$01 -> A = $00, V=0, N=0, C=1, Z=1
  ]);
  const rom = makeTestRom({ prgBanks: [code] });
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);

  stepN(adapter, 4); // SED, CLC, LDA #$09, ADC #$01
  let r = adapter.getRegisters();
  assert.equal(r.a, 0x0a, "2A03 must add in binary even with D=1");
  assert.equal((r.p & 0x08) !== 0, true, "D flag itself remains set in P");
  assert.equal((r.p & 0x01) !== 0, false, "C=0");
  assert.equal((r.p & 0x40) !== 0, false, "V=0");

  stepN(adapter, 2); // SEC, SBC #$01
  r = adapter.getRegisters();
  assert.equal(r.a, 0x09, "2A03 must subtract in binary even with D=1");
  assert.equal((r.p & 0x01) !== 0, true, "C=1");

  stepN(adapter, 3); // CLC, LDA #$7F, ADC #$01
  r = adapter.getRegisters();
  assert.equal(r.a, 0x80);
  assert.equal((r.p & 0x40) !== 0, true, "signed overflow V=1");
  assert.equal((r.p & 0x80) !== 0, true, "negative N=1");

  stepN(adapter, 2); // SEC, SBC #$01
  r = adapter.getRegisters();
  assert.equal(r.a, 0x7f);
  assert.equal((r.p & 0x40) !== 0, true, "signed overflow V=1 on 0x80-1");
  assert.equal((r.p & 0x80) !== 0, false, "N=0");

  stepN(adapter, 3); // CLC, LDA #$FF, ADC #$01
  r = adapter.getRegisters();
  assert.equal(r.a, 0x00);
  assert.equal((r.p & 0x02) !== 0, true, "Z=1");
  assert.equal((r.p & 0x01) !== 0, true, "C=1");
  assert.equal((r.p & 0x40) !== 0, false, "V=0");
});

test("6502 CPU oracle: JMP (indirect) page-wrap bug, stack/JSR/RTS, BRK, and illegal opcode halt", () => {
  // Oracle: NMOS 6502 JMP ($02FF) wraps high-byte fetch to $0200, NOT $0300.
  const code = Uint8Array.from([
    0xa9, 0x34,             // LDA #$34
    0x8d, 0xff, 0x02,       // STA $02FF (target lo)
    0xa9, 0xc1,             // LDA #$C1
    0x8d, 0x00, 0x02,       // STA $0200 (wrapped target hi -> $C134)
    0xa9, 0xc2,             // LDA #$C2
    0x8d, 0x00, 0x03,       // STA $0300 (wrong target hi -> $C234)
    0x6c, 0xff, 0x02,       // JMP ($02FF) -> must land at $C134
  ]);
  const bank = new Uint8Array(16384).fill(0xea);
  bank.set(code, 0);
  // At $C134: JSR $C140; BRK; at $C140: LDX #$42; RTS
  bank.set([0x20, 0x40, 0xc1, 0x00], 0x0134);
  bank.set([0xa2, 0x42, 0x60], 0x0140);
  // At IRQ vector $C200: PLA (P); TAY; illegal opcode $02
  bank.set([0x68, 0xa8, 0x02], 0x0200);

  const rom = makeTestRom({ prgBanks: [bank], irqAddr: 0xc200 });
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);

  stepN(adapter, 7); // executes through JMP ($02FF)
  assert.equal(adapter.getRegisters().pc, 0xc134, "JMP ($02FF) must wrap to $0200");

  stepN(adapter, 3); // JSR $C140, LDX #$42, RTS
  assert.equal(adapter.getRegisters().x, 0x42);
  assert.equal(adapter.getRegisters().pc, 0xc137);

  stepN(adapter, 3); // BRK -> $C200, PLA -> A=P|0x30, TAY
  assert.equal(adapter.getRegisters().y & 0x30, 0x30, "BRK must push B and U bits set");

  const illegal = adapter.step(); // $02 illegal opcode
  assert.equal(illegal.ok, false);
  assert.equal(illegal.code, "illegal_opcode");
  assert.equal(illegal.halted, true);
  assert.equal(illegal.pc, 0xc202, "illegal opcode must halt at exact opcode PC");
});

test("6502 CPU oracle: Mapper 2 (UxROM) PRG bank switching and Mapper 3 (CNROM) CHR bank switching", () => {
  // Oracle: NES Mapper 2 switches $8000-$BFFF while fixing $C000-$FFFF to last bank;
  //         NES Mapper 3 switches 8 KiB CHR bank read through PPUDATA ($2007).
  const bank0 = new Uint8Array(16384).fill(0x11);
  const bank1 = new Uint8Array(16384).fill(0x22);
  const bankLast = new Uint8Array(16384).fill(0xea);
  bankLast.set([
    0xad, 0x00, 0x80, // LDA $8000 (bank 0 -> 0x11)
    0xaa,             // TAX
    0xa9, 0x01,       // LDA #$01
    0x8d, 0x00, 0x80, // STA $8000 (select bank 1)
    0xad, 0x00, 0x80, // LDA $8000 (bank 1 -> 0x22)
    0xa8,             // TAY
  ], 0);
  const uxrom = makeTestRom({ prgBanks: [bank0, bank1, bankLast], mapper: 2, resetAddr: 0xc000 });
  const a2 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(a2.load(uxrom).ok, true);
  stepN(a2, 6);
  const r2 = a2.getRegisters();
  assert.equal(r2.x, 0x11, "UxROM initial $8000 reads bank 0");
  assert.equal(r2.y, 0x22, "UxROM after write 1 reads bank 1");

  // CNROM: 2 CHR banks filled with 0x33 and 0x77
  const chr0 = new Uint8Array(8192).fill(0x33);
  const chr1 = new Uint8Array(8192).fill(0x77);
  const cnromCode = Uint8Array.from([
    0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20, // PPUADDR = $0000
    0xad, 0x07, 0x20, // dummy buffered read (fills buffer with chr0[0] = 0x33)
    0xad, 0x07, 0x20, // returns 0x33 -> A
    0xaa,             // TAX (X = 0x33)
    0xa9, 0x01, 0x8d, 0x00, 0x80, // select CHR bank 1
    0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20, // PPUADDR = $0000
    0xad, 0x07, 0x20, // dummy buffered read (fills buffer with chr1[0] = 0x77)
    0xad, 0x07, 0x20, // returns 0x77 -> A
    0xa8,             // TAY (Y = 0x77)
  ]);
  const cnrom = makeTestRom({ prgBanks: [cnromCode], chrBanks: [chr0, chr1], mapper: 3 });
  const a3 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(a3.load(cnrom).ok, true);
  stepN(a3, 14);
  const r3 = a3.getRegisters();
  assert.equal(r3.x, 0x33, "CNROM bank 0 PPUDATA read");
  assert.equal(r3.y, 0x77, "CNROM bank 1 PPUDATA read");
});

test("Homebrew ROM: instruction stepping, real PPU framebuffer, $4016 input, and battery SRAM", () => {
  // Oracle: homebrew.nes executes 6502 reset/NMI, renders arena + 16x16 beacon sprite,
  //         responds to Right/Down/A/Start on $4016, updates SRAM ($6000-$6004) and pixels.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  const loadRes = adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" });
  assert.equal(loadRes.ok, true);
  assert.equal(loadRes.digest, sha256Hex(HOMEBREW_ROM));
  assert.equal(adapter.getRomInfo().mapper, 0);
  assert.equal(adapter.getRomInfo().hasBattery, true);

  // Instruction stepping genuinely advances PC & cycles (SEI = 2 cycles, CLD = 2 cycles)
  const r0 = adapter.getRegisters();
  assert.equal(r0.pc, 0xc000);
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.cycles, 2);
  assert.equal(s1.pc, 0xc001);
  const s2 = adapter.step();
  assert.equal(s2.ok, true);
  assert.equal(s2.cycles, 2);
  assert.equal(s2.pc, 0xc002);

  // Run 6 frames to complete 2-VBlank warmup + nametable draw + initial OAM DMA + first active frame
  for (let i = 0; i < 6; i += 1) {
    const f = adapter.runFrame();
    assert.equal(f.ok, true, f.code);
    assert.equal(f.ran, true);
  }
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, NES_WIDTH);
  assert.equal(frame1.height, NES_HEIGHT);
  assert.equal(frame1.rgba.length, NES_FB_BYTES);
  const distinctColors = countDistinctRgb(frame1.rgba);
  assert.ok(distinctColors >= 5, `expected rich rendered arena colors, got ${distinctColors}`);
  const beforeRgba = new Uint8Array(frame1.rgba);
  const sramBefore = adapter.getSram();
  assert.equal(sramBefore.length, NES_SRAM_BYTES);
  assert.equal(sramBefore[2], 120, "initial beacon X in SRAM $6002");
  assert.equal(sramBefore[3], 112, "initial beacon Y in SRAM $6003");
  assert.equal(sramBefore[0], 0, "initial A counter in SRAM $6000");

  // Hold Right + Down + A + Start for 4 frames
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("ArrowDown"), true);
  assert.equal(adapter.keyDown("z"), true); // Button A
  assert.equal(adapter.keyDown("Enter"), true); // Start
  for (let i = 0; i < 4; i += 1) {
    assert.equal(adapter.runFrame().ok, true);
  }
  adapter.keyUp("ArrowRight");
  adapter.keyUp("ArrowDown");
  adapter.keyUp("z");
  adapter.keyUp("Enter");

  const afterRgba = new Uint8Array(adapter.getFrame().rgba);
  assert.notEqual(sha256Hex(afterRgba), sha256Hex(beforeRgba), "input must visibly change framebuffer pixels");

  const sramAfter = adapter.getSram();
  assert.ok(sramAfter[2] > 120, `expected X > 120 after Right input, got ${sramAfter[2]}`);
  assert.ok(sramAfter[3] > 112, `expected Y > 112 after Down input, got ${sramAfter[3]}`);
  assert.ok(sramAfter[0] > 0, `expected A counter > 0 in SRAM $6000, got ${sramAfter[0]}`);
  assert.ok(sramAfter[4] > 0, `expected Start counter > 0 in SRAM $6004, got ${sramAfter[4]}`);
  assert.equal(validateDiagnostics(adapter.getDiagnostics()).ok, true);
});

test("Save/Restore round-trip & Contract #4 non-destructive isolation", () => {
  // Oracle: id.vm-save/v1 identity isolation — rejected restores never mutate live state.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: NES_BUTTON.RIGHT | NES_BUTTON.A });
  for (let i = 0; i < 3; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: 0 });

  const snapRes = adapter.snapshot();
  assert.equal(snapRes.ok, true);
  const env = snapRes.envelope;
  const key = buildSaveKey(env.systemId, env.profileId, env.sha256);
  assert.equal(key, `id:vm:v1:nes:ntsc-nrom-homebrew:${sha256Hex(HOMEBREW_ROM)}`);

  const savedRgba = new Uint8Array(adapter.getFrame().rgba);
  const savedSram = adapter.getSram();
  const savedRegs = adapter.getRegisters();
  const savedFrameCount = adapter.getDiagnostics().frameCount;

  // Diverge live state
  adapter.setInput({ gamepad1: NES_BUTTON.LEFT | NES_BUTTON.UP | NES_BUTTON.A });
  for (let i = 0; i < 5; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: 0 });
  const liveRgba = new Uint8Array(adapter.getFrame().rgba);
  const livePc = adapter.getRegisters().pc;
  const liveSram = adapter.getSram();
  const savedHash = sha256Hex(savedRgba);
  const liveHash = sha256Hex(liveRgba);
  assert.notEqual(liveHash, savedHash);

  // Reject wrong systemId / profileId / sha256 / future stateVersion / bad magic / corrupt b64
  assert.equal(adapter.restore({ ...env, systemId: "snes" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...env, profileId: "pal-v1" }).code, "profile_mismatch");
  assert.equal(adapter.restore({ ...env, sha256: "0".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.restore({ ...env, stateVersion: 99 }).code, "unsupported_state_version");
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, stateBase64: "!!!not-base64!!!" } }).code,
    "invalid_payload"
  );
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, stateBase64: btoa("BAD!") } }).code,
    "invalid_payload_size"
  );
  // Assert live state is 100% untouched after every rejection
  assert.equal(sha256Hex(adapter.getFrame().rgba), liveHash);
  assert.equal(adapter.getRegisters().pc, livePc);
  assert.deepEqual(adapter.getSram(), liveSram);

  // Restore valid snapshot -> exact match
  assert.equal(adapter.restore(env).ok, true);
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedHash);
  assert.deepEqual(adapter.getSram(), savedSram);
  assert.equal(adapter.getRegisters().pc, savedRegs.pc);
  assert.equal(adapter.getDiagnostics().frameCount, savedFrameCount);
});

test("Lifecycle: pause, resume, resetSameRom, eject, sendText, and fuel budget exhaustion", () => {
  // Oracle: Contract #3 lifecycle guarantees & honest budget reporting.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.sendText("hi").ok, false);
  assert.equal(adapter.runFrame().code, "not_loaded");
  assert.equal(adapter.step().code, "not_loaded");

  assert.equal(adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) adapter.runFrame();
  adapter.setInput({ a: true });
  for (let i = 0; i < 2; i += 1) adapter.runFrame();
  adapter.setInput({ a: false });
  assert.ok(adapter.getSram()[0] > 0);

  // Pause prevents frame advancement
  const fcPaused = adapter.getDiagnostics().frameCount;
  adapter.pause();
  const pr = adapter.runFrame();
  assert.equal(pr.ok, true);
  assert.equal(pr.ran, false);
  assert.equal(adapter.getDiagnostics().frameCount, fcPaused);
  adapter.resume();
  assert.equal(adapter.runFrame().ran, true);
  assert.equal(adapter.getDiagnostics().frameCount, fcPaused + 1);

  // resetSameRom preserves SRAM by default, clears SRAM when preserveSram: false
  const aCounter = adapter.getSram()[0];
  assert.equal(adapter.resetSameRom({ preserveSram: true }).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
  assert.equal(adapter.getSram()[0], aCounter);

  assert.equal(adapter.resetSameRom({ preserveSram: false }).ok, true);
  assert.equal(adapter.getSram()[0], 0);

  // Eject clears state
  adapter.eject();
  assert.equal(adapter.getDiagnostics().loaded, false);
  assert.equal(adapter.runFrame().code, "not_loaded");
  assert.equal(adapter.snapshot().code, "not_loaded");

  // Fuel exhaustion reported honestly with tight budget
  const tight = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 1000 });
  assert.equal(tight.load(HOMEBREW_ROM).ok, true);
  const exhausted = tight.runFrame();
  assert.equal(exhausted.ok, false);
  assert.equal(exhausted.code, "fuel_exhausted");
  assert.ok(tight.getDiagnostics().budgetMisses >= 1);
});

function fnv1a32WithZeroChecksum(bytes) {
  let hash = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i += 1) {
    const b = i >= 72 && i < 76 ? 0 : bytes[i];
    hash ^= b;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

function writeU32Le(bytes, off, val) {
  bytes[off] = val & 0xff;
  bytes[off + 1] = (val >>> 8) & 0xff;
  bytes[off + 2] = (val >>> 16) & 0xff;
  bytes[off + 3] = (val >>> 24) & 0xff;
}

function encodeLebU32(n) {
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

function wasmSec(id, payload) {
  return [id, ...encodeLebU32(payload.length), ...payload];
}

function makeStubCoreWasm(exportNames) {
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const typeSec = wasmSec(1, [1, 0x60, 0, 1, 0x7f]); // type 0: () -> i32
  const funcSec = wasmSec(3, [1, 0]); // func 0 has type 0
  const memSec = wasmSec(5, [1, 0x01, 1, 2]); // bounded memory: min=1, max=2 pages
  const exportPayload = [...encodeLebU32(1 + exportNames.length)];
  const memName = [...Buffer.from("memory", "utf8")];
  exportPayload.push(...encodeLebU32(memName.length), ...memName, 0x02, 0x00);
  for (const name of exportNames) {
    const nb = [...Buffer.from(name, "utf8")];
    exportPayload.push(...encodeLebU32(nb.length), ...nb, 0x00, 0x00);
  }
  const exportSec = wasmSec(7, exportPayload);
  const codeBody = [0, 0x41, 0x00, 0x0b]; // i32.const 0; end
  const codeSec = wasmSec(10, [1, codeBody.length, ...codeBody]);
  return Uint8Array.from([...header, ...typeSec, ...funcSec, ...memSec, ...exportSec, ...codeSec]);
}

const REQUIRED_CORE_EXPORTS = [
  "plaza_abi_version",
  "nes_get_rom_ptr",
  "nes_get_rom_cap",
  "nes_get_fb_ptr",
  "nes_get_fb_len",
  "nes_get_sram_ptr",
  "nes_get_sram_len",
  "nes_get_state_ptr",
  "nes_get_state_len",
  "nes_load_rom",
  "nes_reset",
  "nes_step_instruction",
  "nes_run_frame",
  "nes_set_input",
  "nes_save_state",
  "nes_load_state",
  "nes_get_pc",
  "nes_get_a",
  "nes_get_x",
  "nes_get_y",
  "nes_get_sp",
  "nes_get_p",
  "nes_get_cycles",
  "nes_get_frame_count",
  "nes_get_halted",
  "nes_get_frame_dirty",
  "nes_get_last_error",
  "nes_get_fuel_used",
  "nes_get_mapper",
  "nes_get_has_battery",
  "nes_get_is_nes2",
  "nes_get_scanline",
  "nes_eject",
];

test("Sandbox policy: nes.mjs contains zero ambient Node/network/entropy/clock globals", () => {
  // Oracle: Gate 3 sandbox parity with pico8.mjs/tic80.mjs.
  const src = fs.readFileSync(path.resolve(HERE, "../adapters/nes.mjs"), "utf8");
  const banned = [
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
  for (const re of banned) {
    assert.equal(re.test(src), false, `adapters/nes.mjs must not match ${re}`);
  }
});

test("Explicit wasmBytes contract, cloning, and resetSameRom preservation", () => {
  // Oracle: adapter requires explicit wasmBytes, clones caller buffer, preserves across resetSameRom.
  const noWasm = createNesAdapter();
  const miss = noWasm.load(HOMEBREW_ROM);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");
  assert.equal(noWasm.getDiagnostics().lastErrorCode, "missing_core_wasm");

  // Passing wasmBytes at load() works and survives resetSameRom()
  const mutableLoadWasm = new Uint8Array(CORE_WASM);
  const loadRes = noWasm.load(HOMEBREW_ROM, { wasmBytes: mutableLoadWasm, cartId: "nes/homebrew" });
  mutableLoadWasm.fill(0);
  assert.equal(loadRes.ok, true);
  assert.equal(noWasm.runFrame().ok, true);
  assert.equal(noWasm.resetSameRom().ok, true);
  assert.equal(noWasm.runFrame().ok, true);

  // Passing wasmBytes at constructor clones buffer against external mutation
  const mutableCtorWasm = new Uint8Array(CORE_WASM);
  const fromCtor = createNesAdapter({ wasmBytes: mutableCtorWasm });
  mutableCtorWasm.fill(0);
  assert.equal(fromCtor.load(HOMEBREW_ROM).ok, true);
  assert.equal(fromCtor.runFrame().ok, true);
});

test("Operator CLI contract (#3352): build.sh and build_fixtures.mjs reject unexpected arguments with exit 2", () => {
  // Oracle: #3352 zero-arg contract (exits 2 and reports offending argument on stderr).
  const buildSh = spawnSync("bash", [path.join(FIXTURES, "build.sh"), "--bad"], { encoding: "utf8" });
  assert.equal(buildSh.status, 2);
  assert.match(buildSh.stderr, /--bad/);
  const buildMjs = spawnSync("node", [path.join(FIXTURES, "build_fixtures.mjs"), "--bad"], { encoding: "utf8" });
  assert.equal(buildMjs.status, 2);
  assert.match(buildMjs.stderr, /--bad/);
});

test("Detached ArrayBuffer and detached Uint8Array views fail closed with invalid_input", () => {
  // Oracle: detached buffers must return { ok: false, code: 'invalid_input' }, never throw TypeError.
  const ab1 = new ArrayBuffer(16);
  const view1 = new Uint8Array(ab1);
  structuredClone(ab1, { transfer: [ab1] });

  assert.equal(validateNesRom(ab1).code, "invalid_input");
  assert.equal(validateNesRom(view1).code, "invalid_input");
  assert.equal(validateNesCoreWasm(ab1).code, "invalid_input");
  assert.equal(validateNesCoreWasm(view1).code, "invalid_input");

  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(ab1).code, "invalid_input");
  assert.equal(adapter.load(view1).code, "invalid_input");

  const detachedCtor = createNesAdapter({ wasmBytes: ab1 });
  assert.equal(detachedCtor.load(HOMEBREW_ROM).code, "invalid_input");
  assert.equal(detachedCtor.getDiagnostics().lastErrorCode, "invalid_input");

  const loadWithDetachedWasm = createNesAdapter();
  assert.equal(loadWithDetachedWasm.load(HOMEBREW_ROM, { wasmBytes: ab1 }).code, "invalid_input");
  assert.equal(loadWithDetachedWasm.getDiagnostics().lastErrorCode, "invalid_input");
});

test("Strict iNES / NES 2.0 validation parity (JS + Zig): sub-bank sizes and 4-screen mirroring", () => {
  // Oracle: PRG must be positive multiple of 16 KiB, CHR 0 or multiple of 8 KiB, flags6 & 0x08 rejected.
  const mod = new WebAssembly.Module(CORE_WASM);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const loadInZig = (rom) => {
    const ptr = ex.nes_get_rom_ptr();
    new Uint8Array(ex.memory.buffer).set(rom, ptr);
    return ex.nes_load_rom(rom.length);
  };

  // Sub-16 KiB PRG (NES 2.0 exp=10, mult=1 -> 1024 bytes)
  const subPrg = new Uint8Array(HOMEBREW_ROM);
  subPrg[7] = 0x08;
  subPrg[9] = 0x0f;
  subPrg[4] = 10 << 2;
  assert.equal(validateNesRom(subPrg).code, "nes2_unsupported_size");
  assert.equal(loadInZig(subPrg), 7);

  // Unaligned PRG (NES 2.0 exp=13, mult=3 -> 24576 bytes, not multiple of 16384)
  const unalignedPrg = new Uint8Array(16 + 24576 + 8192);
  unalignedPrg.set([0x4e, 0x45, 0x53, 0x1a, (13 << 2) | 1, 1, 0, 0x08, 0, 0x0f]);
  assert.equal(validateNesRom(unalignedPrg).code, "nes2_unsupported_size");
  assert.equal(loadInZig(unalignedPrg), 7);

  // Sub-8 KiB CHR (NES 2.0 exp=12, mult=1 -> 4096 bytes)
  const subChr = new Uint8Array(HOMEBREW_ROM);
  subChr[7] = 0x08;
  subChr[9] = 0xf0;
  subChr[5] = 12 << 2;
  assert.equal(validateNesRom(subChr).code, "nes2_unsupported_size");
  assert.equal(loadInZig(subChr), 7);

  // 4-screen mirroring flag (flags6 & 0x08)
  const fourScreen = new Uint8Array(HOMEBREW_ROM);
  fourScreen[6] |= 0x08;
  assert.equal(validateNesRom(fourScreen).code, "unsupported_flags");
  assert.equal(loadInZig(fourScreen), 5);
});

test("Restore integrity: FNV-1a checksum, bounds checks, cross-field sync, and halted error preservation", () => {
  // Oracle: tampered snapshots never mutate live state; checksum & bounds enforced inside core.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: NES_BUTTON.RIGHT | NES_BUTTON.A });
  for (let i = 0; i < 2; i += 1) adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const env = snap.envelope;
  adapter.setInput({ gamepad1: 0 });
  for (let i = 0; i < 3; i += 1) adapter.runFrame();

  const liveHash = sha256Hex(adapter.getFrame().rgba);
  const livePc = adapter.getRegisters().pc;
  const liveSram = adapter.getSram();

  const decodeState = (b64) => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  const encodeState = (u8) => {
    let bin = "";
    for (let i = 0; i < u8.length; i += 0x8000) {
      bin += String.fromCharCode(...u8.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  };

  // Tampered sramBase64
  const badSram = decodeState(env.payload.sramBase64);
  badSram[0] ^= 0xff;
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, sramBase64: encodeState(badSram) } }).code,
    "invalid_state"
  );

  // Tampered stateBase64 (1-byte flip in WRAM -> FNV-1a checksum mismatch!)
  const badState = decodeState(env.payload.stateBase64);
  badState[128] ^= 0x01;
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, stateBase64: encodeState(badState) } }).code,
    "invalid_state"
  );

  // Invalid pad1/pad2 range and mismatch with embedded state
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, pad1: 256 } }).code,
    "invalid_payload"
  );
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, pad2: -1 } }).code,
    "invalid_payload"
  );
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, pad1: "1" } }).code,
    "invalid_payload"
  );
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, pad1: env.payload.pad1 ^ 1 } }).code,
    "invalid_state"
  );

  // Mismatched frameCount
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, frameCount: env.payload.frameCount + 1 } }).code,
    "invalid_state"
  );

  // Live state completely untouched after all rejections
  assert.equal(sha256Hex(adapter.getFrame().rgba), liveHash);
  assert.equal(adapter.getRegisters().pc, livePc);
  assert.deepEqual(adapter.getSram(), liveSram);

  // Direct WASM core checks: checksum mismatch, ppu_addr > 0x3FFF, bool byte > 1
  const mod = new WebAssembly.Module(CORE_WASM);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  new Uint8Array(ex.memory.buffer).set(HOMEBREW_ROM, ex.nes_get_rom_ptr());
  assert.equal(ex.nes_load_rom(HOMEBREW_ROM.length), 0);
  assert.equal(ex.nes_run_frame(60000), 1);
  const statePtr = ex.nes_get_state_ptr();
  const stateLen = ex.nes_save_state();
  assert.ok(stateLen > 0);
  const origState = new Uint8Array(ex.memory.buffer.slice(statePtr, statePtr + stateLen));
  const origPc = ex.nes_get_pc();
  const origErr = ex.nes_get_last_error();

  // Checksum mismatch does not even alter last_error or PC
  const flipped = new Uint8Array(origState);
  flipped[200] ^= 0x55;
  new Uint8Array(ex.memory.buffer).set(flipped, statePtr);
  assert.equal(ex.nes_load_state(stateLen), 11);
  assert.equal(ex.nes_get_pc(), origPc);
  assert.equal(ex.nes_get_last_error(), origErr);

  // Valid checksum but ppu_addr = 0x4000 (> 0x3FFF) rejected
  const badPpuAddr = new Uint8Array(origState);
  badPpuAddr[27] = 0x00;
  badPpuAddr[28] = 0x40;
  writeU32Le(badPpuAddr, 72, fnv1a32WithZeroChecksum(badPpuAddr));
  new Uint8Array(ex.memory.buffer).set(badPpuAddr, statePtr);
  assert.equal(ex.nes_load_state(stateLen), 11);

  // Valid checksum but boolean byte (halted at offset 38) = 2 (> 1) rejected
  const badBool = new Uint8Array(origState);
  badBool[38] = 2;
  writeU32Le(badBool, 72, fnv1a32WithZeroChecksum(badBool));
  new Uint8Array(ex.memory.buffer).set(badBool, statePtr);
  assert.equal(ex.nes_load_state(stateLen), 11);

  // Halted snapshot preserves lastErrorCode === "illegal_opcode"
  const haltRom = makeTestRom({ prgBanks: [Uint8Array.from([0x02])] }); // JAM/illegal opcode
  const haltAdapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(haltAdapter.load(haltRom, { cartId: "nes/halt" }).ok, true);
  const haltRun = haltAdapter.runFrame();
  assert.equal(haltRun.ok, false);
  assert.equal(haltRun.code, "illegal_opcode");
  assert.equal(haltAdapter.getDiagnostics().budgetMisses, 0, "illegal_opcode must not increment budgetMisses");
  const haltSnap = haltAdapter.snapshot();
  assert.equal(haltSnap.ok, true);
  assert.equal(haltAdapter.resetSameRom().ok, true);
  assert.equal(haltAdapter.getDiagnostics().lastErrorCode, null);
  assert.equal(haltAdapter.restore(haltSnap.envelope).ok, true);
  assert.equal(haltAdapter.getDiagnostics().lastErrorCode, "illegal_opcode");
});

test("Fuel budget bounds, step fuel_used consistency, getFrame defensive copy, and required export checks", () => {
  // Oracle: nes_run_frame(0) fails with ERR_FUEL_EXHAUSTED (9); -1 caps safely without hanging.
  const mod = new WebAssembly.Module(CORE_WASM);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  new Uint8Array(ex.memory.buffer).set(HOMEBREW_ROM, ex.nes_get_rom_ptr());
  assert.equal(ex.nes_load_rom(HOMEBREW_ROM.length), 0);

  assert.equal(ex.nes_run_frame(0), 0);
  assert.equal(ex.nes_get_last_error(), 9);
  assert.equal(ex.nes_get_fuel_used(), 0);

  // -1 (0xFFFFFFFF as u32) is capped cleanly to MAX_FUEL_PER_FRAME and runs normally
  assert.equal(ex.nes_run_frame(-1), 1);
  assert.ok(ex.nes_get_fuel_used() > 0 && ex.nes_get_fuel_used() <= 1_000_000);

  // nes_step_instruction resets fuel_used to instruction cycles consistently
  const c1 = ex.nes_step_instruction();
  assert.ok(c1 > 0);
  assert.equal(ex.nes_get_fuel_used(), c1);

  // getFrame().rgba returns a defensive copy so external mutation cannot alias internal buffer
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_ROM).ok, true);
  for (let i = 0; i < 6; i += 1) adapter.runFrame();
  const f1 = adapter.getFrame();
  const origHash = sha256Hex(f1.rgba);
  f1.rgba.fill(0xaa);
  const f2 = adapter.getFrame();
  assert.equal(sha256Hex(f2.rgba), origHash, "mutating returned frame rgba must not corrupt adapter state");

  // instantiateCore rejects missing nes_get_scanline / mapper / battery / nes2 exports and records coreInitError
  for (const missingName of ["nes_get_scanline", "nes_get_mapper", "nes_get_has_battery", "nes_get_is_nes2"]) {
    const stubWasm = makeStubCoreWasm(REQUIRED_CORE_EXPORTS.filter((n) => n !== missingName));
    const stubAdapter = createNesAdapter({ wasmBytes: stubWasm });
    const res = stubAdapter.load(HOMEBREW_ROM);
    assert.equal(res.ok, false);
    assert.equal(res.code, "missing_export");
    assert.match(res.reason, new RegExp(missingName));
    assert.equal(stubAdapter.getDiagnostics().lastErrorCode, "missing_export");
  }
});

// Deterministic xorshift32 PRNG for reproducible property-based tests (PBT).
function makePrng(seed) {
  let x = seed >>> 0;
  return () => {
    x ^= (x << 13) >>> 0;
    x ^= x >>> 17;
    x ^= (x << 5) >>> 0;
    return x >>> 0;
  };
}

function decodeBase64Raw(b64) {
  return Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
}

function encodeBase64Raw(u8) {
  let bin = "";
  for (let i = 0; i < u8.length; i += 0x8000) {
    bin += String.fromCharCode(...u8.subarray(i, i + 0x8000));
  }
  return btoa(bin);
}

const JS_TO_ZIG_ROM_ERR = Object.freeze({
  invalid_magic: 1,
  truncated_rom: 2,
  rom_too_large: 3,
  unsupported_trainer: 4,
  unsupported_flags: 5,
  unsupported_mapper: 6,
  nes2_unsupported_size: 7,
});

function encodeSlebI32(n) {
  const out = [];
  let v = n | 0;
  let more = true;
  while (more) {
    let byte = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (byte & 0x40) === 0) || (v === -1 && (byte & 0x40) !== 0)) {
      more = false;
    } else {
      byte |= 0x80;
    }
    out.push(byte);
  }
  return out;
}

function i32ConstBody(n) {
  return [0, 0x41, ...encodeSlebI32(n), 0x0b];
}

function makeHostileCoreWasm({
  abiBody = i32ConstBody(1),
  abiParams = [],
  abiResults = [0x7f],
  romPtrBody = i32ConstBody(0),
  romCapBody = i32ConstBody(1024 * 1024),
  fbLenBody = i32ConstBody(NES_FB_BYTES),
  sramLenBody = i32ConstBody(NES_SRAM_BYTES),
  stateLenBody = i32ConstBody(266656),
  loadRomBody = i32ConstBody(0),
  runFrameBody = i32ConstBody(0),
  stepBody = i32ConstBody(0),
  saveStateBody = i32ConstBody(0),
  withMutableGlobal = false,
  memMin = 32,
  memMax = 64,
} = {}) {
  const header = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  // Type 0: () -> i32; Type 1: (abiParams) -> (abiResults); Type 2: (i32) -> i32
  const type0 = [0x60, 0, 1, 0x7f];
  const type1 = [0x60, abiParams.length, ...abiParams, abiResults.length, ...abiResults];
  const type2 = [0x60, 1, 0x7f, 1, 0x7f];
  const typeSec = wasmSec(1, [3, ...type0, ...type1, ...type2]);

  // Funcs: 0=default0, 1=abi, 2=romPtr, 3=romCap, 4=fbLen, 5=sramLen, 6=stateLen,
  //        7=loadRom, 8=runFrame, 9=step, 10=saveState
  const funcSec = wasmSec(3, [11, 0, 1, 0, 0, 0, 0, 0, 2, 2, 0, 0]);
  const memSec = wasmSec(5, [1, 0x01, ...encodeLebU32(memMin), ...encodeLebU32(memMax)]);
  const globalSec = withMutableGlobal
    ? wasmSec(6, [1, 0x7f, 0x01, 0x41, 0x00, 0x0b]) // 1 mutable i32 global initialized to 0
    : [];

  const fnIndex = {
    plaza_abi_version: 1,
    nes_get_rom_ptr: 2,
    nes_get_rom_cap: 3,
    nes_get_fb_len: 4,
    nes_get_sram_len: 5,
    nes_get_state_len: 6,
    nes_load_rom: 7,
    nes_run_frame: 8,
    nes_step_instruction: 9,
    nes_save_state: 10,
  };
  const exportPayload = [...encodeLebU32(1 + REQUIRED_CORE_EXPORTS.length)];
  const memName = [...Buffer.from("memory", "utf8")];
  exportPayload.push(...encodeLebU32(memName.length), ...memName, 0x02, 0x00);
  for (const name of REQUIRED_CORE_EXPORTS) {
    const nb = [...Buffer.from(name, "utf8")];
    exportPayload.push(...encodeLebU32(nb.length), ...nb, 0x00, fnIndex[name] ?? 0);
  }
  const exportSec = wasmSec(7, exportPayload);

  const bodies = [
    i32ConstBody(0),
    abiBody,
    romPtrBody,
    romCapBody,
    fbLenBody,
    sramLenBody,
    stateLenBody,
    loadRomBody,
    runFrameBody,
    stepBody,
    saveStateBody,
  ];
  const codePayload = [bodies.length];
  for (const b of bodies) {
    codePayload.push(...encodeLebU32(b.length), ...b);
  }
  const codeSec = wasmSec(10, codePayload);
  return Uint8Array.from([
    ...header,
    ...typeSec,
    ...funcSec,
    ...memSec,
    ...globalSec,
    ...exportSec,
    ...codeSec,
  ]);
}

test("PBT: seeded randomized iNES 1.0 / NES 2.0 ROM validation matches Zig nes_load_rom 100% (600 cases)", () => {
  // Oracle: JS validateNesRom() and Zig nes_load_rom() agree identically on accept/reject and error codes.
  const nextRand = makePrng(0x20261225);
  const mod = new WebAssembly.Module(CORE_WASM);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const romPtr = ex.nes_get_rom_ptr() >>> 0;
  const romCap = ex.nes_get_rom_cap() >>> 0;
  const mem = new Uint8Array(ex.memory.buffer);

  let validCount = 0;
  for (let i = 0; i < 600; i += 1) {
    let rom;
    const mode = i % 3;
    if (mode === 0) {
      // Arbitrary small/medium buffer with random bytes (may or may not have iNES magic)
      const len = nextRand() % 2048;
      rom = new Uint8Array(len);
      for (let j = 0; j < len; j += 1) rom[j] = nextRand() & 0xff;
      if ((nextRand() & 1) === 0 && len >= 4) {
        rom[0] = 0x4e;
        rom[1] = 0x45;
        rom[2] = 0x53;
        rom[3] = 0x1a;
      }
    } else {
      // Structured iNES 1.0 / NES 2.0 header exercising mappers, flags, exp-mult, truncation
      const isNes2 = mode === 2;
      const mappers = [0, 1, 2, 3, 4, 7, 11, 66, 99, 256, 512];
      const mapper = mappers[nextRand() % mappers.length];
      const prgBanks = nextRand() % 5; // 0..4
      const chrBanks = nextRand() % 4; // 0..3
      const exactBody = prgBanks * 16384 + chrBanks * 8192;
      const truncDelta = (nextRand() % 4 === 0) ? -(nextRand() % 512) - 1 : 0;
      const totalLen = Math.max(16, Math.min(romCap, 16 + exactBody + truncDelta));
      rom = new Uint8Array(totalLen);
      rom[0] = 0x4e;
      rom[1] = 0x45;
      rom[2] = 0x53;
      rom[3] = 0x1a;
      rom[4] = prgBanks & 0xff;
      rom[5] = chrBanks & 0xff;
      const extraFlag6 = (nextRand() % 6 === 0) ? (nextRand() & 0x0f) : (nextRand() & 0x03);
      const extraFlag7 = (nextRand() % 6 === 0) ? (nextRand() & 0x03) : 0;
      rom[6] = ((mapper & 0x0f) << 4) | extraFlag6;
      rom[7] = (mapper & 0xf0) | (isNes2 ? 0x08 : 0x00) | extraFlag7;
      if (isNes2) {
        rom[8] = (mapper >> 8) & 0x0f;
        if (nextRand() % 4 === 0) {
          // Exercise NES 2.0 exponent-multiplier encoding on PRG or CHR
          const usePrg = (nextRand() & 1) === 0;
          if (usePrg) {
            rom[9] = 0x0f;
            rom[4] = (((10 + (nextRand() % 14)) & 0x3f) << 2) | (nextRand() & 0x03);
          } else {
            rom[9] = 0xf0;
            rom[5] = (((10 + (nextRand() % 14)) & 0x3f) << 2) | (nextRand() & 0x03);
          }
        }
      }
    }

    const jsRes = validateNesRom(rom);
    assert.equal(typeof jsRes.ok, "boolean");
    mem.set(rom, romPtr);
    const zigRc = ex.nes_load_rom(rom.length) >>> 0;
    if (jsRes.ok) {
      validCount += 1;
      assert.equal(zigRc, 0, `case ${i}: JS accepted ROM but Zig returned rc=${zigRc}`);
    } else {
      const expectedZig = JS_TO_ZIG_ROM_ERR[jsRes.code];
      assert.equal(
        zigRc,
        expectedZig,
        `case ${i}: JS code=${jsRes.code} (expected Zig ${expectedZig}), got Zig rc=${zigRc}`
      );
    }
  }
  assert.ok(validCount >= 50, `PBT must exercise valid cases too, got ${validCount}`);
});

test("PBT: validateNesCoreWasm structural fuzzing (400 random cases + W3C section edge vectors)", () => {
  // Oracle: W3C WASM binary spec §5.5.2 — never throws; fails closed on invalid/malformed binaries.
  const hdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const validMem = wasmSec(5, [1, 0x01, 1, 2]);
  const validType = wasmSec(1, [1, 0x60, 0, 0]);
  const validExport = wasmSec(7, [0]);

  // Explicit structural edge vectors
  assert.equal(validateNesCoreWasm(Uint8Array.from(hdr)).code, "missing_memory_section");
  assert.equal(validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(5, [0])])).code, "missing_memory_section");
  assert.equal(validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(5, [1, 0x01, 0, 0])])).code, "missing_memory_section");
  // Zero-length & truncated custom sections
  assert.equal(validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(0, []), ...validMem])).code, "malformed_section");
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(0, [5, 0x61, 0x62]), ...validMem])).code,
    "malformed_section"
  );
  // Valid custom section (empty or named) allowed before/after Memory
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(0, [0]), ...validMem, ...wasmSec(0, [1, 0x61])])).ok,
    true
  );
  // Duplicate non-memory sections
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...validType, ...validType, ...validMem])).code,
    "duplicate_section"
  );
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(2, [0]), ...wasmSec(2, [0]), ...validMem])).code,
    "duplicate_section"
  );
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...validMem, ...validExport, ...validExport])).code,
    "duplicate_section"
  );
  // Out-of-order sections (Export before Type, Code before DataCount)
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...validExport, ...validType, ...validMem])).code,
    "out_of_order_section"
  );
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...validMem, ...wasmSec(10, [0]), ...wasmSec(12, [0])])).code,
    "out_of_order_section"
  );
  // Canonical W3C bulk-memory order: DataCount (12) before Code (10) is accepted
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...validMem, ...wasmSec(12, [0]), ...wasmSec(10, [0])])).ok,
    true
  );
  // Trailing garbage bytes inside Import (2) and Memory (5) sections
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(2, [0, 0x99]), ...validMem])).code,
    "malformed_section"
  );
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(5, [1, 0x01, 1, 2, 0x99])])).code,
    "malformed_section"
  );
  // Memory exceeding 4 MiB cap (65 pages = 4.0625 MiB) rejected
  assert.equal(
    validateNesCoreWasm(Uint8Array.from([...hdr, ...wasmSec(5, [1, 0x01, 1, 65])])).code,
    "memory_too_large"
  );

  // 400 seeded random / mutated WASM buffers
  const nextRand = makePrng(0x5eedcafe);
  for (let i = 0; i < 400; i += 1) {
    const len = nextRand() % 96;
    const buf = new Uint8Array(len);
    for (let j = 0; j < len; j += 1) buf[j] = nextRand() & 0xff;
    if (i % 2 === 0 && len >= 8) {
      buf.set(hdr, 0);
    }
    const res = validateNesCoreWasm(buf);
    assert.equal(typeof res.ok, "boolean");
    if (res.ok) {
      assert.ok(res.maxPages > 0 && res.maxPages * 65536 <= NES_MAX_MEMORY_BYTES);
    }
  }
});

test("PBT: snapshot corruption, canonical RFC 4648 Base64, and re-checksummed state bounds (60+ cases)", () => {
  // Oracle: non-canonical Base64, bit flips, and out-of-bounds re-checksummed state headers fail atomically.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: NES_BUTTON.RIGHT | NES_BUTTON.A });
  for (let i = 0; i < 3; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: 0 });
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const env = snap.envelope;

  // Diverge live state so any accidental mutation is immediately detectable
  adapter.setInput({ gamepad1: NES_BUTTON.DOWN | NES_BUTTON.START });
  for (let i = 0; i < 4; i += 1) adapter.runFrame();
  adapter.setInput({ gamepad1: 0 });
  const liveRgbaHash = sha256Hex(adapter.getFrame().rgba);
  const liveSram = adapter.getSram();
  const liveRegs = adapter.getRegisters();
  const liveFc = adapter.getDiagnostics().frameCount;

  const assertLiveUntouched = (label) => {
    assert.equal(sha256Hex(adapter.getFrame().rgba), liveRgbaHash, `${label}: RGBA mutated`);
    assert.deepEqual(adapter.getSram(), liveSram, `${label}: SRAM mutated`);
    assert.equal(adapter.getRegisters().pc, liveRegs.pc, `${label}: PC mutated`);
    assert.equal(adapter.getDiagnostics().frameCount, liveFc, `${label}: frameCount mutated`);
  };

  // Canonical RFC 4648 Base64 rejections (stateBase64 ends with '==', sramBase64 ends with '=')
  const sb64 = env.payload.stateBase64;
  const sramB64 = env.payload.sramBase64;
  assert.equal(sb64.endsWith("=="), true);
  assert.equal(sramB64.endsWith("=") && !sramB64.endsWith("=="), true);

  // Flip low unused padding bit in stateBase64 (char before '==') and sramBase64 (char before '=')
  const B64_ALPHA = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const bumpPadChar = (s, suffixLen) => {
    const idx = s.length - suffixLen - 1;
    const val = B64_ALPHA.indexOf(s[idx]);
    return s.slice(0, idx) + B64_ALPHA[val ^ 1] + s.slice(idx + 1);
  };
  const nonCanonicalCases = [
    ["state_leading_space", { stateBase64: ` ${sb64}` }],
    ["state_embedded_newline", { stateBase64: `${sb64.slice(0, 100)}\n${sb64.slice(100)}` }],
    ["state_inline_space_same_len", { stateBase64: `${sb64.slice(0, 100)} ${sb64.slice(101)}` }],
    ["state_unpadded", { stateBase64: sb64.replace(/=+$/, "") }],
    ["state_nonzero_pad_bit", { stateBase64: bumpPadChar(sb64, 2) }],
    ["sram_embedded_tab_crlf", { sramBase64: `${sramB64.slice(0, 50)}\t\r\n${sramB64.slice(50)}` }],
    ["sram_unpadded", { sramBase64: sramB64.replace(/=+$/, "") }],
    ["sram_nonzero_pad_bit", { sramBase64: bumpPadChar(sramB64, 1) }],
    ["oversized_1mib_whitespace_dos", { stateBase64: `${" ".repeat(1024 * 1024)}${sb64}` }],
  ];
  for (const [label, patch] of nonCanonicalCases) {
    const r = adapter.restore({ ...env, payload: { ...env.payload, ...patch } });
    assert.equal(r.ok, false, `expected rejection for ${label}`);
    if (label === "oversized_1mib_whitespace_dos") {
      assert.equal(r.code, "invalid_payload_size");
    }
    assertLiveUntouched(label);
  }

  // Seeded 60 random single-byte flips across stateBase64 and sramBase64
  const nextRand = makePrng(0xbad57a7e);
  const origState = decodeBase64Raw(sb64);
  const origSram = decodeBase64Raw(sramB64);
  for (let i = 0; i < 60; i += 1) {
    if (i % 3 === 0) {
      const mSram = new Uint8Array(origSram);
      mSram[nextRand() % mSram.length] ^= 1 << (nextRand() % 8);
      const r = adapter.restore({ ...env, payload: { ...env.payload, sramBase64: encodeBase64Raw(mSram) } });
      assert.equal(r.ok, false, `sram flip ${i} must reject`);
    } else {
      const mState = new Uint8Array(origState);
      mState[nextRand() % mState.length] ^= 1 << (nextRand() % 8);
      const r = adapter.restore({ ...env, payload: { ...env.payload, stateBase64: encodeBase64Raw(mState) } });
      assert.equal(r.ok, false, `state flip ${i} must reject`);
    }
  }
  assertLiveUntouched("60_random_flips");

  // Re-checksummed crafted raw state headers with out-of-bounds fields must all reject atomically
  const craftAndRestore = (mutate) => {
    const buf = new Uint8Array(origState);
    mutate(buf);
    writeU32Le(buf, 72, fnv1a32WithZeroChecksum(buf));
    return adapter.restore({
      ...env,
      payload: { ...env.payload, stateBase64: encodeBase64Raw(buf) },
    });
  };
  assert.equal(craftAndRestore((b) => writeU32Le(b, 48, 515)).code, "invalid_state", "stall_cycles > 514");
  assert.equal(craftAndRestore((b) => writeU32Le(b, 48, 0xffffffff)).code, "invalid_state", "stall_cycles = u32::MAX");
  assert.equal(craftAndRestore((b) => writeU32Le(b, 64, 1_000_001)).code, "invalid_state", "fuel_used > MAX_FUEL_PER_FRAME");
  assert.equal(craftAndRestore((b) => writeU32Le(b, 68, 13)).code, "invalid_state", "last_error > ERR_INVALID_ARG");
  assert.equal(craftAndRestore((b) => writeU32Le(b, 68, 0xdeadbeef)).code, "invalid_state", "last_error = 0xdeadbeef");
  assert.equal(craftAndRestore((b) => { b[19] = 1; }).code, "invalid_state", "prg_bank != 0 on NROM");
  assert.equal(craftAndRestore((b) => { b[20] = 1; }).code, "invalid_state", "chr_bank != 0 on NROM");
  assert.equal(craftAndRestore((b) => { b[76] = 1; }).code, "invalid_state", "reserved header byte 76 non-zero");
  assert.equal(craftAndRestore((b) => { b[127] = 0xff; }).code, "invalid_state", "reserved header byte 127 non-zero");
  assertLiveUntouched("rechecksummed_oob_headers");

  // Mapper 2 (UxROM) & Mapper 3 (CNROM) bank bounds in nes_load_state
  const uxrom = makeTestRom({ prgBanks: [new Uint8Array(16384).fill(0xea), new Uint8Array(16384).fill(0xea)], mapper: 2 });
  const adM2 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adM2.load(uxrom).ok, true);
  const m2Snap = adM2.snapshot().envelope;
  const m2Buf = decodeBase64Raw(m2Snap.payload.stateBase64);
  m2Buf[19] = 2; // out of range (num_prg_16k === 2 -> valid 0..1)
  writeU32Le(m2Buf, 72, fnv1a32WithZeroChecksum(m2Buf));
  assert.equal(adM2.restore({ ...m2Snap, payload: { ...m2Snap.payload, stateBase64: encodeBase64Raw(m2Buf) } }).code, "invalid_state");
  m2Buf[19] = 1; // valid UxROM bank 1
  writeU32Le(m2Buf, 72, fnv1a32WithZeroChecksum(m2Buf));
  assert.equal(adM2.restore({ ...m2Snap, payload: { ...m2Snap.payload, stateBase64: encodeBase64Raw(m2Buf) } }).ok, true);

  const cnrom = makeTestRom({ chrBanks: [new Uint8Array(8192), new Uint8Array(8192)], mapper: 3 });
  const adM3 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adM3.load(cnrom).ok, true);
  const m3Snap = adM3.snapshot().envelope;
  const m3Buf = decodeBase64Raw(m3Snap.payload.stateBase64);
  m3Buf[20] = 2; // out of range (num_chr_8k === 2 -> valid 0..1)
  writeU32Le(m3Buf, 72, fnv1a32WithZeroChecksum(m3Buf));
  assert.equal(adM3.restore({ ...m3Snap, payload: { ...m3Snap.payload, stateBase64: encodeBase64Raw(m3Buf) } }).code, "invalid_state");
});

test("Determinism oracle: 60-frame cross-instance parity, resetSameRom key-clear parity, and step vs runFrame parity", () => {
  // Oracle: identical scripted inputs produce bit-for-bit identical RGBA, SRAM, snapshots, registers, and cycles.
  const runScript = (adapter) => {
    const checkpoints = [];
    for (let f = 1; f <= 60; f += 1) {
      let mask = 0;
      if (f >= 6 && f < 20) mask |= NES_BUTTON.RIGHT;
      if (f >= 15 && f < 30) mask |= NES_BUTTON.DOWN | NES_BUTTON.A;
      if (f >= 30 && f < 45) mask |= NES_BUTTON.LEFT | NES_BUTTON.START;
      if (f >= 45 && f < 55) mask |= NES_BUTTON.UP | NES_BUTTON.B;
      adapter.setInput({ gamepad1: mask });
      const res = adapter.runFrame();
      assert.equal(res.ok, true);
      if (f === 10 || f === 30 || f === 60) {
        checkpoints.push({
          frame: f,
          rgbaSha: sha256Hex(adapter.getFrame().rgba),
          sramSha: sha256Hex(adapter.getSram()),
          snap: adapter.snapshot().envelope,
          regs: adapter.getRegisters(),
          cycles: adapter.getDiagnostics().cycles,
        });
      }
    }
    return checkpoints;
  };

  const a = createNesAdapter({ wasmBytes: CORE_WASM });
  const b = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(a.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  assert.equal(b.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  const runA = runScript(a);
  const runB = runScript(b);
  assert.deepEqual(runA, runB);

  // resetSameRom({ preserveSram: false }) with keys still held must match fresh load() bit-for-bit
  a.keyDown("ArrowRight");
  a.keyDown("z");
  assert.equal(a.resetSameRom({ preserveSram: false }).ok, true);
  const runAfterReset = runScript(a);
  assert.deepEqual(runAfterReset, runB);

  // step() loop vs runFrame() parity over 8 frames of homebrew.nes
  const sFrame = createNesAdapter({ wasmBytes: CORE_WASM });
  const sStep = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(sFrame.load(HOMEBREW_ROM).ok, true);
  assert.equal(sStep.load(HOMEBREW_ROM).ok, true);
  for (let f = 1; f <= 8; f += 1) {
    const mask = f >= 5 ? NES_BUTTON.RIGHT | NES_BUTTON.A : 0;
    sFrame.setInput({ gamepad1: mask });
    sStep.setInput({ gamepad1: mask });
    const fr = sFrame.runFrame();
    assert.equal(fr.ok, true);
    let stepCycles = 0;
    while (sStep.getDiagnostics().frameCount < f) {
      const sr = sStep.step();
      assert.equal(sr.ok, true);
      stepCycles += sr.cycles;
    }
    assert.equal(stepCycles, fr.fuelUsed, `frame ${f}: step cycle sum must equal runFrame fuelUsed`);
    assert.deepEqual(sStep.getRegisters(), sFrame.getRegisters(), `frame ${f}: registers must match`);
    assert.deepEqual(sStep.getSram(), sFrame.getSram(), `frame ${f}: SRAM must match`);
    assert.equal(sha256Hex(sStep.getFrame().rgba), sha256Hex(sFrame.getFrame().rgba), `frame ${f}: RGBA must match`);
  }
});

test("R2 regressions: strict fuel bound, zero frameCount contradiction, halted runFrame, step error clear, mapErrCode(0)", () => {
  // Oracle: fuelUsed <= budget strictly; frameCount never increments on ok:false; step clears stale last_error.
  // 1. BRK (7 cycles) with maxFuelPerFrame = 5 must stop BEFORE executing BRK with fuelUsed <= 5
  const brkRom = makeTestRom({ prgBanks: [Uint8Array.from([0x00])] }); // BRK at $C000
  const adBrk = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 5 });
  assert.equal(adBrk.load(brkRom).ok, true);
  const rBrk = adBrk.runFrame();
  assert.equal(rBrk.ok, false);
  assert.equal(rBrk.code, "fuel_exhausted");
  assert.ok(rBrk.fuelUsed <= 5, `expected fuelUsed <= 5, got ${rBrk.fuelUsed}`);
  assert.equal(adBrk.getRegisters().pc, 0xc000, "BRK must not execute when remaining fuel < 7");

  // 2. JMP $C000 (3 cycles) with budget 29780: must NOT overshoot 29780 and must NOT increment frameCount
  const jmpRom = makeTestRom({ prgBanks: [Uint8Array.from([0x4c, 0x00, 0xc0])] });
  const adJmp = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 29780 });
  assert.equal(adJmp.load(jmpRom).ok, true);
  const r29780 = adJmp.runFrame();
  assert.equal(r29780.ok, false);
  assert.equal(r29780.ran, false);
  assert.equal(r29780.code, "fuel_exhausted");
  assert.equal(r29780.frameCount, 0, "frameCount must remain 0 when runFrame returns ok:false");
  assert.equal(r29780.fuelUsed, 29778, "fuelUsed must strictly obey <= 29780");

  // With exact 29781 cycles (9927 * 3 = 89343 dots >= 89342 dots/frame), frame completes cleanly with ok:true!
  const adJmpExact = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 29781 });
  assert.equal(adJmpExact.load(jmpRom).ok, true);
  const r29781 = adJmpExact.runFrame();
  assert.equal(r29781.ok, true);
  assert.equal(r29781.ran, true);
  assert.equal(r29781.frameCount, 1);
  assert.equal(r29781.fuelUsed, 29781);

  // 3. Page-cross branch (4 cycles) with budget 3 must stop before branching
  // Place BNE -126 at $C000 -> target $BF84 (crosses $C0 -> $BF page -> 4 cycles when Z=0)
  const branchRom = makeTestRom({ prgBanks: [Uint8Array.from([0xd0, 0x82])] }); // BNE -126 (Z=0 at reset!)
  const adBr = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 3 });
  assert.equal(adBr.load(branchRom).ok, true);
  const rBr = adBr.runFrame();
  assert.equal(rBr.ok, false);
  assert.equal(rBr.code, "fuel_exhausted");
  assert.equal(rBr.fuelUsed, 0);
  assert.equal(adBr.getRegisters().pc, 0xc000);

  // 4. Already-halted runFrame() clears fuelUsed to 0 and frameDirty to false
  const nopThenJam = new Uint8Array(241).fill(0xea);
  nopThenJam[240] = 0x02; // 240 NOPs (480 cycles, renders scanlines 0..3 -> frameDirty=true), then illegal 0x02
  const adHalt = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adHalt.load(makeTestRom({ prgBanks: [nopThenJam] })).ok, true);
  const h1 = adHalt.runFrame();
  assert.equal(h1.ok, false);
  assert.equal(h1.code, "illegal_opcode");
  assert.equal(h1.halted, true);
  assert.equal(h1.fuelUsed, 480);
  assert.equal(h1.frameDirty, true);
  const h2 = adHalt.runFrame();
  assert.equal(h2.ok, false);
  assert.equal(h2.code, "illegal_opcode");
  assert.equal(h2.halted, true);
  assert.equal(h2.fuelUsed, 0, "already-halted runFrame must report fuelUsed === 0");
  assert.equal(h2.frameDirty, false, "already-halted runFrame must report frameDirty === false");

  // 5. fuel_exhausted -> step() -> snapshot() -> restore() must NOT resurrect fuel_exhausted
  const adStepClear = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 100 });
  assert.equal(adStepClear.load(HOMEBREW_ROM).ok, true);
  assert.equal(adStepClear.runFrame().code, "fuel_exhausted");
  assert.equal(adStepClear.step().ok, true);
  assert.equal(adStepClear.getDiagnostics().lastErrorCode, null);
  const snapCleared = adStepClear.snapshot();
  assert.equal(snapCleared.ok, true);
  assert.equal(adStepClear.restore(snapCleared.envelope).ok, true);
  assert.equal(adStepClear.getDiagnostics().lastErrorCode, null);

  // 6. mapErrCode(0) -> null so halted state with last_error=0 reports "halted", NOT "core_error_0"
  const adZeroErr = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adZeroErr.load(HOMEBREW_ROM).ok, true);
  const zEnv = adZeroErr.snapshot().envelope;
  const zBuf = decodeBase64Raw(zEnv.payload.stateBase64);
  zBuf[38] = 1; // halted = true
  writeU32Le(zBuf, 68, 0); // last_error = ERR_NONE (0)
  writeU32Le(zBuf, 72, fnv1a32WithZeroChecksum(zBuf));
  assert.equal(
    adZeroErr.restore({ ...zEnv, payload: { ...zEnv.payload, stateBase64: encodeBase64Raw(zBuf) } }).ok,
    true
  );
  assert.equal(adZeroErr.getDiagnostics().lastErrorCode, "halted");
  assert.equal(adZeroErr.runFrame().code, "halted");
  assert.equal(adZeroErr.step().code, "halted");
});

test("R2 regressions: unsigned u32 (0x80000000), u64 cycle wrap, TOCTOU restore, null options, and Contract #3 meta checks", () => {
  // Oracle: u32 exports stay unsigned via >>> 0; u64 total_cycles wraps; restore uses frozen check.value; null meta safe.
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 4; i += 1) adapter.runFrame();
  const baseEnv = adapter.snapshot().envelope;
  const highBuf = decodeBase64Raw(baseEnv.payload.stateBase64);
  // Set total_cycles = 0xFFFFFFFFFFFFFFFF (u64::MAX) and frame_count = 0x80000000
  writeU32Le(highBuf, 40, 0xffffffff);
  writeU32Le(highBuf, 44, 0xffffffff);
  writeU32Le(highBuf, 60, 0x80000000);
  writeU32Le(highBuf, 72, fnv1a32WithZeroChecksum(highBuf));
  const highEnv = {
    ...baseEnv,
    payload: {
      ...baseEnv.payload,
      stateBase64: encodeBase64Raw(highBuf),
      frameCount: 0x80000000,
    },
  };
  const rHigh = adapter.restore(highEnv);
  assert.equal(rHigh.ok, true, rHigh.reason);
  assert.equal(adapter.getDiagnostics().frameCount, 0x80000000);
  assert.equal(adapter.getDiagnostics().cycles, 0xffffffff);
  assert.equal(adapter.getRegisters().cycles, 0xffffffff);
  const reSnap = adapter.snapshot();
  assert.equal(reSnap.ok, true);
  assert.equal(reSnap.envelope.payload.frameCount, 0x80000000);
  // Stepping wraps total_cycles cleanly without trapping
  const stepWrapped = adapter.step();
  assert.equal(stepWrapped.ok, true);
  assert.ok(stepWrapped.totalCycles >= 0 && stepWrapped.totalCycles < 16);

  // TOCTOU getter attack on restore(): mutating pad1 & throwing paused getter after validateSaveEnvelope
  let pad1Reads = 0;
  let pausedReads = 0;
  const evilPayload = {
    stateBase64: baseEnv.payload.stateBase64,
    sramBase64: baseEnv.payload.sramBase64,
    pad2: baseEnv.payload.pad2,
    frameCount: baseEnv.payload.frameCount,
    get pad1() {
      pad1Reads += 1;
      return pad1Reads > 2 ? 0xff : baseEnv.payload.pad1;
    },
    get paused() {
      pausedReads += 1;
      if (pausedReads > 2) throw new Error("TOCTOU bomb");
      return baseEnv.payload.paused;
    },
  };
  const evilEnv = { ...baseEnv, payload: evilPayload };
  const rToctou = adapter.restore(evilEnv);
  assert.equal(rToctou.ok, true, "restore must read exclusively from frozen check.value");
  assert.equal(adapter.snapshot().envelope.payload.pad1, baseEnv.payload.pad1);

  // Null / non-object options safety across all entry points
  assert.equal(validateNesRom(HOMEBREW_ROM, null).ok, true);
  assert.equal(validateNesCoreWasm(CORE_WASM, null).ok, true);
  const nullCtor = createNesAdapter(null);
  assert.equal(nullCtor.describe().systemId, "nes");
  const cartB = makeTestRom({ prgBanks: [Uint8Array.from([0x4c, 0x00, 0xc0])], mapper: 2 });
  assert.equal(adapter.load(cartB, null).ok, true, "load(cartB, null) must succeed cleanly");
  assert.equal(adapter.getDiagnostics().guestHash, sha256Hex(cartB));
  assert.equal(adapter.resetSameRom(null).ok, true);

  // Contract #3 meta.profileId & meta.expectedSha256 checks (non-destructive on mismatch)
  const liveSha = adapter.getDiagnostics().guestHash;
  assert.equal(adapter.validate(HOMEBREW_ROM, { profileId: "wrong-profile" }).code, "profile_mismatch");
  assert.equal(adapter.load(HOMEBREW_ROM, { profileId: "wrong-profile" }).code, "profile_mismatch");
  assert.equal(adapter.getDiagnostics().guestHash, liveSha, "profile_mismatch must not clobber live cart");

  assert.equal(adapter.validate(HOMEBREW_ROM, { expectedSha256: "0".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.load(HOMEBREW_ROM, { expectedSha256: "0".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.getDiagnostics().guestHash, liveSha, "digest_mismatch must not clobber live cart");

  const hbShaUpper = sha256Hex(HOMEBREW_ROM).toUpperCase();
  assert.equal(adapter.validate(HOMEBREW_ROM, { expectedSha256: hbShaUpper }).ok, true);
  assert.equal(adapter.load(HOMEBREW_ROM, { expectedSha256: hbShaUpper, profileId: "ntsc-nrom-homebrew" }).ok, true);
});

test("R2 regressions: atomic core replacement, hostile WASM catching, eject hygiene, descriptor clamping, nes.toml 4 MiB parity, prototype keys", () => {
  // Oracle: Contract #3 isolation, nes.toml parity, zero uncaught exceptions from hostile WASM cores.
  // 1. eject() clears load-scoped core so subsequent load() without wasmBytes fails closed
  const noCtor = createNesAdapter();
  assert.equal(noCtor.load(HOMEBREW_ROM, { wasmBytes: CORE_WASM }).ok, true);
  noCtor.eject();
  assert.equal(noCtor.getDiagnostics().memBytes, 0);
  assert.equal(noCtor.load(HOMEBREW_ROM).code, "missing_core_wasm");

  // 2. Replacement load(..., { wasmBytes: badStub }) leaves already-loaded cartridge intact
  const live = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(live.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) live.runFrame();
  const liveRgbaHash = sha256Hex(live.getFrame().rgba);
  const badStub = makeStubCoreWasm([]); // passes validateNesCoreWasm, missing all nes_* exports
  const badReplace = live.load(HOMEBREW_ROM, { wasmBytes: badStub });
  assert.equal(badReplace.ok, false);
  assert.equal(badReplace.code, "missing_export");
  assert.equal(sha256Hex(live.getFrame().rgba), liveRgbaHash, "failed wasmBytes replacement must preserve live cart");
  assert.equal(live.runFrame().ok, true);

  // 3. Hostile WASM cores fail closed cleanly (never throw uncaught WebAssembly.RuntimeError/TypeError/RangeError)
  const trapAbiWasm = makeHostileCoreWasm({ abiBody: [0, 0x00, 0x0b] }); // unreachable
  assert.equal(createNesAdapter({ wasmBytes: trapAbiWasm }).load(HOMEBREW_ROM).code, "wasm_abi_error");

  const i64ParamAbiWasm = makeHostileCoreWasm({ abiParams: [0x7e], abiBody: [0, 0x41, 0x01, 0x0b] });
  assert.equal(createNesAdapter({ wasmBytes: i64ParamAbiWasm }).load(HOMEBREW_ROM).code, "wasm_abi_error");

  const i64RetAbiWasm = makeHostileCoreWasm({ abiResults: [0x7e], abiBody: [0, 0x42, 0x01, 0x0b] });
  assert.equal(createNesAdapter({ wasmBytes: i64RetAbiWasm }).load(HOMEBREW_ROM).code, "wasm_abi_error");

  const oobRomPtrWasm = makeHostileCoreWasm({ romPtrBody: i32ConstBody(99_999_999) });
  assert.equal(createNesAdapter({ wasmBytes: oobRomPtrWasm }).load(HOMEBREW_ROM).code, "wasm_memory_bounds_error");

  const trapLoadRomWasm = makeHostileCoreWasm({ loadRomBody: [0, 0x00, 0x0b] }); // unreachable in nes_load_rom
  assert.equal(createNesAdapter({ wasmBytes: trapLoadRomWasm }).load(HOMEBREW_ROM).code, "wasm_runtime_error");

  // Exact peekNextStepCycles() === execOneInstruction() oracle across all 256 opcodes (with page-cross X/Y/ZP setup)
  const setupBytes = [
    0xa2, 0x80,       // LDX #$80 (2)
    0xa0, 0x80,       // LDY #$80 (2)
    0xa9, 0xff,       // LDA #$FF (2)
    0x85, 0x10,       // STA $10  (3)
    0xa9, 0x80,       // LDA #$80 (2)
    0x85, 0x11,       // STA $11  (3) -> ($10),Y base = $80FF, +Y($80) crosses page!
  ]; // 6 instructions, 14 cycles total; next PC = $C00C
  const adOpStep = createNesAdapter({ wasmBytes: CORE_WASM });
  for (let op = 0; op < 256; op += 1) {
    const operand1 = (op & 0x1f) === 0x11 ? 0x10 : 0xff; // ($10),Y uses ZP $10; others use $FF/$80FF
    const prog = Uint8Array.from([...setupBytes, op, operand1, 0x80, 0x02]);
    const rom = makeTestRom({ prgBanks: [prog] });
    assert.equal(adOpStep.load(rom).ok, true);
    for (let s = 0; s < 6; s += 1) assert.equal(adOpStep.step().ok, true);
    const pcBefore = adOpStep.getRegisters().pc;
    const stepRes = adOpStep.step();
    const expectedCyc = stepRes.ok ? stepRes.cycles : 0;
    if (expectedCyc > 0) {
      // Exact budget 14 + expectedCyc - 1 must stop BEFORE op (fuelUsed === 14, pc === pcBefore)
      const adUnder = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 14 + expectedCyc - 1 });
      assert.equal(adUnder.load(rom).ok, true);
      const rUnder = adUnder.runFrame();
      assert.equal(rUnder.ok, false);
      assert.equal(rUnder.code, "fuel_exhausted");
      assert.equal(rUnder.fuelUsed, 14, `op 0x${op.toString(16)}: expected fuelUsed=14 under budget, got ${rUnder.fuelUsed}`);
      assert.equal(adUnder.getRegisters().pc, pcBefore, `op 0x${op.toString(16)}: must not execute under budget`);

      // Exact budget 14 + expectedCyc must execute op cleanly with fuelUsed === 14 + expectedCyc
      const adExact = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 14 + expectedCyc });
      assert.equal(adExact.load(rom).ok, true);
      const rExact = adExact.runFrame();
      assert.equal(rExact.ok, false);
      assert.equal(rExact.fuelUsed, 14 + expectedCyc, `op 0x${op.toString(16)}: expected exact fuelUsed=${14 + expectedCyc}, got ${rExact.fuelUsed}`);
    }
  }

  // 4. budgetMisses & timings reset cleanly on eject() and on fresh load()
  const tight = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 100 });
  assert.equal(tight.load(HOMEBREW_ROM).ok, true);
  assert.equal(tight.runFrame().code, "fuel_exhausted");
  assert.equal(tight.getDiagnostics().budgetMisses, 1);
  assert.equal(tight.load(HOMEBREW_ROM).ok, true);
  assert.equal(tight.getDiagnostics().budgetMisses, 0, "fresh load() must reset budgetMisses");
  assert.equal(tight.runFrame().code, "fuel_exhausted");
  assert.equal(tight.getDiagnostics().budgetMisses, 1);
  tight.eject();
  assert.equal(tight.getDiagnostics().budgetMisses, 0, "eject() must reset budgetMisses");
  assert.equal(tight.getDiagnostics().loadMs, 0);
  assert.equal(tight.getDiagnostics().frameMs, 0);

  // 5. Direct WASM nes_eject() zeroes rom_buf & state_buf; failed replacement nes_load_rom preserves last_error
  const mod = new WebAssembly.Module(CORE_WASM);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const mem = new Uint8Array(ex.memory.buffer);
  const romPtr = ex.nes_get_rom_ptr() >>> 0;
  const statePtr = ex.nes_get_state_ptr() >>> 0;
  mem.set(HOMEBREW_ROM, romPtr);
  assert.equal(ex.nes_load_rom(HOMEBREW_ROM.length) >>> 0, 0);
  assert.ok((ex.nes_save_state() >>> 0) > 0);
  assert.equal(mem[romPtr], 0x4e);
  assert.equal(mem[statePtr], 0x4e);
  // Failed replacement load while already loaded must not clobber last_error (currently 0)
  assert.equal(ex.nes_load_rom(10) >>> 0, 2); // ERR_TRUNCATED_ROM
  assert.equal(ex.nes_get_last_error() >>> 0, 0);
  ex.nes_eject();
  assert.equal(mem[romPtr], 0, "nes_eject must zero rom_buf");
  assert.equal(mem[statePtr], 0, "nes_eject must zero state_buf");

  // 6. Descriptor clamping (2**32 fuel, 2 MiB ROM, 16 MiB memory) & nes.toml 4 MiB exact parity
  const nesToml = fs.readFileSync(
    path.resolve(HERE, "../../../id/platforms/fantasy-console/nes.toml"),
    "utf8"
  );
  const m = nesToml.match(/max_linear_memory_bytes\s*=\s*(\d+)/);
  assert.ok(m, "nes.toml must declare max_linear_memory_bytes");
  assert.equal(Number(m[1]), NES_MAX_MEMORY_BYTES);
  assert.equal(NES_SYSTEM_DESCRIPTOR.limits.maxMemoryBytes, 4 * 1024 * 1024);

  const clamped = createNesAdapter({
    wasmBytes: CORE_WASM,
    maxFuelPerFrame: 2 ** 32,
    maxRomBytes: 2 * 1024 * 1024,
    maxMemoryBytes: 16 * 1024 * 1024,
  });
  assert.equal(clamped.describe().limits.maxFuelPerFrame, NES_MAX_FUEL_PER_FRAME);
  assert.equal(clamped.describe().limits.maxRomBytes, NES_MAX_ROM_BYTES);
  assert.equal(clamped.describe().limits.maxMemoryBytes, NES_MAX_MEMORY_BYTES);
  assert.equal(clamped.load(HOMEBREW_ROM).ok, true);
  assert.equal(clamped.runFrame().ok, true, "clamped 2**32 fuel must not wrap to 0 in WASM u32");

  // 7. Prototype-chain keys rejected by keyDown/keyUp; setInput ignores non-finite numbers
  for (const protoKey of ["toString", "constructor", "valueOf", "__proto__", "hasOwnProperty"]) {
    assert.equal(clamped.keyDown(protoKey), false, `keyDown(${protoKey}) must be false`);
    assert.equal(clamped.keyUp(protoKey), false, `keyUp(${protoKey}) must be false`);
  }
  clamped.setInput({ gamepad1: NES_BUTTON.A });
  clamped.setInput({ gamepad1: Number.NaN, gamepad2: Number.POSITIVE_INFINITY });
  assert.equal(clamped.snapshot().envelope.payload.pad1, NES_BUTTON.A, "NaN must not zero pad1");
});

test("R3 regressions: Proxy/getter SHA-256 TOCTOU, multi-read NaN bypass, null-proto meta, atomic fb staging/traps, live lastErrorCode, step frame_dirty, custom section UTF-8", () => {
  // Oracle: Contract #3 isolation, W3C WASM UTF-8 custom names, single-snapshot TOCTOU immunity,
  //         and exact nes_step_instruction frame_dirty semantics.

  // 1. Proxy over Uint8Array / ArrayBuffer rejected without invoking traps; meta.expectedSha256 getter cannot swap ROM bytes
  let proxyTrapHit = false;
  const romProxy = new Proxy(HOMEBREW_ROM, {
    get(target, prop, receiver) {
      proxyTrapHit = true;
      return Reflect.get(target, prop, receiver);
    },
  });
  const wasmProxy = new Proxy(CORE_WASM, {
    get(target, prop, receiver) {
      proxyTrapHit = true;
      return Reflect.get(target, prop, receiver);
    },
  });
  const abProxy = new Proxy(HOMEBREW_ROM.buffer, {
    get(target, prop, receiver) {
      proxyTrapHit = true;
      return Reflect.get(target, prop, receiver);
    },
  });
  assert.equal(validateNesRom(romProxy).code, "invalid_input");
  assert.equal(validateNesRom(abProxy).code, "invalid_input");
  assert.equal(validateNesCoreWasm(wasmProxy).code, "invalid_input");
  assert.equal(createNesAdapter({ wasmBytes: CORE_WASM }).load(romProxy).code, "invalid_input");
  assert.equal(createNesAdapter({ wasmBytes: wasmProxy }).load(HOMEBREW_ROM).code, "invalid_input");
  assert.equal(proxyTrapHit, false, "intrinsic internal-slot check must reject Proxy without triggering traps");

  // Getter mutating caller rom buffer during load() cannot swap executed 6502 code
  const hbSha = sha256Hex(HOMEBREW_ROM);
  const mutableRom = new Uint8Array(HOMEBREW_ROM);
  const adToctou = createNesAdapter({ wasmBytes: CORE_WASM });
  let mutated = false;
  const swapRes = adToctou.load(mutableRom, {
    cartId: "nes/homebrew",
    get expectedSha256() {
      if (!mutated) {
        mutated = true;
        // Overwrite caller buffer with attacker code: LDA #$42; STA $6000; JMP $C005
        mutableRom.set([0xa9, 0x42, 0x8d, 0x00, 0x60, 0x4c, 0x05, 0xc0], 16);
        mutableRom[16 + 0x3ffc] = 0x00;
        mutableRom[16 + 0x3ffd] = 0xc0;
      }
      return hbSha;
    },
  });
  assert.equal(swapRes.ok, true);
  assert.equal(swapRes.digest, hbSha);
  assert.equal(adToctou.runFrame().ok, true);
  assert.equal(adToctou.getSram()[0], 0, "executed ROM must remain snapshotted homebrew.nes, not mutated 0x42 code");
  assert.equal(adToctou.getDiagnostics().guestHash, hbSha);

  // 2. Multi-read NaN getter cannot bypass validateNesCoreWasm, validateNesRom, buildDescriptor, load, or setInput
  const bombWasm4GiB = Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    0x05, 0x08, 0x01, 0x01, 0xff, 0xff, 0x03, 0xff, 0xff, 0x03, // 65535 pages = 4 GiB
  ]);
  let wasmOptReads = 0;
  const rBomb4G = validateNesCoreWasm(bombWasm4GiB, {
    get maxMemoryBytes() {
      wasmOptReads += 1;
      return wasmOptReads <= 2 ? 65536 : Number.NaN;
    },
  });
  assert.equal(rBomb4G.ok, false);
  assert.equal(rBomb4G.code, "memory_too_large");
  assert.equal(wasmOptReads, 1, "validateNesCoreWasm must read maxMemoryBytes at most once");

  let wasmOptReads2 = 0;
  assert.equal(
    validateNesCoreWasm(readFixture("oversized-mem.wasm"), {
      get maxMemoryBytes() {
        wasmOptReads2 += 1;
        return wasmOptReads2 <= 2 ? 65536 : Number.NaN;
      },
    }).code,
    "memory_too_large"
  );
  assert.equal(wasmOptReads2, 1);

  const bigRomOver1MiB = new Uint8Array(NES_MAX_ROM_BYTES + 16384);
  bigRomOver1MiB.set([0x4e, 0x45, 0x53, 0x1a, 65, 0, 0, 0], 0);
  let romOptReads = 0;
  const rBigRom = validateNesRom(bigRomOver1MiB, {
    get maxRomBytes() {
      romOptReads += 1;
      return romOptReads <= 2 ? NES_MAX_ROM_BYTES : Number.NaN;
    },
  });
  assert.equal(rBigRom.ok, false);
  assert.equal(rBigRom.code, "rom_too_large");
  assert.equal(romOptReads, 1, "validateNesRom must read maxRomBytes at most once");

  let fuelReads = 0;
  const adSingleOpt = createNesAdapter({
    wasmBytes: CORE_WASM,
    get maxFuelPerFrame() {
      fuelReads += 1;
      return fuelReads <= 2 ? 60_000 : Number.NaN;
    },
  });
  assert.equal(fuelReads, 1, "createNesAdapter must read maxFuelPerFrame exactly once");
  assert.equal(adSingleOpt.describe().limits.maxFuelPerFrame, 60_000);

  let loadProfReads = 0;
  const loadProfRes = adSingleOpt.load(HOMEBREW_ROM, {
    get profileId() {
      loadProfReads += 1;
      return loadProfReads === 1 ? "wrong-profile" : "ntsc-nrom-homebrew";
    },
  });
  assert.equal(loadProfRes.code, "profile_mismatch");
  assert.equal(loadProfReads, 1, "load() must read meta.profileId exactly once");

  assert.equal(adSingleOpt.load(HOMEBREW_ROM).ok, true);
  let pad1Reads = 0;
  adSingleOpt.setInput({
    get gamepad1() {
      pad1Reads += 1;
      return pad1Reads <= 2 ? NES_BUTTON.A : Number.NaN;
    },
  });
  assert.equal(pad1Reads, 1, "setInput() must read gamepad1 exactly once");
  assert.equal(adSingleOpt.snapshot().envelope.payload.pad1, NES_BUTTON.A);

  // Throwing option / meta getters fail closed without uncaught exceptions
  assert.equal(
    validateNesCoreWasm(CORE_WASM, { get maxMemoryBytes() { throw new Error("boom"); } }).code,
    "invalid_input"
  );
  assert.equal(
    validateNesRom(HOMEBREW_ROM, { get profileId() { throw new Error("boom"); } }).code,
    "invalid_input"
  );
  assert.equal(
    adSingleOpt.load(HOMEBREW_ROM, { get expectedSha256() { throw new Error("boom"); } }).code,
    "invalid_input"
  );

  // 3. Plain Object.create(null) and throwing-toString objects fail closed (no uncaught TypeError)
  const nullProtoObj = Object.create(null);
  const throwingToStr = { toString() { throw new Error("toString boom"); } };
  assert.equal(adSingleOpt.validate(HOMEBREW_ROM, { expectedSha256: nullProtoObj }).code, "digest_mismatch");
  assert.equal(adSingleOpt.validate(HOMEBREW_ROM, { profileId: nullProtoObj }).code, "profile_mismatch");
  assert.equal(adSingleOpt.load(HOMEBREW_ROM, { expectedSha256: nullProtoObj }).code, "digest_mismatch");
  assert.equal(adSingleOpt.load(HOMEBREW_ROM, { profileId: nullProtoObj }).code, "profile_mismatch");
  assert.equal(adSingleOpt.validate(HOMEBREW_ROM, { expectedSha256: throwingToStr }).code, "digest_mismatch");
  assert.equal(adSingleOpt.load(HOMEBREW_ROM, { profileId: throwingToStr }).code, "profile_mismatch");

  // 4. Stateful shifting-fbLen & trapping-on-2nd-call replacement WASM preserves live core atomically; runtime traps return wasm_runtime_error
  const liveAd = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(liveAd.load(HOMEBREW_ROM, { cartId: "nes/homebrew" }).ok, true);
  for (let i = 0; i < 6; i += 1) assert.equal(liveAd.runFrame().ok, true);
  const liveFrameSha = sha256Hex(liveAd.getFrame().rgba);
  const liveFcBefore = liveAd.getDiagnostics().frameCount;

  // Call #1 (instantiateCore) returns 245760; Call #2 (staging readFramebufferFromCore) returns 245764
  const shiftingFbLenBody = [
    0x00,
    0x23, 0x00,
    0x45,
    0x04, 0x7f,
    0x41, 0x01,
    0x24, 0x00,
    0x41, ...encodeSlebI32(NES_FB_BYTES),
    0x05,
    0x41, ...encodeSlebI32(NES_FB_BYTES + 4),
    0x0b,
    0x0b,
  ];
  const shiftingFbWasm = makeHostileCoreWasm({ fbLenBody: shiftingFbLenBody, withMutableGlobal: true });
  const shiftRes = liveAd.load(HOMEBREW_ROM, { wasmBytes: shiftingFbWasm });
  assert.equal(shiftRes.ok, false);
  assert.equal(shiftRes.code, "wasm_memory_bounds_error");
  assert.equal(sha256Hex(liveAd.getFrame().rgba), liveFrameSha, "shifting fbLen must not corrupt live framebuffer");
  assert.equal(liveAd.getDiagnostics().frameCount, liveFcBefore, "shifting fbLen must not eject live core");
  assert.equal(liveAd.runFrame().ok, true, "live cartridge must remain runnable after failed hostile replacement");

  // Call #1 returns 245760; Call #2 traps with unreachable
  const trap2ndFbLenBody = [
    0x00,
    0x23, 0x00,
    0x45,
    0x04, 0x7f,
    0x41, 0x01,
    0x24, 0x00,
    0x41, ...encodeSlebI32(NES_FB_BYTES),
    0x05,
    0x00, // unreachable
    0x0b,
    0x0b,
  ];
  const trap2ndFbWasm = makeHostileCoreWasm({ fbLenBody: trap2ndFbLenBody, withMutableGlobal: true });
  const trap2ndRes = liveAd.load(HOMEBREW_ROM, { wasmBytes: trap2ndFbWasm });
  assert.equal(trap2ndRes.ok, false);
  assert.equal(trap2ndRes.code, "wasm_runtime_error");
  assert.equal(liveAd.runFrame().ok, true, "live cartridge must survive trapping 2nd-call replacement core");

  // Post-load runtime traps in nes_run_frame / nes_step_instruction / nes_save_state fail closed cleanly
  const trapRuntimeWasm = makeHostileCoreWasm({
    runFrameBody: [0, 0x00, 0x0b],
    stepBody: [0, 0x00, 0x0b],
    saveStateBody: [0, 0x00, 0x0b],
  });
  const adTrapRt = createNesAdapter({ wasmBytes: trapRuntimeWasm });
  assert.equal(adTrapRt.load(HOMEBREW_ROM).ok, true);
  assert.equal(adTrapRt.runFrame().code, "wasm_runtime_error");
  assert.equal(adTrapRt.step().code, "wasm_runtime_error");
  assert.equal(adTrapRt.snapshot().code, "wasm_runtime_error");

  // 5. Failed replacement load() preserves live lastErrorCode on both healthy (null) and halted ("illegal_opcode") cartridges
  const healthyAd = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(healthyAd.load(HOMEBREW_ROM).ok, true);
  assert.equal(healthyAd.runFrame().ok, true);
  assert.equal(healthyAd.getDiagnostics().lastErrorCode, null);
  assert.equal(healthyAd.load(readFixture("bad-magic.nes")).code, "invalid_magic");
  assert.equal(healthyAd.getDiagnostics().lastErrorCode, null, "failed replacement load must preserve healthy null lastErrorCode");
  assert.equal(healthyAd.load(HOMEBREW_ROM, { wasmBytes: new Uint8Array([0, 1]) }).code, "truncated_header");
  assert.equal(healthyAd.getDiagnostics().lastErrorCode, null, "failed wasmBytes replacement must preserve healthy null lastErrorCode");

  const haltedAd = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(haltedAd.load(makeTestRom({ prgBanks: [Uint8Array.from([0x02])] })).ok, true);
  assert.equal(haltedAd.runFrame().code, "illegal_opcode");
  assert.equal(haltedAd.getDiagnostics().lastErrorCode, "illegal_opcode");
  assert.equal(haltedAd.load(readFixture("bad-magic.nes")).code, "invalid_magic");
  assert.equal(
    haltedAd.getDiagnostics().lastErrorCode,
    "illegal_opcode",
    "failed replacement load must preserve halted illegal_opcode lastErrorCode"
  );

  // 6. nes_step_instruction() clears frame_dirty on non-rendering NOP and illegal opcode, while scanline-rendering step sets frameDirty: true
  const adDirty = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adDirty.load(HOMEBREW_ROM).ok, true);
  assert.equal(adDirty.runFrame().frameDirty, true);
  // Single step right after frame completion (scanline=0, dot=0 -> 1 instruction does not finish scanline 0)
  const nonRenderStep = adDirty.step();
  assert.equal(nonRenderStep.ok, true);
  assert.equal(nonRenderStep.frameDirty, false, "non-rendering step after dirty frame must report frameDirty: false");
  assert.equal(adDirty.getDiagnostics().frameDirty, false);

  // Step across scanline 0 boundary from fresh reset (first scanline paints palette RGBA onto zeroed fb -> frameDirty: true)
  const adRenderStep = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adRenderStep.load(makeTestRom({ prgBanks: [new Uint8Array(200).fill(0xea)] })).ok, true);
  let sawDirtyStep = false;
  for (let i = 0; i < 80; i += 1) {
    const sr = adRenderStep.step();
    assert.equal(sr.ok, true);
    if (sr.frameDirty) {
      sawDirtyStep = true;
      break;
    }
  }
  assert.equal(sawDirtyStep, true, "stepping across a visible scanline boundary must still set frameDirty: true");

  // Stepping onto illegal opcode 0x02 after a dirty frame must leave WASM frame_dirty = false across snapshot/restore
  // Place JMP $C000 for 1 frame? Even simpler: 120 NOPs (240 cycles -> renders scanlines 0..2 -> dirty) then 0x02,
  // stepped via runFrame(120*2) then step() onto 0x02!
  const dirtyThenJam = new Uint8Array(121).fill(0xea);
  dirtyThenJam[120] = 0x02;
  const adJamDirty = createNesAdapter({ wasmBytes: CORE_WASM, maxFuelPerFrame: 240 });
  assert.equal(adJamDirty.load(makeTestRom({ prgBanks: [dirtyThenJam] })).ok, true);
  const partialDirty = adJamDirty.runFrame();
  assert.equal(partialDirty.code, "fuel_exhausted");
  assert.equal(partialDirty.frameDirty, true);
  const jamStep = adJamDirty.step();
  assert.equal(jamStep.ok, false);
  assert.equal(jamStep.code, "illegal_opcode");
  assert.equal(jamStep.frameDirty, false);
  assert.equal(adJamDirty.getDiagnostics().frameDirty, false);
  const jamSnap = adJamDirty.snapshot();
  assert.equal(jamSnap.ok, true);
  assert.equal(adJamDirty.restore(jamSnap.envelope).ok, true);
  assert.equal(
    adJamDirty.getDiagnostics().frameDirty,
    false,
    "snapshot()+restore() after illegal-opcode step must NOT resurrect stale frameDirty: true"
  );

  // 7. Invalid UTF-8 bytes in WASM custom section name rejected by validateNesCoreWasm()
  const hdr = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  const validMem = wasmSec(5, [1, 0x01, 1, 2]);
  const badUtf8Custom = Uint8Array.from([...hdr, ...wasmSec(0, [2, 0xff, 0xfe]), ...validMem]);
  const badUtf8Res = validateNesCoreWasm(badUtf8Custom);
  assert.equal(badUtf8Res.ok, false);
  assert.equal(badUtf8Res.code, "malformed_section");
  assert.match(badUtf8Res.reason, /UTF-8/i);
  // Valid multi-byte UTF-8 custom section name still accepted
  const goodUtf8Custom = Uint8Array.from([...hdr, ...wasmSec(0, [3, 0xe2, 0x9c, 0x93]), ...validMem]);
  assert.equal(validateNesCoreWasm(goodUtf8Custom).ok, true);
});

// Helper: emit 6502 instructions to serially write a 5-bit value to an MMC1 register address.
function emitMmc1Write(out, addr, val5) {
  for (let bit = 0; bit < 5; bit += 1) {
    out.push(0xa9, (val5 >> bit) & 1); // LDA #bit
    out.push(0x8d, addr & 0xff, (addr >> 8) & 0xff); // STA addr
  }
}

test("Mapper 1 (MMC1 / SxROM): 5-bit serial shift, PRG/CHR banking, mirroring, PRG-RAM & save/load", () => {
  // Oracle: NES Mapper 1 (MMC1) hardware spec — serial 5-bit shift register, bit-7 reset,
  //         PRG modes (fix-last / fix-first / 32K), 4K CHR banking, 1-screen/V/H mirroring, PRG-RAM enable.
  const b0 = new Uint8Array(16384).fill(0x10);
  const b1 = new Uint8Array(16384).fill(0x21);
  const b2 = new Uint8Array(16384).fill(0x32);
  const b3 = new Uint8Array(16384).fill(0xea);

  // Build 4x 4 KiB CHR banks (2x 8 KiB) tagged with 0xA0, 0xB1, 0xC2, 0xD3
  const chr0 = new Uint8Array(8192);
  chr0.fill(0xa0, 0, 4096);
  chr0.fill(0xb1, 4096, 8192);
  const chr1 = new Uint8Array(8192);
  chr1.fill(0xc2, 0, 4096);
  chr1.fill(0xd3, 4096, 8192);

  const prog = [];
  // 1. Write 0x80 to reset shift register and ensure PRG mode 3 (fix last at $C000)
  prog.push(0xa9, 0x80, 0x8d, 0x00, 0x80);
  // 2. Write Control ($8000) = 0x1C (4K CHR mode bit4=1, PRG mode 3 bits2..3=3, 1-screen lower bits0..1=0)
  emitMmc1Write(prog, 0x8000, 0x1c);
  // 3. Write PRG ($E000) = 0x01 (bank 1 at $8000, PRG-RAM enabled bit4=0)
  emitMmc1Write(prog, 0xe000, 0x01);
  // Read $8000 -> should be 0x21 -> store at $00
  prog.push(0xad, 0x00, 0x80, 0x85, 0x00);
  // 4. Write PRG ($E000) = 0x02 -> $8000 should be 0x32 -> store at $01
  emitMmc1Write(prog, 0xe000, 0x02);
  prog.push(0xad, 0x00, 0x80, 0x85, 0x01);
  // 5. Write CHR0 ($A000) = 2 (0xC2), CHR1 ($C000) = 3 (0xD3)
  emitMmc1Write(prog, 0xa000, 2);
  emitMmc1Write(prog, 0xc000, 3);
  // Read PPU $0000 -> $02, PPU $1000 -> $03
  prog.push(0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20);
  prog.push(0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x02);
  prog.push(0xa9, 0x10, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20);
  prog.push(0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x03);
  // 6. Test 1-screen lower mirroring: write 0x5A to $2000, read $2400 -> must equal 0x5A -> store at $04
  prog.push(0xa9, 0x20, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20);
  prog.push(0xa9, 0x5a, 0x8d, 0x07, 0x20);
  prog.push(0xa9, 0x24, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20);
  prog.push(0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x04);
  // 7. Test PRG-RAM at $6000: write 0x7E, read back -> store at $05
  prog.push(0xa9, 0x7e, 0x8d, 0x00, 0x60, 0xad, 0x00, 0x60, 0x85, 0x05);
  // Infinite loop at current PC
  const loopAddr = 0xc000 + prog.length;
  prog.push(0x4c, loopAddr & 0xff, (loopAddr >> 8) & 0xff);
  b3.set(prog, 0);

  const rom = makeTestRom({ prgBanks: [b0, b1, b2, b3], chrBanks: [chr0, chr1], mapper: 1, battery: true });
  assert.equal(validateNesRom(rom).ok, true);
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom, { cartId: "nes/mmc1-test" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  assert.equal(adapter.readMemory(0x00, 1)[0], 0x21, "MMC1 PRG bank 1 at $8000");
  assert.equal(adapter.readMemory(0x01, 1)[0], 0x32, "MMC1 PRG bank 2 at $8000");
  assert.equal(adapter.readMemory(0x02, 1)[0], 0xc2, "MMC1 4K CHR0 bank 2");
  assert.equal(adapter.readMemory(0x03, 1)[0], 0xd3, "MMC1 4K CHR1 bank 3");
  assert.equal(adapter.readMemory(0x04, 1)[0], 0x5a, "MMC1 1-screen lower mirroring ($2400 aliases $2000)");
  assert.equal(adapter.readMemory(0x05, 1)[0], 0x7e, "MMC1 8 KiB PRG-RAM read/write at $6000");
  assert.equal(adapter.readMemory(0x8000, 1)[0], 0x32, "MMC1 bank 2 still active at $8000");

  // Save/load state roundtrip preserves active MMC1 bank registers!
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(adapter.resetSameRom({ preserveSram: false }).ok, true);
  assert.equal(adapter.readMemory(0x8000, 1)[0], 0x10, "After reset MMC1 $8000 returns to bank 0");
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.readMemory(0x8000, 1)[0], 0x32, "Restore recovers MMC1 PRG bank 2");
  assert.equal(adapter.getSram()[0], 0x7e, "Restore recovers MMC1 PRG-RAM");
});

test("Mapper 4 (MMC3 / TxROM): PRG/CHR banking, CHR A12 inversion, scanline IRQ firing & save/load", () => {
  // Oracle: NES Mapper 4 (MMC3) hardware spec — 8 KiB PRG slots (R6/R7 + mode bit 6),
  //         2K+1K CHR slots (R0..R5 + A12 inv bit 7), mirroring ($A000), PRG-RAM protect ($A001),
  //         and scanline IRQ counter ($C000/$C001/$E000/$E001) asserting CPU IRQ vector ($FFFE).
  // 4x 16 KiB PRG = 8x 8 KiB banks (0..7). Banks 6 ($C000) and 7 ($E000) are fixed in PRG mode 0.
  const prg0 = new Uint8Array(16384);
  prg0.fill(0x11, 0, 8192);     // 8K bank 0
  prg0.fill(0x22, 8192, 16384); // 8K bank 1
  const prg1 = new Uint8Array(16384);
  prg1.fill(0x33, 0, 8192);     // 8K bank 2
  prg1.fill(0x44, 8192, 16384); // 8K bank 3
  const prg2 = new Uint8Array(16384);
  prg2.fill(0x55, 0, 8192);     // 8K bank 4
  prg2.fill(0x66, 8192, 16384); // 8K bank 5
  const prg3 = new Uint8Array(16384).fill(0xea); // 8K bank 6 at 0..8191 ($C000), bank 7 at 8192..16383 ($E000)

  // 2x 8 KiB CHR = 16x 1 KiB CHR banks, each filled with (0x90 + bankIdx)
  const chr0 = new Uint8Array(8192);
  const chr1 = new Uint8Array(8192);
  for (let b = 0; b < 8; b += 1) {
    chr0.fill(0x90 + b, b * 1024, (b + 1) * 1024);
    chr1.fill(0x98 + b, b * 1024, (b + 1) * 1024);
  }

  // Code runs at $E000 (8K bank 7 -> offset 8192 in prg3)
  const prog = [];
  // Select R6 = 3 ($8000 -> bank 3 = 0x44), R7 = 4 ($A000 -> bank 4 = 0x55)
  prog.push(0xa9, 0x06, 0x8d, 0x00, 0x80, 0xa9, 0x03, 0x8d, 0x01, 0x80);
  prog.push(0xa9, 0x07, 0x8d, 0x00, 0x80, 0xa9, 0x04, 0x8d, 0x01, 0x80);
  prog.push(0xad, 0x00, 0x80, 0x85, 0x00); // $00 = 0x44
  prog.push(0xad, 0x00, 0xa0, 0x85, 0x01); // $01 = 0x55
  // Toggle PRG mode bit 6 ($8000 = 0x46, R6 = 2): $C000 should now read bank 2 (0x33)!
  prog.push(0xa9, 0x46, 0x8d, 0x00, 0x80, 0xa9, 0x02, 0x8d, 0x01, 0x80);
  prog.push(0xad, 0x00, 0xc0, 0x85, 0x02); // $02 = 0x33
  // CHR banking: R0 = 6 (2K bank 6,7 at $0000/$0400), R2 = 11 (1K bank 11 at $1000)
  prog.push(0xa9, 0x00, 0x8d, 0x00, 0x80, 0xa9, 0x06, 0x8d, 0x01, 0x80);
  prog.push(0xa9, 0x02, 0x8d, 0x00, 0x80, 0xa9, 0x0b, 0x8d, 0x01, 0x80);
  // Read PPU $0000 -> $03 (0x96), PPU $1000 -> $04 (0x9B)
  prog.push(0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20);
  prog.push(0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x03);
  prog.push(0xa9, 0x10, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20);
  prog.push(0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x04);
  // Enable rendering (PPUMASK = 0x08 so MMC3 scanline counter clocks!), set IRQ latch = 19, reload, enable, CLI
  prog.push(0xa9, 0x00, 0x85, 0x10); // IRQ counter at $10 = 0
  prog.push(0xa9, 0x08, 0x8d, 0x01, 0x20); // PPUMASK = show BG
  prog.push(0xa9, 0x13, 0x8d, 0x00, 0xc0); // IRQ latch = 19 (fires every 20 scanlines -> ~12/frame!)
  prog.push(0x8d, 0x01, 0xc0);             // IRQ reload
  prog.push(0x8d, 0x01, 0xe0);             // IRQ enable
  prog.push(0x58);                         // CLI (unmask CPU IRQ)
  const idleAddr = 0xe000 + prog.length;
  prog.push(0x4c, idleAddr & 0xff, (idleAddr >> 8) & 0xff); // JMP idle
  prg3.set(prog, 8192);

  // IRQ handler at $E200 (offset 8192 + 0x200): INC $10; STA $E000 (ack); STA $E001 (re-enable); RTI
  const irqHandler = Uint8Array.from([
    0xe6, 0x10,       // INC $10
    0x8d, 0x00, 0xe0, // STA $E000 (disable & acknowledge IRQ)
    0x8d, 0x01, 0xe0, // STA $E001 (re-enable IRQ)
    0x40,             // RTI
  ]);
  prg3.set(irqHandler, 8192 + 0x200);

  const rom = makeTestRom({
    prgBanks: [prg0, prg1, prg2, prg3],
    chrBanks: [chr0, chr1],
    mapper: 4,
    resetAddr: 0xe000,
    irqAddr: 0xe200,
    nmiAddr: 0xe200,
  });
  assert.equal(validateNesRom(rom).ok, true);
  const adapter = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom, { cartId: "nes/mmc3-test" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  assert.equal(adapter.readMemory(0x00, 1)[0], 0x44, "MMC3 R6=3 at $8000");
  assert.equal(adapter.readMemory(0x01, 1)[0], 0x55, "MMC3 R7=4 at $A000");
  assert.equal(adapter.readMemory(0x02, 1)[0], 0x33, "MMC3 PRG mode 1 maps R6=2 at $C000");
  assert.equal(adapter.readMemory(0x03, 1)[0], 0x96, "MMC3 R0=6 2K CHR bank at $0000");
  assert.equal(adapter.readMemory(0x04, 1)[0], 0x9b, "MMC3 R2=11 1K CHR bank at $1000");
  const irqCount1 = adapter.readMemory(0x10, 1)[0];
  assert.ok(irqCount1 >= 10 && irqCount1 <= 13, `expected ~12 MMC3 scanline IRQs in frame 1, got ${irqCount1}`);

  // Save/load state roundtrip preserves MMC3 banks & scanline IRQ progression deterministically
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const irqCount2 = adapter.readMemory(0x10, 1)[0];
  assert.ok(irqCount2 > irqCount1, `MMC3 IRQs must keep firing across frames (${irqCount1} -> ${irqCount2})`);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.readMemory(0x10, 1)[0], irqCount1, "Restore resets IRQ counter to snapshot");
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.readMemory(0x10, 1)[0], irqCount2, "Re-running from snapshot matches exact IRQ count");
});

test("Mappers 7 (AxROM), 11 (Color Dreams), 66 (GxROM) & Mapper 99 fail-closed rejection", () => {
  // Oracle: AxROM 32K PRG + 1-screen mirroring; Color Dreams & GxROM 32K PRG + 8K CHR; Mapper 99 rejected.
  const setVectors = (bankHi, resetAddr = 0xc000) => {
    bankHi[16384 - 6] = resetAddr & 0xff;
    bankHi[16384 - 5] = (resetAddr >> 8) & 0xff;
    bankHi[16384 - 4] = resetAddr & 0xff;
    bankHi[16384 - 3] = (resetAddr >> 8) & 0xff;
    bankHi[16384 - 2] = resetAddr & 0xff;
    bankHi[16384 - 1] = (resetAddr >> 8) & 0xff;
  };
  const appendSelfLoop = (code, base = 0xc000) => {
    const addr = base + code.length;
    return Uint8Array.from([...code, 0x4c, addr & 0xff, (addr >> 8) & 0xff]);
  };

  // --- Mapper 7 (AxROM): 2x 32 KiB PRG banks (4x 16 KiB) + CHR-RAM ---
  const axBank0Lo = new Uint8Array(16384).fill(0xea);
  const axBank0Hi = new Uint8Array(16384).fill(0xea);
  const axBank1Lo = new Uint8Array(16384).fill(0x71);
  const axBank1Hi = new Uint8Array(16384).fill(0xea);
  // Put identical stub at $C000 in both 32K banks so switching bank mid-code continues seamlessly
  const axCode = appendSelfLoop([
    0xa9, 0x20, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20, 0xa9, 0xaa, 0x8d, 0x07, 0x20, // NT0[0] = 0xAA
    0xa9, 0x11, 0x8d, 0x00, 0x80, // select PRG bank 1 + 1-screen upper (bit 4 = 1)
    0xad, 0x00, 0x80, 0x85, 0x00, // $00 = $8000 (bank 1 = 0x71)
    0xa9, 0x20, 0x8d, 0x06, 0x20, 0xa9, 0x00, 0x8d, 0x06, 0x20,
    0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x01, // $01 = NT upper[0] (must be 0x00, not 0xAA!)
  ]);
  axBank0Hi.set(axCode, 0);
  axBank1Hi.set(axCode, 0);
  setVectors(axBank0Hi, 0xc000);
  setVectors(axBank1Hi, 0xc000);
  const axRom = makeTestRom({ prgBanks: [axBank0Lo, axBank0Hi, axBank1Lo, axBank1Hi], mapper: 7 });
  const ad7 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(ad7.load(axRom).ok, true);
  assert.equal(ad7.runFrame().ok, true);
  assert.equal(ad7.readMemory(0x00, 1)[0], 0x71, "AxROM switched to 32K PRG bank 1");
  assert.equal(ad7.readMemory(0x01, 1)[0], 0x00, "AxROM bit 4 switched 1-screen nametable to upper page");

  // Save/load state roundtrip for AxROM
  const axSnap = ad7.snapshot();
  assert.equal(axSnap.ok, true);
  assert.equal(ad7.resetSameRom().ok, true);
  assert.equal(ad7.readMemory(0x8000, 1)[0], 0xea, "AxROM reset returns to bank 0");
  assert.equal(ad7.restore(axSnap.envelope).ok, true);
  assert.equal(ad7.readMemory(0x8000, 1)[0], 0x71, "AxROM restore recovers 32K bank 1");

  // --- Mapper 11 (Color Dreams): PRG = val & 3, CHR = (val >> 4) & 0xF ---
  const m11Lo0 = new Uint8Array(16384).fill(0x11);
  const m11Hi0 = new Uint8Array(16384).fill(0xea);
  const m11Lo1 = new Uint8Array(16384).fill(0x6b);
  const m11Hi1 = new Uint8Array(16384).fill(0xea);
  const m11Code = appendSelfLoop([
    0xa9, 0x21, 0x8d, 0x00, 0x80, // PRG bank 1, CHR bank 2
    0xad, 0x00, 0x80, 0x85, 0x00, // $00 = 0x6B
    0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20,
    0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x01, // $01 = CHR bank 2 (0xCC)
  ]);
  m11Hi0.set(m11Code, 0);
  m11Hi1.set(m11Code, 0);
  setVectors(m11Hi0, 0xc000);
  setVectors(m11Hi1, 0xc000);
  const c0 = new Uint8Array(8192).fill(0xaa);
  const c1 = new Uint8Array(8192).fill(0xbb);
  const c2 = new Uint8Array(8192).fill(0xcc);
  const m11Rom = makeTestRom({ prgBanks: [m11Lo0, m11Hi0, m11Lo1, m11Hi1], chrBanks: [c0, c1, c2], mapper: 11 });
  const ad11 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(ad11.load(m11Rom).ok, true);
  assert.equal(ad11.runFrame().ok, true);
  assert.equal(ad11.readMemory(0x00, 1)[0], 0x6b, "Mapper 11 PRG bank 1");
  assert.equal(ad11.readMemory(0x01, 1)[0], 0xcc, "Mapper 11 CHR bank 2");

  // --- Mapper 66 (GxROM): PRG = (val >> 4) & 3, CHR = val & 3 ---
  const m66Hi0 = new Uint8Array(16384).fill(0xea);
  const m66Hi1 = new Uint8Array(16384).fill(0xea);
  const m66Code = appendSelfLoop([
    0xa9, 0x12, 0x8d, 0x00, 0x80, // PRG bank 1, CHR bank 2
    0xad, 0x00, 0x80, 0x85, 0x00, // $00 = 0x6B
    0xa9, 0x00, 0x8d, 0x06, 0x20, 0x8d, 0x06, 0x20,
    0xad, 0x07, 0x20, 0xad, 0x07, 0x20, 0x85, 0x01, // $01 = CHR bank 2 (0xCC)
  ]);
  m66Hi0.set(m66Code, 0);
  m66Hi1.set(m66Code, 0);
  setVectors(m66Hi0, 0xc000);
  setVectors(m66Hi1, 0xc000);
  const m66Rom = makeTestRom({ prgBanks: [m11Lo0, m66Hi0, m11Lo1, m66Hi1], chrBanks: [c0, c1, c2], mapper: 66 });
  const ad66 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(ad66.load(m66Rom).ok, true);
  assert.equal(ad66.runFrame().ok, true);
  assert.equal(ad66.readMemory(0x00, 1)[0], 0x6b, "Mapper 66 PRG bank 1");
  assert.equal(ad66.readMemory(0x01, 1)[0], 0xcc, "Mapper 66 CHR bank 2");

  // --- Mapper 99 rejected fail-closed in JS & Zig ---
  const m99Rom = makeTestRom({ mapper: 99 });
  assert.equal(validateNesRom(m99Rom).code, "unsupported_mapper");
  assert.equal(validateNesRom(readFixture("unsupported-mapper.nes")).code, "unsupported_mapper");
  const ad99 = createNesAdapter({ wasmBytes: CORE_WASM });
  assert.equal(ad99.load(m99Rom).code, "unsupported_mapper");
});


