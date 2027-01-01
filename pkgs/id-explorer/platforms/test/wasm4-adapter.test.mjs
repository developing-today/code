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
  assert.equal(diag.memBytes, 65536);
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
  assert.equal(adapter.getDiagnostics().memBytes, 0);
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

// Minimal W3C WASM v1 encoding helpers for targeted regression fixtures.
function lebU32(n) {
  const out = [];
  let v = n >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}
function lebS32(n) {
  const out = [];
  let v = n | 0;
  let more = true;
  while (more) {
    let b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      more = false;
    } else {
      b |= 0x80;
    }
    out.push(b);
  }
  return out;
}
function encName(s) {
  const b = [...new TextEncoder().encode(s)];
  return [...lebU32(b.length), ...b];
}
function wasmSec(id, payload) {
  return [id, ...lebU32(payload.length), ...payload];
}
function buildWasm(sections) {
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...sections.flat()]);
}
function i32Const(n) {
  return [0x41, ...lebS32(n)];
}
function buildStartOnlyModule({ imports = [], body = [], name = "start" }) {
  const types = [[0x60, 0x00, 0x00]]; // type 0: () -> ()
  const importEntries = [];
  for (const imp of imports) {
    if (imp.kind === "mem") {
      importEntries.push([...encName("env"), ...encName("memory"), 0x02, 0x00, 0x01]);
    } else {
      types.push([0x60, ...lebU32(imp.params), ...new Array(imp.params).fill(0x7f), 0x00]);
      importEntries.push([...encName("env"), ...encName(imp.name), 0x00, ...lebU32(types.length - 1)]);
    }
  }
  const typePayload = [...lebU32(types.length), ...types.flat()];
  const importPayload = [...lebU32(importEntries.length), ...importEntries.flat()];
  const funcPayload = [...lebU32(1), 0x00]; // start uses type 0
  const exportPayload = [...lebU32(1), ...encName(name), 0x00, ...lebU32(imports.filter((i) => i.kind !== "mem").length)];
  const fnBody = [0x00, ...body.flat(), 0x0b];
  const codePayload = [...lebU32(1), ...lebU32(fnBody.length), ...fnBody];
  return buildWasm([
    wasmSec(1, typePayload),
    wasmSec(2, importPayload),
    wasmSec(3, funcPayload),
    wasmSec(7, exportPayload),
    wasmSec(10, codePayload),
  ]);
}

test("Contract #3 validate() returns profileId/digest and getDiagnostics() includes all canonical keys (oracle: PROJECT.md Contract #3)", () => {
  const adapter = createWasm4Adapter();
  const v = adapter.validate(beaconBytes);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, adapter.describe().profileId);
  assert.equal(v.profileId, adapter.getDiagnostics().profileId);
  assert.equal(v.profileId, "wasm4-v1");
  assert.equal(v.digest, crypto.createHash("sha256").update(beaconBytes).digest("hex"));
  assert.equal(v.sizeBytes, beaconBytes.length);

  const diagBefore = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diagBefore).ok, true);
  for (const key of [
    "runtimeId",
    "systemId",
    "profileId",
    "guestHash",
    "frameMs",
    "guestMs",
    "abiMs",
    "renderMs",
    "fuelUsed",
    "memBytes",
    "cycles",
    "timers",
    "audioUnderruns",
    "halted",
    "budgetMisses",
  ]) {
    assert.ok(key in diagBefore, `missing diagnostic key '${key}'`);
  }
  assert.equal(diagBefore.guestHash, null);
  assert.equal(diagBefore.halted, true);
  assert.equal(diagBefore.memBytes, 0);
  assert.equal(diagBefore.fuelUsed, 0);
  assert.equal(diagBefore.audioUnderruns, 0);
  assert.equal(diagBefore.timers, 0);
  assert.equal(diagBefore.renderMs, 0);

  assert.equal(adapter.load(beaconBytes, { cartId: "wasm4/beacon" }).ok, true);
  const diagAfter = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diagAfter).ok, true);
  assert.equal(diagAfter.guestHash, v.digest);
  assert.equal(diagAfter.halted, false);
  assert.equal(diagAfter.memBytes, 65536);
});

test("rect() stroke and blit/blitSub() clip oversized and negative inputs in bounded time (oracle: 160x160 viewport clipping invariant)", () => {
  // Build module that calls rect(0, 0, 10_000_000, 10_000_000) with stroke color 4, fill 0.
  const hugeRectWasm = buildStartOnlyModule({
    imports: [
      { kind: "mem" },
      { kind: "func", name: "rect", params: 4 },
    ],
    body: [
      // Set DRAW_COLORS (0x0014) = 0x0040 (fill=0, stroke=4)
      i32Const(0x14),
      i32Const(0x0040),
      [0x3b, 0x01, 0x00], // i32.store16 align=1 offset=0
      i32Const(0),
      i32Const(0),
      i32Const(10_000_000),
      i32Const(10_000_000),
      [0x10, 0x00], // call rect
    ],
  });
  const adapter = createWasm4Adapter();
  const t0 = performance.now();
  const loadRes = adapter.load(hugeRectWasm, { cartId: "wasm4/huge-rect" });
  const elapsedMs = performance.now() - t0;
  assert.equal(loadRes.ok, true);
  assert.ok(elapsedMs < 500, `rect clipping too slow: ${elapsedMs}ms`);
  const frame = adapter.getFrame();
  // Stroke color 4 (default palette[3] = 0x071821) on top-left corner, interior untouched (palette[0] = 0xe0f8cf).
  assert.deepEqual(pixelRgb(frame.rgba, 0, 0), [0x07, 0x18, 0x21, 255]);
  assert.deepEqual(pixelRgb(frame.rgba, 159, 0), [0x07, 0x18, 0x21, 255]);
  assert.deepEqual(pixelRgb(frame.rgba, 0, 159), [0x07, 0x18, 0x21, 255]);
  assert.deepEqual(pixelRgb(frame.rgba, 80, 80), [0xe0, 0xf8, 0xcf, 255]);

  // Build module that calls blit(0, 0, 0, 2000, 2000, 0) and blitSub with negative srcX/srcY and rotate/flip flags.
  const hugeBlitWasm = buildStartOnlyModule({
    imports: [
      { kind: "mem" },
      { kind: "func", name: "blit", params: 6 },
      { kind: "func", name: "blitSub", params: 9 },
    ],
    body: [
      // Write a visible 1bpp byte (0xFF) at ptr 0x2000.
      i32Const(0x2000),
      i32Const(0xff),
      [0x3a, 0x00, 0x00], // i32.store8
      // blit(0x2000, 0, 0, 2000, 2000, 0)
      i32Const(0x2000),
      i32Const(0),
      i32Const(0),
      i32Const(2000),
      i32Const(2000),
      i32Const(0),
      [0x10, 0x00], // call blit
      // blitSub with negative srcX/srcY must safely no-op.
      i32Const(0x2000),
      i32Const(10),
      i32Const(10),
      i32Const(8),
      i32Const(8),
      i32Const(-1),
      i32Const(-1),
      i32Const(8),
      i32Const(0),
      [0x10, 0x01], // call blitSub
      // blitSub with rotate|flipX|flipY|2bpp and negative dstX/dstY clips safely.
      i32Const(0x2000),
      i32Const(-4),
      i32Const(-4),
      i32Const(100_000),
      i32Const(100_000),
      i32Const(0),
      i32Const(0),
      i32Const(100_000),
      i32Const(15), // BLIT_2BPP | FLIP_X | FLIP_Y | ROTATE
      [0x10, 0x01], // call blitSub
    ],
  });
  const t1 = performance.now();
  const blitRes = adapter.load(hugeBlitWasm, { cartId: "wasm4/huge-blit" });
  const blitMs = performance.now() - t1;
  assert.equal(blitRes.ok, true);
  assert.ok(blitMs < 500, `blit clipping too slow: ${blitMs}ms`);
});

test("duplicate env.memory import is rejected pre-compile (oracle: WASM-4 single memory import invariant)", () => {
  const dupMemWasm = buildStartOnlyModule({
    imports: [{ kind: "mem" }, { kind: "mem" }],
  });
  const res = validateWasm4Binary(dupMemWasm);
  assert.equal(res.ok, false);
  assert.equal(res.code, "duplicate_memory_import");
});

test("traceUtf8/traceUtf16 with negative len do not read 256 bytes (oracle: signed length guard)", () => {
  const traceNegWasm = buildStartOnlyModule({
    imports: [
      { kind: "mem" },
      { kind: "func", name: "traceUtf8", params: 2 },
      { kind: "func", name: "traceUtf16", params: 2 },
    ],
    body: [
      // Fill memory[0..7] with 'A' so a buggy >>> 0 conversion would emit non-empty text.
      i32Const(0),
      i32Const(0x41414141),
      [0x36, 0x02, 0x00],
      i32Const(0),
      i32Const(-1),
      [0x10, 0x00], // traceUtf8(0, -1)
      i32Const(0),
      i32Const(-1),
      [0x10, 0x01], // traceUtf16(0, -1)
    ],
  });
  const adapter = createWasm4Adapter();
  assert.equal(adapter.load(traceNegWasm, { cartId: "wasm4/trace-neg" }).ok, true);
  assert.deepEqual(adapter.getTraceEntries(), []);
});

test("trapping start() during load() leaves previously loaded working cartridge intact (oracle: atomic load invariant)", () => {
  const trapStartWasm = buildStartOnlyModule({
    imports: [{ kind: "mem" }],
    body: [[0x00]], // unreachable
  });
  const adapter = createWasm4Adapter();
  assert.equal(adapter.load(beaconBytes, { cartId: "wasm4/beacon" }).ok, true);
  assert.equal(adapter.runFrame().frameCount, 1);
  const prevHash = adapter.getDiagnostics().guestHash;

  const trapRes = adapter.load(trapStartWasm, { cartId: "wasm4/trap" });
  assert.equal(trapRes.ok, false);
  assert.equal(trapRes.code, "wasm_trap");

  const diag = adapter.getDiagnostics();
  assert.equal(diag.loaded, true);
  assert.equal(diag.guestHash, prevHash);
  assert.equal(diag.frameCount, 1);
  assert.equal(adapter.runFrame().frameCount, 2);
});

test("restore() rejects invalid frameCount and non-boolean paused atomically (oracle: strict payload schema)", () => {
  const adapter = createWasm4Adapter();
  assert.equal(adapter.load(beaconBytes, { cartId: "wasm4/beacon" }).ok, true);
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  for (const badPatch of [
    { frameCount: -1 },
    { frameCount: 1.5 },
    { frameCount: "1" },
    { paused: "false" },
    { paused: 1 },
  ]) {
    const mutated = {
      ...snap.envelope,
      payload: { ...snap.envelope.payload, ...badPatch },
    };
    const res = adapter.restore(mutated);
    assert.equal(res.ok, false, `expected reject for ${JSON.stringify(badPatch)}`);
    assert.equal(res.code, "invalid_payload");
  }
  // Prior live frameCount remained untouched.
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.getDiagnostics().paused, false);
});

test("validate() and load() accept ArrayBuffer input and isolate pinned ROM from caller mutation (oracle: Contract #3 binary input parity & pinned ROM immutability against caller mutation)", () => {
  const buf = beaconBytes.buffer.slice(
    beaconBytes.byteOffset,
    beaconBytes.byteOffset + beaconBytes.byteLength
  );
  const adapter = createWasm4Adapter();
  const v = adapter.validate(buf);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, "wasm4-v1");
  assert.equal(v.sizeBytes, beaconBytes.byteLength);

  const loadRes = adapter.load(buf, { cartId: "wasm4/beacon" });
  assert.equal(loadRes.ok, true);
  assert.equal(loadRes.sizeBytes, beaconBytes.byteLength);
  assert.equal(adapter.getDiagnostics().profileId, "wasm4-v1");

  // Caller mutating the original ArrayBuffer after load() must not corrupt pinnedRomBytes.
  new Uint8Array(buf)[0] = 0xff;
  const resetRes = adapter.resetSameRom();
  assert.equal(resetRes.ok, true);
  assert.equal(resetRes.digest, v.digest);
});

test("WASM-4 start and update both honor the caller's smaller fuel budget and preserve the prior cart", () => {
  // Oracle: 32 finite no-ops cannot fit an eight-instruction budget.
  const nop = n => new Array(n).fill(0x01);
  const cart = (name, n) => buildStartOnlyModule({ imports: [{ kind: "mem" }], name, body: nop(n) });
  const adapter = createWasm4Adapter(undefined, { fuel: 8, forceInterpreter: false });
  const good = cart("update", 2);
  assert.equal(adapter.load(good).ok, true);
  const first = adapter.runFrame();
  assert.equal(first.ok, true);
  assert.ok(first.fuelUsed > 0 && first.fuelUsed < 8);
  assert.equal(adapter.getDiagnostics().fuelUsed, first.fuelUsed);
  const stopped = adapter.load(cart("start", 32));
  assert.equal(stopped.code, "fuel_exhausted");
  assert.equal(stopped.fuelUsed, 8);
  assert.equal(adapter.getDiagnostics().fuelUsed, first.fuelUsed);
  assert.equal(adapter.getDiagnostics().guestHash, sha256Hex(good));
  assert.equal(adapter.runFrame().frameCount, 2);
  assert.equal(adapter.load(cart("update", 32)).ok, true);
  assert.equal(adapter.runFrame().code, "fuel_exhausted");
  const diag = adapter.getDiagnostics();
  assert.equal(diag.fuelUsed, 8);
  assert.equal(diag.frameCount, 0);
  assert.equal(diag.paused, true);
});

test("WASM-4 defaults to finite metering even for an unbounded override", () => {
  // Oracle: a measured frame charge lies inside the published profile budget.
  for (const fuel of [undefined, Infinity, 2 ** 31]) {
    const adapter = createWasm4Adapter(undefined, { fuel });
    assert.equal(adapter.load(beaconBytes).ok, true);
    const frame = adapter.runFrame();
    assert.equal(frame.ok, true);
    assert.ok(frame.fuelUsed > 0 && frame.fuelUsed <= adapter.describe().limits.maxFuelPerFrame);
  }
});
