// Clean-room bounded WASM-4 runtime adapter (Contract #3, Epic #31813 M1).
//
// Implements the public WASM-4 specification (https://wasm4.org/docs/) with:
// - Zero vendored third-party code or fonts
// - Strict pre-compile W3C WASM binary validation (magic, version, LEB128 bounds,
//   Import section allowlist, no guest-defined memory section, no start section)
// - Defense-in-depth WebAssembly.Module.imports() check
// - Fixed 64 KiB linear memory (1 WASM page), bounded 1 KiB save disk
// - All standard drawing primitives + compact clean-room 8x8 ASCII bitmap font
// - Bounded tone audio ring buffer and bounded trace ring buffer
// - Strict id.vm-save/v1 snapshot/restore with identity isolation
// - Low-cardinality privacy-safe diagnostics
//
// Execution tier note: JS WebAssembly.instantiate enforces memory and import
// limits cleanly, but cannot preempt a tight loop on the same thread without a
// dedicated Web Worker or compile-time fuel instrumentation.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { BUILTIN_SYSTEMS } from "../system-registry.mjs";

const WASM_PAGE_BYTES = 65536;
const MAX_ROM_BYTES = 65536;
const DISK_BYTES = 1024;
const WIDTH = 160;
const HEIGHT = 160;
const FB_ADDR = 0x00a0;
const FB_BYTES = (WIDTH * HEIGHT) / 4; // 6400 bytes @ 2bpp
const PALETTE_ADDR = 0x0004;
const DRAW_COLORS_ADDR = 0x0014;
const GAMEPAD1_ADDR = 0x0016;
const MOUSE_X_ADDR = 0x001a;
const MOUSE_Y_ADDR = 0x001c;
const MOUSE_BUTTONS_ADDR = 0x001e;
const SYSTEM_FLAGS_ADDR = 0x001f;

const SYSTEM_PRESERVE_FRAMEBUFFER = 1;
const BLIT_2BPP = 1;
const BLIT_FLIP_X = 2;
const BLIT_FLIP_Y = 4;
const BLIT_ROTATE = 8;

const DEFAULT_PALETTE = new Uint32Array([0xe0f8cf, 0x86c06c, 0x306850, 0x071821]);
const MAX_AUDIO_EVENTS = 256;
const MAX_TRACE_ENTRIES = 64;
const MAX_TRACE_BYTES = 256;
const BUDGET_MS = 1000 / 60;

export const WASM4_ALLOWED_FUNC_IMPORTS = Object.freeze(
  new Set([
    "blit",
    "blitSub",
    "line",
    "hline",
    "vline",
    "oval",
    "rect",
    "text",
    "textUtf8",
    "textUtf16",
    "tone",
    "diskr",
    "diskw",
    "trace",
    "traceUtf8",
    "traceUtf16",
    "tracef",
  ])
);

export const WASM4_BUTTON = Object.freeze({
  BUTTON_1: 1,
  BUTTON_2: 2,
  LEFT: 16,
  RIGHT: 32,
  UP: 64,
  DOWN: 128,
});

const KEY_TO_BUTTON = Object.freeze({
  ArrowLeft: WASM4_BUTTON.LEFT,
  ArrowRight: WASM4_BUTTON.RIGHT,
  ArrowUp: WASM4_BUTTON.UP,
  ArrowDown: WASM4_BUTTON.DOWN,
  z: WASM4_BUTTON.BUTTON_1,
  Z: WASM4_BUTTON.BUTTON_1,
  x: WASM4_BUTTON.BUTTON_2,
  X: WASM4_BUTTON.BUTTON_2,
  " ": WASM4_BUTTON.BUTTON_1,
  Enter: WASM4_BUTTON.BUTTON_1,
});

// Clean-room 5x7 uppercase/ASCII bitmap glyphs packed in 8x8 rows (MSB left).
// Authored directly from simple geometric strokes; covers printable ASCII 0x20-0x7E.
const FONT_5X7 = Object.freeze({
  0x20: [0, 0, 0, 0, 0, 0, 0],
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

function bytesToBase64(bytes) {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function base64ToBytes(b64) {
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function readLebU32(bytes, state, end) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (state.pos >= end) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF in LEB128 integer" };
    }
    const byte = bytes[state.pos++];
    if (i === 4 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "overflow_leb128", reason: "u32 LEB128 overflow" };
    }
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) {
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "overflow_leb128", reason: "u32 LEB128 too long" };
}

function readUtf8Name(bytes, state, end, decoder) {
  const lenRes = readLebU32(bytes, state, end);
  if (!lenRes.ok) return lenRes;
  if (state.pos + lenRes.value > end) {
    return { ok: false, code: "truncated_name", reason: "UTF-8 name exceeds section bounds" };
  }
  const slice = bytes.subarray(state.pos, state.pos + lenRes.value);
  state.pos += lenRes.value;
  try {
    return { ok: true, value: decoder.decode(slice) };
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "invalid UTF-8 in WASM name" };
  }
}

/**
 * Pure-JS W3C WASM binary section validator for WASM-4 cartridges.
 * Runs BEFORE WebAssembly.Module compilation to fail closed on disallowed
 * imports, oversized memory, guest-defined memory, start sections, or corruption.
 */
export function validateWasm4Binary(input, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  let bytes;
  if (input instanceof Uint8Array) {
    bytes = input;
  } else if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }

  if (bytes.length < 8) {
    return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d
  ) {
    return { ok: false, code: "bad_magic", reason: "invalid WASM magic header" };
  }
  if (
    bytes[4] !== 0x01 ||
    bytes[5] !== 0x00 ||
    bytes[6] !== 0x00 ||
    bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_version", reason: "unsupported WASM binary version (expected 1)" };
  }

  const decoder = new TextDecoder("utf-8", { fatal: true });
  const state = { pos: 8 };
  const seenSections = new Set();
  const importedFuncs = [];
  let hasMemoryImport = false;

  while (state.pos < bytes.length) {
    const id = bytes[state.pos++];
    if (id > 12) {
      return { ok: false, code: "invalid_section_id", reason: `unknown WASM section id ${id}` };
    }
    if (id !== 0) {
      if (seenSections.has(id)) {
        return { ok: false, code: "duplicate_section", reason: `duplicate WASM section id ${id}` };
      }
      seenSections.add(id);
    }

    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const sectionEnd = state.pos + sizeRes.value;
    if (sectionEnd > bytes.length) {
      return { ok: false, code: "truncated_section", reason: `section ${id} exceeds binary length` };
    }

    if (id === 5) {
      return {
        ok: false,
        code: "guest_memory_forbidden",
        reason: "WASM-4 cartridges must import env.memory instead of defining a Memory section",
      };
    }

    if (id === 8) {
      return {
        ok: false,
        code: "start_section_forbidden",
        reason: "WASM-4 cartridges must not declare a WASM Start section",
      };
    }

    if (id === 2) {
      // Import section allowlist.
      const countRes = readLebU32(bytes, state, sectionEnd);
      if (!countRes.ok) return countRes;
      for (let i = 0; i < countRes.value; i++) {
        const modRes = readUtf8Name(bytes, state, sectionEnd, decoder);
        if (!modRes.ok) return modRes;
        const fieldRes = readUtf8Name(bytes, state, sectionEnd, decoder);
        if (!fieldRes.ok) return fieldRes;
        if (state.pos >= sectionEnd) {
          return { ok: false, code: "truncated_import", reason: "unexpected EOF in import descriptor" };
        }
        const kind = bytes[state.pos++];
        if (modRes.value !== "env") {
          return {
            ok: false,
            code: "disallowed_import_module",
            reason: `disallowed import module '${modRes.value}' (only 'env' is allowed)`,
          };
        }

        if (kind === 0) {
          // Function import
          if (!WASM4_ALLOWED_FUNC_IMPORTS.has(fieldRes.value)) {
            return {
              ok: false,
              code: "disallowed_import",
              reason: `disallowed import function 'env.${fieldRes.value}'`,
            };
          }
          const typeIdxRes = readLebU32(bytes, state, sectionEnd);
          if (!typeIdxRes.ok) return typeIdxRes;
          importedFuncs.push(fieldRes.value);
        } else if (kind === 2) {
          // Memory import
          if (fieldRes.value !== "memory") {
            return {
              ok: false,
              code: "disallowed_import",
              reason: `disallowed memory import 'env.${fieldRes.value}'`,
            };
          }
          if (state.pos >= sectionEnd) {
            return { ok: false, code: "truncated_limits", reason: "unexpected EOF in memory limits" };
          }
          const flags = bytes[state.pos++];
          if (flags !== 0x00 && flags !== 0x01) {
            return {
              ok: false,
              code: "disallowed_memory_flags",
              reason: `unsupported memory limit flags 0x${flags.toString(16)}`,
            };
          }
          const minRes = readLebU32(bytes, state, sectionEnd);
          if (!minRes.ok) return minRes;
          if (minRes.value > 1) {
            return {
              ok: false,
              code: "oversized_memory",
              reason: `imported env.memory min pages ${minRes.value} exceeds 1 (64 KiB)`,
            };
          }
          if (flags === 0x01) {
            const maxRes = readLebU32(bytes, state, sectionEnd);
            if (!maxRes.ok) return maxRes;
            if (maxRes.value > 1 || maxRes.value < minRes.value) {
              return {
                ok: false,
                code: "oversized_memory",
                reason: `imported env.memory max pages ${maxRes.value} exceeds 1 (64 KiB)`,
              };
            }
          }
          hasMemoryImport = true;
        } else {
          return {
            ok: false,
            code: "disallowed_import_kind",
            reason: `disallowed import kind ${kind} for 'env.${fieldRes.value}'`,
          };
        }
      }
      if (state.pos !== sectionEnd) {
        return { ok: false, code: "malformed_import_section", reason: "import section trailing bytes" };
      }
    } else {
      state.pos = sectionEnd;
    }
  }

  return {
    ok: true,
    sizeBytes: bytes.length,
    sha256: sha256Hex(bytes),
    hasMemoryImport,
    importedFuncs,
  };
}

/**
 * Create a clean-room WASM-4 runtime adapter conforming to Contract #3.
 */
export function createWasm4Adapter(systemDescriptor = BUILTIN_SYSTEMS[0]) {
  const descriptor = systemDescriptor;

  let memory = null;
  let memBytes = null;
  let memView = null;
  let instance = null;
  let pinnedRomBytes = null;
  let loadedCartId = null;
  let loadedSha256 = null;
  let disk = new Uint8Array(DISK_BYTES);
  let prevFb = new Uint8Array(FB_BYTES);
  let prevPalette = new Uint32Array(4);
  let rgbaOut = new Uint8Array(WIDTH * HEIGHT * 4);

  let frameCount = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let frameDirty = false;
  let paused = false;
  let loaded = false;
  let lastErrorCode = null;
  let audioEvents = [];
  let traceEntries = [];
  let textDecoder = new TextDecoder("utf-8");

  function setPixel(x, y, color) {
    if (color === 0 || x < 0 || y < 0 || x >= WIDTH || y >= HEIGHT) return;
    const paletteIdx = (color - 1) & 3;
    const idx = y * WIDTH + x;
    const byteIdx = FB_ADDR + (idx >> 2);
    const shift = (idx & 3) << 1;
    memBytes[byteIdx] = (memBytes[byteIdx] & ~(0x03 << shift)) | (paletteIdx << shift);
  }

  function getDrawColors() {
    const dc = memView.getUint16(DRAW_COLORS_ADDR, true);
    return [dc & 0xf, (dc >> 4) & 0xf, (dc >> 8) & 0xf, (dc >> 12) & 0xf];
  }

  function hline(x, y, len) {
    if (len <= 0 || y < 0 || y >= HEIGHT) return;
    const [c0] = getDrawColors();
    if (c0 === 0) return;
    const start = Math.max(0, x);
    const end = Math.min(WIDTH, x + len);
    for (let px = start; px < end; px++) setPixel(px, y, c0);
  }

  function vline(x, y, len) {
    if (len <= 0 || x < 0 || x >= WIDTH) return;
    const [c0] = getDrawColors();
    if (c0 === 0) return;
    const start = Math.max(0, y);
    const end = Math.min(HEIGHT, y + len);
    for (let py = start; py < end; py++) setPixel(x, py, c0);
  }

  function line(x1, y1, x2, y2) {
    const [c0] = getDrawColors();
    if (c0 === 0) return;
    let dx = Math.abs(x2 - x1);
    let dy = -Math.abs(y2 - y1);
    const sx = x1 < x2 ? 1 : -1;
    const sy = y1 < y2 ? 1 : -1;
    let err = dx + dy;
    let cx = x1;
    let cy = y1;
    const maxSteps = WIDTH + HEIGHT + 4096;
    for (let step = 0; step < maxSteps; step++) {
      setPixel(cx, cy, c0);
      if (cx === x2 && cy === y2) break;
      const e2 = 2 * err;
      if (e2 >= dy) {
        err += dy;
        cx += sx;
      }
      if (e2 <= dx) {
        err += dx;
        cy += sy;
      }
    }
  }

  function rect(x, y, width, height) {
    if (width <= 0 || height <= 0) return;
    const [fillColor, strokeColor] = getDrawColors();
    if (fillColor !== 0) {
      const x0 = Math.max(0, x);
      const y0 = Math.max(0, y);
      const x1 = Math.min(WIDTH, x + width);
      const y1 = Math.min(HEIGHT, y + height);
      for (let py = y0; py < y1; py++) {
        for (let px = x0; px < x1; px++) setPixel(px, py, fillColor);
      }
    }
    if (strokeColor !== 0) {
      for (let px = x; px < x + width; px++) {
        setPixel(px, y, strokeColor);
        setPixel(px, y + height - 1, strokeColor);
      }
      for (let py = y + 1; py < y + height - 1; py++) {
        setPixel(x, py, strokeColor);
        setPixel(x + width - 1, py, strokeColor);
      }
    }
  }

  function oval(x, y, width, height) {
    if (width <= 0 || height <= 0) return;
    const [fillColor, strokeColor] = getDrawColors();
    if (fillColor === 0 && strokeColor === 0) return;
    const rx = width / 2;
    const ry = height / 2;
    const cx = x + rx;
    const cy = y + ry;
    const x0 = Math.max(0, x);
    const y0 = Math.max(0, y);
    const x1 = Math.min(WIDTH, x + width);
    const y1 = Math.min(HEIGHT, y + height);
    const irx = Math.max(0, rx - 1);
    const iry = Math.max(0, ry - 1);
    for (let py = y0; py < y1; py++) {
      for (let px = x0; px < x1; px++) {
        const dx = px + 0.5 - cx;
        const dy = py + 0.5 - cy;
        const outer = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
        if (outer <= 1.0) {
          const inner =
            irx > 0 && iry > 0
              ? (dx * dx) / (irx * irx) + (dy * dy) / (iry * iry)
              : 2.0;
          if (inner <= 1.0) {
            if (fillColor !== 0) setPixel(px, py, fillColor);
          } else if (strokeColor !== 0) {
            setPixel(px, py, strokeColor);
          } else if (fillColor !== 0) {
            setPixel(px, py, fillColor);
          }
        }
      }
    }
  }

  function blitSub(ptr, dstX, dstY, width, height, srcX, srcY, stride, flags) {
    if (width <= 0 || height <= 0 || stride <= 0 || ptr < 0 || ptr >= WASM_PAGE_BYTES) return;
    const colors = getDrawColors();
    const bpp2 = (flags & BLIT_2BPP) !== 0;
    const flipX = (flags & BLIT_FLIP_X) !== 0;
    const flipY = (flags & BLIT_FLIP_Y) !== 0;
    const rotate = (flags & BLIT_ROTATE) !== 0;

    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const sx = srcX + x;
        const sy = srcY + y;
        const bitIdx = sy * stride + sx;
        let paletteIdx;
        if (bpp2) {
          const byteOffset = ptr + (bitIdx >> 2);
          if (byteOffset >= WASM_PAGE_BYTES) continue;
          const shift = 6 - ((bitIdx & 3) << 1);
          paletteIdx = (memBytes[byteOffset] >> shift) & 3;
        } else {
          const byteOffset = ptr + (bitIdx >> 3);
          if (byteOffset >= WASM_PAGE_BYTES) continue;
          const shift = 7 - (bitIdx & 7);
          paletteIdx = (memBytes[byteOffset] >> shift) & 1;
        }
        const drawColor = colors[paletteIdx];
        if (drawColor === 0) continue;

        let tx = flipX ? width - 1 - x : x;
        let ty = flipY ? height - 1 - y : y;
        if (rotate) {
          const nx = ty;
          const ny = width - 1 - tx;
          tx = nx;
          ty = ny;
        }
        setPixel(dstX + tx, dstY + ty, drawColor);
      }
    }
  }

  function blit(ptr, dstX, dstY, width, height, flags) {
    blitSub(ptr, dstX, dstY, width, height, 0, 0, width, flags);
  }

  function drawChar(code, x, y) {
    const [fg, bg] = getDrawColors();
    const upper = code >= 0x61 && code <= 0x7a ? code - 0x20 : code;
    const glyph = FONT_5X7[upper] || FONT_5X7[0x3f];
    for (let row = 0; row < 8; row++) {
      const bits = row < 7 ? glyph[row] : 0;
      for (let col = 0; col < 8; col++) {
        const lit = col >= 1 && col <= 5 && ((bits >> (5 - col)) & 1) === 1;
        if (lit) {
          if (fg !== 0) setPixel(x + col, y + row, fg);
        } else if (bg !== 0) {
          setPixel(x + col, y + row, bg);
        }
      }
    }
  }

  function drawString(str, x, y) {
    let cx = x;
    let cy = y;
    for (let i = 0; i < str.length; i++) {
      const ch = str.charCodeAt(i);
      if (ch === 10) {
        cx = x;
        cy += 8;
        continue;
      }
      drawChar(ch, cx, cy);
      cx += 8;
    }
  }

  function readCString(ptr) {
    if (ptr < 0 || ptr >= WASM_PAGE_BYTES) return "";
    let end = ptr;
    const limit = Math.min(WASM_PAGE_BYTES, ptr + MAX_TRACE_BYTES);
    while (end < limit && memBytes[end] !== 0) end++;
    return textDecoder.decode(memBytes.subarray(ptr, end));
  }

  function readSliceString(ptr, len) {
    if (ptr < 0 || len <= 0 || ptr >= WASM_PAGE_BYTES) return "";
    const safeEnd = Math.min(WASM_PAGE_BYTES, ptr + Math.min(len, MAX_TRACE_BYTES));
    return textDecoder.decode(memBytes.subarray(ptr, safeEnd));
  }

  function readUtf16String(ptr, lenBytes) {
    if (ptr < 0 || lenBytes <= 0 || ptr >= WASM_PAGE_BYTES) return "";
    const safeLen = Math.min(lenBytes, MAX_TRACE_BYTES, WASM_PAGE_BYTES - ptr);
    let out = "";
    for (let i = 0; i + 1 < safeLen; i += 2) {
      out += String.fromCharCode(memView.getUint16(ptr + i, true));
    }
    return out;
  }

  function pushTrace(msg) {
    const clipped = msg.length > MAX_TRACE_BYTES ? msg.slice(0, MAX_TRACE_BYTES) : msg;
    traceEntries.push(clipped);
    if (traceEntries.length > MAX_TRACE_ENTRIES) {
      traceEntries.shift();
    }
  }

  function recordTone(frequency, duration, volume, flags) {
    const freq1 = frequency & 0xffff;
    const freq2 = (frequency >>> 16) & 0xffff;
    const ev = {
      frame: frameCount,
      freq1,
      freq2: freq2 || freq1,
      duration: duration >>> 0,
      volume: volume >>> 0,
      channel: flags & 0x03,
      mode: (flags >>> 2) & 0x03,
      pan: (flags >>> 4) & 0x03,
    };
    audioEvents.push(ev);
    if (audioEvents.length > MAX_AUDIO_EVENTS) {
      audioEvents.shift();
    }
  }

  function diskr(destPtr, size) {
    const clamped = Math.max(0, Math.min(DISK_BYTES, size >>> 0));
    if (destPtr < 0 || destPtr + clamped > WASM_PAGE_BYTES) return 0;
    memBytes.set(disk.subarray(0, clamped), destPtr);
    return clamped;
  }

  function diskw(srcPtr, size) {
    const clamped = Math.max(0, Math.min(DISK_BYTES, size >>> 0));
    if (srcPtr < 0 || srcPtr + clamped > WASM_PAGE_BYTES) return 0;
    disk.set(memBytes.subarray(srcPtr, srcPtr + clamped), 0);
    return clamped;
  }

  function buildImports() {
    return {
      env: {
        memory,
        blit,
        blitSub,
        line,
        hline,
        vline,
        oval,
        rect,
        text: (ptr, x, y) => drawString(readCString(ptr >>> 0), x | 0, y | 0),
        textUtf8: (ptr, len, x, y) => drawString(readSliceString(ptr >>> 0, len >>> 0), x | 0, y | 0),
        textUtf16: (ptr, len, x, y) => drawString(readUtf16String(ptr >>> 0, len >>> 0), x | 0, y | 0),
        tone: recordTone,
        diskr,
        diskw,
        trace: (ptr) => pushTrace(readCString(ptr >>> 0)),
        traceUtf8: (ptr, len) => pushTrace(readSliceString(ptr >>> 0, len >>> 0)),
        traceUtf16: (ptr, len) => pushTrace(readUtf16String(ptr >>> 0, len >>> 0)),
        tracef: (ptr) => pushTrace(readCString(ptr >>> 0)),
      },
    };
  }

  function initDefaultRegisters() {
    memBytes.fill(0);
    for (let i = 0; i < 4; i++) {
      memView.setUint32(PALETTE_ADDR + i * 4, DEFAULT_PALETTE[i], true);
    }
    memView.setUint16(DRAW_COLORS_ADDR, 0x1203, true);
    prevFb.fill(0);
    prevPalette.fill(0);
  }

  function checkAndSnapshotDirty() {
    let dirty = false;
    for (let i = 0; i < 4; i++) {
      const p = memView.getUint32(PALETTE_ADDR + i * 4, true);
      if (p !== prevPalette[i]) {
        dirty = true;
        prevPalette[i] = p;
      }
    }
    const fbSlice = memBytes.subarray(FB_ADDR, FB_ADDR + FB_BYTES);
    if (!dirty) {
      for (let i = 0; i < FB_BYTES; i++) {
        if (fbSlice[i] !== prevFb[i]) {
          dirty = true;
          break;
        }
      }
    }
    prevFb.set(fbSlice);
    return dirty;
  }

  function compileAndInstantiate(bytes, { preserveDisk = false } = {}) {
    const startMs = performance.now();
    const validation = validateWasm4Binary(bytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!validation.ok) {
      lastErrorCode = validation.code;
      return validation;
    }

    let mod;
    try {
      mod = new WebAssembly.Module(bytes);
    } catch {
      lastErrorCode = "wasm_compile_error";
      return { ok: false, code: "wasm_compile_error", reason: "WebAssembly compilation failed" };
    }

    // Defense-in-depth import allowlist check via WebAssembly.Module.imports().
    const runtimeImports = WebAssembly.Module.imports(mod);
    for (const imp of runtimeImports) {
      if (imp.module !== "env") {
        lastErrorCode = "disallowed_import_module";
        return {
          ok: false,
          code: "disallowed_import_module",
          reason: `disallowed module import '${imp.module}.${imp.name}'`,
        };
      }
      if (imp.kind === "memory" && imp.name === "memory") continue;
      if (imp.kind === "function" && WASM4_ALLOWED_FUNC_IMPORTS.has(imp.name)) continue;
      lastErrorCode = "disallowed_import";
      return {
        ok: false,
        code: "disallowed_import",
        reason: `disallowed import '${imp.module}.${imp.name}' (${imp.kind})`,
      };
    }

    const exports = WebAssembly.Module.exports(mod);
    const hasStart = exports.some((e) => e.name === "start" && e.kind === "function");
    const hasUpdate = exports.some((e) => e.name === "update" && e.kind === "function");
    if (!hasStart && !hasUpdate) {
      lastErrorCode = "missing_entrypoints";
      return {
        ok: false,
        code: "missing_entrypoints",
        reason: "WASM-4 module must export start() and/or update()",
      };
    }

    memory = new WebAssembly.Memory({ initial: 1, maximum: 1 });
    memBytes = new Uint8Array(memory.buffer);
    memView = new DataView(memory.buffer);
    initDefaultRegisters();
    if (!preserveDisk) {
      disk = new Uint8Array(DISK_BYTES);
    }
    audioEvents = [];
    traceEntries = [];
    frameCount = 0;
    frameMs = 0;
    guestMs = 0;
    abiMs = 0;
    budgetMisses = 0;
    frameDirty = false;
    paused = false;
    lastErrorCode = null;

    try {
      instance = new WebAssembly.Instance(mod, buildImports());
      if (typeof instance.exports.start === "function") {
        instance.exports.start();
      }
    } catch {
      instance = null;
      memory = null;
      memBytes = null;
      memView = null;
      loaded = false;
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: "guest trapped during start()" };
    }

    pinnedRomBytes = new Uint8Array(bytes);
    loadedSha256 = validation.sha256;
    loaded = true;
    frameDirty = checkAndSnapshotDirty();
    loadMs = performance.now() - startMs;
    return { ok: true, sha256: loadedSha256, sizeBytes: bytes.length };
  }

  function executeOneFrame() {
    if (!loaded || !instance) {
      return { ok: false, ran: false, code: "not_loaded", frameCount, frameDirty: false };
    }
    const t0 = performance.now();
    const sysFlags = memBytes[SYSTEM_FLAGS_ADDR];
    if ((sysFlags & SYSTEM_PRESERVE_FRAMEBUFFER) === 0) {
      memBytes.fill(0, FB_ADDR, FB_ADDR + FB_BYTES);
    }
    const tGuest0 = performance.now();
    try {
      if (typeof instance.exports.update === "function") {
        instance.exports.update();
      }
    } catch {
      paused = true;
      lastErrorCode = "wasm_trap";
      return { ok: false, ran: false, code: "wasm_trap", frameCount, frameDirty: false };
    }
    const tGuest1 = performance.now();
    frameCount += 1;
    frameDirty = checkAndSnapshotDirty();
    const tEnd = performance.now();

    guestMs = tGuest1 - tGuest0;
    frameMs = tEnd - t0;
    abiMs = Math.max(0, frameMs - guestMs);
    if (frameMs > BUDGET_MS) {
      budgetMisses += 1;
    }
    return { ok: true, ran: true, frameCount, frameDirty, guestMs, abiMs, frameMs };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) => validateWasm4Binary(bytes, { maxRomBytes: descriptor.limits.maxRomBytes }),
    load(bytes, meta = {}) {
      const res = compileAndInstantiate(bytes, { preserveDisk: false });
      if (res.ok) {
        loadedCartId =
          typeof meta.cartId === "string" && meta.cartId.trim()
            ? meta.cartId.trim()
            : `${descriptor.systemId}/custom`;
      }
      return res;
    },
    runFrame() {
      if (!loaded) return { ok: false, ran: false, code: "not_loaded", frameCount, frameDirty: false };
      if (paused) return { ok: true, ran: false, frameCount, frameDirty: false };
      return executeOneFrame();
    },
    step() {
      // Honest stepMode: "frame" — advances exactly one full frame.
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded) return { ok: false, frameCount };
      return { ok: true, frameCount };
    },
    setInput(input = {}) {
      if (!loaded || !memBytes) return;
      if (typeof input.gamepad1 === "number") memBytes[GAMEPAD1_ADDR] = input.gamepad1 & 0xff;
      if (typeof input.gamepad2 === "number") memBytes[GAMEPAD1_ADDR + 1] = input.gamepad2 & 0xff;
      if (typeof input.gamepad3 === "number") memBytes[GAMEPAD1_ADDR + 2] = input.gamepad3 & 0xff;
      if (typeof input.gamepad4 === "number") memBytes[GAMEPAD1_ADDR + 3] = input.gamepad4 & 0xff;
      if (typeof input.mouseX === "number") memView.setInt16(MOUSE_X_ADDR, input.mouseX | 0, true);
      if (typeof input.mouseY === "number") memView.setInt16(MOUSE_Y_ADDR, input.mouseY | 0, true);
      if (typeof input.mouseButtons === "number") {
        memBytes[MOUSE_BUTTONS_ADDR] = input.mouseButtons & 0xff;
      }
    },
    keyDown(key) {
      if (!loaded || !memBytes) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      memBytes[GAMEPAD1_ADDR] |= mask;
      return true;
    },
    keyUp(key) {
      if (!loaded || !memBytes) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      memBytes[GAMEPAD1_ADDR] &= ~mask;
      return true;
    },
    sendText() {
      // WASM-4 has no text console stdin.
      return { ok: false, reason: "wasm4 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !memBytes) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(WIDTH * HEIGHT * 4), dirty: false };
      }
      const p0 = memView.getUint32(PALETTE_ADDR, true);
      const p1 = memView.getUint32(PALETTE_ADDR + 4, true);
      const p2 = memView.getUint32(PALETTE_ADDR + 8, true);
      const p3 = memView.getUint32(PALETTE_ADDR + 12, true);
      const palR = [(p0 >> 16) & 255, (p1 >> 16) & 255, (p2 >> 16) & 255, (p3 >> 16) & 255];
      const palG = [(p0 >> 8) & 255, (p1 >> 8) & 255, (p2 >> 8) & 255, (p3 >> 8) & 255];
      const palB = [p0 & 255, p1 & 255, p2 & 255, p3 & 255];

      let outIdx = 0;
      for (let i = 0; i < FB_BYTES; i++) {
        const b = memBytes[FB_ADDR + i];
        for (let px = 0; px < 4; px++) {
          const ci = (b >> (px * 2)) & 3;
          rgbaOut[outIdx++] = palR[ci];
          rgbaOut[outIdx++] = palG[ci];
          rgbaOut[outIdx++] = palB[ci];
          rgbaOut[outIdx++] = 255;
        }
      }
      return { width: WIDTH, height: HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    pause() {
      paused = true;
    },
    resume() {
      paused = false;
    },
    resetSameRom({ preserveDisk = true } = {}) {
      if (!pinnedRomBytes) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      return compileAndInstantiate(pinnedRomBytes, { preserveDisk });
    },
    eject() {
      memory = null;
      memBytes = null;
      memView = null;
      instance = null;
      pinnedRomBytes = null;
      loadedCartId = null;
      loadedSha256 = null;
      disk = new Uint8Array(DISK_BYTES);
      prevFb.fill(0);
      prevPalette.fill(0);
      rgbaOut.fill(0);
      audioEvents = [];
      traceEntries = [];
      frameCount = 0;
      frameDirty = false;
      paused = false;
      loaded = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !memBytes || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          memoryBase64: bytesToBase64(memBytes),
          diskBase64: bytesToBase64(disk),
          frameCount,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !memBytes || !loadedSha256) {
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
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported WASM-4 save stateVersion ${envelope.stateVersion}`,
        };
      }
      const p = envelope.payload;
      if (!p || typeof p.memoryBase64 !== "string" || typeof p.diskBase64 !== "string") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload missing memory/disk buffers" };
      }
      let nextMem;
      let nextDisk;
      try {
        nextMem = base64ToBytes(p.memoryBase64);
        nextDisk = base64ToBytes(p.diskBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
      }
      if (nextMem.length !== WASM_PAGE_BYTES || nextDisk.length !== DISK_BYTES) {
        lastErrorCode = "invalid_payload_size";
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: "save memory/disk buffer length mismatch",
        };
      }
      // Atomic copy after all checks pass.
      memBytes.set(nextMem);
      disk.set(nextDisk);
      if (Number.isInteger(p.frameCount) && p.frameCount >= 0) frameCount = p.frameCount;
      if (typeof p.paused === "boolean") paused = p.paused;
      frameDirty = checkAndSnapshotDirty();
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        executionTier: "browser-wasm-sync",
        frameCount,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        budgetMs: BUDGET_MS,
        budgetMisses,
        memoryBytes: memory ? memory.buffer.byteLength : 0,
        frameDirty,
        audioEvents: audioEvents.length,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    // Introspection helpers for tests and host UI (never included in getDiagnostics()).
    getAudioEvents: () => Object.freeze(audioEvents.map((ev) => Object.freeze({ ...ev }))),
    getTraceEntries: () => Object.freeze([...traceEntries]),
    getDiskBuffer: () => new Uint8Array(disk),
  });
}
