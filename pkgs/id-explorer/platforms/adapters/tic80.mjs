// Clean-room bounded TIC-80 runtime adapter (Contract #3, Epic #31813 / #31695).
//
// Implements a clean-room subset of the public TIC-80 specification:
// - Binary .tic chunk parser (4-byte headers: bank, type, u16LE size, reserved)
// - Rejects empty, oversized (> 512 KiB), truncated chunks, CODE_ZIP (chunk 16),
//   and non-Lua `-- script:` languages honestly.
// - 240x136 4bpp/16-color indexed framebuffer decoded to RGBA in getFrame()
// - Sandboxed Lua-subset interpreter (lexer -> recursive-descent AST -> bounded
//   evaluator) with Map-backed tables, zero JS prototype exposure, and zero
//   dynamic code generation or ambient host/network APIs.
// - 96 KiB bounded RAM, 256 x 32-bit persistent pmem saved in id.vm-save/v1.
// - Clean-room 5x7 ASCII bitmap font.
// - Zero nesbox/TIC-80 code, zero LGPL-2.1 blip_buf, zero GPL-3.0 baremetalpi/.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 240;
const HEIGHT = 136;
const FB_PIXELS = WIDTH * HEIGHT;
const MAX_ROM_BYTES = 524288;
const RAM_BYTES = 98304;
const PMEM_SLOTS = 256;
const TILES_BYTES = 8192;
const SPRITES_BYTES = 8192;
const MAP_WIDTH = 240;
const MAP_HEIGHT = 136;
const MAP_BYTES = MAP_WIDTH * MAP_HEIGHT;
const FLAGS_BYTES = 512;
const SFX_BYTES = 4224;
const PALETTE_BYTES = 48;
const BUDGET_MS = 1000 / 60;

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

// TIC-80 binary chunk types (public format wiki).
export const TIC_CHUNK = Object.freeze({
  TILES: 1,
  SPRITES: 2,
  COVER_DEP: 3,
  MAP: 4,
  CODE: 5,
  FLAGS: 6,
  SFX: 9,
  WAVEFORMS: 10,
  PALETTE: 12,
  MUSIC: 14,
  CODE_ZIP: 16,
  DEFAULT: 17,
  SCREEN: 18,
});

// Default 16-color RGB palette (overridden by PALETTE chunk when present).
const DEFAULT_PALETTE = new Uint8Array([
  0x1a, 0x1c, 0x2c, // 0 dark navy
  0x5d, 0x27, 0x5d, // 1 plum
  0xb1, 0x3e, 0x53, // 2 crimson
  0xef, 0x7d, 0x57, // 3 orange
  0xff, 0xcd, 0x75, // 4 yellow
  0xa7, 0xf0, 0x70, // 5 lime
  0x38, 0xb7, 0x64, // 6 green
  0x25, 0x71, 0x79, // 7 teal
  0x29, 0x36, 0x6f, // 8 indigo
  0x3b, 0x5d, 0xc9, // 9 blue
  0x41, 0xa6, 0xf6, // 10 sky
  0x73, 0xef, 0xf7, // 11 cyan
  0xf4, 0xf4, 0xf4, // 12 white
  0x94, 0xb0, 0xc2, // 13 silver
  0x56, 0x6c, 0x86, // 14 slate
  0x33, 0x3c, 0x57, // 15 charcoal
]);

const KEY_TO_BTN = Object.freeze({
  ArrowUp: 0,
  ArrowDown: 1,
  ArrowLeft: 2,
  ArrowRight: 3,
  z: 4,
  Z: 4,
  x: 5,
  X: 5,
  a: 6,
  A: 6,
  s: 7,
  S: 7,
});

const KEY_TO_CODE = Object.freeze({
  a: 1, A: 1, b: 2, B: 2, c: 3, C: 3, d: 4, D: 4, e: 5, E: 5,
  f: 6, F: 6, g: 7, G: 7, h: 8, H: 8, i: 9, I: 9, j: 10, J: 10,
  k: 11, K: 11, l: 12, L: 12, m: 13, M: 13, n: 14, N: 14, o: 15, O: 15,
  p: 16, P: 16, q: 17, Q: 17, r: 18, R: 18, s: 19, S: 19, t: 20, T: 20,
  u: 21, U: 21, v: 22, V: 22, w: 23, W: 23, x: 24, X: 24, y: 25, Y: 25,
  z: 26, Z: 26,
  "0": 27, "1": 28, "2": 29, "3": 30, "4": 31, "5": 32, "6": 33, "7": 34, "8": 35, "9": 36,
  " ": 48, Enter: 50, Escape: 52, Backspace: 51, Tab: 49,
  ArrowUp: 58, ArrowDown: 59, ArrowLeft: 60, ArrowRight: 61,
});

// Clean-room 5x7 ASCII bitmap glyphs (MSB-first 5-bit rows).
const FONT_5X7 = Object.freeze({
  0x20: [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x21: [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
  0x22: [0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x23: [0x0a, 0x1f, 0x0a, 0x0a, 0x1f, 0x0a, 0x00],
  0x24: [0x04, 0x0f, 0x14, 0x0e, 0x05, 0x1e, 0x04],
  0x25: [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
  0x26: [0x0c, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0d],
  0x27: [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x28: [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
  0x29: [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
  0x2a: [0x00, 0x04, 0x15, 0x0e, 0x15, 0x04, 0x00],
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
  0x3d: [0x00, 0x00, 0x1f, 0x00, 0x1f, 0x00, 0x00],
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
  0x5c: [0x00, 0x10, 0x08, 0x04, 0x02, 0x01, 0x00],
  0x5d: [0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e],
  0x5e: [0x04, 0x0a, 0x11, 0x00, 0x00, 0x00, 0x00],
  0x5f: [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f],
  0x60: [0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00],
  0x7b: [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02],
  0x7c: [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
  0x7d: [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08],
  0x7e: [0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00],
});

export const TIC80_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "tic80",
  profileId: "tic80-v1",
  displayName: "TIC-80",
  runtimeId: "tic80-lua-subset",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "TIC-80",
    tier: "clean-room-subset",
    guestFormat: "TIC-80 binary cartridge (.tic, Lua script chunks only)",
    scope:
      "Clean-room sandboxed Lua-subset AST interpreter (240x136 4bpp, 96 KiB RAM, muted-metadata audio). Rejects CODE_ZIP chunk 16 and non-Lua script languages (JS/Wren/WASM/Fennel/Janet/Python). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/tic80.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/tic80.mjs",
  status: "active",
  extensions: [".tic"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: RAM_BYTES,
    maxFuelPerFrame: DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: WIDTH,
    height: HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-4", "keyboard"],
    stepMode: "frame",
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/nesbox/TIC-80/wiki",
    revision: "clean-room-spec-v1",
    noticesPath: "pkgs/id-explorer/platforms/notices/tic80.json",
  },
  cabinetRoute: "/try/system/tic80/",
});

const NativeUint8Array = Uint8Array;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

function bytesToBase64(bytes) {
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(
      NativeBufferFrom(bytes.buffer, bytes.byteOffset, bytes.byteLength),
      "base64"
    );
  }
  let binary = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    binary += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(binary);
}

function base64ToBytes(b64) {
  if (typeof b64 !== "string" || (b64.length & 3) !== 0) {
    throw new Error("non-canonical base64");
  }
  if (NativeBufferFrom && NativeBufferToString) {
    const buf = NativeBufferFrom(b64, "base64");
    if (NativeBufferToString.call(buf, "base64") !== b64) {
      throw new Error("non-canonical base64");
    }
    return new NativeUint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  }
  if (!STRICT_BASE64_RE.test(b64)) {
    throw new Error("non-canonical base64");
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  return null;
}

// ---------- Binary .tic chunk parser ----------

export function parseTicCartridge(rawInput, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "cartridge must be a Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "TIC-80 cartridge is empty" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "rom_too_large", reason: `TIC-80 cartridge exceeds ${maxRomBytes} bytes` };
  }

  const tiles = new Uint8Array(TILES_BYTES);
  const sprites = new Uint8Array(SPRITES_BYTES);
  const map = new Uint8Array(MAP_BYTES);
  const flags = new Uint8Array(FLAGS_BYTES);
  const sfx = new Uint8Array(SFX_BYTES);
  const palette = new Uint8Array(DEFAULT_PALETTE);
  const codeChunks = new Map();
  const chunks = [];
  let hasCodeChunk = false;
  let hasPaletteChunk = false;
  let skippedChunks = 0;

  let offset = 0;
  while (offset < bytes.length) {
    if (offset + 4 > bytes.length) {
      return { ok: false, code: "truncated_chunk_header", reason: `truncated chunk header at byte ${offset}` };
    }
    const b0 = bytes[offset];
    const bank = (b0 >> 5) & 0x07;
    const type = b0 & 0x1f;
    const size = bytes[offset + 1] | (bytes[offset + 2] << 8);
    const reserved = bytes[offset + 3];
    offset += 4;

    if (offset + size > bytes.length) {
      return {
        ok: false,
        code: "truncated_chunk_payload",
        reason: `chunk type ${type} bank ${bank} declares ${size} bytes, only ${bytes.length - offset} remain`,
      };
    }

    const payload = bytes.subarray(offset, offset + size);
    offset += size;
    chunks.push({ bank, type, size, reserved });

    if (type === TIC_CHUNK.CODE_ZIP) {
      return {
        ok: false,
        code: "unsupported_compression",
        reason: "TIC-80 CODE_ZIP (chunk 16) compressed cartridges are not supported",
      };
    } else if (type === TIC_CHUNK.TILES) {
      if (bank === 0) tiles.set(payload.subarray(0, Math.min(size, TILES_BYTES)));
    } else if (type === TIC_CHUNK.SPRITES) {
      if (bank === 0) sprites.set(payload.subarray(0, Math.min(size, SPRITES_BYTES)));
    } else if (type === TIC_CHUNK.MAP) {
      if (bank === 0) map.set(payload.subarray(0, Math.min(size, MAP_BYTES)));
    } else if (type === TIC_CHUNK.FLAGS) {
      if (bank === 0) flags.set(payload.subarray(0, Math.min(size, FLAGS_BYTES)));
    } else if (type === TIC_CHUNK.SFX) {
      if (bank === 0) sfx.set(payload.subarray(0, Math.min(size, SFX_BYTES)));
    } else if (type === TIC_CHUNK.PALETTE) {
      if (bank === 0 && size >= 3) {
        palette.set(payload.subarray(0, Math.min(size, PALETTE_BYTES)));
        hasPaletteChunk = true;
      }
    } else if (type === TIC_CHUNK.CODE) {
      hasCodeChunk = true;
      const existing = codeChunks.get(bank);
      if (existing) {
        const merged = new Uint8Array(existing.length + payload.length);
        merged.set(existing);
        merged.set(payload, existing.length);
        codeChunks.set(bank, merged);
      } else {
        codeChunks.set(bank, new Uint8Array(payload));
      }
    } else if (
      type === TIC_CHUNK.COVER_DEP ||
      type === TIC_CHUNK.WAVEFORMS ||
      type === TIC_CHUNK.MUSIC ||
      type === TIC_CHUNK.DEFAULT ||
      type === TIC_CHUNK.SCREEN
    ) {
      // Stored/ignored optional metadata.
    } else {
      skippedChunks += 1;
    }
  }

  if (!hasCodeChunk) {
    return { ok: false, code: "missing_code_chunk", reason: "TIC-80 cartridge contains no CODE chunk (type 5)" };
  }

  // Concatenate banks 0..7 deterministically, separated by '\n' so directives/lines never merge.
  const orderedBanks = [...codeChunks.keys()].sort((a, b) => a - b);
  let totalCodeBytes = Math.max(0, orderedBanks.length - 1);
  for (const bank of orderedBanks) totalCodeBytes += codeChunks.get(bank).length;
  const codeBytes = new Uint8Array(totalCodeBytes);
  let pos = 0;
  for (let bIdx = 0; bIdx < orderedBanks.length; bIdx++) {
    if (bIdx > 0) codeBytes[pos++] = 0x0a;
    const part = codeChunks.get(orderedBanks[bIdx]);
    codeBytes.set(part, pos);
    pos += part.length;
  }

  const decoder = new TextDecoder("utf-8", { fatal: false });
  const source = decoder.decode(codeBytes).replace(/\0+$/, "");
  const scriptLang = findScriptLangDirective(source);
  if (scriptLang !== "lua") {
    return {
      ok: false,
      code: "unsupported_script_language",
      reason: `TIC-80 script language '${scriptLang}' is not supported (clean-room adapter supports lua only)`,
    };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    scriptLang,
    source,
    tiles,
    sprites,
    map,
    flags,
    sfx,
    palette,
    hasPaletteChunk,
    chunks,
    skippedChunks,
  };
}

function findScriptLangDirective(src) {
  const n = src.length;
  let i = 0;
  let atLineStart = true;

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
    if (ch === "\n") {
      atLineStart = true;
      i += 1;
      continue;
    }
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\f" || ch === "\v" || ch === "\0") {
      i += 1;
      continue;
    }
    if (ch === "-" && src[i + 1] === "-") {
      const eq = matchLongBracket(i + 2);
      if (eq >= 0) {
        i = skipLongBracket(i + 2, eq);
        atLineStart = false;
      } else {
        const lineEnd = src.indexOf("\n", i + 2);
        const end = lineEnd < 0 ? n : lineEnd;
        if (atLineStart) {
          const m = src.slice(i + 2, end).match(/^\s*script\s*:\s*([a-z0-9_-]+)/i);
          if (m && m[1].toLowerCase() !== "lua") return m[1].toLowerCase();
        }
        i = end;
        atLineStart = false;
      }
      continue;
    }
    if (atLineStart && ((ch === "/" && src[i + 1] === "/") || ch === ";" || ch === "#")) {
      let startBody = ch === "/" ? i + 2 : i + 1;
      if (ch === ";") {
        while (startBody < n && src[startBody] === ";") startBody += 1;
      }
      const lineEnd = src.indexOf("\n", startBody);
      const end = lineEnd < 0 ? n : lineEnd;
      const m = src.slice(startBody, end).match(/^\s*script\s*:\s*([a-z0-9_-]+)/i);
      if (m && m[1].toLowerCase() !== "lua") return m[1].toLowerCase();
      i = end;
      atLineStart = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const q = ch;
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === "\\") i += 2;
        else i += 1;
      }
      i = i < n ? i + 1 : n;
      atLineStart = false;
      continue;
    }
    if (ch === "[") {
      const eq = matchLongBracket(i);
      if (eq >= 0) {
        i = skipLongBracket(i, eq);
        atLineStart = false;
        continue;
      }
    }
    atLineStart = false;
    i += 1;
  }
  return "lua";
}

// ---------- Sandboxed Lua-subset Interpreter (TIC-80) ----------

const LUA_TABLE = Symbol("luaTable");
const LUA_FUNC = Symbol("luaFunc");
const BREAK_SIGNAL = Symbol("luaBreak");
const RETURN_SIGNAL = Symbol("luaReturn");
const LUA_KEYWORDS = new Set([
  "and", "break", "do", "else", "elseif", "end", "false", "for", "function",
  "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true",
  "until", "while",
]);

class LuaError extends Error {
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
  if (v === null || v === undefined) return "nil";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number") return Number.isFinite(v) ? String(v) : String(v);
  if (typeof v === "string") return v;
  if (isLuaTable(v)) return "table";
  if (isLuaFunc(v)) return "function";
  return "nil";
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

function luaEq(a, b) {
  const va = a === undefined ? null : a;
  const vb = b === undefined ? null : b;
  if (va === vb) return true;
  if (typeof va === "number" && typeof vb === "number") return va === vb;
  return false;
}

function lexLua(src) {
  const tokens = [];
  let i = 0;
  const len = src.length;
  let line = 1;

  function push(type, value) {
    if (tokens.length >= MAX_TOKENS) {
      throw new LuaError("syntax_error", "source exceeds maximum token limit");
    }
    tokens.push({ type, value, line });
  }

  function matchLongBracket(start) {
    if (src[start] !== "[") return -1;
    let eq = 0;
    let p = start + 1;
    while (p < len && src[p] === "=") {
      eq += 1;
      p += 1;
    }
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
    if (endIdx < 0) throw new LuaError("syntax_error", `unterminated long string at line ${line}`);
    const content = src.slice(i, endIdx);
    for (let k = 0; k < content.length; k++) if (content[k] === "\n") line += 1;
    i = endIdx + closer.length;
    if (content.length > MAX_STRING_BYTES) {
      throw new LuaError("memory_limit_exceeded", "string literal exceeds max byte limit");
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
    if (ch === "[" && (src[i + 1] === "[" || src[i + 1] === "=")) {
      const eq = matchLongBracket(i);
      if (eq >= 0) {
        push("str", readLongString(eq));
        continue;
      }
    }
    if (ch === '"' || ch === "'") {
      const quote = ch;
      i += 1;
      let out = "";
      let closed = false;
      while (i < len) {
        const c = src[i++];
        if (c === quote) {
          closed = true;
          break;
        }
        if (c === "\n") throw new LuaError("syntax_error", `unterminated string at line ${line}`);
        if (c === "\\") {
          const esc = src[i++];
          if (esc === "n") out += "\n";
          else if (esc === "t") out += "\t";
          else if (esc === "r") out += "\r";
          else if (esc === "0") out += "\0";
          else if (esc === "\\") out += "\\";
          else if (esc === '"') out += '"';
          else if (esc === "'") out += "'";
          else if (esc === "\n") {
            line += 1;
            out += "\n";
          } else if (esc === "x") {
            const hex = src.slice(i, i + 2);
            if (!/^[0-9a-fA-F]{2}$/.test(hex)) {
              throw new LuaError("syntax_error", `invalid hex escape at line ${line}`);
            }
            out += String.fromCharCode(parseInt(hex, 16));
            i += 2;
          } else {
            out += esc ?? "";
          }
        } else {
          out += c;
        }
        if (out.length > MAX_STRING_BYTES) {
          throw new LuaError("memory_limit_exceeded", "string literal exceeds max byte limit");
        }
      }
      if (!closed) throw new LuaError("syntax_error", `unterminated string at line ${line}`);
      push("str", out);
      continue;
    }
    if ((ch >= "0" && ch <= "9") || (ch === "." && src[i + 1] >= "0" && src[i + 1] <= "9")) {
      const start = i;
      if (ch === "0" && (src[i + 1] === "x" || src[i + 1] === "X")) {
        i += 2;
        while (i < len && /[0-9a-fA-F]/.test(src[i])) i += 1;
        const raw = src.slice(start, i);
        const val = parseInt(raw, 16);
        if (Number.isNaN(val)) throw new LuaError("syntax_error", `bad hex number '${raw}' at line ${line}`);
        push("num", val);
      } else {
        while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
        if (src[i] === "." && src[i + 1] !== ".") {
          i += 1;
          while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
        }
        if (src[i] === "e" || src[i] === "E") {
          i += 1;
          if (src[i] === "+" || src[i] === "-") i += 1;
          while (i < len && src[i] >= "0" && src[i] <= "9") i += 1;
        }
        const raw = src.slice(start, i);
        const val = Number(raw);
        if (Number.isNaN(val)) throw new LuaError("syntax_error", `bad number '${raw}' at line ${line}`);
        push("num", val);
      }
      continue;
    }
    if (/[a-zA-Z_]/.test(ch)) {
      const start = i;
      while (i < len && /[a-zA-Z0-9_]/.test(src[i])) i += 1;
      const word = src.slice(start, i);
      push(LUA_KEYWORDS.has(word) ? "kw" : "id", word);
      continue;
    }
    const three = src.slice(i, i + 3);
    if (three === "...") {
      push("sym", "...");
      i += 3;
      continue;
    }
    const two = src.slice(i, i + 2);
    if (two === "==" || two === "~=" || two === "<=" || two === ">=" || two === ".." || two === "//" || two === "<<" || two === ">>") {
      push("sym", two);
      i += 2;
      continue;
    }
    if ("+-*/%^#&|~<>(){}[];:,.=".includes(ch)) {
      push("sym", ch);
      i += 1;
      continue;
    }
    throw new LuaError("syntax_error", `unexpected character '${ch}' at line ${line}`);
  }
  push("eof", "");
  return tokens;
}

function parseLua(src) {
  const tokens = lexLua(src);
  let pos = 0;
  let depth = 0;

  const peek = (off = 0) => tokens[pos + off] || tokens[tokens.length - 1];
  const next = () => tokens[pos++];
  const isKw = (w, off = 0) => peek(off).type === "kw" && peek(off).value === w;
  const isSym = (s, off = 0) => peek(off).type === "sym" && peek(off).value === s;

  function enter() {
    depth += 1;
    if (depth > MAX_AST_DEPTH) {
      throw new LuaError("syntax_error", `AST nesting exceeds max depth (${MAX_AST_DEPTH})`);
    }
  }
  function leave() {
    depth -= 1;
  }
  function expectSym(s) {
    const t = next();
    if (t.type !== "sym" || t.value !== s) {
      throw new LuaError("syntax_error", `expected '${s}' got '${t.value}' at line ${t.line}`);
    }
    return t;
  }
  function expectKw(w) {
    const t = next();
    if (t.type !== "kw" || t.value !== w) {
      throw new LuaError("syntax_error", `expected '${w}' got '${t.value}' at line ${t.line}`);
    }
    return t;
  }
  function expectId() {
    const t = next();
    if (t.type !== "id") {
      throw new LuaError("syntax_error", `expected identifier got '${t.value}' at line ${t.line}`);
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
        if (isSym("...")) {
          next();
          vararg = true;
          break;
        }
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
        while (isSym(",")) {
          next();
          names.push(expectId());
        }
        const init = isSym("=") ? (next(), parseExprList()) : [];
        return { type: "local", names, init };
      }
      if (isKw("function")) {
        next();
        const path = [expectId()];
        while (isSym(".")) {
          next();
          path.push(expectId());
        }
        let method = null;
        if (isSym(":")) {
          next();
          method = expectId();
        }
        const { params, vararg } = parseParams();
        const body = parseBlock();
        expectKw("end");
        return { type: "funcDef", path, method, params, vararg, body };
      }
      if (isKw("if")) {
        next();
        const branches = [];
        const cond = parseExpr();
        expectKw("then");
        branches.push({ cond, body: parseBlock() });
        while (isKw("elseif")) {
          next();
          const c = parseExpr();
          expectKw("then");
          branches.push({ cond: c, body: parseBlock() });
        }
        let elseBody = null;
        if (isKw("else")) {
          next();
          elseBody = parseBlock();
        }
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
        while (isSym(",")) {
          next();
          names.push(expectId());
        }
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
      if (isSym(",") || isSym("=")) {
        const targets = [firstExpr];
        while (isSym(",")) {
          next();
          targets.push(parseSuffixedExpr());
        }
        expectSym("=");
        const values = parseExprList();
        for (const t of targets) {
          if (t.type !== "var" && t.type !== "index") {
            throw new LuaError("syntax_error", "invalid assignment target");
          }
        }
        return { type: "assign", targets, values };
      }
      if (firstExpr.type !== "call" && firstExpr.type !== "methodCall") {
        throw new LuaError("syntax_error", `unexpected expression statement at line ${peek().line}`);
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
    throw new LuaError("syntax_error", `expected function arguments at line ${peek().line}`);
  }

  function parsePrimary() {
    const t = peek();
    if (isSym("(")) {
      next();
      const expr = parseExpr();
      expectSym(")");
      return { type: "paren", expr };
    }
    if (t.type === "id") {
      next();
      return { type: "var", name: t.value };
    }
    throw new LuaError("syntax_error", `unexpected token '${t.value}' at line ${t.line}`);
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
          const args = parseArgs();
          expr = { type: "methodCall", obj: expr, method, args };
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
    "~": [5, 5],
    "&": [6, 6],
    "<<": [7, 7], ">>": [7, 7],
    "..": [8, 7],
    "+": [9, 9], "-": [9, 9],
    "*": [10, 10], "/": [10, 10], "//": [10, 10], "%": [10, 10],
    "^": [12, 11],
  };

  function parseSubExpr(minPrec) {
    enter();
    try {
      let left;
      const t = peek();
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

  function parseExpr() {
    return parseSubExpr(1);
  }

  const root = parseBlock();
  if (peek().type !== "eof") {
    throw new LuaError("syntax_error", `unexpected token '${peek().value}' at line ${peek().line}`);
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

function createLuaVM({ globals, maxFuel = DEFAULT_MAX_FUEL, ast = null }) {
  let fuelUsed = 0;
  let fuelLimit = maxFuel;
  let callDepth = 0;
  let totalTableEntries = 0;
  const { funcList, funcIdByNode } = collectFuncRegistry(ast);

  function tick(cost = 1) {
    fuelUsed += cost;
    if (fuelUsed > fuelLimit) {
      throw new LuaError("fuel_exhausted", `script exceeded maxFuelPerFrame (${fuelLimit})`);
    }
  }

  function makeTable() {
    return { [LUA_TABLE]: true, map: new Map() };
  }

  function makeNative(fn) {
    return { [LUA_FUNC]: true, native: fn };
  }

  function tableSet(t, rawKey, val) {
    const key = normKey(rawKey);
    if (key === null) throw new LuaError("runtime_error", "table index is nil or NaN");
    const existed = t.map.has(key);
    if (val === null || val === undefined) {
      if (existed) {
        t.map.delete(key);
        totalTableEntries -= 1;
      }
      return;
    }
    if (!existed) {
      if (t.map.size >= MAX_TABLE_ENTRIES || totalTableEntries >= MAX_TOTAL_TABLE_ENTRIES) {
        throw new LuaError("memory_limit_exceeded", "table entry limit exceeded");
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
      throw new LuaError("memory_limit_exceeded", `string exceeds max byte limit (${MAX_STRING_BYTES})`);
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
      throw new LuaError("memory_limit_exceeded", "global environment entry limit exceeded");
    }
    globalEnv.set(name, val === undefined ? null : val);
  }

  function evalExprMulti(node, env) {
    tick(1);
    if (node.type === "call") {
      const callee = evalExpr(node.callee, env);
      const args = evalArgs(node.args, env);
      return callValue(callee, args);
    }
    if (node.type === "methodCall") {
      const obj = evalExpr(node.obj, env);
      if (!isLuaTable(obj)) {
        throw new LuaError("runtime_error", `attempt to index a ${luaType(obj)} value`);
      }
      const callee = tableGet(obj, node.method);
      const args = [obj, ...evalArgs(node.args, env)];
      return callValue(callee, args);
    }
    if (node.type === "vararg") {
      return env && env.varargs ? [...env.varargs] : [];
    }
    return [evalExpr(node, env)];
  }

  function evalArgs(argNodes, env) {
    const out = [];
    for (let i = 0; i < argNodes.length; i++) {
      if (i === argNodes.length - 1) {
        const res = evalExprMulti(argNodes[i], env);
        for (const v of res) out.push(v);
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
          if (f.kind === "kv") {
            tableSet(t, evalExpr(f.key, env), evalExpr(f.value, env));
          } else if (i === node.fields.length - 1) {
            const vals = evalExprMulti(f.value, env);
            for (const v of vals) {
              tableSet(t, nextIdx++, v);
            }
          } else {
            tableSet(t, nextIdx++, evalExpr(f.value, env));
          }
        }
        return t;
      }
      case "index": {
        const obj = evalExpr(node.obj, env);
        if (!isLuaTable(obj)) {
          throw new LuaError("runtime_error", `attempt to index a ${luaType(obj)} value`);
        }
        return tableGet(obj, evalExpr(node.key, env));
      }
      case "call": {
        const res = evalExprMulti(node, env);
        return res.length > 0 ? res[0] : null;
      }
      case "methodCall": {
        const res = evalExprMulti(node, env);
        return res.length > 0 ? res[0] : null;
      }
      case "unary": {
        const v = evalExpr(node.arg, env);
        if (node.op === "not") return !luaTruthy(v);
        if (node.op === "-") {
          const n = luaToNumber(v);
          if (n === null) throw new LuaError("runtime_error", `attempt to negate a ${luaType(v)} value`);
          return -n;
        }
        if (node.op === "~") {
          const n = luaToNumber(v);
          if (n === null) throw new LuaError("runtime_error", `attempt to perform bitwise op on ${luaType(v)}`);
          return ~Math.trunc(n);
        }
        if (node.op === "#") {
          if (typeof v === "string") return v.length;
          if (isLuaTable(v)) return luaTableLen(v);
          throw new LuaError("runtime_error", `attempt to get length of a ${luaType(v)} value`);
        }
        throw new LuaError("runtime_error", `unknown unary op '${node.op}'`);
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
        const l = evalExpr(node.left, env);
        const r = evalExpr(node.right, env);
        switch (node.op) {
          case "==": return luaEq(l, r);
          case "~=": return !luaEq(l, r);
          case "<":
          case "<=":
          case ">":
          case ">=": {
            if (typeof l === "number" && typeof r === "number") {
              if (node.op === "<") return l < r;
              if (node.op === "<=") return l <= r;
              if (node.op === ">") return l > r;
              return l >= r;
            }
            if (typeof l === "string" && typeof r === "string") {
              if (node.op === "<") return l < r;
              if (node.op === "<=") return l <= r;
              if (node.op === ">") return l > r;
              return l >= r;
            }
            throw new LuaError("runtime_error", `attempt to compare ${luaType(l)} with ${luaType(r)}`);
          }
          case "..": {
            const sl = (typeof l === "string" || typeof l === "number") ? String(l) : null;
            const sr = (typeof r === "string" || typeof r === "number") ? String(r) : null;
            if (sl === null || sr === null) {
              throw new LuaError("runtime_error", `attempt to concatenate ${luaType(l)} with ${luaType(r)}`);
            }
            return checkString(sl + sr);
          }
          case "+": case "-": case "*": case "/": case "//": case "%": case "^": {
            const nl = luaToNumber(l);
            const nr = luaToNumber(r);
            if (nl === null || nr === null) {
              throw new LuaError("runtime_error", `attempt to perform arithmetic on ${luaType(l)} and ${luaType(r)}`);
            }
            if (node.op === "+") return nl + nr;
            if (node.op === "-") return nl - nr;
            if (node.op === "*") return nl * nr;
            if (node.op === "/") return nl / nr;
            if (node.op === "//") return Math.floor(nl / nr);
            if (node.op === "%") return nl - Math.floor(nl / nr) * nr;
            return Math.pow(nl, nr);
          }
          case "&": case "|": case "~": case "<<": case ">>": {
            const nl = luaToNumber(l);
            const nr = luaToNumber(r);
            if (nl === null || nr === null) {
              throw new LuaError("runtime_error", `attempt to perform bitwise op on ${luaType(l)} and ${luaType(r)}`);
            }
            if (node.op === "&") return (nl | 0) & (nr | 0);
            if (node.op === "|") return (nl | 0) | (nr | 0);
            if (node.op === "~") return (nl | 0) ^ (nr | 0);
            if (node.op === "<<") return nr >= 32 ? 0 : nr < 0 ? (nl | 0) >>> (-nr | 0) : (nl | 0) << (nr | 0);
            return nr >= 32 ? 0 : nr < 0 ? (nl | 0) << (-nr | 0) : (nl | 0) >>> (nr | 0);
          }
        }
      }
    }
    throw new LuaError("runtime_error", `unsupported AST node '${node.type}'`);
  }

  function evalValuesForTargets(exprs, count, env) {
    const vals = [];
    for (let i = 0; i < exprs.length; i++) {
      if (i === exprs.length - 1) {
        const multi = evalExprMulti(exprs[i], env);
        for (const v of multi) vals.push(v);
      } else {
        vals.push(evalExpr(exprs[i], env));
      }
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
        for (let i = 0; i < st.names.length; i++) {
          env.vars.set(st.names[i], vals[i] === undefined ? null : vals[i]);
        }
        return null;
      }
      case "localFunc": {
        env.vars.set(st.name, null);
        const fn = { [LUA_FUNC]: true, params: st.params, vararg: st.vararg, body: st.body, env, funcId: funcIdByNode.get(st) ?? -1 };
        env.vars.set(st.name, fn);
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
            if (!isLuaTable(cur)) throw new LuaError("runtime_error", "attempt to index non-table in function def");
            cur = tableGet(cur, st.path[i]);
          }
          if (!isLuaTable(cur)) throw new LuaError("runtime_error", "attempt to assign method/field on non-table");
          tableSet(cur, st.method ? st.method : st.path[st.path.length - 1], fn);
        }
        return null;
      }
      case "assign": {
        // Evaluate target containers/keys and RHS values before mutating.
        const resolved = st.targets.map((t) => {
          if (t.type === "var") return { kind: "var", name: t.name };
          const obj = evalExpr(t.obj, env);
          const key = evalExpr(t.key, env);
          if (!isLuaTable(obj)) throw new LuaError("runtime_error", `attempt to index a ${luaType(obj)} value`);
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
          throw new LuaError("runtime_error", "for loop limits must be numbers");
        }
        if (!Number.isFinite(step) || step === 0) {
          throw new LuaError("runtime_error", "for loop step must be finite and non-zero");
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
      case "break":
        return { type: BREAK_SIGNAL };
      case "return": {
        const values = [];
        for (let i = 0; i < st.exprs.length; i++) {
          if (i === st.exprs.length - 1) {
            for (const v of evalExprMulti(st.exprs[i], env)) values.push(v);
          } else {
            values.push(evalExpr(st.exprs[i], env));
          }
        }
        return { type: RETURN_SIGNAL, values };
      }
    }
    return null;
  }

  function callValue(callee, args) {
    tick(1);
    if (!isLuaFunc(callee)) {
      throw new LuaError("runtime_error", `attempt to call a ${luaType(callee)} value`);
    }
    callDepth += 1;
    if (callDepth > MAX_CALL_DEPTH) {
      callDepth -= 1;
      throw new LuaError("call_depth_exceeded", `call stack exceeded max depth (${MAX_CALL_DEPTH})`);
    }
    try {
      if (callee.native) {
        const res = callee.native(args, { makeTable, makeNative, tableGet, tableSet, checkString, tick, callValue });
        if (Array.isArray(res)) return res;
        return res === undefined ? [] : [res];
      }
      const vars = new Map();
      for (let i = 0; i < callee.params.length; i++) {
        vars.set(callee.params[i], args[i] === undefined ? null : args[i]);
      }
      const varargs = callee.vararg ? args.slice(callee.params.length) : [];
      const scope = { parent: callee.env, vars, varargs };
      const sig = execBlock(callee.body, scope);
      if (sig && sig.type === RETURN_SIGNAL) return sig.values;
      return [];
    } finally {
      callDepth -= 1;
    }
  }

  // Install globals via Map (zero JS prototype exposure) and record deterministic builtin IDs.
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
    for (const [k, v] of def) {
      lib.map.set(k, v);
    }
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
        if (isUnmodifiedBuiltinTable(v)) {
          return ["bitbl", initialTableNameByObj.get(v)];
        }
        return ["tbl", internTable(v)];
      }
      if (isLuaFunc(v)) {
        if (v.native) {
          const bi = idByBuiltin.get(v);
          if (!bi) {
            throw new LuaError("unserializable_state", "cannot snapshot dynamic native iterator/closure");
          }
          return ["bi", bi];
        }
        return ["cls", internClosure(v)];
      }
      throw new LuaError("unserializable_state", "unsupported VM value in snapshot");
    }

    function internTable(t) {
      if (tableIds.has(t)) return tableIds.get(t);
      const id = tables.length;
      tableIds.set(t, id);
      const entries = [];
      tables.push(entries);
      for (const [k, val] of t.map.entries()) {
        entries.push([encodeVal(k), encodeVal(val)]);
      }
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
      for (const [k, val] of e.vars.entries()) {
        rec.vars.push([k, encodeVal(val)]);
      }
      if (e.varargs && e.varargs.length > 0) {
        for (const va of e.varargs) rec.varargs.push(encodeVal(va));
      }
      return id;
    }

    function internClosure(fn) {
      if (closureIds.has(fn)) return closureIds.get(fn);
      if (!Number.isInteger(fn.funcId) || fn.funcId < 0 || fn.funcId >= funcList.length) {
        throw new LuaError("unserializable_state", "closure missing valid AST funcId");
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

    return {
      globals: encodedGlobals,
      deletedGlobals,
      tables,
      envs,
      closures,
    };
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

    // Pre-allocate pools so cyclic references resolve deterministically.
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
        if (!builtinTableCache.has(arg)) {
          builtinTableCache.set(arg, buildFreshBuiltinTable(arg));
        }
        return { ok: true, value: builtinTableCache.get(arg) };
      }
      return { ok: false, reason: `unknown value tag '${tag}'` };
    }

    // Validate & build closures first (so decodeVal("cls") yields populated objects).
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

    // Validate env parent pointers & reject parent cycles.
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

    // Populate envs.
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

    // Populate tables & count entries.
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

    // Validate deletedGlobals.
    const deletedSet = new Set();
    for (const name of deletedGlobals) {
      if (typeof name !== "string" || !initialGlobals.has(name)) {
        return { ok: false, code: "invalid_payload", reason: `invalid deleted global '${String(name)}'` };
      }
      deletedSet.add(name);
    }

    // Build next globalEnv atomically with fresh copies of unmodified builtin tables.
    const nextGlobalEnv = new Map();
    for (const [name, initVal] of initialGlobals.entries()) {
      if (deletedSet.has(name)) continue;
      if (initialTableDefs.has(name)) {
        if (!builtinTableCache.has(name)) {
          builtinTableCache.set(name, buildFreshBuiltinTable(name));
        }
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

    // Commit atomically.
    globalEnv.clear();
    for (const [k, v] of nextGlobalEnv.entries()) globalEnv.set(k, v);
    totalTableEntries = nextTotalEntries;
    // Update initialTableNameByObj so fresh builtin tables are recognized on subsequent snapshots.
    for (const [name, tbl] of builtinTableCache.entries()) {
      initialGlobals.set(name, tbl);
      initialTableNameByObj.set(tbl, name);
    }
    return { ok: true };
  }

  return {
    resetFuel(limit = maxFuel) {
      fuelUsed = 0;
      fuelLimit = limit;
    },
    getFuelUsed: () => fuelUsed,
    runBlock(astNode) {
      execBlock(astNode, null);
    },
    callGlobal(name, args = []) {
      const fn = globalEnv.get(name);
      if (!isLuaFunc(fn)) return false;
      callValue(fn, args);
      return true;
    },
    hasGlobalFunc(name) {
      return isLuaFunc(globalEnv.get(name));
    },
    serializeState,
    restoreState,
  };
}

function makeStandardLuaLibs(rngNext, rngSeed) {
  function safeFormat(args) {
    const fmt = luaToString(args[0] ?? "");
    let idx = 1;
    let out = "";
    for (let i = 0; i < fmt.length; i++) {
      if (fmt[i] !== "%") {
        out += fmt[i];
        if (out.length > MAX_STRING_BYTES) throw new LuaError("memory_limit_exceeded", "formatted string too large");
        continue;
      }
      i += 1;
      if (fmt[i] === "%") { out += "%"; continue; }
      let spec = "";
      while (i < fmt.length && /[-+ #0-9.]/.test(fmt[i])) spec += fmt[i++];
      const ch = fmt[i] || "";
      const val = args[idx++];
      if (ch === "d" || ch === "i") {
        const n = Math.trunc(luaToNumber(val) ?? 0);
        const padMatch = spec.match(/^0(\d+)$/);
        if (padMatch) {
          const width = Number(padMatch[1]);
          if (!Number.isFinite(width) || width > MAX_STRING_BYTES) {
            throw new LuaError("memory_limit_exceeded", "formatted string too large");
          }
          out += String(n).padStart(width, "0");
        } else {
          out += String(n);
        }
      } else if (ch === "u") {
        out += String((luaToNumber(val) ?? 0) >>> 0);
      } else if (ch === "x" || ch === "X") {
        let s = ((luaToNumber(val) ?? 0) >>> 0).toString(16);
        const padMatch = spec.match(/^0(\d+)$/);
        if (padMatch) {
          const width = Number(padMatch[1]);
          if (!Number.isFinite(width) || width > MAX_STRING_BYTES) {
            throw new LuaError("memory_limit_exceeded", "formatted string too large");
          }
          s = s.padStart(width, "0");
        }
        out += ch === "X" ? s.toUpperCase() : s;
      } else if (ch === "f") {
        const precMatch = spec.match(/\.(\d+)/);
        out += (luaToNumber(val) ?? 0).toFixed(precMatch ? Math.min(12, Number(precMatch[1])) : 6);
      } else if (ch === "s") {
        out += luaToString(val ?? null);
      } else {
        out += "%" + spec + ch;
      }
      if (out.length > MAX_STRING_BYTES) throw new LuaError("memory_limit_exceeded", "formatted string too large");
    }
    return out;
  }

  return {
    type: ([v]) => luaType(v),
    tostring: ([v]) => luaToString(v),
    tonumber: ([v, base]) => {
      if (base !== undefined && base !== null && typeof v === "string") {
        const b = Math.trunc(luaToNumber(base) ?? 10);
        const parsed = parseInt(v.trim(), b);
        return Number.isNaN(parsed) ? null : parsed;
      }
      return luaToNumber(v);
    },
    assert: (args) => {
      if (!luaTruthy(args[0])) {
        throw new LuaError("runtime_error", luaToString(args[1] ?? "assertion failed"));
      }
      return args;
    },
    select: (args) => {
      const idx = args[0];
      if (idx === "#") return Math.max(0, args.length - 1);
      const n = Math.trunc(luaToNumber(idx) ?? 0);
      if (n < 0) return args.slice(Math.max(1, args.length + n));
      return args.slice(Math.max(1, n));
    },
    pairs: ([t], helpers) => {
      if (!isLuaTable(t)) throw new LuaError("runtime_error", "pairs() expects a table");
      const keys = [...t.map.keys()];
      let pos = 0;
      const iter = helpers.makeNative(() => {
        if (pos >= keys.length) return [null];
        const k = keys[pos++];
        return [k, helpers.tableGet(t, k)];
      });
      return [iter, t, null];
    },
    ipairs: ([t], helpers) => {
      if (!isLuaTable(t)) throw new LuaError("runtime_error", "ipairs() expects a table");
      const iter = helpers.makeNative(([, prev]) => {
        const nextIdx = (prev === null || prev === undefined ? 0 : prev) + 1;
        if (!t.map.has(nextIdx)) return [null];
        return [nextIdx, t.map.get(nextIdx)];
      });
      return [iter, t, 0];
    },
    next: ([t, k], helpers) => {
      if (!isLuaTable(t)) throw new LuaError("runtime_error", "next() expects a table");
      const keys = [...t.map.keys()];
      if (keys.length === 0) return [null];
      if (k === null || k === undefined) return [keys[0], helpers.tableGet(t, keys[0])];
      const idx = keys.indexOf(normKey(k));
      if (idx < 0 || idx + 1 >= keys.length) return [null];
      return [keys[idx + 1], helpers.tableGet(t, keys[idx + 1])];
    },
    math: {
      pi: Math.PI,
      huge: Infinity,
      abs: ([x]) => Math.abs(luaToNumber(x) ?? 0),
      floor: ([x]) => Math.floor(luaToNumber(x) ?? 0),
      ceil: ([x]) => Math.ceil(luaToNumber(x) ?? 0),
      sqrt: ([x]) => Math.sqrt(luaToNumber(x) ?? 0),
      sin: ([x]) => Math.sin(luaToNumber(x) ?? 0),
      cos: ([x]) => Math.cos(luaToNumber(x) ?? 0),
      tan: ([x]) => Math.tan(luaToNumber(x) ?? 0),
      atan: ([x, y]) => (y !== undefined && y !== null ? Math.atan2(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0) : Math.atan(luaToNumber(x) ?? 0)),
      atan2: ([y, x]) => Math.atan2(luaToNumber(y) ?? 0, luaToNumber(x) ?? 0),
      exp: ([x]) => Math.exp(luaToNumber(x) ?? 0),
      log: ([x]) => Math.log(luaToNumber(x) ?? 0),
      deg: ([x]) => ((luaToNumber(x) ?? 0) * 180) / Math.PI,
      rad: ([x]) => ((luaToNumber(x) ?? 0) * Math.PI) / 180,
      fmod: ([x, y]) => (luaToNumber(x) ?? 0) % (luaToNumber(y) ?? 1),
      min: (args) => Math.min(...args.map((a) => luaToNumber(a) ?? NaN)),
      max: (args) => Math.max(...args.map((a) => luaToNumber(a) ?? NaN)),
      tointeger: ([x]) => {
        const n = luaToNumber(x);
        return n !== null && Number.isInteger(n) ? n : null;
      },
      random: ([m, n]) => {
        const r = rngNext();
        if (m === undefined || m === null) return r;
        const a = Math.trunc(luaToNumber(m) ?? 1);
        if (n === undefined || n === null) return Math.floor(r * a) + 1;
        const b = Math.trunc(luaToNumber(n) ?? a);
        return Math.floor(r * (b - a + 1)) + a;
      },
      randomseed: ([s]) => {
        rngSeed((luaToNumber(s) ?? 1) | 0);
        return null;
      },
    },
    table: {
      insert: (args, helpers) => {
        const [t] = args;
        if (!isLuaTable(t)) throw new LuaError("runtime_error", "table.insert expects a table");
        const len = luaTableLen(t);
        if (args.length === 2) {
          helpers.tableSet(t, len + 1, args[1]);
        } else {
          const rawIdx = luaToNumber(args[1]);
          if (rawIdx === null || !Number.isFinite(rawIdx)) {
            throw new LuaError("runtime_error", "table.insert position out of bounds");
          }
          const idx = Math.trunc(rawIdx);
          if (idx < 1 || idx > len + 1) {
            throw new LuaError("runtime_error", "table.insert position out of bounds");
          }
          for (let i = len; i >= idx; i--) {
            helpers.tick(1);
            helpers.tableSet(t, i + 1, helpers.tableGet(t, i));
          }
          helpers.tableSet(t, idx, args[2]);
        }
        return null;
      },
      remove: ([t, pos], helpers) => {
        if (!isLuaTable(t)) throw new LuaError("runtime_error", "table.remove expects a table");
        const len = luaTableLen(t);
        if (len === 0) return null;
        let idx = len;
        if (pos !== undefined && pos !== null) {
          const rawIdx = luaToNumber(pos);
          if (rawIdx === null || !Number.isFinite(rawIdx)) return null;
          idx = Math.trunc(rawIdx);
        }
        if (idx < 1 || idx > len) return null;
        const removed = helpers.tableGet(t, idx);
        for (let i = idx; i < len; i++) {
          helpers.tick(1);
          helpers.tableSet(t, i, helpers.tableGet(t, i + 1));
        }
        helpers.tableSet(t, len, null);
        return removed;
      },
      concat: ([t, sep = "", i = 1, j], helpers) => {
        if (!isLuaTable(t)) throw new LuaError("runtime_error", "table.concat expects a table");
        const rawStart = luaToNumber(i) ?? 1;
        const rawEnd = j === undefined || j === null ? luaTableLen(t) : (luaToNumber(j) ?? 0);
        if (!Number.isFinite(rawStart) || !Number.isFinite(rawEnd)) {
          throw new LuaError("runtime_error", "table.concat range must be finite");
        }
        const start = Math.trunc(rawStart);
        const end = Math.trunc(rawEnd);
        if (start > end) return "";
        if (end - start > MAX_TABLE_ENTRIES) {
          throw new LuaError("memory_limit_exceeded", "table.concat range exceeds max table entries");
        }
        const parts = [];
        let total = 0;
        const sepStr = luaToString(sep);
        for (let k = start; k <= end; k++) {
          helpers.tick(1);
          const s = luaToString(helpers.tableGet(t, k));
          total += s.length + sepStr.length;
          if (total > MAX_STRING_BYTES) throw new LuaError("memory_limit_exceeded", "table.concat exceeds max string limit");
          parts.push(s);
        }
        return parts.join(sepStr);
      },
      sort: ([t, cmp], helpers) => {
        if (!isLuaTable(t)) throw new LuaError("runtime_error", "table.sort expects a table");
        const len = luaTableLen(t);
        const items = [];
        for (let i = 1; i <= len; i++) items.push(helpers.tableGet(t, i));
        items.sort((a, b) => {
          helpers.tick(1);
          if (isLuaFunc(cmp)) {
            if (luaTruthy(helpers.callValue(cmp, [a, b])[0])) return -1;
            if (luaTruthy(helpers.callValue(cmp, [b, a])[0])) return 1;
            return 0;
          }
          return a < b ? -1 : a > b ? 1 : 0;
        });
        for (let i = 0; i < len; i++) helpers.tableSet(t, i + 1, items[i]);
        return null;
      },
    },
    string: {
      len: ([s]) => luaToString(s).length,
      upper: ([s]) => luaToString(s).toUpperCase(),
      lower: ([s]) => luaToString(s).toLowerCase(),
      sub: ([s, i, j]) => {
        const str = luaToString(s);
        const n = str.length;
        let start = Math.trunc(luaToNumber(i) ?? 1);
        let end = j === undefined || j === null ? n : Math.trunc(luaToNumber(j) ?? n);
        if (start < 0) start = n + start + 1;
        if (end < 0) end = n + end + 1;
        if (start < 1) start = 1;
        if (end > n) end = n;
        if (start > end) return "";
        return str.slice(start - 1, end);
      },
      rep: ([s, count, sep = ""], helpers) => {
        const str = luaToString(s);
        const rawCount = luaToNumber(count) ?? 0;
        if (!Number.isFinite(rawCount)) {
          throw new LuaError("memory_limit_exceeded", "string.rep count must be finite");
        }
        const n = Math.trunc(rawCount);
        const sepStr = luaToString(sep);
        if (n <= 0 || (str.length === 0 && sepStr.length === 0)) return "";
        const est = n * str.length + (n - 1) * sepStr.length;
        if (!Number.isFinite(est) || est > MAX_STRING_BYTES) {
          throw new LuaError("memory_limit_exceeded", "string.rep exceeds max byte limit");
        }
        return helpers.checkString(Array(n).fill(str).join(sepStr));
      },
      byte: ([s, i = 1, j]) => {
        const str = luaToString(s);
        const start = Math.max(1, Math.trunc(luaToNumber(i) ?? 1));
        const end = j === undefined || j === null ? start : Math.min(str.length, Math.trunc(luaToNumber(j) ?? start));
        const out = [];
        for (let k = start; k <= end; k++) {
          if (k >= 1 && k <= str.length) out.push(str.charCodeAt(k - 1));
        }
        return out;
      },
      char: (args, helpers) => helpers.checkString(args.map((a) => String.fromCharCode(Math.trunc(luaToNumber(a) ?? 0) & 0xff)).join("")),
      find: ([s, pat, init = 1]) => {
        const str = luaToString(s);
        const needle = luaToString(pat);
        const from = Math.max(0, Math.trunc(luaToNumber(init) ?? 1) - 1);
        const idx = str.indexOf(needle, from);
        if (idx < 0) return [null];
        return [idx + 1, idx + needle.length];
      },
      format: safeFormat,
    },
  };
}

// ---------- Adapter ----------

export function createTic80Adapter(systemDescriptor = TIC80_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "tic80", "TIC-80");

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

  function makeState(cart, preservePmem = null, ast = null) {
    const pmem = new Int32Array(PMEM_SLOTS);
    if (preservePmem) pmem.set(preservePmem);
    const fb = new Uint8Array(FB_PIXELS);
    const prevFb = new Uint8Array(FB_PIXELS);
    const ram = new Uint8Array(RAM_BYTES);
    const tiles = new Uint8Array(cart.tiles);
    const sprites = new Uint8Array(cart.sprites);
    const map = new Uint8Array(cart.map);
    const flags = new Uint8Array(cart.flags);
    const palette = new Uint8Array(cart.palette);
    const sfx = new Uint8Array(cart.sfx);
    const buttons = new Uint32Array(1);
    const prevButtons = new Uint32Array(1);
    const keys = new Uint8Array(128);
    const prevKeys = new Uint8Array(128);
    const clipRect = { x: 0, y: 0, w: WIDTH, h: HEIGHT };
    const audioEvents = [];
    const traceEntries = [];
    let rng = (0x12345678 ^ parseInt(cart.digest.slice(0, 8), 16)) >>> 0;
    let frameCount = 0;
    let halted = false;
    let pendingReset = false;

    const rngNext = () => {
      rng = (rng + 0x6d2b79f5) >>> 0;
      let t = Math.imul(rng ^ (rng >>> 15), 1 | rng);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const rngSeed = (seed) => {
      rng = (seed >>> 0) || 0x12345678;
    };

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

    function putPix(x, y, col) {
      if (!Number.isFinite(x) || !Number.isFinite(y)) return;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      if (!(ix >= clipRect.x && iy >= clipRect.y && ix < clipRect.x + clipRect.w && iy < clipRect.y + clipRect.h)) return;
      if (!(ix >= 0 && iy >= 0 && ix < WIDTH && iy < HEIGHT)) return;
      fb[iy * WIDTH + ix] = col & 0x0f;
    }

    function getPix(x, y) {
      if (!Number.isFinite(x) || !Number.isFinite(y)) return 0;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      if (!(ix >= 0 && iy >= 0 && ix < WIDTH && iy < HEIGHT)) return 0;
      return fb[iy * WIDTH + ix];
    }

    function drawHLine(x0, x1, y, col) {
      if (!Number.isFinite(x0) || !Number.isFinite(x1) || !Number.isFinite(y)) return;
      const b = getClipBounds();
      if (!b) return;
      const iy = Math.floor(y);
      if (iy < b.minY || iy > b.maxY) return;
      const sx = Math.max(b.minX, Math.floor(Math.min(x0, x1)));
      const ex = Math.min(b.maxX, Math.floor(Math.max(x0, x1)));
      const c = col & 0x0f;
      const rowOff = iy * WIDTH;
      for (let x = sx; x <= ex; x++) fb[rowOff + x] = c;
    }

    function drawLine(x0, y0, x1, y1, col) {
      if (!Number.isFinite(x0) || !Number.isFinite(y0) || !Number.isFinite(x1) || !Number.isFinite(y1)) return;
      const b = getClipBounds();
      if (!b) return;
      let ix0 = Math.floor(x0);
      let iy0 = Math.floor(y0);
      let ix1 = Math.floor(x1);
      let iy1 = Math.floor(y1);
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
        putPix(ix0, iy0, col);
        if (ix0 === ix1 && iy0 === iy1) break;
        const e2 = 2 * err;
        if (e2 >= dy) { err += dy; ix0 += sx; }
        if (e2 <= dx) { err += dx; iy0 += sy; }
      }
    }

    function drawRect(x, y, w, h, col) {
      if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h)) return;
      const b = getClipBounds();
      if (!b) return;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      const iw = Math.floor(w);
      const ih = Math.floor(h);
      if (iw <= 0 || ih <= 0) return;
      const sx = Math.max(b.minX, ix);
      const ex = Math.min(b.maxX, ix + iw - 1);
      const sy = Math.max(b.minY, iy);
      const ey = Math.min(b.maxY, iy + ih - 1);
      const c = col & 0x0f;
      for (let py = sy; py <= ey; py++) {
        const rowOff = py * WIDTH;
        for (let px = sx; px <= ex; px++) fb[rowOff + px] = c;
      }
    }

    function drawRectB(x, y, w, h, col) {
      if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h)) return;
      const b = getClipBounds();
      if (!b) return;
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      const iw = Math.floor(w);
      const ih = Math.floor(h);
      if (iw <= 0 || ih <= 0) return;
      const rx = ix + iw - 1;
      const by = iy + ih - 1;
      drawHLine(ix, rx, iy, col);
      drawHLine(ix, rx, by, col);
      const sy = Math.max(b.minY, iy);
      const ey = Math.min(b.maxY, by);
      const drawLeft = ix >= b.minX && ix <= b.maxX;
      const drawRight = rx >= b.minX && rx <= b.maxX;
      for (let py = sy; py <= ey; py++) {
        if (drawLeft) putPix(ix, py, col);
        if (drawRight) putPix(rx, py, col);
      }
    }

    function drawCirc(cx, cy, r, col, filled) {
      if (!Number.isFinite(cx) || !Number.isFinite(cy) || !Number.isFinite(r)) return;
      const b = getClipBounds();
      if (!b) return;
      const icx = Math.floor(cx);
      const icy = Math.floor(cy);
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
            drawHLine(icx - dx, icx + dx, py, col);
          } else {
            putPix(Math.round(icx - dx), py, col);
            putPix(Math.round(icx + dx), py, col);
          }
        }
        if (!filled) {
          for (let px = b.minX; px <= b.maxX; px++) {
            const dx = px - icx;
            const rem = r2 - dx * dx;
            if (rem < 0) continue;
            const dy = Math.sqrt(rem);
            putPix(px, Math.round(icy - dy), col);
            putPix(px, Math.round(icy + dy), col);
          }
        }
        return;
      }
      let x = ir;
      let y = 0;
      let err = 1 - ir;
      while (x >= y) {
        if (filled) {
          drawHLine(icx - x, icx + x, icy + y, col);
          drawHLine(icx - x, icx + x, icy - y, col);
          drawHLine(icx - y, icx + y, icy + x, col);
          drawHLine(icx - y, icx + y, icy - x, col);
        } else {
          putPix(icx + x, icy + y, col); putPix(icx + y, icy + x, col);
          putPix(icx - y, icy + x, col); putPix(icx - x, icy + y, col);
          putPix(icx - x, icy - y, col); putPix(icx - y, icy - x, col);
          putPix(icx + y, icy - x, col); putPix(icx + x, icy - y, col);
        }
        y += 1;
        if (err < 0) err += 2 * y + 1;
        else {
          x -= 1;
          err += 2 * (y - x) + 1;
        }
      }
    }

    function drawTri(x1, y1, x2, y2, x3, y3, col) {
      if (
        !Number.isFinite(x1) || !Number.isFinite(y1) ||
        !Number.isFinite(x2) || !Number.isFinite(y2) ||
        !Number.isFinite(x3) || !Number.isFinite(y3)
      ) return;
      const b = getClipBounds();
      if (!b) return;
      const pts = [
        [Math.floor(x1), Math.floor(y1)],
        [Math.floor(x2), Math.floor(y2)],
        [Math.floor(x3), Math.floor(y3)],
      ].sort((a, bPt) => a[1] - bPt[1]);
      const [[ax, ay], [bx, by], [cx, cy]] = pts;
      if (cy < b.minY || ay > b.maxY) return;
      const totalH = cy - ay;
      if (totalH === 0) {
        drawHLine(Math.min(ax, bx, cx), Math.max(ax, bx, cx), ay, col);
        return;
      }
      const startY = Math.max(ay, b.minY);
      const endY = Math.min(cy, b.maxY);
      for (let y = startY; y <= endY; y++) {
        const secondHalf = y > by || by === ay;
        const segH = secondHalf ? cy - by : by - ay;
        const alpha = (y - ay) / totalH;
        const beta = segH === 0 ? 0 : (y - (secondHalf ? by : ay)) / segH;
        const lx = ax + (cx - ax) * alpha;
        const rx = secondHalf ? bx + (cx - bx) * beta : ax + (bx - ax) * beta;
        drawHLine(lx, rx, y, col);
      }
    }

    function getTilePixel(id, px, py) {
      const idx = id & 0x1ff;
      const bank = idx < 256 ? tiles : sprites;
      const localId = idx & 0xff;
      const byteOff = localId * 32 + (py & 7) * 4 + ((px & 7) >> 1);
      const b = bank[byteOff] || 0;
      return (px & 1) === 0 ? (b & 0x0f) : ((b >> 4) & 0x0f);
    }

    function drawSpr(id, x, y, colorkey = -1, scale = 1, flip = 0, rotate = 0, w = 1, h = 1, tick = null) {
      if (
        !Number.isFinite(id) || !Number.isFinite(x) || !Number.isFinite(y) ||
        !Number.isFinite(colorkey) || !Number.isFinite(scale) ||
        !Number.isFinite(flip) || !Number.isFinite(rotate) ||
        !Number.isFinite(w) || !Number.isFinite(h)
      ) return;
      const b = getClipBounds();
      if (!b) return;
      const s = Math.max(1, Math.min(8, Math.floor(scale)));
      const tw = Math.max(1, Math.min(32, Math.floor(w)));
      const th = Math.max(1, Math.min(32, Math.floor(h)));
      const baseId = Math.floor(id);
      const ix = Math.floor(x);
      const iy = Math.floor(y);
      const ck = Math.floor(colorkey);
      const rot = Math.trunc(rotate) & 3;
      const flp = Math.trunc(flip) & 3;
      const fullW = tw * 8;
      const fullH = th * 8;
      const outW = (rot === 1 || rot === 3) ? fullH : fullW;
      const outH = (rot === 1 || rot === 3) ? fullW : fullH;
      const destMinX = Math.max(b.minX, ix);
      const destMaxX = Math.min(b.maxX, ix + outW * s - 1);
      const destMinY = Math.max(b.minY, iy);
      const destMaxY = Math.min(b.maxY, iy + outH * s - 1);
      if (destMinX > destMaxX || destMinY > destMaxY) return;
      const spanW = destMaxX - destMinX + 1;

      for (let screenY = destMinY; screenY <= destMaxY; screenY++) {
        if (tick) tick(spanW);
        const ry = Math.floor((screenY - iy) / s);
        const rowOff = screenY * WIDTH;
        for (let screenX = destMinX; screenX <= destMaxX; screenX++) {
          const rx = Math.floor((screenX - ix) / s);
          let fx = rx;
          let fy = ry;
          if (rot === 1) { fx = ry; fy = fullH - 1 - rx; }
          else if (rot === 2) { fx = fullW - 1 - rx; fy = fullH - 1 - ry; }
          else if (rot === 3) { fx = fullW - 1 - ry; fy = rx; }
          if (flp & 1) fx = fullW - 1 - fx;
          if (flp & 2) fy = fullH - 1 - fy;
          const tx = fx >> 3;
          const ty = fy >> 3;
          const tileId = baseId + ty * 16 + tx;
          const col = getTilePixel(tileId, fx & 7, fy & 7);
          if (col === ck) continue;
          fb[rowOff + screenX] = col & 0x0f;
        }
      }
    }

    function drawText(text, x = 0, y = 0, color = 12, fixed = false, scale = 1) {
      const str = luaToString(text);
      const s = Math.max(1, Math.min(8, Math.floor(scale)));
      let cx = Math.floor(x);
      const startX = cx;
      let cy = Math.floor(y);
      const advance = (fixed ? 6 : 6) * s;
      for (let i = 0; i < str.length; i++) {
        const ch = str[i];
        if (ch === "\n") {
          cx = startX;
          cy += 8 * s;
          continue;
        }
        let code = ch.charCodeAt(0);
        if (code >= 0x61 && code <= 0x7a) code -= 0x20; // uppercase fallback for compact 5x7 font
        const glyph = FONT_5X7[code] || FONT_5X7[0x3f];
        for (let row = 0; row < 7; row++) {
          const bits = glyph[row];
          for (let col = 0; col < 5; col++) {
            if (bits & (1 << (4 - col))) {
              for (let sy = 0; sy < s; sy++) {
                for (let sx = 0; sx < s; sx++) {
                  putPix(cx + col * s + sx, cy + row * s + sy, color);
                }
              }
            }
          }
        }
        cx += advance;
      }
      return cx - startX;
    }

    const ticGlobals = {
      ...makeStandardLuaLibs(rngNext, rngSeed),
      cls: ([col = 0]) => { fb.fill((luaToNumber(col) ?? 0) & 0x0f); return null; },
      pix: ([x, y, col]) => {
        if (col === undefined || col === null) return getPix(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0);
        putPix(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(col) ?? 0);
        return null;
      },
      rect: ([x, y, w, h, col]) => {
        drawRect(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(w) ?? 0, luaToNumber(h) ?? 0, luaToNumber(col) ?? 0);
        return null;
      },
      rectb: ([x, y, w, h, col]) => {
        drawRectB(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(w) ?? 0, luaToNumber(h) ?? 0, luaToNumber(col) ?? 0);
        return null;
      },
      line: ([x0, y0, x1, y1, col]) => {
        drawLine(luaToNumber(x0) ?? 0, luaToNumber(y0) ?? 0, luaToNumber(x1) ?? 0, luaToNumber(y1) ?? 0, luaToNumber(col) ?? 0);
        return null;
      },
      circ: ([x, y, r, col]) => {
        drawCirc(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(r) ?? 0, luaToNumber(col) ?? 0, true);
        return null;
      },
      circb: ([x, y, r, col]) => {
        drawCirc(luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(r) ?? 0, luaToNumber(col) ?? 0, false);
        return null;
      },
      tri: ([x1, y1, x2, y2, x3, y3, col]) => {
        drawTri(luaToNumber(x1) ?? 0, luaToNumber(y1) ?? 0, luaToNumber(x2) ?? 0, luaToNumber(y2) ?? 0, luaToNumber(x3) ?? 0, luaToNumber(y3) ?? 0, luaToNumber(col) ?? 0);
        return null;
      },
      trib: ([x1, y1, x2, y2, x3, y3, col]) => {
        const c = luaToNumber(col) ?? 0;
        drawLine(luaToNumber(x1) ?? 0, luaToNumber(y1) ?? 0, luaToNumber(x2) ?? 0, luaToNumber(y2) ?? 0, c);
        drawLine(luaToNumber(x2) ?? 0, luaToNumber(y2) ?? 0, luaToNumber(x3) ?? 0, luaToNumber(y3) ?? 0, c);
        drawLine(luaToNumber(x3) ?? 0, luaToNumber(y3) ?? 0, luaToNumber(x1) ?? 0, luaToNumber(y1) ?? 0, c);
        return null;
      },
      spr: ([id, x, y, ck = -1, scale = 1, flip = 0, rot = 0, w = 1, h = 1], helpers) => {
        drawSpr(luaToNumber(id) ?? 0, luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(ck) ?? -1, luaToNumber(scale) ?? 1, luaToNumber(flip) ?? 0, luaToNumber(rot) ?? 0, luaToNumber(w) ?? 1, luaToNumber(h) ?? 1, helpers.tick);
        return null;
      },
      map: ([mx = 0, my = 0, mw = 30, mh = 17, sx = 0, sy = 0, ck = -1, scale = 1], helpers) => {
        const b = getClipBounds();
        if (!b) return null;
        const rMx = luaToNumber(mx) ?? 0;
        const rMy = luaToNumber(my) ?? 0;
        const rMw = luaToNumber(mw) ?? 30;
        const rMh = luaToNumber(mh) ?? 17;
        const rSx = luaToNumber(sx) ?? 0;
        const rSy = luaToNumber(sy) ?? 0;
        const rCk = luaToNumber(ck) ?? -1;
        const rScale = luaToNumber(scale) ?? 1;
        if (
          !Number.isFinite(rMx) || !Number.isFinite(rMy) ||
          !Number.isFinite(rMw) || !Number.isFinite(rMh) ||
          !Number.isFinite(rSx) || !Number.isFinite(rSy) ||
          !Number.isFinite(rCk) || !Number.isFinite(rScale)
        ) return null;
        const s = Math.max(1, Math.min(8, Math.floor(rScale)));
        const ix = Math.floor(rMx);
        const iy = Math.floor(rMy);
        const iw = Math.min(MAP_WIDTH, Math.max(0, Math.floor(rMw)));
        const ih = Math.min(MAP_HEIGHT, Math.max(0, Math.floor(rMh)));
        const ox = Math.floor(rSx);
        const oy = Math.floor(rSy);
        const colorkey = Math.floor(rCk);
        const tilePx = 8 * s;
        const colStart = Math.max(0, -ix, Math.floor((b.minX - ox) / tilePx));
        const colEnd = Math.min(iw - 1, MAP_WIDTH - 1 - ix, Math.floor((b.maxX - ox) / tilePx));
        const rowStart = Math.max(0, -iy, Math.floor((b.minY - oy) / tilePx));
        const rowEnd = Math.min(ih - 1, MAP_HEIGHT - 1 - iy, Math.floor((b.maxY - oy) / tilePx));
        if (colStart > colEnd || rowStart > rowEnd) return null;
        for (let row = rowStart; row <= rowEnd; row++) {
          const ry = iy + row;
          for (let col = colStart; col <= colEnd; col++) {
            helpers.tick(1);
            const rx = ix + col;
            const tileId = map[ry * MAP_WIDTH + rx];
            if (tileId === 0 && colorkey === 0) continue;
            drawSpr(tileId, ox + col * tilePx, oy + row * tilePx, colorkey, s, 0, 0, 1, 1, helpers.tick);
          }
        }
        return null;
      },
      mget: ([x, y]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0);
        const iy = Math.floor(luaToNumber(y) ?? 0);
        if (ix < 0 || iy < 0 || ix >= MAP_WIDTH || iy >= MAP_HEIGHT) return 0;
        return map[iy * MAP_WIDTH + ix];
      },
      mset: ([x, y, id]) => {
        const ix = Math.floor(luaToNumber(x) ?? 0);
        const iy = Math.floor(luaToNumber(y) ?? 0);
        if (ix < 0 || iy < 0 || ix >= MAP_WIDTH || iy >= MAP_HEIGHT) return null;
        map[iy * MAP_WIDTH + ix] = (luaToNumber(id) ?? 0) & 0xff;
        return null;
      },
      fget: ([spriteId, flag]) => {
        const id = Math.floor(luaToNumber(spriteId) ?? 0);
        const fl = Math.floor(luaToNumber(flag) ?? 0);
        if (id < 0 || id >= FLAGS_BYTES || fl < 0 || fl > 7) return false;
        return (flags[id] & (1 << fl)) !== 0;
      },
      fset: ([spriteId, flag, val]) => {
        const id = Math.floor(luaToNumber(spriteId) ?? 0);
        const fl = Math.floor(luaToNumber(flag) ?? 0);
        if (id < 0 || id >= FLAGS_BYTES || fl < 0 || fl > 7) return null;
        if (luaTruthy(val)) flags[id] |= (1 << fl);
        else flags[id] &= ~(1 << fl);
        return null;
      },
      print: ([text, x = 0, y = 0, color = 12, fixed = false, scale = 1]) =>
        drawText(text, luaToNumber(x) ?? 0, luaToNumber(y) ?? 0, luaToNumber(color) ?? 12, luaTruthy(fixed), luaToNumber(scale) ?? 1),
      btn: ([id = 0]) => {
        const b = Math.floor(luaToNumber(id) ?? 0);
        if (b < 0 || b >= 32) return false;
        return (buttons[0] & (1 << b)) !== 0;
      },
      btnp: ([id = 0]) => {
        const b = Math.floor(luaToNumber(id) ?? 0);
        if (b < 0 || b >= 32) return false;
        return (buttons[0] & (1 << b)) !== 0 && (prevButtons[0] & (1 << b)) === 0;
      },
      key: ([code = 0]) => {
        const c = Math.floor(luaToNumber(code) ?? 0);
        return c >= 0 && c < keys.length ? keys[c] !== 0 : false;
      },
      keyp: ([code = 0]) => {
        const c = Math.floor(luaToNumber(code) ?? 0);
        return c >= 0 && c < keys.length ? keys[c] !== 0 && prevKeys[c] === 0 : false;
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
      time: () => frameCount * (1000 / 60),
      tstamp: () => Math.floor(frameCount / 60),
      pmem: ([index, val]) => {
        const idx = Math.floor(luaToNumber(index) ?? 0);
        if (!(idx >= 0 && idx < PMEM_SLOTS)) return 0;
        const prev = pmem[idx];
        if (val !== undefined && val !== null) {
          pmem[idx] = Math.trunc(luaToNumber(val) ?? 0) | 0;
        }
        return prev;
      },
      peek: ([addr]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        return a >= 0 && a < RAM_BYTES ? ram[a] : 0;
      },
      poke: ([addr, val]) => {
        const a = Math.floor(luaToNumber(addr) ?? 0);
        if (a >= 0 && a < RAM_BYTES) ram[a] = Math.trunc(luaToNumber(val) ?? 0) & 0xff;
        return null;
      },
      peek4: ([addr4]) => {
        const a = Math.floor(luaToNumber(addr4) ?? 0);
        const byteAddr = a >> 1;
        if (byteAddr < 0 || byteAddr >= RAM_BYTES) return 0;
        return (a & 1) === 0 ? ram[byteAddr] & 0x0f : (ram[byteAddr] >> 4) & 0x0f;
      },
      poke4: ([addr4, val]) => {
        const a = Math.floor(luaToNumber(addr4) ?? 0);
        const byteAddr = a >> 1;
        if (byteAddr < 0 || byteAddr >= RAM_BYTES) return null;
        const nib = Math.trunc(luaToNumber(val) ?? 0) & 0x0f;
        ram[byteAddr] = (a & 1) === 0 ? (ram[byteAddr] & 0xf0) | nib : (ram[byteAddr] & 0x0f) | (nib << 4);
        return null;
      },
      memcpy: ([dst, src, len]) => {
        const d = Math.floor(luaToNumber(dst) ?? 0);
        const s = Math.floor(luaToNumber(src) ?? 0);
        const n = Math.max(0, Math.min(RAM_BYTES, Math.floor(luaToNumber(len) ?? 0)));
        if (s >= 0 && d >= 0 && s + n <= RAM_BYTES && d + n <= RAM_BYTES) {
          ram.copyWithin(d, s, s + n);
        }
        return null;
      },
      memset: ([dst, val, len]) => {
        const d = Math.floor(luaToNumber(dst) ?? 0);
        const v = Math.trunc(luaToNumber(val) ?? 0) & 0xff;
        const n = Math.max(0, Math.min(RAM_BYTES, Math.floor(luaToNumber(len) ?? 0)));
        if (d >= 0 && d + n <= RAM_BYTES) ram.fill(v, d, d + n);
        return null;
      },
      sync: ([mask = 0]) => {
        const m = Math.floor(luaToNumber(mask) ?? 0);
        if (m === 0 || (m & 1)) tiles.set(cart.tiles);
        if (m === 0 || (m & 2)) sprites.set(cart.sprites);
        if (m === 0 || (m & 4)) map.set(cart.map);
        if (m === 0 || (m & 16)) palette.set(cart.palette);
        if (m === 0 || (m & 32)) flags.set(cart.flags);
        return null;
      },
      sfx: ([id = -1, note = -1, duration = -1, channel = 0, volume = 15, speed = 0]) => {
        if (audioEvents.length >= MAX_AUDIO_EVENTS) audioEvents.shift();
        audioEvents.push({
          kind: "sfx",
          id: Math.trunc(luaToNumber(id) ?? -1),
          note: Math.trunc(luaToNumber(note) ?? -1),
          duration: Math.trunc(luaToNumber(duration) ?? -1),
          channel: Math.trunc(luaToNumber(channel) ?? 0),
          volume: Math.trunc(luaToNumber(volume) ?? 15),
          speed: Math.trunc(luaToNumber(speed) ?? 0),
          frame: frameCount,
          muted: true,
        });
        return null;
      },
      music: ([track = -1, frame = -1, row = -1, loop = true]) => {
        if (audioEvents.length >= MAX_AUDIO_EVENTS) audioEvents.shift();
        audioEvents.push({
          kind: "music",
          track: Math.trunc(luaToNumber(track) ?? -1),
          frame: Math.trunc(luaToNumber(frame) ?? -1),
          row: Math.trunc(luaToNumber(row) ?? -1),
          loop: luaTruthy(loop),
          muted: true,
        });
        return null;
      },
      trace: ([msg]) => {
        const s = luaToString(msg ?? "").slice(0, MAX_TRACE_BYTES);
        if (traceEntries.length >= MAX_TRACE_ENTRIES) traceEntries.shift();
        traceEntries.push(s);
        return null;
      },
      reset: () => {
        pendingReset = true;
        return null;
      },
      exit: () => {
        halted = true;
        return null;
      },
    };

    const vm = createLuaVM({ globals: ticGlobals, maxFuel: descriptor.limits.maxFuelPerFrame, ast });

    return {
      cart,
      vm,
      fb,
      prevFb,
      ram,
      tiles,
      sprites,
      map,
      flags,
      palette,
      sfx,
      pmem,
      buttons,
      prevButtons,
      keys,
      prevKeys,
      clipRect,
      audioEvents,
      traceEntries,
      getRng: () => rng,
      setRng: (v) => { rng = v >>> 0; },
      getFrameCount: () => frameCount,
      setFrameCount: (v) => { frameCount = v; },
      isHalted: () => halted,
      setHalted: (v) => { halted = Boolean(v); },
      isPendingReset: () => pendingReset,
      clearPendingReset: () => { pendingReset = false; },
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
    const parsed = parseTicCartridge(bytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    try {
      parseLua(parsed.source);
    } catch (err) {
      if (err instanceof LuaError) {
        return { ok: false, code: err.code, reason: err.message };
      }
      return { ok: false, code: "runtime_error", reason: err instanceof Error ? err.message : String(err) };
    }
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: parsed.digest,
      sizeBytes: parsed.sizeBytes,
      scriptLang: parsed.scriptLang,
      chunkCount: parsed.chunks.length,
      skippedChunks: parsed.skippedChunks,
    };
  }

  function loadInternal(rawBytes, { preservePmem = false, cartId = null } = {}) {
    const t0 = performance.now();
    const bytes = toBytes(rawBytes);
    const parsed = parseTicCartridge(bytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      lastErrorCode = parsed.code;
      return parsed;
    }
    let ast;
    try {
      ast = parseLua(parsed.source);
    } catch (err) {
      if (err instanceof LuaError) {
        lastErrorCode = err.code;
        return { ok: false, code: err.code, reason: err.message };
      }
      lastErrorCode = "runtime_error";
      return { ok: false, code: "runtime_error", reason: err instanceof Error ? err.message : String(err) };
    }

    const oldPmem = preservePmem && state ? new Int32Array(state.pmem) : null;
    const next = makeState(parsed, oldPmem, ast);
    next.vm.resetFuel(descriptor.limits.maxFuelPerFrame);
    try {
      next.vm.runBlock(ast);
    } catch (err) {
      fuelUsed = next.vm.getFuelUsed();
      if (err instanceof LuaError) {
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
      state.vm.callGlobal("TIC", []);
    } catch (err) {
      paused = true;
      state.setHalted(true);
      fuelUsed = state.vm.getFuelUsed();
      if (err instanceof LuaError) {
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
      return {
        ok: false,
        ran: false,
        code: "runtime_error",
        frameCount: state.getFrameCount(),
        frameDirty: false,
      };
    }
    const tGuest1 = performance.now();
    if (state.isPendingReset()) {
      state.clearPendingReset();
      const resetRes = loadInternal(pinnedBytes, { preservePmem: true, cartId: loadedCartId });
      if (!resetRes.ok) return { ...resetRes, ran: false, frameCount: 0, frameDirty: false };
      guestMs = tGuest1 - tGuest0;
      frameMs = performance.now() - t0;
      abiMs = Math.max(0, frameMs - guestMs);
      return {
        ok: true,
        ran: true,
        reset: true,
        frameCount: state.getFrameCount(),
        frameDirty: true,
        guestMs,
        abiMs,
        frameMs,
      };
    }
    state.prevButtons[0] = state.buttons[0];
    state.prevKeys.set(state.keys);
    state.setFrameCount(state.getFrameCount() + 1);
    frameDirty = state.snapshotDirty();
    const tEnd = performance.now();

    fuelUsed = state.vm.getFuelUsed();
    guestMs = tGuest1 - tGuest0;
    frameMs = tEnd - t0;
    abiMs = Math.max(0, frameMs - guestMs);
    if (frameMs > BUDGET_MS) budgetMisses += 1;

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
      return loadInternal(bytes, { preservePmem: false, cartId });
    },
    runFrame() {
      if (!loaded || !state) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) return { ok: true, ran: false, frameCount: state.getFrameCount(), frameDirty: false };
      return executeOneFrame();
    },
    step() {
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded || !state) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: state.getFrameCount() };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (typeof input.buttons === "number") state.buttons[0] = input.buttons >>> 0;
      if (typeof input.gamepad1 === "number") {
        state.buttons[0] = (state.buttons[0] & ~0xff) | (input.gamepad1 & 0xff);
      }
      if (Array.isArray(input.keys)) {
        state.keys.fill(0);
        for (const k of input.keys) {
          if (typeof k === "number" && k >= 0 && k < state.keys.length) state.keys[k] = 1;
        }
      }
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      let handled = false;
      if (Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) {
        state.buttons[0] |= (1 << KEY_TO_BTN[key]);
        handled = true;
      }
      if (Object.prototype.hasOwnProperty.call(KEY_TO_CODE, key)) {
        state.keys[KEY_TO_CODE[key]] = 1;
        handled = true;
      }
      return handled;
    },
    keyUp(key) {
      if (!loaded || !state) return false;
      let handled = false;
      if (Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) {
        state.buttons[0] &= ~(1 << KEY_TO_BTN[key]);
        handled = true;
      }
      if (Object.prototype.hasOwnProperty.call(KEY_TO_CODE, key)) {
        state.keys[KEY_TO_CODE[key]] = 0;
        handled = true;
      }
      return handled;
    },
    sendText() {
      return { ok: false, reason: "tic80 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !state) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const { fb, palette } = state;
      let outIdx = 0;
      for (let i = 0; i < FB_PIXELS; i++) {
        const ci = (fb[i] & 0x0f) * 3;
        rgbaOut[outIdx++] = palette[ci];
        rgbaOut[outIdx++] = palette[ci + 1];
        rgbaOut[outIdx++] = palette[ci + 2];
        rgbaOut[outIdx++] = 255;
      }
      return { width: WIDTH, height: HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom(rawOpts) {
      const { preservePmem = true } = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      return loadInternal(pinnedBytes, { preservePmem, cartId: loadedCartId });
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
            pmemBase64: bytesToBase64(new Uint8Array(state.pmem.buffer, state.pmem.byteOffset, state.pmem.byteLength)),
            paletteBase64: bytesToBase64(state.palette),
            tilesBase64: bytesToBase64(state.tiles),
            spritesBase64: bytesToBase64(state.sprites),
            mapBase64: bytesToBase64(state.map),
            flagsBase64: bytesToBase64(state.flags),
            sfxBase64: bytesToBase64(state.sfx),
            keysBase64: bytesToBase64(state.keys),
            prevKeysBase64: bytesToBase64(state.prevKeys),
            clipRect: { x: state.clipRect.x, y: state.clipRect.y, w: state.clipRect.w, h: state.clipRect.h },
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
        if (err instanceof LuaError) {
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
        return { ok: false, code: "unsupported_state_version", reason: `unsupported TIC-80 save stateVersion ${envelope.stateVersion}` };
      }
      const p = envelope.payload;
      if (
        !p || typeof p !== "object" || Array.isArray(p) ||
        typeof p.fbBase64 !== "string" ||
        typeof p.ramBase64 !== "string" ||
        typeof p.pmemBase64 !== "string" ||
        typeof p.paletteBase64 !== "string" ||
        typeof p.tilesBase64 !== "string" ||
        typeof p.spritesBase64 !== "string" ||
        typeof p.mapBase64 !== "string" ||
        typeof p.flagsBase64 !== "string" ||
        typeof p.sfxBase64 !== "string" ||
        typeof p.keysBase64 !== "string" ||
        typeof p.prevKeysBase64 !== "string" ||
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
        return { ok: false, code: "invalid_payload", reason: "save payload missing or invalid TIC-80 fields" };
      }

      const nextAudioEvents = [];
      for (const e of p.audioEvents) {
        if (!e || typeof e !== "object" || Array.isArray(e) || e.muted !== true) {
          lastErrorCode = "invalid_payload";
          return { ok: false, code: "invalid_payload", reason: "invalid audio event in save payload" };
        }
        if (e.kind === "sfx") {
          if (
            !Number.isFinite(e.id) || !Number.isFinite(e.note) || !Number.isFinite(e.duration) ||
            !Number.isFinite(e.channel) || !Number.isFinite(e.volume) || !Number.isFinite(e.speed) ||
            !Number.isFinite(e.frame)
          ) {
            lastErrorCode = "invalid_payload";
            return { ok: false, code: "invalid_payload", reason: "invalid sfx audio event fields" };
          }
          nextAudioEvents.push({
            kind: "sfx",
            id: Math.trunc(e.id),
            note: Math.trunc(e.note),
            duration: Math.trunc(e.duration),
            channel: Math.trunc(e.channel),
            volume: Math.trunc(e.volume),
            speed: Math.trunc(e.speed),
            frame: Math.trunc(e.frame),
            muted: true,
          });
        } else if (e.kind === "music") {
          if (
            !Number.isFinite(e.track) || !Number.isFinite(e.frame) ||
            !Number.isFinite(e.row) || typeof e.loop !== "boolean"
          ) {
            lastErrorCode = "invalid_payload";
            return { ok: false, code: "invalid_payload", reason: "invalid music audio event fields" };
          }
          nextAudioEvents.push({
            kind: "music",
            track: Math.trunc(e.track),
            frame: Math.trunc(e.frame),
            row: Math.trunc(e.row),
            loop: e.loop,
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

      let nextFb, nextRam, nextPmem, nextPal, nextTiles, nextSprites, nextMap, nextFlags, nextSfx, nextKeys, nextPrevKeys;
      try {
        nextFb = base64ToBytes(p.fbBase64);
        nextRam = base64ToBytes(p.ramBase64);
        nextPmem = base64ToBytes(p.pmemBase64);
        nextPal = base64ToBytes(p.paletteBase64);
        nextTiles = base64ToBytes(p.tilesBase64);
        nextSprites = base64ToBytes(p.spritesBase64);
        nextMap = base64ToBytes(p.mapBase64);
        nextFlags = base64ToBytes(p.flagsBase64);
        nextSfx = base64ToBytes(p.sfxBase64);
        nextKeys = base64ToBytes(p.keysBase64);
        nextPrevKeys = base64ToBytes(p.prevKeysBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
      }
      if (
        nextFb.length !== FB_PIXELS ||
        nextRam.length !== RAM_BYTES ||
        nextPmem.length !== PMEM_SLOTS * 4 ||
        nextPal.length !== PALETTE_BYTES ||
        nextTiles.length !== TILES_BYTES ||
        nextSprites.length !== SPRITES_BYTES ||
        nextMap.length !== MAP_BYTES ||
        nextFlags.length !== FLAGS_BYTES ||
        nextSfx.length !== SFX_BYTES ||
        nextKeys.length !== 128 ||
        nextPrevKeys.length !== 128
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
      new Uint8Array(state.pmem.buffer, state.pmem.byteOffset, state.pmem.byteLength).set(nextPmem);
      state.palette.set(nextPal);
      state.tiles.set(nextTiles);
      state.sprites.set(nextSprites);
      state.map.set(nextMap);
      state.flags.set(nextFlags);
      state.sfx.set(nextSfx);
      state.keys.set(nextKeys);
      state.prevKeys.set(nextPrevKeys);
      state.clipRect.x = p.clipRect.x;
      state.clipRect.y = p.clipRect.y;
      state.clipRect.w = p.clipRect.w;
      state.clipRect.h = p.clipRect.h;
      state.audioEvents.length = 0;
      for (const e of nextAudioEvents) state.audioEvents.push(e);
      state.traceEntries.length = 0;
      for (const s of nextTraceEntries) state.traceEntries.push(s);
      state.buttons[0] = p.buttons >>> 0;
      state.prevButtons[0] = p.prevButtons >>> 0;
      state.setRng(p.rng);
      state.setFrameCount(p.frameCount);
      state.setHalted(p.halted);
      state.clearPendingReset();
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
        budgetMs: BUDGET_MS,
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
    getPmem: () => (state ? new Int32Array(state.pmem) : new Int32Array(PMEM_SLOTS)),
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
      return {
        pc: 0,
        registers: {
          buttons: state.buttons[0] >>> 0,
          clipX: state.clipRect.x,
          clipY: state.clipRect.y,
          clipW: state.clipRect.w,
          clipH: state.clipRect.h,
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
      if (!loaded || !state) {
        return { width: WIDTH, height: HEIGHT, pixels: new Uint8Array(0), palette: [] };
      }
      const palette = [];
      for (let i = 0; i < 16; i++) {
        const r = state.palette[i * 3] & 0xff;
        const g = state.palette[i * 3 + 1] & 0xff;
        const b = state.palette[i * 3 + 2] & 0xff;
        palette.push((r << 16) | (g << 8) | b);
      }
      return {
        width: WIDTH,
        height: HEIGHT,
        pixels: new Uint8Array(rgbaOut),
        palette,
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "tic80",
    "TIC-80",
    TIC80_SYSTEM_DESCRIPTOR,
  );
  return createTic80Adapter(descriptor);
}
