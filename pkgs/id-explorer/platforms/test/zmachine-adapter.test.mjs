import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createZmachineAdapter,
  validateZmachineStory,
  ZM_PREVIEW_WIDTH,
  ZM_PREVIEW_HEIGHT,
} from "../adapters/zmachine.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/zmachine");
const beaconZ3 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.z3")));
const beaconZ5 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.z5")));
const infZ3 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "infinite-loop.z3")));
const unsupportedV6 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "unsupported-v6.z6")));
const truncatedZ3 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "truncated.z3")));
const badBoundsZ5 = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-bounds.z5")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

test("Z-machine adapter satisfies Contract #3 with honest turn stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = createZmachineAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "zmachine");
  assert.equal(desc.profileId, "zmachine-v3-v5-v8");
  assert.equal(desc.capabilities.display, "text-stream");
  assert.equal(desc.capabilities.stepMode, "turn");
  assert.equal(desc.cabinetRoute, "/try/system/zmachine/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
});

test("Z-machine header validator accepts v3/v5/v8 and rejects unsupported versions, truncation, and bad bounds (oracle: Z-Machine Spec 1.1 §11)", () => {
  assert.equal(validateZmachineStory(beaconZ3).ok, true);
  assert.equal(validateZmachineStory(beaconZ5).ok, true);
  assert.equal(validateZmachineStory(unsupportedV6).code, "unsupported_version");
  for (const badVer of [1, 2, 4, 6, 7, 9]) {
    const mutated = new Uint8Array(beaconZ5);
    mutated[0] = badVer;
    assert.equal(validateZmachineStory(mutated).code, "unsupported_version", `expected reject for v${badVer}`);
  }
  const fakeV8 = new Uint8Array(beaconZ5);
  fakeV8[0] = 8;
  assert.equal(validateZmachineStory(fakeV8).ok, true);
  assert.equal(validateZmachineStory(truncatedZ3).code, "truncated_header");
  assert.equal(validateZmachineStory(badBoundsZ5).code, "invalid_bounds");
});

for (const [label, storyBytes, cartId] of [
  ["v3", beaconZ3, "zmachine/beacon-z3"],
  ["v5", beaconZ5, "zmachine/beacon-z5"],
]) {
  test(`Z-machine ${label} story plays full interactive session (look, go, take, go, quit) and snapshots cleanly (oracle: build_fixtures.mjs)`, () => {
    const adapter = createZmachineAdapter();
    const loadRes = adapter.load(storyBytes, { cartId });
    assert.equal(loadRes.ok, true);

    const start = adapter.runFrame();
    assert.equal(start.ok, true);
    assert.equal(adapter.isWaitingForInput(), true);
    assert.ok(adapter.getTextOutput().includes(`Beacon Station (${label})`));
    assert.ok(adapter.getTextOutput().includes("brass lantern"));

    // Preview RGBA buffer must render non-background glyphs.
    const frame = adapter.getFrame();
    assert.equal(frame.width, ZM_PREVIEW_WIDTH);
    assert.equal(frame.height, ZM_PREVIEW_HEIGHT);
    let fgPixels = 0;
    for (let i = 0; i < frame.rgba.length; i += 4) {
      if (frame.rgba[i] === 0xe2 && frame.rgba[i + 1] === 0xe8 && frame.rgba[i + 2] === 0xf0) {
        fgPixels += 1;
      }
    }
    assert.ok(fgPixels > 50, `expected rendered text preview pixels, got ${fgPixels}`);

    // Before taking lantern, "go" warns it's too dark.
    assert.equal(adapter.sendText("go").ok, true);
    assert.ok(adapter.getTextOutput().includes("too dark"));

    // Save snapshot BEFORE taking lantern.
    const snap = adapter.snapshot();
    assert.equal(snap.ok, true);

    assert.equal(adapter.sendText("take").ok, true);
    assert.ok(adapter.getTextOutput().includes("Taken: brass lantern."));

    assert.equal(adapter.sendText("look").ok, true);
    assert.ok(adapter.getTextOutput().includes("You are holding the brass lantern."));

    assert.equal(adapter.sendText("go").ok, true);
    assert.ok(adapter.getTextOutput().includes("light the beacon"));

    assert.equal(adapter.sendText("quit").ok, true);
    assert.ok(adapter.getTextOutput().includes("Goodbye."));
    assert.equal(adapter.getDiagnostics().halted, true);

    // Atomic refusal on mismatched systemId.
    assert.equal(adapter.restore({ ...snap.envelope, systemId: "glulx" }).ok, false);
    assert.equal(adapter.getDiagnostics().halted, true);

    // Valid restore rewinds before "take", so "go" warns again.
    assert.equal(adapter.restore(snap.envelope).ok, true);
    assert.equal(adapter.isWaitingForInput(), true);
    assert.equal(adapter.getDiagnostics().halted, false);
    assert.deepEqual(adapter.getInputHistory(), ["go"]);
    assert.equal(adapter.sendText("go").ok, true);
    assert.equal(adapter.getTextOutput().split("too dark").length - 1, 2);
  });
}

test("Z-machine enforces bounded turn fuel on infinite-loop.z3 (oracle: maxFuelPerFrame)", () => {
  const adapter = createZmachineAdapter();
  assert.equal(adapter.load(infZ3, { cartId: "zmachine/infinite-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Z-machine manifest validates against schema and disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  assert.equal(manifest.length, 2);
  const files = {
    "zmachine/beacon-z3": beaconZ3,
    "zmachine/beacon-z5": beaconZ5,
  };
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    assert.equal(entry.sizeBytes, files[entry.cartridgeId].length);
    assert.equal(entry.sha256, sha256Hex(files[entry.cartridgeId]));
  }
});
