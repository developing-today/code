// Clean-room bounded ZZT-OOP world engine adapter backed by an import-free
// Zig 0.16.0 wasm32-freestanding core (Contract #3 + #4, Epic #31813, #31706).
//
// All guest .ZZT board simulation, player movement, exits, pickups, keys/doors,
// passages, ZZT-OOP interpretation with fuel & #send depth guards, 80x25 text
// screen layout, 640x400 CGA16 RGBA rendering, dialog ring, and audio metadata
// ring execute inside `zzt_core.wasm` (plaza_abi_version() === 1).
// Zero host WASM imports, zero DOS binaries, zero ambient FS/net/DOM/eval/clock.
//
// Behavioral reference: asiekierka/reconstruction-of-zzt (MIT; strictly excludes
// TOOLS/LZEXE.EXE, TOOLS/LZEXE.DOC, BUILD.BAT, and RES/DEMO.ZZT).

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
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
export const ZZT_FB_BYTES = ZZT_WIDTH * ZZT_HEIGHT * 4; // 1,024,000
export const ZZT_HEADER_SIZE = 512;
export const ZZT_MAX_ROM_BYTES = 524_288; // 512 KiB
export const ZZT_MAX_BOARDS = 100;
export const ZZT_MAX_STATS = 151;
export const ZZT_MAX_CODE_BYTES = 32_768;
export const ZZT_MAX_FLAGS = 64;
export const ZZT_DEFAULT_FUEL_PER_TURN = 10_000;
export const ZZT_CORE_MAX_MEMORY_BYTES = 8 * 1024 * 1024; // 8 MiB (128 WASM pages)
export const ZZT_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const ZZT_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/zzt/core/zzt_core.wasm", import.meta.url)
    : null;

const WASM_PAGE_BYTES = 65536;
const BUDGET_MS = 1000 / 18;
const AUDIO_EVENT_BYTES = 72;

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
      "Clean-room classic ZZT board parser and bounded ZZT-OOP interpreter (60x25 boards, dual 640x400 CGA16 framebuffer and 80x25 text screen, event-driven WebAudio tone synthesis, no DOS binaries). Not an ID app platform.",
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
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/asiekierka/reconstruction-of-zzt/tree/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
    revision: "ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
    vendorUrl: "https://github.com/developing-today-vendored/reconstruction-of-zzt/tree/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c",
    licenseUrl: "https://github.com/asiekierka/reconstruction-of-zzt/blob/ef32f440c07e5abe52b924e1ea6b0417f8f1ac6c/LICENSE.TXT",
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

// W3C WebAssembly v1 canonical section order (DataCount 12 precedes Code 10).
const WASM_SECTION_ORDER = Object.freeze({
  1: 1,
  2: 2,
  3: 3,
  4: 4,
  5: 5,
  6: 6,
  7: 7,
  8: 8,
  9: 9,
  12: 10,
  10: 11,
  11: 12,
});

const ERR_CODE_BY_ID = Object.freeze({
  1: "world_too_large",
  2: "truncated_header",
  3: "bad_magic",
  4: "invalid_board_count",
  5: "truncated_board",
  6: "oob_board",
  7: "truncated_rle",
  8: "rle_bomb",
  9: "invalid_stat_count",
  10: "truncated_stat",
  11: "oob_stat_code",
  12: "oop_loop_limit",
  13: "invalid_payload",
});

function decodeCoreError(rc) {
  const codeId = rc < 0 ? -rc : rc;
  return ERR_CODE_BY_ID[codeId] || "core_error";
}

function safeErrorMessage(err) {
  if (err && typeof err === "object" && typeof err.message === "string") {
    return err.message.slice(0, 200);
  }
  return String(err).slice(0, 200);
}

const NativeUint8Array = Uint8Array;
const NativeArrayBuffer = ArrayBuffer;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

function toBytes(input) {
  if (input instanceof NativeUint8Array) {
    try {
      const len = input.byteLength;
      return new NativeUint8Array(input.buffer, input.byteOffset, len);
    } catch {
      return null;
    }
  }
  if (input instanceof NativeArrayBuffer) {
    try {
      return new NativeUint8Array(input);
    } catch {
      return null;
    }
  }
  if (ArrayBuffer.isView(input)) {
    try {
      return new NativeUint8Array(input.buffer, input.byteOffset, input.byteLength);
    } catch {
      return null;
    }
  }
  return null;
}

function encodeBase64(bytes) {
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(
      NativeBufferFrom(bytes.buffer, bytes.byteOffset, bytes.byteLength),
      "base64"
    );
  }
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function isCanonicalBase64(b64) {
  return typeof b64 === "string" && (b64.length & 3) === 0 && STRICT_BASE64_RE.test(b64);
}

function decodeBase64(b64) {
  if (!isCanonicalBase64(b64)) return null;
  if (NativeBufferFrom && NativeBufferToString) {
    const buf = NativeBufferFrom(b64, "base64");
    if (NativeBufferToString.call(buf, "base64") !== b64) return null;
    return new NativeUint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function snapshotPlainValueOnce(value, depth, seen, budget) {
  if (depth > 8) return { ok: false, code: "invalid_envelope", reason: "envelope nesting too deep" };
  if (budget.nodes++ > 4096) return { ok: false, code: "invalid_envelope", reason: "envelope too large" };
  if (value === null || typeof value !== "object") {
    return { ok: true, value };
  }
  if (seen.has(value)) {
    return { ok: false, code: "invalid_envelope", reason: "cyclic envelope object" };
  }
  seen.add(value);
  if (Array.isArray(value)) {
    const out = new Array(value.length);
    for (let i = 0; i < value.length; i++) {
      const child = snapshotPlainValueOnce(value[i], depth + 1, seen, budget);
      if (!child.ok) return child;
      out[i] = child.value;
    }
    seen.delete(value);
    return { ok: true, value: out };
  }
  const out = {};
  for (const key of Object.keys(value)) {
    if (key === "__proto__" || key === "constructor" || key === "prototype") continue;
    let raw;
    try {
      raw = value[key];
    } catch {
      return { ok: false, code: "invalid_envelope", reason: `getter threw on key '${key}'` };
    }
    const child = snapshotPlainValueOnce(raw, depth + 1, seen, budget);
    if (!child.ok) return child;
    out[key] = child.value;
  }
  seen.delete(value);
  return { ok: true, value: out };
}

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
    }
    const b = bytes[state.pos++];
    if (i === 4 && (b & 0xf0) !== 0) {
      return { ok: false, code: "leb128_overflow", reason: "LEB128 u32 overflow" };
    }
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
}

function readI16LE(bytes, off) {
  const u = bytes[off] | (bytes[off + 1] << 8);
  return u >= 0x8000 ? u - 0x10000 : u;
}

function readU16LE(bytes, off) {
  return bytes[off] | (bytes[off + 1] << 8);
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

function decodeAsciiBytes(bytes) {
  if (!bytes || bytes.length === 0) return "";
  let s = "";
  for (let i = 0; i < bytes.length; i++) {
    const c = bytes[i];
    s += c >= 0x20 && c <= 0x7e ? String.fromCharCode(c) : " ";
  }
  return s;
}

// ---------------- Pre-Compile WASM & World Validators ----------------

/**
 * Pure-JS pre-compile validator for the ZZT WASM core binary.
 */
export function validateZztCoreWasm(
  input,
  { maxMemoryBytes = ZZT_CORE_MAX_MEMORY_BYTES, maxCoreBytes = ZZT_MAX_CORE_WASM_BYTES } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "core WASM must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length > maxCoreBytes) {
    return {
      ok: false,
      code: "core_too_large",
      reason: `WASM binary size ${bytes.length} exceeds limit ${maxCoreBytes}`,
    };
  }
  if (bytes.length < 8) {
    return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  }
  if (
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 ||
    bytes[5] !== 0x00 ||
    bytes[6] !== 0x00 ||
    bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_wasm_header", reason: "invalid WASM v1 magic/version" };
  }

  const maxPages = Math.floor(maxMemoryBytes / WASM_PAGE_BYTES);
  const state = { pos: 8 };
  let definedMemory = false;
  let declaredPages = 0;
  let lastSectionOrder = 0;
  const seenSections = new Set();

  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
    if (secId > 12) {
      return { ok: false, code: "invalid_section_id", reason: `unknown WASM section id ${secId}` };
    }
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = state.pos + sizeRes.value;
    if (secEnd > bytes.length) {
      return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    }
    if (secId === 8) {
      return { ok: false, code: "start_section_forbidden", reason: "WASM start section is forbidden" };
    }
    if (secId === 2) {
      return {
        ok: false,
        code: "imports_forbidden",
        reason: "ZZT core WASM must not contain an import section (section 2)",
      };
    }

    if (secId !== 0) {
      const order = WASM_SECTION_ORDER[secId];
      if (seenSections.has(secId)) {
        return {
          ok: false,
          code: secId === 5 ? "duplicate_memory" : "duplicate_section",
          reason:
            secId === 5
              ? "multiple WASM memory sections/entries forbidden"
              : `duplicate WASM section id ${secId}`,
        };
      }
      if (order < lastSectionOrder) {
        return {
          ok: false,
          code: "invalid_section_order",
          reason: `WASM section ${secId} appears out of canonical W3C order`,
        };
      }
      seenSections.add(secId);
      lastSectionOrder = order;
    }

    if (secId === 5) {
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value === 0) {
        return { ok: false, code: "empty_memory_section", reason: "WASM memory section must declare one memory entry" };
      }
      if (countRes.value > 1 || definedMemory) {
        return { ok: false, code: "duplicate_memory", reason: "multiple WASM memory sections/entries forbidden" };
      }
      if (state.pos >= secEnd) {
        return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
      }
      const flags = bytes[state.pos++];
      if ((flags & ~0x01) !== 0) {
        return {
          ok: false,
          code: "invalid_memory_flags",
          reason: `invalid WASM memory limits flags 0x${flags.toString(16).padStart(2, "0")}`,
        };
      }
      const minRes = readLebU32(bytes, state, secEnd);
      if (!minRes.ok) return minRes;
      if ((flags & 0x01) === 0) {
        return {
          ok: false,
          code: "memory_limit_exceeded",
          reason: "WASM memory section must declare a maximum page limit",
        };
      }
      const maxRes = readLebU32(bytes, state, secEnd);
      if (!maxRes.ok) return maxRes;
      if (minRes.value === 0) {
        return { ok: false, code: "memory_too_small", reason: "WASM memory must be >= 1 page" };
      }
      if (minRes.value > maxPages || maxRes.value > maxPages || minRes.value > maxRes.value) {
        return {
          ok: false,
          code: "memory_too_large",
          reason: `WASM memory limits (${minRes.value}..${maxRes.value} pages) exceed ${maxPages} pages`,
        };
      }
      definedMemory = true;
      declaredPages = maxRes.value;
      if (state.pos !== secEnd) {
        return { ok: false, code: "corrupt_section", reason: "memory section trailing bytes" };
      }
    }

    state.pos = secEnd;
  }

  if (!definedMemory) {
    return {
      ok: false,
      code: "missing_memory_section",
      reason: "ZZT core WASM must declare a bounded linear memory section",
    };
  }

  return {
    ok: true,
    definedMemory,
    declaredPages,
    sizeBytes: bytes.length,
    digest: sha256Hex(bytes),
  };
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

    const elems = new NativeUint8Array(ZZT_TILES_PER_BOARD);
    const colors = new NativeUint8Array(ZZT_TILES_PER_BOARD);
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
    const exits = [bytes[p + 2], bytes[p + 3], bytes[p + 4], bytes[p + 5]];
    const restartWhenZapped = bytes[p + 6] !== 0;
    const message = readPascal(bytes, p + 7, 58);
    const enterX = bytes[p + 66];
    const enterY = bytes[p + 67];
    const timeLimit = readI16LE(bytes, p + 68);
    const numStatsMinus1 = readI16LE(bytes, p + 86);
    p += 88;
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

function sliceWasmBytes(core, ptr, len) {
  const buf = core.memory.buffer;
  if (ptr + len > buf.byteLength) return null;
  return new NativeUint8Array(buf, ptr, len);
}

function instantiateZztCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateZztCoreWasm(coreSource, { maxMemoryBytes });
    if (!check.ok) return check;
    coreDigest = check.digest;
  }

  let mod;
  try {
    mod = isPrecomp ? coreSource : new WebAssembly.Module(coreSource);
  } catch (err) {
    return {
      ok: false,
      code: "wasm_compile_error",
      reason: `failed to compile ZZT core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `defense-in-depth check rejected ${imports.length} WASM imports`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_error",
      reason: `failed to instantiate ZZT core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "ZZT core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "ZZT core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "ZZT core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "zzt_reset",
    "zzt_load_rom",
    "zzt_set_input",
    "zzt_run_frame",
    "zzt_step",
    "zzt_render_fb",
    "zzt_build_screen",
    "zzt_save_state",
    "zzt_load_state",
    "zzt_get_rom_ptr",
    "zzt_get_rom_cap",
    "zzt_get_fb_ptr",
    "zzt_get_fb_len",
    "zzt_get_state_ptr",
    "zzt_get_state_len",
    "zzt_get_screen_chars_ptr",
    "zzt_get_screen_colors_ptr",
    "zzt_get_audio_ptr",
    "zzt_get_audio_count",
    "zzt_get_pc",
    "zzt_get_board_count",
    "zzt_get_health",
    "zzt_get_ammo",
    "zzt_get_gems",
    "zzt_get_torches",
    "zzt_get_score",
    "zzt_get_rng",
    "zzt_get_tick",
    "zzt_get_frame_count",
    "zzt_get_fuel_used",
    "zzt_get_halted",
    "zzt_get_frame_dirty",
    "zzt_get_last_error",
    "zzt_get_is_dark",
    "zzt_get_player_x",
    "zzt_get_player_y",
    "zzt_get_keys_mask",
    "zzt_get_world_name_ptr",
    "zzt_get_world_name_len",
    "zzt_get_board_name_ptr",
    "zzt_get_board_name_len",
    "zzt_get_flag_count",
    "zzt_get_flag_ptr",
    "zzt_get_flag_len",
    "zzt_get_dialog_count",
    "zzt_get_dialog_ptr",
    "zzt_get_dialog_len",
    "zzt_read_byte",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `ZZT core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `ZZT core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, romPtr, romCap, statePtr, stateLen, scrCharsPtr, scrColorsPtr;
  try {
    fbPtr = ex.zzt_get_fb_ptr() >>> 0;
    fbLen = ex.zzt_get_fb_len() >>> 0;
    romPtr = ex.zzt_get_rom_ptr() >>> 0;
    romCap = ex.zzt_get_rom_cap() >>> 0;
    statePtr = ex.zzt_get_state_ptr() >>> 0;
    stateLen = ex.zzt_get_state_len() >>> 0;
    scrCharsPtr = ex.zzt_get_screen_chars_ptr() >>> 0;
    scrColorsPtr = ex.zzt_get_screen_colors_ptr() >>> 0;
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `ABI pointer query trapped: ${safeErrorMessage(err)}` };
  }

  if (fbLen !== ZZT_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid framebuffer bounds (${fbPtr}+${fbLen})` };
  }
  if (romCap < ZZT_MAX_ROM_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid ROM buffer bounds (${romPtr}+${romCap})` };
  }
  if (stateLen === 0 || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid state buffer bounds (${statePtr}+${stateLen})` };
  }
  const scrCells = ZZT_SCREEN_COLS * ZZT_SCREEN_ROWS;
  if (scrCharsPtr + scrCells > memLen || scrColorsPtr + scrCells > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid text screen buffer bounds" };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createZztAdapter(arg = ZZT_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createZztAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = ZZT_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let defaultCoreWasmBytes = null;

  if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createZztAdapter option '${key}'`);
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    const rawCore = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCore !== undefined) {
      hasProvidedCoreBytes = true;
      defaultCoreWasmBytes = rawCore;
    }
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "zzt", "ZZT");
  const maxFuel = descriptor.limits.maxFuelPerFrame;

  let core = null;
  let pinnedCoreBytes = null;
  let pinnedRomBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;

  if (hasProvidedCoreBytes && defaultCoreWasmBytes !== null) {
    if (defaultCoreWasmBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(defaultCoreWasmBytes).length !== 0) {
        throw new Error("Invalid ZZT coreWasmModule: module must have 0 imports");
      }
      pinnedCoreBytes = defaultCoreWasmBytes;
    } else {
      const b = toBytes(defaultCoreWasmBytes);
      if (!b) throw new Error("coreWasmBytes must be a Uint8Array, ArrayBuffer, or WebAssembly.Module");
      const check = validateZztCoreWasm(b, { maxMemoryBytes: ZZT_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) throw new Error(`Invalid ZZT coreWasmBytes: ${check.reason}`);
      pinnedCoreBytes = new NativeUint8Array(b);
    }
  }

  function readCoreString(ptr, len) {
    if (!core || len === 0) return "";
    const view = sliceWasmBytes(core, ptr, len);
    return view ? decodeAsciiBytes(view) : "";
  }

  function readDialogLines() {
    if (!loaded || !core) return [];
    const ex = core.exports;
    const count = ex.zzt_get_dialog_count() >>> 0;
    const out = new Array(count);
    for (let i = 0; i < count; i++) {
      out[i] = readCoreString(ex.zzt_get_dialog_ptr(i) >>> 0, ex.zzt_get_dialog_len(i) >>> 0);
    }
    return out;
  }

  function readFlags() {
    if (!loaded || !core) return [];
    const ex = core.exports;
    const count = ex.zzt_get_flag_count() >>> 0;
    const out = new Array(count);
    for (let i = 0; i < count; i++) {
      out[i] = readCoreString(ex.zzt_get_flag_ptr(i) >>> 0, ex.zzt_get_flag_len(i) >>> 0);
    }
    return out;
  }

  // Both callers require a fresh snapshot, never a view into guest memory.
  // Copy directly from the rendered core once instead of staging another MiB.
  function copyFramebuffer() {
    core.exports.zzt_render_fb();
    const fbPtr = core.exports.zzt_get_fb_ptr() >>> 0;
    const view = sliceWasmBytes(core, fbPtr, ZZT_FB_BYTES);
    if (!view) throw new RangeError("ZZT framebuffer outside WASM memory");
    return new NativeUint8Array(view);
  }

  function loadIntoExistingCore(targetCore, clonedRom, romDigest) {
    const romPtr = targetCore.exports.zzt_get_rom_ptr() >>> 0;
    const romView = sliceWasmBytes(targetCore, romPtr, clonedRom.length);
    if (!romView) {
      lastErrorCode = "abi_bounds_error";
      return { ok: false, code: "abi_bounds_error", reason: "ROM copy out of WASM memory bounds" };
    }
    romView.set(clonedRom);

    let rc;
    try {
      rc = targetCore.exports.zzt_load_rom(clonedRom.length);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: `zzt_load_rom trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const code = decodeCoreError(rc);
      lastErrorCode = code;
      return { ok: false, code, reason: `ZZT core rejected world (${code})` };
    }

    const ex = targetCore.exports;
    const worldName = readCoreString(ex.zzt_get_world_name_ptr() >>> 0, ex.zzt_get_world_name_len() >>> 0);
    const boardCount = ex.zzt_get_board_count() >>> 0;
    return {
      ok: true,
      sha256: romDigest,
      sizeBytes: clonedRom.length,
      worldName,
      boardCount,
    };
  }

  function initFromBytes(rawBytes, coreWasmOverride) {
    const bytes = toBytes(rawBytes);
    if (!bytes) {
      return { ok: false, code: "invalid_input", reason: "ZZT world must be Uint8Array or ArrayBuffer" };
    }
    if (bytes.length > descriptor.limits.maxRomBytes) {
      return {
        ok: false,
        code: "world_too_large",
        reason: `ZZT world ${bytes.length} exceeds ${descriptor.limits.maxRomBytes}`,
      };
    }

    const coreSource = coreWasmOverride !== undefined ? coreWasmOverride : pinnedCoreBytes;
    if (!coreSource) {
      lastErrorCode = "missing_core_wasm";
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "ZZT WASM core bytes (coreWasmBytes or coreWasmModule) must be supplied to createZztAdapter or load()",
      };
    }
    const isPrecomp = coreSource instanceof WebAssembly.Module;
    const coreInput = isPrecomp ? coreSource : toBytes(coreSource);
    if (!coreInput) {
      lastErrorCode = "invalid_input";
      return { ok: false, code: "invalid_input", reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
    }
    const nextCore = instantiateZztCore(coreInput, ZZT_CORE_MAX_MEMORY_BYTES);
    if (!nextCore.ok) {
      lastErrorCode = nextCore.code;
      return nextCore;
    }

    const clonedRom = new NativeUint8Array(bytes);
    const romDigest = sha256Hex(clonedRom);
    const loadRes = loadIntoExistingCore(nextCore, clonedRom, romDigest);
    if (!loadRes.ok) {
      return loadRes;
    }

    core = nextCore;
    pinnedCoreBytes = isPrecomp ? coreInput : new NativeUint8Array(coreInput);
    pinnedRomBytes = clonedRom;
    loadedSha256 = romDigest;
    loaded = true;
    paused = false;
    lastErrorCode = null;
    return loadRes;
  }

  function stepTick() {
    if (!loaded || !core) {
      return { ok: false, code: "not_loaded" };
    }
    const ex = core.exports;
    if (paused) {
      return { ok: true, paused: true, ran: false, frameCount: ex.zzt_get_frame_count() >>> 0 };
    }
    if (ex.zzt_get_halted() !== 0) {
      const errId = ex.zzt_get_last_error() >>> 0;
      const errCode = errId !== 0 ? decodeCoreError(errId) : null;
      return {
        ok: errCode === null,
        halted: true,
        ran: false,
        code: errCode,
        frameCount: ex.zzt_get_frame_count() >>> 0,
      };
    }

    let rc;
    try {
      rc = ex.zzt_run_frame(maxFuel);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return {
        ok: false,
        code: "wasm_trap",
        reason: `zzt_run_frame trapped: ${safeErrorMessage(err)}`,
        fuelUsed: ex.zzt_get_fuel_used() >>> 0,
        frameCount: ex.zzt_get_frame_count() >>> 0,
      };
    }

    const fuelUsed = ex.zzt_get_fuel_used() >>> 0;
    const frameCount = ex.zzt_get_frame_count() >>> 0;
    if (rc !== 0) {
      const code = decodeCoreError(rc);
      lastErrorCode = code;
      return { ok: false, code, fuelUsed, frameCount };
    }

    return {
      ok: true,
      ran: true,
      frameCount,
      fuelUsed,
      frameDirty: ex.zzt_get_frame_dirty() !== 0,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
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
      const coreOverride =
        meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
      const res = initFromBytes(rawBytes, coreOverride);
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
      if (!loaded || !core || paused || core.exports.zzt_get_halted() !== 0) {
        return { ok: true, ticked: false, paused };
      }
      return { ok: true, ticked: true, frameCount: core.exports.zzt_get_frame_count() >>> 0 };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      const ex = core.exports;
      if (input.dir === "up" || input.dir === "north") ex.zzt_set_input(1);
      else if (input.dir === "down" || input.dir === "south") ex.zzt_set_input(2);
      else if (input.dir === "left" || input.dir === "west") ex.zzt_set_input(3);
      else if (input.dir === "right" || input.dir === "east") ex.zzt_set_input(4);
    },
    keyDown(key) {
      if (!loaded || !core) return false;
      const ex = core.exports;
      if (key === "ArrowUp" || key === "w" || key === "W") { ex.zzt_set_input(1); return true; }
      if (key === "ArrowDown" || key === "s" || key === "S") { ex.zzt_set_input(2); return true; }
      if (key === "ArrowLeft" || key === "a" || key === "A") { ex.zzt_set_input(3); return true; }
      if (key === "ArrowRight" || key === "d" || key === "D") { ex.zzt_set_input(4); return true; }
      return false;
    },
    keyUp() {
      return false;
    },
    sendText(text) {
      if (!loaded || !core || typeof text !== "string") return { ok: false, reason: "no world loaded" };
      const clean = text.trim().toLowerCase();
      const ex = core.exports;
      if (clean === "n" || clean === "north" || clean === "up") { ex.zzt_set_input(1); return { ok: true }; }
      if (clean === "s" || clean === "south" || clean === "down") { ex.zzt_set_input(2); return { ok: true }; }
      if (clean === "w" || clean === "west" || clean === "left") { ex.zzt_set_input(3); return { ok: true }; }
      if (clean === "e" || clean === "east" || clean === "right") { ex.zzt_set_input(4); return { ok: true }; }
      return { ok: false, reason: "unrecognized direction text" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: ZZT_WIDTH, height: ZZT_HEIGHT, rgba: new NativeUint8Array(ZZT_FB_BYTES), dirty: false };
      }
      return {
        width: ZZT_WIDTH,
        height: ZZT_HEIGHT,
        rgba: copyFramebuffer(),
        dirty: core.exports.zzt_get_frame_dirty() !== 0,
      };
    },
    getTextScreen() {
      if (!loaded || !core) {
        return {
          width: ZZT_SCREEN_COLS,
          height: ZZT_SCREEN_ROWS,
          lines: Array(ZZT_SCREEN_ROWS).fill(" ".repeat(ZZT_SCREEN_COLS)),
          boardName: "",
          dialog: [],
        };
      }
      const ex = core.exports;
      ex.zzt_build_screen();
      const charsPtr = ex.zzt_get_screen_chars_ptr() >>> 0;
      const charsView = sliceWasmBytes(core, charsPtr, ZZT_SCREEN_COLS * ZZT_SCREEN_ROWS);
      const lines = new Array(ZZT_SCREEN_ROWS);
      for (let r = 0; r < ZZT_SCREEN_ROWS; r++) {
        let s = "";
        const base = r * ZZT_SCREEN_COLS;
        for (let c = 0; c < ZZT_SCREEN_COLS; c++) {
          const code = charsView ? charsView[base + c] : 0x20;
          s += code >= 0x20 && code <= 0x7e ? String.fromCharCode(code) : " ";
        }
        lines[r] = s;
      }
      return {
        width: ZZT_SCREEN_COLS,
        height: ZZT_SCREEN_ROWS,
        lines,
        boardName: readCoreString(ex.zzt_get_board_name_ptr() >>> 0, ex.zzt_get_board_name_len() >>> 0),
        dialog: readDialogLines(),
      };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedRomBytes || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no ZZT world pinned to reset" };
      }
      const res = loadIntoExistingCore(core, pinnedRomBytes, loadedSha256);
      if (!res.ok) return res;
      paused = false;
      lastErrorCode = null;
      return { ...res, cartId: loadedCartId };
    },
    eject() {
      core = null;
      pinnedRomBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active ZZT world to snapshot" };
      }
      const ex = core.exports;
      let stateLen;
      try {
        stateLen = ex.zzt_save_state() >>> 0;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `zzt_save_state trapped: ${safeErrorMessage(err)}` };
      }
      const statePtr = ex.zzt_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to read saved state buffer" };
      }
      const stateCopy = new NativeUint8Array(stateView);
      const stateSha256 = sha256Hex(stateCopy);
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: encodeBase64(stateCopy),
          stateSha256,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching ZZT world before restoring" };
      }
      const snap = snapshotPlainValueOnce(envelope, 0, new Set(), { nodes: 0 });
      if (!snap.ok) {
        lastErrorCode = snap.code;
        return snap;
      }
      const cleanEnv = snap.value;

      const check = validateSaveEnvelope(cleanEnv, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      const env = check.value || cleanEnv;
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported ZZT save version ${env.stateVersion}` };
      }

      const payload = env.payload;
      if (!payload || typeof payload !== "object" || typeof payload.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "ZZT save payload invalid" };
      }
      if (typeof payload.stateBase64 !== "string" || !isCanonicalBase64(payload.stateBase64)) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "stateBase64 is not canonical RFC 4648 base64" };
      }
      const ex = core.exports;
      const stateCap = ex.zzt_get_state_len() >>> 0;
      const maxBase64Len = Math.ceil(stateCap / 3) * 4;
      if (payload.stateBase64.length > maxBase64Len) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "stateBase64 exceeds state capacity" };
      }
      const decoded = decodeBase64(payload.stateBase64);
      if (!decoded || decoded.length === 0 || decoded.length > stateCap) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "decoded state length invalid" };
      }
      if (typeof payload.stateSha256 === "string" && sha256Hex(decoded) !== payload.stateSha256) {
        lastErrorCode = "state_checksum_mismatch";
        return { ok: false, code: "state_checksum_mismatch", reason: "state payload SHA-256 mismatch" };
      }

      // Backup current state for atomic rollback on failure.
      const statePtr = ex.zzt_get_state_ptr() >>> 0;
      const backupLen = ex.zzt_save_state() >>> 0;
      const backupView = sliceWasmBytes(core, statePtr, backupLen);
      if (!backupView || backupLen === 0) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to backup current state" };
      }
      const backupBytes = new NativeUint8Array(backupView);
      const prevPaused = paused;

      const targetView = sliceWasmBytes(core, statePtr, decoded.length);
      if (!targetView) {
        return { ok: false, code: "abi_bounds_error", reason: "state buffer out of bounds" };
      }
      targetView.set(decoded);
      let rc;
      try {
        rc = ex.zzt_load_state(decoded.length);
      } catch (err) {
        const rbView = sliceWasmBytes(core, statePtr, backupBytes.length);
        if (rbView) {
          rbView.set(backupBytes);
          ex.zzt_load_state(backupBytes.length);
        }
        paused = prevPaused;
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `zzt_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        const rbView = sliceWasmBytes(core, statePtr, backupBytes.length);
        if (rbView) {
          rbView.set(backupBytes);
          ex.zzt_load_state(backupBytes.length);
        }
        paused = prevPaused;
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `ZZT core rejected saved state (${errCode})` };
      }

      paused = payload.paused;
      const restoredErr = ex.zzt_get_last_error() >>> 0;
      lastErrorCode = restoredErr !== 0 ? decodeCoreError(restoredErr) : null;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = loaded && core ? core.exports : null;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: ex ? ex.zzt_get_frame_count() >>> 0 : 0,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: ex ? ex.zzt_get_fuel_used() >>> 0 : 0,
        memBytes: ex ? (ex.zzt_get_board_count() >>> 0) * ZZT_TILES_PER_BOARD * 2 : 0,
        cycles: ex ? ex.zzt_get_tick() >>> 0 : 0,
        pc: ex ? ex.zzt_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: ex ? ex.zzt_get_halted() !== 0 : false,
        frameDirty: ex ? ex.zzt_get_frame_dirty() !== 0 : false,
        audioEvents: ex ? ex.zzt_get_audio_count() >>> 0 : 0,
        paused,
        loaded,
        stepMode: "turn",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getAudioEvents() {
      if (!loaded || !core) return Object.freeze([]);
      const ex = core.exports;
      const count = ex.zzt_get_audio_count() >>> 0;
      if (count === 0) return Object.freeze([]);
      const ptr = ex.zzt_get_audio_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, count * AUDIO_EVENT_BYTES);
      if (!bytes) return Object.freeze([]);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const base = i * AUDIO_EVENT_BYTES;
        const evTick = dv.getUint32(base, true);
        const mmlLen = Math.min(64, dv.getUint8(base + 4));
        const mml = decodeAsciiBytes(bytes.subarray(base + 8, base + 8 + mmlLen));
        out[i] = Object.freeze({ tick: evTick, mml });
      }
      return Object.freeze(out);
    },
    getWorldState() {
      if (!loaded || !core) return null;
      const ex = core.exports;
      const keysMask = ex.zzt_get_keys_mask() >>> 0;
      const keysArr = new Array(7);
      for (let i = 0; i < 7; i++) {
        keysArr[i] = (keysMask & (1 << i)) !== 0;
      }
      return Object.freeze({
        worldName: readCoreString(ex.zzt_get_world_name_ptr() >>> 0, ex.zzt_get_world_name_len() >>> 0),
        boardIndex: ex.zzt_get_pc() >>> 0,
        boardName: readCoreString(ex.zzt_get_board_name_ptr() >>> 0, ex.zzt_get_board_name_len() >>> 0),
        boardCount: ex.zzt_get_board_count() >>> 0,
        health: ex.zzt_get_health() | 0,
        ammo: ex.zzt_get_ammo() | 0,
        gems: ex.zzt_get_gems() | 0,
        score: ex.zzt_get_score() | 0,
        keys: Object.freeze(keysArr),
        flags: Object.freeze(readFlags()),
        dialog: Object.freeze(readDialogLines()),
        playerX: ex.zzt_get_player_x() >>> 0,
        playerY: ex.zzt_get_player_y() >>> 0,
      });
    },
    getDebugState() {
      if (!loaded || !core) {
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
      const ex = core.exports;
      const curBoard = ex.zzt_get_pc() >>> 0;
      const bCount = ex.zzt_get_board_count() >>> 0;
      const boardBytes = ZZT_TILES_PER_BOARD * 2;
      const totalSize = bCount * boardBytes;
      const curBase = curBoard * boardBytes;
      return {
        pc: curBoard,
        registers: {
          boardIndex: curBoard,
          boardCount: bCount,
          health: ex.zzt_get_health() | 0,
          ammo: ex.zzt_get_ammo() | 0,
          gems: ex.zzt_get_gems() | 0,
          torches: ex.zzt_get_torches() | 0,
          score: ex.zzt_get_score() | 0,
          playerX: ex.zzt_get_player_x() >>> 0,
          playerY: ex.zzt_get_player_y() >>> 0,
          rng: ex.zzt_get_rng() >>> 0,
        },
        flags: {
          halted: ex.zzt_get_halted() !== 0,
          isDark: ex.zzt_get_is_dark() !== 0,
          activeFlags: ex.zzt_get_flag_count() >>> 0,
          paused,
        },
        cycleCount: ex.zzt_get_tick() >>> 0,
        frameCount: ex.zzt_get_frame_count() >>> 0,
        memorySize: totalSize,
        regions:
          bCount > 0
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
      if (!loaded || !core) return new NativeUint8Array(0);
      const ex = core.exports;
      const totalSize = (ex.zzt_get_board_count() >>> 0) * ZZT_TILES_PER_BOARD * 2;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new NativeUint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      const out = new NativeUint8Array(end - start);
      for (let i = 0; i < out.length; i++) {
        out[i] = ex.zzt_read_byte(start + i) & 0xff;
      }
      return out;
    },
    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      const ex = core.exports;
      const boardCount = ex.zzt_get_board_count() >>> 0;
      const boardBytes = ZZT_TILES_PER_BOARD * 2;
      const totalSize = boardCount * boardBytes;
      if (offset < 0 || offset >= totalSize) return false;
      try {
        const stateLen = ex.zzt_save_state() >>> 0;
        if (stateLen === 0) return false;
        const statePtr = ex.zzt_get_state_ptr() >>> 0;
        if (statePtr + stateLen > core.memory.buffer.byteLength) return false;
        const buf = new NativeUint8Array(core.memory.buffer, statePtr, stateLen);
        let pos = 64 + 7;
        if (pos >= stateLen) return false;
        pos += 1 + buf[pos]; // world_name
        if (pos >= stateLen) return false;
        pos += 1 + buf[pos]; // status_message
        if (pos >= stateLen) return false;
        const flagCount = buf[pos++];
        for (let i = 0; i < flagCount; i++) {
          if (pos >= stateLen) return false;
          pos += 1 + buf[pos];
        }
        if (pos >= stateLen) return false;
        const dialogCount = buf[pos++];
        for (let i = 0; i < dialogCount; i++) {
          if (pos >= stateLen) return false;
          pos += 1 + buf[pos];
        }
        if (pos + 2 > stateLen) return false;
        const audioCount = buf[pos] | (buf[pos + 1] << 8);
        pos += 2;
        for (let i = 0; i < audioCount; i++) {
          pos += 4;
          if (pos >= stateLen) return false;
          pos += 1 + buf[pos];
        }
        const targetBoard = Math.floor(offset / boardBytes);
        const within = offset % boardBytes;
        for (let b = 0; b <= targetBoard; b++) {
          if (pos >= stateLen) return false;
          pos += 1 + buf[pos]; // board name
          if (pos >= stateLen) return false;
          pos += 1 + buf[pos]; // board message
          pos += 4 + 5 + 2; // exits + 5 bytes + time_limit
          if (pos + 2 > stateLen) return false;
          const statCount = buf[pos] | (buf[pos + 1] << 8);
          pos += 2;
          if (pos + boardBytes > stateLen) return false;
          if (b === targetBoard) {
            buf[pos + within] = byte & 0xff;
            return (ex.zzt_load_state(stateLen) >>> 0) === 0;
          }
          pos += boardBytes;
          for (let s = 0; s < statCount; s++) {
            pos += 33;
            if (pos >= stateLen) return false;
            pos += 1 + buf[pos];
          }
        }
        return false;
      } catch {
        return false;
      }
    },
    getVramSnapshot() {
      if (!loaded || !core) {
        return {
          width: ZZT_WIDTH,
          height: ZZT_HEIGHT,
          pixels: new NativeUint8Array(0),
        };
      }
      return {
        width: ZZT_WIDTH,
        height: ZZT_HEIGHT,
        pixels: copyFramebuffer(),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "zzt",
    "ZZT",
    ZZT_SYSTEM_DESCRIPTOR
  );
  const coreWasmModule =
    extraOpts && typeof extraOpts === "object" && extraOpts.coreWasmModule !== undefined
      ? extraOpts.coreWasmModule
      : options && typeof options === "object" && options.coreWasmModule !== undefined
        ? options.coreWasmModule
        : undefined;
  const coreWasmBytes =
    extraOpts && typeof extraOpts === "object" && extraOpts.coreWasmBytes !== undefined
      ? extraOpts.coreWasmBytes
      : options && typeof options === "object" && options.coreWasmBytes !== undefined
        ? options.coreWasmBytes
        : undefined;
  if (coreWasmModule !== undefined) {
    return createZztAdapter({ systemDescriptor: descriptor, coreWasmModule });
  }
  if (coreWasmBytes !== undefined) {
    return createZztAdapter({ systemDescriptor: descriptor, coreWasmBytes });
  }
  return createZztAdapter(descriptor);
}
