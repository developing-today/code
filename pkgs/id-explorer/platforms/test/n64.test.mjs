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
