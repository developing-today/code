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

function buildMiniZStory(version, codeBytes, { abbrevSetup = null } = {}) {
  const mult = version === 3 ? 2 : version === 5 ? 4 : 8;
  const headerLen = 64;
  const globalsAddr = 0x40; // 480 bytes -> 0x220
  const abbrevAddr = 0x220; // 64 bytes -> 0x260
  const staticMemBase = 0x260;
  const highMemBase = 0x260;
  const totalLen = Math.ceil((0x280 + codeBytes.length) / mult) * mult;
  const mem = new Uint8Array(Math.max(totalLen, 0x400));
  const view = new DataView(mem.buffer);
  mem[0] = version;
  view.setUint16(0x04, highMemBase, false);
  view.setUint16(0x06, 0x280, false);
  view.setUint16(0x0c, globalsAddr, false);
  view.setUint16(0x0e, staticMemBase, false);
  if (abbrevSetup) {
    view.setUint16(0x18, abbrevAddr, false);
    abbrevSetup(mem, view, abbrevAddr);
  }
  mem.set(codeBytes, 0x280);
  return mem;
}

test("Z-machine bounds self-referential nested abbreviations quickly via shared decode budget (oracle: DoS cap)", () => {
  // Place self-referencing abbreviation string at word address 0x180 (byte 0x300).
  // Encode 16 repetitions of (abbrev 0) -> (c=1, idx=0, c=1) etc.
  const code = [
    0x87, 0x03, 0x00, // print_addr 0x0300 (1OP large)
    0xba,             // quit
  ];
  const story = buildMiniZStory(5, code, {
    abbrevSetup(mem, view, abbrevAddr) {
      const strByteAddr = 0x300;
      view.setUint16(abbrevAddr, strByteAddr / 2, false);
      // 30 words each containing (1, 0, 1) -> abbrev 0 refs; ends with end bit.
      for (let i = 0; i < 30; i++) {
        const end = i === 29 ? 0x8000 : 0;
        const w = end | (1 << 10) | (0 << 5) | 1;
        view.setUint16(strByteAddr + i * 2, w, false);
      }
    },
  });
  const adapter = createZmachineAdapter();
  assert.equal(adapter.load(story, { cartId: "zmachine/abbrev-bomb" }).ok, true);
  const t0 = performance.now();
  const res = adapter.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(res.ok, true);
  assert.ok(elapsed < 100, `nested abbreviation bomb took ${elapsed.toFixed(2)}ms (>= 100ms)`);
});

test("Z-machine restore() validates frames/stack/pc atomically before mutating state (oracle: atomic restore)", () => {
  const adapter = createZmachineAdapter();
  assert.equal(adapter.load(beaconZ5, { cartId: "zmachine/beacon-z5" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const priorPc = adapter.getDiagnostics().pc;

  for (const badFrames of [
    [null],
    [{ returnPc: 100, storeVar: null, stackBase: 0, locals: null, argCount: 0 }],
    [{ returnPc: -1, storeVar: null, stackBase: 0, locals: [], argCount: 0 }],
    [
      { returnPc: 100, storeVar: null, stackBase: 5, locals: [], argCount: 0 },
      { returnPc: 120, storeVar: null, stackBase: 1, locals: [], argCount: 0 },
    ],
    [{ returnPc: 100, storeVar: null, stackBase: 0, locals: [], argCount: 999999 }],
  ]) {
    const mutated = structuredClone(snap.envelope);
    mutated.payload.stack = [0, 0, 0, 0, 0, 0];
    mutated.payload.frames = badFrames;
    const res = adapter.restore(mutated);
    assert.equal(res.ok, false);
    assert.equal(res.code, "invalid_payload");
    assert.equal(adapter.getDiagnostics().pc, priorPc);
  }

  const badPc = structuredClone(snap.envelope);
  badPc.payload.pc = 0x100000;
  assert.equal(adapter.restore(badPc).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Pause guard + 1024-char cap on inputHistory.
  adapter.pause();
  assert.equal(adapter.sendText("look").code, "paused");
  adapter.resume();
  assert.equal(adapter.sendText("z".repeat(2500)).ok, true);
  assert.equal(adapter.getInputHistory()[0].length, 1024);
});

test("Z-machine var-0 peek/replace cannot read or corrupt caller frame, log_shift/art_shift guard |places|>=16, and copy_table handles overlap (oracle: Z-Machine Spec 1.1)", () => {
  // v5 routine layout:
  // 0x280 (main): push 0x1234; call_1s 0x2c0/4 -> g0; print_num g0; print_char ','; pull g1; print_num g1; print_char ',';
  //               log_shift 0x8001, 16 -> g2; log_shift 0x8001, -16 -> g3; art_shift 0x8001, -16 -> g4; art_shift 0x8001, 32 -> g5;
  //               copy_table overlap test -> quit.
  // Callee @ 0x300 (packed = 0x00c0 in v5): 0 locals; load 0 -> g6; store 0, 99; ret g6
  const code = [
    // push 0x1234 (VAR 0x08 -> 0xe8, types 0x3f = large, omit, omit, omit)
    0xe8, 0x3f, 0x12, 0x34,
    // call_1s 0x00c0 -> global 0 (0x10): 1OP large 0x88
    0x88, 0x00, 0xc0, 0x10,
    // print_num g0 (VAR 0x06 -> 0xe6, var=0xbf)
    0xe6, 0xbf, 0x10,
    // print_char ',' (0xe5, small=0x7f)
    0xe5, 0x7f, 44,
    // pull g1 (0x11) (VAR 0x09 -> 0xe9, small=0x7f)
    0xe9, 0x7f, 0x11,
    // print_num g1
    0xe6, 0xbf, 0x11,
    // print_char ','
    0xe5, 0x7f, 44,
    // EXT log_shift 0x8001, 16 -> g2 (0x12): 0xbe, 0x02, 0x1f (large, small)
    0xbe, 0x02, 0x1f, 0x80, 0x01, 16, 0x12,
    // EXT log_shift 0x8001, -16 -> g3 (0x13): 0xbe, 0x02, 0x0f (large, large)
    0xbe, 0x02, 0x0f, 0x80, 0x01, 0xff, 0xf0, 0x13,
    // EXT art_shift 0x8001, -16 -> g4 (0x14)
    0xbe, 0x03, 0x0f, 0x80, 0x01, 0xff, 0xf0, 0x14,
    // EXT art_shift 0x8001, 32 -> g5 (0x15)
    0xbe, 0x03, 0x1f, 0x80, 0x01, 32, 0x15,
    // print_num g2,g3,g4,g5
    0xe6, 0xbf, 0x12, 0xe5, 0x7f, 44,
    0xe6, 0xbf, 0x13, 0xe5, 0x7f, 44,
    0xe6, 0xbf, 0x14, 0xe5, 0x7f, 44,
    0xe6, 0xbf, 0x15, 0xe5, 0x7f, 44,
    // copy_table 0x0100 -> 0x0101 size -3 (overlapping forward): 0xfd, 0x03 (large, large, large, omit)
    0xfd, 0x03, 0x01, 0x00, 0x01, 0x01, 0xff, 0xfd,
    // loadb 0x0102, 0 -> g7 (0x17) (0x10 = long 2OP small,small)
    0xd0, 0x1f, 0x01, 0x02, 0, 0x17,
    // print_num g7
    0xe6, 0xbf, 0x17,
    0xba, // quit
  ];
  const story = buildMiniZStory(5, code);
  // Seed overlapping source bytes at 0x100: [11, 22, 33].
  story[0x100] = 11; story[0x101] = 22; story[0x102] = 33;
  // Callee @ 0x300: 0 locals; load 0 -> g6 (0x16); store 0, 99; ret g6
  story.set([
    0,                 // 0 locals
    0x9e, 0x00, 0x16,  // load 0 -> g6
    0x0d, 0x00, 99,    // store 0, 99 (must NOT overwrite caller's 0x1234!)
    0xab, 0x16,        // ret g6 (0xab = 1OP var ret)
  ], 0x300);

  const adapter = createZmachineAdapter();
  assert.equal(adapter.load(story, { cartId: "zmachine/regression-ops" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  // Expected: callee peeked 0 (not 0x1234=4660), caller pulled 4660,
  // shifts: 0, 0, -1 (0xffff), 0, copy_table size=-3 forward overlap byte[0x102] = 11 (Spec 1.1 §15).
  assert.equal(adapter.getTextOutput(), "0,4660,0,0,-1,0,11");
});

test("Z-machine copy_table with positive size preserves overlapping bytes (oracle: Z-Machine Spec 1.1 §15)", () => {
  const code = [
    // copy_table 0x0100 -> 0x0101 size +3 (overlapping, must NOT corrupt): 0xfd, 0x03
    0xfd, 0x03, 0x01, 0x00, 0x01, 0x01, 0x00, 0x03,
    // loadb 0x0102, 0 -> g0 (0x10)
    0xd0, 0x1f, 0x01, 0x02, 0, 0x10,
    // print_num g0
    0xe6, 0xbf, 0x10,
    0xba, // quit
  ];
  const story = buildMiniZStory(5, code);
  story[0x100] = 11;
  story[0x101] = 22;
  story[0x102] = 33;

  const adapter = createZmachineAdapter();
  assert.equal(adapter.load(story, { cartId: "zmachine/copy-table-pos" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getTextOutput(), "22");
});


