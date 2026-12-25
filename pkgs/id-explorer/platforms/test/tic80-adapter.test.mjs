import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  TIC80_SYSTEM_DESCRIPTOR,
  TIC_CHUNK,
  createTic80Adapter,
  parseTicCartridge,
} from "../adapters/tic80.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/tic80");
const adapterPath = path.resolve(here, "../adapters/tic80.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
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
