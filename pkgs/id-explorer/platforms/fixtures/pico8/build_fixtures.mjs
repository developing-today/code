#!/usr/bin/env node
// Deterministic clean-room fixture generator for PICO-8-compatible (#31699).
// Run: node pkgs/id-explorer/platforms/fixtures/pico8/build_fixtures.mjs

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

// CLI contract (#3352): takes no arguments; any extra argument exits 2.
if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs (takes no arguments)\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));

const CRC32_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  CRC32_TABLE[n] = c >>> 0;
}

function crc32(bytes, start, end) {
  let c = 0xffffffff;
  for (let i = start; i < end; i++) {
    c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function makePngChunk(type, data) {
  const len = data.length;
  const out = new Uint8Array(12 + len);
  const view = new DataView(out.buffer);
  view.setUint32(0, len, false);
  for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
  out.set(data, 8);
  view.setUint32(8 + len, crc32(out, 4, 8 + len), false);
  return out;
}

function makeFakePng(width, height, idatBytes = new Uint8Array(32)) {
  const sig = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = new Uint8Array(13);
  const view = new DataView(ihdr.buffer);
  view.setUint32(0, width, false);
  view.setUint32(4, height, false);
  ihdr[8] = 8; // bitDepth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  const c1 = makePngChunk("IHDR", ihdr);
  const c2 = makePngChunk("IDAT", idatBytes);
  const c3 = makePngChunk("IEND", new Uint8Array(0));
  const out = new Uint8Array(sig.length + c1.length + c2.length + c3.length);
  let off = 0;
  for (const part of [sig, c1, c2, c3]) {
    out.set(part, off);
    off += part.length;
  }
  return out;
}

// Build sprite 1 at (x=8..15, y=0..7) in __gfx__ with bright yellow (a) & white (7).
const gfxRows = [];
for (let y = 0; y < 8; y++) {
  let row = "00000000"; // sprite 0 empty
  for (let x = 0; x < 8; x++) {
    const dist = Math.abs(x - 3.5) + Math.abs(y - 3.5);
    row += dist <= 2.5 ? "a" : dist <= 4 ? "7" : "0";
  }
  gfxRows.push(row.padEnd(128, "0"));
}

const gffRow = "0001".padEnd(256, "0"); // sprite 1 flag 0 set
const mapRow = "010101".padEnd(256, "0"); // tiles (0,0),(1,0),(2,0) = sprite 1

const beaconP8 = `pico-8 cartridge // http://www.pico-8.com
version 41
__lua__
// original clean-room pico-8 fixture
function _init()
 cartdata("developing_today_beacon")
 x = 32
 y = 40
 pings = dget(0)
 if (pings != 0) printh("loaded:"..tostr(pings))
 printh("pico8:beacon:init")
end

function _update()
 if (btn(0)) x -= 2
 if (btn(1)) x += 2
 if (btn(2)) y -= 2
 if (btn(3)) y += 2
 if (btnp(4)) then
  pings += 1
  dset(0, pings)
  sfx(0)
  printh("pico8:beacon:ping")
 end
 poke(0, band(x, 0xff))
 poke(1, band(y, 0xff))
end

function _draw()
 cls(1)
 map(0, 0, 0, 0, 3, 1)
 rectfill(10, 12, 29, 23, 3)
 rect(10, 12, 29, 23, 7)
 circfill(96, 24, 8, 12)
 ovalfill(56, 72, 100, 96, 8)
 oval(56, 72, 100, 96, 7)
 spr(1, x, y)
 print("BEACON", 8, 104, 7)
 print("P:"..tostr(pings), 8, 114, 10)
end
__gfx__
${gfxRows.join("\n")}
__gff__
${gffRow}
__map__
${mapRow}
__sfx__
00010000000000000000
__music__
00 41424344
`;

const multicartP8 = `pico-8 cartridge
version 41
__lua__
#include other.p8
function _draw()
 cls(0)
end
`;

const badHeaderP8 = `not a pico-8 cartridge\nversion 1\n__lua__\ncls(0)\n`;

const infiniteLoopP8 = `pico-8 cartridge
version 41
__lua__
function _update()
 while true do
 end
end
`;

const sandboxEscapeP8 = `pico-8 cartridge
version 41
__lua__
function _update()
 local bad = globalThis.process
end
`;

const fakeBombPng = makeFakePng(8192, 8192, new Uint8Array(64));
const modestPng = makeFakePng(160, 205, new Uint8Array(1024));
const badPng = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d]);

fs.writeFileSync(path.join(here, "beacon.p8"), beaconP8);
fs.writeFileSync(path.join(here, "multicart.p8"), multicartP8);
fs.writeFileSync(path.join(here, "bad-header.p8"), badHeaderP8);
fs.writeFileSync(path.join(here, "infinite-loop.p8"), infiniteLoopP8);
fs.writeFileSync(path.join(here, "sandbox-escape.p8"), sandboxEscapeP8);
fs.writeFileSync(path.join(here, "fake-bomb.p8.png"), fakeBombPng);
fs.writeFileSync(path.join(here, "valid-container.p8.png"), modestPng);
fs.writeFileSync(path.join(here, "bad-png.p8.png"), badPng);

// ---------- Negative .wasm Fixtures ----------
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(here, "bad-import.wasm"), badImportWasm);

const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

const beaconBytes = Buffer.from(beaconP8, "utf-8");
const beaconHash = sha256Hex(beaconBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "pico8/beacon",
    systemId: "pico8",
    profileId: "pico8-v1",
    title: "Beacon",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: beaconHash,
    sizeBytes: beaconBytes.length,
    description: "Original clean-room PICO-8-compatible cartridge exercising __gfx__, __gff__, __map__, __sfx__, __music__, rectfill, circfill, oval, ovalfill, spr, map, print, btn/btnp, cartdata/dget/dset persistence, compound assigns, single-line if, // comments, and !=.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/pico8.json",
    quirks: {},
    keyMap: {
      ArrowLeft: "Left",
      ArrowRight: "Right",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "O (increment & save cartdata[0])",
    },
    deepLink: `/try/system/pico8/cart/beacon/?sha256=${beaconHash.slice(0, 12)}`,
  },
];
fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Built PICO-8 fixtures (beacon.p8=${beaconBytes.length}B sha256=${beaconHash.slice(0, 12)})`);
