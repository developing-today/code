#!/usr/bin/env node
// Deterministic clean-room fixture generator for LIKO-12 (#31705).
// Run: node pkgs/id-explorer/platforms/fixtures/liko12/build_fixtures.mjs
//
// Argument contract (#3352): takes NO arguments. Any argument exits with code 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs (takes no arguments)\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const enc = new TextEncoder();

const scoutDisk = `LK12;OSGame;C=1;name=scout;
___spritesheet___
8x8
000ee000
00e99e00
0e9ff9e0
e9f88f9e
e9f88f9e
0e9ff9e0
00e99e00
000ee000
___luacode___
x = 40
y = 48
pings = 0

function _init()
  local s = load_data(0)
  if s > 0 then
    pings = s
  end
end

function _update(dt)
  if btn(1) then x = x - 2 end
  if btn(2) then x = x + 2 end
  if btn(3) then y = y - 2 end
  if btn(4) then y = y + 2 end
  if btnp(5) then
    pings = pings + 1
    save_data(0, pings)
    sfx(0)
  end
end

function _draw()
  clear(2)
  rectFill(10, 10, 24, 16, 11)
  rect(10, 10, 24, 16, 15)
  circleFill(140, 36, 10, 13)
  circle(140, 36, 10, 15)
  line(0, 118, 191, 118, 7)
  spr(0, x, y)
  print("SCOUT", 8, 96, 15)
  print(string.format("P:%d", pings), 8, 106, 14)
end
`;

const badMagic = "NOTLK12;OSGame;\n___luacode___\nfunction _draw() end\n";

const luajitBytecode = new Uint8Array([
  0x1b, 0x4c, 0x4a, 0x02, 0x00, 0x01, 0x02, 0x03,
]);

const sandboxEscape = `LK12;OSGame;C=1;name=bad;
___luacode___
local f = require("ffi")
os.execute("id")
`;

const pathTraversal = `LK12;OSGame;C=1;name=../escape;
___luacode___
function _draw() clear(0) end
`;

const sectionLines = [];
for (let i = 0; i < 34; i++) {
  sectionLines.push(`___sec${i}___\ndata`);
}
const tooManySections = `LK12;OSGame;C=1;name=many;\n${sectionLines.join("\n")}\n___luacode___\nclear(0)\n`;

const scoutBytes = enc.encode(scoutDisk);
fs.writeFileSync(path.join(here, "scout.lk12"), scoutBytes);
fs.writeFileSync(path.join(here, "bad-magic.lk12"), enc.encode(badMagic));
fs.writeFileSync(path.join(here, "luajit-bytecode.lk12"), luajitBytecode);
fs.writeFileSync(path.join(here, "sandbox-escape.lk12"), enc.encode(sandboxEscape));
fs.writeFileSync(path.join(here, "path-traversal.lk12"), enc.encode(pathTraversal));
fs.writeFileSync(path.join(here, "too-many-sections.lk12"), enc.encode(tooManySections));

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
// LEB128(257) = 0x81 0x02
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

const scoutHash = sha256Hex(scoutBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "liko12/scout",
    systemId: "liko12",
    profileId: "liko12-diskos-v1",
    title: "Scout",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: scoutHash,
    sizeBytes: scoutBytes.length,
    description: "Original clean-room LIKO-12 .lk12 virtual disk exercising spritesheet parsing, _init/_update/_draw, clear, rectFill, rect, circleFill, circle, line, spr, print, btn/btnp, muted sfx metadata, and save_data/load_data.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/liko12.json",
    quirks: {
      subset: "Clean-room DiskOS/Lua-subset AST interpreter; excludes Native_DLLs, LuaJIT FFI, and LOVE host APIs.",
    },
    keyMap: {
      ArrowLeft: "Left",
      ArrowRight: "Right",
      ArrowUp: "Up",
      ArrowDown: "Down",
      z: "A (ping & save_data[0])",
    },
    deepLink: `/try/system/liko12/cart/scout/?sha256=${scoutHash.slice(0, 12)}`,
  },
];
fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Built LIKO-12 fixtures (scout.lk12=${scoutBytes.length}B sha256=${scoutHash.slice(0, 12)})`);
