// Clean-room bounded Sega Genesis / Mega Drive Homebrew adapter (Contract #1-#4).
//
// Executes genuine Motorola 68000 big-endian homebrew ROMs inside an import-free
// Zig 0.16.0 wasm32-freestanding core with TMSS-free direct vector boot
// (zero proprietary Sega BIOS/TMSS bytes).
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict Genesis/Mega Drive ROM header validator (size >= 512, even alignment,
//   "SEGA MEGA DRIVE " or "SEGA GENESIS    " at 0x0100, valid 68K reset vectors,
//   valid ROM start/end bounds at 0x01A0..0x01A7)
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Contract #4 Live Debug (getDebugState, readMemory, getVramSnapshot) kept
//   strictly separate from getDiagnostics()

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
} from "../system-registry.mjs";

export const GENESIS_WIDTH = 320;
export const GENESIS_HEIGHT = 224;
export const GENESIS_FB_BYTES = GENESIS_WIDTH * GENESIS_HEIGHT * 4; // 286,720
export const GENESIS_RAM_BYTES = 65_536; // 64 KiB 68K Main RAM
export const GENESIS_VRAM_BYTES = 65_536; // 64 KiB VDP VRAM
export const GENESIS_CRAM_BYTES = 128; // 64 x 9-bit Genesis colors
export const GENESIS_MIN_ROM_BYTES = 512;
export const GENESIS_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const GENESIS_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const GENESIS_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const GENESIS_PAGE_BYTES = 65_536;
export const GENESIS_CYCLES_PER_FRAME = 127_856;
export const GENESIS_DEFAULT_MAX_FUEL = 200_000;
export const GENESIS_MAX_FUEL_PER_FRAME = 2_000_000;
export const GENESIS_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/genesis/core/genesis_core.wasm", import.meta.url)
    : null;

const BUDGET_MS = 1000 / 60;

export const GENESIS_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "genesis",
  profileId: "genesis-homebrew",
  displayName: "Sega Genesis / Mega Drive (Homebrew)",
  runtimeId: "genesis-m68k-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Sega Genesis / Mega Drive",
    tier: "homebrew-subset",
    guestFormat: "Sega Genesis / Mega Drive homebrew ROM (.md, .bin, .gen)",
    scope:
      "Clean-room Zig WASM Motorola 68000 + Z80 co-processor + VDP (Plane A/B/Window, SAT sprites, VDP DMA) + SN76489 PSG + YM2612 OPN2 FM/DAC core (320x224 9-bit CRAM, 64 KiB 68K RAM, 64 KiB VRAM, Level 6 VBlank IRQ, Joypad 1 TH-muxed input, zero proprietary Sega TMSS/BIOS bytes). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/genesis.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/genesis.mjs",
  status: "experimental",
  extensions: [".md", ".bin", ".gen"],
  limits: {
    maxRomBytes: GENESIS_MAX_ROM_BYTES,
    maxMemoryBytes: GENESIS_MAX_MEMORY_BYTES,
    maxFuelPerFrame: GENESIS_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: GENESIS_WIDTH,
    height: GENESIS_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-8"],
    stepMode: "instruction",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/pixel-clover/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
    revision: "79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
    vendorUrl: "https://github.com/developing-today-vendored/sandopolis/tree/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf",
    licenseUrl: "https://github.com/pixel-clover/sandopolis/blob/79fc2da2a1f4f149c39d8a23c5f0ae5a1e58d8cf/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/genesis.json",
  },
  cabinetRoute: "/try/system/genesis/",
});

export const GENESIS_BUTTON = Object.freeze({
  UP: 1 << 0,
  DOWN: 1 << 1,
  LEFT: 1 << 2,
  RIGHT: 1 << 3,
  B: 1 << 4,
  C: 1 << 5,
  A: 1 << 6,
  START: 1 << 7,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    ArrowUp: GENESIS_BUTTON.UP,
    ArrowDown: GENESIS_BUTTON.DOWN,
    ArrowLeft: GENESIS_BUTTON.LEFT,
    ArrowRight: GENESIS_BUTTON.RIGHT,
    z: GENESIS_BUTTON.A,
    Z: GENESIS_BUTTON.A,
    x: GENESIS_BUTTON.B,
    X: GENESIS_BUTTON.B,
    c: GENESIS_BUTTON.C,
    C: GENESIS_BUTTON.C,
    Enter: GENESIS_BUTTON.START,
  }),
);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_rom",
  2: "rom_too_large",
  3: "unaligned_rom",
  4: "bad_magic",
  5: "invalid_reset_vector",
  6: "invalid_rom_bounds",
  7: "invalid_instruction",
  8: "bad_state_header",
  9: "fuel_exhausted",
  10: "address_error",
});

// Defensive binary buffer validation (mirrors GBA/NES/GB adapters)
const ARRAY_BUFFER_BYTE_LENGTH_GET = Object.getOwnPropertyDescriptor(
  ArrayBuffer.prototype,
  "byteLength",
)?.get;
const ARRAY_BUFFER_DETACHED_GET = Object.getOwnPropertyDescriptor(
  ArrayBuffer.prototype,
  "detached",
)?.get;
const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TYPED_ARRAY_TAG_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  Symbol.toStringTag,
)?.get;
const TYPED_ARRAY_BUFFER_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "buffer",
)?.get;
const TYPED_ARRAY_BYTE_OFFSET_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteOffset",
)?.get;
const TYPED_ARRAY_BYTE_LENGTH_GET = Object.getOwnPropertyDescriptor(
  TYPED_ARRAY_PROTO,
  "byteLength",
)?.get;

function safeErrorMessage(err) {
  try {
    if (err instanceof Error && typeof err.message === "string") {
      return err.message;
    }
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

// ---------- Base64 & Plain Envelope Snapshot Helpers ----------

const B64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_LOOKUP = new Int16Array(128).fill(-1);
for (let i = 0; i < B64_ALPHABET.length; i++) {
  B64_LOOKUP[B64_ALPHABET.charCodeAt(i)] = i;
}

function bytesToBase64(bytes) {
  let out = "";
  const len = bytes.length;
  for (let i = 0; i < len; i += 3) {
    const a = bytes[i];
    const b = i + 1 < len ? bytes[i + 1] : 0;
    const c = i + 2 < len ? bytes[i + 2] : 0;
    const triple = (a << 16) | (b << 8) | c;
    out += B64_ALPHABET[(triple >> 18) & 63];
    out += B64_ALPHABET[(triple >> 12) & 63];
    out += i + 1 < len ? B64_ALPHABET[(triple >> 6) & 63] : "=";
    out += i + 2 < len ? B64_ALPHABET[triple & 63] : "=";
  }
  return out;
}

function decodeCanonicalBase64(str, maxDecodedBytes) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) {
    return null;
  }
  let pad = 0;
  if (str.endsWith("==")) pad = 2;
  else if (str.endsWith("=")) pad = 1;
  const outLen = (str.length / 4) * 3 - pad;
  if (outLen <= 0 || outLen > maxDecodedBytes) return null;

  const out = new Uint8Array(outLen);
  let oi = 0;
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
      if (!isLast || c3 !== 61 || (v1 & 0x0f) !== 0) return null;
    } else {
      if (c2 >= 128) return null;
      v2 = B64_LOOKUP[c2];
      if (v2 < 0) return null;
    }
    if (c3 === 61) {
      if (!isLast) return null;
      if (c2 !== 61 && (v2 & 0x03) !== 0) return null;
    } else {
      if (c3 >= 128) return null;
      v3 = B64_LOOKUP[c3];
      if (v3 < 0) return null;
    }
    const triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
    out[oi++] = (triple >> 16) & 0xff;
    if (oi < outLen) out[oi++] = (triple >> 8) & 0xff;
    if (oi < outLen) out[oi++] = triple & 0xff;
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
    return { ok: false, code: "invalid_envelope", reason: "save envelope nesting too deep" };
  }
  if (activeStack.has(val)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope contains circular reference" };
  }
  state.nodes += 1;
  if (state.nodes > MAX_ENVELOPE_NODES) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope exceeds maximum node count" };
  }
  if (ArrayBuffer.isView(val) || val instanceof ArrayBuffer) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope contains binary view" };
  }
  if (Array.isArray(val)) {
    activeStack.add(val);
    const out = [];
    for (let i = 0; i < val.length; i++) {
      const item = snapshotPlainValueOnce(val[i], depth + 1, activeStack, state);
      if (!item.ok) return item;
      out.push(item.value);
    }
    activeStack.delete(val);
    return { ok: true, value: out };
  }
  const proto = Object.getPrototypeOf(val);
  if (proto !== Object.prototype && proto !== null) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must contain plain objects" };
  }
  if (Object.getOwnPropertySymbols(val).length > 0) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must not contain symbol keys" };
  }
  activeStack.add(val);
  const out = Object.create(null);
  for (const key of Object.keys(val)) {
    if (FORBIDDEN_ENVELOPE_KEYS.has(key)) {
      return { ok: false, code: "invalid_envelope", reason: `forbidden key '${key}' in save envelope` };
    }
    const item = snapshotPlainValueOnce(val[key], depth + 1, activeStack, state);
    if (!item.ok) return item;
    out[key] = item.value;
  }
  activeStack.delete(val);
  return { ok: true, value: out };
}

function snapshotRestoreEnvelopeOnce(envelope) {
  if (!envelope || typeof envelope !== "object" || Array.isArray(envelope)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must be a plain object" };
  }
  try {
    return snapshotPlainValueOnce(envelope, 0, new Set(), { nodes: 0 });
  } catch (err) {
    return {
      ok: false,
      code: "invalid_envelope",
      reason: `failed reading save envelope: ${safeErrorMessage(err)}`,
    };
  }
}

// ---------- Pre-Compile WASM Section Validator ----------

// W3C WebAssembly binary canonical section ordering (DataCount=12 precedes Code=10)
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
    const b = bytes[state.pos++];
    if (i === 4 && (b & 0xf0) !== 0) {
      return { ok: false, code: "leb128_overflow", reason: "LEB128 u32 overflow" };
    }
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "leb128_overflow", reason: "LEB128 u32 exceeds 5 bytes" };
}

/**
 * Pure-JS pre-compile validator for the Genesis WASM core binary.
 * Requires binary size <= maxCoreBytes, strictly import-free WASM (no secId === 2),
 * no start section (secId === 8), no unknown section IDs (> 12), canonical W3C
 * section ordering without duplicates, and exactly one bounded memory section
 * with max-limit flag within maxMemoryBytes.
 */
export function validateGenesisCoreWasm(
  input,
  {
    maxMemoryBytes = GENESIS_MAX_MEMORY_BYTES,
    maxCoreBytes = GENESIS_MAX_CORE_WASM_BYTES,
  } = {},
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return {
      ok: false,
      code: "invalid_input",
      reason: "core WASM must be Uint8Array or ArrayBuffer",
    };
  }
  if (bytes.length > maxCoreBytes) {
    return {
      ok: false,
      code: "core_too_large",
      reason: `WASM binary size ${bytes.length} exceeds limit ${maxCoreBytes}`,
    };
  }
  if (bytes.length < 8) {
    return {
      ok: false,
      code: "truncated_header",
      reason: "WASM binary shorter than 8-byte header",
    };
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

  const maxPages = Math.floor(maxMemoryBytes / GENESIS_PAGE_BYTES);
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
      return {
        ok: false,
        code: "truncated_section",
        reason: `WASM section ${secId} exceeds EOF`,
      };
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
        reason: "Genesis core WASM must not contain an import section (section 2)",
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
      for (let i = 0; i < countRes.value; i++) {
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
          return {
            ok: false,
            code: "memory_too_small",
            reason: "WASM memory must be >= 1 page",
          };
        }
        if (minRes.value > maxPages || maxVal > maxPages || minRes.value > maxVal) {
          return {
            ok: false,
            code: "memory_too_large",
            reason: `WASM memory limits (${minRes.value}..${maxVal} pages) exceed ${maxPages} pages`,
          };
        }
        definedMemory = true;
        declaredPages = maxVal;
      }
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
      reason: "Genesis core WASM must declare a bounded linear memory section",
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

// ---------- Strict Genesis / Mega Drive ROM Validator ----------

const VALID_CONSOLE_SIGNATURES = Object.freeze([
  "SEGA MEGA DRIVE ",
  "SEGA GENESIS    ",
]);

/**
 * Strict Sega Genesis / Mega Drive ROM header & 68000 vector validator.
 */
export function validateGenesisRom(
  input,
  {
    maxRomBytes = GENESIS_MAX_ROM_BYTES,
    profileId = GENESIS_SYSTEM_DESCRIPTOR.profileId,
  } = {},
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return {
      ok: false,
      code: "invalid_input",
      reason: "ROM bytes must be Uint8Array or ArrayBuffer",
    };
  }
  if (bytes.length === 0) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: "ROM is empty (minimum 512 bytes for 68K vectors and Sega header)",
    };
  }
  if (bytes.length < GENESIS_MIN_ROM_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `ROM size ${bytes.length} is smaller than 512-byte Genesis header`,
    };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if ((bytes.length & 1) !== 0) {
    return {
      ok: false,
      code: "unaligned_rom",
      reason: `ROM size ${bytes.length} must be 16-bit word aligned`,
    };
  }

  const decoder = new TextDecoder("ascii", { fatal: false });
  const consoleSignature = decoder.decode(bytes.subarray(0x0100, 0x0110));
  if (!VALID_CONSOLE_SIGNATURES.includes(consoleSignature)) {
    return {
      ok: false,
      code: "bad_magic",
      reason: `Genesis header at 0x0100 must be 'SEGA MEGA DRIVE ' or 'SEGA GENESIS    '`,
    };
  }

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const initialSsp = view.getUint32(0x0000, false);
  const initialPc = view.getUint32(0x0004, false);
  if (
    (initialSsp & 1) !== 0 ||
    (initialPc & 1) !== 0 ||
    initialPc < 0x0200 ||
    initialPc >= bytes.length
  ) {
    return {
      ok: false,
      code: "invalid_reset_vector",
      reason: `Invalid 68000 reset vector (SSP=0x${initialSsp.toString(16)}, PC=0x${initialPc.toString(16)})`,
    };
  }

  const romStart = view.getUint32(0x01a0, false);
  const romEnd = view.getUint32(0x01a4, false);
  if (romStart !== 0 || romEnd < romStart) {
    return {
      ok: false,
      code: "invalid_rom_bounds",
      reason: `Invalid Genesis ROM bounds (0x${romStart.toString(16)}..0x${romEnd.toString(16)})`,
    };
  }

  const title = decoder.decode(bytes.subarray(0x0120, 0x0150)).trim();

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
    consoleSignature,
    title,
    initialSsp,
    initialPc,
    romStart,
    romEnd,
  };
}

// ---------- WASM Core Instantiation ----------

function instantiateGenesisCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateGenesisCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile Genesis core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate Genesis core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return {
      ok: false,
      code: "missing_memory_export",
      reason: "Genesis core WASM must export memory",
    };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return {
      ok: false,
      code: "abi_mismatch",
      reason: "Genesis core WASM plaza_abi_version must return 1",
    };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `Genesis core WASM plaza_abi_version trapped: ${safeErrorMessage(err)}`,
    };
  }
  if (abiVersion !== 1) {
    return {
      ok: false,
      code: "abi_mismatch",
      reason: "Genesis core WASM plaza_abi_version must return 1",
    };
  }

  const requiredExports = [
    "genesis_reset",
    "genesis_load_rom",
    "genesis_step_instruction",
    "genesis_run_frame",
    "genesis_set_input",
    "genesis_save_state",
    "genesis_load_state",
    "genesis_get_fb_ptr",
    "genesis_get_fb_len",
    "genesis_get_rom_ptr",
    "genesis_get_rom_cap",
    "genesis_get_ram_ptr",
    "genesis_get_ram_len",
    "genesis_get_vram_ptr",
    "genesis_get_vram_len",
    "genesis_get_cram_ptr",
    "genesis_get_cram_len",
    "genesis_get_state_ptr",
    "genesis_get_state_len",
    "genesis_get_pc",
    "genesis_get_sp",
    "genesis_get_sr",
    "genesis_get_dreg",
    "genesis_get_areg",
    "genesis_read_byte",
    "genesis_get_cycles",
    "genesis_get_frame_count",
    "genesis_get_halted",
    "genesis_get_last_error",
    "genesis_get_fuel_used",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `Genesis core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `Genesis core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, romPtr, romCap, ramPtr, ramLen, vramPtr, vramLen, cramPtr, cramLen, statePtr, stateLen;
  try {
    fbPtr = ex.genesis_get_fb_ptr() >>> 0;
    fbLen = ex.genesis_get_fb_len() >>> 0;
    romPtr = ex.genesis_get_rom_ptr() >>> 0;
    romCap = ex.genesis_get_rom_cap() >>> 0;
    ramPtr = ex.genesis_get_ram_ptr() >>> 0;
    ramLen = ex.genesis_get_ram_len() >>> 0;
    vramPtr = ex.genesis_get_vram_ptr() >>> 0;
    vramLen = ex.genesis_get_vram_len() >>> 0;
    cramPtr = ex.genesis_get_cram_ptr() >>> 0;
    cramLen = ex.genesis_get_cram_len() >>> 0;
    statePtr = ex.genesis_get_state_ptr() >>> 0;
    stateLen = ex.genesis_get_state_len() >>> 0;
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `Genesis core WASM ABI pointer query trapped: ${safeErrorMessage(err)}`,
    };
  }

  if (fbLen !== GENESIS_FB_BYTES || fbPtr + fbLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core framebuffer bounds (${fbPtr}+${fbLen}) invalid for memory size ${memLen}`,
    };
  }
  if (ramLen !== GENESIS_RAM_BYTES || ramPtr + ramLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core RAM bounds (${ramPtr}+${ramLen}) invalid for memory size ${memLen}`,
    };
  }
  if (vramLen !== GENESIS_VRAM_BYTES || vramPtr + vramLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core VRAM bounds (${vramPtr}+${vramLen}) invalid for memory size ${memLen}`,
    };
  }
  if (cramLen !== GENESIS_CRAM_BYTES || cramPtr + cramLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core CRAM bounds (${cramPtr}+${cramLen}) invalid for memory size ${memLen}`,
    };
  }
  if (romCap < GENESIS_MIN_ROM_BYTES || romPtr + romCap > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core ROM bounds (${romPtr}+${romCap}) invalid for memory size ${memLen}`,
    };
  }
  if (stateLen === 0 || stateLen < ramLen || statePtr + stateLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `Genesis core state bounds (${statePtr}+${stateLen}) invalid for memory size ${memLen}`,
    };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

// ---------- Adapter Factory ----------

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createGenesisAdapter(arg = GENESIS_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createGenesisAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }",
    );
  }
  let rawDescriptor = GENESIS_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;

  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(
          `Unknown createGenesisAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`,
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
      `Unknown createGenesisAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`,
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "genesis", "Genesis");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  if (!Number.isInteger(maxFuel) || maxFuel < 1 || maxFuel > GENESIS_MAX_FUEL_PER_FRAME) {
    throw new Error(
      `Invalid Genesis system descriptor: limits.maxFuelPerFrame must be an integer in [1, ${GENESIS_MAX_FUEL_PER_FRAME}]`,
    );
  }

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid Genesis core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error(
          "Invalid Genesis core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
        );
      }
      const cloned = new Uint8Array(rawCore);
      const check = validateGenesisCoreWasm(cloned, {
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      });
      if (!check.ok) {
        throw new Error(`Invalid Genesis core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  const rgbaOut = new Uint8Array(GENESIS_FB_BYTES);

  let core = null;
  let pinnedRomBytes = null;
  let pinnedCoreBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let inputMask = 0;
  let frameDirty = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let renderMs = 0;
  let lastErrorCode = null;

  function syncFramebufferFromCore(targetCore) {
    const t0 = performance.now();
    const fbPtr = targetCore.exports.genesis_get_fb_ptr() >>> 0;
    const fbLen = targetCore.exports.genesis_get_fb_len() >>> 0;
    if (fbLen !== GENESIS_FB_BYTES) {
      return { ok: false, code: "abi_bounds_error", reason: "unexpected framebuffer length" };
    }
    const fbView = sliceWasmBytes(targetCore, fbPtr, fbLen);
    if (!fbView) {
      return {
        ok: false,
        code: "abi_bounds_error",
        reason: "Genesis framebuffer exceeds WASM linear memory",
      };
    }
    rgbaOut.set(fbView);
    renderMs = performance.now() - t0;
    return { ok: true };
  }

  function loadCoreWithRom(romClone, coreClone) {
    const inst = instantiateGenesisCore(coreClone, descriptor.limits.maxMemoryBytes);
    if (!inst.ok) return inst;

    const ex = inst.exports;
    try {
      const romPtr = ex.genesis_get_rom_ptr() >>> 0;
      const romCap = ex.genesis_get_rom_cap() >>> 0;
      if (romClone.length > romCap) {
        return {
          ok: false,
          code: "rom_too_large",
          reason: `ROM size ${romClone.length} exceeds core buffer capacity ${romCap}`,
        };
      }
      const romView = sliceWasmBytes(inst, romPtr, romCap);
      if (!romView) {
        return { ok: false, code: "abi_bounds_error", reason: "ROM buffer out of WASM bounds" };
      }
      romView.fill(0);
      romView.set(romClone);

      const rc = ex.genesis_load_rom(romClone.length) | 0;
      if (rc !== 0) {
        const errId = rc < 0 ? -rc : rc;
        const code = CORE_ERROR_CODES[errId] ?? "rom_load_failed";
        return {
          ok: false,
          code,
          reason: `Genesis core rejected ROM with code ${code} (${rc})`,
        };
      }
    } catch (err) {
      return {
        ok: false,
        code: "wasm_trap",
        reason: `Genesis core trapped during load: ${safeErrorMessage(err)}`,
      };
    }
    return { ok: true, core: inst };
  }

  return Object.freeze({
    describe() {
      return descriptor;
    },

    validate(bytes) {
      return validateGenesisRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
    },

    load(bytes, meta = undefined) {
      const t0 = performance.now();
      const romRaw = toBytes(bytes);
      if (!romRaw) {
        return {
          ok: false,
          code: "invalid_input",
          reason: "ROM bytes must be Uint8Array or ArrayBuffer",
        };
      }
      const romClone = new Uint8Array(romRaw);
      const v = validateGenesisRom(romClone, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!v.ok) return v;

      let coreSource = defaultCoreBytes;
      let cartId = "genesis/cartridge";
      if (meta !== undefined && meta !== null) {
        if (typeof meta !== "object" || Array.isArray(meta)) {
          return { ok: false, code: "invalid_meta", reason: "load meta must be an object" };
        }
        const rawMetaCore =
          meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
        if (rawMetaCore !== undefined) {
          if (rawMetaCore instanceof WebAssembly.Module) {
            coreSource = rawMetaCore;
          } else {
            const metaCoreRaw = toBytes(rawMetaCore);
            if (!metaCoreRaw) {
              return {
                ok: false,
                code: "invalid_input",
                reason: "meta.coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
              };
            }
            coreSource = new Uint8Array(metaCoreRaw);
          }
        }
        if (typeof meta.cartId === "string" && meta.cartId.length > 0 && meta.cartId.length <= 128) {
          cartId = meta.cartId;
        }
      }

      if (!coreSource) {
        return {
          ok: false,
          code: "missing_core_wasm",
          reason: "Genesis coreWasmBytes or coreWasmModule must be supplied in adapter options or load()",
        };
      }

      const coreClone =
        coreSource instanceof WebAssembly.Module ? coreSource : new Uint8Array(coreSource);
      const booted = loadCoreWithRom(romClone, coreClone);
      if (!booted.ok) return booted;

      const fbSync = syncFramebufferFromCore(booted.core);
      if (!fbSync.ok) return fbSync;

      // Atomic commit
      core = booted.core;
      pinnedRomBytes = romClone;
      pinnedCoreBytes = coreClone;
      loadedSha256 = v.digest;
      loadedCartId = cartId;
      loaded = true;
      paused = false;
      inputMask = 0;
      frameDirty = true;
      lastErrorCode = null;
      loadMs = performance.now() - t0;

      return {
        ok: true,
        digest: v.digest,
        sizeBytes: v.sizeBytes,
        profileId: descriptor.profileId,
        coreDigest: booted.core.coreDigest,
      };
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, code: "not_loaded", reason: "no Genesis ROM loaded" };
      }
      if (paused) {
        const fc = core.exports.genesis_get_frame_count() >>> 0;
        return { ok: true, ran: false, frameCount: fc, frameDirty };
      }

      const t0 = performance.now();
      let rc;
      try {
        core.exports.genesis_set_input(inputMask & 0xff);
        const tGuest = performance.now();
        rc = core.exports.genesis_run_frame(maxFuel) | 0;
        guestMs = performance.now() - tGuest;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          frameCount: 0,
          frameDirty: false,
          code: "wasm_trap",
          reason: `Genesis core trapped in runFrame: ${safeErrorMessage(err)}`,
        };
      }

      const fbSync = syncFramebufferFromCore(core);
      if (!fbSync.ok) {
        lastErrorCode = fbSync.code;
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, ...fbSync };
      }

      const fc = core.exports.genesis_get_frame_count() >>> 0;
      const fuel = core.exports.genesis_get_fuel_used() >>> 0;
      const errId = core.exports.genesis_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[errId] ?? null;
      frameDirty = core.exports.genesis_get_frame_dirty() !== 0;
      frameMs = performance.now() - t0;
      abiMs = Math.max(0, frameMs - guestMs - renderMs);

      if (rc < 0) {
        return {
          ok: false,
          ran: false,
          frameCount: fc,
          frameDirty,
          fuelUsed: fuel,
          frameMs,
          guestMs,
          code: lastErrorCode ?? "cpu_error",
          reason: `Genesis CPU halted with error ${lastErrorCode ?? rc}`,
        };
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
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, code: "not_loaded", reason: "no Genesis ROM loaded" };
      }
      if (paused) {
        const fc = core.exports.genesis_get_frame_count() >>> 0;
        return { ok: true, ran: false, frameCount: fc, frameDirty };
      }
      let rc;
      try {
        core.exports.genesis_set_input(inputMask & 0xff);
        rc = core.exports.genesis_step_instruction() | 0;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          frameCount: 0,
          frameDirty: false,
          code: "wasm_trap",
          reason: `Genesis core trapped in step: ${safeErrorMessage(err)}`,
        };
      }

      const fbSync = syncFramebufferFromCore(core);
      if (!fbSync.ok) {
        lastErrorCode = fbSync.code;
        return { ok: false, ran: false, frameCount: 0, frameDirty: false, ...fbSync };
      }

      const fc = core.exports.genesis_get_frame_count() >>> 0;
      const pcVal = core.exports.genesis_get_pc() >>> 0;
      const cycLo = core.exports.genesis_get_cycles() >>> 0;
      const cycHi = core.exports.genesis_get_cycles_hi() >>> 0;
      const errId = core.exports.genesis_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[errId] ?? null;
      frameDirty = core.exports.genesis_get_frame_dirty() !== 0;

      if (rc < 0) {
        return {
          ok: false,
          ran: false,
          frameCount: fc,
          frameDirty,
          pc: pcVal,
          cycles: cycHi * 0x100000000 + cycLo,
          code: lastErrorCode ?? "cpu_error",
          reason: `Genesis CPU step error ${lastErrorCode ?? rc}`,
        };
      }

      return {
        ok: true,
        ran: rc > 0,
        frameCount: fc,
        frameDirty,
        pc: pcVal,
        cycles: cycHi * 0x100000000 + cycLo,
      };
    },

    tickTimer() {
      const fc = loaded && core ? core.exports.genesis_get_frame_count() >>> 0 : 0;
      return { ok: true, frameCount: fc };
    },

    setInput(input) {
      if (!input || typeof input !== "object") return;
      if (typeof input.buttons === "number" && Number.isFinite(input.buttons)) {
        inputMask = (input.buttons | 0) & 0xff;
        if (loaded && core) {
          try {
            core.exports.genesis_set_input(inputMask);
          } catch {
            // ignore
          }
        }
      }
    },

    keyDown(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask | bit) & 0xff;
      if (loaded && core) {
        try {
          core.exports.genesis_set_input(inputMask);
        } catch {
          // ignore
        }
      }
      return true;
    },

    keyUp(key) {
      if (typeof key !== "string") return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask = (inputMask & ~bit) & 0xff;
      if (loaded && core) {
        try {
          core.exports.genesis_set_input(inputMask);
        } catch {
          // ignore
        }
      }
      return true;
    },

    sendText() {
      return { ok: false, reason: "Genesis uses gamepad input, not text streams" };
    },

    getFrame() {
      const dirty = frameDirty;
      frameDirty = false;
      return {
        width: GENESIS_WIDTH,
        height: GENESIS_HEIGHT,
        rgba: new Uint8Array(rgbaOut),
        dirty,
      };
    },

    getAudioPcm() {
      if (
        !loaded ||
        !core ||
        typeof core.exports.genesis_get_audio_ptr !== "function" ||
        typeof core.exports.genesis_get_audio_len !== "function" ||
        typeof core.exports.genesis_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const frames = core.exports.genesis_get_audio_len() >>> 0;
      if (frames === 0) return null;
      const ptr = core.exports.genesis_get_audio_ptr() >>> 0;
      const sampleRate = core.exports.genesis_get_audio_sample_rate() >>> 0;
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
        return { ok: false, code: "not_loaded", reason: "no Genesis ROM loaded to reset" };
      }
      const booted = loadCoreWithRom(pinnedRomBytes, pinnedCoreBytes);
      if (!booted.ok) return booted;
      const fbSync = syncFramebufferFromCore(booted.core);
      if (!fbSync.ok) return fbSync;

      core = booted.core;
      paused = false;
      inputMask = 0;
      frameDirty = true;
      lastErrorCode = null;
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
      frameDirty = false;
      rgbaOut.fill(0);
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      renderMs = 0;
      lastErrorCode = null;
    },

    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no Genesis ROM loaded to snapshot" };
      }
      try {
        const len = core.exports.genesis_save_state() >>> 0;
        const ptr = core.exports.genesis_get_state_ptr() >>> 0;
        const view = sliceWasmBytes(core, ptr, len);
        if (!view) {
          return { ok: false, code: "abi_bounds_error", reason: "state buffer out of bounds" };
        }
        const stateCopy = new Uint8Array(view);
        const stateSha256 = sha256Hex(stateCopy);
        const envelope = createSaveEnvelope({
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          cartId: loadedCartId ?? "genesis/cartridge",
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
      } catch (err) {
        return {
          ok: false,
          code: "wasm_trap",
          reason: `Genesis core trapped during snapshot: ${safeErrorMessage(err)}`,
        };
      }
    },

    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no Genesis ROM loaded to restore" };
      }
      const snap = snapshotRestoreEnvelopeOnce(envelope);
      if (!snap.ok) return snap;

      const env = snap.value;
      const check = validateSaveEnvelope(env, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        return {
          ok: false,
          code: check.code ?? "invalid_envelope",
          reason: check.reason ?? (check.errors ? check.errors.join("; ") : "invalid save envelope"),
        };
      }
      if (env.stateVersion !== 1) {
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported Genesis save stateVersion ${env.stateVersion} (expected 1)`,
        };
      }

      const p = env.payload;
      if (
        !p ||
        typeof p !== "object" ||
        typeof p.stateBase64 !== "string" ||
        typeof p.stateSha256 !== "string" ||
        typeof p.paused !== "boolean" ||
        typeof p.inputMask !== "number" ||
        !Number.isInteger(p.inputMask) ||
        p.inputMask < 0 ||
        p.inputMask > 0xff
      ) {
        return {
          ok: false,
          code: "invalid_payload",
          reason: "Genesis save payload missing required fields",
        };
      }

      const expectedStateLen = core.exports.genesis_get_state_len() >>> 0;
      const decoded = decodeCanonicalBase64(p.stateBase64, expectedStateLen);
      if (!decoded || decoded.length !== expectedStateLen) {
        return {
          ok: false,
          code: "invalid_state_encoding",
          reason: "Genesis save state base64 is invalid or wrong length",
        };
      }
      if (sha256Hex(decoded) !== p.stateSha256) {
        return {
          ok: false,
          code: "state_checksum_mismatch",
          reason: "Genesis save state SHA-256 mismatch",
        };
      }

      // Backup current state for atomic rollback if WASM load fails
      let backupState = null;
      try {
        const curLen = core.exports.genesis_save_state() >>> 0;
        const ptr = core.exports.genesis_get_state_ptr() >>> 0;
        const curView = sliceWasmBytes(core, ptr, curLen);
        if (curView) backupState = new Uint8Array(curView);

        const stateView = sliceWasmBytes(core, ptr, expectedStateLen);
        if (!stateView) {
          return { ok: false, code: "abi_bounds_error", reason: "state buffer out of bounds" };
        }
        stateView.set(decoded);
        const rc = core.exports.genesis_load_state(decoded.length) | 0;
        if (rc !== 0) {
          if (backupState) {
            stateView.set(backupState);
            core.exports.genesis_load_state(backupState.length);
          }
          return {
            ok: false,
            code: "bad_state_header",
            reason: `Genesis core rejected state payload (${rc})`,
          };
        }
      } catch (err) {
        if (backupState) {
          try {
            const ptr = core.exports.genesis_get_state_ptr() >>> 0;
            const stateView = sliceWasmBytes(core, ptr, backupState.length);
            if (stateView) {
              stateView.set(backupState);
              core.exports.genesis_load_state(backupState.length);
            }
          } catch {
            // ignore
          }
        }
        return {
          ok: false,
          code: "wasm_trap",
          reason: `Genesis core trapped during restore: ${safeErrorMessage(err)}`,
        };
      }

      const fbSync = syncFramebufferFromCore(core);
      if (!fbSync.ok) return fbSync;

      paused = p.paused;
      inputMask = p.inputMask & 0xff;
      core.exports.genesis_set_input(inputMask);
      frameDirty = true;
      const errId = core.exports.genesis_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[errId] ?? null;
      return { ok: true };
    },

    getDiagnostics() {
      let cyclesLo = 0;
      let cyclesHi = 0;
      let budgetMisses = 0;
      let frameCountVal = 0;
      let fuelUsedVal = 0;
      let memBytesVal = 0;
      let pcVal = 0;
      let scanlineVal = 0;
      let coreHalted = !core;
      if (core) {
        try {
          cyclesLo = core.exports.genesis_get_cycles() >>> 0;
          cyclesHi =
            typeof core.exports.genesis_get_cycles_hi === "function"
              ? core.exports.genesis_get_cycles_hi() >>> 0
              : 0;
          budgetMisses =
            typeof core.exports.genesis_get_budget_misses === "function"
              ? core.exports.genesis_get_budget_misses() >>> 0
              : 0;
          frameCountVal = core.exports.genesis_get_frame_count() >>> 0;
          fuelUsedVal = core.exports.genesis_get_fuel_used() >>> 0;
          memBytesVal =
            core.memory && core.memory.buffer && !core.memory.buffer.detached
              ? core.memory.buffer.byteLength
              : 0;
          pcVal = core.exports.genesis_get_pc() >>> 0;
          scanlineVal =
            typeof core.exports.genesis_get_scanline === "function"
              ? core.exports.genesis_get_scanline() >>> 0
              : 0;
          coreHalted = core.exports.genesis_get_halted() !== 0;
        } catch {
          coreHalted = true;
        }
      }
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: frameCountVal,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: fuelUsedVal,
        memBytes: memBytesVal,
        cycles: cyclesHi * 0x100000000 + cyclesLo,
        pc: pcVal,
        timers: scanlineVal,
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

    // ---------- M3/M4 Contract #4: Live Debug & Memory Inspector (Local UI only) ----------

    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: 0,
          cycleCount: 0,
          frameCount: 0,
          memorySize: GENESIS_RAM_BYTES,
          vramSize: GENESIS_VRAM_BYTES,
          regions: [
            { name: "68K Main RAM (0xFF0000)", offset: 0, size: GENESIS_RAM_BYTES },
          ],
        };
      }
      const ex = core.exports;
      const registers = {};
      for (let i = 0; i < 8; i++) {
        registers[`D${i}`] = ex.genesis_get_dreg(i) >>> 0;
      }
      for (let i = 0; i < 8; i++) {
        registers[`A${i}`] = ex.genesis_get_areg(i) >>> 0;
      }
      const srVal = ex.genesis_get_sr() >>> 0;
      registers.SR = srVal;
      const cycLo = ex.genesis_get_cycles() >>> 0;
      const cycHi = typeof ex.genesis_get_cycles_hi === "function" ? ex.genesis_get_cycles_hi() >>> 0 : 0;
      return {
        pc: ex.genesis_get_pc() >>> 0,
        sp: ex.genesis_get_sp() >>> 0,
        registers,
        flags: {
          T: (srVal & 0x8000) !== 0,
          S: (srVal & 0x2000) !== 0,
          IPL: (srVal >> 8) & 7,
          X: (srVal & 0x0010) !== 0,
          N: (srVal & 0x0008) !== 0,
          Z: (srVal & 0x0004) !== 0,
          V: (srVal & 0x0002) !== 0,
          C: (srVal & 0x0001) !== 0,
        },
        cycleCount: cycHi * 0x100000000 + cycLo,
        frameCount: ex.genesis_get_frame_count() >>> 0,
        memorySize: GENESIS_RAM_BYTES,
        vramSize: GENESIS_VRAM_BYTES,
        regions: [
          { name: "68K Main RAM (0xFF0000)", offset: 0, size: GENESIS_RAM_BYTES },
        ],
      };
    },

    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const start = Number.isFinite(offset) ? Math.max(0, Math.min(GENESIS_RAM_BYTES, Math.trunc(offset))) : 0;
      const reqLen = Number.isFinite(length) ? Math.max(0, Math.trunc(length)) : 0;
      const end = Math.min(GENESIS_RAM_BYTES, start + reqLen);
      const actualLen = end - start;
      if (actualLen <= 0) return new Uint8Array(0);
      try {
        const ptr = core.exports.genesis_get_ram_ptr() >>> 0;
        const view = sliceWasmBytes(core, ptr + start, actualLen);
        return view ? new Uint8Array(view) : new Uint8Array(0);
      } catch {
        return new Uint8Array(0);
      }
    },

    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= GENESIS_RAM_BYTES) return false;
      try {
        const ptr = core.exports.genesis_get_ram_ptr() >>> 0;
        const view = sliceWasmBytes(core, ptr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      if (!loaded || !core) {
        return {
          width: GENESIS_WIDTH,
          height: GENESIS_HEIGHT,
          pixels: new Uint8Array(0),
          palette: [],
        };
      }
      const palette = [];
      try {
        const cramPtr = core.exports.genesis_get_cram_ptr() >>> 0;
        const cramView = sliceWasmBytes(core, cramPtr, GENESIS_CRAM_BYTES);
        if (cramView) {
          for (let i = 0; i < GENESIS_CRAM_BYTES; i += 2) {
            const word = (cramView[i] << 8) | cramView[i + 1];
            const r = Math.floor((((word >> 1) & 7) * 255) / 7);
            const g = Math.floor((((word >> 5) & 7) * 255) / 7);
            const b = Math.floor((((word >> 9) & 7) * 255) / 7);
            palette.push(((r << 16) | (g << 8) | b) >>> 0);
          }
        }
      } catch {
        // ignore
      }
      return {
        width: GENESIS_WIDTH,
        height: GENESIS_HEIGHT,
        pixels: new Uint8Array(rgbaOut),
        palette,
      };
    },
  });
}

export function createAdapter(options) {
  if (options === undefined || options === null) {
    return createGenesisAdapter();
  }
  if (typeof options !== "object") {
    return createGenesisAdapter(options);
  }
  const { descriptor, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "genesis",
    "Genesis",
    GENESIS_SYSTEM_DESCRIPTOR,
  );
  if (isDirectDescriptor) {
    return createGenesisAdapter(descriptor);
  }
  if (Array.isArray(options)) {
    return createGenesisAdapter(options);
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
      throw new Error(`Unknown createGenesisAdapter option '${key}' for Genesis adapter`);
    }
  }
  const opts = { systemDescriptor: descriptor };
  if (options.coreWasmModule !== undefined) {
    opts.coreWasmModule = options.coreWasmModule;
  } else if (options.coreWasmBytes !== undefined) {
    opts.coreWasmBytes = options.coreWasmBytes;
  }
  return createGenesisAdapter(opts);
}
