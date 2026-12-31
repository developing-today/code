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
const HOMEBREW_MZ_EXE = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "homebrew-mz.bin")));
const EMPTY_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "empty.com")));
const MZ_EXE_COM = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "mz-exe.com")));
const BAD_MZ_EXE = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "bad-mz.bin")));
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
  assert.equal(
    DOS_SYSTEM_DESCRIPTOR.license.upstreamUrl,
    "https://github.com/copy/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
  );
  assert.equal(DOS_SYSTEM_DESCRIPTOR.license.revision, "d7a5364d4c760cd9f758a3b5fe6654180f3c1e80");
  assert.equal(
    DOS_SYSTEM_DESCRIPTOR.license.vendorUrl,
    "https://github.com/developing-today-vendored/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
  );
  assert.equal(
    DOS_SYSTEM_DESCRIPTOR.license.licenseUrl,
    "https://github.com/copy/v86/blob/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80/LICENSE",
  );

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

test("DOS ROM validator accepts valid .com & MZ .exe and rejects empty, corrupt MZ, ELF, WASM, oversized", () => {
  // Oracle: validateDosRom enforces flat .COM (<= 65,280 B) and relocatable MZ .EXE (<= 524,288 B) rules
  const good = validateDosRom(HOMEBREW_COM);
  assert.equal(good.ok, true);
  assert.equal(good.format, "com");
  assert.equal(good.sizeBytes, HOMEBREW_COM.length);
  assert.equal(good.digest, sha256Hex(HOMEBREW_COM));

  const goodMz = validateDosRom(HOMEBREW_MZ_EXE);
  assert.equal(goodMz.ok, true, goodMz.reason);
  assert.equal(goodMz.format, "mz-exe");
  assert.equal(goodMz.loadSegment, 0x0110);
  assert.equal(goodMz.relocations, 1);
  assert.deepEqual(DOS_SYSTEM_DESCRIPTOR.extensions, [".com", ".exe"]);
  assert.equal(DOS_SYSTEM_DESCRIPTOR.limits.maxRomBytes, 524_288);

  assert.equal(validateDosRom(EMPTY_COM).code, "empty_rom");
  assert.equal(validateDosRom(MZ_EXE_COM).code, "invalid_mz_exe");
  assert.equal(validateDosRom(BAD_MZ_EXE).code, "invalid_mz_exe");
  assert.equal(validateDosRom(new Uint8Array([0x4d, 0x5a, 0x00])).code, "invalid_mz_exe");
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

function readRgbaPx(rgba, x, y) {
  const i = (y * DOS_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

test("DOS MZ .EXE loader applies segment relocations, initializes CS:IP/SS:SP/DS=ES=PSP, and rejects corrupt MZ fail-closed", () => {
  // Oracle: homebrew-mz.exe has 1 relocation fixing MOV AX, 0x0004 -> 0x0114 (load_seg 0x0110 + 4),
  //         prints "MZ OK!" via INT 21h AH=09 into 0xB8000 Mode 03h text buffer, loads 0xBEEF into BX, and exits.
  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  const loadRes = adapter.load(HOMEBREW_MZ_EXE);
  assert.equal(loadRes.ok, true, loadRes.reason);

  const initDbg = adapter.getDebugState();
  assert.equal(initDbg.registers.CS, 0x0110, "MZ CS = load_seg + e_cs");
  assert.equal(initDbg.pc, 0x0000, "MZ IP = e_ip");
  assert.equal(initDbg.registers.SS, 0x0118, "MZ SS = load_seg + e_ss");
  assert.equal(initDbg.sp, 0x0100, "MZ SP = e_sp");
  assert.equal(initDbg.registers.DS, 0x0100, "MZ DS = PSP_SEG");
  assert.equal(initDbg.registers.ES, 0x0100, "MZ ES = PSP_SEG");

  const runRes = adapter.runFrame();
  assert.equal(runRes.ok, true);
  assert.equal(adapter.getDiagnostics().halted, true);

  const finalDbg = adapter.getDebugState();
  assert.equal(finalDbg.registers.DS, 0x0114, "Relocated immediate loaded data segment 0x0114 into DS");
  assert.equal(finalDbg.registers.BX, 0xbeef, "Loaded 0xBEEF from relocated data segment DS:0010");

  // Verify "MZ OK!" written to Mode 03h text VRAM at 0xB8000
  const textMem = adapter.readMemory(0xb8000, 12);
  const chars = [0, 2, 4, 6, 8, 10].map((i) => String.fromCharCode(textMem[i])).join("");
  assert.equal(chars, "MZ OK!");

  // Verify rendered Mode 03h framebuffer actually has non-black glyph pixels for 'M' at col 0 (x=0..3, y=0..7)
  const fb = adapter.getFrame().rgba;
  let lit = 0;
  for (let y = 0; y < 8; y++) {
    for (let x = 0; x < 24; x++) {
      const [r, g, b] = readRgbaPx(fb, x, y);
      if (r > 0 || g > 0 || b > 0) lit++;
    }
  }
  assert.ok(lit >= 40, `expected crisp 4x8 text pixels for "MZ OK!", got ${lit}`);

  // Direct Zig core fail-closed check on corrupt MZ headers
  const mod = new WebAssembly.Module(CORE_WASM_BYTES);
  const inst = new WebAssembly.Instance(mod, {});
  const ex = inst.exports;
  const mem = new Uint8Array(ex.memory.buffer);
  const romPtr = ex.dos_get_rom_ptr() >>> 0;
  mem.set(BAD_MZ_EXE, romPtr);
  assert.equal(ex.dos_load_rom(BAD_MZ_EXE.length), -3, "Zig dos_load_rom rejects corrupt MZ with -ERR_INVALID_MZ_EXE");
  mem.set(MZ_EXE_COM, romPtr);
  assert.equal(ex.dos_load_rom(MZ_EXE_COM.length), -3, "Zig dos_load_rom rejects zero-page MZ with -ERR_INVALID_MZ_EXE");
});

test("DOS Video Modes 03h (Text + INT 10h), 04h (CGA 4-color), and 0Dh (16-color 4-plane planar VGA)", () => {
  // Oracle 1: Mode 03h INT 10h AH=00/02/03/06/09/0E/13 renders colored glyphs and scrolls cleanly
  const textProg = [];
  // Set Mode 03h
  textProg.push(0xb8, 0x03, 0x00, 0xcd, 0x10);
  // AH=02 set cursor (row=1, col=2) -> DH=1, DL=2, BH=0
  textProg.push(0xb4, 0x02, 0xb7, 0x00, 0xba, 0x02, 0x01, 0xcd, 0x10);
  // AH=09 write char 'A' (0x41) with attr 0x1E (yellow on blue), CX=3
  textProg.push(0xb8, 0x41, 0x09, 0xbb, 0x1e, 0x00, 0xb9, 0x03, 0x00, 0xcd, 0x10);
  // AH=0E teletype 'Z' (0x5A), then '\r', '\n', '!' -> lands at row 2, col 0
  textProg.push(0xb8, 0x5a, 0x0e, 0xbb, 0x0c, 0x00, 0xcd, 0x10);
  textProg.push(0xb8, 0x0d, 0x0e, 0xcd, 0x10);
  textProg.push(0xb8, 0x0a, 0x0e, 0xcd, 0x10);
  textProg.push(0xb8, 0x21, 0x0e, 0xcd, 0x10);
  // AH=03 get cursor -> store DX (row=2, col=1 -> 0x0201) at [0x0300]
  textProg.push(0xb4, 0x03, 0xb7, 0x00, 0xcd, 0x10, 0x89, 0x16, 0x00, 0x03);
  // AH=13 write string "HI" at row=5, col=0, attr=0x2F (white on green), AL=01 (update cursor)
  const strOff = 0x0100 + textProg.length + 18; // patch exact offset below
  const bpPatchIdx = textProg.length + 10;
  textProg.push(
    0x8c, 0xc8, 0x8e, 0xc0, // MOV AX, CS; MOV ES, AX
    0xb8, 0x01, 0x13,       // AX = 0x1301
    0xbb, 0x2f, 0x00,       // BX = 0x002F (page 0, attr 0x2F)
    0xbd, 0x00, 0x00,       // BP = strOff (patched)
    0xb9, 0x02, 0x00,       // CX = 2
    0xba, 0x00, 0x05,       // DH = 5, DL = 0
    0xcd, 0x10,             // INT 10h
    0xb8, 0x00, 0x4c, 0xcd, 0x21, // EXIT
  );
  const actualStrOff = 0x0100 + textProg.length;
  textProg[bpPatchIdx + 1] = actualStrOff & 0xff;
  textProg[bpPatchIdx + 2] = (actualStrOff >> 8) & 0xff;
  textProg.push(0x48, 0x49); // "HI"

  const adText = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adText.load(Uint8Array.from(textProg)).ok, true);
  assert.equal(adText.runFrame().ok, true);
  assert.equal(readU16Le(adText.readMemory(0x10300, 2), 0), 0x0201, "INT 10h AH=03 reported cursor (row=2, col=1)");
  // Cell (1,2) was 'A' then overwritten by teletype 'Z'; cell (1,3) is 'A' with attr 0x1E (yellow on blue)
  const cell13 = adText.readMemory(0xb8000 + (1 * 80 + 3) * 2, 2);
  assert.equal(cell13[0], 0x41, "cell (1,3) = 'A'");
  assert.equal(cell13[1], 0x1e, "cell (1,3) attr = 0x1E");
  // Cell (5,0) = 'H' attr 0x2F -> pixel (0, 5*8+0) background is green (EGA 2 = 0,170,0) or foreground white (255,255,255)
  const cell50 = adText.readMemory(0xb8000 + (5 * 80 + 0) * 2, 2);
  assert.equal(cell50[0], 0x48, "INT 10h AH=13 wrote 'H' at (5,0)");
  assert.equal(cell50[1], 0x2f);
  const textFb = adText.getFrame().rgba;
  // For 'H' (FONT_4X8 row 0 = 0xA = 0b1010): gx=0 is ON (white=255,255,255), gx=1 is OFF (green=0,170,0)
  assert.deepEqual(readRgbaPx(textFb, 0, 40), [255, 255, 255, 255], "Mode 03h 'H' fg pixel white");
  assert.deepEqual(readRgbaPx(textFb, 1, 40), [0, 170, 0, 255], "Mode 03h 'H' bg pixel green");

  // Oracle 2: Mode 04h CGA 320x200 4-color interleaved even (0xB8000) & odd (0xBA000) scanlines
  const cgaProg = Uint8Array.from([
    0xb8, 0x04, 0x00, 0xcd, 0x10,       // Mode 04h (Palette 1: 0=black, 1=cyan, 2=magenta, 3=white)
    0xb8, 0x00, 0xb8, 0x8e, 0xc0,       // ES = 0xB800
    0x26, 0xc6, 0x06, 0x00, 0x00, 0x7c, // ES:[0x0000] = 0b01_11_11_00 -> y=0: x=0 cyan(1), x=1 white(3), x=2 white(3), x=3 black(0)
    0x26, 0xc6, 0x06, 0x00, 0x20, 0x80, // ES:[0x2000] (0xBA000, y=1!) = 0b10_00_00_00 -> y=1, x=0 magenta(2)
    0xb8, 0x00, 0x4c, 0xcd, 0x21,
  ]);
  const adCga = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adCga.load(cgaProg).ok, true);
  assert.equal(adCga.runFrame().ok, true);
  const cgaFb = adCga.getFrame().rgba;
  // EGA 11 (light cyan): (21,63,63)*4 -> (85, 255, 255); EGA 13 (light magenta): (255, 85, 255); EGA 15: (255,255,255)
  assert.deepEqual(readRgbaPx(cgaFb, 0, 0), [85, 255, 255, 255], "Mode 04h even scanline y=0 x=0 cyan");
  assert.deepEqual(readRgbaPx(cgaFb, 1, 0), [255, 255, 255, 255], "Mode 04h even scanline y=0 x=1 white");
  assert.deepEqual(readRgbaPx(cgaFb, 0, 1), [255, 85, 255, 255], "Mode 04h odd scanline y=1 (0xBA000) x=0 magenta");

  // Oracle 3: Mode 0Dh 320x200 16-color 4-plane planar VGA via Sequencer 0x3C4/0x3C5 & GC 0x3CE/0x3CF + save/load
  const planarProg = Uint8Array.from([
    0xb8, 0x0d, 0x00, 0xcd, 0x10,       // Mode 0Dh
    0xb8, 0x00, 0xa0, 0x8e, 0xc0,       // ES = 0xA000
    // Select Map Mask = 0b1101 (planes 0, 2, 3 -> color 13 = light magenta) via 0x3C4/0x3C5
    0xba, 0xc4, 0x03, 0xb0, 0x02, 0xee, // OUT 0x3C4, 2
    0xba, 0xc5, 0x03, 0xb0, 0x0d, 0xee, // OUT 0x3C5, 0x0D
    0x26, 0xc6, 0x06, 0x00, 0x00, 0x80, // ES:[0] = 0x80 -> pixel (0,0) gets bit in planes 0,2,3 = color 13!
    // Read back Plane 2 via GC Read Map Select (0x3CE=4, 0x3CF=2) -> should read 0x80 -> store at [0x0300]
    0xba, 0xce, 0x03, 0xb0, 0x04, 0xee,
    0xba, 0xcf, 0x03, 0xb0, 0x02, 0xee,
    0x26, 0xa0, 0x00, 0x00, 0xa2, 0x00, 0x03, // MOV AL, ES:[0]; MOV [0x0300], AL
    // Read back Plane 1 (not written) -> should read 0x00 -> store at [0x0301]
    0xba, 0xcf, 0x03, 0xb0, 0x01, 0xee,
    0x26, 0xa0, 0x00, 0x00, 0xa2, 0x01, 0x03,
    0xb8, 0x00, 0x4c, 0xcd, 0x21,
  ]);
  const adPlanar = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adPlanar.load(planarProg).ok, true);
  assert.equal(adPlanar.runFrame().ok, true);
  assert.equal(adPlanar.readMemory(0x10300, 1)[0], 0x80, "Mode 0Dh Read Map Select plane 2 reads 0x80");
  assert.equal(adPlanar.readMemory(0x10301, 1)[0], 0x00, "Mode 0Dh Read Map Select plane 1 reads 0x00");
  const pFb = adPlanar.getFrame().rgba;
  assert.deepEqual(readRgbaPx(pFb, 0, 0), [255, 85, 255, 255], "Mode 0Dh planar pixel (0,0) = EGA color 13 (light magenta)");
  assert.deepEqual(readRgbaPx(pFb, 1, 0), [0, 0, 0, 255], "Mode 0Dh planar pixel (1,0) = black");

  // Save/load preserves Mode 0Dh planar VRAM!
  const pSnap = adPlanar.snapshot();
  assert.equal(pSnap.ok, true);
  assert.equal(adPlanar.resetSameRom().ok, true);
  assert.equal(adPlanar.restore(pSnap.envelope).ok, true);
  assert.deepEqual(readRgbaPx(adPlanar.getFrame().rgba, 0, 0), [255, 85, 255, 255], "Mode 0Dh planar state survives save/load");
});

test("DOS Sandboxed INT 21h Virtual FS (3C/40/42/3F/3E/3D/41), MCB Alloc (48/4A/49), IVT (25/35) & save/load", () => {
  // Oracle: Full in-memory virtual FS roundtrip + path-traversal rejection + MCB alloc/resize/free + IVT custom INT 60h
  // Build a .COM program with data placed at fixed offsets 0x0200..0x02FF
  const com = new Uint8Array(0x0200).fill(0x90); // 512 bytes (0x0100..0x02FF in segment 0x1000)
  // Place strings at 0x0200 (file offset 0x0100):
  //   0x0200: "c:\\save.dat\0"
  //   0x0210: "HELLO_VFS!" (10 bytes)
  //   0x0220: "..\\evil.txt\0" (must be rejected with CF=1!)
  //   0x0230..0x023F: read buffer
  //   0x0240..0x025F: results words
  const writeStr = (off, s) => {
    for (let i = 0; i < s.length; i++) com[off - 0x0100 + i] = s.charCodeAt(i);
    com[off - 0x0100 + s.length] = 0;
  };
  writeStr(0x0200, "c:\\save.dat");
  writeStr(0x0210, "HELLO_VFS!");
  writeStr(0x0220, "..\\evil.txt");

  // Custom INT 60h handler at 0x0280 (file offset 0x0180): MOV AX, 0xCAFE; IRET
  com.set([0xb8, 0xfe, 0xca, 0xcf], 0x0180);

  const p = [];
  // 1. AH=19 (get drive) -> [0x0240] = AL (2)
  p.push(0xb4, 0x19, 0xcd, 0x21, 0xa2, 0x40, 0x02);
  // 2. AH=30 (DOS ver) -> [0x0242] = AX (0x0005)
  p.push(0xb4, 0x30, 0xcd, 0x21, 0xa3, 0x42, 0x02);
  // 3. AH=2A (date) -> [0x0244] = CX (1993)
  p.push(0xb4, 0x2a, 0xcd, 0x21, 0x89, 0x0e, 0x44, 0x02);
  // 4. AH=25 install INT 60h -> DS:0280, AH=35 read back -> [0x0246] = BX (0x0280), invoke INT 60h -> [0x0248] = AX (0xCAFE)
  p.push(0xb8, 0x60, 0x25, 0xba, 0x80, 0x02, 0xcd, 0x21);
  p.push(0xb8, 0x60, 0x35, 0xcd, 0x21, 0x89, 0x1e, 0x46, 0x02);
  p.push(0xcd, 0x60, 0xa3, 0x48, 0x02);
  // 5. AH=3C create "c:\\save.dat" -> handle in BX (save to [0x024A])
  p.push(0xb4, 0x3c, 0xb9, 0x00, 0x00, 0xba, 0x00, 0x02, 0xcd, 0x21);
  p.push(0x89, 0xc3, 0xa3, 0x4a, 0x02);
  // 6. AH=40 write 10 bytes from 0x0210 -> [0x024C] = AX (10)
  p.push(0xb4, 0x40, 0xb9, 0x0a, 0x00, 0xba, 0x10, 0x02, 0xcd, 0x21, 0xa3, 0x4c, 0x02);
  // 7. AH=42 lseek origin=0, offset=6 -> [0x024E] = AX (6)
  p.push(0xb8, 0x00, 0x42, 0xb9, 0x00, 0x00, 0xba, 0x06, 0x00, 0xcd, 0x21, 0xa3, 0x4e, 0x02);
  // 8. AH=3F read 4 bytes ("VFS!") into 0x0230 -> [0x0250] = AX (4)
  p.push(0xb4, 0x3f, 0xb9, 0x04, 0x00, 0xba, 0x30, 0x02, 0xcd, 0x21, 0xa3, 0x50, 0x02);
  // 9. AH=3E close handle
  p.push(0xb4, 0x3e, 0xcd, 0x21);
  // 10. AH=3D reopen "c:\\save.dat" (mode 0 RO), read 10 bytes into 0x0234, close
  p.push(0xb8, 0x00, 0x3d, 0xba, 0x00, 0x02, 0xcd, 0x21, 0x89, 0xc3);
  p.push(0xb4, 0x3f, 0xb9, 0x0a, 0x00, 0xba, 0x34, 0x02, 0xcd, 0x21, 0xa3, 0x52, 0x02);
  p.push(0xb4, 0x3e, 0xcd, 0x21);
  // 11. Path traversal AH=3C "..\\evil.txt" -> CF must be 1 -> ADC AX, 0; store CF in [0x0254]
  p.push(0xb4, 0x3c, 0xb9, 0x00, 0x00, 0xba, 0x20, 0x02, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x00, 0x15, 0x00, 0x00, 0xa3, 0x54, 0x02); // AX = 0 + CF
  // 12. AH=41 unlink "c:\\save.dat", then AH=3D reopen must fail (CF=1 -> [0x0256]=1)
  p.push(0xb4, 0x41, 0xba, 0x00, 0x02, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x3d, 0xba, 0x00, 0x02, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x00, 0x15, 0x00, 0x00, 0xa3, 0x56, 0x02);
  // 13. AH=48 allocate 16 paragraphs -> [0x0258] = seg, resize AH=4A to 32 paras -> [0x025A] = CF(0), free AH=49 -> [0x025C] = CF(0)
  p.push(0xb4, 0x48, 0xbb, 0x10, 0x00, 0xcd, 0x21, 0xa3, 0x58, 0x02);
  p.push(0x8e, 0xc0, 0xb4, 0x4a, 0xbb, 0x20, 0x00, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x00, 0x15, 0x00, 0x00, 0xa3, 0x5a, 0x02);
  p.push(0xb4, 0x49, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x00, 0x15, 0x00, 0x00, 0xa3, 0x5c, 0x02);
  // 14. Create a second file for save/load snapshot persistence check, write 4 bytes, leave open, then exit
  p.push(0xb4, 0x3c, 0xb9, 0x00, 0x00, 0xba, 0x00, 0x02, 0xcd, 0x21, 0x89, 0xc3);
  p.push(0xb4, 0x40, 0xb9, 0x04, 0x00, 0xba, 0x10, 0x02, 0xcd, 0x21);
  p.push(0xb8, 0x00, 0x4c, 0xcd, 0x21);

  assert.ok(p.length <= 0x0100, `VFS test program fits before 0x0200 (${p.length} bytes)`);
  com.set(p, 0);

  const adapter = createDosAdapter({ coreWasmBytes: CORE_WASM_BYTES });
  assert.equal(adapter.load(com).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getDiagnostics().halted, true);

  const res = adapter.readMemory(0x10240, 32);
  assert.equal(res[0], 2, "INT 21h AH=19 default drive C:");
  assert.equal(readU16Le(res, 2), 0x0005, "INT 21h AH=30 DOS version 5.0");
  assert.equal(readU16Le(res, 4), 1993, "INT 21h AH=2A deterministic year 1993");
  assert.equal(readU16Le(res, 6), 0x0280, "INT 21h AH=35 read back installed INT 60h offset");
  assert.equal(readU16Le(res, 8), 0xcafe, "Custom INT 60h handler executed and returned 0xCAFE");
  assert.equal(readU16Le(res, 10), 3, "INT 21h AH=3C returned first file handle 3");
  assert.equal(readU16Le(res, 12), 10, "INT 21h AH=40 wrote 10 bytes");
  assert.equal(readU16Le(res, 14), 6, "INT 21h AH=42 lseek to offset 6");
  assert.equal(readU16Le(res, 16), 4, "INT 21h AH=3F read 4 bytes after lseek");
  assert.equal(readU16Le(res, 18), 10, "INT 21h AH=3D reopen + AH=3F read full 10 bytes");
  assert.equal(readU16Le(res, 20), 1, "INT 21h AH=3C rejected path traversal ..\\evil.txt with CF=1");
  assert.equal(readU16Le(res, 22), 1, "INT 21h AH=41 unlinked file so reopen failed with CF=1");
  assert.equal(readU16Le(res, 24), 0x2000, "INT 21h AH=48 allocated MCB segment 0x2000");
  assert.equal(readU16Le(res, 26), 0, "INT 21h AH=4A resize succeeded (CF=0)");
  assert.equal(readU16Le(res, 28), 0, "INT 21h AH=49 free succeeded (CF=0)");

  const readBuf = adapter.readMemory(0x10230, 14);
  assert.equal(String.fromCharCode(...readBuf.subarray(0, 4)), "VFS!");
  assert.equal(String.fromCharCode(...readBuf.subarray(4, 14)), "HELLO_VFS!");

  // Verify snapshot/restore succeeds cleanly with active virtual FS state
  const vfsSnap = adapter.snapshot();
  assert.equal(vfsSnap.ok, true);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(vfsSnap.envelope).ok, true);
  assert.deepEqual(adapter.readMemory(0x10230, 14), readBuf);
});

