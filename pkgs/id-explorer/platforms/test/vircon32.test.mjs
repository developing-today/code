import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createVircon32Adapter,
  parseV32Rom,
  validateVircon32CoreWasm,
  V32_WIDTH,
  V32_HEIGHT,
  V32_BUTTON,
  V32_MAX_ROM_BYTES,
  VIRCON32_SYSTEM_DESCRIPTOR,
} from "../adapters/vircon32.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const adapterPath = path.resolve(here, "../adapters/vircon32.mjs");
const fixturesDir = path.resolve(here, "../fixtures/vircon32");
const readFx = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));

const coreWasmBytes = readFx("core/vircon32_core.wasm");
const badImportWasm = readFx("bad-import.wasm");
const oversizedMemWasm = readFx("oversized-mem.wasm");
const startSectionWasm = readFx("start-section.wasm");

const beacon = readFx("beacon.v32");
const badMagic = readFx("bad-magic.v32");
const truncated = readFx("truncated.v32");
const oobSection = readFx("oob-section.v32");
const infLoop = readFx("infinite-loop.v32");
const oobMemory = readFx("oob-memory.v32");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

function pixelRgba(rgba, x, y) {
  const i = (y * V32_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

test("Vircon32 adapter satisfies Contract #3 with true instructionStep and browser-wasm-sync (oracle: adapter-contract.mjs)", () => {
  const adapter = createVircon32Adapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "vircon32");
  assert.equal(desc.profileId, "vircon32-v1");
  assert.equal(desc.runtimeId, "vircon32-cleanroom-cpu");
  assert.equal(desc.capabilities.stepMode, "instruction");
  assert.equal(desc.cabinetRoute, "/try/system/vircon32/");
  assert.equal(desc.status, "experimental");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(Object.isFrozen(VIRCON32_SYSTEM_DESCRIPTOR), true);

  // Lazy load fails closed when coreWasmBytes is omitted.
  const noCore = adapter.load(beacon, { cartId: "vircon32/beacon" });
  assert.equal(noCore.ok, false);
  assert.equal(noCore.code, "missing_core_wasm");
});

test("Vircon32 WASM core is import-free and rejects negative WASM fixtures (oracle: W3C WASM section contract)", () => {
  const valid = validateVircon32CoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true);
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);

  assert.equal(validateVircon32CoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateVircon32CoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateVircon32CoreWasm(startSectionWasm).code, "start_section_forbidden");

  const adapter = createVircon32Adapter();
  assert.equal(adapter.load(beacon, { coreWasmBytes: badImportWasm }).code, "imports_forbidden");
  assert.equal(adapter.load(beacon, { coreWasmBytes: oversizedMemWasm }).code, "memory_too_large");
  assert.equal(adapter.load(beacon, { coreWasmBytes: startSectionWasm }).code, "start_section_forbidden");
});

test("Vircon32 adapter contains zero forbidden host/eval/wall-clock APIs (oracle: sandbox policy)", () => {
  const src = fs.readFileSync(adapterPath, "utf8");
  for (const pat of [
    /\bnode:/,
    /\brequire\s*\(/,
    /\bimport\s*\(/,
    /\beval\s*\(/,
    /new\s+Function\b/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bXMLHttpRequest\b/,
    /\bWebSocket\b/,
    /\bDate\.now\b/,
    /\bperformance\.now\b/,
  ]) {
    assert.equal(pat.test(src), false, `unexpected forbidden pattern ${pat} in vircon32.mjs`);
  }
});

test("Vircon32 parseV32Rom accepts valid V32-CART and rejects malformed fixtures (oracle: V32-CART layout)", () => {
  const good = parseV32Rom(beacon);
  assert.equal(good.ok, true);
  assert.equal(good.numTextures, 1);

  assert.equal(parseV32Rom(badMagic).code, "bad_magic");
  assert.equal(parseV32Rom(truncated).code, "truncated_header");
  assert.equal(parseV32Rom(oobSection).code, "oob_section");
  assert.equal(parseV32Rom(new Uint8Array(V32_MAX_ROM_BYTES + 1)).code, "rom_too_large");
  assert.equal(parseV32Rom("not-bytes").code, "invalid_input");
});

test("Vircon32 beacon.v32 steps single instructions, renders 640x360 GPU+texture, moves on input, persists memcard, and snapshots cleanly (oracle: beacon.asm)", () => {
  const adapter = createVircon32Adapter({ coreWasmBytes });
  const mutableCopy = new Uint8Array(beacon);
  const loadRes = adapter.load(mutableCopy, { cartId: "vircon32/beacon" });
  assert.equal(loadRes.ok, true);
  // Mutating caller buffer must not affect pinned ROM.
  mutableCopy.fill(0);

  // Atomic load failure preserves currently loaded cart.
  const badLoad = adapter.load(badMagic, { cartId: "vircon32/bad" });
  assert.equal(badLoad.ok, false);
  assert.equal(adapter.getDiagnostics().loaded, true);

  // True single-instruction stepping.
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.ran, true);
  assert.equal(s1.cycles, 1);
  assert.equal(adapter.getDiagnostics().cycles, 1);

  // Run first full frame (WAIT).
  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, V32_WIDTH);
  assert.equal(frame1.height, V32_HEIGHT);
  assert.equal(frame1.rgba.length, V32_WIDTH * V32_HEIGHT * 4);
  // Background #101828FF
  assert.deepEqual(pixelRgba(frame1.rgba, 0, 0), [0x10, 0x18, 0x28, 0xff]);
  // Horizon line at y=320 #2B5876FF
  assert.deepEqual(pixelRgba(frame1.rgba, 100, 320), [0x2b, 0x58, 0x76, 0xff]);
  // Amber beacon at (296, 156) 16x16 #FFAA00FF
  assert.deepEqual(pixelRgba(frame1.rgba, 296, 156), [0xff, 0xaa, 0x00, 0xff]);
  // Blitted white diamond inside beacon at (296+4+3, 156+4+0) = (303, 160)
  assert.deepEqual(pixelRgba(frame1.rgba, 303, 160), [0xff, 0xff, 0xff, 0xff]);

  // Memory card slot 0 = counter (1), slot 1 = x (296), slot 2 = y (156).
  const mc1 = adapter.getMemoryCard();
  assert.equal(mc1[0], 1);
  assert.equal(mc1[1], 296);
  assert.equal(mc1[2], 156);

  // Pause halts runFrame & tickTimer advancement.
  adapter.pause();
  const pausedRun = adapter.runFrame();
  assert.equal(pausedRun.paused, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.tickTimer().ticked, false);
  adapter.resume();

  // Snapshot before moving.
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(typeof snap.envelope.payload.stateBase64, "string");
  assert.equal(typeof snap.envelope.payload.stateSha256, "string");

  // Move right + press button A -> muted SPU event + beacon moves +8 in X.
  adapter.setInput({ buttons: V32_BUTTON.RIGHT | V32_BUTTON.A });
  const f2 = adapter.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.frameCount, 2);
  const mc2 = adapter.getMemoryCard();
  assert.equal(mc2[0], 2);
  assert.equal(mc2[1], 304);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].soundId, 1);

  // Restore snapshot rewinds atomically to frame 1.
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.getMemoryCard()[1], 296);

  // Reject mismatched systemId, profileId, sha256, and future stateVersion without corrupting state.
  assert.equal(adapter.restore({ ...snap.envelope, systemId: "wasm4" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, profileId: "other-v1" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, sha256: "0".repeat(64) }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 99 }).ok, false);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // resetSameRom reloads cleanly from pinned original bytes.
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
  assert.equal(adapter.getMemoryCard()[0], 0);
});

test("Vircon32 halts cleanly on infinite loop and OOB memory read (oracle: fuel/bounds guards)", () => {
  const adapter = createVircon32Adapter({ coreWasmBytes });
  assert.equal(adapter.load(infLoop, { cartId: "vircon32/infinite-loop" }).ok, true);
  const loopRes = adapter.runFrame();
  assert.equal(loopRes.ok, false);
  assert.equal(loopRes.code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().halted, true);

  assert.equal(adapter.load(oobMemory, { cartId: "vircon32/oob-memory" }).ok, true);
  const memRes = adapter.runFrame();
  assert.equal(memRes.ok, false);
  assert.equal(memRes.code, "oob_memory_read");
  assert.equal(adapter.getDiagnostics().lastErrorCode, "oob_memory_read");
});

test("Vircon32 fixtures manifest matches schema and on-disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  const map = {
    "vircon32/beacon": beacon,
    "vircon32/bad-magic": badMagic,
    "vircon32/truncated": truncated,
    "vircon32/oob-section": oobSection,
    "vircon32/infinite-loop": infLoop,
    "vircon32/oob-memory": oobMemory,
  };
  assert.equal(manifest.length, 6);
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    const bytes = map[entry.cartridgeId];
    assert.equal(entry.sizeBytes, bytes.length);
    assert.equal(entry.sha256, sha256Hex(bytes));
  }
});

function buildSyntheticV32(programWords, { numSounds = 0, sndOff = 0, sndSize = 0 } = {}) {
  const progBytes = programWords.length * 4;
  const out = new Uint8Array(128 + progBytes);
  const magic = "V32-CART";
  for (let i = 0; i < magic.length; i++) out[i] = magic.charCodeAt(i);
  const dv = new DataView(out.buffer);
  dv.setUint32(0x08, 1, true); // version
  dv.setUint32(0x54, numSounds, true);
  dv.setUint32(0x58, 128, true); // progOff
  dv.setUint32(0x5c, progBytes, true);
  dv.setUint32(0x68, sndOff, true);
  dv.setUint32(0x6c, sndSize, true);
  for (let i = 0; i < programWords.length; i++) {
    dv.setUint32(128 + i * 4, programWords[i] >>> 0, true);
  }
  return out;
}

test("Vircon32 charges proportional GPU fuel for CLEAR DoS and rejects empty sound section when numSounds > 0 (oracle: fuel & ROM bounds)", async () => {
  const { encodeV32Instruction, V32_OP, V32_PORT, V32_GPU_CMD } = await import("../adapters/vircon32.mjs");
  // Loop: OUT GPU_CMD, CLEAR; JMP 0
  const prog = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.CLEAR, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.JMP, 0, 0, true, 0, 0),
  ];
  const dosRom = buildSyntheticV32(prog);
  const adapter = createVircon32Adapter({ coreWasmBytes });
  assert.equal(adapter.load(dosRom).ok, true);
  const t0 = performance.now();
  const res = adapter.runFrame();
  const elapsedMs = performance.now() - t0;
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(res.cycles <= 120, true, `CLEAR DoS should halt in <=120 instructions, ran ${res.cycles}`);
  assert.equal(elapsedMs < 250, true, `CLEAR DoS took ${elapsedMs}ms`);

  // numSounds > 0 with sndSize === 0 rejected.
  const badSnd = buildSyntheticV32(encodeV32Instruction(V32_OP.HLT), { numSounds: 1, sndOff: 0, sndSize: 0 });
  assert.equal(parseV32Rom(badSnd).code, "oob_section");
});

test("Vircon32 restore validates errorCode/ip alignment/b64 cap/checksum/TOCTOU, step() returns ok:false on fault, and isolates getFrame().rgba and halted/paused (oracle: security hardening)", () => {
  const adapter = createVircon32Adapter({ coreWasmBytes });
  assert.equal(adapter.getDiagnostics().halted, false);
  assert.equal(adapter.load(beacon).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  adapter.pause();
  assert.equal(adapter.getDiagnostics().paused, true);
  assert.equal(adapter.getDiagnostics().halted, false);
  adapter.resume();

  // getFrame().rgba must return an isolated copy.
  const f1 = adapter.getFrame();
  const orig = f1.rgba[0];
  f1.rgba[0] = (orig ^ 0xff) & 0xff;
  const f2 = adapter.getFrame();
  assert.notEqual(f1.rgba, f2.rgba);
  assert.equal(f2.rgba[0], orig);

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  // RFC 4648 oracle: same bytes, different alphabet. Buffer accepts both
  // spellings but only the standard one belongs in a save envelope.
  const alias = structuredClone(snap.envelope);
  const canonical = alias.payload.stateBase64;
  const alternate = canonical.replace(/[+/]/, (c) => c === "+" ? "-" : "_");
  assert.notEqual(alternate, canonical);
  assert.deepEqual(Buffer.from(alternate, "base64"), Buffer.from(canonical, "base64"));
  alias.payload.stateBase64 = alternate;
  assert.equal(adapter.restore(alias).code, "invalid_payload");
  alias.payload.stateBase64 = canonical.slice(0, 12) + "!" + canonical.slice(13);
  assert.equal(adapter.restore(alias).code, "invalid_payload");
  const rawState = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));
  const cloneEnv = (mut) => {
    const e = structuredClone(snap.envelope);
    mut(e);
    return e;
  };
  const mutateStateBytes = (fn) => {
    const copy = new Uint8Array(rawState);
    fn(copy);
    const e = structuredClone(snap.envelope);
    e.payload.stateBase64 = Buffer.from(copy).toString("base64");
    e.payload.stateSha256 = sha256Hex(copy);
    return e;
  };

  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = "x".repeat(65); })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = 42; })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.stateSha256 = "0".repeat(64); })).code, "state_checksum_mismatch");
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.stateBase64 = "AAAA"; })).ok, false);
  // Misaligned IP (odd) in binary state header rejected atomically.
  assert.equal(adapter.restore(mutateStateBytes((b) => { new DataView(b.buffer).setUint32(8, 1, true); })).ok, false);
  // Bad magic in binary state header rejected atomically.
  assert.equal(adapter.restore(mutateStateBytes((b) => { b[0] ^= 0xff; })).ok, false);

  // TOCTOU getter on envelope.payload is read strictly once (single-read snapshot)
  // so post-read mutations are never observed and cannot poison restored state.
  let reads = 0;
  const toctouEnv = {
    ...snap.envelope,
    get payload() {
      reads += 1;
      if (reads > 1) return { ...snap.envelope.payload, errorCode: "x".repeat(99) };
      return snap.envelope.payload;
    },
  };
  assert.equal(adapter.restore(toctouEnv).ok, true);
  assert.equal(reads, 1, "envelope.payload getter must be read exactly once");
  assert.equal(adapter.getDiagnostics().lastErrorCode, snap.envelope.payload.errorCode ?? null);

  // step() returns ok: false consistently after fault halt.
  assert.equal(adapter.load(oobMemory).ok, true);
  assert.equal(adapter.runFrame().ok, false);
  const afterStep = adapter.step();
  assert.equal(afterStep.ok, false);
  assert.equal(afterStep.halted, true);
  assert.equal(afterStep.code, "oob_memory_read");
});

function buildSyntheticV32WithTexture(programWords, texW, texH) {
  const progBytes = programWords.length * 4;
  const texBytes = 8 + texW * texH * 4;
  const texOff = 128 + progBytes;
  const out = new Uint8Array(texOff + texBytes);
  const magic = "V32-CART";
  for (let i = 0; i < magic.length; i++) out[i] = magic.charCodeAt(i);
  const dv = new DataView(out.buffer);
  dv.setUint32(0x08, 1, true); // version
  dv.setUint32(0x50, 1, true); // numTextures
  dv.setUint32(0x58, 128, true); // progOff
  dv.setUint32(0x5c, progBytes, true);
  dv.setUint32(0x60, texOff, true);
  dv.setUint32(0x64, texBytes, true);
  for (let i = 0; i < programWords.length; i++) {
    dv.setUint32(128 + i * 4, programWords[i] >>> 0, true);
  }
  dv.setUint32(texOff, texW, true);
  dv.setUint32(texOff + 4, texH, true);
  for (let i = 0; i < texW * texH; i++) {
    dv.setUint32(texOff + 8 + i * 4, 0xff00ff00, true);
  }
  return out;
}

test("Vircon32 GPU_CMD.LINE, FILL_RECT, and BLIT_TEX spam halt on fuel/cycle bounds (<250ms) and PIXEL/zero-area FILL_RECT charge fuel (oracle: proportional GPU fuel)", async () => {
  const { encodeV32Instruction, V32_OP, V32_PORT, V32_GPU_CMD, V32_WIDTH, V32_HEIGHT, V32_DEFAULT_FUEL_PER_FRAME } = await import("../adapters/vircon32.mjs");

  // 1. LINE spam: full diagonal (0,0) -> (639,359) in tight loop.
  const lineProg = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_X0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_Y0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_WIDTH - 1, V32_PORT.GPU_X1),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_HEIGHT - 1, V32_PORT.GPU_Y1),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.LINE, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.JMP, 0, 0, true, 8, 0),
  ];
  const aLine = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aLine.load(buildSyntheticV32(lineProg)).ok, true);
  let t0 = performance.now();
  const rLine = aLine.runFrame();
  let elapsedMs = performance.now() - t0;
  assert.equal(rLine.ok, false);
  assert.equal(rLine.code, "fuel_exhausted");
  assert.equal(rLine.fuelUsed <= V32_DEFAULT_FUEL_PER_FRAME, true, `LINE DoS fuelUsed ${rLine.fuelUsed} > ${V32_DEFAULT_FUEL_PER_FRAME}`);
  assert.equal(rLine.cycles <= 200, true, `LINE DoS should halt in <=200 cycles, ran ${rLine.cycles}`);
  assert.equal(elapsedMs < 250, true, `LINE DoS took ${elapsedMs.toFixed(2)}ms (expected <250ms)`);

  // 2. FILL_RECT spam: full-screen 640x360 rect in tight loop.
  const rectProg = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_X0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_Y0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_WIDTH, V32_PORT.GPU_W),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_HEIGHT, V32_PORT.GPU_H),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.FILL_RECT, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.JMP, 0, 0, true, 8, 0),
  ];
  const aRect = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aRect.load(buildSyntheticV32(rectProg)).ok, true);
  t0 = performance.now();
  const rRect = aRect.runFrame();
  elapsedMs = performance.now() - t0;
  assert.equal(rRect.ok, false);
  assert.equal(rRect.code, "fuel_exhausted");
  assert.equal(rRect.fuelUsed <= V32_DEFAULT_FUEL_PER_FRAME, true, `FILL_RECT DoS fuelUsed ${rRect.fuelUsed} > ${V32_DEFAULT_FUEL_PER_FRAME}`);
  assert.equal(rRect.cycles <= 40, true, `FILL_RECT DoS should halt in <=40 cycles, ran ${rRect.cycles}`);
  assert.equal(elapsedMs < 250, true, `FILL_RECT DoS took ${elapsedMs.toFixed(2)}ms (expected <250ms)`);

  // 3. BLIT_TEX spam: 256x256 opaque texture in tight loop.
  const blitProg = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_TEX_ID),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_X0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, 0, V32_PORT.GPU_Y0),
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.BLIT_TEX, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.JMP, 0, 0, true, 6, 0),
  ];
  const aBlit = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aBlit.load(buildSyntheticV32WithTexture(blitProg, 256, 256)).ok, true);
  t0 = performance.now();
  const rBlit = aBlit.runFrame();
  elapsedMs = performance.now() - t0;
  assert.equal(rBlit.ok, false);
  assert.equal(rBlit.code, "fuel_exhausted");
  assert.equal(rBlit.fuelUsed <= V32_DEFAULT_FUEL_PER_FRAME, true, `BLIT_TEX DoS fuelUsed ${rBlit.fuelUsed} > ${V32_DEFAULT_FUEL_PER_FRAME}`);
  assert.equal(rBlit.cycles <= 80, true, `BLIT_TEX DoS should halt in <=80 cycles, ran ${rBlit.cycles}`);
  assert.equal(elapsedMs < 250, true, `BLIT_TEX DoS took ${elapsedMs.toFixed(2)}ms (expected <250ms)`);

  // 4. PIXEL charges GPU fuel (1 instruction + 2 GPU fuel = 3 fuel per OUT GPU_CMD, PIXEL).
  const pixProg = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.PIXEL, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.HLT),
  ];
  const aPix = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aPix.load(buildSyntheticV32(pixProg)).ok, true);
  const rPix = aPix.runFrame();
  assert.equal(rPix.ok, true);
  assert.equal(rPix.fuelUsed, 4, "OUT PIXEL (1+2) + HLT (1) should charge 4 fuel");

  // 4b. Zero-area FILL_RECT also charges 2 GPU fuel.
  const zeroRectProg = [
    ...encodeV32Instruction(V32_OP.OUT, 0, 0, true, V32_GPU_CMD.FILL_RECT, V32_PORT.GPU_CMD),
    ...encodeV32Instruction(V32_OP.HLT),
  ];
  const aZeroRect = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aZeroRect.load(buildSyntheticV32(zeroRectProg)).ok, true);
  const rZeroRect = aZeroRect.runFrame();
  assert.equal(rZeroRect.ok, true);
  assert.equal(rZeroRect.fuelUsed, 4, "OUT zero-area FILL_RECT (1+2) + HLT (1) should charge 4 fuel");

  // 5. beacon.v32 still runs comfortably under 200k fuel budget.
  const aBeacon = createVircon32Adapter({ coreWasmBytes });
  assert.equal(aBeacon.load(beacon).ok, true);
  const rBeacon = aBeacon.runFrame();
  assert.equal(rBeacon.ok, true);
  assert.equal(rBeacon.fuelUsed < V32_DEFAULT_FUEL_PER_FRAME, true, `beacon.v32 used ${rBeacon.fuelUsed} fuel`);
});
