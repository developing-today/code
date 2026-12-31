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
import { createTelemetryCollector } from "../vm-telemetry.mjs";
import {
  DEFAULT_MAX_TABLES,
  DEFAULT_MAX_TABLE_ELEMENTS,
  createInterpretedMemory,
  instantiateWasmInterpreted,
  parseWasmModule,
} from "../wasm-interpreter.mjs";
import {
  BUILTIN_SYSTEMS,
  assertDescriptorForSystem,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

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
export const WASM4_OPTIONAL_TELEMETRY_IMPORT = "id_telemetry_v1";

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
export function validateWasm4Binary(
  input,
  {
    maxRomBytes = MAX_ROM_BYTES,
    maxTables = DEFAULT_MAX_TABLES,
    maxTableElements = DEFAULT_MAX_TABLE_ELEMENTS,
    profileId = BUILTIN_SYSTEMS[0].profileId,
  } = {}
) {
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
  let totalTables = 0;
  let totalTableElements = 0;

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
          if (
            !WASM4_ALLOWED_FUNC_IMPORTS.has(fieldRes.value) &&
            fieldRes.value !== WASM4_OPTIONAL_TELEMETRY_IMPORT
          ) {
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
          if (hasMemoryImport) {
            return {
              ok: false,
              code: "duplicate_memory_import",
              reason: "WASM-4 module must not import env.memory more than once",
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
    } else if (id === 4) {
      // Table section bounds validation (cumulative table count + cumulative elements).
      const countRes = readLebU32(bytes, state, sectionEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > sectionEnd - state.pos) {
        return {
          ok: false,
          code: "malformed_table_section",
          reason: "table section count exceeds section bounds",
        };
      }
      if (totalTables + countRes.value > maxTables) {
        return {
          ok: false,
          code: "oversized_table",
          reason: `table count (${totalTables + countRes.value}) exceeds limit ${maxTables}`,
        };
      }
      for (let i = 0; i < countRes.value; i++) {
        if (state.pos >= sectionEnd) {
          return { ok: false, code: "truncated_table", reason: "unexpected EOF in table descriptor" };
        }
        const elemType = bytes[state.pos++];
        if (elemType !== 0x70) {
          return {
            ok: false,
            code: "unsupported_table_type",
            reason: `unsupported table element type 0x${elemType.toString(16)}`,
          };
        }
        if (state.pos >= sectionEnd) {
          return { ok: false, code: "truncated_limits", reason: "unexpected EOF in table limits" };
        }
        const flags = bytes[state.pos++];
        if (flags !== 0x00 && flags !== 0x01) {
          return {
            ok: false,
            code: "disallowed_table_flags",
            reason: `unsupported table limit flags 0x${flags.toString(16)}`,
          };
        }
        const minRes = readLebU32(bytes, state, sectionEnd);
        if (!minRes.ok) return minRes;
        if (flags === 0x01) {
          const maxRes = readLebU32(bytes, state, sectionEnd);
          if (!maxRes.ok) return maxRes;
          if (maxRes.value < minRes.value) {
            return {
              ok: false,
              code: "invalid_table_limits",
              reason: `table max elements (${maxRes.value}) < min (${minRes.value})`,
            };
          }
        }
        if (minRes.value > maxTableElements || totalTableElements + minRes.value > maxTableElements) {
          return {
            ok: false,
            code: "oversized_table",
            reason: `cumulative table min elements (${totalTableElements + minRes.value}) exceeds limit ${maxTableElements}`,
          };
        }
        totalTables += 1;
        totalTableElements += minRes.value;
      }
      if (state.pos !== sectionEnd) {
        return { ok: false, code: "malformed_table_section", reason: "table section trailing bytes" };
      }
    } else {
      state.pos = sectionEnd;
    }
  }

  return {
    ok: true,
    profileId,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    hasMemoryImport,
    importedFuncs,
  };
}

function isDynamicWasmDisallowedError(err) {
  if (typeof WebAssembly === "undefined" || typeof WebAssembly.Module !== "function") {
    return true;
  }
  const msg = String(err?.message || err || "");
  return (
    /wasm code generation disallowed/i.test(msg) ||
    /dynamic wasm/i.test(msg) ||
    /code generation from strings disallowed/i.test(msg) ||
    /WebAssembly\.Module.*not allowed/i.test(msg)
  );
}

/**
 * Create a clean-room WASM-4 runtime adapter conforming to Contract #3.
 */
export function createWasm4Adapter(systemDescriptor = BUILTIN_SYSTEMS[0], runtimeOptions = {}) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "wasm4", "WASM-4");
  const forceInterpreter = Boolean(
    runtimeOptions && typeof runtimeOptions === "object" && runtimeOptions.forceInterpreter === true,
  );
  const interpreterFuel =
    runtimeOptions && typeof runtimeOptions === "object" && typeof runtimeOptions.fuel === "number"
      ? runtimeOptions.fuel
      : undefined;

  let activeState = null;
  let runtimeEnv = null;
  let pinnedRomBytes = null;
  let loadedCartId = null;
  let loadedSha256 = null;
  let rgbaOut = new Uint8Array(WIDTH * HEIGHT * 4);

  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let frameDirty = false;
  let paused = false;
  let loaded = false;
  let lastErrorCode = null;
  let textDecoder = new TextDecoder("utf-8");

  function createRuntimeEnv(state) {
    function setPixel(x, y, color) {
      if (color === 0 || x < 0 || y < 0 || x >= WIDTH || y >= HEIGHT) return;
      const paletteIdx = (color - 1) & 3;
      const idx = y * WIDTH + x;
      const byteIdx = FB_ADDR + (idx >> 2);
      const shift = (idx & 3) << 1;
      state.memBytes[byteIdx] = (state.memBytes[byteIdx] & ~(0x03 << shift)) | (paletteIdx << shift);
    }

    function getDrawColors() {
      const dc = state.memView.getUint16(DRAW_COLORS_ADDR, true);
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
        const xStart = Math.max(0, x);
        const xEnd = Math.min(WIDTH, x + width);
        const topY = y;
        const botY = y + height - 1;
        if (topY >= 0 && topY < HEIGHT) {
          for (let px = xStart; px < xEnd; px++) setPixel(px, topY, strokeColor);
        }
        if (botY >= 0 && botY < HEIGHT && botY !== topY) {
          for (let px = xStart; px < xEnd; px++) setPixel(px, botY, strokeColor);
        }
        const yStart = Math.max(0, y + 1);
        const yEnd = Math.min(HEIGHT, y + height - 1);
        const leftX = x;
        const rightX = x + width - 1;
        if (leftX >= 0 && leftX < WIDTH) {
          for (let py = yStart; py < yEnd; py++) setPixel(leftX, py, strokeColor);
        }
        if (rightX >= 0 && rightX < WIDTH && rightX !== leftX) {
          for (let py = yStart; py < yEnd; py++) setPixel(rightX, py, strokeColor);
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
      if (
        width <= 0 ||
        height <= 0 ||
        stride <= 0 ||
        ptr < 0 ||
        ptr >= WASM_PAGE_BYTES ||
        srcX < 0 ||
        srcY < 0
      ) {
        return;
      }
      const colors = getDrawColors();
      const bpp2 = (flags & BLIT_2BPP) !== 0;
      if (
        colors[0] === 0 &&
        colors[1] === 0 &&
        (!bpp2 || (colors[2] === 0 && colors[3] === 0))
      ) {
        return;
      }
      const flipX = (flags & BLIT_FLIP_X) !== 0;
      const flipY = (flags & BLIT_FLIP_Y) !== 0;
      const rotate = (flags & BLIT_ROTATE) !== 0;

      // Clip destination coordinates to screen bounds so arbitrarily large
      // width/height values only iterate over visible screen pixels.
      const txMin = Math.max(0, -dstX);
      const tyMin = Math.max(0, -dstY);
      const txMax = Math.min(rotate ? height : width, WIDTH - dstX);
      const tyMax = Math.min(rotate ? width : height, HEIGHT - dstY);
      if (txMin >= txMax || tyMin >= tyMax) return;

      const maxBitIdx = (WASM_PAGE_BYTES - ptr) * (bpp2 ? 4 : 8);

      for (let ty = tyMin; ty < tyMax; ty++) {
        for (let tx = txMin; tx < txMax; tx++) {
          let u = tx;
          let v = ty;
          if (rotate) {
            u = width - 1 - ty;
            v = tx;
          }
          const x = flipX ? width - 1 - u : u;
          const y = flipY ? height - 1 - v : v;
          const sx = srcX + x;
          const sy = srcY + y;
          const bitIdx = sy * stride + sx;
          if (bitIdx < 0 || bitIdx >= maxBitIdx) continue;
          let paletteIdx;
          if (bpp2) {
            const byteOffset = ptr + Math.floor(bitIdx / 4);
            if (byteOffset < 0 || byteOffset >= WASM_PAGE_BYTES) continue;
            const shift = 6 - ((bitIdx & 3) << 1);
            paletteIdx = (state.memBytes[byteOffset] >> shift) & 3;
          } else {
            const byteOffset = ptr + Math.floor(bitIdx / 8);
            if (byteOffset < 0 || byteOffset >= WASM_PAGE_BYTES) continue;
            const shift = 7 - (bitIdx & 7);
            paletteIdx = (state.memBytes[byteOffset] >> shift) & 1;
          }
          const drawColor = colors[paletteIdx];
          if (drawColor === 0) continue;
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
      while (end < limit && state.memBytes[end] !== 0) end++;
      return textDecoder.decode(state.memBytes.subarray(ptr, end));
    }

    function readSliceString(ptr, len) {
      if (ptr < 0 || len <= 0 || ptr >= WASM_PAGE_BYTES) return "";
      const safeEnd = Math.min(WASM_PAGE_BYTES, ptr + Math.min(len, MAX_TRACE_BYTES));
      return textDecoder.decode(state.memBytes.subarray(ptr, safeEnd));
    }

    function readUtf16String(ptr, lenBytes) {
      if (ptr < 0 || lenBytes <= 0 || ptr >= WASM_PAGE_BYTES) return "";
      const safeLen = Math.min(lenBytes, MAX_TRACE_BYTES, WASM_PAGE_BYTES - ptr);
      let out = "";
      for (let i = 0; i + 1 < safeLen; i += 2) {
        out += String.fromCharCode(state.memView.getUint16(ptr + i, true));
      }
      return out;
    }

    function pushTrace(msg) {
      const clipped = msg.length > MAX_TRACE_BYTES ? msg.slice(0, MAX_TRACE_BYTES) : msg;
      state.traceEntries.push(clipped);
      if (state.traceEntries.length > MAX_TRACE_ENTRIES) {
        state.traceEntries.shift();
      }
    }

    function recordTone(frequency, duration, volume, flags) {
      const freq1 = frequency & 0xffff;
      const freq2 = (frequency >>> 16) & 0xffff;
      const ev = {
        frame: state.frameCount,
        freq1,
        freq2: freq2 || freq1,
        duration: duration >>> 0,
        volume: volume >>> 0,
        channel: flags & 0x03,
        mode: (flags >>> 2) & 0x03,
        pan: (flags >>> 4) & 0x03,
      };
      state.audioEvents.push(ev);
      if (state.audioEvents.length > MAX_AUDIO_EVENTS) {
        state.audioEvents.shift();
      }
    }

    function diskr(destPtr, size) {
      const clamped = Math.max(0, Math.min(DISK_BYTES, size >>> 0));
      if (destPtr < 0 || destPtr + clamped > WASM_PAGE_BYTES) return 0;
      state.memBytes.set(state.disk.subarray(0, clamped), destPtr);
      return clamped;
    }

    function diskw(srcPtr, size) {
      const clamped = Math.max(0, Math.min(DISK_BYTES, size >>> 0));
      if (srcPtr < 0 || srcPtr + clamped > WASM_PAGE_BYTES) return 0;
      state.disk.set(state.memBytes.subarray(srcPtr, srcPtr + clamped), 0);
      return clamped;
    }

    const imports = {
      env: {
        memory: state.memory,
        blit,
        blitSub,
        line,
        hline,
        vline,
        oval,
        rect,
        text: (ptr, x, y) => drawString(readCString(ptr >>> 0), x | 0, y | 0),
        textUtf8: (ptr, len, x, y) => {
          if (len <= 0) return;
          drawString(readSliceString(ptr >>> 0, len), x | 0, y | 0);
        },
        textUtf16: (ptr, len, x, y) => {
          if (len <= 0) return;
          drawString(readUtf16String(ptr >>> 0, len), x | 0, y | 0);
        },
        tone: recordTone,
        diskr,
        diskw,
        trace: (ptr) => pushTrace(readCString(ptr >>> 0)),
        traceUtf8: (ptr, len) => {
          if (len <= 0) return;
          pushTrace(readSliceString(ptr >>> 0, len));
        },
        traceUtf16: (ptr, len) => {
          if (len <= 0) return;
          pushTrace(readUtf16String(ptr >>> 0, len));
        },
        tracef: (ptr) => pushTrace(readCString(ptr >>> 0)),
      },
    };

    function initDefaultRegisters() {
      state.memBytes.fill(0);
      for (let i = 0; i < 4; i++) {
        state.memView.setUint32(PALETTE_ADDR + i * 4, DEFAULT_PALETTE[i], true);
      }
      state.memView.setUint16(DRAW_COLORS_ADDR, 0x1203, true);
      state.prevFb.fill(0);
      state.prevPalette.fill(0);
    }

    function checkAndSnapshotDirty() {
      let dirty = false;
      for (let i = 0; i < 4; i++) {
        const p = state.memView.getUint32(PALETTE_ADDR + i * 4, true);
        if (p !== state.prevPalette[i]) {
          dirty = true;
          state.prevPalette[i] = p;
        }
      }
      const fbSlice = state.memBytes.subarray(FB_ADDR, FB_ADDR + FB_BYTES);
      if (!dirty) {
        for (let i = 0; i < FB_BYTES; i++) {
          if (fbSlice[i] !== state.prevFb[i]) {
            dirty = true;
            break;
          }
        }
      }
      state.prevFb.set(fbSlice);
      return dirty;
    }

    return { imports, initDefaultRegisters, checkAndSnapshotDirty };
  }

  function compileAndInstantiate(bytes, { preserveDisk = false } = {}) {
    const startMs = performance.now();
    const validation = validateWasm4Binary(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      profileId: descriptor.profileId,
    });
    if (!validation.ok) {
      lastErrorCode = validation.code;
      return validation;
    }

    let useInterpreter =
      forceInterpreter ||
      typeof WebAssembly === "undefined" ||
      typeof WebAssembly.Module !== "function";
    let mod = null;
    let parsedMod = null;

    if (!useInterpreter) {
      try {
        mod = new WebAssembly.Module(bytes);
      } catch (err) {
        if (isDynamicWasmDisallowedError(err)) {
          useInterpreter = true;
        } else {
          lastErrorCode = "wasm_compile_error";
          return { ok: false, code: "wasm_compile_error", reason: "WebAssembly compilation failed" };
        }
      }
    }

    if (useInterpreter) {
      try {
        parsedMod = parseWasmModule(bytes, {
          maxMemoryPages: 1,
          maxMemories: 1,
          maxTables: DEFAULT_MAX_TABLES,
          maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
        });
      } catch {
        lastErrorCode = "wasm_compile_error";
        return { ok: false, code: "wasm_compile_error", reason: "WebAssembly compilation failed" };
      }
    }

    // Defense-in-depth import allowlist check.
    const runtimeImports = useInterpreter ? parsedMod.imports : WebAssembly.Module.imports(mod);
    let sawMemory = false;
    for (const imp of runtimeImports) {
      if (imp.module !== "env") {
        lastErrorCode = "disallowed_import_module";
        return {
          ok: false,
          code: "disallowed_import_module",
          reason: `disallowed module import '${imp.module}.${imp.name}'`,
        };
      }
      if (imp.kind === "memory" && imp.name === "memory") {
        if (sawMemory) {
          lastErrorCode = "duplicate_memory_import";
          return {
            ok: false,
            code: "duplicate_memory_import",
            reason: "WASM-4 module must not import env.memory more than once",
          };
        }
        sawMemory = true;
        continue;
      }
      if (
        imp.kind === "function" &&
        (WASM4_ALLOWED_FUNC_IMPORTS.has(imp.name) || imp.name === WASM4_OPTIONAL_TELEMETRY_IMPORT)
      ) {
        continue;
      }
      lastErrorCode = "disallowed_import";
      return {
        ok: false,
        code: "disallowed_import",
        reason: `disallowed import '${imp.module}.${imp.name}' (${imp.kind})`,
      };
    }
    const wantsTelemetry = runtimeImports.some(
      (imp) =>
        imp.module === "env" &&
        imp.kind === "function" &&
        imp.name === WASM4_OPTIONAL_TELEMETRY_IMPORT,
    );

    const exports = useInterpreter ? parsedMod.exports : WebAssembly.Module.exports(mod);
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

    // Build all next runtime state in local staging so a trapping start()
    // or instantiation failure leaves any previously loaded cartridge intact.
    let nextMemory;
    if (useInterpreter) {
      nextMemory = createInterpretedMemory(1, 1);
    } else {
      try {
        nextMemory = new WebAssembly.Memory({ initial: 1, maximum: 1 });
      } catch {
        useInterpreter = true;
        parsedMod =
          parsedMod ||
          parseWasmModule(bytes, {
            maxMemoryPages: 1,
            maxMemories: 1,
            maxTables: DEFAULT_MAX_TABLES,
            maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
          });
        nextMemory = createInterpretedMemory(1, 1);
      }
    }
    const telemetry = createTelemetryCollector();
    const nextState = {
      memory: nextMemory,
      memBytes: new Uint8Array(nextMemory.buffer),
      memView: new DataView(nextMemory.buffer),
      instance: null,
      disk: preserveDisk && activeState ? new Uint8Array(activeState.disk) : new Uint8Array(DISK_BYTES),
      prevFb: new Uint8Array(FB_BYTES),
      prevPalette: new Uint32Array(4),
      audioEvents: [],
      traceEntries: [],
      telemetry,
      frameCount: 0,
      interpreted: useInterpreter,
    };
    const nextEnv = createRuntimeEnv(nextState);
    if (wantsTelemetry) {
      nextEnv.imports.env[WASM4_OPTIONAL_TELEMETRY_IMPORT] = (
        kindCode,
        boardId,
        valueLo,
        valueHi = 0,
        aux1 = 0,
      ) => {
        telemetry.pushAbiCall(nextState.frameCount, kindCode, boardId, valueLo, valueHi, aux1, 0, 0);
      };
    }
    nextEnv.initDefaultRegisters();

    try {
      if (useInterpreter) {
        const res = instantiateWasmInterpreted(parsedMod, nextEnv.imports, {
          maxMemoryPages: 1,
          maxMemories: 1,
          maxTables: DEFAULT_MAX_TABLES,
          maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
          ...(interpreterFuel !== undefined ? { fuel: interpreterFuel } : {}),
        });
        nextState.instance = res.instance;
      } else {
        try {
          nextState.instance = new WebAssembly.Instance(mod, nextEnv.imports);
        } catch (err) {
          if (!isDynamicWasmDisallowedError(err)) throw err;
          parsedMod =
            parsedMod ||
            parseWasmModule(bytes, {
              maxMemoryPages: 1,
              maxMemories: 1,
              maxTables: DEFAULT_MAX_TABLES,
              maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
            });
          const res = instantiateWasmInterpreted(parsedMod, nextEnv.imports, {
            maxMemoryPages: 1,
            maxMemories: 1,
            maxTables: DEFAULT_MAX_TABLES,
            maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
            ...(interpreterFuel !== undefined ? { fuel: interpreterFuel } : {}),
          });
          nextState.instance = res.instance;
          nextState.interpreted = true;
        }
      }
      if (typeof nextState.instance.exports.start === "function") {
        nextState.instance.exports.start();
      }
    } catch {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: "guest trapped during start()" };
    }

    const nextDirty = nextEnv.checkAndSnapshotDirty();
    activeState = nextState;
    runtimeEnv = nextEnv;
    pinnedRomBytes = bytes instanceof ArrayBuffer ? new Uint8Array(bytes.slice(0)) : new Uint8Array(bytes);
    loadedSha256 = validation.digest;
    loaded = true;
    frameDirty = nextDirty;
    frameMs = 0;
    guestMs = 0;
    abiMs = 0;
    budgetMisses = 0;
    paused = false;
    lastErrorCode = null;
    loadMs = performance.now() - startMs;
    return { ok: true, digest: loadedSha256, sizeBytes: validation.sizeBytes };
  }

  function executeOneFrame() {
    if (!loaded || !activeState || !activeState.instance || !runtimeEnv) {
      return {
        ok: false,
        ran: false,
        code: "not_loaded",
        frameCount: activeState ? activeState.frameCount : 0,
        frameDirty: false,
      };
    }
    const t0 = performance.now();
    const sysFlags = activeState.memBytes[SYSTEM_FLAGS_ADDR];
    if ((sysFlags & SYSTEM_PRESERVE_FRAMEBUFFER) === 0) {
      activeState.memBytes.fill(0, FB_ADDR, FB_ADDR + FB_BYTES);
    }
    const tGuest0 = performance.now();
    try {
      if (typeof activeState.instance.exports.update === "function") {
        activeState.instance.exports.update();
      }
    } catch {
      paused = true;
      lastErrorCode = "wasm_trap";
      return {
        ok: false,
        ran: false,
        code: "wasm_trap",
        frameCount: activeState.frameCount,
        frameDirty: false,
      };
    }
    const tGuest1 = performance.now();
    activeState.frameCount += 1;
    frameDirty = runtimeEnv.checkAndSnapshotDirty();
    const tEnd = performance.now();

    guestMs = tGuest1 - tGuest0;
    frameMs = tEnd - t0;
    abiMs = Math.max(0, frameMs - guestMs);
    if (frameMs > BUDGET_MS) {
      budgetMisses += 1;
    }
    return {
      ok: true,
      ran: true,
      frameCount: activeState.frameCount,
      frameDirty,
      guestMs,
      abiMs,
      frameMs,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) =>
      validateWasm4Binary(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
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
      if (!loaded || !activeState) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      if (paused) {
        return { ok: true, ran: false, frameCount: activeState.frameCount, frameDirty: false };
      }
      return executeOneFrame();
    },
    step() {
      // Honest stepMode: "frame" — advances exactly one full frame.
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded || !activeState) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: activeState.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !activeState) return;
      const { memBytes, memView } = activeState;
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
      if (!loaded || !activeState) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      activeState.memBytes[GAMEPAD1_ADDR] |= mask;
      return true;
    },
    keyUp(key) {
      if (!loaded || !activeState) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      activeState.memBytes[GAMEPAD1_ADDR] &= ~mask;
      return true;
    },
    sendText() {
      // WASM-4 has no text console stdin.
      return { ok: false, reason: "wasm4 does not accept text stream input" };
    },
    /**
     * Decode the current 160x160 2bpp framebuffer into RGBA pixels.
     * NOTE: The returned `rgba` Uint8Array is a reused scratch buffer;
     * callers that retain frame pixels across frames MUST copy it.
     */
    getFrame() {
      if (!loaded || !activeState) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(WIDTH * HEIGHT * 4), dirty: false };
      }
      const { memBytes, memView } = activeState;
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
    resetSameRom(rawOpts) {
      const { preserveDisk = true } = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
      if (!pinnedRomBytes) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      return compileAndInstantiate(pinnedRomBytes, { preserveDisk });
    },
    eject() {
      activeState = null;
      runtimeEnv = null;
      pinnedRomBytes = null;
      loadedCartId = null;
      loadedSha256 = null;
      rgbaOut.fill(0);
      frameDirty = false;
      paused = false;
      loaded = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !activeState || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          memoryBase64: bytesToBase64(activeState.memBytes),
          diskBase64: bytesToBase64(activeState.disk),
          frameCount: activeState.frameCount,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !activeState || !runtimeEnv || !loadedSha256) {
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
      if (!Number.isInteger(p.frameCount) || p.frameCount < 0) {
        lastErrorCode = "invalid_payload";
        return {
          ok: false,
          code: "invalid_payload",
          reason: "save payload frameCount must be a non-negative integer",
        };
      }
      if (typeof p.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return {
          ok: false,
          code: "invalid_payload",
          reason: "save payload paused must be a boolean",
        };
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
      activeState.memBytes.set(nextMem);
      activeState.disk.set(nextDisk);
      activeState.frameCount = p.frameCount;
      paused = p.paused;
      frameDirty = runtimeEnv.checkAndSnapshotDirty();
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: activeState ? activeState.frameCount : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: 0,
        memBytes: activeState ? activeState.memory.buffer.byteLength : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused,
        frameDirty,
        audioEvents: activeState ? activeState.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    // Introspection helpers for tests and host UI (never included in getDiagnostics()).
    getAudioEvents: () =>
      Object.freeze(
        activeState ? activeState.audioEvents.map((ev) => Object.freeze({ ...ev })) : []
      ),
    getTraceEntries: () => Object.freeze(activeState ? [...activeState.traceEntries] : []),
    getTelemetryEvents: () =>
      activeState && activeState.telemetry ? activeState.telemetry.list() : Object.freeze([]),
    getDiskBuffer: () =>
      activeState ? new Uint8Array(activeState.disk) : new Uint8Array(DISK_BYTES),
    getDebugState() {
      if (!loaded || !activeState) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: FB_BYTES,
          regions: [],
        };
      }
      const memSize =
        activeState.memory && activeState.memory.buffer && !activeState.memory.buffer.detached
          ? activeState.memory.buffer.byteLength
          : 0;
      const sysFlags = activeState.memBytes[SYSTEM_FLAGS_ADDR] ?? 0;
      return {
        pc: 0,
        registers: {
          DRAW_COLORS: activeState.memView.getUint16(DRAW_COLORS_ADDR, true),
          GAMEPAD1: activeState.memBytes[GAMEPAD1_ADDR] ?? 0,
          MOUSE_X: activeState.memView.getInt16(MOUSE_X_ADDR, true),
          MOUSE_Y: activeState.memView.getInt16(MOUSE_Y_ADDR, true),
          MOUSE_BTN: activeState.memBytes[MOUSE_BUTTONS_ADDR] ?? 0,
          SYSTEM_FLAGS: sysFlags,
        },
        flags: {
          preserveFramebuffer: (sysFlags & SYSTEM_PRESERVE_FRAMEBUFFER) !== 0,
          paused,
        },
        cycleCount: 0,
        frameCount: activeState.frameCount,
        memorySize: memSize,
        vramSize: FB_BYTES,
        regions: [
          { name: "io_palette", offset: 0x0000, size: Math.min(FB_ADDR, memSize) },
          { name: "framebuffer", offset: FB_ADDR, size: Math.min(FB_BYTES, Math.max(0, memSize - FB_ADDR)) },
          {
            name: "user_ram",
            offset: FB_ADDR + FB_BYTES,
            size: Math.max(0, memSize - (FB_ADDR + FB_BYTES)),
          },
        ],
      };
    },
    readMemory(offset, length) {
      if (
        !loaded ||
        !activeState ||
        !activeState.memory ||
        !activeState.memory.buffer ||
        activeState.memory.buffer.detached
      ) {
        return new Uint8Array(0);
      }
      const totalSize = activeState.memory.buffer.byteLength;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return new Uint8Array(activeState.memory.buffer).slice(start, end);
    },
    writeMemory(offset, byte) {
      if (
        !loaded ||
        !activeState ||
        !activeState.memory ||
        !activeState.memory.buffer ||
        activeState.memory.buffer.detached
      ) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      const totalSize = activeState.memory.buffer.byteLength;
      if (offset < 0 || offset >= totalSize) return false;
      new Uint8Array(activeState.memory.buffer)[offset] = byte & 0xff;
      return true;
    },
    getVramSnapshot() {
      if (!loaded || !activeState) {
        return { width: WIDTH, height: HEIGHT, pixels: new Uint8Array(0), palette: [] };
      }
      const palette = [];
      for (let i = 0; i < 4; i++) {
        palette.push(activeState.memView.getUint32(PALETTE_ADDR + i * 4, true) & 0xffffff);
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
    "wasm4",
    "WASM-4",
    BUILTIN_SYSTEMS[0],
  );
  const runtimeOptions =
    options && typeof options === "object" && !Array.isArray(options)
      ? {
          forceInterpreter: options.forceInterpreter === true,
          ...(typeof options.fuel === "number" ? { fuel: options.fuel } : {}),
        }
      : {};
  return createWasm4Adapter(descriptor, runtimeOptions);
}
