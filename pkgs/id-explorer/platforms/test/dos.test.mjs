import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  DOS_BUTTON,
  DOS_CORE_WASM_URL,
  DOS_FB_BYTES,
  DOS_HEIGHT,
  DOS_RAM_BYTES,
  DOS_SYSTEM_DESCRIPTOR,
  DOS_VRAM_BYTES,
  DOS_WIDTH,
  createAdapter,
  createDosAdapter,
  validateDosCoreWasm,
  validateDosRom,
} from "../adapters/dos.mjs";
import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(HERE, "../fixtures/dos");
const ADAPTER_PATH = path.resolve(HERE, "../adapters/dos.mjs");

const CORE_WASM_BYTES = new Uint8Array(fs.readFileSync(fileURLToPath(DOS_CORE_WASM_URL)));
const HOMEBREW_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew.com")));
const EMPTY_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "empty.com")));
const MZ_EXE_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "mz-exe.com")));
const ELF_HEADER_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "elf-header.com")));
const OVERSIZED_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "oversized.com")));
const BAD_IMPORT_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-import.wasm")));
const OVERSIZED_MEM_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "oversized-mem.wasm")));
const START_SECTION_WASM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "start-section.wasm")));

function readU16Le(bytes, off) {
  return bytes[off] | (bytes[off + 1] << 8);
}

test("DOS system descriptor & Contract #3 factory parity", () => {
  // Oracle: validateSystemDescriptor and assertAdapterContract enforce Contract #3
  const descRes = validateSystemDescriptor(DOS_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, `descriptor errors: ${JSON.stringify(descRes.errors)}`);
  assert.equal(DOS_SYSTEM_DESCRIPTOR.systemId, "dos");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.profileId, "dos-homebrew");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.runtimeKind, "cartridge-machine");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.rocAppPlatform, false);
  assert.equal(DOS_SYSTEM_DESCRIPTOR.compatibility.tier, "homebrew-subset");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.cabinetRoute, "/try/system/dos/");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.license.spdx, "MIT");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.license.upstreamUrl, "https://github.com/copy/v86");
  assert.equal(DOS_SYSTEM_DESCRIPTOR.license.revision, "02983caf881d0f6b45552d112bf71487185ec33f");

  for (const args of [
    [],
    [null],
    [{}],
    [{ seed: 42 }],
    [{ systemId: "dos" }],
    [{ descriptor: DOS_SYSTEM_DESCRIPTOR }],
    [DOS_SYSTEM_DESCRIPTOR],
  ]) {
    const adapter = createAdapter(...args);
    assertAdapterContract(adapter);
    assert.deepEqual(adapter.describe(), DOS_SYSTEM_DESCRIPTOR);
    const diag = adapter.getDiagnostics();
    const diagCheck = validateDiagnostics(diag);
    assert.equal(diagCheck.ok, true, `diag errors: ${JSON.stringify(diagCheck.errors)}`);
    assert.equal(diag.stepMode, "instruction");
    assert.equal(diag.instructionStep, true);
    assert.equal(diag.executionTier, "browser-wasm-sync");
  }

  assert.throws(() => createAdapter({ systemId: "wrong-system" }), /Unsupported systemId/);
  const { proxy, revoke } = Proxy.revocable({}, {});
  revoke();
  assert.throws(() => createAdapter(proxy), TypeError);
});

test("DOS adapter source contains zero ambient Node/browser/nondeterminism APIs", () => {
  // Oracle: sandbox policy forbids ambient host/IO/random/time APIs in adapter modules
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
  for (const rx of forbidden) {
    assert.equal(rx.test(src), false, `adapter source matched forbidden pattern ${rx}`);
  }
});

test("DOS fixture manifest conforms to id.cartridge-manifest/v1", () => {
  // Oracle: validateCartridgeManifest validates all manifest entries and hash matches homebrew.com
  const entries = JSON.parse(fs.readFileSync(path.join(FIXTURES_DIR, "manifest.json"), "utf8"));
  assert.equal(Array.isArray(entries), true);
  assert.equal(entries.length >= 1, true);
  for (const entry of entries) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, `manifest errors: ${JSON.stringify(res.errors)}`);
  }
  assert.equal(entries[0].sha256, sha256Hex(HOMEBREW_COM));
  assert.equal(entries[0].sizeBytes, HOMEBREW_COM.length);
  assert.equal(entries[0].systemId, "dos");
  assert.equal(entries[0].profileId, "dos-homebrew");
});

test("DOS core WASM is strictly import-free and negative WASM fixtures are rejected", () => {
  // Oracle: pre-compile validator + WebAssembly.Module.imports === 0 + plaza_abi_version === 1
  const ok = validateDosCoreWasm(CORE_WASM_BYTES);
  assert.equal(ok.ok, true, `core WASM failed validation: ${JSON.stringify(ok)}`);

  const mod = new WebAssembly.Module(CORE_WASM_BYTES);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  assert.equal(validateDosCoreWasm(BAD_IMPORT_WASM).code, "imports_forbidden");
  assert.equal(validateDosCoreWasm(OVERSIZED_MEM_WASM).code, "memory_too_large");
  assert.equal(validateDosCoreWasm(START_SECTION_WASM).code, "start_section_forbidden");

  assert.throws(() => createDosAdapter({ coreWasmBytes: BAD_IMPORT_WASM }), /imports_forbidden/);
  assert.throws(() => createDosAdapter({ coreWasmBytes: OVERSIZED_MEM_WASM }), /memory_too_large/);
  assert.throws(() => createDosAdapter({ coreWasmBytes: START_SECTION_WASM }), /start_section_forbidden/);
});

test("DOS ROM validator accepts valid .com and rejects empty, MZ EXE, ELF, WASM, oversized", () => {
  // Oracle: validateDosRom enforces flat .COM rules
  const good = validateDosRom(HOMEBREW_COM);
  assert.equal(good.ok, true);
  assert.equal(good.sizeBytes, HOMEBREW_COM.length);
  assert.equal(good.digest, sha256Hex(HOMEBREW_COM));

  assert.equal(validateDosRom(EMPTY_COM).code, "empty_rom");
  assert.equal(validateDosRom(MZ_EXE_COM).code, "unsupported_mz_exe");
  assert.equal(validateDosRom(ELF_HEADER_COM).code, "invalid_format");
  assert.equal(validateDosRom(OVERSIZED_COM).code, "rom_too_large");
  assert.equal(validateDosRom(CORE_WASM_BYTES).code, "invalid_format");
  assert.equal(validateDosRom("not-bytes").code, "invalid_input");

  // Missing coreWasmBytes returns missing_core_wasm cleanly
  const noCoreAdapter = createDosAdapter();
  assert.equal(noCoreAdapter.load(HOMEBREW_COM).code, "missing_core_wasm");
});

test("Real 8086 custom machine-code execution, ALU, memory write, INT 10h pixel, and INT 21h exit", () => {
  // Oracle: hand-assembled 8086 instructions mutate AX, RAM, VRAM pixel, and halt via INT 21h AH=4Ch
  // Program at CS:0100h:
  //   B8 34 12          MOV AX, 0x1234
  //   05 56 00          ADD AX, 0x0056       ; AX = 0x128A
  //   A3 00 04          MOV [0x0400], AX     ; DS:0400h = 0x128A
  //   B8 13 00          MOV AX, 0x0013
  //   CD 10             INT 0x10             ; Set VGA Mode 13h
  //   B8 0E 0C          MOV AX, 0x0C0E       ; AH=0Ch (Write Pixel), AL=14 (Yellow)
  //   B9 0A 00          MOV CX, 10           ; x = 10
  //   BA 14 00          MOV DX, 20           ; y = 20
  //   CD 10             INT 0x10
  //   B8 00 4C          MOV AX, 0x4C00       ; DOS terminate
  //   CD 21             INT 0x21
  const customCom = new Uint8Array([
    0xb8, 0x34, 0x12,
    0x05, 0x56, 0x00,
    0xa3, 0x00, 0x04,
    0xb8, 0x13, 0x00,
    0xcd, 0x10,
    0xb8, 0x0e, 0x0c,
    0xb9, 0x0a, 0x00,
    0xba, 0x14, 0x00,
    0xcd, 0x10,
    0xb8, 0x00, 0x4c,
    0xcd, 0x21,
  ]);

  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  const loadRes = adapter.load(customCom);
  assert.equal(loadRes.ok, true);

  // Step 1: MOV AX, 0x1234
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.ran, true);
  assert.equal(s1.pc, 0x0103);
  assert.equal(adapter.getDebugState().registers.AX, 0x1234);

  // Step 2: ADD AX, 0x0056 -> 0x128A
  const s2 = adapter.step();
  assert.equal(s2.pc, 0x0106);
  assert.equal(adapter.getDebugState().registers.AX, 0x128a);

  // Step remaining instructions until halted
  for (let i = 0; i < 12; i++) {
    adapter.step();
  }
  const diag = adapter.getDiagnostics();
  assert.equal(diag.halted, true);

  // Verify RAM write at physical 0x10400 (CS=DS=0x1000, offset 0x0400)
  const mem = adapter.readMemory(0x10400, 2);
  assert.equal(readU16Le(mem, 0), 0x128a);

  // Verify INT 10h AH=0Ch pixel at (10, 20) has palette index 14 (bright yellow)
  const vram = adapter.getVramSnapshot();
  assert.equal(vram.pixels[20 * DOS_WIDTH + 10], 14);
  const frame = adapter.getFrame();
  const pxOff = (20 * DOS_WIDTH + 10) * 4;
  assert.equal(frame.rgba[pxOff + 0], 255); // R
  assert.equal(frame.rgba[pxOff + 1], 255); // G
  assert.equal(frame.rgba[pxOff + 2], 85); // B (21 << 2 | 21 >> 4 = 85)
  assert.equal(frame.rgba[pxOff + 3], 255); // A
});

test("homebrew.com renders non-blank VGA Mode 13h frame, increments RAM counter, and responds to input", () => {
  // Oracle: running homebrew.com increments DS:0300h per frame, paints non-blank pixels, and reacts to input/sendText
  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  const loadRes = adapter.load(HOMEBREW_COM);
  assert.equal(loadRes.ok, true);

  const r1 = adapter.runFrame();
  assert.equal(r1.ok, true);
  assert.equal(r1.ran, true);
  assert.equal(r1.frameCount, 1);

  const f1 = adapter.getFrame();
  assert.equal(f1.width, DOS_WIDTH);
  assert.equal(f1.height, DOS_HEIGHT);
  assert.equal(f1.rgba.length, DOS_FB_BYTES);

  // Check non-blank RGBA8888 framebuffer
  let nonBlackPixels = 0;
  for (let i = 0; i < f1.rgba.length; i += 4) {
    assert.equal(f1.rgba[i + 3], 255);
    if (f1.rgba[i] !== 0 || f1.rgba[i + 1] !== 0 || f1.rgba[i + 2] !== 0) {
      nonBlackPixels++;
    }
  }
  assert.ok(nonBlackPixels > 50_000, `expected non-blank VGA frame, got ${nonBlackPixels} lit pixels`);

  // Check RAM state variables at physical 0x10300..0x1030B
  const vars1 = adapter.readMemory(0x10300, 12);
  const fc1 = readU16Le(vars1, 0);
  const x1 = readU16Le(vars1, 2);
  const color1 = readU16Le(vars1, 6);
  assert.equal(fc1, 1);
  assert.equal(x1, 152);
  assert.equal(color1, 14);

  // Send Right + Action A + text key and run 2 frames
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("z"), true);
  const textRes = adapter.sendText("A");
  assert.equal(textRes.ok, true);
  adapter.runFrame();
  adapter.runFrame();

  const vars2 = adapter.readMemory(0x10300, 12);
  const fc2 = readU16Le(vars2, 0);
  const x2 = readU16Le(vars2, 2);
  const color2 = readU16Le(vars2, 6);
  const mask2 = readU16Le(vars2, 8);
  const key2 = readU16Le(vars2, 10);
  assert.equal(fc2, 3);
  assert.equal(x2, 160); // 152 + 4 + 4
  assert.notEqual(color2, color1);
  assert.equal(mask2, DOS_BUTTON.RIGHT | DOS_BUTTON.A);
  assert.equal(key2 & 0xff, "A".charCodeAt(0));

  const f2 = adapter.getFrame();
  assert.notEqual(sha256Hex(f1.rgba), sha256Hex(f2.rgba));
});

test("Determinism across fresh runs, resetSameRom idempotency, and caller buffer mutation immunity", () => {
  // Oracle: two fresh adapters with identical inputs produce bit-identical framebuffers & RAM
  const romCopy = new Uint8Array(HOMEBREW_COM);
  const wasmCopy = new Uint8Array(CORE_WASM_BYTES);
  const a1 = createDosAdapter({ coreWasmBytes: wasmCopy });
  const a2 = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });

  assert.equal(a1.load(romCopy).ok, true);
  assert.equal(a2.load(HOMEBREW_COM).ok, true);

  // Mutate caller buffers after load; adapter must be immune
  romCopy.fill(0xff);
  wasmCopy.fill(0x00);

  a1.setInput({ buttons: DOS_BUTTON.DOWN | DOS_BUTTON.LEFT });
  a2.setInput({ buttons: DOS_BUTTON.DOWN | DOS_BUTTON.LEFT });
  for (let i = 0; i < 4; i++) {
    a1.runFrame();
    a2.runFrame();
  }

  assert.deepEqual(a1.getFrame().rgba, a2.getFrame().rgba);
  assert.deepEqual(a1.readMemory(0x10300, 12), a2.readMemory(0x10300, 12));
  assert.deepEqual(a1.getDebugState().registers, a2.getDebugState().registers);

  // resetSameRom restores initial state idempotently
  assert.equal(a1.resetSameRom().ok, true);
  a1.runFrame();
  const afterReset = a1.readMemory(0x10300, 4);
  assert.equal(readU16Le(afterReset, 0), 1);
  assert.equal(readU16Le(afterReset, 2), 152);

  // eject clears loaded state
  a1.eject();
  assert.equal(a1.getDiagnostics().loaded, false);
  assert.equal(a1.readMemory(0, 16).length, 0);
});

test("Save/restore (id.vm-save/v1) round-trip and atomic non-destructive refusal", () => {
  // Oracle: snapshot/restore round-trips exact CPU/RAM/VRAM state; bad envelopes leave live state untouched
  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adapter.load(HOMEBREW_COM).ok, true);

  adapter.keyDown("ArrowUp");
  adapter.runFrame();
  adapter.runFrame();

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const savedFrame = adapter.getFrame().rgba;
  const savedVars = adapter.readMemory(0x10300, 12);

  // Advance further with different input
  adapter.keyUp("ArrowUp");
  adapter.keyDown("ArrowRight");
  adapter.runFrame();
  adapter.runFrame();
  const divergedVars = adapter.readMemory(0x10300, 12);
  assert.notDeepEqual(divergedVars, savedVars);

  // Reject wrong systemId, wrong sha256, future stateVersion, corrupt base64, tampered payload
  const wrongSys = structuredClone(snap.envelope);
  wrongSys.systemId = "gba";
  assert.equal(adapter.restore(wrongSys).ok, false);

  const futureVer = structuredClone(snap.envelope);
  futureVer.stateVersion = 99;
  assert.equal(adapter.restore(futureVer).ok, false);

  const badB64 = structuredClone(snap.envelope);
  badB64.payload.stateBase64 = "!!!not-base64!!!";
  assert.equal(adapter.restore(badB64).ok, false);

  const tampered = structuredClone(snap.envelope);
  tampered.payload.stateSha256 = "0".repeat(64);
  assert.equal(adapter.restore(tampered).ok, false);

  // Live state must be completely untouched by all failed restores
  assert.deepEqual(adapter.readMemory(0x10300, 12), divergedVars);

  // Valid restore restores exact state
  const rest = adapter.restore(snap.envelope);
  assert.equal(rest.ok, true);
  assert.deepEqual(adapter.readMemory(0x10300, 12), savedVars);
  assert.deepEqual(adapter.getFrame().rgba, savedFrame);
});

test("Contract #4 Live Debug (getDebugState, readMemory, getVramSnapshot) stays separate from getDiagnostics", () => {
  // Oracle: debug methods expose accurate registers/memory/VRAM while getDiagnostics passes allowlist validation
  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adapter.load(HOMEBREW_COM).ok, true);
  adapter.runFrame();

  const dbg = adapter.getDebugState();
  assert.equal(typeof dbg.pc, "number");
  assert.equal(typeof dbg.sp, "number");
  assert.equal(dbg.registers.CS, 0x1000);
  assert.equal(dbg.registers.DS, 0x1000);
  assert.equal(dbg.registers.ES, 0xa000);
  assert.equal(dbg.memorySize, DOS_RAM_BYTES);
  assert.equal(dbg.vramSize, DOS_VRAM_BYTES);
  assert.ok(Array.isArray(dbg.regions) && dbg.regions.length >= 2);

  // Clamped readMemory bounds
  assert.equal(adapter.readMemory(DOS_RAM_BYTES - 4, 100).length, 4);
  assert.equal(adapter.readMemory(DOS_RAM_BYTES + 10, 16).length, 0);
  assert.equal(adapter.readMemory(-5, 8).length, 8);

  const vram = adapter.getVramSnapshot();
  assert.equal(vram.width, DOS_WIDTH);
  assert.equal(vram.height, DOS_HEIGHT);
  assert.equal(vram.pixels.length, DOS_VRAM_BYTES);
  assert.equal(vram.palette.length, 256);

  const diag = adapter.getDiagnostics();
  const diagCheck = validateDiagnostics(diag);
  assert.equal(diagCheck.ok, true, `diag errors: ${JSON.stringify(diagCheck.errors)}`);
  assert.equal("registers" in diag, false);
  assert.equal("memorySize" in diag, false);
});
