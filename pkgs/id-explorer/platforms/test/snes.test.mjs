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
  assert.equal(SNES_SYSTEM_DESCRIPTOR.license.upstreamUrl, "https://github.com/angelo-wf/LakeSnes");
  assert.equal(SNES_SYSTEM_DESCRIPTOR.license.revision, "9db90b86e46a377609305e298dd92d71cd1d4c8a");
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
