import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createGlulxAdapter,
  validateGlulxStory,
  GLULX_PREVIEW_WIDTH,
  GLULX_PREVIEW_HEIGHT,
} from "../adapters/glulx.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/glulx");
const beaconUlx = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.ulx")));
const beaconBlorb = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.gblorb")));
const badBlorb = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-blorb.gblorb")));
const infUlx = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "infinite-loop.ulx")));
const badMagic = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-magic.ulx")));
const badVersion = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-version.ulx")));
const truncated = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "truncated.ulx")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

test("Glulx adapter satisfies Contract #3 with honest turn stepMode (oracle: adapter-contract.mjs)", () => {
  const adapter = createGlulxAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "glulx");
  assert.equal(desc.profileId, "glulx-v3");
  assert.equal(desc.capabilities.display, "text-stream");
  assert.equal(desc.capabilities.stepMode, "turn");
  assert.equal(desc.cabinetRoute, "/try/system/glulx/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
});

test("Glulx validator accepts .ulx and .gblorb and rejects bad magic, bad version, truncation, and missing GLUL chunk (oracle: Glulx Spec §1.2 / Blorb)", () => {
  assert.equal(validateGlulxStory(beaconUlx).ok, true);
  assert.equal(validateGlulxStory(beaconBlorb).container, "gblorb");
  assert.equal(validateGlulxStory(badBlorb).code, "missing_glul_chunk");
  assert.equal(validateGlulxStory(badMagic).code, "bad_magic");
  assert.equal(validateGlulxStory(badVersion).code, "unsupported_version");
  assert.equal(validateGlulxStory(truncated).code, "truncated_header");
});

for (const [label, storyBytes, cartId] of [
  ["ulx", beaconUlx, "glulx/beacon-ulx"],
  ["gblorb", beaconBlorb, "glulx/beacon-gblorb"],
]) {
  test(`Glulx ${label} story executes Glk window, E0/E2 strings, state branching, denied selectors, snapshots, and exit (oracle: build_fixtures.mjs)`, () => {
    const adapter = createGlulxAdapter();
    assert.equal(adapter.load(storyBytes, { cartId }).ok, true);

    const start = adapter.runFrame();
    assert.equal(start.ok, true);
    assert.equal(adapter.isWaitingForInput(), true);
    assert.ok(adapter.getTextOutput().includes("Glulx Beacon Observatory"));
    assert.ok(adapter.getTextOutput().includes("Signal ready."));

    const frame = adapter.getFrame();
    assert.equal(frame.width, GLULX_PREVIEW_WIDTH);
    assert.equal(frame.height, GLULX_PREVIEW_HEIGHT);
    let fgPixels = 0;
    for (let i = 0; i < frame.rgba.length; i += 4) {
      if (frame.rgba[i] === 0xd1 && frame.rgba[i + 1] === 0xfa && frame.rgba[i + 2] === 0xe5) {
        fgPixels += 1;
      }
    }
    assert.ok(fgPixels > 50, `expected rendered Glulx preview pixels, got ${fgPixels}`);

    // Probe default-denied Glk file (0x60) and sound (0xf0) selectors.
    assert.equal(adapter.sendText("probe").ok, true);
    assert.equal(adapter.getGlkDenials().total, 2);
    assert.equal(adapter.getGlkDenials().bySelector["0x60"], 1);
    assert.equal(adapter.getGlkDenials().bySelector["0xf0"], 1);

    assert.equal(adapter.sendText("go").ok, true);
    assert.ok(adapter.getTextOutput().includes("Too dark"));

    const snap = adapter.snapshot();
    assert.equal(snap.ok, true);

    assert.equal(adapter.sendText("take").ok, true);
    assert.ok(adapter.getTextOutput().includes("Taken: lantern."));

    assert.equal(adapter.sendText("look").ok, true);
    assert.ok(adapter.getTextOutput().includes("You carry the lit lantern."));

    assert.equal(adapter.sendText("go").ok, true);
    assert.ok(adapter.getTextOutput().includes("sweep the beacon"));

    assert.equal(adapter.sendText("quit").ok, true);
    assert.ok(adapter.getTextOutput().includes("Goodbye."));
    assert.equal(adapter.getDiagnostics().halted, true);

    // Mismatched restore fails atomically.
    assert.equal(adapter.restore({ ...snap.envelope, systemId: "zmachine" }).ok, false);
    assert.equal(adapter.getDiagnostics().halted, true);

    // Valid restore rewinds before "take".
    assert.equal(adapter.restore(snap.envelope).ok, true);
    assert.equal(adapter.isWaitingForInput(), true);
    assert.equal(adapter.sendText("go").ok, true);
    assert.equal(adapter.getTextOutput().split("Too dark").length - 1, 2);
  });
}

test("Glulx enforces bounded turn fuel on infinite-loop.ulx (oracle: maxFuelPerFrame)", () => {
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(infUlx, { cartId: "glulx/infinite-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Glulx manifest validates against schema and disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  assert.equal(manifest.length, 2);
  const files = {
    "glulx/beacon-ulx": beaconUlx,
    "glulx/beacon-gblorb": beaconBlorb,
  };
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    assert.equal(entry.sizeBytes, files[entry.cartridgeId].length);
    assert.equal(entry.sha256, sha256Hex(files[entry.cartridgeId]));
  }
});
