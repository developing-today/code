// Clean-room bounded Super Nintendo (SNES) Homebrew adapter (Contract #1-#4).
//
// Executes genuine WDC 65816 LoROM homebrew cartridges (.sfc/.smc) inside an
// import-free Zig 0.16.0 wasm32-freestanding core with 128 KiB WRAM, 64 KiB
// VRAM, 512 B BGR555 CGRAM, 32 KiB SRAM, 256x224 BG1 PPU, and Joypad 1.
// Zero proprietary Nintendo BIOS/ROM/SPC700 bytes.
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict .sfc/.smc LoROM validator with clean 512-byte SMC copier header strip
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Contract #4 Live Debug (getDebugState, readMemory, getVramSnapshot) kept
//   strictly separate from privacy-safe getDiagnostics()

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
} from "../system-registry.mjs";

export const SNES_WIDTH = 256;
export const SNES_HEIGHT = 224;
export const SNES_FB_BYTES = SNES_WIDTH * SNES_HEIGHT * 4; // 229,376
export const SNES_WRAM_BYTES = 131_072; // 128 KiB
export const SNES_VRAM_BYTES = 65_536; // 64 KiB
export const SNES_CGRAM_BYTES = 512; // 256 BGR555 entries
export const SNES_SRAM_BYTES = 32_768; // 32 KiB
export const SNES_MIN_ROM_BYTES = 32_768; // 32 KiB
export const SNES_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const SNES_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const SNES_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const SNES_PAGE_BYTES = 65_536;
export const SNES_CYCLES_PER_FRAME = 59_659;
export const SNES_DEFAULT_MAX_FUEL = 200_000;
export const SNES_MAX_FUEL_PER_FRAME = 2_000_000;
export const SNES_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/snes/core/snes_core.wasm", import.meta.url)
    : null;

export const SNES_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "snes",
  profileId: "snes-homebrew",
  displayName: "Super Nintendo / SNES (Homebrew)",
  runtimeId: "snes-65816-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Super Nintendo Entertainment System (SNES)",
    tier: "homebrew-subset",
    guestFormat: "SNES LoROM homebrew cartridge (.sfc, .smc)",
    scope:
      "Clean-room Zig WASM WDC 65816 + LoROM + 256x224 BG1-BG4/OAM sprites/Mode 7 PPU + full 256-opcode SPC700/S-DSP 8-voice BRR ADPCM + Joypad1 core (128 KiB WRAM, 64 KiB VRAM, 64 KiB ARAM, 512 B BGR555 CGRAM, 32 KiB SRAM, optional 512-byte SMC header stripping). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/snes.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/snes.mjs",
  status: "experimental",
  extensions: [".sfc", ".smc"],
  limits: {
    maxRomBytes: SNES_MAX_ROM_BYTES,
    maxMemoryBytes: SNES_MAX_MEMORY_BYTES,
    maxFuelPerFrame: SNES_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: SNES_WIDTH,
    height: SNES_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-12"],
    stepMode: "instruction",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/angelo-wf/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
    revision: "9db90b86e46a377609305e298dd92d71cd1d4c8a",
    vendorUrl: "https://github.com/developing-today-vendored/LakeSnes/tree/9db90b86e46a377609305e298dd92d71cd1d4c8a",
    licenseUrl: "https://github.com/angelo-wf/LakeSnes/blob/9db90b86e46a377609305e298dd92d71cd1d4c8a/LICENSE.txt",
    noticesPath: "pkgs/id-explorer/platforms/notices/snes.json",
  },
  cabinetRoute: "/try/system/snes/",
});

export const SNES_BUTTON = Object.freeze({
  B: 1 << 0,
  Y: 1 << 1,
  SELECT: 1 << 2,
  START: 1 << 3,
  UP: 1 << 4,
  DOWN: 1 << 5,
  LEFT: 1 << 6,
  RIGHT: 1 << 7,
  A: 1 << 8,
  X: 1 << 9,
  L: 1 << 10,
  R: 1 << 11,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    z: SNES_BUTTON.B,
    Z: SNES_BUTTON.B,
    a: SNES_BUTTON.Y,
    A: SNES_BUTTON.Y,
    Shift: SNES_BUTTON.SELECT,
    Enter: SNES_BUTTON.START,
    ArrowUp: SNES_BUTTON.UP,
    ArrowDown: SNES_BUTTON.DOWN,
    ArrowLeft: SNES_BUTTON.LEFT,
    ArrowRight: SNES_BUTTON.RIGHT,
    x: SNES_BUTTON.A,
    X: SNES_BUTTON.A,
    s: SNES_BUTTON.X,
    S: SNES_BUTTON.X,
    q: SNES_BUTTON.L,
    Q: SNES_BUTTON.L,
    w: SNES_BUTTON.R,
    W: SNES_BUTTON.R,
  })
);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_rom",
  2: "rom_too_large",
  3: "misaligned_rom",
  4: "unsupported_hirom",
  5: "bad_checksum",
  6: "invalid_reset_vector",
  7: "bad_state_header",
  8: "fuel_exhausted",
  9: "invalid_opcode",
  10: "not_loaded",
});

// W3C canonical WASM section ordering (DataCount=12 precedes Code=10).
const WASM_SECTION_ORDER = Object.freeze({
  1: 1, // Type
  2: 2, // Import
  3: 3, // Function
  4: 4, // Table
  5: 5, // Memory
  6: 6, // Global
  7: 7, // Export
  8: 8, // Start
  9: 9, // Element
  12: 10, // DataCount
  10: 11, // Code
  11: 12, // Data
});

const ARRAY_BUFFER_BYTE_LENGTH_GET = Object.getOwnPropertyDescriptor(
  ArrayBuffer.prototype,
  "byteLength"
)?.get;
const ARRAY_BUFFER_DETACHED_GET = Object.getOwnPropertyDescriptor(
  ArrayBuffer.prototype,
  "detached"
)?.get;
const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TYPED_ARRAY_TAG_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  Symbol.toStringTag
)?.get;
const TYPED_ARRAY_BUFFER_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "buffer"
)?.get;
const TYPED_ARRAY_BYTE_OFFSET_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteOffset"
)?.get;
const TYPED_ARRAY_BYTE_LENGTH_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteLength"
)?.get;

function safeErrorMessage(err) {
  try {
    if (err instanceof Error && typeof err.message === "string") return err.message;
    if (typeof err === "string" || typeof err === "number" || typeof err === "boolean") {
      return String(err);
    }
  } catch {
    // fall through
  }
  return "unstringifiable error";
}

function toBytes(input) {
  try {
    if (ArrayBuffer.isView(input) && input instanceof Uint8Array) {
      if (TYPED_ARRAY_TAG_GET && TYPED_ARRAY_TAG_GET.call(input) !== "Uint8Array") return null;
      const obsBuf = input.buffer;
      const realBuf = TYPED_ARRAY_BUFFER_GET ? TYPED_ARRAY_BUFFER_GET.call(input) : obsBuf;
      if (!obsBuf || obsBuf !== realBuf) return null;
      if (Object.getPrototypeOf(realBuf) !== ArrayBuffer.prototype) return null;
      if (obsBuf.detached) return null;
      if (ARRAY_BUFFER_DETACHED_GET && ARRAY_BUFFER_DETACHED_GET.call(realBuf)) return null;
      const realBufLen = ARRAY_BUFFER_BYTE_LENGTH_GET
        ? ARRAY_BUFFER_BYTE_LENGTH_GET.call(realBuf)
        : obsBuf.byteLength;
      if (obsBuf.byteLength !== realBufLen) return null;
      if (input[Symbol.toStringTag] !== "Uint8Array") return null;
      if (obsBuf[Symbol.toStringTag] !== "ArrayBuffer") return null;
      if (typeof input.subarray !== "function" || typeof input.slice !== "function") return null;
      const byteOffset = TYPED_ARRAY_BYTE_OFFSET_GET
        ? TYPED_ARRAY_BYTE_OFFSET_GET.call(input)
        : input.byteOffset;
      const byteLength = TYPED_ARRAY_BYTE_LENGTH_GET
        ? TYPED_ARRAY_BYTE_LENGTH_GET.call(input)
        : input.byteLength;
      if (
        input.byteOffset !== byteOffset ||
        input.byteLength !== byteLength ||
        input.length !== byteLength
      ) {
        return null;
      }
      if (ARRAY_BUFFER_DETACHED_GET && ARRAY_BUFFER_DETACHED_GET.call(realBuf)) return null;
      return new Uint8Array(realBuf, byteOffset, byteLength);
    }
    if (input instanceof ArrayBuffer) {
      if (Object.getPrototypeOf(input) !== ArrayBuffer.prototype) return null;
      const realLen = ARRAY_BUFFER_BYTE_LENGTH_GET
        ? ARRAY_BUFFER_BYTE_LENGTH_GET.call(input)
        : input.byteLength;
      if (input.byteLength !== realLen) return null;
      if (input[Symbol.toStringTag] !== "ArrayBuffer") return null;
      if (typeof input.slice !== "function") return null;
      if (input.detached) return null;
      if (ARRAY_BUFFER_DETACHED_GET && ARRAY_BUFFER_DETACHED_GET.call(input)) return null;
      return new Uint8Array(input);
    }
  } catch {
    return null;
  }
  return null;
}

function sliceWasmBytes(coreObj, ptr, len) {
  try {
    if (!coreObj || !coreObj.memory || !coreObj.memory.buffer) return null;
    const buf = coreObj.memory.buffer;
    if (!(buf instanceof ArrayBuffer) || buf.detached) return null;
    if (!Number.isInteger(ptr) || !Number.isInteger(len) || ptr < 0 || len < 0) return null;
    if (ptr + len > buf.byteLength) return null;
    return new Uint8Array(buf, ptr, len);
  } catch {
    return null;
  }
}

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF inside LEB128 u32" };
    }
    const byte = bytes[state.pos++];
    if (i === 4 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 overflow" };
    }
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) {
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "invalid_leb128", reason: "unterminated LEB128 u32" };
}

function bytesToBase64(bytes) {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let out = "";
  let i = 0;
  for (; i + 2 < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
    out +=
      alphabet[(n >> 18) & 63] +
      alphabet[(n >> 12) & 63] +
      alphabet[(n >> 6) & 63] +
      alphabet[n & 63];
  }
  if (i < bytes.length) {
    const b0 = bytes[i];
    const b1 = i + 1 < bytes.length ? bytes[i + 1] : 0;
    const n = (b0 << 16) | (b1 << 8);
    out += alphabet[(n >> 18) & 63] + alphabet[(n >> 12) & 63];
    out += i + 1 < bytes.length ? alphabet[(n >> 6) & 63] + "=" : "==";
  }
  return out;
}

const B64_LOOKUP = (() => {
  const tbl = new Int16Array(128).fill(-1);
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (let i = 0; i < alphabet.length; i++) tbl[alphabet.charCodeAt(i)] = i;
  return tbl;
})();

function decodeCanonicalBase64(str, expectedByteLen) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) return null;
  const pad = str.endsWith("==") ? 2 : str.endsWith("=") ? 1 : 0;
  const decodedLen = (str.length / 4) * 3 - pad;
  if (expectedByteLen !== undefined && decodedLen !== expectedByteLen) return null;
  const out = new Uint8Array(decodedLen);
  let outIdx = 0;
  for (let i = 0; i < str.length; i += 4) {
    const isLast = i + 4 === str.length;
    const c0 = str.charCodeAt(i);
    const c1 = str.charCodeAt(i + 1);
    const c2 = str.charCodeAt(i + 2);
    const c3 = str.charCodeAt(i + 3);
    if (c0 >= 128 || c1 >= 128 || c2 >= 128 || c3 >= 128) return null;
    const v0 = B64_LOOKUP[c0];
    const v1 = B64_LOOKUP[c1];
    if (v0 < 0 || v1 < 0) return null;
    if (isLast && pad === 2) {
      if (c2 !== 61 || c3 !== 61 || (v1 & 0x0f) !== 0) return null;
      out[outIdx++] = (v0 << 2) | (v1 >> 4);
    } else if (isLast && pad === 1) {
      const v2 = B64_LOOKUP[c2];
      if (v2 < 0 || c3 !== 61 || (v2 & 0x03) !== 0) return null;
      out[outIdx++] = (v0 << 2) | (v1 >> 4);
      out[outIdx++] = ((v1 & 0x0f) << 4) | (v2 >> 2);
    } else {
      const v2 = B64_LOOKUP[c2];
      const v3 = B64_LOOKUP[c3];
      if (v2 < 0 || v3 < 0) return null;
      out[outIdx++] = (v0 << 2) | (v1 >> 4);
      out[outIdx++] = ((v1 & 0x0f) << 4) | (v2 >> 2);
      out[outIdx++] = ((v2 & 0x03) << 6) | v3;
    }
  }
  return out;
}

const FORBIDDEN_ENVELOPE_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const MAX_ENVELOPE_DEPTH = 4;
const MAX_ENVELOPE_NODES = 10_000;

function snapshotPlainValueOnce(val, depth, activeStack, state) {
  if (val === null || typeof val !== "object") {
    if (typeof val === "function" || typeof val === "symbol") {
      return { ok: false, code: "invalid_envelope", reason: "save envelope contains non-data value" };
    }
    return { ok: true, value: val };
  }
  if (depth > MAX_ENVELOPE_DEPTH) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope exceeds maximum nesting depth" };
  }
  if (++state.nodes > MAX_ENVELOPE_NODES) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope exceeds maximum node count" };
  }
  if (activeStack.has(val)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope contains circular reference" };
  }
  let proto;
  try {
    proto = Object.getPrototypeOf(val);
  } catch {
    return { ok: false, code: "invalid_envelope", reason: "save envelope object prototype unreadable" };
  }
  if (proto !== Object.prototype && proto !== null) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must contain plain objects only" };
  }
  activeStack.add(val);
  const out = {};
  try {
    const keys = Object.keys(val);
    for (const k of keys) {
      if (FORBIDDEN_ENVELOPE_KEYS.has(k)) {
        return { ok: false, code: "invalid_envelope", reason: `forbidden key '${k}' in save envelope` };
      }
      const sub = snapshotPlainValueOnce(val[k], depth + 1, activeStack, state);
      if (!sub.ok) return sub;
      out[k] = sub.value;
    }
  } catch (err) {
    return {
      ok: false,
      code: "invalid_envelope",
      reason: `save envelope getter threw: ${safeErrorMessage(err)}`,
    };
  } finally {
    activeStack.delete(val);
  }
  return { ok: true, value: out };
}

/**
 * Pure-JS pre-compile W3C WASM binary validator for SNES core.
 * Rejects import sections (id 2), start sections (id 8), out-of-order/duplicate
 * sections, and unbounded or oversized linear memories.
 */
export function validateSnesCoreWasm(
  input,
  { maxMemoryBytes = SNES_MAX_MEMORY_BYTES, maxCoreBytes = SNES_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / SNES_PAGE_BYTES);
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
        reason: "SNES core WASM must not contain an import section (section 2)",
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
        return {
          ok: false,
          code: "empty_memory_section",
          reason: "WASM memory section must declare one memory entry",
        };
      }
      if (countRes.value > 1 || definedMemory) {
        return {
          ok: false,
          code: "duplicate_memory",
          reason: "multiple WASM memory sections/entries forbidden",
        };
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
      const maxVal = maxRes.value;
      if (minRes.value === 0) {
        return { ok: false, code: "memory_too_small", reason: "WASM memory must be >= 1 page" };
      }
      if (minRes.value > maxPages || maxVal > maxPages || minRes.value > maxVal) {
        return {
          ok: false,
          code: "memory_too_large",
          reason: `WASM memory limits (${minRes.value}..${maxVal} pages) exceed ${maxPages} pages`,
        };
      }
      if (state.pos !== secEnd) {
        return { ok: false, code: "corrupt_section", reason: "memory section trailing bytes" };
      }
      definedMemory = true;
      declaredPages = maxVal;
    }

    state.pos = secEnd;
  }

  if (!definedMemory) {
    return {
      ok: false,
      code: "missing_memory_section",
      reason: "SNES core WASM must declare a bounded linear memory section",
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
 * Strict SNES LoROM (.sfc / .smc) validator.
 * Cleanly strips an optional 512-byte SMC copier header when present.
 */
export function validateSnesRom(
  input,
  {
    maxRomBytes = SNES_MAX_ROM_BYTES,
    profileId = SNES_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const rawBytes = toBytes(input);
  if (!rawBytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (rawBytes.length === 0) {
    return { ok: false, code: "empty_rom", reason: "SNES ROM image is empty" };
  }

  let hasSmcHeader = false;
  let romBytes = rawBytes;
  if (rawBytes.length >= SNES_MIN_ROM_BYTES + 512 && rawBytes.length % 1024 === 512) {
    hasSmcHeader = true;
    romBytes = rawBytes.subarray(512);
  }

  if (romBytes.length < SNES_MIN_ROM_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `SNES ROM size ${romBytes.length} is smaller than 32 KiB minimum`,
    };
  }
  if (romBytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `SNES ROM size ${romBytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (romBytes.length % 32_768 !== 0) {
    return {
      ok: false,
      code: "misaligned_rom",
      reason: `SNES ROM size ${romBytes.length} is not a multiple of 32 KiB`,
    };
  }

  const mapMode = romBytes[0x7fd5];
  if ((mapMode & 0x01) !== 0) {
    return {
      ok: false,
      code: "unsupported_hirom",
      reason: `SNES map mode 0x${mapMode.toString(16).padStart(2, "0")} indicates HiROM; only LoROM is supported`,
    };
  }

  const complement = romBytes[0x7fdc] | (romBytes[0x7fdd] << 8);
  const checksum = romBytes[0x7fde] | (romBytes[0x7fdf] << 8);
  if (((complement ^ checksum) & 0xffff) !== 0xffff) {
    return {
      ok: false,
      code: "bad_checksum",
      reason: `SNES header checksum/complement mismatch (0x${checksum.toString(16).padStart(4, "0")} ^ 0x${complement.toString(16).padStart(4, "0")} != 0xFFFF)`,
    };
  }

  const resetVector = romBytes[0x7ffc] | (romBytes[0x7ffd] << 8);
  if (resetVector < 0x8000) {
    return {
      ok: false,
      code: "invalid_reset_vector",
      reason: `SNES reset vector 0x${resetVector.toString(16).padStart(4, "0")} must be in LoROM space $8000..$FFFF`,
    };
  }

  const decoder = new TextDecoder("ascii", { fatal: false });
  const title = decoder.decode(romBytes.subarray(0x7fc0, 0x7fd5)).trim();

  return {
    ok: true,
    digest: sha256Hex(romBytes),
    sizeBytes: romBytes.length,
    rawSizeBytes: rawBytes.length,
    hasSmcHeader,
    profileId,
    title,
    mapMode,
    checksum,
    complement,
    resetVector,
  };
}

const REQUIRED_WASM_EXPORTS = [
  "plaza_abi_version",
  "snes_reset",
  "snes_load_rom",
  "snes_step_instruction",
  "snes_run_frame",
  "snes_set_input",
  "snes_get_fb_ptr",
  "snes_get_fb_len",
  "snes_get_wram_ptr",
  "snes_get_wram_len",
  "snes_get_vram_ptr",
  "snes_get_vram_len",
  "snes_get_cgram_ptr",
  "snes_get_cgram_len",
  "snes_get_sram_ptr",
  "snes_get_sram_len",
  "snes_get_rom_ptr",
  "snes_get_rom_cap",
  "snes_get_state_ptr",
  "snes_get_state_len",
  "snes_save_state",
  "snes_load_state",
  "snes_get_pc",
  "snes_get_sp",
  "snes_get_flags",
  "snes_get_reg",
  "snes_read_byte",
  "snes_get_cycles",
  "snes_get_cycles_hi",
  "snes_get_frame_count",
  "snes_get_halted",
  "snes_get_last_error",
  "snes_get_fuel_used",
  "snes_get_budget_misses",
  "snes_get_frame_dirty",
];

function instantiateSnesCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateSnesCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile SNES core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `defense-in-depth check rejected ${imports.length} WASM import(s)`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_error",
      reason: `failed to instantiate SNES core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const exports = instance.exports;
  if (!(exports.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "SNES core WASM missing exported memory" };
  }
  for (const name of REQUIRED_WASM_EXPORTS) {
    if (typeof exports[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `SNES core WASM missing export '${name}'` };
    }
  }
  if ((exports.plaza_abi_version() >>> 0) !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "SNES core WASM plaza_abi_version() !== 1" };
  }

  const coreObj = { memory: exports.memory, exports, digest: coreDigest };
  const fbPtr = exports.snes_get_fb_ptr() >>> 0;
  const fbLen = exports.snes_get_fb_len() >>> 0;
  const wramPtr = exports.snes_get_wram_ptr() >>> 0;
  const wramLen = exports.snes_get_wram_len() >>> 0;
  const vramPtr = exports.snes_get_vram_ptr() >>> 0;
  const vramLen = exports.snes_get_vram_len() >>> 0;
  const cgramPtr = exports.snes_get_cgram_ptr() >>> 0;
  const cgramLen = exports.snes_get_cgram_len() >>> 0;
  const sramPtr = exports.snes_get_sram_ptr() >>> 0;
  const sramLen = exports.snes_get_sram_len() >>> 0;
  const romPtr = exports.snes_get_rom_ptr() >>> 0;
  const romCap = exports.snes_get_rom_cap() >>> 0;
  const statePtr = exports.snes_get_state_ptr() >>> 0;
  const stateLen = exports.snes_get_state_len() >>> 0;

  if (
    fbLen !== SNES_FB_BYTES ||
    wramLen !== SNES_WRAM_BYTES ||
    vramLen !== SNES_VRAM_BYTES ||
    cgramLen !== SNES_CGRAM_BYTES ||
    sramLen !== SNES_SRAM_BYTES ||
    !sliceWasmBytes(coreObj, fbPtr, fbLen) ||
    !sliceWasmBytes(coreObj, wramPtr, wramLen) ||
    !sliceWasmBytes(coreObj, vramPtr, vramLen) ||
    !sliceWasmBytes(coreObj, cgramPtr, cgramLen) ||
    !sliceWasmBytes(coreObj, sramPtr, sramLen) ||
    !sliceWasmBytes(coreObj, romPtr, romCap) ||
    !sliceWasmBytes(coreObj, statePtr, stateLen)
  ) {
    return {
      ok: false,
      code: "invalid_buffer_bounds",
      reason: "SNES core WASM buffer pointers/lengths exceed linear memory",
    };
  }

  return { ok: true, core: coreObj };
}

const ALLOWED_SNES_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

/**
 * Create a SNES homebrew adapter instance conforming to Contract #3 & #4.
 */
export function createSnesAdapter(arg = SNES_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createSnesAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = SNES_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;

  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_SNES_OPTION_KEYS.has(key)) {
        throw new Error(
          `Unknown createSnesAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`
        );
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    const rawCore = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCore !== undefined) {
      hasProvidedCoreBytes = true;
      providedCoreBytes = rawCore;
    }
  } else if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    const keys = Object.keys(arg);
    throw new Error(
      `Unknown createSnesAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "snes", "SNES");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  if (!Number.isInteger(maxFuel) || maxFuel < 1 || maxFuel > SNES_MAX_FUEL_PER_FRAME) {
    throw new Error(
      `Invalid SNES system descriptor: limits.maxFuelPerFrame must be an integer in [1, ${SNES_MAX_FUEL_PER_FRAME}]`
    );
  }

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid SNES core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error(
          "Invalid SNES core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module"
        );
      }
      const cloned = new Uint8Array(rawCore);
      const check = validateSnesCoreWasm(cloned, {
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      });
      if (!check.ok) {
        throw new Error(`Invalid SNES core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  const rgbaOut = new Uint8Array(SNES_FB_BYTES);

  let core = null;
  let pinnedRomBytes = null;
  let pinnedCoreBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let inputMask = 0;
  let frameCount = 0;
  let frameDirty = false;
  let lastErrorCode = null;

  function syncFramebufferFromCore() {
    if (!core) return;
    const ptr = core.exports.snes_get_fb_ptr() >>> 0;
    const len = core.exports.snes_get_fb_len() >>> 0;
    const view = sliceWasmBytes(core, ptr, len);
    if (view && len === SNES_FB_BYTES) {
      rgbaOut.set(view);
    }
  }

  function loadIntoFreshCore(romClone, coreBytesToUse) {
    const inst = instantiateSnesCore(coreBytesToUse, descriptor.limits.maxMemoryBytes);
    if (!inst.ok) return inst;
    const nextCore = inst.core;
    const romPtr = nextCore.exports.snes_get_rom_ptr() >>> 0;
    const romCap = nextCore.exports.snes_get_rom_cap() >>> 0;
    if (romClone.length > romCap) {
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${romClone.length} exceeds core buffer capacity ${romCap}`,
      };
    }
    const romView = sliceWasmBytes(nextCore, romPtr, romClone.length);
    if (!romView) {
      return { ok: false, code: "invalid_buffer_bounds", reason: "core ROM buffer inaccessible" };
    }
    romView.set(romClone);
    const rc = nextCore.exports.snes_load_rom(romClone.length) | 0;
    if (rc !== 0) {
      const errCode = CORE_ERROR_CODES[-rc] || "core_load_failed";
      return { ok: false, code: errCode, reason: `SNES core rejected ROM (${errCode})` };
    }
    return { ok: true, core: nextCore };
  }

  function getTotalCycles(c) {
    const lo = c.exports.snes_get_cycles() >>> 0;
    const hi = c.exports.snes_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  return Object.freeze({
    describe() {
      return descriptor;
    },

    validate(bytes) {
      return validateSnesRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
    },

    load(bytes, meta = {}) {
      const romInput = toBytes(bytes);
      if (!romInput) {
        return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
      }
      const romClone = new Uint8Array(romInput);
      const romCheck = validateSnesRom(romClone, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!romCheck.ok) {
        lastErrorCode = romCheck.code;
        return romCheck;
      }

      let coreBytesSource = defaultCoreBytes;
      if (meta && typeof meta === "object") {
        const rawMetaCore =
          meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
        if (rawMetaCore !== undefined) {
          if (rawMetaCore instanceof WebAssembly.Module) {
            coreBytesSource = rawMetaCore;
          } else {
            const metaCore = toBytes(rawMetaCore);
            if (!metaCore) {
              lastErrorCode = "invalid_input";
              return { ok: false, code: "invalid_input", reason: "meta.coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
            }
            coreBytesSource = new Uint8Array(metaCore);
          }
        }
      }
      if (!coreBytesSource) {
        lastErrorCode = "missing_core_wasm";
        return {
          ok: false,
          code: "missing_core_wasm",
          reason: "SNES adapter requires explicit coreWasmBytes or coreWasmModule (via createAdapter or load meta)",
        };
      }

      const clonedCore =
        coreBytesSource instanceof WebAssembly.Module
          ? coreBytesSource
          : new Uint8Array(coreBytesSource);
      const boot = loadIntoFreshCore(romClone, clonedCore);
      if (!boot.ok) {
        lastErrorCode = boot.code;
        return boot;
      }

      // Atomic commit
      core = boot.core;
      pinnedRomBytes = romClone;
      pinnedCoreBytes = clonedCore;
      loadedSha256 = romCheck.digest;
      loadedCartId =
        meta && typeof meta === "object" && typeof meta.cartId === "string" && meta.cartId.length > 0
          ? meta.cartId
          : `snes:${romCheck.digest.slice(0, 12)}`;
      loaded = true;
      paused = false;
      inputMask = 0;
      frameCount = 0;
      frameDirty = true;
      lastErrorCode = null;
      core.exports.snes_set_input(0);
      syncFramebufferFromCore();

      return {
        ok: true,
        digest: romCheck.digest,
        sizeBytes: romCheck.sizeBytes,
        hasSmcHeader: romCheck.hasSmcHeader,
        profileId: descriptor.profileId,
        coreDigest: core.digest,
      };
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount, frameDirty: false, code: "not_loaded", reason: "no ROM loaded" };
      }
      if (paused) {
        return { ok: true, ran: false, frameCount, frameDirty: false };
      }
      core.exports.snes_set_input(inputMask & 0x0fff);
      const rc = core.exports.snes_run_frame(maxFuel) | 0;
      if (rc < 0) {
        const errCode = CORE_ERROR_CODES[-rc] || "execution_error";
        lastErrorCode = errCode;
        return {
          ok: false,
          ran: false,
          frameCount,
          frameDirty: false,
          code: errCode,
          reason: `SNES core execution error (${errCode})`,
        };
      }
      syncFramebufferFromCore();
      frameCount = core.exports.snes_get_frame_count() >>> 0;
      frameDirty = (core.exports.snes_get_frame_dirty() >>> 0) !== 0;
      const fuelUsed = core.exports.snes_get_fuel_used() >>> 0;
      return {
        ok: true,
        ran: true,
        frameCount,
        frameDirty,
        fuelUsed,
      };
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount, frameDirty: false, code: "not_loaded", reason: "no ROM loaded" };
      }
      core.exports.snes_set_input(inputMask & 0x0fff);
      const cyc = core.exports.snes_step_instruction() | 0;
      if (cyc < 0) {
        const errCode = CORE_ERROR_CODES[-cyc] || "execution_error";
        lastErrorCode = errCode;
        return {
          ok: false,
          ran: false,
          frameCount,
          frameDirty: false,
          code: errCode,
          reason: `SNES step error (${errCode})`,
        };
      }
      const pc = core.exports.snes_get_pc() >>> 0;
      const cycles = getTotalCycles(core);
      return {
        ok: true,
        ran: cyc > 0,
        frameCount,
        frameDirty,
        pc,
        cycles,
      };
    },

    tickTimer() {
      return { ok: loaded, frameCount };
    },

    setInput(input) {
      if (input && typeof input === "object" && typeof input.buttons === "number") {
        inputMask = (input.buttons >>> 0) & 0x0fff;
        if (loaded && core) {
          core.exports.snes_set_input(inputMask);
        }
      }
    },

    keyDown(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask | bit) & 0x0fff;
      if (loaded && core) core.exports.snes_set_input(inputMask);
      return true;
    },

    keyUp(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask & ~bit) & 0x0fff;
      if (loaded && core) core.exports.snes_set_input(inputMask);
      return true;
    },

    sendText() {
      return { ok: false, reason: "SNES gamepad machine does not accept text stream input" };
    },

    getFrame() {
      const copy = new Uint8Array(rgbaOut);
      const dirty = frameDirty;
      frameDirty = false;
      return {
        width: SNES_WIDTH,
        height: SNES_HEIGHT,
        rgba: copy,
        dirty,
      };
    },

    getAudioPcm() {
      if (
        !loaded ||
        !core ||
        typeof core.exports.snes_get_audio_ptr !== "function" ||
        typeof core.exports.snes_get_audio_len !== "function" ||
        typeof core.exports.snes_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const frames = core.exports.snes_get_audio_len() >>> 0;
      if (frames === 0) return null;
      const ptr = core.exports.snes_get_audio_ptr() >>> 0;
      const sampleRate = core.exports.snes_get_audio_sample_rate() >>> 0;
      const sampleCount = frames * 2;
      const bytes = sliceWasmBytes(core, ptr, sampleCount * 2);
      if (!bytes) return null;
      const samples = new Int16Array(sampleCount);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      for (let i = 0; i < sampleCount; i += 1) {
        samples[i] = dv.getInt16(i * 2, true);
      }
      return { sampleRate, channels: 2, samples };
    },

    pause() {
      paused = true;
    },

    resume() {
      paused = false;
    },

    resetSameRom() {
      if (!loaded || !pinnedRomBytes || !pinnedCoreBytes) {
        return { ok: false, code: "not_loaded", reason: "no ROM loaded to reset" };
      }
      const boot = loadIntoFreshCore(pinnedRomBytes, pinnedCoreBytes);
      if (!boot.ok) {
        lastErrorCode = boot.code;
        return boot;
      }
      core = boot.core;
      paused = false;
      inputMask = 0;
      frameCount = 0;
      frameDirty = true;
      lastErrorCode = null;
      core.exports.snes_set_input(0);
      syncFramebufferFromCore();
      return { ok: true, digest: loadedSha256 };
    },

    eject() {
      core = null;
      pinnedRomBytes = null;
      pinnedCoreBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loaded = false;
      paused = false;
      inputMask = 0;
      frameCount = 0;
      frameDirty = false;
      lastErrorCode = null;
      rgbaOut.fill(0);
    },

    snapshot() {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no ROM loaded to snapshot" };
      }
      const stateLen = core.exports.snes_save_state() >>> 0;
      const statePtr = core.exports.snes_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView) {
        return { ok: false, code: "snapshot_failed", reason: "unable to read core state buffer" };
      }
      const sramPtr = core.exports.snes_get_sram_ptr() >>> 0;
      const sramLen = core.exports.snes_get_sram_len() >>> 0;
      const sramView = sliceWasmBytes(core, sramPtr, sramLen);
      const sramSha256 = sramView ? sha256Hex(sramView) : "";

      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: bytesToBase64(stateView),
          sramSha256,
          paused,
          inputMask,
        },
      });
      return { ok: true, envelope };
    },

    restore(rawEnvelope) {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no ROM loaded to restore into" };
      }
      const snap = snapshotPlainValueOnce(rawEnvelope, 0, new Set(), { nodes: 0 });
      if (!snap.ok) {
        lastErrorCode = snap.code;
        return snap;
      }
      const envCheck = validateSaveEnvelope(snap.value, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!envCheck.ok) {
        lastErrorCode = envCheck.code || "invalid_envelope";
        return {
          ok: false,
          code: envCheck.code || "invalid_envelope",
          reason: envCheck.reason || "invalid save envelope",
        };
      }
      const env = envCheck.value;
      if (
        env.schema !== "id.vm-save/v1" ||
        env.systemId !== descriptor.systemId ||
        env.profileId !== descriptor.profileId ||
        env.sha256 !== loadedSha256
      ) {
        lastErrorCode = "invalid_envelope";
        return { ok: false, code: "invalid_envelope", reason: "save envelope identity verification failed" };
      }
      if (env.stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return {
          ok: false,
          code: "future_state_version",
          reason: `save stateVersion ${env.stateVersion} is newer than supported 1; preserved unmodified`,
        };
      }
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported SNES save stateVersion ${env.stateVersion}`,
        };
      }

      const payload = env.payload;
      if (!payload || typeof payload !== "object" || typeof payload.stateBase64 !== "string") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload missing stateBase64" };
      }
      const expectedLen = core.exports.snes_get_state_len() >>> 0;
      const decoded = decodeCanonicalBase64(payload.stateBase64, expectedLen);
      if (!decoded) {
        lastErrorCode = "invalid_state_base64";
        return { ok: false, code: "invalid_state_base64", reason: "stateBase64 is malformed or wrong length" };
      }

      // Backup current state for atomic rollback if load_state or SRAM check fails
      const curLen = core.exports.snes_save_state() >>> 0;
      const statePtr = core.exports.snes_get_state_ptr() >>> 0;
      const curView = sliceWasmBytes(core, statePtr, curLen);
      if (!curView) {
        return { ok: false, code: "state_buffer_error", reason: "unable to backup current state" };
      }
      const backupBytes = new Uint8Array(curView);

      const dstView = sliceWasmBytes(core, statePtr, expectedLen);
      if (!dstView) {
        return { ok: false, code: "state_buffer_error", reason: "unable to write target state" };
      }
      dstView.set(decoded);
      const rc = core.exports.snes_load_state(expectedLen) | 0;
      if (rc !== 0) {
        // Atomic rollback
        dstView.set(backupBytes);
        core.exports.snes_load_state(curLen);
        const errCode = CORE_ERROR_CODES[-rc] || "bad_state_header";
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `SNES core rejected save state (${errCode})` };
      }

      // Verify SRAM digest if provided
      if (typeof payload.sramSha256 === "string" && payload.sramSha256.length > 0) {
        const sramPtr = core.exports.snes_get_sram_ptr() >>> 0;
        const sramLen = core.exports.snes_get_sram_len() >>> 0;
        const sramView = sliceWasmBytes(core, sramPtr, sramLen);
        const actualSramSha = sramView ? sha256Hex(sramView) : "";
        if (actualSramSha !== payload.sramSha256) {
          dstView.set(backupBytes);
          core.exports.snes_load_state(curLen);
          lastErrorCode = "sram_checksum_mismatch";
          return {
            ok: false,
            code: "sram_checksum_mismatch",
            reason: "restored SRAM digest does not match envelope sramSha256",
          };
        }
      }

      if (typeof payload.paused === "boolean") paused = payload.paused;
      if (typeof payload.inputMask === "number" && Number.isInteger(payload.inputMask)) {
        inputMask = (payload.inputMask >>> 0) & 0x0fff;
        core.exports.snes_set_input(inputMask);
      }
      frameCount = core.exports.snes_get_frame_count() >>> 0;
      frameDirty = true;
      lastErrorCode = null;
      syncFramebufferFromCore();
      return { ok: true };
    },

    getDiagnostics() {
      return Object.freeze({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        runtimeId: descriptor.runtimeId,
        executionTier: "browser-wasm-sync",
        loaded,
        paused,
        frameCount,
        cycles: loaded && core ? getTotalCycles(core) : 0,
        pc: loaded && core ? core.exports.snes_get_pc() >>> 0 : 0,
        halted: loaded && core ? (core.exports.snes_get_halted() >>> 0) !== 0 : false,
        frameDirty,
        fuelUsed: loaded && core ? core.exports.snes_get_fuel_used() >>> 0 : 0,
        budgetMisses: loaded && core ? core.exports.snes_get_budget_misses() >>> 0 : 0,
        memBytes: loaded && core ? core.memory.buffer.byteLength : 0,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },

    // ---------- M3/M4 Contract #4 Live Debugger (strictly local UI, never in diagnostics) ----------

    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          sp: 0,
          registers: { A: 0, X: 0, Y: 0, SP: 0, D: 0, DBR: 0, PBR: 0, P: 0, E: 1 },
          flags: 0,
          cycleCount: 0,
          frameCount: 0,
          memorySize: SNES_WRAM_BYTES,
          vramSize: SNES_VRAM_BYTES,
          regions: [
            { name: "WRAM", offset: 0, size: SNES_WRAM_BYTES },
            { name: "VRAM", offset: 0, size: SNES_VRAM_BYTES },
            { name: "SRAM", offset: 0, size: SNES_SRAM_BYTES },
          ],
        };
      }
      const pc = core.exports.snes_get_pc() >>> 0;
      const sp = core.exports.snes_get_sp() >>> 0;
      const flags = core.exports.snes_get_flags() >>> 0;
      return {
        pc,
        sp,
        registers: {
          A: core.exports.snes_get_reg(0) >>> 0,
          X: core.exports.snes_get_reg(1) >>> 0,
          Y: core.exports.snes_get_reg(2) >>> 0,
          SP: sp,
          D: core.exports.snes_get_reg(4) >>> 0,
          DBR: core.exports.snes_get_reg(5) >>> 0,
          PBR: core.exports.snes_get_reg(6) >>> 0,
          P: core.exports.snes_get_reg(8) >>> 0,
          E: core.exports.snes_get_reg(9) >>> 0,
        },
        flags,
        cycleCount: getTotalCycles(core),
        frameCount: core.exports.snes_get_frame_count() >>> 0,
        memorySize: SNES_WRAM_BYTES,
        vramSize: SNES_VRAM_BYTES,
        regions: [
          { name: "WRAM", offset: 0, size: SNES_WRAM_BYTES },
          { name: "VRAM", offset: 0, size: SNES_VRAM_BYTES },
          { name: "SRAM", offset: 0, size: SNES_SRAM_BYTES },
        ],
      };
    },

    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const start = Number.isFinite(offset) ? Math.max(0, Math.min(SNES_WRAM_BYTES, Math.trunc(offset))) : 0;
      const reqLen = Number.isFinite(length) ? Math.max(0, Math.trunc(length)) : 0;
      const end = Math.min(SNES_WRAM_BYTES, start + reqLen);
      const count = Math.max(0, end - start);
      if (count === 0) return new Uint8Array(0);
      const wramPtr = core.exports.snes_get_wram_ptr() >>> 0;
      const view = sliceWasmBytes(core, wramPtr + start, count);
      return view ? new Uint8Array(view) : new Uint8Array(0);
    },

    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= SNES_WRAM_BYTES) return false;
      try {
        const wramPtr = core.exports.snes_get_wram_ptr() >>> 0;
        const view = sliceWasmBytes(core, wramPtr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      const palette = [];
      if (loaded && core) {
        const cgPtr = core.exports.snes_get_cgram_ptr() >>> 0;
        const cgView = sliceWasmBytes(core, cgPtr, SNES_CGRAM_BYTES);
        if (cgView) {
          for (let i = 0; i < 256; i++) {
            palette.push(cgView[i * 2] | (cgView[i * 2 + 1] << 8));
          }
        }
      }
      return {
        width: SNES_WIDTH,
        height: SNES_HEIGHT,
        pixels: new Uint8Array(rgbaOut),
        palette,
      };
    },

    getSramBytes() {
      if (!loaded || !core) return new Uint8Array(0);
      const ptr = core.exports.snes_get_sram_ptr() >>> 0;
      const len = core.exports.snes_get_sram_len() >>> 0;
      const view = sliceWasmBytes(core, ptr, len);
      return view ? new Uint8Array(view) : new Uint8Array(0);
    },
  });
}

export function createAdapter(options) {
  if (options === undefined || options === null) {
    return createSnesAdapter();
  }
  if (typeof options !== "object" || Array.isArray(options)) {
    return createSnesAdapter(options);
  }
  const resolved = resolveSingleSystemAdapterDescriptor(
    options,
    "snes",
    "SNES",
    SNES_SYSTEM_DESCRIPTOR
  );
  if (resolved.isDirectDescriptor) {
    return createSnesAdapter(resolved.descriptor);
  }
  for (const key of Object.keys(options)) {
    if (
      key !== "coreWasmModule" &&
      key !== "coreWasmBytes" &&
      key !== "systemDescriptor" &&
      key !== "descriptor" &&
      key !== "systemId" &&
      key !== "seed"
    ) {
      throw new Error(`Unknown createSnesAdapter option '${key}' for SNES adapter`);
    }
  }
  const snesOpts = { systemDescriptor: resolved.descriptor };
  if (options.coreWasmModule !== undefined) {
    snesOpts.coreWasmModule = options.coreWasmModule;
  } else if (options.coreWasmBytes !== undefined) {
    snesOpts.coreWasmBytes = options.coreWasmBytes;
  }
  return createSnesAdapter(snesOpts);
}
