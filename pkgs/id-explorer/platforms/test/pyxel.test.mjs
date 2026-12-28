import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";
import { validateSystemDescriptor } from "../system-registry.mjs";
import {
  PYXEL_SYSTEM_DESCRIPTOR,
  createPyxelAdapter as createRawPyxelAdapter,
  parsePyxapp,
  validatePyxelCoreWasm,
} from "../adapters/pyxel.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures/pyxel");
const adapterPath = path.resolve(here, "../adapters/pyxel.mjs");

const readFixture = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));
const coreWasmBytes = readFixture("core/pyxel_core.wasm");
const createPyxelAdapter = (opts = {}) => createRawPyxelAdapter({ coreWasmBytes, ...opts });
const beaconBytes = readFixture("beacon.pyxapp");
const unsafeImportBytes = readFixture("unsafe-import.pyxapp");
const unsafeDunderBytes = readFixture("unsafe-dunder.pyxapp");
const zipBombBytes = readFixture("zip-bomb.pyxapp");
const pathTraversalBytes = readFixture("path-traversal.pyxapp");
const corruptBytes = readFixture("corrupt.pyxapp");

function pixelRgba(frame, x, y) {
  const i = (y * frame.width + x) * 4;
  return [frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2], frame.rgba[i + 3]];
}

// Local CRC-32 + ZIP builder for unit tests of adversarial ZIP shapes.
const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  CRC_TABLE[i] = c >>> 0;
}
function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function makeTestZip(entries, { flag = 0, verMadeBy = 0x0314, extAttr = 0o100644 << 16, overlap = false } = {}) {
  const enc = new TextEncoder();
  const locals = [];
  const centrals = [];
  let off = 0;
  for (let idx = 0; idx < entries.length; idx++) {
    const e = entries[idx];
    const nameB = enc.encode(e.name);
    const raw = e.data instanceof Uint8Array ? e.data : enc.encode(e.data);
    const method = e.method ?? 0;
    const comp = method === 8 ? new Uint8Array(zlib.deflateRawSync(raw)) : raw;
    const crcVal = crc32(raw);
    const localOff = overlap && idx === 1 ? 0 : off;

    const lh = new Uint8Array(30 + nameB.length);
    const lv = new DataView(lh.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint16(6, flag, true);
    lv.setUint16(8, method, true);
    lv.setUint32(14, crcVal, true);
    lv.setUint32(18, comp.length, true);
    lv.setUint32(22, raw.length, true);
    lv.setUint16(26, nameB.length, true);
    lh.set(nameB, 30);

    const ch = new Uint8Array(46 + nameB.length);
    const cv = new DataView(ch.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, verMadeBy, true);
    cv.setUint16(6, 20, true);
    cv.setUint16(8, flag, true);
    cv.setUint16(10, method, true);
    cv.setUint32(16, crcVal, true);
    cv.setUint32(20, comp.length, true);
    cv.setUint32(24, raw.length, true);
    cv.setUint16(28, nameB.length, true);
    cv.setUint32(38, extAttr, true);
    cv.setUint32(42, localOff, true);
    ch.set(nameB, 46);

    if (!(overlap && idx === 1)) {
      locals.push(lh, comp);
      off += lh.length + comp.length;
    }
    centrals.push(ch);
  }
  const cdLen = centrals.reduce((s, c) => s + c.length, 0);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(8, entries.length, true);
  ev.setUint16(10, entries.length, true);
  ev.setUint32(12, cdLen, true);
  ev.setUint32(16, off, true);
  const all = [...locals, ...centrals, eocd];
  const out = new Uint8Array(all.reduce((s, p) => s + p.length, 0));
  let p = 0;
  for (const part of all) { out.set(part, p); p += part.length; }
  return out;
}

test("Pyxel descriptor and adapter satisfy Contracts #1 and #3 (oracle: system-registry.mjs & adapter-contract.mjs)", () => {
  const descRes = validateSystemDescriptor(PYXEL_SYSTEM_DESCRIPTOR);
  assert.equal(descRes.ok, true, descRes.ok ? "" : descRes.errors.join("; "));
  assert.equal(descRes.value.cabinetRoute, "/try/system/pyxel/");
  assert.equal(descRes.value.status, "experimental");
  assert.equal(descRes.value.capabilities.stepMode, "frame");

  const adapter = createPyxelAdapter();
  assertAdapterContract(adapter);
  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.instructionStep, false);
  assert.equal(diag.loaded, false);
});

test("Pyxel fixture manifest matches schema and beacon.pyxapp digest (oracle: cartridge-manifest.schema.json)", () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));
  assert.equal(manifest.length, 1);
  const res = validateCartridgeManifest(manifest[0]);
  assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
  assert.equal(manifest[0].sha256, sha256Hex(beaconBytes));
  assert.equal(manifest[0].sizeBytes, beaconBytes.length);
});

test("Pyxel adapter source contains zero forbidden host/network/pyodide/CDN APIs (oracle: M0 isolation policy)", () => {
  const src = fs.readFileSync(adapterPath, "utf8");
  for (const banned of [
    /\bimport\s+.*["']node:/,
    /\brequire\s*\(/,
    /\bimport\s*\(/,
    /\beval\s*\(/,
    /\bnew\s+Function\s*\(/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bXMLHttpRequest\b/,
    /\bWebSocket\b/,
    /pyodide/i,
    /kitao\.dev/i,
    /cdn\.jsdelivr\.net/i,
    /\bMath\.random\s*\(/,
    /\bDate\.now\s*\(/,
  ]) {
    assert.equal(banned.test(src), false, `pyxel adapter matched banned pattern ${banned}`);
  }
});

test("beacon.pyxapp decompresses via pure-JS DEFLATE, renders 160x120 Pyxel palette, moves on input, and persists save_data (oracle: beacon main.py coordinates & Pyxel palette)", () => {
  const parsed = parsePyxapp(beaconBytes);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.startupScript, "beacon/main.py");

  const adapter = createPyxelAdapter();
  const mutableCopy = new Uint8Array(beaconBytes);
  const loadRes = adapter.load(mutableCopy, { cartId: "pyxel/beacon" });
  assert.equal(loadRes.ok, true);
  // Mutate caller's buffer to verify defensive copy for resetSameRom().
  mutableCopy.fill(0);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);
  const frame1 = adapter.getFrame();
  assert.equal(frame1.width, 160);
  assert.equal(frame1.height, 120);
  assert.equal(frame1.rgba.length, 160 * 120 * 4);
  // cls(1) = navy (#2b335f)
  assert.deepEqual(pixelRgba(frame1, 100, 50), [0x2b, 0x33, 0x5f, 255]);
  // rect(12,12,24,14,3) + rectb(12,12,24,14,7)
  assert.deepEqual(pixelRgba(frame1, 12, 12), [0xee, 0xee, 0xee, 255]);
  assert.deepEqual(pixelRgba(frame1, 20, 18), [0x19, 0x95, 0x9c, 255]);
  // circ(40,48,6,10) center yellow (#e9c35b)
  assert.deepEqual(pixelRgba(frame1, 40, 48), [0xe9, 0xc3, 0x5b, 255]);
  // pset(150,10,8) red (#d4186c)
  assert.deepEqual(pixelRgba(frame1, 150, 10), [0xd4, 0x18, 0x6c, 255]);
  // line(0,110,159,110,12) cyan (#7696de)
  assert.deepEqual(pixelRgba(frame1, 80, 110), [0x76, 0x96, 0xde, 255]);

  // Press ArrowRight + Z: moves circle +2 x and increments save_data[0] + emits muted audio event.
  assert.equal(adapter.keyDown("ArrowRight"), true);
  assert.equal(adapter.keyDown("z"), true);
  const f2 = adapter.runFrame();
  assert.equal(f2.ok, true);
  assert.equal(f2.frameCount, 2);
  const frame2 = adapter.getFrame();
  assert.deepEqual(pixelRgba(frame2, 42, 48), [0xe9, 0xc3, 0x5b, 255]);
  assert.equal(adapter.getStorage()[0], 1);
  assert.equal(adapter.getAudioEvents().length, 1);
  assert.equal(adapter.getAudioEvents()[0].muted, true);

  // Pause halts runFrame; step advances exactly 1 frame.
  adapter.pause();
  const fp = adapter.runFrame();
  assert.equal(fp.ok, true);
  assert.equal(fp.ran, false);
  assert.equal(fp.paused, true);
  assert.equal(fp.frameCount, 2);
  const fs1 = adapter.step();
  assert.equal(fs1.ok, true);
  assert.equal(fs1.frameCount, 3);

  // resetSameRom uses defensive copy even though caller zeroed mutableCopy.
  adapter.keyUp("ArrowRight");
  adapter.keyUp("z");
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
  assert.equal(adapter.runFrame().ok, true);
  assert.deepEqual(pixelRgba(adapter.getFrame(), 40, 48), [0xe9, 0xc3, 0x5b, 255]);
});

test("Pyxel rejects all hostile/corrupt fixtures and preserves prior cart atomically (oracle: security & ZIP parser contract)", () => {
  const adapter = createPyxelAdapter();
  assert.equal(adapter.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  assert.equal(adapter.runFrame().ok, true);
  const beforeHash = adapter.getDiagnostics().guestHash;
  const beforeFrame = adapter.getDiagnostics().frameCount;

  assert.equal(adapter.load(unsafeImportBytes).code, "forbidden_import");
  assert.equal(adapter.load(unsafeDunderBytes).code, "forbidden_attribute");
  assert.equal(adapter.load(zipBombBytes).code, "zip_bomb");
  assert.equal(adapter.load(pathTraversalBytes).code, "path_traversal");
  assert.equal(adapter.load(corruptBytes).code, "crc_mismatch");

  // Also test encrypted, symlink, and overlapping ZIP byte ranges.
  const encrypted = makeTestZip([{ name: ".pyxapp_startup_script", data: "main.py\n" }, { name: "main.py", data: "x=1\n" }], { flag: 1 });
  assert.equal(parsePyxapp(encrypted).code, "encrypted_zip");
  const symlink = makeTestZip([{ name: ".pyxapp_startup_script", data: "main.py\n" }, { name: "main.py", data: "x=1\n" }], { verMadeBy: 0x0314, extAttr: 0o120777 << 16 });
  assert.equal(parsePyxapp(symlink).code, "symlink_forbidden");
  const overlap = makeTestZip([{ name: ".pyxapp_startup_script", data: "main.py\n" }, { name: "main.py", data: "x=1\n" }], { overlap: true });
  assert.equal(parsePyxapp(overlap).ok, false);

  // Prior cart untouched after all failed loads!
  assert.equal(adapter.getDiagnostics().guestHash, beforeHash);
  assert.equal(adapter.getDiagnostics().frameCount, beforeFrame);
});

test("Pyxel snapshot/restore round-trips state and rejects mismatch, future version, and cyclic heap (oracle: Contract #4 save-envelope & 3-color cycle check)", () => {
  const adapter = createPyxelAdapter();
  assert.equal(adapter.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  adapter.keyDown("ArrowRight");
  adapter.keyDown("z");
  adapter.runFrame();
  adapter.keyUp("z");
  adapter.runFrame();
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const savedFrame = adapter.getFrame();

  // Advance further, then restore back.
  adapter.runFrame();
  adapter.runFrame();
  assert.equal(adapter.getDiagnostics().frameCount, 4);
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 2);
  assert.deepEqual(adapter.getFrame().rgba, savedFrame.rgba);
  assert.equal(adapter.getStorage()[0], 1);

  // Mismatched systemId / profileId / sha256 / future stateVersion rejected non-destructively.
  assert.equal(adapter.restore({ ...snap.envelope, systemId: "tic80" }).code, "system_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, profileId: "other-v1" }).code, "profile_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, sha256: "0".repeat(64) }).code, "digest_mismatch");
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 99 }).code, "future_state_version");
  assert.equal(adapter.getDiagnostics().frameCount, 2);

  // Inject cyclic heap reference -> O(N) 3-color cycle detector rejects cleanly.
  const cyclic = JSON.parse(JSON.stringify(snap.envelope));
  cyclic.payload.vmState.heap.push({ t: "list", items: [{ t: "ref", id: cyclic.payload.vmState.heap.length }] });
  assert.equal(adapter.restore(cyclic).code, "cyclic_heap");
  assert.equal(adapter.getDiagnostics().frameCount, 2);
});

test("Pyxel Map-backed dicts block prototype pollution and fuel bounds infinite loops (oracle: sandbox invariants)", () => {
  const protoZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(16, 16)\nd = {'__proto__': 42}\nval = d['__proto__']\ndef u():\n    pass\ndef dr():\n    pyxel.cls(val % 16)\npyxel.run(u, dr)\n", method: 8 },
  ]);
  const a1 = createPyxelAdapter();
  assert.equal(a1.load(protoZip).ok, true);
  assert.equal(a1.runFrame().ok, true);
  assert.equal(({}).polluted, undefined);
  assert.deepEqual(pixelRgba(a1.getFrame(), 0, 0), [0xe9, 0xc3, 0x5b, 255]); // 42 % 16 = 10 yellow

  const loopZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(16, 16)\ndef u():\n    while True:\n        pass\ndef dr():\n    pass\npyxel.run(u, dr)\n", method: 8 },
  ]);
  const a2 = createPyxelAdapter({ maxFuelPerFrame: 500 });
  assert.equal(a2.load(loopZip).ok, true);
  assert.equal(a2.runFrame().code, "fuel_exhausted");
});

test("Pyxel build_fixtures.mjs enforces #3352 strict zero-arg CLI contract (oracle: exit code 2)", () => {
  const res = spawnSync(process.execPath, [path.join(fixturesDir, "build_fixtures.mjs"), "--bogus"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});

test("Pyxel R2 hardening: huge circ/circb bounded & fuel-charged (oracle: screen clipping & fuel cap)", () => {
  const hugeCircZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(32, 32)\ndef u():\n    pass\ndef dr():\n    pyxel.cls(0)\n    pyxel.circ(16, 16, 1000000000, 7)\n    pyxel.circb(16, 16, 1000000000, 8)\n    pyxel.circ(10000, 10000, 5, 9)\npyxel.run(u, dr)\n", method: 0 },
  ]);
  const a = createPyxelAdapter({ maxFuelPerFrame: 10000 });
  assert.equal(a.load(hugeCircZip).ok, true);
  const t0 = performance.now();
  const r = a.runFrame();
  assert.equal(r.ok, true);
  assert.ok(performance.now() - t0 < 100, "huge circ/circb must finish in bounded time");
  assert.deepEqual(pixelRgba(a.getFrame(), 16, 16), [0xee, 0xee, 0xee, 255]);
});

test("Pyxel R2 hardening: setInput([]) clears previously held keys (oracle: input state replacement)", () => {
  const keyZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(16, 16)\ndef u():\n    pass\ndef dr():\n    pyxel.cls(8 if pyxel.btn(pyxel.KEY_RIGHT) else 0)\npyxel.run(u, dr)\n", method: 0 },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(keyZip).ok, true);
  assert.equal(a.setInput({ keysDown: ["ArrowRight"] }), true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0xd4, 0x18, 0x6c, 255]);
  assert.equal(a.setInput({ keysDown: [] }), true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x00, 0x00, 0x00, 255]);
});

test("Pyxel R2 hardening: restoreState rejects oversized containers & unknown class names (oracle: MAX_CONTAINER_LEN & classesByName)", () => {
  const a = createPyxelAdapter();
  assert.equal(a.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const bigList = JSON.parse(JSON.stringify(snap.envelope));
  bigList.payload.vmState.heap.push({ t: "list", items: new Array(4097).fill({ t: "num", v: 1 }) });
  assert.equal(a.restore(bigList).ok, false);

  const bigDict = JSON.parse(JSON.stringify(snap.envelope));
  bigDict.payload.vmState.heap.push({ t: "dict", entries: new Array(4097).fill([{ t: "num", v: 1 }, { t: "num", v: 2 }]) });
  assert.equal(a.restore(bigDict).ok, false);

  const badInst = JSON.parse(JSON.stringify(snap.envelope));
  badInst.payload.vmState.heap.push({ t: "inst", clsName: "NoSuchClass", fields: [] });
  assert.equal(a.restore(badInst).ok, false);
});

test("Pyxel R2 hardening: cross-frame persistent heap enforces MAX_TOTAL_ALLOC (oracle: alloc_limit)", () => {
  const allocZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(16, 16)\nitems = []\ndef u():\n    for i in range(500):\n        sub = []\n        for j in range(10):\n            sub.append(j)\n        items.append(sub)\ndef dr():\n    pass\npyxel.run(u, dr)\n",
      method: 0,
    },
  ]);
  const a = createPyxelAdapter({ maxFuelPerFrame: 500000 });
  assert.equal(a.load(allocZip).ok, true);
  let res;
  for (let f = 0; f < 10; f++) {
    res = a.runFrame();
    if (!res.ok) break;
  }
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("Pyxel R2 hardening: AST depth limits catch unary chains, param annotations & f-strings without RangeError (oracle: ast_depth)", () => {
  const unaryNot = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "x = " + "not ".repeat(150) + "True\n", method: 0 },
  ]);
  const unaryNeg = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "x = " + "-".repeat(150) + "1\n", method: 0 },
  ]);
  const deepFstr = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "x = f'{" + "not ".repeat(100) + "True}'\n", method: 0 },
  ]);
  const deepParam = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "def f(a = " + "-".repeat(100) + "1):\n    pass\n", method: 0 },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(unaryNot).code, "ast_depth");
  assert.equal(a.load(unaryNeg).code, "ast_depth");
  assert.equal(a.load(deepFstr).code, "ast_depth");
  assert.equal(a.load(deepParam).code, "ast_depth");
});

test("Pyxel R2 hardening: cyclic container str() and == do not throw RangeError (oracle: cycle-safe pyStr/pyEqual)", () => {
  const cycZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(16, 16)\na = []\na.append(a)\nb = []\nb.append(b)\ns = str(a)\neq = (a == b)\ndef u():\n    pass\ndef dr():\n    pyxel.cls(11 if s == '[[...]]' and eq else 8)\npyxel.run(u, dr)\n",
      method: 0,
    },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(cycZip).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x70, 0xc6, 0xa9, 255]); // 11 lime
});

test("Pyxel R2 hardening: fake EOCD signature inside ZIP comment does not hijack valid archive (oracle: central dir validation)", () => {
  // Append a valid fake EOCD record with commentLen=0 inside the real EOCD comment field.
  const base = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(8, 8)\ndef u():\n    pass\ndef dr():\n    pyxel.cls(7)\npyxel.run(u, dr)\n", method: 0 },
  ]);
  const fake = new Uint8Array(22);
  const fv = new DataView(fake.buffer);
  fv.setUint32(0, 0x06054b50, true); // EOCD sig
  fv.setUint16(10, 1, true); // totalEntries
  fv.setUint32(12, 46, true); // cdSize
  fv.setUint32(16, 0, true); // bogus cdOffset pointing to local file header
  fv.setUint16(20, 0, true); // commentLen=0 so i + 22 + 0 === totalLen!

  const withComment = new Uint8Array(base.length + fake.length);
  withComment.set(base, 0);
  const wv = new DataView(withComment.buffer);
  wv.setUint16(base.length - 2, fake.length, true); // update real EOCD commentLen
  withComment.set(fake, base.length);

  const parsed = parsePyxapp(withComment);
  assert.equal(parsed.ok, true);
  assert.equal(parsed.startupScript, "main.py");
});

test("Pyxel R3 hardening: pyEqual memoizes DAGs and charges fuel without exponential DoS (oracle: bisimulation & fuel_exhausted)", () => {
  const dagZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(16, 16)",
        "a = [0]",
        "b = [0]",
        "c = [1]",
        "for i in range(22):",
        "    a = [a, a]",
        "    b = [b, b]",
        "    c = [c, c]",
        "eq = (a == b)",
        "neq = (a == c)",
        "def u():",
        "    pass",
        "def dr():",
        "    pyxel.cls(11 if (eq and not neq) else 8)",
        "pyxel.run(u, dr)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(dagZip).ok, true);
  const t0 = performance.now();
  assert.equal(a.runFrame().ok, true);
  const elapsed = performance.now() - t0;
  assert.ok(elapsed < 50, `DAG pyEqual took ${elapsed.toFixed(1)}ms, expected < 50ms`);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x70, 0xc6, 0xa9, 255]); // 11 lime

  const fuelZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(8, 8)",
        "a = [0]",
        "b = [0]",
        "for i in range(9):",
        "    a = a + a",
        "    b = b + b",
        "def u():",
        "    x = (a == b)",
        "def dr():",
        "    pass",
        "pyxel.run(u, dr)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const aFuel = createPyxelAdapter({ maxFuelPerFrame: 250 });
  assert.equal(aFuel.load(fuelZip).ok, true);
  assert.equal(aFuel.runFrame().code, "fuel_exhausted");
});

test("Pyxel R3 hardening: while-loop binary/postfix chains hit ast_depth without RangeError (oracle: MAX_AST_DEPTH)", () => {
  const cases = [
    "x = a" + ".b".repeat(5000) + "\n",
    "x = a" + "[0]".repeat(5000) + "\n",
    "x = " + "1+".repeat(5000) + "1\n",
    "x = " + "a or ".repeat(100) + "b\n",
    "x = " + "a and ".repeat(100) + "b\n",
    "x = " + "1*".repeat(100) + "1\n",
  ];
  const a = createPyxelAdapter();
  for (const src of cases) {
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: src, method: 0 },
    ]);
    assert.equal(a.load(zip).code, "ast_depth", `expected ast_depth for ${src.slice(0, 24)}...`);
  }
});

test("Pyxel R3 hardening: drawRect flood halts cleanly with fuel_exhausted (oracle: proportional area fuel)", () => {
  const rectZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(256, 256)\ndef u():\n    pass\ndef dr():\n    for i in range(2000):\n        pyxel.rect(0, 0, 256, 256, i)\npyxel.run(u, dr)\n",
      method: 0,
    },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(rectZip).ok, true);
  const t0 = performance.now();
  const r = a.runFrame();
  const elapsed = performance.now() - t0;
  assert.equal(r.ok, false);
  assert.equal(r.code, "fuel_exhausted");
  assert.ok(elapsed < 100, `drawRect flood took ${elapsed.toFixed(1)}ms, expected < 100ms`);
});

test("Pyxel R3 hardening: restoreState rejects unreferenced heap entries exceeding MAX_TOTAL_ALLOC (oracle: alloc_limit)", () => {
  const a = createPyxelAdapter();
  assert.equal(a.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  a.runFrame();
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  const bloated = JSON.parse(JSON.stringify(snap.envelope));
  // Use primitive fillers so safeClone (which counts object/array nodes) passes it to restoreState.
  for (let i = 0; i < 5; i++) {
    bloated.payload.vmState.heap.push({ t: "list", items: new Array(4000).fill(0) });
  }
  const res = a.restore(bloated);
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("Pyxel R4 hardening: rectb, line, and text floods halt cleanly with fuel_exhausted (oracle: proportional line/text fuel & <= maxFuelPerFrame)", () => {
  const cases = [
    {
      name: "rectb",
      body: "for i in range(2000):\n        pyxel.rectb(0, 0, 100000, 100000, i)",
    },
    {
      name: "line",
      body: "for i in range(2000):\n        pyxel.line(0, 0, 4000, 4000, i)",
    },
    {
      name: "text",
      body: `for i in range(1000):\n        pyxel.text(0, 0, "${"A".repeat(4000)}", i)`,
    },
  ];
  for (const tc of cases) {
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      {
        name: "main.py",
        data: `import pyxel\npyxel.init(256, 256)\ndef u():\n    pass\ndef dr():\n    ${tc.body}\npyxel.run(u, dr)\n`,
        method: 0,
      },
    ]);
    const a = createPyxelAdapter();
    assert.equal(a.load(zip).ok, true);
    const t0 = performance.now();
    const r = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(r.ok, false, `${tc.name} flood should fail`);
    assert.equal(r.code, "fuel_exhausted", `${tc.name} flood should hit fuel_exhausted`);
    assert.ok(fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} flood took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Non-finite coordinates are safely ignored without crashing or burning excessive fuel.
  const nanZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(16, 16)\ndef u():\n    pass\ndef dr():\n    pyxel.line(0, 0, None, 10, 7)\n    pyxel.text('bad', 0, 'HI', 7)\npyxel.run(u, dr)\n",
      method: 0,
    },
  ]);
  const aNan = createPyxelAdapter();
  assert.equal(aNan.load(nanZip).ok, true);
  assert.equal(aNan.runFrame().ok, true);

  // beacon.pyxapp remains well under a small fuel budget.
  const aBeacon = createPyxelAdapter({ maxFuelPerFrame: 1000 });
  assert.equal(aBeacon.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  assert.equal(aBeacon.runFrame().ok, true);
  assert.ok(aBeacon.getDiagnostics().fuelUsed <= 1000);
});

test("Pyxel R2 hardening: bound-method snapshot/restore keeps beacon.pyxapp live and bit-identical to uninterrupted replay (oracle: beacon.pyxapp deterministic replay)", () => {
  const ref = createPyxelAdapter();
  const restored = createPyxelAdapter();
  assert.equal(ref.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  assert.equal(restored.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);

  assert.equal(ref.runFrame().ok, true);
  const snap = ref.snapshot();
  assert.equal(snap.ok, true);
  assert.equal(snap.envelope.payload.vmState.updateFn.t, "bound");
  assert.equal(snap.envelope.payload.vmState.drawFn.t, "bound");
  assert.equal(snap.envelope.payload.vmState.heap.length, 1);

  assert.equal(restored.restore(snap.envelope).ok, true);
  // Hold ArrowRight + Z and advance 3 frames on both uninterrupted ref and restored adapter.
  for (const a of [ref, restored]) {
    a.keyDown("ArrowRight");
    a.keyDown("z");
  }
  for (let i = 0; i < 3; i++) {
    assert.equal(ref.runFrame().ok, true);
    assert.equal(restored.runFrame().ok, true);
  }
  const fRef = ref.getFrame();
  const fRest = restored.getFrame();
  assert.deepEqual(fRest.rgba, fRef.rgba);
  assert.equal(restored.getStorage()[0], 1);
  assert.equal(restored.getAudioEvents().length, 1);
  // Beacon started at x=40, moved +2 per frame x 3 frames => x=46, yellow (#e9c35b).
  assert.deepEqual(pixelRgba(fRest, 46, 48), [0xe9, 0xc3, 0x5b, 255]);

  // Tampered bound callbacks are rejected cleanly.
  const badBoundFn = JSON.parse(JSON.stringify(snap.envelope));
  badBoundFn.payload.vmState.updateFn = { t: "bound", fn: "NoSuch.fn", self: { t: "ref", id: 0 } };
  assert.equal(restored.restore(badBoundFn).ok, false);

  const badBoundRef = JSON.parse(JSON.stringify(snap.envelope));
  badBoundRef.payload.vmState.updateFn = { t: "bound", fn: "Beacon.update", self: { t: "ref", id: "push" } };
  assert.equal(restored.restore(badBoundRef).code, "corrupt_heap_ref");

  const nonInstBound = JSON.parse(JSON.stringify(snap.envelope));
  nonInstBound.payload.vmState.heap.push({ t: "list", items: [] });
  nonInstBound.payload.vmState.updateFn = { t: "bound", fn: "Beacon.update", self: { t: "ref", id: 1 } };
  assert.equal(restored.restore(nonInstBound).ok, false);

  const cyclicBound = JSON.parse(JSON.stringify(snap.envelope));
  cyclicBound.payload.vmState.heap[0].fields.push(["cb", { t: "bound", fn: "Beacon.update", self: { t: "ref", id: 0 } }]);
  assert.equal(restored.restore(cyclicBound).code, "cyclic_heap");
});

test("Pyxel R2 hardening: countLiveAlloc walks bound updateFn/drawFn self instances (oracle: MAX_TOTAL_ALLOC = 16384)", () => {
  const leakZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "class Leak:",
        "    def __init__(self):",
        "        pyxel.init(16, 16)",
        "        self.items = []",
        "        pyxel.run(self.update, self.draw)",
        "    def update(self):",
        "        for i in range(400):",
        "            sub = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]",
        "            self.items.append(sub)",
        "    def draw(self):",
        "        pass",
        "Leak()",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const a = createPyxelAdapter({ maxFuelPerFrame: 500000 });
  assert.equal(a.load(leakZip).ok, true);
  let res;
  for (let f = 0; f < 10; f++) {
    res = a.runFrame();
    if (!res.ok) break;
  }
  assert.equal(res.ok, false);
  assert.equal(res.code, "alloc_limit");
});

test("Pyxel R2 hardening: restoreState rejects prototype ref.id, unknown heap/mod tags, and fb >= 16 (oracle: restore schema & 4bpp invariant)", () => {
  const a = createPyxelAdapter();
  assert.equal(a.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);

  for (const badId of ["push", "constructor", "toString", "length", -1, 999, 1.5]) {
    const tampered = JSON.parse(JSON.stringify(snap.envelope));
    tampered.payload.vmState.globals.push(["x", { t: "ref", id: badId }]);
    const res = a.restore(tampered);
    assert.equal(res.ok, false, `ref.id=${String(badId)} must fail`);
    assert.equal(res.code, "corrupt_heap_ref");
  }

  const bogusNode = JSON.parse(JSON.stringify(snap.envelope));
  bogusNode.payload.vmState.heap.push({ t: "bogus" });
  assert.equal(a.restore(bogusNode).code, "invalid_payload");

  const bogusMod = JSON.parse(JSON.stringify(snap.envelope));
  bogusMod.payload.vmState.globals.push(["m", { t: "mod", name: "os" }]);
  assert.equal(a.restore(bogusMod).code, "invalid_payload");

  const badFb = JSON.parse(JSON.stringify(snap.envelope));
  badFb.payload.vmState.fbBase64 = Buffer.from(new Uint8Array(160 * 120).fill(99)).toString("base64");
  assert.equal(a.restore(badFb).code, "invalid_payload");

  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("Pyxel R2 hardening: Slice, For, str(), min/max, in, and dict.keys/values/items enforce proportional fuel & alloc caps (oracle: fuel_exhausted < 250ms & alloc_limit)", () => {
  const fuelCases = [
    { name: "slice-str", src: 's = "a" * 16384\nwhile True:\n    t = s[:]\n' },
    { name: "for-str-break", src: 's = "a" * 16384\nwhile True:\n    for c in s:\n        break\n' },
    { name: "str-range", src: "a = range(4095)\nwhile True:\n    x = str(a)\n" },
    { name: "min-range", src: "a = range(4095)\nwhile True:\n    x = min(a)\n" },
    { name: "max-range", src: "a = range(4095)\nwhile True:\n    x = max(a)\n" },
    { name: "in-list", src: "a = range(4095)\nwhile True:\n    x = 999999 in a\n" },
    { name: "in-str", src: 's = "a" * 16384\nwhile True:\n    x = "b" in s\n' },
  ];
  for (const tc of fuelCases) {
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: `import pyxel\npyxel.init(16, 16)\n${tc.src}`, method: 0 },
    ]);
    const a = createPyxelAdapter();
    const t0 = performance.now();
    const res = a.load(zip);
    const elapsed = performance.now() - t0;
    assert.equal(res.ok, false, `${tc.name} should halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  const sliceAllocZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(16, 16)\na = range(4095)\nd = {}\ni = 0\nwhile i < 200:\n    d[i] = a[:]\n    i += 1\n",
      method: 0,
    },
  ]);
  const aSlice = createPyxelAdapter();
  assert.equal(aSlice.load(sliceAllocZip).code, "alloc_limit");

  const dictKeysAllocZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(16, 16)\nd = {}\nfor i in range(4095):\n    d[i] = i\nb = {}\nfor j in range(10):\n    b[j] = d.keys()\n",
      method: 0,
    },
  ]);
  const aKeys = createPyxelAdapter();
  assert.equal(aKeys.load(dictKeysAllocZip).code, "alloc_limit");
});

test("Pyxel R2 hardening: hex lexer rejects bare/overflow 0x and guards NaN indices/arithmetic (oracle: syntax_error, type_error, overflow)", () => {
  const a = createPyxelAdapter();
  for (const src of ["x = 0x\n", "x = 0x_\n", `x = 0x${"f".repeat(300)}\n`]) {
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: src, method: 0 },
    ]);
    assert.equal(a.validate(zip).code, "syntax_error");
    assert.equal(a.load(zip).code, "syntax_error");
  }

  const badIdxRead = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "a = [10, 20]\ny = a['bad']\n", method: 0 },
  ]);
  assert.equal(a.load(badIdxRead).code, "type_error");

  const badIdxWrite = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "a = [10, 20]\na['bad'] = 1\n", method: 0 },
  ]);
  assert.equal(a.load(badIdxWrite).code, "type_error");

  const overflowZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "x = 1e308 * 10\n", method: 0 },
  ]);
  assert.equal(a.load(overflowZip).code, "overflow");

  const nanPgetZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(16, 16)\np = pyxel.pget('bad', 0)\ndef u():\n    pass\ndef dr():\n    pyxel.cls(11 if p == 0 else 8)\npyxel.run(u, dr)\n", method: 0 },
  ]);
  assert.equal(a.load(nanPgetZip).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x70, 0xc6, 0xa9, 255]);
});

test("Pyxel R2 hardening: Contract #3 validate() metadata, stateVersion=0 refusal, and load(bytes, null) safety (oracle: PROJECT.md Contracts #3 & #4)", () => {
  const a = createPyxelAdapter();
  const v = a.validate(beaconBytes);
  assert.equal(v.ok, true);
  assert.equal(v.profileId, PYXEL_SYSTEM_DESCRIPTOR.profileId);
  assert.equal(v.digest, sha256Hex(beaconBytes));
  assert.equal(v.sizeBytes, beaconBytes.length);

  assert.equal(a.load(beaconBytes, null).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const v0 = a.restore({ ...snap.envelope, stateVersion: 0 });
  assert.equal(v0.ok, false);
  assert.equal(v0.code, "unsupported_state_version");
  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("Pyxel R2 PBT: seeded fuzz mutations of parsePyxapp/validate never throw uncaught exceptions (oracle: fail-closed parser invariant)", () => {
  let state = 0x51a7f00d;
  const nextU32 = () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
  const adapter = createPyxelAdapter();
  for (let trial = 0; trial < 200; trial++) {
    let input;
    if (trial < 120) {
      // Mutate copies of beaconBytes (truncation, byte flips, splices).
      const len = trial % 3 === 0 ? (nextU32() % (beaconBytes.length + 1)) : beaconBytes.length;
      input = new Uint8Array(beaconBytes.subarray(0, len));
      const flips = 1 + (nextU32() % 6);
      for (let f = 0; f < flips && input.length > 0; f++) {
        input[nextU32() % input.length] = nextU32() & 0xff;
      }
    } else {
      // Wrap pseudo-random Python tokens in a valid ZIP.
      const toks = ["def ", "class ", "if ", "for ", "while ", "0x", "0x1f", ":", "\n", "    ", "(", ")", "[", "]", "a", "1", "+", "-", "'x'", "import ", "pyxel"];
      let src = "";
      const count = 4 + (nextU32() % 24);
      for (let k = 0; k < count; k++) src += toks[nextU32() % toks.length];
      input = makeTestZip([
        { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
        { name: "main.py", data: src, method: 0 },
      ]);
    }
    const r = adapter.validate(input);
    assert.equal(typeof r.ok, "boolean");
    if (!r.ok) {
      assert.equal(typeof r.code, "string");
      assert.equal(typeof r.reason, "string");
    }
  }
});

test("Pyxel R3 hardening: range() rejects bounds beyond MAX_SAFE_INTEGER without hang/OOM and iterates safely (oracle: Number.isSafeInteger & bounded count)", () => {
  const a = createPyxelAdapter();
  for (const expr of [
    "range(9007199254740992, 9007199254740994, 1)",
    "range(9007199254740996, 9007199254740994, -1)",
    "range(100000000000000000, 100000000000000016, 1)",
    "range(100000000000000016, 100000000000000000, -1)",
  ]) {
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: `import pyxel\nx = ${expr}\n`, method: 0 },
    ]);
    const t0 = performance.now();
    const res = a.load(zip);
    const elapsed = performance.now() - t0;
    assert.equal(res.ok, false, `${expr} must fail`);
    assert.equal(res.code, "value_error", `${expr} must fail with value_error`);
    assert.ok(elapsed < 100, `${expr} took ${elapsed.toFixed(1)}ms, expected < 100ms`);
  }

  // Valid safe-integer boundary ranges (including span > MAX_SAFE_INTEGER with large step) succeed accurately.
  const validZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(16, 16)",
        "r1 = range(9007199254740989, 9007199254740991, 1)",
        "r2 = range(-9007199254740991, 9007199254740991, 9007199254740991)",
        "ok = (len(r1) == 2 and r1[0] == 9007199254740989 and r1[1] == 9007199254740990 and len(r2) == 2 and r2[1] == 0)",
        "def u():",
        "    pass",
        "def dr():",
        "    pyxel.cls(11 if ok else 8)",
        "pyxel.run(u, dr)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  assert.equal(a.load(validZip).ok, true);
  assert.equal(a.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a.getFrame(), 0, 0), [0x70, 0xc6, 0xa9, 255]); // 11 lime
});

test("Pyxel R3 hardening: iterative serializeState/restoreState handle 2000-deep list chains and over-cap chains without stack overflow (oracle: O(1) stack & payload_too_complex)", () => {
  const deep2kZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(16, 16)",
        "chain = []",
        "i = 0",
        "while i < 2000:",
        "    chain = [chain]",
        "    i += 1",
        "def u():",
        "    pass",
        "def dr():",
        "    cur = chain",
        "    depth = 0",
        "    while len(cur) == 1:",
        "        cur = cur[0]",
        "        depth += 1",
        "    pyxel.cls(11 if depth == 2000 else 8)",
        "pyxel.run(u, dr)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const a1 = createPyxelAdapter();
  assert.equal(a1.load(deep2kZip).ok, true);
  const snap = a1.snapshot();
  assert.equal(snap.ok, true, snap.ok ? "" : snap.reason);
  assert.equal(snap.envelope.payload.vmState.heap.length, 2001);

  const a2 = createPyxelAdapter();
  assert.equal(a2.load(deep2kZip).ok, true);
  const rest = a2.restore(snap.envelope);
  assert.equal(rest.ok, true, rest.ok ? "" : rest.reason);
  assert.equal(a2.runFrame().ok, true);
  assert.deepEqual(pixelRgba(a2.getFrame(), 0, 0), [0x70, 0xc6, 0xa9, 255]); // 11 lime

  // 5000-deep chain exceeds save-envelope MAX_CLONE_NODES=10000 -> structured payload_too_complex (not stack overflow).
  const deep5kZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: "import pyxel\npyxel.init(8, 8)\na = []\ni = 0\nwhile i < 5000:\n    a = [a]\n    i += 1\n",
      method: 0,
    },
  ]);
  const a5k = createPyxelAdapter();
  assert.equal(a5k.load(deep5kZip).ok, true);
  const snap5k = a5k.snapshot();
  assert.equal(snap5k.ok, false);
  assert.equal(snap5k.code, "payload_too_complex");
  assert.doesNotMatch(snap5k.reason, /Maximum call stack/i);
});

test("Pyxel R3 hardening: restoreState validates unreferenced heap nodes and guards hostile deep blob.payload (oracle: full-heap validation & fail-closed restore)", () => {
  const twoClassZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "class A:",
        "    def __init__(self):",
        "        self.v = 1",
        "class B:",
        "    def bump(self):",
        "        self.v = 2",
        "pyxel.init(16, 16)",
        "inst_a = A()",
        "def u():",
        "    pass",
        "def dr():",
        "    pyxel.cls(1)",
        "pyxel.run(u, dr)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const a = createPyxelAdapter();
  assert.equal(a.load(twoClassZip).ok, true);
  assert.equal(a.runFrame().ok, true);
  const snap = a.snapshot();
  assert.equal(snap.ok, true);
  const idxA = snap.envelope.payload.vmState.heap.findIndex((n) => n.t === "inst" && n.clsName === "A");
  assert.ok(idxA >= 0);

  // Unreferenced heap node with cross-class bound method -> rejected.
  const badBound = JSON.parse(JSON.stringify(snap.envelope));
  badBound.payload.vmState.heap.push({ t: "list", items: [{ t: "bound", fn: "B.bump", self: { t: "ref", id: idxA } }] });
  assert.equal(a.restore(badBound).code, "invalid_payload");

  // Unreferenced heap node with forbidden module -> rejected.
  const badMod = JSON.parse(JSON.stringify(snap.envelope));
  badMod.payload.vmState.heap.push({ t: "list", items: [{ t: "mod", name: "os" }] });
  assert.equal(a.restore(badMod).code, "invalid_payload");

  // Unreferenced heap node with unknown value tag -> rejected.
  const badTag = JSON.parse(JSON.stringify(snap.envelope));
  badTag.payload.vmState.heap.push({ t: "list", items: [{ t: "bogus_tag" }] });
  assert.equal(a.restore(badTag).code, "invalid_payload");

  // Hostile 4000-deep nested JS object in blob.payload -> caught cleanly (no uncaught RangeError).
  let hostileNested = {};
  let cursor = hostileNested;
  for (let i = 0; i < 4000; i++) {
    cursor.n = {};
    cursor = cursor.n;
  }
  const deepBlob = { ...snap.envelope, payload: hostileNested };
  const deepRes = a.restore(deepBlob);
  assert.equal(deepRes.ok, false);
  assert.equal(deepRes.code, "invalid_payload");
  assert.equal(a.getDiagnostics().frameCount, 1);
});

test("Pyxel R4 hardening: metered toNum/int/float, hoisted draw color coercion, and metered 16K UTF-16 string compares bound CPU floods (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const u16k = "\u3000".repeat(16383) + "1";
  const mid16k = "0." + (5n ** 1075n).toString().padStart(1075, "0") + "0".repeat(16378 - 1078) + "1";
  const cjk1 = "中".repeat(16383) + "1";
  const cjk2 = "中".repeat(16383) + "2";
  const wrap = (setup, body) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(160, 120)",
        setup,
        "def u():",
        "    while True:",
        body,
        "def d():",
        "    pass",
        "pyxel.run(u, d)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);

  const cases = [
    { name: "float-u16k", zip: wrap(`s = "${u16k}"`, "        x = float(s)") },
    { name: "float-mid16k", zip: wrap(`s = "${mid16k}"`, "        x = float(s)") },
    { name: "int-u16k", zip: wrap(`s = "${u16k}"`, "        x = int(s)") },
    { name: "min-40-u16k", zip: wrap(`s = "${u16k}"`, `        x = min(${Array(40).fill("s").join(",")})`) },
    { name: "pset-u16k", zip: wrap(`s = "${u16k}"`, "        pyxel.pset(s, s, s)") },
    { name: "line-col-u16k", zip: wrap(`s = "${u16k}"`, "        pyxel.line(0, 0, 159, 0, s)") },
    { name: "circ-col-u16k", zip: wrap(`s = "${u16k}"`, "        pyxel.circ(80, 60, 2, s)") },
    { name: "circb-col-u16k", zip: wrap(`s = "${u16k}"`, "        pyxel.circb(80, 60, 40, s)") },
    { name: "text-col-u16k", zip: wrap(`s = "${u16k}"`, `        pyxel.text(0, 0, "${"8".repeat(40)}", s)`) },
    { name: "strip-u16k", zip: wrap(`s = "${u16k}"`, "        x = s.strip()") },
    { name: "strcmp-lt-16k-50x", zip: wrap(`s1 = "${cjk1}"\ns2 = "${cjk2}"`, "        x = s1 < s2\n".repeat(50).trimEnd()) },
    { name: "strcmp-eq-16k-50x", zip: wrap(`s1 = "${cjk1}"\ns2 = "${cjk2}"`, "        x = s1 == s2\n".repeat(50).trimEnd()) },
    { name: "list-eq-and-in-16k", zip: wrap(`s1 = "${cjk1}"\ns2 = "${cjk2}"\na = [s1]\nb = [s2]`, "        x = (a == b)\n        y = (s1 in b)\n        z = (s1 in s2)") },
  ];

  for (const tc of cases) {
    const a = createPyxelAdapter();
    assert.equal(a.load(tc.zip).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} should halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} should hit fuel_exhausted`);
    assert.ok(fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("Pyxel R4 semantics: mixed-type ordering throws type_error, bool/int/str ordering and int radix metering work, and upper() enforces MAX_STRING_LEN (oracle: Python 3 comparison & conversion semantics)", () => {
  const u16k = "\u3000".repeat(16383) + "1";
  for (const expr of ['"1" < 2', '1 <= "2"', 'True < "1"', "None < 1", "[] < []"]) {
    const a = createPyxelAdapter();
    const zip = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: `import pyxel\npyxel.init(16, 16)\ndef u():\n    x = (${expr})\ndef d():\n    pass\npyxel.run(u, d)\n`, method: 0 },
    ]);
    assert.equal(a.load(zip).ok, true, `${expr} should load`);
    const res = a.runFrame();
    assert.equal(res.ok, false, `${expr} must fail`);
    assert.equal(res.code, "type_error", `${expr} must fail with type_error`);
  }

  // int(s, base) rejects string base immediately with type_error (Python 3) and meters 16K string parsing in int(s, 10).
  const aRadix = createPyxelAdapter();
  const radixZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: `import pyxel\npyxel.init(16, 16)\ns = "${u16k}"\ndef u():\n    x = int("1", s)\ndef d():\n    pass\npyxel.run(u, d)\n`, method: 0 },
  ]);
  assert.equal(aRadix.load(radixZip).ok, true);
  assert.equal(aRadix.runFrame().code, "type_error");

  const aIntMeter = createPyxelAdapter();
  const intMeterZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: `import pyxel\npyxel.init(16, 16)\ns = "${u16k}"\ndef u():\n    pyxel.save_data(0, int(s, 10))\ndef d():\n    pass\npyxel.run(u, d)\n`, method: 0 },
  ]);
  assert.equal(aIntMeter.load(intMeterZip).ok, true);
  assert.equal(aIntMeter.runFrame().ok, true);
  assert.equal(aIntMeter.getStorage()[0], 1);
  assert.ok(aIntMeter.getDiagnostics().fuelUsed >= 4096, "int() 16K string argument must spend proportional fuel");

  // Valid bool/int/str comparisons, conversions, and hoisted draw colors.
  const okZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(32, 32)",
        "def u():",
        "    pass",
        "def d():",
        "    pyxel.cls(0)",
        '    ok = (True < 2 and False == 0 and 1 <= True and "abc" < "abd" and 1 < 2 < 3 and "1" != 1 and int("ff", 16) == 255 and float("3.5") == 3.5)',
        "    if ok:",
        '        pyxel.line(0, 0, 5, 0, "11")',
        '        pyxel.circ(10, 10, 2, "11")',
        '        pyxel.text(0, 20, "I", "11")',
        "pyxel.run(u, d)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const aOk = createPyxelAdapter();
  assert.equal(aOk.load(okZip).ok, true);
  assert.equal(aOk.runFrame().ok, true);
  const frame = aOk.getFrame();
  const col11 = [0x70, 0xc6, 0xa9, 255]; // Pyxel palette index 11
  assert.deepEqual(pixelRgba(frame, 3, 0), col11);
  assert.deepEqual(pixelRgba(frame, 10, 10), col11);
  assert.deepEqual(pixelRgba(frame, 1, 20), col11);

  // Unicode case expansion cannot bypass MAX_STRING_LEN.
  const aUp = createPyxelAdapter();
  const upZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: `import pyxel\npyxel.init(16, 16)\ns = "${"ß".repeat(16384)}"\ndef u():\n    x = s.upper()\ndef d():\n    pass\npyxel.run(u, d)\n`, method: 0 },
  ]);
  assert.equal(aUp.load(upZip).ok, true);
  assert.equal(aUp.runFrame().code, "memory_limit");
});

test("Pyxel R5 regression [R4-REG-1]: drawLineColor guards float64 overflow Infinity coords so spendFuel never poisons fuelUsed to NaN (oracle: finite fuelUsed & fuel_exhausted)", () => {
  const wrapPy = (body) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: `import pyxel\npyxel.init(16, 16)\ndef u():\n${body}\ndef d():\n    pass\npyxel.run(u, d)\n`,
      method: 0,
    },
  ]);

  // Single-call overflow corners must keep fuelUsed strictly finite.
  for (const call of [
    "    pyxel.rectb(1e308, 0, 1e308, 10, 7)",
    "    pyxel.rectb(0, 1e308, 10, 1e308, 7)",
    "    pyxel.rect(1e308, 0, 1e308, 10, 7)",
    "    pyxel.line(-1e308, -1e308, 1e308, 1e308, 7)",
  ]) {
    const a = createPyxelAdapter();
    assert.equal(a.load(wrapPy(call)).ok, true);
    assert.equal(a.runFrame().ok, true);
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(Number.isFinite(fuelUsed), true, `${call} poisoned fuelUsed=${fuelUsed}`);
    assert.ok(fuelUsed > 0 && fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame);
  }

  // Overflow rectb followed by infinite loop must halt with fuel_exhausted (never hang).
  for (const call of [
    "    pyxel.rectb(1e308, 0, 1e308, 10, 7)\n    while True:\n        pass",
    "    pyxel.rectb(0, 1e308, 10, 1e308, 7)\n    while True:\n        pass",
  ]) {
    const a = createPyxelAdapter();
    assert.equal(a.load(wrapPy(call)).ok, true);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false);
    assert.equal(res.code, "fuel_exhausted");
    assert.equal(Number.isFinite(fuelUsed), true);
    assert.ok(fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame);
    assert.ok(elapsed < 250, `overflow rectb + loop took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("Pyxel R5 hardening [R4-CRIT-1]: parsePyxapp bounds archive-wide DEFLATE dynamic Huffman work and parseFStringParts enforces shared token/interp budgets (oracle: zip_bomb & token_limit)", () => {
  const enc = new TextEncoder();
  const makeRawCompZip = (entries) => {
    const locals = [];
    const centrals = [];
    let off = 0;
    for (const e of entries) {
      const nameB = enc.encode(e.name);
      const comp = e.comp;
      const rawLen = e.rawLen ?? comp.length;
      const crc = e.crc ?? crc32(comp);
      const method = e.method ?? 0;
      const lh = new Uint8Array(30 + nameB.length);
      const lv = new DataView(lh.buffer);
      lv.setUint32(0, 0x04034b50, true);
      lv.setUint16(4, 20, true);
      lv.setUint16(8, method, true);
      lv.setUint32(14, crc, true);
      lv.setUint32(18, comp.length, true);
      lv.setUint32(22, rawLen, true);
      lv.setUint16(26, nameB.length, true);
      lh.set(nameB, 30);
      const ch = new Uint8Array(46 + nameB.length);
      const cv = new DataView(ch.buffer);
      cv.setUint32(0, 0x02014b50, true);
      cv.setUint16(4, 0x0314, true);
      cv.setUint16(6, 20, true);
      cv.setUint16(10, method, true);
      cv.setUint32(16, crc, true);
      cv.setUint32(20, comp.length, true);
      cv.setUint32(24, rawLen, true);
      cv.setUint16(28, nameB.length, true);
      cv.setUint32(42, off, true);
      ch.set(nameB, 46);
      locals.push(lh, comp);
      off += lh.length + comp.length;
      centrals.push(ch);
    }
    const cdLen = centrals.reduce((s, c) => s + c.length, 0);
    const eocd = new Uint8Array(22);
    const ev = new DataView(eocd.buffer);
    ev.setUint32(0, 0x06054b50, true);
    ev.setUint16(8, entries.length, true);
    ev.setUint16(10, entries.length, true);
    ev.setUint32(12, cdLen, true);
    ev.setUint32(16, off, true);
    const all = [...locals, ...centrals, eocd];
    const out = new Uint8Array(all.reduce((s, p) => s + p.length, 0));
    let p = 0;
    for (const part of all) { out.set(part, p); p += part.length; }
    return out;
  };

  // Build 61-bit valid empty RFC 1951 dynamic Huffman blocks (btype=2, 0 output bytes).
  const makeEmptyDynDeflate = (numBlocks) => {
    const out = [];
    let bitBuf = 0;
    let bitLen = 0;
    const writeBits = (v, n) => {
      bitBuf |= (v & ((1 << n) - 1)) << bitLen;
      bitLen += n;
      while (bitLen >= 8) { out.push(bitBuf & 0xff); bitBuf >>>= 8; bitLen -= 8; }
    };
    for (let b = 0; b < numBlocks; b++) {
      writeBits(b === numBlocks - 1 ? 1 : 0, 1);
      writeBits(2, 2); // dynamic Huffman
      writeBits(0, 5); // hlit=257
      writeBits(0, 5); // hdist=1
      writeBits(1, 4); // hclen=5: CL_ORDER=[16,17,18,0,8]
      writeBits(0, 3); writeBits(0, 3); writeBits(1, 3); writeBits(0, 3); writeBits(1, 3);
      writeBits(1, 1); writeBits(127, 7); // 138 zeros
      writeBits(1, 1); writeBits(107, 7); // 118 zeros
      writeBits(0, 1); // lit[256] = 8
      writeBits(0, 1); // dist[0] = 8
      writeBits(0, 8); // EOB sym 256
    }
    if (bitLen > 0) out.push(bitBuf & 0xff);
    return Uint8Array.from(out);
  };

  // Build alternating 1-byte + 20-empty dynamic Huffman blocks to exercise archive-wide work budget.
  const makeAlternatingDynDeflate = (numBlocks, every) => {
    const out = [];
    let bitBuf = 0;
    let bitLen = 0;
    let rawBytes = 0;
    const writeBits = (v, n) => {
      bitBuf |= (v & ((1 << n) - 1)) << bitLen;
      bitLen += n;
      while (bitLen >= 8) { out.push(bitBuf & 0xff); bitBuf >>>= 8; bitLen -= 8; }
    };
    for (let b = 0; b < numBlocks; b++) {
      const isFinal = b === numBlocks - 1 ? 1 : 0;
      const emit = (b + 1) % every === 0;
      writeBits(isFinal, 1);
      writeBits(2, 2);
      writeBits(0, 5);
      writeBits(0, 5);
      writeBits(14, 4); // hclen=18 (idx 2=sym 18, idx 17=sym 1)
      for (let i = 0; i < 18; i++) writeBits(i === 2 || i === 17 ? 1 : 0, 3);
      if (!emit) {
        writeBits(1, 1); writeBits(127, 7);
        writeBits(1, 1); writeBits(107, 7);
        writeBits(0, 1); writeBits(0, 1);
        writeBits(0, 1); // EOB
      } else {
        writeBits(1, 1); writeBits(54, 7); // 65 zeros
        writeBits(0, 1); // lit[65]=1
        writeBits(1, 1); writeBits(127, 7);
        writeBits(1, 1); writeBits(41, 7); // 52 zeros
        writeBits(0, 1); // lit[256]=1
        writeBits(0, 1); // dist[0]=1
        writeBits(0, 1); // literal 0x41
        writeBits(1, 1); // EOB
        rawBytes++;
      }
    }
    if (bitLen > 0) out.push(bitBuf & 0xff);
    return { comp: Uint8Array.from(out), rawLen: rawBytes, crc: crc32(new Uint8Array(rawBytes).fill(0x41)) };
  };

  const d65k = makeEmptyDynDeflate(65536);
  const bomb1 = makeRawCompZip([
    { name: ".pyxapp_startup_script", comp: enc.encode("main.py\n") },
    { name: "main.py", comp: enc.encode("x = 1\n") },
    { name: "a.bin", comp: d65k, rawLen: 0, crc: 0, method: 8 },
  ]);
  const bomb4 = makeRawCompZip([
    { name: ".pyxapp_startup_script", comp: enc.encode("main.py\n") },
    { name: "main.py", comp: enc.encode("x = 1\n") },
    { name: "a.bin", comp: d65k, rawLen: 0, crc: 0, method: 8 },
    { name: "b.bin", comp: d65k, rawLen: 0, crc: 0, method: 8 },
    { name: "c.bin", comp: d65k, rawLen: 0, crc: 0, method: 8 },
    { name: "d.bin", comp: d65k, rawLen: 0, crc: 0, method: 8 },
  ]);
  const alt = makeAlternatingDynDeflate(600, 20);
  const bombArchiveWork = makeRawCompZip([
    { name: ".pyxapp_startup_script", comp: enc.encode("main.py\n") },
    { name: "main.py", comp: enc.encode("x = 1\n") },
    { name: "e1.bin", comp: alt.comp, rawLen: alt.rawLen, crc: alt.crc, method: 8 },
    { name: "e2.bin", comp: alt.comp, rawLen: alt.rawLen, crc: alt.crc, method: 8 },
    { name: "e3.bin", comp: alt.comp, rawLen: alt.rawLen, crc: alt.crc, method: 8 },
  ]);

  for (const [label, z] of [["1x65k-empty-dyn", bomb1], ["4x65k-empty-dyn", bomb4], ["archive-work-dyn", bombArchiveWork]]) {
    const t0 = performance.now();
    const res = parsePyxapp(z);
    const elapsed = performance.now() - t0;
    assert.equal(res.ok, false, `${label} must be rejected`);
    assert.equal(res.code, "zip_bomb", `${label} must fail with zip_bomb`);
    assert.ok(elapsed < 250, `${label} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Valid compressed multi-block script + beacon.pyxapp still decompress & execute cleanly.
  const validLines = ["import pyxel", "pyxel.init(16, 16)"];
  for (let i = 0; i < 400; i++) validLines.push(`v${i} = ${i} + ${(i * 7) % 13}`);
  validLines.push('s = f"val={v10 + v20}"', "pyxel.save_data(0, v10 + v20)");
  const validCompressed = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 8 },
    { name: "main.py", data: validLines.join("\n") + "\n", method: 8 },
  ]);
  const aValid = createPyxelAdapter();
  assert.equal(aValid.load(validCompressed).ok, true);
  assert.equal(aValid.getStorage()[0], (10 + (70 % 13)) + (20 + (140 % 13)));
  assert.equal(parsePyxapp(beaconBytes).ok, true);

  // Unbounded f-string recursive parse bomb rejected cleanly via shared token/interp budget.
  const fstrLines = [];
  for (let i = 0; i < 31; i++) fstrLines.push(`s${i} = f"${"{1}".repeat(5400)}"`);
  const fstrBomb = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: fstrLines.join("\n") + "\n", method: 0 },
  ]);
  const aFstr = createPyxelAdapter();
  const t0 = performance.now();
  const fRes = aFstr.validate(fstrBomb);
  const fMs = performance.now() - t0;
  assert.equal(fRes.ok, false);
  assert.equal(fRes.code, "token_limit");
  assert.ok(fMs < 250, `f-string bomb validate() took ${fMs.toFixed(1)}ms, expected < 250ms`);
});

test("Pyxel R5 hardening [R4-CRIT-2 & R4-CRIT-3]: pyxel.init(256,256) and all 6 multi-item AST loops enforce proportional fuel (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const wrapFrame = (setup, body) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: `import pyxel\n${setup}\ndef u():\n    while True:\n${body}\ndef d():\n    pass\npyxel.run(u, d)\n`,
      method: 0,
    },
  ]);

  const ps5k = Array.from({ length: 5000 }, (_, i) => `p${i}`).join(",");
  const imp2k = Array.from({ length: 2000 }, (_, i) => `pyxel as m${i}`).join(",");
  const from2k = Array.from({ length: 2000 }, (_, i) => `cls as c${i}`).join(",");
  const clsDefs = Array.from({ length: 1000 }, (_, i) => `            def m${i}(self):\n                pass`).join("\n");
  const clsPass = Array.from({ length: 2000 }, () => "            pass").join("\n");
  const unpack4k = Array.from({ length: 4096 }, (_, i) => `a${i}`).join(",");

  const frameCases = [
    { name: "init-256-1x", zip: wrapFrame("", "        pyxel.init(256, 256)") },
    { name: "init-256-50x", zip: wrapFrame("", "        pyxel.init(256, 256)\n".repeat(50).trimEnd()) },
    { name: "init-256-cached-50x", zip: wrapFrame("f = pyxel.init", "        f(256, 256)\n".repeat(50).trimEnd()) },
    { name: "global-5000", zip: wrapFrame("", `        global ${ps5k}`) },
    { name: "import-2000", zip: wrapFrame("", `        import ${imp2k}`) },
    { name: "import-from-2000", zip: wrapFrame("", `        from pyxel import ${from2k}`) },
    { name: "class-1000-defs", zip: wrapFrame("", `        class C:\n${clsDefs}`) },
    { name: "class-2000-pass", zip: wrapFrame("", `        class C:\n${clsPass}`) },
    { name: "tuple-unpack-4096", zip: wrapFrame("t = range(4096)", `        ${unpack4k} = t`) },
    { name: "for-unpack-4096", zip: wrapFrame("rows = [range(4096)]", `        for ${unpack4k} in rows:\n            pass`) },
  ];

  for (const tc of frameCases) {
    const a = createPyxelAdapter();
    assert.equal(a.load(tc.zip).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} must halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} must hit fuel_exhausted`);
    assert.ok(fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Top-level load() flood on pyxel.init(256, 256) also halts rapidly with fuel_exhausted.
  const loadFloodZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: `import pyxel\nf = pyxel.init\nwhile True:\n${"    f(256, 256)\n".repeat(50)}`, method: 0 },
  ]);
  const aLoad = createPyxelAdapter();
  const tLoad = performance.now();
  const rLoad = aLoad.load(loadFloodZip);
  const loadMs = performance.now() - tLoad;
  assert.equal(rLoad.ok, false);
  assert.equal(rLoad.code, "fuel_exhausted");
  assert.ok(loadMs < 250, `top-level init flood took ${loadMs.toFixed(1)}ms, expected < 250ms`);
});

test("Pyxel R5 hardening [R4-HIGH-1 & R4-MED-1]: 16K distinct-pointer Map key probes and Unicode ICU case-folding loops stay bounded (oracle: fuel_exhausted < 250ms & <= maxFuelPerFrame)", () => {
  const b = "中".repeat(16383);
  const wrap = (setup, body) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: `import pyxel\npyxel.init(16, 16)\n${setup}\ndef u():\n    while True:\n${body}\ndef dr():\n    pass\npyxel.run(u, dr)\n`,
      method: 0,
    },
  ]);
  const dictSetup = `b = "${b}"\nk1 = b + "1"\nk2 = b + "1"\nd = {k1: 42}\ng = d.get`;
  const cases = [
    { name: "dict-get-idx", zip: wrap(dictSetup, "        v = d[k2]\n".repeat(50).trimEnd()) },
    { name: "dict-set-idx", zip: wrap(dictSetup, "        d[k2] = 2\n".repeat(50).trimEnd()) },
    { name: "dict-augassign", zip: wrap(dictSetup, "        d[k2] += 1\n".repeat(50).trimEnd()) },
    { name: "dict-method-get", zip: wrap(dictSetup, "        g(k2)\n".repeat(50).trimEnd()) },
    { name: "dict-in", zip: wrap(dictSetup, "        v = k2 in d\n".repeat(50).trimEnd()) },
    { name: "icu-ffi-upper", zip: wrap(`s = "${"ﬃ".repeat(5461)}"`, "        x = s.upper()") },
    { name: "icu-Idot-lower", zip: wrap(`s = "${"\u0130".repeat(8192)}"`, "        x = s.lower()") },
    { name: "icu-0390-upper", zip: wrap(`s = "${"\u0390".repeat(5461)}"`, "        x = s.upper()") },
  ];
  for (const tc of cases) {
    const a = createPyxelAdapter();
    assert.equal(a.load(tc.zip).ok, true, `${tc.name} should load`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    const fuelUsed = a.getDiagnostics().fuelUsed;
    assert.equal(res.ok, false, `${tc.name} must halt`);
    assert.equal(res.code, "fuel_exhausted", `${tc.name} must hit fuel_exhausted`);
    assert.ok(fuelUsed <= PYXEL_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame, `${tc.name} fuelUsed ${fuelUsed} exceeded budget`);
    assert.ok(elapsed < 250, `${tc.name} took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }
});

test("Pyxel R5 hardening [R4-HIGH-2 & R4-MED-2]: static AST def/class pre-registration survives resetSameRom()->restore(), restoreState rejects oversized keys & injected audioEvents, and int(s, 0) parses prefixes (oracle: deterministic restore & Python 3 int base-0)", () => {
  // Runtime-created nested def & nested class + duplicate nested names survive resetSameRom() -> restore().
  const nestedZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "pyxel.init(16, 16)",
        "g1 = None",
        "g2 = None",
        "box = None",
        "def make_other():",
        "    def inner():",
        "        return 33",
        "    return inner",
        "def u():",
        "    global g1, g2, box",
        "    if g1 == None:",
        "        def inner():",
        "            return 44",
        "        class Box:",
        "            def __init__(self, v):",
        "                self.v = v",
        "            def get(self):",
        "                return self.v",
        "        g1 = inner",
        "        g2 = make_other()",
        "        box = Box(99)",
        "    pyxel.save_data(0, g1() + g2())",
        "    pyxel.save_data(1, box.get())",
        "def d():",
        "    pass",
        "pyxel.run(u, d)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const aNested = createPyxelAdapter();
  assert.equal(aNested.load(nestedZip).ok, true);
  assert.equal(aNested.runFrame().ok, true);
  assert.equal(aNested.getStorage()[0], 77);
  assert.equal(aNested.getStorage()[1], 99);
  const snapNested = aNested.snapshot();
  assert.equal(snapNested.ok, true);
  assert.equal(aNested.resetSameRom().ok, true);
  assert.equal(aNested.getStorage()[0], 0);
  const restNested = aNested.restore(snapNested.envelope);
  assert.equal(restNested.ok, true, restNested.ok ? "" : restNested.reason);
  assert.equal(aNested.runFrame().ok, true);
  assert.equal(aNested.getStorage()[0], 77);
  assert.equal(aNested.getStorage()[1], 99);

  // restoreState rejects 100K global keys, 100K instance field keys, empty keys, injected audioEvents, and bad keysDown.
  const aTamper = createPyxelAdapter();
  assert.equal(aTamper.load(beaconBytes, { cartId: "pyxel/beacon" }).ok, true);
  aTamper.keyDown("z");
  assert.equal(aTamper.runFrame().ok, true);
  const baseSnap = aTamper.snapshot().envelope;
  assert.equal(aTamper.getAudioEvents().length, 1);

  const bigGlobalKey = JSON.parse(JSON.stringify(baseSnap));
  bigGlobalKey.payload.vmState.globals.push(["k".repeat(100000), { t: "num", v: 1 }]);
  assert.equal(aTamper.restore(bigGlobalKey).code, "invalid_payload");

  const emptyGlobalKey = JSON.parse(JSON.stringify(baseSnap));
  emptyGlobalKey.payload.vmState.globals.push(["", { t: "num", v: 1 }]);
  assert.equal(aTamper.restore(emptyGlobalKey).code, "invalid_payload");

  const bigFieldKey = JSON.parse(JSON.stringify(baseSnap));
  bigFieldKey.payload.vmState.heap[0].fields.push(["f".repeat(100000), { t: "num", v: 1 }]);
  assert.equal(aTamper.restore(bigFieldKey).code, "invalid_payload");

  const injectedAudio1 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio1.payload.vmState.audioEvents = [{ evil: "injected" }];
  assert.equal(aTamper.restore(injectedAudio1).code, "invalid_payload");

  const injectedAudio2 = JSON.parse(JSON.stringify(baseSnap));
  injectedAudio2.payload.vmState.audioEvents = [{ kind: "play", channel: 0, sound: 0, frame: 0, muted: true, evil: "injected" }];
  assert.equal(aTamper.restore(injectedAudio2).code, "invalid_payload");

  const badKeysDown = JSON.parse(JSON.stringify(baseSnap));
  badKeysDown.payload.vmState.keysDown = ["not-an-int"];
  assert.equal(aTamper.restore(badKeysDown).code, "invalid_payload");

  // Clean restore still preserves valid audio event without extra properties.
  assert.equal(aTamper.restore(baseSnap).ok, true);
  assert.equal(aTamper.getAudioEvents().length, 1);
  assert.deepEqual(Object.keys(aTamper.getAudioEvents()[0]).sort(), ["channel", "frame", "kind", "muted", "sound"]);

  // int(s, 0) prefix detection & invalid base/non-string checks.
  const intZip = makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    {
      name: "main.py",
      data: [
        "import pyxel",
        "ok = (",
        '    int("0x10", 0) == 16 and',
        '    int("0X1f", 0) == 31 and',
        '    int("0b101", 0) == 5 and',
        '    int("0o10", 0) == 8 and',
        '    int("-0x10", 0) == -16 and',
        '    int("+0b11", 0) == 3 and',
        '    int(" 42 ", 0) == 42 and',
        '    int("0x10", 16) == 16',
        ")",
        "pyxel.save_data(0, 1 if ok else 0)",
        "",
      ].join("\n"),
      method: 0,
    },
  ]);
  const aInt = createPyxelAdapter();
  assert.equal(aInt.load(intZip).ok, true);
  assert.equal(aInt.getStorage()[0], 1);
  for (const [src, code] of [
    ['x = int("0x10", None)\n', "type_error"],
    ["x = int(5, 10)\n", "type_error"],
    ['x = int("0x10", 1)\n', "value_error"],
    ['x = int("0x10", 37)\n', "value_error"],
    ['x = int("0x10", 2.5)\n', "value_error"],
    ['x = int("0b102", 0)\n', "value_error"],
  ]) {
    const z = makeTestZip([
      { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
      { name: "main.py", data: src, method: 0 },
    ]);
    assert.equal(aInt.load(z).code, code, `${src.trim()} must fail with ${code}`);
  }
});

test("Pyxel R6 hardening [R5-CRIT-1, R5-HIGH-1, R5-MED-1, R5-MED-2]: O(1) allocUniqueKey loads 8K+ duplicate defs/classes rapidly, MAX_IDENT_LEN=256 caps identifiers with restore round-trip, list.append/dict.get prevent undefined leaks, and int(s, base) validates base type & base-0 leading zeros (oracle: < 250ms load, syntax_error/type_error/value_error, Python 3 semantics)", () => {
  const wrapSrc = (src) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: src, method: 0 },
  ]);

  // [R5-CRIT-1] O(1) allocUniqueKey: 8,000 duplicate long-name defs, 9,300 defs, and 9,000 classes load < 250ms.
  for (const [label, src] of [
    ["def-a50-x8000", ("def " + "a".repeat(50) + "(): pass\n").repeat(8000)],
    ["def-a-x9300", "def a():pass\n".repeat(9300)],
    ["class-C-x9000", "class C:pass\n".repeat(9000)],
  ]) {
    const z = wrapSrc(src);
    const a = createPyxelAdapter();
    const t0 = performance.now();
    const res = a.load(z);
    const elapsed = performance.now() - t0;
    assert.equal(res.ok, true, `${label} must load cleanly`);
    assert.ok(elapsed < 250, `${label} load() took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // [R5-HIGH-1] MAX_IDENT_LEN = 256: reject 257-char & 20,000-char identifiers with syntax_error; 256-char round-trips restore.
  for (const len of [257, 20000]) {
    const id = "v" + "a".repeat(len - 1);
    const z = wrapSrc(`${id} = 1\n`);
    const a = createPyxelAdapter();
    assert.equal(a.validate(z).code, "syntax_error", `${len}-char ident validate() must fail with syntax_error`);
    assert.equal(a.load(z).code, "syntax_error", `${len}-char ident load() must fail with syntax_error`);
  }
  const id256 = "v" + "a".repeat(255);
  const z256 = wrapSrc([
    "import pyxel",
    "pyxel.init(16, 16)",
    `${id256} = 41`,
    "def u():",
    `    global ${id256}`,
    `    ${id256} += 1`,
    `    pyxel.save_data(0, ${id256})`,
    "def d():",
    "    pass",
    "pyxel.run(u, d)",
    "",
  ].join("\n"));
  const a256 = createPyxelAdapter();
  assert.equal(a256.load(z256).ok, true);
  assert.equal(a256.runFrame().ok, true);
  assert.equal(a256.getStorage()[0], 42);
  const snap256 = a256.snapshot();
  assert.equal(snap256.ok, true);
  assert.equal(a256.resetSameRom().ok, true);
  assert.equal(a256.getStorage()[0], 0);
  const rest256 = a256.restore(snap256.envelope);
  assert.equal(rest256.ok, true, rest256.ok ? "" : rest256.reason);
  assert.equal(a256.runFrame().ok, true);
  assert.equal(a256.getStorage()[0], 43);

  // [R5-MED-1] list.append() 0-arg/2-arg -> type_error; dict.get("missing") -> None (never undefined).
  const aApp0 = createPyxelAdapter();
  assert.equal(aApp0.load(wrapSrc("lst = []\nlst.append()\n")).code, "type_error");
  assert.equal(aApp0.load(wrapSrc("lst = []\nlst.append(1, 2)\n")).code, "type_error");
  assert.equal(aApp0.load(wrapSrc("d = {}\nd.get()\n")).code, "type_error");
  const aGet = createPyxelAdapter();
  assert.equal(aGet.load(wrapSrc([
    "import pyxel",
    'd = {"k": 5}',
    'v1 = d.get("missing")',
    'v2 = d.get("missing", 9)',
    'ok = (v1 == None and str(v1) == "None" and v2 == 9 and d.get("k") == 5)',
    "pyxel.save_data(0, 1 if ok else 0)",
    "",
  ].join("\n"))).ok, true);
  assert.equal(aGet.getStorage()[0], 1);

  // [R5-MED-2] int(s, base) base type validation & base-0 leading-zero rejection.
  const aIntValid = createPyxelAdapter();
  assert.equal(aIntValid.load(wrapSrc([
    "import pyxel",
    "ok = (",
    '    int("0", 0) == 0 and',
    '    int("00", 0) == 0 and',
    '    int("-00", 0) == 0 and',
    '    int("0x10", 0) == 16 and',
    '    int("0b101", 0) == 5 and',
    '    int("0o10", 0) == 8 and',
    '    int("-0x10", 0) == -16 and',
    '    int("10", False) == 10 and',
    '    int("0x10", False) == 16 and',
    '    int("010", 10) == 10',
    ")",
    "pyxel.save_data(0, 1 if ok else 0)",
    "",
  ].join("\n"))).ok, true);
  assert.equal(aIntValid.getStorage()[0], 1);
  for (const [src, code] of [
    ['x = int("10", "16")\n', "type_error"],
    ['x = int("10", [])\n', "type_error"],
    ['x = int("10", True)\n', "value_error"],
    ['x = int("010", 0)\n', "value_error"],
    ['x = int("-010", 0)\n', "value_error"],
    ['x = int("007", 0)\n', "value_error"],
  ]) {
    const aErr = createPyxelAdapter();
    assert.equal(aErr.load(wrapSrc(src)).code, code, `${src.trim()} must fail with ${code}`);
  }
});

test("Pyxel R7 hardening [R6-HIGH-1]: toNum() meters <=16-char string parses in min()/max() loops without cliff while preserving exact numeric semantics (oracle: fuel_exhausted, fuelUsed <= 250_000, < 250ms single-frame ceiling, exact min/max numeric results)", () => {
  const wrapSrc = (src) => makeTestZip([
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: src, method: 0 },
  ]);

  const cases = [
    ["min-ascii-16", "min", '"1234567890123456"'],
    ["max-ascii-16", "max", '"1234567890123456"'],
    ["min-utf16-16", "min", '"\u3000" * 15 + "1"'],
    ["max-utf16-16", "max", '"\u3000" * 15 + "1"'],
  ];

  for (const [label, fn, elemExpr] of cases) {
    const src = [
      "import pyxel",
      `lst = [${elemExpr}]`,
      "for i in range(12):",
      "    lst = lst + lst",
      "def u():",
      "    while True:",
      `        ${fn}(lst)`,
      "pyxel.run(u, None)",
      "",
    ].join("\n");
    const a = createPyxelAdapter();
    assert.equal(a.load(wrapSrc(src)).ok, true, `${label} must load cleanly`);
    const t0 = performance.now();
    const res = a.runFrame();
    const elapsed = performance.now() - t0;
    assert.equal(res.ok, false, `${label} must halt on fuel exhaustion`);
    assert.equal(res.code, "fuel_exhausted", `${label} must report fuel_exhausted`);
    const diag = a.getDiagnostics();
    assert.ok(diag.fuelUsed <= 250_000, `${label} fuelUsed ${diag.fuelUsed} must stay <= 250_000`);
    assert.ok(elapsed < 250, `${label} runFrame() took ${elapsed.toFixed(1)}ms, expected < 250ms`);
  }

  // Semantic correctness check: min()/max() over 16-char numeric strings and numbers.
  const aSem = createPyxelAdapter();
  const semSrc = [
    "import pyxel",
    's_ascii = ["0000000000000042", "0000000000000007", "0000000000000099"]',
    's_utf16 = ["\u3000" * 15 + "5", "\u3000" * 15 + "2", "\u3000" * 15 + "9"]',
    "nums = [42, 7, 99]",
    "ok = (",
    "    min(s_ascii) == 7 and",
    "    max(s_ascii) == 99 and",
    "    min(s_utf16) == 2 and",
    "    max(s_utf16) == 9 and",
    "    min(nums) == 7 and",
    "    max(nums) == 99 and",
    '    int("0000000000000042") == 42 and',
    '    int("0x10", 0) == 16',
    ")",
    "pyxel.save_data(0, 1 if ok else 0)",
    "",
  ].join("\n");
  assert.equal(aSem.load(wrapSrc(semSrc)).ok, true);
  assert.equal(aSem.getStorage()[0], 1);
});

test("Pyxel WASM ABI v1: zero imports, bounded memory, plaza_abi_version()===1, negative fixtures rejected, and fail-closed missing_core_wasm (oracle: Canonical Plaza ABI v1)", () => {
  const vOk = validatePyxelCoreWasm(coreWasmBytes);
  assert.equal(vOk.ok, true, vOk.ok ? "" : vOk.reason);
  assert.equal(vOk.declaredPages, 256);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);
  assert.ok(inst.exports.memory instanceof WebAssembly.Memory);

  // Negative WASM fixtures
  const badImport = readFixture("bad-import.wasm");
  const oversizedMem = readFixture("oversized-mem.wasm");
  const startSection = readFixture("start-section.wasm");

  assert.equal(validatePyxelCoreWasm(badImport).code, "imports_forbidden");
  assert.equal(validatePyxelCoreWasm(oversizedMem).code, "memory_too_large");
  assert.equal(validatePyxelCoreWasm(startSection).code, "start_section_forbidden");

  // Adapter without coreWasmBytes satisfies Contract #3 and fails closed on load()
  const raw = createRawPyxelAdapter();
  assertAdapterContract(raw);
  assert.equal(raw.getDiagnostics().executionTier, "browser-wasm-sync");
  assert.equal(raw.load(beaconBytes).code, "missing_core_wasm");

  // Rejects hostile WASM cores passed to load()
  assert.equal(raw.load(beaconBytes, { coreWasmBytes: badImport }).code, "imports_forbidden");
  assert.equal(raw.load(beaconBytes, { coreWasmBytes: oversizedMem }).code, "memory_too_large");
  assert.equal(raw.load(beaconBytes, { coreWasmBytes: startSection }).code, "start_section_forbidden");

  // build.sh enforces #3352 strict zero-arg CLI contract (exit 2 on unknown args)
  const res = spawnSync("bash", [path.join(fixturesDir, "build.sh"), "--bogus"], { encoding: "utf8" });
  assert.equal(res.status, 2);
});

