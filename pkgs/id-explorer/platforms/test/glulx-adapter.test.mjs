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

// Minimal clean-room Glulx story builder for targeted regression tests.
function buildMiniUlx(codeBytes, { startFunc = 0x100, endMem = 0x400, ramStart = 0x200, stackSize = 0x400 } = {}) {
  const bytes = new Uint8Array(endMem);
  const view = new DataView(bytes.buffer);
  bytes.set([0x47, 0x6c, 0x75, 0x6c], 0); // "Glul"
  view.setUint32(4, 0x00030103, false);
  view.setUint32(8, ramStart, false);
  view.setUint32(12, endMem, false);
  view.setUint32(16, endMem, false);
  view.setUint32(20, stackSize, false);
  view.setUint32(24, startFunc, false);
  bytes.set(codeBytes, startFunc);
  return bytes;
}

test("Glulx traps cleanly on unbounded argc in call (0x30) and glk (0x130) (oracle: GLULX_MAX_ARGC=256)", () => {
  // call 0x100, 0x0fffffff, discard
  const callCode = [0xc1, 0, 0, 0x30, 0x33, 0x00, 0x00, 0x00, 0x01, 0x00, 0x0f, 0xff, 0xff, 0xff];
  const a1 = createGlulxAdapter();
  assert.equal(a1.load(buildMiniUlx(callCode)).ok, true);
  const r1 = a1.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "invalid_argc");

  // glk 0x0001, 0x0fffffff, discard
  const glkCode = [0xc1, 0, 0, 0x81, 0x30, 0x33, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0f, 0xff, 0xff, 0xff];
  const a2 = createGlulxAdapter();
  assert.equal(a2.load(buildMiniUlx(glkCode)).ok, true);
  const r2 = a2.runFrame();
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "invalid_argc");
});

test("Glulx load() is atomic when STARTFUNC is malformed or locals are unterminated (oracle: atomic load)", () => {
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const priorText = adapter.getTextOutput();
  const priorHash = adapter.getDiagnostics().guestHash;

  // Invalid function type byte 0x00.
  const badType = buildMiniUlx([0x00, 0x00, 0x00]);
  const r1 = adapter.load(badType);
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "invalid_function_type");
  assert.equal(adapter.getDiagnostics().guestHash, priorHash);
  assert.equal(adapter.getTextOutput(), priorText);

  // Unterminated locals list (0x04, 0x01 repeated to EOF without 0x00, 0x00).
  const unterminated = buildMiniUlx([0xc1, 4, 1], { endMem: 0x200 });
  for (let i = 0x101; i < 0x200; i += 2) {
    unterminated[i] = 4;
    if (i + 1 < 0x200) unterminated[i + 1] = 1;
  }
  const r2 = adapter.load(unterminated);
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "unterminated_locals");
  assert.equal(adapter.getDiagnostics().guestHash, priorHash);
  assert.equal(adapter.getTextOutput(), priorText);
});

test("Glulx implements spec-accurate Glk selectors 0x002c, 0x0047, 0x0048 (oracle: Glk API spec)", () => {
  const code = [
    0xc1, 4, 2, 0, 0, // 2 u32 locals: off 0, off 4
    // push 42; glk 0x002c (window_get_stream), 1 -> local 0
    0x40, 0x81, 42,
    0x81, 0x30, 0x11, 0x09, 0x2c, 1, 0,
    // push 77; glk 0x0047 (stream_set_current), 1 -> discard
    0x40, 0x81, 77,
    0x81, 0x30, 0x11, 0x00, 0x47, 1,
    // glk 0x0048 (stream_get_current), 0 (mode 0 -> no operand byte) -> local 4
    0x81, 0x30, 0x01, 0x09, 0x48, 4,
    // streamnum local 0; streamchar ','; streamnum local 4; quit
    0x71, 0x09, 0,
    0x70, 0x01, 44,
    0x71, 0x09, 4,
    0x81, 0x20,
  ];
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(buildMiniUlx(code)).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getTextOutput(), "42,77");
});

test("Glulx restore() rejects 0-byte mem and invalid sp/fp atomically, and sendText caps inputHistory at 1024 chars (oracle: bounds)", () => {
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const priorPc = adapter.getDiagnostics().pc;

  // 0-byte mem.
  const emptyMem = structuredClone(snap.envelope);
  emptyMem.payload.memBase64 = "";
  assert.equal(adapter.restore(emptyMem).code, "invalid_payload_size");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Invalid sp > stack size.
  const badSp = structuredClone(snap.envelope);
  badSp.payload.sp = 0x100000;
  assert.equal(adapter.restore(badSp).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Invalid fp > localsPos.
  const badFp = structuredClone(snap.envelope);
  badFp.payload.fp = badFp.payload.localsPos + 4;
  assert.equal(adapter.restore(badFp).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Negative frameCount.
  const badFc = structuredClone(snap.envelope);
  badFc.payload.frameCount = -1;
  assert.equal(adapter.restore(badFc).code, "invalid_payload");

  // Paused sendText fails closed.
  adapter.pause();
  assert.equal(adapter.sendText("look").code, "paused");
  adapter.resume();

  // Overlong line capped to 1024 chars in inputHistory.
  const longLine = "a".repeat(3000);
  assert.equal(adapter.sendText(longLine).ok, true);
  assert.equal(adapter.getInputHistory()[0].length, 1024);
});

