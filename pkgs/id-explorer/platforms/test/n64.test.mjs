// Comprehensive test suite for the clean-room Nintendo 64 (MIPS R4300i) VM core & adapter.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  N64_SYSTEM_DESCRIPTOR,
  N64_CORE_WASM_URL,
  N64_BUTTON,
  N64_WIDTH,
  N64_HEIGHT,
  N64_FB_BYTES,
  N64_RDRAM_BYTES,
  N64_MAX_MEMORY_BYTES,
  validateN64CoreWasm,
  validateN64Rom,
  createN64Adapter,
  createAdapter,
} from "../adapters/n64.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(HERE, "../fixtures/n64");
const ADAPTER_SRC_PATH = path.resolve(HERE, "../adapters/n64.mjs");

const CORE_WASM = new Uint8Array(fs.readFileSync(fileURLToPath(N64_CORE_WASM_URL)));
const HOMEBREW_Z64 = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.z64")));

function readBe32(bytes, offset) {
  return (
    ((bytes[offset] << 24) |
      (bytes[offset + 1] << 16) |
      (bytes[offset + 2] << 8) |
      bytes[offset + 3]) >>>
    0
  );
}

test("N64 descriptor, Contract #3 factory parity, diagnostics, and cartridge manifest", () => {
  // Oracle: N64_SYSTEM_DESCRIPTOR passes validateSystemDescriptor, adapter passes
  // assertAdapterContract across standard createAdapter option shapes, and
  // fixtures/n64/manifest.json passes validateCartridgeManifest.
  const descRes = validateSystemDescriptor(N64_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, `Descriptor errors: ${descRes.errors?.join("; ")}`);
  assert.equal(N64_SYSTEM_DESCRIPTOR.systemId, "n64");
  assert.equal(N64_SYSTEM_DESCRIPTOR.profileId, "n64-homebrew");
  assert.equal(N64_SYSTEM_DESCRIPTOR.runtimeKind, "cartridge-machine");
  assert.equal(N64_SYSTEM_DESCRIPTOR.rocAppPlatform, false);
  assert.equal(N64_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/n64/");

  for (const args of [
    [],
    [null],
    [{}],
    [{ seed: 42 }],
    [{ systemId: "n64" }],
    [{ descriptor: N64_SYSTEM_DESCRIPTOR }],
    [N64_SYSTEM_DESCRIPTOR],
  ]) {
    const adapter = createAdapter(...args);
    assertAdapterContract(adapter);
    assert.deepEqual(adapter.describe(), N64_SYSTEM_DESCRIPTOR);
    const diag = adapter.getDiagnostics();
    const diagCheck = validateDiagnostics(diag);
    assert.equal(diagCheck.ok, true, `Diagnostics errors: ${diagCheck.errors?.join("; ")}`);
    assert.equal(diag.stepMode, "instruction");
    assert.equal(diag.instructionStep, true);
    assert.equal(diag.executionTier, "browser-wasm-sync");
  }

  // Reject mismatched systemId, unknown option, and revoked Proxy
  assert.throws(() => createAdapter({ systemId: "gba" }), /Unsupported systemId/);
  assert.throws(() => createAdapter({ unknownFlag: true }), /Unknown createN64Adapter option/);
  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  assert.throws(() => createAdapter(proxy), TypeError);

  // Validate manifest.json
  const manifestRaw = JSON.parse(
    fs.readFileSync(path.join(FIXTURES_DIR, "manifest.json"), "utf8")
  );
  assert.equal(Array.isArray(manifestRaw), true);
  assert.equal(manifestRaw.length, 1);
  const mfCheck = validateCartridgeManifest(manifestRaw[0]);
  assert.equal(mfCheck.ok, true, `Manifest errors: ${mfCheck.errors?.join("; ")}`);
  assert.equal(manifestRaw[0].sha256, sha256Hex(HOMEBREW_Z64));
});

test("N64 adapter source obeys sandbox hygiene (zero Node/ambient/nondeterministic APIs)", () => {
  // Oracle: adapters/n64.mjs contains zero forbidden Node/network/nondeterminism tokens.
  const src = fs.readFileSync(ADAPTER_SRC_PATH, "utf8");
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
    assert.equal(re.test(src), false, `Forbidden pattern ${re} found in adapters/n64.mjs`);
  }
});

test("N64 WASM core is strictly import-free, bounded, and rejects negative WASM fixtures", () => {
  // Oracle: Compiled n64_core.wasm passes validateN64CoreWasm, has 0 WebAssembly imports,
  // plaza_abi_version() === 1, memory <= 16 MiB, and negative WASM fixtures are rejected.
  const pre = validateN64CoreWasm(CORE_WASM);
  assert.equal(pre.ok, true, `Core WASM validation failed: ${pre.code} ${pre.reason}`);
  assert.ok(pre.declaredPages * 65536 <= N64_MAX_MEMORY_BYTES);

  const mod = new WebAssembly.Module(CORE_WASM);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.ok(inst.exports.memory.buffer.byteLength <= N64_MAX_MEMORY_BYTES);

  const badImport = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-import.wasm")));
  assert.equal(validateN64CoreWasm(badImport).code, "imports_forbidden");

  const oversizedMem = new Uint8Array(
    fs.readFileSync(path.join(FIXTURES_DIR, "oversized-mem.wasm"))
  );
  assert.equal(validateN64CoreWasm(oversizedMem).code, "memory_too_large");

  const startSec = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "start-section.wasm")));
  assert.equal(validateN64CoreWasm(startSec).code, "start_section_forbidden");
});

test("N64 .z64 ROM validation accepts homebrew.z64 and rejects negative ROM fixtures", () => {
  // Oracle: Valid .z64 passes with expected entryPoint & title; every malformed ROM fixture
  // fails with its exact error code in both validateN64Rom and adapter.load().
  const ok = validateN64Rom(HOMEBREW_Z64);
  assert.equal(ok.ok, true);
  assert.equal(ok.entryPoint, 0x80000400);
  assert.equal(ok.title, "ID N64 HOMEBREW");

  const cases = [
    ["empty.z64", "empty_rom"],
    ["swapped-v64.z64", "unsupported_byte_order"],
    ["little-n64.z64", "unsupported_byte_order"],
    ["bad-magic.z64", "bad_magic"],
    ["truncated.z64", "truncated_rom"],
    ["bad-entry.z64", "invalid_entry_point"],
    ["oversized.z64", "rom_too_large"],
  ];

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  for (const [file, expectedCode] of cases) {
    const bytes = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, file)));
    const val = validateN64Rom(bytes);
    assert.equal(val.ok, false, `${file} should fail validation`);
    assert.equal(val.code, expectedCode, `${file}: expected ${expectedCode}, got ${val.code}`);
    const loadRes = adapter.load(bytes);
    assert.equal(loadRes.ok, false);
    assert.equal(loadRes.code, expectedCode);
  }

  // Misaligned length
  const misaligned = new Uint8Array(4098);
  misaligned.set(HOMEBREW_Z64.subarray(0, 64), 0);
  assert.equal(validateN64Rom(misaligned).code, "misaligned_rom");

  // Missing coreWasmBytes rejected cleanly
  const noCoreAdapter = createN64Adapter();
  const noCoreRes = noCoreAdapter.load(HOMEBREW_Z64);
  assert.equal(noCoreRes.ok, false);
  assert.equal(noCoreRes.code, "missing_core_wasm");
});

test("N64 executes real MIPS R4300i instructions, steps PC/cycles, and renders 320x240 RGBA8888", () => {
  // Oracle: Stepping executes real MIPS instructions advancing PC & cycles; running frames
  // configures VI MMIO, increments RDRAM frame counter at 0x00010000, and produces a
  // non-blank opaque 320x240 RGBA8888 framebuffer.
  const romCopy = new Uint8Array(HOMEBREW_Z64);
  const coreCopy = new Uint8Array(CORE_WASM);
  const adapter = createN64Adapter({ coreWasmBytes: coreCopy });
  // Mutate caller buffers after construction/load to verify cloning isolation
  coreCopy.fill(0);

  const loadRes = adapter.load(romCopy);
  assert.equal(loadRes.ok, true);
  romCopy.fill(0);

  const s0 = adapter.getDebugState();
  assert.equal(s0.pc, 0x80000400);
  assert.equal(s0.registers.zero, 0);

  // Step 5 instructions and verify PC & cycles advance deterministically
  for (let i = 1; i <= 5; i += 1) {
    const stepRes = adapter.step();
    assert.equal(stepRes.ok, true);
    assert.equal(stepRes.ran, true);
    assert.equal(stepRes.cycles, i);
    assert.equal(stepRes.pc, (0x80000400 + i * 4) >>> 0);
  }

  // Run 2 full frames
  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.ran, true);
  assert.equal(f1.frameCount, 1);

  const f2 = adapter.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.frameCount, 2);

  // Verify VI MMIO configured by MIPS code
  const dbg = adapter.getDebugState();
  assert.equal(dbg.registers.zero, 0);
  assert.equal(dbg.registers.viCtrl, 2);
  assert.equal(dbg.registers.viOrigin, 0x00100000);
  assert.equal(dbg.registers.viWidth, 320);

  // Verify RDRAM frame counter at 0x00010000 incremented to 2
  const stateMem = adapter.readMemory(0x00010000, 20);
  assert.equal(stateMem.length, 20);
  assert.equal(readBe32(stateMem, 0), 2); // frame_counter
  assert.equal(readBe32(stateMem, 4), 152); // initial beacon_x
  assert.equal(readBe32(stateMem, 8), 112); // initial beacon_y

  // Verify non-blank opaque 320x240 RGBA8888 framebuffer
  const frame = adapter.getFrame();
  assert.equal(frame.width, N64_WIDTH);
  assert.equal(frame.height, N64_HEIGHT);
  assert.equal(frame.rgba.length, N64_FB_BYTES);

  let nonBlackPixels = 0;
  for (let i = 0; i < frame.rgba.length; i += 4) {
    assert.equal(frame.rgba[i + 3], 255);
    if (frame.rgba[i] !== 0 || frame.rgba[i + 1] !== 0 || frame.rgba[i + 2] !== 0) {
      nonBlackPixels += 1;
    }
  }
  assert.ok(nonBlackPixels > 50000, `Expected non-blank framebuffer, got ${nonBlackPixels} lit pixels`);
});

test("N64 Controller 1 input visibly changes rendered pixels and RDRAM state", () => {
  // Oracle: Pressing D_RIGHT + A changes beacon_x, color_idx, last_input in RDRAM
  // and produces a different framebuffer hash compared to an idle run.
  const idle = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(idle.load(HOMEBREW_Z64).ok, true);
  idle.runFrame();
  idle.runFrame();
  const idleHash = sha256Hex(idle.getFrame().rgba);

  const active = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(active.load(HOMEBREW_Z64).ok, true);
  active.runFrame();
  assert.equal(active.keyDown("ArrowRight"), true);
  assert.equal(active.keyDown("z"), true);
  active.runFrame();
  const activeHash = sha256Hex(active.getFrame().rgba);

  assert.notEqual(activeHash, idleHash);
  const stateMem = active.readMemory(0x00010000, 20);
  assert.equal(readBe32(stateMem, 4), 156); // beacon_x moved right by +4
  assert.equal(readBe32(stateMem, 12), 1); // color_idx incremented by A button
  assert.equal(readBe32(stateMem, 16), N64_BUTTON.D_RIGHT | N64_BUTTON.A);
});

test("N64 save/restore (id.vm-save/v1) round-trips state and rolls back atomically on refusal", () => {
  // Oracle: snapshot() -> mutate state -> restore() restores exact frame & RDRAM;
  // tampered/mismatched/future-version envelopes are rejected without mutating live state.
  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_Z64).ok, true);
  adapter.setInput({ buttons: N64_BUTTON.D_RIGHT });
  adapter.runFrame();
  adapter.runFrame();

  const snapRes = adapter.snapshot();
  assert.equal(snapRes.ok, true);
  const env = snapRes.envelope;
  const savedFbHash = sha256Hex(adapter.getFrame().rgba);
  const savedRdram = adapter.readMemory(0x00010000, 20);

  // Advance further with different input
  adapter.setInput({ buttons: N64_BUTTON.D_DOWN | N64_BUTTON.A });
  adapter.runFrame();
  adapter.runFrame();
  const mutatedFbHash = sha256Hex(adapter.getFrame().rgba);
  const mutatedRdram = adapter.readMemory(0x00010000, 20);
  assert.notEqual(mutatedFbHash, savedFbHash);

  // Reject wrong systemId, wrong profileId, wrong sha256, future version, corrupt base64
  assert.equal(adapter.restore({ ...env, systemId: "gba" }).ok, false);
  assert.equal(adapter.restore({ ...env, profileId: "wrong-profile" }).ok, false);
  assert.equal(adapter.restore({ ...env, sha256: "0".repeat(64) }).ok, false);
  assert.equal(adapter.restore({ ...env, stateVersion: 99 }).ok, false);
  assert.equal(
    adapter.restore({ ...env, payload: { ...env.payload, stateBase64: "!!!not-base64!!!" } }).ok,
    false
  );

  // The permissive host decoder maps URL-safe '-' to '+'. Reject the
  // noncanonical spelling before loading its bytes into the core.
  const suffix = env.payload.stateBase64.slice(1);
  assert.deepEqual(Buffer.from("-" + suffix, "base64"), Buffer.from("+" + suffix, "base64"));
  for (const stateBase64 of ["-" + suffix, "!" + suffix, env.payload.stateBase64.slice(4)]) {
    const refused = adapter.restore({ ...env, payload: { ...env.payload, stateBase64 } });
    assert.equal(refused.code, "corrupt_state");
    assert.equal(sha256Hex(adapter.getFrame().rgba), mutatedFbHash);
    assert.deepEqual(adapter.readMemory(0x00010000, 20), mutatedRdram);
  }

  // Tamper state header magic inside valid base64 -> Zig core must reject & roll back atomically
  const tamperedB64 = "AAAA" + env.payload.stateBase64.slice(4);
  const tamperedRes = adapter.restore({
    ...env,
    payload: { ...env.payload, stateBase64: tamperedB64 },
  });
  assert.equal(tamperedRes.ok, false);
  assert.equal(tamperedRes.code, "bad_state_header");
  // Live state must remain at mutated state after failed restore
  assert.equal(sha256Hex(adapter.getFrame().rgba), mutatedFbHash);
  assert.deepEqual(adapter.readMemory(0x00010000, 20), mutatedRdram);

  // Valid restore succeeds and matches saved state bit-for-bit
  const okRestore = adapter.restore(env);
  assert.equal(okRestore.ok, true);
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedFbHash);
  assert.deepEqual(adapter.readMemory(0x00010000, 20), savedRdram);
});

test("N64 resetSameRom idempotency, eject, and cross-instance determinism", () => {
  // Oracle: Two independent adapters with identical inputs yield identical framebuffers
  // and RDRAM; resetSameRom() returns to clean boot state; eject() clears loaded state.
  const a1 = createN64Adapter({ coreWasmBytes: CORE_WASM });
  const a2 = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(a1.load(HOMEBREW_Z64).ok, true);
  assert.equal(a2.load(HOMEBREW_Z64).ok, true);

  for (const ad of [a1, a2]) {
    ad.setInput({ buttons: N64_BUTTON.D_UP | N64_BUTTON.B });
    ad.runFrame();
    ad.setInput({ buttons: N64_BUTTON.D_LEFT });
    ad.runFrame();
  }

  const fb1 = a1.getFrame().rgba;
  const fb2 = a2.getFrame().rgba;
  assert.equal(sha256Hex(fb1), sha256Hex(fb2));
  assert.deepEqual(a1.readMemory(0x00010000, 64), a2.readMemory(0x00010000, 64));

  // Reset a1 and replay the same 2 frames -> identical output
  assert.equal(a1.resetSameRom().ok, true);
  assert.equal(a1.getDebugState().pc, 0x80000400);
  a1.setInput({ buttons: N64_BUTTON.D_UP | N64_BUTTON.B });
  a1.runFrame();
  a1.setInput({ buttons: N64_BUTTON.D_LEFT });
  a1.runFrame();
  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(fb2));

  // Eject clears state safely
  a1.eject();
  assert.equal(a1.getDiagnostics().loaded, false);
  assert.equal(a1.readMemory(0, 16).length, 0);
  assert.equal(a1.runFrame().code, "not_loaded");
});

test("N64 Contract #4 live debug methods clamp safely and stay separate from diagnostics", () => {
  // Oracle: getDebugState(), readMemory(), and getVramSnapshot() expose live state
  // with safe clamping while getDiagnostics() stays strictly within ALLOWED_DIAGNOSTIC_KEYS.
  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_Z64).ok, true);
  adapter.runFrame();

  const dbg = adapter.getDebugState();
  assert.equal(dbg.memorySize, N64_RDRAM_BYTES);
  assert.equal(dbg.vramSize, N64_FB_BYTES);
  assert.equal(dbg.regions.length, 1);
  assert.equal(dbg.regions[0].name, "RDRAM");
  assert.equal(typeof dbg.sp, "number");
  assert.ok(dbg.cycleCount > 0);

  // Clamping edge cases
  assert.equal(adapter.readMemory(-10, 16).length, 16);
  assert.equal(adapter.readMemory(N64_RDRAM_BYTES - 8, 64).length, 8);
  assert.equal(adapter.readMemory(N64_RDRAM_BYTES + 100, 16).length, 0);
  assert.equal(adapter.readMemory(0, 0).length, 0);
  assert.equal(adapter.readMemory(0, -5).length, 0);

  const vram = adapter.getVramSnapshot();
  assert.equal(vram.width, N64_WIDTH);
  assert.equal(vram.height, N64_HEIGHT);
  assert.equal(vram.pixels.length, N64_FB_BYTES);
  assert.equal(sha256Hex(vram.pixels), sha256Hex(adapter.getFrame().rgba));

  // Diagnostics strictly validated & never leaks registers/memory/regions
  const diag = adapter.getDiagnostics();
  const diagCheck = validateDiagnostics(diag);
  assert.equal(diagCheck.ok, true);
  assert.equal("registers" in diag, false);
  assert.equal("regions" in diag, false);
  assert.equal("memorySize" in diag, false);
});

// ============================================================================
// Genuine Hardware Subsystem Unit Tests (CP0/TLB, FPU, PI, RSP, RDP)
// ============================================================================

const R = {
  zero: 0, at: 1, v0: 2, v1: 3, a0: 4, a1: 5, a2: 6, a3: 7,
  t0: 8, t1: 9, t2: 10, t3: 11, t4: 12, t5: 13, t6: 14, t7: 15,
  s0: 16, s1: 17, s2: 18, s3: 19, s4: 20, s5: 21, s6: 22, s7: 23,
  t8: 24, t9: 25, k0: 26, k1: 27, gp: 28, sp: 29, fp: 30, ra: 31,
};

function encR(rs, rt, rd, shamt, funct) {
  return (((rs & 31) << 21) | ((rt & 31) << 16) | ((rd & 31) << 11) | ((shamt & 31) << 6) | (funct & 63)) >>> 0;
}
function encI(op, rs, rt, imm) {
  return (((op & 63) << 26) | ((rs & 31) << 21) | ((rt & 31) << 16) | (imm & 0xffff)) >>> 0;
}
function encCop0(rs, rt, rd, funct) {
  return ((0x10 << 26) | ((rs & 31) << 21) | ((rt & 31) << 16) | ((rd & 31) << 11) | (funct & 63)) >>> 0;
}
function encCop1(fmt, ft, fs, fd, funct) {
  return ((0x11 << 26) | ((fmt & 31) << 21) | ((ft & 31) << 16) | ((fs & 31) << 11) | ((fd & 31) << 6) | (funct & 63)) >>> 0;
}

const m = {
  nop: () => 0,
  brk: () => encR(0, 0, 0, 0, 0x0d),
  addu: (rd, rs, rt) => encR(rs, rt, rd, 0, 0x21),
  addiu: (rt, rs, imm) => encI(0x09, rs, rt, imm),
  andi: (rt, rs, imm) => encI(0x0c, rs, rt, imm),
  ori: (rt, rs, imm) => encI(0x0d, rs, rt, imm),
  lui: (rt, imm) => encI(0x0f, 0, rt, imm),
  lw: (rt, imm, rs) => encI(0x23, rs, rt, imm),
  sw: (rt, imm, rs) => encI(0x2b, rs, rt, imm),
  sh: (rt, imm, rs) => encI(0x29, rs, rt, imm),
  beq: (rs, rt, rel) => encI(0x04, rs, rt, rel),
  bne: (rs, rt, rel) => encI(0x05, rs, rt, rel),
  mfc0: (rt, rd) => encCop0(0x00, rt, rd, 0),
  mtc0: (rt, rd) => encCop0(0x04, rt, rd, 0),
  tlbr: () => encCop0(0x10, 0, 0, 0x01),
  tlbwi: () => encCop0(0x10, 0, 0, 0x02),
  tlbwr: () => encCop0(0x10, 0, 0, 0x06),
  tlbp: () => encCop0(0x10, 0, 0, 0x08),
  eret: () => encCop0(0x10, 0, 0, 0x18),
  lwc1: (ft, imm, rs) => encI(0x31, rs, ft, imm),
  swc1: (ft, imm, rs) => encI(0x39, rs, ft, imm),
  ldc1: (ft, imm, rs) => encI(0x35, rs, ft, imm),
  sdc1: (ft, imm, rs) => encI(0x3d, rs, ft, imm),
  mfc1: (rt, fs) => encCop1(0x00, rt, fs, 0, 0),
  mtc1: (rt, fs) => encCop1(0x04, rt, fs, 0, 0),
  cfc1: (rt, fs) => encCop1(0x02, rt, fs, 0, 0),
  ctc1: (rt, fs) => encCop1(0x06, rt, fs, 0, 0),
  bc1f: (rel) => encI(0x11, 0x08, 0x00, rel),
  bc1t: (rel) => encI(0x11, 0x08, 0x01, rel),
  addS: (fd, fs, ft) => encCop1(16, ft, fs, fd, 0x00),
  subS: (fd, fs, ft) => encCop1(16, ft, fs, fd, 0x01),
  mulS: (fd, fs, ft) => encCop1(16, ft, fs, fd, 0x02),
  sqrtS: (fd, fs) => encCop1(16, 0, fs, fd, 0x04),
  absS: (fd, fs) => encCop1(16, 0, fs, fd, 0x05),
  negS: (fd, fs) => encCop1(16, 0, fs, fd, 0x07),
  truncWS: (fd, fs) => encCop1(16, 0, fs, fd, 0x0d),
  floorWS: (fd, fs) => encCop1(16, 0, fs, fd, 0x0f),
  cvtDS: (fd, fs) => encCop1(16, 0, fs, fd, 0x21),
  cvtWS: (fd, fs) => encCop1(16, 0, fs, fd, 0x24),
  cLtS: (fs, ft) => encCop1(16, ft, fs, 0, 0x3c),
  cEqS: (fs, ft) => encCop1(16, ft, fs, 0, 0x32),
  mulD: (fd, fs, ft) => encCop1(17, ft, fs, fd, 0x02),
  addD: (fd, fs, ft) => encCop1(17, ft, fs, fd, 0x00),
  cvtSW: (fd, fs) => encCop1(20, 0, fs, fd, 0x20),
};

function buildCustomZ64(emitFn, totalSize = 8192) {
  const buf = new Uint8Array(totalSize);
  const dv = new DataView(buf.buffer);
  buf[0] = 0x80; buf[1] = 0x37; buf[2] = 0x12; buf[3] = 0x40;
  dv.setUint32(0x08, 0x80000400, false);
  const title = "N64 HW TEST".padEnd(20, " ");
  for (let i = 0; i < 20; i++) buf[0x20 + i] = title.charCodeAt(i);

  let pos = 0x1000;
  const emit = (w) => { dv.setUint32(pos, w >>> 0, false); pos += 4; };
  const li = (rt, val) => {
    const u = val >>> 0;
    const hi = (u >>> 16) & 0xffff;
    const lo = u & 0xffff;
    if (hi === 0) emit(m.ori(rt, R.zero, lo));
    else if (lo === 0) emit(m.lui(rt, hi));
    else { emit(m.lui(rt, hi)); emit(m.ori(rt, rt, lo)); }
  };
  emitFn({ buf, dv, emit, li, getPos: () => pos });
  return buf;
}

test("N64 CP0 32-entry TLB (TLBWI, TLBP, TLBR, kuseg translation, TLB Refill + ERET)", () => {
  // Oracle: Real MIPS R4300i code writes a 4 KiB TLB entry via TLBWI, probes it via
  // TLBP (hit on matching ASID, miss on wrong ASID), reads it back via TLBR, translates
  // even/odd kuseg loads/stores to physical RDRAM, and handles unmapped TLB Refill + ERET.
  const rom = buildCustomZ64(({ emit, li }) => {
    // Seed physical RDRAM 0x00050010 = 0xCAFEBABE, 0x00051020 = 0xDEADBEEF
    li(R.s0, 0x80050000);
    li(R.t0, 0xcafebabe);
    emit(m.sw(R.t0, 0x10, R.s0));
    li(R.s1, 0x80051000);
    li(R.t0, 0xdeadbeef);
    emit(m.sw(R.t0, 0x20, R.s1));

    // Install TLB Refill handler at 0x80000000:
    //   mfc0 k0, BadVAddr (8); sw k0, 0x20(s2)
    //   lw k1, 0x24(s2); addiu k1, k1, 1; sw k1, 0x24(s2)
    //   mfc0 k0, EPC (14); addiu k0, k0, 4; mtc0 k0, EPC (14); eret
    li(R.s2, 0x80010000); // result buffer
    li(R.t9, 0x80000000);
    const handler = [
      m.mfc0(R.k0, 8),
      m.sw(R.k0, 0x20, R.s2),
      m.lw(R.k1, 0x24, R.s2),
      m.addiu(R.k1, R.k1, 1),
      m.sw(R.k1, 0x24, R.s2),
      m.mfc0(R.k0, 14),
      m.addiu(R.k0, R.k0, 4),
      m.mtc0(R.k0, 14),
      m.eret(),
    ];
    for (let i = 0; i < handler.length; i++) {
      li(R.t0, handler[i]);
      emit(m.sw(R.t0, i * 4, R.t9));
    }

    // Configure TLB entry 3: VPN2=0x00020000, ASID=5, PageMask=0 (4 KiB),
    // EntryLo0 -> PFN 0x50 (D=1,V=1,G=0), EntryLo1 -> PFN 0x51 (D=1,V=1,G=0)
    emit(m.mtc0(R.zero, 5)); // PageMask = 0
    li(R.t0, 0x00020005);
    emit(m.mtc0(R.t0, 10)); // EntryHi
    li(R.t0, (0x50 << 6) | 0x06);
    emit(m.mtc0(R.t0, 2)); // EntryLo0
    li(R.t0, (0x51 << 6) | 0x06);
    emit(m.mtc0(R.t0, 3)); // EntryLo1
    li(R.t0, 3);
    emit(m.mtc0(R.t0, 0)); // Index = 3
    emit(m.tlbwi());

    // Clear Index, probe matching ASID -> should find index 3
    emit(m.mtc0(R.zero, 0));
    emit(m.tlbp());
    emit(m.mfc0(R.t1, 0));
    emit(m.sw(R.t1, 0x00, R.s2)); // [0x00] = 3

    // Probe wrong ASID (7) -> bit 31 probe failure (0x80000000)
    li(R.t0, 0x00020007);
    emit(m.mtc0(R.t0, 10));
    emit(m.tlbp());
    emit(m.mfc0(R.t1, 0));
    emit(m.sw(R.t1, 0x04, R.s2)); // [0x04] = 0x80000000

    // Restore EntryHi ASID=5 and verify TLBR reads back EntryLo0
    li(R.t0, 3);
    emit(m.mtc0(R.t0, 0));
    emit(m.mtc0(R.zero, 2));
    emit(m.tlbr());
    emit(m.mfc0(R.t1, 2));
    emit(m.sw(R.t1, 0x08, R.s2)); // [0x08] = (0x50 << 6) | 0x06

    // Load even page 0x00020010 -> 0xCAFEBABE, odd page 0x00021020 -> 0xDEADBEEF
    li(R.t2, 0x00020010);
    emit(m.lw(R.t3, 0, R.t2));
    emit(m.sw(R.t3, 0x0c, R.s2)); // [0x0c] = 0xCAFEBABE
    li(R.t2, 0x00021020);
    emit(m.lw(R.t3, 0, R.t2));
    emit(m.sw(R.t3, 0x10, R.s2)); // [0x10] = 0xDEADBEEF

    // Store via mapped kuseg 0x00020014 -> physical 0x00050014
    li(R.t2, 0x00020014);
    li(R.t3, 0x12345678);
    emit(m.sw(R.t3, 0, R.t2));

    // Trigger TLB Refill on unmapped kuseg 0x00090000 -> handler increments counter & ERET skips load
    li(R.t2, 0x00090000);
    emit(m.lw(R.t3, 0, R.t2));

    // Marker written AFTER ERET returns
    li(R.t3, 0x0000beef);
    emit(m.sw(R.t3, 0x28, R.s2));
    emit(m.brk());
  });

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const res = adapter.readMemory(0x00010000, 48);
  assert.equal(readBe32(res, 0x00), 3, "TLBP must find index 3");
  assert.equal(readBe32(res, 0x04), 0x80000000, "TLBP with wrong ASID must set P bit 31");
  assert.equal(readBe32(res, 0x08), (0x50 << 6) | 0x06, "TLBR must restore EntryLo0");
  assert.equal(readBe32(res, 0x0c), 0xcafebabe, "Even kuseg page must translate to PFN 0x50");
  assert.equal(readBe32(res, 0x10), 0xdeadbeef, "Odd kuseg page must translate to PFN 0x51");
  assert.equal(readBe32(res, 0x20), 0x00090000, "TLB Refill must latch BadVAddr");
  assert.equal(readBe32(res, 0x24), 1, "TLB Refill handler must execute once");
  assert.equal(readBe32(res, 0x28), 0x0000beef, "ERET must resume execution cleanly");

  const physWritten = adapter.readMemory(0x00050014, 4);
  assert.equal(readBe32(physWritten, 0), 0x12345678, "Mapped kuseg store must land in physical RDRAM");
});

test("N64 CP0 Compare timer interrupt fires vector 0x80000180 and clears IP7 on Compare write", () => {
  // Oracle: Setting Compare=80 with Status IE=1 & IM7=1 fires general exception handler
  // at 0x80000180 with Cause IP7 set; writing Compare clears IP7 and re-arms timer.
  const rom = buildCustomZ64(({ emit, li }) => {
    li(R.s0, 0x80010000);
    // Handler at 0x80000180:
    //   mfc0 k0, Cause (13); sw k0, 4(s0)
    //   lw k1, 0(s0); addiu k1, k1, 1; sw k1, 0(s0)
    //   mfc0 k0, Count (9); addiu k0, k0, 60; mtc0 k0, Compare (11)
    //   mfc0 k0, Cause (13); sw k0, 8(s0)   // IP7 must now be cleared
    //   eret
    li(R.t9, 0x80000180);
    const handler = [
      m.mfc0(R.k0, 13),
      m.sw(R.k0, 4, R.s0),
      m.lw(R.k1, 0, R.s0),
      m.addiu(R.k1, R.k1, 1),
      m.sw(R.k1, 0, R.s0),
      m.mfc0(R.k0, 9),
      m.addiu(R.k0, R.k0, 60),
      m.mtc0(R.k0, 11),
      m.mfc0(R.k0, 13),
      m.sw(R.k0, 8, R.s0),
      m.eret(),
    ];
    for (let i = 0; i < handler.length; i++) {
      li(R.t0, handler[i]);
      emit(m.sw(R.t0, i * 4, R.t9));
    }

    emit(m.mtc0(R.zero, 9)); // Count = 0
    li(R.t0, 60);
    emit(m.mtc0(R.t0, 11)); // Compare = 60
    li(R.t0, 0x34008001); // CU1|CU0|FR|IM7|IE
    emit(m.mtc0(R.t0, 12)); // Enable timer IRQ

    // Spin until IRQ count == 2
    // loop: lw t1, 0(s0); addiu t2, zero, 2; bne t1, t2, -3; nop
    emit(m.lw(R.t1, 0, R.s0));
    emit(m.ori(R.t2, R.zero, 2));
    emit(m.bne(R.t1, R.t2, -3));
    emit(m.nop());
    emit(m.brk());
  });

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const mem = adapter.readMemory(0x00010000, 12);
  assert.equal(readBe32(mem, 0), 2, "Compare timer IRQ must fire twice");
  assert.notEqual(readBe32(mem, 4) & 0x8000, 0, "Cause IP7 must be set on timer interrupt");
  assert.equal(readBe32(mem, 8) & 0x8000, 0, "Writing Compare must clear Cause IP7");
});

test("N64 COP1 FPU executes single/double arithmetic, SQRT, CVT, LDC1/SDC1, and C.cond + BC1T/BC1F", () => {
  // Oracle: Real COP1 bytecode computes exact IEEE-754 f32/f64 results and sets FCR31 C bit.
  const rom = buildCustomZ64(({ emit, li }) => {
    li(R.s0, 0x80010000);
    // Write 1.5f (0x3FC00000), 2.25f (0x40100000), 9.0f (0x41100000), -7.8f (0xC0F9999A)
    // and doubles 3.5 (0x400C0000_00000000), 4.0 (0x40100000_00000000) into RDRAM
    li(R.t0, 0x3fc00000); emit(m.sw(R.t0, 0x00, R.s0));
    li(R.t0, 0x40100000); emit(m.sw(R.t0, 0x04, R.s0));
    li(R.t0, 0x41100000); emit(m.sw(R.t0, 0x08, R.s0));
    li(R.t0, 0xc0f9999a); emit(m.sw(R.t0, 0x0c, R.s0));
    li(R.t0, 0x400c0000); emit(m.sw(R.t0, 0x10, R.s0)); emit(m.sw(R.zero, 0x14, R.s0));
    li(R.t0, 0x40100000); emit(m.sw(R.t0, 0x18, R.s0)); emit(m.sw(R.zero, 0x1c, R.s0));

    // f0 = 1.5f, f2 = 2.25f, f4 = 1.5f + 2.25f = 3.75f
    emit(m.lwc1(0, 0x00, R.s0));
    emit(m.lwc1(2, 0x04, R.s0));
    emit(m.addS(4, 0, 2));
    emit(m.swc1(4, 0x40, R.s0));

    // f6 = sqrt(9.0f) = 3.0f
    emit(m.lwc1(6, 0x08, R.s0));
    emit(m.sqrtS(8, 6));
    emit(m.swc1(8, 0x44, R.s0));

    // f10 = 3.5d * 4.0d = 14.0d via LDC1/MUL.D/SDC1
    emit(m.ldc1(10, 0x10, R.s0));
    emit(m.ldc1(12, 0x18, R.s0));
    emit(m.mulD(14, 10, 12));
    emit(m.sdc1(14, 0x48, R.s0));

    // TRUNC.W.S(-7.8f) = -7, FLOOR.W.S(-7.8f) = -8
    emit(m.lwc1(16, 0x0c, R.s0));
    emit(m.truncWS(18, 16));
    emit(m.mfc1(R.t1, 18));
    emit(m.sw(R.t1, 0x50, R.s0));
    emit(m.floorWS(20, 16));
    emit(m.mfc1(R.t1, 20));
    emit(m.sw(R.t1, 0x54, R.s0));

    // C.LT.S(1.5f, 3.75f) -> true -> FCR31 bit 23 set -> BC1T taken (with delay slot!)
    emit(m.cLtS(0, 4));
    emit(m.cfc1(R.t2, 31));
    emit(m.sw(R.t2, 0x58, R.s0));
    emit(m.bc1t(2));
    emit(m.ori(R.t3, R.zero, 0x11)); // delay slot executes -> t3 = 0x11
    emit(m.ori(R.t3, R.zero, 0x99)); // skipped!
    emit(m.nop());
    emit(m.addiu(R.t3, R.t3, 0x22)); // landed -> t3 = 0x33
    emit(m.sw(R.t3, 0x5c, R.s0));
    emit(m.brk());
  });

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const mem = adapter.readMemory(0x00010040, 32);
  const dv = new DataView(mem.buffer, mem.byteOffset, mem.byteLength);
  assert.equal(dv.getFloat32(0x00, false), 3.75, "ADD.S 1.5 + 2.25 == 3.75");
  assert.equal(dv.getFloat32(0x04, false), 3.0, "SQRT.S 9.0 == 3.0");
  assert.equal(dv.getFloat64(0x08, false), 14.0, "MUL.D 3.5 * 4.0 == 14.0");
  assert.equal(dv.getInt32(0x10, false), -7, "TRUNC.W.S(-7.8) == -7");
  assert.equal(dv.getInt32(0x14, false), -8, "FLOOR.W.S(-7.8) == -8");
  assert.notEqual(dv.getUint32(0x18, false) & 0x00800000, 0, "C.LT.S must set FCR31 condition bit 23");
  assert.equal(dv.getUint32(0x1c, false), 0x33, "BC1T must execute delay slot and branch");
});

test("N64 PI DMA (ROM->RDRAM) + RSP DMA & IMEM scalar/vector execution + DMEM/IMEM readMemory", () => {
  // Oracle: CPU uses PI DMA to copy RSP microcode + vector data from ROM 0x10001800
  // to RDRAM, SP DMA into IMEM/DMEM, unhalts RSP, RSP executes scalar + vector VADD
  // + BREAK, and SP WR DMA copies DMEM results back to RDRAM.
  const rom = buildCustomZ64(({ dv, emit, li }) => {
    // Embed RSP microcode at ROM offset 0x1800 (64 bytes):
    //   lw t0, 0(zero)        ; DMEM[0] = 0x00010002
    //   addiu t0, t0, 10      ; t0 = 0x0001000C
    //   sw t0, 0x40(zero)     ; DMEM[0x40] = 0x0001000C
    //   lqv v1, 0(zero)       ; v1 = DMEM[0x00..0x0F]
    //   lqv v2, 16(zero)      ; v2 = DMEM[0x10..0x1F]
    //   vadd v3, v1, v2       ; v3 = v1 + v2 (8x s16 saturating)
    //   sqv v3, 0x50(zero)    ; DMEM[0x50..0x5F] = v3
    //   break
    const encLqv = (vt, off16, base) => ((0x32 << 26) | (base << 21) | (vt << 16) | (0x04 << 11) | ((off16 >> 4) & 0x7f)) >>> 0;
    const encSqv = (vt, off16, base) => ((0x3a << 26) | (base << 21) | (vt << 16) | (0x04 << 11) | ((off16 >> 4) & 0x7f)) >>> 0;
    const encVadd = (vd, vs, vt) => ((0x12 << 26) | (1 << 25) | (vt << 16) | (vs << 11) | (vd << 6) | 0x10) >>> 0;

    const rspCode = [
      m.lw(R.t0, 0, R.zero),
      m.addiu(R.t0, R.t0, 10),
      m.sw(R.t0, 0x40, R.zero),
      encLqv(1, 0x00, R.zero),
      encLqv(2, 0x10, R.zero),
      encVadd(3, 1, 2),
      encSqv(3, 0x50, R.zero),
      m.brk(),
    ];
    for (let i = 0; i < rspCode.length; i++) {
      dv.setUint32(0x1800 + i * 4, rspCode[i], false);
    }

    // Embed 32 bytes of vector input data at ROM offset 0x1900 (two 8x u16 vectors)
    const vecA = [1, 2, 100, 200, 300, 400, 500, 32760];
    const vecB = [10, 20, 50, 60, 70, 80, 90, 100]; // lane 7 saturates to 32767!
    for (let i = 0; i < 8; i++) {
      dv.setUint16(0x1900 + i * 2, vecA[i], false);
      dv.setUint16(0x1910 + i * 2, vecB[i], false);
    }

    // 1. PI DMA: ROM 0x10001800 -> RDRAM 0x00020000 (0x200 bytes)
    li(R.s0, 0xa4600000); // PI base
    li(R.t0, 0x00020000); emit(m.sw(R.t0, 0x00, R.s0)); // PI_DRAM_ADDR
    li(R.t0, 0x10001800); emit(m.sw(R.t0, 0x04, R.s0)); // PI_CART_ADDR
    li(R.t0, 0x01ff); emit(m.sw(R.t0, 0x0c, R.s0)); // PI_WR_LEN (512 bytes)
    // Capture PI_STATUS before & after clearing interrupt
    li(R.s3, 0x80010000);
    emit(m.lw(R.t1, 0x10, R.s0));
    emit(m.sw(R.t1, 0x00, R.s3));
    li(R.t0, 0x02); emit(m.sw(R.t0, 0x10, R.s0)); // Clear PI IRQ

    // 2. SP DMA: RDRAM 0x00020000 -> IMEM 0x1000 (32 bytes)
    li(R.s1, 0xa4040000); // SP base
    li(R.t0, 0x1000); emit(m.sw(R.t0, 0x00, R.s1)); // SP_MEM_ADDR = IMEM 0
    li(R.t0, 0x00020000); emit(m.sw(R.t0, 0x04, R.s1)); // SP_DRAM_ADDR
    li(R.t0, 31); emit(m.sw(R.t0, 0x08, R.s1)); // SP_RD_LEN = 32 bytes

    // 3. SP DMA: RDRAM 0x00020100 -> DMEM 0x0000 (32 bytes)
    emit(m.sw(R.zero, 0x00, R.s1)); // SP_MEM_ADDR = DMEM 0
    li(R.t0, 0x00020100); emit(m.sw(R.t0, 0x04, R.s1));
    li(R.t0, 31); emit(m.sw(R.t0, 0x08, R.s1));

    // 4. Set SP_PC = 0, unhalt RSP (SP_STATUS write bit 0 = clear HALT, bit 2 = clear BROKE)
    li(R.s2, 0xa4080000);
    emit(m.sw(R.zero, 0x00, R.s2));
    li(R.t0, 0x05); emit(m.sw(R.t0, 0x10, R.s1));

    // Poll until SP_STATUS HALT (bit 0) is set again
    emit(m.lw(R.t1, 0x10, R.s1));
    emit(m.andi(R.t2, R.t1, 0x01));
    emit(m.beq(R.t2, R.zero, -3));
    emit(m.nop());
    emit(m.sw(R.t1, 0x04, R.s3)); // Store final SP_STATUS (HALT|BROKE == 3)

    // 5. SP WR DMA: DMEM 0x0040 -> RDRAM 0x00010040 (32 bytes)
    li(R.t0, 0x0040); emit(m.sw(R.t0, 0x00, R.s1));
    li(R.t0, 0x00010040); emit(m.sw(R.t0, 0x04, R.s1));
    li(R.t0, 31); emit(m.sw(R.t0, 0x0c, R.s1)); // SP_WR_LEN
    emit(m.brk());
  });

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const statusMem = adapter.readMemory(0x00010000, 8);
  assert.notEqual(readBe32(statusMem, 0) & 0x08, 0, "PI DMA must assert PI_STATUS interrupt bit");
  assert.equal(readBe32(statusMem, 4) & 0x03, 0x03, "RSP BREAK must set HALT + BROKE bits");

  // Verify RSP scalar + vector output copied back via SP WR DMA
  const outMem = adapter.readMemory(0x00010040, 32);
  const dv = new DataView(outMem.buffer, outMem.byteOffset, outMem.byteLength);
  assert.equal(dv.getUint32(0x00, false), 0x0001000c, "RSP scalar LW+ADDIU+SW must write 0x0001000C");
  const expectedVec = [11, 22, 150, 260, 370, 480, 590, 32767];
  for (let i = 0; i < 8; i++) {
    assert.equal(dv.getUint16(0x10 + i * 2, false), expectedVec[i], `RSP VADD lane ${i} mismatch`);
  }

  // Verify DMEM and IMEM direct readMemory access
  const dmemDirect = adapter.readMemory(0x04000040, 4);
  assert.equal(readBe32(dmemDirect, 0), 0x0001000c, "readMemory(0x04000040) must read RSP DMEM");
  const imemDirect = adapter.readMemory(0x04001000, 4);
  assert.equal(readBe32(imemDirect, 0), m.lw(R.t0, 0, R.zero), "readMemory(0x04001000) must read RSP IMEM");
});

test("N64 RDP renders Fill_Rectangle (scissored), Load_Tile + Texture_Rectangle, Shaded Triangle, and Sync_Full DP IRQ", () => {
  // Oracle: Real 64-bit RDP command list submitted via DPC_START/DPC_END rasterizes
  // scissored fill, TMEM texture rect, and Gouraud shaded triangle into RDRAM color image,
  // displays via VI, asserts MI_INTR DP bit, and round-trips through snapshot/restore.
  const rom = buildCustomZ64(({ dv, emit, li }) => {
    // Build 4x4 RGBA5551 texture at ROM offset 0x1800 (red/white checkerboard)
    const RED5551 = 0xf801;
    const WHT5551 = 0xffff;
    for (let y = 0; y < 4; y++) {
      for (let x = 0; x < 4; x++) {
        dv.setUint16(0x1800 + (y * 4 + x) * 2, ((x ^ y) & 1) ? WHT5551 : RED5551, false);
      }
    }

    // Build 64-bit RDP display list at ROM offset 0x1900
    const dl = [];
    const push64 = (hi, lo) => { dl.push(hi >>> 0, lo >>> 0); };

    // 1. Set_Color_Image: fmt=RGBA(0), size=16b(2), width=320 (319), addr=0x00100000
    push64((0x3f << 24) | (2 << 19) | 319, 0x00100000);
    // 2. Set_Scissor: (10,10)..(310,230) in 10.2 fixed point
    push64((0x2d << 24) | ((10 << 2) << 12) | (10 << 2), ((310 << 2) << 12) | (230 << 2));
    // 3. Set_Other_Modes: cycle_type = FILL (3 << 20 in hi)
    push64((0x2f << 24) | (3 << 20), 0);
    // 4. Set_Fill_Color: pure blue RGBA5551 (0x003F003F)
    push64(0x37 << 24, 0x003f003f);
    // 5. Fill_Rectangle: (0,0)..(319,239) -> clipped to (10,10)..(309,229)!
    push64((0x36 << 24) | ((319 << 2) << 12) | (239 << 2), 0);

    // 6. Load 4x4 RGBA5551 texture from RDRAM 0x00020000 into TMEM tile 0
    push64((0x3d << 24) | (2 << 19) | 3, 0x00020000); // Set_Texture_Image (width=4)
    push64((0x35 << 24) | (2 << 19) | (1 << 9) | 0, 0); // Set_Tile 0: RGBA16, line=1 (8B), tmem=0
    push64((0x34 << 24), ((3 << 2) << 12) | (3 << 2)); // Load_Tile 0: (0,0)..(3,3)
    push64((0x2f << 24) | (0 << 20), 0); // Set_Other_Modes: 1-cycle
    // 7. Texture_Rectangle: (20,20)..(24,24), tile 0, s=0, t=0, dsdx=1.0 (0x0400), dtdy=1.0 (0x0400)
    push64((0x24 << 24) | ((24 << 2) << 12) | (24 << 2), ((20 << 2) << 12) | (20 << 2));
    push64(0x00000000, (0x0400 << 16) | 0x0400);

    // 8. Shaded Triangle (0x0C): lft=1, top=(100,40), mid=(140,80), bot=(100,80)
    //    Major edge H: x=100 (dxhdy=0), Minor edge M: x=100..140 (dxmdy=+1.0), L: x=140 (dxldy=0)
    //    Shade: start R=255, G=0, B=0, A=255; dRdX = -6.0, dGdX = +6.0
    push64((0x0c << 24) | (1 << 23) | (80 << 2), ((80 << 2) << 16) | (40 << 2));
    push64(140 << 16, 0); // xl=140, dxldy=0
    push64(100 << 16, 0); // xh=100, dxhdy=0
    push64(100 << 16, 1 << 16); // xm=100, dxmdy=+1.0
    // Shade 8 words: s0(RGBA int), s1(dRGBA/dx int), s2(RGBA frac), s3(dRGBA/dx frac), s4..s7(dE/dY = 0)
    push64((255 << 16) | 0, (0 << 16) | 255); // s0: R=255, G=0, B=0, A=255
    push64((((-6) & 0xffff) << 16) | 6, 0); // s1: dRdX=-6, dGdX=+6, dBdX=0, dAdX=0
    push64(0, 0); // s2 frac
    push64(0, 0); // s3 frac
    push64(0, 0); // s4 dE int
    push64(0, 0); // s5 dY int
    push64(0, 0); // s6 dE frac
    push64(0, 0); // s7 dY frac

    // 9. Textured Triangle (0x0A): lft=1, tile=0, top=(180,40), mid=(184,44), bot=(180,44)
    //    Samples 4x4 checkerboard tile 0 with dSdX = 1.0 texel (32 in S10.5), dTdE = 1.0 texel
    push64((0x0a << 24) | (1 << 23) | (44 << 2), ((44 << 2) << 16) | (40 << 2));
    push64(184 << 16, 0); // xl=184
    push64(180 << 16, 0); // xh=180
    push64(180 << 16, 1 << 16); // xm=180, dxmdy=+1.0
    // Texture 8 words: t0(S,T,W int), t1(dS/dx,dT/dx int), t2..t3(frac), t4(dS/dE,dT/dE int), t5..t7
    push64(0, 0); // t0: S=0, T=0
    push64((32 << 16) | 0, 0); // t1: dSdX=1.0 texel (32 in S10.5)
    push64(0, 0); // t2 frac
    push64(0, 0); // t3 frac
    push64((0 << 16) | 32, 0); // t4: dTdE=1.0 texel (32 in S10.5)
    push64(0, 0); // t5
    push64(0, 0); // t6
    push64(0, 0); // t7

    // 10. Sync_Full (0x29) -> asserts MI_INTR bit 5 (0x20)
    push64(0x29 << 24, 0);

    for (let i = 0; i < dl.length; i++) {
      dv.setUint32(0x1900 + i * 4, dl[i], false);
    }
    const dlBytes = dl.length * 4;

    // CPU program:
    // PI DMA texture (0x1800 -> 0x00020000) & display list (0x1900 -> 0x00020100)
    li(R.s0, 0xa4600000);
    li(R.t0, 0x00020000); emit(m.sw(R.t0, 0x00, R.s0));
    li(R.t0, 0x10001800); emit(m.sw(R.t0, 0x04, R.s0));
    li(R.t0, 0x02ff); emit(m.sw(R.t0, 0x0c, R.s0));

    // Configure VI: RGBA5551, origin=0x00100000, width=320
    li(R.s1, 0xa4400000);
    li(R.t0, 0x00100000); emit(m.sw(R.t0, 0x04, R.s1));
    li(R.t0, 320); emit(m.sw(R.t0, 0x08, R.s1));
    li(R.t0, 2); emit(m.sw(R.t0, 0x00, R.s1));

    // Kick RDP: DPC_START=0x00020100, DPC_END=0x00020100 + dlBytes
    li(R.s2, 0xa4100000);
    li(R.t0, 0x00020100); emit(m.sw(R.t0, 0x00, R.s2));
    li(R.t0, 0x00020100 + dlBytes); emit(m.sw(R.t0, 0x04, R.s2));

    // Record MI_INTR to RDRAM 0x00010000
    li(R.s3, 0xa4300000);
    emit(m.lw(R.t1, 0x08, R.s3));
    li(R.t2, 0x80010000);
    emit(m.sw(R.t1, 0x00, R.t2));
    emit(m.brk());
  });

  const adapter = createN64Adapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  // Verify MI_INTR DP interrupt bit (0x20)
  const miIntr = readBe32(adapter.readMemory(0x00010000, 4), 0);
  assert.notEqual(miIntr & 0x20, 0, "RDP Sync_Full must assert MI_INTR bit 5 (DP)");

  const fb = adapter.getFrame().rgba;
  const pxAt = (x, y) => {
    const o = (y * N64_WIDTH + x) * 4;
    return [fb[o], fb[o + 1], fb[o + 2]];
  };

  // Outside scissor (5, 5) must remain black (0, 0, 0)
  assert.deepEqual(pxAt(5, 5), [0, 0, 0], "Scissor must clip pixels outside (10,10)..(310,230)");
  // Inside scissored Fill_Rectangle (15, 15) must be blue (0, 0, 255)
  assert.deepEqual(pxAt(15, 15), [0, 0, 255], "Fill_Rectangle must paint blue inside scissor");
  // Inside Texture_Rectangle checkerboard: (20,20)=red, (21,20)=white
  assert.deepEqual(pxAt(20, 20), [255, 0, 0], "Texture_Rectangle (0,0) texel must be red");
  assert.deepEqual(pxAt(21, 20), [255, 255, 255], "Texture_Rectangle (1,0) texel must be white");
  // Inside Shaded Triangle at y=70: x=101 is mostly red, x=128 is shifted toward green!
  const leftTri = pxAt(101, 70);
  const rightTri = pxAt(128, 70);
  assert.ok(leftTri[0] > 200 && leftTri[1] < 40, `Expected reddish left edge, got ${leftTri}`);
  assert.ok(rightTri[1] > 120 && rightTri[0] < 120, `Expected greenish right interior, got ${rightTri}`);
  // Inside Textured Triangle (0x0A) at y=42 (t=2): x=180 (s=0)->red, x=181 (s=1)->white
  assert.deepEqual(pxAt(180, 42), [255, 0, 0], "Textured Triangle (0,2) texel must be red");
  assert.deepEqual(pxAt(181, 42), [255, 255, 255], "Textured Triangle (1,2) texel must be white");

  // Snapshot/restore roundtrip preserves rendered RDP state bit-for-bit
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const fbHash = sha256Hex(fb);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(sha256Hex(adapter.getFrame().rgba), fbHash);
});

