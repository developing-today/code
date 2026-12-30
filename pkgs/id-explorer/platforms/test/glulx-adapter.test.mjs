import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createGlulxAdapter,
  validateGlulxCoreWasm,
  validateGlulxStory,
  GLULX_PREVIEW_WIDTH,
  GLULX_PREVIEW_HEIGHT,
} from "../adapters/glulx.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/glulx");
const coreWasmBytes = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "core/glulx_core.wasm")));
const badImportWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-import.wasm")));
const oversizedMemWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "oversized-mem.wasm")));
const startSectionWasm = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "start-section.wasm")));
const beaconUlx = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.ulx")));
const beaconBlorb = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "beacon.gblorb")));
const badBlorb = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-blorb.gblorb")));
const infUlx = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "infinite-loop.ulx")));
const badMagic = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-magic.ulx")));
const badVersion = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "bad-version.ulx")));
const truncated = new Uint8Array(fs.readFileSync(path.join(fixturesDir, "truncated.ulx")));
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

test("Glulx adapter satisfies Contract #3 with honest turn stepMode and browser-wasm-sync tier (oracle: adapter-contract.mjs)", () => {
  const adapter = createGlulxAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "glulx");
  assert.equal(desc.profileId, "glulx-v3");
  assert.equal(desc.capabilities.display, "text-stream");
  assert.equal(desc.capabilities.stepMode, "turn");
  assert.equal(desc.cabinetRoute, "/try/system/glulx/");

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(diag.instructionStep, false);

  // Lazy instantiation: load() without coreWasmBytes fails closed with missing_core_wasm.
  const noCoreRes = adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" });
  assert.equal(noCoreRes.ok, false);
  assert.equal(noCoreRes.code, "missing_core_wasm");
});

test("Glulx Zig WASM core is import-free (plaza_abi_version === 1) and rejects negative WASM fixtures (oracle: Contract #2)", () => {
  const val = validateGlulxCoreWasm(coreWasmBytes);
  assert.equal(val.ok, true);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  assert.equal(validateGlulxCoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateGlulxCoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateGlulxCoreWasm(startSectionWasm).code, "start_section_forbidden");

  const adapter = createGlulxAdapter();
  assert.equal(adapter.load(beaconUlx, { coreWasmBytes: badImportWasm }).code, "imports_forbidden");
  assert.equal(adapter.load(beaconUlx, { coreWasmBytes: oversizedMemWasm }).code, "memory_too_large");
  assert.equal(adapter.load(beaconUlx, { coreWasmBytes: startSectionWasm }).code, "start_section_forbidden");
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
    const adapter = createGlulxAdapter({ coreWasmBytes });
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
    assert.equal(typeof snap.envelope.payload.stateBase64, "string");
    assert.equal(typeof snap.envelope.payload.stateSha256, "string");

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
  const adapter = createGlulxAdapter({ coreWasmBytes });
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
  const callCode = [0xc1, 0, 0, 0x30, 0x33, 0x00, 0x00, 0x00, 0x01, 0x00, 0x0f, 0xff, 0xff, 0xff];
  const a1 = createGlulxAdapter({ coreWasmBytes });
  assert.equal(a1.load(buildMiniUlx(callCode)).ok, true);
  const r1 = a1.runFrame();
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "invalid_argc");

  const glkCode = [0xc1, 0, 0, 0x81, 0x30, 0x33, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0f, 0xff, 0xff, 0xff];
  const a2 = createGlulxAdapter({ coreWasmBytes });
  assert.equal(a2.load(buildMiniUlx(glkCode)).ok, true);
  const r2 = a2.runFrame();
  assert.equal(r2.ok, false);
  assert.equal(r2.code, "invalid_argc");
});

test("Glulx load() is atomic when STARTFUNC is malformed or locals are unterminated (oracle: atomic load)", () => {
  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const priorText = adapter.getTextOutput();
  const priorHash = adapter.getDiagnostics().guestHash;

  const badType = buildMiniUlx([0x00, 0x00, 0x00]);
  const r1 = adapter.load(badType);
  assert.equal(r1.ok, false);
  assert.equal(r1.code, "invalid_function_type");
  assert.equal(adapter.getDiagnostics().guestHash, priorHash);
  assert.equal(adapter.getTextOutput(), priorText);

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
    0xc1, 4, 2, 0, 0,
    0x40, 0x81, 42,
    0x81, 0x30, 0x11, 0x09, 0x2c, 1, 0,
    0x40, 0x81, 77,
    0x81, 0x30, 0x11, 0x00, 0x47, 1,
    0x81, 0x30, 0x01, 0x09, 0x48, 4,
    0x71, 0x09, 0,
    0x70, 0x01, 44,
    0x71, 0x09, 4,
    0x81, 0x20,
  ];
  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(buildMiniUlx(code)).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getTextOutput(), "42,77");
});

test("Glulx restore() rejects 0-byte mem, invalid sp/fp, and corrupt binary state atomically, and sendText caps inputHistory at 1024 chars (oracle: bounds)", () => {
  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const priorPc = adapter.getDiagnostics().pc;

  const rawBytes = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));

  const mutateAndRestore = (mutator) => {
    const copy = new Uint8Array(rawBytes);
    mutator(copy, new DataView(copy.buffer));
    const env = structuredClone(snap.envelope);
    env.payload.stateBase64 = Buffer.from(copy).toString("base64");
    env.payload.stateSha256 = sha256Hex(copy);
    return adapter.restore(env);
  };

  // Hash mismatch rejected atomically
  const badHash = structuredClone(snap.envelope);
  badHash.payload.stateSha256 = "0".repeat(64);
  assert.equal(adapter.restore(badHash).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // 0-byte mem_len (offset 8, u32 LE)
  assert.equal(mutateAndRestore((_, dv) => { dv.setUint32(8, 0, true); }).code, "invalid_payload_size");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Invalid sp > stack_len (offset 16, u32 LE)
  assert.equal(mutateAndRestore((_, dv) => { dv.setUint32(16, 0x100000, true); }).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Invalid fp > localsPos (offset 20 = fp, offset 24 = localsPos)
  assert.equal(mutateAndRestore((_, dv) => { dv.setUint32(20, dv.getUint32(24, true) + 4, true); }).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Bad magic
  assert.equal(mutateAndRestore((b) => { b[0] = 0x00; }).code, "invalid_payload");
  assert.equal(adapter.getDiagnostics().pc, priorPc);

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
  const story = buildMiniUlx(
    [
      0xc1, 4, 2, 0, 0,
      0x40, 0x91, 100, 0,
      0x40, 0x81, 99,
      0x81, 0x62, 0x12, 0x91, 0x01, 0x80, 7, 5, 4,
      0x71, 0x09, 4,
      0x70, 0x01, 44,
      0x71, 0x09, 0,
      0x70, 0x01, 44,
      0x71, 0x08,
      0x81, 0x20,
    ],
    { startFunc: 0x100 },
  );
  story.set(
    [
      0xc1, 4, 3, 0, 0,
      0x40, 0x89, 4,
      0x81, 0x61, 0x92, 0x08, 0x01, 0xc0, 0,
      0x10, 0x88, 0x09, 8,
      0x31, 0x09, 8,
    ],
    0x180,
  );
  story.set(
    [
      0xc1, 4, 1, 0, 0,
      0x12, 0x19, 0x09, 0, 2, 0,
      0x31, 0x09, 0,
    ],
    0x1c0,
  );

  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(story, { cartId: "glulx/nested-calls" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, true);
  assert.equal(adapter.getTextOutput(), "19,100,99");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Glulx restore() rejects unaligned fp/localsPos/va, shallow fp at callDepth>=2, and >64 windows atomically (oracle: frame invariants)", () => {
  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(beaconUlx, { cartId: "glulx/beacon-ulx" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const priorPc = adapter.getDiagnostics().pc;

  const rawBytes = new Uint8Array(Buffer.from(snap.envelope.payload.stateBase64, "base64"));
  const mutateAndRestore = (mutator) => {
    const copy = new Uint8Array(rawBytes);
    mutator(copy, new DataView(copy.buffer));
    const env = structuredClone(snap.envelope);
    env.payload.stateBase64 = Buffer.from(copy).toString("base64");
    env.payload.stateSha256 = sha256Hex(copy);
    return adapter.restore(env);
  };

  // Unaligned fp=1, localsPos=9, va=12
  assert.equal(
    mutateAndRestore((_, dv) => {
      dv.setUint32(20, 1, true);
      dv.setUint32(24, 9, true);
      dv.setUint32(28, 12, true);
      dv.setUint32(16, Math.max(dv.getUint32(16, true), 16), true);
    }).code,
    "invalid_payload"
  );
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Unaligned localsPos only
  assert.equal(
    mutateAndRestore((_, dv) => {
      const fpVal = dv.getUint32(20, true);
      dv.setUint32(24, fpVal + 2, true);
      dv.setUint32(28, fpVal + 4, true);
      dv.setUint32(16, Math.max(dv.getUint32(16, true), fpVal + 4), true);
    }).code,
    "invalid_payload"
  );
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Unaligned va only
  assert.equal(
    mutateAndRestore((_, dv) => {
      const lpVal = dv.getUint32(24, true);
      dv.setUint32(28, lpVal + 2, true);
      dv.setUint32(16, Math.max(dv.getUint32(16, true), lpVal + 4), true);
    }).code,
    "invalid_payload"
  );
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // callDepth: 2 with fp: 0 (no space for 16-byte call stub)
  assert.equal(
    mutateAndRestore((_, dv) => {
      dv.setUint32(36, 2, true);
      dv.setUint32(20, 0, true);
    }).code,
    "invalid_payload"
  );
  assert.equal(adapter.getDiagnostics().pc, priorPc);

  // Too many windows (> 64) (offset 52 = windows_len)
  assert.equal(
    mutateAndRestore((_, dv) => {
      dv.setUint32(52, 65, true);
    }).code,
    "invalid_payload"
  );
  assert.equal(adapter.getDiagnostics().pc, priorPc);
});

test("Glulx sendText() caps textOutput echo as well as inputHistory on 20 KB input (oracle: GLULX_MAX_INPUT_LINE_CHARS=1024)", () => {
  const adapter = createGlulxAdapter({ coreWasmBytes });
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
    0xc1, 4, 1, 0, 0,
    0x81, 0x30, 0x01, 0x08, 0x23,
    0x71, 0x08,
    0x70, 0x01, 44,
    0x10, 0x19, 0x09, 0, 1, 0,
    0x26, 0x19, 0x01, 0, 70, 0xec,
    0x81, 0x20,
  ];
  const adapter = createGlulxAdapter({ coreWasmBytes });
  assert.equal(adapter.load(buildMiniUlx(code), { cartId: "glulx/window-cap" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  const ids = adapter.getTextOutput().split(",").filter(Boolean).map(Number);
  assert.equal(ids.length, 70);
  assert.deepEqual(ids.slice(0, 64), Array.from({ length: 64 }, (_, i) => i + 1));
  assert.deepEqual(ids.slice(64), [0, 0, 0, 0, 0, 0]);

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(snap.envelope.payload.windowsCount, 64);

  assert.deepEqual(adapter.restore(snap.envelope), { ok: true });
});
