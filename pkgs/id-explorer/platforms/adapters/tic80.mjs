// Clean-room bounded TIC-80 runtime adapter (Contract #3 + #4, WASM ABI v1).
//
// Executes TIC-80 Lua-subset cartridges inside a zero-import, zero-allocator
// Zig 0.16.0 -> wasm32-freestanding core (`tic80_core.wasm`, `plaza_abi_version() === 1`).
// No JS Lua interpreter fallback; no ambient filesystem/network/wall-clock access.

import { inflateCart } from "../cart-zlib.mjs";
import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 240;
const HEIGHT = 136;
const FB_PIXELS = WIDTH * HEIGHT;
const RAM_BYTES = 96 * 1024;
const TILES_BYTES = 8192;
const SPRITES_BYTES = 8192;
const MAP_BYTES = 240 * 136;
const FLAGS_BYTES = 512;
const PALETTE_BYTES = 48;
const SFX_BYTES = 4224;
const PMEM_SLOTS = 256;
const MAX_ROM_BYTES = 524_288;
const BUDGET_MS = 1000 / 60;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_AUDIO_EVENTS = 256;
const MAX_TRACE_ENTRIES = 64;
const MAX_TRACE_BYTES = 256;
const MAX_STRING_BYTES = 16384;
const MAX_TABLE_ENTRIES = 4096;
const MAX_TOTAL_TABLE_ENTRIES = 16384;

const WASM_PAGE_BYTES = 65_536;
const TIC80_CORE_MAX_MEMORY_BYTES = 16 * 1024 * 1024;
const TIC80_MAX_CORE_WASM_BYTES = 2 * 1024 * 1024;
const WASM_SECTION_ORDER = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 10];

const REQUIRED_CORE_EXPORTS = [
  "plaza_abi_version",
  "tic80_reset",
  "tic80_load_rom",
  "tic80_run_frame",
  "tic80_step",
  "tic80_set_buttons",
  "tic80_set_key",
  "tic80_clear_keys",
  "tic80_render_rgba",
  "tic80_save_state",
  "tic80_load_state",
  "tic80_get_fb_ptr",
  "tic80_get_fb_len",
  "tic80_get_rom_ptr",
  "tic80_get_rom_cap",
  "tic80_get_ram_ptr",
  "tic80_get_ram_len",
  "tic80_get_pmem_ptr",
  "tic80_get_palette_ptr",
  "tic80_get_audio_ptr",
  "tic80_get_audio_count",
  "tic80_get_trace_ptr",
  "tic80_get_trace_len",
  "tic80_get_trace_count",
  "tic80_get_state_ptr",
  "tic80_get_state_len",
  "tic80_get_state_cap",
  "tic80_get_pc",
  "tic80_get_frame_count",
  "tic80_get_fuel_used",
  "tic80_get_buttons",
  "tic80_get_clip_x",
  "tic80_get_clip_y",
  "tic80_get_clip_w",
  "tic80_get_clip_h",
  "tic80_get_func_count",
  "tic80_get_halted",
  "tic80_get_pending_reset",
  "tic80_get_frame_dirty",
  "tic80_get_last_error",
  "tic80_read_byte",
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
  102: "truncated_chunk_header",
  103: "truncated_chunk_payload",
  104: "unsupported_compression",
  105: "missing_code_chunk",
  106: "unsupported_script_language",
};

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

const DEFAULT_PALETTE = new Uint8Array([
  0x1a, 0x1c, 0x2c, 0x5d, 0x27, 0x5d, 0xb1, 0x3e, 0x53, 0xef, 0x7d, 0x57,
  0xff, 0xcd, 0x75, 0xa7, 0xf0, 0x70, 0x38, 0xb7, 0x64, 0x25, 0x71, 0x79,
  0x29, 0x36, 0x6f, 0x3b, 0x5d, 0xc9, 0x41, 0xa6, 0xf6, 0x73, 0xef, 0xf7,
  0xf4, 0xf4, 0xf4, 0x94, 0xb0, 0xc2, 0x56, 0x6c, 0x86, 0x33, 0x3c, 0x57,
]);

const KEY_TO_BTN = Object.freeze({
  ArrowUp: 0, ArrowDown: 1, ArrowLeft: 2, ArrowRight: 3,
  z: 4, Z: 4, x: 5, X: 5, a: 6, A: 6, s: 7, S: 7,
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

const STDLIB_ID_TO_NAME = { 1: "math", 2: "string", 3: "table" };
const STDLIB_NAME_TO_ID = { math: 1, string: 2, table: 3 };

const _moduleCache = new Map();
const _utf8Dec = new TextDecoder("utf-8", { fatal: false });
const _utf8Enc = new TextEncoder();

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
      "Clean-room sandboxed Lua-subset AST interpreter (240x136 4bpp, 96 KiB RAM, event-driven WebAudio tone synthesis). Accepts one bank-zero CODE_ZIP Lua chunk up to 65535 expanded bytes. Rejects mixed code containers and non-Lua languages. Not an ID/Roc app platform.",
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
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/nesbox/TIC-80/tree/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
    revision: "3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
    vendorUrl: "https://github.com/developing-today-vendored/TIC-80/tree/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21",
    licenseUrl: "https://github.com/nesbox/TIC-80/blob/3f80fb39cdb07e1d4d71ec631edae0b6dc94dd21/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/tic80.json",
  },
  cabinetRoute: "/try/system/tic80/",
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
    if (st.pos >= limit) {
      return { ok: false, code: "truncated_section", reason: "unexpected EOF in LEB128 u32" };
    }
    const b = bytes[st.pos++];
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      if (i === 4 && (b & 0xf0) !== 0) {
        return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 overflow" };
      }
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

// ---------- Binary .tic chunk parser (exported standalone) ----------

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
  let zipped = null;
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
      if (bank !== 0 || reserved !== 0 || zipped || hasCodeChunk) {
        return { ok: false, code: "unsupported_compression", reason: "expected one bank-zero compressed Lua section" };
      }
      zipped = { payload, start: offset - size - 4, end: offset };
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
      if (zipped) return { ok: false, code: "unsupported_compression", reason: "mixed CODE and CODE_ZIP" };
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
      type === TIC_CHUNK.COVER_DEP || type === TIC_CHUNK.WAVEFORMS ||
      type === TIC_CHUNK.MUSIC || type === TIC_CHUNK.DEFAULT || type === TIC_CHUNK.SCREEN
    ) {
      // Optional metadata.
    } else {
      skippedChunks += 1;
    }
  }

  // Expand only after the entire chunk table has been checked. Normalize to
  // a single ordinary Lua chunk so the existing parser and pinned Wasm core
  // both enforce their original language, memory and frame constraints.
  if (zipped) {
    let lua;
    try {
      lua = inflateCart(zipped.payload, 65535);
    } catch {
      return { ok: false, code: "unsupported_compression", reason: "invalid or over-budget CODE_ZIP" };
    }
    const size = bytes.length - zipped.payload.length + lua.length;
    if (!lua.length || size > Math.min(maxRomBytes, MAX_ROM_BYTES)) {
      return { ok: false, code: "unsupported_compression", reason: "empty or oversized expanded Lua cartridge" };
    }
    const normalized = new Uint8Array(size);
    normalized.set(bytes.subarray(0, zipped.start));
    normalized.set([TIC_CHUNK.CODE, lua.length & 255, lua.length >> 8, 0], zipped.start);
    normalized.set(lua, zipped.start + 4);
    normalized.set(bytes.subarray(zipped.end), zipped.start + 4 + lua.length);
    const parsed = parseTicCartridge(normalized, { maxRomBytes });
    if (!parsed.ok) return parsed;
    return { ...parsed, chunks, digest: sha256Hex(bytes), sizeBytes: bytes.length, coreBytes: normalized };
  }

  if (!hasCodeChunk) {
    return { ok: false, code: "missing_code_chunk", reason: "TIC-80 cartridge contains no CODE chunk (type 5)" };
  }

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

  const source = _utf8Dec.decode(codeBytes).replace(/\0+$/, "");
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
    if (ch === "\n") { atLineStart = true; i += 1; continue; }
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\f" || ch === "\v" || ch === "\0") { i += 1; continue; }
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
      if (ch === ";") { while (startBody < n && src[startBody] === ";") startBody += 1; }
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
      if (eq >= 0) { i = skipLongBracket(i, eq); atLineStart = false; continue; }
    }
    atLineStart = false;
    i += 1;
  }
  return "lua";
}

// ---------- WASM Core Validator ----------

export function validateTic80CoreWasm(
  input,
  { maxMemoryBytes = TIC80_CORE_MAX_MEMORY_BYTES, maxCoreBytes = TIC80_MAX_CORE_WASM_BYTES } = {},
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
    if (secId === 2) return { ok: false, code: "imports_forbidden", reason: "TIC-80 core WASM must not contain an import section (section 2)" };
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
      return { ok: false, code: "imports_forbidden", reason: "TIC-80 core WASM must have zero imports" };
    }
    return { ok: true, mod: rawCoreBytes, digest: null };
  }
  const valid = validateTic80CoreWasm(rawCoreBytes);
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
    return { ok: false, code: "imports_forbidden", reason: "TIC-80 core WASM must have zero imports" };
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
    return { ok: false, code: "missing_memory", reason: "TIC-80 core WASM does not export memory" };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof ex[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `TIC-80 core WASM missing required export '${name}'` };
    }
  }
  const abi = ex.plaza_abi_version();
  if (abi !== 1) return { ok: false, code: "unsupported_abi_version", reason: `TIC-80 core ABI version ${abi} !== 1` };
  return { ok: true, exports: ex, memory: ex.memory };
}

// ---------- TIC8 Binary <-> JSON Snapshot Codec ----------

function decodeTic8StateToJson(bytes, paused) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes[0] !== 0x54 || bytes[1] !== 0x49 || bytes[2] !== 0x43 || bytes[3] !== 0x38) {
    throw new Error("bad TIC8 state magic");
  }
  const buttons = dv.getUint32(4, true);
  const prevButtons = dv.getUint32(8, true);
  const rng = dv.getUint32(12, true);
  const frameCount = dv.getUint32(16, true);
  const clipRect = {
    x: dv.getInt32(20, true),
    y: dv.getInt32(24, true),
    w: dv.getInt32(28, true),
    h: dv.getInt32(32, true),
  };
  const halted = bytes[36] !== 0;
  const audioCount = dv.getUint16(37, true);
  const traceCount = bytes[39];
  let pos = 40;

  const take = (n) => { const s = bytes.subarray(pos, pos + n); pos += n; return s; };
  const fbBase64 = bytesToBase64(take(FB_PIXELS));
  const ramBase64 = bytesToBase64(take(RAM_BYTES));
  const pmemBase64 = bytesToBase64(take(PMEM_SLOTS * 4));
  const paletteBase64 = bytesToBase64(take(PALETTE_BYTES));
  const tilesBase64 = bytesToBase64(take(TILES_BYTES));
  const spritesBase64 = bytesToBase64(take(SPRITES_BYTES));
  const mapBase64 = bytesToBase64(take(MAP_BYTES));
  const flagsBase64 = bytesToBase64(take(FLAGS_BYTES));
  const sfxBase64 = bytesToBase64(take(SFX_BYTES));
  const keysBase64 = bytesToBase64(take(128));
  const prevKeysBase64 = bytesToBase64(take(128));

  const audioEvents = [];
  for (let i = 0; i < audioCount; i++) {
    const kind = dv.getUint32(pos, true);
    const a = dv.getInt32(pos + 4, true);
    const b = dv.getInt32(pos + 8, true);
    const c = dv.getInt32(pos + 12, true);
    const d = dv.getInt32(pos + 16, true);
    const e = dv.getInt32(pos + 20, true);
    const f = dv.getInt32(pos + 24, true);
    const fr = dv.getUint32(pos + 28, true);
    pos += 32;
    if (kind === 0) {
      audioEvents.push({ kind: "sfx", id: a, note: b, duration: c, channel: d, volume: e, speed: f, frame: fr, muted: true });
    } else {
      audioEvents.push({ kind: "music", track: a, frame: b, row: c, loop: d !== 0, muted: true });
    }
  }

  const traceEntries = [];
  for (let i = 0; i < traceCount; i++) {
    const tl = dv.getUint16(pos, true);
    pos += 2;
    traceEntries.push(_utf8Dec.decode(bytes.subarray(pos, pos + tl)));
    pos += tl;
  }

  // Decode VMST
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
      case 5: return ["bitbl", STDLIB_ID_TO_NAME[bytes[pos++]] || "math"];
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
    const funcId = readU32() - 1; // 0-based in JSON
    const envId = readI32();
    closures.push({ envId, funcId });
  }

  return {
    fbBase64, ramBase64, pmemBase64, paletteBase64, tilesBase64, spritesBase64,
    mapBase64, flagsBase64, sfxBase64, keysBase64, prevKeysBase64,
    clipRect, audioEvents, traceEntries, buttons, prevButtons, rng, frameCount,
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

function extractTic8Variables(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 40 || bytes[0] !== 0x54 || bytes[1] !== 0x49 || bytes[2] !== 0x43 || bytes[3] !== 0x38) {
    return EMPTY_FROZEN_VARS;
  }
  const audioCount = dv.getUint16(37, true);
  const traceCount = bytes[39];
  let pos =
    40 +
    FB_PIXELS +
    RAM_BYTES +
    PMEM_SLOTS * 4 +
    PALETTE_BYTES +
    TILES_BYTES +
    SPRITES_BYTES +
    MAP_BYTES +
    FLAGS_BYTES +
    SFX_BYTES +
    128 +
    128 +
    audioCount * 32;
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
      case 5: { pos += 1; return undefined; }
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

function validateAndEncodeJsonToTic8(p, funcCount) {
  if (
    !p || typeof p !== "object" || Array.isArray(p) ||
    typeof p.fbBase64 !== "string" || typeof p.ramBase64 !== "string" ||
    typeof p.pmemBase64 !== "string" || typeof p.paletteBase64 !== "string" ||
    typeof p.tilesBase64 !== "string" || typeof p.spritesBase64 !== "string" ||
    typeof p.mapBase64 !== "string" || typeof p.flagsBase64 !== "string" ||
    typeof p.sfxBase64 !== "string" || typeof p.keysBase64 !== "string" ||
    typeof p.prevKeysBase64 !== "string" ||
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
    return { ok: false, code: "invalid_payload", reason: "save payload missing or invalid TIC-80 fields" };
  }

  const nextAudio = [];
  for (const e of p.audioEvents) {
    if (!e || typeof e !== "object" || Array.isArray(e) || e.muted !== true) {
      return { ok: false, code: "invalid_payload", reason: "invalid audio event in save payload" };
    }
    if (e.kind === "sfx") {
      if (!Number.isFinite(e.id) || !Number.isFinite(e.note) || !Number.isFinite(e.duration) ||
          !Number.isFinite(e.channel) || !Number.isFinite(e.volume) || !Number.isFinite(e.speed) ||
          !Number.isFinite(e.frame)) {
        return { ok: false, code: "invalid_payload", reason: "invalid sfx audio event fields" };
      }
      nextAudio.push({
        kind: 0, a: Math.trunc(e.id), b: Math.trunc(e.note), c: Math.trunc(e.duration),
        d: Math.trunc(e.channel), e: Math.trunc(e.volume), f: Math.trunc(e.speed), frame: Math.trunc(e.frame) >>> 0,
      });
    } else if (e.kind === "music") {
      if (!Number.isFinite(e.track) || !Number.isFinite(e.frame) || !Number.isFinite(e.row) || typeof e.loop !== "boolean") {
        return { ok: false, code: "invalid_payload", reason: "invalid music audio event fields" };
      }
      nextAudio.push({
        kind: 1, a: Math.trunc(e.track), b: Math.trunc(e.frame), c: Math.trunc(e.row),
        d: e.loop ? 1 : 0, e: 0, f: 0, frame: 0,
      });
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
    return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
  }
  if (
    nextFb.length !== FB_PIXELS || nextRam.length !== RAM_BYTES || nextPmem.length !== PMEM_SLOTS * 4 ||
    nextPal.length !== PALETTE_BYTES || nextTiles.length !== TILES_BYTES || nextSprites.length !== SPRITES_BYTES ||
    nextMap.length !== MAP_BYTES || nextFlags.length !== FLAGS_BYTES || nextSfx.length !== SFX_BYTES ||
    nextKeys.length !== 128 || nextPrevKeys.length !== 128
  ) {
    return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
  }

  // Validate vmState thoroughly & atomically before encoding
  const vs = p.vmState;
  if (!Array.isArray(vs.globals) || !Array.isArray(vs.deletedGlobals) ||
      !Array.isArray(vs.tables) || !Array.isArray(vs.envs) || !Array.isArray(vs.closures)) {
    return { ok: false, code: "invalid_payload", reason: "vmState missing required arrays" };
  }
  if (vs.tables.length > MAX_TABLE_ENTRIES || vs.envs.length > MAX_TABLE_ENTRIES || vs.closures.length > MAX_TABLE_ENTRIES) {
    return { ok: false, code: "invalid_payload", reason: "vmState pool exceeds limit" };
  }

  // Iterative O(N) 3-color cycle check on env parent chains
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

  // Build binary buffer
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
        if (!Number.isInteger(arg) || arg < 0 || arg >= vs.tables.length) {
          return { ok: false, code: "invalid_payload", reason: "table id out of bounds" };
        }
        pushU8(4); pushU32(arg); return { ok: true };
      }
      if (tag === "bitbl") {
        const sid = typeof arg === "string" && Object.prototype.hasOwnProperty.call(STDLIB_NAME_TO_ID, arg) ? STDLIB_NAME_TO_ID[arg] : 0;
        if (!sid) return { ok: false, code: "invalid_payload", reason: `unknown builtin table '${String(arg)}'` };
        pushU8(5); pushU8(sid); return { ok: true };
      }
      if (tag === "cls") {
        if (!Number.isInteger(arg) || arg < 0 || arg >= vs.closures.length) {
          return { ok: false, code: "invalid_payload", reason: "closure id out of bounds" };
        }
        pushU8(6); pushU32(arg); return { ok: true };
      }
      if (tag === "bi") {
        if (!Number.isInteger(arg) || arg < 0) return { ok: false, code: "invalid_payload", reason: "bad builtin id" };
        pushU8(7); pushU32(arg); return { ok: true };
      }
    }
    return { ok: false, code: "invalid_payload", reason: "invalid encoded value in vmState" };
  };

  // Header (40 bytes)
  const hdr = new Uint8Array(40);
  hdr[0] = 0x54; hdr[1] = 0x49; hdr[2] = 0x43; hdr[3] = 0x38; // "TIC8"
  const hdv = new DataView(hdr.buffer);
  hdv.setUint32(4, p.buttons >>> 0, true);
  hdv.setUint32(8, p.prevButtons >>> 0, true);
  hdv.setUint32(12, p.rng >>> 0, true);
  hdv.setUint32(16, p.frameCount >>> 0, true);
  hdv.setInt32(20, p.clipRect.x, true);
  hdv.setInt32(24, p.clipRect.y, true);
  hdv.setInt32(28, p.clipRect.w, true);
  hdv.setInt32(32, p.clipRect.h, true);
  hdr[36] = p.halted ? 1 : 0;
  hdv.setUint16(37, nextAudio.length, true);
  hdr[39] = nextTraces.length;
  pushBytes(hdr);

  pushBytes(nextFb); pushBytes(nextRam); pushBytes(nextPmem); pushBytes(nextPal);
  pushBytes(nextTiles); pushBytes(nextSprites); pushBytes(nextMap); pushBytes(nextFlags);
  pushBytes(nextSfx); pushBytes(nextKeys); pushBytes(nextPrevKeys);

  for (const ev of nextAudio) {
    pushU32(ev.kind); pushI32(ev.a); pushI32(ev.b); pushI32(ev.c);
    pushI32(ev.d); pushI32(ev.e); pushI32(ev.f); pushU32(ev.frame);
  }
  for (const tb of nextTraces) {
    pushU16(tb.length);
    pushBytes(tb);
  }

  // VMST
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
      if (!Array.isArray(pair) || pair.length !== 2) {
        return { ok: false, code: "invalid_payload", reason: "corrupt table entry in vmState" };
      }
      const sig = keySig(pair[0]);
      if (sig === null || seenKeys.has(sig)) {
        return { ok: false, code: "invalid_payload", reason: "duplicate or invalid table key in vmState" };
      }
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
    pushU32(cl.funcId + 1); // 1-based in Zig
    pushI32(cl.envId);
  }

  return { ok: true, bytes: buf.subarray(0, pos) };
}

// ---------- Adapter Factory ----------

export function createTic80Adapter(arg1, arg2) {
  const { descriptor: validatedDesc } = resolveSingleSystemAdapterDescriptor(
    arg1,
    "tic80",
    "TIC-80",
    TIC80_SYSTEM_DESCRIPTOR,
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
  if (!descRes.ok) throw new Error(`invalid TIC-80 descriptor: ${descRes.errors.join("; ")}`);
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
      return { ok: false, code: "missing_core_wasm", reason: "TIC-80 adapter requires coreWasmBytes or coreWasmModule (zero JS VM fallback)" };
    }
    const res = compileCoreModule(raw);
    if (!res.ok) return res;
    if (overrideBytes) coreWasmBytes = overrideBytes;
    return res;
  }

  function loadInternal(rawBytes, { preservePmem = false, cartId = null, overrideCoreBytes = null } = {}) {
    const t0 = nowMs();
    const original = toBytes(rawBytes);
    const parsed = parseTicCartridge(original, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      lastErrorCode = parsed.code;
      return parsed;
    }
    const modRes = ensureCoreModule(overrideCoreBytes);
    if (!modRes.ok) {
      lastErrorCode = modRes.code;
      return modRes;
    }

    let savedPmem = null;
    if (preservePmem && core) {
      const ex = core.exports;
      savedPmem = new Uint8Array(core.memory.buffer, ex.tic80_get_pmem_ptr(), PMEM_SLOTS * 4).slice();
    }

    const instRes = instantiateCore(modRes.mod);
    if (!instRes.ok) {
      lastErrorCode = instRes.code;
      return instRes;
    }
    const ex = instRes.exports;
    ex.tic80_reset();
    if (savedPmem) {
      new Uint8Array(instRes.memory.buffer).set(savedPmem, ex.tic80_get_pmem_ptr());
    }
    const copy = parsed.coreBytes ?? original;
    new Uint8Array(instRes.memory.buffer).set(copy, ex.tic80_get_rom_ptr());
    const rngSeed = (0x12345678 ^ parseInt(parsed.digest.slice(0, 8), 16)) >>> 0;
    const rc = ex.tic80_load_rom(copy.length, rngSeed, savedPmem ? 1 : 0);
    loadMs = nowMs() - t0;
    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      lastErrorCode = code;
      return { ok: false, code, reason: `TIC-80 core rejected cartridge (${code})` };
    }

    core = instRes;
    pinnedBytes = original;
    loadedSha256 = parsed.digest;
    loadedCartId = cartId || `tic80/${parsed.digest.slice(0, 12)}`;
    loaded = true;
    paused = false;
    frameDirty = true;
    fuelUsed = ex.tic80_get_fuel_used();
    lastErrorCode = null;
    return { ok: true, digest: loadedSha256, sizeBytes: parsed.sizeBytes };
  }

  function validateCart(rawBytes) {
    const parsed = parseTicCartridge(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    if (coreWasmBytes) {
      const modRes = ensureCoreModule(null);
      if (!modRes.ok) return modRes;
      const instRes = instantiateCore(modRes.mod);
      if (!instRes.ok) return instRes;
      const ex = instRes.exports;
      ex.tic80_reset();
      const copy = parsed.coreBytes ?? toBytes(rawBytes);
      new Uint8Array(instRes.memory.buffer).set(copy, ex.tic80_get_rom_ptr());
      const rngSeed = (0x12345678 ^ parseInt(parsed.digest.slice(0, 8), 16)) >>> 0;
      const rc = ex.tic80_load_rom(copy.length, rngSeed, 0);
      if (rc !== 0 && rc !== 5) {
        const code = CORE_ERROR_CODES[rc] || "syntax_error";
        if (code === "syntax_error") return { ok: false, code, reason: "TIC-80 Lua syntax error" };
      }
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

  function executeOneFrame() {
    if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    const ex = core.exports;
    if (ex.tic80_get_halted() !== 0) {
      return { ok: true, ran: false, frameCount: ex.tic80_get_frame_count(), frameDirty: false };
    }
    const t0 = nowMs();
    const rc = ex.tic80_run_frame(descriptor.limits.maxFuelPerFrame);
    const elapsed = nowMs() - t0;
    guestMs = elapsed;
    frameMs = elapsed;
    abiMs = 0;
    if (elapsed > BUDGET_MS) budgetMisses += 1;
    fuelUsed = ex.tic80_get_fuel_used();

    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      lastErrorCode = code;
      if (code === "fuel_exhausted") paused = true;
      return { ok: false, ran: false, code, reason: `TIC-80 runtime error (${code})`, frameCount: ex.tic80_get_frame_count(), frameDirty: false };
    }
    if (ex.tic80_get_pending_reset() !== 0 && pinnedBytes) {
      const rr = loadInternal(pinnedBytes, { preservePmem: true, cartId: loadedCartId });
      if (!rr.ok) return { ok: false, ran: false, code: rr.code, reason: rr.reason, frameCount: 0, frameDirty: false };
      return { ok: true, ran: true, reset: true, frameCount: 0, frameDirty: true, guestMs, abiMs, frameMs };
    }
    frameDirty = ex.tic80_get_frame_dirty() !== 0;
    lastErrorCode = null;
    return { ok: true, ran: true, frameCount: ex.tic80_get_frame_count(), frameDirty, guestMs, abiMs, frameMs };
  }

  function readAudioEventsFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.tic80_get_audio_count();
    const ptr = ex.tic80_get_audio_ptr();
    const dv = new DataView(core.memory.buffer, ptr, count * 32);
    const out = [];
    for (let i = 0; i < count; i++) {
      const o = i * 32;
      const kind = dv.getUint32(o, true);
      if (kind === 0) {
        out.push(Object.freeze({
          kind: "sfx",
          id: dv.getInt32(o + 4, true),
          note: dv.getInt32(o + 8, true),
          duration: dv.getInt32(o + 12, true),
          channel: dv.getInt32(o + 16, true),
          volume: dv.getInt32(o + 20, true),
          speed: dv.getInt32(o + 24, true),
          frame: dv.getUint32(o + 28, true),
          muted: true,
        }));
      } else {
        out.push(Object.freeze({
          kind: "music",
          track: dv.getInt32(o + 4, true),
          frame: dv.getInt32(o + 8, true),
          row: dv.getInt32(o + 12, true),
          loop: dv.getInt32(o + 16, true) !== 0,
          muted: true,
        }));
      }
    }
    return Object.freeze(out);
  }

  function readTraceEntriesFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.tic80_get_trace_count();
    const out = [];
    for (let i = 0; i < count; i++) {
      const ptr = ex.tic80_get_trace_ptr(i);
      const len = ex.tic80_get_trace_len(i);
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
      return loadInternal(bytes, { preservePmem: false, cartId, overrideCoreBytes });
    },
    runFrame() {
      if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) return { ok: true, ran: false, frameCount: core.exports.tic80_get_frame_count(), frameDirty: false };
      varCacheGen += 1;
      return executeOneFrame();
    },
    step() {
      varCacheGen += 1;
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.tic80_get_frame_count() };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      const ex = core.exports;
      let mask = ex.tic80_get_buttons() >>> 0;
      if (typeof input.buttons === "number") mask = input.buttons >>> 0;
      if (typeof input.gamepad1 === "number") mask = ((mask & ~0xff) | (input.gamepad1 & 0xff)) >>> 0;
      ex.tic80_set_buttons(mask);
      if (Array.isArray(input.keys)) {
        ex.tic80_clear_keys();
        for (const k of input.keys) {
          if (typeof k === "number" && k >= 0 && k < 128) ex.tic80_set_key(k, 1);
        }
      }
    },
    keyDown(key) {
      if (!loaded || !core) return false;
      const ex = core.exports;
      let handled = false;
      if (Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) {
        ex.tic80_set_buttons((ex.tic80_get_buttons() | (1 << KEY_TO_BTN[key])) >>> 0);
        handled = true;
      }
      if (Object.prototype.hasOwnProperty.call(KEY_TO_CODE, key)) {
        ex.tic80_set_key(KEY_TO_CODE[key], 1);
        handled = true;
      }
      return handled;
    },
    keyUp(key) {
      if (!loaded || !core) return false;
      const ex = core.exports;
      let handled = false;
      if (Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) {
        ex.tic80_set_buttons((ex.tic80_get_buttons() & ~(1 << KEY_TO_BTN[key])) >>> 0);
        handled = true;
      }
      if (Object.prototype.hasOwnProperty.call(KEY_TO_CODE, key)) {
        ex.tic80_set_key(KEY_TO_CODE[key], 0);
        handled = true;
      }
      return handled;
    },
    sendText() {
      return { ok: false, reason: "tic80 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const ex = core.exports;
      ex.tic80_render_rgba();
      rgbaOut.set(new Uint8Array(core.memory.buffer, ex.tic80_get_fb_ptr(), ex.tic80_get_fb_len()));
      return { width: WIDTH, height: HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom(rawOpts) {
      const { preservePmem = true } = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      varCacheGen += 1;
      return loadInternal(pinnedBytes, { preservePmem, cartId: loadedCartId });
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
        const len = ex.tic80_save_state();
        if (len === 0) return { ok: false, code: "snapshot_failed", reason: "WASM core failed to serialize state" };
        const bin = new Uint8Array(core.memory.buffer, ex.tic80_get_state_ptr(), len).slice();
        const payload = decodeTic8StateToJson(bin, paused);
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
        return { ok: false, code: "unsupported_state_version", reason: `unsupported TIC-80 save stateVersion ${envelope.stateVersion}` };
      }
      const ex = core.exports;
      const encRes = validateAndEncodeJsonToTic8(envelope.payload, ex.tic80_get_func_count());
      if (!encRes.ok) { lastErrorCode = encRes.code; return encRes; }
      if (encRes.bytes.length > ex.tic80_get_state_cap()) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "encoded state exceeds WASM state cap" };
      }
      new Uint8Array(core.memory.buffer).set(encRes.bytes, ex.tic80_get_state_ptr());
      const rc = ex.tic80_load_state(encRes.bytes.length);
      if (rc !== 0) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "WASM core rejected restored state" };
      }
      paused = envelope.payload.paused;
      frameDirty = ex.tic80_get_frame_dirty() !== 0;
      lastErrorCode = null;
      varCacheGen += 1;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = core ? core.exports : null;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: ex ? ex.tic80_get_frame_count() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed,
        memBytes: ex ? RAM_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? ex.tic80_get_halted() !== 0 : true),
        frameDirty,
        audioEvents: ex ? ex.tic80_get_audio_count() : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getPmem() {
      if (!core) return new Int32Array(PMEM_SLOTS);
      const ex = core.exports;
      const raw = new Uint8Array(core.memory.buffer, ex.tic80_get_pmem_ptr(), PMEM_SLOTS * 4).slice();
      return new Int32Array(raw.buffer);
    },
    getAudioEvents: readAudioEventsFromCore,
    getTraceEntries: readTraceEntriesFromCore,
    getVariables() {
      if (!loaded || !core) return EMPTY_FROZEN_VARS;
      if (cachedVars && cachedVarsGen === varCacheGen) return cachedVars;
      try {
        const ex = core.exports;
        const len = ex.tic80_save_state();
        if (len === 0) return EMPTY_FROZEN_VARS;
        const bin = new Uint8Array(core.memory.buffer, ex.tic80_get_state_ptr(), len);
        cachedVars = extractTic8Variables(bin);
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
          const len = ex.tic80_save_state();
          if (len === 0) return undefined;
          const bin = new Uint8Array(core.memory.buffer, ex.tic80_get_state_ptr(), len);
          cachedVars = extractTic8Variables(bin);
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
        pc: ex.tic80_get_pc(),
        registers: {
          buttons: ex.tic80_get_buttons() >>> 0,
          clipX: ex.tic80_get_clip_x(),
          clipY: ex.tic80_get_clip_y(),
          clipW: ex.tic80_get_clip_w(),
          clipH: ex.tic80_get_clip_h(),
          fuelUsed,
        },
        flags: { halted: ex.tic80_get_halted() !== 0, paused },
        cycleCount: 0,
        frameCount: ex.tic80_get_frame_count(),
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
      for (let i = 0; i < out.length; i++) out[i] = ex.tic80_read_byte(start + i);
      return out;
    },
    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.tic80_get_ram_ptr() >>> 0;
        const ramLen = core.exports.tic80_get_ram_len() >>> 0;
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
      ex.tic80_render_rgba();
      const pixels = new Uint8Array(core.memory.buffer, ex.tic80_get_fb_ptr(), ex.tic80_get_fb_len()).slice();
      const palBytes = new Uint8Array(core.memory.buffer, ex.tic80_get_palette_ptr(), PALETTE_BYTES);
      const pal = [];
      for (let i = 0; i < 16; i++) {
        pal.push(((palBytes[i * 3] & 0xff) << 16) | ((palBytes[i * 3 + 1] & 0xff) << 8) | (palBytes[i * 3 + 2] & 0xff));
      }
      return { width: WIDTH, height: HEIGHT, pixels, palette: pal };
    },
  });
}

export function createAdapter(options, extraOpts) {
  return createTic80Adapter(options, extraOpts);
}
