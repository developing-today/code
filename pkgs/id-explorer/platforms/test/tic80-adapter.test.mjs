import { deflateSync, constants } from "node:zlib";
import { inflateCart } from "../cart-zlib.mjs";
import test from "node:test";
import { validateCartridgeArtifact } from "../cartridge-compiler.mjs";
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
  TIC80_SYSTEM_DESCRIPTOR,
  TIC_CHUNK,
  createTic80Adapter as rawCreateTic80Adapter,
  parseTicCartridge,
  validateTic80CoreWasm,
} from "../adapters/tic80.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/tic80");
const adapterPath = path.resolve(here, "../adapters/tic80.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const coreWasmBytes = readFixture("core/tic80_core.wasm");
const createTic80Adapter = (arg1, arg2) => {
  if (arg1 === undefined) return rawCreateTic80Adapter({ coreWasmBytes });
  if (arg1 && typeof arg1 === "object" && "systemId" in arg1) {
    return rawCreateTic80Adapter(arg1, { coreWasmBytes, ...(arg2 || {}) });
  }
  return rawCreateTic80Adapter({ coreWasmBytes, ...(arg1 || {}) });
};
const beaconBytes = readFixture("beacon.tic");
const badScriptLangBytes = readFixture("bad-script-lang.tic");
const truncatedBytes = readFixture("truncated.tic");
const oversizedBytes = readFixture("oversized.tic");
const infiniteLoopBytes = readFixture("infinite-loop.tic");
const sandboxEscapeBytes = readFixture("sandbox-escape.tic");
const codeZipBytes = readFixture("code-zip.tic");

function makeTic(chunks) {
  const parts = chunks.map(([type, payload, bank = 0]) => {
    const bytes = payload instanceof Uint8Array ? payload : new TextEncoder().encode(payload);
    const out = new Uint8Array(4 + bytes.length);
    out[0] = ((bank & 0x07) << 5) | (type & 0x1f);
    out[1] = bytes.length & 0xff;
    out[2] = (bytes.length >> 8) & 0xff;
    out[3] = 0;
    out.set(bytes, 4);
    return out;
  });
  const total = parts.reduce((s, p) => s + p.length, 0);
  const res = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    res.set(p, off);
    off += p.length;
  }
  return res;
}

function pixelRgba(rgba, x, y) {
  const idx = (y * 240 + x) * 4;
  return [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
}

test("TIC-80 descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(TIC80_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/tic80/");
  assert.equal(descRes.value.capabilities.stepMode, "frame");

  const adapter = createTic80Adapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.stepMode, "frame");
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.loaded, false);
  assert.equal(diag.guestHash, null);
});

test("TIC-80 fixture manifest validates cleanly and matches beacon.tic digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(beaconBytes));
  assert.equal(manifest[0].sizeBytes, beaconBytes.length);
});

test("TIC-80 adapter source contains no forbidden host APIs or third-party copyleft refs (oracle: M0 licensing & sandbox policy)", () => {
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
    assert.equal(banned.test(src), false, `adapter matched banned pattern ${banned}`);
  }
});

test("beacon.tic parses chunks, renders 240x136 framebuffer, responds to btn/btnp, and persists pmem (oracle: beacon.tic coordinates & palette)", () => {
  const parsed = parseTicCartridge(beaconBytes);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.scriptLang, "lua");
  assert.equal(parsed.hasPaletteChunk, true);
  assert.equal(parsed.flags[1], 1);

  const adapter = createTic80Adapter();
  const loadRes = adapter.load(beaconBytes, { cartId: "tic80/beacon" });
  assert.equal(loadRes.ok, true);
  assert.deepEqual(adapter.getTraceEntries(), ["tic80:beacon:init"]);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.ran, true);
  assert.equal(f1.frameCount, 1);
  assert.equal(f1.frameDirty, true);

  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 240);
  assert.equal(frame1.height, 136);
  assert.equal(frame1.rgba.length, 240 * 136 * 4);

  // Palette[0] = #101820 background
  assert.deepEqual(pixelRgba(frame1.rgba, 200, 100), [0x10, 0x18, 0x20, 255]);
  // rect(16,16,20,12,6) + rectb(16,16,20,12,12): border white, interior emerald (#10b981)
  assert.deepEqual(pixelRgba(frame1.rgba, 16, 16), [0xf8, 0xfa, 0xfc, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 20, 20), [0x10, 0xb9, 0x81, 255]);
  // circ(180,40,10,7) + circb(180,40,10,12): center cyan (#06b6d4), edge white
  assert.deepEqual(pixelRgba(frame1.rgba, 180, 40), [0x06, 0xb6, 0xd4, 255]);
  assert.deepEqual(pixelRgba(frame1.rgba, 190, 40), [0xf8, 0xfa, 0xfc, 255]);
  // tri(100,20,116,36,84,36,2): interior coral red (#e63946)
  assert.deepEqual(pixelRgba(frame1.rgba, 100, 30), [0xe6, 0x39, 0x46, 255]);
  // line(0,130,239,130,14): gray (#64748b)
  assert.deepEqual(pixelRgba(frame1.rgba, 50, 130), [0x64, 0x74, 0x8b, 255]);
  // map tile 1 at (0,0): border palette[1] = #243b55
  assert.deepEqual(pixelRgba(frame1.rgba, 0, 0), [0x24, 0x3b, 0x55, 255]);
  // spr(256, 40, 50, 0): diamond center at (43,53) = palette[4] (#fbbf24)
  assert.deepEqual(pixelRgba(frame1.rgba, 43, 53), [0xfb, 0xbf, 0x24, 255]);

  // Press RIGHT + A (z): moves sprite (+2, 0), increments pmem[0], emits muted sfx metadata.
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("z"), true);
  adapter.runFrame();
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2.rgba, 45, 53), [0xfb, 0xbf, 0x24, 255]);
  assert.equal(adapter.getPmem()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  // Holding A across frame 3 must NOT re-trigger btnp(4).
  adapter.runFrame();
  assert.equal(adapter.getPmem()[0], 1);

  // Reset same ROM preserves pmem by default; fresh reset clears it.
  assert.equal(adapter.resetSameRom({ preservePmem: true }).ok, true);
  assert.equal(adapter.getPmem()[0], 1);
  assert.equal(adapter.resetSameRom({ preservePmem: false }).ok, true);
  assert.equal(adapter.getPmem()[0], 0);
});

test("TIC-80 negative fixtures fail closed with honest error codes (oracle: .tic binary format spec)", () => {
  const adapter = createTic80Adapter();
  assert.equal(adapter.validate(new Uint8Array(0)).code, "empty_cartridge");
  assert.equal(adapter.validate(badScriptLangBytes).code, "unsupported_script_language");
  assert.equal(adapter.validate(truncatedBytes).code, "truncated_chunk_payload");
  assert.equal(adapter.validate(oversizedBytes).code, "rom_too_large");
  assert.equal(adapter.validate(codeZipBytes).code, "unsupported_compression");
  assert.equal(adapter.validate(makeTic([[TIC_CHUNK.PALETTE, new Uint8Array(48)]])).code, "missing_code_chunk");
  assert.equal(adapter.validate(new Uint8Array([0x05, 0x10])).code, "truncated_chunk_header");
  assert.equal(adapter.validate(makeTic([[TIC_CHUNK.CODE, "function TIC("]])).code, "syntax_error");
});

test("TIC-80 Lua sandbox enforces fuel, call depth, memory limits, and blocks prototype escape (oracle: security & determinism bounds)", () => {
  const a1 = createTic80Adapter();
  assert.equal(a1.load(infiniteLoopBytes).ok, true);
  const loopRes = a1.runFrame();
  assert.equal(loopRes.ok, false);
  assert.equal(loopRes.code, "fuel_exhausted");
  assert.equal(a1.getDiagnostics().paused, true);
  assert.equal(a1.getDiagnostics().halted, true);
  assert.equal(a1.getDiagnostics().lastErrorCode, "fuel_exhausted");

  const a2 = createTic80Adapter();
  assert.equal(a2.load(sandboxEscapeBytes).ok, true);
  const escRes = a2.runFrame();
  assert.equal(escRes.ok, false);
  assert.equal(escRes.code, "runtime_error");

  // __proto__ / constructor writes stay inside guest Map and never touch Object.prototype.
  const protoCart = makeTic([[
    TIC_CHUNK.CODE,
    `local t = {}
t["__proto__"] = { polluted = true }
t.constructor = "nope"
assert(globalThis == nil)
assert(require == nil)
assert(process == nil)
assert(fetch == nil)
assert(setmetatable == nil)
function TIC()
 cls(t["__proto__"].polluted and 5 or 0)
end`,
  ]]);
  const a3 = createTic80Adapter();
  assert.equal(a3.load(protoCart).ok, true);
  assert.equal(a3.runFrame().ok, true);
  assert.equal(({}).polluted, undefined);
  assert.equal(a3.getFrame().rgba[1], 0xf0); // palette[5] lime G byte

  // Infinite recursion triggers call_depth_exceeded.
  const recCart = makeTic([[TIC_CHUNK.CODE, "function f() return f() + 1 end\nfunction TIC() f() end"]]);
  const a4 = createTic80Adapter();
  assert.equal(a4.load(recCart).ok, true);
  assert.equal(a4.runFrame().code, "call_depth_exceeded");

  // String bomb triggers memory_limit_exceeded.
  const strBomb = makeTic([[TIC_CHUNK.CODE, 'function TIC() local s = "a" for i=1,20 do s = s .. s end end']]);
  const a5 = createTic80Adapter();
  assert.equal(a5.load(strBomb).ok, true);
  assert.equal(a5.runFrame().code, "memory_limit_exceeded");
});

test("TIC-80 snapshot/restore round-trips through JSON and enforces save envelope isolation (oracle: Contract #4 save-envelope.mjs)", () => {
  const adapter = createTic80Adapter();
  adapter.load(beaconBytes, { cartId: "tic80/beacon" });
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const savedHash = sha256Hex(adapter.getFrame().rgba);
  const wire = JSON.parse(JSON.stringify(snap.envelope));

  // Reject wrong system, wrong digest, and future stateVersion.
  assert.equal(adapter.restore({ ...wire, systemId: "pico8" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...wire, sha256: "0".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.restore({ ...wire, stateVersion: 99 }).code, "unsupported_state_version");

  // Advance and restore back to frame 1.
  adapter.keyUp("z");
  adapter.runFrame();
  assert.equal(adapter.getDiagnostics().frameCount, 2);
  assert.equal(adapter.restore(wire).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  assert.equal(adapter.getPmem()[0], 1);
  assert.equal(sha256Hex(adapter.getFrame().rgba), savedHash);
});

test("TIC-80 Lua core semantics and determinism match Lua 5.3 rules (oracle: Lua 5.3 Reference Manual)", () => {
  const cart = makeTic([[
    TIC_CHUNK.CODE,
    `local function makeCounter(n)
 return function(d) n = n + d return n end
end
local c = makeCounter(1)
assert(c(2) == 3 and c(4) == 7)
assert(7 // 2 == 3 and (-7) // 2 == -4)
assert(0 and "" and true) -- 0 and "" are truthy in Lua
assert(not false and not nil)
local t = {10, 20, 30}
local sum = 0
for i, v in ipairs(t) do sum = sum + v end
assert(sum == 60 and #t == 3)
local function swap(a, b) return b, a end
local x, y = swap(1, 2)
assert(x == 2 and y == 1)
assert(string.sub("hello", 2, 4) == "ell")
math.randomseed(42)
local r1 = math.random(1, 100)
function TIC()
 cls(r1 % 16)
end`,
  ]]);
  const a1 = createTic80Adapter();
  const a2 = createTic80Adapter();
  assert.equal(a1.load(cart).ok, true);
  assert.equal(a2.load(cart).ok, true);
  assert.equal(a1.runFrame().ok, true);
  assert.equal(a2.runFrame().ok, true);
  assert.equal(sha256Hex(a1.getFrame().rgba), sha256Hex(a2.getFrame().rgba));
});

test("TIC-80 post-restore runFrame matches direct execution without teleportation and rejects corrupt saves atomically (oracle: direct reference run)", () => {
  // Reference run: frame 1 with RIGHT+A, release both, frame 2.
  const ref = createTic80Adapter();
  assert.equal(ref.load(beaconBytes, { cartId: "tic80/beacon" }).ok, true);
  ref.keyDown("ArrowRight");
  ref.keyDown("z");
  assert.equal(ref.runFrame().ok, true);
  ref.keyUp("ArrowRight");
  ref.keyUp("z");
  assert.equal(ref.runFrame().ok, true);
  const refFrame2Hash = sha256Hex(ref.getFrame().rgba);

  // Test run: frame 1 with RIGHT+A, snapshot, run frames 2 & 3 with RIGHT held, restore, release, frame 2.
  const a = createTic80Adapter();
  assert.equal(a.load(beaconBytes, { cartId: "tic80/beacon" }).ok, true);
  a.keyDown("ArrowRight");
  a.keyDown("z");
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const wire = JSON.parse(JSON.stringify(snap.envelope));

  // Advance frames 2 & 3 with movement still held so live x moves forward.
  a.keyUp("z");
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getDiagnostics().frameCount, 3);
  const frame3Hash = sha256Hex(a.getFrame().rgba);
  assert.notEqual(frame3Hash, refFrame2Hash);

  // Reject corrupt buttons/rng and invalid VM heap IDs atomically without corrupting live state.
  const badButtons = structuredClone(wire);
  badButtons.payload.buttons = "bad";
  assert.equal(a.restore(badButtons).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);
  assert.equal(sha256Hex(a.getFrame().rgba), frame3Hash);

  const badRng = structuredClone(wire);
  badRng.payload.rng = -1;
  assert.equal(a.restore(badRng).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  const badFuncId = structuredClone(wire);
  badFuncId.payload.vmState.closures[0].funcId = 9999;
  assert.equal(a.restore(badFuncId).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  const badTableId = structuredClone(wire);
  badTableId.payload.vmState.globals.push(["badtbl", ["tbl", 99]]);
  assert.equal(a.restore(badTableId).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  const badEnvId = structuredClone(wire);
  badEnvId.payload.vmState.closures[0].envId = 77;
  assert.equal(a.restore(badEnvId).code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 3);

  // Valid restore must rewind Lua globals (x, y, pings) so next frame matches reference byte-for-byte.
  assert.equal(a.restore(wire).ok, true);
  assert.equal(a.getDiagnostics().frameCount, 1);
  a.keyUp("ArrowRight");
  a.keyUp("z");
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getDiagnostics().frameCount, 2);
  assert.equal(sha256Hex(a.getFrame().rgba), refFrame2Hash);
});

test("TIC-80 VM snapshot preserves cyclic tables, closures/upvalues, and unmodified builtin tables cleanly (oracle: Lua 5.3 state invariants)", () => {
  const cart = makeTic([[
    TIC_CHUNK.CODE,
    `local function makeAcc(v)
 return function(d) v = v + d return v end
end
acc = makeAcc(10)
node = { val = 1 }
node.self = node
local m = math
function TIC()
 cls(0)
 local n = acc(1)
 node.val = m.floor(n)
 poke(0, node.self.val & 0xff)
 print(tostring(node.val), 0, 0, 12)
end`,
  ]]);
  const a = createTic80Adapter();
  assert.equal(a.load(cart).ok, true);
  assert.equal(a.runFrame().ok, true); // acc -> 11
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const f1Hash = sha256Hex(a.getFrame().rgba);
  const wire = JSON.parse(JSON.stringify(snap.envelope));

  assert.equal(a.runFrame().ok, true); // acc -> 12
  assert.equal(a.runFrame().ok, true); // acc -> 13
  assert.equal(a.restore(wire).ok, true); // back to acc == 11
  assert.equal(sha256Hex(a.getFrame().rgba), f1Hash);

  // Next frame must advance 11 -> 12, matching frame 2 directly.
  const ref = createTic80Adapter();
  assert.equal(ref.load(cart).ok, true);
  assert.equal(ref.runFrame().ok, true);
  assert.equal(ref.runFrame().ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(sha256Hex(a.getFrame().rgba), sha256Hex(ref.getFrame().rgba));
});

test("TIC-80 clips extreme/non-finite draw calls, bounds table stdlib loops, and avoids uncaught RangeError (oracle: DoS & safety bounds)", () => {
  const extremeCart = makeTic([[
    TIC_CHUNK.CODE,
    `function TIC()
 cls(0)
 line(-1e9, -1e9, 1e9, 1e9, 1)
 line(0/0, 0, 10, 1/0, 2)
 rect(-1e9, -1e9, 2e9, 2e9, 3)
 rect(0/0, 0, 10, 10, 3)
 rectb(-1e9, -1e9, 2e9, 2e9, 4)
 circ(0, 0, 1e9, 5)
 circb(0, 0, 1e9, 6)
 tri(-1e9, -1e9, 1e9, 0, 0, 1e9, 7)
 local t = {1, 2, 3}
 assert(table.remove(t, -1e9) == nil)
 assert(#t == 3)
end`,
  ]]);
  const a1 = createTic80Adapter();
  assert.equal(a1.load(extremeCart).ok, true);
  const t0 = performance.now();
  const r1 = a1.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(r1.ok, true);
  assert.ok(elapsed < 250, `extreme draw/table calls took ${elapsed}ms`);

  // string.format huge width must fail cleanly without uncaught RangeError.
  const fmtBomb = makeTic([[TIC_CHUNK.CODE, 'local s = string.format("%0999999999d", 1)\nfunction TIC() end']]);
  const a2 = createTic80Adapter();
  const fmtRes = a2.load(fmtBomb);
  assert.equal(fmtRes.ok, false);
  assert.equal(fmtRes.code, "memory_limit_exceeded");

  // string.rep with Infinity must fail cleanly without uncaught RangeError.
  const repBomb = makeTic([[TIC_CHUNK.CODE, 'local s = string.rep("", 1/0)\nfunction TIC() end']]);
  const a3 = createTic80Adapter();
  const repRes = a3.load(repBomb);
  assert.equal(repRes.ok, false);
  assert.equal(repRes.code, "memory_limit_exceeded");

  // table.insert out-of-range and table.concat huge range fail cleanly.
  const insBad = makeTic([[TIC_CHUNK.CODE, "local t = {1}\ntable.insert(t, -1e9, 2)\nfunction TIC() end"]]);
  assert.equal(createTic80Adapter().load(insBad).ok, false);
  const catBad = makeTic([[TIC_CHUNK.CODE, 'local t = {"a"}\ntable.concat(t, ",", 1, 1e9)\nfunction TIC() end']]);
  assert.equal(createTic80Adapter().load(catBad).code, "memory_limit_exceeded");
});

test("TIC-80 validate() returns profileId and enforces multi-bank script directive, NaN bounds, for step, and guest reset() (oracle: Contract #3 & Lua spec)", () => {
  const adapter = createTic80Adapter();
  const valRes = adapter.validate(beaconBytes);
  assert.equal(valRes.ok, true);
  assert.equal(valRes.profileId, "tic80-v1");

  // Multi-bank CODE where bank 0 declares lua and bank 1 declares js must be rejected.
  const multiLang = makeTic([
    [TIC_CHUNK.CODE, "-- script: lua\nfunction TIC() end", 0],
    [TIC_CHUNK.CODE, "-- script: js\n// rogue", 1],
  ]);
  assert.equal(adapter.validate(multiLang).code, "unsupported_script_language");

  // Long string containing "-- script: js" must NOT be rejected.
  const strLang = makeTic([
    [TIC_CHUNK.CODE, '-- script: lua\nlocal s = [[\n-- script: js\n]]\nfunction TIC() end'],
  ]);
  assert.equal(adapter.validate(strLang).ok, true);

  // NaN in pix/pmem returns 0 instead of nil.
  const nanCart = makeTic([[
    TIC_CHUNK.CODE,
    `assert(pix(0/0, 0) == 0)
assert(pmem(0/0) == 0)
function TIC() cls(0) end`,
  ]]);
  const aNan = createTic80Adapter();
  assert.equal(aNan.load(nanCart).ok, true);
  assert.equal(aNan.runFrame().ok, true);

  // for loop with NaN step fails cleanly.
  const nanStep = makeTic([[TIC_CHUNK.CODE, "for i = 1, 10, 0/0 do end\nfunction TIC() end"]]);
  assert.equal(createTic80Adapter().load(nanStep).code, "runtime_error");

  // Guest reset() actually resets cart state and frameCount while preserving pmem.
  const resetCart = makeTic([[
    TIC_CHUNK.CODE,
    `counter = 0
function TIC()
 counter = counter + 1
 if counter == 2 then
  pmem(0, 42)
  reset()
 end
end`,
  ]]);
  const aRst = createTic80Adapter();
  assert.equal(aRst.load(resetCart).ok, true);
  assert.equal(aRst.runFrame().frameCount, 1);
  const f2 = aRst.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.reset, true);
  assert.equal(f2.frameCount, 0);
  assert.equal(aRst.getPmem()[0], 42);
});

test("TIC-80 Round 3: clip() round-trips, spr/map fuel & clipping, script directives, and duplicate vmState table keys (oracle: snapshot invariant, fuel/latency bounds & parser contract)", () => {
  // clip(1000, 0, 10, 10) and clip(0/0, 0, 10, 10) must snapshot & restore cleanly.
  for (const clipCall of ["clip(1000, 0, 10, 10)", "clip(0/0, 0, 10, 10)"]) {
    const cart = makeTic([[TIC_CHUNK.CODE, `function TIC()\n cls(0)\n ${clipCall}\nend`]]);
    const a = createTic80Adapter();
    assert.equal(a.load(cart).ok, true);
    assert.equal(a.runFrame().ok, true);
    const snap = a.snapshot();
    assert.equal(snap.ok, true, `${clipCall} snapshot failed`);
    const wire = JSON.parse(JSON.stringify(snap.envelope));
    assert.equal(a.restore(wire).ok, true, `${clipCall} restore failed`);
  }

  // spr() huge loop must hit fuel_exhausted cleanly in < 200ms.
  const sprBomb = makeTic([[
    TIC_CHUNK.CODE,
    "function TIC()\n for i=1,100 do spr(0,0,0,-1,8,0,0,32,32) end\nend",
  ]]);
  const aSpr = createTic80Adapter();
  assert.equal(aSpr.load(sprBomb).ok, true);
  const tSpr0 = performance.now();
  const sprRes = aSpr.runFrame();
  const sprMs = performance.now() - tSpr0;
  assert.equal(sprRes.ok, false);
  assert.equal(sprRes.code, "fuel_exhausted");
  assert.ok(sprMs < 200, `spr bomb took ${sprMs}ms`);

  // Huge map() call must hit fuel_exhausted or finish cleanly in < 100ms.
  const mapBomb = makeTic([[
    TIC_CHUNK.CODE,
    "function TIC()\n map(0,0,240,136,0,0,-1,8)\nend",
  ]]);
  const aMap = createTic80Adapter();
  assert.equal(aMap.load(mapBomb).ok, true);
  const tMap0 = performance.now();
  const mapRes = aMap.runFrame();
  const mapMs = performance.now() - tMap0;
  assert.ok(mapRes.ok || mapRes.code === "fuel_exhausted");
  assert.ok(mapMs < 100, `huge map() took ${mapMs}ms`);

  // Multi-semicolon and leading-NUL script directives must be rejected.
  const adapter = createTic80Adapter();
  const fennelCart = makeTic([[TIC_CHUNK.CODE, ";; script: fennel\n(defn TIC [])"]]);
  assert.equal(adapter.validate(fennelCart).code, "unsupported_script_language");
  const nulJsCart = makeTic([[TIC_CHUNK.CODE, "\0-- script: js\nfunction TIC() {}"]]);
  assert.equal(adapter.validate(nulJsCart).code, "unsupported_script_language");

  // Duplicate keys in vmState.tables[0] must be rejected with invalid_payload.
  const tblCart = makeTic([[
    TIC_CHUNK.CODE,
    "tbl = { a = 1 }\nfunction TIC()\n tbl.a = tbl.a + 1\nend",
  ]]);
  const aTbl = createTic80Adapter();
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
  bigEnvWire.payload.vmState.envs[0].vars = Array.from({ length: 4097 }, (_, i) => [`v${i}`, 0]);
  assert.equal(aTbl.restore(bigEnvWire).code, "invalid_payload");

  // Repeated huge map() loop must hit fuel_exhausted fast (< 100ms).
  const mapLoopBomb = makeTic([[
    TIC_CHUNK.CODE,
    "function TIC()\n for i=1,50 do map(0, 0, 1e9, 1e9, 0, 0) end\nend",
  ]]);
  const aMapLoop = createTic80Adapter();
  assert.equal(aMapLoop.load(mapLoopBomb).ok, true);
  const tMapLoop0 = performance.now();
  const mapLoopRes = aMapLoop.runFrame();
  const mapLoopMs = performance.now() - tMapLoop0;
  assert.equal(mapLoopRes.code, "fuel_exhausted");
  assert.ok(mapLoopMs < 100, `map loop bomb took ${mapLoopMs}ms`);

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

test("TIC-80 WASM core satisfies canonical Plaza ABI v1, zero imports, and rejects negative .wasm fixtures (oracle: M5 WASM ABI)", () => {
  const valid = validateTic80CoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true, valid.ok ? "" : valid.reason);
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  // Missing coreWasmBytes fails closed (no JS VM fallback)
  const noCore = rawCreateTic80Adapter();
  const miss = noCore.load(beaconBytes);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");

  // Execution tier is browser-wasm-sync
  const adapter = createTic80Adapter();
  assert.equal(adapter.load(beaconBytes).ok, true);
  assert.equal(adapter.getDiagnostics().executionTier, "browser-wasm-sync");

  // Negative .wasm fixtures
  const badImport = readFixture("bad-import.wasm");
  assert.equal(validateTic80CoreWasm(badImport).code, "imports_forbidden");
  assert.equal(rawCreateTic80Adapter({ coreWasmBytes: badImport }).load(beaconBytes).code, "imports_forbidden");

  const oversizedMem = readFixture("oversized-mem.wasm");
  assert.equal(validateTic80CoreWasm(oversizedMem).code, "memory_too_large");
  assert.equal(rawCreateTic80Adapter({ coreWasmBytes: oversizedMem }).load(beaconBytes).code, "memory_too_large");

  const startSec = readFixture("start-section.wasm");
  assert.equal(validateTic80CoreWasm(startSec).code, "start_section_forbidden");
  assert.equal(rawCreateTic80Adapter({ coreWasmBytes: startSec }).load(beaconBytes).code, "start_section_forbidden");

  // #3352 build.sh strict argument contract
  const buildSh = path.join(fixturesDir, "build.sh");
  const badArg = spawnSync("bash", [buildSh, "--unexpected"], { encoding: "utf8" });
  assert.equal(badArg.status, 2);
});


test("bounded cartridge decoder matches Node zlib for stored, fixed, dynamic and split blocks", () => {
  const source = Buffer.from("frame step; input and pixels 0-1; ".repeat(1400));
  for (const options of [{ level: 0 }, { strategy: constants.Z_FIXED }, { level: 9 }, { level: 1 }]) {
    const encoded = deflateSync(source, options);
    assert.deepEqual(Buffer.from(inflateCart(encoded, source.length)), source);
    assert.throws(() => inflateCart(encoded, source.length - 1));
    assert.throws(() => inflateCart(encoded.subarray(0, -1), source.length));
    assert.throws(() => inflateCart(Buffer.concat([encoded, encoded]), source.length));
    const damaged = Buffer.from(encoded);
    damaged[damaged.length - 1] ^= 1;
    assert.throws(() => inflateCart(damaged, source.length));
  }
  const big = Buffer.alloc(130000, 19);
  assert.deepEqual(Buffer.from(inflateCart(deflateSync(big, { level: 0 }), big.length)), big);
});

test("TIC-80 CODE_ZIP retains original identity and runs equivalent Lua through the Wasm core", () => {
  const code = "function TIC() cls(5) pix(2,3,4) end\n";
  const packed = deflateSync(code);
  const ordinary = makeTic([[5, code]]);
  const zipped = makeTic([[16, packed]]);
  const artifact = validateCartridgeArtifact("tic80", zipped);
  assert.equal(artifact.ok, true, artifact.reason);
  assert.equal(artifact.digest, sha256Hex(zipped));
  assert.equal(artifact.sizeBytes, zipped.length);
  assert.equal(validateCartridgeArtifact("tic80", makeTic([[16, packed], [5, code]])).code, "unsupported_compression");
  const parsed = parseTicCartridge(zipped);
  assert.equal(parsed.ok, true);
  assert.deepEqual(parsed.coreBytes, ordinary);
  assert.equal(parsed.digest, sha256Hex(zipped));
  const a = createTic80Adapter(), b = createTic80Adapter();
  assert.equal(a.load(ordinary).ok, true);
  assert.equal(b.validate(zipped).ok, true);
  assert.equal(b.load(zipped).digest, sha256Hex(zipped));
  assert.equal(a.runFrame().ok, true);
  assert.equal(b.runFrame().ok, true);
  assert.deepEqual(b.getFrame().rgba, a.getFrame().rgba);
  assert.equal(b.resetSameRom().ok, true);
  assert.equal(b.runFrame().ok, true);
  assert.deepEqual(b.getFrame().rgba, a.getFrame().rgba);
  for (const chunks of [[[16, packed, 1]], [[16, packed], [5, code]], [[5, code], [16, packed]],
      [[16, packed], [16, packed]], [[16, deflateSync(Buffer.alloc(65536))]]]) {
    assert.equal(b.validate(makeTic(chunks)).code, "unsupported_compression");
  }
  assert.equal(b.validate(makeTic([[16, deflateSync("-- script: js\nfunction TIC() {}")]])).code,
    "unsupported_script_language");
});

test("TIC-80 validator reports core startup failures on plain and compressed inputs", () => {
  const code = "while true do end\nfunction TIC() cls(6) end\n";
  for (const bytes of [makeTic([[5, code]]), makeTic([[16, deflateSync(code)]])]) {
    const adapter = createTic80Adapter();
    const result = adapter.load(bytes);
    assert.equal(result.ok, false);
    assert.equal(adapter.validate(bytes).code, result.code);
  }
});
