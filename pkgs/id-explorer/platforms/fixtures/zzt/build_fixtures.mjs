#!/usr/bin/env node
// Reproducible clean-room ZZT-OOP fixture generator (#31706).
// Produces beacon_hall.zzt (original 2-board world) and negative validation/fault
// fixtures (bad-magic.zzt, rle-bomb.zzt, bad-stat-count.zzt, oop-loop.zzt,
// truncated.zzt) plus manifest.json.
// Zero DOS binaries, zero RES/DEMO.ZZT, zero third-party world assets.
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";
import {
  ZZT_BOARD_H,
  ZZT_BOARD_W,
  ZZT_ELEM,
  ZZT_HEADER_SIZE,
  ZZT_TILES_PER_BOARD,
} from "../../adapters/zzt.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));

class ByteWriter {
  constructor() {
    this.buf = [];
  }
  u8(v) { this.buf.push(v & 0xff); }
  u16(v) { this.buf.push(v & 0xff, (v >> 8) & 0xff); }
  i16(v) { this.u16(v & 0xffff); }
  u32(v) { this.u16(v & 0xffff); this.u16((v >>> 16) & 0xffff); }
  zeros(n) { for (let i = 0; i < n; i++) this.buf.push(0); }
  pascal(str, maxLen) {
    const clean = str.slice(0, maxLen);
    this.u8(clean.length);
    for (let i = 0; i < maxLen; i++) {
      this.u8(i < clean.length ? clean.charCodeAt(i) : 0);
    }
  }
  rawAscii(str) {
    for (let i = 0; i < str.length; i++) {
      this.u8(str.charCodeAt(i));
    }
  }
  toBytes() { return new Uint8Array(this.buf); }
}

function encodeRle(elems, colors) {
  const w = new ByteWriter();
  let i = 0;
  while (i < ZZT_TILES_PER_BOARD) {
    const e = elems[i];
    const c = colors[i];
    let run = 1;
    while (i + run < ZZT_TILES_PER_BOARD && elems[i + run] === e && colors[i + run] === c && run < 255) {
      run += 1;
    }
    w.u8(run);
    w.u8(e);
    w.u8(c);
    i += run;
  }
  return w.toBytes();
}

function buildBoard({
  name,
  elems,
  colors,
  exits = [0, 0, 0, 0],
  message = "",
  enterX = 10,
  enterY = 10,
  stats,
  overrideRle = null,
  overrideStatCount = null,
}) {
  const body = new ByteWriter();
  body.pascal(name, 50);
  const rle = overrideRle || encodeRle(elems, colors);
  for (const b of rle) body.u8(b);

  // Properties (88 bytes total).
  body.u8(5); // maxShots
  body.u8(0); // isDark
  body.u8(exits[0]); // N
  body.u8(exits[1]); // S
  body.u8(exits[2]); // W
  body.u8(exits[3]); // E
  body.u8(0); // restartWhenZapped
  body.pascal(message, 58);
  body.u8(enterX);
  body.u8(enterY);
  body.i16(0); // timeLimit
  body.zeros(16); // unused
  const statCountMinus1 = overrideStatCount !== null ? overrideStatCount : stats.length - 1;
  body.i16(statCountMinus1);

  for (const s of stats) {
    const code = s.code ? s.code.replace(/\n/g, "\r") : "";
    body.u8(s.x);
    body.u8(s.y);
    body.i16(s.stepX || 0);
    body.i16(s.stepY || 0);
    body.i16(s.cycle ?? 1);
    body.u8(s.p1 || 0);
    body.u8(s.p2 || 0);
    body.u8(s.p3 || 0);
    body.i16(s.follower ?? -1);
    body.i16(s.leader ?? -1);
    body.u8(s.underElem || 0);
    body.u8(s.underColor || 0);
    body.u32(0); // pointer
    body.i16(s.currentInstruction || 0);
    body.i16(code.length);
    body.zeros(8); // runtime padding
    if (code.length > 0) body.rawAscii(code);
  }

  const bodyBytes = body.toBytes();
  const out = new ByteWriter();
  out.u16(bodyBytes.length);
  for (const b of bodyBytes) out.u8(b);
  return out.toBytes();
}

function buildWorld({
  worldType = -1,
  worldName = "Beacon Hall",
  boards,
  ammo = 10,
  gems = 0,
  health = 100,
  startBoard = 0,
}) {
  const hdr = new ByteWriter();
  hdr.i16(worldType);
  hdr.i16(boards.length - 1);
  hdr.i16(ammo);
  hdr.i16(gems);
  hdr.zeros(7); // keys
  hdr.i16(health);
  hdr.i16(startBoard);
  hdr.i16(2); // torches
  hdr.i16(0); // torchCycles
  hdr.i16(0); // energizerCycles
  hdr.i16(0); // unused
  hdr.i16(0); // score
  hdr.pascal(worldName, 20);
  hdr.zeros(10 * 21); // 10 flags
  hdr.i16(0); // timePassed
  hdr.i16(0); // timePassedTicks
  hdr.u8(0); // locked
  while (hdr.buf.length < ZZT_HEADER_SIZE) hdr.u8(0);

  const chunks = [hdr.toBytes(), ...boards];
  const total = chunks.reduce((s, c) => s + c.length, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

function makeBorderedBoard() {
  const elems = new Uint8Array(ZZT_TILES_PER_BOARD);
  const colors = new Uint8Array(ZZT_TILES_PER_BOARD);
  for (let y = 0; y < ZZT_BOARD_H; y++) {
    for (let x = 0; x < ZZT_BOARD_W; x++) {
      const idx = y * ZZT_BOARD_W + x;
      if (x === 0 || y === 0 || x === ZZT_BOARD_W - 1 || y === ZZT_BOARD_H - 1) {
        elems[idx] = ZZT_ELEM.SOLID;
        colors[idx] = 0x09;
      } else {
        elems[idx] = ZZT_ELEM.EMPTY;
        colors[idx] = 0x00;
      }
    }
  }
  return { elems, colors };
}

function put(b, x, y, elem, color) {
  const i = (y - 1) * ZZT_BOARD_W + (x - 1);
  b.elems[i] = elem;
  b.colors[i] = color;
}

// --- Clean fixture: beacon_hall.zzt (2 boards) ---
const b1 = makeBorderedBoard();
put(b1, 10, 12, ZZT_ELEM.PLAYER, 0x1f);
put(b1, 11, 12, ZZT_ELEM.GEM, 0x0b);
put(b1, 12, 12, ZZT_ELEM.KEY, 0x09); // blue key (index 0)
put(b1, 13, 12, ZZT_ELEM.DOOR, 0x1f); // blue door (bg=1 -> index 0)
put(b1, 14, 12, ZZT_ELEM.OBJECT, 0x0e); // @Guide OOP object
put(b1, 20, 12, ZZT_ELEM.PASSAGE, 0x1e); // passage to board 2 (idx 1)
// Leave East edge open at y=12 for direct board exit too.
put(b1, 60, 12, ZZT_ELEM.EMPTY, 0x00);

const guideCode = [
  "@Guide",
  "#cycle 1",
  "#char 71",
  "#if not greeted #send greet",
  "#end",
  ":greet",
  "#set greeted",
  "#play c4e4g4",
  "#put n yellow gem",
  "Welcome to Beacon Hall!",
  "#end",
  ":touch",
  "Safe travels, explorer.",
  "#give score 25",
  "#end",
].join("\n");

const board1 = buildBoard({
  name: "Entry Hall",
  elems: b1.elems,
  colors: b1.colors,
  exits: [0, 0, 0, 1],
  message: "Collect the gem & key!",
  enterX: 10,
  enterY: 12,
  stats: [
    { x: 10, y: 12, cycle: 1 }, // player (stat 0)
    { x: 14, y: 12, cycle: 1, p1: 71, code: guideCode }, // @Guide
    { x: 20, y: 12, cycle: 1, p3: 1 }, // passage -> board index 1
  ],
});

const b2 = makeBorderedBoard();
put(b2, 5, 12, ZZT_ELEM.PLAYER, 0x1f);
put(b2, 8, 12, ZZT_ELEM.AMMO, 0x03);
put(b2, 1, 12, ZZT_ELEM.EMPTY, 0x00);
const board2 = buildBoard({
  name: "Sanctum",
  elems: b2.elems,
  colors: b2.colors,
  exits: [0, 0, 0, 0],
  message: "You reached the Sanctum!",
  enterX: 5,
  enterY: 12,
  stats: [{ x: 5, y: 12, cycle: 1 }],
});

const beaconHallBytes = buildWorld({
  worldName: "Beacon Hall",
  boards: [board1, board2],
});

// --- Negative: bad-magic.zzt ---
const badMagicBytes = buildWorld({
  worldType: -2,
  worldName: "Bad Magic",
  boards: [board2],
});

// --- Negative: rle-bomb.zzt (exceeds 1500 tiles) ---
const bombRle = new Uint8Array([
  255, 0, 0,
  255, 0, 0,
  255, 0, 0,
  255, 0, 0,
  255, 0, 0,
  255, 0, 0, // 1530 > 1500
]);
const rleBombBoard = buildBoard({
  name: "RLE Bomb",
  elems: b2.elems,
  colors: b2.colors,
  stats: [{ x: 1, y: 1, cycle: 1 }],
  overrideRle: bombRle,
});
const rleBombBytes = buildWorld({ worldName: "RLE Bomb", boards: [rleBombBoard] });

// --- Negative: bad-stat-count.zzt (> 151 stats) ---
const badStatBoard = buildBoard({
  name: "Bad Stats",
  elems: b2.elems,
  colors: b2.colors,
  stats: [{ x: 1, y: 1, cycle: 1 }],
  overrideStatCount: 200,
});
const badStatBytes = buildWorld({ worldName: "Bad Stats", boards: [badStatBoard] });

// --- Negative: oop-loop.zzt (infinite #send self-loop) ---
const loopBoardData = makeBorderedBoard();
put(loopBoardData, 5, 5, ZZT_ELEM.PLAYER, 0x1f);
put(loopBoardData, 10, 10, ZZT_ELEM.OBJECT, 0x0c);
const loopBoard = buildBoard({
  name: "OOP Loop",
  elems: loopBoardData.elems,
  colors: loopBoardData.colors,
  stats: [
    { x: 5, y: 5, cycle: 1 },
    { x: 10, y: 10, cycle: 1, p1: 76, code: "@Spinner\n:spin\n#send spin\n" },
  ],
});
const oopLoopBytes = buildWorld({ worldName: "OOP Loop", boards: [loopBoard] });

// --- Negative: truncated.zzt ---
const truncatedBytes = new Uint8Array(128);
truncatedBytes[0] = 0xff;
truncatedBytes[1] = 0xff;

const fixtures = [
  {
    file: "beacon_hall.zzt",
    bytes: beaconHallBytes,
    cartridgeId: "zzt/beacon-hall",
    title: "Beacon Hall",
    description:
      "Original clean-room 2-board classic ZZT world featuring @Guide OOP object (#set/#if/#send/#char/#put/#play muted), collectible gem, key/door, passage, and board exit.",
    quirks: {},
    keyMap: {
      ArrowUp: "Move player north",
      ArrowDown: "Move player south",
      ArrowLeft: "Move player west",
      ArrowRight: "Move player east",
    },
  },
  {
    file: "bad-magic.zzt",
    bytes: badMagicBytes,
    cartridgeId: "zzt/bad-magic",
    title: "Bad Magic Negative Fixture",
    description: "Negative validation fixture with non-classic worldType (-2 instead of -1).",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "rle-bomb.zzt",
    bytes: rleBombBytes,
    cartridgeId: "zzt/rle-bomb",
    title: "RLE Bomb Negative Fixture",
    description: "Negative parser fixture whose RLE run counts exceed 1500 tiles.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "bad-stat-count.zzt",
    bytes: badStatBytes,
    cartridgeId: "zzt/bad-stat-count",
    title: "Bad Stat Count Negative Fixture",
    description: "Negative parser fixture declaring more than 151 status elements on one board.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "oop-loop.zzt",
    bytes: oopLoopBytes,
    cartridgeId: "zzt/oop-loop",
    title: "OOP Infinite Loop Guard",
    description: "Negative runtime fixture with an infinite #send spin loop to verify oop_loop_limit cutoff.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "truncated.zzt",
    bytes: truncatedBytes,
    cartridgeId: "zzt/truncated",
    title: "Truncated Header Negative Fixture",
    description: "Negative validation fixture shorter than the 512-byte ZZT world header.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
];

const manifest = [];
for (const fx of fixtures) {
  fs.writeFileSync(path.join(here, fx.file), fx.bytes);
  const sha = sha256Hex(fx.bytes);
  manifest.push({
    schema: "id.cartridge-manifest/v1",
    cartridgeId: fx.cartridgeId,
    systemId: "zzt",
    profileId: "zzt-classic-v1",
    title: fx.title,
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: sha,
    sizeBytes: fx.bytes.length,
    description: fx.description,
    licenseEvidence: "pkgs/id-explorer/platforms/notices/zzt.json",
    quirks: fx.quirks,
    keyMap: fx.keyMap,
    deepLink: `/try/system/zzt/cart/${fx.cartridgeId.split("/")[1]}/?sha256=${sha.slice(0, 12)}`,
  });
}

fs.writeFileSync(path.join(here, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);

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

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 8 MiB = 128 pages)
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

process.stdout.write(`Wrote ${fixtures.length} ZZT fixtures, 3 negative WASM fixtures, and manifest.json\n`);
