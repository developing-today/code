// Clean-room bounded ZZT-OOP world engine adapter (Contract #3, Epic #31813, #31706).
//
// Implements:
// - Classic .ZZT binary world parser with strict 512-byte header & anti-RLE-bomb checks
// - Bounded 60x25 board simulation with player movement, board exits, keys/doors,
//   gems/ammo/torches, passages, walls, water, boulders, sliders, and HUD sidebar
// - Clean-room ZZT-OOP interpreter with per-tick fuel and #send recursion guards
// - Dual rendering:
//     1. getFrame()      -> 640x400 RGBA (80x25 cells of 8x16, 16-color CGA/EGA palette)
//     2. getTextScreen() -> 80x25 line-mode printable text screen
// - Zero DOS binaries, zero RES/DEMO.ZZT, zero ambient FS/net/DOM/eval/wall-clock.
//
// Behavioral reference: asiekierka/reconstruction-of-zzt (MIT; strictly excludes
// TOOLS/LZEXE.EXE, TOOLS/LZEXE.DOC, BUILD.BAT, and RES/DEMO.ZZT).

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const ZZT_BOARD_W = 60;
export const ZZT_BOARD_H = 25;
export const ZZT_TILES_PER_BOARD = ZZT_BOARD_W * ZZT_BOARD_H; // 1500
export const ZZT_SCREEN_COLS = 80;
export const ZZT_SCREEN_ROWS = 25;
export const ZZT_CELL_W = 8;
export const ZZT_CELL_H = 16;
export const ZZT_WIDTH = ZZT_SCREEN_COLS * ZZT_CELL_W; // 640
export const ZZT_HEIGHT = ZZT_SCREEN_ROWS * ZZT_CELL_H; // 400
export const ZZT_HEADER_SIZE = 512;
export const ZZT_MAX_ROM_BYTES = 524_288; // 512 KiB
export const ZZT_MAX_BOARDS = 100;
export const ZZT_MAX_STATS = 151;
export const ZZT_MAX_CODE_BYTES = 32_768;
export const ZZT_MAX_FLAGS = 64;
export const ZZT_DEFAULT_FUEL_PER_TURN = 10_000;
const MAX_AUDIO_EVENTS = 256;
const MAX_SEND_DEPTH = 16;
const MAX_BOARDS_JSON_LEN = 2_000_000;
const MAX_BOARD_B64_LEN = 4_096;
const MAX_STAT_VALUE = 32_767;
const MAX_ERROR_CODE_LEN = 64;
const MAX_JSON_CHECK_DEPTH = 32;
const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const BUDGET_MS = 1000 / 18;

export const ZZT_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "zzt",
  profileId: "zzt-classic-v1",
  displayName: "ZZT-OOP world engine (clean-room classic)",
  runtimeId: "zzt-oop-cleanroom",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "ZZT",
    tier: "clean-room-subset",
    guestFormat: "Classic ZZT world file (.zzt)",
    scope:
      "Clean-room classic ZZT board parser and bounded ZZT-OOP interpreter (60x25 boards, dual 640x400 CGA16 framebuffer and 80x25 text screen, muted-metadata audio, no DOS binaries). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/zzt.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/zzt.mjs",
  status: "experimental",
  extensions: [".zzt"],
  limits: {
    maxRomBytes: ZZT_MAX_ROM_BYTES,
    maxMemoryBytes: ZZT_MAX_ROM_BYTES,
    maxFuelPerFrame: ZZT_DEFAULT_FUEL_PER_TURN,
    targetHz: 18,
    width: ZZT_WIDTH,
    height: ZZT_HEIGHT,
  },
  capabilities: {
    display: "tile-text",
    displayFormat: "80x25-cga16-dual",
    input: ["keyboard"],
    stepMode: "turn",
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/asiekierka/reconstruction-of-zzt",
    revision: "ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
    noticesPath: "pkgs/id-explorer/platforms/notices/zzt.json",
  },
  cabinetRoute: "/try/system/zzt/",
});

export const ZZT_ELEM = Object.freeze({
  EMPTY: 0,
  BOARD_EDGE: 1,
  MESSENGER: 2,
  MONITOR: 3,
  PLAYER: 4,
  AMMO: 5,
  TORCH: 6,
  GEM: 7,
  KEY: 8,
  DOOR: 9,
  SCROLL: 10,
  PASSAGE: 11,
  DUPLICATOR: 12,
  BOMB: 13,
  ENERGIZER: 14,
  STAR: 15,
  CLOCKWISE: 16,
  COUNTER: 17,
  BULLET: 18,
  WATER: 19,
  FOREST: 20,
  SOLID: 21,
  NORMAL: 22,
  BREAKABLE: 23,
  BOULDER: 24,
  SLIDER_NS: 25,
  SLIDER_EW: 26,
  FAKE: 27,
  INVISIBLE: 28,
  BLINK_WALL: 29,
  TRANSPORTER: 30,
  LINE: 31,
  RICOCHET: 32,
  BLINK_RAY_EW: 33,
  BEAR: 34,
  RUFFIAN: 35,
  OBJECT: 36,
  SLIME: 37,
  SHARK: 38,
  SPINNING_GUN: 39,
  PUSHER: 40,
  LION: 41,
  TIGER: 42,
  BLINK_RAY_NS: 43,
  CENTIPEDE_HEAD: 44,
  CENTIPEDE_SEGMENT: 45,
  TEXT_BLUE: 47,
  TEXT_GREEN: 48,
  TEXT_CYAN: 49,
  TEXT_RED: 50,
  TEXT_PURPLE: 51,
  TEXT_BROWN: 52,
  TEXT_WHITE: 53,
});

const ELEM_BY_NAME = Object.freeze(Object.assign(Object.create(null), {
  empty: ZZT_ELEM.EMPTY,
  boardedge: ZZT_ELEM.BOARD_EDGE,
  player: ZZT_ELEM.PLAYER,
  ammo: ZZT_ELEM.AMMO,
  torch: ZZT_ELEM.TORCH,
  gem: ZZT_ELEM.GEM,
  key: ZZT_ELEM.KEY,
  door: ZZT_ELEM.DOOR,
  scroll: ZZT_ELEM.SCROLL,
  passage: ZZT_ELEM.PASSAGE,
  bomb: ZZT_ELEM.BOMB,
  energizer: ZZT_ELEM.ENERGIZER,
  bullet: ZZT_ELEM.BULLET,
  water: ZZT_ELEM.WATER,
  forest: ZZT_ELEM.FOREST,
  solid: ZZT_ELEM.SOLID,
  normal: ZZT_ELEM.NORMAL,
  breakable: ZZT_ELEM.BREAKABLE,
  boulder: ZZT_ELEM.BOULDER,
  sliderns: ZZT_ELEM.SLIDER_NS,
  sliderew: ZZT_ELEM.SLIDER_EW,
  fake: ZZT_ELEM.FAKE,
  invisible: ZZT_ELEM.INVISIBLE,
  line: ZZT_ELEM.LINE,
  ricochet: ZZT_ELEM.RICOCHET,
  object: ZZT_ELEM.OBJECT,
  bear: ZZT_ELEM.BEAR,
  ruffian: ZZT_ELEM.RUFFIAN,
  lion: ZZT_ELEM.LION,
  tiger: ZZT_ELEM.TIGER,
  shark: ZZT_ELEM.SHARK,
  slime: ZZT_ELEM.SLIME,
  pusher: ZZT_ELEM.PUSHER,
}));

const COLOR_BY_NAME = Object.freeze(Object.assign(Object.create(null), {
  blue: 9,
  green: 10,
  cyan: 11,
  red: 12,
  purple: 13,
  yellow: 14,
  white: 15,
}));

// Authentic 16-color CGA/EGA palette (RGB).
const CGA_PALETTE = Object.freeze([
  [0x00, 0x00, 0x00], // 0 black
  [0x00, 0x00, 0xaa], // 1 blue
  [0x00, 0xaa, 0x00], // 2 green
  [0x00, 0xaa, 0xaa], // 3 cyan
  [0xaa, 0x00, 0x00], // 4 red
  [0xaa, 0x00, 0xaa], // 5 magenta
  [0xaa, 0x55, 0x00], // 6 brown
  [0xaa, 0xaa, 0xaa], // 7 light gray
  [0x55, 0x55, 0x55], // 8 dark gray
  [0x55, 0x55, 0xff], // 9 light blue
  [0x55, 0xff, 0x55], // 10 light green
  [0x55, 0xff, 0xff], // 11 light cyan
  [0xff, 0x55, 0x55], // 12 light red
  [0xff, 0x55, 0xff], // 13 light magenta
  [0xff, 0xff, 0x55], // 14 yellow
  [0xff, 0xff, 0xff], // 15 white
]);

const ELEM_ASCII = Object.freeze({
  [ZZT_ELEM.EMPTY]: " ",
  [ZZT_ELEM.BOARD_EDGE]: " ",
  [ZZT_ELEM.PLAYER]: "@",
  [ZZT_ELEM.AMMO]: "a",
  [ZZT_ELEM.TORCH]: "t",
  [ZZT_ELEM.GEM]: "*",
  [ZZT_ELEM.KEY]: "k",
  [ZZT_ELEM.DOOR]: "D",
  [ZZT_ELEM.SCROLL]: "?",
  [ZZT_ELEM.PASSAGE]: "P",
  [ZZT_ELEM.BOMB]: "o",
  [ZZT_ELEM.ENERGIZER]: "E",
  [ZZT_ELEM.BULLET]: ".",
  [ZZT_ELEM.WATER]: "~",
  [ZZT_ELEM.FOREST]: "%",
  [ZZT_ELEM.SOLID]: "#",
  [ZZT_ELEM.NORMAL]: "=",
  [ZZT_ELEM.BREAKABLE]: ":",
  [ZZT_ELEM.BOULDER]: "O",
  [ZZT_ELEM.SLIDER_NS]: "|",
  [ZZT_ELEM.SLIDER_EW]: "-",
  [ZZT_ELEM.FAKE]: "=",
  [ZZT_ELEM.INVISIBLE]: " ",
  [ZZT_ELEM.LINE]: "+",
  [ZZT_ELEM.RICOCHET]: "*",
  [ZZT_ELEM.OBJECT]: "&",
  [ZZT_ELEM.BEAR]: "B",
  [ZZT_ELEM.RUFFIAN]: "R",
  [ZZT_ELEM.LION]: "L",
  [ZZT_ELEM.TIGER]: "T",
  [ZZT_ELEM.SHARK]: "^",
  [ZZT_ELEM.SLIME]: "*",
  [ZZT_ELEM.PUSHER]: "X",
});

// Clean-room 5x7 ASCII bitmap font (scaled cleanly into 8x16 cells).
const FONT_5X7 = Object.freeze({
  0x20: [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x21: [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
  0x22: [0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x23: [0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f],
  0x24: [0x04, 0x0f, 0x14, 0x0e, 0x05, 0x1e, 0x04],
  0x25: [0x1a, 0x15, 0x0a, 0x15, 0x0a, 0x15, 0x0b],
  0x26: [0x0e, 0x1b, 0x1f, 0x11, 0x1f, 0x0e, 0x04],
  0x27: [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x28: [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
  0x29: [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
  0x2a: [0x04, 0x0e, 0x1f, 0x1f, 0x0e, 0x04, 0x00],
  0x2b: [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
  0x2c: [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
  0x2d: [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
  0x2e: [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
  0x2f: [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00],
  0x30: [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
  0x31: [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
  0x32: [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
  0x33: [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
  0x34: [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
  0x35: [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
  0x36: [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
  0x37: [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
  0x38: [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
  0x39: [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
  0x3a: [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
  0x3b: [0x00, 0x0c, 0x0c, 0x00, 0x04, 0x04, 0x08],
  0x3c: [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
  0x3d: [0x15, 0x0a, 0x15, 0x0a, 0x15, 0x0a, 0x15],
  0x3e: [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
  0x3f: [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
  0x40: [0x0e, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0e],
  0x41: [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
  0x42: [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
  0x43: [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
  0x44: [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
  0x45: [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
  0x46: [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
  0x47: [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
  0x48: [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
  0x49: [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
  0x4a: [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
  0x4b: [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
  0x4c: [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
  0x4d: [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
  0x4e: [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
  0x4f: [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
  0x50: [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
  0x51: [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
  0x52: [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
  0x53: [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
  0x54: [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
  0x55: [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
  0x56: [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
  0x57: [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
  0x58: [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
  0x59: [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
  0x5a: [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
  0x5b: [0x0e, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0e],
  0x5d: [0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e],
  0x5e: [0x04, 0x0a, 0x11, 0x00, 0x00, 0x00, 0x00],
  0x5f: [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f],
  0x61: [0x00, 0x00, 0x0e, 0x01, 0x0f, 0x11, 0x0f], // a
  0x62: [0x10, 0x10, 0x1e, 0x11, 0x11, 0x11, 0x1e], // b
  0x63: [0x00, 0x00, 0x0e, 0x10, 0x10, 0x10, 0x0e], // c
  0x64: [0x01, 0x01, 0x0f, 0x11, 0x11, 0x11, 0x0f], // d
  0x65: [0x00, 0x00, 0x0e, 0x11, 0x1f, 0x10, 0x0e], // e
  0x66: [0x06, 0x08, 0x1e, 0x08, 0x08, 0x08, 0x08], // f
  0x67: [0x00, 0x00, 0x0f, 0x11, 0x0f, 0x01, 0x0e], // g
  0x68: [0x10, 0x10, 0x1e, 0x11, 0x11, 0x11, 0x11], // h
  0x69: [0x04, 0x00, 0x0c, 0x04, 0x04, 0x04, 0x0e], // i
  0x6a: [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0c], // j
  0x6b: [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // k
  0x6c: [0x0c, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e], // l
  0x6d: [0x00, 0x00, 0x1a, 0x15, 0x15, 0x11, 0x11], // m
  0x6e: [0x00, 0x00, 0x1e, 0x11, 0x11, 0x11, 0x11], // n
  0x6f: [0x00, 0x00, 0x0e, 0x11, 0x11, 0x11, 0x0e], // o
  0x70: [0x00, 0x00, 0x1e, 0x11, 0x1e, 0x10, 0x10], // p
  0x71: [0x00, 0x00, 0x0f, 0x11, 0x0f, 0x01, 0x01], // q
  0x72: [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // r
  0x73: [0x00, 0x00, 0x0f, 0x10, 0x0e, 0x01, 0x1e], // s
  0x74: [0x08, 0x08, 0x1e, 0x08, 0x08, 0x09, 0x06], // t
  0x75: [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0d], // u
  0x76: [0x00, 0x00, 0x11, 0x11, 0x11, 0x0a, 0x04], // v
  0x77: [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0a], // w
  0x78: [0x00, 0x00, 0x11, 0x0a, 0x04, 0x0a, 0x11], // x
  0x79: [0x00, 0x00, 0x11, 0x11, 0x0f, 0x01, 0x0e], // y
  0x7a: [0x00, 0x00, 0x1f, 0x02, 0x04, 0x08, 0x1f], // z
  0x7c: [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
  0x7e: [0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00],
});

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  return null;
}

function readI16LE(bytes, off) {
  const u = bytes[off] | (bytes[off + 1] << 8);
  return u >= 0x8000 ? u - 0x10000 : u;
}

function readU16LE(bytes, off) {
  return bytes[off] | (bytes[off + 1] << 8);
}

function readU32LE(bytes, off) {
  return (
    (bytes[off] |
      (bytes[off + 1] << 8) |
      (bytes[off + 2] << 16) |
      (bytes[off + 3] << 24)) >>>
    0
  );
}

function readPascal(bytes, off, maxLen) {
  const len = Math.min(bytes[off], maxLen);
  let s = "";
  for (let i = 0; i < len; i++) {
    const c = bytes[off + 1 + i];
    s += c >= 0x20 && c <= 0x7e ? String.fromCharCode(c) : " ";
  }
  return s;
}

function bytesToBase64(bytes) {
  let bin = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    bin += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(bin);
}

function base64ToBytes(b64, maxLen = MAX_BOARD_B64_LEN) {
  if (typeof b64 !== "string" || b64.length > maxLen) {
    throw new Error("base64 length exceeds limit");
  }
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function sanitizeControlChars(str, maxLen = 56) {
  return String(str).replace(/[\x00-\x1f\x7f-\x9f]/g, "").slice(0, maxLen);
}

function clampStatValue(n) {
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(MAX_STAT_VALUE, Math.trunc(n)));
}

function hasDangerousKeysRecursive(value, depth = 0) {
  if (depth > MAX_JSON_CHECK_DEPTH) return true;
  if (value === null || typeof value !== "object") return false;
  if (Array.isArray(value)) {
    for (let i = 0; i < value.length; i++) {
      if (hasDangerousKeysRecursive(value[i], depth + 1)) return true;
    }
    return false;
  }
  const keys = Object.getOwnPropertyNames(value);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if (DANGEROUS_KEYS.has(k)) return true;
    if (hasDangerousKeysRecursive(value[k], depth + 1)) return true;
  }
  return false;
}

function isWalkable(elem) {
  return elem === ZZT_ELEM.EMPTY || elem === ZZT_ELEM.FAKE || elem === ZZT_ELEM.FOREST;
}

/**
 * Strictly validate and parse a classic .ZZT binary world file.
 * Guards against bad magic, oversized worlds, > 100 boards, RLE bombs (> 1500 tiles),
 * invalid stat counts (> 151), and truncated/overlapping sections.
 */
export function parseZztWorld(rawInput, { maxRomBytes = ZZT_MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ZZT world must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "world_too_large", reason: `ZZT world ${bytes.length} exceeds ${maxRomBytes}` };
  }
  if (bytes.length < ZZT_HEADER_SIZE) {
    return { ok: false, code: "truncated_header", reason: `ZZT header requires ${ZZT_HEADER_SIZE} bytes` };
  }
  const worldType = readI16LE(bytes, 0);
  if (worldType !== -1) {
    return { ok: false, code: "bad_magic", reason: `expected classic ZZT worldType -1, got ${worldType}` };
  }
  const numBoardsMinus1 = readI16LE(bytes, 2);
  const totalBoards = numBoardsMinus1 + 1;
  if (numBoardsMinus1 < 0 || totalBoards > ZZT_MAX_BOARDS) {
    return {
      ok: false,
      code: "invalid_board_count",
      reason: `board count ${totalBoards} out of range [1, ${ZZT_MAX_BOARDS}]`,
    };
  }

  const ammo = Math.max(0, readI16LE(bytes, 4));
  const gems = Math.max(0, readI16LE(bytes, 6));
  const keys = Array.from({ length: 7 }, (_, i) => bytes[8 + i] !== 0);
  const health = Math.max(0, readI16LE(bytes, 15));
  const startBoard = Math.max(0, Math.min(totalBoards - 1, readI16LE(bytes, 17)));
  const torches = Math.max(0, readI16LE(bytes, 19));
  const torchCycles = Math.max(0, readI16LE(bytes, 21));
  const energizerCycles = Math.max(0, readI16LE(bytes, 23));
  const score = Math.max(0, readI16LE(bytes, 27));
  const worldName = readPascal(bytes, 29, 20);
  const flags = [];
  for (let i = 0; i < 10; i++) {
    const f = readPascal(bytes, 50 + i * 21, 20).trim();
    if (f) flags.push(f.toLowerCase());
  }

  let cursor = ZZT_HEADER_SIZE;
  const boards = [];
  for (let b = 0; b < totalBoards; b++) {
    if (cursor + 2 > bytes.length) {
      return { ok: false, code: "truncated_board", reason: `missing size prefix for board ${b}` };
    }
    const boardSize = readU16LE(bytes, cursor);
    cursor += 2;
    if (boardSize === 0 || boardSize > bytes.length - cursor) {
      return { ok: false, code: "oob_board", reason: `board ${b} size ${boardSize} exceeds EOF` };
    }
    const boardEnd = cursor + boardSize;
    let p = cursor;

    if (p + 51 > boardEnd) {
      return { ok: false, code: "truncated_board", reason: `board ${b} header truncated` };
    }
    const boardName = readPascal(bytes, p, 50);
    p += 51;

    // RLE decode exactly 60x25 = 1500 tiles with strict anti-bomb guard.
    const elems = new Uint8Array(ZZT_TILES_PER_BOARD);
    const colors = new Uint8Array(ZZT_TILES_PER_BOARD);
    let tileIdx = 0;
    while (tileIdx < ZZT_TILES_PER_BOARD) {
      if (p + 3 > boardEnd) {
        return { ok: false, code: "truncated_rle", reason: `board ${b} RLE truncated at tile ${tileIdx}` };
      }
      const rawCount = bytes[p];
      const count = rawCount === 0 ? 256 : rawCount;
      const elem = bytes[p + 1];
      const color = bytes[p + 2];
      p += 3;
      if (count > ZZT_TILES_PER_BOARD - tileIdx) {
        return {
          ok: false,
          code: "rle_bomb",
          reason: `board ${b} RLE count ${count} at tile ${tileIdx} exceeds ${ZZT_TILES_PER_BOARD}`,
        };
      }
      elems.fill(elem, tileIdx, tileIdx + count);
      colors.fill(color, tileIdx, tileIdx + count);
      tileIdx += count;
    }

    if (p + 88 > boardEnd) {
      return { ok: false, code: "truncated_board", reason: `board ${b} properties truncated` };
    }
    const maxShots = bytes[p];
    const isDark = bytes[p + 1] !== 0;
    const exits = [bytes[p + 2], bytes[p + 3], bytes[p + 4], bytes[p + 5]]; // N, S, W, E
    const restartWhenZapped = bytes[p + 6] !== 0;
    const message = readPascal(bytes, p + 7, 58);
    const enterX = bytes[p + 66];
    const enterY = bytes[p + 67];
    const timeLimit = readI16LE(bytes, p + 68);
    const numStatsMinus1 = readI16LE(bytes, p + 86);
    p += 88;
    // Note: classic ZZT layout has 86 bytes after properties start including 16 unused bytes + 2-byte stat count = 88 total.
    if (p > boardEnd) {
      return { ok: false, code: "truncated_board", reason: `board ${b} stat count truncated` };
    }
    const totalStats = numStatsMinus1 + 1;
    if (numStatsMinus1 < 0 || totalStats > ZZT_MAX_STATS) {
      return {
        ok: false,
        code: "invalid_stat_count",
        reason: `board ${b} stat count ${totalStats} out of range [1, ${ZZT_MAX_STATS}]`,
      };
    }

    const stats = [];
    for (let s = 0; s < totalStats; s++) {
      if (p + 33 > boardEnd) {
        return { ok: false, code: "truncated_stat", reason: `board ${b} stat ${s} truncated` };
      }
      const x = bytes[p];
      const y = bytes[p + 1];
      const stepX = readI16LE(bytes, p + 2);
      const stepY = readI16LE(bytes, p + 4);
      const cycle = readI16LE(bytes, p + 6);
      const p1 = bytes[p + 8];
      const p2 = bytes[p + 9];
      const p3 = bytes[p + 10];
      const follower = readI16LE(bytes, p + 11);
      const leader = readI16LE(bytes, p + 13);
      const underElem = bytes[p + 15];
      const underColor = bytes[p + 16];
      const currentInstruction = readI16LE(bytes, p + 21);
      const codeLen = readI16LE(bytes, p + 23);
      // bytes p+25..p+32 are 8 bytes runtime padding.
      p += 33;

      let code = "";
      let bindIndex = -1;
      if (codeLen > 0) {
        if (codeLen > ZZT_MAX_CODE_BYTES || codeLen > boardEnd - p) {
          return {
            ok: false,
            code: "oob_stat_code",
            reason: `board ${b} stat ${s} code length ${codeLen} exceeds bounds`,
          };
        }
        let str = "";
        for (let i = 0; i < codeLen; i++) {
          const ch = bytes[p + i];
          str += ch === 0x0d ? "\n" : ch === 0x0a || (ch >= 0x20 && ch <= 0x7e) ? String.fromCharCode(ch) : " ";
        }
        code = str;
        p += codeLen;
      } else if (codeLen < 0) {
        bindIndex = -codeLen;
      }

      stats.push({
        x: Math.max(1, Math.min(ZZT_BOARD_W, x || 1)),
        y: Math.max(1, Math.min(ZZT_BOARD_H, y || 1)),
        stepX,
        stepY,
        cycle,
        p1,
        p2,
        p3,
        follower,
        leader,
        underElem,
        underColor,
        currentInstruction,
        code,
        bindIndex,
        locked: false,
        ended: false,
        name: "",
        walkX: 0,
        walkY: 0,
      });
    }

    boards.push({
      name: boardName,
      elems,
      colors,
      maxShots,
      isDark,
      exits,
      restartWhenZapped,
      message,
      enterX: Math.max(1, Math.min(ZZT_BOARD_W, enterX || 1)),
      enterY: Math.max(1, Math.min(ZZT_BOARD_H, enterY || 1)),
      timeLimit,
      stats,
    });
    cursor = boardEnd;
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    worldName,
    ammo,
    gems,
    keys,
    health,
    startBoard,
    torches,
    torchCycles,
    energizerCycles,
    score,
    flags,
    boards,
  };
}

function tileIdx(x, y) {
  return (y - 1) * ZZT_BOARD_W + (x - 1);
}

function cloneBoard(b) {
  return {
    name: b.name,
    elems: new Uint8Array(b.elems),
    colors: new Uint8Array(b.colors),
    maxShots: b.maxShots,
    isDark: b.isDark,
    exits: [...b.exits],
    restartWhenZapped: b.restartWhenZapped,
    message: b.message,
    enterX: b.enterX,
    enterY: b.enterY,
    timeLimit: b.timeLimit,
    stats: b.stats.map((s) => ({ ...s })),
  };
}

function extractObjectName(code) {
  if (!code) return "";
  const first = code.split("\n")[0].trim();
  return first.startsWith("@") ? first.slice(1).trim().toLowerCase() : "";
}

function createInitialState(parsed) {
  const boards = parsed.boards.map((b) => {
    const cb = cloneBoard(b);
    for (const s of cb.stats) {
      s.name = extractObjectName(s.code);
    }
    return cb;
  });
  return {
    worldName: parsed.worldName,
    boards,
    currentBoard: parsed.startBoard,
    ammo: parsed.ammo,
    gems: parsed.gems,
    keys: [...parsed.keys],
    health: parsed.health,
    torches: parsed.torches,
    torchCycles: parsed.torchCycles,
    energizerCycles: parsed.energizerCycles,
    score: parsed.score,
    flags: [...parsed.flags],
    dialog: [],
    statusMessage: boards[parsed.startBoard]?.message || "",
    audioEvents: [],
    pendingDir: null,
    pendingShoot: false,
    rng: 0x1357_9bdf >>> 0,
    tick: 0,
    frameCount: 0,
    fuelUsed: 0,
    halted: false,
    errorCode: null,
    frameDirty: true,
  };
}

export function createZztAdapter(systemDescriptor = ZZT_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "zzt", "ZZT");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(ZZT_WIDTH * ZZT_HEIGHT * 4);

  let state = null;
  let pinnedBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;

  function nextRand() {
    let x = state.rng >>> 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    state.rng = x >>> 0;
    return x >>> 0;
  }

  function currentBoard() {
    return state.boards[state.currentBoard];
  }

  function getStatAt(b, x, y) {
    for (let i = 0; i < b.stats.length; i++) {
      if (b.stats[i].x === x && b.stats[i].y === y) return i;
    }
    return -1;
  }

  function resolveDir(dirToken, stat, b) {
    const t = (dirToken || "").toLowerCase();
    const player = b.stats[0];
    if (t === "n" || t === "north") return [0, -1];
    if (t === "s" || t === "south") return [0, 1];
    if (t === "w" || t === "west") return [-1, 0];
    if (t === "e" || t === "east") return [1, 0];
    if (t === "i" || t === "idle") return [0, 0];
    if (t === "flow") return [stat.stepX, stat.stepY];
    if (t === "opp") return [-stat.stepX, -stat.stepY];
    if (t === "rnd") {
      const dirs = [[0, -1], [0, 1], [-1, 0], [1, 0]];
      return dirs[nextRand() % 4];
    }
    if (t === "seek" && player) {
      const dx = player.x - stat.x;
      const dy = player.y - stat.y;
      if (Math.abs(dx) >= Math.abs(dy) && dx !== 0) return [dx > 0 ? 1 : -1, 0];
      if (dy !== 0) return [0, dy > 0 ? 1 : -1];
      return [0, 0];
    }
    return [0, 0];
  }

  function getCodeLines(b, stat) {
    let source = stat.code;
    if (!source && stat.bindIndex >= 0 && stat.bindIndex < b.stats.length) {
      source = b.stats[stat.bindIndex].code;
    }
    if (!source) return [];
    return source.split("\n");
  }

  function findLabelLine(lines, label) {
    const target = ":" + label.toLowerCase();
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].trim().toLowerCase() === target) return i + 1;
    }
    return -1;
  }

  function moveStatTo(b, statIdx, nx, ny) {
    const stat = b.stats[statIdx];
    if (nx < 1 || nx > ZZT_BOARD_W || ny < 1 || ny > ZZT_BOARD_H) return false;
    const oldI = tileIdx(stat.x, stat.y);
    const newI = tileIdx(nx, ny);
    const elem = b.elems[oldI];
    const color = b.colors[oldI];
    const destElem = b.elems[newI];
    const destColor = b.colors[newI];
    b.elems[oldI] = stat.underElem;
    b.colors[oldI] = stat.underColor;
    stat.underElem = destElem === ZZT_ELEM.FAKE || destElem === ZZT_ELEM.WATER ? destElem : ZZT_ELEM.EMPTY;
    stat.underColor = stat.underElem !== ZZT_ELEM.EMPTY ? destColor : 0;
    b.elems[newI] = elem;
    b.colors[newI] = color;
    stat.x = nx;
    stat.y = ny;
    state.frameDirty = true;
    return true;
  }

  function executeOopSend(b, targetName, label, budget, depth) {
    if (depth > MAX_SEND_DEPTH) {
      return { ok: false, code: "oop_loop_limit" };
    }
    const lowerTarget = targetName.toLowerCase();
    for (let i = 1; i < b.stats.length; i++) {
      const s = b.stats[i];
      if (s.locked) continue;
      if (lowerTarget === "all" || lowerTarget === "others" || s.name === lowerTarget) {
        const lines = getCodeLines(b, s);
        const lineNo = findLabelLine(lines, label);
        if (lineNo >= 0) {
          s.currentInstruction = lineNo;
          s.ended = false;
          const r = runStatOop(b, i, budget, depth + 1);
          if (!r.ok) return r;
        }
      }
    }
    return { ok: true };
  }

  function checkCondition(b, stat, tokens) {
    if (tokens.length === 0) return false;
    let negate = false;
    let idx = 0;
    if (tokens[0].toLowerCase() === "not") {
      negate = true;
      idx = 1;
    }
    const cond = (tokens[idx] || "").toLowerCase();
    let res = false;
    const player = b.stats[0];
    if (cond === "alligned" || cond === "aligned") {
      res = Boolean(player && (player.x === stat.x || player.y === stat.y));
    } else if (cond === "contact") {
      res = Boolean(player && Math.abs(player.x - stat.x) + Math.abs(player.y - stat.y) === 1);
    } else if (cond === "blocked") {
      const [dx, dy] = resolveDir(tokens[idx + 1], stat, b);
      const nx = stat.x + dx;
      const ny = stat.y + dy;
      if (nx < 1 || nx > ZZT_BOARD_W || ny < 1 || ny > ZZT_BOARD_H) res = true;
      else res = !isWalkable(b.elems[tileIdx(nx, ny)]);
    } else if (cond === "energized") {
      res = state.energizerCycles > 0;
    } else {
      res = state.flags.includes(cond);
    }
    return negate ? !res : res;
  }

  function runStatOop(b, statIdx, budget, depth = 0) {
    if (depth > MAX_SEND_DEPTH) {
      return { ok: false, code: "oop_loop_limit" };
    }
    const stat = b.stats[statIdx];
    if (!stat || stat.ended) return { ok: true };
    const lines = getCodeLines(b, stat);
    if (lines.length === 0) return { ok: true };
    if (stat.currentInstruction < 0) stat.currentInstruction = 0;

    while (stat.currentInstruction < lines.length) {
      if (budget.used >= budget.limit) {
        return { ok: false, code: "oop_loop_limit" };
      }
      budget.used += 1;

      const raw = lines[stat.currentInstruction].trim();
      stat.currentInstruction += 1;
      if (!raw || raw.startsWith("@") || raw.startsWith(":") || raw.startsWith("'")) {
        continue;
      }

      if (raw.startsWith("#")) {
        const res = execOopCommand(b, statIdx, raw.slice(1).trim(), budget, depth);
        if (!res.ok) return res;
        if (res.stop) break;
      } else if (raw.startsWith("/")) {
        const [dx, dy] = resolveDir(raw.slice(1).trim(), stat, b);
        const nx = stat.x + dx;
        const ny = stat.y + dy;
        if (nx >= 1 && nx <= ZZT_BOARD_W && ny >= 1 && ny <= ZZT_BOARD_H && isWalkable(b.elems[tileIdx(nx, ny)])) {
          moveStatTo(b, statIdx, nx, ny);
        }
        break;
      } else {
        const safeLine = sanitizeControlChars(raw, 56);
        state.dialog.push(safeLine);
        if (state.dialog.length > 12) state.dialog.shift();
        state.statusMessage = safeLine;
        state.frameDirty = true;
      }
    }
    return { ok: true };
  }

  function execOopCommand(b, statIdx, cmdText, budget, depth = 0) {
    if (depth > MAX_SEND_DEPTH) {
      return { ok: false, code: "oop_loop_limit" };
    }
    if (budget.used >= budget.limit) {
      return { ok: false, code: "oop_loop_limit" };
    }
    budget.used += 1;
    const stat = b.stats[statIdx];
    const parts = cmdText.replace(/^#+\s*/, "").split(/\s+/).filter(Boolean);
    if (parts.length === 0) return { ok: true };
    const verb = parts[0].toLowerCase();

    if (verb === "end") {
      stat.ended = true;
      return { ok: true, stop: true };
    }
    if (verb === "restart") {
      stat.currentInstruction = 0;
      return { ok: true };
    }
    if (verb === "idle") {
      return { ok: true, stop: true };
    }
    if (verb === "lock") {
      stat.locked = true;
      return { ok: true };
    }
    if (verb === "unlock") {
      stat.locked = false;
      return { ok: true };
    }
    if (verb === "set") {
      const f = (parts[1] || "").toLowerCase();
      if (f && !state.flags.includes(f) && state.flags.length < ZZT_MAX_FLAGS) {
        state.flags.push(f);
      }
      return { ok: true };
    }
    if (verb === "clear") {
      const f = (parts[1] || "").toLowerCase();
      const idx = state.flags.indexOf(f);
      if (idx >= 0) state.flags.splice(idx, 1);
      return { ok: true };
    }
    if (verb === "char") {
      const n = Number.parseInt(parts[1], 10);
      if (Number.isInteger(n)) stat.p1 = n & 0xff;
      state.frameDirty = true;
      return { ok: true };
    }
    if (verb === "color") {
      const n = Number.parseInt(parts[1], 10);
      if (Number.isInteger(n)) b.colors[tileIdx(stat.x, stat.y)] = n & 0xff;
      state.frameDirty = true;
      return { ok: true };
    }
    if (verb === "cycle") {
      const n = Number.parseInt(parts[1], 10);
      if (Number.isInteger(n) && n >= 0) stat.cycle = Math.min(255, n);
      return { ok: true };
    }
    if (verb === "walk") {
      const [dx, dy] = resolveDir(parts[1], stat, b);
      stat.walkX = dx;
      stat.walkY = dy;
      return { ok: true };
    }
    if (verb === "go" || verb === "try") {
      const [dx, dy] = resolveDir(parts[1], stat, b);
      const nx = stat.x + dx;
      const ny = stat.y + dy;
      if (nx >= 1 && nx <= ZZT_BOARD_W && ny >= 1 && ny <= ZZT_BOARD_H && isWalkable(b.elems[tileIdx(nx, ny)])) {
        moveStatTo(b, statIdx, nx, ny);
        return { ok: true, stop: true };
      }
      if (verb === "try" && parts[2]) {
        return execOopCommand(b, statIdx, `send ${parts.slice(2).join(" ")}`, budget, depth + 1);
      }
      return { ok: true, stop: true };
    }
    if (verb === "put") {
      const [dx, dy] = resolveDir(parts[1], stat, b);
      let color = 0x0f;
      let kindTok = parts[2] || "";
      if (COLOR_BY_NAME[kindTok.toLowerCase()] !== undefined && parts[3]) {
        color = COLOR_BY_NAME[kindTok.toLowerCase()];
        kindTok = parts[3];
      }
      const elem = ELEM_BY_NAME[kindTok.toLowerCase()];
      const nx = stat.x + dx;
      const ny = stat.y + dy;
      if (elem !== undefined && nx >= 1 && nx <= ZZT_BOARD_W && ny >= 1 && ny <= ZZT_BOARD_H) {
        const ti = tileIdx(nx, ny);
        b.elems[ti] = elem;
        b.colors[ti] = color;
        state.frameDirty = true;
      }
      return { ok: true };
    }
    if (verb === "change") {
      const fromE = ELEM_BY_NAME[(parts[1] || "").toLowerCase()];
      const toE = ELEM_BY_NAME[(parts[2] || "").toLowerCase()];
      if (fromE !== undefined && toE !== undefined) {
        for (let i = 0; i < ZZT_TILES_PER_BOARD; i++) {
          if (b.elems[i] === fromE) b.elems[i] = toE;
        }
        state.frameDirty = true;
      }
      return { ok: true };
    }
    if (verb === "give" || verb === "take") {
      const field = (parts[1] || "").toLowerCase();
      const parsedAmount = Number.parseInt(parts[2], 10);
      const amount = Number.isFinite(parsedAmount) && parsedAmount > 0 ? parsedAmount : 0;
      const sign = verb === "give" ? 1 : -1;
      const ok = (() => {
        if (field === "health") {
          if (sign < 0 && state.health < amount) return false;
          state.health = clampStatValue(state.health + sign * amount);
          return true;
        }
        if (field === "ammo") {
          if (sign < 0 && state.ammo < amount) return false;
          state.ammo = clampStatValue(state.ammo + sign * amount);
          return true;
        }
        if (field === "gems") {
          if (sign < 0 && state.gems < amount) return false;
          state.gems = clampStatValue(state.gems + sign * amount);
          return true;
        }
        if (field === "score") {
          if (sign < 0 && state.score < amount) return false;
          state.score = clampStatValue(state.score + sign * amount);
          return true;
        }
        if (field === "torches") {
          if (sign < 0 && state.torches < amount) return false;
          state.torches = clampStatValue(state.torches + sign * amount);
          return true;
        }
        return true;
      })();
      if (!ok && parts[3]) {
        return execOopCommand(b, statIdx, `send ${parts[3]}`, budget, depth + 1);
      }
      state.frameDirty = true;
      return { ok: true };
    }
    if (verb === "play") {
      if (state.audioEvents.length >= MAX_AUDIO_EVENTS) state.audioEvents.shift();
      state.audioEvents.push({
        tick: state.tick,
        mml: parts.slice(1).join(" ").slice(0, 64),
      });
      return { ok: true };
    }
    if (verb === "die") {
      const ti = tileIdx(stat.x, stat.y);
      b.elems[ti] = stat.underElem;
      b.colors[ti] = stat.underColor;
      stat.ended = true;
      state.frameDirty = true;
      return { ok: true, stop: true };
    }
    if (verb === "become") {
      const elem = ELEM_BY_NAME[(parts[1] || "").toLowerCase()];
      if (elem !== undefined) {
        b.elems[tileIdx(stat.x, stat.y)] = elem;
        stat.ended = true;
        state.frameDirty = true;
      }
      return { ok: true, stop: true };
    }
    if (verb === "bind") {
      const name = (parts[1] || "").toLowerCase();
      const target = b.stats.findIndex((s) => s.name === name);
      if (target >= 0) {
        stat.bindIndex = target;
        stat.currentInstruction = 0;
      }
      return { ok: true };
    }
    if (verb === "if") {
      // Find first token that is a command or just split condition from action.
      let cmdStart = 1;
      if ((parts[1] || "").toLowerCase() === "not") cmdStart = 2;
      const kw = (parts[cmdStart] || "").toLowerCase();
      const condLen = kw === "blocked" ? 2 : 1;
      const condTokens = parts.slice(1, cmdStart + condLen);
      const rest = parts.slice(cmdStart + condLen).join(" ");
      if (checkCondition(b, stat, condTokens) && rest) {
        return execOopCommand(b, statIdx, rest, budget, depth + 1);
      }
      return { ok: true };
    }
    if (verb === "send") {
      const spec = parts[1] || "";
      if (spec.includes(":")) {
        const [target, lbl] = spec.split(":", 2);
        return executeOopSend(b, target, lbl, budget, depth + 1);
      }
      const lines = getCodeLines(b, stat);
      const lineNo = findLabelLine(lines, spec);
      if (lineNo >= 0) {
        stat.currentInstruction = lineNo;
        stat.ended = false;
        return { ok: true };
      }
      return { ok: true };
    }
    // Shorthand `#label` jumps to local label.
    const lines = getCodeLines(b, stat);
    const lineNo = findLabelLine(lines, verb);
    if (lineNo >= 0) {
      stat.currentInstruction = lineNo;
      stat.ended = false;
    }
    return { ok: true };
  }

  function transitionBoard(targetBoardIdx, entryX, entryY) {
    if (targetBoardIdx < 0 || targetBoardIdx >= state.boards.length) return false;
    state.currentBoard = targetBoardIdx;
    const nb = currentBoard();
    const p = nb.stats[0];
    if (p) {
      const oldTi = tileIdx(p.x, p.y);
      nb.elems[oldTi] = p.underElem;
      nb.colors[oldTi] = p.underColor;
      const nx = Math.max(1, Math.min(ZZT_BOARD_W, entryX || nb.enterX));
      const ny = Math.max(1, Math.min(ZZT_BOARD_H, entryY || nb.enterY));
      const newTi = tileIdx(nx, ny);
      p.underElem = isWalkable(nb.elems[newTi]) ? nb.elems[newTi] : ZZT_ELEM.EMPTY;
      p.underColor = nb.colors[newTi];
      nb.elems[newTi] = ZZT_ELEM.PLAYER;
      nb.colors[newTi] = 0x1f;
      p.x = nx;
      p.y = ny;
    }
    state.statusMessage = nb.message || nb.name;
    state.frameDirty = true;
    return true;
  }

  function movePlayer(dx, dy, budget) {
    const b = currentBoard();
    const p = b.stats[0];
    if (!p) return { ok: true };
    const nx = p.x + dx;
    const ny = p.y + dy;

    if (nx < 1) {
      if (b.exits[2] > 0 && b.exits[2] < state.boards.length) {
        transitionBoard(b.exits[2], ZZT_BOARD_W, p.y);
      }
      return { ok: true };
    }
    if (nx > ZZT_BOARD_W) {
      if (b.exits[3] > 0 && b.exits[3] < state.boards.length) {
        transitionBoard(b.exits[3], 1, p.y);
      }
      return { ok: true };
    }
    if (ny < 1) {
      if (b.exits[0] > 0 && b.exits[0] < state.boards.length) {
        transitionBoard(b.exits[0], p.x, ZZT_BOARD_H);
      }
      return { ok: true };
    }
    if (ny > ZZT_BOARD_H) {
      if (b.exits[1] > 0 && b.exits[1] < state.boards.length) {
        transitionBoard(b.exits[1], p.x, 1);
      }
      return { ok: true };
    }

    const ti = tileIdx(nx, ny);
    const elem = b.elems[ti];
    const color = b.colors[ti];

    if (isWalkable(elem)) {
      moveStatTo(b, 0, nx, ny);
      return { ok: true };
    }
    if (elem === ZZT_ELEM.GEM) {
      b.elems[ti] = ZZT_ELEM.EMPTY;
      state.gems = clampStatValue(state.gems + 1);
      state.health = clampStatValue(state.health + 1);
      state.score = clampStatValue(state.score + 10);
      moveStatTo(b, 0, nx, ny);
      return { ok: true };
    }
    if (elem === ZZT_ELEM.AMMO) {
      b.elems[ti] = ZZT_ELEM.EMPTY;
      state.ammo = clampStatValue(state.ammo + 5);
      moveStatTo(b, 0, nx, ny);
      return { ok: true };
    }
    if (elem === ZZT_ELEM.TORCH) {
      b.elems[ti] = ZZT_ELEM.EMPTY;
      state.torches = clampStatValue(state.torches + 1);
      moveStatTo(b, 0, nx, ny);
      return { ok: true };
    }
    if (elem === ZZT_ELEM.KEY) {
      const kIdx = (color & 0x0f) - 9;
      if (kIdx >= 0 && kIdx < 7) {
        state.keys[kIdx] = true;
        b.elems[ti] = ZZT_ELEM.EMPTY;
        state.statusMessage = "Collected key!";
        moveStatTo(b, 0, nx, ny);
      }
      return { ok: true };
    }
    if (elem === ZZT_ELEM.DOOR) {
      const kIdx = ((color >> 4) & 0x07) - 1;
      if (kIdx >= 0 && kIdx < 7 && state.keys[kIdx]) {
        state.keys[kIdx] = false;
        b.elems[ti] = ZZT_ELEM.EMPTY;
        state.statusMessage = "Door unlocked!";
        moveStatTo(b, 0, nx, ny);
      } else {
        state.statusMessage = "Door is locked.";
      }
      return { ok: true };
    }
    if (elem === ZZT_ELEM.PASSAGE) {
      const si = getStatAt(b, nx, ny);
      if (si >= 0) {
        const destBoard = b.stats[si].p3;
        if (destBoard > 0 && destBoard < state.boards.length) {
          transitionBoard(destBoard, state.boards[destBoard].enterX, state.boards[destBoard].enterY);
        }
      }
      return { ok: true };
    }
    if (elem === ZZT_ELEM.OBJECT) {
      const si = getStatAt(b, nx, ny);
      if (si >= 1) {
        const s = b.stats[si];
        const lines = getCodeLines(b, s);
        const touchLine = findLabelLine(lines, "touch");
        if (touchLine >= 0) {
          s.currentInstruction = touchLine;
          s.ended = false;
        }
        return runStatOop(b, si, budget, 0);
      }
    }
    return { ok: true };
  }

  function stepTick() {
    if (!loaded || !state) {
      return { ok: false, code: "not_loaded" };
    }
    if (paused) {
      return { ok: true, paused: true, ran: false, frameCount: state.frameCount };
    }
    if (state.halted) {
      return { ok: state.errorCode === null, halted: true, ran: false, code: state.errorCode, frameCount: state.frameCount };
    }
    state.tick += 1;
    const budget = { used: 0, limit: maxFuel };
    const b = currentBoard();

    if (state.pendingDir) {
      const [dx, dy] = state.pendingDir;
      state.pendingDir = null;
      const moveRes = movePlayer(dx, dy, budget);
      if (!moveRes.ok) {
        state.halted = true;
        state.errorCode = moveRes.code;
        lastErrorCode = moveRes.code;
        state.fuelUsed = budget.used;
        return { ok: false, code: moveRes.code, fuelUsed: budget.used, frameCount: state.frameCount };
      }
    }

    for (let i = 1; i < b.stats.length; i++) {
      const s = b.stats[i];
      if (s.ended || s.cycle <= 0) continue;
      if (state.tick % s.cycle !== 0) continue;
      if (s.walkX !== 0 || s.walkY !== 0) {
        const nx = s.x + s.walkX;
        const ny = s.y + s.walkY;
        if (nx >= 1 && nx <= ZZT_BOARD_W && ny >= 1 && ny <= ZZT_BOARD_H && isWalkable(b.elems[tileIdx(nx, ny)])) {
          moveStatTo(b, i, nx, ny);
        }
      }
      const res = runStatOop(b, i, budget, 0);
      if (!res.ok) {
        state.halted = true;
        state.errorCode = res.code;
        lastErrorCode = res.code;
        state.fuelUsed = budget.used;
        return { ok: false, code: res.code, fuelUsed: budget.used, frameCount: state.frameCount };
      }
    }

    state.fuelUsed = budget.used;
    state.frameCount += 1;
    return { ok: true, ran: true, frameCount: state.frameCount, fuelUsed: budget.used, frameDirty: state.frameDirty };
  }

  function buildScreenCells() {
    const b = currentBoard();
    const chars = new Uint8Array(ZZT_SCREEN_COLS * ZZT_SCREEN_ROWS);
    const colors = new Uint8Array(ZZT_SCREEN_COLS * ZZT_SCREEN_ROWS);
    chars.fill(0x20);
    colors.fill(0x1f);

    // 60x25 board viewport.
    for (let y = 0; y < ZZT_BOARD_H; y++) {
      for (let x = 0; x < ZZT_BOARD_W; x++) {
        const ti = y * ZZT_BOARD_W + x;
        const elem = b.elems[ti];
        const col = b.colors[ti];
        let ch = ELEM_ASCII[elem] || " ";
        if (elem === ZZT_ELEM.OBJECT) {
          const si = getStatAt(b, x + 1, y + 1);
          if (si >= 0 && b.stats[si].p1 >= 0x20 && b.stats[si].p1 <= 0x7e) {
            ch = String.fromCharCode(b.stats[si].p1);
          }
        }
        const ci = y * ZZT_SCREEN_COLS + x;
        chars[ci] = ch.charCodeAt(0);
        colors[ci] = elem === ZZT_ELEM.EMPTY ? 0x00 : col;
      }
    }

    // 20-col classic sidebar HUD.
    const writeHud = (row, text, attr = 0x1f) => {
      const clipped = text.slice(0, 20);
      for (let i = 0; i < clipped.length; i++) {
        const ci = row * ZZT_SCREEN_COLS + ZZT_BOARD_W + i;
        chars[ci] = clipped.charCodeAt(i);
        colors[ci] = attr;
      }
    };
    writeHud(0, " - - - - - - - - - ", 0x1e);
    writeHud(1, `   ZZT-OOP CLASSIC  `, 0x1f);
    writeHud(2, " - - - - - - - - - ", 0x1e);
    writeHud(4, ` World: ${(state.worldName || "Untitled").slice(0, 11)}`, 0x1b);
    writeHud(5, ` Board: ${(b.name || "").slice(0, 11)}`, 0x1f);
    writeHud(7, ` Health: ${state.health}`, 0x1e);
    writeHud(8, `   Ammo: ${state.ammo}`, 0x1b);
    writeHud(9, `Torches: ${state.torches}`, 0x16);
    writeHud(10, `   Gems: ${state.gems}`, 0x1b);
    writeHud(11, `  Score: ${state.score}`, 0x1f);
    writeHud(12, `   Keys: ${state.keys.map((k, i) => (k ? String(i + 1) : ".")).join("")}`, 0x1e);
    writeHud(14, " Arrows: Move", 0x17);
    writeHud(15, ` Turn: ${state.tick}`, 0x17);
    if (state.statusMessage) {
      writeHud(20, state.statusMessage.slice(0, 20), 0x1e);
    }
    return { chars, colors };
  }

  function renderRgba() {
    const { chars, colors } = buildScreenCells();
    rgbaOut.fill(0);
    for (let row = 0; row < ZZT_SCREEN_ROWS; row++) {
      for (let col = 0; col < ZZT_SCREEN_COLS; col++) {
        const ci = row * ZZT_SCREEN_COLS + col;
        const ch = chars[ci];
        const attr = colors[ci];
        const fg = CGA_PALETTE[attr & 0x0f];
        const bg = CGA_PALETTE[(attr >> 4) & 0x07];
        const glyph = FONT_5X7[ch] || FONT_5X7[0x20];
        const baseX = col * ZZT_CELL_W;
        const baseY = row * ZZT_CELL_H;

        for (let gy = 0; gy < ZZT_CELL_H; gy++) {
          const srcY = gy >= 2 && gy < 16 ? (gy - 2) >> 1 : -1;
          const rowBits = srcY >= 0 ? glyph[srcY] : 0;
          const py = baseY + gy;
          for (let gx = 0; gx < ZZT_CELL_W; gx++) {
            const on = gx >= 1 && gx <= 5 && ((rowBits >> (5 - gx)) & 1) === 1;
            const rgb = on ? fg : bg;
            const oi = (py * ZZT_WIDTH + (baseX + gx)) * 4;
            rgbaOut[oi] = rgb[0];
            rgbaOut[oi + 1] = rgb[1];
            rgbaOut[oi + 2] = rgb[2];
            rgbaOut[oi + 3] = 255;
          }
        }
      }
    }
  }

  function initFromBytes(clonedBytes) {
    const parsed = parseZztWorld(clonedBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    state = createInitialState(parsed);
    pinnedBytes = clonedBytes;
    loadedSha256 = parsed.digest;
    loaded = true;
    paused = false;
    lastErrorCode = null;
    return {
      ok: true,
      sha256: parsed.digest,
      sizeBytes: parsed.sizeBytes,
      worldName: parsed.worldName,
      boardCount: parsed.boards.length,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate(rawBytes) {
      const res = parseZztWorld(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
      if (!res.ok) return res;
      return {
        ok: true,
        digest: res.digest,
        sizeBytes: res.sizeBytes,
        profileId: descriptor.profileId,
        worldName: res.worldName,
        boardCount: res.boards.length,
      };
    },
    load(rawBytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const bytes = toBytes(rawBytes);
      if (!bytes) {
        return { ok: false, code: "invalid_input", reason: "ZZT world must be Uint8Array or ArrayBuffer" };
      }
      const cloned = new Uint8Array(bytes);
      const res = initFromBytes(cloned);
      if (!res.ok) return res;
      loadedCartId =
        typeof meta.cartId === "string" && meta.cartId.trim()
          ? meta.cartId.trim()
          : `zzt/${res.sha256.slice(0, 12)}`;
      return { ...res, cartId: loadedCartId };
    },
    runFrame: stepTick,
    step: stepTick,
    tickTimer() {
      if (!loaded || !state || paused || state.halted) {
        return { ok: true, ticked: false, paused };
      }
      return { ok: true, ticked: true, frameCount: state.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (input.dir === "up" || input.dir === "north") state.pendingDir = [0, -1];
      else if (input.dir === "down" || input.dir === "south") state.pendingDir = [0, 1];
      else if (input.dir === "left" || input.dir === "west") state.pendingDir = [-1, 0];
      else if (input.dir === "right" || input.dir === "east") state.pendingDir = [1, 0];
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      if (key === "ArrowUp" || key === "w" || key === "W") { state.pendingDir = [0, -1]; return true; }
      if (key === "ArrowDown" || key === "s" || key === "S") { state.pendingDir = [0, 1]; return true; }
      if (key === "ArrowLeft" || key === "a" || key === "A") { state.pendingDir = [-1, 0]; return true; }
      if (key === "ArrowRight" || key === "d" || key === "D") { state.pendingDir = [1, 0]; return true; }
      return false;
    },
    keyUp() {
      return false;
    },
    sendText(text) {
      if (!loaded || !state || typeof text !== "string") return { ok: false, reason: "no world loaded" };
      const clean = text.trim().toLowerCase();
      if (clean === "n" || clean === "north" || clean === "up") { state.pendingDir = [0, -1]; return { ok: true }; }
      if (clean === "s" || clean === "south" || clean === "down") { state.pendingDir = [0, 1]; return { ok: true }; }
      if (clean === "w" || clean === "west" || clean === "left") { state.pendingDir = [-1, 0]; return { ok: true }; }
      if (clean === "e" || clean === "east" || clean === "right") { state.pendingDir = [1, 0]; return { ok: true }; }
      return { ok: false, reason: "unrecognized direction text" };
    },
    getFrame() {
      if (!loaded || !state) {
        return { width: ZZT_WIDTH, height: ZZT_HEIGHT, rgba: new Uint8Array(ZZT_WIDTH * ZZT_HEIGHT * 4), dirty: false };
      }
      renderRgba();
      return { width: ZZT_WIDTH, height: ZZT_HEIGHT, rgba: rgbaOut.slice(), dirty: state.frameDirty };
    },
    getTextScreen() {
      if (!loaded || !state) {
        return { width: ZZT_SCREEN_COLS, height: ZZT_SCREEN_ROWS, lines: Array(ZZT_SCREEN_ROWS).fill(" ".repeat(ZZT_SCREEN_COLS)), boardName: "", dialog: [] };
      }
      const { chars } = buildScreenCells();
      const lines = [];
      for (let r = 0; r < ZZT_SCREEN_ROWS; r++) {
        let s = "";
        for (let c = 0; c < ZZT_SCREEN_COLS; c++) {
          const code = chars[r * ZZT_SCREEN_COLS + c];
          s += code >= 0x20 && code <= 0x7e ? String.fromCharCode(code) : " ";
        }
        lines.push(s);
      }
      return {
        width: ZZT_SCREEN_COLS,
        height: ZZT_SCREEN_ROWS,
        lines,
        boardName: currentBoard().name,
        dialog: [...state.dialog],
      };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no ZZT world pinned to reset" };
      const res = initFromBytes(new Uint8Array(pinnedBytes));
      return res.ok ? { ...res, cartId: loadedCartId } : res;
    },
    eject() {
      state = null;
      pinnedBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active ZZT world to snapshot" };
      }
      // Encode board state compactly via JSON string (1 clone node) so worlds stay well under MAX_CLONE_NODES.
      const boardPack = state.boards.map((b) => ({
        name: b.name,
        elemsB64: bytesToBase64(b.elems),
        colorsB64: bytesToBase64(b.colors),
        maxShots: b.maxShots,
        isDark: b.isDark,
        exits: b.exits,
        restartWhenZapped: b.restartWhenZapped,
        message: b.message,
        enterX: b.enterX,
        enterY: b.enterY,
        timeLimit: b.timeLimit,
        stats: b.stats,
      }));
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          boardsJson: JSON.stringify(boardPack),
          worldName: state.worldName,
          currentBoard: state.currentBoard,
          ammo: state.ammo,
          gems: state.gems,
          keys: state.keys,
          health: state.health,
          torches: state.torches,
          torchCycles: state.torchCycles,
          energizerCycles: state.energizerCycles,
          score: state.score,
          flags: state.flags,
          dialog: state.dialog,
          statusMessage: state.statusMessage,
          rng: state.rng,
          tick: state.tick,
          frameCount: state.frameCount,
          fuelUsed: state.fuelUsed,
          halted: state.halted,
          errorCode: state.errorCode,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching ZZT world before restoring" };
      }
      const check = validateSaveEnvelope(envelope, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      const env = check.value;
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported ZZT save version ${env.stateVersion}` };
      }
      const p = env.payload;
      let validDialog = true;
      if (p && p.dialog !== undefined) {
        if (!Array.isArray(p.dialog)) {
          validDialog = false;
        } else {
          for (let i = 0; i < p.dialog.length; i++) {
            if (typeof p.dialog[i] !== "string") {
              validDialog = false;
              break;
            }
          }
        }
      }
      if (
        !p ||
        typeof p.boardsJson !== "string" ||
        p.boardsJson.length > MAX_BOARDS_JSON_LEN ||
        !Number.isInteger(p.currentBoard) ||
        p.currentBoard < 0 ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        typeof p.halted !== "boolean" ||
        typeof p.paused !== "boolean" ||
        !(p.errorCode === null || p.errorCode === undefined || (typeof p.errorCode === "string" && p.errorCode.length <= MAX_ERROR_CODE_LEN)) ||
        !validDialog
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "ZZT save payload invalid" };
      }
      let nextBoards;
      try {
        const rawBoards = JSON.parse(p.boardsJson);
        if (hasDangerousKeysRecursive(rawBoards)) {
          throw new Error("forbidden key in board pack");
        }
        if (!Array.isArray(rawBoards) || rawBoards.length === 0 || rawBoards.length > ZZT_MAX_BOARDS) {
          throw new Error("bad board array");
        }
        nextBoards = rawBoards.map((b) => {
          if (!b || typeof b !== "object" || Array.isArray(b)) {
            throw new Error("bad board entry");
          }
          const elems = base64ToBytes(b.elemsB64, MAX_BOARD_B64_LEN);
          const colors = base64ToBytes(b.colorsB64, MAX_BOARD_B64_LEN);
          if (elems.length !== ZZT_TILES_PER_BOARD || colors.length !== ZZT_TILES_PER_BOARD) {
            throw new Error("bad board tile size");
          }
          if (!Array.isArray(b.exits) || b.exits.length !== 4 || !b.exits.every((v) => Number.isInteger(v) && v >= 0 && v <= 255)) {
            throw new Error("bad board exits");
          }
          if (!Number.isInteger(b.enterX) || b.enterX < 1 || b.enterX > ZZT_BOARD_W || !Number.isInteger(b.enterY) || b.enterY < 1 || b.enterY > ZZT_BOARD_H) {
            throw new Error("bad board entry coordinates");
          }
          if (!Array.isArray(b.stats) || b.stats.length > ZZT_MAX_STATS) {
            throw new Error("bad board stats array");
          }
          const stats = b.stats.map((s) => {
            if (!s || typeof s !== "object" || Array.isArray(s)) {
              throw new Error("bad stat entry");
            }
            if (typeof s.code !== "string" || s.code.length > ZZT_MAX_CODE_BYTES) {
              throw new Error("bad stat code");
            }
            if (!Number.isInteger(s.x) || s.x < 1 || s.x > ZZT_BOARD_W || !Number.isInteger(s.y) || s.y < 1 || s.y > ZZT_BOARD_H) {
              throw new Error("bad stat coordinates");
            }
            if (!Number.isInteger(s.cycle) || s.cycle < -32768 || s.cycle > 32767) {
              throw new Error("bad stat cycle");
            }
            return {
              x: s.x,
              y: s.y,
              stepX: Number.isFinite(Number(s.stepX)) ? Math.trunc(Number(s.stepX)) : 0,
              stepY: Number.isFinite(Number(s.stepY)) ? Math.trunc(Number(s.stepY)) : 0,
              cycle: s.cycle,
              p1: Number.isFinite(Number(s.p1)) ? Number(s.p1) & 0xff : 0,
              p2: Number.isFinite(Number(s.p2)) ? Number(s.p2) & 0xff : 0,
              p3: Number.isFinite(Number(s.p3)) ? Number(s.p3) & 0xff : 0,
              follower: Number.isFinite(Number(s.follower)) ? Math.trunc(Number(s.follower)) : -1,
              leader: Number.isFinite(Number(s.leader)) ? Math.trunc(Number(s.leader)) : -1,
              underElem: Number.isFinite(Number(s.underElem)) ? Number(s.underElem) & 0xff : 0,
              underColor: Number.isFinite(Number(s.underColor)) ? Number(s.underColor) & 0xff : 0,
              currentInstruction: Number.isFinite(Number(s.currentInstruction)) ? Math.trunc(Number(s.currentInstruction)) : 0,
              code: s.code,
              bindIndex: Number.isFinite(Number(s.bindIndex)) ? Math.trunc(Number(s.bindIndex)) : -1,
              locked: Boolean(s.locked),
              ended: Boolean(s.ended),
              name: typeof s.name === "string" ? sanitizeControlChars(s.name, 64).toLowerCase() : "",
              walkX: Number.isFinite(Number(s.walkX)) ? Math.trunc(Number(s.walkX)) : 0,
              walkY: Number.isFinite(Number(s.walkY)) ? Math.trunc(Number(s.walkY)) : 0,
            };
          });
          return {
            name: sanitizeControlChars(b.name || "", 50),
            elems,
            colors,
            maxShots: Number.isFinite(Number(b.maxShots)) ? Math.trunc(Number(b.maxShots)) : 0,
            isDark: Boolean(b.isDark),
            exits: [...b.exits],
            restartWhenZapped: Boolean(b.restartWhenZapped),
            message: sanitizeControlChars(b.message || "", 58),
            enterX: b.enterX,
            enterY: b.enterY,
            timeLimit: Number.isFinite(Number(b.timeLimit)) ? Math.trunc(Number(b.timeLimit)) : 0,
            stats,
          };
        });
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt board pack in ZZT save payload" };
      }
      if (p.currentBoard >= nextBoards.length) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "currentBoard out of bounds" };
      }
      // Atomic commit.
      state.boards = nextBoards;
      state.worldName = sanitizeControlChars(p.worldName || "", 20);
      state.currentBoard = p.currentBoard;
      state.ammo = clampStatValue(Number(p.ammo) || 0);
      state.gems = clampStatValue(Number(p.gems) || 0);
      state.keys = Array.isArray(p.keys) ? p.keys.slice(0, 7).map(Boolean) : Array(7).fill(false);
      state.health = clampStatValue(Number(p.health) || 0);
      state.torches = clampStatValue(Number(p.torches) || 0);
      state.torchCycles = Number.isFinite(Number(p.torchCycles)) ? Math.max(0, Math.trunc(Number(p.torchCycles))) : 0;
      state.energizerCycles = Number.isFinite(Number(p.energizerCycles)) ? Math.max(0, Math.trunc(Number(p.energizerCycles))) : 0;
      state.score = clampStatValue(Number(p.score) || 0);
      state.flags = Array.isArray(p.flags) ? p.flags.slice(0, ZZT_MAX_FLAGS).map((f) => sanitizeControlChars(f, 20).toLowerCase()) : [];
      state.dialog = Array.isArray(p.dialog) ? p.dialog.slice(0, 12).map((line) => sanitizeControlChars(line, 56)) : [];
      state.statusMessage = sanitizeControlChars(p.statusMessage || "", 58);
      state.rng = (Number(p.rng) >>> 0) || 1;
      state.tick = Number.isFinite(Number(p.tick)) ? Math.max(0, Math.trunc(Number(p.tick))) : 0;
      state.frameCount = p.frameCount;
      state.fuelUsed = Number.isFinite(Number(p.fuelUsed)) ? Math.max(0, Math.trunc(Number(p.fuelUsed))) : 0;
      state.halted = p.halted;
      state.errorCode = typeof p.errorCode === "string" ? p.errorCode : null;
      paused = p.paused;
      state.frameDirty = true;
      lastErrorCode = state.errorCode;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-js-interpreter",
        frameCount: state ? state.frameCount : 0,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: state ? state.fuelUsed : 0,
        memBytes: state ? state.boards.length * ZZT_TILES_PER_BOARD * 2 : 0,
        cycles: state ? state.tick : 0,
        pc: state ? state.currentBoard : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !state ? false : state.halted,
        frameDirty: state ? state.frameDirty : false,
        audioEvents: state ? state.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "turn",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getAudioEvents() {
      return Object.freeze(state ? state.audioEvents.map((ev) => Object.freeze({ ...ev })) : []);
    },
    getWorldState() {
      if (!state) return null;
      const b = currentBoard();
      return Object.freeze({
        worldName: state.worldName,
        boardIndex: state.currentBoard,
        boardName: b.name,
        boardCount: state.boards.length,
        health: state.health,
        ammo: state.ammo,
        gems: state.gems,
        score: state.score,
        keys: Object.freeze([...state.keys]),
        flags: Object.freeze([...state.flags]),
        dialog: Object.freeze([...state.dialog]),
        playerX: b.stats[0]?.x ?? 0,
        playerY: b.stats[0]?.y ?? 0,
      });
    },
    getDebugState() {
      if (!loaded || !state) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          regions: [],
        };
      }
      const b = currentBoard();
      const boardBytes = ZZT_TILES_PER_BOARD * 2;
      const totalSize = state.boards.length * boardBytes;
      const curBase = state.currentBoard * boardBytes;
      return {
        pc: state.currentBoard,
        registers: {
          boardIndex: state.currentBoard,
          boardCount: state.boards.length,
          health: state.health,
          ammo: state.ammo,
          gems: state.gems,
          torches: state.torches,
          score: state.score,
          playerX: b?.stats[0]?.x ?? 0,
          playerY: b?.stats[0]?.y ?? 0,
          rng: state.rng,
        },
        flags: {
          halted: state.halted,
          isDark: Boolean(b?.isDark),
          activeFlags: state.flags.length,
          paused,
        },
        cycleCount: state.tick,
        frameCount: state.frameCount,
        memorySize: totalSize,
        regions:
          state.boards.length > 0
            ? [
                {
                  name: "current_board_elems",
                  offset: curBase,
                  size: ZZT_TILES_PER_BOARD,
                },
                {
                  name: "current_board_colors",
                  offset: curBase + ZZT_TILES_PER_BOARD,
                  size: ZZT_TILES_PER_BOARD,
                },
              ]
            : [],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const boardBytes = ZZT_TILES_PER_BOARD * 2;
      const totalSize = state.boards.length * boardBytes;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      const out = new Uint8Array(end - start);
      let pos = start;
      let outPos = 0;
      while (pos < end) {
        const boardIdx = Math.floor(pos / boardBytes);
        const withinBoard = pos % boardBytes;
        const board = state.boards[boardIdx];
        if (!board) break;
        if (withinBoard < ZZT_TILES_PER_BOARD) {
          const take = Math.min(end - pos, ZZT_TILES_PER_BOARD - withinBoard);
          out.set(board.elems.subarray(withinBoard, withinBoard + take), outPos);
          pos += take;
          outPos += take;
        } else {
          const colorOff = withinBoard - ZZT_TILES_PER_BOARD;
          const take = Math.min(end - pos, ZZT_TILES_PER_BOARD - colorOff);
          out.set(board.colors.subarray(colorOff, colorOff + take), outPos);
          pos += take;
          outPos += take;
        }
      }
      return out;
    },
    getVramSnapshot() {
      return {
        width: ZZT_WIDTH,
        height: ZZT_HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "zzt",
    "ZZT",
    ZZT_SYSTEM_DESCRIPTOR,
  );
  return createZztAdapter(descriptor);
}
