// Clean-room bounded Nintendo 64 (MIPS R4300i) Homebrew adapter.
//
// Executes genuine big-endian MIPS R4300i homebrew .z64 ROMs inside an
// import-free Zig 0.16.0 wasm32-freestanding core with firmware-free HLE boot
// (zero proprietary Nintendo IPL3 or CIC-NUS-6102 bytes).
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict .z64 ROM header validator (size, 0x80371240 big-endian magic,
//   explicit rejection of .v64/.n64 byte orders, valid KSEG0 entry point)
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Contract #4 Live Debug inspection (getDebugState, readMemory, getVramSnapshot)
//   kept strictly separate from low-cardinality privacy-safe getDiagnostics()

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  defaultRegistry,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const N64_WIDTH = 320;
export const N64_HEIGHT = 240;
export const N64_FB_BYTES = N64_WIDTH * N64_HEIGHT * 4; // 307,200
export const N64_RDRAM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const N64_MIN_ROM_BYTES = 4096;
export const N64_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const N64_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const N64_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const N64_PAGE_BYTES = 65_536;
export const N64_CYCLES_PER_FRAME = 300_000;
export const N64_DEFAULT_MAX_FUEL = 300_000;
export const N64_MAX_FUEL_PER_FRAME = 1_000_000;
export const N64_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/n64/core/n64_core.wasm", import.meta.url)
    : null;

const BUDGET_MS = 1000 / 60;

export const N64_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "n64",
  profileId: "n64-homebrew",
  displayName: "Nintendo 64 (Homebrew)",
  runtimeId: "n64-r4300i-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Nintendo 64",
    tier: "homebrew-subset",
    guestFormat: "Nintendo 64 big-endian homebrew ROM (.z64)",
    scope:
      "Clean-room Zig WASM MIPS R4300i big-endian + CP0/TLB + COP1 FPU + RSP + RDP + PI DMA firmware-free HLE core (4 MiB RDRAM, 320x240 VI RGBA5551/RGBA8888 framebuffer, AI RDRAM stereo PCM DMA, SI/PIF Controller 1 MMIO, zero Nintendo IPL3/CIC bytes). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/n64.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/n64.mjs",
  status: "experimental",
  extensions: [".z64"],
  limits: {
    maxRomBytes: N64_MAX_ROM_BYTES,
    maxMemoryBytes: N64_MAX_MEMORY_BYTES,
    maxFuelPerFrame: N64_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: N64_WIDTH,
    height: N64_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-14"],
    stepMode: "instruction",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: defaultRegistry.get("n64").license,
  cabinetRoute: "/try/system/n64/",
});

export const N64_BUTTON = Object.freeze({
  A: 0x8000,
  B: 0x4000,
  Z: 0x2000,
  START: 0x1000,
  D_UP: 0x0800,
  D_DOWN: 0x0400,
  D_LEFT: 0x0200,
  D_RIGHT: 0x0100,
  L: 0x0020,
  R: 0x0010,
  C_UP: 0x0008,
  C_DOWN: 0x0004,
  C_LEFT: 0x0002,
  C_RIGHT: 0x0001,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    z: N64_BUTTON.A,
    Z: N64_BUTTON.A,
    x: N64_BUTTON.B,
    X: N64_BUTTON.B,
    c: N64_BUTTON.Z,
    C: N64_BUTTON.Z,
    Enter: N64_BUTTON.START,
    ArrowUp: N64_BUTTON.D_UP,
    ArrowDown: N64_BUTTON.D_DOWN,
    ArrowLeft: N64_BUTTON.D_LEFT,
    ArrowRight: N64_BUTTON.D_RIGHT,
    q: N64_BUTTON.L,
    Q: N64_BUTTON.L,
    e: N64_BUTTON.R,
    E: N64_BUTTON.R,
    i: N64_BUTTON.C_UP,
    I: N64_BUTTON.C_UP,
    k: N64_BUTTON.C_DOWN,
    K: N64_BUTTON.C_DOWN,
    j: N64_BUTTON.C_LEFT,
    J: N64_BUTTON.C_LEFT,
    l: N64_BUTTON.C_RIGHT,
    L: N64_BUTTON.C_RIGHT,
  })
);

const MIPS_REG_NAMES = Object.freeze([
  "zero", "at", "v0", "v1", "a0", "a1", "a2", "a3",
  "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7",
  "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7",
  "t8", "t9", "k0", "k1", "gp", "sp", "fp", "ra",
]);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "empty_rom",
  2: "truncated_rom",
  3: "rom_too_large",
  4: "misaligned_rom",
  5: "unsupported_byte_order",
  6: "bad_magic",
  7: "invalid_entry_point",
  8: "bad_state_header",
  9: "fuel_exhausted",
  10: "unimplemented_opcode",
  11: "not_loaded",
});

// Canonical W3C WASM section order (DataCount=12 precedes Code=10)
const WASM_SECTION_ORDER = Object.freeze({
  1: 1, 2: 2, 3: 3, 4: 4, 5: 5, 6: 6, 7: 7, 8: 8, 9: 9, 12: 10, 10: 11, 11: 12,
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

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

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
      if (TYPED_ARRAY_TAG_GET && TYPED_ARRAY_TAG_GET.call(input) !== "Uint8Array") {
        return null;
      }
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
      const byteOffset = TYPED_ARRAY_BYTE_OFFSET_GET
        ? TYPED_ARRAY_BYTE_OFFSET_GET.call(input)
        : input.byteOffset;
      const byteLength = TYPED_ARRAY_BYTE_LENGTH_GET
        ? TYPED_ARRAY_BYTE_LENGTH_GET.call(input)
        : input.byteLength;
      if (
        input.byteOffset !== byteOffset ||
        input.byteLength !== byteLength ||
        byteOffset < 0 ||
        byteLength < 0 ||
        byteOffset + byteLength > realBufLen
      ) {
        return null;
      }
      return new Uint8Array(realBuf, byteOffset, byteLength);
    }
    if (input instanceof ArrayBuffer) {
      if (Object.getPrototypeOf(input) !== ArrayBuffer.prototype) return null;
      if (input.detached) return null;
      if (ARRAY_BUFFER_DETACHED_GET && ARRAY_BUFFER_DETACHED_GET.call(input)) return null;
      const realLen = ARRAY_BUFFER_BYTE_LENGTH_GET
        ? ARRAY_BUFFER_BYTE_LENGTH_GET.call(input)
        : input.byteLength;
      if (input.byteLength !== realLen) return null;
      if (input[Symbol.toStringTag] !== "ArrayBuffer") return null;
      return new Uint8Array(input, 0, realLen);
    }
  } catch {
    return null;
  }
  return null;
}

function cloneBytes(bytes) {
  const out = new Uint8Array(bytes.length);
  out.set(bytes);
  return out;
}

const B64_ALPHABET =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_LOOKUP = (() => {
  const tbl = new Int16Array(128).fill(-1);
  for (let i = 0; i < B64_ALPHABET.length; i += 1) {
    tbl[B64_ALPHABET.charCodeAt(i)] = i;
  }
  return tbl;
})();

const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;

function encodeBase64(bytes) {
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(
      NativeBufferFrom(bytes.buffer, bytes.byteOffset, bytes.byteLength),
      "base64",
    );
  }
  const CHUNK = 0x8000;
  const chunks = [];
  for (let i = 0; i < bytes.length; i += CHUNK) {
    chunks.push(String.fromCharCode.apply(null, bytes.subarray(i, Math.min(bytes.length, i + CHUNK))));
  }
  return btoa(chunks.join(""));
}

function decodeCanonicalBase64(str, expectedBytes) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) {
    return null;
  }
  let pad = 0;
  if (str.charCodeAt(str.length - 1) === 61) pad += 1;
  if (str.charCodeAt(str.length - 2) === 61) pad += 1;
  const outLen = (str.length >>> 2) * 3 - pad;
  if (outLen !== expectedBytes) return null;
  if (NativeBufferFrom && NativeBufferToString) {
    // Buffer's decoder alone accepts alternate alphabets and stray padding.
    // Require the exact canonical spelling before touching the state buffer.
    const bytes = NativeBufferFrom(str, "base64");
    if (bytes.byteLength !== outLen || NativeBufferToString.call(bytes, "base64") !== str) return null;
    return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  const out = new Uint8Array(outLen);
  let outPos = 0;
  for (let i = 0; i < str.length; i += 4) {
    const c0 = str.charCodeAt(i);
    const c1 = str.charCodeAt(i + 1);
    const c2 = str.charCodeAt(i + 2);
    const c3 = str.charCodeAt(i + 3);
    const isLast = i + 4 === str.length;

    if (c0 >= 128 || c1 >= 128) return null;
    const v0 = B64_LOOKUP[c0];
    const v1 = B64_LOOKUP[c1];
    if (v0 < 0 || v1 < 0) return null;

    let v2 = 0;
    let v3 = 0;
    if (c2 === 61) {
      if (!isLast || c3 !== 61) return null;
      if ((v1 & 0x0f) !== 0) return null; // non-canonical trailing bits
      out[outPos++] = (v0 << 2) | (v1 >>> 4);
      break;
    }
    if (c2 >= 128 || (v2 = B64_LOOKUP[c2]) < 0) return null;
    if (c3 === 61) {
      if (!isLast) return null;
      if ((v2 & 0x03) !== 0) return null; // non-canonical trailing bits
      out[outPos++] = (v0 << 2) | (v1 >>> 4);
      out[outPos++] = ((v1 & 0x0f) << 4) | (v2 >>> 2);
      break;
    }
    if (c3 >= 128 || (v3 = B64_LOOKUP[c3]) < 0) return null;
    out[outPos++] = (v0 << 2) | (v1 >>> 4);
    out[outPos++] = ((v1 & 0x0f) << 4) | (v2 >>> 2);
    out[outPos++] = ((v2 & 0x03) << 6) | v3;
  }
  return out;
}

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i += 1) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "truncated LEB128 integer" };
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
  return { ok: false, code: "invalid_leb128", reason: "LEB128 exceeds 5 bytes" };
}

/**
 * Pure-JS pre-compile validator for the N64 WASM core binary.
 * Requires binary size <= maxCoreBytes, strictly import-free WASM (no secId === 2),
 * no start section (secId === 8), no unknown section IDs (> 12), canonical W3C
 * section ordering without duplicates, and exactly one bounded memory section
 * with max limit within maxMemoryBytes.
 */
export function validateN64CoreWasm(
  input,
  { maxMemoryBytes = N64_MAX_MEMORY_BYTES, maxCoreBytes = N64_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / N64_PAGE_BYTES);
  const state = { pos: 8 };
  let definedMemory = false;
  let declaredPages = 0;
  let lastSectionOrder = 0;
  const seenSections = new Set();

  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
    if (secId > 12) {
      return {
        ok: false,
        code: "invalid_section_id",
        reason: `unknown WASM section id ${secId}`,
      };
    }
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = state.pos + sizeRes.value;
    if (secEnd > bytes.length) {
      return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    }

    if (secId === 8) {
      return {
        ok: false,
        code: "start_section_forbidden",
        reason: "WASM start section is forbidden",
      };
    }
    if (secId === 2) {
      return {
        ok: false,
        code: "imports_forbidden",
        reason: "N64 core WASM must not contain an import section (section 2)",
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
      reason: "N64 core WASM must declare a bounded linear memory section",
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
 * Strict Nintendo 64 big-endian .z64 ROM validator.
 * Rejects empty, truncated (< 4096 B), oversized (> maxRomBytes), misaligned,
 * byte-swapped .v64, little-endian .n64, bad magic, and invalid KSEG0 entry points.
 * Does NOT require any proprietary Nintendo IPL3 or CIC bytes.
 */
export function validateN64Rom(
  input,
  {
    maxRomBytes = N64_MAX_ROM_BYTES,
    profileId = N64_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_rom", reason: "N64 .z64 ROM is empty" };
  }
  if (bytes.length < N64_MIN_ROM_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `N64 .z64 ROM is ${bytes.length} bytes (minimum ${N64_MIN_ROM_BYTES} bytes)`,
    };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `N64 .z64 ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if ((bytes.length & 3) !== 0) {
    return {
      ok: false,
      code: "misaligned_rom",
      reason: "N64 .z64 ROM length must be 32-bit word aligned",
    };
  }

  const b0 = bytes[0];
  const b1 = bytes[1];
  const b2 = bytes[2];
  const b3 = bytes[3];

  if (b0 === 0x37 && b1 === 0x80 && b2 === 0x40 && b3 === 0x12) {
    return {
      ok: false,
      code: "unsupported_byte_order",
      reason: "Byte-swapped .v64 ROMs are unsupported; provide big-endian .z64",
    };
  }
  if (b0 === 0x40 && b1 === 0x12 && b2 === 0x37 && b3 === 0x80) {
    return {
      ok: false,
      code: "unsupported_byte_order",
      reason: "Little-endian .n64 ROMs are unsupported; provide big-endian .z64",
    };
  }
  if (b0 !== 0x80 || b1 !== 0x37 || b2 !== 0x12 || b3 !== 0x40) {
    return {
      ok: false,
      code: "bad_magic",
      reason: "Invalid .z64 magic header (expected 0x80371240)",
    };
  }

  const entryPoint =
    ((bytes[8] << 24) | (bytes[9] << 16) | (bytes[10] << 8) | bytes[11]) >>> 0;
  if ((entryPoint & 3) !== 0 || entryPoint < 0x80000400 || entryPoint > 0x803ffffc) {
    return {
      ok: false,
      code: "invalid_entry_point",
      reason: `Entry point 0x${entryPoint.toString(16)} must be 4-byte aligned in KSEG0 RDRAM (0x80000400..0x803FFFFC)`,
    };
  }

  const entryPhys = entryPoint & 0x003fffff;
  const payloadLen = bytes.length - N64_MIN_ROM_BYTES;
  if (entryPhys + payloadLen > N64_RDRAM_BYTES) {
    return {
      ok: false,
      code: "invalid_entry_point",
      reason: "ROM payload at entry point overflows 4 MiB RDRAM",
    };
  }

  let title = "";
  for (let i = 0x20; i < 0x34; i += 1) {
    const ch = bytes[i];
    title += ch >= 0x20 && ch <= 0x7e ? String.fromCharCode(ch) : " ";
  }
  title = title.trim();

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
    entryPoint,
    title,
  };
}

const REQUIRED_WASM_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "n64_reset",
  "n64_load_rom",
  "n64_step_instruction",
  "n64_run_frame",
  "n64_set_input",
  "n64_get_fb_ptr",
  "n64_get_fb_len",
  "n64_get_rdram_ptr",
  "n64_get_rdram_len",
  "n64_get_rom_ptr",
  "n64_get_rom_cap",
  "n64_get_state_ptr",
  "n64_get_state_len",
  "n64_save_state",
  "n64_load_state",
  "n64_read_byte",
  "n64_get_pc",
  "n64_get_sp",
  "n64_get_hi",
  "n64_get_lo",
  "n64_get_reg",
  "n64_get_vi_ctrl",
  "n64_get_vi_origin",
  "n64_get_vi_width",
  "n64_get_vi_current",
  "n64_get_cycles",
  "n64_get_cycles_hi",
  "n64_get_frame_count",
  "n64_get_halted",
  "n64_get_last_error",
  "n64_get_fuel_used",
  "n64_get_budget_misses",
  "n64_get_frame_dirty",
]);

function sliceWasmBytes(core, ptr, len) {
  const mem = core?.exports?.memory;
  if (!(mem instanceof WebAssembly.Memory)) return null;
  const buf = mem.buffer;
  if (ptr < 0 || len < 0 || ptr + len > buf.byteLength) return null;
  return new Uint8Array(buf, ptr, len);
}

function instantiateN64Core(wasmSource, maxMemoryBytes) {
  const isPrecomp = wasmSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const pre = validateN64CoreWasm(wasmSource, { maxMemoryBytes });
    if (!pre.ok) return pre;
    coreDigest = pre.digest;
  }

  let mod;
  try {
    mod = isPrecomp ? wasmSource : new WebAssembly.Module(wasmSource);
  } catch (err) {
    return {
      ok: false,
      code: "wasm_compile_failed",
      reason: `Failed to compile N64 core WASM: ${safeErrorMessage(err)}`,
    };
  }

  // Defense-in-depth post-compile zero-import enforcement
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `N64 core WASM must have 0 imports (found ${imports.length})`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_failed",
      reason: `Failed to instantiate N64 core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const exports = instance.exports;
  if (!(exports.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "WASM core must export linear memory" };
  }
  if (exports.memory.buffer.byteLength > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `WASM linear memory ${exports.memory.buffer.byteLength} exceeds ${maxMemoryBytes}`,
    };
  }

  for (const name of REQUIRED_WASM_EXPORTS) {
    if (typeof exports[name] !== "function") {
      return {
        ok: false,
        code: "missing_export",
        reason: `N64 core WASM missing required export '${name}'`,
      };
    }
  }

  if ((exports.plaza_abi_version() >>> 0) !== 1) {
    return {
      ok: false,
      code: "unsupported_abi_version",
      reason: "N64 core WASM plaza_abi_version() must return 1",
    };
  }

  const fbPtr = exports.n64_get_fb_ptr() >>> 0;
  const fbLen = exports.n64_get_fb_len() >>> 0;
  const rdramPtr = exports.n64_get_rdram_ptr() >>> 0;
  const rdramLen = exports.n64_get_rdram_len() >>> 0;
  const romPtr = exports.n64_get_rom_ptr() >>> 0;
  const romCap = exports.n64_get_rom_cap() >>> 0;
  const statePtr = exports.n64_get_state_ptr() >>> 0;
  const stateLen = exports.n64_get_state_len() >>> 0;

  if (fbLen !== N64_FB_BYTES || rdramLen !== N64_RDRAM_BYTES || romCap < N64_MIN_ROM_BYTES || stateLen < 256) {
    return {
      ok: false,
      code: "invalid_abi_layout",
      reason: "N64 core WASM reported invalid buffer sizes",
    };
  }
  if (
    !sliceWasmBytes(instance, fbPtr, fbLen) ||
    !sliceWasmBytes(instance, rdramPtr, rdramLen) ||
    !sliceWasmBytes(instance, romPtr, romCap) ||
    !sliceWasmBytes(instance, statePtr, stateLen)
  ) {
    return {
      ok: false,
      code: "invalid_abi_bounds",
      reason: "N64 core WASM buffer pointers exceed linear memory bounds",
    };
  }

  const hasAudio =
    typeof exports.n64_get_audio_ptr === "function" &&
    typeof exports.n64_get_audio_len === "function" &&
    typeof exports.n64_get_audio_sample_rate === "function";
  const dmemPtr =
    typeof exports.n64_get_dmem_ptr === "function" ? exports.n64_get_dmem_ptr() >>> 0 : null;
  const imemPtr =
    typeof exports.n64_get_imem_ptr === "function" ? exports.n64_get_imem_ptr() >>> 0 : null;

  return {
    ok: true,
    instance,
    coreDigest,
    fbPtr,
    fbLen,
    rdramPtr,
    rdramLen,
    dmemPtr,
    imemPtr,
    romPtr,
    romCap,
    statePtr,
    stateLen,
    hasAudio,
  };
}

function mapCoreError(rc) {
  const codeNum = rc < 0 ? -rc : rc;
  return CORE_ERROR_CODES[codeNum] ?? "core_error";
}

function snapshotRestoreEnvelopeOnce(envelope) {
  if (!envelope || typeof envelope !== "object" || Array.isArray(envelope)) {
    return null;
  }
  try {
    const rawPayload = envelope.payload;
    if (!rawPayload || typeof rawPayload !== "object" || Array.isArray(rawPayload)) {
      return null;
    }
    return {
      schema: envelope.schema,
      systemId: envelope.systemId,
      profileId: envelope.profileId,
      cartId: envelope.cartId,
      sha256: envelope.sha256,
      stateVersion: envelope.stateVersion,
      createdAt: envelope.createdAt,
      payload: {
        stateBase64: rawPayload.stateBase64,
        paused: rawPayload.paused,
        inputMask: rawPayload.inputMask,
      },
    };
  } catch {
    return null;
  }
}

export function createN64Adapter(arg) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    arg,
    "n64",
    "N64",
    N64_SYSTEM_DESCRIPTOR
  );

  let configuredCoreBytes = null;
  if (arg && typeof arg === "object" && !Array.isArray(arg)) {
    const rawCore =
      "coreWasmModule" in arg && arg.coreWasmModule !== undefined
        ? arg.coreWasmModule
        : "coreWasmBytes" in arg
          ? arg.coreWasmBytes
          : undefined;
    if (rawCore !== undefined && rawCore !== null) {
      if (rawCore instanceof WebAssembly.Module) {
        if (WebAssembly.Module.imports(rawCore).length !== 0) {
          throw new Error("N64 core WASM module must have 0 imports");
        }
        configuredCoreBytes = rawCore;
      } else {
        const b = toBytes(rawCore);
        if (!b) {
          throw new TypeError("coreWasmBytes must be a Uint8Array, ArrayBuffer, or WebAssembly.Module");
        }
        configuredCoreBytes = cloneBytes(b);
      }
    }
  }

  const maxRomBytes = descriptor.limits.maxRomBytes;
  const maxMemoryBytes = descriptor.limits.maxMemoryBytes;
  const maxFuelPerFrame = Math.min(descriptor.limits.maxFuelPerFrame, N64_MAX_FUEL_PER_FRAME);

  let core = null;
  let coreLayout = null;
  let pinnedCoreBytes = null;
  let pinnedRomBytes = null;
  let loaded = false;
  let paused = false;
  let guestHash = null;
  let cartId = "n64/unknown";
  let coreDigest = null;
  let inputMask = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let renderMs = 0;
  let lastErrorCode = null;
  let rgbaOut = new Uint8Array(N64_FB_BYTES);
  let lastFrameDirty = false;

  function clearFramebuffer() {
    rgbaOut.fill(0);
    for (let i = 3; i < rgbaOut.length; i += 4) {
      rgbaOut[i] = 255;
    }
  }
  clearFramebuffer();

  function syncFramebufferFromCore() {
    if (!core || !coreLayout) return;
    const t0 = nowMs();
    const view = sliceWasmBytes(core, coreLayout.fbPtr, coreLayout.fbLen);
    if (view) {
      rgbaOut.set(view);
    }
    renderMs = Math.max(0, nowMs() - t0);
  }

  function readCycles64() {
    if (!core) return 0;
    const lo = core.exports.n64_get_cycles() >>> 0;
    const hi = core.exports.n64_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  function loadIntoFreshCore(romBytesCopy, coreBytesCopy) {
    const instRes = instantiateN64Core(coreBytesCopy, maxMemoryBytes);
    if (!instRes.ok) return instRes;

    const romView = sliceWasmBytes(instRes.instance, instRes.romPtr, instRes.romCap);
    if (!romView || romBytesCopy.length > romView.length) {
      return { ok: false, code: "rom_too_large", reason: "ROM exceeds core ROM buffer capacity" };
    }
    romView.fill(0);
    romView.set(romBytesCopy, 0);

    const rc = instRes.instance.exports.n64_load_rom(romBytesCopy.length) | 0;
    if (rc < 0) {
      return {
        ok: false,
        code: mapCoreError(rc),
        reason: `N64 core rejected ROM (error ${-rc})`,
      };
    }

    return { ok: true, instRes };
  }

  return Object.freeze({
    describe() {
      return descriptor;
    },
    getCanonicalBoardId(cartSlug) {
      return formatCanonicalBoardId(descriptor.systemId, cartSlug);
    },
    getReplayMetadata() {
      return createReplayMetadata(descriptor);
    },

    validate(bytes) {
      return validateN64Rom(bytes, {
        maxRomBytes,
        profileId: descriptor.profileId,
      });
    },

    load(bytes, meta = {}) {
      const t0 = nowMs();
      const romBytes = toBytes(bytes);
      const val = validateN64Rom(romBytes, {
        maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!val.ok) {
        lastErrorCode = val.code;
        return val;
      }

      let activeCoreBytes = configuredCoreBytes;
      if (meta && typeof meta === "object") {
        const rawMetaCore =
          meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
        if (rawMetaCore !== undefined) {
          if (rawMetaCore instanceof WebAssembly.Module) {
            activeCoreBytes = rawMetaCore;
          } else {
            const metaCore = toBytes(rawMetaCore);
            if (!metaCore) {
              lastErrorCode = "invalid_core_wasm";
              return {
                ok: false,
                code: "invalid_core_wasm",
                reason: "meta.coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
              };
            }
            activeCoreBytes = cloneBytes(metaCore);
          }
        }
      }
      if (!activeCoreBytes) {
        lastErrorCode = "missing_core_wasm";
        return {
          ok: false,
          code: "missing_core_wasm",
          reason: "N64 adapter requires explicit coreWasmBytes or coreWasmModule",
        };
      }

      const romClone = cloneBytes(romBytes);
      const coreClone =
        activeCoreBytes instanceof WebAssembly.Module ? activeCoreBytes : cloneBytes(activeCoreBytes);
      const boot = loadIntoFreshCore(romClone, coreClone);
      if (!boot.ok) {
        lastErrorCode = boot.code;
        return boot;
      }

      // Atomic commit
      core = boot.instRes.instance;
      coreLayout = boot.instRes;
      pinnedCoreBytes = coreClone;
      pinnedRomBytes = romClone;
      loaded = true;
      paused = false;
      guestHash = val.digest;
      coreDigest = boot.instRes.coreDigest;
      cartId =
        meta && typeof meta === "object" && typeof meta.cartId === "string" && meta.cartId.length > 0
          ? meta.cartId.slice(0, 64)
          : `n64/${val.digest.slice(0, 12)}`;
      inputMask = 0;
      core.exports.n64_set_input(0);
      syncFramebufferFromCore();
      lastFrameDirty = true;
      lastErrorCode = null;
      loadMs = Math.max(0, nowMs() - t0);

      return {
        ok: true,
        digest: val.digest,
        sizeBytes: val.sizeBytes,
        profileId: descriptor.profileId,
        coreDigest,
        entryPoint: val.entryPoint,
        title: val.title,
      };
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", reason: "No N64 ROM loaded" };
      }
      if (paused) {
        return {
          ok: true,
          ran: false,
          frameCount: core.exports.n64_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      const t0 = nowMs();
      const tAbi0 = nowMs();
      core.exports.n64_set_input(inputMask & 0xffff);
      abiMs = Math.max(0, nowMs() - tAbi0);

      const tGuest0 = nowMs();
      const rc = core.exports.n64_run_frame(maxFuelPerFrame) | 0;
      guestMs = Math.max(0, nowMs() - tGuest0);
      syncFramebufferFromCore();
      frameMs = Math.max(0, nowMs() - t0);

      const frameCount = core.exports.n64_get_frame_count() >>> 0;
      const dirty = (core.exports.n64_get_frame_dirty() >>> 0) !== 0;
      lastFrameDirty = dirty;
      const fuelUsed = core.exports.n64_get_fuel_used() >>> 0;

      if (rc < 0) {
        const code = mapCoreError(rc);
        lastErrorCode = code;
        return {
          ok: false,
          ran: true,
          code,
          reason: `N64 core execution error (${code})`,
          frameCount,
          frameDirty: dirty,
          fuelUsed,
          frameMs,
          guestMs,
        };
      }

      lastErrorCode = null;
      return {
        ok: true,
        ran: true,
        frameCount,
        frameDirty: dirty,
        fuelUsed,
        frameMs,
        guestMs,
      };
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", reason: "No N64 ROM loaded" };
      }
      core.exports.n64_set_input(inputMask & 0xffff);
      const rc = core.exports.n64_step_instruction() | 0;
      syncFramebufferFromCore();
      const frameCount = core.exports.n64_get_frame_count() >>> 0;
      const dirty = (core.exports.n64_get_frame_dirty() >>> 0) !== 0;
      lastFrameDirty = dirty;
      const pc = core.exports.n64_get_pc() >>> 0;
      const cycles = readCycles64();

      if (rc < 0) {
        const code = mapCoreError(rc);
        lastErrorCode = code;
        return {
          ok: false,
          ran: true,
          code,
          reason: `N64 core step error (${code})`,
          frameCount,
          frameDirty: dirty,
          pc,
          cycles,
        };
      }

      lastErrorCode = null;
      return {
        ok: true,
        ran: rc > 0,
        frameCount,
        frameDirty: dirty,
        pc,
        cycles,
      };
    },

    tickTimer() {
      return {
        ok: true,
        frameCount: loaded && core ? core.exports.n64_get_frame_count() >>> 0 : 0,
      };
    },

    setInput(input) {
      if (input && typeof input === "object" && typeof input.buttons === "number" && Number.isFinite(input.buttons)) {
        inputMask = (input.buttons >>> 0) & 0xffff;
      } else if (typeof input === "number" && Number.isFinite(input)) {
        inputMask = (input >>> 0) & 0xffff;
      }
      if (loaded && core) {
        core.exports.n64_set_input(inputMask);
      }
    },

    keyDown(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask | bit) & 0xffff;
      if (loaded && core) core.exports.n64_set_input(inputMask);
      return true;
    },

    keyUp(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask & ~bit) & 0xffff;
      if (loaded && core) core.exports.n64_set_input(inputMask);
      return true;
    },

    sendText() {
      return { ok: false, reason: "N64 adapter uses gamepad input, not text streams" };
    },

    getFrame() {
      return {
        width: N64_WIDTH,
        height: N64_HEIGHT,
        rgba: new Uint8Array(rgbaOut),
        dirty: lastFrameDirty,
      };
    },

    getAudioPcm() {
      if (!loaded || !core || !coreLayout || !coreLayout.hasAudio) return null;
      const frames = core.exports.n64_get_audio_len() >>> 0;
      if (frames === 0) return null;
      const ptr = core.exports.n64_get_audio_ptr() >>> 0;
      const sampleRate = core.exports.n64_get_audio_sample_rate() >>> 0;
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
        return { ok: false, code: "not_loaded", reason: "No N64 ROM loaded to reset" };
      }
      const coreInput =
        pinnedCoreBytes instanceof WebAssembly.Module
          ? pinnedCoreBytes
          : cloneBytes(pinnedCoreBytes);
      const boot = loadIntoFreshCore(cloneBytes(pinnedRomBytes), coreInput);
      if (!boot.ok) {
        lastErrorCode = boot.code;
        return boot;
      }
      core = boot.instRes.instance;
      coreLayout = boot.instRes;
      paused = false;
      inputMask = 0;
      core.exports.n64_set_input(0);
      syncFramebufferFromCore();
      lastFrameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },

    eject() {
      core = null;
      coreLayout = null;
      pinnedCoreBytes = null;
      pinnedRomBytes = null;
      loaded = false;
      paused = false;
      guestHash = null;
      coreDigest = null;
      inputMask = 0;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      renderMs = 0;
      lastErrorCode = null;
      lastFrameDirty = false;
      clearFramebuffer();
    },

    snapshot() {
      if (!loaded || !core || !coreLayout || !guestHash) {
        return { ok: false, code: "not_loaded", reason: "No N64 ROM loaded" };
      }
      const len = core.exports.n64_save_state() >>> 0;
      if (len !== coreLayout.stateLen) {
        return { ok: false, code: "snapshot_failed", reason: "Unexpected N64 state buffer length" };
      }
      const stateView = sliceWasmBytes(core, coreLayout.statePtr, len);
      if (!stateView) {
        return { ok: false, code: "snapshot_failed", reason: "State buffer out of bounds" };
      }
      const stateBytes = cloneBytes(stateView);
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId,
        sha256: guestHash,
        stateVersion: 1,
        payload: {
          stateBase64: encodeBase64(stateBytes),
          paused,
          inputMask,
        },
      });
      return { ok: true, envelope };
    },

    restore(envelope) {
      if (!loaded || !core || !coreLayout || !guestHash) {
        return { ok: false, code: "not_loaded", reason: "No N64 ROM loaded" };
      }
      const snap = snapshotRestoreEnvelopeOnce(envelope);
      if (!snap) {
        return { ok: false, code: "invalid_envelope", reason: "Save envelope must be a plain object" };
      }
      const check = validateSaveEnvelope(snap);
      if (!check.ok) {
        return {
          ok: false,
          code: check.code || "invalid_envelope",
          reason: check.reason || (Array.isArray(check.errors) ? check.errors.join("; ") : "Invalid save envelope"),
        };
      }
      if (snap.systemId !== descriptor.systemId) {
        return {
          ok: false,
          code: "system_mismatch",
          reason: `Save envelope systemId '${snap.systemId}' does not match '${descriptor.systemId}'`,
        };
      }
      if (snap.profileId !== descriptor.profileId) {
        return {
          ok: false,
          code: "profile_mismatch",
          reason: `Save envelope profileId '${snap.profileId}' does not match '${descriptor.profileId}'`,
        };
      }
      if (snap.sha256 !== guestHash) {
        return {
          ok: false,
          code: "rom_mismatch",
          reason: "Save envelope sha256 does not match loaded N64 ROM",
        };
      }
      if (snap.stateVersion !== 1) {
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `Unsupported N64 save stateVersion ${snap.stateVersion} (expected 1)`,
        };
      }
      if (
        typeof snap.payload.paused !== "boolean" ||
        typeof snap.payload.inputMask !== "number" ||
        !Number.isInteger(snap.payload.inputMask) ||
        snap.payload.inputMask < 0 ||
        snap.payload.inputMask > 0xffff
      ) {
        return { ok: false, code: "invalid_payload", reason: "Malformed N64 snapshot payload fields" };
      }

      const decoded = decodeCanonicalBase64(snap.payload.stateBase64, coreLayout.stateLen);
      if (!decoded || decoded.length !== coreLayout.stateLen) {
        return { ok: false, code: "corrupt_state", reason: "Invalid or wrong-length N64 stateBase64" };
      }

      // Capture live rollback backup before writing state_buf
      const backupLen = core.exports.n64_save_state() >>> 0;
      const stateView = sliceWasmBytes(core, coreLayout.statePtr, coreLayout.stateLen);
      if (!stateView || backupLen !== coreLayout.stateLen) {
        return { ok: false, code: "restore_failed", reason: "Unable to access N64 state buffer" };
      }
      const rollbackBytes = cloneBytes(stateView);

      stateView.set(decoded, 0);
      const rc = core.exports.n64_load_state(decoded.length) | 0;
      if (rc < 0) {
        // Restore rollback buffer untouched
        stateView.set(rollbackBytes, 0);
        core.exports.n64_load_state(rollbackBytes.length);
        const code = mapCoreError(rc);
        return { ok: false, code, reason: `N64 core rejected save state (${code})` };
      }

      paused = snap.payload.paused;
      inputMask = snap.payload.inputMask & 0xffff;
      core.exports.n64_set_input(inputMask);
      syncFramebufferFromCore();
      lastFrameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },

    getDiagnostics() {
      const memBytes = core?.exports?.memory?.buffer?.byteLength ?? 0;
      const frameCount = loaded && core ? core.exports.n64_get_frame_count() >>> 0 : 0;
      const fuelUsed = loaded && core ? core.exports.n64_get_fuel_used() >>> 0 : 0;
      const budgetMisses = loaded && core ? core.exports.n64_get_budget_misses() >>> 0 : 0;
      const cycles = loaded && core ? readCycles64() : 0;
      const pc = loaded && core ? core.exports.n64_get_pc() >>> 0 : 0;
      const halted = loaded && core ? (core.exports.n64_get_halted() >>> 0) !== 0 : false;
      const frameDirty = loaded && core ? (core.exports.n64_get_frame_dirty() >>> 0) !== 0 : false;

      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash,
        executionTier: "browser-wasm-sync",
        frameCount,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed,
        memBytes,
        cycles,
        pc,
        timers: 0,
        audioUnderruns: 0,
        halted,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },

    // ---------- Contract #4 Live Debug Inspection (strictly local UI) ----------

    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: { halted: false, viMode: 0 },
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: 0,
          regions: [],
        };
      }
      const registers = {};
      for (let i = 0; i < 32; i += 1) {
        registers[MIPS_REG_NAMES[i]] = core.exports.n64_get_reg(i) >>> 0;
      }
      registers.hi = core.exports.n64_get_hi() >>> 0;
      registers.lo = core.exports.n64_get_lo() >>> 0;
      const viCtrl = core.exports.n64_get_vi_ctrl() >>> 0;
      registers.viCtrl = viCtrl;
      registers.viOrigin = core.exports.n64_get_vi_origin() >>> 0;
      registers.viWidth = core.exports.n64_get_vi_width() >>> 0;
      registers.viCurrent = core.exports.n64_get_vi_current() >>> 0;

      return {
        pc: core.exports.n64_get_pc() >>> 0,
        sp: core.exports.n64_get_sp() >>> 0,
        registers,
        flags: {
          halted: (core.exports.n64_get_halted() >>> 0) !== 0,
          viMode: viCtrl & 0x03,
        },
        cycleCount: readCycles64(),
        frameCount: core.exports.n64_get_frame_count() >>> 0,
        memorySize: N64_RDRAM_BYTES,
        vramSize: N64_FB_BYTES,
        regions: [{ name: "RDRAM", offset: 0, size: N64_RDRAM_BYTES }],
      };
    },

    readMemory(offset, length) {
      if (
        !loaded ||
        !core ||
        !coreLayout ||
        typeof offset !== "number" ||
        typeof length !== "number" ||
        !Number.isFinite(offset) ||
        !Number.isFinite(length) ||
        length <= 0
      ) {
        return new Uint8Array(0);
      }
      const reqOff = Math.trunc(offset);
      const reqLen = Math.trunc(length);
      if (reqOff >= 0x04000000 && reqOff < 0x04001000 && coreLayout.dmemPtr !== null) {
        const localStart = reqOff - 0x04000000;
        const count = Math.min(4096 - localStart, reqLen);
        if (count <= 0) return new Uint8Array(0);
        const view = sliceWasmBytes(core, coreLayout.dmemPtr + localStart, count);
        return view ? new Uint8Array(view) : new Uint8Array(0);
      }
      if (reqOff >= 0x04001000 && reqOff < 0x04002000 && coreLayout.imemPtr !== null) {
        const localStart = reqOff - 0x04001000;
        const count = Math.min(4096 - localStart, reqLen);
        if (count <= 0) return new Uint8Array(0);
        const view = sliceWasmBytes(core, coreLayout.imemPtr + localStart, count);
        return view ? new Uint8Array(view) : new Uint8Array(0);
      }
      const start = Math.max(0, Math.min(N64_RDRAM_BYTES, reqOff));
      const end = Math.max(start, Math.min(N64_RDRAM_BYTES, start + reqLen));
      const count = end - start;
      if (count === 0) return new Uint8Array(0);
      const view = sliceWasmBytes(core, coreLayout.rdramPtr + start, count);
      return view ? new Uint8Array(view) : new Uint8Array(0);
    },

    writeMemory(offset, byte) {
      if (!loaded || !core || !coreLayout) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset >= 0x04000000 && offset < 0x04001000 && coreLayout.dmemPtr !== null) {
        const view = sliceWasmBytes(core, coreLayout.dmemPtr + (offset - 0x04000000), 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      }
      if (offset >= 0x04001000 && offset < 0x04002000 && coreLayout.imemPtr !== null) {
        const view = sliceWasmBytes(core, coreLayout.imemPtr + (offset - 0x04001000), 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      }
      if (offset < 0 || offset >= N64_RDRAM_BYTES) return false;
      try {
        const view = sliceWasmBytes(core, coreLayout.rdramPtr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      return {
        width: N64_WIDTH,
        height: N64_HEIGHT,
        pixels: new Uint8Array(rgbaOut),
      };
    },
  });
}

export function createAdapter(options) {
  if (options === undefined || options === null) {
    return createN64Adapter();
  }
  if (typeof options !== "object" || Array.isArray(options)) {
    return createN64Adapter(options);
  }
  const { descriptor, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "n64",
    "N64",
    N64_SYSTEM_DESCRIPTOR
  );
  if (isDirectDescriptor) {
    return createN64Adapter(descriptor);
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
      throw new Error(`Unknown createN64Adapter option '${key}' for N64 adapter`);
    }
  }
  const n64Opts = { systemDescriptor: descriptor };
  if ("coreWasmModule" in options && options.coreWasmModule !== undefined) {
    n64Opts.coreWasmModule = options.coreWasmModule;
  } else if ("coreWasmBytes" in options && options.coreWasmBytes !== undefined) {
    n64Opts.coreWasmBytes = options.coreWasmBytes;
  }
  return createN64Adapter(n64Opts);
}
