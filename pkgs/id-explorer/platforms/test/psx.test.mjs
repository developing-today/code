import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  PSX_BUTTON,
  PSX_CORE_WASM_URL,
  PSX_FB_BYTES,
  PSX_HEIGHT,
  PSX_RAM_BYTES,
  PSX_SYSTEM_DESCRIPTOR,
  PSX_VRAM_BYTES,
  PSX_WIDTH,
  createAdapter,
  createPsxAdapter,
  validatePsxCoreWasm,
  validatePsxRom,
} from "../adapters/psx.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(HERE, "../fixtures/psx");
const ADAPTER_SRC_PATH = path.resolve(HERE, "../adapters/psx.mjs");

const CORE_WASM = new Uint8Array(fs.readFileSync(fileURLToPath(PSX_CORE_WASM_URL)));
const HOMEBREW_EXE = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.exe")));

function readU32Le(bytes, off) {
  return (
    (bytes[off] | (bytes[off + 1] << 8) | (bytes[off + 2] << 16) | (bytes[off + 3] << 24)) >>> 0
  );
}

// Oracle: System descriptor, Contract #3 factory parity, and cartridge manifest schema.
test("PSX descriptor, Contract #3 parity, and fixture manifest are valid", () => {
  const descCheck = validateSystemDescriptor(PSX_SYSTEM_DESCRIPTOR);
  assert.equal(descCheck.ok, true, JSON.stringify(descCheck));
  assert.equal(PSX_SYSTEM_DESCRIPTOR.systemId, "psx");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.profileId, "psx-homebrew");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.runtimeKind, "cartridge-machine");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.rocAppPlatform, false);
  assert.equal(PSX_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/psx/");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.license.spdx, "MIT");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.license.upstreamUrl, "https://github.com/allkern/psxe");
  assert.equal(PSX_SYSTEM_DESCRIPTOR.license.revision, "8459c63ed78c703f46e3c51daa65a2fdf96d02e6");

  // Contract #3 factory invocations
  for (const args of [
    [],
    [null],
    [{}],
    [{ seed: 42 }],
    [{ systemId: "psx" }],
    [{ descriptor: PSX_SYSTEM_DESCRIPTOR }],
    [PSX_SYSTEM_DESCRIPTOR],
  ]) {
    const adapter = createAdapter(...args);
    assertAdapterContract(adapter);
    const diag = adapter.getDiagnostics();
    const diagCheck = validateDiagnostics(diag);
    assert.equal(diagCheck.ok, true, JSON.stringify(diagCheck));
    assert.equal(diag.stepMode, "instruction");
    assert.equal(diag.instructionStep, true);
    assert.equal(diag.executionTier, "browser-wasm-sync");
  }

  // Reject wrong systemId, unknown option, and revoked Proxy
  assert.throws(() => createAdapter({ systemId: "gba" }));
  assert.throws(() => createAdapter({ unknownOption: 1 }));
  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  assert.throws(() => createAdapter(proxy), TypeError);

  // Fixture manifest validation
  const manifest = JSON.parse(fs.readFileSync(path.join(FIXTURES_DIR, "manifest.json"), "utf8"));
  assert.ok(Array.isArray(manifest) && manifest.length >= 1);
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, JSON.stringify(res));
  }
});

// Oracle: Adapter source contains zero ambient Node/browser/nondeterminism APIs.
test("PSX adapter enforces zero ambient Node/network/nondeterminism APIs", () => {
  const src = fs.readFileSync(ADAPTER_SRC_PATH, "utf8");
  const forbidden = [
    /node:/,
    /getBuiltinModule/,
    /readFileSync/,
    /\brequire\s*\(/,
    /\beval\s*\(/,
    /new\s+Function\s*\(/,
    /child_process/,
    /\bfetch\s*\(/,
    /Math\.random\s*\(/,
    /Date\.now\s*\(/,
    /\bprocess\./,
  ];
  for (const re of forbidden) {
    assert.equal(re.test(src), false, `Forbidden pattern matched in adapters/psx.mjs: ${re}`);
  }
});

// Oracle: Compiled Zig WASM core is strictly import-free, bounded <= 16 MiB, and negative WASMs are rejected.
test("PSX WASM core is import-free and negative WASM fixtures are rejected", () => {
  const coreCheck = validatePsxCoreWasm(CORE_WASM);
  assert.equal(coreCheck.ok, true, JSON.stringify(coreCheck));
  assert.ok(coreCheck.declaredPages * 65_536 <= PSX_SYSTEM_DESCRIPTOR.limits.maxMemoryBytes);

  const mod = new WebAssembly.Module(CORE_WASM);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  const badImport = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-import.wasm")));
  assert.equal(validatePsxCoreWasm(badImport).code, "imports_forbidden");

  const oversizedMem = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "oversized-mem.wasm")));
  assert.equal(validatePsxCoreWasm(oversizedMem).code, "memory_too_large");

  const startSec = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "start-section.wasm")));
  assert.equal(validatePsxCoreWasm(startSec).code, "start_section_forbidden");

  // Adapter also rejects missing coreWasmBytes when loading
  const adapter = createAdapter();
  const missingRes = adapter.load(HOMEBREW_EXE);
  assert.equal(missingRes.ok, false);
  assert.equal(missingRes.code, "missing_core_wasm");
});

// Oracle: PS-X EXE validator rejects empty, truncated, bad-magic, bad-load-addr, and oversized ROMs.
test("PS-X EXE validation accepts homebrew.exe and rejects all negative ROM fixtures", () => {
  const okRes = validatePsxRom(HOMEBREW_EXE);
  assert.equal(okRes.ok, true, JSON.stringify(okRes));
  assert.equal(okRes.initialPc, 0x80010000);
  assert.equal(okRes.loadAddr, 0x80010000);

  const cases = [
    ["empty.exe", "empty_rom"],
    ["truncated.exe", "truncated_rom"],
    ["bad-magic.exe", "bad_magic"],
    ["bad-load-addr.exe", "invalid_load_addr"],
    ["oversized.exe", "rom_too_large"],
  ];
  const adapter = createAdapter({ coreWasmBytes: CORE_WASM });
  for (const [file, expectedCode] of cases) {
    const bytes = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, file)));
    const val = validatePsxRom(bytes);
    assert.equal(val.ok, false, `${file} should fail validatePsxRom`);
    assert.equal(val.code, expectedCode, `${file} expected ${expectedCode}, got ${val.code}`);

    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false, `${file} should fail adapter.load`);
    assert.equal(loadRes.code, expectedCode);
  }
});

// Oracle: Real MIPS R3000A instruction stepping, GPU GP0 rendering, and RAM counter progression.
test("PSX core executes real MIPS R3000A instructions, steps PC/cycles, and paints non-blank 320x240 frames", () => {
  const romMut = new Uint8Array(HOMEBREW_EXE);
  const coreMut = new Uint8Array(CORE_WASM);
  const adapter = createPsxAdapter({ coreWasmBytes: coreMut });

  const loadRes = adapter.load(romMut, { cartId: "psx/homebrew-beacon" });
  assert.equal(loadRes.ok, true, JSON.stringify(loadRes));

  // Mutate caller buffers after load to verify defensive cloning
  romMut.fill(0);
  coreMut.fill(0);

  const d0 = adapter.getDebugState();
  assert.equal(d0.pc, 0x80010000);
  assert.equal(d0.registers.r0, 0);
  assert.equal(d0.registers.r28, 0x80020000);

  // Single-instruction stepping advances PC and cycles
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.ran, true);
  assert.equal(s1.pc, 0x80010004);
  assert.ok(s1.cycles > 0);

  // Run 2 full frames
  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.ran, true);
  assert.equal(f1.frameCount, 1);

  const frame = adapter.getFrame();
  assert.equal(frame.width, PSX_WIDTH);
  assert.equal(frame.height, PSX_HEIGHT);
  assert.equal(frame.rgba.length, PSX_FB_BYTES);

  // Verify non-blank multi-color frame (navy bg + cyan border + triangle + amber beacon)
  const uniqueColors = new Set();
  for (let i = 0; i < frame.rgba.length; i += 4) {
    assert.equal(frame.rgba[i + 3], 255);
    uniqueColors.add((frame.rgba[i] << 16) | (frame.rgba[i + 1] << 8) | frame.rgba[i + 2]);
  }
  assert.ok(uniqueColors.size >= 4, `Expected >= 4 distinct rendered colors, got ${uniqueColors.size}`);

  // Verify main RAM frameCounter at 0x00020000 incremented
  const ram0 = adapter.readMemory(0x00020000, 16);
  assert.equal(readU32Le(ram0, 0), 1); // frameCounter == 1
  assert.equal(readU32Le(ram0, 4), 144); // beaconX == 144
  assert.equal(readU32Le(ram0, 8), 104); // beaconY == 104
  assert.equal(readU32Le(ram0, 12), 0); // colorIdx == 0

  const f2 = adapter.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.frameCount, 2);
  assert.equal(readU32Le(adapter.readMemory(0x00020000, 4), 0), 2);
});

// Oracle: Joypad MMIO 0x1F801040 input visibly changes rendered pixels and main RAM state.
test("PSX Joypad input updates main RAM beacon coordinates/color and changes framebuffer", () => {
  const adapter = createAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_EXE).ok, true);

  adapter.runFrame();
  const baseHash = sha256Hex(adapter.getFrame().rgba);

  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("ArrowDown"), true);
  assert.equal(adapter.keyDown("z"), true); // Cross cycles color
  adapter.runFrame();
  assert.equal(adapter.keyUp("z"), true);
  assert.equal(adapter.keyUp("ArrowRight"), true);
  assert.equal(adapter.keyUp("ArrowDown"), true);

  const movedHash = sha256Hex(adapter.getFrame().rgba);
  assert.notEqual(movedHash, baseHash, "Input must visibly change rendered framebuffer");

  const ram = adapter.readMemory(0x00020000, 20);
  assert.equal(readU32Le(ram, 4), 148); // beaconX moved 144 -> 148
  assert.equal(readU32Le(ram, 8), 108); // beaconY moved 104 -> 108
  assert.equal(readU32Le(ram, 12), 1); // colorIdx cycled 0 -> 1
  assert.equal(readU32Le(ram, 16), PSX_BUTTON.RIGHT | PSX_BUTTON.DOWN | PSX_BUTTON.CROSS);
});

// Oracle: Atomic id.vm-save/v1 snapshot/restore round-trip and non-destructive rejection of invalid envelopes.
test("PSX snapshot/restore round-trips state and rolls back atomically on invalid envelopes", () => {
  const adapter = createAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_EXE).ok, true);

  adapter.runFrame();
  adapter.keyDown("ArrowRight");
  adapter.runFrame();
  adapter.keyUp("ArrowRight");

  const snapRes = adapter.snapshot();
  assert.equal(snapRes.ok, true);
  const savedHash = sha256Hex(adapter.getFrame().rgba);
  const savedRam = new Uint8Array(adapter.readMemory(0x00020000, 32));
  const savedFrameCount = adapter.getDiagnostics().frameCount;

  // Advance further with different input
  adapter.keyDown("ArrowLeft");
  adapter.keyDown("z");
  adapter.runFrame();
  adapter.runFrame();
  const divergedHash = sha256Hex(adapter.getFrame().rgba);
  assert.notEqual(divergedHash, savedHash);

  // Reject wrong systemId, future stateVersion, and tampered base64 non-destructively
  const wrongSys = structuredClone(snapRes.envelope);
  wrongSys.systemId = "gba";
  assert.equal(adapter.restore(wrongSys).ok, false);

  const futureVer = structuredClone(snapRes.envelope);
  futureVer.stateVersion = 99;
  assert.equal(adapter.restore(futureVer).ok, false);

  const tampered = structuredClone(snapRes.envelope);
  tampered.payload.stateSha256 = "0".repeat(64);
  assert.equal(adapter.restore(tampered).ok, false);
  // Live state must remain unchanged after rejected restores
  assert.equal(sha256Hex(adapter.getFrame().rgba), divergedHash);

  // Valid restore succeeds and restores exact framebuffer + RAM + frameCount
  const restoreRes = adapter.restore(snapRes.envelope);
  assert.equal(restoreRes.ok, true, JSON.stringify(restoreRes));
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedHash);
  assert.deepEqual(adapter.readMemory(0x00020000, 32), savedRam);
  assert.equal(adapter.getDiagnostics().frameCount, savedFrameCount);
});

// Oracle: Reset idempotency and cross-instance determinism.
test("PSX resetSameRom is idempotent and two independent runs are bit-identical", () => {
  const a1 = createAdapter({ coreWasmBytes: CORE_WASM });
  const a2 = createAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(a1.load(HOMEBREW_EXE).ok, true);
  assert.equal(a2.load(HOMEBREW_EXE).ok, true);

  for (const a of [a1, a2]) {
    a.runFrame();
    a.keyDown("ArrowRight");
    a.keyDown("z");
    a.runFrame();
    a.keyUp("z");
    a.runFrame();
  }

  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(a2.getFrame().rgba));
  assert.deepEqual(a1.readMemory(0x00020000, 64), a2.readMemory(0x00020000, 64));

  // Reset a1 and re-run same sequence -> identical output
  assert.equal(a1.resetSameRom().ok, true);
  assert.equal(a1.getDiagnostics().frameCount, 0);
  a1.runFrame();
  a1.keyDown("ArrowRight");
  a1.keyDown("z");
  a1.runFrame();
  a1.keyUp("z");
  a1.runFrame();
  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(a2.getFrame().rgba));

  // Eject clears state
  a1.eject();
  assert.equal(a1.getDiagnostics().loaded, false);
  assert.equal(a1.readMemory(0, 16).length, 0);
});

// Oracle: Contract #4 Live Debug API (getDebugState, readMemory, getVramSnapshot) stays separate from getDiagnostics.
test("PSX Live Debug API returns clamped memory, registers, and VRAM snapshot without leaking to diagnostics", () => {
  const adapter = createAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_EXE).ok, true);
  adapter.runFrame();

  const dbg = adapter.getDebugState();
  assert.equal(typeof dbg.pc, "number");
  assert.equal(typeof dbg.sp, "number");
  assert.equal(dbg.memorySize, PSX_RAM_BYTES);
  assert.equal(dbg.vramSize, PSX_VRAM_BYTES);
  assert.equal(dbg.registers.r0, 0);
  assert.ok(dbg.cycleCount > 0);
  assert.equal(dbg.frameCount, 1);
  assert.ok(Array.isArray(dbg.regions) && dbg.regions[0].name === "main_ram");

  // Clamping behavior on readMemory
  assert.equal(adapter.readMemory(-10, 16).length, 16);
  assert.equal(adapter.readMemory(PSX_RAM_BYTES - 8, 64).length, 8);
  assert.equal(adapter.readMemory(PSX_RAM_BYTES + 100, 16).length, 0);

  // VRAM snapshot matches rendered framebuffer
  const vramSnap = adapter.getVramSnapshot();
  assert.equal(vramSnap.width, PSX_WIDTH);
  assert.equal(vramSnap.height, PSX_HEIGHT);
  assert.equal(vramSnap.pixels.length, PSX_FB_BYTES);
  assert.deepEqual(vramSnap.pixels, adapter.getFrame().rgba);

  // Diagnostics strictly obeys ALLOWED_DIAGNOSTIC_KEYS (no registers/ram/vram leaked)
  const diag = adapter.getDiagnostics();
  const diagCheck = validateDiagnostics(diag);
  assert.equal(diagCheck.ok, true, JSON.stringify(diagCheck));
  assert.equal("registers" in diag, false);
  assert.equal("memorySize" in diag, false);
});
