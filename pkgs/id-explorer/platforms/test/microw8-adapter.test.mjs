import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createMicrow8Adapter,
  validateMicrow8Binary,
  MW8_WIDTH,
  MW8_HEIGHT,
  MW8_BUTTON,
  MW8_MAX_ROM_BYTES,
} from "../adapters/microw8.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/microw8");
const beaconWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.wasm")));
const beaconUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.uw8")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));
const bombUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bomb.uw8")));
const badMagicUw8 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-magic.uw8")));
const oversizedMemWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "oversized-mem.wasm")));
const startSectionWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "start-section.wasm")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

function pixelRgba(rgba, x, y) {
  const i = (y * MW8_WIDTH + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

test("MicroW8 adapter satisfies Contract #3 with honest frame stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = createMicrow8Adapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "microw8");
  assert.equal(desc.profileId, "microw8-v1");
  assert.equal(desc.capabilities.stepMode, "frame");
  assert.equal(desc.cabinetRoute, "/try/system/microw8/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.executionTier, "browser-wasm-sync");
});

test("MicroW8 validator enforces anti-bomb guards, import allowlist, memory cap, and start-section ban (oracle: negative fixtures)", () => {
  assert.equal(validateMicrow8Binary(beaconWasm).ok, true);
  assert.equal(validateMicrow8Binary(beaconUw8).format, "uw8");
  assert.equal(validateMicrow8Binary(badImportWasm).code, "disallowed_import");
  assert.equal(validateMicrow8Binary(bombUw8).code, "decompression_bomb");
  assert.equal(validateMicrow8Binary(badMagicUw8).code, "bad_magic");
  assert.equal(validateMicrow8Binary(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateMicrow8Binary(startSectionWasm).code, "start_section_forbidden");
  assert.equal(validateMicrow8Binary(new Uint8Array(MW8_MAX_ROM_BYTES + 1)).code, "rom_too_large");

  // Compressed mode 1 within ratio must still fail closed as unsupported_compression.
  const payload = new Uint8Array(100);
  const compHdr = new Uint8Array(12 + payload.length);
  const dv = new DataView(compHdr.buffer);
  compHdr.set([0x55, 0x57, 0x38, 0x00], 0);
  dv.setUint32(4, 200, true);
  compHdr[8] = 1;
  assert.equal(validateMicrow8Binary(compHdr).code, "unsupported_compression");

  // Declared uncompressed size > maxRomBytes fails closed as oversized_rom.
  const overHdr = new Uint8Array(24);
  const ov = new DataView(overHdr.buffer);
  overHdr.set([0x55, 0x57, 0x38, 0x00], 0);
  ov.setUint32(4, MW8_MAX_ROM_BYTES + 1, true);
  overHdr[8] = 0;
  assert.equal(validateMicrow8Binary(overHdr).code, "oversized_rom");
});

for (const [label, romBytes, cartId] of [
  ["wasm", beaconWasm, "microw8/beacon-wasm"],
  ["uw8", beaconUw8, "microw8/beacon-uw8"],
]) {
  test(`MicroW8 ${label} beacon renders 320x240 8bpp palette, tracks BUTTONS & MOUSE, and snapshots atomically (oracle: beacon.zig)`, () => {
    const adapter = createMicrow8Adapter();
    assert.equal(adapter.load(romBytes, { cartId }).ok, true);

    const f1 = adapter.runFrame();
    assert.equal(f1.ok, true);
    assert.equal(f1.frameCount, 1);
    assert.equal(f1.frameDirty, true);

    const frame1 = adapter.getFrame();
    assert.equal(frame1.width, MW8_WIDTH);
    assert.equal(frame1.height, MW8_HEIGHT);
    assert.equal(frame1.rgba.length, MW8_WIDTH * MW8_HEIGHT * 4);

    // Background color 0 = #0f172a at (5, 5); initial mouse cursor at (0, 0) is color 4 = #22c55e.
    assert.deepEqual(pixelRgba(frame1.rgba, 5, 5), [0x0f, 0x17, 0x2a, 255]);
    assert.deepEqual(pixelRgba(frame1.rgba, 0, 0), [0x22, 0xc5, 0x5e, 255]);
    // Horizon line @ y=180 color 3 = #38bdf8.
    assert.deepEqual(pixelRgba(frame1.rgba, 10, 180), [0x38, 0xbd, 0xf8, 255]);
    // Marker center @ (120, 100) color 1 = #e2fafc.
    assert.deepEqual(pixelRgba(frame1.rgba, 120, 100), [0xe2, 0xfa, 0xfc, 255]);
    // Marker ring @ (128, 100) color 2 = #f59e0b.
    assert.deepEqual(pixelRgba(frame1.rgba, 128, 100), [0xf5, 0x9e, 0x0b, 255]);

    const snap = adapter.snapshot();
    assert.equal(snap.ok, true);

    // Move RIGHT + DOWN and place mouse pixel at (200, 50).
    adapter.setInput({ buttons: MW8_BUTTON.RIGHT | MW8_BUTTON.DOWN, mouseX: 200, mouseY: 50 });
    adapter.runFrame();
    const frame2 = adapter.getFrame();
    // Marker moved to (124, 104).
    assert.deepEqual(pixelRgba(frame2.rgba, 124, 104), [0xe2, 0xfa, 0xfc, 255]);
    // Mouse pixel @ (200, 50) color 4 = #22c55e.
    assert.deepEqual(pixelRgba(frame2.rgba, 200, 50), [0x22, 0xc5, 0x5e, 255]);

    // Mismatched restore fails atomically.
    assert.equal(adapter.restore({ ...snap.envelope, systemId: "wasm4" }).ok, false);
    assert.equal(adapter.getDiagnostics().frameCount, 2);

    // Valid restore rewinds frameCount and mouse/marker state.
    assert.equal(adapter.restore(snap.envelope).ok, true);
    assert.equal(adapter.getDiagnostics().frameCount, 1);
    const restored = adapter.getFrame();
    assert.deepEqual(pixelRgba(restored.rgba, 120, 100), [0xe2, 0xfa, 0xfc, 255]);
    assert.deepEqual(pixelRgba(restored.rgba, 200, 50), [0x0f, 0x17, 0x2a, 255]);
  });
}

test("MicroW8 manifest validates against schema and disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  assert.equal(manifest.length, 2);
  const files = {
    "microw8/beacon-wasm": beaconWasm,
    "microw8/beacon-uw8": beaconUw8,
  };
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    assert.equal(entry.sizeBytes, files[entry.cartridgeId].length);
    assert.equal(entry.sha256, sha256Hex(files[entry.cartridgeId]));
  }
});
