// Clean-room bounded DOS 8086 Real-Mode (.COM / MZ .EXE) adapter (Contract #1-#4).
//
// Executes genuine 16-bit Intel 8086 Real-Mode .COM and relocatable MZ .EXE
// executables inside an import-free Zig 0.16.0 wasm32-freestanding core with
// VGA Modes 03h/04h/05h/0Dh/13h (320x200), firmware-free INT 10h/16h/21h HLE,
// and sandboxed in-memory virtual filesystem (zero SeaBIOS, zero FreeDOS).
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict .com (<= 65,280 B) and MZ .exe (<= 524,288 B, valid header & relocs) validator
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Contract #4 local-only live debugger (getDebugState, readMemory, getVramSnapshot)
// - Low-cardinality privacy-safe diagnostics

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
} from "../system-registry.mjs";

export const DOS_WIDTH = 320;
export const DOS_HEIGHT = 200;
export const DOS_FB_BYTES = DOS_WIDTH * DOS_HEIGHT * 4; // 256,000
export const DOS_RAM_BYTES = 1_048_576; // 1 MiB real-mode RAM
export const DOS_VRAM_BYTES = DOS_WIDTH * DOS_HEIGHT; // 64,000 (Mode 13h)
export const DOS_VRAM_OFFSET = 0xa0000;
export const DOS_DAC_BYTES = 768; // 256 * 3
export const DOS_MIN_ROM_BYTES = 1;
export const DOS_MAX_COM_BYTES = 65_280; // 0xFF00 max flat .COM size
export const DOS_MAX_ROM_BYTES = 524_288; // 512 KiB max MZ .EXE size
export const DOS_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const DOS_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const DOS_PAGE_BYTES = 65_536;
export const DOS_CYCLES_PER_FRAME = 79_545;
export const DOS_DEFAULT_MAX_FUEL = 200_000;
export const DOS_MAX_FUEL_PER_FRAME = 2_000_000;
export const DOS_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/dos/core/dos_core.wasm", import.meta.url)
    : null;

const BUDGET_MS = 1000 / 60;

export const DOS_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "dos",
  profileId: "dos-homebrew",
  displayName: "DOS 8086 (Homebrew .COM/.EXE)",
  runtimeId: "dos-8086-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "DOS (8086 Real-Mode)",
    tier: "homebrew-subset",
    guestFormat: "DOS 8086 flat .COM & MZ .EXE executable (.com, .exe)",
    scope:
      "Clean-room Zig WASM Intel 8086 Real-Mode .COM & MZ .EXE core (relocations, 320x200 VGA Modes 03h/04h/05h/0Dh/13h, INT 10h text/video, INT 16h keyboard, sandboxed INT 21h virtual FS & MCB allocator, zero SeaBIOS/FreeDOS, PIT 8253 PC Speaker + OPL2 YM3812 FM 44.1 kHz stereo PCM). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/dos.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/dos.mjs",
  status: "experimental",
  extensions: [".com", ".exe"],
  limits: {
    maxRomBytes: DOS_MAX_ROM_BYTES,
    maxMemoryBytes: DOS_MAX_MEMORY_BYTES,
    maxFuelPerFrame: DOS_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: DOS_WIDTH,
    height: DOS_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-8", "keyboard"],
    stepMode: "instruction",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/copy/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
    revision: "d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
    vendorUrl: "https://github.com/developing-today-vendored/v86/tree/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80",
    licenseUrl: "https://github.com/copy/v86/blob/d7a5364d4c760cd9f758a3b5fe6654180f3c1e80/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/dos.json",
  },
  cabinetRoute: "/try/system/dos/",
});

export const DOS_BUTTON = Object.freeze({
  UP: 1 << 0,
  DOWN: 1 << 1,
  LEFT: 1 << 2,
  RIGHT: 1 << 3,
  A: 1 << 4,
  B: 1 << 5,
  START: 1 << 6,
  SELECT: 1 << 7,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    ArrowUp: DOS_BUTTON.UP,
    w: DOS_BUTTON.UP,
    W: DOS_BUTTON.UP,
    ArrowDown: DOS_BUTTON.DOWN,
    s: DOS_BUTTON.DOWN,
    S: DOS_BUTTON.DOWN,
    ArrowLeft: DOS_BUTTON.LEFT,
    a: DOS_BUTTON.LEFT,
    A: DOS_BUTTON.LEFT,
    ArrowRight: DOS_BUTTON.RIGHT,
    d: DOS_BUTTON.RIGHT,
    D: DOS_BUTTON.RIGHT,
    z: DOS_BUTTON.A,
    Z: DOS_BUTTON.A,
    " ": DOS_BUTTON.A,
    x: DOS_BUTTON.B,
    X: DOS_BUTTON.B,
    Enter: DOS_BUTTON.START,
    Escape: DOS_BUTTON.SELECT,
  })
);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "empty_rom",
  2: "rom_too_large",
  3: "invalid_mz_exe",
  4: "invalid_format",
  5: "bad_state_header",
  6: "fuel_exhausted",
  7: "invalid_opcode",
  8: "div_by_zero",
});

// Canonical W3C WASM section ordering (DataCount=12 precedes Code=10).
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

// ---------------- Base64 & Envelope Helpers ----------------

const BASE64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const BASE64_LUT = new Int16Array(128).fill(-1);
for (let i = 0; i < BASE64_CHARS.length; i++) {
  BASE64_LUT[BASE64_CHARS.charCodeAt(i)] = i;
}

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

function isCanonicalBase64(str) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) return false;
  const len = str.length;
  let pad = 0;
  if (str.charCodeAt(len - 1) === 61) pad++;
  if (str.charCodeAt(len - 2) === 61) pad++;
  const dataEnd = len - pad;
  for (let i = 0; i < dataEnd; i++) {
    const c = str.charCodeAt(i);
    if (c >= 128 || BASE64_LUT[c] < 0) return false;
  }
  if (pad === 1) {
    const last = BASE64_LUT[str.charCodeAt(len - 2)];
    if ((last & 0x03) !== 0) return false;
  } else if (pad === 2) {
    const last = BASE64_LUT[str.charCodeAt(len - 3)];
    if ((last & 0x0f) !== 0) return false;
  }
  return true;
}

function decodeBase64(str) {
  if (!isCanonicalBase64(str)) return null;
  const len = str.length;
  let pad = 0;
  if (str.charCodeAt(len - 1) === 61) pad++;
  if (str.charCodeAt(len - 2) === 61) pad++;
  const outLen = (len >> 2) * 3 - pad;
  const out = new Uint8Array(outLen);
  let o = 0;
  for (let i = 0; i < len; i += 4) {
    const a = BASE64_LUT[str.charCodeAt(i)];
    const b = BASE64_LUT[str.charCodeAt(i + 1)];
    const c = str.charCodeAt(i + 2) === 61 ? 0 : BASE64_LUT[str.charCodeAt(i + 2)];
    const d = str.charCodeAt(i + 3) === 61 ? 0 : BASE64_LUT[str.charCodeAt(i + 3)];
    const tri = (a << 18) | (b << 12) | (c << 6) | d;
    if (o < outLen) out[o++] = (tri >> 16) & 0xff;
    if (o < outLen) out[o++] = (tri >> 8) & 0xff;
    if (o < outLen) out[o++] = tri & 0xff;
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
  if (activeStack.has(val)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope contains circular reference" };
  }
  state.nodes++;
  if (state.nodes > MAX_ENVELOPE_NODES) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope exceeds node budget" };
  }
  if (ArrayBuffer.isView(val) || val instanceof ArrayBuffer) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must contain JSON-compatible values" };
  }
  activeStack.add(val);
  try {
    if (Array.isArray(val)) {
      const out = [];
      for (let i = 0; i < val.length; i++) {
        const res = snapshotPlainValueOnce(val[i], depth + 1, activeStack, state);
        if (!res.ok) return res;
        out.push(res.value);
      }
      return { ok: true, value: out };
    }
    const proto = Object.getPrototypeOf(val);
    if (proto !== Object.prototype && proto !== null) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope must be plain objects" };
    }
    const out = Object.create(null);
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
    return { ok: true, value: out };
  } catch (err) {
    return { ok: false, code: "invalid_envelope", reason: `failed to read save envelope: ${safeErrorMessage(err)}` };
  } finally {
    activeStack.delete(val);
  }
}

function readLebU32(bytes, state, end) {
  let result = 0;
  let shift = 0;
  let count = 0;
  while (state.pos < end) {
    const byte = bytes[state.pos++];
    count++;
    if (count > 5) {
      return { ok: false, code: "malformed_leb128", reason: "LEB128 u32 exceeds 5 bytes" };
    }
    if (count === 5 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "malformed_leb128", reason: "LEB128 u32 overflows 32 bits" };
    }
    result = (result | ((byte & 0x7f) << shift)) >>> 0;
    if ((byte & 0x80) === 0) {
      return { ok: true, value: result };
    }
    shift += 7;
  }
  return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
}

// ---------------- Pre-Compile WASM & ROM Validators ----------------

/**
 * Pure-JS pre-compile validator for the DOS WASM core binary.
 * Requires binary size <= maxCoreBytes, strictly import-free WASM (no secId === 2),
 * no start section (secId === 8), no unknown section IDs (> 12), canonical W3C
 * section ordering without duplicates, and exactly one bounded memory section
 * with max limit flag 0x01 within maxMemoryBytes.
 */
export function validateDosCoreWasm(
  input,
  { maxMemoryBytes = DOS_MAX_MEMORY_BYTES, maxCoreBytes = DOS_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / DOS_PAGE_BYTES);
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
        reason: "DOS core WASM must not contain an import section (section 2)",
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
      reason: "DOS core WASM must declare a bounded linear memory section",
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

function readU16Le(bytes, off) {
  return bytes[off] | (bytes[off + 1] << 8);
}

/**
 * Strict DOS .COM / MZ .EXE executable validator.
 * Accepts valid flat .COM (<= 65,280 bytes) and valid relocatable MZ/ZM .EXE (<= 524,288 bytes
 * with verified header, page bounds, conventional RAM fit < 0xA0000, and in-bounds relocations).
 * Rejects empty files, corrupt/truncated MZ headers, ELF, and WASM binaries.
 */
export function validateDosRom(
  input,
  {
    maxRomBytes = DOS_MAX_ROM_BYTES,
    profileId = DOS_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length < DOS_MIN_ROM_BYTES) {
    return { ok: false, code: "empty_rom", reason: "DOS executable must be at least 1 byte" };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `DOS executable size ${bytes.length} exceeds limit ${maxRomBytes} bytes`,
    };
  }
  if (
    bytes.length >= 4 &&
    ((bytes[0] === 0x7f && bytes[1] === 0x45 && bytes[2] === 0x4c && bytes[3] === 0x46) ||
      (bytes[0] === 0x00 && bytes[1] === 0x61 && bytes[2] === 0x73 && bytes[3] === 0x6d))
  ) {
    return {
      ok: false,
      code: "invalid_format",
      reason: "ELF and WebAssembly binaries are not valid DOS executables",
    };
  }

  const isMz =
    bytes.length >= 2 &&
    ((bytes[0] === 0x4d && bytes[1] === 0x5a) || (bytes[0] === 0x5a && bytes[1] === 0x4d));

  if (isMz) {
    if (bytes.length < 28) {
      return { ok: false, code: "invalid_mz_exe", reason: "truncated MZ header (< 28 bytes)" };
    }
    const eCblp = readU16Le(bytes, 2);
    const eCp = readU16Le(bytes, 4);
    const eCrlc = readU16Le(bytes, 6);
    const eCparhdr = readU16Le(bytes, 8);
    const eIp = readU16Le(bytes, 20);
    const eCs = readU16Le(bytes, 22);
    const eLfarlc = readU16Le(bytes, 24);

    if (eCp === 0 || eCblp > 512 || eCparhdr < 2) {
      return { ok: false, code: "invalid_mz_exe", reason: "invalid MZ header page count or paragraph size" };
    }
    const headerBytes = eCparhdr * 16;
    if (headerBytes >= bytes.length) {
      return { ok: false, code: "invalid_mz_exe", reason: "MZ header exceeds executable size" };
    }
    const fullPages = eCp * 512;
    const trim = eCblp === 0 ? 0 : 512 - eCblp;
    if (trim >= fullPages) {
      return { ok: false, code: "invalid_mz_exe", reason: "invalid MZ image length" };
    }
    const imageEnd = fullPages - trim;
    if (imageEnd > bytes.length || imageEnd <= headerBytes) {
      return { ok: false, code: "invalid_mz_exe", reason: "truncated MZ load module" };
    }
    const moduleLen = imageEnd - headerBytes;
    const loadSeg = 0x0110;
    const loadPhys = loadSeg << 4;
    if (loadPhys + moduleLen > 0xa0000) {
      return { ok: false, code: "invalid_mz_exe", reason: "MZ load module exceeds 640 KiB conventional RAM" };
    }
    if (eCrlc > 0 && eLfarlc < 28) {
      return { ok: false, code: "invalid_mz_exe", reason: "MZ relocation table overlaps header" };
    }
    if (eLfarlc + eCrlc * 4 > bytes.length) {
      return { ok: false, code: "invalid_mz_exe", reason: "MZ relocation table truncated" };
    }
    for (let i = 0; i < eCrlc; i++) {
      const roff = eLfarlc + i * 4;
      const relOff = readU16Le(bytes, roff);
      const relSeg = readU16Le(bytes, roff + 2);
      const modOff = (relSeg << 4) + relOff;
      if (modOff + 2 > moduleLen || loadPhys + modOff + 2 > 0xa0000) {
        return {
          ok: false,
          code: "invalid_mz_exe",
          reason: `MZ relocation #${i} out of module bounds`,
        };
      }
    }

    return {
      ok: true,
      format: "mz-exe",
      digest: sha256Hex(bytes),
      sizeBytes: bytes.length,
      profileId,
      loadSegment: loadSeg,
      entryCs: (loadSeg + eCs) & 0xffff,
      entryIp: eIp,
      relocations: eCrlc,
    };
  }

  const comCap = Math.min(maxRomBytes, DOS_MAX_COM_BYTES);
  if (bytes.length > comCap) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `DOS .COM size ${bytes.length} exceeds limit ${comCap} bytes`,
    };
  }

  return {
    ok: true,
    format: "com",
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
    loadSegment: 0x1000,
    entryIp: 0x0100,
  };
}

function instantiateDosCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateDosCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile DOS core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate DOS core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "DOS core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "DOS core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "DOS core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "dos_reset",
    "dos_load_rom",
    "dos_step_instruction",
    "dos_run_frame",
    "dos_set_input",
    "dos_push_key",
    "dos_get_fb_ptr",
    "dos_get_fb_len",
    "dos_get_ram_ptr",
    "dos_get_ram_len",
    "dos_get_vram_ptr",
    "dos_get_vram_len",
    "dos_get_dac_ptr",
    "dos_get_dac_len",
    "dos_get_rom_ptr",
    "dos_get_rom_cap",
    "dos_get_state_ptr",
    "dos_get_state_len",
    "dos_save_state",
    "dos_load_state",
    "dos_get_pc",
    "dos_get_sp",
    "dos_get_flags",
    "dos_get_reg",
    "dos_get_sreg",
    "dos_read_byte",
    "dos_get_cycles",
    "dos_get_cycles_hi",
    "dos_get_frame_count",
    "dos_get_halted",
    "dos_get_last_error",
    "dos_get_fuel_used",
    "dos_get_budget_misses",
    "dos_get_frame_dirty",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `DOS core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `DOS core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, ramPtr, ramLen, vramPtr, vramLen, dacPtr, dacLen, romPtr, romCap, statePtr, stateLen;
  try {
    fbPtr = ex.dos_get_fb_ptr() >>> 0;
    fbLen = ex.dos_get_fb_len() >>> 0;
    ramPtr = ex.dos_get_ram_ptr() >>> 0;
    ramLen = ex.dos_get_ram_len() >>> 0;
    vramPtr = ex.dos_get_vram_ptr() >>> 0;
    vramLen = ex.dos_get_vram_len() >>> 0;
    dacPtr = ex.dos_get_dac_ptr() >>> 0;
    dacLen = ex.dos_get_dac_len() >>> 0;
    romPtr = ex.dos_get_rom_ptr() >>> 0;
    romCap = ex.dos_get_rom_cap() >>> 0;
    statePtr = ex.dos_get_state_ptr() >>> 0;
    stateLen = ex.dos_get_state_len() >>> 0;
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `ABI pointer query trapped: ${safeErrorMessage(err)}` };
  }

  if (fbLen !== DOS_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid framebuffer bounds (${fbPtr}+${fbLen})` };
  }
  if (ramLen !== DOS_RAM_BYTES || ramPtr + ramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid RAM bounds (${ramPtr}+${ramLen})` };
  }
  if (vramLen !== DOS_VRAM_BYTES || vramPtr + vramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid VRAM bounds (${vramPtr}+${vramLen})` };
  }
  if (dacLen !== DOS_DAC_BYTES || dacPtr + dacLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid DAC bounds (${dacPtr}+${dacLen})` };
  }
  if (romCap < DOS_MAX_ROM_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid ROM buffer bounds (${romPtr}+${romCap})` };
  }
  if (stateLen === 0 || stateLen < ramLen || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid state buffer bounds (${statePtr}+${stateLen})` };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

/**
 * Create a DOS 8086 homebrew adapter instance conforming to Contract #3 + #4.
 */
export function createDosAdapter(arg = DOS_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createDosAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = DOS_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;
  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createDosAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`);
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
      `Unknown createDosAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "dos", "DOS");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  if (!Number.isInteger(maxFuel) || maxFuel < 1 || maxFuel > DOS_MAX_FUEL_PER_FRAME) {
    throw new Error(
      `Invalid DOS system descriptor: limits.maxFuelPerFrame must be an integer in [1, ${DOS_MAX_FUEL_PER_FRAME}]`
    );
  }

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid DOS core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error("Invalid DOS core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module");
      }
      const cloned = new Uint8Array(rawCore);
      const check = validateDosCoreWasm(cloned, { maxMemoryBytes: descriptor.limits.maxMemoryBytes });
      if (!check.ok) {
        throw new Error(`Invalid DOS core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  const rgbaOut = new Uint8Array(DOS_FB_BYTES);

  let core = null;
  let pinnedRomBytes = null;
  let pinnedCoreBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let frameDirty = false;
  let inputMask = 0;
  let lastErrorCode = null;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;

  function syncFramebufferFromCore() {
    if (!core) return false;
    const ptr = core.exports.dos_get_fb_ptr() >>> 0;
    const len = core.exports.dos_get_fb_len() >>> 0;
    const view = sliceWasmBytes(core, ptr, len);
    if (!view || len !== DOS_FB_BYTES) return false;
    rgbaOut.set(view);
    frameDirty = true;
    return true;
  }

  function decodeCoreError(code) {
    const abs = code < 0 ? -code : code;
    return CORE_ERROR_CODES[abs] || `core_error_${abs}`;
  }

  return Object.freeze({
    describe() {
      return descriptor;
    },

    validate(bytes) {
      return validateDosRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
    },

    load(bytes, meta = undefined) {
      const romCheck = validateDosRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!romCheck.ok) {
        lastErrorCode = romCheck.code;
        return romCheck;
      }

      let candidateCoreBytes = defaultCoreBytes;
      if (meta && typeof meta === "object" && !Array.isArray(meta)) {
        const rawMetaCore =
          meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
        if (rawMetaCore !== undefined) {
          if (rawMetaCore instanceof WebAssembly.Module) {
            candidateCoreBytes = rawMetaCore;
          } else {
            const rawMetaBytes = toBytes(rawMetaCore);
            if (!rawMetaBytes) {
              lastErrorCode = "invalid_input";
              return { ok: false, code: "invalid_input", reason: "meta.coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
            }
            candidateCoreBytes = new Uint8Array(rawMetaBytes);
          }
        }
      }
      if (!candidateCoreBytes) {
        lastErrorCode = "missing_core_wasm";
        return {
          ok: false,
          code: "missing_core_wasm",
          reason: "DOS core WASM bytes must be supplied via createDosAdapter({ coreWasmBytes }) or load(rom, { coreWasmBytes })",
        };
      }

      const inst = instantiateDosCore(candidateCoreBytes, descriptor.limits.maxMemoryBytes);
      if (!inst.ok) {
        lastErrorCode = inst.code;
        return inst;
      }

      const romClone = new Uint8Array(toBytes(bytes));
      const romPtr = inst.exports.dos_get_rom_ptr() >>> 0;
      const romCap = inst.exports.dos_get_rom_cap() >>> 0;
      if (romClone.length > romCap) {
        lastErrorCode = "rom_too_large";
        return { ok: false, code: "rom_too_large", reason: "ROM exceeds core ROM buffer capacity" };
      }
      const romDest = sliceWasmBytes(inst, romPtr, romClone.length);
      if (!romDest) {
        lastErrorCode = "abi_bounds_error";
        return { ok: false, code: "abi_bounds_error", reason: "failed to map core ROM buffer" };
      }
      romDest.set(romClone);

      let loadRc;
      try {
        loadRc = inst.exports.dos_load_rom(romClone.length);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `dos_load_rom trapped: ${safeErrorMessage(err)}` };
      }
      if (loadRc !== 0) {
        const errCode = decodeCoreError(loadRc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `DOS core rejected ROM (${errCode})` };
      }

      // Atomic commit on success
      core = inst;
      pinnedRomBytes = romClone;
      pinnedCoreBytes =
        candidateCoreBytes instanceof WebAssembly.Module
          ? candidateCoreBytes
          : new Uint8Array(candidateCoreBytes);
      loadedSha256 = romCheck.digest;
      loadedCartId =
        meta && typeof meta === "object" && typeof meta.cartId === "string" && meta.cartId.length > 0
          ? meta.cartId.slice(0, 128)
          : `dos:${romCheck.digest.slice(0, 16)}`;
      loaded = true;
      paused = false;
      inputMask = 0;
      lastErrorCode = null;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      syncFramebufferFromCore();

      return {
        ok: true,
        digest: loadedSha256,
        sizeBytes: romClone.length,
        profileId: descriptor.profileId,
        coreDigest: inst.coreDigest,
      };
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, code: "not_loaded", reason: "no DOS .COM loaded" };
      }
      if (paused) {
        return {
          ok: true,
          ran: false,
          frameCount: core.exports.dos_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      let rc;
      try {
        rc = core.exports.dos_run_frame(maxFuel);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          frameCount: 0,
          frameDirty: false,
          code: "wasm_trap",
          reason: `dos_run_frame trapped: ${safeErrorMessage(err)}`,
        };
      }
      syncFramebufferFromCore();
      const fc = core.exports.dos_get_frame_count() >>> 0;
      const fuel = core.exports.dos_get_fuel_used() >>> 0;
      if (rc < 0) {
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, ran: false, frameCount: fc, frameDirty, fuelUsed: fuel, code: errCode, reason: `core execution error (${errCode})` };
      }
      return {
        ok: true,
        ran: true,
        frameCount: fc,
        frameDirty,
        fuelUsed: fuel,
        frameMs,
        guestMs,
      };
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, code: "not_loaded", reason: "no DOS .COM loaded" };
      }
      if (paused) {
        return {
          ok: true,
          ran: false,
          frameCount: core.exports.dos_get_frame_count() >>> 0,
          frameDirty,
          pc: core.exports.dos_get_pc() >>> 0,
        };
      }
      let rc;
      try {
        rc = core.exports.dos_step_instruction();
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          frameCount: 0,
          frameDirty: false,
          code: "wasm_trap",
          reason: `dos_step_instruction trapped: ${safeErrorMessage(err)}`,
        };
      }
      if (core.exports.dos_get_frame_dirty() !== 0) {
        syncFramebufferFromCore();
      }
      const fc = core.exports.dos_get_frame_count() >>> 0;
      const pc = core.exports.dos_get_pc() >>> 0;
      const cycLo = core.exports.dos_get_cycles() >>> 0;
      const cycHi = core.exports.dos_get_cycles_hi() >>> 0;
      if (rc < 0) {
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, ran: false, frameCount: fc, frameDirty, pc, code: errCode, reason: `step error (${errCode})` };
      }
      return {
        ok: true,
        ran: rc > 0,
        frameCount: fc,
        frameDirty,
        pc,
        cycles: cycHi * 0x100000000 + cycLo,
      };
    },

    tickTimer() {
      if (!loaded || !core) {
        return { ok: false, frameCount: 0 };
      }
      return { ok: true, frameCount: core.exports.dos_get_frame_count() >>> 0 };
    },

    setInput(input) {
      let nextMask = inputMask;
      if (typeof input === "number" && Number.isFinite(input)) {
        nextMask = input & 0xff;
      } else if (input && typeof input === "object" && typeof input.buttons === "number") {
        nextMask = input.buttons & 0xff;
      }
      inputMask = nextMask;
      if (loaded && core) {
        core.exports.dos_set_input(inputMask);
      }
    },

    keyDown(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask | bit) & 0xff;
      if (loaded && core) core.exports.dos_set_input(inputMask);
      return true;
    },

    keyUp(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask & ~bit) & 0xff;
      if (loaded && core) core.exports.dos_set_input(inputMask);
      return true;
    },

    sendText(text) {
      if (!loaded || !core) {
        return { ok: false, reason: "no DOS .COM loaded" };
      }
      if (typeof text !== "string" || text.length === 0) {
        return { ok: false, reason: "text must be a non-empty string" };
      }
      const limit = Math.min(text.length, 16);
      let pushed = 0;
      for (let i = 0; i < limit; i++) {
        const ch = text.charCodeAt(i) & 0x7f;
        core.exports.dos_push_key(0, ch);
        pushed++;
      }
      return { ok: true, count: pushed };
    },

    getFrame() {
      const dirty = frameDirty;
      frameDirty = false;
      return {
        width: DOS_WIDTH,
        height: DOS_HEIGHT,
        rgba: new Uint8Array(rgbaOut),
        dirty,
      };
    },

    pause() {
      paused = true;
    },

    resume() {
      paused = false;
    },

    resetSameRom() {
      if (!loaded || !pinnedRomBytes || !pinnedCoreBytes) {
        return { ok: false, code: "not_loaded", reason: "no DOS .COM loaded" };
      }
      const inst = instantiateDosCore(pinnedCoreBytes, descriptor.limits.maxMemoryBytes);
      if (!inst.ok) {
        lastErrorCode = inst.code;
        return inst;
      }
      const romPtr = inst.exports.dos_get_rom_ptr() >>> 0;
      const romDest = sliceWasmBytes(inst, romPtr, pinnedRomBytes.length);
      if (!romDest) {
        lastErrorCode = "abi_bounds_error";
        return { ok: false, code: "abi_bounds_error", reason: "failed to map core ROM buffer" };
      }
      romDest.set(pinnedRomBytes);
      const rc = inst.exports.dos_load_rom(pinnedRomBytes.length);
      if (rc !== 0) {
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `reset failed (${errCode})` };
      }
      core = inst;
      paused = false;
      inputMask = 0;
      lastErrorCode = null;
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
      frameDirty = false;
      inputMask = 0;
      lastErrorCode = null;
      rgbaOut.fill(0);
    },

    snapshot() {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no DOS .COM loaded" };
      }
      let stateLen;
      try {
        stateLen = core.exports.dos_save_state() >>> 0;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `dos_save_state trapped: ${safeErrorMessage(err)}` };
      }
      const statePtr = core.exports.dos_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to read saved state buffer" };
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
          stateBase64: encodeBase64(stateCopy),
          stateSha256,
          paused,
          inputMask,
        },
      });
      return { ok: true, envelope };
    },

    restore(envelope) {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no DOS .COM loaded" };
      }
      const rawEnvelope =
        envelope !== null &&
        typeof envelope === "object" &&
        !Array.isArray(envelope) &&
        envelope.ok === true &&
        envelope.envelope !== null &&
        typeof envelope.envelope === "object" &&
        !Object.prototype.hasOwnProperty.call(envelope, "schema") &&
        Object.keys(envelope).length === 2
          ? envelope.envelope
          : envelope;
      const snap = snapshotPlainValueOnce(rawEnvelope, 0, new Set(), { nodes: 0 });
      if (!snap.ok) return snap;
      const cleanEnv = snap.value;

      const check = validateSaveEnvelope(cleanEnv, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        return {
          ok: false,
          code: check.code || "invalid_envelope",
          reason: check.reason || (check.errors ? check.errors.join("; ") : "invalid save envelope"),
        };
      }

      const env = check.value || cleanEnv;
      if (
        env.schema !== "id.vm-save/v1" ||
        env.systemId !== descriptor.systemId ||
        env.profileId !== descriptor.profileId ||
        env.sha256 !== loadedSha256
      ) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope identity verification failed",
        };
      }
      if (env.stateVersion > 1) {
        return {
          ok: false,
          code: "future_state_version",
          reason: `save stateVersion ${env.stateVersion} is newer than supported 1; preserved unmodified`,
        };
      }
      if (env.stateVersion !== 1) {
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported DOS save stateVersion ${env.stateVersion}`,
        };
      }

      const payload = env.payload;
      if (!payload || typeof payload !== "object") {
        return { ok: false, code: "invalid_payload", reason: "save envelope payload must be an object" };
      }
      if (typeof payload.stateBase64 !== "string" || !isCanonicalBase64(payload.stateBase64)) {
        return { ok: false, code: "invalid_base64", reason: "stateBase64 is not canonical RFC 4648 base64" };
      }
      const expectedStateLen = core.exports.dos_get_state_len() >>> 0;
      const maxBase64Len = Math.ceil(expectedStateLen / 3) * 4;
      if (payload.stateBase64.length > maxBase64Len) {
        return { ok: false, code: "state_too_large", reason: "stateBase64 exceeds expected state size" };
      }
      const decoded = decodeBase64(payload.stateBase64);
      if (!decoded || decoded.length !== expectedStateLen) {
        return { ok: false, code: "bad_state_length", reason: "decoded state length mismatch" };
      }
      if (typeof payload.stateSha256 === "string" && sha256Hex(decoded) !== payload.stateSha256) {
        return { ok: false, code: "state_checksum_mismatch", reason: "state payload SHA-256 mismatch" };
      }

      // Backup current state for atomic rollback on any failure
      const statePtr = core.exports.dos_get_state_ptr() >>> 0;
      const backupLen = core.exports.dos_save_state() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, expectedStateLen);
      if (!stateView || backupLen !== expectedStateLen) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to backup current state" };
      }
      const backupBytes = new Uint8Array(stateView);
      const prevPaused = paused;
      const prevInputMask = inputMask;

      stateView.set(decoded);
      let rc;
      try {
        rc = core.exports.dos_load_state(decoded.length);
      } catch (err) {
        stateView.set(backupBytes);
        core.exports.dos_load_state(backupBytes.length);
        paused = prevPaused;
        inputMask = prevInputMask;
        return { ok: false, code: "wasm_trap", reason: `dos_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        stateView.set(backupBytes);
        core.exports.dos_load_state(backupBytes.length);
        paused = prevPaused;
        inputMask = prevInputMask;
        const errCode = decodeCoreError(rc);
        return { ok: false, code: errCode, reason: `DOS core rejected saved state (${errCode})` };
      }

      paused = Boolean(payload.paused);
      inputMask = typeof payload.inputMask === "number" ? payload.inputMask & 0xff : 0;
      core.exports.dos_set_input(inputMask);
      lastErrorCode = null;
      syncFramebufferFromCore();
      return { ok: true };
    },

    getDiagnostics() {
      const ex = loaded && core ? core.exports : null;
      const cycLo = ex ? ex.dos_get_cycles() >>> 0 : 0;
      const cycHi = ex ? ex.dos_get_cycles_hi() >>> 0 : 0;
      const fc = ex ? ex.dos_get_frame_count() >>> 0 : 0;
      const pc = ex ? ex.dos_get_pc() >>> 0 : 0;
      const fuel = ex ? ex.dos_get_fuel_used() >>> 0 : 0;
      const misses = ex ? ex.dos_get_budget_misses() >>> 0 : 0;
      const coreHalted = ex ? ex.dos_get_halted() !== 0 : false;
      const memBytes = core && core.memory ? core.memory.buffer.byteLength : 0;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loadedSha256,
        executionTier: "browser-wasm-sync",
        frameCount: fc,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: misses,
        fuelUsed: fuel,
        memBytes,
        cycles: cycHi * 0x100000000 + cycLo,
        pc,
        timers: 0,
        audioUnderruns: 0,
        halted: coreHalted || paused,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },

    // Contract #4 Live Debug methods (strictly local UI, never sent to telemetry)
    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: 0,
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: 0,
          regions: [],
        };
      }
      const ex = core.exports;
      const cycLo = ex.dos_get_cycles() >>> 0;
      const cycHi = ex.dos_get_cycles_hi() >>> 0;
      return {
        pc: ex.dos_get_pc() >>> 0,
        sp: ex.dos_get_sp() >>> 0,
        registers: {
          AX: ex.dos_get_reg(0) >>> 0,
          CX: ex.dos_get_reg(1) >>> 0,
          DX: ex.dos_get_reg(2) >>> 0,
          BX: ex.dos_get_reg(3) >>> 0,
          SP: ex.dos_get_reg(4) >>> 0,
          BP: ex.dos_get_reg(5) >>> 0,
          SI: ex.dos_get_reg(6) >>> 0,
          DI: ex.dos_get_reg(7) >>> 0,
          ES: ex.dos_get_sreg(0) >>> 0,
          CS: ex.dos_get_sreg(1) >>> 0,
          SS: ex.dos_get_sreg(2) >>> 0,
          DS: ex.dos_get_sreg(3) >>> 0,
        },
        flags: ex.dos_get_flags() >>> 0,
        cycleCount: cycHi * 0x100000000 + cycLo,
        frameCount: ex.dos_get_frame_count() >>> 0,
        memorySize: DOS_RAM_BYTES,
        vramSize: DOS_VRAM_BYTES,
        regions: [
          { name: "PSP + COM Segment (0x1000:0000)", offset: 0x10000, size: 0x10000 },
          { name: "VGA Mode 13h VRAM (0xA000:0000)", offset: DOS_VRAM_OFFSET, size: DOS_VRAM_BYTES },
          { name: "Conventional 1 MiB RAM", offset: 0, size: DOS_RAM_BYTES },
        ],
      };
    },

    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const off = Number.isFinite(offset) ? Math.max(0, Math.floor(offset)) : 0;
      const reqLen = Number.isFinite(length) ? Math.max(0, Math.floor(length)) : 0;
      if (off >= DOS_RAM_BYTES || reqLen === 0) return new Uint8Array(0);
      const clampedLen = Math.min(reqLen, DOS_RAM_BYTES - off);
      const ramPtr = core.exports.dos_get_ram_ptr() >>> 0;
      const view = sliceWasmBytes(core, ramPtr + off, clampedLen);
      return view ? new Uint8Array(view) : new Uint8Array(0);
    },

    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= DOS_RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.dos_get_ram_ptr() >>> 0;
        const view = sliceWasmBytes(core, ramPtr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      if (!loaded || !core) {
        return { width: DOS_WIDTH, height: DOS_HEIGHT, pixels: new Uint8Array(0), palette: [] };
      }
      const vramPtr = core.exports.dos_get_vram_ptr() >>> 0;
      const vramView = sliceWasmBytes(core, vramPtr, DOS_VRAM_BYTES);
      const dacPtr = core.exports.dos_get_dac_ptr() >>> 0;
      const dacView = sliceWasmBytes(core, dacPtr, DOS_DAC_BYTES);
      const palette = [];
      if (dacView) {
        for (let i = 0; i < 256; i++) {
          const r6 = dacView[i * 3 + 0] & 0x3f;
          const g6 = dacView[i * 3 + 1] & 0x3f;
          const b6 = dacView[i * 3 + 2] & 0x3f;
          const r8 = (r6 << 2) | (r6 >> 4);
          const g8 = (g6 << 2) | (g6 >> 4);
          const b8 = (b6 << 2) | (b6 >> 4);
          palette.push(((r8 << 16) | (g8 << 8) | b8) >>> 0);
        }
      }
      return {
        width: DOS_WIDTH,
        height: DOS_HEIGHT,
        pixels: vramView ? new Uint8Array(vramView) : new Uint8Array(0),
        palette,
      };
    },

    getAudioPcm() {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return null;
      }
      const ex = core.exports;
      if (
        typeof ex.dos_get_audio_len !== "function" ||
        typeof ex.dos_get_audio_ptr !== "function" ||
        typeof ex.dos_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const len = ex.dos_get_audio_len() >>> 0;
      if (len === 0) return null;
      const ptr = ex.dos_get_audio_ptr() >>> 0;
      const sampleRate = ex.dos_get_audio_sample_rate() >>> 0;
      const byteLen = len * 4;
      const memBuf = core.memory.buffer;
      if (ptr + byteLen > memBuf.byteLength || (ptr & 1) !== 0) return null;
      return {
        sampleRate,
        channels: 2,
        samples: new Int16Array(memBuf, ptr, len * 2).slice(),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "dos",
    "DOS",
    DOS_SYSTEM_DESCRIPTOR
  );
  if (options && typeof options === "object" && !Array.isArray(options)) {
    if ("coreWasmModule" in options && options.coreWasmModule !== undefined) {
      return createDosAdapter({
        systemDescriptor: descriptor,
        coreWasmModule: options.coreWasmModule,
      });
    }
    if ("coreWasmBytes" in options && options.coreWasmBytes !== undefined) {
      return createDosAdapter({
        systemDescriptor: descriptor,
        coreWasmBytes: options.coreWasmBytes,
      });
    }
  }
  return createDosAdapter(descriptor);
}
