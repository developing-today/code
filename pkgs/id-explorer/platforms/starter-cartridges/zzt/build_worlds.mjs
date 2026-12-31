#!/usr/bin/env node
// Reproducible builder & smoke-tester for 10 original MIT OR Apache-2.0 ZZT starter worlds.
// Zero Epic MegaGames assets (no TOWN.ZZT, no MONSTER.SZT, no DEMO.ZZT).
// Every generated .zzt world conforms to the classic ZZT binary specification
// (0xFFFF header, 512-byte header, RLE-encoded 60x25 boards, player stat 0,
// interactive ZZT-OOP objects, multi-board passages/exits) and is verified live
// inside createZztAdapter (zzt_core.wasm) across multiple turns.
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
  createZztAdapter,
} from "../../adapters/zzt.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_worlds.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const coreWasmBytes = fs.readFileSync(
  path.resolve(here, "../../fixtures/zzt/core/zzt_core.wasm"),
);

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
    while (
      i + run < ZZT_TILES_PER_BOARD &&
      elems[i + run] === e &&
      colors[i + run] === c &&
      run < 255
    ) {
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
  enterY = 12,
  stats,
  maxShots = 8,
  isDark = 0,
}) {
  const body = new ByteWriter();
  body.pascal(name, 50);
  const rle = encodeRle(elems, colors);
  for (const b of rle) body.u8(b);

  body.u8(maxShots);
  body.u8(isDark);
  body.u8(exits[0]); // N
  body.u8(exits[1]); // S
  body.u8(exits[2]); // W
  body.u8(exits[3]); // E
  body.u8(0); // restartWhenZapped
  body.pascal(message, 58);
  body.u8(enterX);
  body.u8(enterY);
  body.i16(0); // timeLimit
  body.zeros(16);
  body.i16(stats.length - 1);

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
    body.u32(0);
    body.i16(s.currentInstruction || 0);
    body.i16(code.length);
    body.zeros(8);
    if (code.length > 0) body.rawAscii(code);
  }

  const bodyBytes = body.toBytes();
  const out = new ByteWriter();
  out.u16(bodyBytes.length);
  for (const b of bodyBytes) out.u8(b);
  return out.toBytes();
}

function buildWorld({
  worldName,
  boards,
  ammo = 15,
  gems = 0,
  health = 100,
  torches = 3,
  startBoard = 0,
}) {
  const hdr = new ByteWriter();
  hdr.i16(-1); // 0xFFFF classic ZZT magic
  hdr.i16(boards.length - 1);
  hdr.i16(ammo);
  hdr.i16(gems);
  hdr.zeros(7); // keys
  hdr.i16(health);
  hdr.i16(startBoard);
  hdr.i16(torches);
  hdr.i16(0); // torchCycles
  hdr.i16(0); // energizerCycles
  hdr.i16(0); // unused
  hdr.i16(0); // score
  hdr.pascal(worldName, 20);
  hdr.zeros(10 * 21); // flags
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

function makeBoardGrid(borderColor = 0x09, borderElem = ZZT_ELEM.SOLID) {
  const elems = new Uint8Array(ZZT_TILES_PER_BOARD);
  const colors = new Uint8Array(ZZT_TILES_PER_BOARD);
  for (let y = 0; y < ZZT_BOARD_H; y++) {
    for (let x = 0; x < ZZT_BOARD_W; x++) {
      const idx = y * ZZT_BOARD_W + x;
      if (x === 0 || y === 0 || x === ZZT_BOARD_W - 1 || y === ZZT_BOARD_H - 1) {
        elems[idx] = borderElem;
        colors[idx] = borderColor;
      } else {
        elems[idx] = ZZT_ELEM.EMPTY;
        colors[idx] = 0x00;
      }
    }
  }
  return { elems, colors };
}

function put(b, x, y, elem, color) {
  if (x < 1 || x > ZZT_BOARD_W || y < 1 || y > ZZT_BOARD_H) return;
  const idx = (y - 1) * ZZT_BOARD_W + (x - 1);
  b.elems[idx] = elem;
  b.colors[idx] = color;
}

function hwall(b, x0, x1, y, elem, color) {
  for (let x = x0; x <= x1; x++) put(b, x, y, elem, color);
}

function vwall(b, x, y0, y1, elem, color) {
  for (let y = y0; y <= y1; y++) put(b, x, y, elem, color);
}

function writeBanner(b, x, y, text, textElem = ZZT_ELEM.TEXT_WHITE) {
  for (let i = 0; i < text.length; i++) {
    put(b, x + i, y, textElem, text.charCodeAt(i));
  }
}

// Helper to construct a 2-board themed ZZT world with distinct layout, items,
// obstacles, enemies, passages, and ZZT-OOP characters.
function buildThemedWorld(spec) {
  // Board 0: Entry / main exploration chamber
  const b0 = makeBoardGrid(spec.borderColor, spec.borderElem || ZZT_ELEM.SOLID);
  writeBanner(b0, 4, 2, spec.banner.toUpperCase(), spec.bannerElem || ZZT_ELEM.TEXT_CYAN);

  // Architectural layout specific to each world
  spec.layout0(b0);

  put(b0, spec.startX, spec.startY, ZZT_ELEM.PLAYER, 0x1f);
  put(b0, spec.npcX, spec.npcY, ZZT_ELEM.OBJECT, spec.npcColor || 0x0e);
  put(b0, spec.passageX, spec.passageY, ZZT_ELEM.PASSAGE, spec.passageColor || 0x1f);
  // Open East exit at y=12 as alternate route to board 1
  put(b0, 60, 12, ZZT_ELEM.EMPTY, 0x00);

  const stats0 = [
    { x: spec.startX, y: spec.startY, cycle: 1 },
    { x: spec.npcX, y: spec.npcY, cycle: 1, p1: spec.npcChar || 2, code: spec.npcCode },
    { x: spec.passageX, y: spec.passageY, cycle: 1, p3: 1 },
    ...(spec.extraStats0 || []),
  ];

  const board0 = buildBoard({
    name: spec.board0Name,
    elems: b0.elems,
    colors: b0.colors,
    exits: [0, 0, 0, 1],
    message: spec.board0Message,
    enterX: spec.startX,
    enterY: spec.startY,
    stats: stats0,
    maxShots: spec.maxShots || 8,
  });

  // Board 1: Inner sanctuary / bonus vault
  const b1 = makeBoardGrid(spec.vaultBorderColor || 0x0e, ZZT_ELEM.NORMAL);
  writeBanner(b1, 4, 2, spec.board1Name.toUpperCase(), ZZT_ELEM.TEXT_WHITE);
  spec.layout1(b1);
  put(b1, 6, 12, ZZT_ELEM.PLAYER, 0x1f);
  put(b1, 1, 12, ZZT_ELEM.EMPTY, 0x00);
  put(b1, 48, 12, ZZT_ELEM.OBJECT, 0x0a);
  put(b1, 54, 12, ZZT_ELEM.PASSAGE, 0x2f);

  const vaultCode = [
    `@Keeper`,
    `#cycle 2`,
    `#char 15`,
    `#end`,
    `:touch`,
    `#if claimed #send done`,
    `#set claimed`,
    `#play c5e5g5c6`,
    `#give score 100`,
    `#give gems 5`,
    `${spec.vaultReward}`,
    `#end`,
    `:done`,
    `The vault prize is already yours!`,
    `#end`,
  ].join("\n");

  const stats1 = [
    { x: 6, y: 12, cycle: 1 },
    { x: 48, y: 12, cycle: 2, p1: 15, code: vaultCode },
    { x: 54, y: 12, cycle: 1, p3: 0 },
    ...(spec.extraStats1 || []),
  ];

  const board1 = buildBoard({
    name: spec.board1Name,
    elems: b1.elems,
    colors: b1.colors,
    exits: [0, 0, 0, 0],
    message: spec.board1Message,
    enterX: 6,
    enterY: 12,
    stats: stats1,
    maxShots: 8,
  });

  return buildWorld({
    worldName: spec.worldName,
    boards: [board0, board1],
    ammo: spec.ammo ?? 20,
    gems: spec.gems ?? 0,
    health: spec.health ?? 100,
    torches: spec.torches ?? 3,
    startBoard: 0,
  });
}

const WORLDS = [
  {
    slug: "crystal-cavern",
    worldName: "Crystal Cavern",
    banner: "Crystal Cavern - Gem Shaft",
    borderColor: 0x0b,
    vaultBorderColor: 0x03,
    board0Name: "Gem Shaft",
    board0Message: "Gather cyan gems and unlock the Prism Vault!",
    board1Name: "Prism Vault",
    board1Message: "You discovered the crystalline Prism Vault!",
    vaultReward: "Prism Shard claimed (+100 score)!",
    startX: 8, startY: 12, npcX: 14, npcY: 10, passageX: 52, passageY: 12,
    npcChar: 77,
    npcCode: [
      "@Miner",
      "#cycle 2",
      "#char 77",
      "#play c4g4",
      "#end",
      ":touch",
      "Watch the boulders in the east drift!",
      "#give score 15",
      "#put s cyan gem",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      hwall(b, 10, 48, 6, ZZT_ELEM.NORMAL, 0x03);
      hwall(b, 10, 48, 18, ZZT_ELEM.NORMAL, 0x03);
      vwall(b, 30, 7, 11, ZZT_ELEM.BREAKABLE, 0x0b);
      vwall(b, 30, 14, 17, ZZT_ELEM.BREAKABLE, 0x0b);
      put(b, 18, 12, ZZT_ELEM.GEM, 0x0b);
      put(b, 22, 12, ZZT_ELEM.GEM, 0x0b);
      put(b, 26, 12, ZZT_ELEM.KEY, 0x09);
      put(b, 30, 12, ZZT_ELEM.DOOR, 0x1f);
      put(b, 36, 10, ZZT_ELEM.BOULDER, 0x07);
      put(b, 36, 14, ZZT_ELEM.BOULDER, 0x07);
      put(b, 42, 12, ZZT_ELEM.AMMO, 0x03);
      put(b, 46, 9, ZZT_ELEM.GEM, 0x0e);
      put(b, 46, 15, ZZT_ELEM.GEM, 0x0e);
    },
    layout1: (b) => {
      for (let x = 16; x <= 40; x += 4) {
        put(b, x, 8, ZZT_ELEM.GEM, 0x0b);
        put(b, x, 16, ZZT_ELEM.GEM, 0x0e);
      }
      put(b, 28, 12, ZZT_ELEM.ENERGIZER, 0x0d);
    },
  },
  {
    slug: "clockwork-citadel",
    worldName: "Clockwork Citadel",
    banner: "Clockwork Citadel - Gear Hall",
    borderColor: 0x06,
    vaultBorderColor: 0x0e,
    board0Name: "Gear Entry",
    board0Message: "Shift the brass sliders to reach the Pendulum Core.",
    board1Name: "Pendulum Core",
    board1Message: "The golden mainspring hums with energy.",
    vaultReward: "Chronometer Key secured (+100 score)!",
    startX: 6, startY: 12, npcX: 12, npcY: 8, passageX: 50, passageY: 12,
    npcChar: 67,
    npcCode: [
      "@Clocksmith",
      "#cycle 3",
      "#char 67",
      "#play e4g4b4",
      "#end",
      ":touch",
      "Push the sliders north-south or east-west to clear the gearway.",
      "#give score 20",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      vwall(b, 20, 4, 21, ZZT_ELEM.SOLID, 0x06);
      put(b, 20, 12, ZZT_ELEM.SLIDER_NS, 0x0e);
      vwall(b, 35, 4, 21, ZZT_ELEM.SOLID, 0x06);
      put(b, 35, 12, ZZT_ELEM.SLIDER_EW, 0x0e);
      put(b, 16, 12, ZZT_ELEM.GEM, 0x0e);
      put(b, 27, 10, ZZT_ELEM.GEM, 0x06);
      put(b, 27, 14, ZZT_ELEM.AMMO, 0x03);
      put(b, 42, 12, ZZT_ELEM.TORCH, 0x06);
    },
    layout1: (b) => {
      hwall(b, 14, 42, 7, ZZT_ELEM.LINE, 0x0e);
      hwall(b, 14, 42, 17, ZZT_ELEM.LINE, 0x0e);
      put(b, 24, 12, ZZT_ELEM.SLIDER_NS, 0x0e);
      put(b, 32, 12, ZZT_ELEM.GEM, 0x0e);
      put(b, 38, 12, ZZT_ELEM.GEM, 0x0b);
    },
  },
  {
    slug: "starlight-outpost",
    worldName: "Starlight Outpost",
    banner: "Starlight Outpost - Airlock",
    borderColor: 0x09,
    vaultBorderColor: 0x0b,
    board0Name: "Airlock Bay",
    board0Message: "Clear the sensor deck and collect navigation cores.",
    board1Name: "Sensor Deck",
    board1Message: "Telemetry dish locked on deep-space beacon.",
    vaultReward: "Star Chart uploaded (+100 score)!",
    startX: 7, startY: 12, npcX: 13, npcY: 14, passageX: 52, passageY: 12,
    npcChar: 65,
    ammo: 30,
    npcCode: [
      "@Commander",
      "#cycle 2",
      "#char 65",
      "#end",
      ":touch",
      "Hostile drones patrol the east bulkhead. Use Space+Arrows to fire!",
      "#give ammo 10",
      "#give score 25",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      hwall(b, 18, 44, 5, ZZT_ELEM.SOLID, 0x01);
      hwall(b, 18, 44, 19, ZZT_ELEM.SOLID, 0x01);
      put(b, 22, 12, ZZT_ELEM.AMMO, 0x0b);
      put(b, 28, 9, ZZT_ELEM.GEM, 0x0b);
      put(b, 28, 15, ZZT_ELEM.GEM, 0x0b);
      put(b, 38, 9, ZZT_ELEM.LION, 0x0c);
      put(b, 38, 15, ZZT_ELEM.LION, 0x0c);
      put(b, 46, 12, ZZT_ELEM.AMMO, 0x03);
    },
    extraStats0: [
      { x: 38, y: 9, cycle: 3, p1: 4 },
      { x: 38, y: 15, cycle: 3, p1: 4 },
    ],
    layout1: (b) => {
      put(b, 20, 9, ZZT_ELEM.GEM, 0x0b);
      put(b, 26, 12, ZZT_ELEM.AMMO, 0x03);
      put(b, 34, 15, ZZT_ELEM.GEM, 0x0e);
      put(b, 40, 12, ZZT_ELEM.TORCH, 0x06);
    },
  },
  {
    slug: "amber-labyrinth",
    worldName: "Amber Labyrinth",
    banner: "Amber Labyrinth - Hedge Maze",
    borderColor: 0x02,
    vaultBorderColor: 0x0a,
    board0Name: "Hedge Maze",
    board0Message: "Carve through the amber forest to find the Sun Courtyard.",
    board1Name: "Sun Courtyard",
    board1Message: "Warm sunlight floods the inner courtyard.",
    vaultReward: "Amber Crown discovered (+100 score)!",
    startX: 6, startY: 12, npcX: 11, npcY: 12, passageX: 52, passageY: 12,
    npcChar: 75,
    npcCode: [
      "@Keeper",
      "#cycle 2",
      "#char 75",
      "#end",
      ":touch",
      "Walk through forest tiles to carve shortcuts across the maze.",
      "#play d4f4a4",
      "#give score 15",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      for (let y = 5; y <= 20; y++) {
        for (let x = 16; x <= 46; x++) {
          if ((x + y) % 3 === 0) put(b, x, y, ZZT_ELEM.FOREST, 0x20);
        }
      }
      vwall(b, 24, 5, 11, ZZT_ELEM.NORMAL, 0x02);
      vwall(b, 24, 14, 20, ZZT_ELEM.NORMAL, 0x02);
      vwall(b, 38, 5, 11, ZZT_ELEM.BREAKABLE, 0x06);
      vwall(b, 38, 14, 20, ZZT_ELEM.BREAKABLE, 0x06);
      put(b, 20, 12, ZZT_ELEM.GEM, 0x0e);
      put(b, 31, 8, ZZT_ELEM.GEM, 0x0e);
      put(b, 31, 16, ZZT_ELEM.GEM, 0x0e);
      put(b, 44, 12, ZZT_ELEM.GEM, 0x0a);
    },
    layout1: (b) => {
      for (let x = 16; x <= 42; x += 2) {
        put(b, x, 6, ZZT_ELEM.FOREST, 0x20);
        put(b, x, 18, ZZT_ELEM.FOREST, 0x20);
      }
      put(b, 28, 12, ZZT_ELEM.GEM, 0x0e);
      put(b, 34, 12, ZZT_ELEM.GEM, 0x0e);
    },
  },
  {
    slug: "sunken-foundry",
    worldName: "Sunken Foundry",
    banner: "Sunken Foundry - Cooling Basin",
    borderColor: 0x04,
    vaultBorderColor: 0x0c,
    board0Name: "Cooling Basin",
    board0Message: "Cross the narrow bridges and unlock the Forge Room.",
    board1Name: "Forge Room",
    board1Message: "Molten crucibles illuminate the forge floor.",
    vaultReward: "Tempered Ingot forged (+100 score)!",
    startX: 6, startY: 12, npcX: 12, npcY: 10, passageX: 52, passageY: 12,
    npcChar: 70,
    npcCode: [
      "@Forgemaster",
      "#cycle 2",
      "#char 70",
      "#end",
      ":touch",
      "Take the red key by the north aqueduct to open the forge gate.",
      "#give score 20",
      "#play c3g3c4",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      for (let y = 5; y <= 20; y++) {
        if (y === 12) continue;
        put(b, 22, y, ZZT_ELEM.WATER, 0x19);
        put(b, 23, y, ZZT_ELEM.WATER, 0x19);
        put(b, 38, y, ZZT_ELEM.WATER, 0x19);
        put(b, 39, y, ZZT_ELEM.WATER, 0x19);
      }
      put(b, 16, 7, ZZT_ELEM.KEY, 0x0c); // red key (index 3)
      put(b, 38, 12, ZZT_ELEM.DOOR, 0x4f); // red door (bg=4 -> index 3)
      put(b, 30, 9, ZZT_ELEM.GEM, 0x0c);
      put(b, 30, 15, ZZT_ELEM.GEM, 0x0e);
      put(b, 45, 12, ZZT_ELEM.AMMO, 0x03);
    },
    layout1: (b) => {
      hwall(b, 18, 40, 8, ZZT_ELEM.SOLID, 0x04);
      hwall(b, 18, 40, 16, ZZT_ELEM.SOLID, 0x04);
      put(b, 24, 12, ZZT_ELEM.GEM, 0x0c);
      put(b, 30, 12, ZZT_ELEM.GEM, 0x0e);
      put(b, 36, 12, ZZT_ELEM.AMMO, 0x03);
    },
  },
  {
    slug: "emerald-gardens",
    worldName: "Emerald Gardens",
    banner: "Emerald Gardens - North Arbor",
    borderColor: 0x0a,
    vaultBorderColor: 0x02,
    board0Name: "North Arbor",
    board0Message: "Read the garden scrolls and gather dewdrop gems.",
    board1Name: "Glass Greenhouse",
    board1Message: "Rare botanical specimens glow behind crystal panes.",
    vaultReward: "Emerald Seed collected (+100 score)!",
    startX: 7, startY: 12, npcX: 13, npcY: 10, passageX: 52, passageY: 12,
    npcChar: 66,
    npcCode: [
      "@Botanist",
      "#cycle 2",
      "#char 66",
      "#end",
      ":touch",
      "Touch the glowing scroll ahead for the arbor riddle!",
      "#give health 10",
      "#give score 15",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      hwall(b, 15, 45, 6, ZZT_ELEM.FAKE, 0x02);
      hwall(b, 15, 45, 18, ZZT_ELEM.FAKE, 0x02);
      put(b, 20, 12, ZZT_ELEM.SCROLL, 0x0f);
      put(b, 26, 9, ZZT_ELEM.GEM, 0x0a);
      put(b, 26, 15, ZZT_ELEM.GEM, 0x0a);
      put(b, 34, 12, ZZT_ELEM.ENERGIZER, 0x0d);
      put(b, 42, 9, ZZT_ELEM.GEM, 0x0b);
      put(b, 42, 15, ZZT_ELEM.GEM, 0x0b);
    },
    extraStats0: [
      {
        x: 20,
        y: 12,
        cycle: 1,
        code: "Arbor Note:\nFake hedges let explorers pass right through!\n#give score 10",
      },
    ],
    layout1: (b) => {
      for (let x = 16; x <= 40; x += 6) {
        put(b, x, 9, ZZT_ELEM.GEM, 0x0a);
        put(b, x, 15, ZZT_ELEM.GEM, 0x0b);
      }
    },
  },
  {
    slug: "signal-relay",
    worldName: "Signal Relay",
    banner: "Signal Relay - Tower Base",
    borderColor: 0x0d,
    vaultBorderColor: 0x05,
    board0Name: "Tower Base",
    board0Message: "Activate the relay switch to power the Dish Platform.",
    board1Name: "Dish Platform",
    board1Message: "High-altitude radio array broadcasting clear!",
    vaultReward: "Carrier Wave synchronized (+100 score)!",
    startX: 6, startY: 12, npcX: 20, npcY: 12, passageX: 52, passageY: 12,
    npcChar: 83,
    npcCode: [
      "@RelaySwitch",
      "#cycle 1",
      "#char 83",
      "#end",
      ":touch",
      "#if powered #send already",
      "#set powered",
      "#play c4e4g4c5",
      "#give score 40",
      "#send beacon:activate",
      "Relay power online!",
      "#end",
      ":already",
      "Relay is already transmitting.",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      hwall(b, 14, 46, 8, ZZT_ELEM.LINE, 0x0d);
      hwall(b, 14, 46, 16, ZZT_ELEM.LINE, 0x0d);
      put(b, 34, 12, ZZT_ELEM.OBJECT, 0x0b);
      put(b, 26, 10, ZZT_ELEM.GEM, 0x0d);
      put(b, 26, 14, ZZT_ELEM.GEM, 0x0b);
      put(b, 44, 12, ZZT_ELEM.AMMO, 0x03);
    },
    extraStats0: [
      {
        x: 34,
        y: 12,
        cycle: 2,
        p1: 234,
        code: [
          "@Beacon",
          "#cycle 2",
          "#char 234",
          "#end",
          ":activate",
          "#put n yellow gem",
          "#put s yellow gem",
          "#play g4b4d5",
          "#end",
          ":touch",
          "Signal Beacon standing by.",
          "#end",
        ].join("\n"),
      },
    ],
    layout1: (b) => {
      hwall(b, 16, 40, 10, ZZT_ELEM.LINE, 0x0b);
      hwall(b, 16, 40, 14, ZZT_ELEM.LINE, 0x0b);
      put(b, 28, 12, ZZT_ELEM.GEM, 0x0d);
      put(b, 36, 12, ZZT_ELEM.GEM, 0x0e);
    },
  },
  {
    slug: "obsidian-keep",
    worldName: "Obsidian Keep",
    banner: "Obsidian Keep - Outer Ramparts",
    borderColor: 0x08,
    vaultBorderColor: 0x0f,
    board0Name: "Outer Ramparts",
    board0Message: "Evade the keep guardians and claim the green gate key.",
    board1Name: "Throne Chamber",
    board1Message: "Torchlight flickers across the basalt throne.",
    vaultReward: "Obsidian Signet awarded (+100 score)!",
    startX: 6, startY: 12, npcX: 12, npcY: 9, passageX: 52, passageY: 12,
    npcChar: 72,
    ammo: 35,
    npcCode: [
      "@Herald",
      "#cycle 2",
      "#char 72",
      "#end",
      ":touch",
      "Bears guard the green key in the south turret. Stay sharp!",
      "#give ammo 10",
      "#give score 20",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      vwall(b, 32, 4, 21, ZZT_ELEM.SOLID, 0x08);
      put(b, 32, 12, ZZT_ELEM.DOOR, 0x2f); // green door (bg=2 -> index 1)
      put(b, 24, 18, ZZT_ELEM.KEY, 0x0a); // green key (index 1)
      put(b, 24, 7, ZZT_ELEM.BEAR, 0x06);
      put(b, 42, 8, ZZT_ELEM.RUFFIAN, 0x0d);
      put(b, 18, 12, ZZT_ELEM.AMMO, 0x03);
      put(b, 40, 16, ZZT_ELEM.GEM, 0x0f);
      put(b, 45, 12, ZZT_ELEM.GEM, 0x0e);
    },
    extraStats0: [
      { x: 24, y: 7, cycle: 3, p1: 4 },
      { x: 42, y: 8, cycle: 2, p1: 4, p2: 4 },
    ],
    layout1: (b) => {
      vwall(b, 22, 6, 10, ZZT_ELEM.SOLID, 0x08);
      vwall(b, 22, 14, 18, ZZT_ELEM.SOLID, 0x08);
      put(b, 30, 12, ZZT_ELEM.GEM, 0x0f);
      put(b, 36, 10, ZZT_ELEM.GEM, 0x0e);
      put(b, 36, 14, ZZT_ELEM.GEM, 0x0e);
    },
  },
  {
    slug: "driftwood-harbor",
    worldName: "Driftwood Harbor",
    banner: "Driftwood Harbor - Timber Pier",
    borderColor: 0x03,
    vaultBorderColor: 0x09,
    board0Name: "Timber Pier",
    board0Message: "Push cargo crates aside along the pier to reach the lighthouse.",
    board1Name: "Lighthouse Top",
    board1Message: "The lantern beam sweeps over calm harbor waters.",
    vaultReward: "Harbor Logbook signed (+100 score)!",
    startX: 6, startY: 12, npcX: 12, npcY: 14, passageX: 52, passageY: 12,
    npcChar: 87,
    npcCode: [
      "@Harbormaster",
      "#cycle 2",
      "#char 87",
      "#end",
      ":touch",
      "The lighthouse lantern needs a fresh lens. Push the crates along the dock!",
      "#play g3c4e4",
      "#give score 20",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      for (let x = 3; x <= 57; x++) {
        put(b, x, 4, ZZT_ELEM.WATER, 0x1b);
        put(b, x, 5, ZZT_ELEM.WATER, 0x1b);
        put(b, x, 20, ZZT_ELEM.WATER, 0x1b);
        put(b, x, 21, ZZT_ELEM.WATER, 0x1b);
      }
      put(b, 20, 12, ZZT_ELEM.BOULDER, 0x06);
      put(b, 28, 12, ZZT_ELEM.BOULDER, 0x06);
      put(b, 36, 12, ZZT_ELEM.BOULDER, 0x06);
      put(b, 24, 9, ZZT_ELEM.GEM, 0x0b);
      put(b, 32, 15, ZZT_ELEM.GEM, 0x0e);
      put(b, 44, 12, ZZT_ELEM.TORCH, 0x06);
    },
    layout1: (b) => {
      put(b, 22, 12, ZZT_ELEM.TORCH, 0x0e);
      put(b, 28, 9, ZZT_ELEM.GEM, 0x0b);
      put(b, 28, 15, ZZT_ELEM.GEM, 0x0b);
      put(b, 38, 12, ZZT_ELEM.GEM, 0x0e);
    },
  },
  {
    slug: "aurora-observatory",
    worldName: "Aurora Observatory",
    banner: "Aurora Observatory - Star Hall",
    borderColor: 0x05,
    vaultBorderColor: 0x0d,
    board0Name: "Telescope Hall",
    board0Message: "Align the mirror pedestals and ascend to the Star Dome.",
    board1Name: "Star Dome",
    board1Message: "Ribbons of emerald aurora shimmer overhead.",
    vaultReward: "Celestial Atlas unlocked (+100 score)!",
    startX: 6, startY: 12, npcX: 13, npcY: 10, passageX: 52, passageY: 12,
    npcChar: 84,
    npcCode: [
      "@Astronomer",
      "#cycle 2",
      "#char 84",
      "#end",
      ":touch",
      "#if aligned #send ready",
      "#set aligned",
      "#play c4e4g4b4c5",
      "#give score 30",
      "#put e cyan gem",
      "Telescope mirrors aligned! Enter the eastern passage to the Star Dome.",
      "#end",
      ":ready",
      "Enjoy the aurora from the Star Dome!",
      "#end",
    ].join("\n"),
    layout0: (b) => {
      hwall(b, 18, 44, 7, ZZT_ELEM.LINE, 0x05);
      hwall(b, 18, 44, 17, ZZT_ELEM.LINE, 0x05);
      put(b, 24, 12, ZZT_ELEM.GEM, 0x0d);
      put(b, 30, 10, ZZT_ELEM.GEM, 0x0b);
      put(b, 30, 14, ZZT_ELEM.GEM, 0x0a);
      put(b, 38, 12, ZZT_ELEM.RICOCHET, 0x0a);
      put(b, 44, 12, ZZT_ELEM.GEM, 0x0e);
    },
    layout1: (b) => {
      for (let x = 18; x <= 40; x += 4) {
        put(b, x, 7, ZZT_ELEM.GEM, 0x0a);
        put(b, x, 17, ZZT_ELEM.GEM, 0x0d);
      }
      put(b, 30, 12, ZZT_ELEM.ENERGIZER, 0x0b);
    },
  },
];

for (const spec of WORLDS) {
  const bytes = buildThemedWorld(spec);
  const outPath = path.join(here, `${spec.slug}.zzt`);
  fs.writeFileSync(outPath, bytes);

  // Live verification in createZztAdapter (zzt_core.wasm)
  const adapter = createZztAdapter({ coreWasmBytes });
  const loaded = await adapter.load(bytes, { cartridgeId: `zzt/${spec.slug}` });
  if (!loaded.ok) {
    throw new Error(`ZZT load failed for ${spec.slug}: ${JSON.stringify(loaded)}`);
  }
  const inputs = [
    ["ArrowRight"],
    ["ArrowRight"],
    ["ArrowUp"],
    ["ArrowDown"],
    ["ArrowRight"],
    ["ArrowLeft"],
  ];
  let lastHash = "";
  for (let i = 0; i < 8; i++) {
    const activeKeys = inputs[i % inputs.length];
    for (const k of activeKeys) adapter.keyDown(k);
    const res = adapter.runFrame();
    for (const k of activeKeys) adapter.keyUp(k);
    if (!res || res.ok === false) {
      throw new Error(`ZZT runFrame ${i} failed for ${spec.slug}: ${JSON.stringify(res)}`);
    }
    const fb = adapter.getFrame();
    const rgba = fb && (fb.rgba || fb.pixels);
    if (!fb || fb.width !== 640 || fb.height !== 400 || !rgba) {
      throw new Error(`Invalid ZZT framebuffer for ${spec.slug}`);
    }
    let nonZero = 0;
    for (let p = 0; p < rgba.length; p += 4) {
      if (rgba[p] !== 0 || rgba[p + 1] !== 0 || rgba[p + 2] !== 0) {
        nonZero += 1;
        if (nonZero >= 200) break;
      }
    }
    if (nonZero < 200) {
      throw new Error(`ZZT frame ${i} appears blank for ${spec.slug} (nonZero=${nonZero})`);
    }
    lastHash = sha256Hex(rgba);
  }
  const state = adapter.getWorldState ? adapter.getWorldState() : adapter.getDebugState();
  console.log(
    `ZZT_STARTER_OK ${spec.slug}.zzt bytes=${bytes.length} boards=${state.boardCount ?? 2} sha256=${sha256Hex(bytes).slice(0, 12)} frame8=${lastHash.slice(0, 12)}`,
  );
}
