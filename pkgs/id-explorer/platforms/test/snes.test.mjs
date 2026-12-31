import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  SNES_SYSTEM_DESCRIPTOR,
  SNES_CORE_WASM_URL,
  SNES_WIDTH,
  SNES_HEIGHT,
  SNES_FB_BYTES,
  SNES_WRAM_BYTES,
  SNES_VRAM_BYTES,
  SNES_BUTTON,
  validateSnesCoreWasm,
  validateSnesRom,
  createSnesAdapter,
  createAdapter,
} from "../adapters/snes.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(HERE, "../fixtures/snes");
const ADAPTER_SOURCE_PATH = path.resolve(HERE, "../adapters/snes.mjs");

const CORE_WASM = new Uint8Array(fs.readFileSync(SNES_CORE_WASM_URL));
const HOMEBREW_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.sfc")));
const HOMEBREW_SMC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.smc")));
const EMPTY_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "empty.sfc")));
const TRUNCATED_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "truncated.sfc")));
const BAD_CHECKSUM_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-checksum.sfc")));
const BAD_RESET_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-reset-vector.sfc")));
const HIROM_SFC = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "unsupported-hirom.sfc")));
const BAD_IMPORT_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-import.wasm")));
const OVERSIZED_MEM_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "oversized-mem.wasm")));
const START_SECTION_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "start-section.wasm")));

test("SNES descriptor, Contract #3 factory parity, and cartridge manifest validity", () => {
  // Oracle: validateSystemDescriptor, assertAdapterContract, validateCartridgeManifest, validateDiagnostics.
  const descCheck = validateSystemDescriptor(SNES_SYSTEM_DESCRIPTOR);
  assert.equal(descCheck.ok, true, descCheck.reason);
  assert.equal(SNES_SYSTEM_DESCRIPTOR.systemId, "snes");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.profileId, "snes-homebrew");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.runtimeKind, "cartridge-machine");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.rocAppPlatform, false);
  assert.equal(SNES_SYSTEM_DESCRIPTOR.status, "experimental");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.compatibility.tier, "homebrew-subset");
  assert.deepEqual(SNES_SYSTEM_DESCRIPTOR.extensions, [".sfc", ".smc"]);
  assert.equal(SNES_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/snes/");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.license.spdx, "MIT");
  assert.equal(
    SNES_SYSTEM_DESCRIPTOR.license.upstreamUrl,
    "https://github.com/angelo-wf/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
  );
  assert.equal(SNES_SYSTEM_DESCRIPTOR.license.revision, "9db90b86e46a377609305e298dd92d71cd1d4c8a");
  assert.equal(
    SNES_SYSTEM_DESCRIPTOR.license.vendorUrl,
    "https://github.com/developing-today-vendored/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
  );
  assert.equal(
    SNES_SYSTEM_DESCRIPTOR.license.licenseUrl,
    "https://github.com/angelo-wf/LakeSnes/blob/9db90b86e46a377609305e298dd92d71cd1d4c8a/LICENSE.txt",
  );
  assert.equal(SNES_SYSTEM_DESCRIPTOR.license.noticesPath, "pkgs/id-explorer/platforms/notices/snes.json");

  for (const args of [
    [],
    [null],
    [{}],
    [{ seed: 42 }],
    [{ systemId: "snes" }],
    [{ descriptor: SNES_SYSTEM_DESCRIPTOR }],
    [SNES_SYSTEM_DESCRIPTOR],
  ]) {
    const adapter = createAdapter(...args);
    assertAdapterContract(adapter);
    const diag = adapter.getDiagnostics();
    const diagCheck = validateDiagnostics(diag);
    assert.equal(diagCheck.ok, true, diagCheck.reason);
  }

  assert.throws(() => createAdapter({ systemId: "nes" }), /Unsupported systemId/);
  assert.throws(() => createAdapter({ unknownOption: 1 }), /Unknown createSnesAdapter option/);

  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  assert.throws(() => createAdapter(proxy), TypeError);

  const manifest = JSON.parse(fs.readFileSync(path.join(FIXTURES_DIR, "manifest.json"), "utf8"));
  assert.ok(Array.isArray(manifest) && manifest.length >= 1);
  for (const entry of manifest) {
    const mCheck = validateCartridgeManifest(entry);
    assert.equal(mCheck.ok, true, mCheck.reason);
  }
});

test("SNES adapter source contains zero ambient Node/browser/nondeterminism APIs", () => {
  // Oracle: static sandbox policy regex scan over adapters/snes.mjs.
  const src = fs.readFileSync(ADAPTER_SOURCE_PATH, "utf8");
  const forbidden = [
    /\bnode:/,
    /\bgetBuiltinModule\b/,
    /\breadFileSync\b/,
    /\brequire\s*\(/,
    /\beval\s*\(/,
    /\bnew\s+Function\s*\(/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bMath\.random\s*\(/,
    /\bDate\.now\s*\(/,
    /\bprocess\./,
    /\bglobalThis\.process\b/,
  ];
  for (const re of forbidden) {
    assert.equal(re.test(src), false, `SNES adapter must not match forbidden pattern ${re}`);
  }
});

test("SNES WASM core is strictly import-free and rejects negative WASM fixtures", () => {
  // Oracle: validateSnesCoreWasm + WebAssembly.Module.imports(mod).length === 0.
  const okRes = validateSnesCoreWasm(CORE_WASM);
  assert.equal(okRes.ok, true, okRes.reason);

  const mod = new WebAssembly.Module(CORE_WASM);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);

  const badImp = validateSnesCoreWasm(BAD_IMPORT_WASM);
  assert.equal(badImp.ok, false);
  assert.equal(badImp.code, "imports_forbidden");

  const overMem = validateSnesCoreWasm(OVERSIZED_MEM_WASM);
  assert.equal(overMem.ok, false);
  assert.equal(overMem.code, "memory_too_large");

  const startSec = validateSnesCoreWasm(START_SECTION_WASM);
  assert.equal(startSec.ok, false);
  assert.equal(startSec.code, "start_section_forbidden");

  assert.throws(
    () => createSnesAdapter({ coreWasmBytes: BAD_IMPORT_WASM }),
    /imports_forbidden/
  );
});

test("SNES ROM validator accepts .sfc and 512B-headered .smc and rejects malformed ROMs", () => {
  // Oracle: validateSnesRom produces identical digest for .sfc and stripped .smc, and rejects invalid fixtures.
  const sfcCheck = validateSnesRom(HOMEBREW_SFC);
  assert.equal(sfcCheck.ok, true, sfcCheck.reason);
  assert.equal(sfcCheck.hasSmcHeader, false);
  assert.equal(sfcCheck.sizeBytes, 32_768);
  assert.equal(sfcCheck.resetVector, 0x8000);

  const smcCheck = validateSnesRom(HOMEBREW_SMC);
  assert.equal(smcCheck.ok, true, smcCheck.reason);
  assert.equal(smcCheck.hasSmcHeader, true);
  assert.equal(smcCheck.sizeBytes, 32_768);
  assert.equal(smcCheck.digest, sfcCheck.digest);

  assert.equal(validateSnesRom(EMPTY_SFC).code, "empty_rom");
  assert.equal(validateSnesRom(TRUNCATED_SFC).code, "truncated_rom");
  assert.equal(validateSnesRom(BAD_CHECKSUM_SFC).code, "bad_checksum");
  assert.equal(validateSnesRom(BAD_RESET_SFC).code, "invalid_reset_vector");
  assert.equal(validateSnesRom(HIROM_SFC).code, "unsupported_hirom");

  const oversized = new Uint8Array(1_048_576 + 32_768);
  assert.equal(validateSnesRom(oversized).code, "rom_too_large");

  // Missing coreWasmBytes returns missing_core_wasm
  const bareAdapter = createSnesAdapter();
  const miss = bareAdapter.load(HOMEBREW_SFC);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");
});

test("SNES real WDC 65816 execution, instruction stepping, PPU rendering, and Joypad1 input", () => {
  // Oracle: 65816 steps SEI/CLC/XCE to enter native mode, renders non-blank 256x224 BG1 frame,
  // increments WRAM frame counter, and responds to Joypad1 Right/B in framebuffer, WRAM, and SRAM.
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  const loadRes = adapter.load(HOMEBREW_SMC);
  assert.equal(loadRes.ok, true, loadRes.reason);
  assert.equal(loadRes.hasSmcHeader, true);

  // Initial CPU state: emulation mode E=1 at reset vector $8000
  const d0 = adapter.getDebugState();
  assert.equal(d0.pc, 0x8000);
  assert.equal(d0.registers.E, 1);

  // Step 3 instructions: SEI ($78), CLC ($18), XCE ($FB) -> native mode E=0
  const s1 = adapter.step();
  const s2 = adapter.step();
  const s3 = adapter.step();
  assert.equal(s1.ok && s2.ok && s3.ok, true);
  assert.equal(s3.pc, 0x8003);
  assert.ok(s3.cycles > 0);
  assert.equal(adapter.getDebugState().registers.E, 0);

  // Run 2 frames to complete PPU upload and first VBlank NMI
  const f1 = adapter.runFrame();
  const f2 = adapter.runFrame();
  assert.equal(f1.ok && f1.ran, true);
  assert.equal(f2.ok && f2.ran, true);
  assert.equal(f2.frameCount, 2);

  const frameBefore = adapter.getFrame();
  assert.equal(frameBefore.width, SNES_WIDTH);
  assert.equal(frameBefore.height, SNES_HEIGHT);
  assert.equal(frameBefore.rgba.length, SNES_FB_BYTES);

  // Verify non-blank multi-color 256x224 RGBA8888 output
  const uniqueColors = new Set();
  for (let i = 0; i < frameBefore.rgba.length; i += 4) {
    assert.equal(frameBefore.rgba[i + 3], 255);
    uniqueColors.add(
      (frameBefore.rgba[i] << 16) | (frameBefore.rgba[i + 1] << 8) | frameBefore.rgba[i + 2]
    );
  }
  assert.ok(uniqueColors.size >= 4, `expected >= 4 distinct rendered colors, got ${uniqueColors.size}`);

  // WRAM $0000..$0001 holds 16-bit NMI frame counter (>= 1)
  const wramBefore = adapter.readMemory(0, 8);
  const frameCounterBefore = wramBefore[0] | (wramBefore[1] << 8);
  assert.ok(frameCounterBefore >= 1, `expected WRAM frame counter >= 1, got ${frameCounterBefore}`);
  const scrollXBefore = wramBefore[2];

  const hashBefore = sha256Hex(frameBefore.rgba);

  // Press RIGHT + B via keyDown & setInput, run 2 frames
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("z"), true); // B button
  adapter.runFrame();
  adapter.runFrame();
  assert.equal(adapter.keyUp("ArrowRight"), true);
  assert.equal(adapter.keyUp("z"), true);

  const frameAfter = adapter.getFrame();
  const hashAfter = sha256Hex(frameAfter.rgba);
  assert.notEqual(hashAfter, hashBefore, "Joypad1 input must visibly change rendered framebuffer");

  const wramAfter = adapter.readMemory(0, 8);
  const frameCounterAfter = wramAfter[0] | (wramAfter[1] << 8);
  assert.ok(frameCounterAfter > frameCounterBefore, "WRAM frame counter must advance");
  assert.notEqual(wramAfter[2], scrollXBefore, "WRAM scroll_x must update on ArrowRight");

  const sram = adapter.getSramBytes();
  assert.ok(sram[0] >= 1, "B button action must persist write count to cartridge SRAM");
});

test("SNES save/restore id.vm-save/v1 round-trip, atomic rollback, reset, and determinism", () => {
  // Oracle: snapshot/restore reproduces exact framebuffer & WRAM; invalid envelopes roll back atomically;
  // two fresh adapters with identical inputs produce bit-identical frames & WRAM.
  const a1 = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  const a2 = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(a1.load(HOMEBREW_SFC).ok, true);
  assert.equal(a2.load(HOMEBREW_SMC).ok, true); // .sfc and .smc must run identically!

  for (let i = 0; i < 3; i++) {
    a1.setInput({ buttons: i === 1 ? SNES_BUTTON.RIGHT : 0 });
    a2.setInput({ buttons: i === 1 ? SNES_BUTTON.RIGHT : 0 });
    a1.runFrame();
    a2.runFrame();
  }
  assert.equal(
    sha256Hex(a1.getFrame().rgba),
    sha256Hex(a2.getFrame().rgba),
    ".sfc and .smc deterministic runs must be bit-identical"
  );
  assert.deepEqual(a1.readMemory(0, 64), a2.readMemory(0, 64));

  // Snapshot at frame 3
  const snap = a1.snapshot();
  assert.equal(snap.ok, true, snap.reason);
  const savedWram = a1.readMemory(0, 32);
  const savedHash = sha256Hex(a1.getFrame().rgba);

  // Advance with different input
  a1.setInput({ buttons: SNES_BUTTON.DOWN | SNES_BUTTON.A });
  a1.runFrame();
  a1.runFrame();
  const divergedWram = a1.readMemory(0, 32);
  assert.notDeepEqual(divergedWram, savedWram);

  // Refusal tests (must not mutate live state)
  const wrongSys = { ...snap.envelope, systemId: "gba" };
  assert.equal(a1.restore(wrongSys).ok, false);
  const wrongSha = { ...snap.envelope, sha256: "0".repeat(64) };
  assert.equal(a1.restore(wrongSha).ok, false);
  const futureVer = { ...snap.envelope, stateVersion: 99 };
  assert.equal(a1.restore(futureVer).ok, false);
  const corruptB64 = {
    ...snap.envelope,
    payload: { ...snap.envelope.payload, stateBase64: "!!!not-base64!!!" },
  };
  assert.equal(a1.restore(corruptB64).ok, false);
  // Live WRAM untouched after all failed restores
  assert.deepEqual(a1.readMemory(0, 32), divergedWram);

  // Valid restore rolls back cleanly to frame 3
  const restored = a1.restore(snap.envelope);
  assert.equal(restored.ok, true, restored.reason);
  assert.deepEqual(a1.readMemory(0, 32), savedWram);
  assert.equal(sha256Hex(a1.getFrame().rgba), savedHash);

  // Reset idempotency
  const resetRes = a1.resetSameRom();
  assert.equal(resetRes.ok, true);
  assert.equal(a1.getDiagnostics().frameCount, 0);
  assert.equal(a1.getDebugState().pc, 0x8000);

  a1.eject();
  assert.equal(a1.getDiagnostics().loaded, false);
  assert.equal(a1.readMemory(0, 16).length, 0);
});

test("SNES Contract #4 Live Debug methods work cleanly and never leak into getDiagnostics()", () => {
  // Oracle: getDebugState, readMemory clamping, getVramSnapshot, and validateDiagnostics strict allowlist.
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_SFC).ok, true);
  adapter.runFrame();

  const dbg = adapter.getDebugState();
  assert.equal(typeof dbg.pc, "number");
  assert.equal(typeof dbg.sp, "number");
  assert.equal(dbg.memorySize, SNES_WRAM_BYTES);
  assert.equal(dbg.vramSize, SNES_VRAM_BYTES);
  assert.ok(Array.isArray(dbg.regions) && dbg.regions.length >= 2);
  assert.equal(typeof dbg.registers.A, "number");
  assert.equal(typeof dbg.registers.X, "number");
  assert.equal(typeof dbg.registers.Y, "number");

  // Clamping behavior on readMemory
  assert.equal(adapter.readMemory(-10, 16).length, 16);
  assert.equal(adapter.readMemory(SNES_WRAM_BYTES - 8, 64).length, 8);
  assert.equal(adapter.readMemory(SNES_WRAM_BYTES + 100, 16).length, 0);

  const vramSnap = adapter.getVramSnapshot();
  assert.equal(vramSnap.width, SNES_WIDTH);
  assert.equal(vramSnap.height, SNES_HEIGHT);
  assert.equal(vramSnap.pixels.length, SNES_FB_BYTES);
  assert.equal(vramSnap.palette.length, 256);

  // Diagnostics strictly obeys allowlist (no registers/memory/VRAM leaked)
  const diag = adapter.getDiagnostics();
  const diagCheck = validateDiagnostics(diag);
  assert.equal(diagCheck.ok, true, diagCheck.reason);
  assert.equal("registers" in diag, false);
  assert.equal("memorySize" in diag, false);
  assert.equal("vramSize" in diag, false);
});

// ---------------------------------------------------------------------------
// Hardware Subsystem Execution Tests (BG1-BG4, OAM, Mode 7, Full SPC700)
// ---------------------------------------------------------------------------

function makeSnesLoRom(codeBytes, { title = "SNES HW TEST         ", dataBlocks = [] } = {}) {
  const rom = new Uint8Array(32_768);
  rom.set(codeBytes, 0x0000); // $8000
  for (const { offset, bytes } of dataBlocks) {
    rom.set(bytes, offset);
  }
  for (let i = 0; i < 21; i++) {
    rom[0x7fc0 + i] = i < title.length ? title.charCodeAt(i) : 0x20;
  }
  rom[0x7fd5] = 0x20; // LoROM
  rom[0x7fd6] = 0x00;
  rom[0x7fd7] = 0x05; // 32 KiB
  rom[0x7ffc] = 0x00;
  rom[0x7ffd] = 0x80; // Reset -> $8000
  rom[0x7fdc] = 0xff;
  rom[0x7fdd] = 0xff;
  rom[0x7fde] = 0x00;
  rom[0x7fdf] = 0x00;
  let sum = 0;
  for (let i = 0; i < rom.length; i++) sum = (sum + rom[i]) & 0xffff;
  const comp = sum ^ 0xffff;
  rom[0x7fdc] = comp & 0xff;
  rom[0x7fdd] = (comp >> 8) & 0xff;
  rom[0x7fde] = sum & 0xff;
  rom[0x7fdf] = (sum >> 8) & 0xff;
  return rom;
}

function bgr555(r5, g5, b5) {
  return ((b5 & 0x1f) << 10) | ((g5 & 0x1f) << 5) | (r5 & 0x1f);
}

function readPixelRgb(frame, x, y) {
  const off = (y * SNES_WIDTH + x) * 4;
  return [frame.rgba[off], frame.rgba[off + 1], frame.rgba[off + 2]];
}

function emit65816Helpers() {
  const code = [];
  const emit = (...xs) => {
    for (const x of xs) code.push(x & 0xff);
  };
  const ldaImm = (v) => emit(0xa9, v);
  const staAbs = (addr) => emit(0x8d, addr & 0xff, (addr >> 8) & 0xff);
  const ldaAbs = (addr) => emit(0xad, addr & 0xff, (addr >> 8) & 0xff);
  const staDp = (dp) => emit(0x85, dp);
  const setCgram = (idx, c15) => {
    ldaImm(idx);
    staAbs(0x2121);
    ldaImm(c15 & 0xff);
    staAbs(0x2122);
    ldaImm((c15 >> 8) & 0x7f);
    staAbs(0x2122);
  };
  const setVramAddr = (wordAddr) => {
    ldaImm(wordAddr & 0xff);
    staAbs(0x2116);
    ldaImm((wordAddr >> 8) & 0xff);
    staAbs(0x2117);
  };
  const writeVramWord = (w) => {
    ldaImm(w & 0xff);
    staAbs(0x2118);
    ldaImm((w >> 8) & 0xff);
    staAbs(0x2119);
  };
  const writeScroll = (reg, val) => {
    ldaImm(val & 0xff);
    staAbs(reg);
    ldaImm((val >> 8) & 0xff);
    staAbs(reg);
  };
  return { code, emit, ldaImm, staAbs, ldaAbs, staDp, setCgram, setVramAddr, writeVramWord, writeScroll };
}

test("SNES PPU Modes 0 and 1 render BG1-BG4 with palette offsets, scroll latches, 64x32 wrap, and BG3 high-priority bit", () => {
  // Oracle: Mode 0 composites 4 2bpp layers using layer*32 CGRAM offsets; Mode 1 bit 3 lifts BG3 high-prio above BG1/2.
  const h = emit65816Helpers();
  // SEI; CLC; XCE; SEP #$30 (8-bit A/X/Y)
  h.emit(0x78, 0x18, 0xfb, 0xe2, 0x30);
  h.ldaImm(0x80); h.staAbs(0x2100); // Forced blank
  h.ldaImm(0x80); h.staAbs(0x2115); // VMAIN +1 on high

  // Palette colors:
  // 0: black backdrop
  // 1 (BG1 Mode 0 col 1): red (31,0,0) -> (255,0,0)
  // 33 (BG2 Mode 0 col 1): green (0,31,0) -> (0,255,0)
  // 65 (BG3 Mode 0 col 1): blue (0,0,31) -> (0,0,255)
  // 97 (BG4 Mode 0 col 1): yellow (31,31,0) -> (255,255,0)
  // 2 (Mode 1 BG3 col 2): cyan (0,31,31) -> (0,255,255)
  // 17 (Mode 1 BG1/2 pal 1 col 1): magenta (31,0,31) -> (255,0,255)
  h.setCgram(0, bgr555(0, 0, 0));
  h.setCgram(1, bgr555(31, 0, 0));
  h.setCgram(2, bgr555(0, 31, 31));
  h.setCgram(17, bgr555(31, 0, 31));
  h.setCgram(33, bgr555(0, 31, 0));
  h.setCgram(65, bgr555(0, 0, 31));
  h.setCgram(97, bgr555(31, 31, 0));

  // Upload 2bpp solid tile 1 (color 1: p0=0xFF, p1=0x00) at VRAM word $0008 (byte $0010, tile 1 for 2bpp)
  h.setVramAddr(0x0008);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x00ff);
  // Upload 2bpp solid tile 2 (color 2: p0=0x00, p1=0xFF) at VRAM word $0010
  h.setVramAddr(0x0010);
  for (let r = 0; r < 8; r++) h.writeVramWord(0xff00);

  // Upload 4bpp solid tile 1 (color 1: p0=0xFF, p1=0, p2=0, p3=0) at CHR base $1000 (word $1010)
  h.setVramAddr(0x1010);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x00ff);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x0000);

  // Tilemaps:
  // BG1 map at word $2000 (SC = 0x21 -> 64x32 wide!), BG2 at $3000 (0x30), BG3 at $3400 (0x34), BG4 at $3800 (0x38)
  // Place BG1 tile 1 at (tx=0,ty=0) AND in right 32x32 screen at (tx=32,ty=0 -> word $2400)
  h.setVramAddr(0x2000); h.writeVramWord(0x2001); // BG1 high-prio tile 1 at (0,0)
  h.setVramAddr(0x2001); h.writeVramWord(0x2401); // BG1 high-prio pal 1 tile 1 at (1,0) (for Mode 1 test)
  h.setVramAddr(0x2400); h.writeVramWord(0x0001); // BG1 right-screen tile 1 at (32,0)
  // BG2 tile 1 at (tx=0..3, ty=0)
  h.setVramAddr(0x3000);
  for (let i = 0; i < 4; i++) h.writeVramWord(0x0001);
  // BG3 tile 1 at (tx=0..5, ty=0), and high-prio tile 2 at (tx=1, ty=0) for Mode 1 BG3-top test
  h.setVramAddr(0x3400);
  h.writeVramWord(0x0001);
  h.writeVramWord(0x2002); // High-prio tile 2 (col 2 = cyan in Mode 1)
  for (let i = 2; i < 6; i++) h.writeVramWord(0x0001);
  // BG4 tile 1 at (tx=0..7, ty=0) — make (tx=3, ty=0) high-prio to beat BG3 low-prio!
  h.setVramAddr(0x3800);
  for (let i = 0; i < 8; i++) h.writeVramWord(i === 4 ? 0x2001 : 0x0001);

  h.ldaImm(0x21); h.staAbs(0x2107); // BG1SC: word $2000, 64x32
  h.ldaImm(0x30); h.staAbs(0x2108); // BG2SC: word $3000
  h.ldaImm(0x34); h.staAbs(0x2109); // BG3SC: word $3400
  h.ldaImm(0x38); h.staAbs(0x210a); // BG4SC: word $3800
  h.ldaImm(0x00); h.staAbs(0x210b); // BG12NBA: BG1=$0000, BG2=$0000
  h.ldaImm(0x00); h.staAbs(0x210c); // BG34NBA: BG3=$0000, BG4=$0000
  h.ldaImm(0x00); h.staAbs(0x2105); // Mode 0
  h.ldaImm(0x0f); h.staAbs(0x212c); // TM = BG1|BG2|BG3|BG4
  h.ldaImm(0x0f); h.staAbs(0x2100); // Brightness 15

  // Loop: inspect Joypad1 ($4219):
  // bit 0 (Right) -> switch to Mode 1 normal (BGMODE=0x01, BG12NBA=0x11)
  // bit 1 (Left)  -> switch to Mode 1 BG3-top (BGMODE=0x09, BG12NBA=0x11)
  // bit 2 (Down)  -> Mode 0 with BG1HOFS = 256 (0x0100) testing 64x32 right-screen wrap
  const emitIfJoyBit = (mask, bodyFn) => {
    h.ldaAbs(0x4219);
    h.emit(0x89, mask); // BIT #mask
    const beqPos = h.code.length;
    h.emit(0xf0, 0x00); // BEQ skip
    const afterBeq = h.code.length;
    bodyFn();
    h.code[beqPos + 1] = (h.code.length - afterBeq) & 0xff;
  };
  const loopAddr = 0x8000 + h.code.length;
  emitIfJoyBit(0x01, () => {
    h.ldaImm(0x11); h.staAbs(0x210b);
    h.ldaImm(0x01); h.staAbs(0x2105); // Mode 1 normal
    h.ldaImm(0x07); h.staAbs(0x212c); // BG1|BG2|BG3
  });
  emitIfJoyBit(0x02, () => {
    h.ldaImm(0x11); h.staAbs(0x210b);
    h.ldaImm(0x09); h.staAbs(0x2105); // Mode 1 + BG3 high priority bit 3
    h.ldaImm(0x07); h.staAbs(0x212c);
  });
  emitIfJoyBit(0x04, () => {
    h.ldaImm(0x00); h.staAbs(0x210b);
    h.ldaImm(0x00); h.staAbs(0x2105); // Mode 0
    h.ldaImm(0x01); h.staAbs(0x212c); // BG1 only
    h.writeScroll(0x210d, 0x0100); // BG1HOFS = 256 -> wraps to right 32x32 screen!
  });
  h.emit(0x4c, loopAddr & 0xff, (loopAddr >> 8) & 0xff); // JMP loopAddr

  const rom = makeSnesLoRom(h.code);
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);

  // Frame 1: Mode 0 compositing all 4 layers with layer*32 palette offsets
  adapter.runFrame();
  let frame = adapter.getFrame();
  assert.deepEqual(readPixelRgb(frame, 2, 2), [255, 0, 0], "BG1 (tx=0) must be red (CGRAM 1)");
  assert.deepEqual(readPixelRgb(frame, 18, 2), [0, 255, 0], "BG2 (tx=2) must be green (CGRAM 33)");
  assert.deepEqual(readPixelRgb(frame, 34, 2), [255, 255, 0], "BG4 high-prio (tx=4) must beat BG3 low-prio -> yellow (CGRAM 97)");
  assert.deepEqual(readPixelRgb(frame, 42, 2), [0, 0, 255], "BG3 (tx=5) must be blue (CGRAM 65)");
  assert.deepEqual(readPixelRgb(frame, 50, 2), [255, 255, 0], "BG4 (tx=6) must be yellow (CGRAM 97)");

  // Frame 2: Mode 1 normal (BGMODE=0x01) -> BG1 high-prio pal 1 (magenta) beats BG3 high-prio (cyan) at tx=1 (x=10)
  adapter.setInput({ buttons: SNES_BUTTON.RIGHT });
  adapter.runFrame();
  frame = adapter.getFrame();
  assert.deepEqual(readPixelRgb(frame, 10, 2), [255, 0, 255], "Mode 1 normal: BG1 high-prio must cover BG3 high-prio");

  // Frame 3: Mode 1 BG3-top (BGMODE=0x09) -> BG3 high-prio (cyan) lifts ABOVE BG1 high-prio at tx=1 (x=10)
  adapter.setInput({ buttons: SNES_BUTTON.LEFT });
  adapter.runFrame();
  frame = adapter.getFrame();
  assert.deepEqual(readPixelRgb(frame, 10, 2), [0, 255, 255], "Mode 1 bit 3: BG3 high-prio must cover BG1 high-prio");

  // Frame 4: 64x32 tilemap wrap with BG1HOFS = 256 -> right screen tile (tx=32) appears at x=0..7
  adapter.setInput({ buttons: SNES_BUTTON.DOWN });
  adapter.runFrame();
  frame = adapter.getFrame();
  assert.deepEqual(readPixelRgb(frame, 2, 2), [255, 0, 0], "64x32 BG1HOFS=256 must sample right nametable screen");
  assert.deepEqual(readPixelRgb(frame, 10, 2), [0, 0, 0], "Empty tile on right screen must show backdrop");
});

test("SNES 544B OAM ($2101-$2104/$2138) renders 8x8/16x16 sprites with flip, 9-bit X, palette 128..255, and BG priority", () => {
  // Oracle: OAM low-byte latch + high-table writes + $2138 readback + 16x16 grid + H/V flip + negative X + priority vs BG1.
  const h = emit65816Helpers();
  h.emit(0x78, 0x18, 0xfb, 0xe2, 0x30);
  h.ldaImm(0x80); h.staAbs(0x2100);
  h.ldaImm(0x80); h.staAbs(0x2115);

  // CGRAM: backdrop=0 (black), BG1 col 1 = blue (0,0,31), OBJ pal 0 col 1 (129) = red, OBJ pal 2 col 1 (161) = green, OBJ pal 0 col 2 (130) = yellow
  h.setCgram(0, bgr555(0, 0, 0));
  h.setCgram(1, bgr555(0, 0, 31));
  h.setCgram(129, bgr555(31, 0, 0));
  h.setCgram(130, bgr555(31, 31, 0));
  h.setCgram(161, bgr555(0, 31, 0));

  // Upload asymmetric 4bpp tile 0 at VRAM $0000: top-left pixel (0,0) = color 1, all other pixels = color 2
  h.setVramAddr(0x0000);
  h.writeVramWord(0x7f80); // row 0: p0=0x80 (bit 7 = x=0 -> col 1), p1=0x7F (x=1..7 -> col 2)
  for (let r = 1; r < 8; r++) h.writeVramWord(0xff00); // rows 1..7: p0=0, p1=0xFF (col 2)
  for (let r = 0; r < 8; r++) h.writeVramWord(0x0000); // p2=0, p3=0

  // Upload solid color 1 4bpp tile 1 at VRAM word $0010 (for BG1 & 16x16 subtile (1,0))
  h.setVramAddr(0x0010);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x00ff);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x0000);

  // Upload solid color 1 4bpp tile 0x10 and 0x11 at VRAM words $0100 and $0110 (bottom row of 16x16 sprite!)
  h.setVramAddr(0x0100);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x00ff);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x0000);
  h.setVramAddr(0x0110);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x00ff);
  for (let r = 0; r < 8; r++) h.writeVramWord(0x0000);

  // BG1 tilemap at VRAM word $2000: place high-prio BG1 tile 1 at tx=4..7, ty=2 (x=32..63, y=16..23)
  h.setVramAddr(0x2000 + 2 * 32 + 4);
  for (let i = 0; i < 4; i++) h.writeVramWord(0x2001);

  // Configure OBSEL ($2101): size mode 0 (8x8 small / 16x16 large), name base 0 ($0000)
  h.ldaImm(0x00); h.staAbs(0x2101);
  // Hide all 128 sprites initially at Y=240 (0xF0)
  h.ldaImm(0x00); h.staAbs(0x2102);
  h.ldaImm(0x00); h.staAbs(0x2103);
  for (let i = 0; i < 128; i++) {
    // Low table 4 bytes per sprite (written in pairs)
    const entry = [0x00, 0xf0, 0x00, 0x00];
    if (i === 0) {
      // Sprite 0: 8x8 at (16, 16), tile 0, H-flip + V-flip (0xC0), prio 3 (0x30), pal 0 -> corner col 1 moves to (23, 23)!
      entry[0] = 16; entry[1] = 16; entry[2] = 0x00; entry[3] = 0xf0;
    } else if (i === 1) {
      // Sprite 1: 8x8 at (32, 16), tile 1, pal 2 (0x04), prio 0 (BEHIND BG1 high-prio!)
      entry[0] = 32; entry[1] = 16; entry[2] = 0x01; entry[3] = 0x04;
    } else if (i === 2) {
      // Sprite 2: 8x8 at (48, 16), tile 1, pal 2 (0x04), prio 3 (IN FRONT OF BG1 high-prio!)
      entry[0] = 48; entry[1] = 16; entry[2] = 0x01; entry[3] = 0x34;
    } else if (i === 3) {
      // Sprite 3: LARGE 16x16 at (80, 40), tile 0x00, pal 2 (0x04), prio 3 -> covers (80..95, 40..55)
      entry[0] = 80; entry[1] = 40; entry[2] = 0x00; entry[3] = 0x34;
    } else if (i === 4) {
      // Sprite 4: 8x8 at X = -4 (x_lo = 0xFC, X bit 8 = 1), Y = 40, tile 1, pal 0, prio 3 -> visible at x=0..3!
      entry[0] = 0xfc; entry[1] = 40; entry[2] = 0x01; entry[3] = 0x30;
    }
    for (const b of entry) {
      h.ldaImm(b); h.staAbs(0x2104);
    }
  }
  // Write high OAM table bytes 512..513:
  // Byte 512 covers sprites 0..3: sprite 3 large bit = bit 7 (0x80)
  // Byte 513 covers sprites 4..7: sprite 4 X-MSB = bit 0 (0x01)
  h.ldaImm(0x80); h.staAbs(0x2104);
  h.ldaImm(0x01); h.staAbs(0x2104);

  // Verify OAMDATAREAD ($2138) readback into WRAM $0000..$0004 (sprites 0's 4 bytes + high byte 512)
  h.ldaImm(0x00); h.staAbs(0x2102);
  h.ldaImm(0x00); h.staAbs(0x2103);
  for (let i = 0; i < 4; i++) {
    h.ldaAbs(0x2138); h.staDp(i);
  }
  h.ldaImm(0x00); h.staAbs(0x2102);
  h.ldaImm(0x01); h.staAbs(0x2103); // word $0100 -> byte 512
  h.ldaAbs(0x2138); h.staDp(4);

  h.ldaImm(0x01); h.staAbs(0x2105); // Mode 1
  h.ldaImm(0x20); h.staAbs(0x2107); // BG1SC = word $2000
  h.ldaImm(0x00); h.staAbs(0x210b); // BG1 CHR = $0000
  h.ldaImm(0x11); h.staAbs(0x212c); // TM = BG1 | OBJ
  h.ldaImm(0x0f); h.staAbs(0x2100); // Display on
  h.emit(0x80, 0xfe); // BRA -2

  const rom = makeSnesLoRom(h.code);
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  adapter.runFrame();

  // Check $2138 OAM readback
  const wram = adapter.readMemory(0, 8);
  assert.deepEqual([...wram.subarray(0, 5)], [16, 16, 0x00, 0xf0, 0x80], "$2138 OAMDATAREAD must return written OAM bytes");

  const frame = adapter.getFrame();
  // Sprite 0 (H+V flipped): original (0,0)=red moved to bottom-right (23,23); (16,16) is yellow
  assert.deepEqual(readPixelRgb(frame, 23, 23), [255, 0, 0], "H+V flipped sprite corner pixel must be red at (23,23)");
  assert.deepEqual(readPixelRgb(frame, 16, 16), [255, 255, 0], "H+V flipped sprite (16,16) must be yellow");
  // Sprite 1 (prio 0) behind BG1 high-prio (blue)
  assert.deepEqual(readPixelRgb(frame, 35, 18), [0, 0, 255], "OBJ priority 0 must be hidden behind BG1 high-prio");
  // Sprite 2 (prio 3) in front of BG1 high-prio (green, CGRAM 161)
  assert.deepEqual(readPixelRgb(frame, 51, 18), [0, 255, 0], "OBJ priority 3 must render in front of BG1 high-prio");
  // Sprite 3 (16x16 large): bottom-right tile (0x11) at (92, 52) is green
  assert.deepEqual(readPixelRgb(frame, 92, 52), [0, 255, 0], "16x16 large sprite bottom-right subtile must render");
  // Sprite 4 (X = -4): visible at x=3, y=42 (red), off at x=4, y=42 (black)
  assert.deepEqual(readPixelRgb(frame, 3, 42), [255, 0, 0], "9-bit negative X=-4 sprite right half must render at x=3");
  assert.deepEqual(readPixelRgb(frame, 4, 42), [0, 0, 0], "9-bit negative X=-4 sprite must end after x=3");

  // Save/load state roundtrip preserves OAM & sprite rendering bit-identically
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const hash = sha256Hex(frame.rgba);
  adapter.resetSameRom();
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(sha256Hex(adapter.getFrame().rgba), hash);
});

test("SNES Mode 7 affine rotation/screen-over + $2134-$2136 signed 16x8 hardware multiply", () => {
  // Oracle: M7A*i8(M7B>>8) matches signed 24-bit product at $2134-$2136; Mode 7 matrix transpose swaps world X and Y.
  const h = emit65816Helpers();
  h.emit(0x78, 0x18, 0xfb, 0xe2, 0x30);
  h.ldaImm(0x80); h.staAbs(0x2100);
  h.ldaImm(0x80); h.staAbs(0x2115);

  // Multiply test 1: M7A = -300 (0xFED4), M7B_hi = +50 (0x32) -> -15000 = 0xFFC568
  h.ldaImm(0xd4); h.staAbs(0x211b);
  h.ldaImm(0xfe); h.staAbs(0x211b);
  h.ldaImm(0x32); h.staAbs(0x211c);
  h.ldaAbs(0x2134); h.staDp(0);
  h.ldaAbs(0x2135); h.staDp(1);
  h.ldaAbs(0x2136); h.staDp(2);

  // Multiply test 2: M7A = 1234 (0x04D2), M7B_hi = -10 (0xF6) -> -12340 = 0xFFCFCC
  h.ldaImm(0xd2); h.staAbs(0x211b);
  h.ldaImm(0x04); h.staAbs(0x211b);
  h.ldaImm(0xf6); h.staAbs(0x211c);
  h.ldaAbs(0x2134); h.staDp(3);
  h.ldaAbs(0x2135); h.staDp(4);
  h.ldaAbs(0x2136); h.staDp(5);

  // Mode 7 palette: 0=black, 1=red, 2=green, 3=blue
  h.setCgram(0, bgr555(0, 0, 0));
  h.setCgram(1, bgr555(31, 0, 0));
  h.setCgram(2, bgr555(0, 31, 0));
  h.setCgram(3, bgr555(0, 0, 31));

  // Mode 7 VRAM high bytes = 8bpp tile pixels: tile 1 = all color 1 (red), tile 2 = all color 2 (green)
  // Tile 1 pixel words: 64..127 (0x0040..0x007F)
  h.setVramAddr(0x0040);
  for (let i = 0; i < 64; i++) {
    h.ldaImm(0x01); h.staAbs(0x2119); // high byte only, VMAIN increments on $2119
  }
  // Tile 2 pixel words: 128..191 (0x0080..0x00BF)
  h.setVramAddr(0x0080);
  for (let i = 0; i < 64; i++) {
    h.ldaImm(0x02); h.staAbs(0x2119);
  }

  // Mode 7 VRAM low bytes = 128x128 tilemap:
  // Place tile 1 (red) at map (2, 0) -> word 2
  h.ldaImm(0x00); h.staAbs(0x2115); // inc on $2118
  h.setVramAddr(0x0002);
  h.ldaImm(0x01); h.staAbs(0x2118);
  // Place tile 2 (green) at map (0, 2) -> word 2*128 = 256 (0x0100)
  h.setVramAddr(0x0100);
  h.ldaImm(0x02); h.staAbs(0x2118);

  // Configure Mode 7 transpose matrix (90 deg mirror: X_world = Y_screen, Y_world = X_screen):
  // M7A=0x0000, M7B=0x0100, M7C=0x0100, M7D=0x0000, M7X=0, M7Y=0, HOFS=0, VOFS=0, M7SEL=0x80 (OOB transparent)
  h.ldaImm(0x80); h.staAbs(0x211a); // M7SEL = screen-over transparent
  const writeM7 = (reg, v16) => {
    h.ldaImm(v16 & 0xff); h.staAbs(reg);
    h.ldaImm((v16 >> 8) & 0xff); h.staAbs(reg);
  };
  writeM7(0x211b, 0x0000); // M7A = 0
  writeM7(0x211c, 0x0100); // M7B = 1.0
  writeM7(0x211d, 0x0100); // M7C = 1.0
  writeM7(0x211e, 0x0000); // M7D = 0
  writeM7(0x211f, 0x0000); // M7X = 0
  writeM7(0x2120, 0x0000); // M7Y = 0
  writeM7(0x210d, 0x0000); // M7HOFS = 0
  writeM7(0x210e, 0x0000); // M7VOFS = 0

  h.ldaImm(0x07); h.staAbs(0x2105); // Mode 7
  h.ldaImm(0x01); h.staAbs(0x212c); // TM = BG1
  h.ldaImm(0x0f); h.staAbs(0x2100); // Display on
  h.emit(0x80, 0xfe); // BRA -2

  const rom = makeSnesLoRom(h.code);
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  adapter.runFrame();

  const wram = adapter.readMemory(0, 8);
  const prod1 = (wram[0] | (wram[1] << 8) | (wram[2] << 16)) << 8 >> 8;
  const prod2 = (wram[3] | (wram[4] << 8) | (wram[5] << 16)) << 8 >> 8;
  assert.equal(prod1, -15_000, "Signed 16x8 hardware multiply -300 * 50 must equal -15000");
  assert.equal(prod2, -12_340, "Signed 16x8 hardware multiply 1234 * -10 must equal -12340");

  const frame = adapter.getFrame();
  // World (16..23, 0..7) [red] transposed to screen (0..7, 16..23)
  assert.deepEqual(readPixelRgb(frame, 3, 19), [255, 0, 0], "Mode 7 transposed red tile must appear at screen (3,19)");
  // World (0..7, 16..23) [green] transposed to screen (16..23, 3)
  assert.deepEqual(readPixelRgb(frame, 19, 3), [0, 255, 0], "Mode 7 transposed green tile must appear at screen (19,3)");
  // Empty tile at (3,3) -> backdrop black
  assert.deepEqual(readPixelRgb(frame, 3, 3), [0, 0, 0], "Mode 7 empty tile must show backdrop");
});

test("SNES full 256-opcode SPC700 executes MUL/DIV/16-bit/stack/timers + 65816<->SPC700 port handshake", () => {
  // Oracle: 65816 uploads a real SPC700 program to ARAM $0300 via IPL; SPC700 computes MUL/DIV/ADDW/CALL/Timer2
  // and completes a live bidirectional $2140-$2143 port handshake with the 65816!
  // SPC700 program assembled at ARAM $0300:
  const spcProg = [
    0x20,                   // CLRP (Direct Page = $0000)
    0xcd, 0xef,             // MOV X, #$EF
    0xbd,                   // MOV SP, X
    // Test MUL YA: Y=13, A=25 -> YA = 325 = 0x0145 (A=0x45, Y=0x01)
    0x8d, 13,               // MOV Y, #13
    0xe8, 25,               // MOV A, #25
    0xcf,                   // MUL YA -> YA = 0x0145
    0xda, 0x10,             // MOVW $10, YA
    // Test 16-bit ADDW: add $000B -> 0x0150 (336)
    0x8f, 0x0b, 0x12,       // MOV $12, #$0B
    0x8f, 0x00, 0x13,       // MOV $13, #$00
    0x7a, 0x12,             // ADDW YA, $12 -> YA = 0x0150 (336)
    // Test DIV YA, X: 336 / 10 -> A = 33 (0x21), Y = 6
    0xcd, 10,               // MOV X, #10
    0x9e,                   // DIV YA, X -> A = 0x21, Y = 0x06
    0x2d,                   // PUSH A (save quotient 0x21)
    0x6d,                   // PUSH Y (save remainder 0x06)
    // Test CALL + RET + XCN + SET1: call subroutine at $0340
    0x3f, 0x40, 0x03,       // CALL $0340 -> returns A = 0xAB
    0xc4, 0x14,             // MOV $14, A
    // Enable SPC700 Timer 2 (64 kHz, target=1 -> 16 SPC cycles/tick)
    0x8f, 0x01, 0xfc,       // MOV $FC, #1 (T2TARGET = 1)
    0x8f, 0x04, 0xf1,       // MOV $F1, #$04 (enable Timer 2)
    // Poll $FF (T2OUT) until non-zero (timer genuinely ticks!)
    // poll_t2: MOV A, $FF; BEQ poll_t2 (-4)
    0xe4, 0xff,
    0xf0, 0xfc,             // BEQ -4
    0xc4, 0x15,             // MOV $15, A (save T2OUT >= 1)
    // Handshake: wait until 65816 writes $5A to $2140 (SPC reads $F4)
    // wait_cpu: MOV A, $F4; CMP A, #$5A; BNE wait_cpu (-6)
    0xe4, 0xf4,
    0x68, 0x5a,
    0xd0, 0xfa,             // BNE -6
    // Respond on ports $F5=quotient(0x21), $F6=rem(0x06), $F7=sub_res(0xAB), $F4=0xA5 (ack!)
    0xee,                   // POP Y (0x06)
    0xae,                   // POP A (0x21)
    0xc4, 0xf5,             // MOV $F5, A (0x21)
    0xcb, 0xf6,             // MOV $F6, Y (0x06)
    0xe4, 0x14,             // MOV A, $14 (0xAB)
    0xc4, 0xf7,             // MOV $F7, A (0xAB)
    0xe8, 0xa5,             // MOV A, #$A5
    0xc4, 0xf4,             // MOV $F4, A (0xA5 -> signals 65816!)
    0x2f, 0xfe,             // BRA -2 (idle)
  ];
  // Pad to $0340 (offset 0x40) for subroutine:
  while (spcProg.length < 0x40) spcProg.push(0x00);
  // Subroutine at $0340: MOV A, #$BA; XCN A (-> 0xAB); RET
  spcProg.push(0xe8, 0xba, 0x9f, 0x6f);

  const h = emit65816Helpers();
  h.emit(0x78, 0x18, 0xfb, 0xe2, 0x30); // SEI; CLC; XCE; SEP #$30
  // Upload spcProg to ARAM $0300 via IPL protocol
  h.ldaImm(0x00); h.staAbs(0x2142);
  h.ldaImm(0x03); h.staAbs(0x2143);
  h.ldaImm(0x01); h.staAbs(0x2141);
  h.ldaImm(0xcc); h.staAbs(0x2140);
  for (let i = 0; i < spcProg.length; i++) {
    h.ldaImm(spcProg[i]); h.staAbs(0x2141);
    h.ldaImm(i & 0xff); h.staAbs(0x2140);
  }
  // Launch SPC700 at $0300
  h.ldaImm(0x00); h.staAbs(0x2142);
  h.ldaImm(0x03); h.staAbs(0x2143);
  h.ldaImm(0x00); h.staAbs(0x2141);
  h.ldaImm((spcProg.length + 2) & 0xff); h.staAbs(0x2140);

  // Send handshake command $5A on $2140 and poll until SPC responds with $A5!
  h.ldaImm(0x5a); h.staAbs(0x2140);
  const pollAddr = 0x8000 + h.code.length;
  h.ldaAbs(0x2140);
  h.emit(0xc9, 0xa5); // CMP #$A5
  h.emit(0xd0, (pollAddr - (0x8000 + h.code.length + 2)) & 0xff); // BNE pollAddr

  // Store all 4 SPC response ports into WRAM $0000..$0003
  h.ldaAbs(0x2140); h.staDp(0);
  h.ldaAbs(0x2141); h.staDp(1);
  h.ldaAbs(0x2142); h.staDp(2);
  h.ldaAbs(0x2143); h.staDp(3);
  h.emit(0x80, 0xfe); // BRA -2

  const rom = makeSnesLoRom(h.code);
  const adapter = createSnesAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);

  adapter.runFrame();
  const wram = adapter.readMemory(0, 8);
  assert.equal(wram[0], 0xa5, "65816<->SPC700 handshake ack ($2140) must equal 0xA5");
  assert.equal(wram[1], 0x21, "SPC700 MUL+ADDW+DIV quotient ($2141) must equal 33 (0x21)");
  assert.equal(wram[2], 0x06, "SPC700 MUL+ADDW+DIV remainder ($2142) must equal 6");
  assert.equal(wram[3], 0xab, "SPC700 CALL+XCN+RET result ($2143) must equal 0xAB");

  // Save/load state roundtrip preserves SPC700 + timer state cleanly
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  adapter.resetSameRom();
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.deepEqual([...adapter.readMemory(0, 4)], [0xa5, 0x21, 0x06, 0xab]);
});

