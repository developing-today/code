import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  GENESIS_BUTTON,
  GENESIS_CORE_WASM_URL,
  GENESIS_FB_BYTES,
  GENESIS_HEIGHT,
  GENESIS_MAX_ROM_BYTES,
  GENESIS_RAM_BYTES,
  GENESIS_SYSTEM_DESCRIPTOR,
  GENESIS_WIDTH,
  createAdapter,
  createGenesisAdapter,
  validateGenesisCoreWasm,
  validateGenesisRom,
} from "../adapters/genesis.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES = path.resolve(HERE, "../fixtures/genesis");
const ADAPTER_PATH = path.resolve(HERE, "../adapters/genesis.mjs");

const CORE_WASM = new Uint8Array(fs.readFileSync(fileURLToPath(GENESIS_CORE_WASM_URL)));
const HOMEBREW_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "homebrew.md")));
const HOMEBREW_GEN = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "homebrew-genesis.gen")));
const EMPTY_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "empty.md")));
const TRUNCATED_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "truncated.md")));
const BAD_MAGIC_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "bad-magic.md")));
const BAD_VECTOR_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "bad-vector.md")));
const BAD_BOUNDS_MD = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "bad-bounds.md")));
const BAD_IMPORT_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "bad-import.wasm")));
const OVERSIZED_MEM_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "oversized-mem.wasm")));
const START_SECTION_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES, "start-section.wasm")));

function countNonZeroRgbPixels(rgba) {
  let count = 0;
  for (let i = 0; i < rgba.length; i += 4) {
    if (rgba[i] !== 0 || rgba[i + 1] !== 0 || rgba[i + 2] !== 0) count++;
  }
  return count;
}

function readBe32(bytes, off) {
  return (
    ((bytes[off] << 24) | (bytes[off + 1] << 16) | (bytes[off + 2] << 8) | bytes[off + 3]) >>> 0
  );
}

function readBe16(bytes, off) {
  return ((bytes[off] << 8) | bytes[off + 1]) >>> 0;
}

test("Genesis descriptor, Contract #3 factory parity, and cartridge manifest are valid", () => {
  // Oracle: system-registry validateSystemDescriptor, adapter-contract assertAdapterContract, cartridge-manifest schema.
  const descRes = validateSystemDescriptor(GENESIS_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.errors?.join("; "));
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.systemId, "genesis");
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.profileId, "genesis-homebrew");
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.runtimeKind, "cartridge-machine");
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.rocAppPlatform, false);
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.status, "experimental");
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.compatibility.tier, "homebrew-subset");
  assert.deepEqual(GENESIS_SYSTEM_DESCRIPTOR.extensions, [".md", ".bin", ".gen"]);
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/genesis/");
  assert.equal(GENESIS_SYSTEM_DESCRIPTOR.license.spdx, "MIT");
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.upstreamUrl,
    "https://github.com/pixel-clover/sandopolis",
  );
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.revision,
    "79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
  );
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.noticesPath,
    "pkgs/id-explorer/platforms/notices/genesis.json",
  );

  for (const args of [
    [],
    [null],
    [{}],
    [{ seed: 42 }],
    [{ systemId: "genesis" }],
    [{ descriptor: GENESIS_SYSTEM_DESCRIPTOR }],
    [GENESIS_SYSTEM_DESCRIPTOR],
  ]) {
    const adapter = createAdapter(...args);
    assertAdapterContract(adapter);
    const diag = adapter.getDiagnostics();
    const diagRes = validateDiagnostics(diag);
    assert.equal(diagRes.ok, true, diagRes.errors?.join("; "));
  }

  assert.throws(() => createAdapter({ systemId: "nes" }), /Unsupported systemId/);
  assert.throws(() => createAdapter({ unknownOpt: 1 }), /Unknown createGenesisAdapter option/);

  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  assert.throws(() => createAdapter(proxy), TypeError);

  const manifest = JSON.parse(fs.readFileSync(path.join(FIXTURES, "manifest.json"), "utf8"));
  assert.equal(Array.isArray(manifest), true);
  assert.equal(manifest.length, 1);
  const mRes = validateCartridgeManifest(manifest[0]);
  assert.equal(mRes.ok, true, mRes.errors?.join("; "));
  assert.equal(manifest[0].sizeBytes, HOMEBREW_MD.byteLength);
  assert.equal(manifest[0].sha256, sha256Hex(HOMEBREW_MD));
  assert.deepEqual(TRUNCATED_MD, HOMEBREW_MD.slice(0, 256));
  for (const bad of [BAD_BOUNDS_MD, BAD_MAGIC_MD, BAD_VECTOR_MD]) {
    assert.equal(bad.byteLength, HOMEBREW_MD.byteLength);
  }
});

test("Genesis adapter enforces zero ambient Node/browser/nondeterminism APIs", () => {
  // Oracle: adapter sandbox policy (no ambient I/O, eval, fetch, clock, or RNG).
  const src = fs.readFileSync(ADAPTER_PATH, "utf8");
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
    assert.equal(re.test(src), false, `Forbidden API matched in genesis.mjs: ${re}`);
  }
});

test("Genesis WASM core is strictly import-free and negative WASM fixtures are rejected", () => {
  // Oracle: W3C WASM section validation + WebAssembly.Module.imports(mod).length === 0 + Plaza ABI v1.
  const coreCheck = validateGenesisCoreWasm(CORE_WASM);
  assert.equal(coreCheck.ok, true, coreCheck.reason);

  const mod = new WebAssembly.Module(CORE_WASM);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  assert.equal(validateGenesisCoreWasm(BAD_IMPORT_WASM).code, "imports_forbidden");
  assert.equal(validateGenesisCoreWasm(OVERSIZED_MEM_WASM).code, "memory_too_large");
  assert.equal(validateGenesisCoreWasm(START_SECTION_WASM).code, "start_section_forbidden");

  assert.throws(
    () => createGenesisAdapter({ coreWasmBytes: BAD_IMPORT_WASM }),
    /imports_forbidden/,
  );
  assert.throws(
    () => createGenesisAdapter({ coreWasmBytes: OVERSIZED_MEM_WASM }),
    /memory_too_large/,
  );
  assert.throws(
    () => createGenesisAdapter({ coreWasmBytes: START_SECTION_WASM }),
    /start_section_forbidden/,
  );
});

test("Genesis ROM validator accepts SEGA MEGA DRIVE & SEGA GENESIS and rejects invalid/oversized ROMs", () => {
  // Oracle: Sega Genesis 68K header specification at 0x0000..0x01AF.
  const mdRes = validateGenesisRom(HOMEBREW_MD);
  assert.equal(mdRes.ok, true, mdRes.reason);
  assert.equal(mdRes.consoleSignature, "SEGA MEGA DRIVE ");
  assert.equal(mdRes.initialPc, 0x0200);

  const genRes = validateGenesisRom(HOMEBREW_GEN);
  assert.equal(genRes.ok, true, genRes.reason);
  assert.equal(genRes.consoleSignature, "SEGA GENESIS    ");

  assert.equal(validateGenesisRom(EMPTY_MD).code, "truncated_rom");
  assert.equal(validateGenesisRom(TRUNCATED_MD).code, "truncated_rom");
  assert.equal(validateGenesisRom(BAD_MAGIC_MD).code, "bad_magic");
  assert.equal(validateGenesisRom(BAD_VECTOR_MD).code, "invalid_reset_vector");
  assert.equal(validateGenesisRom(BAD_BOUNDS_MD).code, "invalid_rom_bounds");

  const oddRom = new Uint8Array(HOMEBREW_MD.length + 1);
  oddRom.set(HOMEBREW_MD);
  assert.equal(validateGenesisRom(oddRom).code, "unaligned_rom");

  const oversized = new Uint8Array(GENESIS_MAX_ROM_BYTES + 2);
  oversized.set(HOMEBREW_MD);
  assert.equal(validateGenesisRom(oversized).code, "rom_too_large");

  // Missing coreWasmBytes fails cleanly
  const noCoreAdapter = createGenesisAdapter();
  const loadNoCore = noCoreAdapter.load(HOMEBREW_MD);
  assert.equal(loadNoCore.ok, false);
  assert.equal(loadNoCore.code, "missing_core_wasm");
});

test("Real Motorola 68000 execution, instruction stepping, VDP rendering, and RAM counters", () => {
  // Oracle: 68K instruction stepping advances PC & cycles; runFrame executes VDP writes & Level 6 VBlank IRQ.
  const adapter = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  const loadRes = adapter.load(HOMEBREW_MD, { cartId: "genesis/homebrew-beacon" });
  assert.equal(loadRes.ok, true, loadRes.reason);

  const dbg0 = adapter.getDebugState();
  assert.equal(dbg0.pc, 0x0200);
  assert.equal(dbg0.sp, 0x00fffe00);

  // Step 1 real 68000 instruction (MOVEA.L #0x00C00004, A0 -> 6 bytes)
  const step1 = adapter.step();
  assert.equal(step1.ok, true);
  assert.equal(step1.ran, true);
  assert.equal(step1.pc, 0x0206);
  assert.ok(step1.cycles > 0);
  const dbg1 = adapter.getDebugState();
  assert.equal(dbg1.registers.A0, 0x00c00004);

  // Run 5 frames
  for (let i = 0; i < 5; i++) {
    const f = adapter.runFrame();
    assert.equal(f.ok, true, f.reason);
    assert.equal(f.ran, true);
    assert.equal(f.frameCount, i + 1);
  }

  const frame = adapter.getFrame();
  assert.equal(frame.width, GENESIS_WIDTH);
  assert.equal(frame.height, GENESIS_HEIGHT);
  assert.equal(frame.rgba.length, GENESIS_FB_BYTES);
  assert.ok(countNonZeroRgbPixels(frame.rgba) > 10_000, "rendered frame should be non-blank");

  // Verify 68K RAM state: frame_counter (0xFF0000) and vblank_ticks (0xFF000E) incremented
  const ramHead = adapter.readMemory(0, 16);
  assert.equal(ramHead.length, 16);
  const frameCounter = readBe32(ramHead, 0);
  const beaconX = readBe16(ramHead, 4);
  const beaconY = readBe16(ramHead, 6);
  const vblankTicks = readBe16(ramHead, 14);
  assert.ok(frameCounter >= 4, `expected frame_counter >= 4, got ${frameCounter}`);
  assert.equal(beaconX, 18);
  assert.equal(beaconY, 12);
  assert.ok(vblankTicks >= 4, `expected vblank_ticks >= 4, got ${vblankTicks}`);
});

test("Joypad 1 input (0xA10003 TH-mux) visibly changes framebuffer pixels and 68K RAM state", () => {
  // Oracle: holding Right + Button A moves beacon X and cycles CRAM palette color, changing framebuffer SHA-256.
  const a1 = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  const a2 = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(a1.load(HOMEBREW_MD).ok, true);
  assert.equal(a2.load(HOMEBREW_MD).ok, true);

  // Warm up 2 frames identically
  for (let i = 0; i < 2; i++) {
    assert.equal(a1.runFrame().ok, true);
    assert.equal(a2.runFrame().ok, true);
  }
  const baseHash = sha256Hex(a1.getFrame().rgba);
  assert.equal(sha256Hex(a2.getFrame().rgba), baseHash);

  // Press Right + A on a2
  assert.equal(a2.keyDown("ArrowRight"), true);
  assert.equal(a2.keyDown("z"), true);
  for (let i = 0; i < 3; i++) {
    assert.equal(a1.runFrame().ok, true);
    assert.equal(a2.runFrame().ok, true);
  }
  assert.equal(a2.keyUp("ArrowRight"), true);
  assert.equal(a2.keyUp("z"), true);

  const hashIdle = sha256Hex(a1.getFrame().rgba);
  const hashInput = sha256Hex(a2.getFrame().rgba);
  assert.notEqual(hashInput, hashIdle, "input must visibly change rendered framebuffer");

  const ramIdle = a1.readMemory(0, 16);
  const ramInput = a2.readMemory(0, 16);
  assert.equal(readBe16(ramIdle, 4), 18);
  assert.ok(readBe16(ramInput, 4) > 18, "beacon_x should increase on Right input");
  assert.notEqual(readBe16(ramInput, 8), 0, "color_idx should change on Button A input");
});

test("Save/load state (id.vm-save/v1) round-trips bit-identically and rolls back atomically on invalid envelopes", () => {
  // Oracle: snapshot -> advance with input -> restore reproduces exact framebuffer, RAM, and registers; bad envelopes leave live state untouched.
  const adapter = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(HOMEBREW_MD).ok, true);

  adapter.setInput({ buttons: GENESIS_BUTTON.DOWN });
  for (let i = 0; i < 3; i++) assert.equal(adapter.runFrame().ok, true);
  adapter.setInput({ buttons: 0 });

  const snapRes = adapter.snapshot();
  assert.equal(snapRes.ok, true, snapRes.reason);
  const savedFrameHash = sha256Hex(adapter.getFrame().rgba);
  const savedRam = adapter.readMemory(0, 32);
  const savedDbg = adapter.getDebugState();

  // Advance further and mutate state
  adapter.setInput({ buttons: GENESIS_BUTTON.LEFT | GENESIS_BUTTON.B });
  for (let i = 0; i < 4; i++) assert.equal(adapter.runFrame().ok, true);
  const divergedHash = sha256Hex(adapter.getFrame().rgba);
  assert.notEqual(divergedHash, savedFrameHash);

  // Attempt invalid restores — must fail and leave diverged state intact
  const wrongSys = { ...snapRes.envelope, systemId: "snes" };
  assert.equal(adapter.restore(wrongSys).ok, false);

  const futureVer = { ...snapRes.envelope, stateVersion: 99 };
  assert.equal(adapter.restore(futureVer).ok, false);

  const tampered = {
    ...snapRes.envelope,
    payload: {
      ...snapRes.envelope.payload,
      stateSha256: "0".repeat(64),
    },
  };
  assert.equal(adapter.restore(tampered).ok, false);
  assert.equal(sha256Hex(adapter.getFrame().rgba), divergedHash);

  // Valid restore
  const restoreRes = adapter.restore(snapRes.envelope);
  assert.equal(restoreRes.ok, true, restoreRes.reason);
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedFrameHash);
  assert.deepEqual(adapter.readMemory(0, 32), savedRam);
  assert.equal(adapter.getDebugState().pc, savedDbg.pc);
});

test("Reset idempotency, determinism across independent runs, and Live Debug contract", () => {
  // Oracle: two fresh adapters and a resetSameRom() adapter produce bit-identical frames/RAM; Live Debug is separate from getDiagnostics().
  const a1 = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  const a2 = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(a1.load(HOMEBREW_MD).ok, true);
  assert.equal(a2.load(HOMEBREW_MD).ok, true);

  const script = [0, GENESIS_BUTTON.RIGHT, GENESIS_BUTTON.DOWN, GENESIS_BUTTON.A, 0];
  for (const mask of script) {
    a1.setInput({ buttons: mask });
    a2.setInput({ buttons: mask });
    assert.equal(a1.runFrame().ok, true);
    assert.equal(a2.runFrame().ok, true);
  }

  const f1 = a1.getFrame().rgba;
  const f2 = a2.getFrame().rgba;
  assert.equal(sha256Hex(f1), sha256Hex(f2));
  assert.deepEqual(a1.readMemory(0, 64), a2.readMemory(0, 64));

  // Reset a1 and replay same script
  assert.equal(a1.resetSameRom().ok, true);
  for (const mask of script) {
    a1.setInput({ buttons: mask });
    assert.equal(a1.runFrame().ok, true);
  }
  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(f2));

  // Live Debug contract checks
  const dbg = a1.getDebugState();
  assert.equal(typeof dbg.pc, "number");
  assert.equal(typeof dbg.sp, "number");
  assert.equal(dbg.memorySize, GENESIS_RAM_BYTES);
  assert.equal(typeof dbg.registers.D0, "number");
  assert.equal(typeof dbg.registers.A7, "number");
  assert.equal(Array.isArray(dbg.regions), true);

  // readMemory clamping
  assert.equal(a1.readMemory(-10, 8).length, 8);
  assert.equal(a1.readMemory(GENESIS_RAM_BYTES - 4, 16).length, 4);
  assert.equal(a1.readMemory(GENESIS_RAM_BYTES + 100, 16).length, 0);

  // getVramSnapshot
  const vramSnap = a1.getVramSnapshot();
  assert.equal(vramSnap.width, GENESIS_WIDTH);
  assert.equal(vramSnap.height, GENESIS_HEIGHT);
  assert.equal(vramSnap.pixels.length, GENESIS_FB_BYTES);
  assert.equal(vramSnap.palette.length, 64);

  // getDiagnostics strictly adheres to allowlist (no debug registers/memory leaked)
  const diag = a1.getDiagnostics();
  const diagCheck = validateDiagnostics(diag);
  assert.equal(diagCheck.ok, true, diagCheck.errors?.join("; "));
  assert.equal("registers" in diag, false);
  assert.equal("memorySize" in diag, false);
});
