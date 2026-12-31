// Clean-room bounded Game Boy Advance Homebrew adapter (Contract #1-#4, Epic #31813, #31718).
//
// Executes genuine ARM7TDMI (ARM + Thumb) homebrew ROMs inside an import-free
// Zig 0.16.0 wasm32-freestanding core with firmware-free HLE boot and HLE SWI
// (zero proprietary Nintendo GBA BIOS bytes, zero Nintendo logo check).
//
// Enforces:
// - Pre-compile W3C WASM section validation (import-free, no start section,
//   single bounded linear memory <= maxMemoryBytes)
// - Defense-in-depth WebAssembly.Module.imports(mod).length === 0 check
// - Strict .gba ROM header validator (size, 0xB2 fixed byte 0x96, 0xBD
//   complement checksum, valid ARM B entry branch inside ROM bounds)
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshots & non-destructive mismatch/future-version refusal
// - Low-cardinality privacy-safe diagnostics

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  formatSafeSystemIdLabel,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const GBA_WIDTH = 240;
export const GBA_HEIGHT = 160;
export const GBA_FB_BYTES = GBA_WIDTH * GBA_HEIGHT * 4; // 153,600
export const GBA_EWRAM_BYTES = 256 * 1024; // 256 KiB
export const GBA_IWRAM_BYTES = 32 * 1024; // 32 KiB
export const GBA_SRAM_BYTES = 65_536; // 64 KiB
export const GBA_GUEST_RAM_BYTES = GBA_EWRAM_BYTES + GBA_IWRAM_BYTES + GBA_SRAM_BYTES; // 360,448
export const GBA_MIN_ROM_BYTES = 0xc0; // 192
export const GBA_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const GBA_MAX_BUS_READ_BYTES = GBA_MAX_ROM_BYTES; // 1 MiB cap per bus-mode read
export const GBA_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const GBA_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const GBA_PAGE_BYTES = 65_536;
export const GBA_CYCLES_PER_FRAME = 280_896;
export const GBA_DEFAULT_MAX_FUEL = 400_000;
export const GBA_MAX_FUEL_PER_FRAME = 2_000_000;
export const GBA_ROM_BASE = 0x08000000;
export const GBA_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/gba/core/gba_core.wasm", import.meta.url)
    : null;

const BUDGET_MS = 1000 / 60;

export const GBA_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "gba",
  profileId: "gba-hle-homebrew",
  displayName: "Game Boy Advance (Homebrew)",
  runtimeId: "gba-arm7tdmi-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Game Boy Advance",
    tier: "homebrew-subset",
    guestFormat: "Game Boy Advance homebrew ROM (.gba)",
    scope:
      "Clean-room Zig WASM ARM7TDMI (ARM+Thumb) firmware-free HLE core (240x160 BGR555, video modes 0/1/2/3/4/5, affine BG2/BG3 & affine/double-size OBJ, HLE boot/SWI with zero Nintendo BIOS bytes, 4-channel PSG + DirectSound A/B FIFO 44.1 kHz stereo PCM). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/gba.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/gba.mjs",
  status: "experimental",
  extensions: [".gba"],
  limits: {
    maxRomBytes: GBA_MAX_ROM_BYTES,
    maxMemoryBytes: GBA_MAX_MEMORY_BYTES,
    maxFuelPerFrame: GBA_DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: GBA_WIDTH,
    height: GBA_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-10"],
    stepMode: "instruction",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/skylersaleh/SkyEmu/tree/c40cef7797143a37ae57dc771cd32899e02191f9",
    revision: "c40cef7797143a37ae57dc771cd32899e02191f9",
    vendorUrl: "https://github.com/developing-today-vendored/SkyEmu/tree/c40cef7797143a37ae57dc771cd32899e02191f9",
    licenseUrl: "https://github.com/skylersaleh/SkyEmu/blob/c40cef7797143a37ae57dc771cd32899e02191f9/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/gba.json",
  },
  cabinetRoute: "/try/system/gba/",
});

export const GBA_BUTTON = Object.freeze({
  A: 1 << 0,
  B: 1 << 1,
  SELECT: 1 << 2,
  START: 1 << 3,
  RIGHT: 1 << 4,
  LEFT: 1 << 5,
  UP: 1 << 6,
  DOWN: 1 << 7,
  R: 1 << 8,
  L: 1 << 9,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    z: GBA_BUTTON.A,
    Z: GBA_BUTTON.A,
    x: GBA_BUTTON.B,
    X: GBA_BUTTON.B,
    Shift: GBA_BUTTON.SELECT,
    Enter: GBA_BUTTON.START,
    ArrowRight: GBA_BUTTON.RIGHT,
    ArrowLeft: GBA_BUTTON.LEFT,
    ArrowUp: GBA_BUTTON.UP,
    ArrowDown: GBA_BUTTON.DOWN,
    s: GBA_BUTTON.R,
    S: GBA_BUTTON.R,
    a: GBA_BUTTON.L,
    A: GBA_BUTTON.L,
  })
);

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_rom",
  2: "rom_too_large",
  3: "bad_fixed_byte",
  4: "bad_header_checksum",
  5: "invalid_entry_branch",
  6: "entry_out_of_bounds",
  7: "unimplemented_swi",
  8: "bad_state_header",
  9: "fuel_exhausted",
  10: "invalid_instruction",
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
    if (err instanceof Error) {
      const msg = err.message;
      if (typeof msg === "string") return msg;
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

const FORBIDDEN_ENVELOPE_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const MAX_ENVELOPE_DEPTH = 4;
const MAX_ENVELOPE_NODES = 10_000;

function snapshotPlainValueOnce(val, depth, activeStack, state) {
  if (val === null || typeof val !== "object") {
    if (typeof val === "function" || typeof val === "symbol") {
      return {
        ok: false,
        code: "invalid_envelope",
        reason: "save envelope contains non-data value",
      };
    }
    return { ok: true, value: val };
  }
  if (depth > MAX_ENVELOPE_DEPTH) {
    return {
      ok: false,
      code: "invalid_envelope",
      reason: "save envelope exceeds maximum nesting depth",
    };
  }
  if (activeStack.has(val)) {
    return {
      ok: false,
      code: "circular_payload",
      reason: "payload contains circular reference",
    };
  }
  state.count += 1;
  if (state.count > MAX_ENVELOPE_NODES) {
    return {
      ok: false,
      code: "payload_too_complex",
      reason: `payload exceeds max nodes (${MAX_ENVELOPE_NODES})`,
    };
  }
  activeStack.add(val);
  try {
    if (Array.isArray(val)) {
      if (Object.getPrototypeOf(val) !== Array.prototype) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope arrays must have plain Array prototype",
        };
      }
      const lenDesc = Object.getOwnPropertyDescriptor(val, "length");
      if (
        !lenDesc ||
        !Object.hasOwn(lenDesc, "value") ||
        lenDesc.get !== undefined ||
        lenDesc.set !== undefined ||
        !Number.isInteger(lenDesc.value) ||
        lenDesc.value < 0
      ) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope array has invalid length descriptor",
        };
      }
      const len = val.length;
      if (!Number.isInteger(len) || len !== lenDesc.value) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope array length mismatch",
        };
      }
      if (len > MAX_ENVELOPE_NODES || state.count + len > MAX_ENVELOPE_NODES) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: `array exceeds max nodes (${MAX_ENVELOPE_NODES})`,
        };
      }
      const ownKeys = Reflect.ownKeys(val);
      const slotCost = Math.max(len, ownKeys.length);
      if (ownKeys.length > MAX_ENVELOPE_NODES || state.count + slotCost > MAX_ENVELOPE_NODES) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: `array exceeds max nodes (${MAX_ENVELOPE_NODES})`,
        };
      }
      state.count += slotCost;
      for (const k of ownKeys) {
        if (typeof k === "string" && FORBIDDEN_ENVELOPE_KEYS.has(k)) {
          return {
            ok: false,
            code: "forbidden_key",
            reason: `forbidden key '${k}' in save envelope`,
          };
        }
      }
      for (const k of ownKeys) {
        if (typeof k === "symbol") {
          return {
            ok: false,
            code: "invalid_envelope",
            reason: "save envelope must not contain symbol properties",
          };
        }
        if (k === "length") continue;
        const idx = Number(k);
        if (!Number.isInteger(idx) || idx < 0 || idx >= len || String(idx) !== k) {
          return {
            ok: false,
            code: "invalid_envelope",
            reason: "save envelope arrays must not contain non-index properties",
          };
        }
      }
      const arrOut = [];
      for (let i = 0; i < len; i++) {
        const key = String(i);
        const desc = Object.getOwnPropertyDescriptor(val, key);
        if (!desc) {
          arrOut.push(undefined);
          continue;
        }
        if (!Object.hasOwn(desc, "value") || desc.get !== undefined || desc.set !== undefined) {
          return {
            ok: false,
            code: "invalid_envelope",
            reason: "save envelope must contain plain data properties only",
          };
        }
        const itemRes = snapshotPlainValueOnce(desc.value, depth + 1, activeStack, state);
        if (!itemRes.ok) return itemRes;
        arrOut.push(itemRes.value);
      }
      return { ok: true, value: arrOut };
    }

    const proto = Object.getPrototypeOf(val);
    if (proto !== Object.prototype && proto !== null) {
      return {
        ok: false,
        code: depth === 0 ? "invalid_envelope" : "invalid_payload",
        reason: "save envelope objects must have plain Object or null prototype",
      };
    }

    const out = {};
    const keys = Reflect.ownKeys(val);
    if (keys.length > MAX_ENVELOPE_NODES || state.count + keys.length > MAX_ENVELOPE_NODES) {
      return {
        ok: false,
        code: "payload_too_complex",
        reason: `object exceeds max nodes (${MAX_ENVELOPE_NODES})`,
      };
    }
    state.count += keys.length;
    for (const key of keys) {
      if (typeof key === "string" && FORBIDDEN_ENVELOPE_KEYS.has(key)) {
        return {
          ok: false,
          code: "forbidden_key",
          reason: `forbidden key '${key}' in save envelope`,
        };
      }
    }
    for (const key of keys) {
      if (typeof key === "symbol") {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope must not contain symbol properties",
        };
      }
    }
    for (const key of keys) {
      const desc = Object.getOwnPropertyDescriptor(val, key);
      if (!desc || !Object.hasOwn(desc, "value") || desc.get !== undefined || desc.set !== undefined) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: `save envelope property '${key}' must be a plain data property`,
        };
      }
      const propVal = desc.value;
      const isEnum = Boolean(desc.enumerable);
      const childRes = snapshotPlainValueOnce(propVal, depth + 1, activeStack, state);
      if (!childRes.ok) return childRes;
      if (isEnum) {
        Object.defineProperty(out, key, {
          value: childRes.value,
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
    }
    return { ok: true, value: out };
  } finally {
    activeStack.delete(val);
  }
}

function snapshotRestoreEnvelopeOnce(rawEnvelope) {
  try {
    if (!rawEnvelope || typeof rawEnvelope !== "object" || Array.isArray(rawEnvelope)) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope must be an object" };
    }
    const envProto = Object.getPrototypeOf(rawEnvelope);
    if (envProto !== Object.prototype && envProto !== null) {
      return { ok: false, code: "invalid_envelope", reason: "save envelope must be a plain object" };
    }
    return snapshotPlainValueOnce(rawEnvelope, 0, new Set(), { count: 0 });
  } catch (err) {
    return {
      ok: false,
      code: "invalid_envelope",
      reason: `Envelope property getter threw: ${safeErrorMessage(err)}`,
    };
  }
}

const NativeUint8Array = Uint8Array;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;

function bytesToBase64(bytes) {
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(
      NativeBufferFrom(bytes.buffer, bytes.byteOffset, bytes.byteLength),
      "base64"
    );
  }
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

const B64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const B64_VAL = new Int8Array(128).fill(-1);
for (let i = 0; i < B64_ALPHABET.length; i++) {
  B64_VAL[B64_ALPHABET.charCodeAt(i)] = i;
}

/**
 * Strict RFC 4648 canonical Base64 validator:
 * - No whitespace, exact 4-character quantum (mandatory '=' padding),
 * - Standard [A-Za-z0-9+/] alphabet only,
 * - Unused trailing padding bits must be strictly zero.
 */
export function isCanonicalBase64(s) {
  if (typeof s !== "string") return false;
  const len = s.length;
  if ((len & 3) !== 0) return false;
  if (len === 0) return true;
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(NativeBufferFrom(s, "base64"), "base64") === s;
  }

  const bodyEnd = len - 4;
  for (let i = 0; i < bodyEnd; i++) {
    const c = s.charCodeAt(i);
    if (c >= 128 || B64_VAL[c] < 0) return false;
  }

  const c0 = s.charCodeAt(bodyEnd);
  const c1 = s.charCodeAt(bodyEnd + 1);
  const c2 = s.charCodeAt(bodyEnd + 2);
  const c3 = s.charCodeAt(bodyEnd + 3);
  if (c0 >= 128 || B64_VAL[c0] < 0) return false;
  if (c1 >= 128 || B64_VAL[c1] < 0) return false;

  if (c3 === 0x3d /* '=' */) {
    if (c2 === 0x3d /* '=' */) {
      return (B64_VAL[c1] & 0x0f) === 0;
    }
    if (c2 >= 128 || B64_VAL[c2] < 0) return false;
    return (B64_VAL[c2] & 0x03) === 0;
  }
  if (c2 >= 128 || B64_VAL[c2] < 0) return false;
  if (c3 >= 128 || B64_VAL[c3] < 0) return false;
  return true;
}

function base64ToBytes(b64, alreadyValidated = false) {
  if (typeof b64 !== "string" || (b64.length & 3) !== 0) {
    throw new Error("non-canonical base64");
  }
  if (NativeBufferFrom && NativeBufferToString) {
    const buf = NativeBufferFrom(b64, "base64");
    if (!alreadyValidated && NativeBufferToString.call(buf, "base64") !== b64) {
      throw new Error("non-canonical base64");
    }
    return new NativeUint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  }
  if (!alreadyValidated && !isCanonicalBase64(b64)) {
    throw new Error("non-canonical base64");
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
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
    if ((byte & 0x80) === 0) return { ok: true, value: result >>> 0 };
    shift += 7;
  }
  return { ok: false, code: "overflow_leb128", reason: "u32 LEB128 too long" };
}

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

/**
 * Pure-JS pre-compile validator for the GBA WASM core binary.
 * Requires binary size <= maxCoreBytes, strictly import-free WASM (no secId === 2),
 * no start section (secId === 8), no unknown section IDs (> 12), canonical W3C
 * section ordering without duplicates, and exactly one bounded memory section
 * with valid flags within maxMemoryBytes.
 */
export function validateGbaCoreWasm(
  input,
  { maxMemoryBytes = GBA_MAX_MEMORY_BYTES, maxCoreBytes = GBA_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / GBA_PAGE_BYTES);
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
        reason: "GBA core WASM must not contain an import section (section 2)",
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
          return { ok: false, code: "memory_too_small", reason: "WASM memory must be >= 1 page" };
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
      reason: "GBA core WASM must declare a bounded linear memory section",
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
 * Strict GBA ROM header parser & complement checksum validator.
 * Does NOT require any copyrighted Nintendo logo bytes at 0x04..0x9F.
 */
export function validateGbaRom(
  input,
  {
    maxRomBytes = GBA_MAX_ROM_BYTES,
    profileId = GBA_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length < GBA_MIN_ROM_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `ROM size ${bytes.length} is smaller than 192-byte GBA header`,
    };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (bytes[0xb2] !== 0x96) {
    return {
      ok: false,
      code: "bad_fixed_byte",
      reason: `GBA header fixed byte at 0xB2 must be 0x96, got 0x${bytes[0xb2].toString(16).padStart(2, "0")}`,
    };
  }

  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i++) {
    chk = (chk - bytes[i]) & 0xff;
  }
  chk = (chk - 0x19) & 0xff;
  if (chk !== bytes[0xbd]) {
    return {
      ok: false,
      code: "bad_header_checksum",
      reason: `GBA complement checksum mismatch: expected 0x${chk.toString(16).padStart(2, "0")}, got 0x${bytes[0xbd].toString(16).padStart(2, "0")}`,
    };
  }

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const entryWord = view.getUint32(0, true);
  if (((entryWord & 0xff000000) >>> 0) !== 0xea000000) {
    return {
      ok: false,
      code: "invalid_entry_branch",
      reason: `GBA entry word at 0x00 must be an unconditional ARM B instruction, got 0x${entryWord.toString(16).padStart(8, "0")}`,
    };
  }
  const signedOff = ((entryWord << 8) >> 6);
  const entryTarget = ((GBA_ROM_BASE + 8) + signedOff) >>> 0;
  if (entryTarget < GBA_ROM_BASE || entryTarget - GBA_ROM_BASE + 4 > bytes.length) {
    return {
      ok: false,
      code: "entry_out_of_bounds",
      reason: `GBA entry branch target 0x${entryTarget.toString(16)} does not fit a 4-byte instruction inside loaded ROM (${bytes.length} bytes)`,
    };
  }

  const decoder = new TextDecoder("ascii", { fatal: false });
  const title = decoder.decode(bytes.subarray(0xa0, 0xac)).replace(/\0+$/, "");
  const gameCode = decoder.decode(bytes.subarray(0xac, 0xb0)).replace(/\0+$/, "");

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
    title,
    gameCode,
    entryTarget,
    checksum: chk,
  };
}

function instantiateGbaCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateGbaCoreWasm(coreSource, { maxMemoryBytes });
    if (!check.ok) {
      return check;
    }
    coreDigest = check.digest;
  }
  let mod;
  try {
    mod = isPrecomp ? coreSource : new WebAssembly.Module(coreSource);
  } catch (err) {
    return {
      ok: false,
      code: "wasm_compile_error",
      reason: `failed to compile GBA core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate GBA core WASM: ${safeErrorMessage(err)}`,
    };
  }
  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "GBA core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "GBA core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `GBA core WASM plaza_abi_version trapped: ${safeErrorMessage(err)}`,
    };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "GBA core WASM plaza_abi_version must return 1" };
  }
  const requiredExports = [
    "gba_reset",
    "gba_load_rom",
    "gba_step_instruction",
    "gba_run_frame",
    "gba_set_input",
    "gba_get_fb_ptr",
    "gba_get_fb_len",
    "gba_get_sram_ptr",
    "gba_get_sram_len",
    "gba_get_rom_ptr",
    "gba_get_rom_cap",
    "gba_get_state_ptr",
    "gba_get_state_len",
    "gba_save_state",
    "gba_load_state",
    "gba_get_pc",
    "gba_get_cpsr",
    "gba_get_cycles",
    "gba_get_frame_count",
    "gba_get_halted",
    "gba_get_last_error",
    "gba_get_fuel_used",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `GBA core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `GBA core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }
  let fbPtr, fbLen, sramPtr, sramLen, romPtr, romCap, statePtr, stateLen;
  try {
    fbPtr = ex.gba_get_fb_ptr() >>> 0;
    fbLen = ex.gba_get_fb_len() >>> 0;
    sramPtr = ex.gba_get_sram_ptr() >>> 0;
    sramLen = ex.gba_get_sram_len() >>> 0;
    romPtr = ex.gba_get_rom_ptr() >>> 0;
    romCap = ex.gba_get_rom_cap() >>> 0;
    statePtr = ex.gba_get_state_ptr() >>> 0;
    stateLen = ex.gba_get_state_len() >>> 0;
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `GBA core WASM ABI pointer query trapped: ${safeErrorMessage(err)}`,
    };
  }
  if (fbLen !== GBA_FB_BYTES || fbPtr + fbLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `GBA core framebuffer bounds (${fbPtr}+${fbLen}) invalid for memory size ${memLen}`,
    };
  }
  if (sramLen !== GBA_SRAM_BYTES || sramPtr + sramLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `GBA core SRAM bounds (${sramPtr}+${sramLen}) invalid for memory size ${memLen}`,
    };
  }
  if (romCap < GBA_MIN_ROM_BYTES || romPtr + romCap > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `GBA core ROM buffer bounds (${romPtr}+${romCap}) invalid for memory size ${memLen}`,
    };
  }
  if (stateLen === 0 || stateLen < sramLen || statePtr + stateLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `GBA core state buffer bounds (${statePtr}+${stateLen}) invalid for memory size ${memLen}`,
    };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

/**
 * Create a GBA homebrew adapter instance conforming to Contract #3.
 * Accepts either no arguments, a systemDescriptor object (with systemId),
 * or { systemDescriptor?, coreWasmBytes?, coreWasmModule? }.
 */
export function createGbaAdapter(arg = GBA_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error("Invalid createGbaAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }");
  }
  let rawDescriptor = GBA_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;
  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createGbaAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`);
      }
    }
    const rawSysDesc = arg.systemDescriptor;
    if (rawSysDesc !== undefined) rawDescriptor = rawSysDesc;
    const rawCoreOpt = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCoreOpt !== undefined) {
      hasProvidedCoreBytes = true;
      providedCoreBytes = rawCoreOpt;
    }
  } else if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    const keys = Object.keys(arg);
    throw new Error(
      `Unknown createGbaAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"} (expected { systemDescriptor?, coreWasmBytes?, coreWasmModule? } or a system descriptor with systemId)`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "gba", "GBA");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  if (!Number.isInteger(maxFuel) || maxFuel < 1 || maxFuel > GBA_MAX_FUEL_PER_FRAME) {
    const maxFuelStr =
      typeof maxFuel === "number" ||
      typeof maxFuel === "string" ||
      typeof maxFuel === "boolean" ||
      maxFuel == null
        ? String(maxFuel)
        : typeof maxFuel;
    throw new Error(
      `Invalid GBA system descriptor: limits.maxFuelPerFrame must be an integer in [1, ${GBA_MAX_FUEL_PER_FRAME}], got ${maxFuelStr}`
    );
  }
  const rgbaOut = new Uint8Array(GBA_FB_BYTES);

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      const imps = WebAssembly.Module.imports(providedCoreBytes);
      if (imps.length !== 0) {
        throw new Error(`Invalid GBA core WASM (imports_forbidden): defense-in-depth check rejected ${imps.length} WASM import(s)`);
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error("Invalid GBA core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module");
      }
      const clonedDefaultCore = new Uint8Array(rawCore);
      const check = validateGbaCoreWasm(clonedDefaultCore, {
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      });
      if (!check.ok) {
        throw new Error(`Invalid GBA core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = clonedDefaultCore;
    }
  }

  let core = null;
  let pinnedRomBytes = null;
  let pinnedCoreBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let inputMask = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let renderMs = 0;
  let frameDirty = false;
  let lastErrorCode = null;

  function resolveCoreBytes(overrideBytes) {
    if (overrideBytes !== undefined) {
      if (overrideBytes instanceof WebAssembly.Module) {
        return { ok: true, bytes: overrideBytes };
      }
      const raw = toBytes(overrideBytes);
      if (!raw) {
        return {
          ok: false,
          code: "invalid_input",
          reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
        };
      }
      return { ok: true, bytes: new Uint8Array(raw) };
    }
    if (defaultCoreBytes) {
      if (defaultCoreBytes instanceof WebAssembly.Module) {
        return { ok: true, bytes: defaultCoreBytes };
      }
      return { ok: true, bytes: new Uint8Array(defaultCoreBytes) };
    }
    return {
      ok: false,
      code: "missing_core_wasm",
      reason: "no GBA core WASM bytes provided (pass coreWasmBytes or coreWasmModule to createGbaAdapter() or load())",
    };
  }

  function syncFramebufferFromCore() {
    if (!core) {
      return { ok: false, code: "not_loaded", reason: "no active GBA core" };
    }
    const t0 = performance.now();
    let ptr;
    let len;
    try {
      ptr = core.exports.gba_get_fb_ptr() >>> 0;
      len = core.exports.gba_get_fb_len() >>> 0;
    } catch (err) {
      return {
        ok: false,
        code: "wasm_trap",
        reason: `GBA core framebuffer pointer query trapped: ${safeErrorMessage(err)}`,
      };
    }
    if (len !== GBA_FB_BYTES) {
      return {
        ok: false,
        code: "abi_bounds_error",
        reason: `GBA core framebuffer length ${len} != expected ${GBA_FB_BYTES}`,
      };
    }
    const view = sliceWasmBytes(core, ptr, len);
    if (!view) {
      return {
        ok: false,
        code: "abi_bounds_error",
        reason: `GBA core framebuffer bounds (${ptr}+${len}) exceed WASM linear memory`,
      };
    }
    rgbaOut.set(view);
    renderMs = performance.now() - t0;
    return { ok: true };
  }

  function initFromRom(bytes, meta = {}) {
    const t0 = performance.now();
    let nextCartId = `${descriptor.systemId}/custom`;
    let overrideCoreBytes = undefined;
    try {
      if (meta !== null && meta !== undefined && typeof meta === "object") {
        const rawCartId = meta.cartId;
        if (rawCartId !== undefined && rawCartId !== null) {
          if (typeof rawCartId !== "string") {
            if (!loaded) lastErrorCode = "invalid_input";
            return {
              ok: false,
              code: "invalid_input",
              reason: "meta.cartId must be a string",
            };
          }
          if (rawCartId.trim()) {
            nextCartId = rawCartId.trim();
          }
        }
        overrideCoreBytes =
          meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
      }
    } catch (err) {
      if (!loaded) lastErrorCode = "invalid_input";
      return {
        ok: false,
        code: "invalid_input",
        reason: `Invalid load metadata: ${safeErrorMessage(err)}`,
      };
    }

    const rawBytes = toBytes(bytes);
    const romValidation = validateGbaRom(rawBytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      profileId: descriptor.profileId,
    });
    if (!romValidation.ok) {
      if (!loaded) lastErrorCode = romValidation.code;
      return romValidation;
    }
    const clonedRom = new Uint8Array(rawBytes);

    const coreRes = resolveCoreBytes(overrideCoreBytes);
    if (!coreRes.ok) {
      if (!loaded) lastErrorCode = coreRes.code;
      return coreRes;
    }
    const coreBytes = coreRes.bytes;

    const instRes = instantiateGbaCore(coreBytes, descriptor.limits.maxMemoryBytes);
    if (!instRes.ok) {
      if (!loaded) lastErrorCode = instRes.code;
      return instRes;
    }
    let loadRc;
    try {
      const romCap = instRes.exports.gba_get_rom_cap() >>> 0;
      if (clonedRom.length > romCap) {
        if (!loaded) lastErrorCode = "rom_too_large";
        return {
          ok: false,
          code: "rom_too_large",
          reason: `ROM size ${clonedRom.length} exceeds WASM core rom_cap ${romCap}`,
        };
      }

      const romPtr = instRes.exports.gba_get_rom_ptr() >>> 0;
      const memView = new Uint8Array(instRes.memory.buffer);
      if (romPtr + romCap > memView.length) {
        if (!loaded) lastErrorCode = "abi_bounds_error";
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core ROM buffer (${romPtr}+${romCap}) exceeds memory size ${memView.length}`,
        };
      }
      memView.fill(0, romPtr, romPtr + romCap);
      memView.set(clonedRom, romPtr);

      loadRc = instRes.exports.gba_load_rom(clonedRom.length);
      if (loadRc === 0) {
        instRes.exports.gba_set_input(0);
      }
    } catch (err) {
      if (!loaded) lastErrorCode = "abi_error";
      return {
        ok: false,
        code: "abi_error",
        reason: `GBA core trapped during ROM load: ${safeErrorMessage(err)}`,
      };
    }

    if (loadRc !== 0) {
      const code = CORE_ERROR_CODES[-loadRc] || "rom_load_failed";
      if (!loaded) lastErrorCode = code;
      return { ok: false, code, reason: `GBA core rejected ROM (error ${-loadRc})` };
    }

    // Atomic commit on success (zero throwing operations below).
    core = instRes;
    pinnedRomBytes = clonedRom;
    pinnedCoreBytes = coreBytes;
    loadedSha256 = romValidation.digest;
    loadedCartId = nextCartId;
    loaded = true;
    paused = false;
    inputMask = 0;
    rgbaOut.fill(0);
    frameMs = 0;
    guestMs = 0;
    abiMs = 0;
    renderMs = 0;
    frameDirty = false;
    lastErrorCode = null;
    loadMs = performance.now() - t0;

    return {
      ok: true,
      digest: loadedSha256,
      sizeBytes: romValidation.sizeBytes,
      profileId: descriptor.profileId,
      coreDigest: instRes.coreDigest,
    };
  }

  return Object.freeze({
    describe: () => descriptor,

    validate: (bytes) =>
      validateGbaRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      }),

    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      return initFromRom(bytes, meta);
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      try {
        if (paused) {
          return {
            ok: true,
            ran: false,
            frameCount: core.exports.gba_get_frame_count() >>> 0,
            frameDirty: false,
          };
        }
        if (core.exports.gba_get_halted() !== 0) {
          return {
            ok: true,
            ran: false,
            code: "halted",
            frameCount: core.exports.gba_get_frame_count() >>> 0,
            frameDirty: false,
          };
        }

        const t0 = performance.now();
        const rc = core.exports.gba_run_frame(maxFuel);
        guestMs = performance.now() - t0;
        const tAbi = performance.now();
        const fbSync = syncFramebufferFromCore();
        if (!fbSync.ok) {
          lastErrorCode = fbSync.code;
          return {
            ok: false,
            ran: false,
            code: fbSync.code,
            reason: fbSync.reason,
            cycles: 0,
            frameCount: 0,
            frameDirty: false,
            halted: true,
          };
        }
        const fc = core.exports.gba_get_frame_count() >>> 0;
        const dirty =
          typeof core.exports.gba_get_frame_dirty === "function"
            ? core.exports.gba_get_frame_dirty() !== 0
            : true;
        const errNum = core.exports.gba_get_last_error() >>> 0;
        const fuel = core.exports.gba_get_fuel_used() >>> 0;
        abiMs = performance.now() - tAbi - renderMs;
        if (abiMs < 0) abiMs = 0;
        frameMs = guestMs + abiMs + renderMs;
        frameDirty = dirty;
        lastErrorCode = CORE_ERROR_CODES[errNum] ?? null;

        if (rc === 0) {
          return {
            ok: false,
            ran: true,
            code: lastErrorCode || "fuel_exhausted",
            frameCount: fc,
            frameDirty: dirty,
            fuelUsed: fuel,
            frameMs,
            guestMs,
          };
        }

        return {
          ok: true,
          ran: true,
          frameCount: fc,
          frameDirty: dirty,
          fuelUsed: fuel,
          frameMs,
          guestMs,
        };
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          code: "wasm_trap",
          reason: `GBA core trapped during runFrame: ${safeErrorMessage(err)}`,
          cycles: 0,
          frameCount: 0,
          frameDirty: false,
          halted: true,
        };
      }
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      try {
        if (core.exports.gba_get_halted() !== 0) {
          return {
            ok: true,
            ran: false,
            code: "halted",
            frameCount: core.exports.gba_get_frame_count() >>> 0,
            frameDirty: false,
          };
        }
        const t0 = performance.now();
        const rc = core.exports.gba_step_instruction();
        guestMs = performance.now() - t0;
        frameMs = guestMs;
        const errNum = core.exports.gba_get_last_error() >>> 0;
        lastErrorCode = CORE_ERROR_CODES[errNum] ?? null;
        const dirty =
          typeof core.exports.gba_get_frame_dirty === "function"
            ? core.exports.gba_get_frame_dirty() !== 0
            : false;
        if (dirty) {
          const fbSync = syncFramebufferFromCore();
          if (!fbSync.ok) {
            lastErrorCode = fbSync.code;
            return {
              ok: false,
              ran: false,
              code: fbSync.code,
              reason: fbSync.reason,
              cycles: 0,
              frameCount: 0,
              frameDirty: false,
              halted: true,
            };
          }
        }
        frameDirty = dirty;
        const cyclesLo = core.exports.gba_get_cycles() >>> 0;
        const cyclesHi =
          typeof core.exports.gba_get_cycles_hi === "function"
            ? core.exports.gba_get_cycles_hi() >>> 0
            : 0;
        return {
          ok: rc >= 0,
          ran: rc > 0,
          frameCount: core.exports.gba_get_frame_count() >>> 0,
          frameDirty: dirty,
          pc: core.exports.gba_get_pc() >>> 0,
          cpsr: core.exports.gba_get_cpsr() >>> 0,
          cycles: cyclesHi * 0x100000000 + cyclesLo,
        };
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          code: "wasm_trap",
          reason: `GBA core trapped during step: ${safeErrorMessage(err)}`,
          cycles: 0,
          frameCount: 0,
          frameDirty: false,
          halted: true,
        };
      }
    },

    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      try {
        return { ok: true, frameCount: core.exports.gba_get_frame_count() >>> 0 };
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped during tickTimer: ${safeErrorMessage(err)}`,
          frameCount: 0,
        };
      }
    },

    setInput(input = {}) {
      if (!loaded || !core || !input || typeof input !== "object") return;
      let nextMask = null;
      try {
        const rawButtons = input.buttons;
        if (typeof rawButtons === "number" && Number.isFinite(rawButtons)) {
          nextMask = (rawButtons | 0) & 0x03ff;
        } else {
          const rawActiveLow = input.activeLow;
          if (typeof rawActiveLow === "number" && Number.isFinite(rawActiveLow)) {
            nextMask = (~(rawActiveLow | 0)) & 0x03ff;
          }
        }
      } catch {
        return;
      }
      if (nextMask === null) return;
      try {
        core.exports.gba_set_input(nextMask);
        inputMask = nextMask;
      } catch {
        lastErrorCode = "wasm_trap";
      }
    },

    keyDown(key) {
      if (!loaded || !core || typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) {
        return false;
      }
      const nextMask = inputMask | KEY_TO_BUTTON[key];
      try {
        core.exports.gba_set_input(nextMask);
        inputMask = nextMask;
        return true;
      } catch {
        lastErrorCode = "wasm_trap";
        return false;
      }
    },

    keyUp(key) {
      if (!loaded || !core || typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) {
        return false;
      }
      const nextMask = inputMask & ~KEY_TO_BUTTON[key];
      try {
        core.exports.gba_set_input(nextMask);
        inputMask = nextMask;
        return true;
      } catch {
        lastErrorCode = "wasm_trap";
        return false;
      }
    },

    sendText() {
      return { ok: false, reason: "gba uses 10-button active-low keypad input, not text stream" };
    },

    getFrame() {
      if (!loaded || !core) {
        return {
          width: GBA_WIDTH,
          height: GBA_HEIGHT,
          rgba: new Uint8Array(GBA_FB_BYTES),
          dirty: false,
        };
      }
      return {
        width: GBA_WIDTH,
        height: GBA_HEIGHT,
        rgba: new Uint8Array(rgbaOut),
        dirty: frameDirty,
      };
    },

    pause() {
      paused = true;
    },

    resume() {
      paused = false;
    },

    resetSameRom() {
      if (!pinnedRomBytes || !pinnedCoreBytes) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      return initFromRom(pinnedRomBytes, {
        cartId: loadedCartId,
        coreWasmBytes: pinnedCoreBytes,
      });
    },

    eject() {
      core = null;
      pinnedRomBytes = null;
      pinnedCoreBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      inputMask = 0;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      renderMs = 0;
      frameDirty = false;
      lastErrorCode = null;
    },

    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active ROM to snapshot" };
      }
      let stateLen;
      let saveLen;
      let statePtr;
      let sramPtr;
      let sramLen;
      try {
        stateLen = core.exports.gba_get_state_len() >>> 0;
        saveLen = core.exports.gba_save_state() >>> 0;
        statePtr = core.exports.gba_get_state_ptr() >>> 0;
        sramPtr = core.exports.gba_get_sram_ptr() >>> 0;
        sramLen = core.exports.gba_get_sram_len() >>> 0;
      } catch (err) {
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped during snapshot: ${safeErrorMessage(err)}`,
        };
      }
      if (stateLen < GBA_SRAM_BYTES || saveLen !== stateLen) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core save state length invalid (saveLen=${saveLen}, stateLen=${stateLen})`,
        };
      }
      const stateBytes = sliceWasmBytes(core, statePtr, saveLen);
      if (!stateBytes) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core state buffer bounds (${statePtr}+${saveLen}) exceed WASM linear memory`,
        };
      }
      if (sramLen !== GBA_SRAM_BYTES) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core SRAM length ${sramLen} != expected ${GBA_SRAM_BYTES}`,
        };
      }
      const sramBytes = sliceWasmBytes(core, sramPtr, sramLen);
      if (!sramBytes) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core SRAM buffer bounds (${sramPtr}+${sramLen}) exceed WASM linear memory`,
        };
      }
      const copy = new Uint8Array(stateBytes);
      const sramCopy = new Uint8Array(sramBytes);

      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: bytesToBase64(copy),
          sramSha256: sha256Hex(sramCopy),
          paused,
          inputMask,
        },
      });
      return { ok: true, envelope };
    },

    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching ROM before restoring" };
      }
      const snapEnvRes = snapshotRestoreEnvelopeOnce(envelope);
      if (!snapEnvRes.ok) {
        return snapEnvRes;
      }
      if (typeof snapEnvRes.value.schema !== "string") {
        return {
          ok: false,
          code: "schema_mismatch",
          reason: "expected save envelope schema string",
        };
      }
      let check;
      try {
        check = validateSaveEnvelope(snapEnvRes.value, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: loadedSha256,
        });
      } catch (err) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: `Save envelope validation threw: ${safeErrorMessage(err)}`,
        };
      }
      if (!check.ok) {
        return check;
      }
      const env = check.value;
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
          reason: `unsupported GBA save stateVersion ${env.stateVersion}`,
        };
      }
      const p = env.payload;
      if (
        !p ||
        typeof p !== "object" ||
        Array.isArray(p) ||
        Object.getPrototypeOf(p) !== Object.prototype ||
        !Object.hasOwn(p, "stateBase64") ||
        !Object.hasOwn(p, "sramSha256") ||
        !Object.hasOwn(p, "paused") ||
        !Object.hasOwn(p, "inputMask") ||
        typeof p.stateBase64 !== "string" ||
        typeof p.paused !== "boolean"
      ) {
        return { ok: false, code: "invalid_payload", reason: "GBA save payload missing required fields" };
      }
      if (!Number.isInteger(p.inputMask) || p.inputMask < 0 || p.inputMask > 0x03ff) {
        return {
          ok: false,
          code: "invalid_payload",
          reason: "GBA save payload inputMask must be an integer in 0..0x03ff",
        };
      }
      if (typeof p.sramSha256 !== "string" || !/^[0-9a-f]{64}$/.test(p.sramSha256)) {
        return {
          ok: false,
          code: "invalid_payload",
          reason: "GBA save payload sramSha256 must be a lowercase 64-hex SHA-256 string",
        };
      }

      let expectedLen;
      let sramLen;
      try {
        expectedLen = core.exports.gba_get_state_len() >>> 0;
        sramLen = core.exports.gba_get_sram_len() >>> 0;
      } catch (err) {
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped querying state metadata: ${safeErrorMessage(err)}`,
        };
      }
      const memLen =
        core.memory && core.memory.buffer && !core.memory.buffer.detached
          ? core.memory.buffer.byteLength
          : 0;
      if (
        expectedLen < GBA_SRAM_BYTES ||
        expectedLen > memLen ||
        sramLen !== GBA_SRAM_BYTES ||
        sramLen > expectedLen
      ) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core state/SRAM sizes invalid (stateLen=${expectedLen}, sramLen=${sramLen}, memLen=${memLen})`,
        };
      }
      const expectedB64Len = Math.ceil(expectedLen / 3) * 4;
      if (p.stateBase64.length > expectedB64Len + 4096) {
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: `GBA save state base64 length ${p.stateBase64.length} exceeds expected ${expectedB64Len}`,
        };
      }
      if (!isCanonicalBase64(p.stateBase64)) {
        return {
          ok: false,
          code: "invalid_payload",
          reason: "non-canonical or corrupt base64 in GBA save payload",
        };
      }
      const padCount =
        p.stateBase64.length >= 2 && p.stateBase64.endsWith("==")
          ? 2
          : p.stateBase64.endsWith("=")
            ? 1
            : 0;
      const decodedLen = (p.stateBase64.length / 4) * 3 - padCount;
      if (p.stateBase64.length !== expectedB64Len || decodedLen !== expectedLen) {
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: `GBA save state length ${decodedLen} != expected ${expectedLen}`,
        };
      }

      let rawState;
      try {
        rawState = base64ToBytes(p.stateBase64, true);
      } catch {
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in GBA save payload" };
      }

      if (rawState.length !== expectedLen) {
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: `GBA save state length ${rawState.length} != expected ${expectedLen}`,
        };
      }

      const actualSramSha = sha256Hex(rawState.subarray(rawState.length - sramLen));
      if (actualSramSha !== p.sramSha256) {
        return {
          ok: false,
          code: "digest_mismatch",
          reason: "GBA save payload sramSha256 mismatch",
        };
      }

      let ptr;
      try {
        ptr = core.exports.gba_get_state_ptr() >>> 0;
      } catch (err) {
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped querying state ptr: ${safeErrorMessage(err)}`,
        };
      }
      let memView = sliceWasmBytes(core, ptr, expectedLen);
      if (!memView) {
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core state buffer bounds (${ptr}+${expectedLen}) exceed WASM linear memory`,
        };
      }
      // Preserve existing state_buf bytes AND capture live WASM core state + inputMask
      // before mutating state_buf so any failure rolls back 100% atomically.
      const prevStateBuf = new Uint8Array(memView);
      const prevInputMask = inputMask;

      const restorePrevStateBuf = () => {
        try {
          const rbBufView = sliceWasmBytes(core, ptr, expectedLen);
          if (rbBufView !== null) {
            rbBufView.set(prevStateBuf);
          }
        } catch {
          // Best-effort state_buf rollback.
        }
      };

      let rawSavedPrevLen;
      let savedPrevLen;
      try {
        rawSavedPrevLen = core.exports.gba_save_state();
        savedPrevLen = rawSavedPrevLen >>> 0;
      } catch (err) {
        restorePrevStateBuf();
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA WASM gba_save_state trapped before restore: ${safeErrorMessage(err)}`,
        };
      }
      if (rawSavedPrevLen !== expectedLen || savedPrevLen !== expectedLen) {
        restorePrevStateBuf();
        const reportedLen = typeof rawSavedPrevLen === "number" ? rawSavedPrevLen : savedPrevLen;
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA WASM gba_save_state returned invalid length ${reportedLen} (expected ${expectedLen})`,
        };
      }
      const savedView = sliceWasmBytes(core, ptr, expectedLen);
      if (savedView === null) {
        restorePrevStateBuf();
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: "GBA WASM state buffer out of bounds after gba_save_state",
        };
      }
      const prevLiveState = new Uint8Array(savedView);

      const rollbackRestore = (committedCoreState) => {
        if (committedCoreState) {
          try {
            const rbLiveView = sliceWasmBytes(core, ptr, expectedLen);
            if (rbLiveView !== null) {
              rbLiveView.set(prevLiveState);
              core.exports.gba_load_state(prevLiveState.length);
            }
          } catch {
            // Best-effort live core rollback.
          }
          try {
            core.exports.gba_set_input(prevInputMask);
          } catch {
            // Best-effort input mask rollback.
          }
        }
        restorePrevStateBuf();
      };

      const didCoreStateMutate = () => {
        try {
          const rawCurLen = core.exports.gba_save_state();
          const curLen = rawCurLen >>> 0;
          if (rawCurLen !== expectedLen || curLen !== expectedLen) {
            return true;
          }
          const curView = sliceWasmBytes(core, ptr, expectedLen);
          if (curView === null || curView.length !== prevLiveState.length) {
            return true;
          }
          for (let i = 0; i < prevLiveState.length; i += 1) {
            if (curView[i] !== prevLiveState[i]) {
              return true;
            }
          }
          return false;
        } catch {
          return true;
        }
      };

      // Re-slice state_buf after gba_save_state() in case WASM memory grew.
      memView = sliceWasmBytes(core, ptr, expectedLen);
      if (!memView) {
        restorePrevStateBuf();
        return {
          ok: false,
          code: "abi_bounds_error",
          reason: `GBA core state buffer bounds (${ptr}+${expectedLen}) exceed WASM linear memory`,
        };
      }

      let rc;
      try {
        memView.set(rawState);
        rc = core.exports.gba_load_state(rawState.length);
      } catch (err) {
        rollbackRestore(didCoreStateMutate());
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped during gba_load_state: ${safeErrorMessage(err)}`,
        };
      }
      if (rc !== 0) {
        rollbackRestore(didCoreStateMutate());
        const errIdx = typeof rc === "number" && Number.isInteger(rc) ? -rc : -1;
        const code = CORE_ERROR_CODES[errIdx] || "bad_state_header";
        return { ok: false, code, reason: `GBA core rejected save state (error ${errIdx})` };
      }

      const nextInputMask = p.inputMask & 0x03ff;
      let nextRgba;
      let nextRenderMs;
      let restoredErr;
      try {
        core.exports.gba_set_input(nextInputMask);
        const tFb0 = performance.now();
        const fbPtr = core.exports.gba_get_fb_ptr() >>> 0;
        const fbLen = core.exports.gba_get_fb_len() >>> 0;
        if (fbLen !== GBA_FB_BYTES) {
          rollbackRestore(true);
          return {
            ok: false,
            code: "abi_bounds_error",
            reason: `GBA core framebuffer length ${fbLen} != expected ${GBA_FB_BYTES}`,
          };
        }
        const fbView = sliceWasmBytes(core, fbPtr, fbLen);
        if (!fbView) {
          rollbackRestore(true);
          return {
            ok: false,
            code: "abi_bounds_error",
            reason: `GBA core framebuffer bounds (${fbPtr}+${fbLen}) exceed WASM linear memory`,
          };
        }
        nextRgba = new Uint8Array(fbView);
        nextRenderMs = performance.now() - tFb0;
        restoredErr = core.exports.gba_get_last_error() >>> 0;
      } catch (err) {
        rollbackRestore(true);
        return {
          ok: false,
          code: "wasm_trap",
          reason: `GBA core trapped finalizing restore: ${safeErrorMessage(err)}`,
        };
      }

      // Atomic JS commit only after all WASM finalization steps succeeded.
      rgbaOut.set(nextRgba);
      renderMs = nextRenderMs;
      paused = p.paused;
      inputMask = nextInputMask;
      frameDirty = true;
      lastErrorCode = CORE_ERROR_CODES[restoredErr] ?? null;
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
      let vcountVal = 0;
      let coreHalted = !core;
      if (core) {
        try {
          cyclesLo = core.exports.gba_get_cycles() >>> 0;
          cyclesHi =
            typeof core.exports.gba_get_cycles_hi === "function"
              ? core.exports.gba_get_cycles_hi() >>> 0
              : 0;
          budgetMisses =
            typeof core.exports.gba_get_budget_misses === "function"
              ? core.exports.gba_get_budget_misses() >>> 0
              : 0;
          frameCountVal = core.exports.gba_get_frame_count() >>> 0;
          fuelUsedVal = core.exports.gba_get_fuel_used() >>> 0;
          memBytesVal =
            core.memory && core.memory.buffer && !core.memory.buffer.detached
              ? core.memory.buffer.byteLength
              : 0;
          pcVal = core.exports.gba_get_pc() >>> 0;
          vcountVal =
            typeof core.exports.gba_get_vcount === "function"
              ? core.exports.gba_get_vcount() >>> 0
              : 0;
          coreHalted = core.exports.gba_get_halted() !== 0;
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
        timers: vcountVal,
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

    // Helper for deterministic SRAM inspection in tests & persistence layers.
    getSramBytes() {
      if (!loaded || !core) return new Uint8Array(0);
      try {
        const ptr = core.exports.gba_get_sram_ptr() >>> 0;
        const len = core.exports.gba_get_sram_len() >>> 0;
        if (len !== GBA_SRAM_BYTES) return new Uint8Array(GBA_SRAM_BYTES);
        const view = sliceWasmBytes(core, ptr, len);
        if (!view) return new Uint8Array(GBA_SRAM_BYTES);
        return new Uint8Array(view);
      } catch {
        return new Uint8Array(GBA_SRAM_BYTES);
      }
    },

    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: GBA_FB_BYTES,
          regions: [],
        };
      }
      try {
        const ex = core.exports;
        const pc = ex.gba_get_pc() >>> 0;
        const cpsr = ex.gba_get_cpsr() >>> 0;
        const registers = {};
        let sp;
        if (typeof ex.gba_get_reg === "function") {
          for (let i = 0; i < 16; i++) {
            registers[`R${i}`] = ex.gba_get_reg(i) >>> 0;
          }
          sp = registers.R13;
        }
        registers.CPSR = cpsr;
        registers.VCOUNT = typeof ex.gba_get_vcount === "function" ? ex.gba_get_vcount() >>> 0 : 0;
        const cyclesLo = ex.gba_get_cycles() >>> 0;
        const cyclesHi =
          typeof ex.gba_get_cycles_hi === "function" ? ex.gba_get_cycles_hi() >>> 0 : 0;
        const hasGuestRegions =
          typeof ex.gba_get_ewram_ptr === "function" && typeof ex.gba_get_iwram_ptr === "function";
        const memSize = hasGuestRegions
          ? GBA_GUEST_RAM_BYTES
          : core.memory && core.memory.buffer && !core.memory.buffer.detached
            ? core.memory.buffer.byteLength
            : 0;
        const regions = hasGuestRegions
          ? [
              { name: "ewram", offset: 0x00000, size: GBA_EWRAM_BYTES },
              { name: "iwram", offset: GBA_EWRAM_BYTES, size: GBA_IWRAM_BYTES },
              { name: "sram", offset: GBA_EWRAM_BYTES + GBA_IWRAM_BYTES, size: GBA_SRAM_BYTES },
            ]
          : [
              { name: "rom", offset: ex.gba_get_rom_ptr() >>> 0, size: ex.gba_get_rom_cap() >>> 0 },
              { name: "sram", offset: ex.gba_get_sram_ptr() >>> 0, size: ex.gba_get_sram_len() >>> 0 },
              { name: "framebuffer", offset: ex.gba_get_fb_ptr() >>> 0, size: ex.gba_get_fb_len() >>> 0 },
              { name: "state_buf", offset: ex.gba_get_state_ptr() >>> 0, size: ex.gba_get_state_len() >>> 0 },
            ];
        return {
          pc,
          sp,
          registers,
          flags: {
            N: (cpsr >>> 31) & 1,
            Z: (cpsr >>> 30) & 1,
            C: (cpsr >>> 29) & 1,
            V: (cpsr >>> 28) & 1,
            I: (cpsr >>> 7) & 1,
            F: (cpsr >>> 6) & 1,
            T: (cpsr >>> 5) & 1,
            mode: cpsr & 0x1f,
            halted: ex.gba_get_halted() !== 0,
            paused,
          },
          cycleCount: cyclesHi * 0x100000000 + cyclesLo,
          frameCount: ex.gba_get_frame_count() >>> 0,
          memorySize: memSize,
          vramSize: GBA_FB_BYTES,
          regions,
        };
      } catch {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: { halted: true },
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: GBA_FB_BYTES,
          regions: [],
        };
      }
    },

    readMemory(offset, length) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return new Uint8Array(0);
      }
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0) {
        return new Uint8Array(0);
      }
      const ex = core.exports;
      if (typeof ex.gba_read_byte === "function") {
        try {
          if (start >= 0x02000000 && start <= 0x0fffffff) {
            const clampedLen = Math.min(len, GBA_MAX_BUS_READ_BYTES, 0x10000000 - start);
            const out = new Uint8Array(clampedLen);
            for (let i = 0; i < clampedLen; i++) {
              out[i] = ex.gba_read_byte((start + i) >>> 0) & 0xff;
            }
            return out;
          }
          if (start < GBA_GUEST_RAM_BYTES) {
            const end = Math.min(GBA_GUEST_RAM_BYTES, start + len);
            const out = new Uint8Array(end - start);
            const mem = new Uint8Array(core.memory.buffer);
            const hasPtrs =
              typeof ex.gba_get_ewram_ptr === "function" &&
              typeof ex.gba_get_iwram_ptr === "function";
            const ewramPtr = hasPtrs ? ex.gba_get_ewram_ptr() >>> 0 : 0;
            const iwramPtr = hasPtrs ? ex.gba_get_iwram_ptr() >>> 0 : 0;
            const sramPtr = ex.gba_get_sram_ptr() >>> 0;
            let dst = 0;
            let cur = start;
            while (cur < end) {
              if (cur < GBA_EWRAM_BYTES) {
                const segEnd = Math.min(end, GBA_EWRAM_BYTES);
                const segLen = segEnd - cur;
                if (hasPtrs && ewramPtr + segEnd <= mem.length) {
                  out.set(mem.subarray(ewramPtr + cur, ewramPtr + segEnd), dst);
                } else {
                  for (let i = 0; i < segLen; i++) {
                    out[dst + i] = ex.gba_read_byte((0x02000000 + cur + i) >>> 0) & 0xff;
                  }
                }
                dst += segLen;
                cur = segEnd;
              } else if (cur < GBA_EWRAM_BYTES + GBA_IWRAM_BYTES) {
                const segEnd = Math.min(end, GBA_EWRAM_BYTES + GBA_IWRAM_BYTES);
                const segLen = segEnd - cur;
                const rel = cur - GBA_EWRAM_BYTES;
                if (hasPtrs && iwramPtr + rel + segLen <= mem.length) {
                  out.set(mem.subarray(iwramPtr + rel, iwramPtr + rel + segLen), dst);
                } else {
                  for (let i = 0; i < segLen; i++) {
                    out[dst + i] = ex.gba_read_byte((0x03000000 + rel + i) >>> 0) & 0xff;
                  }
                }
                dst += segLen;
                cur = segEnd;
              } else {
                const segEnd = Math.min(end, GBA_GUEST_RAM_BYTES);
                const segLen = segEnd - cur;
                const rel = cur - GBA_EWRAM_BYTES - GBA_IWRAM_BYTES;
                if (sramPtr + rel + segLen <= mem.length) {
                  out.set(mem.subarray(sramPtr + rel, sramPtr + rel + segLen), dst);
                } else {
                  for (let i = 0; i < segLen; i++) {
                    out[dst + i] = ex.gba_read_byte((0x0e000000 + rel + i) >>> 0) & 0xff;
                  }
                }
                dst += segLen;
                cur = segEnd;
              }
            }
            return out;
          }
          return new Uint8Array(0);
        } catch {
          return new Uint8Array(0);
        }
      }
      const totalSize = core.memory.buffer.byteLength;
      if (totalSize <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      try {
        return new Uint8Array(core.memory.buffer).slice(start, end);
      } catch {
        return new Uint8Array(0);
      }
    },

    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte) || offset < 0) {
        return false;
      }
      const ex = core.exports;
      const mem = new Uint8Array(core.memory.buffer);
      try {
        const hasEwram = typeof ex.gba_get_ewram_ptr === "function";
        const hasIwram = typeof ex.gba_get_iwram_ptr === "function";
        const hasSram = typeof ex.gba_get_sram_ptr === "function";
        const ewramPtr = hasEwram ? ex.gba_get_ewram_ptr() >>> 0 : 0;
        const iwramPtr = hasIwram ? ex.gba_get_iwram_ptr() >>> 0 : 0;
        const sramPtr = hasSram ? ex.gba_get_sram_ptr() >>> 0 : 0;
        const sramLen =
          typeof ex.gba_get_sram_len === "function" ? ex.gba_get_sram_len() >>> 0 : GBA_SRAM_BYTES;

        let targetPtr = -1;
        if (offset < GBA_EWRAM_BYTES && hasEwram) {
          targetPtr = ewramPtr + offset;
        } else if (offset < GBA_EWRAM_BYTES + GBA_IWRAM_BYTES && hasIwram) {
          targetPtr = iwramPtr + (offset - GBA_EWRAM_BYTES);
        } else if (offset < GBA_GUEST_RAM_BYTES && hasSram) {
          const rel = offset - GBA_EWRAM_BYTES - GBA_IWRAM_BYTES;
          if (rel < sramLen) targetPtr = sramPtr + rel;
        } else if (offset >= 0x02000000 && offset < 0x02000000 + GBA_EWRAM_BYTES && hasEwram) {
          targetPtr = ewramPtr + (offset - 0x02000000);
        } else if (offset >= 0x03000000 && offset < 0x03000000 + GBA_IWRAM_BYTES && hasIwram) {
          targetPtr = iwramPtr + (offset - 0x03000000);
        } else if (offset >= 0x0e000000 && offset < 0x0e000000 + sramLen && hasSram) {
          targetPtr = sramPtr + (offset - 0x0e000000);
        }
        if (targetPtr < 0 || targetPtr >= mem.length) return false;
        mem[targetPtr] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },

    readMemoryDomain(domain, offset, length) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return new Uint8Array(0);
      }
      if (typeof domain !== "string" || !Number.isFinite(offset) || !Number.isFinite(length)) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0) {
        return new Uint8Array(0);
      }
      const ex = core.exports;
      const key = domain.toLowerCase();
      try {
        if (key === "ewram") {
          if (start >= GBA_EWRAM_BYTES) return new Uint8Array(0);
          const end = Math.min(GBA_EWRAM_BYTES, start + len);
          if (typeof ex.gba_get_ewram_ptr === "function") {
            const ptr = ex.gba_get_ewram_ptr() >>> 0;
            if (ptr + end <= core.memory.buffer.byteLength) {
              return new Uint8Array(core.memory.buffer).slice(ptr + start, ptr + end);
            }
          }
          if (typeof ex.gba_read_byte === "function") {
            const out = new Uint8Array(end - start);
            for (let i = 0; i < out.length; i++) {
              out[i] = ex.gba_read_byte((0x02000000 + start + i) >>> 0) & 0xff;
            }
            return out;
          }
          return new Uint8Array(0);
        }
        if (key === "iwram") {
          if (start >= GBA_IWRAM_BYTES) return new Uint8Array(0);
          const end = Math.min(GBA_IWRAM_BYTES, start + len);
          if (typeof ex.gba_get_iwram_ptr === "function") {
            const ptr = ex.gba_get_iwram_ptr() >>> 0;
            if (ptr + end <= core.memory.buffer.byteLength) {
              return new Uint8Array(core.memory.buffer).slice(ptr + start, ptr + end);
            }
          }
          if (typeof ex.gba_read_byte === "function") {
            const out = new Uint8Array(end - start);
            for (let i = 0; i < out.length; i++) {
              out[i] = ex.gba_read_byte((0x03000000 + start + i) >>> 0) & 0xff;
            }
            return out;
          }
          return new Uint8Array(0);
        }
        if (key === "sram") {
          if (start >= GBA_SRAM_BYTES) return new Uint8Array(0);
          const end = Math.min(GBA_SRAM_BYTES, start + len);
          const ptr = ex.gba_get_sram_ptr() >>> 0;
          if (ptr + end <= core.memory.buffer.byteLength) {
            return new Uint8Array(core.memory.buffer).slice(ptr + start, ptr + end);
          }
          return new Uint8Array(0);
        }
        if (key === "bus") {
          if (typeof ex.gba_read_byte !== "function" || start > 0x0fffffff) {
            return new Uint8Array(0);
          }
          const clampedLen = Math.min(len, GBA_MAX_BUS_READ_BYTES, 0x10000000 - start);
          const out = new Uint8Array(clampedLen);
          for (let i = 0; i < clampedLen; i++) {
            out[i] = ex.gba_read_byte((start + i) >>> 0) & 0xff;
          }
          return out;
        }
        if (key === "ram") {
          if (typeof ex.gba_read_byte === "function") {
            if (start >= 0x02000000 && start <= 0x0fffffff) {
              const clampedLen = Math.min(len, GBA_MAX_BUS_READ_BYTES, 0x10000000 - start);
              const out = new Uint8Array(clampedLen);
              for (let i = 0; i < clampedLen; i++) {
                out[i] = ex.gba_read_byte((start + i) >>> 0) & 0xff;
              }
              return out;
            }
          }
          const end = Math.min(GBA_GUEST_RAM_BYTES, start + len);
          if (start >= end) return new Uint8Array(0);
          const out = new Uint8Array(end - start);
          if (typeof ex.gba_read_byte === "function") {
            for (let i = 0; i < out.length; i++) {
              const pos = start + i;
              const busAddr =
                pos < GBA_EWRAM_BYTES
                  ? 0x02000000 + pos
                  : pos < GBA_EWRAM_BYTES + GBA_IWRAM_BYTES
                    ? 0x03000000 + (pos - GBA_EWRAM_BYTES)
                    : 0x0e000000 + (pos - GBA_EWRAM_BYTES - GBA_IWRAM_BYTES);
              out[i] = ex.gba_read_byte(busAddr >>> 0) & 0xff;
            }
            return out;
          }
        }
      } catch {
        return new Uint8Array(0);
      }
      return new Uint8Array(0);
    },

    getVramSnapshot() {
      return {
        width: GBA_WIDTH,
        height: GBA_HEIGHT,
        pixels: loaded ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },

    getAudioPcm() {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return null;
      }
      const ex = core.exports;
      if (
        typeof ex.gba_get_audio_len !== "function" ||
        typeof ex.gba_get_audio_ptr !== "function" ||
        typeof ex.gba_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const len = ex.gba_get_audio_len() >>> 0;
      if (len === 0) return null;
      const ptr = ex.gba_get_audio_ptr() >>> 0;
      const sampleRate = ex.gba_get_audio_sample_rate() >>> 0;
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
  if (options === undefined || options === null) {
    return createGbaAdapter();
  }
  if (typeof options !== "object" || Array.isArray(options)) {
    return createGbaAdapter(options);
  }
  const isDirectDescriptor =
    !("coreWasmModule" in options) &&
    !("coreWasmBytes" in options) &&
    !("systemDescriptor" in options) &&
    !("descriptor" in options) &&
    ("limits" in options ||
      "capabilities" in options ||
      "license" in options ||
      "cabinetRoute" in options ||
      "displayName" in options);
  if (isDirectDescriptor) {
    return createGbaAdapter(options);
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
      throw new Error(`Unknown createGbaAdapter option '${key}' for GBA adapter`);
    }
  }
  const rawSystemId = options.systemId;
  if (rawSystemId !== undefined && rawSystemId !== "gba") {
    throw new Error(
      `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for GBA adapter`,
    );
  }
  const rawSystemDescriptor = options.systemDescriptor;
  const rawDescriptor = options.descriptor;
  const rawCoreWasmBytes = options.coreWasmBytes;
  const rawCoreWasmModule = options.coreWasmModule;
  if (rawSystemDescriptor !== undefined && rawDescriptor !== undefined) {
    assertDescriptorForSystem(rawDescriptor, "gba", "GBA");
  }
  const chosenDesc =
    rawSystemDescriptor !== undefined ? rawSystemDescriptor : rawDescriptor;
  const gbaOpts = {};
  if (chosenDesc !== undefined) {
    gbaOpts.systemDescriptor = chosenDesc;
  }
  if (rawCoreWasmModule !== undefined) {
    gbaOpts.coreWasmModule = rawCoreWasmModule;
  } else if (rawCoreWasmBytes !== undefined) {
    gbaOpts.coreWasmBytes = rawCoreWasmBytes;
  }
  if (
    "systemDescriptor" in gbaOpts ||
    "coreWasmBytes" in gbaOpts ||
    "coreWasmModule" in gbaOpts
  ) {
    return createGbaAdapter(gbaOpts);
  }
  return createGbaAdapter();
}
