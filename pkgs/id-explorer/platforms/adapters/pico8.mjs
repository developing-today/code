// Clean-room bounded PICO-8-compatible runtime adapter (Contract #3 + #4, WASM ABI v1).
//
// Executes PICO-8 Lua-subset cartridges inside a zero-import, zero-allocator
// Zig 0.16.0 -> wasm32-freestanding core (`pico8_core.wasm`, `plaza_abi_version() === 1`).
// No JS Lua interpreter fallback; no ambient filesystem/network/wall-clock access.

import { inflateCart } from "../cart-zlib.mjs";
import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 128;
const HEIGHT = 128;
const FB_PIXELS = WIDTH * HEIGHT;
const RAM_BYTES = 32 * 1024;
const SPRITES_BYTES = 128 * 128;
const FLAGS_BYTES = 256;
const MAP_WIDTH = 128;
const MAP_HEIGHT = 64;
const MAP_BYTES = MAP_WIDTH * MAP_HEIGHT;
const CARTDATA_SLOTS = 64;
const MAX_ROM_BYTES = 262_144;
const MAX_PNG_DIM = 4096;
const MAX_PNG_IDAT_BYTES = 262_144;
const MAX_PNG_UNCOMPRESSED_BYTES = 4 * 1024 * 1024;
const MAX_PNG_COMPRESSION_RATIO = 200;
const MAX_TABLE_ENTRIES = 4096;
const MAX_TOTAL_TABLE_ENTRIES = 16384;
const MAX_STRING_BYTES = 16384;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_AUDIO_EVENTS = 256;
const MAX_TRACE_ENTRIES = 64;
const MAX_TRACE_BYTES = 256;

const WASM_PAGE_BYTES = 65_536;
const PICO8_CORE_MAX_MEMORY_BYTES = 16 * 1024 * 1024;
const PICO8_MAX_CORE_WASM_BYTES = 2 * 1024 * 1024;
const WASM_SECTION_ORDER = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 10];

const REQUIRED_CORE_EXPORTS = [
  "plaza_abi_version",
  "pico8_reset",
  "pico8_load_rom",
  "pico8_run_frame",
  "pico8_step",
  "pico8_set_buttons",
  "pico8_render_rgba",
  "pico8_save_state",
  "pico8_load_state",
  "pico8_get_fb_ptr",
  "pico8_get_fb_len",
  "pico8_get_rom_ptr",
  "pico8_get_rom_cap",
  "pico8_get_ram_ptr",
  "pico8_get_ram_len",
  "pico8_get_cartdata_ptr",
  "pico8_get_audio_ptr",
  "pico8_get_audio_count",
  "pico8_get_trace_ptr",
  "pico8_get_trace_len",
  "pico8_get_trace_count",
  "pico8_get_state_ptr",
  "pico8_get_state_len",
  "pico8_get_state_cap",
  "pico8_get_pc",
  "pico8_get_frame_count",
  "pico8_get_fuel_used",
  "pico8_get_buttons",
  "pico8_get_draw_color",
  "pico8_get_cam_x",
  "pico8_get_cam_y",
  "pico8_get_target_hz",
  "pico8_get_func_count",
  "pico8_get_halted",
  "pico8_get_frame_dirty",
  "pico8_get_last_error",
  "pico8_read_byte",
];

const CORE_ERROR_CODES = {
  1: "syntax_error",
  2: "syntax_error",
  3: "syntax_error",
  4: "runtime_error",
  5: "fuel_exhausted",
  6: "memory_limit_exceeded",
  7: "memory_limit_exceeded",
  8: "memory_limit_exceeded",
  9: "runtime_error",
  10: "runtime_error",
  11: "runtime_error",
  12: "runtime_error",
  13: "runtime_error",
  14: "runtime_error",
  15: "call_depth_exceeded",
  16: "runtime_error",
  17: "memory_limit_exceeded",
  18: "call_depth_exceeded",
  100: "empty_cartridge",
  101: "rom_too_large",
  102: "invalid_header",
  103: "malformed_section",
  104: "unsupported_multicart",
};

const PNG_SIG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const PICO8_PALETTE = new Uint8Array([
  0x00, 0x00, 0x00, 0x1d, 0x2b, 0x53, 0x7e, 0x25, 0x53, 0x00, 0x87, 0x51,
  0xab, 0x52, 0x36, 0x5f, 0x57, 0x4f, 0xc2, 0xc3, 0xc7, 0xff, 0xf1, 0xe8,
  0xff, 0x00, 0x4d, 0xff, 0xa3, 0x00, 0xff, 0xec, 0x27, 0x00, 0xe4, 0x36,
  0x29, 0xad, 0xff, 0x83, 0x76, 0x9c, 0xff, 0x77, 0xa8, 0xff, 0xcc, 0xaa,
]);

const KEY_TO_BTN = Object.freeze({
  ArrowLeft: 0, ArrowRight: 1, ArrowUp: 2, ArrowDown: 3,
  z: 4, Z: 4, c: 4, C: 4, n: 4, N: 4,
  x: 5, X: 5, v: 5, V: 5, m: 5, M: 5,
});

const _moduleCache = new Map();
const _utf8Dec = new TextDecoder("utf-8", { fatal: false });
const _utf8Enc = new TextEncoder();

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
    guestFormat: "PICO-8 text or RGBA cartridge (.p8 and .p8.png)",
    scope:
      "Clean-room sandboxed PICO-8 Lua-subset interpreter for .p8 text and noninterlaced RGBA8 .p8.png carts with plain ASCII Lua (128x128 16-color, 32 KiB RAM, event-driven WebAudio tone synthesis). Rejects compressed Lua, embedded PNG audio and #include. No official PICO-8 binary or BBS access. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/pico8.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/pico8.mjs",
  status: "active",
  extensions: [".p8", ".png"],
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
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/picolove/picolove/tree/97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
    revision: "97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
    vendorUrl: "https://github.com/developing-today-vendored/pico8-picolove/tree/97075db4a8e50107ed3e2a864667b6ebe25cdbbf",
    licenseUrl: "https://github.com/picolove/picolove/blob/97075db4a8e50107ed3e2a864667b6ebe25cdbbf/LICENCE.md",
    noticesPath: "pkgs/id-explorer/platforms/notices/pico8.json",
  },
  cabinetRoute: "/try/system/pico8/",
});

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return new Uint8Array(input);
  if (input instanceof ArrayBuffer) return new Uint8Array(input.slice(0));
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer.slice(input.byteOffset, input.byteOffset + input.byteLength));
  return null;
}

function readLebU32(bytes, st, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (st.pos >= limit) return { ok: false, code: "truncated_section", reason: "unexpected EOF in LEB128 u32" };
    const b = bytes[st.pos++];
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      if (i === 4 && (b & 0xf0) !== 0) return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 overflow" };
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 exceeds 5 bytes" };
}

function bytesToBase64(bytes) {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  return btoa(bin);
}

function base64ToBytes(b64) {
  if (typeof b64 !== "string") throw new Error("base64 must be string");
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

// ---------- PNG container validator + .p8 parser (exported standalone) ----------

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
  for (let i = start; i < end; i++) c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function validatePngContainer(bytes, maxRomBytes) {
  if (bytes.length < 8 + 12 + 13) return { ok: false, code: "invalid_png", reason: "truncated PNG container" };
  let off = 8;
  let sawIhdr = false;
  let sawIend = false;
  let totalIdat = 0;
  const chunks = [];
  let ended = false;
  let palette = false;
  let ihdrWidth = 0;
  let ihdrHeight = 0;
  let ihdrBitDepth = 0;
  let ihdrColorType = 0;

  while (off < bytes.length) {
    if (off + 8 > bytes.length) return { ok: false, code: "invalid_png", reason: `truncated PNG chunk header at byte ${off}` };
    const len = readU32BE(bytes, off);
    const typeOff = off + 4;
    const type = String.fromCharCode(bytes[typeOff], bytes[typeOff + 1], bytes[typeOff + 2], bytes[typeOff + 3]);
    off += 8;
    if (len > bytes.length - off || bytes.length - off - len < 4) {
      return { ok: false, code: "invalid_png", reason: `truncated PNG chunk '${type}' declaring ${len} bytes` };
    }
    const dataOff = off;
    const crcOff = off + len;
    if (crc32(bytes, typeOff, crcOff) !== readU32BE(bytes, crcOff)) {
      return { ok: false, code: "invalid_png", reason: `PNG chunk '${type}' CRC32 mismatch` };
    }
    off = crcOff + 4;

    if (!sawIhdr) {
      if (type !== "IHDR" || len !== 13) return { ok: false, code: "invalid_png", reason: "first PNG chunk must be 13-byte IHDR" };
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
      const validDepths = { 0: [1, 2, 4, 8, 16], 2: [8, 16], 3: [1, 2, 4, 8], 4: [8, 16], 6: [8, 16] }[ihdrColorType];
      if (!validDepths || !validDepths.includes(ihdrBitDepth)) {
        return { ok: false, code: "invalid_png", reason: `invalid PNG colorType/bitDepth (${ihdrColorType}/${ihdrBitDepth})` };
      }
      sawIhdr = true;
    } else if (type === "IHDR") {
      return { ok: false, code: "invalid_png", reason: "duplicate PNG IHDR chunk" };
    } else if (type === "IDAT") {
      if (ended || chunks.length >= 4096) {
        return { ok: false, code: "invalid_png", reason: "noncontiguous or excessive PNG data chunks" };
      }
      chunks.push(bytes.subarray(dataOff, crcOff));
      totalIdat += len;
      if (totalIdat > MAX_PNG_IDAT_BYTES) {
        return { ok: false, code: "decompression_bomb", reason: `PNG IDAT exceeds cap (${MAX_PNG_IDAT_BYTES} bytes)` };
      }
    } else if (type === "IEND") {
      if (len !== 0) return { ok: false, code: "invalid_png", reason: "nonempty IEND chunk" };
      if (off !== bytes.length) {
        return { ok: false, code: "invalid_png", reason: `unexpected trailing bytes after PNG IEND chunk (${bytes.length - off} bytes)` };
      }
      sawIend = true;
      break;
    } else if (type === "PLTE") {
      if (chunks.length || palette || !len || len % 3 || len > 768) {
        return { ok: false, code: "invalid_png", reason: "invalid PNG palette" };
      }
      palette = true;
    } else if (!/^[a-z][a-zA-Z][A-Z][a-zA-Z]$/.test(type) || type === "tRNS" && ihdrColorType === 6) {
      return { ok: false, code: "invalid_png", reason: "unexpected PNG chunk" };
    } else if (chunks.length) {
      ended = true;
    }
  }

  if (!sawIhdr || !sawIend) return { ok: false, code: "invalid_png", reason: "PNG container missing required IHDR or IEND chunk" };
  if (totalIdat === 0) return { ok: false, code: "invalid_png", reason: "PNG container contains no IDAT payload" };
  const channels = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 }[ihdrColorType];
  const bytesPerRow = Math.ceil((ihdrWidth * channels * ihdrBitDepth) / 8) + 1;
  const estUncompressed = ihdrHeight * bytesPerRow;
  if (
    ihdrWidth > MAX_PNG_DIM || ihdrHeight > MAX_PNG_DIM ||
    estUncompressed > MAX_PNG_UNCOMPRESSED_BYTES ||
    estUncompressed / Math.max(1, totalIdat) > MAX_PNG_COMPRESSION_RATIO
  ) {
    return {
      ok: false,
      code: "decompression_bomb",
      reason: `PNG declares excessive uncompressed size (${ihdrWidth}x${ihdrHeight} ~= ${estUncompressed} bytes vs ${totalIdat} IDAT bytes)`,
    };
  }
  if (ihdrWidth === 160 && ihdrHeight === 205 && ihdrBitDepth === 8 && ihdrColorType === 6 && bytes[28] === 0) {
    return decodeP8Image(bytes, chunks, totalIdat, maxRomBytes);
  }
  return {
    ok: false,
    code: "unsupported_p8_png",
    reason: "requires a noninterlaced 160x205 RGBA8 .p8.png cartridge",
  };
}

function decodeP8Image(bytes, chunks, size, maxRomBytes) {
  const unsupported = reason => ({ ok: false, code: "unsupported_p8_png", reason });
  const invalid = reason => ({ ok: false, code: "invalid_png", reason });
  const packed = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) { packed.set(chunk, at); at += chunk.length; }
  const stride = 160 * 4 + 1;
  let raw;
  try {
    raw = inflateCart(packed, stride * 205);
  } catch {
    return invalid("invalid or over-budget PNG scanlines");
  }
  if (raw.length !== stride * 205) return invalid("incorrect PNG row count");

  // Each cartridge byte is stored in the low two bits of B, G, R, A.
  // Work on the original scanlines, before color correction or alpha premultiplication.
  const cart = new Uint8Array(160 * 205);
  for (let y = 0; y < 205; y++) {
    const start = y * stride + 1;
    const filter = raw[start - 1];
    if (filter > 4) return invalid("unknown PNG filter");
    for (let i = start; i < start + stride - 1; i++) {
      const left = i >= start + 4 ? raw[i - 4] : 0;
      const top = y ? raw[i - stride] : 0;
      const corner = y && i >= start + 4 ? raw[i - stride - 4] : 0;
      if (filter === 1) raw[i] += left;
      if (filter === 2) raw[i] += top;
      if (filter === 3) raw[i] += (left + top) >> 1;
      if (filter === 4) {
        const da = Math.abs(top - corner), db = Math.abs(left - corner);
        const dc = Math.abs(left + top - 2 * corner);
        raw[i] += da <= db && da <= dc ? left : db <= dc ? top : corner;
      }
    }
    for (let x = 0; x < 160; x++) {
      const i = start + 4 * x;
      cart[y * 160 + x] = (raw[i + 2] & 3) | ((raw[i + 1] & 3) << 2) |
        ((raw[i] & 3) << 4) | ((raw[i + 3] & 3) << 6);
    }
  }
  const code = cart.subarray(0x4300, 0x8000);
  const zero = code.indexOf(0);
  const lua = zero < 0 ? code : code.subarray(0, zero);
  if (!lua.length || (zero >= 0 && code.subarray(zero).some(Boolean)) ||
      lua.some(c => c > 126 || (c < 32 && ![9, 10, 13].includes(c)))) {
    return unsupported("requires plain ASCII Lua without a compressed code stream");
  }
  const source = _utf8Dec.decode(lua);
  if (!source.trim() || /^[:\x00]c:|^\s*__[a-z]+__\s*$/m.test(source)) {
    return unsupported("invalid Lua region or embedded section marker");
  }
  if (cart.subarray(0x3100, 0x4300).some(Boolean)) {
    return unsupported("embedded audio data is outside this PNG profile");
  }
  const lines = ["pico-8 cartridge", "version " + cart[0x8000], "__lua__", source, "__gfx__"];
  const hex = "0123456789abcdef";
  const section = (from, end, row, reversed) => {
    for (let i = from; i < end; i += row) {
      let s = "";
      for (const b of cart.subarray(i, i + row)) {
        s += reversed ? hex[b & 15] + hex[b >> 4] : hex[b >> 4] + hex[b & 15];
      }
      lines.push(s);
    }
  };
  section(0, 0x2000, 64, true);
  lines.push("__gff__");
  section(0x3000, 0x3100, 128, false);
  lines.push("__map__");
  section(0x2000, 0x3000, 128, false);
  const coreBytes = _utf8Enc.encode(lines.join("\n") + "\n");
  const parsed = parseP8Cartridge(coreBytes, { maxRomBytes });
  if (!parsed.ok) return parsed;
  return { ...parsed, coreBytes, digest: sha256Hex(bytes), sizeBytes: bytes.length };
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
      if (eq >= 0) i = skipLongBracket(i + 2, eq);
      else { while (i < n && src[i] !== "\n") i += 1; }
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
      if (eq >= 0) { i = skipLongBracket(i, eq); out += '""'; }
      else { out += ch; i += 1; }
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

export function parseP8Cartridge(rawInput, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) return { ok: false, code: "invalid_input", reason: "cartridge must be a Uint8Array or ArrayBuffer" };
  if (bytes.length === 0) return { ok: false, code: "empty_cartridge", reason: "PICO-8 cartridge is empty" };
  if (bytes.length > maxRomBytes) return { ok: false, code: "rom_too_large", reason: `PICO-8 cartridge exceeds ${maxRomBytes} bytes` };
  if (isPngSignature(bytes)) return validatePngContainer(bytes, maxRomBytes);

  const text = _utf8Dec.decode(bytes).replace(/^\uFEFF/, "");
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
  if (/#include\b/.test(stripLuaCommentsAndStrings(source))) {
    return { ok: false, code: "unsupported_multicart", reason: "#include multi-cart references are not supported in the clean-room adapter" };
  }

  const sprites = new Uint8Array(SPRITES_BYTES);
  const gfxLines = sections.get("__gfx__") || [];
  for (let y = 0; y < Math.min(128, gfxLines.length); y++) {
    const ln = gfxLines[y].trim();
    for (let x = 0; x < Math.min(128, ln.length); x++) sprites[y * 128 + x] = parseInt(ln[x], 16) & 0x0f;
  }
  const flags = new Uint8Array(FLAGS_BYTES);
  const gffLines = sections.get("__gff__") || [];
  let flagIdx = 0;
  for (let r = 0; r < Math.min(2, gffLines.length); r++) {
    const ln = gffLines[r].trim();
    for (let c = 0; c + 1 < ln.length && flagIdx < FLAGS_BYTES; c += 2) flags[flagIdx++] = parseInt(ln.slice(c, c + 2), 16) & 0xff;
  }
  const map = new Uint8Array(MAP_BYTES);
  const mapLines = sections.get("__map__") || [];
  for (let y = 0; y < Math.min(32, mapLines.length); y++) {
    const ln = mapLines[y].trim();
    for (let x = 0; x < 128 && x * 2 + 1 < ln.length; x++) map[y * MAP_WIDTH + x] = parseInt(ln.slice(x * 2, x * 2 + 2), 16) & 0xff;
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

// ---------- WASM Core Validator ----------

export function validatePico8CoreWasm(
  input,
  { maxMemoryBytes = PICO8_CORE_MAX_MEMORY_BYTES, maxCoreBytes = PICO8_MAX_CORE_WASM_BYTES } = {},
) {
  const bytes = toBytes(input);
  if (!bytes) return { ok: false, code: "invalid_input", reason: "core WASM must be Uint8Array or ArrayBuffer" };
  if (bytes.length > maxCoreBytes) return { ok: false, code: "core_too_large", reason: `WASM binary size ${bytes.length} exceeds limit ${maxCoreBytes}` };
  if (bytes.length < 8) return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  if (
    bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_wasm_header", reason: "invalid WASM v1 magic/version" };
  }

  const maxPages = Math.floor(maxMemoryBytes / WASM_PAGE_BYTES);
  const st = { pos: 8 };
  let definedMemory = false;
  let declaredPages = 0;
  let lastSectionOrder = 0;
  const seenSections = new Set();

  while (st.pos < bytes.length) {
    const secId = bytes[st.pos++];
    if (secId > 12) return { ok: false, code: "invalid_section_id", reason: `unknown WASM section id ${secId}` };
    const sizeRes = readLebU32(bytes, st, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = st.pos + sizeRes.value;
    if (secEnd > bytes.length) return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    if (secId === 8) return { ok: false, code: "start_section_forbidden", reason: "WASM start section is forbidden" };
    if (secId === 2) return { ok: false, code: "imports_forbidden", reason: "PICO-8 core WASM must not contain an import section (section 2)" };
    if (secId !== 0) {
      const order = WASM_SECTION_ORDER[secId];
      if (seenSections.has(secId) || order <= lastSectionOrder) {
        return { ok: false, code: "invalid_section_order", reason: `duplicate or out-of-order WASM section ${secId}` };
      }
      seenSections.add(secId);
      lastSectionOrder = order;
    }
    if (secId === 5) {
      const countRes = readLebU32(bytes, st, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value !== 1) return { ok: false, code: "invalid_memory_count", reason: `WASM memory section must declare exactly 1 memory, found ${countRes.value}` };
      if (st.pos >= secEnd) return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
      const flags = bytes[st.pos++];
      if (flags !== 0x01) return { ok: false, code: "unbounded_memory", reason: `WASM memory must declare explicit maximum (flags=0x01), got 0x${flags.toString(16)}` };
      const minRes = readLebU32(bytes, st, secEnd);
      if (!minRes.ok) return minRes;
      const maxRes = readLebU32(bytes, st, secEnd);
      if (!maxRes.ok) return maxRes;
      if (minRes.value > maxRes.value) return { ok: false, code: "invalid_memory_limits", reason: "WASM memory min > max" };
      if (maxRes.value > maxPages) return { ok: false, code: "memory_too_large", reason: `WASM memory max ${maxRes.value} pages exceeds limit ${maxPages} pages` };
      if (st.pos !== secEnd) return { ok: false, code: "trailing_section_bytes", reason: "trailing bytes in WASM memory section" };
      definedMemory = true;
      declaredPages = maxRes.value;
    }
    st.pos = secEnd;
  }

  if (!definedMemory) return { ok: false, code: "missing_memory", reason: "WASM binary missing memory section (section 5)" };
  return { ok: true, digest: sha256Hex(bytes), sizeBytes: bytes.length, declaredPages };
}

function compileCoreModule(rawCoreBytes) {
  if (rawCoreBytes instanceof WebAssembly.Module) {
    if (WebAssembly.Module.imports(rawCoreBytes).length !== 0) {
      return { ok: false, code: "imports_forbidden", reason: "PICO-8 core WASM must have zero imports" };
    }
    return { ok: true, mod: rawCoreBytes, digest: null };
  }
  const valid = validatePico8CoreWasm(rawCoreBytes);
  if (!valid.ok) return valid;
  const cached = _moduleCache.get(valid.digest);
  if (cached) return { ok: true, mod: cached, digest: valid.digest };
  const bytes = toBytes(rawCoreBytes);
  let mod;
  try {
    mod = new WebAssembly.Module(bytes);
  } catch (err) {
    return { ok: false, code: "wasm_compile_error", reason: err && err.message ? err.message : "failed to compile WASM module" };
  }
  if (WebAssembly.Module.imports(mod).length !== 0) {
    return { ok: false, code: "imports_forbidden", reason: "PICO-8 core WASM must have zero imports" };
  }
  _moduleCache.set(valid.digest, mod);
  return { ok: true, mod, digest: valid.digest };
}

function instantiateCore(mod) {
  let inst;
  try {
    inst = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return { ok: false, code: "wasm_instantiate_error", reason: err && err.message ? err.message : "failed to instantiate WASM core" };
  }
  const ex = inst.exports;
  if (!(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory", reason: "PICO-8 core WASM does not export memory" };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof ex[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `PICO-8 core WASM missing required export '${name}'` };
    }
  }
  const abi = ex.plaza_abi_version();
  if (abi !== 1) return { ok: false, code: "unsupported_abi_version", reason: `PICO-8 core ABI version ${abi} !== 1` };
  return { ok: true, exports: ex, memory: ex.memory };
}

// ---------- PIC8 Binary <-> JSON Snapshot Codec ----------

function decodePic8StateToJson(bytes, paused) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes[0] !== 0x50 || bytes[1] !== 0x49 || bytes[2] !== 0x43 || bytes[3] !== 0x38) {
    throw new Error("bad PIC8 state magic");
  }
  const buttons = dv.getUint32(4, true);
  const prevButtons = dv.getUint32(8, true);
  const rng = dv.getUint32(12, true);
  const frameCount = dv.getUint32(16, true);
  const clipRect = {
    x: dv.getInt32(20, true), y: dv.getInt32(24, true),
    w: dv.getInt32(28, true), h: dv.getInt32(32, true),
  };
  const camX = dv.getInt32(36, true);
  const camY = dv.getInt32(40, true);
  const cursorX = dv.getInt32(44, true);
  const cursorY = dv.getInt32(48, true);
  const paltMask = dv.getUint16(52, true);
  const drawColor = bytes[54];
  const targetHz = bytes[55];
  const halted = bytes[56] !== 0;
  const audioCount = dv.getUint16(57, true);
  const traceCount = bytes[59];
  const cdNameLen = dv.getInt32(60, true);
  let pos = 64;

  const take = (n) => { const s = bytes.subarray(pos, pos + n); pos += n; return s; };
  const fbBase64 = bytesToBase64(take(FB_PIXELS));
  const ramBase64 = bytesToBase64(take(RAM_BYTES));
  const spritesBase64 = bytesToBase64(take(SPRITES_BYTES));
  const cartdataBase64 = bytesToBase64(take(CARTDATA_SLOTS * 4));
  const drawPalBase64 = bytesToBase64(take(16));
  const screenPalBase64 = bytesToBase64(take(16));
  const mapBase64 = bytesToBase64(take(MAP_BYTES));
  const flagsBase64 = bytesToBase64(take(FLAGS_BYTES));
  const cartdataName = cdNameLen >= 0 ? _utf8Dec.decode(take(cdNameLen)) : null;

  const audioEvents = [];
  for (let i = 0; i < audioCount; i++) {
    const kind = dv.getUint32(pos, true);
    const n = dv.getInt32(pos + 4, true);
    const channel = dv.getInt32(pos + 8, true);
    const offset = dv.getInt32(pos + 12, true);
    const length = dv.getInt32(pos + 16, true);
    const frame = dv.getUint32(pos + 20, true);
    pos += 24;
    if (kind === 0) {
      audioEvents.push({ kind: "sfx", n, channel, offset, length, frame, muted: true });
    } else {
      audioEvents.push({ kind: "music", n, frame, muted: true });
    }
  }

  const traceEntries = [];
  for (let i = 0; i < traceCount; i++) {
    const tl = dv.getUint16(pos, true);
    pos += 2;
    traceEntries.push(_utf8Dec.decode(bytes.subarray(pos, pos + tl)));
    pos += tl;
  }

  const readU32 = () => { const v = dv.getUint32(pos, true); pos += 4; return v; };
  const readI32 = () => { const v = dv.getInt32(pos, true); pos += 4; return v; };
  const readStr = () => { const len = readU32(); const s = _utf8Dec.decode(bytes.subarray(pos, pos + len)); pos += len; return s; };
  const readVal = () => {
    const tag = bytes[pos++];
    switch (tag) {
      case 0: return null;
      case 1: return bytes[pos++] !== 0;
      case 2: {
        const v = dv.getFloat64(pos, true);
        pos += 8;
        if (Number.isFinite(v)) return Object.is(v, -0) ? 0 : v;
        if (Number.isNaN(v)) return ["num", "NaN"];
        return ["num", v > 0 ? "Inf" : "-Inf"];
      }
      case 3: return readStr();
      case 4: return ["tbl", readU32()];
      case 6: return ["cls", readU32()];
      case 7: return ["bi", readU32()];
      default: return null;
    }
  };

  /* funcCount */ readU32();
  const tblN = readU32();
  const envN = readU32();
  const clsN = readU32();
  const userGN = readU32();
  const delGN = readU32();

  const globals = [];
  for (let i = 0; i < userGN; i++) globals.push([readStr(), readVal()]);
  const deletedGlobals = [];
  for (let i = 0; i < delGN; i++) deletedGlobals.push(readStr());

  const tables = [];
  for (let i = 0; i < tblN; i++) {
    const ec = readU32();
    const entries = [];
    for (let j = 0; j < ec; j++) entries.push([readVal(), readVal()]);
    tables.push(entries);
  }
  const envs = [];
  for (let i = 0; i < envN; i++) {
    const parent = readI32();
    const vc = readU32();
    const vars = [];
    for (let j = 0; j < vc; j++) vars.push([readStr(), readVal()]);
    const vac = readU32();
    const varargs = [];
    for (let j = 0; j < vac; j++) varargs.push(readVal());
    envs.push({ parent, vars, varargs });
  }
  const closures = [];
  for (let i = 0; i < clsN; i++) {
    const funcId = readU32() - 1;
    const envId = readI32();
    closures.push({ envId, funcId });
  }

  return {
    fbBase64, ramBase64, spritesBase64, cartdataBase64, drawPalBase64, screenPalBase64,
    mapBase64, flagsBase64, clipRect, paltMask, drawColor, camX, camY, cursorX, cursorY,
    targetHz, cartdataName, audioEvents, traceEntries, buttons, prevButtons, rng, frameCount,
    paused, halted,
    vmState: { globals, deletedGlobals, tables, envs, closures },
  };
}

const FORBIDDEN_VAR_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const EMPTY_FROZEN_VARS = Object.freeze({});

function freezeVariableTree(root) {
  if (root === null || typeof root !== "object") return root;
  const stack = [root];
  const seen = new Set();
  while (stack.length > 0) {
    const cur = stack.pop();
    if (cur === null || typeof cur !== "object" || seen.has(cur)) continue;
    seen.add(cur);
    if (Array.isArray(cur)) {
      for (let i = 0; i < cur.length; i++) {
        const el = cur[i];
        if (el !== null && typeof el === "object" && !seen.has(el)) {
          stack.push(el);
        }
      }
    } else {
      const keys = Object.keys(cur);
      for (let i = 0; i < keys.length; i++) {
        const v = cur[keys[i]];
        if (v !== null && typeof v === "object" && !seen.has(v)) {
          stack.push(v);
        }
      }
    }
    Object.freeze(cur);
  }
  return root;
}

function extractPic8Variables(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 64 || bytes[0] !== 0x50 || bytes[1] !== 0x49 || bytes[2] !== 0x43 || bytes[3] !== 0x38) {
    return EMPTY_FROZEN_VARS;
  }
  const audioCount = dv.getUint16(57, true);
  const traceCount = bytes[59];
  const cdNameLen = dv.getInt32(60, true);
  let pos =
    64 +
    FB_PIXELS +
    RAM_BYTES +
    SPRITES_BYTES +
    CARTDATA_SLOTS * 4 +
    16 +
    16 +
    MAP_BYTES +
    FLAGS_BYTES +
    (cdNameLen >= 0 ? cdNameLen : 0) +
    audioCount * 24;
  if (pos > bytes.length) return EMPTY_FROZEN_VARS;
  for (let i = 0; i < traceCount; i++) {
    if (pos + 2 > bytes.length) return EMPTY_FROZEN_VARS;
    const tl = dv.getUint16(pos, true);
    pos += 2 + tl;
  }
  if (pos + 24 > bytes.length) return EMPTY_FROZEN_VARS;
  const readU32 = () => { const v = dv.getUint32(pos, true); pos += 4; return v; };
  const readStr = () => { const len = readU32(); const s = _utf8Dec.decode(bytes.subarray(pos, pos + len)); pos += len; return s; };
  const readVal = () => {
    const tag = bytes[pos++];
    switch (tag) {
      case 0: return null;
      case 1: return bytes[pos++] !== 0;
      case 2: {
        const v = dv.getFloat64(pos, true);
        pos += 8;
        return Number.isFinite(v) ? (Object.is(v, -0) ? 0 : v) : null;
      }
      case 3: return readStr();
      case 4: return ["tbl", readU32()];
      case 6: { readU32(); return undefined; }
      case 7: { readU32(); return undefined; }
      default: return null;
    }
  };
  /* funcCount */ readU32();
  const tblN = readU32();
  /* envN */ readU32();
  /* clsN */ readU32();
  const userGN = readU32();
  const delGN = readU32();

  const globals = [];
  for (let i = 0; i < userGN; i++) globals.push([readStr(), readVal()]);
  for (let i = 0; i < delGN; i++) {
    const len = readU32();
    pos += len;
  }
  const tables = [];
  for (let i = 0; i < tblN; i++) {
    const ec = readU32();
    const entries = [];
    for (let j = 0; j < ec; j++) entries.push([readVal(), readVal()]);
    tables.push(entries);
  }
  const resolveVal = (v, depth, seen) => {
    if (v === undefined) return undefined;
    if (v === null || typeof v !== "object") return v;
    if (Array.isArray(v) && v[0] === "tbl") {
      const idx = v[1];
      if (depth >= 3 || !Number.isInteger(idx) || idx < 0 || idx >= tables.length || seen.has(idx)) {
        return undefined;
      }
      seen.add(idx);
      const obj = Object.create(null);
      for (const [tk, tv] of tables[idx]) {
        if (typeof tk !== "string" && typeof tk !== "number") continue;
        const k = String(tk);
        if (FORBIDDEN_VAR_KEYS.has(k)) continue;
        const rv = resolveVal(tv, depth + 1, seen);
        if (rv !== undefined) obj[k] = rv;
      }
      seen.delete(idx);
      return obj;
    }
    return undefined;
  };
  const out = {};
  const seen = new Set();
  for (const [name, val] of globals) {
    if (typeof name !== "string" || FORBIDDEN_VAR_KEYS.has(name)) continue;
    const rv = resolveVal(val, 0, seen);
    if (rv !== undefined) out[name] = rv;
  }
  return freezeVariableTree(out);
}

function lookupVariablePath(vars, path) {
  if (!vars || typeof path !== "string" || path.length === 0) return undefined;
  const parts = path.split(".");
  let cur = vars;
  for (const seg of parts) {
    if (!seg || FORBIDDEN_VAR_KEYS.has(seg)) return undefined;
    if (cur === null || cur === undefined || typeof cur !== "object") return undefined;
    if (!Object.prototype.hasOwnProperty.call(cur, seg)) return undefined;
    cur = cur[seg];
  }
  return cur;
}

function validateAndEncodeJsonToPic8(p, funcCount) {
  if (
    !p || typeof p !== "object" || Array.isArray(p) ||
    typeof p.fbBase64 !== "string" || typeof p.ramBase64 !== "string" ||
    typeof p.spritesBase64 !== "string" || typeof p.cartdataBase64 !== "string" ||
    typeof p.drawPalBase64 !== "string" || typeof p.screenPalBase64 !== "string" ||
    typeof p.mapBase64 !== "string" || typeof p.flagsBase64 !== "string" ||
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
    typeof p.paused !== "boolean" || typeof p.halted !== "boolean" ||
    !p.clipRect || typeof p.clipRect !== "object" || Array.isArray(p.clipRect) ||
    !Number.isInteger(p.clipRect.x) || !Number.isInteger(p.clipRect.y) ||
    !Number.isInteger(p.clipRect.w) || !Number.isInteger(p.clipRect.h) ||
    p.clipRect.x < 0 || p.clipRect.y < 0 || p.clipRect.w < 0 || p.clipRect.h < 0 ||
    p.clipRect.x + p.clipRect.w > WIDTH || p.clipRect.y + p.clipRect.h > HEIGHT ||
    !Array.isArray(p.audioEvents) || p.audioEvents.length > MAX_AUDIO_EVENTS ||
    !Array.isArray(p.traceEntries) || p.traceEntries.length > MAX_TRACE_ENTRIES ||
    !p.vmState || typeof p.vmState !== "object" || Array.isArray(p.vmState)
  ) {
    return { ok: false, code: "invalid_payload", reason: "save payload missing or invalid PICO-8 fields" };
  }

  const nextAudio = [];
  for (const e of p.audioEvents) {
    if (!e || typeof e !== "object" || Array.isArray(e) || e.muted !== true) {
      return { ok: false, code: "invalid_payload", reason: "invalid audio event in save payload" };
    }
    if (e.kind === "sfx") {
      if (!Number.isFinite(e.n) || !Number.isFinite(e.channel) || !Number.isFinite(e.offset) ||
          !Number.isFinite(e.length) || !Number.isFinite(e.frame)) {
        return { ok: false, code: "invalid_payload", reason: "invalid sfx audio event fields" };
      }
      nextAudio.push({
        kind: 0, n: Math.trunc(e.n), channel: Math.trunc(e.channel),
        offset: Math.trunc(e.offset), length: Math.trunc(e.length), frame: Math.trunc(e.frame) >>> 0,
      });
    } else if (e.kind === "music") {
      if (!Number.isFinite(e.n) || !Number.isFinite(e.frame)) {
        return { ok: false, code: "invalid_payload", reason: "invalid music audio event fields" };
      }
      nextAudio.push({ kind: 1, n: Math.trunc(e.n), channel: 0, offset: 0, length: 0, frame: Math.trunc(e.frame) >>> 0 });
    } else {
      return { ok: false, code: "invalid_payload", reason: "unknown audio event kind in save payload" };
    }
  }

  const nextTraces = [];
  for (const s of p.traceEntries) {
    if (typeof s !== "string" || s.length > MAX_TRACE_BYTES) {
      return { ok: false, code: "invalid_payload", reason: "invalid trace entry in save payload" };
    }
    nextTraces.push(_utf8Enc.encode(s));
  }

  let nextFb, nextRam, nextSprites, nextCd, nextDrawPal, nextScreenPal, nextMap, nextFlags;
  try {
    nextFb = base64ToBytes(p.fbBase64);
    nextRam = base64ToBytes(p.ramBase64);
    nextSprites = base64ToBytes(p.spritesBase64);
    nextCd = base64ToBytes(p.cartdataBase64);
    nextDrawPal = base64ToBytes(p.drawPalBase64);
    nextScreenPal = base64ToBytes(p.screenPalBase64);
    nextMap = base64ToBytes(p.mapBase64);
    nextFlags = base64ToBytes(p.flagsBase64);
  } catch {
    return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
  }
  if (
    nextFb.length !== FB_PIXELS || nextRam.length !== RAM_BYTES || nextSprites.length !== SPRITES_BYTES ||
    nextCd.length !== CARTDATA_SLOTS * 4 || nextDrawPal.length !== 16 || nextScreenPal.length !== 16 ||
    nextMap.length !== MAP_BYTES || nextFlags.length !== FLAGS_BYTES
  ) {
    return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
  }

  const vs = p.vmState;
  if (!Array.isArray(vs.globals) || !Array.isArray(vs.deletedGlobals) ||
      !Array.isArray(vs.tables) || !Array.isArray(vs.envs) || !Array.isArray(vs.closures)) {
    return { ok: false, code: "invalid_payload", reason: "vmState missing required arrays" };
  }
  if (vs.tables.length > MAX_TABLE_ENTRIES || vs.envs.length > MAX_TABLE_ENTRIES || vs.closures.length > MAX_TABLE_ENTRIES) {
    return { ok: false, code: "invalid_payload", reason: "vmState pool exceeds limit" };
  }

  const envColor = new Uint8Array(vs.envs.length);
  let totalEnvVars = 0;
  let totalVarargs = 0;
  for (let i = 0; i < vs.envs.length; i++) {
    const e = vs.envs[i];
    if (!e || typeof e !== "object" || Array.isArray(e) ||
        !Number.isInteger(e.parent) || e.parent < -1 || e.parent >= vs.envs.length ||
        !Array.isArray(e.vars) || e.vars.length > MAX_TABLE_ENTRIES ||
        !Array.isArray(e.varargs) || e.varargs.length > MAX_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "invalid env entry in vmState" };
    }
    totalEnvVars += e.vars.length;
    totalVarargs += e.varargs.length;
    if (totalEnvVars > 16384 || totalVarargs > 4096) {
      return { ok: false, code: "invalid_payload", reason: "vmState env vars or varargs exceed pool cap" };
    }
  }
  for (let i = 0; i < vs.envs.length; i++) {
    if (envColor[i] !== 0) continue;
    let cur = i;
    const path = [];
    while (cur !== -1) {
      if (envColor[cur] === 1) return { ok: false, code: "invalid_payload", reason: "cyclic env parent chain in vmState" };
      if (envColor[cur] === 2) break;
      envColor[cur] = 1;
      path.push(cur);
      cur = vs.envs[cur].parent;
    }
    for (const idx of path) envColor[idx] = 2;
  }

  for (const cl of vs.closures) {
    if (!cl || typeof cl !== "object" || Array.isArray(cl) ||
        !Number.isInteger(cl.funcId) || cl.funcId < 0 || cl.funcId >= funcCount ||
        !Number.isInteger(cl.envId) || cl.envId < -1 || cl.envId >= vs.envs.length) {
      return { ok: false, code: "invalid_payload", reason: "invalid closure in vmState" };
    }
  }

  let buf = new Uint8Array(131072);
  let dv = new DataView(buf.buffer);
  let pos = 0;
  const ensure = (extra) => {
    const need = pos + extra;
    if (need <= buf.length) return;
    let nextCap = buf.length;
    while (nextCap < need) nextCap *= 2;
    const next = new Uint8Array(nextCap);
    next.set(buf.subarray(0, pos));
    buf = next;
    dv = new DataView(buf.buffer);
  };
  const pushBytes = (u8) => { ensure(u8.length); buf.set(u8, pos); pos += u8.length; };
  const pushU8 = (v) => { ensure(1); buf[pos++] = v & 0xff; };
  const pushU16 = (v) => { ensure(2); dv.setUint16(pos, v & 0xffff, true); pos += 2; };
  const pushU32 = (v) => { ensure(4); dv.setUint32(pos, v >>> 0, true); pos += 4; };
  const pushI32 = (v) => { ensure(4); dv.setInt32(pos, v | 0, true); pos += 4; };
  const pushF64 = (v) => { ensure(8); dv.setFloat64(pos, v, true); pos += 8; };
  const pushStr = (s) => { const b = _utf8Enc.encode(s); pushU32(b.length); pushBytes(b); };

  const keySig = (v) => {
    if (v === null) return null;
    if (typeof v === "boolean") return `b:${v}`;
    if (typeof v === "number") return Number.isNaN(v) ? null : `n:${Object.is(v, -0) ? 0 : v}`;
    if (typeof v === "string") return `s:${v}`;
    if (Array.isArray(v) && v.length === 2) {
      if (v[0] === "num" && v[1] === "NaN") return null;
      return `a:${v[0]}:${v[1]}`;
    }
    return null;
  };

  const encodeVal = (v) => {
    if (v === null) { pushU8(0); return { ok: true }; }
    if (typeof v === "boolean") { pushU8(1); pushU8(v ? 1 : 0); return { ok: true }; }
    if (typeof v === "number") { pushU8(2); pushF64(v); return { ok: true }; }
    if (typeof v === "string") {
      if (v.length > MAX_STRING_BYTES) return { ok: false, code: "invalid_payload", reason: "string too long in vmState" };
      pushU8(3); pushStr(v); return { ok: true };
    }
    if (Array.isArray(v) && v.length === 2) {
      const [tag, arg] = v;
      if (tag === "num") {
        if (arg === "NaN") { pushU8(2); pushF64(Number.NaN); return { ok: true }; }
        if (arg === "Inf") { pushU8(2); pushF64(Infinity); return { ok: true }; }
        if (arg === "-Inf") { pushU8(2); pushF64(-Infinity); return { ok: true }; }
        return { ok: false, code: "invalid_payload", reason: "bad special number tag" };
      }
      if (tag === "tbl") {
        if (!Number.isInteger(arg) || arg < 0 || arg >= vs.tables.length) return { ok: false, code: "invalid_payload", reason: "table id out of bounds" };
        pushU8(4); pushU32(arg); return { ok: true };
      }
      if (tag === "cls") {
        if (!Number.isInteger(arg) || arg < 0 || arg >= vs.closures.length) return { ok: false, code: "invalid_payload", reason: "closure id out of bounds" };
        pushU8(6); pushU32(arg); return { ok: true };
      }
      if (tag === "bi") {
        if (!Number.isInteger(arg) || arg < 0) return { ok: false, code: "invalid_payload", reason: "bad builtin id" };
        pushU8(7); pushU32(arg); return { ok: true };
      }
    }
    return { ok: false, code: "invalid_payload", reason: "invalid encoded value in vmState" };
  };

  const cdNameBytes = p.cartdataName !== null ? _utf8Enc.encode(p.cartdataName) : null;
  if (cdNameBytes && cdNameBytes.length > 64) {
    return { ok: false, code: "invalid_payload", reason: "cartdataName exceeds 64 UTF-8 bytes" };
  }

  const hdr = new Uint8Array(64);
  hdr[0] = 0x50; hdr[1] = 0x49; hdr[2] = 0x43; hdr[3] = 0x38; // "PIC8"
  const hdv = new DataView(hdr.buffer);
  hdv.setUint32(4, p.buttons >>> 0, true);
  hdv.setUint32(8, p.prevButtons >>> 0, true);
  hdv.setUint32(12, p.rng >>> 0, true);
  hdv.setUint32(16, p.frameCount >>> 0, true);
  hdv.setInt32(20, p.clipRect.x, true);
  hdv.setInt32(24, p.clipRect.y, true);
  hdv.setInt32(28, p.clipRect.w, true);
  hdv.setInt32(32, p.clipRect.h, true);
  hdv.setInt32(36, p.camX, true);
  hdv.setInt32(40, p.camY, true);
  hdv.setInt32(44, p.cursorX, true);
  hdv.setInt32(48, p.cursorY, true);
  hdv.setUint16(52, p.paltMask, true);
  hdr[54] = p.drawColor;
  hdr[55] = p.targetHz;
  hdr[56] = p.halted ? 1 : 0;
  hdv.setUint16(57, nextAudio.length, true);
  hdr[59] = nextTraces.length;
  hdv.setInt32(60, cdNameBytes ? cdNameBytes.length : -1, true);
  pushBytes(hdr);

  pushBytes(nextFb); pushBytes(nextRam); pushBytes(nextSprites); pushBytes(nextCd);
  pushBytes(nextDrawPal); pushBytes(nextScreenPal); pushBytes(nextMap); pushBytes(nextFlags);
  if (cdNameBytes && cdNameBytes.length > 0) pushBytes(cdNameBytes);

  for (const ev of nextAudio) {
    pushU32(ev.kind); pushI32(ev.n); pushI32(ev.channel); pushI32(ev.offset); pushI32(ev.length); pushU32(ev.frame);
  }
  for (const tb of nextTraces) {
    pushU16(tb.length);
    pushBytes(tb);
  }

  pushU32(funcCount);
  pushU32(vs.tables.length);
  pushU32(vs.envs.length);
  pushU32(vs.closures.length);
  pushU32(vs.globals.length);
  pushU32(vs.deletedGlobals.length);

  for (const pair of vs.globals) {
    if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string") {
      return { ok: false, code: "invalid_payload", reason: "invalid global entry in vmState" };
    }
    pushStr(pair[0]);
    const er = encodeVal(pair[1]);
    if (!er.ok) return er;
  }
  for (const name of vs.deletedGlobals) {
    if (typeof name !== "string") return { ok: false, code: "invalid_payload", reason: "invalid deletedGlobal entry" };
    pushStr(name);
  }
  let totalEntries = 0;
  for (const tbl of vs.tables) {
    if (!Array.isArray(tbl) || tbl.length > MAX_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "invalid or oversized table in vmState" };
    }
    totalEntries += tbl.length;
    if (totalEntries > MAX_TOTAL_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "total table entries exceed cap" };
    }
    const seenKeys = new Set();
    pushU32(tbl.length);
    for (const pair of tbl) {
      if (!Array.isArray(pair) || pair.length !== 2) return { ok: false, code: "invalid_payload", reason: "corrupt table entry in vmState" };
      const sig = keySig(pair[0]);
      if (sig === null || seenKeys.has(sig)) return { ok: false, code: "invalid_payload", reason: "duplicate or invalid table key in vmState" };
      seenKeys.add(sig);
      const ek = encodeVal(pair[0]);
      if (!ek.ok) return ek;
      const ev = encodeVal(pair[1]);
      if (!ev.ok) return ev;
    }
  }
  for (const env of vs.envs) {
    pushI32(env.parent);
    pushU32(env.vars.length);
    for (const pair of env.vars) {
      if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string") {
        return { ok: false, code: "invalid_payload", reason: "invalid env var in vmState" };
      }
      pushStr(pair[0]);
      const er = encodeVal(pair[1]);
      if (!er.ok) return er;
    }
    pushU32(env.varargs.length);
    for (const va of env.varargs) {
      const er = encodeVal(va);
      if (!er.ok) return er;
    }
  }
  for (const cl of vs.closures) {
    pushU32(cl.funcId + 1);
    pushI32(cl.envId);
  }

  return { ok: true, bytes: buf.subarray(0, pos) };
}

// ---------- Adapter Factory ----------

export function createPico8Adapter(arg1, arg2) {
  const { descriptor: validatedDesc } = resolveSingleSystemAdapterDescriptor(
    arg1,
    "pico8",
    "PICO-8",
    PICO8_SYSTEM_DESCRIPTOR,
  );
  const primaryOpts =
    arg1 !== null && arg1 !== undefined && typeof arg1 === "object" && !Array.isArray(arg1)
      ? arg1
      : {};
  const secondaryOpts =
    arg2 !== null && arg2 !== undefined && typeof arg2 === "object" && !Array.isArray(arg2)
      ? arg2
      : {};
  const descRes = validateSystemDescriptor(validatedDesc);
  if (!descRes.ok) throw new Error(`invalid PICO-8 descriptor: ${descRes.errors.join("; ")}`);
  const descriptor = descRes.value;

  let coreWasmBytes =
    secondaryOpts.coreWasmModule ||
    primaryOpts.coreWasmModule ||
    secondaryOpts.coreWasmBytes ||
    primaryOpts.coreWasmBytes ||
    null;
  let core = null;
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
  let varCacheGen = 0;
  let cachedVarsGen = -1;
  let cachedVars = null;

  function ensureCoreModule(overrideBytes) {
    const raw = overrideBytes || coreWasmBytes;
    if (!raw) {
      return { ok: false, code: "missing_core_wasm", reason: "PICO-8 adapter requires coreWasmBytes or coreWasmModule (zero JS VM fallback)" };
    }
    const res = compileCoreModule(raw);
    if (!res.ok) return res;
    if (overrideBytes) coreWasmBytes = overrideBytes;
    return res;
  }

  function loadInternal(rawBytes, { preserveCartData = false, cartId = null, overrideCoreBytes = null } = {}) {
    const t0 = nowMs();
    const original = toBytes(rawBytes);
    const parsed = parseP8Cartridge(original, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      lastErrorCode = parsed.code;
      return parsed;
    }
    const modRes = ensureCoreModule(overrideCoreBytes);
    if (!modRes.ok) {
      lastErrorCode = modRes.code;
      return modRes;
    }

    let savedCd = null;
    if (preserveCartData && core) {
      const ex = core.exports;
      savedCd = new Uint8Array(core.memory.buffer, ex.pico8_get_cartdata_ptr(), CARTDATA_SLOTS * 4).slice();
    }

    const instRes = instantiateCore(modRes.mod);
    if (!instRes.ok) {
      lastErrorCode = instRes.code;
      return instRes;
    }
    const ex = instRes.exports;
    ex.pico8_reset();
    if (savedCd) {
      new Uint8Array(instRes.memory.buffer).set(savedCd, ex.pico8_get_cartdata_ptr());
    }
    const copy = parsed.coreBytes ?? original;
    new Uint8Array(instRes.memory.buffer).set(copy, ex.pico8_get_rom_ptr());
    const rngSeed = (0x9e3779b9 ^ parseInt(parsed.digest.slice(0, 8), 16)) >>> 0;
    const rc = ex.pico8_load_rom(copy.length, rngSeed, savedCd ? 1 : 0);
    loadMs = nowMs() - t0;
    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      lastErrorCode = code;
      return { ok: false, code, reason: `PICO-8 core rejected cartridge (${code})` };
    }

    core = instRes;
    pinnedBytes = original;
    loadedSha256 = parsed.digest;
    loadedCartId = cartId || `pico8/${parsed.digest.slice(0, 12)}`;
    loaded = true;
    paused = false;
    frameDirty = true;
    fuelUsed = ex.pico8_get_fuel_used();
    lastErrorCode = null;
    return { ok: true, digest: loadedSha256, sizeBytes: parsed.sizeBytes, targetHz: ex.pico8_get_target_hz() };
  }

  function validateCart(rawBytes) {
    const parsed = parseP8Cartridge(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    if (coreWasmBytes) {
      const modRes = ensureCoreModule(null);
      if (!modRes.ok) return modRes;
      const instRes = instantiateCore(modRes.mod);
      if (!instRes.ok) return instRes;
      const ex = instRes.exports;
      ex.pico8_reset();
      const copy = parsed.coreBytes ?? toBytes(rawBytes);
      new Uint8Array(instRes.memory.buffer).set(copy, ex.pico8_get_rom_ptr());
      const rngSeed = (0x9e3779b9 ^ parseInt(parsed.digest.slice(0, 8), 16)) >>> 0;
      const rc = ex.pico8_load_rom(copy.length, rngSeed, 0);
      if (rc !== 0) {
        const code = CORE_ERROR_CODES[rc] || "runtime_error";
        return { ok: false, code, reason: `PICO-8 core rejected cartridge (${code})` };
      }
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

  function executeOneFrame() {
    if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    const ex = core.exports;
    if (ex.pico8_get_halted() !== 0) {
      return { ok: true, ran: false, frameCount: ex.pico8_get_frame_count(), frameDirty: false };
    }
    const t0 = nowMs();
    const rc = ex.pico8_run_frame(descriptor.limits.maxFuelPerFrame);
    const elapsed = nowMs() - t0;
    guestMs = elapsed;
    frameMs = elapsed;
    abiMs = 0;
    const budgetMs = 1000 / ex.pico8_get_target_hz();
    if (elapsed > budgetMs) budgetMisses += 1;
    fuelUsed = ex.pico8_get_fuel_used();

    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      lastErrorCode = code;
      if (code === "fuel_exhausted") paused = true;
      return { ok: false, ran: false, code, reason: `PICO-8 runtime error (${code})`, frameCount: ex.pico8_get_frame_count(), frameDirty: false };
    }
    frameDirty = ex.pico8_get_frame_dirty() !== 0;
    lastErrorCode = null;
    return {
      ok: true,
      ran: true,
      frameCount: ex.pico8_get_frame_count(),
      targetHz: ex.pico8_get_target_hz(),
      frameDirty,
      guestMs,
      abiMs,
      frameMs,
    };
  }

  function readAudioEventsFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.pico8_get_audio_count();
    const ptr = ex.pico8_get_audio_ptr();
    const dv = new DataView(core.memory.buffer, ptr, count * 24);
    const out = [];
    for (let i = 0; i < count; i++) {
      const o = i * 24;
      const kind = dv.getUint32(o, true);
      if (kind === 0) {
        out.push(Object.freeze({
          kind: "sfx",
          n: dv.getInt32(o + 4, true),
          channel: dv.getInt32(o + 8, true),
          offset: dv.getInt32(o + 12, true),
          length: dv.getInt32(o + 16, true),
          frame: dv.getUint32(o + 20, true),
          muted: true,
        }));
      } else {
        out.push(Object.freeze({
          kind: "music",
          n: dv.getInt32(o + 4, true),
          frame: dv.getUint32(o + 20, true),
          muted: true,
        }));
      }
    }
    return Object.freeze(out);
  }

  function readTraceEntriesFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.pico8_get_trace_count();
    const out = [];
    for (let i = 0; i < count; i++) {
      const ptr = ex.pico8_get_trace_ptr(i);
      const len = ex.pico8_get_trace_len(i);
      out.push(_utf8Dec.decode(new Uint8Array(core.memory.buffer, ptr, len)));
    }
    return Object.freeze(out);
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) => validateCart(bytes),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const cartId = typeof meta.cartId === "string" && meta.cartId.trim() ? meta.cartId.trim() : null;
      const overrideCoreBytes = meta.coreWasmModule || meta.coreWasmBytes || null;
      varCacheGen += 1;
      return loadInternal(bytes, { preserveCartData: false, cartId, overrideCoreBytes });
    },
    runFrame() {
      if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) return { ok: true, ran: false, frameCount: core.exports.pico8_get_frame_count(), frameDirty: false };
      varCacheGen += 1;
      return executeOneFrame();
    },
    step() {
      varCacheGen += 1;
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.pico8_get_frame_count() };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      const ex = core.exports;
      let mask = ex.pico8_get_buttons() >>> 0;
      if (typeof input.buttons === "number") mask = input.buttons >>> 0;
      if (typeof input.gamepad1 === "number") mask = ((mask & ~0x3f) | (input.gamepad1 & 0x3f)) >>> 0;
      if (typeof input.gamepad2 === "number") mask = ((mask & ~(0x3f << 6)) | ((input.gamepad2 & 0x3f) << 6)) >>> 0;
      ex.pico8_set_buttons(mask);
    },
    keyDown(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      const ex = core.exports;
      ex.pico8_set_buttons((ex.pico8_get_buttons() | (1 << KEY_TO_BTN[key])) >>> 0);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      const ex = core.exports;
      ex.pico8_set_buttons((ex.pico8_get_buttons() & ~(1 << KEY_TO_BTN[key])) >>> 0);
      return true;
    },
    sendText() { return { ok: false, reason: "pico8 does not accept text stream input" }; },
    getFrame() {
      if (!loaded || !core) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const ex = core.exports;
      ex.pico8_render_rgba();
      rgbaOut.set(new Uint8Array(core.memory.buffer, ex.pico8_get_fb_ptr(), ex.pico8_get_fb_len()));
      return { width: WIDTH, height: HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom(rawOpts) {
      const { preserveCartData = true } = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      varCacheGen += 1;
      return loadInternal(pinnedBytes, { preserveCartData, cartId: loadedCartId });
    },
    eject() {
      core = null;
      pinnedBytes = null;
      loadedCartId = null;
      loadedSha256 = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      frameDirty = false;
      fuelUsed = 0;
      lastErrorCode = null;
      varCacheGen += 1;
      cachedVars = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      try {
        const ex = core.exports;
        const len = ex.pico8_save_state();
        if (len === 0) return { ok: false, code: "snapshot_failed", reason: "WASM core failed to serialize state" };
        const bin = new Uint8Array(core.memory.buffer, ex.pico8_get_state_ptr(), len).slice();
        const payload = decodePic8StateToJson(bin, paused);
        const envelope = createSaveEnvelope({
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          cartId: loadedCartId,
          sha256: loadedSha256,
          stateVersion: 1,
          payload,
        });
        return { ok: true, envelope };
      } catch (err) {
        lastErrorCode = "snapshot_failed";
        return { ok: false, code: "snapshot_failed", reason: err instanceof Error ? err.message : String(err) };
      }
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching cartridge before restoring" };
      }
      const check = validateSaveEnvelope(envelope, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) { lastErrorCode = check.code; return check; }
      if (envelope.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported PICO-8 save stateVersion ${envelope.stateVersion}` };
      }
      const ex = core.exports;
      const encRes = validateAndEncodeJsonToPic8(envelope.payload, ex.pico8_get_func_count());
      if (!encRes.ok) { lastErrorCode = encRes.code; return encRes; }
      if (encRes.bytes.length > ex.pico8_get_state_cap()) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "encoded state exceeds WASM state cap" };
      }
      new Uint8Array(core.memory.buffer).set(encRes.bytes, ex.pico8_get_state_ptr());
      const rc = ex.pico8_load_state(encRes.bytes.length);
      if (rc !== 0) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "WASM core rejected restored state" };
      }
      paused = envelope.payload.paused;
      frameDirty = ex.pico8_get_frame_dirty() !== 0;
      lastErrorCode = null;
      varCacheGen += 1;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = core ? core.exports : null;
      const hz = ex ? ex.pico8_get_target_hz() : 30;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: ex ? ex.pico8_get_frame_count() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: 1000 / hz,
        budgetMisses,
        fuelUsed,
        memBytes: ex ? RAM_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? ex.pico8_get_halted() !== 0 : true),
        frameDirty,
        audioEvents: ex ? ex.pico8_get_audio_count() : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getCartdata() {
      if (!core) return new Int32Array(CARTDATA_SLOTS);
      const ex = core.exports;
      const raw = new Uint8Array(core.memory.buffer, ex.pico8_get_cartdata_ptr(), CARTDATA_SLOTS * 4).slice();
      return new Int32Array(raw.buffer);
    },
    getAudioEvents: readAudioEventsFromCore,
    getTraceEntries: readTraceEntriesFromCore,
    getVariables() {
      if (!loaded || !core) return EMPTY_FROZEN_VARS;
      if (cachedVars && cachedVarsGen === varCacheGen) return cachedVars;
      try {
        const ex = core.exports;
        const len = ex.pico8_save_state();
        if (len === 0) return EMPTY_FROZEN_VARS;
        const bin = new Uint8Array(core.memory.buffer, ex.pico8_get_state_ptr(), len);
        cachedVars = extractPic8Variables(bin);
        cachedVarsGen = varCacheGen;
        return cachedVars;
      } catch {
        return EMPTY_FROZEN_VARS;
      }
    },
    readVariable(path) {
      if (!loaded || !core) return undefined;
      if (!cachedVars || cachedVarsGen !== varCacheGen) {
        try {
          const ex = core.exports;
          const len = ex.pico8_save_state();
          if (len === 0) return undefined;
          const bin = new Uint8Array(core.memory.buffer, ex.pico8_get_state_ptr(), len);
          cachedVars = extractPic8Variables(bin);
          cachedVarsGen = varCacheGen;
        } catch {
          return undefined;
        }
      }
      return lookupVariablePath(cachedVars, path);
    },
    getDebugState() {
      if (!loaded || !core) {
        return { pc: 0, registers: {}, flags: {}, cycleCount: 0, frameCount: 0, memorySize: 0, vramSize: FB_PIXELS, regions: [] };
      }
      const ex = core.exports;
      return {
        pc: ex.pico8_get_pc(),
        registers: {
          drawColor: ex.pico8_get_draw_color(),
          camX: ex.pico8_get_cam_x(),
          camY: ex.pico8_get_cam_y(),
          targetHz: ex.pico8_get_target_hz(),
          buttons: ex.pico8_get_buttons() >>> 0,
          fuelUsed,
        },
        flags: { halted: ex.pico8_get_halted() !== 0, paused },
        cycleCount: 0,
        frameCount: ex.pico8_get_frame_count(),
        memorySize: RAM_BYTES,
        vramSize: FB_PIXELS,
        regions: [{ name: "ram", offset: 0, size: RAM_BYTES }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) return new Uint8Array(0);
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= RAM_BYTES) return new Uint8Array(0);
      const end = Math.min(RAM_BYTES, start + len);
      const out = new Uint8Array(end - start);
      const ex = core.exports;
      for (let i = 0; i < out.length; i++) out[i] = ex.pico8_read_byte(start + i);
      return out;
    },
    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.pico8_get_ram_ptr() >>> 0;
        const ramLen = core.exports.pico8_get_ram_len() >>> 0;
        if (offset >= ramLen || ramPtr + offset >= core.memory.buffer.byteLength) return false;
        new Uint8Array(core.memory.buffer)[ramPtr + offset] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },
    getVramSnapshot() {
      if (!loaded || !core) return { width: WIDTH, height: HEIGHT, pixels: new Uint8Array(0), palette: [] };
      const ex = core.exports;
      ex.pico8_render_rgba();
      const pixels = new Uint8Array(core.memory.buffer, ex.pico8_get_fb_ptr(), ex.pico8_get_fb_len()).slice();
      const pal = [];
      for (let i = 0; i < 16; i++) {
        pal.push(((PICO8_PALETTE[i * 3] & 0xff) << 16) | ((PICO8_PALETTE[i * 3 + 1] & 0xff) << 8) | (PICO8_PALETTE[i * 3 + 2] & 0xff));
      }
      return { width: WIDTH, height: HEIGHT, pixels, palette: pal };
    },
  });
}

export function createAdapter(options, extraOpts) {
  return createPico8Adapter(options, extraOpts);
}
