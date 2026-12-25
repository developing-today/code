// NES (Homebrew) adapter, WASM core, 6502 CPU/PPU oracle & fixture tests (#31719).
// Every test names its explicit oracle.

import assert from "node:assert/strict";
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
  assert.equal(NES_SYSTEM_DESCRIPTOR.capabilities.audio, "none");
  assert.equal(NES_SYSTEM_DESCRIPTOR.capabilities.stepMode, "instruction");
  assert.equal(NES_SYSTEM_DESCRIPTOR.status, "experimental");

  const adapter = createNesAdapter();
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
  const adapter = createNesAdapter();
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
  const adapter = createNesAdapter();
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
  const a2 = createNesAdapter();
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
  const a3 = createNesAdapter();
  assert.equal(a3.load(cnrom).ok, true);
  stepN(a3, 14);
  const r3 = a3.getRegisters();
  assert.equal(r3.x, 0x33, "CNROM bank 0 PPUDATA read");
  assert.equal(r3.y, 0x77, "CNROM bank 1 PPUDATA read");
});

test("Homebrew ROM: instruction stepping, real PPU framebuffer, $4016 input, and battery SRAM", () => {
  // Oracle: homebrew.nes executes 6502 reset/NMI, renders arena + 16x16 beacon sprite,
  //         responds to Right/Down/A/Start on $4016, updates SRAM ($6000-$6004) and pixels.
  const adapter = createNesAdapter();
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
  const adapter = createNesAdapter();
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
  const adapter = createNesAdapter();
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
  const tight = createNesAdapter({ maxFuelPerFrame: 1000 });
  assert.equal(tight.load(HOMEBREW_ROM).ok, true);
  const exhausted = tight.runFrame();
  assert.equal(exhausted.ok, false);
  assert.equal(exhausted.code, "fuel_exhausted");
  assert.ok(tight.getDiagnostics().budgetMisses >= 1);
});
