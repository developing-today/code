import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeArtifact } from "../cartridge-compiler.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  LIKO12_SYSTEM_DESCRIPTOR,
  createLiko12Adapter as rawCreateLiko12Adapter,
  parseLk12Disk,
  validateLiko12CoreWasm,
} from "../adapters/liko12.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/liko12");
const adapterPath = path.resolve(here, "../adapters/liko12.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const coreWasmBytes = readFixture("core/liko12_core.wasm");
const createLiko12Adapter = (opts = {}) => rawCreateLiko12Adapter({ coreWasmBytes, ...opts });
const scoutBytes = readFixture("scout.lk12");
const badMagicBytes = readFixture("bad-magic.lk12");
const bytecodeBytes = readFixture("luajit-bytecode.lk12");
const sandboxEscapeBytes = readFixture("sandbox-escape.lk12");
const pathTraversalBytes = readFixture("path-traversal.lk12");
const tooManySectionsBytes = readFixture("too-many-sections.lk12");

function pixelRgba(frame, x, y) {
  const i = (y * frame.width + x) * 4;
  return [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
}

test("LIKO-12 descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(LIKO12_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/liko12/");
  assert.equal(descRes.value.status, "experimental");

  const adapter = createLiko12Adapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
});

test("LIKO-12 fixture manifest matches schema and scout.lk12 digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(scoutBytes));
  assert.equal(manifest[0].sizeBytes, scoutBytes.length);
});

test("LIKO-12 adapter source contains zero forbidden host/Native_DLL/FFI APIs (oracle: M0 isolation policy)", () => {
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
    /Native_DLLs/i,
  ]) {
    assert.equal(banned.test(src), false, `liko12 adapter matched banned pattern ${banned}`);
  }
});

test("scout.lk12 parses DiskOS sections, renders 192x128 framebuffer, handles input, and persists save_data (oracle: scout.lk12 coords & palette)", () => {
  const parsed = parseLk12Disk(scoutBytes);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.diskKind, "OSGame");
  assert.equal(parsed.spriteW, 8);
  assert.equal(parsed.spriteH, 8);

  const adapter = createLiko12Adapter();
  const mutable = new Uint8Array(scoutBytes);
  assert.equal(adapter.load(mutable, { cartId: "liko12/scout" }).ok, true);
  mutable.fill(0);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 192);
  assert.equal(frame1.height, 128);
  // clear(2) = #30346d
  assert.deepEqual(pixelRgba(frame1, 100, 60), [0x30, 0x34, 0x6d, 255]);
  // rectFill(10,10,24,16,11) + rect(10,10,24,16,15)
  assert.deepEqual(pixelRgba(frame1, 10, 10), [0xde, 0xee, 0xd6, 255]);
  assert.deepEqual(pixelRgba(frame1, 16, 16), [0x6d, 0xaa, 0x2c, 255]);
  // circleFill(140,36,10,13) center cyan (#6dc2ca)
  assert.deepEqual(pixelRgba(frame1, 140, 36), [0x6d, 0xc2, 0xca, 255]);
  // spr(0, 40, 48) center (43,51) pixel value 8 (#597dce)
  assert.deepEqual(pixelRgba(frame1, 43, 51), [0x59, 0x7d, 0xce, 255]);

  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  assert.equal(adapter.runFrame().ok, true);
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2, 45, 51), [0x59, 0x7d, 0xce, 255]);
  assert.equal(adapter.getStorage()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  adapter.pause();
  assert.equal(adapter.runFrame().ran, false);
  assert.equal(adapter.step().frameCount, 3);

  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 43, 51), [0x59, 0x7d, 0xce, 255]);
});

const gameHeaders = [
  "LK12;OSData;DiskOS;DiskGame;V2;192x128;C:none;CLvl:0;",
  "LK12;OSData;DiskOS;DiskGame;V3;192x128;C:none;CLvl:0;",
  "LK12;OSData;DiskOS;DiskGame;V4;API_2;192x128;C:none;CLvl:0;",
];
const gpuImage = [
  "LK12;GPUIMG;192x128;",
  "9" + "0".repeat(191),
  ...Array(126).fill("0".repeat(192)),
  "0".repeat(191) + "f",
  ";0".repeat(383) + ";fF",
];
function diskGame(header, sheet, code = "function _draw() clear(2) spr(0,40,48) end", eol = "\n") {
  const lines = [header, "___luacode___", code];
  if (sheet) lines.push("___spritesheet___", ...sheet);
  return new TextEncoder().encode(lines.join(eol) + eol);
}

test("DiskOS V2/V3/V4 keep the original digest and render an embedded GPUIMG in WASM", () => {
  for (const [i, header] of gameHeaders.entries()) {
    const adapter = createLiko12Adapter();
    const bytes = diskGame(header, gpuImage, undefined, i === 1 ? "\r\n" : "\n");
    const digest = sha256Hex(bytes);
    const parsed = parseLk12Disk(bytes);
    assert.equal(parsed.ok, true);
    assert.equal(parsed.spriteW, 192);
    assert.equal(parsed.spriteH, 128);
    assert.equal(parsed.sprites[0], 9);
    assert.equal(parsed.sprites.at(-1), 15);
    assert.equal(parsed.spriteFlags.length, 384);
    assert.equal(parsed.spriteFlags[0], 0);
    assert.equal(parsed.spriteFlags.at(-1), 255);
    assert.equal(validateCartridgeArtifact("liko12", bytes).digest, digest);
    assert.equal(adapter.validate(bytes).digest, digest);
    assert.equal(adapter.load(bytes).ok, true);
    assert.equal(adapter.runFrame().frameCount, 1);
    assert.equal(adapter.getDiagnostics().guestHash, digest);
    assert.ok(adapter.getDiagnostics().fuelUsed > 0);
    assert.deepEqual(pixelRgba(adapter.getFrame(), 40, 48), [0xd2, 0x7d, 0x2c, 255]);
    assert.deepEqual(pixelRgba(adapter.getFrame(), 41, 48), [0x30, 0x34, 0x6d, 255]);
    assert.equal(adapter.resetSameRom().ok, true);
    assert.equal(adapter.runFrame().frameCount, 1);
    assert.deepEqual(pixelRgba(adapter.getFrame(), 40, 48), [0xd2, 0x7d, 0x2c, 255]);
  }
});

test("DiskOS screenSize and fontSize expose only VM dimensions and preserve Lua multiple results", () => {
  const bytes = diskGame(gameHeaders[2], null, [
    "function dimensions() return screenSize() end",
    "w,h = dimensions()",
    "function _draw()",
    "  local fw,fh = fontSize()",
    "  local first,second = (screenSize())",
    "  clear(2)",
    "  if second == nil and first == w then point(w-1,h-1,15) end",
    "  point(fw,fh,9)",
    "  save_data(0,w)",
    "  save_data(1,h)",
    "  save_data(2,fw)",
    "  save_data(3,fh)",
    "end",
  ].join("\n"));
  const adapter = createLiko12Adapter();
  assert.equal(adapter.validate(bytes).ok, true);
  assert.equal(adapter.load(bytes).ok, true);
  assert.equal(adapter.runFrame().frameCount, 1);
  assert.deepEqual([...adapter.getStorage().slice(0, 4)], [192, 128, 4, 6]);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 191, 127), [0xde, 0xee, 0xd6, 255]);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 4, 6), [0xd2, 0x7d, 0x2c, 255]);
  const saved = adapter.snapshot();
  assert.equal(saved.ok, true);
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(saved.envelope).ok, true);
  assert.equal(adapter.runFrame().frameCount, 2);
  assert.deepEqual([...adapter.getStorage().slice(0, 4)], [192, 128, 4, 6]);
});

test("DiskOS size queries consume bounded fuel and do not enable arbitrary host lookups", () => {
  const adapter = createLiko12Adapter({ maxFuelPerFrame: 500 });
  for (const name of ["screenSize", "fontSize"]) {
    const loop = "function _draw() while true do local x,y = " + name + "() end end";
    assert.equal(adapter.load(diskGame(gameHeaders[1], null, loop)).ok, true);
    assert.equal(adapter.runFrame().code, "fuel_exhausted");
    assert.ok(adapter.getDiagnostics().fuelUsed <= 500);
  }
  assert.equal(adapter.load(diskGame(gameHeaders[2], null, "deviceSize()")).code, "type_error");
  assert.equal(adapter.load(diskGame(gameHeaders[2], null, 'require("os")')).code, "forbidden_api");
});

test("DiskOS callbacks retain chunk locals across frames, save and restore", () => {
  const bytes = diskGame(gameHeaders[2], null, [
    "local w, h = screenSize()",
    "local letters = 'ABC'",
    "local n = 0",
    "local pos = { x = w - 16, y = h - 7 }",
    "local function advance(delta) n = n + delta end",
    "function _update() advance(1) end",
    "function _draw()",
    "  clear(2)",
    "  for i = 1, #letters do",
    "    print(letters:sub(i,i),pos.x + (i-1)*4,pos.y,9)",
    "  end",
    "  point(n,h-1,15)",
    "  save_data(0,n)",
    "end",
  ].join("\n"));
  const a = createLiko12Adapter();
  assert.equal(a.load(bytes).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getStorage()[0], 1);
  const first = a.getFrame().rgba.slice();
  assert.deepEqual(pixelRgba(a.getFrame(), 1, 127), [222, 238, 214, 255]);
  for (let i = 0; i < 3; i++) {
    let drawn = false;
    for (let y = 121; y < 127; y++) {
      for (let x = 176 + i * 4; x < 179 + i * 4; x++) {
        drawn ||= pixelRgba(a.getFrame(), x, y)[0] === 210;
      }
    }
    assert.ok(drawn, "each letter must be rendered");
  }
  const saved = a.snapshot();
  assert.equal(saved.ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getStorage()[0], 2);
  const second = a.getFrame().rgba.slice();
  assert.notDeepEqual(first, second);
  assert.equal(saved.envelope.stateVersion, 2);
  const legacy = structuredClone(saved.envelope);
  legacy.stateVersion = 1;
  const state = legacy.payload.vmState;
  assert.ok(state.userGlobals.some(([key]) => key.startsWith("@local:")));
  state.userGlobals = state.userGlobals.filter(([key]) => !key.startsWith("@local:"));
  assert.equal(a.restore(legacy).code, "unsupported_state_version");
  assert.equal(a.getStorage()[0], 2);
  assert.deepEqual(a.getFrame().rgba, second);
  assert.equal(a.resetSameRom().ok, true);
  assert.equal(a.restore(saved.envelope).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.equal(a.getStorage()[0], 2);
  assert.deepEqual(a.getFrame().rgba, second);
});

test("LIKO-12 refuses a short length or final string before UTF-8 fallback", t => {
  // Retain the real guest and serialized state. Report a short final field
  // to both JS readers, including a truncated UTF-8 sequence and an empty tail.
  const getExports = Object.getOwnPropertyDescriptor(WebAssembly.Instance.prototype, "exports").get;
  let drop = 0;
  t.mock.getter(WebAssembly.Instance.prototype, "exports", function () {
    const ex = getExports.call(this);
    if (!ex.liko12_save_state) return ex;
    return {
      ...ex,
      liko12_save_state() {
        const size = ex.liko12_save_state();
        const bytes = new Uint8Array(ex.memory.buffer, ex.liko12_get_state_ptr(), size);
        assert.deepEqual([...bytes.slice(-6)], [2, 0, 0, 0, 0xc2, 0xa2]);
        return size - drop;
      },
    };
  });
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(diskGame(gameHeaders[2], null, "value = '\\xc2\\xa2'")).ok, true);
  assert.equal(adapter.snapshot().ok, true);
  for (drop of [1, 2, 3, 6]) {
    const failed = adapter.snapshot();
    assert.equal(failed.code, "snapshot_failed");
    assert.equal(failed.reason, drop <= 2 ? "truncated LK12 string" : "truncated LK12 string length");
    assert.equal(adapter.readVariable("value"), undefined);
  }
  drop = 0;
  assert.equal(adapter.snapshot().ok, true);
});

test("DiskOS snapshots round-trip Lua hex escapes without accepting malformed source bytes", () => {
  const adapter = createLiko12Adapter();
  const program = [
    "local raw = '\\xff\\x80'",
    "local text = '\\xef\\xbb\\xbfready'",
    "function _draw()",
    "  if raw == '\\xff\\x80' and text == '\\xef\\xbb\\xbfready' then point(3,4,9) end",
    "end",
  ].join("\n");
  const bytes = diskGame(gameHeaders[2], null, program);
  assert.equal(adapter.load(bytes).ok, true);
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const raw = envelope => envelope.payload.vmState.userGlobals.find(([, v]) => v.t === "byteString")[1];
  assert.equal(raw(snap.envelope).v, "/4A=");
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  for (const invalid of ["@@@", "/4A", "QQ==", "A".repeat(65537)]) {
    const malformed = structuredClone(snap.envelope);
    raw(malformed).v = invalid;
    assert.equal(adapter.restore(malformed).code, "invalid_payload");
  }
  assert.equal(adapter.runFrame().ok, true);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 3, 4), [210, 125, 44, 255]);
  const bad = bytes.slice();
  bad[bad.length - 2] = 0xff;
  assert.equal(adapter.validate(bad).ok, false);
});

test("DiskOS saves retain captured library and drawing aliases with registered IDs only", () => {
  const a = createLiko12Adapter();
  const bytes = diskGame(gameHeaders[2], null, [
    "local draw = point",
    "local floor = math.floor",
    "local step = 0",
    "function _draw() step = step+1 draw(floor(step+1.5),5,9) end",
  ].join("\n"));
  assert.equal(a.load(bytes).ok, true);
  assert.equal(a.runFrame().ok, true);
  const saved = a.snapshot();
  assert.equal(saved.ok, true);
  assert.equal(saved.envelope.payload.vmState.userGlobals.filter(([, value]) => value.t === "builtin").length, 2);
  assert.equal(a.resetSameRom().ok, true);
  assert.equal(a.restore(saved.envelope).ok, true);
  for (const id of [0, 255, 256, -1, 1.5]) {
    const invalid = structuredClone(saved.envelope);
    invalid.payload.vmState.userGlobals.find(([, value]) => value.t === "builtin")[1].id = id;
    assert.equal(a.restore(invalid).code, "invalid_payload");
  }
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 3, 5), [210, 125, 44, 255]);
});

test("DiskOS top-level bindings follow declaration order and parameters shadow captured values", () => {
  const a = createLiko12Adapter();
  const code = [
    "x = 7",
    "function original() return x end",
    "local x = x + 1",
    "local function earlier() return x end",
    "local x = x + 2",
    "local function scalar(x) local y = x * 2 return y end",
    "local function sum(i) if i == 0 then return 0 end return i + sum(i - 1) end",
    "function _draw()",
    "  local a,b = x, earlier()",
    "  x,b = x + 1, b + 1",
    "  do local x = 22 save_data(0,x) end",
    "  save_data(1,original()) save_data(2,earlier()) save_data(3,scalar(6))",
    "  save_data(4,x) save_data(5,sum(4)) save_data(6,a) save_data(7,b)",
    "end",
  ].join("\n");
  assert.equal(a.load(diskGame(gameHeaders[1], null, code)).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual([...a.getStorage().slice(0, 8)], [22, 7, 8, 12, 11, 10, 10, 9]);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual([...a.getStorage().slice(0, 8)], [22, 7, 8, 12, 12, 10, 11, 9]);
  assert.equal(a.load(diskGame(gameHeaders[1], null, "local s='A' s:unknown()")).code, "type_error");
  assert.equal(a.load(diskGame(gameHeaders[1], null, "local x=1 x:sub(1,1)")).code, "runtime_error");
  assert.equal(a.load(diskGame(gameHeaders[1], null, "local os={}")).code, "forbidden_api");
});

test("DiskGame syntax is narrowly recognized by the compiler, adapter and raw WASM core", () => {
  const adapter = createLiko12Adapter();
  const ex = new WebAssembly.Instance(new WebAssembly.Module(coreWasmBytes), {}).exports;
  const header = gameHeaders[2];
  assert.equal(adapter.load(scoutBytes).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const prior = adapter.getDiagnostics().guestHash;
  const reject = (bytes, code, rc) => {
    assert.equal(parseLk12Disk(bytes).code, code);
    assert.equal(validateCartridgeArtifact("liko12", bytes).code, code);
    assert.equal(adapter.validate(bytes).code, code);
    assert.equal(adapter.load(bytes).code, code);
    ex.liko12_reset();
    new Uint8Array(ex.memory.buffer, ex.liko12_get_rom_ptr(), bytes.length).set(bytes);
    assert.equal(ex.liko12_load_rom(bytes.length), rc);
    assert.equal(adapter.getDiagnostics().guestHash, prior);
    assert.equal(adapter.getDiagnostics().frameCount, 1);
  };
  for (const bad of [
    "LK12;OSGame;C:none;",
    "LK12;OSData;name=C:none;",
    "LK12;OSGame;C:fake=1;",
    header + "extra=../save;",
    header + "C:none;",
    header.replace("V4", "V5"),
    header.replace("API_2", "API_3"),
    header.replace("192x128", "256x128"),
    header.replace("C:none", "C:gzip"),
    header.replace("C:none", "C:folder"),
    header.replace("CLvl:0", "CLvl:1"),
  ]) reject(diskGame(bad), "path_traversal", 104);
  reject(diskGame(header.replace("C:none;CLvl:0;", "")), "invalid_magic", 100);
  reject(diskGame(header, gpuImage, undefined, "\r"), "path_traversal", 104);
  reject(diskGame("\ufeff" + header, gpuImage), "invalid_magic", 100);
  reject(diskGame("LK12;OSGame;name=\tbad;"), "path_traversal", 104);
  reject(diskGame(header, null, "clear(2)\n___invalid.name___"), "invalid_section", 105);
  reject(diskGame(header, null, "clear(2)\n___" + "a".repeat(65) + "___"), "invalid_section", 105);
  for (const bad of [
    [],
    ["LK12;GPUIMG;192x127;", ...gpuImage.slice(1)],
    ["192x128", ...gpuImage.slice(1)],
    [gpuImage[0], gpuImage[1] + "\u00a0", ...gpuImage.slice(2)],
    [...gpuImage.slice(0, -1), gpuImage.at(-1) + "\u00a0"],
    gpuImage.slice(0, -1),
    [...gpuImage, gpuImage[1]],
    [...gpuImage.slice(0, -1), ";0".repeat(383)],
    [...gpuImage.slice(0, -1), ";0".repeat(385)],
    [...gpuImage.slice(0, -1), ";0".repeat(383) + ";100"],
    [...gpuImage.slice(0, -1), ";0".repeat(383) + ";0x"],
    [...gpuImage.slice(0, -1), ";0".repeat(383) + ";gg"],
    [...gpuImage.slice(0, -1), ";0".repeat(384).slice(0, -1)],
    [...gpuImage.slice(0, -2), "0".repeat(191), gpuImage.at(-1)],
    [...gpuImage.slice(0, -2), "0".repeat(193), gpuImage.at(-1)],
    [...gpuImage.slice(0, -2), "0".repeat(191) + "z", gpuImage.at(-1)],
  ]) reject(diskGame(header, bad), "invalid_spritesheet", 109);
});

test("DiskGame disks without sheets still enforce sandbox, bytecode and execution fuel", () => {
  const adapter = createLiko12Adapter({ maxFuelPerFrame: 500 });
  const make = (code) => diskGame(gameHeaders[0], null, code);
  assert.equal(adapter.load(make('require("ffi")')).code, "forbidden_api");
  assert.equal(adapter.load(make("\x1bLua")).code, "bytecode_forbidden");
  assert.equal(adapter.load(make("function _draw() while true do end end")).ok, true);
  assert.equal(adapter.runFrame().code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().frameCount, 0);
});

test("LIKO-12 rejects hostile/corrupt disks and preserves prior cart atomically (oracle: .lk12 parser & sandbox contract)", () => {
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  adapter.runFrame();
  const prevHash = adapter.getDiagnostics().guestHash;

  assert.equal(adapter.load(badMagicBytes).code, "invalid_magic");
  assert.equal(adapter.load(bytecodeBytes).code, "bytecode_forbidden");
  assert.equal(adapter.load(sandboxEscapeBytes).code, "forbidden_api");
  assert.equal(adapter.load(pathTraversalBytes).code, "path_traversal");
  assert.equal(adapter.load(tooManySectionsBytes).code, "too_many_sections");

  assert.equal(adapter.getDiagnostics().guestHash, prevHash);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
});

test("LIKO-12 snapshot/restore round-trips state and detects mismatches & cyclic heaps (oracle: Contract #4 & 3-color DFS)", () => {
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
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

  assert.equal(adapter.restore({ ...snap.envelope, systemId: "pyxel" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 42 }).code, "future_state_version");

  const cyclic = JSON.parse(JSON.stringify(snap.envelope));
  const id = cyclic.payload.vmState.heap.length;
  cyclic.payload.vmState.heap.push({ t: "tbl", entries: [[{ t: "num", v: 1 }, { t: "ref", id }]] });
  assert.equal(adapter.restore(cyclic).code, "cyclic_heap");
});

test("LIKO-12 enforces fuel budget on infinite loops (oracle: fuel_exhausted)", () => {
  const infDisk = new TextEncoder().encode("LK12;OSGame;name=inf;\n___luacode___\nfunction _draw()\n  while true do end\nend\n");
  const adapter = createLiko12Adapter({ maxFuelPerFrame: 500 });
  assert.equal(adapter.load(infDisk).ok, true);
  assert.equal(adapter.runFrame().code, "fuel_exhausted");
});

test("LIKO-12 build_fixtures.mjs enforces #3352 strict zero-arg CLI contract (oracle: exit code 2)", () => {
  const res = spawnSync(process.execPath, [path.join(fixturesDir, "build_fixtures.mjs"), "--extra"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});

test("LIKO-12 R2 hardening: huge circ/circfill & negative spr id bounded safely (oracle: clipping & fuel cap)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=circ;\n___luacode___\nfunction _draw()\n  clear(0)\n  circfill(96, 64, 1000000000, 14)\n  circ(96, 64, 1000000000, 6)\n  spr(-1, 10, 10)\nend\n"
  );
  const a = createLiko12Adapter({ maxFuelPerFrame: 20000 });
  assert.equal(a.load(disk).ok, true);
  const t0 = performance.now();
  assert.equal(a.runFrame().ok, true);
  assert.ok(performance.now() - t0 < 100, "huge circfill/circ must finish quickly");
  assert.deepEqual(pixelRgba(a.getFrame(), 96, 64), [0xda, 0xd4, 0x5e, 255]); // 14 yellow
});

test("LIKO-12 R2 hardening: string.format enforces MAX_STRING_LEN (oracle: string_limit)", () => {
  const disk = new TextEncoder().encode(
    'LK12;OSGame;name=fmt;\n___luacode___\nbig = "a"\nfor i = 1, 13 do big = big .. big end\nfunction _draw()\n  local s = string.format("%s%s%s", big, big, big)\nend\n'
  );
  const a = createLiko12Adapter();
  assert.equal(a.load(disk).ok, true);
  assert.equal(a.runFrame().code, "string_limit");
});

test("LIKO-12 R2 hardening: restoreState rejects oversized table entries (oracle: MAX_TABLE_ENTRIES)", () => {
  const a = createLiko12Adapter();
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const big = JSON.parse(JSON.stringify(snap.envelope));
  big.payload.vmState.heap.push({ t: "tbl", entries: new Array(4097).fill([{ t: "num", v: 1 }, { t: "num", v: 2 }]) });
  assert.equal(a.restore(big).ok, false);
});

test("LIKO-12 R2 hardening: cross-frame persistent tables enforce MAX_TOTAL_ALLOC (oracle: alloc_limit)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=alloc;\n___luacode___\nitems = {}\nfunction _update()\n  for i = 1, 500 do\n    local t = {1,2,3,4,5,6,7,8,9,10}\n    table.insert(items, t)\n  end\nend\n"
  );
  const a = createLiko12Adapter({ maxFuelPerFrame: 500000 });
  assert.equal(a.load(disk).ok, true);
  let res;
  for (let f = 0; f < 10; f++) {
    res = a.runFrame();
    if (!res.ok) break;
  }
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("LIKO-12 R2 hardening: AST depth limits catch unary & pow chains without RangeError (oracle: ast_depth)", () => {
  const notDisk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\nx = " + "not ".repeat(150) + "true\n");
  const powDisk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\nx = " + "2^".repeat(150) + "2\n");
  const a = createLiko12Adapter();
  assert.equal(a.load(notDisk).code, "ast_depth");
  assert.equal(a.load(powDisk).code, "ast_depth");
});

test("LIKO-12 R2 hardening: keyDown/keyUp ignore prototype keys and parser rejects 0x, 2^10000, unsafe metadata (oracle: sandbox edges)", () => {
  const a = createLiko12Adapter();
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(a.keyDown("toString"), false);
  assert.equal(a.keyUp("__proto__"), false);

  const bareHex = new TextEncoder().encode("LK12;OSGame;name=h;\n___luacode___\nx = 0x\n");
  assert.equal(a.load(bareHex).code, "syntax_error");

  const overflowPow = new TextEncoder().encode("LK12;OSGame;name=p;\n___luacode___\nx = 2 ^ 10000\n");
  assert.equal(a.load(overflowPow).code, "numeric_overflow");

  const badMeta = new TextEncoder().encode("LK12;OSGame;author=../etc/passwd;\n___luacode___\nx = 1\n");
  assert.equal(a.load(badMeta).code, "path_traversal");
});

test("LIKO-12 R3 hardening: while-loop binary/postfix chains hit ast_depth without RangeError (oracle: MAX_AST_DEPTH)", () => {
  const cases = [
    "x = a" + ".b".repeat(5000) + "\n",
    "x = a" + "[0]".repeat(5000) + "\n",
    "x = " + "1+".repeat(5000) + "1\n",
    "x = " + "a or ".repeat(100) + "b\n",
    "x = " + "a and ".repeat(100) + "b\n",
    "x = " + "1*".repeat(100) + "1\n",
  ];
  const a = createLiko12Adapter();
  for (const src of cases) {
    const disk = new TextEncoder().encode("LK12;OSGame;name=d;\n___luacode___\n" + src);
    assert.equal(a.load(disk).code, "ast_depth", `expected ast_depth for ${src.slice(0, 24)}...`);
  }
});

test("LIKO-12 R3 hardening: string.format rejects missing args cleanly instead of TypeError (oracle: missing_format_arg)", () => {
  const a = createLiko12Adapter();
  for (const call of ['string.format("%s")', 'string.format("%d")', "string.format()"]) {
    const disk = new TextEncoder().encode(`LK12;OSGame;name=fmt;\n___luacode___\nfunction _draw()\n  local s = ${call}\nend\n`);
    assert.equal(a.load(disk).ok, true);
    assert.equal(a.runFrame().code, "missing_format_arg", `expected missing_format_arg for ${call}`);
  }
  const okDisk = new TextEncoder().encode('LK12;OSGame;name=fmt;\n___luacode___\nfunction _draw()\n  local s = string.format("%s:%d", "ok", 7)\n  if s == "ok:7" then clear(11) end\nend\n');
  assert.equal(a.load(okDisk).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x6d, 0xaa, 0x2c, 255]); // 11 green
});

test("LIKO-12 R3 hardening: rectfill flood halts cleanly with fuel_exhausted (oracle: proportional area fuel)", () => {
  const disk = new TextEncoder().encode(
    "LK12;OSGame;name=flood;\n___luacode___\nfunction _draw()\n  for i = 1, 2000 do\n    rectfill(0, 0, 192, 128, i)\n  end\nend\n"
  );
  const a = createLiko12Adapter();
  assert.equal(a.load(disk).ok, true);
  const t0 = performance.now();
  const r = a.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(r.ok, false);
  assert.equal(r.code, "fuel_exhausted");
  assert.ok(elapsed < 100, `rectfill flood took ${elapsed.toFixed(1)}ms, expected < 100ms`);
});

test("LIKO-12 R4 hardening: rect, line, and print floods halt cleanly with fuel_exhausted (oracle: proportional line/text fuel & <= maxFuelPerFrame)", () => {
  const cases = [
    {
      name: "rect",
      body: "for i = 1, 10000 do\n    rect(0, 0, 100000, 100000, i)\n  end",
    },
    {
      name: "line",
      body: "for i = 1, 10000 do\n    line(0, 0, 191, 127, i)\n  end",
    },
    {
      name: "print",
      body: `for i = 1, 1000 do\n    print("${"A".repeat(4000)}", 0, 0, i)\n  end`,
    },
  ];
  for (const tc of cases) {
    const disk = new TextEncoder().encode(
      `LK12;OSGame;name=dos;\n___luacode___\nfunction _draw()\n  ${tc.body}\nend\n`
    );
    const a = createLiko12Adapter();
    assert.equal(a.load(disk).ok, true);
    const t0 = performance.now();
    const r = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(r.ok, false, `${tc.name} flood should fail`);
    assert.equal(r.code, "fuel_exhausted", `${tc.name} flood should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} flood took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Non-finite coordinates are safely ignored.
  const nanDisk = new TextEncoder().encode(
    "LK12;OSGame;name=nan;\n___luacode___\nfunction _draw()\n  line(0, 0, nil, 10, 7)\n  print('HI', 'bad', 0, 7)\nend\n"
  );
  const aNan = createLiko12Adapter();
  assert.equal(aNan.load(nanDisk).ok, true);
  assert.equal(aNan.runFrame().ok, true);

  // scout.lk12 remains well under a small fuel budget.
  const aScout = createLiko12Adapter({ maxFuelPerFrame: 1000 });
  assert.equal(aScout.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(aScout.runFrame().ok, true);
  assert.ok(aScout.getDiagnostics().fuelUsed <= 1000);
});

test("LIKO-12 R2 hardening: restoreState rejects prototype ref.id, unreferenced heap bloat, unknown tags, and fb >= 16 (oracle: restore schema & 4bpp invariant)", () => {
  const a = createLiko12Adapter();
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  for (const badId of ["push", "constructor", "toString", "length", -1, 999, 1.5]) {
    const tampered = JSON.parse(JSON.stringify(snap.envelope));
    tampered.payload.vmState.userGlobals.push(["x", { t: "ref", id: badId }]);
    const res = a.restore(tampered);
    assert.equal(res.ok, false, `ref.id=${String(badId)} must fail`);
    assert.equal(res.code, "corrupt_heap_ref");
  }

  const bloated = JSON.parse(JSON.stringify(snap.envelope));
  for (let i = 0; i < 5; i++) {
    bloated.payload.vmState.heap.push({ t: "tbl", entries: new Array(4000).fill(0) });
  }
  assert.equal(a.restore(bloated).code, "alloc_limit");

  const bogusTag = JSON.parse(JSON.stringify(snap.envelope));
  bogusTag.payload.vmState.heap.push({ t: "bogus", entries: [] });
  assert.equal(a.restore(bogusTag).code, "invalid_payload");

  const badFb = JSON.parse(JSON.stringify(snap.envelope));
  badFb.payload.vmState.fbBase64 = Buffer.from(new Uint8Array(192 * 128).fill(99)).toString("base64");
  assert.equal(a.restore(badFb).code, "invalid_payload");

  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("LIKO-12 R2 hardening: string.format, #t, table.insert/remove, and pairs/ipairs floods halt cleanly (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const cases = [
    {
      name: "string.format",
      code: 's = "a"\nfor i = 1, 14 do s = s .. s end\nfunction _draw()\n  while true do string.format(s) end\nend\n',
    },
    {
      name: "pairs-break",
      code: "t = {}\nfor i = 1, 4096 do t[i] = i end\nfunction _draw()\n  while true do for k, v in pairs(t) do break end end\nend\n",
    },
    {
      name: "ipairs-break",
      code: "t = {}\nfor i = 1, 4096 do t[i] = i end\nfunction _draw()\n  while true do for k, v in ipairs(t) do break end end\nend\n",
    },
    {
      name: "table-len",
      code: "t = {}\nfor i = 1, 4096 do t[i] = 1 end\nfunction _draw()\n  while true do local n = #t end\nend\n",
    },
    {
      name: "table-insert-remove",
      code: "t = {}\nfor i = 1, 4095 do t[i] = i end\nfunction _draw()\n  while true do table.insert(t, 1); table.remove(t) end\nend\n",
    },
  ];
  for (const tc of cases) {
    const disk = new TextEncoder().encode(`LK12;OSGame;name=dos;\n___luacode___\n${tc.code}`);
    const a = createLiko12Adapter();
    assert.equal(a.load(disk).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} should fail`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded cap`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("LIKO-12 R2 hardening: stdlib tables are read-only and reassigned globals still count toward MAX_TOTAL_ALLOC (oracle: readonly_stdlib & alloc_limit)", () => {
  const a = createLiko12Adapter();
  for (const stmt of ["math.bag = {}", 'math["bag"] = {}', "string.x = 1", "table.x = 1", "table.insert(math, 1)"]) {
    const disk = new TextEncoder().encode(`LK12;OSGame;name=ro;\n___luacode___\n${stmt}\n`);
    assert.equal(a.load(disk).code, "readonly_stdlib", `expected readonly_stdlib for ${stmt}`);
  }

  // Reassigning global `math` to a user table cannot bypass cross-frame MAX_TOTAL_ALLOC.
  const reassignDisk = new TextEncoder().encode(
    "LK12;OSGame;name=re;\n___luacode___\nmath = {}\nfunction _update()\n  for i = 1, 500 do\n    table.insert(math, {1,2,3,4,5,6,7,8,9,10})\n  end\nend\n"
  );
  const a2 = createLiko12Adapter({ maxFuelPerFrame: 500000 });
  assert.equal(a2.load(reassignDisk).ok, true);
  let res;
  for (let f = 0; f < 10; f++) {
    res = a2.runFrame();
    if (!res.ok) break;
  }
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("LIKO-12 R2 hardening: parseLua enforces EOF, .lk12 rejects path-traversal sections/headers & duplicate sections, and blocks getfenv/setfenv/collectgarbage (oracle: fail-closed parser & sandbox)", () => {
  const a = createLiko12Adapter();
  const enc = new TextEncoder();

  // Stray end followed by forbidden host calls must fail closed at validate() & load().
  const strayEnd = enc.encode('LK12;OSGame;C=1;name=probe;\n___luacode___\nend\nos.execute("id")\nrequire("ffi")\n');
  assert.equal(a.validate(strayEnd).code, "syntax_error");
  assert.equal(a.load(strayEnd).code, "syntax_error");

  // Traversal in section headers and header parts with eq === 0.
  const travSec1 = enc.encode("LK12;OSGame;name=ok;\n___../evil___\ndata\n___luacode___\nx = 1\n");
  const travSec2 = enc.encode("LK12;OSGame;name=ok;\n___/etc/passwd___\ndata\n___luacode___\nx = 1\n");
  const travHdr = enc.encode("LK12;OSGame;=/etc/passwd;\n___luacode___\nx = 1\n");
  assert.equal(a.validate(travSec1).code, "path_traversal");
  assert.equal(a.validate(travSec2).code, "path_traversal");
  assert.equal(a.validate(travHdr).code, "path_traversal");

  // Duplicate sections must be rejected.
  const dupSec = enc.encode('LK12;OSGame;name=dup;\n___luacode___\nos.execute("id")\n___luacode___\nx = 1\n');
  assert.equal(a.validate(dupSec).code, "duplicate_section");
  assert.equal(a.load(dupSec).code, "duplicate_section");

  // Forbidden globals completeness.
  for (const name of ["getfenv", "setfenv", "collectgarbage"]) {
    const disk = enc.encode(`LK12;OSGame;name=fg;\n___luacode___\nfunction _update() local x = ${name} end\n`);
    assert.equal(a.validate(disk).code, "forbidden_api", `${name} must fail validate`);
    assert.equal(a.load(disk).code, "forbidden_api", `${name} must fail load`);
  }
});

test("LIKO-12 R2 hardening: Contract #3 validate() metadata, setInput({buttons:[]}) release, stateVersion=0 refusal, and load(bytes, null) safety (oracle: PROJECT.md Contracts #3 & #4)", () => {
  const a = createLiko12Adapter();
  const v = a.validate(scoutBytes);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, LIKO12_SYSTEM_DESCRIPTOR.profileId);
  assert.equal(v.digest, sha256Hex(scoutBytes));
  assert.equal(v.sizeBytes, scoutBytes.length);

  assert.equal(a.load(scoutBytes, null).ok, true);
  // Button 2 = ArrowRight; press then clear via empty buttons array.
  assert.equal(a.setInput({ buttons: [false, false, true] }), true);
  assert.equal(a.runFrame().ok, true);
  const fMoved = a.getFrame();
  // Scout started at x=40, moved +2 => x=42 (spans x=42..49), center (45, 51) is blue (#597dce).
  assert.deepEqual(pixelRgba(fMoved, 45, 51), [0x59, 0x7d, 0xce, 255]);
  assert.deepEqual(pixelRgba(fMoved, 50, 51), [0x30, 0x34, 0x6d, 255]);
  assert.equal(a.setInput({ buttons: [] }), true);
  assert.equal(a.runFrame().ok, true);
  const fStopped = a.getFrame();
  // Scout must NOT move further to x=44: framebuffer stays byte-identical and (50,51) stays background.
  assert.deepEqual(fStopped.rgba, fMoved.rgba);
  assert.deepEqual(pixelRgba(fStopped, 45, 51), [0x59, 0x7d, 0xce, 255]);
  assert.deepEqual(pixelRgba(fStopped, 50, 51), [0x30, 0x34, 0x6d, 255]);

  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const v0 = a.restore({ ...snap.envelope, stateVersion: 0 });
  assert.equal(v0.ok, false);
  assert.equal(v0.code, "unsupported_state_version");
  assert.equal(a.getDiagnostics().frameCount, 2);
});

test("LIKO-12 R2 PBT: seeded fuzz mutations of parseLk12Disk/validate never throw uncaught exceptions (oracle: fail-closed parser invariant)", () => {
  let state = 0x11c01234;
  const nextU32 = () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
  const adapter = createLiko12Adapter();
  const enc = new TextEncoder();
  for (let trial = 0; trial < 200; trial++) {
    let input;
    if (trial < 120) {
      const len = trial % 3 === 0 ? (nextU32() % (scoutBytes.length + 1)) : scoutBytes.length;
      input = new Uint8Array(scoutBytes.subarray(0, len));
      const flips = 1 + (nextU32() % 6);
      for (let f = 0; f < flips && input.length > 0; f++) {
        input[nextU32() % input.length] = nextU32() & 0xff;
      }
    } else {
      const toks = ["local ", "function ", "if ", "then ", "else ", "end ", "for ", "while ", "do ", "repeat ", "until ", "0x", "0x1a", "a", "1", "(", ")", "{", "}", "\n", "___", "..", "/"];
      let code = "LK12;OSGame;name=fuzz;\n___luacode___\n";
      const count = 4 + (nextU32() % 24);
      for (let k = 0; k < count; k++) code += toks[nextU32() % toks.length];
      input = enc.encode(code);
    }
    const r = adapter.validate(input);
    assert.equal(typeof r.ok, "boolean");
    if (!r.ok) {
      assert.equal(typeof r.code, "string");
      assert.equal(typeof r.reason, "string");
    }
  }
});

test("LIKO-12 R3 hardening: color('abc') & math.random(-1e308, 1e308) prevent NaN/Infinity leaks and preserve restorable state (oracle: finite numeric invariant)", () => {
  const enc = new TextEncoder();
  const a = createLiko12Adapter();

  const colorDisk = enc.encode([
    "LK12;OSGame;name=col;",
    "___luacode___",
    'c0 = color(7)',
    'c1 = color("abc")',
    "c2 = color()",
    "r_ok = math.random(5, 5)",
    "function _draw()",
    "  if c0 == 7 and c1 == 7 and c2 == 7 and r_ok == 5 then clear(11) else clear(8) end",
    "end",
    "",
  ].join("\n"));
  assert.equal(a.load(colorDisk).ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(snap.envelope.payload.vmState.drawColor, 7);
  assert.equal(a.restore(snap.envelope).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x6d, 0xaa, 0x2c, 255]); // 11 green

  for (const call of [
    "math.random(-1e308, 1e308)",
    "math.random(1e308, -1e308)",
    "math.random(10, 5)",
    "math.random(0)",
    "math.random(-5)",
  ]) {
    const disk = enc.encode(`LK12;OSGame;name=rnd;\n___luacode___\nx = ${call}\n`);
    const res = a.load(disk);
    assert.equal(res.ok, false, `${call} must fail`);
    assert.equal(res.code, "value_error", `${call} must fail with value_error`);
  }
});

test("LIKO-12 R3 hardening: native table keys are skipped cleanly and iterative serializeState/restoreState handle deep table chains (oracle: round-trip parity & payload_too_complex)", () => {
  const enc = new TextEncoder();

  // Native function used as table key & value must round-trip cleanly without emitting { t: "skip" }.
  const nativeKeyDisk = enc.encode([
    "LK12;OSGame;name=nkey;",
    "___luacode___",
    "t = {}",
    "t[print] = 42",
    't["keep"] = 9',
    "t[1] = print",
    "function _draw()",
    '  if t["keep"] == 9 then clear(11) else clear(8) end',
    "end",
    "",
  ].join("\n"));
  const a1 = createLiko12Adapter();
  assert.equal(a1.load(nativeKeyDisk).ok, true);
  const snap1 = a1.snapshot();
  assert.equal(snap1.ok, true);
  const rest1 = a1.restore(snap1.envelope);
  assert.equal(rest1.ok, true, rest1.ok ? "" : rest1.reason);
  assert.equal(a1.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a1.getFrame(), 0, 0), [0x6d, 0xaa, 0x2c, 255]); // 11 green

  // 1800-deep valid table chain fits inside save-envelope node cap and round-trips iteratively.
  const deep1800Disk = enc.encode([
    "LK12;OSGame;name=d1800;",
    "___luacode___",
    "chain = {}",
    "for i = 1, 1800 do chain = { chain } end",
    "function _draw()",
    "  local cur = chain",
    "  local depth = 0",
    "  while cur[1] ~= nil do",
    "    cur = cur[1]",
    "    depth = depth + 1",
    "  end",
    "  if depth == 1800 then clear(11) else clear(8) end",
    "end",
    "",
  ].join("\n"));
  const a2 = createLiko12Adapter();
  assert.equal(a2.load(deep1800Disk).ok, true);
  const snap2 = a2.snapshot();
  assert.equal(snap2.ok, true, snap2.ok ? "" : snap2.reason);
  const a2Rest = createLiko12Adapter();
  assert.equal(a2Rest.load(deep1800Disk).ok, true);
  const rest2 = a2Rest.restore(snap2.envelope);
  assert.equal(rest2.ok, true, rest2.ok ? "" : rest2.reason);
  assert.equal(a2Rest.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a2Rest.getFrame(), 0, 0), [0x6d, 0xaa, 0x2c, 255]); // 11 green

  // 5000-deep valid table chain must NEVER throw Maximum call stack size exceeded in enc() -> structured payload_too_complex.
  const deep5kDisk = enc.encode("LK12;OSGame;name=d5k;\n___luacode___\na = {}\nfor i = 1, 5000 do a = { a } end\n");
  const a5k = createLiko12Adapter();
  assert.equal(a5k.load(deep5kDisk).ok, true);
  const snap5k = a5k.snapshot();
  assert.equal(snap5k.ok, false);
  assert.equal(snap5k.code, "payload_too_complex");
  assert.doesNotMatch(snap5k.reason, /Maximum call stack/i);
});

test("LIKO-12 R3 hardening: restoreState validates unreferenced heap tables, .lk12 rejects empty/dot/trailing-space sections, and hostile deep blob is caught (oracle: fail-closed parser & restore)", () => {
  const enc = new TextEncoder();
  const a = createLiko12Adapter();

  // .lk12 section marker hardening.
  const emptySec = enc.encode("LK12;OSGame;name=x;\n______\n___luacode___\nx=1\n");
  const dotSec = enc.encode("LK12;OSGame;name=x;\n___.___\nfoo\n___luacode___\nx=1\n");
  const travTrailSec = enc.encode("LK12;OSGame;name=x;\n___../evil___ \n___luacode___\nx=1\n");
  const trailValidSec = enc.encode("LK12;OSGame;name=x;\n___luacode___   \nx=1\n");
  assert.equal(a.validate(emptySec).code, "invalid_section");
  assert.equal(a.load(emptySec).code, "invalid_section");
  assert.equal(a.validate(dotSec).code, "invalid_section");
  assert.equal(a.load(dotSec).code, "invalid_section");
  assert.equal(a.validate(travTrailSec).code, "path_traversal");
  assert.equal(a.load(travTrailSec).code, "path_traversal");
  assert.equal(a.validate(trailValidSec).code, "invalid_section");
  assert.equal(a.load(trailValidSec).code, "invalid_section");

  // Unreferenced heap node tampering & hostile deep blob.payload.
  assert.equal(a.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const badStdlib = JSON.parse(JSON.stringify(snap.envelope));
  badStdlib.payload.vmState.heap.push({ t: "tbl", entries: [[{ t: "num", v: 1 }, { t: "stdlib", name: "io" }]] });
  assert.equal(a.restore(badStdlib).code, "invalid_payload");

  const badTag = JSON.parse(JSON.stringify(snap.envelope));
  badTag.payload.vmState.heap.push({ t: "tbl", entries: [[{ t: "num", v: 1 }, { t: "bogus_tag" }]] });
  assert.equal(a.restore(badTag).code, "invalid_payload");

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

test("LIKO-12 R4 hardening: metered toNum, hoisted line/circ/rect/print mapColor, and metered 16K UTF-16 string compares bound CPU floods (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const enc = new TextEncoder();
  const u16k = "\u3000".repeat(16383) + "1";
  const mid16k = "0." + (5n ** 1075n).toString().padStart(1075, "0") + "0".repeat(16378 - 1078) + "1";
  const cjk1 = "中".repeat(16383) + "1";
  const cjk2 = "中".repeat(16383) + "2";
  const cases = [
    { name: "sub-u16k", code: `s = "${u16k}"\nfunction _update() while true do local x = s - s end end` },
    { name: "point-u16k", code: `s = "${u16k}"\nfunction _update() while true do point(s, s, s) end end` },
    { name: "point-mid16k", code: `s = "${mid16k}"\nfunction _update() while true do point(s, s, s) end end` },
    { name: "math-min-40-u16k", code: `s = "${u16k}"\nfunction _update() while true do local x = math.min(${Array(40).fill("s").join(",")}) end end` },
    { name: "tonum-u16k", code: `s = "${u16k}"\nfunction _update() while true do local x = tonum(s) end end` },
    { name: "line-col-u16k", code: `s = "${u16k}"\nfunction _update() while true do line(0, 0, 191, 0, s) end end` },
    { name: "circ-col-u16k", code: `s = "${u16k}"\nfunction _update() while true do circ(96, 64, 50, s) end end` },
    { name: "rect-col-u16k", code: `s = "${u16k}"\nfunction _update() while true do rect(0, 0, 100, 100, s) end end` },
    { name: "print-col-u16k", code: `s = "${u16k}"\nfunction _update() while true do print("${"8".repeat(40)}", 0, 0, s) end end` },
    { name: "strcmp-lt-16k-50x", code: `s1 = "${cjk1}"\ns2 = "${cjk2}"\nfunction _update() while true do\n${"  local x = s1 < s2\n".repeat(50)}end end` },
    { name: "strcmp-eq-16k-50x", code: `s1 = "${cjk1}"\ns2 = "${cjk2}"\nfunction _update() while true do\n${"  local x = s1 == s2\n".repeat(50)}end end` },
  ];
  for (const tc of cases) {
    const a = createLiko12Adapter();
    const disk = enc.encode(`LK12;OSGame;name=r4;\n___luacode___\n${tc.code}\n`);
    assert.equal(a.load(disk).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} should halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("LIKO-12 R4 semantics: mixed-type relational comparisons throw type_error, hoisted mapColor maps pal() once, and string.upper enforces MAX_STRING_LEN (oracle: Lua typing & single-pass palette map)", () => {
  const enc = new TextEncoder();
  for (const expr of ['"1" < 2', '1 <= "2"', "nil < 1", "true > 0", "{} >= {}"]) {
    const a = createLiko12Adapter();
    const disk = enc.encode(`LK12;OSGame;name=mix;\n___luacode___\nfunction _update() local x = (${expr}) end\n`);
    assert.equal(a.load(disk).ok, true, `${expr} should load`);
    const res = a.runFrame();
    assert.equal(res.ok, false, `${expr} must fail`);
    assert.equal(res.code, "type_error", `${expr} must fail with type_error`);
  }

  // pal(1, 2); pal(2, 11) must map color 1 -> 2 ONCE across rect/line/circ/print (never double-mapped to 11).
  const palDisk = enc.encode([
    "LK12;OSGame;name=pal1;",
    "___luacode___",
    "function _draw()",
    "  clear(0)",
    "  pal(1, 2)",
    "  pal(2, 11)",
    "  rect(0, 0, 10, 10, 1)",
    "  line(0, 20, 10, 20, 1)",
    "  circ(30, 30, 5, 1)",
    '  print("I", 0, 40, 1)',
    '  if ("a" < "b") and not ("b" < "a") and (1 < 2) and ("1" ~= 1) then point(0, 60, 11) end',
    "end",
    "",
  ].join("\n"));
  const aPal = createLiko12Adapter();
  assert.equal(aPal.load(palDisk).ok, true);
  assert.equal(aPal.runFrame().ok, true);
  const frame = aPal.getFrame();
  const col2 = [0x30, 0x34, 0x6d, 255]; // palette index 2 (dark blue)
  const col11 = [0x6d, 0xaa, 0x2c, 255]; // palette index 11
  assert.deepEqual(pixelRgba(frame, 0, 0), col2);
  assert.deepEqual(pixelRgba(frame, 5, 20), col2);
  assert.deepEqual(pixelRgba(frame, 35, 30), col2);
  assert.deepEqual(pixelRgba(frame, 1, 40), col2);
  assert.deepEqual(pixelRgba(frame, 0, 60), col11);

  // Unicode case expansion cannot exceed MAX_STRING_LEN.
  const aUp = createLiko12Adapter();
  const upDisk = enc.encode(`LK12;OSGame;name=up;\n___luacode___\ns = "${"ß".repeat(16384)}"\nfunction _update() local x = string.upper(s) end\n`);
  assert.equal(aUp.load(upDisk).ok, true);
  assert.equal(aUp.runFrame().code, "memory_limit");
});

test("LIKO-12 R5 regression [R4-REG-1]: drawLineColor guards float64 overflow Infinity coords so spendFuel never poisons fuelUsed to NaN (oracle: finite fuelUsed & fuel_exhausted)", () => {
  const enc = new TextEncoder();
  for (const stmt of [
    "rect(1e308, 0, 1e308, 10, 7)",
    "rect(0, 1e308, 10, 1e308, 7)",
    "rectfill(1e308, 0, 1e308, 10, 7)",
    "line(-1e308, -1e308, 1e308, 1e308, 7)",
  ]) {
    const a = createLiko12Adapter();
    const disk = enc.encode(`LK12;OSGame;name=reg1;\n___luacode___\nfunction _update()\n  ${stmt}\nend\n`);
    assert.equal(a.load(disk).ok, true);
    assert.equal(a.runFrame().ok, true);
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(Number.isFinite(fuelUsed), true, `${stmt} poisoned fuelUsed=${fuelUsed}`);
    assert.ok(fuelUsed > 0 && fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame);
  }

  for (const stmt of [
    "rect(1e308, 0, 1e308, 10, 7)",
    "rect(0, 1e308, 10, 1e308, 7)",
  ]) {
    const a = createLiko12Adapter();
    const disk = enc.encode(`LK12;OSGame;name=reg1loop;\n___luacode___\nfunction _update()\n  ${stmt}\n  while true do end\nend\n`);
    assert.equal(a.load(disk).ok, true);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false);
    assert.equal(res.code, "fuel_exhausted");
    assert.equal(Number.isFinite(fuelUsed), true);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame);
    assert.ok(elapsed < 250, `${stmt} + loop took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("LIKO-12 R5 hardening [R4-CRIT-3, R4-HIGH-1, R4-MED-1]: invoke/Local/Assign AST loops, 16K distinct-pointer Map keys, and Unicode ICU case-folding stay bounded (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const enc = new TextEncoder();
  const ps5k = Array.from({ length: 5000 }, (_, i) => `p${i}`).join(",");
  const b = "中".repeat(16383);
  const cases = [
    { name: "invoke-5000-params", code: `function f(${ps5k}) end\nfunction _update() while true do f() end end` },
    { name: "local-5000-names", code: `function _update() while true do local ${ps5k} end end` },
    { name: "assign-5000-targets", code: `function _update() while true do ${ps5k} = 1 end end` },
    { name: "table-get-16k-key", code: `b = "${b}"\nk1 = b .. "1"\nk2 = b .. "1"\nt = {}\nt[k1] = 42\nfunction _update() while true do\n${"  local v = t[k2]\n".repeat(50)}end end` },
    { name: "table-set-16k-key", code: `b = "${b}"\nk1 = b .. "1"\nk2 = b .. "1"\nt = {}\nt[k1] = 42\nfunction _update() while true do\n${"  t[k2] = 2\n".repeat(50)}end end` },
    { name: "icu-Idot-lower", code: `s = "${"\u0130".repeat(8192)}"\nfunction _update() while true do local x = string.lower(s) end end` },
    { name: "icu-ffi-upper", code: `s = "${"ﬃ".repeat(5461)}"\nfunction _update() while true do local x = string.upper(s) end end` },
  ];
  for (const tc of cases) {
    const a = createLiko12Adapter();
    const disk = enc.encode(`LK12;OSGame;name=r5;\n___luacode___\n${tc.code}\n`);
    assert.equal(a.load(disk).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} must halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} must hit fuel_exhausted`);
    assert.ok(fuelUsed <= LIKO12_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("LIKO-12 R5 hardening [R4-HIGH-2 & R4-MED-2]: static AST function pre-registration eliminates funcsById leak & enables resetSameRom()->restore(), and restoreState validates keys, audioEvents, and palette/button arrays (oracle: constant static func IDs & fail-closed restore)", () => {
  const enc = new TextEncoder();

  // 60 frames x 25,000 runtime anonymous functions must keep static AST function IDs constant (zero funcsById growth).
  const leakDisk = enc.encode([
    "LK12;OSGame;name=noleak;",
    "___luacode___",
    "function _update()",
    "  for i = 1, 25000 do local f = function() end end",
    "  last_f = function() return 1 end",
    "end",
    "",
  ].join("\n"));
  const aLeak = createLiko12Adapter();
  assert.equal(aLeak.load(leakDisk).ok, true);
  for (let f = 0; f < 60; f++) {
    assert.equal(aLeak.runFrame().ok, true);
  }
  const leakSnap = aLeak.snapshot();
  assert.equal(leakSnap.ok, true);
  const lastF = leakSnap.envelope.payload.vmState.userGlobals.find(([k]) => k === "last_f");
  assert.ok(lastF && lastF[1].t === "fn");
  assert.equal(lastF[1].id, 3, "static AST func ID must remain constant (3), not grow to 1,500,000");

  // Runtime-created FuncExpr and LocalFunc survive runFrame() -> snapshot() -> resetSameRom() -> restore() -> runFrame().
  const rtDisk = enc.encode([
    "LK12;OSGame;name=rtfn;",
    "___luacode___",
    "function _update()",
    "  if not g then",
    "    local function inner() return 40 end",
    "    g = function() return 37 end",
    "    h = inner",
    "  end",
    "  save_data(0, g() + h())",
    "end",
    "",
  ].join("\n"));
  const aRt = createLiko12Adapter();
  assert.equal(aRt.load(rtDisk).ok, true);
  assert.equal(aRt.runFrame().ok, true);
  assert.equal(aRt.getStorage()[0], 77);
  const rtSnap = aRt.snapshot();
  assert.equal(rtSnap.ok, true);
  assert.equal(aRt.resetSameRom().ok, true);
  assert.equal(aRt.getStorage()[0], 0);
  const rtRest = aRt.restore(rtSnap.envelope);
  assert.equal(rtRest.ok, true, rtRest.ok ? "" : rtRest.reason);
  assert.equal(aRt.runFrame().ok, true);
  assert.equal(aRt.getStorage()[0], 77);

  // restoreState rejects 100K userGlobals keys, injected audioEvents, and malformed palMap/paltMap/buttons/prevButtons.
  const aTamper = createLiko12Adapter();
  assert.equal(aTamper.load(scoutBytes, { cartId: "liko12/scout" }).ok, true);
  aTamper.keyDown("z");
  assert.equal(aTamper.runFrame().ok, true);
  const baseSnap = aTamper.snapshot().envelope;
  assert.equal(aTamper.getAudioEvents().length, 1);

  const bigKey = JSON.parse(JSON.stringify(baseSnap));
  bigKey.payload.vmState.userGlobals.push(["k".repeat(100000), { t: "num", v: 1 }]);
  assert.equal(aTamper.restore(bigKey).code, "invalid_payload");

  const emptyKey = JSON.parse(JSON.stringify(baseSnap));
  emptyKey.payload.vmState.userGlobals.push(["", { t: "num", v: 1 }]);
  assert.equal(aTamper.restore(emptyKey).code, "invalid_payload");

  const injectedAudio1 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio1.payload.vmState.audioEvents = [{ evil: "injected" }];
  assert.equal(aTamper.restore(injectedAudio1).code, "invalid_payload");

  const injectedAudio2 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio2.payload.vmState.audioEvents = [{ kind: "sfx", id: 0, frame: 0, muted: true, evil: "injected" }];
  assert.equal(aTamper.restore(injectedAudio2).code, "invalid_payload");

  for (const [field, badVal] of [
    ["palMap", "corrupted"],
    ["palMap", [0, 1, 2]],
    ["palMap", new Array(16).fill(99)],
    ["paltMap", "corrupted"],
    ["paltMap", new Array(16).fill(5)],
    ["buttons", "corrupted"],
    ["prevButtons", new Array(16).fill(2)],
    ["drawColor", 99],
  ]) {
    const bad = JSON.parse(JSON.stringify(baseSnap));
    bad.payload.vmState[field] = badVal;
    assert.equal(aTamper.restore(bad).code, "invalid_payload", `${field}=${JSON.stringify(badVal)} must fail with invalid_payload`);
  }

  // Clean restore still preserves valid audio event without extra properties.
  assert.equal(aTamper.restore(baseSnap).ok, true);
  assert.equal(aTamper.getAudioEvents().length, 1);
  assert.deepEqual(Object.keys(aTamper.getAudioEvents()[0]).sort(), ["frame", "id", "kind", "muted"]);
});

test("LIKO-12 R6 hardening [R5-HIGH-1]: lexLua caps identifiers at MAX_IDENT_LEN=256 (rejecting 257/20K with syntax_error) and 256-char identifiers round-trip snapshot()->restore() (oracle: syntax_error & deterministic restore)", () => {
  const enc = new TextEncoder();
  for (const len of [257, 20000]) {
    const id = "v" + "a".repeat(len - 1);
    const disk = enc.encode(`LK12;OSGame;name=idcap;\n___luacode___\n${id} = 1\n`);
    const a = createLiko12Adapter();
    assert.equal(a.validate(disk).code, "syntax_error", `${len}-char ident validate() must fail with syntax_error`);
    assert.equal(a.load(disk).code, "syntax_error", `${len}-char ident load() must fail with syntax_error`);
  }

  const id256 = "v" + "a".repeat(255);
  const disk256 = enc.encode([
    "LK12;OSGame;name=id256;",
    "___luacode___",
    `${id256} = 41`,
    "function _update()",
    `  ${id256} = ${id256} + 1`,
    `  save_data(0, ${id256})`,
    "end",
    "",
  ].join("\n"));
  const a256 = createLiko12Adapter();
  assert.equal(a256.load(disk256).ok, true);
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

test("LIKO-12 WASM core satisfies canonical Plaza ABI v1, zero imports, and rejects negative .wasm fixtures (oracle: M5 WASM ABI)", () => {
  const valid = validateLiko12CoreWasm(coreWasmBytes);
  assert.equal(valid.ok, true, valid.ok ? "" : valid.reason);
  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  // Missing coreWasmBytes fails closed (no JS VM fallback)
  const noCore = rawCreateLiko12Adapter();
  const miss = noCore.load(scoutBytes);
  assert.equal(miss.ok, false);
  assert.equal(miss.code, "missing_core_wasm");

  // Execution tier is browser-wasm-sync
  const adapter = createLiko12Adapter();
  assert.equal(adapter.load(scoutBytes).ok, true);
  assert.equal(adapter.getDiagnostics().executionTier, "browser-wasm-sync");

  // Negative .wasm fixtures
  const badImport = readFixture("bad-import.wasm");
  assert.equal(validateLiko12CoreWasm(badImport).code, "imports_forbidden");
  assert.equal(rawCreateLiko12Adapter({ coreWasmBytes: badImport }).load(scoutBytes).code, "imports_forbidden");

  const oversizedMem = readFixture("oversized-mem.wasm");
  assert.equal(validateLiko12CoreWasm(oversizedMem).code, "memory_too_large");
  assert.equal(rawCreateLiko12Adapter({ coreWasmBytes: oversizedMem }).load(scoutBytes).code, "memory_too_large");

  const startSec = readFixture("start-section.wasm");
  assert.equal(validateLiko12CoreWasm(startSec).code, "start_section_forbidden");
  assert.equal(rawCreateLiko12Adapter({ coreWasmBytes: startSec }).load(scoutBytes).code, "start_section_forbidden");

  // #3352 build.sh strict argument contract
  const buildSh = path.join(fixturesDir, "build.sh");
  const badArg = spawnSync("bash", [buildSh, "--unexpected"], { encoding: "utf8" });
  assert.equal(badArg.status, 2);
});
