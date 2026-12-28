// Clean-room bounded PICO-8-compatible runtime adapter (Contract #3, Epic #31813 / #31699).
//
// Implements a clean-room PICO-8-compatible fantasy console from public docs:
// - Zero official PICO-8 binary/runtime, zero BBS scraper, zero fake-08 ao.{c,h}
// - Clean-room midpoint ellipse rasterizer for oval / ovalfill (no CC-BY-SA code)
// - .p8 text cartridge parser (__lua__, __gfx__, __gff__, __map__, __sfx__,
//   __music__, __label__) with strict hex validation and #include rejection
// - .p8.png structural validator with strict IHDR/IDAT anti-bomb caps that fails
//   closed with honest unsupported_p8_png / decompression_bomb / invalid_png
// - 128x128 16-color indexed framebuffer decoded to RGBA with pal() & palt()
// - Sandboxed PICO-8 Lua-subset interpreter (Map-backed tables, zero prototype
//   exposure, and zero dynamic code generation or ambient host/network APIs)
// - 32 KiB bounded RAM, 64 x 32-bit cartdata saved in id.vm-save/v1
// - Clean-room 3x5 ASCII bitmap font (4x6 cell spacing).

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 128;
const HEIGHT = 128;
const FB_PIXELS = WIDTH * HEIGHT;
const MAX_ROM_BYTES = 262144;
const RAM_BYTES = 32768;
const CARTDATA_SLOTS = 64;
const SPRITES_BYTES = WIDTH * HEIGHT; // 1 nibble per byte (0..15) for crisp indexing
const FLAGS_BYTES = 256;
const MAP_WIDTH = 128;
const MAP_HEIGHT = 64; // rows 0..31 from __map__, rows 32..63 shared with __gfx__ bottom half
const MAP_BYTES = MAP_WIDTH * MAP_HEIGHT;
const MAX_PNG_DIM = 4096;
const MAX_PNG_IDAT_BYTES = 262144;
const MAX_PNG_UNCOMPRESSED_BYTES = 4 * 1024 * 1024;
const MAX_PNG_COMPRESSION_RATIO = 200;

const MAX_CALL_DEPTH = 64;
const MAX_AST_DEPTH = 64;
const MAX_TOKENS = 65536;
const MAX_TABLE_ENTRIES = 4096;
const MAX_TOTAL_TABLE_ENTRIES = 16384;
const MAX_STRING_BYTES = 16384;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_AUDIO_EVENTS = 256;
const MAX_TRACE_ENTRIES = 64;
const MAX_TRACE_BYTES = 256;

const PNG_SIG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

// Fixed 16-color PICO-8-compatible RGB palette.
const PICO8_PALETTE = new Uint8Array([
  0x00, 0x00, 0x00, // 0 black
  0x1d, 0x2b, 0x53, // 1 dark blue
  0x7e, 0x25, 0x53, // 2 dark purple
  0x00, 0x87, 0x51, // 3 dark green
  0xab, 0x52, 0x36, // 4 brown
  0x5f, 0x57, 0x4f, // 5 dark gray
  0xc2, 0xc3, 0xc7, // 6 light gray
  0xff, 0xf1, 0xe8, // 7 white
  0xff, 0x00, 0x4d, // 8 red
  0xff, 0xa3, 0x00, // 9 orange
  0xff, 0xec, 0x27, // 10 yellow
  0x00, 0xe4, 0x36, // 11 green
  0x29, 0xad, 0xff, // 12 blue
  0x83, 0x76, 0x9c, // 13 indigo
  0xff, 0x77, 0xa8, // 14 pink
  0xff, 0xcc, 0xaa, // 15 peach
]);

const KEY_TO_BTN = Object.freeze({
  ArrowLeft: 0,
  ArrowRight: 1,
  ArrowUp: 2,
  ArrowDown: 3,
  z: 4, Z: 4, c: 4, C: 4, n: 4, N: 4,
  x: 5, X: 5, v: 5, V: 5, m: 5, M: 5,
});

// Clean-room 3x5 ASCII bitmap font rendered on a 4x6 cell grid (MSB = bit 2).
const FONT_3X5 = Object.freeze({
  0x20: [0, 0, 0, 0, 0],
  0x21: [2, 2, 2, 0, 2],
  0x22: [5, 5, 0, 0, 0],
  0x23: [5, 7, 5, 7, 5],
  0x24: [3, 6, 2, 3, 6],
  0x25: [5, 1, 2, 4, 5],
  0x26: [2, 5, 2, 5, 3],
  0x27: [2, 2, 0, 0, 0],
  0x28: [1, 2, 2, 2, 1],
  0x29: [4, 2, 2, 2, 4],
  0x2a: [0, 5, 2, 5, 0],
  0x2b: [0, 2, 7, 2, 0],
  0x2c: [0, 0, 0, 2, 4],
  0x2d: [0, 0, 7, 0, 0],
  0x2e: [0, 0, 0, 0, 2],
  0x2f: [1, 1, 2, 4, 4],
  0x30: [7, 5, 5, 5, 7],
  0x31: [2, 6, 2, 2, 7],
  0x32: [7, 1, 7, 4, 7],
  0x33: [7, 1, 3, 1, 7],
  0x34: [5, 5, 7, 1, 1],
  0x35: [7, 4, 7, 1, 7],
  0x36: [7, 4, 7, 5, 7],
  0x37: [7, 1, 1, 2, 2],
  0x38: [7, 5, 7, 5, 7],
  0x39: [7, 5, 7, 1, 7],
  0x3a: [0, 2, 0, 2, 0],
  0x3b: [0, 2, 0, 2, 4],
  0x3c: [1, 2, 4, 2, 1],
  0x3d: [0, 7, 0, 7, 0],
  0x3e: [4, 2, 1, 2, 4],
  0x3f: [7, 1, 3, 0, 2],
  0x40: [7, 5, 7, 4, 7],
  0x41: [2, 5, 7, 5, 5],
  0x42: [6, 5, 6, 5, 6],
  0x43: [7, 4, 4, 4, 7],
  0x44: [6, 5, 5, 5, 6],
  0x45: [7, 4, 6, 4, 7],
  0x46: [7, 4, 6, 4, 4],
  0x47: [7, 4, 5, 5, 7],
  0x48: [5, 5, 7, 5, 5],
  0x49: [7, 2, 2, 2, 7],
  0x4a: [1, 1, 1, 5, 7],
  0x4b: [5, 5, 6, 5, 5],
  0x4c: [4, 4, 4, 4, 7],
  0x4d: [5, 7, 7, 5, 5],
  0x4e: [5, 7, 7, 7, 5],
  0x4f: [7, 5, 5, 5, 7],
  0x50: [7, 5, 7, 4, 4],
  0x51: [7, 5, 5, 7, 1],
  0x52: [6, 5, 6, 5, 5],
  0x53: [7, 4, 7, 1, 7],
  0x54: [7, 2, 2, 2, 2],
  0x55: [5, 5, 5, 5, 7],
  0x56: [5, 5, 5, 5, 2],
  0x57: [5, 5, 7, 7, 5],
  0x58: [5, 5, 2, 5, 5],
  0x59: [5, 5, 2, 2, 2],
  0x5a: [7, 1, 2, 4, 7],
  0x5b: [6, 4, 4, 4, 6],
  0x5c: [4, 4, 2, 1, 1],
  0x5d: [3, 1, 1, 1, 3],
  0x5e: [2, 5, 0, 0, 0],
  0x5f: [0, 0, 0, 0, 7],
  0x60: [4, 2, 0, 0, 0],
  0x7b: [3, 2, 4, 2, 3],
  0x7c: [2, 2, 2, 2, 2],
  0x7d: [6, 2, 1, 2, 6],
  0x7e: [0, 2, 5, 0, 0],
});

export const PICO8_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "pico8",
  profileId: "pico8-v1",
  displayName: "PICO-8-compatible",
  runtimeId: "pico8-lua-subset",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "PICO-8",
    tier: "clean-room-subset",
    guestFormat: "PICO-8 text cartridge (.p8)",
    scope:
      "Clean-room sandboxed PICO-8 Lua-subset interpreter for .p8 text carts (128x128 16-color, 32 KiB RAM, muted-metadata audio). Fails closed on .p8.png and #include; no official PICO-8 binary or BBS access. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/pico8.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/pico8.mjs",
  status: "active",
  extensions: [".p8"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: RAM_BYTES,
    maxFuelPerFrame: DEFAULT_MAX_FUEL,
    targetHz: 30,
    width: WIDTH,
    height: HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-2"],
    stepMode: "frame",
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://www.lexaloffle.com/dl/docs/pico-8_manual.html",
    revision: "clean-room-spec-v1",
    noticesPath: "pkgs/id-explorer/platforms/notices/pico8.json",
  },
  cabinetRoute: "/try/system/pico8/",
});

function bytesToBase64(bytes) {
  let binary = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    binary += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(binary);
}

function base64ToBytes(b64) {
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  return null;
}

function isPngSignature(bytes) {
  if (bytes.length < 8) return false;
  for (let i = 0; i < 8; i++) if (bytes[i] !== PNG_SIG[i]) return false;
  return true;
}

function readU32BE(bytes, off) {
  return ((bytes[off] << 24) | (bytes[off + 1] << 16) | (bytes[off + 2] << 8) | bytes[off + 3]) >>> 0;
}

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

function validatePngContainer(bytes) {
  if (bytes.length < 8 + 12 + 13) {
    return { ok: false, code: "invalid_png", reason: "truncated PNG container" };
  }
  let off = 8;
  let sawIhdr = false;
  let sawIend = false;
  let totalIdat = 0;
  let ihdrWidth = 0;
  let ihdrHeight = 0;
  let ihdrBitDepth = 0;
  let ihdrColorType = 0;

  while (off < bytes.length) {
    if (off + 8 > bytes.length) {
      return { ok: false, code: "invalid_png", reason: `truncated PNG chunk header at byte ${off}` };
    }
    const len = readU32BE(bytes, off);
    const typeOff = off + 4;
    const type = String.fromCharCode(bytes[typeOff], bytes[typeOff + 1], bytes[typeOff + 2], bytes[typeOff + 3]);
    off += 8;
    if (len > bytes.length - off || bytes.length - off - len < 4) {
      return { ok: false, code: "invalid_png", reason: `truncated PNG chunk '${type}' declaring ${len} bytes` };
    }
    const dataOff = off;
    const crcOff = off + len;
    const actualCrc = crc32(bytes, typeOff, crcOff);
    const expectedCrc = readU32BE(bytes, crcOff);
    if (actualCrc !== expectedCrc) {
      return { ok: false, code: "invalid_png", reason: `PNG chunk '${type}' CRC32 mismatch` };
    }
    off = crcOff + 4;

    if (!sawIhdr) {
      if (type !== "IHDR" || len !== 13) {
        return { ok: false, code: "invalid_png", reason: "first PNG chunk must be 13-byte IHDR" };
      }
      ihdrWidth = readU32BE(bytes, dataOff);
      ihdrHeight = readU32BE(bytes, dataOff + 4);
      ihdrBitDepth = bytes[dataOff + 8];
      ihdrColorType = bytes[dataOff + 9];
      const compression = bytes[dataOff + 10];
      const filter = bytes[dataOff + 11];
      const interlace = bytes[dataOff + 12];
      if (ihdrWidth === 0 || ihdrHeight === 0 || compression !== 0 || filter !== 0 || (interlace !== 0 && interlace !== 1)) {
        return { ok: false, code: "invalid_png", reason: "invalid PNG IHDR dimensions or flags" };
      }
      const validDepths = {
        0: [1, 2, 4, 8, 16],
        2: [8, 16],
        3: [1, 2, 4, 8],
        4: [8, 16],
        6: [8, 16],
      }[ihdrColorType];
      if (!validDepths || !validDepths.includes(ihdrBitDepth)) {
        return { ok: false, code: "invalid_png", reason: `invalid PNG colorType/bitDepth (${ihdrColorType}/${ihdrBitDepth})` };
      }
      sawIhdr = true;
    } else if (type === "IHDR") {
      return { ok: false, code: "invalid_png", reason: "duplicate PNG IHDR chunk" };
    } else if (type === "IDAT") {
      totalIdat += len;
      if (totalIdat > MAX_PNG_IDAT_BYTES) {
        return { ok: false, code: "decompression_bomb", reason: `PNG IDAT exceeds cap (${MAX_PNG_IDAT_BYTES} bytes)` };
      }
    } else if (type === "IEND") {
      if (off !== bytes.length) {
        return { ok: false, code: "invalid_png", reason: `unexpected trailing bytes after PNG IEND chunk (${bytes.length - off} bytes)` };
      }
      sawIend = true;
      break;
    }
  }

  if (!sawIhdr || !sawIend) {
    return { ok: false, code: "invalid_png", reason: "PNG container missing required IHDR or IEND chunk" };
  }
  if (totalIdat === 0) {
    return { ok: false, code: "invalid_png", reason: "PNG container contains no IDAT payload" };
  }
  const channels = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 }[ihdrColorType];
  const bytesPerRow = Math.ceil((ihdrWidth * channels * ihdrBitDepth) / 8) + 1;
  const estUncompressed = ihdrHeight * bytesPerRow;
  if (
    ihdrWidth > MAX_PNG_DIM ||
    ihdrHeight > MAX_PNG_DIM ||
    estUncompressed > MAX_PNG_UNCOMPRESSED_BYTES ||
    estUncompressed / Math.max(1, totalIdat) > MAX_PNG_COMPRESSION_RATIO
  ) {
    return {
      ok: false,
      code: "decompression_bomb",
      reason: `PNG declares excessive uncompressed size (${ihdrWidth}x${ihdrHeight} ~= ${estUncompressed} bytes vs ${totalIdat} IDAT bytes)`,
    };
  }
  return {
    ok: false,
    code: "unsupported_p8_png",
    reason: ".p8.png cartridges are not supported in the clean-room adapter; provide a .p8 text cartridge",
  };
}

function stripLuaCommentsAndStrings(src) {
  let out = "";
  let i = 0;
  const n = src.length;

  function matchLongBracket(start) {
    if (src[start] !== "[") return -1;
    let eq = 0;
    let p = start + 1;
    while (p < n && src[p] === "=") { eq += 1; p += 1; }
    return src[p] === "[" ? eq : -1;
  }

  function skipLongBracket(start, eq) {
    const closer = "]" + "=".repeat(eq) + "]";
    const endIdx = src.indexOf(closer, start + eq + 2);
    return endIdx < 0 ? n : endIdx + closer.length;
  }

  while (i < n) {
    const ch = src[i];
    if (ch === "-" && src[i + 1] === "-") {
      const eq = matchLongBracket(i + 2);
      if (eq >= 0) {
        i = skipLongBracket(i + 2, eq);
      } else {
        while (i < n && src[i] !== "\n") i += 1;
      }
      out += " ";
    } else if (ch === "/" && src[i + 1] === "/") {
      while (i < n && src[i] !== "\n") i += 1;
      out += " ";
    } else if (ch === '"' || ch === "'") {
      const q = ch;
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === "\\") i += 2;
        else i += 1;
      }
      i += 1;
      out += '""';
    } else if (ch === "[") {
      const eq = matchLongBracket(i);
      if (eq >= 0) {
        i = skipLongBracket(i, eq);
        out += '""';
      } else {
        out += ch;
        i += 1;
      }
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

export function parseP8Cartridge(rawInput, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "cartridge must be a Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "PICO-8 cartridge is empty" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "rom_too_large", reason: `PICO-8 cartridge exceeds ${maxRomBytes} bytes` };
  }
  if (isPngSignature(bytes)) {
    return validatePngContainer(bytes);
  }

  const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes).replace(/^\uFEFF/, "");
  const lines = text.split(/\r?\n/);
  const firstLine = (lines[0] || "").trim().toLowerCase();
  if (!firstLine.startsWith("pico-8 cartridge")) {
    return { ok: false, code: "invalid_header", reason: "missing 'pico-8 cartridge' header" };
  }
  const secondLine = (lines[1] || "").trim().toLowerCase();
  if (!/^version\s+\d+\s*$/.test(secondLine)) {
    return { ok: false, code: "invalid_header", reason: "missing 'version <n>' line in .p8 header" };
  }

  const sections = new Map();
  let current = null;
  const knownSections = new Set(["__lua__", "__gfx__", "__gff__", "__map__", "__sfx__", "__music__", "__label__"]);
  for (let i = 2; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (knownSections.has(trimmed)) {
      current = trimmed;
      if (!sections.has(current)) sections.set(current, []);
      continue;
    }
    if (current) sections.get(current).push(lines[i]);
  }

  const hexSectionRules = [
    ["__gfx__", 128, 128],
    ["__gff__", 2, 256],
    ["__map__", 32, 256],
    ["__label__", 128, 128],
  ];
  for (const [sec, maxRows, maxCols] of hexSectionRules) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r++) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (r >= maxRows || ln.length > maxCols || !/^[0-9a-fA-F]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }
  for (const sec of ["__sfx__", "__music__"]) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r++) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (!/^[0-9a-fA-F\s]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }

  const luaLines = sections.get("__lua__") || [];
  const source = luaLines.join("\n");
  const stripped = stripLuaCommentsAndStrings(source);
  if (/#include\b/.test(stripped)) {
    return {
      ok: false,
      code: "unsupported_multicart",
      reason: "#include multi-cart references are not supported in the clean-room adapter",
    };
  }

  // Decode __gfx__ (128x128 4-bit nibbles, one pixel per byte in sprite sheet).
  const sprites = new Uint8Array(SPRITES_BYTES);
  const gfxLines = sections.get("__gfx__") || [];
  for (let y = 0; y < Math.min(128, gfxLines.length); y++) {
    const ln = gfxLines[y].trim();
    for (let x = 0; x < Math.min(128, ln.length); x++) {
      sprites[y * 128 + x] = parseInt(ln[x], 16) & 0x0f;
    }
  }

  // Decode __gff__ (256 flag bytes).
  const flags = new Uint8Array(FLAGS_BYTES);
  const gffLines = sections.get("__gff__") || [];
  let flagIdx = 0;
  for (let r = 0; r < Math.min(2, gffLines.length); r++) {
    const ln = gffLines[r].trim();
    for (let c = 0; c + 1 < ln.length && flagIdx < FLAGS_BYTES; c += 2) {
      flags[flagIdx++] = parseInt(ln.slice(c, c + 2), 16) & 0xff;
    }
  }

  // Decode __map__ (128x32 tile indices; bottom half of __gfx__ shares rows 32..63).
  const map = new Uint8Array(MAP_BYTES);
  const mapLines = sections.get("__map__") || [];
  for (let y = 0; y < Math.min(32, mapLines.length); y++) {
    const ln = mapLines[y].trim();
    for (let x = 0; x < 128 && x * 2 + 1 < ln.length; x++) {
      map[y * MAP_WIDTH + x] = parseInt(ln.slice(x * 2, x * 2 + 2), 16) & 0xff;
    }
  }
  for (let y = 64; y < 128; y++) {
    const mapRow = 32 + Math.floor((y - 64) / 2);
    const colBase = (y & 1) * 64;
    for (let x = 0; x < 64; x++) {
      const lo = sprites[y * 128 + x * 2] & 0x0f;
      const hi = sprites[y * 128 + x * 2 + 1] & 0x0f;
      map[mapRow * MAP_WIDTH + colBase + x] = (hi << 4) | lo;
    }
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    source,
    sprites,
    flags,
    map,
    sfxCount: (sections.get("__sfx__") || []).filter((l) => l.trim().length > 0).length,
    musicCount: (sections.get("__music__") || []).filter((l) => l.trim().length > 0).length,
  };
}

// ---------- Clean-room Midpoint Ellipse Algorithm ----------
// Derived directly from the integer midpoint ellipse equation:
//   (x/rx)^2 + (y/ry)^2 = 1
// Region 1 steps x while 2*ry^2*x < 2*rx^2*y; Region 2 steps y down to 0.
// Supports arbitrary corner order and exact odd/even bounding boxes.
function rasterizeEllipse(x0, y0, x1, y1, filled, putPix, drawHLine, bounds) {
  if (!Number.isFinite(x0) || !Number.isFinite(y0) || !Number.isFinite(x1) || !Number.isFinite(y1)) return;
  const lx = Math.floor(Math.min(x0, x1));
  const rxEdge = Math.floor(Math.max(x0, x1));
  const ty = Math.floor(Math.min(y0, y1));
  const by = Math.floor(Math.max(y0, y1));

  if (bounds && (rxEdge < bounds.minX || lx > bounds.maxX || by < bounds.minY || ty > bounds.maxY)) {
    return;
  }

  const w = rxEdge - lx;
  const h = by - ty;

  if (w === 0 && h === 0) {
    putPix(lx, ty);
    return;
  }
  if (h === 0) {
    drawHLine(lx, rxEdge, ty);
    return;
  }
  if (w === 0) {
    const sy = bounds ? Math.max(ty, bounds.minY) : ty;
    const ey = bounds ? Math.min(by, bounds.maxY) : by;
    for (let y = sy; y <= ey; y++) putPix(lx, y);
    return;
  }

  const a = Math.floor(w / 2);
  const b = Math.floor(h / 2);
  const MAX_MIDPOINT_AXIS = Math.max(WIDTH, HEIGHT) * 2;
  if (a > MAX_MIDPOINT_AXIS || b > MAX_MIDPOINT_AXIS) {
    // Huge semi-axis path: clip strictly to visible bounds in O(W + H) using the ellipse equation.
    const cx = (lx + rxEdge) / 2;
    const cy = (ty + by) / 2;
    const rx = Math.max(0.5, w / 2);
    const ry = Math.max(0.5, h / 2);
    const sy = bounds ? Math.max(ty, bounds.minY) : ty;
    const ey = bounds ? Math.min(by, bounds.maxY) : by;
    for (let y = sy; y <= ey; y++) {
      const ny = (y - cy) / ry;
      const t = 1 - ny * ny;
      if (t < 0) continue;
      const halfW = rx * Math.sqrt(t);
      if (filled) {
        drawHLine(cx - halfW, cx + halfW, y);
      } else {
        putPix(Math.round(cx - halfW), y);
        putPix(Math.round(cx + halfW), y);
      }
    }
    if (!filled) {
      const sx = bounds ? Math.max(lx, bounds.minX) : lx;
      const ex = bounds ? Math.min(rxEdge, bounds.maxX) : rxEdge;
      for (let x = sx; x <= ex; x++) {
        const nx = (x - cx) / rx;
        const t = 1 - nx * nx;
        if (t < 0) continue;
        const halfH = ry * Math.sqrt(t);
        putPix(x, Math.round(cy - halfH));
        putPix(x, Math.round(cy + halfH));
      }
    }
    return;
  }

  // Dual-center offsets absorb odd diameters cleanly without distorting symmetry.
  const cx0 = lx + a;
  const cx1 = rxEdge - a;
  const cy0 = ty + b;
  const cy1 = by - b;
  const a2 = a * a;
  const b2 = b * b;

  const plotSpan = (dx, dy) => {
    if (filled) {
      drawHLine(cx0 - dx, cx1 + dx, cy0 - dy);
      if (cy1 + dy !== cy0 - dy) drawHLine(cx0 - dx, cx1 + dx, cy1 + dy);
    } else {
      putPix(cx1 + dx, cy0 - dy);
      putPix(cx0 - dx, cy0 - dy);
      putPix(cx1 + dx, cy1 + dy);
      putPix(cx0 - dx, cy1 + dy);
    }
  };

  let x = 0;
  let y = b;
  // Region 1 decision variable: f(x + 1, y - 0.5)
  let d1 = b2 - a2 * b + 0.25 * a2;
  let dx = 2 * b2 * x;
  let dy = 2 * a2 * y;

  while (dx < dy) {
    plotSpan(x, y);
    if (d1 < 0) {
      x += 1;
      dx += 2 * b2;
      d1 += dx + b2;
    } else {
      x += 1;
      y -= 1;
      dx += 2 * b2;
      dy -= 2 * a2;
      d1 += dx - dy + b2;
    }
  }

  // Region 2 decision variable: f(x + 0.5, y - 1)
  let d2 = b2 * (x + 0.5) * (x + 0.5) + a2 * (y - 1) * (y - 1) - a2 * b2;
  while (y >= 0) {
    plotSpan(x, y);
    if (d2 > 0) {
      y -= 1;
      dy -= 2 * a2;
      d2 += a2 - dy;
    } else {
      y -= 1;
      x += 1;
      dx += 2 * b2;
      dy -= 2 * a2;
      d2 += dx - dy + a2;
    }
  }
}

// ---------- Sandboxed PICO-8 Lua-subset Interpreter ----------

const LUA_TABLE = Symbol("luaTable");
const LUA_FUNC = Symbol("luaFunc");
const BREAK_SIGNAL = Symbol("luaBreak");
const RETURN_SIGNAL = Symbol("luaReturn");
const P8_KEYWORDS = new Set([
  "and", "break", "do", "else", "elseif", "end", "false", "for", "function",
  "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true",
  "until", "while",
]);

class P8Error extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

function isLuaTable(v) {
  return v !== null && typeof v === "object" && v[LUA_TABLE] === true;
}

function isLuaFunc(v) {
  return v !== null && typeof v === "object" && v[LUA_FUNC] === true;
}

function luaTruthy(v) {
  return v !== false && v !== null && v !== undefined;
}

function normKey(k) {
  if (k === null || k === undefined) return null;
  if (typeof k === "number") {
    if (Number.isNaN(k)) return null;
    return Object.is(k, -0) ? 0 : k;
  }
  return k;
}

function luaType(v) {
  if (v === null || v === undefined) return "nil";
  if (typeof v === "boolean") return "boolean";
  if (typeof v === "number") return "number";
  if (typeof v === "string") return "string";
  if (isLuaTable(v)) return "table";
  if (isLuaFunc(v)) return "function";
  return "nil";
}

function luaToString(v) {
  if (v === null || v === undefined) return "[nil]";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number") return String(v);
  if (typeof v === "string") return v;
  if (isLuaTable(v)) return "table";
  if (isLuaFunc(v)) return "function";
  return "[nil]";
}

function luaToNumber(v) {
  if (typeof v === "number") return v;
  if (typeof v === "string") {
    const s = v.trim();
    if (!s) return null;
    const n = Number(s);
    return Number.isNaN(n) ? null : n;
  }
  return null;
}

function luaTableLen(t) {
  let n = 0;
  while (t.map.has(n + 1)) n += 1;
  return n;
}

function lexP8(src) {
  const tokens = [];
  let i = 0;
  const len = src.length;
  let line = 1;

  function push(type, value) {
    if (tokens.length >= MAX_TOKENS) {
      throw new P8Error("syntax_error", "source exceeds maximum token limit");
    }
    tokens.push({ type, value, line });
  }

  function matchLongBracket(start) {
    if (src[start] !== "[") return -1;
    let eq = 0;
    let p = start + 1;
    while (p < len && src[p] === "=") { eq += 1; p += 1; }
    return src[p] === "[" ? eq : -1;
  }

  function readLongString(eq) {
    i += eq + 2;
    if (src[i] === "\r" && src[i + 1] === "\n") {
      i += 2;
      line += 1;
    } else if (src[i] === "\n") {
      i += 1;
      line += 1;
    }
    const closer = "]" + "=".repeat(eq) + "]";
    const endIdx = src.indexOf(closer, i);
    if (endIdx < 0) throw new P8Error("syntax_error", `unterminated long string at line ${line}`);
    const content = src.slice(i, endIdx);
    for (let k = 0; k < content.length; k++) if (content[k] === "\n") line += 1;
    i = endIdx + closer.length;
    if (content.length > MAX_STRING_BYTES) {
      throw new P8Error("memory_limit_exceeded", "string literal exceeds max byte limit");
    }
    return content;
  }

  while (i < len) {
    const ch = src[i];
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\f" || ch === "\v") {
      i += 1;
      continue;
    }
    if (ch === "\n") {
      line += 1;
      i += 1;
      continue;
    }
    // Both -- and // comments supported in PICO-8.
    if (ch === "-" && src[i + 1] === "-") {
      i += 2;
      const eq = matchLongBracket(i);
      if (eq >= 0) {
        readLongString(eq);
      } else {
        while (i < len && src[i] !== "\n") i += 1;
      }
      continue;
    }
    if (ch === "/" && src[i + 1] === "/") {
      i += 2;
      while (i < len && src[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "[" && (src[i + 1] === "[" || src[i + 1] === "=")) {
      const eq = matchLongBracket(i);
      if (eq >= 0) {
        push("str", readLongString(eq));
        continue;
      }
    }
    if (ch === '"' || ch === "'") {
      const q = ch;
      i += 1;
      let out = "";
      let closed = false;
      while (i < len) {
        const c = src[i++];
        if (c === q) { closed = true; break; }
        if (c === "\n") throw new P8Error("syntax_error", `unterminated string at line ${line}`);
        if (c === "\\") {
          const esc = src[i++];
          if (esc === "n") out += "\n";
          else if (esc === "t") out += "\t";
          else if (esc === "r") out += "\r";
          else if (esc === "\\") out += "\\";
          else if (esc === '"') out += '"';
          else if (esc === "'") out += "'";
          else out += esc ?? "";
        } else {
          out += c;
        }
        if (out.length > MAX_STRING_BYTES) {
          throw new P8Error("memory_limit_exceeded", "string literal exceeds max byte limit");
        }
      }
      if (!closed) throw new P8Error("syntax_error", `unterminated string at line ${line}`);
      push("str", out);
      continue;
    }
    if ((ch >= "0" && ch <= "9") || (ch === "." && src[i + 1] >= "0" && src[i + 1] <= "9")) {
      const start = i;
      if (ch === "0" && (src[i + 1] === "x" || src[i + 1] === "X")) {
        i += 2;
        const dStart = i;
        while (i < len && /[0-9a-fA-F]/.test(src[i])) i += 1;
        if (i === dStart) throw new P8Error("syntax_error", `bad hex number at line ${line}`);
        push("num", parseInt(src.slice(start, i), 16));
      } else if (ch === "0" && (src[i + 1] === "b" || src[i + 1] === "B")) {
        i += 2;
        const dStart = i;
        while (i < len && (src[i] === "0" || src[i] === "1")) i += 1;
        if (i === dStart) throw new P8Error("syntax_error", `bad binary number at line ${line}`);
        push("num", parseInt(src.slice(start + 2, i), 2));
      } else {
        while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
        if (src[i] === "." && src[i + 1] !== ".") {
          i += 1;
          while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
        }
        if (src[i] === "e" || src[i] === "E") {
          i += 1;
          if (src[i] === "+" || src[i] === "-") i += 1;
          const eStart = i;
          while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
          if (i === eStart) throw new P8Error("syntax_error", `bad exponent in number at line ${line}`);
        }
        const raw = src.slice(start, i);
        const val = Number(raw);
        if (Number.isNaN(val)) throw new P8Error("syntax_error", `bad number '${raw}' at line ${line}`);
        push("num", val);
      }
      continue;
    }
    if (/[a-zA-Z_]/.test(ch)) {
      const start = i;
      while (i < len && /[a-zA-Z0-9_]/.test(src[i])) i += 1;
      const word = src.slice(start, i);
      push(P8_KEYWORDS.has(word) ? "kw" : "id", word);
      continue;
    }
    const three = src.slice(i, i + 3);
    if (three === "..." || three === "..=" || three === "^^=" || three === "<<=" || three === ">>=") {
      push("sym", three);
      i += 3;
      continue;
    }
    const two = src.slice(i, i + 2);
    if (
      two === "==" || two === "~=" || two === "!=" || two === "<=" || two === ">=" ||
      two === ".." || two === "<<" || two === ">>" || two === "^^" ||
      two === "+=" || two === "-=" || two === "*=" || two === "/=" || two === "%=" ||
      two === "\\=" || two === "&=" || two === "|="
    ) {
      push("sym", two === "!=" ? "~=" : two);
      i += 2;
      continue;
    }
    if ("+-*/%\\^#&|~<>(){}[];:,.=".includes(ch)) {
      push("sym", ch);
      i += 1;
      continue;
    }
    throw new P8Error("syntax_error", `unexpected character '${ch}' at line ${line}`);
  }
  push("eof", "");
  return tokens;
}

const COMPOUND_OPS = new Map([
  ["+=", "+"], ["-=", "-"], ["*=", "*"], ["/=", "/"], ["%=", "%"],
  ["..=", ".."], ["\\=", "\\"], ["&=", "&"], ["|=", "|"], ["^^=", "^^"],
  ["<<=", "<<"], [">>=", ">>"],
]);

function parseP8Lua(src) {
  const tokens = lexP8(src);
  let pos = 0;
  let depth = 0;

  const peek = (off = 0) => tokens[pos + off] || tokens[tokens.length - 1];
  const next = () => tokens[pos++];
  const isKw = (w, off = 0) => peek(off).type === "kw" && peek(off).value === w;
  const isSym = (s, off = 0) => peek(off).type === "sym" && peek(off).value === s;

  function enter() {
    depth += 1;
    if (depth > MAX_AST_DEPTH) {
      throw new P8Error("syntax_error", `AST nesting exceeds max depth (${MAX_AST_DEPTH})`);
    }
  }
  function leave() { depth -= 1; }

  function expectSym(s) {
    const t = next();
    if (t.type !== "sym" || t.value !== s) {
      throw new P8Error("syntax_error", `expected '${s}' got '${t.value}' at line ${t.line}`);
    }
    return t;
  }
  function expectKw(w) {
    const t = next();
    if (t.type !== "kw" || t.value !== w) {
      throw new P8Error("syntax_error", `expected '${w}' got '${t.value}' at line ${t.line}`);
    }
    return t;
  }
  function expectId() {
    const t = next();
    if (t.type !== "id") {
      throw new P8Error("syntax_error", `expected identifier got '${t.value}' at line ${t.line}`);
    }
    return t.value;
  }

  function isBlockEnd() {
    const t = peek();
    return t.type === "eof" || (t.type === "kw" && (t.value === "end" || t.value === "else" || t.value === "elseif" || t.value === "until"));
  }

  function parseBlock() {
    enter();
    const stmts = [];
    while (!isBlockEnd()) {
      while (isSym(";")) next();
      if (isBlockEnd()) break;
      const st = parseStmt();
      stmts.push(st);
      if (st.type === "return" || st.type === "break") {
        while (isSym(";")) next();
        break;
      }
    }
    leave();
    return { type: "block", stmts };
  }

  function parseParams() {
    expectSym("(");
    const params = [];
    let vararg = false;
    if (!isSym(")")) {
      while (true) {
        if (isSym("...")) { next(); vararg = true; break; }
        params.push(expectId());
        if (isSym(",")) next();
        else break;
      }
    }
    expectSym(")");
    return { params, vararg };
  }

  function parseExprList() {
    const exprs = [parseExpr()];
    while (isSym(",")) {
      next();
      exprs.push(parseExpr());
    }
    return exprs;
  }

  function parseSingleLineIfRest(condLine) {
    const thenStmts = [];
    let elseStmts = null;
    while (peek().type !== "eof" && peek().line === condLine && !isKw("else") && !isKw("end")) {
      while (isSym(";")) next();
      if (peek().type === "eof" || peek().line !== condLine || isKw("else") || isKw("end")) break;
      thenStmts.push(parseStmt());
    }
    if (isKw("else") && peek().line === condLine) {
      next();
      elseStmts = [];
      while (peek().type !== "eof" && peek().line === condLine && !isKw("end")) {
        while (isSym(";")) next();
        if (peek().type === "eof" || peek().line !== condLine || isKw("end")) break;
        elseStmts.push(parseStmt());
      }
    }
    if (isKw("end") && peek().line === condLine) {
      next();
    }
    return {
      thenBody: { type: "block", stmts: thenStmts },
      elseBody: elseStmts ? { type: "block", stmts: elseStmts } : null,
    };
  }

  function parseStmt() {
    enter();
    try {
      if (isKw("local")) {
        next();
        if (isKw("function")) {
          next();
          const name = expectId();
          const { params, vararg } = parseParams();
          const body = parseBlock();
          expectKw("end");
          return { type: "localFunc", name, params, vararg, body };
        }
        const names = [expectId()];
        while (isSym(",")) { next(); names.push(expectId()); }
        const init = isSym("=") ? (next(), parseExprList()) : [];
        return { type: "local", names, init };
      }
      if (isKw("function")) {
        next();
        const path = [expectId()];
        while (isSym(".")) { next(); path.push(expectId()); }
        let method = null;
        if (isSym(":")) { next(); method = expectId(); }
        const { params, vararg } = parseParams();
        const body = parseBlock();
        expectKw("end");
        return { type: "funcDef", path, method, params, vararg, body };
      }
      if (isKw("if")) {
        const ifTok = next();
        const isParenCond = isSym("(");
        const cond = parseExpr();
        const condLine = ifTok.line;
        if (!isKw("then") && isParenCond) {
          // PICO-8 single-line shorthand: if (cond) stmt [else stmt]
          const { thenBody, elseBody } = parseSingleLineIfRest(condLine);
          return { type: "if", branches: [{ cond, body: thenBody }], elseBody };
        }
        const branches = [];
        expectKw("then");
        branches.push({ cond, body: parseBlock() });
        while (isKw("elseif")) {
          next();
          const c = parseExpr();
          expectKw("then");
          branches.push({ cond: c, body: parseBlock() });
        }
        let elseBody = null;
        if (isKw("else")) { next(); elseBody = parseBlock(); }
        expectKw("end");
        return { type: "if", branches, elseBody };
      }
      if (isKw("while")) {
        next();
        const cond = parseExpr();
        expectKw("do");
        const body = parseBlock();
        expectKw("end");
        return { type: "while", cond, body };
      }
      if (isKw("repeat")) {
        next();
        const body = parseBlock();
        expectKw("until");
        const cond = parseExpr();
        return { type: "repeat", body, cond };
      }
      if (isKw("for")) {
        next();
        const first = expectId();
        if (isSym("=")) {
          next();
          const start = parseExpr();
          expectSym(",");
          const stop = parseExpr();
          const step = isSym(",") ? (next(), parseExpr()) : { type: "num", value: 1 };
          expectKw("do");
          const body = parseBlock();
          expectKw("end");
          return { type: "forNum", name: first, start, stop, step, body };
        }
        const names = [first];
        while (isSym(",")) { next(); names.push(expectId()); }
        expectKw("in");
        const exprs = parseExprList();
        expectKw("do");
        const body = parseBlock();
        expectKw("end");
        return { type: "forIn", names, exprs, body };
      }
      if (isKw("do")) {
        next();
        const body = parseBlock();
        expectKw("end");
        return body;
      }
      if (isKw("return")) {
        next();
        const exprs = isBlockEnd() || isSym(";") ? [] : parseExprList();
        return { type: "return", exprs };
      }
      if (isKw("break")) {
        next();
        return { type: "break" };
      }
      const firstExpr = parseSuffixedExpr();
      const nextTok = peek();
      if (nextTok.type === "sym" && COMPOUND_OPS.has(nextTok.value)) {
        if (firstExpr.type !== "var" && firstExpr.type !== "index") {
          throw new P8Error("syntax_error", "invalid compound assignment target");
        }
        const op = COMPOUND_OPS.get(next().value);
        const rhs = parseExpr();
        return { type: "compoundAssign", target: firstExpr, op, rhs };
      }
      if (isSym(",") || isSym("=")) {
        const targets = [firstExpr];
        while (isSym(",")) { next(); targets.push(parseSuffixedExpr()); }
        expectSym("=");
        const values = parseExprList();
        for (const t of targets) {
          if (t.type !== "var" && t.type !== "index") {
            throw new P8Error("syntax_error", "invalid assignment target");
          }
        }
        return { type: "assign", targets, values };
      }
      if (firstExpr.type !== "call" && firstExpr.type !== "methodCall") {
        throw new P8Error("syntax_error", `unexpected expression statement at line ${peek().line}`);
      }
      return { type: "exprStmt", expr: firstExpr };
    } finally {
      leave();
    }
  }

  function parseTable() {
    expectSym("{");
    const fields = [];
    while (!isSym("}")) {
      if (isSym("[")) {
        next();
        const key = parseExpr();
        expectSym("]");
        expectSym("=");
        const value = parseExpr();
        fields.push({ kind: "kv", key, value });
      } else if (peek().type === "id" && isSym("=", 1)) {
        const key = next().value;
        next();
        const value = parseExpr();
        fields.push({ kind: "kv", key: { type: "str", value: key }, value });
      } else {
        fields.push({ kind: "list", value: parseExpr() });
      }
      if (isSym(",") || isSym(";")) next();
      else break;
    }
    expectSym("}");
    return { type: "table", fields };
  }

  function parseArgs() {
    if (isSym("(")) {
      next();
      const args = isSym(")") ? [] : parseExprList();
      expectSym(")");
      return args;
    }
    if (peek().type === "str") return [{ type: "str", value: next().value }];
    if (isSym("{")) return [parseTable()];
    throw new P8Error("syntax_error", `expected function arguments at line ${peek().line}`);
  }

  function parsePrimary() {
    const t = peek();
    if (isSym("(")) {
      next();
      const expr = parseExpr();
      expectSym(")");
      return { type: "paren", expr };
    }
    if (t.type === "id") { next(); return { type: "var", name: t.value }; }
    throw new P8Error("syntax_error", `unexpected token '${t.value}' at line ${t.line}`);
  }

  function parseSuffixedExpr() {
    enter();
    try {
      let expr = parsePrimary();
      while (true) {
        if (isSym(".")) {
          next();
          expr = { type: "index", obj: expr, key: { type: "str", value: expectId() } };
        } else if (isSym("[")) {
          next();
          const key = parseExpr();
          expectSym("]");
          expr = { type: "index", obj: expr, key };
        } else if (isSym(":")) {
          next();
          const method = expectId();
          expr = { type: "methodCall", obj: expr, method, args: parseArgs() };
        } else if (isSym("(") || isSym("{") || peek().type === "str") {
          expr = { type: "call", callee: expr, args: parseArgs() };
        } else {
          break;
        }
      }
      return expr;
    } finally {
      leave();
    }
  }

  function parseSimpleExpr() {
    const t = peek();
    if (t.type === "num") { next(); return { type: "num", value: t.value }; }
    if (t.type === "str") { next(); return { type: "str", value: t.value }; }
    if (isKw("nil")) { next(); return { type: "nil" }; }
    if (isKw("true")) { next(); return { type: "bool", value: true }; }
    if (isKw("false")) { next(); return { type: "bool", value: false }; }
    if (isSym("...")) { next(); return { type: "vararg" }; }
    if (isSym("{")) return parseTable();
    if (isKw("function")) {
      next();
      const { params, vararg } = parseParams();
      const body = parseBlock();
      expectKw("end");
      return { type: "func", params, vararg, body };
    }
    return parseSuffixedExpr();
  }

  const BIN_PREC = {
    or: [1, 1],
    and: [2, 2],
    "<": [3, 3], "<=": [3, 3], ">": [3, 3], ">=": [3, 3], "==": [3, 3], "~=": [3, 3],
    "|": [4, 4],
    "^^": [5, 5],
    "&": [6, 6],
    "<<": [7, 7], ">>": [7, 7],
    "..": [8, 7],
    "+": [9, 9], "-": [9, 9],
    "*": [10, 10], "/": [10, 10], "\\": [10, 10], "%": [10, 10],
    "^": [12, 11],
  };

  function parseSubExpr(minPrec) {
    enter();
    try {
      let left;
      if (isKw("not") || isSym("-") || isSym("#") || isSym("~")) {
        const op = next().value;
        left = { type: "unary", op, arg: parseSubExpr(11) };
      } else {
        left = parseSimpleExpr();
      }
      while (true) {
        const opTok = peek();
        const op = (opTok.type === "sym" || opTok.type === "kw") ? opTok.value : null;
        const info = op && Object.prototype.hasOwnProperty.call(BIN_PREC, op) ? BIN_PREC[op] : null;
        if (!info || info[0] < minPrec) break;
        next();
        const right = parseSubExpr(info[1] + (info[0] === info[1] ? 1 : 0));
        left = { type: "bin", op, left, right };
      }
      return left;
    } finally {
      leave();
    }
  }

  function parseExpr() { return parseSubExpr(1); }

  const root = parseBlock();
  if (peek().type !== "eof") {
    throw new P8Error("syntax_error", `unexpected token '${peek().value}' at line ${peek().line}`);
  }
  return root;
}

function collectFuncRegistry(ast) {
  const funcList = [];
  const funcIdByNode = new Map();

  function register(node, isMethod) {
    if (funcIdByNode.has(node)) return funcIdByNode.get(node);
    const id = funcList.length;
    funcIdByNode.set(node, id);
    funcList.push({
      params: isMethod ? ["self", ...node.params] : node.params,
      vararg: Boolean(node.vararg),
      body: node.body,
    });
    return id;
  }

  function visit(node) {
    if (!node || typeof node !== "object") return;
    switch (node.type) {
      case "block":
        for (const s of node.stmts) visit(s);
        break;
      case "localFunc":
        register(node, false);
        visit(node.body);
        break;
      case "funcDef":
        register(node, Boolean(node.method));
        visit(node.body);
        break;
      case "func":
        register(node, false);
        visit(node.body);
        break;
      case "local":
        for (const e of node.init) visit(e);
        break;
      case "assign":
        for (const t of node.targets) visit(t);
        for (const v of node.values) visit(v);
        break;
      case "compoundAssign":
        visit(node.target);
        visit(node.rhs);
        break;
      case "exprStmt":
        visit(node.expr);
        break;
      case "if":
        for (const br of node.branches) { visit(br.cond); visit(br.body); }
        if (node.elseBody) visit(node.elseBody);
        break;
      case "while":
        visit(node.cond);
        visit(node.body);
        break;
      case "repeat":
        visit(node.body);
        visit(node.cond);
        break;
      case "forNum":
        visit(node.start);
        visit(node.stop);
        visit(node.step);
        visit(node.body);
        break;
      case "forIn":
        for (const e of node.exprs) visit(e);
        visit(node.body);
        break;
      case "return":
        for (const e of node.exprs) visit(e);
        break;
      case "table":
        for (const f of node.fields) {
          if (f.key) visit(f.key);
          visit(f.value);
        }
        break;
      case "index":
        visit(node.obj);
        visit(node.key);
        break;
      case "call":
        visit(node.callee);
        for (const a of node.args) visit(a);
        break;
      case "methodCall":
        visit(node.obj);
        for (const a of node.args) visit(a);
        break;
      case "paren":
        visit(node.expr);
        break;
      case "unary":
        visit(node.arg);
        break;
      case "bin":
        visit(node.left);
        visit(node.right);
        break;
    }
  }

  visit(ast);
  return { funcList, funcIdByNode };
}

function createP8VM({ globals, maxFuel = DEFAULT_MAX_FUEL, ast = null }) {
  let fuelUsed = 0;
  let fuelLimit = maxFuel;
  let callDepth = 0;
  let totalTableEntries = 0;
  const { funcList, funcIdByNode } = collectFuncRegistry(ast);

  function tick(cost = 1) {
    fuelUsed += cost;
    if (fuelUsed > fuelLimit) {
      throw new P8Error("fuel_exhausted", `script exceeded maxFuelPerFrame (${fuelLimit})`);
    }
  }

  function makeTable() { return { [LUA_TABLE]: true, map: new Map() }; }
  function makeNative(fn) { return { [LUA_FUNC]: true, native: fn }; }

  function tableSet(t, rawKey, val) {
    const key = normKey(rawKey);
    if (key === null) throw new P8Error("runtime_error", "table index is nil or NaN");
    const existed = t.map.has(key);
    if (val === null || val === undefined) {
      if (existed) { t.map.delete(key); totalTableEntries -= 1; }
      return;
    }
    if (!existed) {
      if (t.map.size >= MAX_TABLE_ENTRIES || totalTableEntries >= MAX_TOTAL_TABLE_ENTRIES) {
        throw new P8Error("memory_limit_exceeded", "table entry limit exceeded");
      }
      totalTableEntries += 1;
    }
    t.map.set(key, val);
  }

  function tableGet(t, rawKey) {
    const key = normKey(rawKey);
    if (key === null) return null;
    return t.map.has(key) ? t.map.get(key) : null;
  }

  function checkString(s) {
    if (s.length > MAX_STRING_BYTES) {
      throw new P8Error("memory_limit_exceeded", `string exceeds max byte limit (${MAX_STRING_BYTES})`);
    }
    return s;
  }

  const globalEnv = new Map();

  function lookupVar(env, name) {
    let cur = env;
    while (cur) {
      if (cur.vars.has(name)) return cur.vars.get(name);
      cur = cur.parent;
    }
    return globalEnv.has(name) ? globalEnv.get(name) : null;
  }

  function assignVar(env, name, val) {
    let cur = env;
    while (cur) {
      if (cur.vars.has(name)) {
        cur.vars.set(name, val === undefined ? null : val);
        return;
      }
      cur = cur.parent;
    }
    if (globalEnv.size >= MAX_TABLE_ENTRIES && !globalEnv.has(name)) {
      throw new P8Error("memory_limit_exceeded", "global environment entry limit exceeded");
    }
    globalEnv.set(name, val === undefined ? null : val);
  }

  function applyBinary(op, l, r) {
    switch (op) {
      case "==": return (l === undefined ? null : l) === (r === undefined ? null : r);
      case "~=": return (l === undefined ? null : l) !== (r === undefined ? null : r);
      case "<": case "<=": case ">": case ">=": {
        if (typeof l === "number" && typeof r === "number") {
          if (op === "<") return l < r;
          if (op === "<=") return l <= r;
          if (op === ">") return l > r;
          return l >= r;
        }
        if (typeof l === "string" && typeof r === "string") {
          if (op === "<") return l < r;
          if (op === "<=") return l <= r;
          if (op === ">") return l > r;
          return l >= r;
        }
        throw new P8Error("runtime_error", `attempt to compare ${luaType(l)} with ${luaType(r)}`);
      }
      case "..": {
        const sl = (typeof l === "string" || typeof l === "number") ? String(l) : null;
        const sr = (typeof r === "string" || typeof r === "number") ? String(r) : null;
        if (sl === null || sr === null) {
          throw new P8Error("runtime_error", `attempt to concatenate ${luaType(l)} with ${luaType(r)}`);
        }
        return checkString(sl + sr);
      }
      case "+": case "-": case "*": case "/": case "\\": case "%": case "^": {
        const nl = luaToNumber(l);
        const nr = luaToNumber(r);
        if (nl === null || nr === null) {
          throw new P8Error("runtime_error", `attempt to perform arithmetic on ${luaType(l)} and ${luaType(r)}`);
        }
        if (op === "+") return nl + nr;
        if (op === "-") return nl - nr;
        if (op === "*") return nl * nr;
        if (op === "/") return nl / nr;
        if (op === "\\") return Math.floor(nl / nr);
        if (op === "%") return nl - Math.floor(nl / nr) * nr;
        return Math.pow(nl, nr);
      }
      case "&": case "|": case "^^": case "<<": case ">>": {
        const nl = Math.trunc(luaToNumber(l) ?? 0);
        const nr = Math.trunc(luaToNumber(r) ?? 0);
        if (op === "&") return (nl | 0) & (nr | 0);
        if (op === "|") return (nl | 0) | (nr | 0);
        if (op === "^^") return (nl | 0) ^ (nr | 0);
        if (op === "<<") return nr >= 32 ? 0 : (nl | 0) << (nr | 0);
        return nr >= 32 ? 0 : (nl | 0) >> (nr | 0);
      }
    }
    throw new P8Error("runtime_error", `unknown binary op '${op}'`);
  }

  function evalExprMulti(node, env) {
    tick(1);
    if (node.type === "call") return callValue(evalExpr(node.callee, env), evalArgs(node.args, env));
    if (node.type === "methodCall") {
      const obj = evalExpr(node.obj, env);
      if (!isLuaTable(obj)) throw new P8Error("runtime_error", `attempt to index a ${luaType(obj)} value`);
      return callValue(tableGet(obj, node.method), [obj, ...evalArgs(node.args, env)]);
    }
    if (node.type === "vararg") return env && env.varargs ? [...env.varargs] : [];
    return [evalExpr(node, env)];
  }

  function evalArgs(argNodes, env) {
    const out = [];
    for (let i = 0; i < argNodes.length; i++) {
      if (i === argNodes.length - 1) {
        for (const v of evalExprMulti(argNodes[i], env)) out.push(v);
      } else {
        out.push(evalExpr(argNodes[i], env));
      }
    }
    return out;
  }

  function evalExpr(node, env) {
    tick(1);
    switch (node.type) {
      case "num": return node.value;
      case "str": return node.value;
      case "bool": return node.value;
      case "nil": return null;
      case "paren": return evalExpr(node.expr, env);
      case "var": return lookupVar(env, node.name);
      case "vararg": return env && env.varargs && env.varargs.length > 0 ? env.varargs[0] : null;
      case "func":
        return { [LUA_FUNC]: true, params: node.params, vararg: node.vararg, body: node.body, env, funcId: funcIdByNode.get(node) ?? -1 };
      case "table": {
        const t = makeTable();
        let nextIdx = 1;
        for (let i = 0; i < node.fields.length; i++) {
          const f = node.fields[i];
          if (f.kind === "kv") tableSet(t, evalExpr(f.key, env), evalExpr(f.value, env));
          else if (i === node.fields.length - 1) {
            for (const v of evalExprMulti(f.value, env)) tableSet(t, nextIdx++, v);
          } else tableSet(t, nextIdx++, evalExpr(f.value, env));
        }
        return t;
      }
      case "index": {
        const obj = evalExpr(node.obj, env);
        if (!isLuaTable(obj)) throw new P8Error("runtime_error", `attempt to index a ${luaType(obj)} value`);
        return tableGet(obj, evalExpr(node.key, env));
      }
      case "call":
      case "methodCall": {
        const res = evalExprMulti(node, env);
        return res.length > 0 ? res[0] : null;
      }
      case "unary": {
        const v = evalExpr(node.arg, env);
        if (node.op === "not") return !luaTruthy(v);
        if (node.op === "-") {
          const n = luaToNumber(v);
          if (n === null) throw new P8Error("runtime_error", `attempt to negate a ${luaType(v)} value`);
          return -n;
        }
        if (node.op === "~") return ~Math.trunc(luaToNumber(v) ?? 0);
        if (node.op === "#") {
          if (typeof v === "string") return v.length;
          if (isLuaTable(v)) return luaTableLen(v);
          throw new P8Error("runtime_error", `attempt to get length of a ${luaType(v)} value`);
        }
        throw new P8Error("runtime_error", `unknown unary op '${node.op}'`);
      }
      case "bin": {
        if (node.op === "and") {
          const l = evalExpr(node.left, env);
          return luaTruthy(l) ? evalExpr(node.right, env) : l;
        }
        if (node.op === "or") {
          const l = evalExpr(node.left, env);
          return luaTruthy(l) ? l : evalExpr(node.right, env);
        }
        return applyBinary(node.op, evalExpr(node.left, env), evalExpr(node.right, env));
      }
    }
    throw new P8Error("runtime_error", `unsupported AST node '${node.type}'`);
  }

  function evalValuesForTargets(exprs, count, env) {
    const vals = [];
    for (let i = 0; i < exprs.length; i++) {
      if (i === exprs.length - 1) {
        for (const v of evalExprMulti(exprs[i], env)) vals.push(v);
      } else vals.push(evalExpr(exprs[i], env));
    }
    while (vals.length < count) vals.push(null);
    return vals;
  }

  function execBlock(block, parentEnv) {
    const scope = { parent: parentEnv, vars: new Map(), varargs: parentEnv ? parentEnv.varargs : [] };
    for (const st of block.stmts) {
      const sig = execStmt(st, scope);
      if (sig) return sig;
    }
    return null;
  }

  function execStmt(st, env) {
    tick(1);
    switch (st.type) {
      case "block": return execBlock(st, env);
      case "local": {
        const vals = evalValuesForTargets(st.init, st.names.length, env);
        for (let i = 0; i < st.names.length; i++) env.vars.set(st.names[i], vals[i] === undefined ? null : vals[i]);
        return null;
      }
      case "localFunc": {
        env.vars.set(st.name, null);
        env.vars.set(st.name, { [LUA_FUNC]: true, params: st.params, vararg: st.vararg, body: st.body, env, funcId: funcIdByNode.get(st) ?? -1 });
        return null;
      }
      case "funcDef": {
        const params = st.method ? ["self", ...st.params] : st.params;
        const fn = { [LUA_FUNC]: true, params, vararg: st.vararg, body: st.body, env, funcId: funcIdByNode.get(st) ?? -1 };
        if (st.path.length === 1 && !st.method) {
          assignVar(env, st.path[0], fn);
        } else {
          let cur = lookupVar(env, st.path[0]);
          const lastIdx = st.method ? st.path.length : st.path.length - 1;
          for (let i = 1; i < lastIdx; i++) {
            if (!isLuaTable(cur)) throw new P8Error("runtime_error", "attempt to index non-table in function def");
            cur = tableGet(cur, st.path[i]);
          }
          if (!isLuaTable(cur)) throw new P8Error("runtime_error", "attempt to assign method/field on non-table");
          tableSet(cur, st.method ? st.method : st.path[st.path.length - 1], fn);
        }
        return null;
      }
      case "compoundAssign": {
        if (st.target.type === "var") {
          const cur = lookupVar(env, st.target.name);
          const rhs = evalExpr(st.rhs, env);
          assignVar(env, st.target.name, applyBinary(st.op, cur, rhs));
        } else {
          const obj = evalExpr(st.target.obj, env);
          const key = evalExpr(st.target.key, env);
          if (!isLuaTable(obj)) throw new P8Error("runtime_error", `attempt to index a ${luaType(obj)} value`);
          const cur = tableGet(obj, key);
          const rhs = evalExpr(st.rhs, env);
          tableSet(obj, key, applyBinary(st.op, cur, rhs));
        }
        return null;
      }
      case "assign": {
        const resolved = st.targets.map((t) => {
          if (t.type === "var") return { kind: "var", name: t.name };
          const obj = evalExpr(t.obj, env);
          const key = evalExpr(t.key, env);
          if (!isLuaTable(obj)) throw new P8Error("runtime_error", `attempt to index a ${luaType(obj)} value`);
          return { kind: "index", obj, key };
        });
        const vals = evalValuesForTargets(st.values, resolved.length, env);
        for (let i = 0; i < resolved.length; i++) {
          const r = resolved[i];
          const v = vals[i] === undefined ? null : vals[i];
          if (r.kind === "var") assignVar(env, r.name, v);
          else tableSet(r.obj, r.key, v);
        }
        return null;
      }
      case "exprStmt":
        evalExprMulti(st.expr, env);
        return null;
      case "if": {
        for (const br of st.branches) {
          if (luaTruthy(evalExpr(br.cond, env))) return execBlock(br.body, env);
        }
        if (st.elseBody) return execBlock(st.elseBody, env);
        return null;
      }
      case "while": {
        while (luaTruthy(evalExpr(st.cond, env))) {
          tick(1);
          const sig = execBlock(st.body, env);
          if (sig && sig.type === BREAK_SIGNAL) break;
          if (sig && sig.type === RETURN_SIGNAL) return sig;
        }
        return null;
      }
      case "repeat": {
        while (true) {
          tick(1);
          const scope = { parent: env, vars: new Map(), varargs: env.varargs };
          let sig = null;
          for (const inner of st.body.stmts) {
            sig = execStmt(inner, scope);
            if (sig) break;
          }
          if (sig && sig.type === BREAK_SIGNAL) break;
          if (sig && sig.type === RETURN_SIGNAL) return sig;
          if (luaTruthy(evalExpr(st.cond, scope))) break;
        }
        return null;
      }
      case "forNum": {
        const start = luaToNumber(evalExpr(st.start, env));
        const stop = luaToNumber(evalExpr(st.stop, env));
        const step = luaToNumber(evalExpr(st.step, env));
        if (start === null || stop === null || step === null) {
          throw new P8Error("runtime_error", "for loop limits must be numbers");
        }
        if (!Number.isFinite(step) || step === 0) {
          throw new P8Error("runtime_error", "for loop step must be finite and non-zero");
        }
        for (let v = start; step > 0 ? v <= stop : v >= stop; v += step) {
          tick(1);
          const scope = { parent: env, vars: new Map([[st.name, v]]), varargs: env.varargs };
          let sig = null;
          for (const inner of st.body.stmts) {
            sig = execStmt(inner, scope);
            if (sig) break;
          }
          if (sig && sig.type === BREAK_SIGNAL) break;
          if (sig && sig.type === RETURN_SIGNAL) return sig;
        }
        return null;
      }
      case "forIn": {
        const iterVals = evalValuesForTargets(st.exprs, 3, env);
        const iterFn = iterVals[0];
        const state = iterVals[1];
        let control = iterVals[2];
        while (true) {
          tick(1);
          const res = callValue(iterFn, [state, control]);
          const first = res.length > 0 ? res[0] : null;
          if (first === null || first === undefined) break;
          control = first;
          const scope = { parent: env, vars: new Map(), varargs: env.varargs };
          for (let i = 0; i < st.names.length; i++) {
            scope.vars.set(st.names[i], res[i] === undefined ? null : res[i]);
          }
          let sig = null;
          for (const inner of st.body.stmts) {
            sig = execStmt(inner, scope);
            if (sig) break;
          }
          if (sig && sig.type === BREAK_SIGNAL) break;
          if (sig && sig.type === RETURN_SIGNAL) return sig;
        }
        return null;
      }
      case "break": return { type: BREAK_SIGNAL };
      case "return": {
        const values = [];
        for (let i = 0; i < st.exprs.length; i++) {
          if (i === st.exprs.length - 1) {
            for (const v of evalExprMulti(st.exprs[i], env)) values.push(v);
          } else values.push(evalExpr(st.exprs[i], env));
        }
        return { type: RETURN_SIGNAL, values };
      }
    }
    return null;
  }

  function callValue(callee, args) {
    tick(1);
    if (!isLuaFunc(callee)) throw new P8Error("runtime_error", `attempt to call a ${luaType(callee)} value`);
    callDepth += 1;
    if (callDepth > MAX_CALL_DEPTH) {
      callDepth -= 1;
      throw new P8Error("call_depth_exceeded", `call stack exceeded max depth (${MAX_CALL_DEPTH})`);
    }
    try {
      if (callee.native) {
        const res = callee.native(args, { makeTable, makeNative, tableGet, tableSet, checkString, tick, callValue });
        if (Array.isArray(res)) return res;
        return res === undefined ? [] : [res];
      }
      const vars = new Map();
      for (let i = 0; i < callee.params.length; i++) vars.set(callee.params[i], args[i] === undefined ? null : args[i]);
      const scope = { parent: callee.env, vars, varargs: callee.vararg ? args.slice(callee.params.length) : [] };
      const sig = execBlock(callee.body, scope);
      return sig && sig.type === RETURN_SIGNAL ? sig.values : [];
    } finally {
      callDepth -= 1;
    }
  }

  const builtinById = new Map();
  const idByBuiltin = new Map();
  const initialGlobals = new Map();
  const initialTableDefs = new Map();
  const initialTableNameByObj = new Map();

  function registerBuiltin(id, fn) {
    const wrapped = makeNative(fn);
    builtinById.set(id, wrapped);
    idByBuiltin.set(wrapped, id);
    return wrapped;
  }

  for (const [k, v] of Object.entries(globals)) {
    if (typeof v === "function") {
      const bi = registerBuiltin(k, v);
      globalEnv.set(k, bi);
      initialGlobals.set(k, bi);
    } else if (v && typeof v === "object" && !Array.isArray(v)) {
      const lib = makeTable();
      const defEntries = [];
      for (const [lk, lv] of Object.entries(v)) {
        const entryVal = typeof lv === "function" ? registerBuiltin(`${k}.${lk}`, lv) : lv;
        tableSet(lib, lk, entryVal);
        defEntries.push([lk, entryVal]);
      }
      globalEnv.set(k, lib);
      initialGlobals.set(k, lib);
      initialTableDefs.set(k, defEntries);
      initialTableNameByObj.set(lib, k);
    } else {
      globalEnv.set(k, v);
      initialGlobals.set(k, v);
    }
  }

  function isUnmodifiedBuiltinTable(t) {
    const name = initialTableNameByObj.get(t);
    if (!name) return false;
    const def = initialTableDefs.get(name);
    if (t.map.size !== def.length) return false;
    for (const [k, v] of def) {
      if (!t.map.has(k) || !Object.is(t.map.get(k), v)) return false;
    }
    return true;
  }

  function buildFreshBuiltinTable(name) {
    const def = initialTableDefs.get(name);
    const lib = makeTable();
    for (const [k, v] of def) lib.map.set(k, v);
    return lib;
  }

  function serializeState() {
    const tables = [];
    const tableIds = new Map();
    const envs = [];
    const envIds = new Map();
    const closures = [];
    const closureIds = new Map();

    function encodeVal(v) {
      if (v === null || v === undefined) return null;
      if (typeof v === "boolean" || typeof v === "string") return v;
      if (typeof v === "number") {
        if (Number.isFinite(v)) return Object.is(v, -0) ? 0 : v;
        if (Number.isNaN(v)) return ["num", "NaN"];
        return ["num", v > 0 ? "Inf" : "-Inf"];
      }
      if (isLuaTable(v)) {
        if (isUnmodifiedBuiltinTable(v)) return ["bitbl", initialTableNameByObj.get(v)];
        return ["tbl", internTable(v)];
      }
      if (isLuaFunc(v)) {
        if (v.native) {
          const bi = idByBuiltin.get(v);
          if (!bi) throw new P8Error("unserializable_state", "cannot snapshot dynamic native iterator/closure");
          return ["bi", bi];
        }
        return ["cls", internClosure(v)];
      }
      throw new P8Error("unserializable_state", "unsupported VM value in snapshot");
    }

    function internTable(t) {
      if (tableIds.has(t)) return tableIds.get(t);
      const id = tables.length;
      tableIds.set(t, id);
      const entries = [];
      tables.push(entries);
      for (const [k, val] of t.map.entries()) entries.push([encodeVal(k), encodeVal(val)]);
      return id;
    }

    function internEnv(e) {
      if (!e) return -1;
      if (envIds.has(e)) return envIds.get(e);
      const id = envs.length;
      envIds.set(e, id);
      const rec = { parent: -1, vars: [], varargs: [] };
      envs.push(rec);
      rec.parent = internEnv(e.parent);
      for (const [k, val] of e.vars.entries()) rec.vars.push([k, encodeVal(val)]);
      if (e.varargs && e.varargs.length > 0) {
        for (const va of e.varargs) rec.varargs.push(encodeVal(va));
      }
      return id;
    }

    function internClosure(fn) {
      if (closureIds.has(fn)) return closureIds.get(fn);
      if (!Number.isInteger(fn.funcId) || fn.funcId < 0 || fn.funcId >= funcList.length) {
        throw new P8Error("unserializable_state", "closure missing valid AST funcId");
      }
      const id = closures.length;
      closureIds.set(fn, id);
      const rec = { envId: -1, funcId: fn.funcId };
      closures.push(rec);
      rec.envId = internEnv(fn.env);
      return id;
    }

    const encodedGlobals = [];
    const deletedGlobals = [];
    for (const name of initialGlobals.keys()) {
      if (!globalEnv.has(name)) deletedGlobals.push(name);
    }
    for (const [name, val] of globalEnv.entries()) {
      if (initialGlobals.has(name)) {
        const initVal = initialGlobals.get(name);
        if (initVal === val) {
          if (initialTableDefs.has(name)) {
            if (isUnmodifiedBuiltinTable(val)) continue;
          } else {
            continue;
          }
        }
      }
      encodedGlobals.push([name, encodeVal(val)]);
    }

    return { globals: encodedGlobals, deletedGlobals, tables, envs, closures };
  }

  function restoreState(raw) {
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
      return { ok: false, code: "invalid_payload", reason: "vmState must be an object" };
    }
    const { globals: rawGlobals, deletedGlobals, tables: rawTables, envs: rawEnvs, closures: rawClosures } = raw;
    if (
      !Array.isArray(rawGlobals) ||
      !Array.isArray(deletedGlobals) ||
      !Array.isArray(rawTables) ||
      !Array.isArray(rawEnvs) ||
      !Array.isArray(rawClosures)
    ) {
      return { ok: false, code: "invalid_payload", reason: "vmState missing required arrays" };
    }
    if (
      rawGlobals.length > MAX_TABLE_ENTRIES ||
      rawTables.length > MAX_TOTAL_TABLE_ENTRIES ||
      rawEnvs.length > MAX_TOTAL_TABLE_ENTRIES ||
      rawClosures.length > MAX_TOTAL_TABLE_ENTRIES ||
      deletedGlobals.length > initialGlobals.size
    ) {
      return { ok: false, code: "invalid_payload", reason: "vmState pool exceeds bounds" };
    }

    const nextTables = rawTables.map(() => makeTable());
    const nextEnvs = rawEnvs.map(() => ({ parent: null, vars: new Map(), varargs: [] }));
    const nextClosures = new Array(rawClosures.length);
    const builtinTableCache = new Map();

    function decodeVal(v, isKey = false) {
      if (v === null) {
        if (isKey) return { ok: false, reason: "table key cannot be null" };
        return { ok: true, value: null };
      }
      if (typeof v === "boolean") return { ok: true, value: v };
      if (typeof v === "string") {
        if (v.length > MAX_STRING_BYTES) return { ok: false, reason: "string exceeds max byte limit" };
        return { ok: true, value: v };
      }
      if (typeof v === "number") {
        if (!Number.isFinite(v)) return { ok: false, reason: "non-finite raw number in vmState" };
        return { ok: true, value: Object.is(v, -0) ? 0 : v };
      }
      if (!Array.isArray(v) || v.length !== 2 || typeof v[0] !== "string") {
        return { ok: false, reason: "invalid encoded VM value" };
      }
      const [tag, arg] = v;
      if (tag === "num") {
        if (arg === "Inf") return { ok: true, value: Infinity };
        if (arg === "-Inf") return { ok: true, value: -Infinity };
        if (arg === "NaN") {
          if (isKey) return { ok: false, reason: "table key cannot be NaN" };
          return { ok: true, value: NaN };
        }
        return { ok: false, reason: "invalid special number tag" };
      }
      if (tag === "tbl") {
        if (!Number.isInteger(arg) || arg < 0 || arg >= nextTables.length) {
          return { ok: false, reason: `invalid table id ${arg}` };
        }
        return { ok: true, value: nextTables[arg] };
      }
      if (tag === "cls") {
        if (!Number.isInteger(arg) || arg < 0 || arg >= nextClosures.length) {
          return { ok: false, reason: `invalid closure id ${arg}` };
        }
        return { ok: true, value: nextClosures[arg] };
      }
      if (tag === "bi") {
        if (typeof arg !== "string" || !builtinById.has(arg)) {
          return { ok: false, reason: `invalid builtin id '${String(arg)}'` };
        }
        return { ok: true, value: builtinById.get(arg) };
      }
      if (tag === "bitbl") {
        if (typeof arg !== "string" || !initialTableDefs.has(arg)) {
          return { ok: false, reason: `invalid builtin table '${String(arg)}'` };
        }
        if (!builtinTableCache.has(arg)) builtinTableCache.set(arg, buildFreshBuiltinTable(arg));
        return { ok: true, value: builtinTableCache.get(arg) };
      }
      return { ok: false, reason: `unknown value tag '${tag}'` };
    }

    for (let i = 0; i < rawClosures.length; i++) {
      const rec = rawClosures[i];
      if (!rec || typeof rec !== "object" || Array.isArray(rec)) {
        return { ok: false, code: "invalid_payload", reason: `invalid closure record at ${i}` };
      }
      if (rec.envId !== -1 && (!Number.isInteger(rec.envId) || rec.envId < 0 || rec.envId >= nextEnvs.length)) {
        return { ok: false, code: "invalid_payload", reason: `invalid closure envId at ${i}` };
      }
      if (!Number.isInteger(rec.funcId) || rec.funcId < 0 || rec.funcId >= funcList.length) {
        return { ok: false, code: "invalid_payload", reason: `invalid closure funcId at ${i}` };
      }
      const def = funcList[rec.funcId];
      nextClosures[i] = {
        [LUA_FUNC]: true,
        params: def.params,
        vararg: def.vararg,
        body: def.body,
        env: rec.envId === -1 ? null : nextEnvs[rec.envId],
        funcId: rec.funcId,
      };
    }

    for (let i = 0; i < rawEnvs.length; i++) {
      const rec = rawEnvs[i];
      if (!rec || typeof rec !== "object" || Array.isArray(rec)) {
        return { ok: false, code: "invalid_payload", reason: `invalid env record at ${i}` };
      }
      if (rec.parent !== -1 && (!Number.isInteger(rec.parent) || rec.parent < 0 || rec.parent >= nextEnvs.length)) {
        return { ok: false, code: "invalid_payload", reason: `invalid env parent at ${i}` };
      }
      if (
        !Array.isArray(rec.vars) || !Array.isArray(rec.varargs) ||
        rec.vars.length > MAX_TABLE_ENTRIES || rec.varargs.length > MAX_TABLE_ENTRIES
      ) {
        return { ok: false, code: "invalid_payload", reason: `invalid env vars/varargs at ${i}` };
      }
      nextEnvs[i].parent = rec.parent === -1 ? null : nextEnvs[rec.parent];
    }
    // 0 = unvisited, 1 = visiting, 2 = verified acyclic (O(N) 3-color check).
    const envState = new Uint8Array(rawEnvs.length);
    for (let i = 0; i < rawEnvs.length; i++) {
      if (envState[i] === 2) continue;
      const path = [];
      let curIdx = i;
      while (curIdx !== -1 && envState[curIdx] === 0) {
        envState[curIdx] = 1;
        path.push(curIdx);
        curIdx = rawEnvs[curIdx].parent;
      }
      if (curIdx !== -1 && envState[curIdx] === 1) {
        return { ok: false, code: "invalid_payload", reason: "env parent cycle detected" };
      }
      for (let j = 0; j < path.length; j++) envState[path[j]] = 2;
    }

    for (let i = 0; i < rawEnvs.length; i++) {
      const rec = rawEnvs[i];
      for (const pair of rec.vars) {
        if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string") {
          return { ok: false, code: "invalid_payload", reason: `invalid env var pair at ${i}` };
        }
        const dv = decodeVal(pair[1]);
        if (!dv.ok) return { ok: false, code: "invalid_payload", reason: dv.reason };
        nextEnvs[i].vars.set(pair[0], dv.value);
      }
      for (const va of rec.varargs) {
        const dv = decodeVal(va);
        if (!dv.ok) return { ok: false, code: "invalid_payload", reason: dv.reason };
        nextEnvs[i].varargs.push(dv.value);
      }
    }

    let nextTotalEntries = 0;
    for (let i = 0; i < rawTables.length; i++) {
      const entries = rawTables[i];
      if (!Array.isArray(entries) || entries.length > MAX_TABLE_ENTRIES) {
        return { ok: false, code: "invalid_payload", reason: `invalid table entries at ${i}` };
      }
      const seenKeys = new Set();
      for (const pair of entries) {
        if (!Array.isArray(pair) || pair.length !== 2) {
          return { ok: false, code: "invalid_payload", reason: `invalid table entry pair at ${i}` };
        }
        const dk = decodeVal(pair[0], true);
        if (!dk.ok) return { ok: false, code: "invalid_payload", reason: dk.reason };
        const key = normKey(dk.value);
        if (key === null) return { ok: false, code: "invalid_payload", reason: "invalid table key in vmState" };
        if (seenKeys.has(key)) {
          return { ok: false, code: "invalid_payload", reason: `duplicate table key in vmState at table ${i}` };
        }
        seenKeys.add(key);
        const dv = decodeVal(pair[1]);
        if (!dv.ok) return { ok: false, code: "invalid_payload", reason: dv.reason };
        if (dv.value !== null) {
          nextTotalEntries += 1;
          if (nextTotalEntries > MAX_TOTAL_TABLE_ENTRIES) {
            return { ok: false, code: "invalid_payload", reason: "total table entries exceed limit" };
          }
          nextTables[i].map.set(key, dv.value);
        }
      }
    }

    const deletedSet = new Set();
    for (const name of deletedGlobals) {
      if (typeof name !== "string" || !initialGlobals.has(name)) {
        return { ok: false, code: "invalid_payload", reason: `invalid deleted global '${String(name)}'` };
      }
      deletedSet.add(name);
    }

    const nextGlobalEnv = new Map();
    for (const [name, initVal] of initialGlobals.entries()) {
      if (deletedSet.has(name)) continue;
      if (initialTableDefs.has(name)) {
        if (!builtinTableCache.has(name)) builtinTableCache.set(name, buildFreshBuiltinTable(name));
        nextGlobalEnv.set(name, builtinTableCache.get(name));
      } else {
        nextGlobalEnv.set(name, initVal);
      }
    }
    const seenGlobalOverrides = new Set();
    for (const pair of rawGlobals) {
      if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string") {
        return { ok: false, code: "invalid_payload", reason: "invalid global entry in vmState" };
      }
      if (seenGlobalOverrides.has(pair[0])) {
        return { ok: false, code: "invalid_payload", reason: `duplicate global entry '${pair[0]}'` };
      }
      seenGlobalOverrides.add(pair[0]);
      const dv = decodeVal(pair[1]);
      if (!dv.ok) return { ok: false, code: "invalid_payload", reason: dv.reason };
      if (dv.value === null) nextGlobalEnv.delete(pair[0]);
      else nextGlobalEnv.set(pair[0], dv.value);
    }
    if (nextGlobalEnv.size > MAX_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "globalEnv exceeds max entries" };
    }

    globalEnv.clear();
    for (const [k, v] of nextGlobalEnv.entries()) globalEnv.set(k, v);
    totalTableEntries = nextTotalEntries;
    for (const [name, tbl] of builtinTableCache.entries()) {
      initialGlobals.set(name, tbl);
      initialTableNameByObj.set(tbl, name);
    }
    return { ok: true };
  }

  return {
    resetFuel(limit = maxFuel) { fuelUsed = 0; fuelLimit = limit; },
    getFuelUsed: () => fuelUsed,
    runBlock(astNode) { execBlock(astNode, null); },
    callGlobal(name, args = []) {
      const fn = globalEnv.get(name);
      if (!isLuaFunc(fn)) return false;
      callValue(fn, args);
      return true;
    },
    hasGlobalFunc(name) { return isLuaFunc(globalEnv.get(name)); },
    serializeState,
    restoreState,
  };
}

// ---------- Adapter ----------

export function createPico8Adapter(systemDescriptor = PICO8_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "pico8", "PICO-8");

  const rgbaOut = new Uint8Array(FB_PIXELS * 4);
  let loaded = false;
  let paused = false;
  let frameDirty = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let fuelUsed = 0;
  let lastErrorCode = null;
  let pinnedBytes = null;
  let loadedCartId = null;
  let loadedSha256 = null;
  let state = null;

  function makeState(cart, preserveCartData = null, ast = null) {
    const fb = new Uint8Array(FB_PIXELS);
    const prevFb = new Uint8Array(FB_PIXELS);
    const ram = new Uint8Array(RAM_BYTES);
    const sprites = new Uint8Array(cart.sprites);
    const flags = new Uint8Array(cart.flags);
    const map = new Uint8Array(cart.map);
    const cartdata = new Int32Array(CARTDATA_SLOTS);
    if (preserveCartData) cartdata.set(preserveCartData);
    const drawPal = new Uint8Array(16);
    const screenPal = new Uint8Array(16);
    for (let i = 0; i < 16; i++) { drawPal[i] = i; screenPal[i] = i; }
    let paltMask = 1; // color 0 transparent by default
    let drawColor = 7;
    let camX = 0;
    let camY = 0;
    let cursorX = 0;
    let cursorY = 0;
    const clipRect = { x: 0, y: 0, w: WIDTH, h: HEIGHT };
    const buttons = new Uint32Array(1);
    const prevButtons = new Uint32Array(1);
    const audioEvents = [];
    const traceEntries = [];
    let rng = (0x9e3779b9 ^ parseInt(cart.digest.slice(0, 8), 16)) >>> 0;
    let frameCount = 0;
    let targetHz = 30;
    let cartdataName = null;
    let halted = false;

    const rngNext = () => {
      rng = (rng + 0x6d2b79f5) >>> 0;
      let t = Math.imul(rng ^ (rng >>> 15), 1 | rng);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const rngSeed = (seed) => { rng = (Math.floor(seed * 65536) >>> 0) || 0x9e3779b9; };

    function getClipBounds() {
      const minX = Math.max(0, clipRect.x);
      const minY = Math.max(0, clipRect.y);
      const maxX = Math.min(WIDTH - 1, clipRect.x + clipRect.w - 1);
      const maxY = Math.min(HEIGHT - 1, clipRect.y + clipRect.h - 1);
      if (minX > maxX || minY > maxY) return null;
      return { minX, minY, maxX, maxY };
    }

    function clipSegment(x0, y0, x1, y1, minX, minY, maxX, maxY) {
      const dx = x1 - x0;
      const dy = y1 - y0;
      let t0 = 0;
      let t1 = 1;
      const tests = [
        [-dx, x0 - minX],
        [dx, maxX - x0],
        [-dy, y0 - minY],
        [dy, maxY - y0],
      ];
      for (const [p, q] of tests) {
        if (p === 0) {
          if (q < 0) return null;
        } else {
          const r = q / p;
          if (p < 0) {
            if (r > t1) return null;
            if (r > t0) t0 = r;
          } else {
            if (r < t0) return null;
            if (r < t1) t1 = r;
          }
        }
      }
      return [x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy];
    }

    function setScreenPix(sx, sy, col) {
      if (!(sx >= clipRect.x && sy >= clipRect.y && sx < clipRect.x + clipRect.w && sy < clipRect.y + clipRect.h)) return;
      if (!(sx >= 0 && sy >= 0 && sx < WIDTH && sy < HEIGHT)) return;
      fb[sy * WIDTH + sx] = drawPal[col & 0x0f] & 0x0f;
    }

    function setRawPix(x, y, col) {
      if (!Number.isFinite(x) || !Number.isFinite(y)) return;
      const sx = Math.floor(x) - camX;
      const sy = Math.floor(y) - camY;
      setScreenPix(sx, sy, col);
    }

    function pickCol(col) {
      if (col !== undefined && col !== null) drawColor = Math.floor(luaToNumber(col) ?? drawColor) & 0x0f;
      return drawColor;
    }

    function drawHLineScreen(x0, x1, sy, col) {
      if (!Number.isFinite(x0) || !Number.isFinite(x1) || !Number.isFinite(sy)) return;
      const b = getClipBounds();
      if (!b) return;
      const iy = Math.floor(sy);
      if (iy < b.minY || iy > b.maxY) return;
      const sx = Math.max(b.minX, Math.floor(Math.min(x0, x1)));
      const ex = Math.min(b.maxX, Math.floor(Math.max(x0, x1)));
      const mapped = drawPal[col & 0x0f] & 0x0f;
      const rowOff = iy * WIDTH;
      for (let x = sx; x <= ex; x++) fb[rowOff + x] = mapped;
    }

    function drawHLine(x0, x1, y, col) {
      if (!Number.isFinite(x0) || !Number.isFinite(x1) || !Number.isFinite(y)) return;
      drawHLineScreen(x0 - camX, x1 - camX, y - camY, col);
    }

    function drawLine(x0, y0, x1, y1, col) {
      if (!Number.isFinite(x0) || !Number.isFinite(y0) || !Number.isFinite(x1) || !Number.isFinite(y1)) return;
      const b = getClipBounds();
      if (!b) return;
      let ix0 = Math.floor(x0) - camX;
      let iy0 = Math.floor(y0) - camY;
      let ix1 = Math.floor(x1) - camX;
      let iy1 = Math.floor(y1) - camY;
      const inside0 = ix0 >= b.minX && ix0 <= b.maxX && iy0 >= b.minY && iy0 <= b.maxY;
      const inside1 = ix1 >= b.minX && ix1 <= b.maxX && iy1 >= b.minY && iy1 <= b.maxY;
      if (!inside0 || !inside1) {
        const clipped = clipSegment(ix0, iy0, ix1, iy1, b.minX, b.minY, b.maxX, b.maxY);
        if (!clipped) return;
        ix0 = Math.max(b.minX, Math.min(b.maxX, Math.round(clipped[0])));
        iy0 = Math.max(b.minY, Math.min(b.maxY, Math.round(clipped[1])));
        ix1 = Math.max(b.minX, Math.min(b.maxX, Math.round(clipped[2])));
        iy1 = Math.max(b.minY, Math.min(b.maxY, Math.round(clipped[3])));
      }
      const dx = Math.abs(ix1 - ix0);
      const dy = -Math.abs(iy1 - iy0);
      const sx = ix0 < ix1 ? 1 : -1;
      const sy = iy0 < iy1 ? 1 : -1;
      let err = dx + dy;
      const maxSteps = WIDTH + HEIGHT + 2;
      for (let step = 0; step < maxSteps; step++) {
        setScreenPix(ix0, iy0, col);
        if (ix0 === ix1 && iy0 === iy1) break;
        const e2 = 2 * err;
        if (e2 >= dy) { err += dy; ix0 += sx; }
        if (e2 <= dx) { err += dx; iy0 += sy; }
      }
    }

    function drawCirc(cx, cy, r, col, filled) {
      if (!Number.isFinite(cx) || !Number.isFinite(cy) || !Number.isFinite(r)) return;
      const b = getClipBounds();
      if (!b) return;
      const icx = Math.floor(cx) - camX;
      const icy = Math.floor(cy) - camY;
      const ir = Math.floor(r);
      if (ir < 0) return;
      if (icx + ir < b.minX || icx - ir > b.maxX || icy + ir < b.minY || icy - ir > b.maxY) return;
      if (ir > Math.max(WIDTH, HEIGHT) * 2) {
        const r2 = ir * ir;
        for (let py = b.minY; py <= b.maxY; py++) {
          const dy = py - icy;
          const rem = r2 - dy * dy;
          if (rem < 0) continue;
          const dx = Math.sqrt(rem);
          if (filled) {
            drawHLineScreen(icx - dx, icx + dx, py, col);
          } else {
            setScreenPix(Math.round(icx - dx), py, col);
            setScreenPix(Math.round(icx + dx), py, col);
          }
        }
        if (!filled) {
          for (let px = b.minX; px <= b.maxX; px++) {
            const dx = px - icx;
            const rem = r2 - dx * dx;
            if (rem < 0) continue;
            const dy = Math.sqrt(rem);
            setScreenPix(px, Math.round(icy - dy), col);
            setScreenPix(px, Math.round(icy + dy), col);
          }
        }
        return;
      }
      let x = ir, y = 0, err = 1 - ir;
      while (x >= y) {
        if (filled) {
          drawHLineScreen(icx - x, icx + x, icy + y, col);
          drawHLineScreen(icx - x, icx + x, icy - y, col);
          drawHLineScreen(icx - y, icx + y, icy + x, col);
          drawHLineScreen(icx - y, icx + y, icy - x, col);
        } else {
          setScreenPix(icx + x, icy + y, col); setScreenPix(icx + y, icy + x, col);
          setScreenPix(icx - y, icy + x, col); setScreenPix(icx - x, icy + y, col);
          setScreenPix(icx - x, icy - y, col); setScreenPix(icx - y, icy - x, col);
          setScreenPix(icx + y, icy - x, col); setScreenPix(icx + x, icy - y, col);
        }
        y += 1;
        if (err < 0) err += 2 * y + 1;
        else { x -= 1; err += 2 * (y - x) + 1; }
      }
    }

    function drawSpr(n, x, y, w = 1, h = 1, flipX = false, flipY = false) {
      const id = Math.floor(n);
      const pw = Math.max(0, Math.min(WIDTH, Math.floor(w * 8)));
      const ph = Math.max(0, Math.min(HEIGHT, Math.floor(h * 8)));
      const sx0 = (id % 16) * 8;
      const sy0 = Math.floor(id / 16) * 8;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      for (let py = 0; py < ph; py++) {
        for (let px = 0; px < pw; px++) {
          const srcX = sx0 + (flipX ? pw - 1 - px : px);
          const srcY = sy0 + (flipY ? ph - 1 - py : py);
          if (srcX < 0 || srcY < 0 || srcX >= 128 || srcY >= 128) continue;
          const col = sprites[srcY * 128 + srcX] & 0x0f;
          if ((paltMask & (1 << col)) !== 0) continue;
          setRawPix(ix + px, iy + py, col);
        }
      }
    }

    function drawText(strVal, x, y, col) {
      const s = luaToString(strVal);
      const c = pickCol(col);
      let cx = x !== undefined && x !== null ? Math.floor(luaToNumber(x) ?? cursorX) : cursorX;
      let cy = y !== undefined && y !== null ? Math.floor(luaToNumber(y) ?? cursorY) : cursorY;
      const startX = cx;
      for (let i = 0; i < s.length; i++) {
        const ch = s[i];
        if (ch === "\n") { cx = startX; cy += 6; continue; }
        let code = ch.charCodeAt(0);
        if (code >= 0x61 && code <= 0x7a) code -= 0x20;
        const glyph = FONT_3X5[code] || FONT_3X5[0x3f];
        for (let row = 0; row < 5; row++) {
          const bits = glyph[row];
          for (let px = 0; px < 3; px++) {
            if (bits & (1 << (2 - px))) setRawPix(cx + px, cy + row, c);
          }
        }
        cx += 4;
      }
      cursorX = startX;
      cursorY = cy + 6;
      return cx;
    }

    const p8Globals = {
      type: ([v]) => luaType(v),
      tostr: ([v, flags]) => {
        if (flags === true || flags === 1) {
          const n = Math.trunc(luaToNumber(v) ?? 0) >>> 0;
          return "0x" + n.toString(16).padStart(8, "0");
        }
        return luaToString(v);
      },
      tonum: ([v]) => luaToNumber(v),
      pairs: ([t], helpers) => {
        if (!isLuaTable(t)) throw new P8Error("runtime_error", "pairs() expects a table");
        const keys = [...t.map.keys()];
        let idx = 0;
        const iter = helpers.makeNative(() => {
          if (idx >= keys.length) return [null];
          const k = keys[idx++];
          return [k, helpers.tableGet(t, k)];
        });
        return [iter, t, null];
      },
      ipairs: ([t], helpers) => {
        if (!isLuaTable(t)) throw new P8Error("runtime_error", "ipairs() expects a table");
        const iter = helpers.makeNative(([, prev]) => {
          const nextIdx = (prev === null || prev === undefined ? 0 : prev) + 1;
          if (!t.map.has(nextIdx)) return [null];
          return [nextIdx, t.map.get(nextIdx)];
        });
        return [iter, t, 0];
      },
      add: ([t, val, idx], helpers) => {
        if (!isLuaTable(t)) return null;
        const len = luaTableLen(t);
        if (idx === undefined || idx === null) {
          helpers.tableSet(t, len + 1, val);
        } else {
          const pos = Math.max(1, Math.min(len + 1, Math.floor(luaToNumber(idx) ?? len + 1)));
          for (let i = len; i >= pos; i--) helpers.tableSet(t, i + 1, helpers.tableGet(t, i));
          helpers.tableSet(t, pos, val);
        }
        return val;
      },
      del: ([t, val], helpers) => {
        if (!isLuaTable(t)) return null;
        const len = luaTableLen(t);
        for (let i = 1; i <= len; i++) {
          if (helpers.tableGet(t, i) === val) {
            for (let j = i; j < len; j++) helpers.tableSet(t, j, helpers.tableGet(t, j + 1));
            helpers.tableSet(t, len, null);
            return val;
          }
        }
        return null;
      },
      deli: ([t, idx], helpers) => {
        if (!isLuaTable(t)) return null;
        const len = luaTableLen(t);
        if (len === 0) return null;
        const rawPos = idx === undefined || idx === null ? len : luaToNumber(idx);
        const pos = rawPos === null ? NaN : Math.floor(rawPos);
        if (!Number.isFinite(pos) || pos < 1 || pos > len) return null;
        const removed = helpers.tableGet(t, pos);
        for (let j = pos; j < len; j++) helpers.tableSet(t, j, helpers.tableGet(t, j + 1));
        helpers.tableSet(t, len, null);
        return removed;
      },
      all: ([t], helpers) => {
        if (!isLuaTable(t)) return helpers.makeNative(() => [null]);
        const snap = [];
        const len = luaTableLen(t);
        for (let k = 1; k <= len; k++) {
          const v = helpers.tableGet(t, k);
          if (v !== null) snap.push(v);
        }
        let i = 0;
        return helpers.makeNative(() => (i < snap.length ? [snap[i++]] : [null]));
      },
      count: ([t, val], helpers) => {
        if (!isLuaTable(t)) return 0;
        const len = luaTableLen(t);
        if (val === undefined) return len;
        let c = 0;
        for (let i = 1; i <= len; i++) if (helpers.tableGet(t, i) === val) c += 1;
        return c;
      },
      foreach: ([t, fn], helpers) => {
        if (!isLuaTable(t) || !isLuaFunc(fn)) return null;
        const len = luaTableLen(t);
        const snap = [];
        for (let i = 1; i <= len; i++) snap.push(helpers.tableGet(t, i));
        for (const v of snap) {
          helpers.tick(1);
          helpers.callValue(fn, [v]);
        }
        return null;
      },
      // PICO-8 math (trig uses 0..1 turns, negated sin).
      flr: ([x]) => Math.floor(luaToNumber(x) ?? 0),
      ceil: ([x]) => Math.ceil(luaToNumber(x) ?? 0),
      abs: ([x]) => Math.abs(luaToNumber(x) ?? 0),
      min: ([a, b = 0]) => Math.min(luaToNumber(a) ?? 0, luaToNumber(b) ?? 0),
      max: ([a, b = 0]) => Math.max(luaToNumber(a) ?? 0, luaToNumber(b) ?? 0),
      mid: ([a, b, c]) => {
        const x = luaToNumber(a) ?? 0, y = luaToNumber(b) ?? 0, z = luaToNumber(c) ?? 0;
        return [x, y, z].sort((u, v) => u - v)[1];
      },
      sgn: ([x]) => ((luaToNumber(x) ?? 0) < 0 ? -1 : 1),
      sqrt: ([x]) => { const n = luaToNumber(x) ?? 0; return n <= 0 ? 0 : Math.sqrt(n); },
      sin: ([x]) => -Math.sin((luaToNumber(x) ?? 0) * Math.PI * 2),
      cos: ([x]) => Math.cos((luaToNumber(x) ?? 0) * Math.PI * 2),
      atan2: ([dx, dy]) => {
        let angle = Math.atan2(-(luaToNumber(dy) ?? 0), luaToNumber(dx) ?? 0) / (Math.PI * 2);
        if (angle < 0) angle += 1;
        return angle;
      },
      rnd: ([x = 1], helpers) => {
        if (isLuaTable(x)) {
          const len = luaTableLen(x);
          return len === 0 ? null : helpers.tableGet(x, Math.floor(rngNext() * len) + 1);
        }
        return rngNext() * (luaToNumber(x) ?? 1);
      },
      srand: ([s = 0]) => { rngSeed(luaToNumber(s) ?? 0); return null; },
      band: ([a, b]) => (Math.trunc(luaToNumber(a) ?? 0) | 0) & (Math.trunc(luaToNumber(b) ?? 0) | 0),
      bor: ([a, b]) => (Math.trunc(luaToNumber(a) ?? 0) | 0) | (Math.trunc(luaToNumber(b) ?? 0) | 0),
      bxor: ([a, b]) => (Math.trunc(luaToNumber(a) ?? 0) | 0) ^ (Math.trunc(luaToNumber(b) ?? 0) | 0),
      bnot: ([a]) => ~(Math.trunc(luaToNumber(a) ?? 0) | 0),
      shl: ([a, b]) => { const s = Math.trunc(luaToNumber(b) ?? 0); return s >= 32 ? 0 : (Math.trunc(luaToNumber(a) ?? 0) | 0) << s; },
      shr: ([a, b]) => { const s = Math.trunc(luaToNumber(b) ?? 0); return s >= 32 ? 0 : (Math.trunc(luaToNumber(a) ?? 0) | 0) >> s; },
      lshr: ([a, b]) => { const s = Math.trunc(luaToNumber(b) ?? 0); return s >= 32 ? 0 : (Math.trunc(luaToNumber(a) ?? 0) | 0) >>> s; },
      sub: ([s, i, j]) => {
        const str = luaToString(s);
        const n = str.length;
        let start = Math.trunc(luaToNumber(i) ?? 1);
        let end = j === undefined || j === null ? n : Math.trunc(luaToNumber(j) ?? n);
        if (start < 0) start = n + start + 1;
        if (end < 0) end = n + end + 1;
        start = Math.max(1, start);
        end = Math.min(n, end);
        return start > end ? "" : str.slice(start - 1, end);
      },
      chr: (args, helpers) => helpers.checkString(args.map((a) => String.fromCharCode(Math.trunc(luaToNumber(a) ?? 0) & 0xff)).join("")),
      ord: ([s, i = 1, n = 1]) => {
        const str = luaToString(s);
        const rawStart = luaToNumber(i) ?? 1;
        if (!Number.isFinite(rawStart)) return [null];
        const start = Math.max(1, Math.trunc(rawStart));
        const startIdx = start - 1;
        if (startIdx >= str.length) return [null];
        const rawCount = luaToNumber(n) ?? 1;
        const maxCount = Math.max(0, str.length - startIdx);
        const count = Number.isFinite(rawCount)
          ? Math.min(maxCount, Math.max(0, Math.trunc(rawCount)))
          : (rawCount > 0 ? maxCount : 0);
        const out = [];
        for (let k = 0; k < count; k++) {
          out.push(str.charCodeAt(startIdx + k));
        }
        return out.length === 0 ? [null] : out;
      },
      // Graphics API
      cls: ([col = 0]) => { fb.fill((luaToNumber(col) ?? 0) & 0x0f); cursorX = 0; cursorY = 0; return null; },
      color: ([col = 6]) => { const prev = drawColor; drawColor = (luaToNumber(col) ?? 6) & 0x0f; return prev; },
      camera: ([x = 0, y = 0]) => {
        const px = camX, py = camY;
        camX = Math.floor(luaToNumber(x) ?? 0);
        camY = Math.floor(luaToNumber(y) ?? 0);
        return [px, py];
      },
      clip: ([x, y, w, h]) => {
        if (x === undefined || x === null) {
          clipRect.x = 0; clipRect.y = 0; clipRect.w = WIDTH; clipRect.h = HEIGHT;
        } else {
          const rx = luaToNumber(x);
          const ry = luaToNumber(y);
          const rw = luaToNumber(w);
          const rh = luaToNumber(h);
          const nx = rx !== null && Number.isFinite(rx) ? Math.floor(rx) : 0;
          const ny = ry !== null && Number.isFinite(ry) ? Math.floor(ry) : 0;
          const nw = rw !== null && Number.isFinite(rw) ? Math.floor(rw) : WIDTH;
          const nh = rh !== null && Number.isFinite(rh) ? Math.floor(rh) : HEIGHT;
          clipRect.x = Math.max(0, Math.min(WIDTH, nx));
          clipRect.y = Math.max(0, Math.min(HEIGHT, ny));
          clipRect.w = Math.max(0, Math.min(WIDTH - clipRect.x, nw));
          clipRect.h = Math.max(0, Math.min(HEIGHT - clipRect.y, nh));
        }
        return null;
      },
      pal: ([c0, c1, p = 0]) => {
        if (c0 === undefined || c0 === null) {
          for (let i = 0; i < 16; i++) { drawPal[i] = i; screenPal[i] = i; }
          paltMask = 1;
          return null;
        }
        const i0 = Math.floor(luaToNumber(c0) ?? 0) & 0x0f;
        const i1 = Math.floor(luaToNumber(c1) ?? i0) & 0x0f;
        const mode = Math.floor(luaToNumber(p) ?? 0);
        if (mode === 1) {
          const prev = screenPal[i0];
          screenPal[i0] = i1;
          return prev;
        }
        const prev = drawPal[i0];
        drawPal[i0] = i1;
        return prev;
      },
      palt: ([c, t]) => {
        if (c === undefined || c === null) { paltMask = 1; return null; }
        if (t === undefined || t === null) {
          paltMask = Math.trunc(luaToNumber(c) ?? 1) & 0xffff;
          return null;
        }
        const col = Math.floor(luaToNumber(c) ?? 0) & 0x0f;
        if (luaTruthy(t)) paltMask |= (1 << col);
        else paltMask &= ~(1 << col);
        return null;
      },
      pset: ([x, y, col]) => { setRawPix(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, pickCol(col)); return null; },
      pget: ([x, y]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0) - camX;
        const iy = Math.floor(luaToNumber(y) ?? 0) - camY;
        if (!(ix >= 0 && iy >= 0 && ix < WIDTH && iy < HEIGHT)) return 0;
        return fb[iy * WIDTH + ix];
      },
      line: ([x0, y0, x1, y1, col]) => {
        drawLine(luaToNumber(x0) ?? 0, luaToNumber(y0) ?? 0, luaToNumber(x1) ?? 0, luaToNumber(y1) ?? 0, pickCol(col));
        return null;
      },
      rect: ([x0, y0, x1, y1, col]) => {
        const c = pickCol(col);
        const nx0 = luaToNumber(x0) ?? 0, ny0 = luaToNumber(y0) ?? 0;
        const nx1 = luaToNumber(x1) ?? 0, ny1 = luaToNumber(y1) ?? 0;
        if (!Number.isFinite(nx0) || !Number.isFinite(ny0) || !Number.isFinite(nx1) || !Number.isFinite(ny1)) return null;
        const b = getClipBounds();
        if (!b) return null;
        const lx = Math.floor(Math.min(nx0, nx1)) - camX;
        const rx = Math.floor(Math.max(nx0, nx1)) - camX;
        const ty = Math.floor(Math.min(ny0, ny1)) - camY;
        const by = Math.floor(Math.max(ny0, ny1)) - camY;
        drawHLineScreen(lx, rx, ty, c);
        drawHLineScreen(lx, rx, by, c);
        const sy = Math.max(b.minY, ty);
        const ey = Math.min(b.maxY, by);
        const drawL = lx >= b.minX && lx <= b.maxX;
        const drawR = rx >= b.minX && rx <= b.maxX;
        for (let y = sy; y <= ey; y++) {
          if (drawL) setScreenPix(lx, y, c);
          if (drawR) setScreenPix(rx, y, c);
        }
        return null;
      },
      rectfill: ([x0, y0, x1, y1, col]) => {
        const c = pickCol(col);
        const nx0 = luaToNumber(x0) ?? 0, ny0 = luaToNumber(y0) ?? 0;
        const nx1 = luaToNumber(x1) ?? 0, ny1 = luaToNumber(y1) ?? 0;
        if (!Number.isFinite(nx0) || !Number.isFinite(ny0) || !Number.isFinite(nx1) || !Number.isFinite(ny1)) return null;
        const b = getClipBounds();
        if (!b) return null;
        const lx = Math.floor(Math.min(nx0, nx1)) - camX;
        const rx = Math.floor(Math.max(nx0, nx1)) - camX;
        const ty = Math.floor(Math.min(ny0, ny1)) - camY;
        const by = Math.floor(Math.max(ny0, ny1)) - camY;
        const sy = Math.max(b.minY, ty);
        const ey = Math.min(b.maxY, by);
        for (let y = sy; y <= ey; y++) drawHLineScreen(lx, rx, y, c);
        return null;
      },
      circ: ([x, y, r = 4, col]) => {
        drawCirc(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(r) ?? 4, pickCol(col), false);
        return null;
      },
      circfill: ([x, y, r = 4, col]) => {
        drawCirc(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(r) ?? 4, pickCol(col), true);
        return null;
      },
      oval: ([x0, y0, x1, y1, col]) => {
        const c = pickCol(col);
        const b = getClipBounds();
        if (!b) return null;
        rasterizeEllipse(
          (luaToNumber(x0) ?? 0) - camX, (luaToNumber(y0) ?? 0) - camY,
          (luaToNumber(x1) ?? 0) - camX, (luaToNumber(y1) ?? 0) - camY,
          false,
          (px, py) => setScreenPix(px, py, c),
          (ax, bx, py) => drawHLineScreen(ax, bx, py, c),
          b
        );
        return null;
      },
      ovalfill: ([x0, y0, x1, y1, col]) => {
        const c = pickCol(col);
        const b = getClipBounds();
        if (!b) return null;
        rasterizeEllipse(
          (luaToNumber(x0) ?? 0) - camX, (luaToNumber(y0) ?? 0) - camY,
          (luaToNumber(x1) ?? 0) - camX, (luaToNumber(y1) ?? 0) - camY,
          true,
          (px, py) => setScreenPix(px, py, c),
          (ax, bx, py) => drawHLineScreen(ax, bx, py, c),
          b
        );
        return null;
      },
      spr: ([n, x = 0, y = 0, w = 1, h = 1, fx = false, fy = false]) => {
        drawSpr(luaToNumber(n) ?? 0, luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(w) ?? 1, luaToNumber(h) ?? 1, luaTruthy(fx), luaTruthy(fy));
        return null;
      },
      sget: ([x, y]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0), iy = Math.floor(luaToNumber(y) ?? 0);
        return ix >= 0 && iy >= 0 && ix < 128 && iy < 128 ? sprites[iy * 128 + ix] : 0;
      },
      sset: ([x, y, col]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0), iy = Math.floor(luaToNumber(y) ?? 0);
        if (ix >= 0 && iy >= 0 && ix < 128 && iy < 128) sprites[iy * 128 + ix] = pickCol(col);
        return null;
      },
      fget: ([n, f]) => {
        const id = Math.floor(luaToNumber(n) ?? 0);
        if (id < 0 || id >= FLAGS_BYTES) return f === undefined ? 0 : false;
        if (f === undefined || f === null) return flags[id];
        return (flags[id] & (1 << Math.floor(luaToNumber(f) ?? 0))) !== 0;
      },
      fset: ([n, f, v]) => {
        const id = Math.floor(luaToNumber(n) ?? 0);
        if (id < 0 || id >= FLAGS_BYTES) return null;
        if (v === undefined) flags[id] = Math.floor(luaToNumber(f) ?? 0) & 0xff;
        else if (luaTruthy(v)) flags[id] |= (1 << Math.floor(luaToNumber(f) ?? 0));
        else flags[id] &= ~(1 << Math.floor(luaToNumber(f) ?? 0));
        return null;
      },
      mget: ([x, y]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0), iy = Math.floor(luaToNumber(y) ?? 0);
        return ix >= 0 && iy >= 0 && ix < MAP_WIDTH && iy < MAP_HEIGHT ? map[iy * MAP_WIDTH + ix] : 0;
      },
      mset: ([x, y, v]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0), iy = Math.floor(luaToNumber(y) ?? 0);
        if (ix >= 0 && iy >= 0 && ix < MAP_WIDTH && iy < MAP_HEIGHT) map[iy * MAP_WIDTH + ix] = Math.floor(luaToNumber(v) ?? 0) & 0xff;
        return null;
      },
      map: ([cx = 0, cy = 0, sx = 0, sy = 0, cw = 128, ch = 64, layer = 0]) => {
        const ix = Math.floor(luaToNumber(cx) ?? 0);
        const iy = Math.floor(luaToNumber(cy) ?? 0);
        const ox = Math.floor(luaToNumber(sx) ?? 0);
        const oy = Math.floor(luaToNumber(sy) ?? 0);
        const w = Math.min(MAP_WIDTH, Math.max(0, Math.floor(luaToNumber(cw) ?? 128)));
        const h = Math.min(MAP_HEIGHT, Math.max(0, Math.floor(luaToNumber(ch) ?? 64)));
        const mask = Math.floor(luaToNumber(layer) ?? 0) & 0xff;
        for (let row = 0; row < h; row++) {
          for (let col = 0; col < w; col++) {
            const mx = ix + col, my = iy + row;
            if (mx < 0 || my < 0 || mx >= MAP_WIDTH || my >= MAP_HEIGHT) continue;
            const tile = map[my * MAP_WIDTH + mx];
            if (tile === 0) continue;
            if (mask !== 0 && (flags[tile] & mask) !== mask) continue;
            drawSpr(tile, ox + col * 8, oy + row * 8, 1, 1, false, false);
          }
        }
        return null;
      },
      print: ([text, x, y, col]) => drawText(text, x, y, col),
      btn: ([i = 0, p = 0]) => {
        const idx = Math.floor(luaToNumber(i) ?? 0) + Math.floor(luaToNumber(p) ?? 0) * 6;
        return idx >= 0 && idx < 32 ? (buttons[0] & (1 << idx)) !== 0 : false;
      },
      btnp: ([i = 0, p = 0]) => {
        const idx = Math.floor(luaToNumber(i) ?? 0) + Math.floor(luaToNumber(p) ?? 0) * 6;
        return idx >= 0 && idx < 32 ? (buttons[0] & (1 << idx)) !== 0 && (prevButtons[0] & (1 << idx)) === 0 : false;
      },
      cartdata: ([name]) => {
        cartdataName = luaToString(name ?? "").slice(0, 64);
        return true;
      },
      dget: ([index]) => {
        const idx = Math.floor(luaToNumber(index) ?? 0);
        return idx >= 0 && idx < CARTDATA_SLOTS ? cartdata[idx] : 0;
      },
      dset: ([index, val]) => {
        const idx = Math.floor(luaToNumber(index) ?? 0);
        if (idx >= 0 && idx < CARTDATA_SLOTS) cartdata[idx] = Math.trunc(luaToNumber(val) ?? 0) | 0;
        return null;
      },
      time: () => frameCount / targetHz,
      t: () => frameCount / targetHz,
      peek: ([addr]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        return a >= 0 && a < RAM_BYTES ? ram[a] : 0;
      },
      poke: ([addr, val]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a >= 0 && a < RAM_BYTES) ram[a] = Math.trunc(luaToNumber(val) ?? 0) & 0xff;
        return null;
      },
      peek2: ([addr]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a < 0 || a + 1 >= RAM_BYTES) return 0;
        return (ram[a] | (ram[a + 1] << 8)) << 16 >> 16;
      },
      poke2: ([addr, val]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a >= 0 && a + 1 < RAM_BYTES) {
          const v = Math.trunc(luaToNumber(val) ?? 0);
          ram[a] = v & 0xff;
          ram[a + 1] = (v >> 8) & 0xff;
        }
        return null;
      },
      peek4: ([addr]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a < 0 || a + 3 >= RAM_BYTES) return 0;
        return (ram[a] | (ram[a + 1] << 8) | (ram[a + 2] << 16) | (ram[a + 3] << 24)) | 0;
      },
      poke4: ([addr, val]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a >= 0 && a + 3 < RAM_BYTES) {
          const v = Math.trunc(luaToNumber(val) ?? 0) | 0;
          ram[a] = v & 0xff;
          ram[a + 1] = (v >> 8) & 0xff;
          ram[a + 2] = (v >> 16) & 0xff;
          ram[a + 3] = (v >> 24) & 0xff;
        }
        return null;
      },
      memcpy: ([dst, src, len]) => {
        const d = Math.floor(luaToNumber(dst) ?? 0);
        const s = Math.floor(luaToNumber(src) ?? 0);
        const n = Math.max(0, Math.min(RAM_BYTES, Math.floor(luaToNumber(len) ?? 0)));
        if (s >= 0 && d >= 0 && s + n <= RAM_BYTES && d + n <= RAM_BYTES) ram.copyWithin(d, s, s + n);
        return null;
      },
      memset: ([dst, val, len]) => {
        const d = Math.floor(luaToNumber(dst) ?? 0);
        const v = Math.trunc(luaToNumber(val) ?? 0) & 0xff;
        const n = Math.max(0, Math.min(RAM_BYTES, Math.floor(luaToNumber(len) ?? 0)));
        if (d >= 0 && d + n <= RAM_BYTES) ram.fill(v, d, d + n);
        return null;
      },
      sfx: ([n = -1, ch = -1, off = 0, len = 0]) => {
        if (audioEvents.length >= MAX_AUDIO_EVENTS) audioEvents.shift();
        audioEvents.push({
          kind: "sfx",
          n: Math.trunc(luaToNumber(n) ?? -1),
          channel: Math.trunc(luaToNumber(ch) ?? -1),
          offset: Math.trunc(luaToNumber(off) ?? 0),
          length: Math.trunc(luaToNumber(len) ?? 0),
          frame: frameCount,
          muted: true,
        });
        return null;
      },
      music: ([n = -1]) => {
        if (audioEvents.length >= MAX_AUDIO_EVENTS) audioEvents.shift();
        audioEvents.push({ kind: "music", n: Math.trunc(luaToNumber(n) ?? -1), frame: frameCount, muted: true });
        return null;
      },
      printh: ([msg]) => {
        const s = luaToString(msg ?? "").slice(0, MAX_TRACE_BYTES);
        if (traceEntries.length >= MAX_TRACE_ENTRIES) traceEntries.shift();
        traceEntries.push(s);
        return null;
      },
    };

    const vm = createP8VM({ globals: p8Globals, maxFuel: descriptor.limits.maxFuelPerFrame, ast });

    return {
      cart,
      vm,
      fb,
      prevFb,
      ram,
      sprites,
      flags,
      map,
      cartdata,
      drawPal,
      screenPal,
      buttons,
      prevButtons,
      clipRect,
      audioEvents,
      traceEntries,
      getPaltMask: () => paltMask,
      setPaltMask: (v) => { paltMask = v & 0xffff; },
      getDrawColor: () => drawColor,
      setDrawColor: (v) => { drawColor = v & 0x0f; },
      getCam: () => [camX, camY],
      setCam: (x, y) => { camX = x | 0; camY = y | 0; },
      getCursor: () => [cursorX, cursorY],
      setCursor: (x, y) => { cursorX = x | 0; cursorY = y | 0; },
      getRng: () => rng,
      setRng: (v) => { rng = v >>> 0; },
      getFrameCount: () => frameCount,
      setFrameCount: (v) => { frameCount = v; },
      getTargetHz: () => targetHz,
      setTargetHz: (hz) => { targetHz = hz; },
      getCartdataName: () => cartdataName,
      setCartdataName: (name) => { cartdataName = name; },
      isHalted: () => halted,
      setHalted: (v) => { halted = Boolean(v); },
      snapshotDirty() {
        let dirty = false;
        for (let i = 0; i < FB_PIXELS; i++) {
          if (fb[i] !== prevFb[i]) { dirty = true; break; }
        }
        prevFb.set(fb);
        return dirty;
      },
    };
  }

  function validateCart(bytes) {
    const parsed = parseP8Cartridge(bytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    try {
      parseP8Lua(parsed.source);
    } catch (err) {
      if (err instanceof P8Error) return { ok: false, code: err.code, reason: err.message };
      return { ok: false, code: "runtime_error", reason: err instanceof Error ? err.message : String(err) };
    }
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: parsed.digest,
      sizeBytes: parsed.sizeBytes,
      sfxCount: parsed.sfxCount,
      musicCount: parsed.musicCount,
    };
  }

  function loadInternal(rawBytes, { preserveCartData = false, cartId = null } = {}) {
    const t0 = performance.now();
    const bytes = toBytes(rawBytes);
    const parsed = parseP8Cartridge(bytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      lastErrorCode = parsed.code;
      return parsed;
    }
    let ast;
    try {
      ast = parseP8Lua(parsed.source);
    } catch (err) {
      if (err instanceof P8Error) {
        lastErrorCode = err.code;
        return { ok: false, code: err.code, reason: err.message };
      }
      lastErrorCode = "runtime_error";
      return { ok: false, code: "runtime_error", reason: err instanceof Error ? err.message : String(err) };
    }

    const oldData = preserveCartData && state ? new Int32Array(state.cartdata) : null;
    const next = makeState(parsed, oldData, ast);
    next.vm.resetFuel(descriptor.limits.maxFuelPerFrame);
    try {
      next.vm.runBlock(ast);
      if (next.vm.hasGlobalFunc("_update60")) next.setTargetHz(60);
      else next.setTargetHz(30);
      next.vm.callGlobal("_init", []);
    } catch (err) {
      fuelUsed = next.vm.getFuelUsed();
      if (err instanceof P8Error) {
        lastErrorCode = err.code;
        return { ok: false, code: err.code, reason: err.message };
      }
      lastErrorCode = "runtime_error";
      return { ok: false, code: "runtime_error", reason: err instanceof Error ? err.message : String(err) };
    }

    state = next;
    pinnedBytes = new Uint8Array(bytes);
    loadedSha256 = parsed.digest;
    loadedCartId = cartId || `${descriptor.systemId}/custom`;
    loaded = true;
    paused = false;
    frameDirty = next.snapshotDirty();
    fuelUsed = next.vm.getFuelUsed();
    frameMs = 0;
    guestMs = 0;
    abiMs = 0;
    budgetMisses = 0;
    lastErrorCode = null;
    loadMs = performance.now() - t0;
    return { ok: true, digest: loadedSha256, sizeBytes: parsed.sizeBytes };
  }

  function executeOneFrame() {
    if (!loaded || !state) {
      return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    }
    if (state.isHalted()) {
      return { ok: true, ran: false, frameCount: state.getFrameCount(), frameDirty: false };
    }
    const t0 = performance.now();
    const tGuest0 = performance.now();
    state.vm.resetFuel(descriptor.limits.maxFuelPerFrame);
    try {
      if (state.vm.hasGlobalFunc("_update60")) {
        state.vm.callGlobal("_update60", []);
      } else {
        state.vm.callGlobal("_update", []);
      }
      state.vm.callGlobal("_draw", []);
    } catch (err) {
      paused = true;
      state.setHalted(true);
      fuelUsed = state.vm.getFuelUsed();
      if (err instanceof P8Error) {
        lastErrorCode = err.code;
        return {
          ok: false,
          ran: false,
          code: err.code,
          reason: err.message,
          frameCount: state.getFrameCount(),
          frameDirty: false,
        };
      }
      lastErrorCode = "runtime_error";
      return { ok: false, ran: false, code: "runtime_error", frameCount: state.getFrameCount(), frameDirty: false };
    }
    const tGuest1 = performance.now();
    state.prevButtons[0] = state.buttons[0];
    state.setFrameCount(state.getFrameCount() + 1);
    frameDirty = state.snapshotDirty();
    const tEnd = performance.now();

    fuelUsed = state.vm.getFuelUsed();
    guestMs = tGuest1 - tGuest0;
    frameMs = tEnd - t0;
    abiMs = Math.max(0, frameMs - guestMs);
    if (frameMs > 1000 / state.getTargetHz()) budgetMisses += 1;

    return {
      ok: true,
      ran: true,
      frameCount: state.getFrameCount(),
      frameDirty,
      guestMs,
      abiMs,
      frameMs,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) => validateCart(bytes),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const cartId = typeof meta.cartId === "string" && meta.cartId.trim() ? meta.cartId.trim() : null;
      return loadInternal(bytes, { preserveCartData: false, cartId });
    },
    runFrame() {
      if (!loaded || !state) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) return { ok: true, ran: false, frameCount: state.getFrameCount(), frameDirty: false };
      return executeOneFrame();
    },
    step() { return executeOneFrame(); },
    tickTimer() {
      if (!loaded || !state) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: state.getFrameCount() };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (typeof input.buttons === "number") state.buttons[0] = input.buttons >>> 0;
      if (typeof input.gamepad1 === "number") {
        state.buttons[0] = (state.buttons[0] & ~0x3f) | (input.gamepad1 & 0x3f);
      }
      if (typeof input.gamepad2 === "number") {
        state.buttons[0] = (state.buttons[0] & ~(0x3f << 6)) | ((input.gamepad2 & 0x3f) << 6);
      }
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      if (!Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      state.buttons[0] |= (1 << KEY_TO_BTN[key]);
      return true;
    },
    keyUp(key) {
      if (!loaded || !state) return false;
      if (!Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      state.buttons[0] &= ~(1 << KEY_TO_BTN[key]);
      return true;
    },
    sendText() {
      return { ok: false, reason: "pico8 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !state) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const { fb, screenPal } = state;
      let outIdx = 0;
      for (let i = 0; i < FB_PIXELS; i++) {
        const mapped = (screenPal[fb[i] & 0x0f] & 0x0f) * 3;
        rgbaOut[outIdx++] = PICO8_PALETTE[mapped];
        rgbaOut[outIdx++] = PICO8_PALETTE[mapped + 1];
        rgbaOut[outIdx++] = PICO8_PALETTE[mapped + 2];
        rgbaOut[outIdx++] = 255;
      }
      return { width: WIDTH, height: HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom(rawOpts) {
      const { preserveCartData = true } = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      return loadInternal(pinnedBytes, { preserveCartData, cartId: loadedCartId });
    },
    eject() {
      state = null;
      pinnedBytes = null;
      loadedCartId = null;
      loadedSha256 = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      frameDirty = false;
      fuelUsed = 0;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      try {
        const [camX, camY] = state.getCam();
        const [cursorX, cursorY] = state.getCursor();
        const vmState = state.vm.serializeState();
        const envelope = createSaveEnvelope({
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          cartId: loadedCartId,
          sha256: loadedSha256,
          stateVersion: 1,
          payload: {
            fbBase64: bytesToBase64(state.fb),
            ramBase64: bytesToBase64(state.ram),
            spritesBase64: bytesToBase64(state.sprites),
            cartdataBase64: bytesToBase64(new Uint8Array(state.cartdata.buffer, state.cartdata.byteOffset, state.cartdata.byteLength)),
            drawPalBase64: bytesToBase64(state.drawPal),
            screenPalBase64: bytesToBase64(state.screenPal),
            mapBase64: bytesToBase64(state.map),
            flagsBase64: bytesToBase64(state.flags),
            clipRect: { x: state.clipRect.x, y: state.clipRect.y, w: state.clipRect.w, h: state.clipRect.h },
            paltMask: state.getPaltMask(),
            drawColor: state.getDrawColor(),
            camX,
            camY,
            cursorX,
            cursorY,
            targetHz: state.getTargetHz(),
            cartdataName: state.getCartdataName(),
            audioEvents: state.audioEvents.map((e) => ({ ...e })),
            traceEntries: [...state.traceEntries],
            buttons: state.buttons[0] >>> 0,
            prevButtons: state.prevButtons[0] >>> 0,
            rng: state.getRng(),
            frameCount: state.getFrameCount(),
            paused,
            halted: state.isHalted(),
            vmState,
          },
        });
        return { ok: true, envelope };
      } catch (err) {
        if (err instanceof P8Error) {
          lastErrorCode = err.code;
          return { ok: false, code: err.code, reason: err.message };
        }
        lastErrorCode = "snapshot_failed";
        return { ok: false, code: "snapshot_failed", reason: err instanceof Error ? err.message : String(err) };
      }
    },
    restore(envelope) {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching cartridge before restoring" };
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
      if (envelope.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported PICO-8 save stateVersion ${envelope.stateVersion}` };
      }
      const p = envelope.payload;
      if (
        !p || typeof p !== "object" || Array.isArray(p) ||
        typeof p.fbBase64 !== "string" ||
        typeof p.ramBase64 !== "string" ||
        typeof p.spritesBase64 !== "string" ||
        typeof p.cartdataBase64 !== "string" ||
        typeof p.drawPalBase64 !== "string" ||
        typeof p.screenPalBase64 !== "string" ||
        typeof p.mapBase64 !== "string" ||
        typeof p.flagsBase64 !== "string" ||
        !Number.isInteger(p.paltMask) || p.paltMask < 0 || p.paltMask > 0xffff ||
        !Number.isInteger(p.drawColor) || p.drawColor < 0 || p.drawColor > 15 ||
        !Number.isInteger(p.camX) || !Number.isInteger(p.camY) ||
        !Number.isInteger(p.cursorX) || !Number.isInteger(p.cursorY) ||
        (p.targetHz !== 30 && p.targetHz !== 60) ||
        (p.cartdataName !== null && (typeof p.cartdataName !== "string" || p.cartdataName.length > 64)) ||
        !Number.isInteger(p.buttons) || p.buttons < 0 || p.buttons > 0xffffffff ||
        !Number.isInteger(p.prevButtons) || p.prevButtons < 0 || p.prevButtons > 0xffffffff ||
        !Number.isInteger(p.rng) || p.rng < 0 || p.rng > 0xffffffff ||
        !Number.isInteger(p.frameCount) || p.frameCount < 0 ||
        typeof p.paused !== "boolean" ||
        typeof p.halted !== "boolean" ||
        !p.clipRect || typeof p.clipRect !== "object" || Array.isArray(p.clipRect) ||
        !Number.isInteger(p.clipRect.x) || !Number.isInteger(p.clipRect.y) ||
        !Number.isInteger(p.clipRect.w) || !Number.isInteger(p.clipRect.h) ||
        p.clipRect.x < 0 || p.clipRect.y < 0 || p.clipRect.w < 0 || p.clipRect.h < 0 ||
        p.clipRect.x + p.clipRect.w > WIDTH || p.clipRect.y + p.clipRect.h > HEIGHT ||
        !Array.isArray(p.audioEvents) || p.audioEvents.length > MAX_AUDIO_EVENTS ||
        !Array.isArray(p.traceEntries) || p.traceEntries.length > MAX_TRACE_ENTRIES ||
        !p.vmState || typeof p.vmState !== "object" || Array.isArray(p.vmState)
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload missing or invalid PICO-8 fields" };
      }

      const nextAudioEvents = [];
      for (const e of p.audioEvents) {
        if (!e || typeof e !== "object" || Array.isArray(e) || e.muted !== true) {
          lastErrorCode = "invalid_payload";
          return { ok: false, code: "invalid_payload", reason: "invalid audio event in save payload" };
        }
        if (e.kind === "sfx") {
          if (
            !Number.isFinite(e.n) || !Number.isFinite(e.channel) ||
            !Number.isFinite(e.offset) || !Number.isFinite(e.length) ||
            !Number.isFinite(e.frame)
          ) {
            lastErrorCode = "invalid_payload";
            return { ok: false, code: "invalid_payload", reason: "invalid sfx audio event fields" };
          }
          nextAudioEvents.push({
            kind: "sfx",
            n: Math.trunc(e.n),
            channel: Math.trunc(e.channel),
            offset: Math.trunc(e.offset),
            length: Math.trunc(e.length),
            frame: Math.trunc(e.frame),
            muted: true,
          });
        } else if (e.kind === "music") {
          if (!Number.isFinite(e.n) || !Number.isFinite(e.frame)) {
            lastErrorCode = "invalid_payload";
            return { ok: false, code: "invalid_payload", reason: "invalid music audio event fields" };
          }
          nextAudioEvents.push({
            kind: "music",
            n: Math.trunc(e.n),
            frame: Math.trunc(e.frame),
            muted: true,
          });
        } else {
          lastErrorCode = "invalid_payload";
          return { ok: false, code: "invalid_payload", reason: "unknown audio event kind in save payload" };
        }
      }

      const nextTraceEntries = [];
      for (const s of p.traceEntries) {
        if (typeof s !== "string" || s.length > MAX_TRACE_BYTES) {
          lastErrorCode = "invalid_payload";
          return { ok: false, code: "invalid_payload", reason: "invalid trace entry in save payload" };
        }
        nextTraceEntries.push(s);
      }

      let nextFb, nextRam, nextSprites, nextData, nextDP, nextSP, nextMap, nextFlags;
      try {
        nextFb = base64ToBytes(p.fbBase64);
        nextRam = base64ToBytes(p.ramBase64);
        nextSprites = base64ToBytes(p.spritesBase64);
        nextData = base64ToBytes(p.cartdataBase64);
        nextDP = base64ToBytes(p.drawPalBase64);
        nextSP = base64ToBytes(p.screenPalBase64);
        nextMap = base64ToBytes(p.mapBase64);
        nextFlags = base64ToBytes(p.flagsBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
      }
      if (
        nextFb.length !== FB_PIXELS ||
        nextRam.length !== RAM_BYTES ||
        nextSprites.length !== SPRITES_BYTES ||
        nextData.length !== CARTDATA_SLOTS * 4 ||
        nextDP.length !== 16 ||
        nextSP.length !== 16 ||
        nextMap.length !== MAP_BYTES ||
        nextFlags.length !== FLAGS_BYTES
      ) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
      }

      // Validate & restore VM heap atomically before mutating any console buffers.
      const vmRes = state.vm.restoreState(p.vmState);
      if (!vmRes.ok) {
        lastErrorCode = vmRes.code;
        return vmRes;
      }

      state.fb.set(nextFb);
      state.ram.set(nextRam);
      state.sprites.set(nextSprites);
      new Uint8Array(state.cartdata.buffer, state.cartdata.byteOffset, state.cartdata.byteLength).set(nextData);
      state.drawPal.set(nextDP);
      state.screenPal.set(nextSP);
      state.map.set(nextMap);
      state.flags.set(nextFlags);
      state.clipRect.x = p.clipRect.x;
      state.clipRect.y = p.clipRect.y;
      state.clipRect.w = p.clipRect.w;
      state.clipRect.h = p.clipRect.h;
      state.setPaltMask(p.paltMask);
      state.setDrawColor(p.drawColor);
      state.setCam(p.camX, p.camY);
      state.setCursor(p.cursorX, p.cursorY);
      state.setTargetHz(p.targetHz);
      state.setCartdataName(p.cartdataName);
      state.audioEvents.length = 0;
      for (const e of nextAudioEvents) state.audioEvents.push(e);
      state.traceEntries.length = 0;
      for (const s of nextTraceEntries) state.traceEntries.push(s);
      state.buttons[0] = p.buttons >>> 0;
      state.prevButtons[0] = p.prevButtons >>> 0;
      state.setRng(p.rng);
      state.setFrameCount(p.frameCount);
      state.setHalted(p.halted);
      paused = p.paused;
      frameDirty = state.snapshotDirty();
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "js-interpreter-bounded",
        frameCount: state ? state.getFrameCount() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: 1000 / (state ? state.getTargetHz() : descriptor.limits.targetHz),
        budgetMisses,
        fuelUsed,
        memBytes: state ? RAM_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (state ? state.isHalted() : true),
        frameDirty,
        audioEvents: state ? state.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getCartdata: () => (state ? new Int32Array(state.cartdata) : new Int32Array(CARTDATA_SLOTS)),
    getAudioEvents: () => Object.freeze(state ? state.audioEvents.map((e) => Object.freeze({ ...e })) : []),
    getTraceEntries: () => Object.freeze(state ? [...state.traceEntries] : []),
    getDebugState() {
      if (!loaded || !state) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: FB_PIXELS,
          regions: [],
        };
      }
      const [camX, camY] = state.getCam();
      return {
        pc: 0,
        registers: {
          drawColor: state.getDrawColor(),
          camX,
          camY,
          targetHz: state.getTargetHz(),
          buttons: state.buttons[0] >>> 0,
          fuelUsed,
        },
        flags: {
          halted: state.isHalted(),
          paused,
        },
        cycleCount: 0,
        frameCount: state.getFrameCount(),
        memorySize: state.ram.length,
        vramSize: FB_PIXELS,
        regions: [{ name: "ram", offset: 0, size: state.ram.length }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const totalSize = state.ram.length;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return state.ram.slice(start, end);
    },
    getVramSnapshot() {
      return {
        width: WIDTH,
        height: HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "pico8",
    "PICO-8",
    PICO8_SYSTEM_DESCRIPTOR,
  );
  return createPico8Adapter(descriptor);
}
