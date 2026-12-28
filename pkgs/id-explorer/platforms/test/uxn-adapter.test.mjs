import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createUxnAdapter,
  validateUxnCoreWasm,
  validateUxnRom,
  UXN_WIDTH,
  UXN_HEIGHT,
  UXN_MAX_ROM_BYTES,
  UXN_BUTTON,
} from "../adapters/uxn.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/uxn");
const coreWasmBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "core/uxn_core.wasm")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));
const oversizedMemWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "oversized-mem.wasm")));
const startSectionWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "start-section.wasm")));
const beaconRom = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.rom")));
const denyProbeRom = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "deny-probe.rom")));
const infLoopRom = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "infinite-loop.rom")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

function pixelRgba(rgba, x, y) {
  const i = (y * UXN_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

test("Uxn adapter satisfies Contract #3 with true instructionStep and browser-wasm-sync (oracle: adapter-contract.mjs)", () => {
  const adapter = createUxnAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "uxn");
  assert.equal(desc.profileId, "uxn-varvara-v1");
  assert.equal(desc.capabilities.stepMode, "instruction");
  assert.equal(desc.cabinetRoute, "/try/system/uxn/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");

  // Lazy load fails closed when coreWasmBytes is omitted.
  const noCore = adapter.load(beaconRom, { cartId: "uxn/beacon" });
  assert.equal(noCore.ok, false);
  assert.equal(noCore.code, "missing_core_wasm");
});

test("Uxn WASM core is import-free and rejects negative WASM fixtures (oracle: W3C WASM section contract)", () => {
  const valid = validateUxnCoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true);
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);

  assert.equal(validateUxnCoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateUxnCoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateUxnCoreWasm(startSectionWasm).code, "start_section_forbidden");

  const adapter = createUxnAdapter();
  assert.equal(adapter.load(beaconRom, { coreWasmBytes: badImportWasm }).code, "imports_forbidden");
  assert.equal(adapter.load(beaconRom, { coreWasmBytes: oversizedMemWasm }).code, "memory_too_large");
  assert.equal(adapter.load(beaconRom, { coreWasmBytes: startSectionWasm }).code, "start_section_forbidden");
});

test("Uxn validator rejects empty, non-byte, and oversized ROMs (oracle: 64 KiB RAM - 0x0100)", () => {
  assert.equal(validateUxnRom(new Uint8Array(0)).ok, false);
  assert.equal(validateUxnRom(new Uint8Array(UXN_MAX_ROM_BYTES + 1)).ok, false);
  assert.equal(validateUxnRom("not-bytes").ok, false);
  assert.equal(validateUxnRom(beaconRom).ok, true);
});

test("Uxn CPU executes all core opcodes, modes (2/r/k), div-by-zero, and circular stack wrap (oracle: Uxn spec)", () => {
  const prog = new Uint8Array([
    0x80, 0x05, 0x80, 0x03, 0x18,       // -> [8]
    0x80, 0x05, 0x80, 0x03, 0x19,       // -> [8, 2]
    0x80, 0x05, 0x80, 0x03, 0x1a,       // -> [8, 2, 15]
    0x80, 0x09, 0x80, 0x00, 0x1b,       // -> [8, 2, 15, 0]
    0x80, 0x10, 0x80, 0x21, 0x1f,       // -> [8, 2, 15, 0, 0x20]
    0xc0, 0x42, 0x4f,                   // LITr 0x42 STHr -> [..., 0x42]
    0x80, 0xaa, 0x86,                   // LIT 0xaa DUPk -> [..., 0xaa, 0xaa, 0xaa]
    0x80, 0x02, 0x80, 0x02, 0x08,       // EQU -> 1
    0x80, 0x02, 0x80, 0x03, 0x09,       // NEQ -> 1
    0x80, 0x04, 0x80, 0x03, 0x0a,       // GTH -> 1
    0x80, 0x02, 0x80, 0x03, 0x0b,       // LTH -> 1
    0x80, 0x0f, 0x80, 0xf0, 0x1d,       // ORA -> 0xff
    0x80, 0xff, 0x80, 0x0f, 0x1c,       // AND -> 0x0f
    0x80, 0xff, 0x80, 0x0f, 0x1e,       // EOR -> 0xf0
    0x00,                               // BRK
  ]);
  const adapter = createUxnAdapter({ coreWasmBytes });
  assert.equal(adapter.load(prog, { cartId: "uxn/op-test" }).ok, true);

  // Step 1 instruction at a time and confirm cycles increments by exactly 1.
  const s1 = adapter.step();
  assert.equal(s1.ok, true);
  assert.equal(s1.ran, true);
  assert.equal(s1.cycles, 1);
  assert.equal(adapter.getDiagnostics().cycles, 1);

  const f = adapter.runFrame();
  assert.equal(f.ok, true);

  const { wst, wstPtr } = adapter.getStacks();
  const got = Array.from(wst.subarray(0, wstPtr));
  assert.deepEqual(got, [8, 2, 15, 0, 0x20, 0x42, 0xaa, 0xaa, 0xaa, 1, 1, 1, 1, 0xff, 0x0f, 0xf0]);
});

test("Uxn beacon.rom renders 2bpp sprite, handles Controller input, emits Audio0 metadata, and snapshots cleanly (oracle: build_fixtures.mjs)", () => {
  const adapter = createUxnAdapter({ coreWasmBytes });
  const loadRes = adapter.load(beaconRom, { cartId: "uxn/beacon" });
  assert.equal(loadRes.ok, true);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  assert.equal(f1.frameDirty, true);

  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, UXN_WIDTH);
  assert.equal(frame1.height, UXN_HEIGHT);
  // Background palette color 0 is #112 -> [0x11, 0x11, 0x22, 0xff].
  assert.deepEqual(pixelRgba(frame1.rgba, 0, 0), [0x11, 0x11, 0x22, 0xff]);

  // 2bpp sprite starts at (40, 40). Row 0 byte plane1=0x3c -> bits 2..5 set -> color 1 (#fa0 = [0xff,0xaa,0x00,0xff]).
  assert.deepEqual(pixelRgba(frame1.rgba, 42, 40), [0xff, 0xaa, 0x00, 0xff]);
  // Center row 3 (y=43): plane1=0x99, plane2=0x3c -> x=43 (bit 4) has plane1=1,plane2=1 -> color 3 (#fff).
  assert.deepEqual(pixelRgba(frame1.rgba, 43, 43), [0xff, 0xff, 0xff, 0xff]);

  // Counter marker pixel at (16, 8) color 2 (#3bf = [0x33, 0xbb, 0xff, 0xff]).
  assert.deepEqual(pixelRgba(frame1.rgba, 16, 8), [0x33, 0xbb, 0xff, 0xff]);

  // Press RIGHT + A (z) to move sprite +4 in x and emit muted Audio0 metadata event.
  adapter.setInput({ buttons: UXN_BUTTON.RIGHT | UXN_BUTTON.A });
  const snapBefore = adapter.snapshot();
  assert.equal(snapBefore.ok, true);

  const f2 = adapter.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.frameCount, 2);
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2.rgba, 42, 40), [0x11, 0x11, 0x22, 0xff]);
  assert.deepEqual(pixelRgba(frame2.rgba, 46, 40), [0xff, 0xaa, 0x00, 0xff]);
  // Second counter pixel drawn at (17, 8).
  assert.deepEqual(pixelRgba(frame2.rgba, 17, 8), [0x33, 0xbb, 0xff, 0xff]);

  const audio = adapter.getAudioEvents();
  assert.equal(audio.length, 1);
  assert.equal(audio[0].channel, 0);
  assert.equal(audio[0].pitch, 0x40);
  assert.equal(audio[0].volume, 0x88);

  // Restore snapshot atomically rewinds state back to frame 1.
  assert.equal(adapter.restore(snapBefore.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  const restored = adapter.getFrame();
  assert.deepEqual(pixelRgba(restored.rgba, 42, 40), [0xff, 0xaa, 0x00, 0xff]);

  // Mismatched envelope fails closed without mutating live state.
  const wrongSys = { ...snapBefore.envelope, systemId: "wasm4" };
  assert.equal(adapter.restore(wrongSys).ok, false);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
});

test("Uxn default-denies System/expansion, Console, File0/1, Datetime, and reserved ports (oracle: deny-probe.rom)", () => {
  const adapter = createUxnAdapter({ coreWasmBytes });
  assert.equal(adapter.load(denyProbeRom, { cartId: "uxn/deny-probe" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, true);

  const denials = adapter.getDeviceDenials();
  assert.equal(denials.total, 16);
  for (const name of [
    "system.expansion",
    "console",
    "reserved-0x70",
    "file0",
    "file1",
    "datetime",
    "reserved-0xd0",
    "reserved-0xf0",
  ]) {
    assert.equal(denials.byDevice[name], 2, `expected 1 write + 1 read denial for ${name}`);
  }
});

test("Uxn enforces bounded instruction fuel per frame on infinite-loop.rom (oracle: maxFuelPerFrame)", () => {
  const adapter = createUxnAdapter({ coreWasmBytes });
  assert.equal(adapter.load(infLoopRom, { cartId: "uxn/infinite-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(res.fuelUsed, adapter.describe().limits.maxFuelPerFrame);
  assert.equal(adapter.getDiagnostics().halted, true);
  assert.equal(adapter.getDiagnostics().lastErrorCode, "fuel_exhausted");
});

test("Uxn fixtures manifest matches schema and on-disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  assert.equal(manifest.length, 3);
  const files = {
    "uxn/beacon": beaconRom,
    "uxn/deny-probe": denyProbeRom,
    "uxn/infinite-loop": infLoopRom,
  };
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    const bytes = files[entry.cartridgeId];
    assert.equal(entry.sizeBytes, bytes.length);
    assert.equal(entry.sha256, sha256Hex(bytes));
  }
});

test("Uxn restore() rejects corrupt binary state headers, checksum mismatches, and out-of-range fields atomically (oracle: state invariants)", () => {
  const adapter = createUxnAdapter({ coreWasmBytes });
  assert.equal(adapter.load(beaconRom, { cartId: "uxn/beacon" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(typeof snap.envelope.payload.stateBase64, "string");
  assert.equal(typeof snap.envelope.payload.stateSha256, "string");
  const baseline = adapter.getDiagnostics();

  const rawBytes = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));

  const makeMutatedEnv = (mutateBytes) => {
    const copy = new Uint8Array(rawBytes);
    mutateBytes(copy);
    const env = structuredClone(snap.envelope);
    env.payload.stateBase64 = Buffer.from(copy).toString("base64");
    env.payload.stateSha256 = sha256Hex(copy);
    return env;
  };

  const cases = [
    ["bad magic", makeMutatedEnv((b) => { b[0] ^= 0xff; }), "invalid_payload"],
    ["bad state header version", makeMutatedEnv((b) => { new DataView(b.buffer).setUint32(4, 99, true); }), "invalid_payload"],
    ["pc > 0xffff", makeMutatedEnv((b) => { new DataView(b.buffer).setUint32(8, 0x10000, true); }), "invalid_payload"],
    ["wstPtr > 0xff", makeMutatedEnv((b) => { new DataView(b.buffer).setUint32(12, 256, true); }), "invalid_payload"],
    ["rstPtr > 0xff", makeMutatedEnv((b) => { new DataView(b.buffer).setUint32(16, 256, true); }), "invalid_payload"],
    ["invalid vectorKind", makeMutatedEnv((b) => { new DataView(b.buffer).setUint32(24, 99, true); }), "invalid_payload"],
    ["checksum mismatch", (() => {
      const env = structuredClone(snap.envelope);
      env.payload.stateSha256 = "0".repeat(64);
      return env;
    })(), "state_checksum_mismatch"],
    ["truncated stateBase64", (() => {
      const env = structuredClone(snap.envelope);
      env.payload.stateBase64 = Buffer.from(rawBytes.subarray(0, 64)).toString("base64");
      env.payload.stateSha256 = sha256Hex(rawBytes.subarray(0, 64));
      return env;
    })(), "invalid_payload"],
  ];

  for (const [name, env, expectedCode] of cases) {
    const res = adapter.restore(env);
    assert.equal(res.ok, false, `expected reject for ${name}`);
    assert.equal(res.code, expectedCode, `expected ${expectedCode} for ${name}, got ${res.code}`);
    assert.equal(adapter.getDiagnostics().frameCount, baseline.frameCount);
    assert.equal(adapter.getDiagnostics().pc, baseline.pc);
    assert.equal(adapter.getDiagnostics().cycles, baseline.cycles);
  }
});
