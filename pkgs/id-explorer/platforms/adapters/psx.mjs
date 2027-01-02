// Clean-room bounded Sony PlayStation (PSX) Homebrew adapter (Contracts #1-#4).
//
// Executes genuine MIPS R3000A little-endian PS-X EXE homebrew binaries inside
// an import-free Zig 0.16.0 wasm32-freestanding core with OpenBIOS-style HLE
// and GPU GP0/GP1 rendering (zero Sony BIOS bytes).
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict "PS-X EXE" 2048-byte header validator (magic, KSEG0 PC/loadAddr, textSize)
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Contract #4 Live Debugger methods (getDebugState, readMemory, getVramSnapshot)
//   kept strictly separate from low-cardinality privacy-safe getDiagnostics().

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  defaultRegistry,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const PSX_WIDTH = 320;
export const PSX_HEIGHT = 240;
export const PSX_FB_BYTES = PSX_WIDTH * PSX_HEIGHT * 4; // 307,200
export const PSX_RAM_BYTES = 2 * 1024 * 1024; // 2 MiB main RAM
export const PSX_VRAM_BYTES = 1024 * 1024; // 1 MiB BGR555 VRAM
export const PSX_HEADER_BYTES = 2048;
export const PSX_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const PSX_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const PSX_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const PSX_PAGE_BYTES = 65_536;
export const PSX_CYCLES_PER_FRAME = 564_480;
export const PSX_DEFAULT_MAX_FUEL = 250_000;
export const PSX_MAX_FUEL_PER_FRAME = 2_000_000;
export const PSX_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/psx/core/psx_core.wasm", import.meta.url)
    : null;

const BUDGET_MS = 1000 / 60;

export const PSX_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "psx",
  profileId: "psx-homebrew",
  displayName: "PlayStation (PS-X EXE Homebrew)",
  runtimeId: "psx-r3000a-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Sony PlayStation (PSX)",
    tier: "homebrew-subset",
    guestFormat: "PlayStation PS-X EXE homebrew executable (.exe, .psx)",
    scope:
      "Clean-room Zig WASM MIPS R3000A + GTE COP2 + 7-ch DMA + CD-ROM HLE + GPU GP0/GP1 (textured/Gouraud) + 24-voice SPU ADPCM + OpenBIOS HLE core (320x240 BGR555 VRAM, 2 MiB main RAM, 512 KiB SPU RAM, Joypad MMIO, zero Sony BIOS bytes). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/psx.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/psx.mjs",
  status: "experimental",
  extensions: [".exe", ".psx"],
  limits: {
    maxRomBytes: PSX_MAX_ROM_BYTES,
    maxMemoryBytes: PSX_MAX_MEMORY_BYTES,
    maxFuelPerFrame: PSX_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: PSX_WIDTH,
    height: PSX_HEIGHT,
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
  license: defaultRegistry.get("psx").license,
  cabinetRoute: "/try/system/psx/",
});

export const PSX_BUTTON = Object.freeze({
  SELECT: 1 << 0,
  START: 1 << 1,
  UP: 1 << 2,
  RIGHT: 1 << 3,
  DOWN: 1 << 4,
  LEFT: 1 << 5,
  L2: 1 << 6,
  R2: 1 << 7,
  L1: 1 << 8,
  R1: 1 << 9,
  TRIANGLE: 1 << 10,
  CIRCLE: 1 << 11,
  CROSS: 1 << 12,
  SQUARE: 1 << 13,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    Shift: PSX_BUTTON.SELECT,
    Enter: PSX_BUTTON.START,
    ArrowUp: PSX_BUTTON.UP,
    ArrowRight: PSX_BUTTON.RIGHT,
    ArrowDown: PSX_BUTTON.DOWN,
    ArrowLeft: PSX_BUTTON.LEFT,
    q: PSX_BUTTON.L2,
    Q: PSX_BUTTON.L2,
    e: PSX_BUTTON.R2,
    E: PSX_BUTTON.R2,
    a: PSX_BUTTON.L1,
    A: PSX_BUTTON.L1,
    s: PSX_BUTTON.R1,
    S: PSX_BUTTON.R1,
    w: PSX_BUTTON.TRIANGLE,
    W: PSX_BUTTON.TRIANGLE,
    x: PSX_BUTTON.CIRCLE,
    X: PSX_BUTTON.CIRCLE,
    z: PSX_BUTTON.CROSS,
    Z: PSX_BUTTON.CROSS,
    d: PSX_BUTTON.SQUARE,
    D: PSX_BUTTON.SQUARE,
  })
);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_rom",
  2: "rom_too_large",
  3: "bad_magic",
  4: "invalid_entry_pc",
  5: "invalid_load_addr",
  6: "invalid_text_size",
  7: "bad_state_header",
  8: "fuel_exhausted",
  9: "invalid_instruction",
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
    // ignore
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
      return new Uint8Array(realBuf, byteOffset, byteLength);
    }
    if (input instanceof ArrayBuffer) {
      if (Object.getPrototypeOf(input) !== ArrayBuffer.prototype) return null;
      const realLen = ARRAY_BUFFER_BYTE_LENGTH_GET
        ? ARRAY_BUFFER_BYTE_LENGTH_GET.call(input)
        : input.byteLength;
      if (input.byteLength !== realLen) return null;
      if (input[Symbol.toStringTag] !== "ArrayBuffer") return null;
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
    return { ok: false, code: "invalid_envelope", reason: "save envelope object unreadable" };
  }
  if (Array.isArray(val)) {
    if (proto !== Array.prototype) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope contains non-plain array" };
    }
    activeStack.add(val);
    const out = [];
    try {
      for (let i = 0; i < val.length; i++) {
        const res = snapshotPlainValueOnce(val[i], depth + 1, activeStack, state);
        if (!res.ok) return res;
        out.push(res.value);
      }
    } catch {
      return { ok: false, code: "invalid_envelope", reason: "save envelope array unreadable" };
    } finally {
      activeStack.delete(val);
    }
    return { ok: true, value: out };
  }
  if (proto !== Object.prototype && proto !== null) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope contains non-plain object" };
  }
  activeStack.add(val);
  const out = Object.create(null);
  try {
    if (Object.getOwnPropertySymbols(val).length > 0) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope must not contain symbol keys" };
    }
    const keys = Object.keys(val);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      if (FORBIDDEN_ENVELOPE_KEYS.has(k)) {
        return { ok: false, code: "invalid_envelope", reason: `forbidden key '${k}' in save envelope` };
      }
      const res = snapshotPlainValueOnce(val[k], depth + 1, activeStack, state);
      if (!res.ok) return res;
      out[k] = res.value;
    }
  } catch {
    return { ok: false, code: "invalid_envelope", reason: "save envelope property unreadable" };
  } finally {
    activeStack.delete(val);
  }
  return { ok: true, value: out };
}

const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;

function bytesToBase64(bytes) {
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

const B64_LUT = (() => {
  const lut = new Int8Array(128).fill(-1);
  const chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (let i = 0; i < chars.length; i++) lut[chars.charCodeAt(i)] = i;
  return lut;
})();

function decodeCanonicalBase64(str, expectedByteLen) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) return null;
  let pad = 0;
  if (str.endsWith("==")) pad = 2;
  else if (str.endsWith("=")) pad = 1;
  const outLen = (str.length >>> 2) * 3 - pad;
  if (expectedByteLen !== undefined && outLen !== expectedByteLen) return null;
  if (NativeBufferFrom && NativeBufferToString) {
    // Buffer accepts whitespace, the URL alphabet and nonzero padding bits.
    // Require a byte-for-byte canonical round trip before mapping its view.
    const bytes = NativeBufferFrom(str, "base64");
    if (bytes.byteLength !== outLen || NativeBufferToString.call(bytes, "base64") !== str) return null;
    return new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }
  const out = new Uint8Array(outLen);
  let oi = 0;
  const limit = str.length - (pad > 0 ? 4 : 0);
  for (let i = 0; i < limit; i += 4) {
    const c0 = str.charCodeAt(i);
    const c1 = str.charCodeAt(i + 1);
    const c2 = str.charCodeAt(i + 2);
    const c3 = str.charCodeAt(i + 3);
    if ((c0 | c1 | c2 | c3) >= 128) return null;
    const v0 = B64_LUT[c0];
    const v1 = B64_LUT[c1];
    const v2 = B64_LUT[c2];
    const v3 = B64_LUT[c3];
    if (v0 < 0 || v1 < 0 || v2 < 0 || v3 < 0) return null;
    const n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    out[oi++] = (n >>> 16) & 0xff;
    out[oi++] = (n >>> 8) & 0xff;
    out[oi++] = n & 0xff;
  }
  if (pad === 1) {
    const c0 = str.charCodeAt(limit);
    const c1 = str.charCodeAt(limit + 1);
    const c2 = str.charCodeAt(limit + 2);
    if ((c0 | c1 | c2) >= 128) return null;
    const v0 = B64_LUT[c0];
    const v1 = B64_LUT[c1];
    const v2 = B64_LUT[c2];
    if (v0 < 0 || v1 < 0 || v2 < 0 || (v2 & 3) !== 0) return null;
    const n = (v0 << 18) | (v1 << 12) | (v2 << 6);
    out[oi++] = (n >>> 16) & 0xff;
    out[oi++] = (n >>> 8) & 0xff;
  } else if (pad === 2) {
    const c0 = str.charCodeAt(limit);
    const c1 = str.charCodeAt(limit + 1);
    if ((c0 | c1) >= 128) return null;
    const v0 = B64_LUT[c0];
    const v1 = B64_LUT[c1];
    if (v0 < 0 || v1 < 0 || (v1 & 15) !== 0) return null;
    const n = (v0 << 18) | (v1 << 12);
    out[oi++] = (n >>> 16) & 0xff;
  }
  return out;
}

// Canonical W3C WASM section ordering (DataCount=12 precedes Code=10)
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

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF in LEB128 integer" };
    }
    const byte = bytes[state.pos++];
    if (i === 4 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "leb128_overflow", reason: "LEB128 u32 overflow" };
    }
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) {
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "leb128_overflow", reason: "LEB128 u32 exceeded 5 bytes" };
}

/**
 * Pure-JS pre-compile validator for the PSX WASM core binary.
 */
export function validatePsxCoreWasm(
  input,
  { maxMemoryBytes = PSX_MAX_MEMORY_BYTES, maxCoreBytes = PSX_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / PSX_PAGE_BYTES);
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
        reason: "PSX core WASM must not contain an import section (section 2)",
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
        return { ok: false, code: "empty_memory_section", reason: "WASM memory section is empty" };
      }
      if (countRes.value > 1 || definedMemory) {
        return { ok: false, code: "duplicate_memory", reason: "multiple WASM memories forbidden" };
      }
      if (state.pos >= secEnd) {
        return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
      }
      const flags = bytes[state.pos++];
      if ((flags & ~0x01) !== 0) {
        return { ok: false, code: "invalid_memory_flags", reason: `invalid memory flags 0x${flags.toString(16)}` };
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
      reason: "PSX core WASM must declare a bounded linear memory section",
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
 * Strict PS-X EXE binary validator ("PS-X EXE" 2048-byte header, KSEG0 bounds).
 * Requires zero Sony BIOS bytes.
 */
export function validatePsxRom(
  input,
  {
    maxRomBytes = PSX_MAX_ROM_BYTES,
    profileId = PSX_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_rom", reason: "PS-X EXE binary is empty" };
  }
  if (bytes.length <= PSX_HEADER_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `PS-X EXE size ${bytes.length} must exceed 2048-byte header`,
    };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `PS-X EXE size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }

  const magic = "PS-X EXE";
  for (let i = 0; i < 8; i++) {
    if (bytes[i] !== magic.charCodeAt(i)) {
      return {
        ok: false,
        code: "bad_magic",
        reason: "PS-X EXE header must begin with ASCII magic 'PS-X EXE'",
      };
    }
  }

  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const initialPc = dv.getUint32(0x10, true);
  const initialGp = dv.getUint32(0x14, true);
  const loadAddr = dv.getUint32(0x18, true);
  const textSize = dv.getUint32(0x1c, true);

  if ((initialPc & 3) !== 0 || initialPc < 0x80010000 || initialPc > 0x801ffffc) {
    return {
      ok: false,
      code: "invalid_entry_pc",
      reason: `PS-X EXE initial PC 0x${initialPc.toString(16)} must be 4-byte aligned within KSEG0 RAM`,
    };
  }
  if ((loadAddr & 3) !== 0 || loadAddr < 0x80010000 || loadAddr > 0x801ffffc) {
    return {
      ok: false,
      code: "invalid_load_addr",
      reason: `PS-X EXE load address 0x${loadAddr.toString(16)} must be 4-byte aligned within KSEG0 RAM`,
    };
  }
  const ramOff = loadAddr & 0x1fffff;
  if (
    textSize === 0 ||
    (textSize & 3) !== 0 ||
    PSX_HEADER_BYTES + textSize > bytes.length ||
    ramOff + textSize > PSX_RAM_BYTES
  ) {
    return {
      ok: false,
      code: "invalid_text_size",
      reason: `PS-X EXE text_size ${textSize} is invalid or out of bounds`,
    };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
    initialPc,
    initialGp,
    loadAddr,
    textSize,
  };
}

function instantiatePsxCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validatePsxCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile PSX core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate PSX core WASM: ${safeErrorMessage(err)}`,
    };
  }
  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "PSX core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function" || ex.plaza_abi_version() !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "PSX core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "psx_reset",
    "psx_load_rom",
    "psx_step_instruction",
    "psx_run_frame",
    "psx_set_input",
    "psx_get_fb_ptr",
    "psx_get_fb_len",
    "psx_get_ram_ptr",
    "psx_get_ram_len",
    "psx_get_vram_ptr",
    "psx_get_vram_len",
    "psx_get_rom_ptr",
    "psx_get_rom_cap",
    "psx_get_state_ptr",
    "psx_get_state_len",
    "psx_save_state",
    "psx_load_state",
    "psx_get_pc",
    "psx_get_sp",
    "psx_get_hi",
    "psx_get_lo",
    "psx_get_reg",
    "psx_read_byte",
    "psx_get_cycles",
    "psx_get_cycles_hi",
    "psx_get_frame_count",
    "psx_get_halted",
    "psx_get_last_error",
    "psx_get_fuel_used",
    "psx_get_budget_misses",
    "psx_get_frame_dirty",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `PSX core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `PSX core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }
  const fbPtr = ex.psx_get_fb_ptr() >>> 0;
  const fbLen = ex.psx_get_fb_len() >>> 0;
  const ramPtr = ex.psx_get_ram_ptr() >>> 0;
  const ramLen = ex.psx_get_ram_len() >>> 0;
  const vramPtr = ex.psx_get_vram_ptr() >>> 0;
  const vramLen = ex.psx_get_vram_len() >>> 0;
  const romPtr = ex.psx_get_rom_ptr() >>> 0;
  const romCap = ex.psx_get_rom_cap() >>> 0;
  const statePtr = ex.psx_get_state_ptr() >>> 0;
  const stateLen = ex.psx_get_state_len() >>> 0;

  if (fbLen !== PSX_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "PSX core framebuffer bounds invalid" };
  }
  if (ramLen !== PSX_RAM_BYTES || ramPtr + ramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "PSX core RAM bounds invalid" };
  }
  if (vramLen !== PSX_VRAM_BYTES || vramPtr + vramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "PSX core VRAM bounds invalid" };
  }
  if (romCap <= PSX_HEADER_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "PSX core ROM bounds invalid" };
  }
  if (stateLen < ramLen || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "PSX core state buffer bounds invalid" };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createPsxAdapter(arg = PSX_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createPsxAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = PSX_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes;
  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(
          `Unknown createPsxAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`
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
      `Unknown createPsxAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "psx", "PSX");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  if (!Number.isInteger(maxFuel) || maxFuel < 1 || maxFuel > PSX_MAX_FUEL_PER_FRAME) {
    throw new Error(
      `Invalid PSX system descriptor: limits.maxFuelPerFrame must be an integer in [1, ${PSX_MAX_FUEL_PER_FRAME}]`
    );
  }

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid PSX core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error("Invalid PSX core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module");
      }
      const cloned = new Uint8Array(rawCore);
      const check = validatePsxCoreWasm(cloned, { maxMemoryBytes: descriptor.limits.maxMemoryBytes });
      if (!check.ok) {
        throw new Error(`Invalid PSX core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  const rgbaOut = new Uint8Array(PSX_FB_BYTES);
  let core = null;
  let pinnedRomBytes = null;
  let pinnedCoreBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let inputMask = 0;
  let frameDirty = false;
  let frameCount = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let lastErrorCode = null;

  function syncFramebufferFromCore() {
    if (!core) return;
    const ptr = core.exports.psx_get_fb_ptr() >>> 0;
    const len = core.exports.psx_get_fb_len() >>> 0;
    const view = sliceWasmBytes(core, ptr, len);
    if (view && len === PSX_FB_BYTES) {
      rgbaOut.set(view);
    }
  }

  function readCycles64() {
    if (!core) return 0;
    const lo = core.exports.psx_get_cycles() >>> 0;
    const hi = core.exports.psx_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  function applyInputToCore() {
    if (core && loaded) {
      core.exports.psx_set_input(inputMask & 0x3fff);
    }
  }

  function mapCoreError(rc) {
    const codeNum = rc < 0 ? -rc : rc;
    return CORE_ERROR_CODES[codeNum] || "core_error";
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
      return validatePsxRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
    },

    load(bytes, meta = {}) {
      const romView = toBytes(bytes);
      if (!romView) {
        return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
      }
      const romCopy = new Uint8Array(romView);
      const val = validatePsxRom(romCopy, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!val.ok) {
        return val;
      }

      const metaCore =
        meta && typeof meta === "object"
          ? meta.coreWasmModule !== undefined
            ? meta.coreWasmModule
            : meta.coreWasmBytes
          : undefined;
      let coreCopy;
      if (metaCore !== undefined) {
        if (metaCore instanceof WebAssembly.Module) {
          coreCopy = metaCore;
        } else {
          const mc = toBytes(metaCore);
          if (!mc) {
            return { ok: false, code: "invalid_input", reason: "meta.coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
          }
          coreCopy = new Uint8Array(mc);
        }
      } else if (defaultCoreBytes) {
        coreCopy =
          defaultCoreBytes instanceof WebAssembly.Module
            ? defaultCoreBytes
            : new Uint8Array(defaultCoreBytes);
      } else {
        return {
          ok: false,
          code: "missing_core_wasm",
          reason: "PSX adapter requires explicit coreWasmBytes or coreWasmModule (pass via createAdapter({ coreWasmModule }) or load(rom, { coreWasmModule }))",
        };
      }

      const inst = instantiatePsxCore(coreCopy, descriptor.limits.maxMemoryBytes);
      if (!inst.ok) {
        return inst;
      }

      const romPtr = inst.exports.psx_get_rom_ptr() >>> 0;
      const romCap = inst.exports.psx_get_rom_cap() >>> 0;
      if (romCopy.length > romCap) {
        return { ok: false, code: "rom_too_large", reason: `ROM exceeds core capacity ${romCap}` };
      }
      const romSlice = sliceWasmBytes(inst, romPtr, romCopy.length);
      if (!romSlice) {
        return { ok: false, code: "abi_bounds_error", reason: "unable to map core ROM staging buffer" };
      }
      romSlice.set(romCopy);
      const rc = inst.exports.psx_load_rom(romCopy.length);
      if (rc !== 0) {
        const errCode = mapCoreError(rc);
        return { ok: false, code: errCode, reason: `PSX core rejected ROM (${errCode})` };
      }

      // Atomic commit
      core = inst;
      pinnedRomBytes = romCopy;
      pinnedCoreBytes = coreCopy;
      loadedSha256 = val.digest;
      loadedCartId =
        meta && typeof meta === "object" && typeof meta.cartId === "string" && meta.cartId.length > 0
          ? meta.cartId
          : `psx-${val.digest.slice(0, 12)}`;
      loaded = true;
      paused = false;
      inputMask = 0;
      frameCount = 0;
      frameDirty = true;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      lastErrorCode = null;
      syncFramebufferFromCore();

      return {
        ok: true,
        digest: val.digest,
        sizeBytes: val.sizeBytes,
        profileId: descriptor.profileId,
        coreDigest: inst.coreDigest,
      };
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount, frameDirty: false, code: "not_loaded", reason: "no ROM loaded" };
      }
      if (paused) {
        return { ok: true, ran: false, frameCount, frameDirty: false };
      }
      applyInputToCore();
      const rc = core.exports.psx_run_frame(maxFuel);
      if (rc < 0) {
        lastErrorCode = mapCoreError(rc);
        syncFramebufferFromCore();
        return {
          ok: false,
          ran: false,
          frameCount,
          frameDirty: true,
          code: lastErrorCode,
          reason: `PSX execution fault (${lastErrorCode})`,
        };
      }
      frameCount = core.exports.psx_get_frame_count() >>> 0;
      frameDirty = core.exports.psx_get_frame_dirty() !== 0;
      const fuelUsed = core.exports.psx_get_fuel_used() >>> 0;
      const coreErr = core.exports.psx_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[coreErr] || null;
      syncFramebufferFromCore();
      return {
        ok: true,
        ran: true,
        frameCount,
        frameDirty,
        fuelUsed,
        frameMs,
        guestMs,
      };
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount, frameDirty: false, code: "not_loaded", reason: "no ROM loaded" };
      }
      applyInputToCore();
      const rc = core.exports.psx_step_instruction();
      if (rc < 0) {
        lastErrorCode = mapCoreError(rc);
        return {
          ok: false,
          ran: false,
          frameCount,
          frameDirty: false,
          code: lastErrorCode,
          reason: `PSX instruction fault (${lastErrorCode})`,
        };
      }
      frameCount = core.exports.psx_get_frame_count() >>> 0;
      frameDirty = core.exports.psx_get_frame_dirty() !== 0;
      if (frameDirty) syncFramebufferFromCore();
      return {
        ok: true,
        ran: rc > 0,
        frameCount,
        frameDirty,
        pc: core.exports.psx_get_pc() >>> 0,
        cycles: readCycles64(),
      };
    },

    tickTimer() {
      return { ok: true, frameCount };
    },

    setInput(input) {
      if (input && typeof input === "object" && typeof input.buttons === "number" && Number.isFinite(input.buttons)) {
        inputMask = (input.buttons >>> 0) & 0x3fff;
      } else if (typeof input === "number" && Number.isFinite(input)) {
        inputMask = (input >>> 0) & 0x3fff;
      }
      applyInputToCore();
    },

    keyDown(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask | bit) & 0x3fff;
      applyInputToCore();
      return true;
    },

    keyUp(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask & ~bit) & 0x3fff;
      applyInputToCore();
      return true;
    },

    sendText() {
      return { ok: false, reason: "PSX gamepad adapter does not accept text stream input" };
    },

    getFrame() {
      return {
        width: PSX_WIDTH,
        height: PSX_HEIGHT,
        rgba: new Uint8Array(rgbaOut),
        dirty: frameDirty,
      };
    },

    getAudioPcm() {
      if (
        !loaded ||
        !core ||
        typeof core.exports.psx_get_audio_ptr !== "function" ||
        typeof core.exports.psx_get_audio_len !== "function" ||
        typeof core.exports.psx_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const frames = core.exports.psx_get_audio_len() >>> 0;
      if (frames === 0) return null;
      const ptr = core.exports.psx_get_audio_ptr() >>> 0;
      const sampleRate = core.exports.psx_get_audio_sample_rate() >>> 0;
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
      const inst = instantiatePsxCore(pinnedCoreBytes, descriptor.limits.maxMemoryBytes);
      if (!inst.ok) return inst;
      const romPtr = inst.exports.psx_get_rom_ptr() >>> 0;
      const romSlice = sliceWasmBytes(inst, romPtr, pinnedRomBytes.length);
      if (!romSlice) {
        return { ok: false, code: "abi_bounds_error", reason: "unable to map core ROM staging buffer" };
      }
      romSlice.set(pinnedRomBytes);
      const rc = inst.exports.psx_load_rom(pinnedRomBytes.length);
      if (rc !== 0) {
        const errCode = mapCoreError(rc);
        return { ok: false, code: errCode, reason: `PSX reset rejected ROM (${errCode})` };
      }
      core = inst;
      paused = false;
      inputMask = 0;
      frameCount = 0;
      frameDirty = true;
      lastErrorCode = null;
      syncFramebufferFromCore();
      return { ok: true };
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
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "cannot snapshot before loading a ROM" };
      }
      const stateLen = core.exports.psx_save_state() >>> 0;
      const statePtr = core.exports.psx_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        return { ok: false, code: "snapshot_failed", reason: "unable to read WASM state buffer" };
      }
      const stateCopy = new Uint8Array(stateView);
      const stateSha256 = sha256Hex(stateCopy);
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: bytesToBase64(stateCopy),
          stateSha256,
          paused,
          inputMask,
        },
      });
      return { ok: true, envelope };
    },

    restore(rawEnvelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "cannot restore before loading a ROM" };
      }
      const snap = snapshotPlainValueOnce(rawEnvelope, 0, new Set(), { nodes: 0 });
      if (!snap.ok) return snap;
      const envelope = snap.value;

      const check = validateSaveEnvelope(envelope, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        return {
          ok: false,
          code: check.code || "invalid_envelope",
          reason: check.reason || "save envelope rejected",
        };
      }
      if (envelope.stateVersion !== 1) {
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported PSX save stateVersion ${envelope.stateVersion} (expected 1)`,
        };
      }

      const payload = envelope.payload;
      if (!payload || typeof payload !== "object") {
        return { ok: false, code: "invalid_payload", reason: "missing save payload" };
      }
      if (typeof payload.stateBase64 !== "string" || typeof payload.stateSha256 !== "string") {
        return { ok: false, code: "invalid_payload", reason: "save payload missing stateBase64/stateSha256" };
      }
      if (typeof payload.paused !== "boolean") {
        return { ok: false, code: "invalid_payload", reason: "save payload paused must be boolean" };
      }
      if (
        typeof payload.inputMask !== "number" ||
        !Number.isInteger(payload.inputMask) ||
        payload.inputMask < 0 ||
        payload.inputMask > 0x3fff
      ) {
        return { ok: false, code: "invalid_payload", reason: "save payload inputMask out of range" };
      }

      const expectedStateLen = core.exports.psx_get_state_len() >>> 0;
      const decoded = decodeCanonicalBase64(payload.stateBase64, expectedStateLen);
      if (!decoded) {
        return { ok: false, code: "corrupt_state", reason: "invalid or wrong-length base64 state payload" };
      }
      if (sha256Hex(decoded) !== payload.stateSha256) {
        return { ok: false, code: "state_checksum_mismatch", reason: "state SHA-256 mismatch" };
      }

      const statePtr = core.exports.psx_get_state_ptr() >>> 0;
      const stateSlice = sliceWasmBytes(core, statePtr, expectedStateLen);
      if (!stateSlice) {
        return { ok: false, code: "abi_bounds_error", reason: "unable to map WASM state buffer" };
      }

      // Preserve prior state bytes for atomic rollback if core rejects
      const prevLen = core.exports.psx_save_state() >>> 0;
      const prevCopy = new Uint8Array(sliceWasmBytes(core, statePtr, prevLen));
      stateSlice.set(decoded);
      const rc = core.exports.psx_load_state(decoded.length);
      if (rc !== 0) {
        // Atomic rollback
        stateSlice.set(prevCopy);
        core.exports.psx_load_state(prevCopy.length);
        const errCode = mapCoreError(rc);
        return { ok: false, code: errCode, reason: `PSX core rejected save state (${errCode})` };
      }

      paused = payload.paused;
      inputMask = payload.inputMask & 0x3fff;
      applyInputToCore();
      frameCount = core.exports.psx_get_frame_count() >>> 0;
      frameDirty = true;
      const coreErr = core.exports.psx_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[coreErr] || null;
      syncFramebufferFromCore();
      return { ok: true };
    },

    getDiagnostics() {
      const memBytes = core && core.memory ? core.memory.buffer.byteLength : 0;
      const cyclesVal = loaded && core ? readCycles64() : 0;
      const pcVal = loaded && core ? core.exports.psx_get_pc() >>> 0 : 0;
      const fuelUsedVal = loaded && core ? core.exports.psx_get_fuel_used() >>> 0 : 0;
      const budgetMissesVal = loaded && core ? core.exports.psx_get_budget_misses() >>> 0 : 0;
      const haltedVal = loaded && core ? core.exports.psx_get_halted() !== 0 : false;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loadedSha256 ? loadedSha256.slice(0, 16) : null,
        executionTier: "browser-wasm-sync",
        frameCount,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: budgetMissesVal,
        fuelUsed: fuelUsedVal,
        memBytes,
        cycles: cyclesVal,
        pc: pcVal,
        timers: 0,
        audioUnderruns: 0,
        halted: haltedVal,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },

    // ---------- M3/M4 Contract #4 Live Debug API (strictly local UI) ----------

    getDebugState() {
      const registers = Object.create(null);
      if (loaded && core) {
        for (let i = 0; i < 32; i++) {
          registers[`r${i}`] = core.exports.psx_get_reg(i) >>> 0;
        }
        registers.hi = core.exports.psx_get_hi() >>> 0;
        registers.lo = core.exports.psx_get_lo() >>> 0;
      }
      return {
        pc: loaded && core ? core.exports.psx_get_pc() >>> 0 : 0,
        sp: loaded && core ? core.exports.psx_get_sp() >>> 0 : 0,
        registers,
        flags: {
          halted: loaded && core ? core.exports.psx_get_halted() !== 0 : false,
          paused,
          inputMask,
        },
        cycleCount: loaded && core ? readCycles64() : 0,
        frameCount,
        memorySize: PSX_RAM_BYTES,
        vramSize: PSX_VRAM_BYTES,
        regions: [{ name: "main_ram", offset: 0, size: PSX_RAM_BYTES }],
      };
    },

    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) return new Uint8Array(0);
      const start = Math.max(0, Math.min(PSX_RAM_BYTES, Math.trunc(offset)));
      const reqLen = Math.max(0, Math.trunc(length));
      const end = Math.max(start, Math.min(PSX_RAM_BYTES, start + reqLen));
      const count = end - start;
      if (count === 0) return new Uint8Array(0);
      const ramPtr = core.exports.psx_get_ram_ptr() >>> 0;
      const view = sliceWasmBytes(core, ramPtr + start, count);
      if (!view) return new Uint8Array(0);
      return new Uint8Array(view);
    },

    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= PSX_RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.psx_get_ram_ptr() >>> 0;
        const view = sliceWasmBytes(core, ramPtr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      return {
        width: PSX_WIDTH,
        height: PSX_HEIGHT,
        pixels: loaded && core ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  if (options === undefined || options === null) {
    return createPsxAdapter();
  }
  if (typeof options !== "object" || Array.isArray(options)) {
    return createPsxAdapter(options);
  }
  const { descriptor, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "psx",
    "PSX",
    PSX_SYSTEM_DESCRIPTOR
  );
  if (isDirectDescriptor) {
    return createPsxAdapter(descriptor);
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
      throw new Error(`Unknown createPsxAdapter option '${key}' for PSX adapter`);
    }
  }
  const psxOpts = { systemDescriptor: descriptor };
  if (options.coreWasmModule !== undefined) {
    psxOpts.coreWasmModule = options.coreWasmModule;
  } else if (options.coreWasmBytes !== undefined) {
    psxOpts.coreWasmBytes = options.coreWasmBytes;
  }
  return createPsxAdapter(psxOpts);
}
