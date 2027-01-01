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
  LOWRES_NX_CORE_WASM_URL,
  LOWRES_NX_SYSTEM_DESCRIPTOR,
  createLowresNxAdapter,
  parseLowresNx,
  validateLowresNxCoreWasm,
} from "../adapters/lowres-nx.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/lowres-nx");
const adapterPath = path.resolve(here, "../adapters/lowres-nx.mjs");
const noticePath = path.resolve(here, "../notices/lowres-nx.json");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const coreWasmBytes = readFixture("core/lowres_nx_core.wasm");
const badImportWasm = readFixture("bad-import.wasm");
const oversizedMemWasm = readFixture("oversized-mem.wasm");
const startSectionWasm = readFixture("start-section.wasm");
const starboxBytes = readFixture("starbox.nx");
const infiniteLoopBytes = readFixture("infinite-loop.nx");
const gosubOverflowBytes = readFixture("gosub-overflow.nx");
const dimOomBytes = readFixture("dim-oom.nx");
const binaryNullBytes = readFixture("binary-null.nx");
const syntaxErrorBytes = readFixture("syntax-error.nx");

const makeAdapter = (extra = {}) => createLowresNxAdapter({ coreWasmBytes, ...extra });

function pixelRgba(frame, x, y) {
  const i = (y * frame.width + x) * 4;
  return [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
}

test("LowRes NX descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(LOWRES_NX_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/lowres-nx/");
  assert.equal(descRes.value.status, "experimental");

  const adapter = makeAdapter();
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

  const adapter = makeAdapter();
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
  const adapter = makeAdapter({ maxFuelPerFrame: 1000 });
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
  const adapter = makeAdapter();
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
  const a = makeAdapter();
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
  const a = makeAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  assert.equal(a.keyDown("toString"), false);
  assert.equal(a.keyUp("__proto__"), false);

  assert.equal(a.load(new TextEncoder().encode("WAIT SYSTEM\n")).code, "forbidden_command");
  assert.equal(a.load(new TextEncoder().encode("WAIT 1, 2, 3\n")).code, "syntax_error");
  assert.equal(a.load(new TextEncoder().encode("WAIT VBL\nEND\n")).ok, true);
});

test("LowRes NX R2 hardening: IF_INLINE self-GOTO loops to fuel_exhausted, FOR/NEXT mismatch rejected, JOY(0) AND 8 works (oracle: BASIC semantics)", () => {
  const selfGoto = new TextEncoder().encode("L: IF 1 THEN GOTO L\n");
  const a1 = makeAdapter({ maxFuelPerFrame: 200 });
  assert.equal(a1.load(selfGoto).ok, true);
  assert.equal(a1.runFrame().code, "fuel_exhausted");

  const mismatch = new TextEncoder().encode("FOR I = 1 TO 2\nNEXT J\n");
  const a2 = makeAdapter();
  assert.equal(a2.load(mismatch).ok, true);
  assert.equal(a2.runFrame().code, "next_mismatch");

  const bitmask = new TextEncoder().encode(
    "DO\n  IF JOY(0) AND 8 THEN\n    CLS 11\n  ELSE\n    CLS 8\n  END IF\n  IF (1 XOR 0) = 1 AND (1 = 1) THEN PLOT 0, 0, 7\n  WAIT VBL\nLOOP\n"
  );
  const a3 = makeAdapter();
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
  const a = makeAdapter();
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
  const a = makeAdapter();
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

test("LowRes NX R2 hardening: BOXF, BOX, LINE, TEXT, and CLS floods enforce proportional fuel & fuelUsed <= maxFuelPerFrame (oracle: fuel_exhausted < 250ms & spendFuel invariant)", () => {
  const enc = new TextEncoder();
  const cases = [
    { name: "BOXF", src: "DO\n  BOXF 0, 0, 159, 127, 1\nLOOP\n" },
    { name: "BOX-extreme", src: "WHILE 1\n  BOX -1000000, -1000000, 1000000, 1000000, 1\nWEND\n" },
    { name: "LINE-extreme", src: "WHILE 1\n  LINE -1000000, -1000000, 1000000, 1000000, 1\nWEND\n" },
    { name: "TEXT-4096", src: `S$ = "${"W".repeat(4096)}"\nWHILE 1\n  TEXT 0, 0, S$, 7\nWEND\n` },
    { name: "CLS", src: "DO\n  CLS 1\nLOOP\n" },
  ];
  for (const tc of cases) {
    const a = makeAdapter();
    assert.equal(a.load(enc.encode(tc.src)).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const r = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(r.ok, false, `${tc.name} flood should fail`);
    assert.equal(r.code, "fuel_exhausted", `${tc.name} flood should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LOWRES_NX_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} flood took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Small budget never overshoots maxFuelPerFrame (e.g., 500 -> never 501).
  const aSmall = makeAdapter({ maxFuelPerFrame: 500 });
  assert.equal(aSmall.load(infiniteLoopBytes).ok, true);
  assert.equal(aSmall.runFrame().code, "fuel_exhausted");
  assert.ok(aSmall.getDiagnostics().fuelUsed <= 500);

  // Non-finite drawing coordinates are safely ignored without crashing or stalling.
  const nanProg = enc.encode('LINE 0, 0, "bad", 10, 7\nBOX "bad", 0, 10, 10, 7\nBOXF 0, "bad", 10, 10, 7\nTEXT "bad", 0, "HI", 7\nWAIT VBL\n');
  const aNan = makeAdapter();
  assert.equal(aNan.load(nanProg).ok, true);
  assert.equal(aNan.runFrame().ok, true);
});

test("LowRes NX R2 hardening: IF_INLINE validates labels & rejects block ops, unified LIFO stack rejects interleaved blocks, and trailing tokens fail (oracle: missing_label & syntax_error)", () => {
  const enc = new TextEncoder();
  const a = makeAdapter();

  for (const prog of [
    "IF 1 THEN GOTO NO_SUCH_LABEL\nWAIT VBL\n",
    "IF 1 THEN GOSUB NO_SUCH_LABEL\nWAIT VBL\n",
    "IF 0 THEN CLS 0 ELSE GOTO NO_SUCH_LABEL\nWAIT VBL\n",
  ]) {
    assert.equal(a.validate(enc.encode(prog)).code, "missing_label");
    assert.equal(a.load(enc.encode(prog)).code, "missing_label");
  }

  for (const prog of [
    "IF 1 THEN FOR I = 1 TO 3\nWAIT VBL\n",
    "IF 1 THEN WHILE 0\nWAIT VBL\n",
    "IF 1 THEN DO WHILE 0\nWAIT VBL\n",
    "IF 1 THEN IF 0 THEN\nCLS 0\nWAIT VBL\n",
    "IF 1 THEN ELSEIF 1 THEN\nWAIT VBL\n",
    "IF 1 THEN END IF\nWAIT VBL\n",
    "IF 1 THEN ENDIF\nWAIT VBL\n",
    "IF 1 THEN X = 1 ELSE\nWAIT VBL\n",
    "IF 1 THEN X = 1 ELSE FOR I = 1 TO 2\nWAIT VBL\n",
    "IF 1 = 1 THEN\nFOR I = 1 TO 2\nEND IF\nNEXT I\n",
    "FOR I = 1 TO 2\nWHILE 1\nNEXT I\nWEND\n",
    "END EXTRA\n",
    "RETURN EXTRA\n",
    "WHILE 0\nWEND EXTRA\n",
    "IF 1 THEN\nCLS 0\nELSE EXTRA\nCLS 1\nEND IF\n",
  ]) {
    assert.equal(a.validate(enc.encode(prog)).code, "syntax_error", `expected syntax_error for ${prog}`);
    assert.equal(a.load(enc.encode(prog)).code, "syntax_error", `expected syntax_error on load for ${prog}`);
  }
});

test("LowRes NX R2 hardening: NaN subscripts rejected, array type parity enforced, and runtime/restore var & string-array byte caps match (oracle: index_error, type_error, memory_limit)", () => {
  const enc = new TextEncoder();
  const a = makeAdapter();

  // NaN / string subscripts rejected on both read and write.
  assert.equal(a.load(enc.encode('DIM A(5)\nX = A("FOO")\nWAIT VBL\n')).ok, true);
  assert.equal(a.runFrame().code, "index_error");

  assert.equal(a.load(enc.encode('DIM A(5)\nA("FOO") = 42\nWAIT VBL\n')).ok, true);
  assert.equal(a.runFrame().code, "index_error");

  // Array element type parity with restoreState().
  assert.equal(a.load(enc.encode('DIM A(4)\nA(0) = "HELLO"\nWAIT VBL\n')).ok, true);
  assert.equal(a.runFrame().code, "type_error");

  assert.equal(a.load(enc.encode("DIM A$(4)\nA$(0) = 42\nWAIT VBL\n")).ok, true);
  assert.equal(a.runFrame().code, "type_error");

  // Runtime MAX_VARS (512) enforcement.
  const manyVars = Array.from({ length: 520 }, (_, i) => `V${i} = ${i}`).join("\n") + "\nWAIT VBL\n";
  assert.equal(a.load(enc.encode(manyVars)).ok, true);
  assert.equal(a.runFrame().code, "memory_limit");

  // Runtime MAX_VAR_STR_BYTES (65536) enforcement.
  const bigStrVars = Array.from({ length: 18 }, (_, i) => `S${i}$ = "${"A".repeat(4000)}"`).join("\n") + "\nWAIT VBL\n";
  assert.equal(a.load(enc.encode(bigStrVars)).ok, true);
  assert.equal(a.runFrame().code, "memory_limit");

  // Runtime MAX_ARRAY_STR_BYTES (131072) enforcement prevents 64 MiB string array allocation.
  const bigStrArr = `DIM A$(16383)\nS$ = "${"X".repeat(4090)}"\nFOR I = 0 TO 50\n  A$(I) = S$ + CHR$(65 + (I MOD 26))\nNEXT I\nWAIT VBL\n`;
  assert.equal(a.load(enc.encode(bigStrArr)).ok, true);
  const t0 = performance.now();
  assert.equal(a.runFrame().code, "memory_limit");
  assert.ok(performance.now() - t0 < 250);

  // Restore enforces the same MAX_ARRAY_STR_BYTES cap.
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  const bloatedArr = JSON.parse(JSON.stringify(snap.envelope));
  bloatedArr.payload.vmState.arrays = [["A$", { dims: [40], isStr: true, data: new Array(40).fill("X".repeat(4000)) }]];
  assert.equal(a.restore(bloatedArr).code, "memory_limit");
});

test("LowRes NX R2 hardening: &H hex overflow and non-finite runtime arithmetic rejected cleanly (oracle: syntax_error & math_error)", () => {
  const enc = new TextEncoder();
  const a = makeAdapter();

  assert.equal(a.validate(enc.encode("X = &H\n")).code, "syntax_error");
  assert.equal(a.validate(enc.encode(`X = &H${"F".repeat(300)}\n`)).code, "syntax_error");

  assert.equal(a.load(enc.encode("X = 10 ^ 400\nEND\n")).ok, true);
  assert.equal(a.runFrame().code, "math_error");

  assert.equal(a.load(enc.encode("X = 1000000000000000000000000000000\nFOR I = 1 TO 20\n  X = X * X\nNEXT I\nEND\n")).ok, true);
  assert.equal(a.runFrame().code, "math_error");

  assert.equal(a.load(enc.encode('X = -"BAD"\nEND\n')).ok, true);
  assert.equal(a.runFrame().code, "math_error");
});

test("LowRes NX R2 hardening: Contract #3 validate() metadata, stateVersion=0 refusal, and load(bytes, null) safety (oracle: PROJECT.md Contracts #3 & #4)", () => {
  const a = makeAdapter();
  const v = a.validate(starboxBytes);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, LOWRES_NX_SYSTEM_DESCRIPTOR.profileId);
  assert.equal(v.digest, sha256Hex(starboxBytes));
  assert.equal(v.sizeBytes, starboxBytes.length);

  assert.equal(a.load(starboxBytes, null).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const v0 = a.restore({ ...snap.envelope, stateVersion: 0 });
  assert.equal(v0.ok, false);
  assert.equal(v0.code, "unsupported_state_version");
  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("LowRes NX R2 PBT: seeded fuzz mutations of parseLowresNx/validate never throw uncaught exceptions (oracle: fail-closed parser invariant)", () => {
  let state = 0x0010cafe;
  const nextU32 = () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
  const adapter = makeAdapter();
  const enc = new TextEncoder();
  for (let trial = 0; trial < 200; trial++) {
    let input;
    if (trial < 120) {
      const len = trial % 3 === 0 ? (nextU32() % (starboxBytes.length + 1)) : starboxBytes.length;
      input = new Uint8Array(starboxBytes.subarray(0, len));
      const flips = 1 + (nextU32() % 6);
      for (let f = 0; f < flips && input.length > 0; f++) {
        input[nextU32() % input.length] = nextU32() & 0xff;
      }
    } else {
      const toks = ["IF ", "THEN ", "ELSE ", "END IF", "FOR ", "TO ", "NEXT ", "WHILE ", "WEND", "DO ", "LOOP ", "GOTO ", "GOSUB ", "DIM ", "A(1)", "&H", "&HFF", "1", "X = ", ":", "\n", "WAIT VBL"];
      let src = "";
      const count = 4 + (nextU32() % 24);
      for (let k = 0; k < count; k++) src += toks[nextU32() % toks.length];
      input = enc.encode(src);
    }
    const r = adapter.validate(input);
    assert.equal(typeof r.ok, "boolean");
    if (!r.ok) {
      assert.equal(typeof r.code, "string");
      assert.equal(typeof r.reason, "string");
    }
  }
});

test("LowRes NX R3 hardening: DIM re-allocation floods and repeated/alternating UTF-8 var/array assignments halt cleanly under fuel cap (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const enc = new TextEncoder();
  const cjk1 = "中".repeat(4096);
  const cjk2 = "文".repeat(4096);
  const cases = [
    { name: "DIM-numeric-16383", src: "WHILE 1\n  DIM A(16383)\nWEND\n" },
    { name: "DIM-string-16383", src: "DO\n  DIM A$(16383)\nLOOP\n" },
    { name: "DIM-unrolled-50x", src: `WHILE 1\n${"  DIM A(16383)\n".repeat(50)}WEND\n` },
    { name: "setVar-utf8-repeat", src: `S$ = "${cjk1}"\nWHILE 1\n  T$ = S$\nWEND\n` },
    { name: "setVar-utf8-alternating", src: `S1$ = "${cjk1}"\nS2$ = "${cjk2}"\nWHILE 1\n  T$ = S1$\n  T$ = S2$\nWEND\n` },
    { name: "arrAssign-utf8-unrolled", src: `DIM A$(1)\nS$ = "${cjk1}"\nWHILE 1\n${"  A$(0) = S$\n".repeat(20)}WEND\n` },
  ];
  for (const tc of cases) {
    const a = makeAdapter();
    assert.equal(a.load(enc.encode(tc.src)).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} should halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LOWRES_NX_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Exact UTF-8 byte accounting (including 3-byte CJK & 4-byte emoji surrogate pairs) across overwrites, reclaim, and restore.
  const utf8CapProg = [
    `S1$ = "${"😀".repeat(2000)}"`, // 8000 UTF-8 bytes (4000 UTF-16 code units)
    `S2$ = "${"中".repeat(4000)}"`, // 12000 UTF-8 bytes
    'S1$ = ""', // reclaims 8000 bytes
    "S2$ = 42", // reclaims 12000 bytes on string->number overwrite
    'DIM B$(2)',
    `B$(0) = "${"😀".repeat(2000)}"`, // 8000 bytes
    `B$(0) = "${"A".repeat(10)}"`, // reclaims 7990 bytes
    "WAIT VBL",
    `S3$ = "${"A".repeat(4000)}"`,
    "CLS 11",
    "WAIT VBL",
    "",
  ].join("\n");
  const aUtf = makeAdapter();
  assert.equal(aUtf.load(enc.encode(utf8CapProg)).ok, true);
  assert.equal(aUtf.runFrame().ok, true);
  const snap = aUtf.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(aUtf.restore(snap.envelope).ok, true);
  assert.equal(aUtf.runFrame().ok, true);
  assert.deepEqual(pixelRgba(aUtf.getFrame(), 0, 0), [0x00, 0xe4, 0x36, 255]); // 11 green
});

test("LowRes NX R3 hardening: restoreState rejects duplicate vars/arrays keys, isStr mismatches, and hostile deep blob.payload (oracle: restore accounting invariants & fail-closed envelope)", () => {
  const a = makeAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  // Duplicate s.vars key rejected.
  const dupVars = JSON.parse(JSON.stringify(snap.envelope));
  dupVars.payload.vmState.vars = [["S$", "A".repeat(4000)], ["S$", ""]];
  assert.equal(a.restore(dupVars).code, "invalid_payload");

  // Duplicate string & numeric s.arrays keys rejected.
  const dupStrArr = JSON.parse(JSON.stringify(snap.envelope));
  dupStrArr.payload.vmState.arrays = [
    ["A$", { dims: [2], isStr: true, data: ["X".repeat(100), "Y"] }],
    ["A$", { dims: [1], isStr: true, data: [""] }],
  ];
  assert.equal(a.restore(dupStrArr).code, "invalid_payload");

  const dupNumArr = JSON.parse(JSON.stringify(snap.envelope));
  dupNumArr.payload.vmState.arrays = [
    ["A", { dims: [10], isStr: false, data: new Array(10).fill(0) }],
    ["A", { dims: [1], isStr: false, data: [0] }],
  ];
  assert.equal(a.restore(dupNumArr).code, "invalid_payload");

  // isStr !== name.endsWith("$") & non-boolean isStr rejected.
  const badIsStrTrue = JSON.parse(JSON.stringify(snap.envelope));
  badIsStrTrue.payload.vmState.arrays = [["A", { dims: [3], isStr: true, data: ["X", "Y", "Z"] }]];
  assert.equal(a.restore(badIsStrTrue).code, "invalid_payload");

  const badIsStrFalse = JSON.parse(JSON.stringify(snap.envelope));
  badIsStrFalse.payload.vmState.arrays = [["A$", { dims: [2], isStr: false, data: [1, 2] }]];
  assert.equal(a.restore(badIsStrFalse).code, "invalid_payload");

  const badIsStrType = JSON.parse(JSON.stringify(snap.envelope));
  badIsStrType.payload.vmState.arrays = [["A$", { dims: [1], isStr: 1, data: ["X"] }]];
  assert.equal(a.restore(badIsStrType).code, "invalid_payload");

  // Hostile 4000-deep nested JS object in blob.payload caught cleanly without uncaught RangeError.
  let hostileNested = {};
  let cursor = hostileNested;
  for (let i = 0; i < 4000; i++) {
    cursor.n = {};
    cursor = cursor.n;
  }
  const deepRes = a.restore({ ...snap.envelope, payload: hostileNested });
  assert.equal(deepRes.ok, false);
  assert.equal(deepRes.code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("LowRes NX R4 hardening: metered toNum, hoisted drawLine/drawText clampCol, and metered string comparisons bound worst-case Unicode/midpoint/UTF-16 floods (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const enc = new TextEncoder();
  const u3000 = "\u3000".repeat(4095) + "1";
  const mid = "0." + (5n ** 1075n).toString().padStart(1075, "0") + "0".repeat(4096 - 1078) + "1";
  const cjk1 = "中".repeat(4095) + "1";
  const cjk2 = "中".repeat(4095) + "2";
  const cases = [
    { name: "WHILE-u3000", src: `S$ = "${u3000}"\nWHILE S$\nWEND\n` },
    { name: "WHILE-mid", src: `S$ = "${mid}"\nWHILE S$\nWEND\n` },
    { name: "VAL-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  X = VAL(S$)\n".repeat(50)}WEND\n` },
    { name: "VAL-mid-50x", src: `S$ = "${mid}"\nWHILE 1\n${"  X = VAL(S$)\n".repeat(50)}WEND\n` },
    { name: "sub-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  X = S$ - S$\n".repeat(50)}WEND\n` },
    { name: "neg-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  X = -S$\n".repeat(50)}WEND\n` },
    { name: "not-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  X = NOT S$\n".repeat(50)}WEND\n` },
    { name: "rel-mixed-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  X = S$ < 2\n".repeat(50)}WEND\n` },
    { name: "plot-u3000-50x", src: `S$ = "${u3000}"\nWHILE 1\n${"  PLOT S$, S$, S$\n".repeat(50)}WEND\n` },
    { name: "line-col-u3000", src: `S$ = "${u3000}"\nWHILE 1\n  LINE 0, 0, 159, 0, S$\nWEND\n` },
    { name: "text-col-u3000", src: `S$ = "${u3000}"\nT$ = "${"8".repeat(40)}"\nWHILE 1\n  TEXT 0, 0, T$, S$\nWEND\n` },
    { name: "strcmp-lt-4k-50x", src: `S1$ = "${cjk1}"\nS2$ = "${cjk2}"\nWHILE 1\n${"  X = S1$ < S2$\n".repeat(50)}WEND\n` },
    { name: "strcmp-eq-4k-50x", src: `S1$ = "${cjk1}"\nS2$ = "${cjk2}"\nWHILE 1\n${"  X = S1$ = S2$\n".repeat(50)}WEND\n` },
  ];
  for (const tc of cases) {
    const a = makeAdapter();
    assert.equal(a.load(enc.encode(tc.src)).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} should halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LOWRES_NX_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("LowRes NX R4 semantics: hoisted LINE/TEXT/BOX color coercion and string/mixed relational comparisons preserve BASIC behavior (oracle: 16-color palette & lexical/numeric comparison)", () => {
  const enc = new TextEncoder();
  const prog = [
    "INK 5",
    'LINE 0, 0, 10, 0, "11"',
    'LINE 0, 2, 10, 2, "bad"',
    'TEXT 0, 10, "I", "7"',
    'A = (VAL("42.5") = 42.5) AND (VAL("bad") = 0)',
    'B = ("A" < "B") AND NOT ("B" < "A")',
    'C = ("1" < 2) AND NOT ("5" < 2)',
    'D = ("HI" = "HI") AND ("HI" <> "LO")',
    "IF A AND B AND C AND D THEN PLOT 0, 30, 11 ELSE PLOT 0, 30, 8",
    "WAIT VBL",
    "",
  ].join("\n");
  const a = makeAdapter();
  assert.equal(a.load(enc.encode(prog)).ok, true);
  assert.equal(a.runFrame().ok, true);
  const frame = a.getFrame();
  assert.deepEqual(pixelRgba(frame, 0, 0), [0x00, 0xe4, 0x36, 255]); // 11 green from "11"
  assert.deepEqual(pixelRgba(frame, 10, 0), [0x00, 0xe4, 0x36, 255]);
  assert.deepEqual(pixelRgba(frame, 5, 2), [0x5f, 0x57, 0x4f, 255]); // fallback to INK 5
  assert.deepEqual(pixelRgba(frame, 1, 10), [0xff, 0xf1, 0xe8, 255]); // 7 white glyph pixel of "I"
  assert.deepEqual(pixelRgba(frame, 0, 30), [0x00, 0xe4, 0x36, 255]); // all BASIC assertions true
});

test("LowRes NX R5 hardening [R4-REG-1 & R4-MED-2]: extreme float64 draw coords keep fuelUsed finite and restoreState enforces key length caps & strict allowlisted audioEvents (oracle: fail-closed spendFuel & restore schema)", () => {
  const enc = new TextEncoder();

  // Extreme float64 coordinates cannot poison fuelUsed to NaN or bypass infinite loop metering.
  const extremeProg = enc.encode([
    "A = 10 ^ 308",
    "LINE -A, -A, A, A, 7",
    "BOX A, 0, A, 10, 7",
    "BOXF A, 0, A, 10, 7",
    "WHILE 1",
    "WEND",
    "",
  ].join("\n"));
  const aExt = makeAdapter();
  assert.equal(aExt.load(extremeProg).ok, true);
  const t0 = performance.now();
  const res = aExt.runFrame();
  const elapsed = performance.now() - t0;
  const fuelUsed = aExt.getDiagnostics().fuelUsed;
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(Number.isFinite(fuelUsed), true);
  assert.ok(fuelUsed <= LOWRES_NX_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame);
  assert.ok(elapsed < 250, `extreme draw + loop took ${elapsed.toFixed(1)}ms, expected < 250ms`);

  // restoreState rejects oversized var/array/forStack keys, invalid scalar fields, and unallowlisted audioEvents.
  const a = makeAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  a.keyDown("z");
  assert.equal(a.runFrame().ok, true);
  const baseSnap = a.snapshot().envelope;
  assert.equal(a.getAudioEvents().length, 1);

  const bigVarKey = JSON.parse(JSON.stringify(baseSnap));
  bigVarKey.payload.vmState.vars.push(["K".repeat(100000), 1]);
  assert.equal(a.restore(bigVarKey).code, "invalid_payload");

  const emptyVarKey = JSON.parse(JSON.stringify(baseSnap));
  emptyVarKey.payload.vmState.vars.push(["", 1]);
  assert.equal(a.restore(emptyVarKey).code, "invalid_payload");

  const bigArrKey = JSON.parse(JSON.stringify(baseSnap));
  bigArrKey.payload.vmState.arrays.push(["A".repeat(100000), { dims: [1], isStr: false, data: [0] }]);
  assert.equal(a.restore(bigArrKey).code, "invalid_payload");

  const bigForKey = JSON.parse(JSON.stringify(baseSnap));
  bigForKey.payload.vmState.forStack = [{ varName: "I".repeat(100000), stop: 5, step: 1, startIdx: 0, endIdx: 1 }];
  assert.equal(a.restore(bigForKey).code, "invalid_payload");

  const injectedAudio1 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio1.payload.vmState.audioEvents = [{ evil: "injected" }];
  assert.equal(a.restore(injectedAudio1).code, "invalid_payload");

  const injectedAudio2 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio2.payload.vmState.audioEvents = [{ kind: "play", voice: 0, pitch: 1, frame: 0, muted: true, evil: "injected" }];
  assert.equal(a.restore(injectedAudio2).code, "invalid_payload");

  const badInk = JSON.parse(JSON.stringify(baseSnap));
  badInk.payload.vmState.ink = 99;
  assert.equal(a.restore(badInk).code, "invalid_payload");

  const badJoy = JSON.parse(JSON.stringify(baseSnap));
  badJoy.payload.vmState.joyMask = "bad";
  assert.equal(a.restore(badJoy).code, "invalid_payload");

  // Clean restore preserves valid PLAY audioEvent with exact allowlisted keys only.
  assert.equal(a.restore(baseSnap).ok, true);
  assert.equal(a.getAudioEvents().length, 1);
  assert.deepEqual(Object.keys(a.getAudioEvents()[0]).sort(), ["frame", "kind", "muted", "pitch", "voice"]);
});

test("LowRes NX R6 hardening [R5-HIGH-1]: tokenizeLine caps identifiers, string vars ($), and labels at MAX_IDENT_LEN=256 and 256-char identifiers round-trip snapshot()->restore() (oracle: syntax_error & deterministic restore)", () => {
  const enc = new TextEncoder();
  for (const [label, src] of [
    ["257-var", `${"V".repeat(257)} = 1\nWAIT VBL\n`],
    ["20000-var", `${"V".repeat(20000)} = 1\nWAIT VBL\n`],
    ["256+$-strvar", `${"S".repeat(256)}$ = "HI"\nWAIT VBL\n`],
    ["257-label", `${"L".repeat(257)}:\nWAIT VBL\n`],
  ]) {
    const bytes = enc.encode(src);
    const a = makeAdapter();
    assert.equal(a.validate(bytes).code, "syntax_error", `${label} validate() must fail with syntax_error`);
    assert.equal(a.load(bytes).code, "syntax_error", `${label} load() must fail with syntax_error`);
  }

  const lbl256 = "L" + "A".repeat(255);
  const num256 = "N" + "B".repeat(255);
  const str256 = "S" + "C".repeat(254) + "$";
  const prog256 = enc.encode([
    `${lbl256}:`,
    `${num256} = 41`,
    `${str256} = "OK"`,
    "DO",
    `  ${num256} = ${num256} + 1`,
    `  IF ${str256} = "OK" THEN POKE 0, ${num256}`,
    "  WAIT VBL",
    "LOOP",
    "",
  ].join("\n"));
  const a256 = makeAdapter();
  assert.equal(a256.load(prog256).ok, true);
  assert.equal(a256.runFrame().ok, true);
  assert.equal(a256.getStorage()[0], 42);
  const snap = a256.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(a256.resetSameRom().ok, true);
  assert.equal(a256.getStorage()[0], 0);
  const rest = a256.restore(snap.envelope);
  assert.equal(rest.ok, true, rest.ok ? "" : rest.reason);
  assert.equal(a256.runFrame().ok, true);
  assert.equal(a256.getStorage()[0], 43);
});

test("LowRes NX WASM core satisfies ABI v1, zero imports, bounded 8 MiB memory, and browser-wasm-sync tier (oracle: plaza_abi_version() == 1 & validateLowresNxCoreWasm)", () => {
  assert.ok(LOWRES_NX_CORE_WASM_URL instanceof URL);
  const val = validateLowresNxCoreWasm(coreWasmBytes);
  assert.equal(val.ok, true, val.ok ? "" : val.reason);
  assert.equal(val.declaredPages, 128);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.equal(inst.exports.memory.buffer.byteLength, 8 * 1024 * 1024);

  const a = makeAdapter();
  assert.equal(a.load(starboxBytes, { cartId: "lowres-nx/starbox" }).ok, true);
  assert.equal(a.getDiagnostics().executionTier, "browser-wasm-sync");
});

test("LowRes NX fails closed on missing coreWasmBytes and negative WASM fixtures (oracle: bad-import, oversized-mem, start-section)", () => {
  const noCore = createLowresNxAdapter();
  const miss = noCore.load(starboxBytes);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");

  assert.equal(validateLowresNxCoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateLowresNxCoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateLowresNxCoreWasm(startSectionWasm).code, "start_section_forbidden");

  const aBadImp = createLowresNxAdapter({ coreWasmBytes: badImportWasm });
  assert.equal(aBadImp.load(starboxBytes).code, "imports_forbidden");

  const aOversized = createLowresNxAdapter({ coreWasmBytes: oversizedMemWasm });
  assert.equal(aOversized.load(starboxBytes).code, "memory_too_large");

  const aStart = createLowresNxAdapter({ coreWasmBytes: startSectionWasm });
  assert.equal(aStart.load(starboxBytes).code, "start_section_forbidden");
});

test("LowRes NX build.sh enforces #3352 strict zero-arg CLI contract (oracle: exit code 2)", () => {
  const res = spawnSync("bash", [path.join(fixturesDir, "build.sh"), "--unexpected"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});



test("LowRes NX SUB: Wasm scalar and array aliases, locals, value slots, restore and original identity", () => {
  const source = new TextEncoder().encode([
    "NXLOCAL0=77", "I=53", "S=10", "DIM A(4)", "A(1)=2", 'T$="A"',
    "FOR K=1 TO 2", "CALL SUM(S,3)", "NEXT K",
    "CALL SUM(A(1),2)", 'CALL MARK(T$,"B")', "CALL DUP(S,S)", "WAIT VBL", "CALL HELLO", "WAIT VBL", "END",
    "SUB SUM(R,N)", "TEMP=TEMP+1", "FOR I=1 TO N", "R=R+TEMP", "NEXT I", "N=42", "END SUB",
    "SUB MARK(X$,Y$)", "X$=X$+Y$", 'Y$="discard"', "END SUB",
    "SUB DUP(X,Y)", "X=X+1", "Y=Y+X", "END SUB",
    "SUB HELLO", 'PRINT "END SUB"', "END SUB",
  ].join("\r\n"));
  const a = makeAdapter();
  assert.equal(a.validate(source).digest, sha256Hex(source));
  const loaded = a.load(source);
  assert.equal(loaded.ok, true, JSON.stringify(loaded));
  assert.equal(loaded.sha256, sha256Hex(source));
  assert.equal(a.runFrame().ok, true);
  const saved = a.snapshot().envelope;
  const vars = new Map(saved.payload.vmState.vars);
  assert.equal(vars.get("S"), 34);
  assert.equal(vars.get("I"), 53);
  assert.equal(vars.get("NXLOCAL0"), 77);
  assert.equal(vars.get("T$"), "AB");
  assert.equal(new Map(saved.payload.vmState.arrays).get("A").data[1], 4);
  assert.equal(a.runFrame().ok, true);
  const pixels = new Uint8Array(a.getFrame().rgba);
  assert.equal(a.restore(saved).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(new Uint8Array(a.getFrame().rgba), pixels);
});

test("LowRes NX SUB: reject unsupported calls, mismatched arguments, ambient commands and expansion overflow", () => {
  const a = makeAdapter();
  const encode = source => new TextEncoder().encode(source);
  const bad = [
    "CALL NOPE", "CALL F(2)\nSUB F(N,N)\nEND SUB", 'CALL F("S")\nSUB F(N)\nEND SUB',
    "CALL F(1,)\nSUB F(X)\nEND SUB", "CALL F(A(I))\nSUB F(X)\nEND SUB",
    "CALL F\nSUB F\nCALL F\nEND SUB", "CALL F\nSUB F\nFOR K=1 TO 9\nEND SUB",
    "CALL F\nSUB F\nNEXT\nEND SUB", "CALL F\nSUB F\nGOTO OUT\nEND SUB",
    "CALL F\nSUB F(X)\nEND SUB", "CALL F\nSUB F\nSUB G\nEND SUB\nEND SUB",
    "CALL F\nSUB F\nPRINT 1", "CALL F\nSUB F\nEND SUB\nSUB F\nEND SUB",
  ];
  for (const s of bad) assert.equal(a.load(encode(s)).ok, false, s);
  assert.equal(a.load(encode("END\nSUB UNUSED\nSYSTEM 2\nEND SUB")).code, "forbidden_command");
  const many = "CALL BIG\n".repeat(2050) + "SUB BIG\nPRINT 1\nPRINT 2\nEND SUB";
  assert.equal(a.load(encode(many)).code, "too_many_lines");
  const huge = "CALL BIG\n".repeat(200) + 'SUB BIG\nPRINT "' + "x".repeat(3000) + '"\nEND SUB';
  assert.equal(a.load(encode(huge)).code, "oversized_cartridge");
});

test("LowRes NX SUB: enforce bounds even when the definition is never called", () => {
  const parse = s => parseLowresNx(new TextEncoder().encode(s));
  const quotes = n => 'END\nSUB UNUSED\nPRINT "' + '""'.repeat(n) + '"\nEND SUB';
  assert.equal(parse(quotes(4096)).ok, true);
  assert.equal(parse(quotes(4097)).code, "memory_limit");
  const params = n => "END\nSUB UNUSED(" + Array.from({ length: n }, (_, i) => "V" + i).join(",") + ")\nEND SUB";
  assert.equal(parse(params(254)).ok, true);
  assert.equal(parse(params(255)).code, "syntax_error"); // exactly 513 tokens ending with ')'
  const nested = n => "END\nSUB UNUSED\n" + "FOR I=1 TO 3\n".repeat(n) + "NEXT I\n".repeat(n) + "END SUB";
  assert.equal(parse(nested(32)).ok, true);
  assert.equal(parse(nested(33)).code, "stack_overflow");
  assert.equal(parse("CALL F(ABS(1))\nSUB F(V)\nV=3\nEND SUB").ok, false);
  assert.equal(parse("DIM A(3,3)\nCALL F(A(1))\nSUB F(V)\nV=3\nEND SUB").ok, false);
});

test("LowRes NX SUB: resolve all array arguments before entering the body", () => {
  const a = makeAdapter();
  const source = n => new TextEncoder().encode([
    "SIZE=2", "DIM A(SIZE)", "A(1)=9", "X=0", "CALL F(X,A(" + n + "))", "WAIT VBL",
    "SUB F(OUT,IGNORED)", "OUT=1", "END SUB",
  ].join("\n"));
  assert.equal(a.load(source(1)).ok, true);
  assert.equal(a.runFrame().ok, true);
  const state = a.snapshot().envelope.payload.vmState;
  assert.equal(new Map(state.arrays).get("A").data[1], 9);
  assert.equal(new Map(state.vars).get("X"), 1);
  assert.equal(a.load(source(9)).ok, true);
  assert.equal(a.runFrame().code, "index_error");
  assert.equal(new Map(a.snapshot().envelope.payload.vmState.vars).get("X"), 0);
});
