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
  assert.equal(
    PSX_SYSTEM_DESCRIPTOR.license.upstreamUrl,
    "https://github.com/allkern/psxe/tree/8459c63ed78c703f46e3c51daa65a2fdf96d02e6",
  );
  assert.equal(PSX_SYSTEM_DESCRIPTOR.license.revision, "8459c63ed78c703f46e3c51daa65a2fdf96d02e6");
  assert.equal(
    PSX_SYSTEM_DESCRIPTOR.license.vendorUrl,
    "https://github.com/developing-today-vendored/psxe/tree/8459c63ed78c703f46e3c51daa65a2fdf96d02e6",
  );
  assert.equal(
    PSX_SYSTEM_DESCRIPTOR.license.licenseUrl,
    "https://github.com/allkern/psxe/blob/8459c63ed78c703f46e3c51daa65a2fdf96d02e6/LICENSE",
  );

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
  // RFC 4648 oracle: same bytes, different alphabet. Buffer accepts both
  // spellings but only the standard one belongs in a save envelope.
  const alias = structuredClone(snapRes.envelope);
  const canonical = alias.payload.stateBase64;
  const alternate = canonical.replace(/[+/]/, (c) => c === "+" ? "-" : "_");
  assert.notEqual(alternate, canonical);
  assert.deepEqual(Buffer.from(alternate, "base64"), Buffer.from(canonical, "base64"));
  alias.payload.stateBase64 = alternate;
  assert.equal(adapter.restore(alias).code, "corrupt_state");
  alias.payload.stateBase64 = canonical.slice(0, 12) + "!" + canonical.slice(13);
  assert.equal(adapter.restore(alias).code, "corrupt_state");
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

// ============================================================================
// Genuine Hardware Subsystem Unit Tests (GPU GP0, GTE, DMA, CD-ROM)
// ============================================================================

const PR = {
  zero: 0, at: 1, v0: 2, v1: 3, a0: 4, a1: 5, a2: 6, a3: 7,
  t0: 8, t1: 9, t2: 10, t3: 11, t4: 12, t5: 13, t6: 14, t7: 15,
  s0: 16, s1: 17, s2: 18, s3: 19, s4: 20, s5: 21, s6: 22, s7: 23,
  gp: 28, sp: 29, fp: 30, ra: 31,
};

function pR(rs, rt, rd, sa, fn) {
  return (((rs & 31) << 21) | ((rt & 31) << 16) | ((rd & 31) << 11) | ((sa & 31) << 6) | (fn & 63)) >>> 0;
}
function pI(op, rs, rt, imm) {
  return (((op & 63) << 26) | ((rs & 31) << 21) | ((rt & 31) << 16) | (imm & 0xffff)) >>> 0;
}
function pCop2Move(rs, rt, rd) {
  return ((0x12 << 26) | ((rs & 31) << 21) | ((rt & 31) << 16) | ((rd & 31) << 11)) >>> 0;
}
function pGteCmd(flagsAndFunc) {
  return ((0x12 << 26) | (1 << 25) | (flagsAndFunc & 0x01ffffff)) >>> 0;
}

const pm = {
  nop: () => 0,
  brk: () => pR(0, 0, 0, 0, 0x0d),
  addiu: (rt, rs, imm) => pI(0x09, rs, rt, imm),
  andi: (rt, rs, imm) => pI(0x0c, rs, rt, imm),
  ori: (rt, rs, imm) => pI(0x0d, rs, rt, imm),
  lui: (rt, imm) => pI(0x0f, 0, rt, imm),
  lb: (rt, off, rs) => pI(0x20, rs, rt, off),
  lbu: (rt, off, rs) => pI(0x24, rs, rt, off),
  lw: (rt, off, rs) => pI(0x23, rs, rt, off),
  sb: (rt, off, rs) => pI(0x28, rs, rt, off),
  sw: (rt, off, rs) => pI(0x2b, rs, rt, off),
  mfc2: (rt, rd) => pCop2Move(0x00, rt, rd),
  cfc2: (rt, rd) => pCop2Move(0x02, rt, rd),
  mtc2: (rt, rd) => pCop2Move(0x04, rt, rd),
  ctc2: (rt, rd) => pCop2Move(0x06, rt, rd),
  lwc2: (rt, off, rs) => pI(0x32, rs, rt, off),
  swc2: (rt, off, rs) => pI(0x3a, rs, rt, off),
  gte: (f) => pGteCmd(f),
};

function buildCustomPsxExe(emitFn) {
  const words = [];
  const emit = (w) => words.push(w >>> 0);
  const li = (rt, val) => {
    const u = val >>> 0;
    const hi = (u >>> 16) & 0xffff;
    const lo = u & 0xffff;
    if (hi === 0) emit(pm.ori(rt, PR.zero, lo));
    else if (lo === 0) emit(pm.lui(rt, hi));
    else { emit(pm.lui(rt, hi)); emit(pm.ori(rt, rt, lo)); }
  };
  const gp0 = (s0Reg, word) => { li(PR.t0, word); emit(pm.sw(PR.t0, 0x1810, s0Reg)); };
  const gp1 = (s0Reg, word) => { li(PR.t0, word); emit(pm.sw(PR.t0, 0x1814, s0Reg)); };
  emitFn({ emit, li, gp0, gp1 });

  const textSize = Math.max(4, Math.ceil((words.length * 4) / 2048) * 2048);
  const buf = new Uint8Array(2048 + textSize);
  const dv = new DataView(buf.buffer);
  const magic = "PS-X EXE";
  for (let i = 0; i < 8; i++) buf[i] = magic.charCodeAt(i);
  dv.setUint32(0x10, 0x80010000, true); // initial PC
  dv.setUint32(0x14, 0x80020000, true); // initial GP
  dv.setUint32(0x18, 0x80010000, true); // load addr
  dv.setUint32(0x1c, textSize, true); // text size
  dv.setUint32(0x30, 0x801ffff0, true); // SP base
  for (let i = 0; i < words.length; i++) {
    dv.setUint32(2048 + i * 4, words[i], true);
  }
  return buf;
}

test("PSX GPU GP0 renders Gouraud tri, 4bpp/8bpp CLUT & 15bpp semi-transparent textured quads, lines/polylines, VRAM blit & VRAM->CPU readout", () => {
  // Oracle: Real PS-X EXE uploads 4bpp/8bpp/15bpp textures + CLUTs to VRAM, draws Gouraud
  // tri, 4bpp/8bpp/15bpp textured primitives (with transparency + semi-transparency),
  // Gouraud line & polyline, blits via 0x80, and reads back via 0xC0 GPUREAD.
  const exe = buildCustomPsxExe(({ emit, li, gp0, gp1 }) => {
    emit(pm.lui(PR.s0, 0x1f80)); // $s0 = 0x1F800000 IO base
    gp1(PR.s0, 0x00000000); // GP1 Reset
    gp1(PR.s0, 0x05000000); // Display start (0,0)
    gp1(PR.s0, 0x03000000); // Display enable
    gp0(PR.s0, 0xe3000000); // Clip (0,0)
    gp0(PR.s0, (0xe4 << 24) | (239 << 10) | 319); // Clip (319,239)
    gp0(PR.s0, 0xe5000000); // Offset (0,0)
    // Clear 320x240 to dark green (R=0, G=128, B=0 -> 0x02008000)
    gp0(PR.s0, 0x02008000); gp0(PR.s0, 0x00000000); gp0(PR.s0, (240 << 16) | 320);

    // 1. Upload 4bpp CLUT at VRAM (0, 256) (clutWord = (256<<6)|0 = 0x4000):
    //    idx 0 = 0x0000 (transparent), idx 1 = 0x001F (pure red BGR555), idx 2 = 0x7C00 (pure blue)
    gp0(PR.s0, 0xa0000000); gp0(PR.s0, (256 << 16) | 0); gp0(PR.s0, (1 << 16) | 4);
    gp0(PR.s0, (0x001f << 16) | 0x0000); // idx0=transparent, idx1=red
    gp0(PR.s0, (0x03e0 << 16) | 0x7c00); // idx2=blue, idx3=green

    // Upload 4x2 4bpp texture at VRAM (320, 0) -> page_x = 5 (5*64=320), page_y = 0, depth = 0 (4bpp)
    // Each 16-bit halfword holds 4 pixels: nibble0=idx0(transp), nibble1=idx1(red), nibble2=idx2(blue), nibble3=idx1(red) -> 0x1210
    gp0(PR.s0, 0xa0000000); gp0(PR.s0, (0 << 16) | 320); gp0(PR.s0, (2 << 16) | 1);
    gp0(PR.s0, (0x1210 << 16) | 0x1210);

    // Draw 4bpp CLUT textured quad (0x2D raw) at (10,10)..(14,12)
    const clut4 = 256 << 6;
    const tpage4 = 5; // page_x=5, page_y=0, depth=0 (4bpp)
    gp0(PR.s0, 0x2d808080);
    gp0(PR.s0, (10 << 16) | 10); gp0(PR.s0, (clut4 << 16) | 0x0000); // (0,0)
    gp0(PR.s0, (10 << 16) | 14); gp0(PR.s0, (tpage4 << 16) | 0x0004); // (4,0)
    gp0(PR.s0, (12 << 16) | 10); gp0(PR.s0, 0x0200); // (0,2)
    gp0(PR.s0, (12 << 16) | 14); gp0(PR.s0, 0x0204); // (4,2)

    // 2. Upload 8bpp CLUT at VRAM (0, 257) (clutWord = (257<<6)|0): idx 5 = pure yellow (R31,G31,B0 = 0x03FF)
    gp0(PR.s0, 0xa0000000); gp0(PR.s0, (257 << 16) | 0); gp0(PR.s0, (1 << 16) | 6);
    gp0(PR.s0, 0); gp0(PR.s0, 0); gp0(PR.s0, (0x03ff << 16) | 0);
    // Upload 8x8 8bpp texture at VRAM (384, 0) -> page_x=6, depth=1 (8bpp = 1<<7): all pixels = index 5
    gp0(PR.s0, 0xa0000000); gp0(PR.s0, (0 << 16) | 384); gp0(PR.s0, (8 << 16) | 4);
    for (let i = 0; i < 16; i++) gp0(PR.s0, 0x05050505);
    // Set texpage 8bpp at page_x=6 via 0xE1, draw 8x8 textured sprite 0x74 (modulated by 0x808080 = 1.0x) at (30, 10)
    gp0(PR.s0, (0xe1 << 24) | (1 << 7) | 6);
    gp0(PR.s0, 0x74808080);
    gp0(PR.s0, (10 << 16) | 30);
    gp0(PR.s0, ((257 << 6) << 16) | 0x0000);

    // 3. Upload 15bpp direct texture at VRAM (448, 0) -> page_x=7, depth=2 (15bpp = 2<<7), semi_mode=0 (0.5B+0.5F)
    //    Texel = 0x801F (pure red with STP bit 15 = 1 so semi-transparency blends with dark-green bg!)
    gp0(PR.s0, 0xa0000000); gp0(PR.s0, (0 << 16) | 448); gp0(PR.s0, (4 << 16) | 4);
    for (let i = 0; i < 8; i++) gp0(PR.s0, 0x801f801f);
    // Draw 15bpp semi-transparent raw textured quad (0x2F) at (50, 10)..(54, 14)
    const tpage15 = (2 << 7) | 7; // depth=15bpp, semi_mode=0 (0.5B+0.5F), page_x=7
    gp0(PR.s0, 0x2f808080);
    gp0(PR.s0, (10 << 16) | 50); gp0(PR.s0, 0x0000);
    gp0(PR.s0, (10 << 16) | 54); gp0(PR.s0, (tpage15 << 16) | 0x0004);
    gp0(PR.s0, (14 << 16) | 50); gp0(PR.s0, 0x0400);
    gp0(PR.s0, (14 << 16) | 54); gp0(PR.s0, 0x0404);

    // 4. Gouraud Shaded Triangle (0x30): (100,20) Red, (140,20) Blue, (120,60) White
    gp0(PR.s0, 0x300000ff); gp0(PR.s0, (20 << 16) | 100);
    gp0(PR.s0, 0x00ff0000); gp0(PR.s0, (20 << 16) | 140);
    gp0(PR.s0, 0x00ffffff); gp0(PR.s0, (60 << 16) | 120);

    // 5. Monochrome Polyline (0x48): pure white from (10,100) -> (20,100) -> (20,110), end 0x55555555
    gp0(PR.s0, 0x48ffffff);
    gp0(PR.s0, (100 << 16) | 10);
    gp0(PR.s0, (100 << 16) | 20);
    gp0(PR.s0, (110 << 16) | 20);
    gp0(PR.s0, 0x55555555);

    // 6. VRAM -> VRAM Blit (0x80): copy 8x8 yellow sprite from (30,10) to (30,50)
    gp0(PR.s0, 0x80000000);
    gp0(PR.s0, (10 << 16) | 30);
    gp0(PR.s0, (50 << 16) | 30);
    gp0(PR.s0, (8 << 16) | 8);

    // 7. VRAM -> CPU Readout (0xC0): read 2x1 pixels at (10,10) -> [bg_green, red] via GPUREAD 0x1F801810
    gp0(PR.s0, 0xc0000000);
    gp0(PR.s0, (10 << 16) | 10);
    gp0(PR.s0, (1 << 16) | 2);
    emit(pm.lw(PR.t1, 0x1810, PR.s0));
    emit(pm.sw(PR.t1, 0x00, PR.gp)); // Store readback word at RAM 0x00020000
    emit(pm.brk());
  });

  const adapter = createPsxAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(exe).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const fb = adapter.getFrame().rgba;
  const pxAt = (x, y) => {
    const o = (y * PSX_WIDTH + x) * 4;
    return [fb[o], fb[o + 1], fb[o + 2]];
  };

  // 4bpp CLUT quad at (10,10): (10,10)=transparent -> dark green bg! (11,10)=red, (12,10)=blue
  assert.ok(pxAt(10, 10)[1] > 100 && pxAt(10, 10)[0] === 0, `Transparent texel must preserve dark green bg, got ${pxAt(10, 10)}`);
  assert.deepEqual(pxAt(11, 10), [255, 0, 0], "4bpp CLUT idx 1 must be pure red");
  assert.deepEqual(pxAt(12, 10), [0, 0, 255], "4bpp CLUT idx 2 must be pure blue");

  // 8bpp CLUT sprite at (32,12) -> pure yellow (255, 255, 0)
  assert.deepEqual(pxAt(32, 12), [255, 255, 0], "8bpp CLUT sprite must render yellow");
  // VRAM->VRAM blit copied yellow sprite to (32,52)
  assert.deepEqual(pxAt(32, 52), [255, 255, 0], "GP0 0x80 VRAM blit must copy pixels to (32,52)");

  // 15bpp semi-transparent blend (0.5*darkGreen(0,16,0) + 0.5*red(31,0,0) -> (15,8,0) in 5-bit)
  const semiPx = pxAt(52, 12);
  assert.ok(semiPx[0] >= 110 && semiPx[0] <= 140 && semiPx[1] >= 55 && semiPx[1] <= 80, `Expected 0.5*B+0.5*F semi-transparent blend, got ${semiPx}`);

  // Gouraud triangle center (120,33) has mixed R, G, B
  const gCenter = pxAt(120, 33);
  assert.ok(gCenter[0] > 100 && gCenter[1] > 50 && gCenter[2] > 100, `Gouraud tri center must interpolate RGB, got ${gCenter}`);

  // Monochrome polyline pixels along (15,100) and (20,105)
  assert.deepEqual(pxAt(15, 100), [255, 255, 255], "Polyline horizontal segment pixel");
  assert.deepEqual(pxAt(20, 105), [255, 255, 255], "Polyline vertical segment pixel");

  // VRAM->CPU 0xC0 readout word at RAM 0x00020000: low16 = dark green (16<<5 = 0x0200), high16 = red (0x001F)
  const readWord = readU32Le(adapter.readMemory(0x00020000, 4), 0);
  assert.equal(readWord & 0xffff, 0x0200, "GPUREAD low halfword must be bg green BGR555 0x0200");
  assert.equal((readWord >>> 16) & 0xffff, 0x001f, "GPUREAD high halfword must be red BGR555 0x001F");
});

test("PSX GTE (COP2) computes exact fixed-point RTPT, NCLIP, AVSZ3, MVMVA, LZCS/LZCR, and IRGB/ORGB", () => {
  // Oracle: Real COP2 instructions project 3D vertices via RTPT, compute backface cross
  // product via NCLIP, average Z via AVSZ3, transform via MVMVA, and verify LZCR/ORGB.
  const exe = buildCustomPsxExe(({ emit, li }) => {
    // Load Identity Rotation Matrix: RT11=RT22=RT33=4096 (0x1000)
    li(PR.t0, 0x00001000); emit(pm.ctc2(PR.t0, 0)); // RT11=4096, RT12=0
    emit(pm.ctc2(PR.zero, 1)); // RT13=0, RT21=0
    li(PR.t0, 0x00001000); emit(pm.ctc2(PR.t0, 2)); // RT22=4096, RT23=0
    emit(pm.ctc2(PR.zero, 3)); // RT31=0, RT32=0
    li(PR.t0, 0x00001000); emit(pm.ctc2(PR.t0, 4)); // RT33=4096

    // Translation TR = (0, 0, 400)
    emit(pm.ctc2(PR.zero, 5));
    emit(pm.ctc2(PR.zero, 6));
    li(PR.t0, 400); emit(pm.ctc2(PR.t0, 7));

    // Screen offsets OFX = 160<<16, OFY = 120<<16, H = 200, ZSF3 = 0x0555
    li(PR.t0, 160 << 16); emit(pm.ctc2(PR.t0, 24));
    li(PR.t0, 120 << 16); emit(pm.ctc2(PR.t0, 25));
    li(PR.t0, 200); emit(pm.ctc2(PR.t0, 26));
    li(PR.t0, 0x0555); emit(pm.ctc2(PR.t0, 29));

    // Vertices: V0=(100,-50,0), V1=(-100,-50,0), V2=(0,100,0)
    li(PR.t0, ((-50 & 0xffff) << 16) | 100); emit(pm.mtc2(PR.t0, 0)); emit(pm.mtc2(PR.zero, 1));
    li(PR.t0, ((-50 & 0xffff) << 16) | (-100 & 0xffff)); emit(pm.mtc2(PR.t0, 2)); emit(pm.mtc2(PR.zero, 3));
    li(PR.t0, (100 << 16) | 0); emit(pm.mtc2(PR.t0, 4)); emit(pm.mtc2(PR.zero, 5));

    // RTPT (sf=1 -> bit 19, func=0x30 -> 0x00080030)
    emit(pm.gte(0x00080030));
    emit(pm.swc2(12, 0x00, PR.gp)); // SXY0 = (95<<16)|210
    emit(pm.swc2(13, 0x04, PR.gp)); // SXY1 = (95<<16)|110
    emit(pm.swc2(14, 0x08, PR.gp)); // SXY2 = (170<<16)|160
    emit(pm.swc2(19, 0x0c, PR.gp)); // SZ3  = 400

    // NCLIP (func=0x06): cross product of (210,95), (110,95), (160,170) = -7500
    emit(pm.gte(0x00000006));
    emit(pm.mfc2(PR.t1, 24)); // MAC0
    emit(pm.sw(PR.t1, 0x10, PR.gp));

    // AVSZ3 (func=0x2D): (0x0555 * (400+400+400)) >> 12 = 399
    emit(pm.gte(0x0000002d));
    emit(pm.mfc2(PR.t1, 7)); // OTZ
    emit(pm.sw(PR.t1, 0x14, PR.gp));

    // MVMVA (sf=1, mx=0 RT, v=0 V0, cv=0 TR, func=0x12 -> 0x00080012): IR1=100, IR2=-50, IR3=400
    emit(pm.gte(0x00080012));
    emit(pm.mfc2(PR.t1, 9)); emit(pm.sw(PR.t1, 0x18, PR.gp));
    emit(pm.mfc2(PR.t1, 10)); emit(pm.sw(PR.t1, 0x1c, PR.gp));
    emit(pm.mfc2(PR.t1, 11)); emit(pm.sw(PR.t1, 0x20, PR.gp));

    // LZCS(0x0000FFFF) -> LZCR == 16; IRGB(0x7C1F) -> ORGB == 0x7C1F
    li(PR.t0, 0x0000ffff); emit(pm.mtc2(PR.t0, 30));
    emit(pm.mfc2(PR.t1, 31)); emit(pm.sw(PR.t1, 0x24, PR.gp));
    li(PR.t0, 0x7c1f); emit(pm.mtc2(PR.t0, 28));
    emit(pm.mfc2(PR.t1, 29)); emit(pm.sw(PR.t1, 0x28, PR.gp));
    emit(pm.brk());
  });

  const adapter = createPsxAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(exe).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const mem = adapter.readMemory(0x00020000, 44);
  const dv = new DataView(mem.buffer, mem.byteOffset, mem.byteLength);
  assert.equal(dv.getUint32(0x00, true), (95 << 16) | 210, "RTPT SXY0 must be (210, 95)");
  assert.equal(dv.getUint32(0x04, true), (95 << 16) | 110, "RTPT SXY1 must be (110, 95)");
  assert.equal(dv.getUint32(0x08, true), (170 << 16) | 160, "RTPT SXY2 must be (160, 170)");
  assert.equal(dv.getUint32(0x0c, true), 400, "RTPT SZ3 must be 400");
  // NCLIP: (210*95 + 110*170 + 160*95) - (210*170 + 110*95 + 160*95) = (19950+18700+15200)-(35700+10450+15200) = -7500
  assert.equal(dv.getInt32(0x10, true), -7500, "NCLIP cross product must equal -7500");
  assert.equal(dv.getUint32(0x14, true), 399, "AVSZ3 OTZ must equal 399");
  assert.equal(dv.getInt32(0x18, true), 100, "MVMVA IR1 == 100");
  assert.equal(dv.getInt32(0x1c, true), -50, "MVMVA IR2 == -50");
  assert.equal(dv.getInt32(0x20, true), 400, "MVMVA IR3 == 400");
  assert.equal(dv.getUint32(0x24, true), 16, "LZCR(0x0000FFFF) == 16");
  assert.equal(dv.getUint32(0x28, true), 0x7c1f, "IRGB -> ORGB roundtrip == 0x7C1F");
});

test("PSX DMA Controller (Ch6 OTC reverse ordering table + Ch2 GPU Linked-List + DICR IRQ3)", () => {
  // Oracle: Ch6 OTC clears a 4-entry reverse ordering table terminating in 0x00FFFFFF,
  // asserts DICR & I_STAT IRQ3, and Ch2 Linked-List DMA renders a 2-node GP0 command list.
  const exe = buildCustomPsxExe(({ emit, li, gp0, gp1 }) => {
    emit(pm.lui(PR.s0, 0x1f80));
    gp1(PR.s0, 0x00000000);
    gp1(PR.s0, 0x05000000);
    gp1(PR.s0, 0x03000000);
    gp0(PR.s0, 0xe3000000);
    gp0(PR.s0, (0xe4 << 24) | (239 << 10) | 319);
    gp0(PR.s0, 0xe5000000);

    // Enable DMA master IRQ + Ch6 & Ch2 IRQ enable in DICR (0x1F8010F4)
    li(PR.t0, 0x00c40000);
    emit(pm.sw(PR.t0, 0x10f4, PR.s0));

    // 1. Trigger Ch6 OTC (0x1F8010E0): MADR=0x0003000C, BCR=4, CHCR=0x11000002
    li(PR.t0, 0x0003000c); emit(pm.sw(PR.t0, 0x10e0, PR.s0));
    li(PR.t0, 4); emit(pm.sw(PR.t0, 0x10e4, PR.s0));
    li(PR.t0, 0x11000002); emit(pm.sw(PR.t0, 0x10e8, PR.s0));

    // Capture I_STAT & DICR after Ch6 OTC completes
    emit(pm.lw(PR.t1, 0x1070, PR.s0)); emit(pm.sw(PR.t1, 0x00, PR.gp));
    emit(pm.lw(PR.t1, 0x10f4, PR.s0)); emit(pm.sw(PR.t1, 0x04, PR.gp));

    // 2. Build 2-node GPU Linked-List in RAM at 0x80031000:
    //    Node 1 (0x00031000): header=(3<<24)|0x00031020 -> GP0 0x02 Fill 320x240 pure blue (0x02FF0000)
    //    Node 2 (0x00031020): header=(3<<24)|0x00FFFFFF -> GP0 0x60 32x32 red rect (0x600000FF) at (40,40)
    li(PR.s1, 0x80031000);
    li(PR.t0, 0x03031020); emit(pm.sw(PR.t0, 0x00, PR.s1));
    li(PR.t0, 0x02ff0000); emit(pm.sw(PR.t0, 0x04, PR.s1));
    emit(pm.sw(PR.zero, 0x08, PR.s1));
    li(PR.t0, (240 << 16) | 320); emit(pm.sw(PR.t0, 0x0c, PR.s1));

    li(PR.t0, 0x03ffffff); emit(pm.sw(PR.t0, 0x20, PR.s1));
    li(PR.t0, 0x600000ff); emit(pm.sw(PR.t0, 0x24, PR.s1));
    li(PR.t0, (40 << 16) | 40); emit(pm.sw(PR.t0, 0x28, PR.s1));
    li(PR.t0, (32 << 16) | 32); emit(pm.sw(PR.t0, 0x2c, PR.s1));

    // Kick Ch2 GPU Linked-List DMA (0x1F8010A0): MADR=0x00031000, BCR=0, CHCR=0x01000401
    li(PR.t0, 0x00031000); emit(pm.sw(PR.t0, 0x10a0, PR.s0));
    emit(pm.sw(PR.zero, 0x10a4, PR.s0));
    li(PR.t0, 0x01000401); emit(pm.sw(PR.t0, 0x10a8, PR.s0));
    emit(pm.brk());
  });

  const adapter = createPsxAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(exe).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  // Verify OTC reverse linked list at 0x00030000..0x0003000F
  const otc = adapter.readMemory(0x00030000, 16);
  assert.equal(readU32Le(otc, 0x0c), 0x00030008, "OTC[3] -> OTC[2]");
  assert.equal(readU32Le(otc, 0x08), 0x00030004, "OTC[2] -> OTC[1]");
  assert.equal(readU32Le(otc, 0x04), 0x00030000, "OTC[1] -> OTC[0]");
  assert.equal(readU32Le(otc, 0x00), 0x00ffffff, "OTC[0] -> 0x00FFFFFF end marker");

  // Verify IRQ3 & DICR Ch6 flag bit 30 + master bit 31
  const irqMem = adapter.readMemory(0x00020000, 8);
  assert.notEqual(readU32Le(irqMem, 0) & (1 << 3), 0, "DMA completion must raise I_STAT IRQ3");
  assert.notEqual(readU32Le(irqMem, 4) & 0xc0000000, 0, "DICR must set Ch6 flag and master IRQ bit 31");

  // Verify Ch2 GPU Linked-List rendered blue background + red 32x32 rect at (40,40)
  const fb = adapter.getFrame().rgba;
  const pxAt = (x, y) => {
    const o = (y * PSX_WIDTH + x) * 4;
    return [fb[o], fb[o + 1], fb[o + 2]];
  };
  assert.deepEqual(pxAt(10, 10), [0, 0, 255], "Linked-List node 1 must fill screen blue");
  assert.deepEqual(pxAt(50, 50), [255, 0, 0], "Linked-List node 2 must draw red rect at (40,40)");
});

test("PSX CD-ROM Controller (Test 0x20, GetID, Setloc + ReadN + Ch3 DMA + IRQ2) and snapshot roundtrip", () => {
  // Oracle: CD-ROM MMIO 0x1F801800..0x1F801803 returns BIOS date on Test 0x20, PlayStation
  // ID on GetID (INT3 -> INT2), deterministic 2048-byte sector via Setloc+ReadN+Ch3 DMA,
  // asserts IRQ2, and round-trips cleanly through snapshot/restore.
  const exe = buildCustomPsxExe(({ emit, li }) => {
    emit(pm.lui(PR.s0, 0x1f80));

    // Enable CD-ROM interrupts (Index 1, reg 2 = 0x1F)
    li(PR.t0, 1); emit(pm.sb(PR.t0, 0x1800, PR.s0));
    li(PR.t0, 0x1f); emit(pm.sb(PR.t0, 0x1802, PR.s0));

    // 1. Test 0x20 (BIOS date): Index 0 -> param 0x20 -> cmd 0x19
    emit(pm.sb(PR.zero, 0x1800, PR.s0));
    li(PR.t0, 0x20); emit(pm.sb(PR.t0, 0x1802, PR.s0));
    li(PR.t0, 0x19); emit(pm.sb(PR.t0, 0x1801, PR.s0));
    // Capture I_STAT (IRQ2 bit 2 must be set!)
    emit(pm.lw(PR.t1, 0x1070, PR.s0)); emit(pm.sw(PR.t1, 0x00, PR.gp));
    // Read 4 response bytes into RAM 0x00020004..0x00020007
    for (let i = 0; i < 4; i++) {
      emit(pm.lbu(PR.t1, 0x1801, PR.s0));
      emit(pm.sb(PR.t1, 0x04 + i, PR.gp));
    }
    // Ack INT3 (Index 1, reg 3 = 0x07)
    li(PR.t0, 1); emit(pm.sb(PR.t0, 0x1800, PR.s0));
    li(PR.t0, 0x07); emit(pm.sb(PR.t0, 0x1803, PR.s0));

    // 2. GetID (0x1A): INT3 -> ack -> INT2 returns 8 bytes ending in 'S','C','E','A'
    emit(pm.sb(PR.zero, 0x1800, PR.s0));
    li(PR.t0, 0x1a); emit(pm.sb(PR.t0, 0x1801, PR.s0));
    emit(pm.lbu(PR.t1, 0x1801, PR.s0)); // discard INT3 stat
    li(PR.t0, 1); emit(pm.sb(PR.t0, 0x1800, PR.s0));
    li(PR.t0, 0x07); emit(pm.sb(PR.t0, 0x1803, PR.s0)); // promotes INT2
    for (let i = 0; i < 8; i++) {
      emit(pm.lbu(PR.t1, 0x1801, PR.s0));
      emit(pm.sb(PR.t1, 0x08 + i, PR.gp));
    }
    li(PR.t0, 0x07); emit(pm.sb(PR.t0, 0x1803, PR.s0)); // ack INT2

    // 3. Setloc(00, 02, 16 BCD -> LBA 16) + ReadN (0x06) + BFRD (0x80) + Ch3 DMA 2048B -> RAM 0x00040000
    emit(pm.sb(PR.zero, 0x1800, PR.s0));
    emit(pm.sb(PR.zero, 0x1802, PR.s0)); // mm = 0x00
    li(PR.t0, 0x02); emit(pm.sb(PR.t0, 0x1802, PR.s0)); // ss = 0x02
    li(PR.t0, 0x16); emit(pm.sb(PR.t0, 0x1802, PR.s0)); // ff = 0x16 BCD (16)
    li(PR.t0, 0x02); emit(pm.sb(PR.t0, 0x1801, PR.s0)); // Setloc
    emit(pm.lbu(PR.t1, 0x1801, PR.s0));
    li(PR.t0, 1); emit(pm.sb(PR.t0, 0x1800, PR.s0));
    li(PR.t0, 0x07); emit(pm.sb(PR.t0, 0x1803, PR.s0)); // ack Setloc INT3

    emit(pm.sb(PR.zero, 0x1800, PR.s0));
    li(PR.t0, 0x06); emit(pm.sb(PR.t0, 0x1801, PR.s0)); // ReadN
    emit(pm.lbu(PR.t1, 0x1801, PR.s0));
    li(PR.t0, 1); emit(pm.sb(PR.t0, 0x1800, PR.s0));
    li(PR.t0, 0x07); emit(pm.sb(PR.t0, 0x1803, PR.s0)); // promotes INT1
    emit(pm.lbu(PR.t1, 0x1801, PR.s0)); // INT1 stat

    // Request BFRD (Index 0, reg 3 = 0x80)
    emit(pm.sb(PR.zero, 0x1800, PR.s0));
    li(PR.t0, 0x80); emit(pm.sb(PR.t0, 0x1803, PR.s0));

    // Ch3 CDROM DMA (0x1F8010B0): MADR=0x00040000, BCR=512 words (2048B), CHCR=0x11000000
    li(PR.t0, 0x00040000); emit(pm.sw(PR.t0, 0x10b0, PR.s0));
    li(PR.t0, 512); emit(pm.sw(PR.t0, 0x10b4, PR.s0));
    li(PR.t0, 0x11000000); emit(pm.sw(PR.t0, 0x10b8, PR.s0));
    emit(pm.brk());
  });

  const adapter = createPsxAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(exe).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const info = adapter.readMemory(0x00020000, 16);
  assert.notEqual(readU32Le(info, 0) & (1 << 2), 0, "CD-ROM INT3 must assert I_STAT IRQ2");
  assert.deepEqual(Array.from(info.subarray(4, 8)), [0x94, 0x09, 0x19, 0xc0], "Test 0x20 must return BIOS version/date");
  assert.equal(String.fromCharCode(...info.subarray(12, 16)), "SCEA", "GetID INT2 must return PlayStation SCEA ID");

  // Verify 2048-byte sector transferred via Ch3 CDROM DMA into RAM 0x00040000
  const sector = adapter.readMemory(0x00040000, 2048);
  assert.equal(String.fromCharCode(sector[0], sector[1], sector[2]), "PSX", "Sector header magic");
  assert.equal(readU32Le(sector, 4), 16, "Sector LBA must match Setloc 00:02:16 (LBA 16)");
  assert.equal(sector[8], 0x00);
  assert.equal(sector[9], 0x02);
  assert.equal(sector[10], 0x16);

  // Verify full snapshot/restore roundtrip preserves sector RAM & controller state
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const sectorHash = sha256Hex(sector);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(sha256Hex(adapter.readMemory(0x00040000, 2048)), sectorHash);
});

