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
    "https://github.com/pixel-clover/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
  );
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.revision,
    "79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
  );
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.vendorUrl,
    "https://github.com/developing-today-vendored/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
  );
  assert.equal(
    GENESIS_SYSTEM_DESCRIPTOR.license.licenseUrl,
    "https://github.com/pixel-clover/sandopolis/blob/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf/LICENSE",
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

// ---------------------------------------------------------------------------
// Hardware Subsystem Execution Tests (SAT, Window, 2-Cell VSRAM, H32, DMA, Z80)
// ---------------------------------------------------------------------------

function cram9(r3, g3, b3) {
  return ((b3 & 7) << 9) | ((g3 & 7) << 5) | ((r3 & 7) << 1);
}

function vdpVramWriteCmd(addr, dma = false) {
  const hi = 0x4000 | (addr & 0x3fff);
  const lo = ((addr >> 14) & 3) | (dma ? 0x0080 : 0x0000);
  return ((hi << 16) | lo) >>> 0;
}

function vdpVramReadCmd(addr) {
  const hi = addr & 0x3fff;
  const lo = (addr >> 14) & 3;
  return ((hi << 16) | lo) >>> 0;
}

function vdpCramWriteCmd(addr, dma = false) {
  const hi = 0xc000 | (addr & 0x3fff);
  const lo = ((addr >> 14) & 3) | (dma ? 0x0080 : 0x0000);
  return ((hi << 16) | lo) >>> 0;
}

function vdpVsramWriteCmd(addr) {
  const hi = 0x4000 | (addr & 0x3fff);
  const lo = 0x0010 | ((addr >> 14) & 3);
  return ((hi << 16) | lo) >>> 0;
}

function vdpVramCopyCmd(addr) {
  const hi = addr & 0x3fff;
  const lo = 0x00c0 | ((addr >> 14) & 3);
  return ((hi << 16) | lo) >>> 0;
}

function createM68kTestRom({ size = 8192 } = {}) {
  const buf = new Uint8Array(size);
  const dv = new DataView(buf.buffer);
  let pos = 0x0200;
  const w16 = (v) => { dv.setUint16(pos, v & 0xffff, false); pos += 2; };
  const w32 = (v) => { dv.setUint32(pos, v >>> 0, false); pos += 4; };
  const moveaLImm = (an, imm32) => { w16(0x207c | ((an & 7) << 9)); w32(imm32); };
  const moveWImmInd = (an, imm16) => { w16(0x30bc | ((an & 7) << 9)); w16(imm16); };
  const moveLImmInd = (an, imm32) => { w16(0x20bc | ((an & 7) << 9)); w32(imm32); };
  const moveWIndToAbsL = (an, addr32) => { w16(0x33d0 | (an & 7)); w32(addr32); }; // MOVE.W (An), (xxx).L
  const moveWImmAbsL = (addr32, imm16) => { w16(0x33fc); w16(imm16); w32(addr32); };
  const moveBImmAbsL = (addr32, imm8) => { w16(0x13fc); w16(imm8 & 0xff); w32(addr32); };
  const moveBAbsLToAbsL = (src32, dst32) => { w16(0x13f9); w32(src32); w32(dst32); };
  const vdpReg = (r, v) => moveWImmInd(0, 0x8000 | ((r & 0x1f) << 8) | (v & 0xff));
  const braSelf = () => w16(0x60fe);

  const finalize = () => {
    dv.setUint32(0x0000, 0x00fffe00, false);
    dv.setUint32(0x0004, 0x00000200, false);
    const magic = "SEGA MEGA DRIVE ";
    for (let i = 0; i < 16; i++) buf[0x0100 + i] = magic.charCodeAt(i);
    const title = "GENESIS HW TEST";
    for (let i = 0; i < title.length; i++) buf[0x0120 + i] = title.charCodeAt(i);
    dv.setUint32(0x01a0, 0x00000000, false);
    dv.setUint32(0x01a4, buf.length - 1, false);
    let sum = 0;
    for (let i = 0x0200; i < buf.length; i += 2) sum = (sum + dv.getUint16(i, false)) & 0xffff;
    dv.setUint16(0x018e, sum, false);
    return buf;
  };
  return {
    buf, dv, get pos() { return pos; },
    w16, w32, moveaLImm, moveWImmInd, moveLImmInd, moveWIndToAbsL,
    moveWImmAbsL, moveBImmAbsL, moveBAbsLToAbsL, vdpReg, braSelf, finalize,
  };
}

function readGenesisPixelRgb(frame, x, y) {
  const off = (y * GENESIS_WIDTH + x) * 4;
  return [frame.rgba[off], frame.rgba[off + 1], frame.rgba[off + 2]];
}

test("Genesis VDP SAT sprites (column-major, flip, priority, X=0 masking), Window Plane, 2-cell VSRAM, and H32 mode", () => {
  // Oracle: SAT renders column-major multi-tile sprites with link traversal & X=0 scanline masking;
  // Window replaces Plane A in R18 band; R11 bit 2 enables per-2-cell VSRAM scroll; R12=0x00 limits active width to 256px.
  const m = createM68kTestRom();
  m.moveaLImm(0, 0x00c00004); // A0 = VDP Ctrl
  m.moveaLImm(1, 0x00c00000); // A1 = VDP Data

  m.vdpReg(0, 0x04);
  m.vdpReg(1, 0x44); // Display enable + Genesis mode
  m.vdpReg(2, 0x30); // Plane A = 0xC000
  m.vdpReg(3, 0x28); // Window = 0xA000
  m.vdpReg(4, 0x07); // Plane B = 0xE000
  m.vdpReg(5, 0x58); // SAT = 0xB000 (0x58 << 9 = 0xB000)
  m.vdpReg(7, 0x00); // Backdrop = CRAM 0 (black)
  m.vdpReg(11, 0x04); // 2-cell VSRAM vertical scroll enabled!
  m.vdpReg(12, 0x00); // H32 mode (256px active width!)
  m.vdpReg(13, 0x2e); // HScroll = 0xB800
  m.vdpReg(15, 0x02); // Auto-inc = 2
  m.vdpReg(16, 0x00); // 32x32 planes
  m.vdpReg(17, 0x00); // Window H disabled
  m.vdpReg(18, 0x02); // Window V: top 16px (y < 16)

  // CRAM palette 0:
  // 0: black, 1: red (255,0,0), 2: green (0,255,0), 3: blue (0,0,255),
  // 4: yellow (255,255,0), 5: cyan (0,255,255), 6: magenta (255,0,255), 7: white (255,255,255)
  m.moveLImmInd(0, vdpCramWriteCmd(0));
  for (const col of [
    cram9(0, 0, 0), cram9(7, 0, 0), cram9(0, 7, 0), cram9(0, 0, 7),
    cram9(7, 7, 0), cram9(0, 7, 7), cram9(7, 0, 7), cram9(7, 7, 7),
  ]) {
    m.moveWImmInd(1, col);
  }

  // Upload solid tiles 1..6 (colors 1..6) at VRAM 0x0020..0x00DF
  m.moveLImmInd(0, vdpVramWriteCmd(0x0020));
  for (let c = 1; c <= 6; c++) {
    const word = (c << 12) | (c << 8) | (c << 4) | c;
    for (let w = 0; w < 16; w++) m.moveWImmInd(1, word);
  }
  // Tile 7 (at 0x00E0): asymmetric tile — pixel (0,0) = color 1 (red), all others = color 7 (white)
  m.moveWImmInd(1, 0x1777);
  m.moveWImmInd(1, 0x7777);
  for (let w = 0; w < 14; w++) m.moveWImmInd(1, 0x7777);

  // Window plane (0xA000, stride 32 tiles in H32): fill row 0 col 0..3 with tile 5 (cyan)
  m.moveLImmInd(0, vdpVramWriteCmd(0xa000));
  for (let i = 0; i < 4; i++) m.moveWImmInd(1, 0x0005);

  // Plane A (0xC000, 32x32):
  // - Row 0..1 col 0..3: tile 1 (red) -> should be REPLACED by Window (cyan) on y < 16!
  // - Row 4 (y=32..39) col 0..3: high-priority tile 3 (blue, 0x8003) for sprite priority test
  // - Row 6 (y=48..55) col 2 (x=16..23, 2-cell col 1): tile 6 (magenta) -> with VSRAM[col1]=8, shifts UP to y=40..47!
  m.moveLImmInd(0, vdpVramWriteCmd(0xc000));
  for (let i = 0; i < 4; i++) m.moveWImmInd(1, 0x0001);
  m.moveLImmInd(0, vdpVramWriteCmd(0xc000 + 4 * 64));
  for (let i = 0; i < 6; i++) m.moveWImmInd(1, 0x8003); // high-prio blue at x=0..47, y=32..39
  // Also place Plane A tile 2 (green) at row 4 col 31 (x=248..255) and row 4 col 32+ (out of H32 active width!)
  m.moveLImmInd(0, vdpVramWriteCmd(0xc000 + 4 * 64 + 31 * 2));
  m.moveWImmInd(1, 0x0002);
  m.moveLImmInd(0, vdpVramWriteCmd(0xc000 + 6 * 64 + 2 * 2));
  m.moveWImmInd(1, 0x0006); // magenta at map y=48..55, col 1 (x=16..23)

  // VSRAM: 2-cell col 0 (Plane A=0, Plane B=0), col 1 (Plane A=8, Plane B=0)
  m.moveLImmInd(0, vdpVsramWriteCmd(0));
  m.moveWImmInd(1, 0); m.moveWImmInd(1, 0);
  m.moveWImmInd(1, 8); m.moveWImmInd(1, 0);

  // SAT at 0xB000:
  const writeSprite = (idx, yScreen, wTiles, hTiles, link, attr, xRaw) => {
    m.moveLImmInd(0, vdpVramWriteCmd(0xb000 + idx * 8));
    m.moveWImmInd(1, (yScreen + 128) & 0x3ff);
    m.moveWImmInd(1, (((wTiles - 1) & 3) << 10) | (((hTiles - 1) & 3) << 8) | (link & 0x7f));
    m.moveWImmInd(1, attr);
    m.moveWImmInd(1, xRaw & 0x1ff);
  };
  // Sprite 0 (link=2): 2x2 column-major sprite at (80, 64), high-prio, base tile 1:
  //   col 0: tile 1 (red, top-left), tile 2 (green, bottom-left)
  //   col 1: tile 3 (blue, top-right), tile 4 (yellow, bottom-right)
  writeSprite(0, 64, 2, 2, 2, 0x8001, 80 + 128);
  // Sprite 1 (skipped by link chain!): at (80, 64) with tile 6 -> must NOT render!
  writeSprite(1, 64, 1, 1, 0, 0x8006, 80 + 128);
  // Sprite 2 (link=3): H+V flipped 1x1 tile 7 at (120, 64), high-prio -> (0,0)=red moves to (127, 71)!
  writeSprite(2, 64, 1, 1, 3, 0x9807, 120 + 128);
  // Sprite 3 (link=4): LOW-priority tile 4 (yellow) at (8, 32) overlapping HIGH-prio Plane A (blue) -> hidden!
  writeSprite(3, 32, 1, 1, 4, 0x0004, 8 + 128);
  // Sprite 4 (link=5): HIGH-priority tile 4 (yellow) at (24, 32) overlapping HIGH-prio Plane A (blue) -> visible!
  writeSprite(4, 32, 1, 1, 5, 0x8004, 24 + 128);
  // Sprite 5 (link=6): X=0 sprite mask on y=64..71 (after Sprite 0 had X!=0!) -> masks Sprite 6 on y=64..71!
  writeSprite(5, 64, 1, 1, 6, 0x8001, 0);
  // Sprite 6 (link=0): tile 5 (cyan) at (160, 64) -> MUST BE MASKED by Sprite 5!
  writeSprite(6, 64, 1, 1, 0, 0x8005, 160 + 128);

  m.braSelf();
  const rom = m.finalize();

  const adapter = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  adapter.runFrame();
  const frame = adapter.getFrame();

  // Window Plane replaces Plane A on y < 16
  assert.deepEqual(readGenesisPixelRgb(frame, 4, 4), [0, 255, 255], "Window plane must replace Plane A for y < 16");
  // 2-cell VSRAM: col 1 (x=16..23) scrolled up 8px, so magenta tile from map y=48 appears at screen y=42
  assert.deepEqual(readGenesisPixelRgb(frame, 20, 42), [255, 0, 255], "2-cell VSRAM col 1 must scroll vertically by 8px");
  assert.deepEqual(readGenesisPixelRgb(frame, 4, 42), [0, 0, 0], "2-cell VSRAM col 0 must stay unshifted (backdrop)");
  // Sprite 0: 2x2 column-major quadrants at (80..95, 64..79)
  assert.deepEqual(readGenesisPixelRgb(frame, 82, 66), [255, 0, 0], "2x2 SAT sprite TL (tile 1) must be red");
  assert.deepEqual(readGenesisPixelRgb(frame, 82, 74), [0, 255, 0], "2x2 SAT sprite BL (tile 2) must be green (column-major)");
  assert.deepEqual(readGenesisPixelRgb(frame, 90, 66), [0, 0, 255], "2x2 SAT sprite TR (tile 3) must be blue (column-major)");
  assert.deepEqual(readGenesisPixelRgb(frame, 90, 74), [255, 255, 0], "2x2 SAT sprite BR (tile 4) must be yellow (column-major)");
  // Sprite 2: H+V flipped tile 7
  assert.deepEqual(readGenesisPixelRgb(frame, 127, 71), [255, 0, 0], "H+V flipped SAT sprite corner must be red at (127,71)");
  assert.deepEqual(readGenesisPixelRgb(frame, 120, 64), [255, 255, 255], "H+V flipped SAT sprite (120,64) must be white");
  // Sprite 3 (low-prio) behind high-prio Plane A (blue); Sprite 4 (high-prio) in front of high-prio Plane A (yellow)
  assert.deepEqual(readGenesisPixelRgb(frame, 10, 34), [0, 0, 255], "Low-prio sprite must be hidden behind high-prio Plane A");
  assert.deepEqual(readGenesisPixelRgb(frame, 26, 34), [255, 255, 0], "High-prio sprite must render above high-prio Plane A");
  // Sprite 5 (X=0) masked Sprite 6 on y=64..71
  assert.deepEqual(readGenesisPixelRgb(frame, 162, 66), [0, 0, 0], "Sprite 6 must be masked by X=0 sprite 5 on same scanline");
  // H32 active width: x=250 is active (green), x=270 is outside 256px active width (backdrop black)
  assert.deepEqual(readGenesisPixelRgb(frame, 250, 34), [0, 255, 0], "H32 mode must render active pixels up to x=255");
  assert.deepEqual(readGenesisPixelRgb(frame, 270, 34), [0, 0, 0], "H32 mode pixels x>=256 must stay backdrop");
});

test("Genesis VDP DMA executes 68K->VRAM/CRAM DMA, VRAM Fill, and VRAM Copy accurately", () => {
  // Oracle: R1 bit 4 + control port bit 5 triggers 68K->VDP DMA, VRAM Fill (R23=0x80), and VRAM Copy (R23=0xC0).
  const m = createM68kTestRom();
  // Place static DMA payload in ROM at 0x0500 (palette) and 0x0520 (tile pattern 0x1234 repeated)
  const PAL_SRC = 0x0500;
  const TILE_SRC = 0x0520;
  m.dv.setUint16(PAL_SRC + 0, cram9(0, 0, 0), false);
  m.dv.setUint16(PAL_SRC + 2, cram9(7, 0, 0), false); // color 1 = red
  m.dv.setUint16(PAL_SRC + 4, cram9(0, 7, 0), false); // color 2 = green
  m.dv.setUint16(PAL_SRC + 6, cram9(0, 0, 7), false); // color 3 = blue
  for (let i = 0; i < 16; i++) {
    m.dv.setUint16(TILE_SRC + i * 2, 0x1111, false); // solid color 1 (red) tile
  }

  m.moveaLImm(0, 0x00c00004);
  m.moveaLImm(1, 0x00c00000);

  m.vdpReg(0, 0x04);
  m.vdpReg(1, 0x54); // Display (0x40) + DMA Enable (0x10) + Genesis (0x04)
  m.vdpReg(2, 0x30); // Plane A = 0xC000
  m.vdpReg(4, 0x07); // Plane B = 0xE000
  m.vdpReg(7, 0x00);
  m.vdpReg(12, 0x81); // H40
  m.vdpReg(15, 0x02); // inc = 2
  m.vdpReg(16, 0x00); // 32x32

  // 1. 68K -> CRAM DMA: 4 words from 0x0500 -> CRAM 0x0000
  const dmaSrc = (addr) => {
    const s = addr >>> 1;
    m.vdpReg(21, s & 0xff);
    m.vdpReg(22, (s >> 8) & 0xff);
    m.vdpReg(23, (s >> 16) & 0x7f);
  };
  m.vdpReg(19, 4); m.vdpReg(20, 0);
  dmaSrc(PAL_SRC);
  m.moveLImmInd(0, vdpCramWriteCmd(0x0000, true));

  // 2. 68K -> VRAM DMA: 16 words from 0x0520 -> VRAM 0x0020 (tile 1)
  m.vdpReg(19, 16); m.vdpReg(20, 0);
  dmaSrc(TILE_SRC);
  m.moveLImmInd(0, vdpVramWriteCmd(0x0020, true));

  // 3. VRAM Fill: fill 32 bytes at VRAM 0x0040 (tile 2) with 0x22 (solid green!)
  m.vdpReg(15, 0x01); // inc = 1 byte for VRAM Fill
  m.vdpReg(19, 32); m.vdpReg(20, 0);
  m.vdpReg(23, 0x80); // Mode 2 = VRAM Fill
  m.moveLImmInd(0, vdpVramWriteCmd(0x0040, true));
  m.moveWImmInd(1, 0x2222);

  // 4. VRAM Copy: copy 32 bytes from VRAM 0x0020 (tile 1) to VRAM 0x0060 (tile 3)
  m.vdpReg(15, 0x01); // inc = 1 byte for VRAM Copy
  m.vdpReg(19, 32); m.vdpReg(20, 0);
  m.vdpReg(21, 0x20); m.vdpReg(22, 0x00); // src = 0x0020
  m.vdpReg(23, 0xc0); // Mode 3 = VRAM Copy
  m.moveLImmInd(0, vdpVramCopyCmd(0x0060));

  // Read back first word of tile 1 (0x0020), tile 2 (0x0040), tile 3 (0x0060) into 68K RAM 0xFF0000..0xFF0005
  m.vdpReg(15, 0x02);
  m.moveLImmInd(0, vdpVramReadCmd(0x0020)); m.moveWIndToAbsL(1, 0x00ff0000);
  m.moveLImmInd(0, vdpVramReadCmd(0x0040)); m.moveWIndToAbsL(1, 0x00ff0002);
  m.moveLImmInd(0, vdpVramReadCmd(0x0060)); m.moveWIndToAbsL(1, 0x00ff0004);

  // Place tiles 1, 2, 3 at Plane A (0,0), (1,0), (2,0)
  m.moveLImmInd(0, vdpVramWriteCmd(0xc000));
  m.moveWImmInd(1, 0x0001);
  m.moveWImmInd(1, 0x0002);
  m.moveWImmInd(1, 0x0003);
  m.braSelf();

  const rom = m.finalize();
  const adapter = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);
  adapter.runFrame();

  const ram = adapter.readMemory(0, 8);
  const rd = new DataView(ram.buffer, ram.byteOffset, ram.byteLength);
  assert.equal(rd.getUint16(0, false), 0x1111, "68K->VRAM DMA word at 0x0020 must be 0x1111");
  assert.equal(rd.getUint16(2, false), 0x2222, "VRAM Fill word at 0x0040 must be 0x2222");
  assert.equal(rd.getUint16(4, false), 0x1111, "VRAM Copy word at 0x0060 must match source 0x1111");

  const frame = adapter.getFrame();
  assert.deepEqual(readGenesisPixelRgb(frame, 2, 2), [255, 0, 0], "68K->CRAM+VRAM DMA tile 1 must render red");
  assert.deepEqual(readGenesisPixelRgb(frame, 10, 2), [0, 255, 0], "VRAM Fill tile 2 must render green");
  assert.deepEqual(readGenesisPixelRgb(frame, 18, 2), [255, 0, 0], "VRAM Copy tile 3 must render red");
});

test("Genesis Z80 co-processor executes BUSREQ/RESET arbitration, 0x6000 bank window, LDIR/IX/CB, PSG audio, and VBlank 0x38 IRQ", () => {
  // Oracle: 68K arbitrates 0xA11100/0xA11200, loads a real Z80 program into 0xA00000, releases Z80;
  // Z80 reads 'SEGA' from 68K ROM via 0x6000 bank window, runs LDIR/IX/CB, drives PSG at 0x7F11, and counts VBlank IRQs at 0x0038.
  const z80Prog = new Uint8Array(0x80);
  let zp = 0;
  const z = (...xs) => {
    for (const x of xs) {
      assert.ok(zp < z80Prog.length, `z80Prog overflow at ${zp}`);
      z80Prog[zp++] = x & 0xff;
    }
  };
  // 0x0000: DI; LD SP, 0x1FE0; IM 1; JP 0x0040
  z(0xf3);                     // DI
  z(0x31, 0xe0, 0x1f);         // LD SP, 0x1FE0
  z(0xed, 0x56);               // IM 1
  z(0xc3, 0x40, 0x00);         // JP 0x0040

  // 0x0038: VBlank IM1 IRQ Handler — increments 16-bit counter at Z80 RAM 0x1010, then EI; RETI
  zp = 0x38;
  z(0x2a, 0x10, 0x10);         // LD HL, (0x1010)
  z(0x23);                     // INC HL
  z(0x22, 0x10, 0x10);         // LD (0x1010), HL
  z(0xfb);                     // EI
  z(0xed, 0x4d);               // RETI

  // 0x0040: Main Z80 program
  zp = 0x40;
  // 1. Write 9 zeros to 0x6000 to select 68K bank 0 (0x000000..0x007FFF -> Z80 0x8000..0xFFFF)
  z(0x06, 0x09);               // LD B, 9
  z(0xaf);                     // XOR A
  // bank_loop: LD (0x6000), A; DJNZ bank_loop (-5)
  z(0x32, 0x00, 0x60);
  z(0x10, 0xfb);
  // 2. Use ED LDIR to copy 4 bytes ('SEGA') from 68K ROM 0x000100 (Z80 0x8100) to Z80 RAM 0x1000!
  z(0x21, 0x00, 0x81);         // LD HL, 0x8100
  z(0x11, 0x00, 0x10);         // LD DE, 0x1000
  z(0x01, 0x04, 0x00);         // LD BC, 4
  z(0xed, 0xb0);               // LDIR
  // 3. Test DD IX indexed + CB SET bit: LD IX, 0x1004; LD (IX+0), 0x40; DDCB 00 C6 (SET 0, (IX+0) -> 0x41)
  z(0xdd, 0x21, 0x04, 0x10);   // LD IX, 0x1004
  z(0xdd, 0x36, 0x00, 0x40);   // LD (IX+0), 0x40
  z(0xdd, 0xcb, 0x00, 0xc6);   // SET 0, (IX+0) -> 0x41
  // 4. Drive SN76489 PSG at Z80 0x7F11 (~440 Hz tone on Ch0) directly from Z80!
  z(0x21, 0x11, 0x7f);         // LD HL, 0x7F11
  z(0x36, 0x8e);               // LD (HL), 0x8E (Ch0 lo)
  z(0x36, 0x0f);               // LD (HL), 0x0F (Ch0 hi -> 0x0FE)
  z(0x36, 0x90);               // LD (HL), 0x90 (Ch0 vol max)
  // 5. Enable interrupts and loop in HALT waiting for VBlank IRQs at 0x0038!
  z(0xfb);                     // EI
  z(0x76);                     // HALT
  z(0x18, 0xfd);               // JR -3 (back to HALT)

  const m = createM68kTestRom();
  // Read initial BUSREQ state (while Z80 is held in reset -> bit 0 must be 1!) into 0xFF0000
  m.moveBAbsLToAbsL(0x00a11100, 0x00ff0000);
  // Request Z80 bus + release reset -> bit 0 of 0xA11100 must become 0 (68K owns bus!)
  m.moveWImmAbsL(0x00a11100, 0x0100);
  m.moveWImmAbsL(0x00a11200, 0x0100);
  m.moveBAbsLToAbsL(0x00a11100, 0x00ff0001);

  // Copy z80Prog bytes into Z80 RAM 0xA00000..
  for (let i = 0; i < z80Prog.length; i++) {
    m.moveBImmAbsL(0x00a00000 + i, z80Prog[i]);
  }
  // Reset Z80, release BUSREQ, release RESET -> Z80 starts running from PC=0!
  m.moveWImmAbsL(0x00a11200, 0x0000);
  m.moveWImmAbsL(0x00a11100, 0x0000);
  m.moveWImmAbsL(0x00a11200, 0x0100);
  // Read BUSREQ while Z80 is running -> bit 0 must be 1!
  m.moveBAbsLToAbsL(0x00a11100, 0x00ff0002);

  // Main loop: continuously mirror Z80 RAM 0x1000..0x1011 into 68K RAM 0xFF0010..0xFF0021
  const mirrorLoop = m.pos;
  for (let i = 0; i < 6; i++) {
    m.moveBAbsLToAbsL(0x00a01000 + i, 0x00ff0010 + i);
  }
  m.moveBAbsLToAbsL(0x00a01010, 0x00ff0020);
  m.moveBAbsLToAbsL(0x00a01011, 0x00ff0021);
  // BRA.W mirrorLoop
  m.w16(0x6000);
  const rel = (mirrorLoop - m.pos) & 0xffff;
  m.w16(rel);

  const rom = m.finalize();
  const adapter = createGenesisAdapter({ coreWasmBytes: CORE_WASM });
  assert.equal(adapter.load(rom).ok, true);

  // Run 4 frames so Z80 executes main routine + 4 VBlank IM1 IRQs + PSG audio
  let maxAbsAudio = 0;
  for (let f = 0; f < 4; f++) {
    adapter.runFrame();
    const pcm = adapter.getAudioPcm();
    assert.ok(pcm !== null);
    for (let i = 0; i < pcm.samples.length; i++) {
      const a = Math.abs(pcm.samples[i]);
      if (a > maxAbsAudio) maxAbsAudio = a;
    }
  }

  const ram = adapter.readMemory(0, 0x30);
  assert.equal(ram[0], 0x01, "0xA11100 must read 1 while Z80 is held in reset");
  assert.equal(ram[1], 0x00, "0xA11100 must read 0 when BUSREQ=1 and RESET=1 (68K owns bus)");
  assert.equal(ram[2], 0x01, "0xA11100 must read 1 when BUSREQ=0 and RESET=1 (Z80 running)");

  const bankRead = String.fromCharCode(ram[0x10], ram[0x11], ram[0x12], ram[0x13]);
  assert.equal(bankRead, "SEGA", "Z80 LDIR across 0x6000 9-bit bank window must read 'SEGA' from 68K ROM 0x000100");
  assert.equal(ram[0x14], 0x41, "Z80 DD IX + DDCB SET 0, (IX+0) must transform 0x40 -> 0x41");

  const z80IrqCount = ram[0x20] | (ram[0x21] << 8);
  assert.ok(z80IrqCount >= 3, `Z80 VBlank IM1 IRQ at 0x0038 must fire each frame (got ${z80IrqCount})`);
  assert.ok(maxAbsAudio > 1000, `Z80 PSG write at 0x7F11 must produce audible PCM (peak=${maxAbsAudio})`);

  // Verify save/load state round-trip preserves Z80 state & IRQ progression deterministically
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  adapter.runFrame();
  adapter.runFrame();
  const countAfter = adapter.readMemory(0x20, 2);
  const expectedAfter = countAfter[0] | (countAfter[1] << 8);
  assert.ok(expectedAfter > z80IrqCount, "Z80 VBlank IRQ counter must keep incrementing on subsequent frames");

  assert.equal(adapter.restore(snap.envelope).ok, true);
  adapter.runFrame();
  adapter.runFrame();
  const countRestored = adapter.readMemory(0x20, 2);
  assert.equal(countRestored[0] | (countRestored[1] << 8), expectedAfter, "Save/load must preserve Z80 execution bit-identically");
});

