import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createMakeCodeArcadeAdapter,
  parseArcadeBundle,
  ARCADE_WIDTH,
  ARCADE_HEIGHT,
  ARCADE_BUTTON,
  ARCADE_MAX_BYTES,
  MAKECODE_ARCADE_SYSTEM_DESCRIPTOR,
} from "../adapters/makecode-arcade.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const adapterPath = path.resolve(here, "../adapters/makecode-arcade.mjs");
const fixturesDir = path.resolve(here, "../fixtures/makecode-arcade");
const readFx = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));

const spriteDash = readFx("sprite_dash.mkcd");
const protoPollution = readFx("proto-pollution.mkcd");
const networkUrl = readFx("network-url.mkcd");
const deepNested = readFx("deep-nested.mkcd");
const hugeSprite = readFx("huge-sprite.mkcd");
const infLoop = readFx("infinite-loop.mkcd");
const badSchema = readFx("bad-schema.mkcd");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

test("Arcade Block Simulator adapter satisfies Contract #3 with neutral non-affiliated naming (oracle: adapter-contract.mjs)", () => {
  const adapter = createMakeCodeArcadeAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "makecode-arcade");
  assert.equal(desc.profileId, "pxt-arcade-subset-v1");
  assert.equal(desc.runtimeId, "arcade-sim-cleanroom");
  assert.equal(desc.capabilities.stepMode, "frame");
  assert.equal(desc.cabinetRoute, "/try/system/makecode-arcade/");
  assert.equal(desc.displayName, "Arcade Block Simulator (compatible subset)");
  assert.equal(/microsoft/i.test(desc.displayName), false);

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
  assert.equal(Object.isFrozen(MAKECODE_ARCADE_SYSTEM_DESCRIPTOR), true);
});

test("Arcade adapter contains zero forbidden host/eval/wall-clock APIs (oracle: sandbox policy)", () => {
  const src = fs
    .readFileSync(adapterPath, "utf8")
    .replace(/^\s*\/\/.*$/gm, "")
    .replace(/const FORBIDDEN_TOKEN_RE = .*;/, "");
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
    assert.equal(pat.test(src), false, `unexpected forbidden pattern ${pat} in makecode-arcade.mjs`);
  }
});

test("parseArcadeBundle rejects proto pollution, embedded URLs, nesting bombs, oversized sprites, bad schema, and oversized payloads (oracle: offline bundle policy)", () => {
  assert.equal(parseArcadeBundle(spriteDash).ok, true);
  assert.equal(parseArcadeBundle(protoPollution).code, "forbidden_key");
  assert.equal(parseArcadeBundle(networkUrl).code, "forbidden_url");
  assert.equal(parseArcadeBundle(deepNested).code, "json_too_deep");
  assert.equal(parseArcadeBundle(hugeSprite).code, "sprite_too_large");
  assert.equal(parseArcadeBundle(badSchema).code, "schema_mismatch");
  assert.equal(parseArcadeBundle(new Uint8Array(ARCADE_MAX_BYTES + 1)).code, "bundle_too_large");
  assert.equal(parseArcadeBundle(new Uint8Array(0)).code, "empty_bundle");
});

test("sprite_dash.mkcd renders 160x120 sprites, handles controller movement, scores on collision, emits muted tone, and snapshots cleanly (oracle: sprite_dash.mkcd)", () => {
  const adapter = createMakeCodeArcadeAdapter();
  const mutableCopy = new Uint8Array(spriteDash);
  assert.equal(adapter.load(mutableCopy, { cartId: "makecode-arcade/sprite-dash" }).ok, true);
  mutableCopy.fill(0);

  // Atomic load failure preserves active cart.
  assert.equal(adapter.load(protoPollution).ok, false);
  assert.equal(adapter.getDiagnostics().loaded, true);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);

  const frame = adapter.getFrame();
  assert.equal(frame.width, ARCADE_WIDTH);
  assert.equal(frame.height, ARCADE_HEIGHT);
  assert.equal(frame.rgba.length, ARCADE_WIDTH * ARCADE_HEIGHT * 4);
  // Blue background color 8 = [0x00, 0x3f, 0xad, 0xff] at interior empty cell (10, 10).
  const idx = (10 * ARCADE_WIDTH + 10) * 4;
  assert.deepEqual([frame.rgba[idx], frame.rgba[idx + 1], frame.rgba[idx + 2], frame.rgba[idx + 3]], [0x00, 0x3f, 0xad, 0xff]);

  // Pause guard.
  adapter.pause();
  assert.equal(adapter.runFrame().paused, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  adapter.resume();

  // Save snapshot before moving right into coin.
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  // Move right twice to strictly overlap coin (starts at x=20 w=8 -> x=24 touches 32 -> x=28 overlaps coin at x=32).
  adapter.setInput({ buttons: ARCADE_BUTTON.RIGHT });
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getGameState().score >= 10, true);
  assert.equal(adapter.getAudioEvents().length >= 1, true);
  assert.equal(adapter.getAudioEvents()[0].freq, 523);

  // Restore rewinds cleanly.
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // Reject mismatched envelopes without mutating state.
  assert.equal(adapter.restore({ ...snap.envelope, systemId: "zzt" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, profileId: "other" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, sha256: "a".repeat(64) }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 42 }).ok, false);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // resetSameRom reloads cleanly.
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
});

test("Arcade adapter halts cleanly on infinite while(true) loop (oracle: fuel_exhausted guard)", () => {
  const adapter = createMakeCodeArcadeAdapter();
  assert.equal(adapter.load(infLoop, { cartId: "makecode-arcade/infinite-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Arcade fixtures manifest matches schema and on-disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  const map = {
    "makecode-arcade/sprite-dash": spriteDash,
    "makecode-arcade/proto-pollution": protoPollution,
    "makecode-arcade/network-url": networkUrl,
    "makecode-arcade/deep-nested": deepNested,
    "makecode-arcade/huge-sprite": hugeSprite,
    "makecode-arcade/infinite-loop": infLoop,
    "makecode-arcade/bad-schema": badSchema,
  };
  assert.equal(manifest.length, 7);
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    const bytes = map[entry.cartridgeId];
    assert.equal(entry.sizeBytes, bytes.length);
    assert.equal(entry.sha256, sha256Hex(bytes));
  }
});
