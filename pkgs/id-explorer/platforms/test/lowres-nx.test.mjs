import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  LOWRES_NX_SYSTEM_DESCRIPTOR,
  createLowresNxAdapter,
  parseLowresNx,
} from "../adapters/lowres-nx.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/lowres-nx");
const adapterPath = path.resolve(here, "../adapters/lowres-nx.mjs");
const noticePath = path.resolve(here, "../notices/lowres-nx.json");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const starboxBytes = readFixture("starbox.nx");
const infiniteLoopBytes = readFixture("infinite-loop.nx");
const gosubOverflowBytes = readFixture("gosub-overflow.nx");
const dimOomBytes = readFixture("dim-oom.nx");
const binaryNullBytes = readFixture("binary-null.nx");
const syntaxErrorBytes = readFixture("syntax-error.nx");

function pixelRgba(frame, x, y) {
  const i = (y * frame.width + x) * 4;
  return [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
}

test("LowRes NX descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(LOWRES_NX_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/lowres-nx/");
  assert.equal(descRes.value.status, "experimental");

  const adapter = createLowresNxAdapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
});

test("LowRes NX notice records resolved M0 zlib relicense evidence verbatim (oracle: Epic #31813 M0 gate)", () => {
  const notice = JSON.parse(fs.readFileSync(noticePath, "utf8"));
  assert.equal(notice.spdx, "MIT");
  assert.equal(notice.copyleftFamily, "none");
  assert.equal(notice.commercialUse, true);
  assert.match(notice.evidence, /77c84f09cff9/);
  assert.match(notice.evidence, /2020-09-05T10:32:32Z/);
  assert.match(notice.evidence, /9553ba19cdd8/);
  assert.match(notice.evidence, /12aeb1690108/);
  assert.match(notice.evidence, /63d5988f74e1eea2ecd6ea0445a8ce260b0a9822/);
  assert.match(notice.evidence, /d45b99c63d8f/);
});

test("LowRes NX fixture manifest matches schema and starbox.nx digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(starboxBytes));
  assert.equal(manifest[0].sizeBytes, starboxBytes.length);
});

test("LowRes NX adapter source contains zero forbidden host/eval/wall-clock APIs (oracle: sandbox policy)", () => {
  const src = fs.readFileSync(adapterPath, "utf8");
  for (const banned of [
    /\bimport\s+.*["']node:/,
    /\brequire\s*\(/,
    /\beval\s*\(/,
    /\bnew\s+Function\s*\(/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bMath\.random\s*\(/,
    /\bDate\.now\s*\(/,
  ]) {
    assert.equal(banned.test(src), false, `lowres-nx adapter matched banned pattern ${banned}`);
  }
});

test("starbox.nx runs WAIT VBL loop, renders PAL/BOXF/BOX/LINE/PLOT/TEXT, moves on input, and persists POKE/PEEK (oracle: starbox.nx coords & palette)", () => {
  const parsed = parseLowresNx(starboxBytes);
  assert.equal(parsed.ok, true);

  const adapter = createLowresNxAdapter();
  const mutable = new Uint8Array(starboxBytes);
  assert.equal(adapter.load(mutable, { cartId: "lowres-nx/starbox" }).ok, true);
  mutable.fill(0);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 160);
  assert.equal(frame1.height, 128);
  // PAL 0, 12, 18, 32 + CLS 0
  assert.deepEqual(pixelRgba(frame1, 120, 60), [12, 18, 32, 255]);
  // BOXF 10,12,30,26,3 + BOX 10,12,30,26,7
  assert.deepEqual(pixelRgba(frame1, 10, 12), [0xff, 0xf1, 0xe8, 255]);
  assert.deepEqual(pixelRgba(frame1, 20, 18), [0x00, 0x87, 0x51, 255]);
  // Star PLOT SX(0)=20, SY(0)=18 color 10 (#ffec27) — wait drawn before BOXF, check SX(1)=56, SY(1)=28
  assert.deepEqual(pixelRgba(frame1, 56, 28), [0xff, 0xec, 0x27, 255]);
  // LINE 0,114,159,114,12 -> PAL 12 = (41, 173, 255)
  assert.deepEqual(pixelRgba(frame1, 80, 114), [41, 173, 255, 255]);
  // Player box at (76,64) color 9 (#ffa300)
  assert.deepEqual(pixelRgba(frame1, 78, 66), [0xff, 0xa3, 0x00, 255]);

  // Hold RIGHT + tap A (z): moves player (+2,0), increments POKE(0), emits muted PLAY event.
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  assert.equal(adapter.runFrame().ok, true);
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2, 84, 66), [0xff, 0xa3, 0x00, 255]);
  assert.equal(adapter.getStorage()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  adapter.pause();
  assert.equal(adapter.runFrame().ran, false);
  assert.equal(adapter.step().frameCount, 3);

  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 78, 66), [0xff, 0xa3, 0x00, 255]);
});

test("LowRes NX rejects hostile/corrupt programs and handles division by zero cleanly (oracle: safety & resource bounds)", () => {
  const adapter = createLowresNxAdapter({ maxFuelPerFrame: 1000 });
  assert.equal(adapter.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  adapter.runFrame();
  const prevHash = adapter.getDiagnostics().guestHash;

  assert.equal(adapter.load(binaryNullBytes).code, "binary_or_null");
  assert.equal(adapter.load(syntaxErrorBytes).code, "syntax_error");
  // Prior cart untouched after failed loads!
  assert.equal(adapter.getDiagnostics().guestHash, prevHash);

  assert.equal(adapter.load(infiniteLoopBytes).ok, true);
  assert.equal(adapter.runFrame().code, "fuel_exhausted");

  assert.equal(adapter.load(gosubOverflowBytes).ok, true);
  assert.equal(adapter.runFrame().code, "stack_overflow");

  assert.equal(adapter.load(dimOomBytes).ok, true);
  assert.equal(adapter.runFrame().code, "memory_limit");

  const divZero = new TextEncoder().encode("X = 1 / 0\nEND\n");
  assert.equal(adapter.load(divZero).ok, true);
  assert.equal(adapter.runFrame().code, "division_by_zero");

  const forbidden = new TextEncoder().encode('SYSTEM "ls"\n');
  assert.equal(adapter.load(forbidden).code, "forbidden_command");
});

test("LowRes NX snapshot/restore round-trips WAIT VBL PC, stacks, arrays, palette, and storage (oracle: Contract #4)", () => {
  const adapter = createLowresNxAdapter();
  assert.equal(adapter.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const fSaved = adapter.getFrame();

  adapter.runFrame();
  adapter.runFrame();
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.deepEqual(adapter.getFrame().rgba, fSaved.rgba);
  assert.equal(adapter.getStorage()[0], 1);

  assert.equal(adapter.restore({ ...snap.envelope, systemId: "tic80" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 77 }).code, "future_state_version");
  assert.equal(adapter.getDiagnostics().frameCount, 1);
});

test("LowRes NX build_fixtures.mjs enforces #3352 strict zero-arg CLI contract (oracle: exit code 2)", () => {
  const res = spawnSync(process.execPath, [path.join(fixturesDir, "build_fixtures.mjs"), "--bad"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});

test("LowRes NX R2 hardening: restoreState rejects tampered dims, data types, vars, stacks, and fb indices (oracle: strict restore schema)", () => {
  const a = createLowresNxAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const badDim = JSON.parse(JSON.stringify(snap.envelope));
  badDim.payload.vmState.arrays = [["A", { dims: [-1], isStr: false, data: [] }]];
  assert.equal(a.restore(badDim).ok, false);

  const badDim3d = JSON.parse(JSON.stringify(snap.envelope));
  badDim3d.payload.vmState.arrays = [["A", { dims: [2, 2, 2], isStr: false, data: [0, 0, 0, 0, 0, 0, 0, 0] }]];
  assert.equal(a.restore(badDim3d).ok, false);

  const badElem = JSON.parse(JSON.stringify(snap.envelope));
  badElem.payload.vmState.arrays = [["A", { dims: [1], isStr: false, data: [{ evil: 1 }] }]];
  assert.equal(a.restore(badElem).ok, false);

  const badStrVar = JSON.parse(JSON.stringify(snap.envelope));
  badStrVar.payload.vmState.vars.push(["S$", "x".repeat(5000)]);
  assert.equal(a.restore(badStrVar).ok, false);

  const badGosub = JSON.parse(JSON.stringify(snap.envelope));
  badGosub.payload.vmState.gosubStack = [999999];
  assert.equal(a.restore(badGosub).ok, false);

  const badFor = JSON.parse(JSON.stringify(snap.envelope));
  badFor.payload.vmState.forStack = [{ varName: "I", stop: 1, step: 1, startIdx: -5, endIdx: 0 }];
  assert.equal(a.restore(badFor).ok, false);

  const badFb = JSON.parse(JSON.stringify(snap.envelope));
  const fbBytes = new Uint8Array(160 * 128).fill(20); // >= 16 invalid palette index
  badFb.payload.vmState.fbBase64 = Buffer.from(fbBytes).toString("base64");
  assert.equal(a.restore(badFb).ok, false);
});

test("LowRes NX R2 hardening: keyDown/keyUp ignore prototype keys, WAIT rejects trailing/forbidden tokens (oracle: parser & input invariants)", () => {
  const a = createLowresNxAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  assert.equal(a.keyDown("toString"), false);
  assert.equal(a.keyUp("__proto__"), false);

  assert.equal(a.load(new TextEncoder().encode("WAIT SYSTEM\n")).code, "forbidden_command");
  assert.equal(a.load(new TextEncoder().encode("WAIT 1, 2, 3\n")).code, "syntax_error");
  assert.equal(a.load(new TextEncoder().encode("WAIT VBL\nEND\n")).ok, true);
});

test("LowRes NX R2 hardening: IF_INLINE self-GOTO loops to fuel_exhausted, FOR/NEXT mismatch rejected, JOY(0) AND 8 works (oracle: BASIC semantics)", () => {
  const selfGoto = new TextEncoder().encode("L: IF 1 THEN GOTO L\n");
  const a1 = createLowresNxAdapter({ maxFuelPerFrame: 200 });
  assert.equal(a1.load(selfGoto).ok, true);
  assert.equal(a1.runFrame().code, "fuel_exhausted");

  const mismatch = new TextEncoder().encode("FOR I = 1 TO 2\nNEXT J\n");
  const a2 = createLowresNxAdapter();
  assert.equal(a2.load(mismatch).ok, true);
  assert.equal(a2.runFrame().code, "next_mismatch");

  const bitmask = new TextEncoder().encode(
    "DO\n  IF JOY(0) AND 8 THEN\n    CLS 11\n  ELSE\n    CLS 8\n  END IF\n  IF (1 XOR 0) = 1 AND (1 = 1) THEN PLOT 0, 0, 7\n  WAIT VBL\nLOOP\n"
  );
  const a3 = createLowresNxAdapter();
  assert.equal(a3.load(bitmask).ok, true);
  a3.keyDown("ArrowRight");
  assert.equal(a3.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a3.getFrame(), 1, 1), [0x00, 0xe4, 0x36, 255]); // 11 green
  assert.deepEqual(pixelRgba(a3.getFrame(), 0, 0), [0xff, 0xf1, 0xe8, 255]); // 7 white
  a3.keyUp("ArrowRight");
  assert.equal(a3.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a3.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]); // 8 red
});

test("LowRes NX R3 hardening: restoreState enforces vars count, string bytes, cursor bounds, loop ordering, and waitFrames (oracle: strict restore invariants)", () => {
  const a = createLowresNxAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const tooManyVars = JSON.parse(JSON.stringify(snap.envelope));
  tooManyVars.payload.vmState.vars = Array.from({ length: 513 }, (_, i) => [`V${i}`, i]);
  assert.equal(a.restore(tooManyVars).code, "memory_limit");

  const tooManyBytes = JSON.parse(JSON.stringify(snap.envelope));
  tooManyBytes.payload.vmState.vars = Array.from({ length: 17 }, (_, i) => [`S${i}$`, "x".repeat(4000)]);
  assert.equal(a.restore(tooManyBytes).code, "memory_limit");

  for (const [cx, cy] of [[41, 0], [-1, 0], [0, 22], [0, -1], [1.5, 0]]) {
    const badCursor = JSON.parse(JSON.stringify(snap.envelope));
    badCursor.payload.vmState.cursorX = cx;
    badCursor.payload.vmState.cursorY = cy;
    assert.equal(a.restore(badCursor).code, "invalid_payload");
  }

  const badForOrder = JSON.parse(JSON.stringify(snap.envelope));
  badForOrder.payload.vmState.forStack = [{ varName: "I", stop: 5, step: 1, startIdx: 3, endIdx: 1 }];
  assert.equal(a.restore(badForOrder).code, "invalid_payload");

  const badWhileOrder = JSON.parse(JSON.stringify(snap.envelope));
  badWhileOrder.payload.vmState.whileStack = [{ startIdx: 4, endIdx: 2 }];
  assert.equal(a.restore(badWhileOrder).code, "invalid_payload");

  const badDoOrder = JSON.parse(JSON.stringify(snap.envelope));
  badDoOrder.payload.vmState.doStack = [{ startIdx: 5, endIdx: 0 }];
  assert.equal(a.restore(badDoOrder).code, "invalid_payload");

  for (const wf of [-1, 601, 1.5]) {
    const badWait = JSON.parse(JSON.stringify(snap.envelope));
    badWait.payload.vmState.waitFrames = wf;
    assert.equal(a.restore(badWait).code, "invalid_payload");
  }
});

test("LowRes NX R3 hardening: WAIT <num> validates 1..600 and waits exact frames across snapshot/restore (oracle: frame counter)", () => {
  const a = createLowresNxAdapter();
  assert.equal(a.load(new TextEncoder().encode("WAIT 0\n")).code, "value_error");
  assert.equal(a.load(new TextEncoder().encode("WAIT 1.5\n")).code, "value_error");
  assert.equal(a.load(new TextEncoder().encode("WAIT 999999\n")).code, "value_error");

  const waitProg = new TextEncoder().encode("CLS 8\nWAIT 3\nCLS 11\nEND\n");
  assert.equal(a.load(waitProg).ok, true);
  assert.equal(a.runFrame().ok, true); // frame 1: CLS 8, WAIT 3 -> waitFrames=2
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]); // 8 red

  const midSnap = a.snapshot();
  assert.equal(midSnap.ok, true);
  assert.equal(midSnap.envelope.payload.vmState.waitFrames, 2);

  assert.equal(a.runFrame().ok, true); // frame 2: still waiting (waitFrames=1)
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]);
  assert.equal(a.runFrame().ok, true); // frame 3: still waiting (waitFrames=0)
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]);
  assert.equal(a.runFrame().ok, true); // frame 4: CLS 11 executed
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0x00, 0xe4, 0x36, 255]); // 11 green

  // Restoring mid-wait resumes exact remaining delay.
  assert.equal(a.restore(midSnap.envelope).ok, true);
  assert.equal(a.runFrame().ok, true); // frame 2
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]);
  assert.equal(a.runFrame().ok, true); // frame 3
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0xff, 0x00, 0x4d, 255]);
  assert.equal(a.runFrame().ok, true); // frame 4
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 1), [0x00, 0xe4, 0x36, 255]);
});


