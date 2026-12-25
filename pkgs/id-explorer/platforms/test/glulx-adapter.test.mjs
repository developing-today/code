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

test("Glulx executes 3-level nested function calls preserving caller locals and eval stack (oracle: Glulx Spec §1.6)", () => {
  // main @ 0x100: local 0 = 100, push 99, callfii addScaled(7, 5) -> local 4,
  //               print local 4, ',', local 0, ',', pop; quit.
  // addScaled(a, b) @ 0x180: push b, callfi double(a) -> push, add pop, pop -> local 8, return local 8.
  // double(x) @ 0x1c0: mul local 0, 2 -> local 0, return local 0.
  const story = buildMiniUlx(
    [
      0xc1, 4, 2, 0, 0, // 2 u32 locals: off 0, off 4
      0x40, 0x91, 100, 0, // copy 100 -> local 0
      0x40, 0x81, 99, // copy 99 -> push
      0x81, 0x62, 0x12, 0x91, 0x01, 0x80, 7, 5, 4, // callfii 0x180, 7, 5 -> local 4
      0x71, 0x09, 4, // streamnum local 4 (19)
      0x70, 0x01, 44, // streamchar ','
      0x71, 0x09, 0, // streamnum local 0 (100)
      0x70, 0x01, 44, // streamchar ','
      0x71, 0x08, // streamnum pop (99)
      0x81, 0x20, // quit
    ],
    { startFunc: 0x100 },
  );
  story.set(
    [
      0xc1, 4, 3, 0, 0, // 3 u32 locals: off 0 (a), off 4 (b), off 8 (res)
      0x40, 0x89, 4, // copy local 4 (b=5) -> push
      0x81, 0x61, 0x92, 0x08, 0x01, 0xc0, 0, // callfi 0x1c0, local 0 (a=7) -> push (14)
      0x10, 0x88, 0x09, 8, // add pop, pop -> local 8 (14 + 5 = 19)
      0x31, 0x09, 8, // return local 8
    ],
    0x180,
  );
  story.set(
    [
      0xc1, 4, 1, 0, 0, // 1 u32 local: off 0 (x)
      0x12, 0x19, 0x09, 0, 2, 0, // mul local 0, 2 -> local 0 (clobbers callee local 0)
      0x31, 0x09, 0, // return local 0
    ],
    0x1c0,
  );

  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(story, { cartId: "glulx/nested-calls" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, true);
  assert.equal(adapter.getTextOutput(), "19,100,99");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Glulx restore() rejects unaligned fp/localsPos/va, shallow fp at callDepth>=2, and >64 windows atomically (oracle: frame invariants)", () => {
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const priorPc = adapter.getDiagnostics().pc;

  // Unaligned fp=1, localsPos=9, va=12.
  const unaligned = structuredClone(snap.envelope);
  unaligned.payload.fp = 1;
  unaligned.payload.localsPos = 9;
  unaligned.payload.va = 12;
  unaligned.payload.sp = Math.max(unaligned.payload.sp, 16);
  assert.equal(adapter.restore(unaligned).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Unaligned localsPos only.
  const badLocals = structuredClone(snap.envelope);
  badLocals.payload.localsPos = badLocals.payload.fp + 2;
  badLocals.payload.va = badLocals.payload.localsPos + 2;
  badLocals.payload.sp = Math.max(badLocals.payload.sp, badLocals.payload.va);
  assert.equal(adapter.restore(badLocals).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Unaligned va only.
  const badVa = structuredClone(snap.envelope);
  badVa.payload.va = badVa.payload.localsPos + 2;
  badVa.payload.sp = Math.max(badVa.payload.sp, badVa.payload.va + 2);
  assert.equal(adapter.restore(badVa).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // callDepth: 2 with fp: 0 (no space for 16-byte call stub).
  const badDepthFp = structuredClone(snap.envelope);
  badDepthFp.payload.callDepth = 2;
  badDepthFp.payload.fp = 0;
  assert.equal(adapter.restore(badDepthFp).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Too many windows (> 64).
  const tooManyWins = structuredClone(snap.envelope);
  tooManyWins.payload.windows = Array.from({ length: 65 }, (_, i) => i + 1);
  assert.equal(adapter.restore(tooManyWins).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);
});

test("Glulx sendText() caps textOutput echo as well as inputHistory on 20 KB input (oracle: GLULX_MAX_INPUT_LINE_CHARS=1024)", () => {
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const beforeLen = adapter.getTextOutput().length;

  const res = adapter.sendText("x".repeat(20_000));
  assert.equal(res.ok, true);
  assert.equal(adapter.getInputHistory()[0].length, 1024);

  const appended = adapter.getTextOutput().slice(beforeLen);
  assert.ok(appended.startsWith("x".repeat(1024) + "\n"), "expected echo capped to 1024 chars plus newline");
  assert.ok(!appended.includes("x".repeat(1025)), "expected no >1024-char echo in textOutput");
});

test("Glulx glk_window_open caps at 64 windows so 65th-70th return 0 and snapshot/restore round-trips (oracle: GLULX_MAX_WINDOWS=64)", () => {
  const code = [
    0xc1, 4, 1, 0, 0, // 1 u32 local: off 0 (loop counter, initialized to 0)
    // loop @ +5:
    0x81, 0x30, 0x01, 0x08, 0x23, // glk 0x0023 (glk_window_open), 0 -> push winId
    0x71, 0x08, // streamnum pop
    0x70, 0x01, 44, // streamchar ','
    0x10, 0x19, 0x09, 0, 1, 0, // add local 0, 1 -> local 0
    0x26, 0x19, 0x01, 0, 70, 0xec, // jlt local 0, 70, -20 (branch back to loop)
    0x81, 0x20, // quit
  ];
  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(buildMiniUlx(code), { cartId: "glulx/window-cap" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const ids = adapter.getTextOutput().split(",").filter(Boolean).map(Number);
  assert.equal(ids.length, 70);
  assert.deepEqual(ids.slice(0, 64), Array.from({ length: 64 }, (_, i) => i + 1));
  assert.deepEqual(ids.slice(64), [0, 0, 0, 0, 0, 0]);

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(snap.envelope.payload.windows.length, 64);

  assert.deepEqual(adapter.restore(snap.envelope), { ok: true });
});
