#!/usr/bin/env node
// Deterministic clean-room fixture generator for TIC-80 (#31695).
// Run: node pkgs/id-explorer/platforms/fixtures/tic80/build_fixtures.mjs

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

function makeChunk(type, payload, bank = 0) {
  const bytes = payload instanceof Uint8Array ? payload : new TextEncoder().encode(payload);
  if (bytes.length > 65535) throw new Error(`chunk type ${type} payload exceeds 65535 bytes`);
  const out = new Uint8Array(4 + bytes.length);
  out[0] = ((bank & 0x07) << 5) | (type & 0x1f);
  out[1] = bytes.length & 0xff;
  out[2] = (bytes.length >> 8) & 0xff;
  out[3] = 0;
  out.set(bytes, 4);
  return out;
}

function concatChunks(chunks) {
  const total = chunks.reduce((sum, c) => sum + c.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

// 16-color RGB palette (48 bytes)
const palette = new Uint8Array([
  0x10, 0x18, 0x20, // 0 dark bg
  0x24, 0x3b, 0x55, // 1 slate blue
  0xe6, 0x39, 0x46, // 2 coral red
  0xf4, 0xa2, 0x61, // 3 sandy orange
  0xfb, 0xbf, 0x24, // 4 amber
  0x84, 0xcc, 0x16, // 5 lime
  0x10, 0xb9, 0x81, // 6 emerald
  0x06, 0xb6, 0xd4, // 7 cyan
  0x3b, 0x82, 0xf6, // 8 sky
  0x63, 0x66, 0xf1, // 9 indigo
  0xa8, 0x55, 0xf7, // 10 violet
  0xec, 0x48, 0x99, // 11 magenta
  0xf8, 0xfa, 0xfc, // 12 white
  0xcb, 0xd5, 0xe1, // 13 light gray
  0x64, 0x74, 0x8b, // 14 gray
  0x33, 0x41, 0x55, // 15 dark slate
]);

// Tiles/Sprites: 256 x 32 bytes. Draw a solid bordered tile 1 in TILES and diamond sprite 0 in SPRITES.
const tiles = new Uint8Array(256 * 32);
for (let py = 0; py < 8; py++) {
  for (let px = 0; px < 8; px++) {
    const col = py === 0 || py === 7 || px === 0 || px === 7 ? 1 : 15;
    const off = 1 * 32 + py * 4 + (px >> 1);
    tiles[off] |= (px & 1) === 0 ? col : (col << 4);
  }
}

const sprites = new Uint8Array(256 * 32);
for (let py = 0; py < 8; py++) {
  for (let px = 0; px < 8; px++) {
    const dist = Math.abs(px - 3.5) + Math.abs(py - 3.5);
    const col = dist <= 2.5 ? 4 : dist <= 4 ? 12 : 0;
    const off = 0 * 32 + py * 4 + (px >> 1);
    sprites[off] |= (px & 1) === 0 ? col : (col << 4);
  }
}

// Map: put tile 1 at (0,0) and (1,0)
const map = new Uint8Array(240 * 136);
map[0] = 1;
map[1] = 1;
map[2] = 1;

// Flags: tile 1 has flag 0 set
const flags = new Uint8Array(512);
flags[1] = 1;

const beaconLua = `-- title: Beacon
-- author: developing.today
-- desc: Original clean-room TIC-80 fixture
-- script: lua

x = 40
y = 50
pings = 0
local saved = pmem(0)
if saved > 0 then
 pings = saved
end
trace("tic80:beacon:init")

function TIC()
 cls(0)
 map(0, 0, 3, 1, 0, 0)
 if btn(0) then y = y - 2 end
 if btn(1) then y = y + 2 end
 if btn(2) then x = x - 2 end
 if btn(3) then x = x + 2 end
 if btnp(4) then
  pings = pings + 1
  pmem(0, pings)
  sfx(0, 36, 12, 0, 12, 0)
  trace("tic80:beacon:ping")
 end
 rect(16, 16, 20, 12, 6)
 rectb(16, 16, 20, 12, 12)
 circ(180, 40, 10, 7)
 circb(180, 40, 10, 12)
 tri(100, 20, 116, 36, 84, 36, 2)
 line(0, 130, 239, 130, 14)
 spr(256, x, y, 0, 1)
 print("BEACON", 10, 96, 12)
 print(string.format("P:%d", pings), 10, 108, 4)
 poke(0x0000, x & 0xff)
 poke(0x0001, y & 0xff)
end
`;

const beaconBytes = concatChunks([
  makeChunk(12, palette),   // PALETTE
  makeChunk(1, tiles),      // TILES
  makeChunk(2, sprites),    // SPRITES
  makeChunk(4, map),        // MAP
  makeChunk(6, flags),      // FLAGS
  makeChunk(5, beaconLua),  // CODE
]);

const badScriptLang = concatChunks([
  makeChunk(5, "// script: js\nfunction TIC() {}\n"),
]);

const truncatedHeader = new Uint8Array([0x05, 0x20, 0x00, 0x00, 0x2d, 0x2d, 0x20]); // declares 32 bytes, only 3 present

const oversized = new Uint8Array(524289);
oversized[0] = 5;

const infiniteLoop = concatChunks([
  makeChunk(5, "-- script: lua\nfunction TIC()\n while true do end\nend\n"),
]);

const sandboxEscape = concatChunks([
  makeChunk(5, "-- script: lua\nfunction TIC()\n local p = globalThis.process\n return p\nend\n"),
]);

const codeZip = concatChunks([
  makeChunk(16, new Uint8Array([0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01])),
]);

fs.writeFileSync(path.join(here, "beacon.tic"), beaconBytes);
fs.writeFileSync(path.join(here, "bad-script-lang.tic"), badScriptLang);
fs.writeFileSync(path.join(here, "truncated.tic"), truncatedHeader);
fs.writeFileSync(path.join(here, "oversized.tic"), oversized);
fs.writeFileSync(path.join(here, "infinite-loop.tic"), infiniteLoop);
fs.writeFileSync(path.join(here, "sandbox-escape.tic"), sandboxEscape);
fs.writeFileSync(path.join(here, "code-zip.tic"), codeZip);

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

const beaconHash = sha256Hex(beaconBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "tic80/beacon",
    systemId: "tic80",
    profileId: "tic80-v1",
    title: "Beacon",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: beaconHash,
    sizeBytes: beaconBytes.length,
    description: "Original clean-room TIC-80 binary cartridge exercising PALETTE, TILES, SPRITES, MAP, FLAGS, rect, circ, tri, line, spr, print, btn/btnp, pmem persistence, poke/peek RAM, sfx metadata, and trace.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/tic80.json",
    quirks: {},
    keyMap: {
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
      z: "A (increment & save pmem[0])",
    },
    deepLink: `/try/system/tic80/cart/beacon/?sha256=${beaconHash.slice(0, 12)}`,
  },
];
fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Built TIC-80 fixtures (beacon.tic=${beaconBytes.length}B sha256=${beaconHash.slice(0, 12)})`);
