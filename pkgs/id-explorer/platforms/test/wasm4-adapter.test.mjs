import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { createWasm4Adapter, validateWasm4Binary } from "../adapters/wasm4.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/wasm4");
const beaconBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.wasm")));
const counterBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "counter-save.wasm")));
const badImportBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));
const oversizedMemBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "oversized-mem.wasm")));
const startSectionBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "start-section.wasm")));
const guestMemBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "guest-mem.wasm")));

function pixelRgb(rgba, x, y) {
  const idx = (y * 160 + x) * 4;
  return [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
}

test("pure-JS sha256Hex matches node:crypto oracle across empty, boundary, and fixture inputs (oracle: FIPS 180-4 / node:crypto)", () => {
  for (const input of [
    "",
    "abc",
    "a".repeat(55),
    "a".repeat(56),
    "a".repeat(64),
    beaconBytes,
    counterBytes,
  ]) {
    const expected = crypto.createHash("sha256").update(input).digest("hex");
    assert.equal(sha256Hex(input), expected);
  }
});

test("WASM-4 adapter satisfies Contract #3 and emits privacy-safe diagnostics (oracle: adapter-contract.mjs)", () => {
  const adapter = createWasm4Adapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "wasm4");
  assert.equal(desc.capabilities.stepMode, "frame");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.executionTier, "browser-wasm-sync");

  // Privacy guard: unexpected sensitive keys must fail validateDiagnostics().
  assert.equal(validateDiagnostics({ ...diag, romBytes: "0061736d" }).ok, false);
  assert.equal(validateDiagnostics({ ...diag, username: "alice" }).ok, false);
  assert.equal(validateDiagnostics({ ...diag, trace: "beacon:start" }).ok, false);
});

test("beacon.wasm renders primitives/text, responds to GAMEPAD1, emits tone, and logs trace (oracle: beacon.zig coordinates & PALETTE)", () => {
  const adapter = createWasm4Adapter();
  const loadRes = adapter.load(beaconBytes, { cartId: "wasm4/beacon" });
  assert.equal(loadRes.ok, true);
  assert.deepEqual(adapter.getTraceEntries(), ["beacon:start"]);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  assert.equal(f1.frameDirty, true);

  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 160);
  assert.equal(frame1.height, 160);
  assert.equal(frame1.rgba.length, 160 * 160 * 4);

  // Background color is PALETTE[0] = 0x101820.
  assert.deepEqual(pixelRgb(frame1.rgba, 0, 0), [0x10, 0x18, 0x20, 255]);
  // Marker rect starts at (40, 50) 8x8 with DRAW_COLORS=0x0043 -> fill color 3 (PALETTE[2]=0xfbbf24), stroke color 4 (PALETTE[3]=0xf8fafc).
  assert.deepEqual(pixelRgb(frame1.rgba, 40, 50), [0xf8, 0xfa, 0xfc, 255]);
  assert.deepEqual(pixelRgb(frame1.rgba, 42, 52), [0xfb, 0xbf, 0x24, 255]);

  // Text "BEACON" drawn at (12, 8) must illuminate non-background pixels in y=8..15.
  let litTextPixels = 0;
  for (let y = 8; y < 16; y++) {
    for (let x = 12; x < 60; x++) {
      const [r, g, b] = pixelRgb(frame1.rgba, x, y);
      if (r === 0xf8 && g === 0xfa && b === 0xfc) litTextPixels += 1;
    }
  }
  assert.ok(litTextPixels > 20, `expected rendered text pixels, got ${litTextPixels}`);

  // Press RIGHT + DOWN + BUTTON_1 (z): marker moves by (+2, +2), tone emitted, trace appended.
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("ArrowDown"), true);
  assert.equal(adapter.keyDown("z"), true);
  adapter.runFrame();
  const frame2 = adapter.getFrame();

  // At old top-left (40, 50) marker moved away -> back to background.
  assert.deepEqual(pixelRgb(frame2.rgba, 40, 50), [0x10, 0x18, 0x20, 255]);
  // New top-left is (42, 52) stroke, (44, 54) fill.
  assert.deepEqual(pixelRgb(frame2.rgba, 42, 52), [0xf8, 0xfa, 0xfc, 255]);
  assert.deepEqual(pixelRgb(frame2.rgba, 44, 54), [0xfb, 0xbf, 0x24, 255]);

  const audio = adapter.getAudioEvents();
  assert.equal(audio.length, 1);
  assert.equal(audio[0].freq1, 440);
  assert.equal(audio[0].freq2, 660);
  assert.equal(audio[0].volume, 60);
  assert.ok(adapter.getTraceEntries().includes("beacon:ping"));

  // Pause/resume/step semantics (honest frame step).
  adapter.pause();
  const pausedRun = adapter.runFrame();
  assert.equal(pausedRun.ran, false);
  assert.equal(pausedRun.frameCount, 2);
  const stepped = adapter.step();
  assert.equal(stepped.ran, true);
  assert.equal(stepped.frameCount, 3);
  adapter.resume();
  assert.equal(adapter.runFrame().frameCount, 4);

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.memoryBytes, 65536);
  assert.equal(diag.frameCount, 4);
});

test("counter-save.wasm persists diskw/diskr across resetSameRom, renders 1bpp blit sprite, and isolates snapshots (oracle: counter-save.zig)", () => {
  const adapter = createWasm4Adapter();
  assert.equal(adapter.load(counterBytes, { cartId: "wasm4/counter-save" }).ok, true);

  // Increment 3 times via rising edges of BUTTON_1.
  for (let i = 0; i < 3; i++) {
    adapter.keyDown("z");
    adapter.runFrame();
    adapter.keyUp("z");
    adapter.runFrame();
  }
  assert.equal(adapter.getDiskBuffer()[0], 3);

  // Verify 1bpp diamond sprite drawn at x=12+3=15, y=70 (center row y=73 has PALETTE[3]=0xe2e8f0).
  const frame = adapter.getFrame();
  assert.deepEqual(pixelRgb(frame.rgba, 15, 73), [0xe2, 0xe8, 0xf0, 255]);
  // Corner (15, 70) of diamond is transparent -> background 0x0b1021.
  assert.deepEqual(pixelRgb(frame.rgba, 15, 70), [0x0b, 0x10, 0x21, 255]);

  // Snapshot before reset.
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  // Reset same ROM preserves disk save (console battery-backed RAM semantics).
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getDiskBuffer()[0], 3);
  assert.equal(adapter.getDiagnostics().frameCount, 0);

  // Snapshot restore into a different cart (beacon) MUST fail without corrupting beacon!
  const beaconAdapter = createWasm4Adapter();
  assert.equal(beaconAdapter.load(beaconBytes, { cartId: "wasm4/beacon" }).ok, true);
  beaconAdapter.runFrame();
  const wrongRestore = beaconAdapter.restore(snap.envelope);
  assert.equal(wrongRestore.ok, false);
  assert.equal(wrongRestore.code, "digest_mismatch");
  assert.equal(beaconAdapter.getDiagnostics().frameCount, 1);
  assert.equal(beaconAdapter.getDiskBuffer()[0], 0);

  // Eject clears memory and disk cleanly.
  adapter.eject();
  assert.equal(adapter.getDiagnostics().loaded, false);
  assert.equal(adapter.getDiagnostics().memoryBytes, 0);
  assert.equal(adapter.getDiskBuffer()[0], 0);
});

test("negative fixtures fail closed at validate() before instantiation (oracle: pre-compile binary validator)", () => {
  const badImp = validateWasm4Binary(badImportBytes);
  assert.equal(badImp.ok, false);
  assert.equal(badImp.code, "disallowed_import");

  const oversized = validateWasm4Binary(oversizedMemBytes);
  assert.equal(oversized.ok, false);
  assert.equal(oversized.code, "oversized_memory");

  const startSec = validateWasm4Binary(startSectionBytes);
  assert.equal(startSec.ok, false);
  assert.equal(startSec.code, "start_section_forbidden");

  const guestMem = validateWasm4Binary(guestMemBytes);
  assert.equal(guestMem.ok, false);
  assert.equal(guestMem.code, "guest_memory_forbidden");

  assert.equal(validateWasm4Binary(new Uint8Array([1, 2, 3])).code, "truncated_header");
  assert.equal(
    validateWasm4Binary(new Uint8Array([0, 0, 0, 0, 1, 0, 0, 0])).code,
    "bad_magic"
  );
  assert.equal(
    validateWasm4Binary(new Uint8Array(65537)).code,
    "rom_too_large"
  );

  // Ensure load() refuses bad fixtures too and never flips loaded=true.
  const adapter = createWasm4Adapter();
  assert.equal(adapter.load(badImportBytes).ok, false);
  assert.equal(adapter.getDiagnostics().loaded, false);
});
