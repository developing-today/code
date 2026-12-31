// CHIP-8 / Super-CHIP / XO-CHIP System Adapter (Contract #3 + #4, Epic #31813 M3-B1 #31684 & M3-B2 #31680).
//
// Supports 3 explicit execution modes:
//   Mode 1 (`host` supplied):
//     Thin Contract #3 wrapper around the real `pkgs/id/apps/chip8/game/Game.roc`
//     VM host bridge (`dispatch`, `records`, `snapshot`, `restore`, `view`).
//   Mode 2 (`coreWasmBytes` supplied, no `host`):
//     Synchronous zero-import clean-room Zig 0.16.0 -> wasm32-freestanding core
//     (`chip8_core.wasm`, `plaza_abi_version() === 1`, `executionTier: "browser-wasm-sync"`),
//     with direct RGBA8888 framebuffer, Contract #3 + #4 debugger inspection, and
//     atomic binary `id.vm-save/v1` snapshots.
//   Mode 3 (neither `host` nor `coreWasmBytes` supplied):
//     Fails closed on execution methods with `missing_vm_host`.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  formatSafeSystemIdLabel,
} from "../system-registry.mjs";

export const CHIP8_SYSTEM_ID = "chip8";
export const CHIP8_PROFILE_ID = "chip8";
export const SCHIP_PROFILE_ID = "superchip";
export const XOCHIP_PROFILE_ID = "xochip";
export const CHIP8_MAX_ROM_BYTES = 3584;
export const CHIP8_MEM_BYTES = 4096;
export const XOCHIP_MAX_ROM_BYTES = 65024;
export const XOCHIP_MEM_BYTES = 65536;
export const CHIP8_DEFAULT_TICKRATE = 10;
export const CHIP8_MAX_TICKRATE = 1000;
export const CHIP8_MAX_STEP_BURST = 10000;
export const CHIP8_MAX_TICK_BURST = 600;
export const CHIP8_SAVE_STATE_VERSION = 3;
export const CHIP8_CORE_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB
export const CHIP8_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const CHIP8_PAGE_BYTES = 65_536;
export const CHIP8_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/chip8/core/chip8_core.wasm", import.meta.url)
    : null;

export const CHIP8_SUPPORTED_PROFILES = Object.freeze([
  CHIP8_PROFILE_ID,
  SCHIP_PROFILE_ID,
  XOCHIP_PROFILE_ID,
]);

export const CHIP8_PROFILE_LIMITS = deepFreeze({
  chip8: {
    profileId: "chip8",
    displayName: "CHIP-8",
    compatibility: {
      upstreamName: "CHIP-8",
      tier: "cartridge-runtime",
      guestFormat: "CHIP-8 bytecode ROM (.ch8)",
      scope:
        "Pure Roc CHIP-8 bytecode VM (64x32 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs CHIP-8 bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    width: 64,
    height: 32,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 10,
  },
  superchip: {
    profileId: "superchip",
    displayName: "Super-CHIP",
    compatibility: {
      upstreamName: "Super-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "Super-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc Super-CHIP bytecode VM (128x64 hi-res 1bpp, 4 KiB RAM, 3584 B ROM cap). Runs Super-CHIP bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    width: 128,
    height: 64,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 20,
  },
  xochip: {
    profileId: "xochip",
    displayName: "XO-CHIP",
    compatibility: {
      upstreamName: "XO-CHIP",
      tier: "cartridge-runtime",
      guestFormat: "XO-CHIP bytecode ROM (.ch8)",
      scope:
        "Pure Roc XO-CHIP bytecode VM (128x64 2-plane 4-color, 64 KiB RAM, 65024 B ROM cap, 16 B audio pattern). Runs XO-CHIP bytecode only; not an ID/Roc app platform.",
    },
    maxRomBytes: XOCHIP_MAX_ROM_BYTES,
    maxMemoryBytes: XOCHIP_MEM_BYTES,
    width: 128,
    height: 64,
    planes: 2,
    audioPatternBytes: 16,
    displayFormat: "2bpp-4color",
    audio: "pattern",
    defaultTickrate: 30,
  },
});

const SUPPORTED_PROFILE_SET = new Set(CHIP8_SUPPORTED_PROFILES);

const PROFILE_TO_CODE = Object.freeze({
  chip8: 0,
  superchip: 1,
  xochip: 2,
});

const CODE_TO_PROFILE = Object.freeze({
  0: "chip8",
  1: "superchip",
  2: "xochip",
});

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "pc_out_of_bounds",
  2: "stack_underflow",
  3: "stack_overflow",
  4: "invalid_opcode",
  5: "exit",
  6: "mem_out_of_bounds",
  7: "unsupported_profile",
  8: "rom_too_large",
  9: "empty_rom",
  10: "invalid_state",
});

const SNAPSHOT_REFUSAL_ERRORS = new Set([
  "unsupported_profile",
  "profile_mismatch",
  "invalid_rom_hex",
  "rom_too_large",
  "invalid_snapshot",
  "unsupported_snapshot_version",
]);

function getProfileSpec(profileId) {
  return typeof profileId === "string" ? CHIP8_PROFILE_LIMITS[profileId] ?? null : null;
}

export function buildChip8Descriptor(profileId = CHIP8_PROFILE_ID, overrides = {}) {
  const spec = getProfileSpec(profileId) ?? CHIP8_PROFILE_LIMITS.chip8;
  return deepFreeze({
    systemId: CHIP8_SYSTEM_ID,
    profileId: spec.profileId,
    displayName: spec.displayName,
    runtimeId: "chip8-roc",
    runtimeKind: "cartridge-machine",
    rocAppPlatform: false,
    compatibility: { ...spec.compatibility },
    declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
    adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    status: "active",
    extensions: [".ch8"],
    limits: {
      maxRomBytes: spec.maxRomBytes,
      maxMemoryBytes: spec.maxMemoryBytes,
      maxFuelPerFrame: CHIP8_MAX_TICKRATE,
      targetHz: 60,
      width: overrides.width ?? spec.width,
      height: overrides.height ?? spec.height,
      planes: spec.planes,
      audioPatternBytes: spec.audioPatternBytes,
    },
    capabilities: {
      display: "framebuffer",
      displayFormat: spec.displayFormat,
      input: ["hex-keypad"],
      stepMode: "instruction",
      audio: spec.audio,
      save: true,
      resetSameRom: true,
    },
    license: {
      spdx: "MIT",
      upstreamUrl: "https://github.com/JohnEarnest/Octo/tree/76f816c8e36891478e1caf5209d85a95d16a38dc",
      revision: "76f816c8e36891478e1caf5209d85a95d16a38dc",
      vendorUrl: "https://github.com/developing-today-vendored/xochip-octo-examples/tree/76f816c8e36891478e1caf5209d85a95d16a38dc",
      licenseUrl: "https://github.com/JohnEarnest/Octo/blob/76f816c8e36891478e1caf5209d85a95d16a38dc/LICENSE.txt",
      noticesPath: "pkgs/id-explorer/platforms/notices/chip8-archive.json",
    },
    cabinetRoute: "/try/system/chip8/",
  });
}

export const CHIP8_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: CHIP8_SYSTEM_ID,
  profileId: CHIP8_PROFILE_ID,
  displayName: "CHIP-8",
  runtimeId: "chip8-roc",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: { ...CHIP8_PROFILE_LIMITS.chip8.compatibility },
  declarationPath: "pkgs/id/platforms/fantasy-console/chip8.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/chip8.mjs",
  status: "active",
  extensions: [".ch8"],
  limits: {
    maxRomBytes: CHIP8_MAX_ROM_BYTES,
    maxMemoryBytes: CHIP8_MEM_BYTES,
    maxFuelPerFrame: CHIP8_MAX_TICKRATE,
    targetHz: 60,
    width: 64,
    height: 32,
    planes: 1,
    audioPatternBytes: 0,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "1bpp-mono",
    input: ["hex-keypad"],
    stepMode: "instruction",
    audio: "beep",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/JohnEarnest/Octo/tree/76f816c8e36891478e1caf5209d85a95d16a38dc",
    revision: "76f816c8e36891478e1caf5209d85a95d16a38dc",
    vendorUrl: "https://github.com/developing-today-vendored/xochip-octo-examples/tree/76f816c8e36891478e1caf5209d85a95d16a38dc",
    licenseUrl: "https://github.com/JohnEarnest/Octo/blob/76f816c8e36891478e1caf5209d85a95d16a38dc/LICENSE.txt",
    noticesPath: "pkgs/id-explorer/platforms/notices/chip8-archive.json",
  },
  cabinetRoute: "/try/system/chip8/",
});

export function bytesToUpperHex(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 1) {
    out += bytes[i].toString(16).padStart(2, "0");
  }
  return out.toUpperCase();
}

// ---------------- WASM Core Validation & Base64 Helpers ----------------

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

const BASE64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const BASE64_LUT = new Int16Array(128).fill(-1);
for (let i = 0; i < BASE64_CHARS.length; i += 1) {
  BASE64_LUT[BASE64_CHARS.charCodeAt(i)] = i;
}

function encodeBase64(bytes) {
  const parts = [];
  const len = bytes.length;
  for (let i = 0; i < len; i += 3) {
    const b0 = bytes[i];
    const has1 = i + 1 < len;
    const has2 = i + 2 < len;
    const b1 = has1 ? bytes[i + 1] : 0;
    const b2 = has2 ? bytes[i + 2] : 0;
    const tri = (b0 << 16) | (b1 << 8) | b2;
    parts.push(
      BASE64_CHARS[(tri >> 18) & 0x3f],
      BASE64_CHARS[(tri >> 12) & 0x3f],
      has1 ? BASE64_CHARS[(tri >> 6) & 0x3f] : "=",
      has2 ? BASE64_CHARS[tri & 0x3f] : "=",
    );
  }
  return parts.join("");
}

function isCanonicalBase64(str) {
  if (typeof str !== "string" || str.length === 0 || (str.length & 3) !== 0) return false;
  const len = str.length;
  let pad = 0;
  if (str.charCodeAt(len - 1) === 61) pad += 1;
  if (str.charCodeAt(len - 2) === 61) pad += 1;
  const dataEnd = len - pad;
  for (let i = 0; i < dataEnd; i += 1) {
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
  if (str.charCodeAt(len - 1) === 61) pad += 1;
  if (str.charCodeAt(len - 2) === 61) pad += 1;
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

function readLebU32(bytes, state, end) {
  let result = 0;
  let shift = 0;
  let count = 0;
  while (state.pos < end) {
    const byte = bytes[state.pos++];
    count += 1;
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

/**
 * Pure-JS pre-compile validator for the CHIP-8 WASM core binary.
 * Requires binary size <= maxCoreBytes, strictly import-free WASM (no secId === 2),
 * no start section (secId === 8), no unknown section IDs (> 12), canonical W3C
 * section ordering without duplicates, and exactly one bounded memory section
 * with max limit flag 0x01 within maxMemoryBytes (default 4 MiB).
 */
export function validateChip8CoreWasm(
  input,
  { maxMemoryBytes = CHIP8_CORE_MAX_MEMORY_BYTES, maxCoreBytes = CHIP8_MAX_CORE_WASM_BYTES } = {},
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

  const maxPages = Math.floor(maxMemoryBytes / CHIP8_PAGE_BYTES);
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
        reason: "CHIP-8 core WASM must not contain an import section (section 2)",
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
      reason: "WASM binary must declare one bounded linear memory",
    };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    declaredPages,
    declaredMemoryBytes: declaredPages * CHIP8_PAGE_BYTES,
  };
}

const REQUIRED_CORE_EXPORTS = [
  "plaza_abi_version",
  "chip8_reset",
  "chip8_load_rom",
  "chip8_reset_same_rom",
  "chip8_step_instruction",
  "chip8_step_n",
  "chip8_tick_timers",
  "chip8_run_frame",
  "chip8_set_input",
  "chip8_get_fb_ptr",
  "chip8_get_fb_len",
  "chip8_get_fb_w",
  "chip8_get_fb_h",
  "chip8_get_vram_ptr",
  "chip8_get_vram_len",
  "chip8_get_rom_ptr",
  "chip8_get_rom_cap",
  "chip8_get_ram_ptr",
  "chip8_get_ram_len",
  "chip8_get_state_ptr",
  "chip8_get_state_len",
  "chip8_save_state",
  "chip8_load_state",
  "chip8_get_pc",
  "chip8_get_sp",
  "chip8_get_i",
  "chip8_get_v",
  "chip8_get_dt",
  "chip8_get_st",
  "chip8_get_planes",
  "chip8_get_pitch",
  "chip8_get_hires",
  "chip8_get_profile",
  "chip8_get_tickrate",
  "chip8_get_cycles",
  "chip8_get_cycles_hi",
  "chip8_get_frame_count",
  "chip8_get_halted",
  "chip8_get_last_error",
  "chip8_read_byte",
  "chip8_get_audio_pattern_ptr",
  "chip8_get_rpl_ptr",
  "chip8_get_lit_pixels",
];

function instantiateChip8Core(rawSource, maxMemoryBytes = CHIP8_CORE_MAX_MEMORY_BYTES) {
  const isPrecomp = rawSource instanceof WebAssembly.Module;
  let coreDigest = null;
  let bytes = null;
  if (!isPrecomp) {
    const check = validateChip8CoreWasm(rawSource, { maxMemoryBytes });
    if (!check.ok) return check;
    coreDigest = check.digest;
    bytes = toBytes(rawSource);
  }

  let mod;
  try {
    mod = isPrecomp ? rawSource : new WebAssembly.Module(bytes);
  } catch (err) {
    return {
      ok: false,
      code: "wasm_compile_error",
      reason: `WASM compilation failed: ${safeErrorMessage(err)}`,
    };
  }

  // Layer 2 defense-in-depth: zero imports verified on compiled WebAssembly.Module
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `CHIP-8 core WASM must have zero imports (found ${imports.length})`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_error",
      reason: `WASM instantiation failed: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!(ex.memory instanceof WebAssembly.Memory)) {
    return {
      ok: false,
      code: "missing_memory_export",
      reason: "CHIP-8 core WASM must export linear memory",
    };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_export",
        reason: `CHIP-8 core WASM missing required export '${name}'`,
      };
    }
  }

  let abiVer;
  try {
    abiVer = ex.plaza_abi_version() >>> 0;
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}`,
    };
  }
  if (abiVer !== 1) {
    return {
      ok: false,
      code: "abi_version_mismatch",
      reason: `expected plaza_abi_version 1, got ${abiVer}`,
    };
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `WASM memory size ${memLen} exceeds ${maxMemoryBytes}`,
    };
  }

  let romPtr, romCap, statePtr, stateLen;
  try {
    romPtr = ex.chip8_get_rom_ptr() >>> 0;
    romCap = ex.chip8_get_rom_cap() >>> 0;
    statePtr = ex.chip8_get_state_ptr() >>> 0;
    stateLen = ex.chip8_get_state_len() >>> 0;
  } catch (err) {
    return {
      ok: false,
      code: "abi_error",
      reason: `ABI pointer query trapped: ${safeErrorMessage(err)}`,
    };
  }
  if (romCap < XOCHIP_MAX_ROM_BYTES || romPtr + romCap > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `invalid ROM buffer bounds (${romPtr}+${romCap})`,
    };
  }
  if (stateLen === 0 || statePtr + stateLen > memLen) {
    return {
      ok: false,
      code: "abi_bounds_error",
      reason: `invalid state buffer bounds (${statePtr}+${stateLen})`,
    };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

function clampInt(val, min, max, fallback) {
  if (typeof val !== "number" || !Number.isFinite(val)) return fallback;
  const n = Math.trunc(val);
  if (n < min) return min;
  if (n > max) return max;
  return n;
}

function clampTickrate(val) {
  if (typeof val !== "number" || !Number.isFinite(val)) return CHIP8_DEFAULT_TICKRATE;
  const n = Math.trunc(val);
  if (n <= 0) return CHIP8_DEFAULT_TICKRATE;
  if (n > CHIP8_MAX_TICKRATE) return CHIP8_MAX_TICKRATE;
  return n;
}

function decodeRomHex(text, maxRomBytes = CHIP8_MAX_ROM_BYTES) {
  if (typeof text !== "string") {
    return {
      ok: false,
      code: "invalid_rom_hex",
      reason: "Snapshot cart_rom must be a hex string",
    };
  }
  const cleaned = text.replace(/[ \t\n\r]+/g, "");
  if (cleaned.length === 0 || cleaned.length % 2 !== 0 || !/^[0-9a-fA-F]+$/.test(cleaned)) {
    return {
      ok: false,
      code: "invalid_rom_hex",
      reason: "Snapshot cart_rom is not valid even-length hex",
    };
  }
  const byteLen = cleaned.length / 2;
  if (byteLen > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Snapshot cart_rom is ${byteLen} bytes; max size is ${maxRomBytes} bytes`,
    };
  }
  const bytes = new Uint8Array(byteLen);
  for (let i = 0; i < byteLen; i += 1) {
    bytes[i] = parseInt(cleaned.slice(i * 2, i * 2 + 2), 16);
  }
  return { ok: true, bytes };
}

function parseJsonObject(raw) {
  if (raw && typeof raw === "object" && !Array.isArray(raw)) return raw;
  if (typeof raw !== "string" || !raw.trim()) return null;
  try {
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function isStrictHexBytes(value, expectedBytes) {
  return (
    typeof value === "string" &&
    value.length === expectedBytes * 2 &&
    (value.length === 0 || /^[0-9a-fA-F]+$/.test(value))
  );
}

function validateV3SnapshotFields(snapDoc, snapProfile) {
  const hasOwn = (key) => Object.prototype.hasOwnProperty.call(snapDoc, key);
  let hires = false;
  if (hasOwn("hires")) {
    if (typeof snapDoc.hires !== "boolean") {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'hires' must be a boolean",
      };
    }
    hires = snapDoc.hires;
  }
  if (hasOwn("planes")) {
    if (
      typeof snapDoc.planes !== "number" ||
      !Number.isInteger(snapDoc.planes) ||
      snapDoc.planes < 0 ||
      snapDoc.planes > 3
    ) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'planes' must be an integer 0..3",
      };
    }
  }
  if (hasOwn("pitch")) {
    if (
      typeof snapDoc.pitch !== "number" ||
      !Number.isInteger(snapDoc.pitch) ||
      snapDoc.pitch < 0 ||
      snapDoc.pitch > 255
    ) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason: "Snapshot v_ver 3 field 'pitch' must be an integer 0..255",
      };
    }
  }
  if (hasOwn("fb2")) {
    const expectedFb2Bytes = snapProfile === XOCHIP_PROFILE_ID ? (hires ? 1024 : 256) : 0;
    if (!isStrictHexBytes(snapDoc.fb2, expectedFb2Bytes)) {
      return {
        ok: false,
        code: "invalid_snapshot",
        reason:
          expectedFb2Bytes === 0
            ? `Snapshot v_ver 3 field 'fb2' must be empty for profile '${snapProfile}'`
            : `Snapshot v_ver 3 field 'fb2' must be ${expectedFb2Bytes} bytes of even-length hex`,
      };
    }
  }
  if (hasOwn("rpl") && !isStrictHexBytes(snapDoc.rpl, 16)) {
    return {
      ok: false,
      code: "invalid_snapshot",
      reason: "Snapshot v_ver 3 field 'rpl' must be 16 bytes of even-length hex",
    };
  }
  if (hasOwn("audio_pattern") && !isStrictHexBytes(snapDoc.audio_pattern, 16)) {
    return {
      ok: false,
      code: "invalid_snapshot",
      reason: "Snapshot v_ver 3 field 'audio_pattern' must be 16 bytes of even-length hex",
    };
  }
  return { ok: true };
}

function parseKeyCode(key) {
  if (typeof key === "number" && Number.isInteger(key) && key >= 0 && key <= 15) {
    return key;
  }
  if (typeof key === "string" && /^[0-9a-fA-F]$/.test(key.trim())) {
    return parseInt(key.trim(), 16);
  }
  return null;
}

/**
 * Create a Contract #3 + #4 CHIP-8 adapter.
 *
 * 3 explicit modes:
 *   1. `host` supplied: wraps the real `Game.roc` VM host bridge (`dispatch`, `records`, `snapshot`, `restore`, `view`).
 *   2. `coreWasmBytes` supplied (no `host`): runs synchronously in clean-room `chip8_core.wasm` (`executionTier: "browser-wasm-sync"`).
 *   3. Neither supplied: fails closed on execution methods with `missing_vm_host`.
 */
export function createChip8Adapter({
  host = null,
  coreWasmBytes = null,
  coreWasmModule = null,
  descriptor = CHIP8_SYSTEM_DESCRIPTOR,
  executionTier = null,
  profileId = null,
  startPaused = true,
} = {}) {
  const baseDesc =
    descriptor === null || descriptor === undefined || descriptor === CHIP8_SYSTEM_DESCRIPTOR
      ? CHIP8_SYSTEM_DESCRIPTOR
      : assertDescriptorForSystem(descriptor, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
  if (profileId !== null && !SUPPORTED_PROFILE_SET.has(profileId)) {
    throw new RangeError(
      `Unsupported CHIP-8 profile: '${formatSafeSystemIdLabel(profileId)}' (supported: ${CHIP8_SUPPORTED_PROFILES.join(", ")})`,
    );
  }
  const lockedProfile = profileId !== null ? profileId : null;

  const hasValidHost = Boolean(
    host &&
      typeof host.dispatch === "function" &&
      typeof host.records === "function" &&
      typeof host.snapshot === "function" &&
      typeof host.restore === "function",
  );

  // Mode 2: instantiate Zig WASM core eagerly if coreWasmModule/coreWasmBytes provided and no host
  const providedCore = coreWasmModule !== null && coreWasmModule !== undefined ? coreWasmModule : coreWasmBytes;
  let wasmCore = null;
  if (!hasValidHost && providedCore !== null && providedCore !== undefined) {
    let initRes;
    if (providedCore instanceof WebAssembly.Module) {
      initRes = instantiateChip8Core(providedCore, CHIP8_CORE_MAX_MEMORY_BYTES);
    } else {
      const rawCore = toBytes(providedCore);
      if (!rawCore) {
        throw new Error(
          "Invalid CHIP-8 core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
        );
      }
      initRes = instantiateChip8Core(new Uint8Array(rawCore), CHIP8_CORE_MAX_MEMORY_BYTES);
    }
    if (!initRes.ok) {
      throw new Error(`Invalid CHIP-8 core WASM (${initRes.code}): ${initRes.reason}`);
    }
    wasmCore = initRes;
  }

  let activeProfileId =
    lockedProfile ??
    (SUPPORTED_PROFILE_SET.has(baseDesc.profileId) ? baseDesc.profileId : CHIP8_PROFILE_ID);

  if (wasmCore) {
    wasmCore.exports.chip8_reset(PROFILE_TO_CODE[activeProfileId] ?? 0, 0, 0);
  }

  let tier =
    typeof executionTier === "string" && executionTier.trim()
      ? executionTier.trim().slice(0, 32)
      : hasValidHost && typeof host.executionTier === "string" && host.executionTier.trim()
        ? host.executionTier.trim().slice(0, 32)
        : wasmCore
          ? "browser-wasm-sync"
          : "roc-unattached";

  let loaded = false;
  let paused = true;
  let cartId = "";
  let cartDigest = "";
  let pinnedRom = null;
  let frameCount = 0;
  let loadMs = 0;
  let lastErrorCode = null;
  let cachedRecords = null;
  let frameDirty = false;
  let wasmTickrate = (getProfileSpec(activeProfileId) ?? CHIP8_PROFILE_LIMITS.chip8).defaultTickrate;
  let wasmKeyMask = 0;

  function hasHost() {
    return hasValidHost;
  }

  function hasWasm() {
    return wasmCore !== null;
  }

  function currentDescriptor() {
    if (activeProfileId === CHIP8_PROFILE_ID && baseDesc !== CHIP8_SYSTEM_DESCRIPTOR) {
      return baseDesc;
    }
    const width = typeof cachedRecords?.fb_w === "number" ? cachedRecords.fb_w : undefined;
    const height = typeof cachedRecords?.fb_h === "number" ? cachedRecords.fb_h : undefined;
    return buildChip8Descriptor(activeProfileId, { width, height });
  }

  function missingHostResult() {
    lastErrorCode = "missing_vm_host";
    return {
      ok: false,
      code: "missing_vm_host",
      reason: "CHIP-8 adapter requires a real Game.roc VM host bridge or coreWasmBytes",
    };
  }

  function readWasmRecords() {
    if (!wasmCore) return null;
    const ex = wasmCore.exports;
    const profCode = ex.chip8_get_profile() >>> 0;
    const prof = CODE_TO_PROFILE[profCode] ?? activeProfileId;
    const spec = getProfileSpec(prof) ?? CHIP8_PROFILE_LIMITS.chip8;
    const v = new Array(16);
    for (let i = 0; i < 16; i += 1) {
      v[i] = ex.chip8_get_v(i) & 0xff;
    }
    const rplPtr = ex.chip8_get_rpl_ptr() >>> 0;
    const rplView = sliceWasmBytes(wasmCore, rplPtr, 16);
    const rpl = rplView ? Array.from(rplView) : new Array(16).fill(0);
    const audioPtr = ex.chip8_get_audio_pattern_ptr() >>> 0;
    const audioView = sliceWasmBytes(wasmCore, audioPtr, 16);
    const audioPatternHex = audioView ? bytesToUpperHex(audioView) : "00".repeat(16);
    const errNum = ex.chip8_get_last_error() >>> 0;
    const errStr = CORE_ERROR_CODES[errNum] ?? (errNum ? `core_error_${errNum}` : null);
    const cyclesLo = ex.chip8_get_cycles() >>> 0;
    const cyclesHi = ex.chip8_get_cycles_hi() >>> 0;
    const totalCycles = cyclesHi * 4294967296 + cyclesLo;
    const hires = (ex.chip8_get_hires() >>> 0) !== 0;
    const halted = (ex.chip8_get_halted() >>> 0) !== 0;
    const rec = {
      halted,
      error: errStr,
      v,
      i: ex.chip8_get_i() >>> 0,
      pc: ex.chip8_get_pc() >>> 0,
      sp: ex.chip8_get_sp() >>> 0,
      dt: ex.chip8_get_dt() & 0xff,
      st: ex.chip8_get_st() & 0xff,
      lit_pixels: ex.chip8_get_lit_pixels() >>> 0,
      cycles: totalCycles,
      demo: 0,
      demo_name: "none",
      cart_id: cartId,
      cart_digest: cartDigest,
      cart_profile: prof,
      running: loaded && !paused && !halted,
      tickrate: ex.chip8_get_tickrate() >>> 0,
      has_cart: loaded,
      supported_profiles: [...CHIP8_SUPPORTED_PROFILES],
      hires,
      fb_w: ex.chip8_get_fb_w() >>> 0,
      fb_h: ex.chip8_get_fb_h() >>> 0,
      mem_size: ex.chip8_get_ram_len() >>> 0,
      max_rom_bytes: spec.maxRomBytes,
      planes: ex.chip8_get_planes() & 0x3,
      pitch: ex.chip8_get_pitch() & 0xff,
      audio_pattern: audioPatternHex,
      rpl,
    };
    cachedRecords = rec;
    if (errStr) {
      lastErrorCode = errStr;
    }
    return rec;
  }

  function refreshRecords() {
    if (hasHost()) {
      const rec = parseJsonObject(host.records());
      cachedRecords = rec;
      if (rec && typeof rec.error === "string" && rec.error) {
        lastErrorCode = rec.error;
      }
      return rec;
    }
    if (hasWasm()) {
      return readWasmRecords();
    }
    return null;
  }

  function validate(romBytes, opts = {}) {
    const rawProf = opts?.profileId ?? activeProfileId ?? CHIP8_PROFILE_ID;
    const resolvedProf = rawProf === "" ? CHIP8_PROFILE_ID : rawProf;
    const spec = getProfileSpec(resolvedProf);
    if (!spec) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Profile '${String(rawProf)}' is not supported (supported: ${CHIP8_SUPPORTED_PROFILES.join(", ")})`,
      };
    }
    if (lockedProfile && resolvedProf !== lockedProfile) {
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Adapter is locked to profile '${lockedProfile}', cannot validate '${resolvedProf}'`,
      };
    }
    if (!(romBytes instanceof Uint8Array)) {
      return {
        ok: false,
        code: "invalid_rom_type",
        reason: "CHIP-8 ROM bytes must be a Uint8Array",
      };
    }
    if (romBytes.byteLength === 0) {
      return {
        ok: false,
        code: "empty_rom",
        reason: "CHIP-8 ROM must not be empty",
      };
    }
    if (romBytes.byteLength > spec.maxRomBytes) {
      return {
        ok: false,
        code: "rom_too_large",
        reason: `${spec.displayName} ROM is ${romBytes.byteLength} bytes; max size is ${spec.maxRomBytes} bytes`,
      };
    }
    const digest = sha256Hex(romBytes);
    if (typeof opts?.expectedSha256 === "string" && opts.expectedSha256 !== digest) {
      return {
        ok: false,
        code: "digest_mismatch",
        reason: `ROM SHA-256 '${digest}' does not match expected '${opts.expectedSha256}'`,
        digest,
      };
    }
    return {
      ok: true,
      digest,
      sizeBytes: romBytes.byteLength,
      profileId: spec.profileId,
    };
  }

  function load(romBytes, opts = {}) {
    const check = validate(romBytes, opts);
    if (!check.ok) {
      lastErrorCode = check.code;
      return check;
    }

    // Allow passing coreWasmModule/coreWasmBytes lazily to load() when no host is attached
    const lazyCore =
      opts && opts.coreWasmModule !== undefined && opts.coreWasmModule !== null
        ? opts.coreWasmModule
        : opts && opts.coreWasmBytes !== undefined && opts.coreWasmBytes !== null
          ? opts.coreWasmBytes
          : null;
    if (!hasHost() && !hasWasm() && lazyCore !== null) {
      let initRes;
      if (lazyCore instanceof WebAssembly.Module) {
        initRes = instantiateChip8Core(lazyCore, CHIP8_CORE_MAX_MEMORY_BYTES);
      } else {
        const rawCore = toBytes(lazyCore);
        if (!rawCore) {
          lastErrorCode = "invalid_input";
          return {
            ok: false,
            code: "invalid_input",
            reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
          };
        }
        initRes = instantiateChip8Core(new Uint8Array(rawCore), CHIP8_CORE_MAX_MEMORY_BYTES);
      }
      if (!initRes.ok) {
        lastErrorCode = initRes.code;
        return initRes;
      }
      wasmCore = initRes;
      if (tier === "roc-unattached") {
        tier = "browser-wasm-sync";
      }
    }

    if (!hasHost() && !hasWasm()) {
      return missingHostResult();
    }

    const t0 = typeof performance !== "undefined" ? performance.now() : 0;
    const spec = getProfileSpec(check.profileId) ?? CHIP8_PROFILE_LIMITS.chip8;
    const nextCartId =
      typeof opts?.cartId === "string" && opts.cartId.trim()
        ? opts.cartId.trim()
        : `${CHIP8_SYSTEM_ID}/custom`;
    const tickrate = clampTickrate(opts?.tickrate ?? spec.defaultTickrate);

    if (hasHost()) {
      const cmd = JSON.stringify({
        kind: "LoadHex",
        hex: bytesToUpperHex(romBytes),
        id: nextCartId,
        digest: check.digest,
        profile: check.profileId,
        tickrate,
      });
      host.dispatch(cmd);
      const rec = refreshRecords();
      const err = rec && typeof rec.error === "string" ? rec.error : "";
      if (err) {
        lastErrorCode = err;
        return {
          ok: false,
          code: err,
          reason: `Game.roc refused cartridge load (${err})`,
        };
      }
      if (
        rec?.has_cart !== true ||
        rec?.cart_id !== nextCartId ||
        rec?.cart_profile !== check.profileId
      ) {
        lastErrorCode = "load_failed";
        return {
          ok: false,
          code: "load_failed",
          reason: `Game.roc did not confirm cartridge load for '${nextCartId}' (${check.profileId})`,
        };
      }
      activeProfileId = check.profileId;
      loaded = true;
      paused = true;
      cartId = nextCartId;
      cartDigest = check.digest;
      pinnedRom = new Uint8Array(romBytes);
      frameCount = 0;
      frameDirty = true;
      lastErrorCode = null;
      loadMs = typeof performance !== "undefined" ? Math.max(0, performance.now() - t0) : 0;
      return {
        ok: true,
        cartId,
        digest: cartDigest,
        profileId: activeProfileId,
        sizeBytes: pinnedRom.byteLength,
        tickrate,
        records: rec,
      };
    }

    // Mode 2: WASM core load
    const ex = wasmCore.exports;
    const romPtr = ex.chip8_get_rom_ptr() >>> 0;
    const romCap = ex.chip8_get_rom_cap() >>> 0;
    if (romBytes.byteLength > romCap) {
      lastErrorCode = "rom_too_large";
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${romBytes.byteLength} exceeds core capacity ${romCap}`,
      };
    }
    const romView = sliceWasmBytes(wasmCore, romPtr, romBytes.byteLength);
    if (!romView) {
      lastErrorCode = "abi_bounds_error";
      return {
        ok: false,
        code: "abi_bounds_error",
        reason: "Unable to map WASM ROM staging buffer",
      };
    }
    romView.set(romBytes);
    const profCode = PROFILE_TO_CODE[check.profileId] ?? 0;
    const rc = ex.chip8_load_rom(romBytes.byteLength, profCode, tickrate);
    if (rc < 0) {
      const code = CORE_ERROR_CODES[-rc] ?? "load_failed";
      lastErrorCode = code;
      return {
        ok: false,
        code,
        reason: `chip8_core.wasm refused cartridge load (${code})`,
      };
    }
    activeProfileId = check.profileId;
    loaded = true;
    paused = startPaused !== false;
    cartId = nextCartId;
    cartDigest = check.digest;
    pinnedRom = new Uint8Array(romBytes);
    wasmTickrate = tickrate;
    wasmKeyMask = 0;
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    loadMs = typeof performance !== "undefined" ? Math.max(0, performance.now() - t0) : 0;
    const rec = readWasmRecords();
    return {
      ok: true,
      cartId,
      digest: cartDigest,
      profileId: activeProfileId,
      sizeBytes: pinnedRom.byteLength,
      tickrate,
      records: rec,
    };
  }

  function pause() {
    paused = true;
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Pause" }));
      refreshRecords();
    } else if (hasWasm()) {
      readWasmRecords();
    }
    return { ok: true, paused: true, running: false };
  }

  function resume() {
    if (!loaded) {
      lastErrorCode = "no_cartridge";
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Resume" }));
      const rec = refreshRecords();
      if (rec?.halted) {
        paused = true;
        lastErrorCode = rec.error || "halted";
        return { ok: false, code: lastErrorCode, reason: `VM is halted (${lastErrorCode})` };
      }
      if (rec?.error) {
        paused = true;
        lastErrorCode = rec.error;
        return { ok: false, code: rec.error, reason: `Resume refused (${rec.error})` };
      }
      paused = false;
      lastErrorCode = null;
      return { ok: true, paused: false, running: true, records: rec };
    }

    // Mode 2: WASM core
    const halted = (wasmCore.exports.chip8_get_halted() >>> 0) !== 0;
    if (halted) {
      paused = true;
      const errNum = wasmCore.exports.chip8_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[errNum] || "halted";
      return { ok: false, code: lastErrorCode, reason: `VM is halted (${lastErrorCode})` };
    }
    paused = false;
    lastErrorCode = null;
    const rec = readWasmRecords();
    return { ok: true, paused: false, running: true, records: rec };
  }

  function step(count = 1) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    const n = clampInt(count, 1, CHIP8_MAX_STEP_BURST, 1);
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Step", count: n }));
      frameDirty = true;
      const rec = refreshRecords();
      if (rec?.halted) paused = true;
      return { ok: true, stepped: n, records: rec };
    }

    wasmCore.exports.chip8_step_n(n);
    frameDirty = true;
    const rec = readWasmRecords();
    if (rec?.halted) paused = true;
    return { ok: true, stepped: n, records: rec };
  }

  function tickTimer(count = 1) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    const n = clampInt(count, 1, CHIP8_MAX_TICK_BURST, 1);
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Tick", count: n }));
      const rec = refreshRecords();
      return { ok: true, ticked: n, records: rec };
    }

    wasmCore.exports.chip8_tick_timers(n);
    const rec = readWasmRecords();
    return { ok: true, ticked: n, records: rec };
  }

  function runFrame(opts = {}) {
    if (!loaded) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    const force = Boolean(opts?.force);
    if (paused && !force) {
      return { ok: true, skipped: true, paused: true, records: cachedRecords };
    }
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "RunFrame", force }));
      frameCount += 1;
      frameDirty = true;
      const rec = refreshRecords();
      if (rec?.halted) paused = true;
      return { ok: true, skipped: false, frameCount, records: rec };
    }

    wasmCore.exports.chip8_run_frame(wasmTickrate);
    frameCount += 1;
    frameDirty = true;
    const rec = readWasmRecords();
    if (rec?.halted) paused = true;
    return { ok: true, skipped: false, frameCount, records: rec };
  }

  function stepFrame() {
    return runFrame({ force: true });
  }

  function keyDown(key) {
    const code = parseKeyCode(key);
    if (code === null) {
      return { ok: false, code: "invalid_key", reason: `Invalid CHIP-8 hex key: ${String(key)}` };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "KeyDown", key: code }));
      return { ok: true, key: code };
    }
    wasmKeyMask = (wasmKeyMask | (1 << code)) & 0xffff;
    wasmCore.exports.chip8_set_input(wasmKeyMask);
    return { ok: true, key: code };
  }

  function keyUp(key) {
    const code = parseKeyCode(key);
    if (code === null) {
      return { ok: false, code: "invalid_key", reason: `Invalid CHIP-8 hex key: ${String(key)}` };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "KeyUp", key: code }));
      return { ok: true, key: code };
    }
    wasmKeyMask = (wasmKeyMask & ~(1 << code)) & 0xffff;
    wasmCore.exports.chip8_set_input(wasmKeyMask);
    return { ok: true, key: code };
  }

  function setInput(input) {
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (!input || typeof input !== "object") {
      return { ok: false, code: "invalid_input", reason: "setInput expects an object" };
    }
    if (Array.isArray(input.keys)) {
      if (hasHost()) {
        for (let k = 0; k < 16; k += 1) {
          const down = Boolean(input.keys[k]);
          host.dispatch(JSON.stringify({ kind: down ? "KeyDown" : "KeyUp", key: k }));
        }
        return { ok: true };
      }
      let mask = 0;
      for (let k = 0; k < 16; k += 1) {
        if (input.keys[k]) mask |= 1 << k;
      }
      wasmKeyMask = mask & 0xffff;
      wasmCore.exports.chip8_set_input(wasmKeyMask);
      return { ok: true };
    }
    return { ok: false, code: "invalid_input", reason: "setInput expects { keys: boolean[16] }" };
  }

  function sendText(text) {
    if (typeof text !== "string") {
      return { ok: false, code: "invalid_command", reason: "sendText expects a string" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (hasHost()) {
      host.dispatch(text);
      const rec = refreshRecords();
      if (rec) {
        loaded = Boolean(rec.has_cart);
        paused = !rec.running;
        if (typeof rec.cart_profile === "string" && SUPPORTED_PROFILE_SET.has(rec.cart_profile)) {
          activeProfileId = rec.cart_profile;
        }
        if (!loaded) {
          cartId = "";
          cartDigest = "";
          pinnedRom = null;
          if (lockedProfile) activeProfileId = lockedProfile;
        }
      }
      frameDirty = true;
      return { ok: true, records: rec };
    }

    // Mode 2: parse JSON command subset for parity with host bridge
    const msg = parseJsonObject(text);
    if (msg && typeof msg.kind === "string") {
      if (msg.kind === "Step") {
        if (loaded) wasmCore.exports.chip8_step_n(clampInt(msg.count, 1, CHIP8_MAX_STEP_BURST, 1));
      } else if (msg.kind === "Tick") {
        if (loaded) wasmCore.exports.chip8_tick_timers(clampInt(msg.count, 1, CHIP8_MAX_TICK_BURST, 1));
      } else if (msg.kind === "Pause") {
        paused = true;
      } else if (msg.kind === "Resume") {
        if (loaded && (wasmCore.exports.chip8_get_halted() >>> 0) === 0) paused = false;
      } else if (msg.kind === "RunFrame") {
        if (loaded && (!paused || msg.force)) {
          wasmCore.exports.chip8_run_frame(wasmTickrate);
          frameCount += 1;
        }
      } else if (msg.kind === "KeyDown") {
        const k = parseKeyCode(msg.key);
        if (k !== null) {
          wasmKeyMask = (wasmKeyMask | (1 << k)) & 0xffff;
          wasmCore.exports.chip8_set_input(wasmKeyMask);
        }
      } else if (msg.kind === "KeyUp") {
        const k = parseKeyCode(msg.key);
        if (k !== null) {
          wasmKeyMask = (wasmKeyMask & ~(1 << k)) & 0xffff;
          wasmCore.exports.chip8_set_input(wasmKeyMask);
        }
      } else if (msg.kind === "Reset") {
        if (loaded) resetSameRom();
      } else if (msg.kind === "Eject") {
        eject();
      } else if (msg.kind === "LoadHex" && typeof msg.hex === "string") {
        const prof = msg.profile || activeProfileId;
        const spec = getProfileSpec(prof);
        if (spec) {
          const decoded = decodeRomHex(msg.hex, spec.maxRomBytes);
          if (decoded.ok) {
            load(decoded.bytes, {
              cartId: msg.id,
              profileId: prof,
              tickrate: msg.tickrate,
            });
          }
        }
      }
    }
    const rec = readWasmRecords();
    frameDirty = true;
    return { ok: true, records: rec };
  }

  function getFrame() {
    const spec = getProfileSpec(activeProfileId) ?? CHIP8_PROFILE_LIMITS.chip8;
    const dirty = frameDirty;
    frameDirty = false;

    if (hasWasm()) {
      const ex = wasmCore.exports;
      const width = ex.chip8_get_fb_w() >>> 0;
      const height = ex.chip8_get_fb_h() >>> 0;
      const ptr = ex.chip8_get_fb_ptr() >>> 0;
      const len = ex.chip8_get_fb_len() >>> 0;
      const view = sliceWasmBytes(wasmCore, ptr, len);
      const rgba = view ? new Uint8Array(view) : new Uint8Array(width * height * 4);
      return {
        width,
        height,
        format: "rgba8888",
        rgba,
        dirty,
      };
    }

    const rawView = hasHost() && typeof host.view === "function" ? host.view() : null;
    const width = typeof cachedRecords?.fb_w === "number" ? cachedRecords.fb_w : spec.width;
    const height = typeof cachedRecords?.fb_h === "number" ? cachedRecords.fb_h : spec.height;
    return {
      width,
      height,
      format: "screen-json-v1",
      dirty,
      view: rawView,
    };
  }

  function resetSameRom() {
    if (!loaded || !pinnedRom) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted to reset" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Reset" }));
      paused = true;
      frameCount = 0;
      frameDirty = true;
      lastErrorCode = null;
      const rec = refreshRecords();
      return { ok: true, cartId, digest: cartDigest, profileId: activeProfileId, records: rec };
    }

    const rc = wasmCore.exports.chip8_reset_same_rom();
    if (rc < 0) {
      const code = CORE_ERROR_CODES[-rc] ?? "reset_failed";
      lastErrorCode = code;
      return { ok: false, code, reason: `chip8_core.wasm reset failed (${code})` };
    }
    paused = true;
    wasmKeyMask = 0;
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    const rec = readWasmRecords();
    return { ok: true, cartId, digest: cartDigest, profileId: activeProfileId, records: rec };
  }

  function eject() {
    if (hasHost()) {
      host.dispatch(JSON.stringify({ kind: "Eject" }));
      refreshRecords();
    } else if (hasWasm()) {
      const nextProf = lockedProfile ?? CHIP8_PROFILE_ID;
      wasmCore.exports.chip8_reset(PROFILE_TO_CODE[nextProf] ?? 0, 0, 0);
      wasmKeyMask = 0;
    }
    loaded = false;
    paused = true;
    cartId = "";
    cartDigest = "";
    pinnedRom = null;
    activeProfileId = lockedProfile ?? CHIP8_PROFILE_ID;
    frameCount = 0;
    frameDirty = true;
    lastErrorCode = null;
    if (hasWasm()) {
      readWasmRecords();
    }
    return { ok: true, ejected: true };
  }

  function snapshot() {
    if (!loaded || !cartDigest || !cartId) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted to snapshot" };
    }
    if (!hasHost() && !hasWasm()) return missingHostResult();

    if (hasHost()) {
      const vmSnapshot = host.snapshot();
      if (typeof vmSnapshot !== "string" || !vmSnapshot.trim()) {
        return { ok: false, code: "snapshot_failed", reason: "VM host returned empty snapshot" };
      }
      const snapDoc = parseJsonObject(vmSnapshot);
      const stateVersion =
        snapDoc && (snapDoc.v_ver === 2 || snapDoc.v_ver === 3)
          ? snapDoc.v_ver
          : activeProfileId === CHIP8_PROFILE_ID
            ? 2
            : CHIP8_SAVE_STATE_VERSION;
      const envelope = createSaveEnvelope({
        systemId: CHIP8_SYSTEM_ID,
        profileId: activeProfileId,
        cartId,
        sha256: cartDigest,
        stateVersion,
        payload: { vmSnapshot },
      });
      return { ok: true, envelope };
    }

    // Mode 2: binary WASM state snapshot
    const ex = wasmCore.exports;
    const written = ex.chip8_save_state() >>> 0;
    const statePtr = ex.chip8_get_state_ptr() >>> 0;
    const view = sliceWasmBytes(wasmCore, statePtr, written);
    if (!view || written === 0) {
      return { ok: false, code: "snapshot_failed", reason: "chip8_core.wasm returned empty state" };
    }
    const copy = new Uint8Array(view);
    const stateBase64 = encodeBase64(copy);
    const stateSha256 = sha256Hex(copy);
    const envelope = createSaveEnvelope({
      systemId: CHIP8_SYSTEM_ID,
      profileId: activeProfileId,
      cartId,
      sha256: cartDigest,
      stateVersion: CHIP8_SAVE_STATE_VERSION,
      payload: {
        stateBase64,
        stateSha256,
        paused,
        tickrate: wasmTickrate,
        profileId: activeProfileId,
      },
    });
    return { ok: true, envelope };
  }

  function restore(envelope) {
    if (!hasHost() && !hasWasm()) return missingHostResult();
    const expected = loaded
      ? {
          systemId: CHIP8_SYSTEM_ID,
          profileId: activeProfileId,
          sha256: cartDigest,
          cartId,
        }
      : lockedProfile
        ? {
            systemId: CHIP8_SYSTEM_ID,
            profileId: lockedProfile,
          }
        : {
            systemId: CHIP8_SYSTEM_ID,
          };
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
    const check = validateSaveEnvelope(rawEnvelope, expected);
    if (!check.ok) {
      return check;
    }
    const v = check.value;
    if (!SUPPORTED_PROFILE_SET.has(v.profileId)) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: `Envelope profile '${String(v.profileId)}' is not supported`,
      };
    }
    if (v.stateVersion > CHIP8_SAVE_STATE_VERSION) {
      return {
        ok: false,
        code: "future_state_version",
        reason: `save stateVersion ${v.stateVersion} exceeds supported ${CHIP8_SAVE_STATE_VERSION}`,
      };
    }

    if (hasHost()) {
      const vmSnap = v.payload?.vmSnapshot;
      if (typeof vmSnap !== "string" || !vmSnap.trim()) {
        return {
          ok: false,
          code: "invalid_payload",
          reason: "save envelope payload.vmSnapshot must be a non-empty JSON string",
        };
      }
      const snapDoc = parseJsonObject(vmSnap);
      if (!snapDoc) {
        return {
          ok: false,
          code: "invalid_snapshot_json",
          reason: "payload.vmSnapshot is not valid JSON",
        };
      }
      if (snapDoc.v_ver !== 1 && snapDoc.v_ver !== 2 && snapDoc.v_ver !== 3) {
        return {
          ok: false,
          code: "unsupported_snapshot_version",
          reason: `Snapshot v_ver '${String(snapDoc.v_ver)}' is not supported (expected 1, 2, or 3)`,
        };
      }
      const rawSnapProfile = snapDoc.v_ver >= 2 ? (snapDoc.cart_profile ?? "chip8") : "chip8";
      const snapProfile = rawSnapProfile === "" ? "chip8" : rawSnapProfile;
      const snapSpec = getProfileSpec(snapProfile);
      if (!snapSpec) {
        return {
          ok: false,
          code: "unsupported_profile",
          reason: `Snapshot profile '${String(rawSnapProfile)}' is not supported`,
        };
      }
      if ((loaded || lockedProfile) && snapProfile !== activeProfileId) {
        return {
          ok: false,
          code: "profile_mismatch",
          reason: `Snapshot profile '${snapProfile}' does not match active profile '${activeProfileId}'`,
        };
      }
      if (snapProfile !== v.profileId) {
        return {
          ok: false,
          code: "profile_mismatch",
          reason: `Snapshot profile '${snapProfile}' does not match envelope profile '${v.profileId}'`,
        };
      }
      if (snapDoc.v_ver === 3) {
        const v3Check = validateV3SnapshotFields(snapDoc, snapProfile);
        if (!v3Check.ok) {
          return v3Check;
        }
      }
      let decodedCartRom = null;
      if (
        snapDoc.v_ver >= 2 &&
        snapDoc.cart_rom !== undefined &&
        snapDoc.cart_rom !== null &&
        snapDoc.cart_rom !== ""
      ) {
        const romCheck = decodeRomHex(snapDoc.cart_rom, snapSpec.maxRomBytes);
        if (!romCheck.ok) {
          return romCheck;
        }
        decodedCartRom = romCheck.bytes;
      }
      host.restore(vmSnap);
      const rec = refreshRecords();
      if (rec && typeof rec.error === "string" && SNAPSHOT_REFUSAL_ERRORS.has(rec.error)) {
        lastErrorCode = rec.error;
        return {
          ok: false,
          code: rec.error,
          reason: `VM refused snapshot (${rec.error})`,
        };
      }
      const nextLoaded = Boolean(rec?.has_cart ?? false);
      loaded = nextLoaded;
      paused = !rec?.running;
      if (nextLoaded) {
        activeProfileId = snapProfile;
        cartId = v.cartId;
        cartDigest = v.sha256;
        if (decodedCartRom) {
          pinnedRom = decodedCartRom;
        }
      } else {
        activeProfileId = lockedProfile ?? CHIP8_PROFILE_ID;
        cartId = "";
        cartDigest = "";
        pinnedRom = null;
      }
      frameDirty = true;
      lastErrorCode = rec?.error || null;
      return { ok: true, records: rec };
    }

    // Mode 2: binary WASM state restore with atomic rollback
    const stateBase64 = v.payload?.stateBase64;
    const stateSha256 = v.payload?.stateSha256;
    if (typeof stateBase64 !== "string" || !stateBase64) {
      return {
        ok: false,
        code: "invalid_payload",
        reason: "save envelope payload.stateBase64 must be a non-empty base64 string",
      };
    }
    if (typeof stateSha256 !== "string" || !/^[0-9a-f]{64}$/.test(stateSha256)) {
      return {
        ok: false,
        code: "invalid_payload",
        reason: "save envelope payload.stateSha256 must be a 64-char lowercase hex digest",
      };
    }
    if (v.payload?.profileId !== undefined && v.payload.profileId !== v.profileId) {
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Payload profile '${String(v.payload.profileId)}' does not match envelope profile '${v.profileId}'`,
      };
    }
    const decoded = decodeBase64(stateBase64);
    if (!decoded) {
      return {
        ok: false,
        code: "invalid_state_base64",
        reason: "payload.stateBase64 is not canonical base64",
      };
    }
    const actualSha = sha256Hex(decoded);
    if (actualSha !== stateSha256) {
      return {
        ok: false,
        code: "state_digest_mismatch",
        reason: "decoded state bytes do not match payload.stateSha256",
      };
    }

    const ex = wasmCore.exports;
    const expectedLen = ex.chip8_get_state_len() >>> 0;
    if (decoded.length !== expectedLen) {
      return {
        ok: false,
        code: "invalid_state",
        reason: `state length ${decoded.length} does not match expected ${expectedLen}`,
      };
    }

    // Atomic backup before loading into WASM linear memory
    const backupLen = ex.chip8_save_state() >>> 0;
    const statePtr = ex.chip8_get_state_ptr() >>> 0;
    const stateView = sliceWasmBytes(wasmCore, statePtr, expectedLen);
    if (!stateView || backupLen !== expectedLen) {
      return {
        ok: false,
        code: "abi_bounds_error",
        reason: "Unable to map WASM state buffer",
      };
    }
    const backup = new Uint8Array(stateView);

    stateView.set(decoded);
    const rc = ex.chip8_load_state(decoded.length);
    if (rc < 0) {
      // Atomic rollback
      stateView.set(backup);
      ex.chip8_load_state(backup.length);
      const code = CORE_ERROR_CODES[-rc] ?? "invalid_state";
      return {
        ok: false,
        code,
        reason: `chip8_core.wasm refused state restore (${code})`,
      };
    }

    const restoredProf = CODE_TO_PROFILE[ex.chip8_get_profile() >>> 0] ?? null;
    if (!restoredProf || restoredProf !== v.profileId) {
      // Atomic rollback on profile mismatch inside binary state
      stateView.set(backup);
      ex.chip8_load_state(backup.length);
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Binary state profile '${String(restoredProf)}' does not match envelope profile '${v.profileId}'`,
      };
    }

    activeProfileId = restoredProf;
    loaded = true;
    paused = typeof v.payload?.paused === "boolean" ? v.payload.paused : true;
    wasmTickrate = clampTickrate(v.payload?.tickrate ?? (ex.chip8_get_tickrate() >>> 0));
    cartId = v.cartId;
    cartDigest = v.sha256;
    frameCount = ex.chip8_get_frame_count() >>> 0;
    const romPtr = ex.chip8_get_rom_ptr() >>> 0;
    const romLenFromHeader =
      decoded[40] | (decoded[41] << 8) | (decoded[42] << 16) | (decoded[43] << 24);
    const romSlice =
      romLenFromHeader > 0 ? sliceWasmBytes(wasmCore, romPtr, romLenFromHeader >>> 0) : null;
    pinnedRom = romSlice ? new Uint8Array(romSlice) : pinnedRom;
    frameDirty = true;
    const rec = readWasmRecords();
    lastErrorCode = rec?.error || null;
    return { ok: true, records: rec };
  }

  function getDiagnostics() {
    const desc = currentDescriptor();
    const rec = cachedRecords;
    const rawErr = lastErrorCode ?? (rec?.error ? String(rec.error) : null);
    const safeErr = rawErr ? rawErr.slice(0, 64) : null;
    const memBytes =
      typeof rec?.mem_size === "number" ? rec.mem_size : desc.limits.maxMemoryBytes;
    return {
      runtimeId: desc.runtimeId,
      systemId: desc.systemId,
      profileId: activeProfileId,
      guestHash: cartDigest || null,
      executionTier: tier,
      frameCount,
      loadMs: Number(loadMs.toFixed(3)),
      memBytes,
      cycles: typeof rec?.cycles === "number" ? rec.cycles : 0,
      pc: typeof rec?.pc === "number" ? rec.pc : 0x200,
      timers: typeof rec?.dt === "number" ? rec.dt : 0,
      halted: Boolean(rec?.halted),
      frameDirty,
      paused,
      loaded,
      stepMode: desc.capabilities.stepMode,
      instructionStep: true,
      lastErrorCode: safeErr,
    };
  }

  function decodeHexByteAt(hexStr, byteIdx) {
    const charIdx = byteIdx * 2;
    if (charIdx + 2 > hexStr.length) return 0;
    const val = Number.parseInt(hexStr.slice(charIdx, charIdx + 2), 16);
    return Number.isNaN(val) ? 0 : val & 0xff;
  }

  function getDebugState() {
    const rec = cachedRecords ?? (hasHost() || hasWasm() ? refreshRecords() : null);
    if (!loaded || !rec) {
      return {
        pc: 0x200,
        sp: 0,
        registers: {},
        flags: {},
        cycleCount: 0,
        frameCount,
        memorySize: 0,
        vramSize: 0,
        regions: [],
      };
    }
    const registers = {};
    if (Array.isArray(rec.v)) {
      for (let i = 0; i < rec.v.length && i < 16; i += 1) {
        registers[`V${i.toString(16).toUpperCase()}`] = Number(rec.v[i]) & 0xff;
      }
    }
    registers.I = typeof rec.i === "number" ? rec.i >>> 0 : 0;
    registers.DT = typeof rec.dt === "number" ? rec.dt & 0xff : 0;
    registers.ST = typeof rec.st === "number" ? rec.st & 0xff : 0;
    registers.planes = typeof rec.planes === "number" ? rec.planes : 1;
    registers.pitch = typeof rec.pitch === "number" ? rec.pitch : 64;
    const desc = currentDescriptor();
    const memSize =
      typeof rec.mem_size === "number" && rec.mem_size > 0
        ? rec.mem_size
        : desc.limits.maxMemoryBytes;
    const spec = getProfileSpec(activeProfileId);
    const fbW = typeof rec.fb_w === "number" ? rec.fb_w : spec?.width ?? 64;
    const fbH = typeof rec.fb_h === "number" ? rec.fb_h : spec?.height ?? 32;
    return {
      pc: typeof rec.pc === "number" ? rec.pc >>> 0 : 0x200,
      sp: typeof rec.sp === "number" ? rec.sp >>> 0 : 0,
      registers,
      flags: {
        halted: Boolean(rec.halted),
        hires: Boolean(rec.hires),
        paused,
        profile: activeProfileId,
      },
      cycleCount: typeof rec.cycles === "number" ? rec.cycles : 0,
      frameCount,
      memorySize: memSize,
      vramSize: fbW * fbH,
      regions: [
        { name: "font", offset: 0x0000, size: Math.min(0x0200, memSize) },
        { name: "program_ram", offset: 0x0200, size: Math.max(0, memSize - 0x0200) },
      ],
    };
  }

  function readMemory(offset, length) {
    if (!loaded || (!hasHost() && !hasWasm())) return new Uint8Array(0);
    if (!Number.isFinite(offset) || !Number.isFinite(length)) {
      return new Uint8Array(0);
    }
    const start = Math.trunc(offset);
    const len = Math.trunc(length);
    if (start < 0 || len <= 0) {
      return new Uint8Array(0);
    }

    if (hasWasm()) {
      const ex = wasmCore.exports;
      const ramLen = ex.chip8_get_ram_len() >>> 0;
      if (start >= ramLen) return new Uint8Array(0);
      const end = Math.min(ramLen, start + len);
      const ramPtr = ex.chip8_get_ram_ptr() >>> 0;
      const view = sliceWasmBytes(wasmCore, ramPtr + start, end - start);
      return view ? new Uint8Array(view) : new Uint8Array(0);
    }

    const desc = currentDescriptor();
    const rec = cachedRecords ?? refreshRecords();
    const memSize =
      typeof rec?.mem_size === "number" && rec.mem_size > 0
        ? rec.mem_size
        : desc.limits.maxMemoryBytes;
    if (memSize <= 0 || start >= memSize) {
      return new Uint8Array(0);
    }
    const end = Math.min(memSize, start + len);
    const out = new Uint8Array(end - start);
    try {
      const snapDoc = parseJsonObject(host.snapshot());
      const memHex = typeof snapDoc?.mem === "string" ? snapDoc.mem : "";
      const decodedBytes = Math.floor(memHex.length / 2);
      const copyEnd = Math.min(end, decodedBytes);
      for (let addr = start; addr < copyEnd; addr += 1) {
        out[addr - start] = decodeHexByteAt(memHex, addr);
      }
      // Trailing bytes beyond decodedBytes remain zero-padded up to memSize.
      return out;
    } catch {
      return new Uint8Array(0);
    }
  }

  function getVramSnapshot() {
    const spec = getProfileSpec(activeProfileId);
    const rec = cachedRecords;
    const width = typeof rec?.fb_w === "number" ? rec.fb_w : spec?.width ?? 64;
    const height = typeof rec?.fb_h === "number" ? rec.fb_h : spec?.height ?? 32;
    if (!loaded || (!hasHost() && !hasWasm())) {
      return { width, height, pixels: new Uint8Array(0) };
    }

    if (hasWasm()) {
      const ex = wasmCore.exports;
      const w = ex.chip8_get_fb_w() >>> 0;
      const h = ex.chip8_get_fb_h() >>> 0;
      const ptr = ex.chip8_get_vram_ptr() >>> 0;
      const len = ex.chip8_get_vram_len() >>> 0;
      const view = sliceWasmBytes(wasmCore, ptr, len);
      return {
        width: w,
        height: h,
        pixels: view ? new Uint8Array(view) : new Uint8Array(0),
      };
    }

    try {
      const snapDoc = parseJsonObject(host.snapshot());
      const fbHex = typeof snapDoc?.fb === "string" ? snapDoc.fb : "";
      const fb2Hex =
        activeProfileId === "xochip" && typeof snapDoc?.fb2 === "string" ? snapDoc.fb2 : "";
      const totalPixels = width * height;
      const pixels = new Uint8Array(totalPixels);
      for (let i = 0; i < totalPixels; i += 1) {
        const byteIdx = i >> 3;
        const bitShift = 7 - (i & 7);
        const p0 = (decodeHexByteAt(fbHex, byteIdx) >> bitShift) & 1;
        const p1 = fb2Hex ? (decodeHexByteAt(fb2Hex, byteIdx) >> bitShift) & 1 : 0;
        pixels[i] = p0 | (p1 << 1);
      }
      return { width, height, pixels };
    } catch {
      return { width, height, pixels: new Uint8Array(0) };
    }
  }

  function getAudioPcm() {
    if (!loaded || !wasmCore) return null;
    const ex = wasmCore.exports;
    if (
      typeof ex.chip8_get_audio_len !== "function" ||
      typeof ex.chip8_get_audio_ptr !== "function" ||
      typeof ex.chip8_get_audio_sample_rate !== "function"
    ) {
      return null;
    }
    const len = ex.chip8_get_audio_len() >>> 0;
    if (len === 0) return null;
    const ptr = ex.chip8_get_audio_ptr() >>> 0;
    const sampleRate = ex.chip8_get_audio_sample_rate() >>> 0;
    const byteLen = len * 4;
    const memBuf = wasmCore.memory.buffer;
    if (ptr + byteLen > memBuf.byteLength || (ptr & 1) !== 0) return null;
    return {
      sampleRate,
      channels: 2,
      samples: new Int16Array(memBuf, ptr, len * 2).slice(),
    };
  }

  function writeMemory(offset, value) {
    if (!loaded || (!hasHost() && !hasWasm())) {
      return { ok: false, code: "not_loaded", reason: "No cartridge inserted" };
    }
    if (!hasWasm()) {
      return { ok: false, code: "read_only", reason: "Host-backed CHIP-8 memory is read-only" };
    }
    if (!Number.isInteger(offset) || !Number.isInteger(value) || value < 0 || value > 0xff) {
      return { ok: false, code: "invalid_argument", reason: "Address and byte value (0..255) must be integers" };
    }
    const ex = wasmCore.exports;
    const ramLen = ex.chip8_get_ram_len() >>> 0;
    if (offset < 0 || offset >= ramLen) {
      return { ok: false, code: "out_of_bounds", reason: `Address 0x${offset.toString(16)} out of RAM bounds (0..0x${(ramLen - 1).toString(16)})` };
    }
    const ramPtr = ex.chip8_get_ram_ptr() >>> 0;
    const view = sliceWasmBytes(wasmCore, ramPtr + offset, 1);
    if (!view) {
      return { ok: false, code: "abi_bounds_error", reason: "Unable to map WASM RAM byte" };
    }
    view[0] = value & 0xff;
    return { ok: true, address: offset, value: value & 0xff };
  }

  return Object.freeze({
    describe: currentDescriptor,
    validate,
    load,
    runFrame,
    stepFrame,
    step,
    tickTimer,
    setInput,
    keyDown,
    keyUp,
    sendText,
    getFrame,
    getAudioPcm,
    pause,
    resume,
    resetSameRom,
    eject,
    snapshot,
    restore,
    getDiagnostics,
    getRecords: () => cachedRecords,
    getDebugState,
    readMemory,
    writeMemory,
    getVramSnapshot,
  });
}

export function createAdapter(options, extraOpts) {
  const extra =
    extraOpts !== undefined && extraOpts !== null && typeof extraOpts === "object" && !Array.isArray(extraOpts)
      ? extraOpts
      : null;
  if (options === undefined || options === null || typeof options !== "object" || Array.isArray(options)) {
    if (extra) return createAdapter(extra);
    return createChip8Adapter();
  }
  const isDirectDescriptor =
    !("descriptor" in options) &&
    !("systemDescriptor" in options) &&
    !("host" in options) &&
    !("coreWasmBytes" in options) &&
    !("coreWasmModule" in options) &&
    !("executionTier" in options) &&
    ("limits" in options ||
      "capabilities" in options ||
      "license" in options ||
      "cabinetRoute" in options ||
      "displayName" in options);
  if (isDirectDescriptor) {
    const checked = assertDescriptorForSystem(options, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
    const prof =
      extra?.profileId !== undefined
        ? extra.profileId
        : SUPPORTED_PROFILE_SET.has(checked.profileId)
          ? checked.profileId
          : checked.systemId;
    const merged = { descriptor: checked, profileId: prof };
    if (extra?.host !== undefined) merged.host = extra.host;
    if (extra?.coreWasmModule !== undefined) merged.coreWasmModule = extra.coreWasmModule;
    if (extra?.coreWasmBytes !== undefined) merged.coreWasmBytes = extra.coreWasmBytes;
    if (extra?.executionTier !== undefined) merged.executionTier = extra.executionTier;
    return createChip8Adapter(merged);
  }

  const rawHost = extra?.host !== undefined ? extra.host : options.host;
  const rawCoreWasmModule =
    extra?.coreWasmModule !== undefined ? extra.coreWasmModule : options.coreWasmModule;
  const rawCoreWasmBytes = extra?.coreWasmBytes !== undefined ? extra.coreWasmBytes : options.coreWasmBytes;
  const rawTier = extra?.executionTier !== undefined ? extra.executionTier : options.executionTier;
  const rawSystemDescriptor = options.systemDescriptor;
  const rawDescriptor = options.descriptor;
  const rawProfileId = extra?.profileId !== undefined ? extra.profileId : options.profileId;
  const rawSystemId = options.systemId;

  if (rawSystemId !== undefined && !SUPPORTED_PROFILE_SET.has(rawSystemId)) {
    throw new Error(
      `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for CHIP-8 adapter`,
    );
  }
  let checkedDesc;
  const chosenDesc =
    rawSystemDescriptor !== undefined ? rawSystemDescriptor : rawDescriptor;
  if (rawSystemDescriptor !== undefined && rawDescriptor !== undefined) {
    assertDescriptorForSystem(rawDescriptor, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
  }
  if (chosenDesc !== undefined) {
    checkedDesc = assertDescriptorForSystem(chosenDesc, CHIP8_SUPPORTED_PROFILES, "CHIP-8");
    if (rawSystemId !== undefined && checkedDesc.systemId !== rawSystemId) {
      throw new Error(
        `Unsupported systemId '${formatSafeSystemIdLabel(rawSystemId)}' for CHIP-8 adapter`,
      );
    }
  }
  const rawStartPaused = extra?.startPaused !== undefined ? extra.startPaused : options.startPaused;
  const normalized = {};
  if (rawHost !== undefined) normalized.host = rawHost;
  if (rawCoreWasmModule !== undefined) normalized.coreWasmModule = rawCoreWasmModule;
  if (rawCoreWasmBytes !== undefined) normalized.coreWasmBytes = rawCoreWasmBytes;
  if (rawTier !== undefined) normalized.executionTier = rawTier;
  if (checkedDesc !== undefined) normalized.descriptor = checkedDesc;
  if (rawStartPaused !== undefined) normalized.startPaused = rawStartPaused;
  if (rawProfileId !== undefined) {
    normalized.profileId = rawProfileId;
  } else if (rawSystemId !== undefined) {
    normalized.profileId = rawSystemId;
  } else if (checkedDesc !== undefined && SUPPORTED_PROFILE_SET.has(checkedDesc.profileId)) {
    normalized.profileId = checkedDesc.profileId;
  }
  return createChip8Adapter(normalized);
}
