// Clean-room bounded NES (Homebrew) system adapter (Contract #3, Epic #31813, #31719).
//
// Wraps the clean-room MIT Zig 0.16.0 wasm32-freestanding NES core
// (fixtures/nes/core/nes_core.wasm):
// - Strictly import-free WASM validated pre-compile via raw binary section parser
// - Strict iNES 1.0 / NES 2.0 header parser & mapper allowlist {0, 1, 2, 3, 4, 7, 11, 66}
// - Real Ricoh 2A03 (MOS 6502 without decimal mode) CPU, 2C02 PPU (256x240 RGBA8888),
//   standard 8-button controller shift register ($4016/$4017), 8 KiB battery SRAM ($6000-$7FFF)
// - Ricoh 2A03 5-channel APU (Pulse 1/2, Triangle, Noise, DMC) 44.1 kHz stereo PCM (capabilities.audio = "pcm")
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshot/restore with identity isolation
// - Low-cardinality privacy-safe diagnostics passing validateDiagnostics()

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const NES_WIDTH = 256;
export const NES_HEIGHT = 240;
export const NES_FB_BYTES = NES_WIDTH * NES_HEIGHT * 4; // 245,760 RGBA8888
export const NES_WRAM_BYTES = 2048;
export const NES_SRAM_BYTES = 8192;
export const NES_BUS_BYTES = 0x10000;
export const NES_MIN_ROM_BYTES = 16 + 16384;
export const NES_MAX_ROM_BYTES = 1024 * 1024; // 1 MiB
export const NES_MAX_WASM_BYTES = 4 * 1024 * 1024; // 4 MiB max WASM binary size
export const NES_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB (64 WASM pages; matches nes.toml & build.sh)
export const NES_DEFAULT_FUEL_PER_FRAME = 60_000;
export const NES_MAX_FUEL_PER_FRAME = 1_000_000; // matches nes_core.zig MAX_FUEL_PER_FRAME
const WASM_PAGE_BYTES = 65536;
const BUDGET_MS = 1000 / 60;

export const NES_SUPPORTED_MAPPERS = Object.freeze([0, 1, 2, 3, 4, 7, 11, 66]);
const SUPPORTED_MAPPER_SET = new Set(NES_SUPPORTED_MAPPERS);

export const NES_BUTTON = Object.freeze({
  A: 0x01,
  B: 0x02,
  SELECT: 0x04,
  START: 0x08,
  UP: 0x10,
  DOWN: 0x20,
  LEFT: 0x40,
  RIGHT: 0x80,
});

const KEY_TO_BUTTON = Object.freeze(
  Object.assign(Object.create(null), {
    z: NES_BUTTON.A,
    Z: NES_BUTTON.A,
    " ": NES_BUTTON.A,
    x: NES_BUTTON.B,
    X: NES_BUTTON.B,
    Shift: NES_BUTTON.SELECT,
    Enter: NES_BUTTON.START,
    ArrowUp: NES_BUTTON.UP,
    ArrowDown: NES_BUTTON.DOWN,
    ArrowLeft: NES_BUTTON.LEFT,
    ArrowRight: NES_BUTTON.RIGHT,
  })
);

const CORE_ERROR_CODES = Object.freeze(
  Object.assign(Object.create(null), {
    0: null,
    1: "invalid_magic",
    2: "truncated_rom",
    3: "rom_too_large",
    4: "unsupported_trainer",
    5: "unsupported_flags",
    6: "unsupported_mapper",
    7: "nes2_unsupported_size",
    8: "illegal_opcode",
    9: "fuel_exhausted",
    10: "not_loaded",
    11: "invalid_state",
    12: "invalid_arg",
  })
);

// Canonical W3C WASM non-custom section order (DataCount=12 precedes Code=10).
const WASM_SECTION_ORDER = Object.freeze(
  Object.assign(Object.create(null), {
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
  })
);

const REQUIRED_CORE_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "nes_get_rom_ptr",
  "nes_get_rom_cap",
  "nes_get_fb_ptr",
  "nes_get_fb_len",
  "nes_get_sram_ptr",
  "nes_get_sram_len",
  "nes_get_state_ptr",
  "nes_get_state_len",
  "nes_load_rom",
  "nes_reset",
  "nes_step_instruction",
  "nes_run_frame",
  "nes_set_input",
  "nes_save_state",
  "nes_load_state",
  "nes_get_pc",
  "nes_get_a",
  "nes_get_x",
  "nes_get_y",
  "nes_get_sp",
  "nes_get_p",
  "nes_get_cycles",
  "nes_get_frame_count",
  "nes_get_halted",
  "nes_get_frame_dirty",
  "nes_get_last_error",
  "nes_get_fuel_used",
  "nes_get_mapper",
  "nes_get_has_battery",
  "nes_get_is_nes2",
  "nes_get_scanline",
  "nes_eject",
]);

// Canonical RFC 4648 Base64 (no whitespace, required '=' padding, zero unused trailing bits).
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

export const NES_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "nes",
  profileId: "ntsc-nrom-homebrew",
  displayName: "NES (Homebrew)",
  runtimeId: "nes-6502-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Nintendo Entertainment System (NES)",
    tier: "homebrew-subset",
    guestFormat: "iNES 1.0 / NES 2.0 homebrew ROM (.nes)",
    scope:
      "Clean-room Zig WASM 2A03/2C02 core (256x240 RGBA8888, mappers 0/1/2/3/4/7/11/66 incl. MMC1, MMC3 + scanline IRQ, AxROM, Color Dreams, GxROM; no trainer; 2A03 5-channel APU 44.1 kHz stereo PCM). Runs supported NES homebrew ROMs only; not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/nes.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/nes.mjs",
  status: "experimental",
  extensions: [".nes"],
  limits: {
    maxRomBytes: NES_MAX_ROM_BYTES,
    maxMemoryBytes: NES_MAX_MEMORY_BYTES,
    maxFuelPerFrame: NES_DEFAULT_FUEL_PER_FRAME,
    targetHz: 60,
    width: NES_WIDTH,
    height: NES_HEIGHT,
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
    upstreamUrl: "https://github.com/lukexor/tetanes/tree/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
    revision: "a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
    vendorUrl: "https://github.com/developing-today-vendored/tetanes/tree/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc",
    licenseUrl: "https://github.com/lukexor/tetanes/blob/a76eb4a155ba96ebcc9ea5cd83b73bcce42825bc/LICENSE-APACHE",
    noticesPath: "pkgs/id-explorer/platforms/notices/nes.json",
  },
  cabinetRoute: "/try/system/nes/",
});

const NativeUint8Array = Uint8Array;
const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const GET_TA_TAG = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, Symbol.toStringTag).get;
const GET_TA_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "buffer").get;
const GET_TA_BYTE_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteOffset").get;
const GET_TA_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteLength").get;
const U8_SET = TYPED_ARRAY_PROTO.set;
const GET_AB_BYTE_LENGTH = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength").get;
const GET_AB_DETACHED = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "detached")?.get ?? null;
const SAB_PROTO = typeof SharedArrayBuffer === "function" ? SharedArrayBuffer.prototype : null;
const GET_SAB_BYTE_LENGTH =
  SAB_PROTO ? Object.getOwnPropertyDescriptor(SAB_PROTO, "byteLength")?.get ?? null : null;
const UTF8_FATAL_DECODER = new TextDecoder("utf-8", { fatal: true });

function safeFormatMetaValue(val) {
  return typeof val === "string" ? val : `<${val === null ? "null" : typeof val}>`;
}

// Proxy-proof, Symbol.species-free, Symbol.iterator-free byte snapshotting.
// Uses captured %TypedArray% / ArrayBuffer internal-slot getters so hostile
// Proxies, custom getters, and detached buffers fail closed without traps.
function snapshotBytes(input, maxCopyBytes) {
  if (input === null || typeof input !== "object") {
    return { ok: false };
  }
  let tag;
  try {
    tag = GET_TA_TAG.call(input);
  } catch {
    tag = undefined;
  }
  if (tag === "Uint8Array") {
    try {
      const buf = GET_TA_BUFFER.call(input);
      let bufLen;
      let isArrayBuffer = false;
      try {
        bufLen = GET_AB_BYTE_LENGTH.call(buf);
        isArrayBuffer = true;
      } catch {
        isArrayBuffer = false;
      }
      if (isArrayBuffer) {
        if (GET_AB_DETACHED && GET_AB_DETACHED.call(buf)) {
          return { ok: false, detached: true };
        }
      } else if (GET_SAB_BYTE_LENGTH) {
        bufLen = GET_SAB_BYTE_LENGTH.call(buf);
      } else {
        return { ok: false };
      }
      const off = GET_TA_BYTE_OFFSET.call(input);
      const len = GET_TA_BYTE_LENGTH.call(input);
      if (off + len > bufLen) {
        return { ok: false, detached: true };
      }
      if (len > maxCopyBytes) {
        return { ok: true, tooLarge: true, byteLength: len };
      }
      const out = new NativeUint8Array(len);
      if (len > 0) {
        U8_SET.call(out, new NativeUint8Array(buf, off, len));
      }
      return { ok: true, bytes: out };
    } catch {
      return { ok: false };
    }
  }
  try {
    const len = GET_AB_BYTE_LENGTH.call(input);
    if (GET_AB_DETACHED && GET_AB_DETACHED.call(input)) {
      return { ok: false, detached: true };
    }
    if (len > maxCopyBytes) {
      return { ok: true, tooLarge: true, byteLength: len };
    }
    const out = new NativeUint8Array(len);
    if (len > 0) {
      U8_SET.call(out, new NativeUint8Array(input));
    }
    return { ok: true, bytes: out };
  } catch {
    return { ok: false };
  }
}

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

function isCanonicalBase64(b64) {
  if (typeof b64 !== "string" || (b64.length & 3) !== 0) return false;
  if (b64.length === 0) return true;
  if (NativeBufferFrom && NativeBufferToString) {
    return NativeBufferToString.call(NativeBufferFrom(b64, "base64"), "base64") === b64;
  }
  return STRICT_BASE64_RE.test(b64);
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
  if (!alreadyValidated && !STRICT_BASE64_RE.test(b64)) {
    throw new Error("non-canonical base64");
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function readLebU32(bytes, state, end) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i += 1) {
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

function validateClonedNesCoreWasm(bytes, maxMemoryBytes) {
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
    return { ok: false, code: "invalid_wasm_header", reason: "invalid WASM magic or version" };
  }

  const maxPages = Math.floor(maxMemoryBytes / WASM_PAGE_BYTES);
  const state = { pos: 8 };
  const seenSections = new Set();
  let lastSectionRank = 0;
  let sawMemorySection = false;
  let declaredMinPages = 0;
  let declaredMaxPages = 0;

  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
    if (secId > 12) {
      return { ok: false, code: "invalid_section_id", reason: `invalid WASM section id: ${secId}` };
    }
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = state.pos + sizeRes.value;
    if (secEnd > bytes.length) {
      return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    }

    if (secId === 0) {
      // Custom section (permitted anywhere, must contain a valid UTF-8 name within section bounds).
      const nameLenRes = readLebU32(bytes, state, secEnd);
      if (!nameLenRes.ok || state.pos + nameLenRes.value > secEnd) {
        return {
          ok: false,
          code: "malformed_section",
          reason: "WASM custom section name is truncated or exceeds section bounds",
        };
      }
      const nameStart = state.pos;
      const nameEnd = nameStart + nameLenRes.value;
      try {
        UTF8_FATAL_DECODER.decode(bytes.subarray(nameStart, nameEnd));
      } catch {
        return {
          ok: false,
          code: "malformed_section",
          reason: "invalid UTF-8 in custom section name",
        };
      }
      state.pos = secEnd;
      continue;
    }

    if (seenSections.has(secId)) {
      return {
        ok: false,
        code: secId === 5 ? "duplicate_memory_section" : "duplicate_section",
        reason: `WASM binary contains duplicate section id ${secId}`,
      };
    }
    const rank = WASM_SECTION_ORDER[secId];
    if (rank < lastSectionRank) {
      return {
        ok: false,
        code: "out_of_order_section",
        reason: `WASM section id ${secId} appears out of canonical W3C order`,
      };
    }
    seenSections.add(secId);
    lastSectionRank = rank;

    if (secId === 2) {
      // Import section: core must be strictly import-free.
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > 0) {
        return {
          ok: false,
          code: "disallowed_import",
          reason: `NES WASM core must be import-free (found ${countRes.value} import(s))`,
        };
      }
      if (state.pos !== secEnd) {
        return {
          ok: false,
          code: "malformed_section",
          reason: "WASM Import section contains trailing bytes",
        };
      }
    } else if (secId === 8) {
      return {
        ok: false,
        code: "disallowed_start_section",
        reason: "NES WASM core must not contain a Start section",
      };
    } else if (secId === 5) {
      sawMemorySection = true;
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > 1) {
        return {
          ok: false,
          code: "multiple_memories",
          reason: `NES WASM core allows at most 1 memory (found ${countRes.value})`,
        };
      }
      if (countRes.value === 1) {
        if (state.pos >= secEnd) {
          return { ok: false, code: "truncated_section", reason: "truncated memory limits flags" };
        }
        const flags = bytes[state.pos++];
        if ((flags & ~0x01) !== 0) {
          return {
            ok: false,
            code: "invalid_memory_flags",
            reason: `unsupported WASM memory limits flags: ${flags}`,
          };
        }
        const minRes = readLebU32(bytes, state, secEnd);
        if (!minRes.ok) return minRes;
        declaredMinPages = minRes.value;
        if (declaredMinPages > maxPages) {
          return {
            ok: false,
            code: "memory_too_large",
            reason: `memory min (${declaredMinPages} pages) exceeds cap (${maxPages} pages)`,
          };
        }
        if ((flags & 0x01) === 0) {
          return {
            ok: false,
            code: "unbounded_memory",
            reason: "NES WASM core must declare a bounded maximum memory",
          };
        }
        const maxRes = readLebU32(bytes, state, secEnd);
        if (!maxRes.ok) return maxRes;
        declaredMaxPages = maxRes.value;
        if (declaredMaxPages < declaredMinPages) {
          return {
            ok: false,
            code: "invalid_memory_bounds",
            reason: `memory max (${declaredMaxPages}) < min (${declaredMinPages})`,
          };
        }
        if (declaredMaxPages > maxPages) {
          return {
            ok: false,
            code: "memory_too_large",
            reason: `memory max (${declaredMaxPages} pages) exceeds cap (${maxPages} pages)`,
          };
        }
      }
      if (state.pos !== secEnd) {
        return {
          ok: false,
          code: "malformed_section",
          reason: "WASM Memory section contains trailing bytes",
        };
      }
    } else {
      state.pos = secEnd;
    }
  }

  if (!sawMemorySection || declaredMaxPages === 0) {
    return {
      ok: false,
      code: "missing_memory_section",
      reason: "NES WASM core must declare a bounded Memory section with 1 non-zero memory",
    };
  }

  return {
    ok: true,
    sizeBytes: bytes.length,
    minPages: declaredMinPages,
    maxPages: declaredMaxPages,
  };
}

/**
 * Pure-JS W3C WASM binary section validator for the NES core module.
 * Enforces strictly import-free execution, no start section, bounded memory
 * within maxMemoryBytes, no duplicate memory sections, strict UTF-8 custom
 * section names, and structural integrity.
 * @param {unknown} input
 * @param {{ maxMemoryBytes?: number }} [opts]
 */
export function validateNesCoreWasm(input, opts = {}) {
  const snap = snapshotBytes(input, NES_MAX_WASM_BYTES);
  if (!snap.ok) {
    return { ok: false, code: "invalid_input", reason: "WASM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (snap.tooLarge) {
    return {
      ok: false,
      code: "wasm_too_large",
      reason: `WASM binary size ${snap.byteLength} exceeds limit ${NES_MAX_WASM_BYTES}`,
    };
  }
  let rawMaxMem;
  if (opts !== null && typeof opts === "object") {
    try {
      rawMaxMem = opts.maxMemoryBytes;
    } catch {
      return { ok: false, code: "invalid_input", reason: "failed reading WASM validator options" };
    }
  }
  const maxMemoryBytes =
    Number.isInteger(rawMaxMem) && rawMaxMem > 0
      ? Math.min(rawMaxMem, NES_MAX_MEMORY_BYTES)
      : NES_MAX_MEMORY_BYTES;

  return validateClonedNesCoreWasm(snap.bytes, maxMemoryBytes);
}

function validateClonedNesRom(bytes, maxRomBytes, profileId) {
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (bytes.length >= 4 && (bytes[0] !== 0x4e || bytes[1] !== 0x45 || bytes[2] !== 0x53 || bytes[3] !== 0x1a)) {
    return { ok: false, code: "invalid_magic", reason: "ROM missing iNES 'NES\\x1a' magic header" };
  }
  if (bytes.length < NES_MIN_ROM_BYTES) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `ROM size ${bytes.length} shorter than minimum ${NES_MIN_ROM_BYTES} bytes`,
    };
  }

  const flags6 = bytes[6];
  const flags7 = bytes[7];
  const isNes2 = (flags7 & 0x0c) === 0x08;

  if ((flags6 & 0x04) !== 0) {
    return {
      ok: false,
      code: "unsupported_trainer",
      reason: "512-byte iNES trainer section is not supported",
    };
  }
  if ((flags6 & 0x08) !== 0) {
    return {
      ok: false,
      code: "unsupported_flags",
      reason: "4-screen mirroring flag (flags6 & 0x08) is not supported",
    };
  }
  if ((flags7 & 0x03) !== 0) {
    return {
      ok: false,
      code: "unsupported_flags",
      reason: "VS Unisystem / PlayChoice-10 / extended console types are not supported",
    };
  }

  let mapper = (flags6 >> 4) | (flags7 & 0xf0);
  if (isNes2) {
    mapper |= (bytes[8] & 0x0f) << 8;
  }
  if (!SUPPORTED_MAPPER_SET.has(mapper)) {
    return {
      ok: false,
      code: "unsupported_mapper",
      reason: `mapper ${mapper} is not in allowlist [${NES_SUPPORTED_MAPPERS.join(", ")}]`,
    };
  }

  let prgBytes = 0;
  let chrBytes = 0;
  if (isNes2) {
    const prgMsb = bytes[9] & 0x0f;
    if (prgMsb === 0x0f) {
      const exp = (bytes[4] >> 2) & 0x3f;
      const mult = (bytes[4] & 0x03) * 2 + 1;
      if (exp > 19) {
        return {
          ok: false,
          code: "nes2_unsupported_size",
          reason: `NES 2.0 PRG exponent ${exp} exceeds safe limit`,
        };
      }
      prgBytes = (2 ** exp) * mult;
    } else {
      prgBytes = ((prgMsb << 8) | bytes[4]) * 16384;
    }

    const chrMsb = (bytes[9] >> 4) & 0x0f;
    if (chrMsb === 0x0f) {
      const exp = (bytes[5] >> 2) & 0x3f;
      const mult = (bytes[5] & 0x03) * 2 + 1;
      if (exp > 19) {
        return {
          ok: false,
          code: "nes2_unsupported_size",
          reason: `NES 2.0 CHR exponent ${exp} exceeds safe limit`,
        };
      }
      chrBytes = (2 ** exp) * mult;
    } else {
      chrBytes = ((chrMsb << 8) | bytes[5]) * 8192;
    }
  } else {
    prgBytes = bytes[4] * 16384;
    chrBytes = bytes[5] * 8192;
  }

  if (prgBytes === 0) {
    return { ok: false, code: "truncated_rom", reason: "ROM declares 0 bytes of PRG-ROM" };
  }
  if (prgBytes > maxRomBytes || chrBytes > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `declared PRG/CHR (${prgBytes}/${chrBytes}) exceeds limit ${maxRomBytes}`,
    };
  }
  if (prgBytes < 16384 || (prgBytes % 16384) !== 0) {
    return {
      ok: false,
      code: "nes2_unsupported_size",
      reason: `PRG-ROM size (${prgBytes}) must be a positive multiple of 16384 bytes`,
    };
  }
  if (chrBytes !== 0 && (chrBytes % 8192) !== 0) {
    return {
      ok: false,
      code: "nes2_unsupported_size",
      reason: `CHR-ROM size (${chrBytes}) must be 0 or a multiple of 8192 bytes`,
    };
  }
  if (16 + prgBytes + chrBytes > bytes.length) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `expected at least ${16 + prgBytes + chrBytes} bytes, got ${bytes.length}`,
    };
  }

  return {
    ok: true,
    profileId,
    sizeBytes: bytes.length,
    digest: sha256Hex(bytes),
    format: isNes2 ? "nes2" : "ines1",
    mapper,
    prgBytes,
    chrBytes,
    mirroring: (flags6 & 0x01) !== 0 ? "vertical" : "horizontal",
    hasBattery: (flags6 & 0x02) !== 0,
  };
}

/**
 * Strict iNES 1.0 / NES 2.0 ROM validator.
 * Rejects invalid magic, trainer flag, VS/PlayChoice flags, NES 2.0 overflow sizes,
 * unsupported mappers (outside allowlist {0, 1, 2, 3, 4, 7, 11, 66}), truncated files, and oversized ROMs.
 * @param {unknown} input
 * @param {{ maxRomBytes?: number, profileId?: string }} [opts]
 */
export function validateNesRom(input, opts = {}) {
  const snap = snapshotBytes(input, NES_MAX_ROM_BYTES);
  if (!snap.ok) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  let rawMaxRom;
  let rawProfileId;
  if (opts !== null && typeof opts === "object") {
    try {
      rawMaxRom = opts.maxRomBytes;
      rawProfileId = opts.profileId;
    } catch {
      return { ok: false, code: "invalid_input", reason: "failed reading ROM validator options" };
    }
  }
  const maxRomBytes =
    Number.isInteger(rawMaxRom) && rawMaxRom > 0
      ? Math.min(rawMaxRom, NES_MAX_ROM_BYTES)
      : NES_MAX_ROM_BYTES;
  const trimmedProfileId = typeof rawProfileId === "string" ? rawProfileId.trim() : "";
  const profileId = trimmedProfileId || NES_SYSTEM_DESCRIPTOR.profileId;

  if (snap.tooLarge) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${snap.byteLength} exceeds limit ${maxRomBytes}`,
    };
  }
  return validateClonedNesRom(snap.bytes, maxRomBytes, profileId);
}

function buildDescriptor(overrides = {}) {
  let rawMaxFuel;
  let rawMaxRom;
  let rawMaxMem;
  if (overrides !== null && typeof overrides === "object") {
    try {
      rawMaxFuel = overrides.maxFuelPerFrame;
    } catch {
      rawMaxFuel = undefined;
    }
    try {
      rawMaxRom = overrides.maxRomBytes;
    } catch {
      rawMaxRom = undefined;
    }
    try {
      rawMaxMem = overrides.maxMemoryBytes;
    } catch {
      rawMaxMem = undefined;
    }
  }
  const maxFuelPerFrame =
    Number.isInteger(rawMaxFuel) && rawMaxFuel > 0
      ? Math.min(rawMaxFuel, NES_MAX_FUEL_PER_FRAME)
      : NES_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame;
  const maxRomBytes =
    Number.isInteger(rawMaxRom) && rawMaxRom > 0
      ? Math.min(rawMaxRom, NES_MAX_ROM_BYTES)
      : NES_SYSTEM_DESCRIPTOR.limits.maxRomBytes;
  const maxMemoryBytes =
    Number.isInteger(rawMaxMem) && rawMaxMem >= WASM_PAGE_BYTES
      ? Math.min(rawMaxMem, NES_MAX_MEMORY_BYTES)
      : NES_SYSTEM_DESCRIPTOR.limits.maxMemoryBytes;
  const desc = {
    ...NES_SYSTEM_DESCRIPTOR,
    limits: {
      ...NES_SYSTEM_DESCRIPTOR.limits,
      maxRomBytes,
      maxMemoryBytes,
      maxFuelPerFrame,
    },
  };
  const checked = validateSystemDescriptor(desc);
  if (!checked.ok) {
    throw new Error(`Invalid NES descriptor: ${checked.errors.join("; ")}`);
  }
  return checked.value;
}

/**
 * Create a bounded NES (Homebrew) Contract #3 adapter backed by the real
 * Zig 0.16.0 import-free WASM core.
 * @param {{ wasmBytes?: Uint8Array | ArrayBuffer, maxFuelPerFrame?: number, maxRomBytes?: number, maxMemoryBytes?: number }} [options]
 */
export function createNesAdapter(options = {}) {
  const { descriptor: resolvedDesc, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "nes",
    "NES",
    NES_SYSTEM_DESCRIPTOR,
  );
  let rawMaxFuel;
  let rawMaxRom;
  let rawMaxMem;
  let constructorWasmBytes = null;
  let constructorWasmError = null;

  if (!isDirectDescriptor && options !== null && typeof options === "object" && !Array.isArray(options)) {
    try {
      rawMaxFuel = options.maxFuelPerFrame;
    } catch {
      rawMaxFuel = undefined;
    }
    try {
      rawMaxRom = options.maxRomBytes;
    } catch {
      rawMaxRom = undefined;
    }
    try {
      rawMaxMem = options.maxMemoryBytes;
    } catch {
      rawMaxMem = undefined;
    }
    let rawWasmBytes;
    let wasmReadFailed = false;
    try {
      rawWasmBytes =
        options.coreWasmModule !== undefined
          ? options.coreWasmModule
          : options.coreWasmBytes !== undefined
            ? options.coreWasmBytes
            : options.wasmBytes;
    } catch {
      wasmReadFailed = true;
    }
    if (wasmReadFailed) {
      constructorWasmError = {
        ok: false,
        code: "invalid_input",
        reason: "failed reading constructor wasmBytes option",
      };
    } else if (rawWasmBytes !== undefined && rawWasmBytes !== null) {
      if (rawWasmBytes instanceof WebAssembly.Module) {
        constructorWasmBytes = rawWasmBytes;
      } else {
        const snap = snapshotBytes(rawWasmBytes, NES_MAX_WASM_BYTES);
        if (!snap.ok) {
          constructorWasmError = {
            ok: false,
            code: "invalid_input",
            reason: "WASM bytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
          };
        } else if (snap.tooLarge) {
          constructorWasmError = {
            ok: false,
            code: "wasm_too_large",
            reason: `WASM binary size ${snap.byteLength} exceeds limit ${NES_MAX_WASM_BYTES}`,
          };
        } else {
          constructorWasmBytes = snap.bytes;
        }
      }
    }
  }

  const descriptor =
    resolvedDesc !== NES_SYSTEM_DESCRIPTOR &&
    rawMaxFuel === undefined &&
    rawMaxRom === undefined &&
    rawMaxMem === undefined
      ? resolvedDesc
      : buildDescriptor({
          maxFuelPerFrame: rawMaxFuel ?? resolvedDesc.limits.maxFuelPerFrame,
          maxRomBytes: rawMaxRom ?? resolvedDesc.limits.maxRomBytes,
          maxMemoryBytes: rawMaxMem ?? resolvedDesc.limits.maxMemoryBytes,
        });
  let pinnedWasmBytes = constructorWasmBytes;
  let pinnedWasmError = constructorWasmError;

  let core = null;
  let coreInitError = null;
  let pinnedRomBytes = null;
  let loadedCartId = null;
  let loadedSha256 = null;
  let romInfo = null;
  let loaded = false;
  let paused = false;
  let pad1 = 0;
  let pad2 = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let frameDirty = false;
  let lastErrorCode = null;
  const rgbaOut = new NativeUint8Array(NES_FB_BYTES);

  // Pure core validation, compilation, export verification, and ABI/memory bounds check.
  // Never mutates outer adapter state so failed replacement loads remain atomic.
  function instantiateCore(wasmBytes, preError) {
    if (preError) {
      return preError;
    }
    if (!wasmBytes) {
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "NES core WASM bytes not provided (pass { wasmBytes, coreWasmBytes, or coreWasmModule } to createNesAdapter or load)",
      };
    }
    const isPrecomp = wasmBytes instanceof WebAssembly.Module;
    if (!isPrecomp) {
      const validation = validateClonedNesCoreWasm(wasmBytes, descriptor.limits.maxMemoryBytes);
      if (!validation.ok) {
        return validation;
      }
    }
    let mod;
    let instance;
    try {
      mod = isPrecomp ? wasmBytes : new WebAssembly.Module(wasmBytes);
      const imports = WebAssembly.Module.imports(mod);
      if (imports.length > 0) {
        return {
          ok: false,
          code: "disallowed_import",
          reason: `NES WASM core declares ${imports.length} runtime import(s)`,
        };
      }
      instance = new WebAssembly.Instance(mod, {});
    } catch (err) {
      return {
        ok: false,
        code: "wasm_instantiate_failed",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    const ex = instance.exports;
    if (!(ex.memory instanceof WebAssembly.Memory)) {
      return { ok: false, code: "missing_export", reason: "NES WASM core missing memory export" };
    }
    for (const fnName of REQUIRED_CORE_EXPORTS) {
      if (typeof ex[fnName] !== "function") {
        return {
          ok: false,
          code: "missing_export",
          reason: `NES WASM core missing export '${fnName}'`,
        };
      }
    }
    let abiVer;
    let romPtr;
    let romCap;
    let fbPtr;
    let fbLen;
    let sramPtr;
    let sramLen;
    let statePtr;
    let stateLen;
    try {
      abiVer = ex.plaza_abi_version() >>> 0;
      romPtr = ex.nes_get_rom_ptr() >>> 0;
      romCap = ex.nes_get_rom_cap() >>> 0;
      fbPtr = ex.nes_get_fb_ptr() >>> 0;
      fbLen = ex.nes_get_fb_len() >>> 0;
      sramPtr = ex.nes_get_sram_ptr() >>> 0;
      sramLen = ex.nes_get_sram_len() >>> 0;
      statePtr = ex.nes_get_state_ptr() >>> 0;
      stateLen = ex.nes_get_state_len() >>> 0;
    } catch (err) {
      return {
        ok: false,
        code: "wasm_abi_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    if (abiVer !== 1) {
      return {
        ok: false,
        code: "abi_version_mismatch",
        reason: `expected plaza_abi_version 1, got ${abiVer}`,
      };
    }
    if (fbLen !== NES_FB_BYTES) {
      return {
        ok: false,
        code: "fb_size_mismatch",
        reason: `expected framebuffer ${NES_FB_BYTES} bytes, got ${fbLen}`,
      };
    }
    if (sramLen !== NES_SRAM_BYTES) {
      return {
        ok: false,
        code: "sram_size_mismatch",
        reason: `expected SRAM ${NES_SRAM_BYTES} bytes, got ${sramLen}`,
      };
    }
    if (stateLen < 128 + 2048 + NES_SRAM_BYTES) {
      return {
        ok: false,
        code: "state_size_mismatch",
        reason: `NES WASM core state buffer (${stateLen}) is unexpectedly small`,
      };
    }
    let memLen;
    try {
      memLen = ex.memory.buffer.byteLength;
    } catch (err) {
      return {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    if (memLen > descriptor.limits.maxMemoryBytes) {
      return {
        ok: false,
        code: "memory_too_large",
        reason: `linear memory ${memLen} exceeds cap ${descriptor.limits.maxMemoryBytes}`,
      };
    }
    const ranges = [
      ["rom", romPtr, romCap],
      ["fb", fbPtr, fbLen],
      ["sram", sramPtr, sramLen],
      ["state", statePtr, stateLen],
    ];
    for (const [label, ptr, len] of ranges) {
      if (len === 0 || ptr + len > memLen) {
        return {
          ok: false,
          code: "wasm_memory_bounds_error",
          reason: `NES WASM core ${label} buffer [${ptr}, ${ptr + len}) exceeds linear memory (${memLen})`,
        };
      }
    }
    return { ok: true, core: { instance, exports: ex, memory: ex.memory } };
  }

  function mapErrCode(num) {
    const n = num >>> 0;
    return Object.hasOwn(CORE_ERROR_CODES, n) ? CORE_ERROR_CODES[n] : `core_error_${n}`;
  }

  function readFramebufferFromCore(targetCore, dest) {
    if (!targetCore) {
      return { ok: false, code: "not_loaded", reason: "NES WASM core not instantiated" };
    }
    try {
      const ptr = targetCore.exports.nes_get_fb_ptr() >>> 0;
      const len = targetCore.exports.nes_get_fb_len() >>> 0;
      const mem = new NativeUint8Array(targetCore.memory.buffer);
      if (len !== NES_FB_BYTES || ptr + len > mem.length) {
        return {
          ok: false,
          code: "wasm_memory_bounds_error",
          reason: `NES WASM core framebuffer [${ptr}, ${ptr + len}) out of bounds (expected ${NES_FB_BYTES}, mem ${mem.length})`,
        };
      }
      U8_SET.call(dest, mem.subarray(ptr, ptr + len));
      return { ok: true };
    } catch (err) {
      return {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
  }

  function loadIntoCore(targetCore, bytes, { preserveSram = false, restoreOnFail = false } = {}) {
    const ex = targetCore.exports;
    let romCap;
    let romPtr;
    let sramPtr;
    let sramLen;
    try {
      romCap = ex.nes_get_rom_cap() >>> 0;
      romPtr = ex.nes_get_rom_ptr() >>> 0;
      sramPtr = ex.nes_get_sram_ptr() >>> 0;
      sramLen = ex.nes_get_sram_len() >>> 0;
    } catch (err) {
      return {
        ok: false,
        code: "wasm_abi_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    if (bytes.length > romCap) {
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${bytes.length} exceeds core capacity ${romCap}`,
      };
    }
    let memLen;
    try {
      memLen = targetCore.memory.buffer.byteLength;
    } catch (err) {
      return {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    if (
      sramLen !== NES_SRAM_BYTES ||
      romPtr + romCap > memLen ||
      sramPtr + sramLen > memLen
    ) {
      return {
        ok: false,
        code: "wasm_memory_bounds_error",
        reason: "NES WASM core buffer range exceeds linear memory",
      };
    }

    let savedSram = null;
    if (preserveSram && loaded) {
      try {
        savedSram = new NativeUint8Array(NES_SRAM_BYTES);
        U8_SET.call(savedSram, new NativeUint8Array(targetCore.memory.buffer, sramPtr, sramLen));
      } catch (err) {
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
        };
      }
    }

    let errNum;
    try {
      U8_SET.call(new NativeUint8Array(targetCore.memory.buffer), bytes, romPtr);
      errNum = ex.nes_load_rom(bytes.length) >>> 0;
    } catch (err) {
      if (restoreOnFail && loaded && pinnedRomBytes) {
        try {
          const curMem = new NativeUint8Array(targetCore.memory.buffer);
          if (romPtr + pinnedRomBytes.length <= curMem.length) {
            U8_SET.call(curMem, pinnedRomBytes, romPtr);
          }
        } catch {
          // ignore restore failure on hostile core
        }
      }
      return {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    if (errNum !== 0) {
      if (restoreOnFail && loaded && pinnedRomBytes) {
        try {
          const curMem = new NativeUint8Array(targetCore.memory.buffer);
          if (romPtr + pinnedRomBytes.length <= curMem.length) {
            U8_SET.call(curMem, pinnedRomBytes, romPtr);
          }
        } catch {
          // ignore restore failure on hostile core
        }
      }
      const code = mapErrCode(errNum) ?? "invalid_rom";
      return { ok: false, code, reason: `core rejected ROM: ${code}` };
    }
    if (savedSram) {
      try {
        const curMem = new NativeUint8Array(targetCore.memory.buffer);
        if (sramPtr + savedSram.length > curMem.length) {
          return {
            ok: false,
            code: "wasm_memory_bounds_error",
            reason: "NES WASM core SRAM buffer exceeds linear memory after ROM load",
          };
        }
        U8_SET.call(curMem, savedSram, sramPtr);
      } catch (err) {
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
        };
      }
    }
    try {
      ex.nes_set_input(0, 0);
    } catch (err) {
      return {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
    }
    return { ok: true };
  }

  function applyInputMaskFromObject(input) {
    let nextPad1 = pad1;
    let nextPad2 = pad2;
    try {
      const rawPad1 = input.gamepad1;
      if (typeof rawPad1 === "number") {
        if (Number.isFinite(rawPad1)) {
          nextPad1 = rawPad1 & 0xff;
        }
      } else {
        const rawButtons = input.buttons;
        if (typeof rawButtons === "number") {
          if (Number.isFinite(rawButtons)) {
            nextPad1 = rawButtons & 0xff;
          }
        } else {
          const names = [
            ["a", NES_BUTTON.A],
            ["b", NES_BUTTON.B],
            ["select", NES_BUTTON.SELECT],
            ["start", NES_BUTTON.START],
            ["up", NES_BUTTON.UP],
            ["down", NES_BUTTON.DOWN],
            ["left", NES_BUTTON.LEFT],
            ["right", NES_BUTTON.RIGHT],
          ];
          let touched = false;
          let acc = nextPad1;
          for (const [key, bit] of names) {
            const val = input[key];
            if (typeof val === "boolean") {
              touched = true;
              acc = val ? acc | bit : acc & ~bit;
            }
          }
          if (touched) nextPad1 = acc;
        }
      }
      const rawPad2 = input.gamepad2;
      if (typeof rawPad2 === "number" && Number.isFinite(rawPad2)) {
        nextPad2 = rawPad2 & 0xff;
      }
    } catch {
      return;
    }
    pad1 = nextPad1;
    pad2 = nextPad2;
    if (core) {
      try {
        core.exports.nes_set_input(pad1, pad2);
      } catch {
        lastErrorCode = "wasm_runtime_error";
      }
    }
  }

  return Object.freeze({
    describe: () => descriptor,
    validate(bytes, meta) {
      // Snapshot caller ROM bytes FIRST before touching any meta properties.
      const romSnap = snapshotBytes(bytes, descriptor.limits.maxRomBytes);
      let rawProfileId;
      let rawExpectedSha;
      if (meta !== null && typeof meta === "object") {
        try {
          rawProfileId = meta.profileId;
          rawExpectedSha = meta.expectedSha256;
        } catch {
          return { ok: false, code: "invalid_input", reason: "failed reading validate metadata" };
        }
      }
      if (rawProfileId !== undefined && rawProfileId !== descriptor.profileId) {
        return {
          ok: false,
          code: "profile_mismatch",
          reason: `NES adapter profile '${descriptor.profileId}' does not match '${safeFormatMetaValue(rawProfileId)}'`,
        };
      }
      if (!romSnap.ok) {
        return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
      }
      if (romSnap.tooLarge) {
        return {
          ok: false,
          code: "rom_too_large",
          reason: `ROM size ${romSnap.byteLength} exceeds limit ${descriptor.limits.maxRomBytes}`,
        };
      }
      const res = validateClonedNesRom(
        romSnap.bytes,
        descriptor.limits.maxRomBytes,
        descriptor.profileId
      );
      if (!res.ok) return res;
      if (rawExpectedSha !== undefined) {
        if (
          typeof rawExpectedSha !== "string" ||
          rawExpectedSha.toLowerCase() !== res.digest
        ) {
          return {
            ok: false,
            code: "digest_mismatch",
            reason: `ROM sha256 '${res.digest}' does not match expected '${safeFormatMetaValue(rawExpectedSha)}'`,
          };
        }
      }
      return res;
    },
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const t0 = performance.now();
      // Snapshot caller ROM bytes FIRST before reading ANY property on meta (eliminates TOCTOU).
      const romSnap = snapshotBytes(bytes, descriptor.limits.maxRomBytes);

      let rawProfileId;
      let rawExpectedSha;
      let rawCartId;
      let rawWasmBytes;
      let metaWasmSnap = null;
      if (meta !== null && typeof meta === "object") {
        try {
          rawProfileId = meta.profileId;
          rawExpectedSha = meta.expectedSha256;
          rawCartId = meta.cartId;
          rawWasmBytes =
            meta.coreWasmModule !== undefined
              ? meta.coreWasmModule
              : meta.coreWasmBytes !== undefined
                ? meta.coreWasmBytes
                : meta.wasmBytes;
        } catch {
          const err = { ok: false, code: "invalid_input", reason: "failed reading load metadata" };
          if (!loaded) lastErrorCode = err.code;
          return err;
        }
        if (rawWasmBytes !== undefined && rawWasmBytes !== null) {
          metaWasmSnap =
            rawWasmBytes instanceof WebAssembly.Module
              ? { ok: true, tooLarge: false, bytes: rawWasmBytes }
              : snapshotBytes(rawWasmBytes, NES_MAX_WASM_BYTES);
        }
      }

      if (rawProfileId !== undefined && rawProfileId !== descriptor.profileId) {
        const err = {
          ok: false,
          code: "profile_mismatch",
          reason: `NES adapter profile '${descriptor.profileId}' does not match '${safeFormatMetaValue(rawProfileId)}'`,
        };
        if (!loaded) lastErrorCode = err.code;
        return err;
      }
      if (!romSnap.ok) {
        const err = {
          ok: false,
          code: "invalid_input",
          reason: "ROM bytes must be Uint8Array or ArrayBuffer",
        };
        if (!loaded) lastErrorCode = err.code;
        return err;
      }
      if (romSnap.tooLarge) {
        const err = {
          ok: false,
          code: "rom_too_large",
          reason: `ROM size ${romSnap.byteLength} exceeds limit ${descriptor.limits.maxRomBytes}`,
        };
        if (!loaded) lastErrorCode = err.code;
        return err;
      }

      const cloned = romSnap.bytes;
      const validation = validateClonedNesRom(
        cloned,
        descriptor.limits.maxRomBytes,
        descriptor.profileId
      );
      if (!validation.ok) {
        if (!loaded) lastErrorCode = validation.code;
        return validation;
      }
      if (rawExpectedSha !== undefined) {
        if (
          typeof rawExpectedSha !== "string" ||
          rawExpectedSha.toLowerCase() !== validation.digest
        ) {
          const err = {
            ok: false,
            code: "digest_mismatch",
            reason: `ROM sha256 '${validation.digest}' does not match expected '${safeFormatMetaValue(rawExpectedSha)}'`,
          };
          if (!loaded) lastErrorCode = err.code;
          return err;
        }
      }

      const trimmedCartId = typeof rawCartId === "string" ? rawCartId.trim() : "";
      const nextCartId = trimmedCartId || `${descriptor.systemId}/custom`;

      const hasMetaWasm = metaWasmSnap !== null;
      let targetCore = core;
      let nextPinnedWasm = pinnedWasmBytes;
      let replacingCore = false;

      if (hasMetaWasm) {
        if (!metaWasmSnap.ok) {
          const err = {
            ok: false,
            code: "invalid_input",
            reason: "WASM bytes must be Uint8Array or ArrayBuffer",
          };
          if (!loaded) lastErrorCode = err.code;
          if (!core) coreInitError = err;
          return err;
        }
        if (metaWasmSnap.tooLarge) {
          const err = {
            ok: false,
            code: "wasm_too_large",
            reason: `WASM binary size ${metaWasmSnap.byteLength} exceeds limit ${NES_MAX_WASM_BYTES}`,
          };
          if (!loaded) lastErrorCode = err.code;
          if (!core) coreInitError = err;
          return err;
        }
        const candidateRes = instantiateCore(metaWasmSnap.bytes, null);
        if (!candidateRes.ok) {
          if (!loaded) lastErrorCode = candidateRes.code;
          if (!core) coreInitError = candidateRes;
          return candidateRes;
        }
        targetCore = candidateRes.core;
        nextPinnedWasm = metaWasmSnap.bytes;
        replacingCore = true;
      } else if (!targetCore) {
        const candidateRes = instantiateCore(pinnedWasmBytes, pinnedWasmError);
        if (!candidateRes.ok) {
          coreInitError = candidateRes;
          if (!loaded) lastErrorCode = candidateRes.code;
          return candidateRes;
        }
        targetCore = candidateRes.core;
        replacingCore = true;
      }

      const loadRes = loadIntoCore(targetCore, cloned, {
        preserveSram: false,
        restoreOnFail: !replacingCore,
      });
      if (!loadRes.ok) {
        if (!loaded) lastErrorCode = loadRes.code;
        if (!core) coreInitError = loadRes;
        return loadRes;
      }

      // Stage initial framebuffer into a temp buffer BEFORE ejecting old core or committing state.
      const stagedRgba = new NativeUint8Array(NES_FB_BYTES);
      const fbRes = readFramebufferFromCore(targetCore, stagedRgba);
      if (!fbRes.ok) {
        if (!loaded) lastErrorCode = fbRes.code;
        if (!core) coreInitError = fbRes;
        return fbRes;
      }

      // Atomic commit: core instantiation, ROM load, and initial framebuffer read all succeeded.
      if (replacingCore) {
        if (core && core !== targetCore) {
          try {
            core.exports.nes_eject();
          } catch {
            // ignore cleanup errors from replaced core
          }
        }
        core = targetCore;
        coreInitError = null;
        if (hasMetaWasm) {
          pinnedWasmBytes = nextPinnedWasm;
          pinnedWasmError = null;
        }
      }
      pinnedRomBytes = cloned;
      loadedSha256 = validation.digest;
      loadedCartId = nextCartId;
      romInfo = Object.freeze({
        format: validation.format,
        mapper: validation.mapper,
        prgBytes: validation.prgBytes,
        chrBytes: validation.chrBytes,
        mirroring: validation.mirroring,
        hasBattery: validation.hasBattery,
      });
      loaded = true;
      paused = false;
      pad1 = 0;
      pad2 = 0;
      U8_SET.call(rgbaOut, stagedRgba);
      frameDirty = false;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
      loadMs = performance.now() - t0;
      return {
        ok: true,
        digest: loadedSha256,
        sizeBytes: validation.sizeBytes,
        profileId: descriptor.profileId,
      };
    },
    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      const ex = core.exports;
      if (paused) {
        try {
          return { ok: true, ran: false, frameCount: ex.nes_get_frame_count() >>> 0, frameDirty: false };
        } catch (err) {
          lastErrorCode = "wasm_runtime_error";
          return {
            ok: false,
            ran: false,
            code: "wasm_runtime_error",
            reason: err instanceof Error ? err.message : String(err),
            frameCount: 0,
            frameDirty: false,
          };
        }
      }
      const t0 = performance.now();
      const tGuest0 = performance.now();
      let okFlag;
      let tGuest1;
      let errNum;
      let fc;
      let fuel;
      let isHalted;
      let dirtyFlag;
      try {
        okFlag = ex.nes_run_frame(descriptor.limits.maxFuelPerFrame) >>> 0;
        tGuest1 = performance.now();
        errNum = ex.nes_get_last_error() >>> 0;
        fc = ex.nes_get_frame_count() >>> 0;
        fuel = ex.nes_get_fuel_used() >>> 0;
        isHalted = (ex.nes_get_halted() >>> 0) !== 0;
        dirtyFlag = (ex.nes_get_frame_dirty() >>> 0) !== 0;
      } catch (err) {
        const tEnd = performance.now();
        guestMs = tEnd - tGuest0;
        frameMs = tEnd - t0;
        abiMs = 0;
        lastErrorCode = "wasm_runtime_error";
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
          frameCount: 0,
          fuelUsed: 0,
          halted: true,
          frameDirty: false,
        };
      }
      const fbRes = readFramebufferFromCore(core, rgbaOut);
      if (!fbRes.ok) {
        const tEnd = performance.now();
        guestMs = tGuest1 - tGuest0;
        frameMs = tEnd - t0;
        abiMs = Math.max(0, frameMs - guestMs);
        lastErrorCode = fbRes.code;
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: fbRes.code,
          reason: fbRes.reason,
          frameCount: fc,
          fuelUsed: fuel,
          halted: isHalted,
          frameDirty: false,
        };
      }
      const code = mapErrCode(errNum);
      frameDirty = dirtyFlag;
      const tEnd = performance.now();
      guestMs = tGuest1 - tGuest0;
      frameMs = tEnd - t0;
      abiMs = Math.max(0, frameMs - guestMs);
      if (okFlag === 0) {
        lastErrorCode = code ?? "halted";
        if (lastErrorCode === "fuel_exhausted" || frameMs > BUDGET_MS) {
          budgetMisses += 1;
        }
        return {
          ok: false,
          ran: false,
          code: lastErrorCode,
          frameCount: fc,
          fuelUsed: fuel,
          halted: isHalted,
          frameDirty,
        };
      }
      lastErrorCode = null;
      if (frameMs > BUDGET_MS) {
        budgetMisses += 1;
      }
      return {
        ok: true,
        ran: true,
        frameCount: fc,
        fuelUsed: fuel,
        frameDirty,
        guestMs,
        abiMs,
        frameMs,
      };
    },
    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      const ex = core.exports;
      const t0 = performance.now();
      let cycles;
      let t1;
      let errNum;
      let pcVal;
      let totalCyc = 0;
      let fc;
      let isHalted;
      let dirtyFlag = false;
      try {
        cycles = ex.nes_step_instruction() >>> 0;
        t1 = performance.now();
        errNum = ex.nes_get_last_error() >>> 0;
        pcVal = ex.nes_get_pc() >>> 0;
        fc = ex.nes_get_frame_count() >>> 0;
        isHalted = (ex.nes_get_halted() >>> 0) !== 0;
        if (cycles !== 0) {
          totalCyc = ex.nes_get_cycles() >>> 0;
          dirtyFlag = (ex.nes_get_frame_dirty() >>> 0) !== 0;
        }
      } catch (err) {
        const tErr = performance.now();
        guestMs = tErr - t0;
        frameMs = guestMs;
        abiMs = 0;
        lastErrorCode = "wasm_runtime_error";
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
          cycles: 0,
          pc: 0,
          frameCount: 0,
          halted: true,
          frameDirty: false,
        };
      }
      guestMs = t1 - t0;
      frameMs = guestMs;
      abiMs = 0;
      const code = mapErrCode(errNum);
      if (cycles === 0) {
        lastErrorCode = code ?? "halted";
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: lastErrorCode,
          cycles: 0,
          pc: pcVal,
          frameCount: fc,
          halted: isHalted,
          frameDirty,
        };
      }
      const fbRes = readFramebufferFromCore(core, rgbaOut);
      if (!fbRes.ok) {
        lastErrorCode = fbRes.code;
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: fbRes.code,
          reason: fbRes.reason,
          cycles: 0,
          pc: pcVal,
          frameCount: fc,
          halted: isHalted,
          frameDirty: false,
        };
      }
      frameDirty = dirtyFlag;
      lastErrorCode = null;
      return {
        ok: true,
        ran: true,
        cycles,
        pc: pcVal,
        totalCycles: totalCyc,
        frameCount: fc,
        halted: isHalted,
        frameDirty,
      };
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      try {
        return { ok: true, frameCount: core.exports.nes_get_frame_count() >>> 0 };
      } catch (err) {
        lastErrorCode = "wasm_runtime_error";
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
          frameCount: 0,
        };
      }
    },
    setInput(input = {}) {
      if (!input || typeof input !== "object") return;
      applyInputMaskFromObject(input);
    },
    keyDown(key) {
      if (typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) return false;
      const mask = KEY_TO_BUTTON[key];
      pad1 |= mask;
      if (core) {
        try {
          core.exports.nes_set_input(pad1, pad2);
        } catch {
          lastErrorCode = "wasm_runtime_error";
        }
      }
      return true;
    },
    keyUp(key) {
      if (typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) return false;
      const mask = KEY_TO_BUTTON[key];
      pad1 &= ~mask;
      if (core) {
        try {
          core.exports.nes_set_input(pad1, pad2);
        } catch {
          lastErrorCode = "wasm_runtime_error";
        }
      }
      return true;
    },
    sendText() {
      return { ok: false, reason: "nes does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return {
          width: NES_WIDTH,
          height: NES_HEIGHT,
          rgba: new NativeUint8Array(NES_FB_BYTES),
          dirty: false,
        };
      }
      const copy = new NativeUint8Array(NES_FB_BYTES);
      U8_SET.call(copy, rgbaOut);
      return { width: NES_WIDTH, height: NES_HEIGHT, rgba: copy, dirty: frameDirty };
    },
    pause() {
      paused = true;
    },
    resume() {
      paused = false;
    },
    resetSameRom(opts = {}) {
      if (!pinnedRomBytes || !loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      let rawPreserveSram;
      if (opts !== null && typeof opts === "object") {
        try {
          rawPreserveSram = opts.preserveSram;
        } catch {
          return { ok: false, code: "invalid_input", reason: "failed reading resetSameRom options" };
        }
      }
      const preserveSram = rawPreserveSram !== undefined ? Boolean(rawPreserveSram) : true;
      const res = loadIntoCore(core, pinnedRomBytes, { preserveSram, restoreOnFail: true });
      if (!res.ok) {
        lastErrorCode = res.code;
        return res;
      }
      const stagedRgba = new NativeUint8Array(NES_FB_BYTES);
      const fbRes = readFramebufferFromCore(core, stagedRgba);
      if (!fbRes.ok) {
        lastErrorCode = fbRes.code;
        return fbRes;
      }
      paused = false;
      pad1 = 0;
      pad2 = 0;
      U8_SET.call(rgbaOut, stagedRgba);
      frameDirty = false;
      lastErrorCode = null;
      return { ok: true, digest: loadedSha256, sizeBytes: pinnedRomBytes.length };
    },
    eject() {
      if (core) {
        try {
          core.exports.nes_eject();
        } catch {
          // ignore cleanup errors from custom core
        }
      }
      core = null;
      coreInitError = null;
      pinnedRomBytes = null;
      pinnedWasmBytes = constructorWasmBytes;
      pinnedWasmError = constructorWasmError;
      loadedCartId = null;
      loadedSha256 = null;
      romInfo = null;
      rgbaOut.fill(0);
      pad1 = 0;
      pad2 = 0;
      frameDirty = false;
      paused = false;
      loaded = false;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const ex = core.exports;
      let stateLen;
      let statePtr;
      let sramPtr;
      let sramLen;
      let frameCount;
      let mem;
      try {
        stateLen = ex.nes_save_state() >>> 0;
        if (stateLen === 0) {
          const code = mapErrCode(ex.nes_get_last_error() >>> 0) ?? "snapshot_failed";
          return { ok: false, code, reason: `core save state failed: ${code}` };
        }
        statePtr = ex.nes_get_state_ptr() >>> 0;
        sramPtr = ex.nes_get_sram_ptr() >>> 0;
        sramLen = ex.nes_get_sram_len() >>> 0;
        frameCount = ex.nes_get_frame_count() >>> 0;
        mem = new NativeUint8Array(core.memory.buffer);
      } catch (err) {
        lastErrorCode = "wasm_runtime_error";
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
        };
      }
      if (
        sramLen !== NES_SRAM_BYTES ||
        statePtr + stateLen > mem.length ||
        sramPtr + sramLen > mem.length
      ) {
        lastErrorCode = "wasm_memory_bounds_error";
        return {
          ok: false,
          code: "wasm_memory_bounds_error",
          reason: "NES WASM core state/SRAM buffer out of linear memory bounds",
        };
      }
      const stateBytes = mem.subarray(statePtr, statePtr + stateLen);
      const sramBytes = mem.subarray(sramPtr, sramPtr + sramLen);
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: bytesToBase64(stateBytes),
          sramBase64: bytesToBase64(sramBytes),
          pad1,
          pad2,
          frameCount,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching cartridge before restoring" };
      }
      let check;
      try {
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
        check = validateSaveEnvelope(rawEnvelope, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: loadedSha256,
        });
      } catch {
        lastErrorCode = "invalid_envelope";
        return { ok: false, code: "invalid_envelope", reason: "failed validating save envelope" };
      }
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      // Read exclusively from the sanitized deep-frozen clone (eliminates TOCTOU).
      const safeEnv = check.value;
      if (safeEnv.systemId !== descriptor.systemId) {
        lastErrorCode = "system_mismatch";
        return { ok: false, code: "system_mismatch", reason: "save systemId mismatch" };
      }
      if (safeEnv.profileId !== descriptor.profileId) {
        lastErrorCode = "profile_mismatch";
        return { ok: false, code: "profile_mismatch", reason: "save profileId mismatch" };
      }
      if (safeEnv.sha256 !== loadedSha256) {
        lastErrorCode = "digest_mismatch";
        return { ok: false, code: "digest_mismatch", reason: "save sha256 mismatch" };
      }
      if (safeEnv.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported NES save stateVersion ${safeEnv.stateVersion}`,
        };
      }
      const p = safeEnv.payload;
      if (!p || typeof p.stateBase64 !== "string" || typeof p.sramBase64 !== "string") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload missing state/sram buffers" };
      }
      if (!Number.isInteger(p.frameCount) || p.frameCount < 0 || p.frameCount > 0xffffffff) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload frameCount invalid" };
      }
      if (!Number.isInteger(p.pad1) || p.pad1 < 0 || p.pad1 > 255) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload pad1 must be an integer in 0..255" };
      }
      if (!Number.isInteger(p.pad2) || p.pad2 < 0 || p.pad2 > 255) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload pad2 must be an integer in 0..255" };
      }
      if (typeof p.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "save payload paused must be boolean" };
      }

      const ex = core.exports;
      let expectedStateLen;
      let expectedSramLen;
      try {
        expectedStateLen = ex.nes_get_state_len() >>> 0;
        expectedSramLen = ex.nes_get_sram_len() >>> 0;
      } catch (err) {
        lastErrorCode = "wasm_runtime_error";
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
        };
      }
      if (expectedSramLen !== NES_SRAM_BYTES || expectedStateLen < 128 + 2048 + NES_SRAM_BYTES) {
        lastErrorCode = "state_size_mismatch";
        return {
          ok: false,
          code: "state_size_mismatch",
          reason: "NES WASM core reported invalid state/SRAM dimensions",
        };
      }
      const expectedStateB64Len = Math.ceil(expectedStateLen / 3) * 4;
      const expectedSramB64Len = Math.ceil(expectedSramLen / 3) * 4;

      // O(1) upper bound before regex scan or atob allocation (prevents oversized payload DoS).
      if (p.stateBase64.length > expectedStateB64Len || p.sramBase64.length > expectedSramB64Len) {
        lastErrorCode = "invalid_payload_size";
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: "save state/sram base64 exceeds expected length",
        };
      }
      if (!isCanonicalBase64(p.stateBase64) || !isCanonicalBase64(p.sramBase64)) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt or non-canonical base64 in save payload" };
      }
      if (p.stateBase64.length !== expectedStateB64Len || p.sramBase64.length !== expectedSramB64Len) {
        lastErrorCode = "invalid_payload_size";
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: "save state/sram buffer length mismatch",
        };
      }

      let nextState;
      let nextSram;
      try {
        nextState = base64ToBytes(p.stateBase64, true);
        nextSram = base64ToBytes(p.sramBase64, true);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
      }

      if (nextState.length !== expectedStateLen || nextSram.length !== expectedSramLen) {
        lastErrorCode = "invalid_payload_size";
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: "save state/sram buffer length mismatch",
        };
      }
      if (
        nextState[0] !== 0x4e ||
        nextState[1] !== 0x45 ||
        nextState[2] !== 0x53 ||
        nextState[3] !== 0x53
      ) {
        lastErrorCode = "invalid_state";
        return { ok: false, code: "invalid_state", reason: "invalid NES state buffer magic" };
      }
      // Cross-check decoded sramBase64 against the SRAM slice embedded inside stateBase64.
      const sramOffset = 128 + 2048; // STATE_HEADER_LEN + WRAM_LEN
      for (let i = 0; i < expectedSramLen; i += 1) {
        if (nextSram[i] !== nextState[sramOffset + i]) {
          lastErrorCode = "invalid_state";
          return {
            ok: false,
            code: "invalid_state",
            reason: "save payload sramBase64 disagrees with embedded state SRAM",
          };
        }
      }
      if (nextState[31] !== p.pad1 || nextState[32] !== p.pad2) {
        lastErrorCode = "invalid_state";
        return {
          ok: false,
          code: "invalid_state",
          reason: "save payload pad1/pad2 disagree with embedded state",
        };
      }
      const stateFrameCount =
        (nextState[60] |
          (nextState[61] << 8) |
          (nextState[62] << 16) |
          (nextState[63] << 24)) >>> 0;
      if (stateFrameCount !== p.frameCount) {
        lastErrorCode = "invalid_state";
        return {
          ok: false,
          code: "invalid_state",
          reason: "save payload frameCount disagrees with embedded state",
        };
      }

      // Copy into scratch state_buf and let core validate header/checksum/bounds atomically.
      let errNum;
      let restoredFc;
      let restoredDirty;
      let restoredErrNum;
      let restoredHalted;
      try {
        const statePtr = ex.nes_get_state_ptr() >>> 0;
        const mem = new NativeUint8Array(core.memory.buffer);
        if (statePtr + nextState.length > mem.length) {
          lastErrorCode = "wasm_memory_bounds_error";
          return {
            ok: false,
            code: "wasm_memory_bounds_error",
            reason: "NES WASM core state buffer exceeds linear memory",
          };
        }
        U8_SET.call(mem, nextState, statePtr);
        errNum = ex.nes_load_state(nextState.length) >>> 0;
        if (errNum !== 0) {
          const code = mapErrCode(errNum) ?? "invalid_state";
          lastErrorCode = code;
          return { ok: false, code, reason: `core rejected save state: ${code}` };
        }
        restoredFc = ex.nes_get_frame_count() >>> 0;
        if (restoredFc !== p.frameCount) {
          lastErrorCode = "invalid_state";
          return {
            ok: false,
            code: "invalid_state",
            reason: "restored frameCount disagrees with save payload",
          };
        }
        ex.nes_set_input(p.pad1, p.pad2);
        restoredDirty = (ex.nes_get_frame_dirty() >>> 0) !== 0;
        restoredErrNum = ex.nes_get_last_error() >>> 0;
        restoredHalted = (ex.nes_get_halted() >>> 0) !== 0;
      } catch (err) {
        lastErrorCode = "wasm_runtime_error";
        return {
          ok: false,
          code: "wasm_runtime_error",
          reason: err instanceof Error ? err.message : String(err),
        };
      }
      const stagedRgba = new NativeUint8Array(NES_FB_BYTES);
      const fbRes = readFramebufferFromCore(core, stagedRgba);
      if (!fbRes.ok) {
        lastErrorCode = fbRes.code;
        return fbRes;
      }
      pad1 = p.pad1;
      pad2 = p.pad2;
      paused = p.paused;
      U8_SET.call(rgbaOut, stagedRgba);
      frameDirty = restoredDirty;
      lastErrorCode =
        restoredErrNum !== 0
          ? mapErrCode(restoredErrNum)
          : restoredHalted
            ? "halted"
            : null;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = core ? core.exports : null;
      let fc = 0;
      let fuel = 0;
      let cyc = 0;
      let pcVal = 0;
      let coreHalted = false;
      let memBytes = 0;
      if (core) {
        try {
          memBytes = core.memory.buffer.byteLength;
        } catch {
          memBytes = 0;
        }
      }
      if (loaded && ex) {
        try {
          fc = ex.nes_get_frame_count() >>> 0;
          fuel = ex.nes_get_fuel_used() >>> 0;
          cyc = ex.nes_get_cycles() >>> 0;
          pcVal = ex.nes_get_pc() >>> 0;
          coreHalted = (ex.nes_get_halted() >>> 0) !== 0;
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
        frameCount: fc,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: fuel,
        memBytes,
        cycles: cyc,
        pc: pcVal,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || coreHalted,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode: lastErrorCode ?? (coreInitError ? coreInitError.code : null),
      });
    },
    // Introspection helpers for tests and host UI (never included in getDiagnostics()).
    getSram() {
      if (!loaded || !core) return new NativeUint8Array(NES_SRAM_BYTES);
      try {
        const ptr = core.exports.nes_get_sram_ptr() >>> 0;
        const len = core.exports.nes_get_sram_len() >>> 0;
        const mem = new NativeUint8Array(core.memory.buffer);
        if (len !== NES_SRAM_BYTES || ptr + len > mem.length) {
          return new NativeUint8Array(NES_SRAM_BYTES);
        }
        const out = new NativeUint8Array(NES_SRAM_BYTES);
        U8_SET.call(out, mem.subarray(ptr, ptr + len));
        return out;
      } catch {
        return new NativeUint8Array(NES_SRAM_BYTES);
      }
    },
    getRegisters() {
      if (!loaded || !core) return null;
      const ex = core.exports;
      try {
        return Object.freeze({
          pc: ex.nes_get_pc() >>> 0,
          a: ex.nes_get_a() >>> 0,
          x: ex.nes_get_x() >>> 0,
          y: ex.nes_get_y() >>> 0,
          sp: ex.nes_get_sp() >>> 0,
          p: ex.nes_get_p() >>> 0,
          cycles: ex.nes_get_cycles() >>> 0,
          scanline: ex.nes_get_scanline() >>> 0,
          halted: (ex.nes_get_halted() >>> 0) !== 0,
        });
      } catch {
        return null;
      }
    },
    getRomInfo: () => romInfo,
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
          vramSize: NES_FB_BYTES,
          regions: [],
        };
      }
      const ex = core.exports;
      try {
        const pc = ex.nes_get_pc() >>> 0;
        const sp = ex.nes_get_sp() >>> 0;
        const p = ex.nes_get_p() >>> 0;
        const hasGuestBus = typeof ex.nes_read_byte === "function";
        const memSize = hasGuestBus
          ? NES_BUS_BYTES
          : core.memory && core.memory.buffer && !core.memory.buffer.detached
            ? core.memory.buffer.byteLength
            : 0;
        const regions = hasGuestBus
          ? [
              { name: "wram", offset: 0x0000, size: NES_WRAM_BYTES },
              { name: "sram", offset: 0x6000, size: NES_SRAM_BYTES },
              { name: "prg_rom", offset: 0x8000, size: 0x8000 },
            ]
          : [
              { name: "rom", offset: ex.nes_get_rom_ptr() >>> 0, size: ex.nes_get_rom_cap() >>> 0 },
              { name: "sram", offset: ex.nes_get_sram_ptr() >>> 0, size: ex.nes_get_sram_len() >>> 0 },
              { name: "framebuffer", offset: ex.nes_get_fb_ptr() >>> 0, size: ex.nes_get_fb_len() >>> 0 },
              { name: "state_buf", offset: ex.nes_get_state_ptr() >>> 0, size: ex.nes_get_state_len() >>> 0 },
            ];
        return {
          pc,
          sp,
          registers: {
            A: ex.nes_get_a() >>> 0,
            X: ex.nes_get_x() >>> 0,
            Y: ex.nes_get_y() >>> 0,
            SP: sp,
            P: p,
            scanline: ex.nes_get_scanline() >>> 0,
            mapper: ex.nes_get_mapper() >>> 0,
          },
          flags: {
            N: (p >> 7) & 1,
            V: (p >> 6) & 1,
            B: (p >> 4) & 1,
            D: (p >> 3) & 1,
            I: (p >> 2) & 1,
            Z: (p >> 1) & 1,
            C: p & 1,
            halted: (ex.nes_get_halted() >>> 0) !== 0,
          },
          cycleCount: ex.nes_get_cycles() >>> 0,
          frameCount: ex.nes_get_frame_count() >>> 0,
          memorySize: memSize,
          vramSize: NES_FB_BYTES,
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
          vramSize: NES_FB_BYTES,
          regions: [],
        };
      }
    },
    readMemory(offset, length) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return new NativeUint8Array(0);
      }
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0) {
        return new NativeUint8Array(0);
      }
      const ex = core.exports;
      if (typeof ex.nes_read_byte === "function") {
        if (start >= NES_BUS_BYTES) {
          return new NativeUint8Array(0);
        }
        const end = Math.min(NES_BUS_BYTES, start + len);
        try {
          if (end <= NES_WRAM_BYTES && typeof ex.nes_get_wram_ptr === "function") {
            const wramPtr = ex.nes_get_wram_ptr() >>> 0;
            const wramLen =
              typeof ex.nes_get_wram_len === "function"
                ? ex.nes_get_wram_len() >>> 0
                : NES_WRAM_BYTES;
            if (wramLen >= NES_WRAM_BYTES && wramPtr + end <= core.memory.buffer.byteLength) {
              return new NativeUint8Array(core.memory.buffer).slice(wramPtr + start, wramPtr + end);
            }
          }
          if (start >= 0x6000 && end <= 0x8000 && typeof ex.nes_get_sram_ptr === "function") {
            const sramPtr = ex.nes_get_sram_ptr() >>> 0;
            const sramLen = ex.nes_get_sram_len() >>> 0;
            const relStart = start - 0x6000;
            const relEnd = end - 0x6000;
            if (relEnd <= sramLen && sramPtr + relEnd <= core.memory.buffer.byteLength) {
              return new NativeUint8Array(core.memory.buffer).slice(
                sramPtr + relStart,
                sramPtr + relEnd,
              );
            }
          }
          const out = new NativeUint8Array(end - start);
          for (let i = 0; i < out.length; i++) {
            out[i] = ex.nes_read_byte(start + i) & 0xff;
          }
          return out;
        } catch {
          return new NativeUint8Array(0);
        }
      }
      const totalSize = core.memory.buffer.byteLength;
      if (totalSize <= 0 || start >= totalSize) {
        return new NativeUint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      try {
        return new NativeUint8Array(core.memory.buffer).slice(start, end);
      } catch {
        return new NativeUint8Array(0);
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
      const mem = new NativeUint8Array(core.memory.buffer);
      try {
        if (offset < 0x2000 && typeof ex.nes_get_wram_ptr === "function") {
          const wramPtr = ex.nes_get_wram_ptr() >>> 0;
          const wramLen =
            typeof ex.nes_get_wram_len === "function"
              ? ex.nes_get_wram_len() >>> 0
              : NES_WRAM_BYTES;
          const rel = offset & 0x07ff;
          if (rel < wramLen && wramPtr + rel < mem.length) {
            mem[wramPtr + rel] = byte & 0xff;
            return true;
          }
          return false;
        }
        if (offset >= 0x6000 && offset < 0x8000 && typeof ex.nes_get_sram_ptr === "function") {
          const sramPtr = ex.nes_get_sram_ptr() >>> 0;
          const sramLen = ex.nes_get_sram_len() >>> 0;
          const rel = offset - 0x6000;
          if (rel < sramLen && sramPtr + rel < mem.length) {
            mem[sramPtr + rel] = byte & 0xff;
            return true;
          }
          return false;
        }
        return false;
      } catch {
        return false;
      }
    },
    readMemoryDomain(domain, offset, length) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return new NativeUint8Array(0);
      }
      if (typeof domain !== "string" || !Number.isFinite(offset) || !Number.isFinite(length)) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0) {
        return new NativeUint8Array(0);
      }
      const ex = core.exports;
      const key = domain.toLowerCase();
      try {
        if (key === "wram") {
          if (start >= NES_WRAM_BYTES) return new NativeUint8Array(0);
          const end = Math.min(NES_WRAM_BYTES, start + len);
          if (typeof ex.nes_get_wram_ptr === "function") {
            const wramPtr = ex.nes_get_wram_ptr() >>> 0;
            if (wramPtr + end <= core.memory.buffer.byteLength) {
              return new NativeUint8Array(core.memory.buffer).slice(wramPtr + start, wramPtr + end);
            }
          }
          if (typeof ex.nes_read_byte === "function") {
            const out = new NativeUint8Array(end - start);
            for (let i = 0; i < out.length; i++) {
              out[i] = ex.nes_read_byte(start + i) & 0xff;
            }
            return out;
          }
          return new NativeUint8Array(0);
        }
        if (key === "sram") {
          if (start >= NES_SRAM_BYTES) return new NativeUint8Array(0);
          const end = Math.min(NES_SRAM_BYTES, start + len);
          const sramPtr = ex.nes_get_sram_ptr() >>> 0;
          const sramLen = ex.nes_get_sram_len() >>> 0;
          const clampedEnd = Math.min(sramLen, end);
          if (start >= clampedEnd || sramPtr + clampedEnd > core.memory.buffer.byteLength) {
            return new NativeUint8Array(0);
          }
          return new NativeUint8Array(core.memory.buffer).slice(
            sramPtr + start,
            sramPtr + clampedEnd,
          );
        }
        if (key === "bus" || key === "ram") {
          if (typeof ex.nes_read_byte === "function") {
            if (start >= NES_BUS_BYTES) return new NativeUint8Array(0);
            const end = Math.min(NES_BUS_BYTES, start + len);
            const out = new NativeUint8Array(end - start);
            for (let i = 0; i < out.length; i++) {
              out[i] = ex.nes_read_byte(start + i) & 0xff;
            }
            return out;
          }
        }
      } catch {
        return new NativeUint8Array(0);
      }
      return new NativeUint8Array(0);
    },
    getVramSnapshot() {
      return {
        width: NES_WIDTH,
        height: NES_HEIGHT,
        pixels: loaded ? new NativeUint8Array(rgbaOut) : new NativeUint8Array(0),
      };
    },
    getAudioPcm() {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return null;
      }
      const ex = core.exports;
      if (
        typeof ex.nes_get_audio_len !== "function" ||
        typeof ex.nes_get_audio_ptr !== "function" ||
        typeof ex.nes_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const len = ex.nes_get_audio_len() >>> 0;
      if (len === 0) return null;
      const ptr = ex.nes_get_audio_ptr() >>> 0;
      const sampleRate = ex.nes_get_audio_sample_rate() >>> 0;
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

export const createAdapter = createNesAdapter;
