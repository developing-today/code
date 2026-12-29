#!/usr/bin/env node
// Deterministic clean-room fixture generator for Pyxel (#31696).
// Run: node pkgs/id-explorer/platforms/fixtures/pyxel/build_fixtures.mjs
//
// Argument contract (#3352): takes NO arguments. Any argument exits with code 2.

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs (takes no arguments)\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const enc = new TextEncoder();

// IEEE 802.3 CRC-32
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

function concatBytes(parts) {
  const total = parts.reduce((s, p) => s + p.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.length;
  }
  return out;
}

function buildZip(entries, { corruptCrc = false } = {}) {
  const locals = [];
  const centrals = [];
  let offset = 0;

  for (const e of entries) {
    const nameBytes = enc.encode(e.name);
    const raw = e.data instanceof Uint8Array ? e.data : enc.encode(e.data);
    const method = e.method ?? 8;
    const comp = method === 8 ? new Uint8Array(zlib.deflateRawSync(raw, { level: 9 })) : raw;
    const crcVal = corruptCrc ? ((crc32(raw) ^ 0xdeadbeef) >>> 0) : crc32(raw);

    const lh = new Uint8Array(30 + nameBytes.length);
    const lv = new DataView(lh.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint16(6, 0, true);
    lv.setUint16(8, method, true);
    lv.setUint16(10, 0, true); // deterministic time
    lv.setUint16(12, 0x0021, true); // deterministic date (1980-01-01)
    lv.setUint32(14, crcVal, true);
    lv.setUint32(18, comp.length, true);
    lv.setUint32(22, raw.length, true);
    lv.setUint16(26, nameBytes.length, true);
    lv.setUint16(28, 0, true);
    lh.set(nameBytes, 30);

    const ch = new Uint8Array(46 + nameBytes.length);
    const cv = new DataView(ch.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 0x0314, true); // Unix + PKZIP 2.0
    cv.setUint16(6, 20, true);
    cv.setUint16(8, 0, true);
    cv.setUint16(10, method, true);
    cv.setUint16(12, 0, true);
    cv.setUint16(14, 0x0021, true);
    cv.setUint32(16, crcVal, true);
    cv.setUint32(20, comp.length, true);
    cv.setUint32(24, raw.length, true);
    cv.setUint16(28, nameBytes.length, true);
    cv.setUint16(30, 0, true);
    cv.setUint16(32, 0, true);
    cv.setUint16(34, 0, true);
    cv.setUint16(36, 0, true);
    cv.setUint32(38, 0o100644 << 16, true);
    cv.setUint32(42, offset, true);
    ch.set(nameBytes, 46);

    locals.push(lh, comp);
    centrals.push(ch);
    offset += lh.length + comp.length;
  }

  const cdBytes = concatBytes(centrals);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(4, 0, true);
  ev.setUint16(6, 0, true);
  ev.setUint16(8, entries.length, true);
  ev.setUint16(10, entries.length, true);
  ev.setUint32(12, cdBytes.length, true);
  ev.setUint32(16, offset, true);
  ev.setUint16(20, 0, true);

  return concatBytes([...locals, cdBytes, eocd]);
}

const beaconMainPy = `import pyxel

class Beacon:
    def __init__(self):
        pyxel.init(160, 120, title="Beacon")
        self.x = 40
        self.y = 48
        self.pings = pyxel.load_data(0)
        pyxel.run(self.update, self.draw)

    def update(self):
        if pyxel.btn(pyxel.KEY_RIGHT):
            self.x += 2
        if pyxel.btn(pyxel.KEY_LEFT):
            self.x -= 2
        if pyxel.btn(pyxel.KEY_DOWN):
            self.y += 2
        if pyxel.btn(pyxel.KEY_UP):
            self.y -= 2
        if pyxel.btnp(pyxel.KEY_Z):
            self.pings += 1
            pyxel.save_data(0, self.pings)
            pyxel.play(0, 0)

    def draw(self):
        pyxel.cls(1)
        pyxel.rect(12, 12, 24, 14, 3)
        pyxel.rectb(12, 12, 24, 14, 7)
        pyxel.circ(self.x, self.y, 6, 10)
        pyxel.circb(self.x, self.y, 6, 7)
        pyxel.line(0, 110, 159, 110, 12)
        pyxel.pset(150, 10, 8)
        pyxel.text(10, 92, f"BEACON P:{self.pings}", 7)

Beacon()
`;

const beaconBytes = buildZip([
  { name: "beacon/.pyxapp_startup_script", data: "main.py\n", method: 8 },
  { name: "beacon/main.py", data: beaconMainPy, method: 8 },
]);

const unsafeImportBytes = buildZip([
  { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
  { name: "main.py", data: "import os\nimport pyxel\npyxel.init(64, 64)\n", method: 8 },
]);

const unsafeDunderBytes = buildZip([
  { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
  { name: "main.py", data: "x = ().__class__\n", method: 8 },
]);

const zipBombBytes = buildZip([
  { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
  { name: "main.py", data: new Uint8Array(64 * 1024).fill(0x41), method: 8 },
]);

const pathTraversalBytes = buildZip([
  { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
  { name: "../escape.py", data: "x = 1\n", method: 0 },
  { name: "main.py", data: "import pyxel\n", method: 0 },
]);

const corruptBytes = buildZip(
  [
    { name: ".pyxapp_startup_script", data: "main.py\n", method: 0 },
    { name: "main.py", data: "import pyxel\npyxel.init(64, 64)\n", method: 8 },
  ],
  { corruptCrc: true }
);

fs.writeFileSync(path.join(here, "beacon.pyxapp"), beaconBytes);
fs.writeFileSync(path.join(here, "unsafe-import.pyxapp"), unsafeImportBytes);
fs.writeFileSync(path.join(here, "unsafe-dunder.pyxapp"), unsafeDunderBytes);
fs.writeFileSync(path.join(here, "zip-bomb.pyxapp"), zipBombBytes);
fs.writeFileSync(path.join(here, "path-traversal.pyxapp"), pathTraversalBytes);
fs.writeFileSync(path.join(here, "corrupt.pyxapp"), corruptBytes);

// ---------- Negative .wasm Fixtures ----------
// 1. bad-import.wasm: imports env.forbidden () -> ()
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(here, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 16 MiB = 256 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

const beaconHash = sha256Hex(beaconBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "pyxel/beacon",
    systemId: "pyxel",
    profileId: "pyxel-subset-v1",
    title: "Beacon",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: beaconHash,
    sizeBytes: beaconBytes.length,
    description: "Original clean-room Pyxel .pyxapp DEFLATE package exercising init, cls, rect, rectb, circ, circb, line, pset, text, btn/btnp, f-strings, classes, muted play metadata, and private save_data/load_data.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/pyxel.json",
    quirks: {
      subset: "Clean-room Python/Pyxel-subset AST interpreter; full CPython/Pyodide excluded.",
    },
    keyMap: {
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
      z: "Z (ping & save_data[0])",
    },
    deepLink: `/try/system/pyxel/cart/beacon/?sha256=${beaconHash.slice(0, 12)}`,
  },
];
fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Built Pyxel fixtures (beacon.pyxapp=${beaconBytes.length}B sha256=${beaconHash.slice(0, 12)})`);
