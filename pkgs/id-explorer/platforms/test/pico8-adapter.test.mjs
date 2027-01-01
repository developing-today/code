import test from "node:test";
import { validateCartridgeArtifact } from "../cartridge-compiler.mjs";
import { deflateSync } from "node:zlib";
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
  PICO8_SYSTEM_DESCRIPTOR,
  createPico8Adapter as rawCreatePico8Adapter,
  parseP8Cartridge,
  validatePico8CoreWasm,
} from "../adapters/pico8.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/pico8");
const adapterPath = path.resolve(here, "../adapters/pico8.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const coreWasmBytes = readFixture("core/pico8_core.wasm");
const createPico8Adapter = (arg1, arg2) => {
  if (arg1 === undefined) return rawCreatePico8Adapter({ coreWasmBytes });
  if (arg1 && typeof arg1 === "object" && "systemId" in arg1) {
    return rawCreatePico8Adapter(arg1, { coreWasmBytes, ...(arg2 || {}) });
  }
  return rawCreatePico8Adapter({ coreWasmBytes, ...(arg1 || {}) });
};
const beaconBytes = readFixture("beacon.p8");
const multicartBytes = readFixture("multicart.p8");
const badHeaderBytes = readFixture("bad-header.p8");
const infiniteLoopBytes = readFixture("infinite-loop.p8");
const sandboxEscapeBytes = readFixture("sandbox-escape.p8");
const fakeBombPngBytes = readFixture("fake-bomb.p8.png");
const validContainerPngBytes = readFixture("valid-container.p8.png");
const badPngBytes = readFixture("bad-png.p8.png");

const encodeP8 = (lua, extra = "") =>
  new TextEncoder().encode(`pico-8 cartridge\nversion 41\n__lua__\n${lua}\n${extra}`);

function pixelRgba(rgba, x, y) {
  const idx = (y * 128 + x) * 4;
  return [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
}

test("PICO-8 descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(PICO8_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/pico8/");
  assert.equal(descRes.value.capabilities.stepMode, "frame");

  const adapter = createPico8Adapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.stepMode, "frame");
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.loaded, false);
  assert.equal(diag.guestHash, null);
});

test("PICO-8 fixture manifest validates cleanly and matches beacon.p8 digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(beaconBytes));
  assert.equal(manifest[0].sizeBytes, beaconBytes.length);
});

test("PICO-8 adapter source contains no forbidden host APIs or third-party code (oracle: M0 licensing & sandbox policy)", () => {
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
    /\bstackoverflow\b/i,
    /\bao\.[ch]\b/,
  ]) {
    assert.equal(banned.test(src), false, `adapter matched banned pattern ${banned}`);
  }
});

test("beacon.p8 parses sections, renders 128x128 primitives/sprites/map, handles btn/btnp, and persists cartdata (oracle: beacon.p8 coordinates & palette)", () => {
  const parsed = parseP8Cartridge(beaconBytes);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.flags[1], 1);
  assert.equal(parsed.map[0], 1);

  const adapter = createPico8Adapter();
  assert.equal(adapter.load(beaconBytes, { cartId: "pico8/beacon" }).ok, true);
  assert.deepEqual(adapter.getTraceEntries(), ["pico8:beacon:init"]);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.ran, true);
  assert.equal(f1.frameCount, 1);
  assert.equal(f1.frameDirty, true);

  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 128);
  assert.equal(frame1.height, 128);
  assert.equal(frame1.rgba.length, 128 * 128 * 4);

  // Background color 1 = #1d2b53
  assert.deepEqual(pixelRgba(frame1.rgba, 120, 120), [0x1d, 0x2b, 0x53, 255]);
  // rectfill(10,12,29,23,3) + rect(...,7): border white (#fff1e8), interior dark green (#008751)
  assert.deepEqual(pixelRgba(frame1.rgba, 10, 12), [0xff, 0xf1, 0xe8, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 15, 17), [0x00, 0x87, 0x51, 255]);
  // circfill(96,24,8,12): center blue (#29adff)
  assert.deepEqual(pixelRgba(frame1.rgba, 96, 24), [0x29, 0xad, 0xff, 255]);
  // ovalfill(56,72,100,96,8) + oval(...,7): center red (#ff004d), top/bottom/left/right white border
  assert.deepEqual(pixelRgba(frame1.rgba, 78, 84), [0xff, 0x00, 0x4d, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 78, 72), [0xff, 0xf1, 0xe8, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 78, 96), [0xff, 0xf1, 0xe8, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 56, 84), [0xff, 0xf1, 0xe8, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 100, 84), [0xff, 0xf1, 0xe8, 255]);
  // spr(1, 32, 40): diamond center (35,43) yellow (#ffec27)
  assert.deepEqual(pixelRgba(frame1.rgba, 35, 43), [0xff, 0xec, 0x27, 255]);

  // Move right + O button (z): updates x by +2, increments cartdata[0], records muted sfx.
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("z"), true);
  adapter.runFrame();
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2.rgba, 37, 43), [0xff, 0xec, 0x27, 255]);
  assert.equal(adapter.getCartdata()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  // Holding O does not re-trigger btnp(4).
  adapter.runFrame();
  assert.equal(adapter.getCartdata()[0], 1);

  // resetSameRom preserves cartdata by default.
  assert.equal(adapter.resetSameRom({ preserveCartData: true }).ok, true);
  assert.equal(adapter.getCartdata()[0], 1);
  assert.equal(adapter.resetSameRom({ preserveCartData: false }).ok, true);
  assert.equal(adapter.getCartdata()[0], 0);
});

test("midpoint ellipse oval and ovalfill stay strictly inside bounding box and are symmetric (oracle: ellipse equation (x/a)^2 + (y/b)^2 <= 1)", () => {
  const cart = encodeP8(`function _draw()
 cls(0)
 ovalfill(20, 30, 61, 55, 8)
 oval(20, 30, 61, 55, 7)
 oval(80, 10, 80, 10, 11)
 oval(85, 10, 95, 10, 10)
 oval(100, 10, 100, 20, 12)
end`);
  const adapter = createPico8Adapter();
  assert.equal(adapter.load(cart).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const { rgba } = adapter.getFrame();

  // Check bounding box extents are untouched outside [20..61] x [30..55] (except degenerate shapes at x>=80).
  for (let y = 25; y <= 60; y++) {
    for (let x = 15; x <= 66; x++) {
      const [r, g, b] = pixelRgba(rgba, x, y);
      const lit = r !== 0 || g !== 0 || b !== 0;
      if (x < 20 || x > 61 || y < 30 || y > 55) {
        assert.equal(lit, false, `pixel leaked outside ellipse bbox at (${x},${y})`);
      }
    }
  }
  // Check 4-way mirror symmetry inside [20..61] x [30..55].
  for (let y = 30; y <= 55; y++) {
    for (let x = 20; x <= 61; x++) {
      const mx = 61 - (x - 20);
      const my = 55 - (y - 30);
      assert.deepEqual(pixelRgba(rgba, x, y), pixelRgba(rgba, mx, y), `horizontal asymmetry at (${x},${y})`);
      assert.deepEqual(pixelRgba(rgba, x, y), pixelRgba(rgba, x, my), `vertical asymmetry at (${x},${y})`);
    }
  }
  // Degenerate point, horizontal line, vertical line.
  assert.deepEqual(pixelRgba(rgba, 80, 10), [0x00, 0xe4, 0x36, 255]);
  assert.deepEqual(pixelRgba(rgba, 90, 10), [0xff, 0xec, 0x27, 255]);
  assert.deepEqual(pixelRgba(rgba, 100, 15), [0x29, 0xad, 0xff, 255]);
});

test("PICO-8 negative fixtures and .p8.png anti-bomb checks fail closed (oracle: .p8 & PNG container specs)", () => {
  const adapter = createPico8Adapter();
  assert.equal(adapter.validate(new Uint8Array(0)).code, "empty_cartridge");
  assert.equal(adapter.validate(new Uint8Array(262145)).code, "rom_too_large");
  assert.equal(adapter.validate(multicartBytes).code, "unsupported_multicart");
  assert.equal(adapter.validate(badHeaderBytes).code, "invalid_header");
  assert.equal(adapter.validate(fakeBombPngBytes).code, "decompression_bomb");
  assert.equal(adapter.validate(validContainerPngBytes).code, "invalid_png");
  assert.equal(adapter.validate(badPngBytes).code, "invalid_png");

  const badGfx = encodeP8("cls(0)", "__gfx__\nzzzz\n");
  assert.equal(adapter.validate(badGfx).code, "malformed_section");
  const badSyntax = encodeP8("function _draw(");
  assert.equal(adapter.validate(badSyntax).code, "syntax_error");
});

test("PICO-8 Lua sandbox enforces bounds, blocks prototype escape, and implements PICO-8 syntax/API (oracle: PICO-8 manual)", () => {
  const a1 = createPico8Adapter();
  assert.equal(a1.load(infiniteLoopBytes).ok, true);
  assert.equal(a1.runFrame().code, "fuel_exhausted");
  assert.equal(a1.getDiagnostics().paused, true);

  const a2 = createPico8Adapter();
  assert.equal(a2.load(sandboxEscapeBytes).ok, true);
  assert.equal(a2.runFrame().code, "runtime_error");

  // Exercise PICO-8 extensions: // comments, !=, +=, \= floor div, single-line if, sin/cos/atan2 turns, pal/palt, add/del/all.
  const extCart = encodeP8(`// header comment
function _init()
 local list = {}
 add(list, 10)
 add(list, 20)
 add(list, 30)
 del(list, 20)
 local sum = 0
 for v in all(list) do sum += v end
 if (sum != 40) printh("bad_sum")
 local q = 7 \\ 2
 if (q == 3) printh("div_ok") else printh("div_bad")
 // PICO-8 sin(0.25) == -1, cos(0.25) ~= 0, atan2(0, -1) == 0.25
 if (abs(sin(0.25) - (-1)) < 0.001) printh("sin_ok")
 if (abs(atan2(0, -1) - 0.25) < 0.001) printh("atan2_ok")
 local t = {}
 t["__proto__"] = 1
 t.constructor = 2
 if (globalThis == nil and process == nil and require == nil) printh("sandbox_ok")
 srand(123)
 color_idx = flr(rnd(15)) + 1
end
function _draw()
 pal(1, 8, 0)
 cls(2)
 pset(0, 0, 1)
 pal(2, 11, 1)
end`);
  const a3 = createPico8Adapter();
  assert.equal(a3.load(extCart).ok, true);
  assert.equal(a3.runFrame().ok, true);
  assert.equal(({}).constructor === 2, false);
  assert.deepEqual(a3.getTraceEntries(), ["div_ok", "sin_ok", "atan2_ok", "sandbox_ok"]);
  // Draw palette pal(1, 8, 0) maps pset(0,0,1) -> color 8 (red #ff004d).
  assert.deepEqual(pixelRgba(a3.getFrame().rgba, 0, 0), [0xff, 0x00, 0x4d, 255]);
  // Screen palette pal(2, 11, 1) maps cls(2) -> color 11 (green #00e436).
  assert.deepEqual(pixelRgba(a3.getFrame().rgba, 1, 0), [0x00, 0xe4, 0x36, 255]);
});

test("PICO-8 snapshot/restore round-trips through JSON and enforces Contract #4 isolation (oracle: save-envelope.mjs)", () => {
  const adapter = createPico8Adapter();
  adapter.load(beaconBytes, { cartId: "pico8/beacon" });
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const savedHash = sha256Hex(adapter.getFrame().rgba);
  const wire = JSON.parse(JSON.stringify(snap.envelope));

  assert.equal(adapter.restore({ ...wire, systemId: "tic80" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...wire, sha256: "f".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.restore({ ...wire, stateVersion: 4 }).code, "unsupported_state_version");

  adapter.keyUp("z");
  adapter.runFrame();
  assert.equal(adapter.getDiagnostics().frameCount, 2);
  assert.equal(adapter.restore(wire).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.getCartdata()[0], 1);
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedHash);
});

test("PICO-8 execution is deterministic across fresh adapter instances (oracle: seeded PRNG & fixed step clock)", () => {
  const cart = encodeP8(`function _init()
 srand(99)
end
function _draw()
 cls(0)
 for i=1,16 do
  pset(flr(rnd(128)), flr(rnd(128)), (i % 15) + 1)
 end
end`);
  const a1 = createPico8Adapter();
  const a2 = createPico8Adapter();
  assert.equal(a1.load(cart).ok, true);
  assert.equal(a2.load(cart).ok, true);
  for (let i = 0; i < 5; i++) {
    assert.equal(a1.runFrame().ok, true);
    assert.equal(a2.runFrame().ok, true);
  }
  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(a2.getFrame().rgba));
});

const CRC32_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  CRC32_TABLE[n] = c >>> 0;
}
function testCrc32(bytes, start, end) {
  let c = 0xffffffff;
  for (let i = start; i < end; i++) c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function makeTestPng(width, height, idatPayload, { corruptCrc = false } = {}) {
  const sig = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const chunk = (type, data, bad = false) => {
    const out = new Uint8Array(12 + data.length);
    const v = new DataView(out.buffer);
    v.setUint32(0, data.length, false);
    for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    const crc = testCrc32(out, 4, 8 + data.length) ^ (bad ? 1 : 0);
    v.setUint32(8 + data.length, crc >>> 0, false);
    return out;
  };
  const ihdr = new Uint8Array(13);
  const iv = new DataView(ihdr.buffer);
  iv.setUint32(0, width, false);
  iv.setUint32(4, height, false);
  ihdr[8] = 8; ihdr[9] = 6;
  const parts = [sig, chunk("IHDR", ihdr, corruptCrc)];
  if (Array.isArray(idatPayload)) {
    for (const piece of idatPayload) parts.push(chunk("IDAT", piece));
  } else if (idatPayload !== null) parts.push(chunk("IDAT", idatPayload));
  parts.push(chunk("IEND", new Uint8Array(0)));
  const total = parts.reduce((s, p) => s + p.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) { out.set(p, off); off += p.length; }
  return out;
}

test("PICO-8 post-restore runFrame matches direct execution without teleportation and rejects corrupt saves atomically (oracle: direct reference run)", () => {
  const ref = createPico8Adapter();
  assert.equal(ref.load(beaconBytes, { cartId: "pico8/beacon" }).ok, true);
  ref.keyDown("ArrowRight");
  ref.keyDown("z");
  assert.equal(ref.runFrame().ok, true);
  ref.keyUp("ArrowRight");
  ref.keyUp("z");
  assert.equal(ref.runFrame().ok, true);
  const refFrame2Hash = sha256Hex(ref.getFrame().rgba);

  const a = createPico8Adapter();
  assert.equal(a.load(beaconBytes, { cartId: "pico8/beacon" }).ok, true);
  a.keyDown("ArrowRight");
  a.keyDown("z");
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const wire = JSON.parse(JSON.stringify(snap.envelope));

  a.keyUp("z");
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getDiagnostics().frameCount, 3);
  const frame3Hash = sha256Hex(a.getFrame().rgba);
  assert.notEqual(frame3Hash, refFrame2Hash);

  // Reject corrupt buttons, rng, and VM heap IDs atomically.
  const badButtons = structuredClone(wire);
  badButtons.payload.buttons = "bad";
  assert.equal(a.restore(badButtons).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);
  assert.equal(sha256Hex(a.getFrame().rgba), frame3Hash);

  const badRng = structuredClone(wire);
  badRng.payload.rng = "nope";
  assert.equal(a.restore(badRng).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  const badFuncId = structuredClone(wire);
  badFuncId.payload.vmState.closures[0].funcId = 9999;
  assert.equal(a.restore(badFuncId).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  const badTableId = structuredClone(wire);
  badTableId.payload.vmState.globals.push(["badtbl", ["tbl", 42]]);
  assert.equal(a.restore(badTableId).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  // Restore succeeds and next frame matches direct execution byte-for-byte.
  assert.equal(a.restore(wire).ok, true);
  assert.equal(a.getDiagnostics().frameCount, 1);
  a.keyUp("ArrowRight");
  a.keyUp("z");
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getDiagnostics().frameCount, 2);
  assert.equal(sha256Hex(a.getFrame().rgba), refFrame2Hash);
});

test("PICO-8 clips extreme/non-finite draw calls including huge ovals and clamps ord() (oracle: DoS & latency bounds)", () => {
  const cart = encodeP8(`function _draw()
 cls(0)
 line(-1e9, -1e9, 1e9, 1e9, 1)
 line(0/0, 0, 10, 1/0, 2)
 rect(-1e9, -1e9, 1e9, 1e9, 3)
 rectfill(-1e9, -1e9, 1e9, 1e9, 4)
 circ(0, 0, 1e9, 5)
 circfill(0, 0, 1e9, 6)
 oval(0, 0, 10, 1000000000, 7)
 ovalfill(-1000000000, 0, 10, 10, 8)
 local c = ord("a", 1, 1000000000)
 if (c != 97) printh("bad_ord")
end`);
  const a = createPico8Adapter();
  assert.equal(a.load(cart).ok, true);
  const t0 = performance.now();
  const res = a.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(res.ok, true);
  assert.ok(elapsed < 250, `extreme PICO-8 draw/ord calls took ${elapsed}ms`);
  assert.deepEqual(a.getTraceEntries(), []);
});

test("PICO-8 validate() returns profileId, step() halts after fuel_exhausted, and .p8.png rejects 0-IDAT, small-IDAT bomb, and bad CRC (oracle: Contract #3 & PNG spec)", () => {
  const adapter = createPico8Adapter();
  const v = adapter.validate(beaconBytes);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, "pico8-v1");

  // step() after fuel_exhausted returns { ok: true, ran: false } instead of re-burning fuel.
  const aLoop = createPico8Adapter();
  assert.equal(aLoop.load(infiniteLoopBytes).ok, true);
  assert.equal(aLoop.runFrame().code, "fuel_exhausted");
  assert.equal(aLoop.getDiagnostics().halted, true);
  const afterStep = aLoop.step();
  assert.equal(afterStep.ok, true);
  assert.equal(afterStep.ran, false);

  // .p8.png negative checks with real CRCs except the bad-CRC case.
  assert.equal(adapter.validate(makeTestPng(16, 16, null)).code, "invalid_png");
  assert.equal(adapter.validate(makeTestPng(1000, 1000, new Uint8Array(10))).code, "decompression_bomb");
  assert.equal(adapter.validate(makeTestPng(160, 205, new Uint8Array(1024), { corruptCrc: true })).code, "invalid_png");
  assert.equal(adapter.validate(makeTestPng(160, 205, new Uint8Array(1024))).code, "invalid_png");
});

test("PICO-8 parser and API handle long-bracket comments, inline #include, version anchor, bad hex/bin, scientific notation, palt(mask), if..end, pget NaN, and all()+del() (oracle: PICO-8 manual)", () => {
  const adapter = createPico8Adapter();

  // Inline #include rejected after stripping comments/strings.
  assert.equal(adapter.validate(encodeP8("x=1; #include foo.p8")).code, "unsupported_multicart");
  // #include inside --[=[ ... ]=] long comment is ignored.
  assert.equal(adapter.validate(encodeP8("--[=[\n#include foo.p8\n]=]\nfunction _draw() cls(0) end")).ok, true);
  // Trailing junk on version line rejected.
  assert.equal(adapter.validate(new TextEncoder().encode("pico-8 cartridge\nversion 41 extra\n__lua__\n")).code, "invalid_header");
  // Malformed 0x / 0b literals rejected.
  assert.equal(adapter.validate(encodeP8("local a = 0x")).code, "syntax_error");
  assert.equal(adapter.validate(encodeP8("local b = 0b")).code, "syntax_error");

  // Scientific notation, 1-arg palt(mask), if (cond) stmt end, pget(0/0, 0)==0, all()+del() deleting every element.
  const cart = encodeP8(`function _init()
 local n1 = 1e3
 local n2 = 1.5e-2
 if (n1 == 1000) printh("sci_ok") end
 if (n2 == 0.015) printh("sci2_ok") else printh("sci2_bad") end
 if (pget(0/0, 0) == 0) printh("pget_nan_ok")
 local t = {10, 20, 30, 40}
 for v in all(t) do del(t, v) end
 if (#t == 0) printh("all_del_ok")
 palt(0x0002)
end
function _draw()
 cls(0)
end`);
  const a = createPico8Adapter();
  assert.equal(a.load(cart).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(a.getTraceEntries(), ["sci_ok", "sci2_ok", "pget_nan_ok", "all_del_ok"]);
});

test("PICO-8 Round 3: clip() round-trips, deli(t, NaN), PNG framing, and duplicate vmState table keys (oracle: snapshot invariant, PICO-8 manual & PNG spec)", () => {
  // clip(1000, 0, 10, 10) and clip(0/0, 0, 10, 10) must snapshot & restore cleanly.
  for (const clipCall of ["clip(1000, 0, 10, 10)", "clip(0/0, 0, 10, 10)"]) {
    const cart = encodeP8(`function _draw()\n cls(0)\n ${clipCall}\nend`);
    const a = createPico8Adapter();
    assert.equal(a.load(cart).ok, true);
    assert.equal(a.runFrame().ok, true);
    const snap = a.snapshot();
    assert.equal(snap.ok, true, `${clipCall} snapshot failed`);
    const wire = JSON.parse(JSON.stringify(snap.envelope));
    assert.equal(a.restore(wire).ok, true, `${clipCall} restore failed`);
  }

  // deli({10,20,30}, 0/0) must return nil and leave #t === 3.
  const deliCart = encodeP8(`function _init()
 local t = {10, 20, 30}
 local r = deli(t, 0/0)
 if (r == nil and #t == 3) printh("deli_nan_ok") else printh("deli_nan_bad") end
end
function _draw() cls(0) end`);
  const aDeli = createPico8Adapter();
  assert.equal(aDeli.load(deliCart).ok, true);
  assert.equal(aDeli.runFrame().ok, true);
  assert.deepEqual(aDeli.getTraceEntries(), ["deli_nan_ok"]);

  // PNG trailing bytes after IEND and duplicate IHDR must be rejected as invalid_png.
  const adapter = createPico8Adapter();
  const basePng = makeTestPng(160, 205, new Uint8Array(1024));
  const trailingPng = new Uint8Array(basePng.length + 1);
  trailingPng.set(basePng, 0);
  trailingPng[basePng.length] = 0x42;
  assert.equal(adapter.validate(trailingPng).code, "invalid_png");

  // Insert a duplicate valid IHDR chunk immediately after the first IHDR chunk (8-byte sig + 25-byte IHDR = 33).
  const firstIhdrChunk = basePng.slice(8, 33);
  const dupIhdrPng = new Uint8Array(basePng.length + firstIhdrChunk.length);
  dupIhdrPng.set(basePng.subarray(0, 33), 0);
  dupIhdrPng.set(firstIhdrChunk, 33);
  dupIhdrPng.set(basePng.subarray(33), 33 + firstIhdrChunk.length);
  assert.equal(adapter.validate(dupIhdrPng).code, "invalid_png");

  // Duplicate keys in vmState.tables[0] must be rejected with invalid_payload.
  const tblCart = encodeP8("tbl = { a = 1 }\nfunction _draw()\n tbl.a = tbl.a + 1\nend");
  const aTbl = createPico8Adapter();
  assert.equal(aTbl.load(tblCart).ok, true);
  assert.equal(aTbl.runFrame().ok, true);
  const snapTbl = aTbl.snapshot();
  assert.equal(snapTbl.ok, true);
  const dupWire = JSON.parse(JSON.stringify(snapTbl.envelope));
  assert.ok(dupWire.payload.vmState.tables.length >= 1 && dupWire.payload.vmState.tables[0].length >= 1);
  dupWire.payload.vmState.tables[0].push(structuredClone(dupWire.payload.vmState.tables[0][0]));
  assert.equal(aTbl.restore(dupWire).code, "invalid_payload");

  // Oversized env vars/varargs must also be rejected with invalid_payload.
  const bigEnvWire = JSON.parse(JSON.stringify(snapTbl.envelope));
  if (bigEnvWire.payload.vmState.envs.length === 0) {
    bigEnvWire.payload.vmState.envs.push({ parent: -1, vars: [], varargs: [] });
  }
  bigEnvWire.payload.vmState.envs[0].varargs = Array.from({ length: 4097 }, () => 0);
  assert.equal(aTbl.restore(bigEnvWire).code, "invalid_payload");

  // 3,000-env parent chain must validate in O(N) (< 100ms) and still reject cycles.
  const chainWire = JSON.parse(JSON.stringify(snapTbl.envelope));
  chainWire.payload.vmState.envs = Array.from({ length: 3000 }, (_, i) => ({
    parent: i === 2999 ? -1 : i + 1,
    vars: [],
    varargs: [],
  }));
  const tChain0 = performance.now();
  assert.equal(aTbl.restore(chainWire).ok, true);
  const chainMs = performance.now() - tChain0;
  assert.ok(chainMs < 100, `3000-env chain restore took ${chainMs}ms`);
  chainWire.payload.vmState.envs[2999].parent = 0;
  assert.equal(aTbl.restore(chainWire).code, "invalid_payload");
});

test("PICO-8 WASM core satisfies canonical Plaza ABI v1, zero imports, and rejects negative .wasm fixtures (oracle: M5 WASM ABI)", () => {
  const valid = validatePico8CoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true, valid.ok ? "" : valid.reason);
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  // Missing coreWasmBytes fails closed (no JS VM fallback)
  const noCore = rawCreatePico8Adapter();
  const miss = noCore.load(beaconBytes);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");

  // Execution tier is browser-wasm-sync
  const adapter = createPico8Adapter();
  assert.equal(adapter.load(beaconBytes).ok, true);
  assert.equal(adapter.getDiagnostics().executionTier, "browser-wasm-sync");

  // Negative .wasm fixtures
  const badImport = readFixture("bad-import.wasm");
  assert.equal(validatePico8CoreWasm(badImport).code, "imports_forbidden");
  assert.equal(rawCreatePico8Adapter({ coreWasmBytes: badImport }).load(beaconBytes).code, "imports_forbidden");

  const oversizedMem = readFixture("oversized-mem.wasm");
  assert.equal(validatePico8CoreWasm(oversizedMem).code, "memory_too_large");
  assert.equal(rawCreatePico8Adapter({ coreWasmBytes: oversizedMem }).load(beaconBytes).code, "memory_too_large");

  const startSec = readFixture("start-section.wasm");
  assert.equal(validatePico8CoreWasm(startSec).code, "start_section_forbidden");
  assert.equal(rawCreatePico8Adapter({ coreWasmBytes: startSec }).load(beaconBytes).code, "start_section_forbidden");

  // #3352 build.sh strict argument contract
  const buildSh = path.join(fixturesDir, "build.sh");
  const badArg = spawnSync("bash", [buildSh, "--unexpected"], { encoding: "utf8" });
  assert.equal(badArg.status, 2);
});


function imageCart(lua, { badFilter = false, badChecksum = false, audio = false } = {}) {
  const payload = Buffer.alloc(160 * 205);
  payload.write(lua, 0x4300, "ascii");
  payload[0x8000] = 41;
  payload[0] = 0x23;
  payload[0x1000] = 0xac;
  payload[0x2000] = 6;
  payload[0x3000] = 0x24;
  if (audio) payload[0x3200] = 1;
  const pixels = Buffer.alloc(payload.length * 4);
  let noise = 71;
  for (let i = 0; i < payload.length; i++) {
    for (const [channel, shift] of [4, 2, 0, 6].entries()) {
      noise = (Math.imul(noise, 1664525) + 1013904223) >>> 0;
      pixels[4 * i + channel] = ((noise >>> 24) & 252) | ((payload[i] >> shift) & 3);
    }
  }
  const raw = Buffer.alloc(641 * 205);
  for (let y = 0; y < 205; y++) {
    const filter = y % 5;
    raw[y * 641] = filter;
    for (let x = 0; x < 640; x++) {
      const pos = y * 640 + x;
      const a = x < 4 ? 0 : pixels[pos - 4];
      const b = y ? pixels[pos - 640] : 0;
      const c = y && x >= 4 ? pixels[pos - 644] : 0;
      const p = a + b - c;
      const distances = [a, b, c].map(v => Math.abs(v - p));
      const paeth = [a, b, c][distances.indexOf(Math.min(...distances))];
      raw[y * 641 + 1 + x] = pixels[pos] - [0, a, b, (a + b) >> 1, paeth][filter];
    }
  }
  if (badFilter) raw[0] = 5;
  const packed = deflateSync(raw);
  if (badChecksum) packed[packed.length - 1] ^= 1;
  return makeTestPng(160, 205, [packed.subarray(0, 3), packed.subarray(3)]);
}

test("PICO-8 image cart retains PNG identity across loading, playback and reset", () => {
  const code = "function _draw() cls(5) end";
  const png = imageCart(code);
  const digest = sha256Hex(png);
  const artifact = validateCartridgeArtifact("pico8", png);
  assert.equal(artifact.ok, true, artifact.reason);
  assert.equal(artifact.digest, digest);
  assert.equal(artifact.sizeBytes, png.length);
  assert.equal(validateCartridgeArtifact("pico8", imageCart("x=1", { badChecksum: true })).code, "invalid_png");
  const parsed = parseP8Cartridge(png);
  assert.equal(parsed.ok, true, parsed.reason);
  assert.deepEqual(Array.from(parsed.sprites.subarray(0, 2)), [3, 2]);
  assert.equal(parsed.flags[0], 0x24);
  assert.equal(parsed.map[0], 6);
  assert.equal(parsed.map[32 * 128], 0xac);
  const a = createPico8Adapter(), b = createPico8Adapter();
  assert.equal(a.load(encodeP8(code)).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(b.validate(png).digest, digest);
  const loaded = b.load(png);
  assert.equal(loaded.digest, digest);
  assert.equal(loaded.sizeBytes, png.length);
  png.fill(0);
  assert.equal(b.runFrame().ok, true);
  assert.deepEqual(b.getFrame().rgba, a.getFrame().rgba);
  assert.equal(b.resetSameRom().ok, true);
  assert.equal(b.runFrame().ok, true);
  assert.deepEqual(b.getFrame().rgba, a.getFrame().rgba);
});

test("PICO-8 rejects malformed image data, unsupported payloads and startup failures", () => {
  const a = createPico8Adapter();
  assert.equal(a.validate(imageCart("x=1", { badFilter: true })).code, "invalid_png");
  assert.equal(a.validate(imageCart("x=1", { badChecksum: true })).code, "invalid_png");
  assert.equal(a.validate(imageCart("x=1", { audio: true })).code, "unsupported_p8_png");
  assert.equal(a.validate(imageCart(":c:\0")).code, "unsupported_p8_png");
  assert.equal(a.validate(imageCart("#include text.p8")).code, "unsupported_multicart");
  const cart = imageCart("while true do end");
  const failure = a.load(cart);
  assert.equal(failure.ok, false);
  assert.equal(a.validate(cart).code, failure.code);
});
