// Clean-room bounded NES (Homebrew) system adapter (Contract #3, Epic #31813, #31719).
//
// Wraps the clean-room MIT Zig 0.16.0 wasm32-freestanding NES core
// (fixtures/nes/core/nes_core.wasm):
// - Strictly import-free WASM validated pre-compile via raw binary section parser
// - Strict iNES 1.0 / NES 2.0 header parser & mapper allowlist {0, 2, 3}
// - Real Ricoh 2A03 (MOS 6502 without decimal mode) CPU, 2C02 PPU (256x240 RGBA8888),
//   standard 8-button controller shift register ($4016/$4017), 8 KiB battery SRAM ($6000-$7FFF)
// - Audio (APU) is honestly omitted in v1 (capabilities.audio = "none")
// - True instruction-level stepping (stepMode: "instruction", instructionStep: true)
// - Atomic id.vm-save/v1 snapshot/restore with identity isolation
// - Low-cardinality privacy-safe diagnostics passing validateDiagnostics()

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { deepFreeze, validateSystemDescriptor } from "../system-registry.mjs";

export const NES_WIDTH = 256;
export const NES_HEIGHT = 240;
export const NES_FB_BYTES = NES_WIDTH * NES_HEIGHT * 4; // 245,760 RGBA8888
export const NES_SRAM_BYTES = 8192;
export const NES_MIN_ROM_BYTES = 16 + 16384;
export const NES_MAX_ROM_BYTES = 1024 * 1024; // 1 MiB
export const NES_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB (64 WASM pages; matches nes.toml & build.sh)
export const NES_DEFAULT_FUEL_PER_FRAME = 60_000;
export const NES_MAX_FUEL_PER_FRAME = 1_000_000; // matches nes_core.zig MAX_FUEL_PER_FRAME
const WASM_PAGE_BYTES = 65536;
const BUDGET_MS = 1000 / 60;

export const NES_SUPPORTED_MAPPERS = Object.freeze([0, 2, 3]);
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
    audio: "none",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/lukexor/tetanes",
    revision: "9f18232fc64a756aacb2ef6b75e0d9ea97434431",
    noticesPath: "pkgs/id-explorer/platforms/notices/nes.json",
  },
  cabinetRoute: "/try/system/nes/",
});

function toUint8Array(input) {
  try {
    if (input instanceof Uint8Array) {
      if (input.buffer && input.buffer.detached) return null;
      void input.byteLength;
      return input;
    }
    if (input instanceof ArrayBuffer) {
      if (input.detached) return null;
      return new Uint8Array(input);
    }
  } catch {
    return null;
  }
  return null;
}

function cloneBytes(input) {
  const view = toUint8Array(input);
  if (!view) return null;
  try {
    return new Uint8Array(view);
  } catch {
    return null;
  }
}

function bytesToBase64(bytes) {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function base64ToBytes(b64) {
  if (typeof b64 !== "string" || !STRICT_BASE64_RE.test(b64)) {
    throw new Error("non-canonical base64");
  }
  const binary = atob(b64);
  const out = new Uint8Array(binary.length);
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

/**
 * Pure-JS W3C WASM binary section validator for the NES core module.
 * Enforces strictly import-free execution, no start section, bounded memory
 * within maxMemoryBytes, no duplicate memory sections, and structural integrity.
 * @param {unknown} input
 * @param {{ maxMemoryBytes?: number }} [opts]
 */
export function validateNesCoreWasm(input, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const maxMemoryBytes =
    Number.isInteger(safeOpts.maxMemoryBytes) && safeOpts.maxMemoryBytes > 0
      ? Math.min(safeOpts.maxMemoryBytes, NES_MAX_MEMORY_BYTES)
      : NES_MAX_MEMORY_BYTES;

  const bytes = toUint8Array(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "WASM bytes must be Uint8Array or ArrayBuffer" };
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
      // Custom section (permitted anywhere, must contain a valid name length within section bounds).
      const nameLenRes = readLebU32(bytes, state, secEnd);
      if (!nameLenRes.ok || state.pos + nameLenRes.value > secEnd) {
        return {
          ok: false,
          code: "malformed_section",
          reason: "WASM custom section name is truncated or exceeds section bounds",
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
 * Strict iNES 1.0 / NES 2.0 ROM validator.
 * Rejects invalid magic, trainer flag, VS/PlayChoice flags, NES 2.0 overflow sizes,
 * unsupported mappers (outside allowlist {0, 2, 3}), truncated files, and oversized ROMs.
 * @param {unknown} input
 * @param {{ maxRomBytes?: number, profileId?: string }} [opts]
 */
export function validateNesRom(input, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const maxRomBytes =
    Number.isInteger(safeOpts.maxRomBytes) && safeOpts.maxRomBytes > 0
      ? Math.min(safeOpts.maxRomBytes, NES_MAX_ROM_BYTES)
      : NES_MAX_ROM_BYTES;
  const profileId =
    typeof safeOpts.profileId === "string" && safeOpts.profileId.trim()
      ? safeOpts.profileId.trim()
      : NES_SYSTEM_DESCRIPTOR.profileId;

  const bytes = toUint8Array(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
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

function buildDescriptor(overrides = {}) {
  const safeOverrides = overrides && typeof overrides === "object" ? overrides : {};
  const maxFuelPerFrame =
    Number.isInteger(safeOverrides.maxFuelPerFrame) && safeOverrides.maxFuelPerFrame > 0
      ? Math.min(safeOverrides.maxFuelPerFrame, NES_MAX_FUEL_PER_FRAME)
      : NES_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame;
  const maxRomBytes =
    Number.isInteger(safeOverrides.maxRomBytes) && safeOverrides.maxRomBytes > 0
      ? Math.min(safeOverrides.maxRomBytes, NES_MAX_ROM_BYTES)
      : NES_SYSTEM_DESCRIPTOR.limits.maxRomBytes;
  const maxMemoryBytes =
    Number.isInteger(safeOverrides.maxMemoryBytes) && safeOverrides.maxMemoryBytes >= WASM_PAGE_BYTES
      ? Math.min(safeOverrides.maxMemoryBytes, NES_MAX_MEMORY_BYTES)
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
  const safeOptions = options && typeof options === "object" ? options : {};
  const descriptor = buildDescriptor(safeOptions);
  const hasConstructorWasm =
    safeOptions.wasmBytes !== undefined && safeOptions.wasmBytes !== null;
  const constructorWasmBytes = hasConstructorWasm ? cloneBytes(safeOptions.wasmBytes) : null;
  let pinnedWasmBytes = constructorWasmBytes;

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
  const rgbaOut = new Uint8Array(NES_FB_BYTES);

  // Pure core validation, compilation, export verification, and ABI/memory bounds check.
  // Never mutates outer adapter state so failed replacement loads remain atomic.
  function instantiateCore(wasmSource, isInvalid) {
    if (isInvalid) {
      return {
        ok: false,
        code: "invalid_input",
        reason: "WASM bytes must be Uint8Array or ArrayBuffer",
      };
    }
    if (!wasmSource) {
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "NES core WASM bytes not provided (pass { wasmBytes } to createNesAdapter or load)",
      };
    }
    const validation = validateNesCoreWasm(wasmSource, {
      maxMemoryBytes: descriptor.limits.maxMemoryBytes,
    });
    if (!validation.ok) {
      return validation;
    }
    const bytes = toUint8Array(wasmSource);
    let mod;
    let instance;
    try {
      mod = new WebAssembly.Module(bytes);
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
    const memLen = ex.memory.buffer.byteLength;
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

  function syncFramebufferFromCore(targetCore = core) {
    if (!targetCore) return;
    const ptr = targetCore.exports.nes_get_fb_ptr() >>> 0;
    const len = targetCore.exports.nes_get_fb_len() >>> 0;
    const mem = new Uint8Array(targetCore.memory.buffer);
    rgbaOut.set(mem.subarray(ptr, ptr + len));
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
      const res = {
        ok: false,
        code: "wasm_abi_error",
        reason: err instanceof Error ? err.message : String(err),
      };
      lastErrorCode = res.code;
      return res;
    }
    if (bytes.length > romCap) {
      lastErrorCode = "rom_too_large";
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${bytes.length} exceeds core capacity ${romCap}`,
      };
    }
    const memLen = targetCore.memory.buffer.byteLength;
    if (romPtr + romCap > memLen || sramPtr + sramLen > memLen) {
      const res = {
        ok: false,
        code: "wasm_memory_bounds_error",
        reason: "NES WASM core buffer range exceeds linear memory",
      };
      lastErrorCode = res.code;
      return res;
    }

    let savedSram = null;
    if (preserveSram && loaded) {
      savedSram = new Uint8Array(targetCore.memory.buffer.slice(sramPtr, sramPtr + sramLen));
    }

    let errNum;
    try {
      new Uint8Array(targetCore.memory.buffer).set(bytes, romPtr);
      errNum = ex.nes_load_rom(bytes.length) >>> 0;
    } catch (err) {
      if (restoreOnFail && loaded && pinnedRomBytes) {
        try {
          new Uint8Array(targetCore.memory.buffer).set(pinnedRomBytes, romPtr);
        } catch {
          // ignore restore failure on hostile core
        }
      }
      const res = {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
      lastErrorCode = res.code;
      return res;
    }
    if (errNum !== 0) {
      if (restoreOnFail && loaded && pinnedRomBytes) {
        new Uint8Array(targetCore.memory.buffer).set(pinnedRomBytes, romPtr);
      }
      const code = mapErrCode(errNum) ?? "invalid_rom";
      lastErrorCode = code;
      return { ok: false, code, reason: `core rejected ROM: ${code}` };
    }
    if (savedSram) {
      new Uint8Array(targetCore.memory.buffer).set(savedSram, sramPtr);
    }
    try {
      ex.nes_set_input(0, 0);
    } catch (err) {
      const res = {
        ok: false,
        code: "wasm_runtime_error",
        reason: err instanceof Error ? err.message : String(err),
      };
      lastErrorCode = res.code;
      return res;
    }
    return { ok: true };
  }

  function applyInputMaskFromObject(input) {
    if (typeof input.gamepad1 === "number") {
      if (Number.isFinite(input.gamepad1)) {
        pad1 = input.gamepad1 & 0xff;
      }
    } else if (typeof input.buttons === "number") {
      if (Number.isFinite(input.buttons)) {
        pad1 = input.buttons & 0xff;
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
      let next = pad1;
      for (const [key, bit] of names) {
        if (typeof input[key] === "boolean") {
          touched = true;
          next = input[key] ? next | bit : next & ~bit;
        }
      }
      if (touched) pad1 = next;
    }
    if (typeof input.gamepad2 === "number" && Number.isFinite(input.gamepad2)) {
      pad2 = input.gamepad2 & 0xff;
    }
    if (core) {
      core.exports.nes_set_input(pad1, pad2);
    }
  }

  return Object.freeze({
    describe: () => descriptor,
    validate(bytes, meta) {
      const safeMeta = meta && typeof meta === "object" ? meta : {};
      if (safeMeta.profileId !== undefined && safeMeta.profileId !== descriptor.profileId) {
        return {
          ok: false,
          code: "profile_mismatch",
          reason: `NES adapter profile '${descriptor.profileId}' does not match '${String(safeMeta.profileId)}'`,
        };
      }
      const res = validateNesRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!res.ok) return res;
      if (safeMeta.expectedSha256 !== undefined) {
        if (
          typeof safeMeta.expectedSha256 !== "string" ||
          safeMeta.expectedSha256.toLowerCase() !== res.digest
        ) {
          return {
            ok: false,
            code: "digest_mismatch",
            reason: `ROM sha256 '${res.digest}' does not match expected '${String(safeMeta.expectedSha256)}'`,
          };
        }
      }
      return res;
    },
    load(bytes, meta = {}) {
      const t0 = performance.now();
      const safeMeta = meta && typeof meta === "object" ? meta : {};
      if (safeMeta.profileId !== undefined && safeMeta.profileId !== descriptor.profileId) {
        const err = {
          ok: false,
          code: "profile_mismatch",
          reason: `NES adapter profile '${descriptor.profileId}' does not match '${String(safeMeta.profileId)}'`,
        };
        lastErrorCode = err.code;
        return err;
      }
      const validation = validateNesRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!validation.ok) {
        lastErrorCode = validation.code;
        return validation;
      }
      if (safeMeta.expectedSha256 !== undefined) {
        if (
          typeof safeMeta.expectedSha256 !== "string" ||
          safeMeta.expectedSha256.toLowerCase() !== validation.digest
        ) {
          const err = {
            ok: false,
            code: "digest_mismatch",
            reason: `ROM sha256 '${validation.digest}' does not match expected '${String(safeMeta.expectedSha256)}'`,
          };
          lastErrorCode = err.code;
          return err;
        }
      }
      const cloned = cloneBytes(bytes);
      if (!cloned) {
        const err = { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
        lastErrorCode = err.code;
        return err;
      }
      const nextCartId =
        typeof safeMeta.cartId === "string" && safeMeta.cartId.trim()
          ? safeMeta.cartId.trim()
          : `${descriptor.systemId}/custom`;

      const hasMetaWasm = safeMeta.wasmBytes !== undefined && safeMeta.wasmBytes !== null;
      let targetCore = core;
      let nextPinnedWasm = pinnedWasmBytes;
      let replacingCore = false;

      if (hasMetaWasm) {
        const clonedMetaWasm = cloneBytes(safeMeta.wasmBytes);
        if (!clonedMetaWasm) {
          const err = {
            ok: false,
            code: "invalid_input",
            reason: "WASM bytes must be Uint8Array or ArrayBuffer",
          };
          lastErrorCode = err.code;
          if (!core) coreInitError = err;
          return err;
        }
        const candidateRes = instantiateCore(clonedMetaWasm, false);
        if (!candidateRes.ok) {
          lastErrorCode = candidateRes.code;
          if (!core) coreInitError = candidateRes;
          return candidateRes;
        }
        targetCore = candidateRes.core;
        nextPinnedWasm = clonedMetaWasm;
        replacingCore = true;
      } else if (!targetCore) {
        const candidateRes = instantiateCore(
          pinnedWasmBytes,
          hasConstructorWasm && !pinnedWasmBytes
        );
        if (!candidateRes.ok) {
          coreInitError = candidateRes;
          lastErrorCode = candidateRes.code;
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
        return loadRes;
      }

      // Atomic commit: both core instantiation and ROM load succeeded.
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
      syncFramebufferFromCore(core);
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
        return { ok: true, ran: false, frameCount: ex.nes_get_frame_count() >>> 0, frameDirty: false };
      }
      const t0 = performance.now();
      const tGuest0 = performance.now();
      const okFlag = ex.nes_run_frame(descriptor.limits.maxFuelPerFrame) >>> 0;
      const tGuest1 = performance.now();
      const errNum = ex.nes_get_last_error() >>> 0;
      const code = mapErrCode(errNum);
      if (okFlag === 0) {
        lastErrorCode = code ?? "halted";
        syncFramebufferFromCore();
        frameDirty = (ex.nes_get_frame_dirty() >>> 0) !== 0;
        const tEnd = performance.now();
        guestMs = tGuest1 - tGuest0;
        frameMs = tEnd - t0;
        abiMs = Math.max(0, frameMs - guestMs);
        if (lastErrorCode === "fuel_exhausted" || frameMs > BUDGET_MS) {
          budgetMisses += 1;
        }
        return {
          ok: false,
          ran: false,
          code: lastErrorCode,
          frameCount: ex.nes_get_frame_count() >>> 0,
          fuelUsed: ex.nes_get_fuel_used() >>> 0,
          halted: (ex.nes_get_halted() >>> 0) !== 0,
          frameDirty,
        };
      }
      syncFramebufferFromCore();
      frameDirty = (ex.nes_get_frame_dirty() >>> 0) !== 0;
      lastErrorCode = null;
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
        frameCount: ex.nes_get_frame_count() >>> 0,
        fuelUsed: ex.nes_get_fuel_used() >>> 0,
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
      const cycles = ex.nes_step_instruction() >>> 0;
      const t1 = performance.now();
      guestMs = t1 - t0;
      frameMs = guestMs;
      abiMs = 0;
      const errNum = ex.nes_get_last_error() >>> 0;
      const code = mapErrCode(errNum);
      if (cycles === 0) {
        lastErrorCode = code ?? "halted";
        frameDirty = false;
        return {
          ok: false,
          ran: false,
          code: lastErrorCode,
          cycles: 0,
          pc: ex.nes_get_pc() >>> 0,
          frameCount: ex.nes_get_frame_count() >>> 0,
          halted: (ex.nes_get_halted() >>> 0) !== 0,
          frameDirty,
        };
      }
      syncFramebufferFromCore();
      frameDirty = (ex.nes_get_frame_dirty() >>> 0) !== 0;
      lastErrorCode = null;
      return {
        ok: true,
        ran: true,
        cycles,
        pc: ex.nes_get_pc() >>> 0,
        totalCycles: ex.nes_get_cycles() >>> 0,
        frameCount: ex.nes_get_frame_count() >>> 0,
        halted: (ex.nes_get_halted() >>> 0) !== 0,
        frameDirty,
      };
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.nes_get_frame_count() >>> 0 };
    },
    setInput(input = {}) {
      if (!input || typeof input !== "object") return;
      applyInputMaskFromObject(input);
    },
    keyDown(key) {
      if (typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) return false;
      const mask = KEY_TO_BUTTON[key];
      pad1 |= mask;
      if (core) core.exports.nes_set_input(pad1, pad2);
      return true;
    },
    keyUp(key) {
      if (typeof key !== "string" || !Object.hasOwn(KEY_TO_BUTTON, key)) return false;
      const mask = KEY_TO_BUTTON[key];
      pad1 &= ~mask;
      if (core) core.exports.nes_set_input(pad1, pad2);
      return true;
    },
    sendText() {
      return { ok: false, reason: "nes does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: NES_WIDTH, height: NES_HEIGHT, rgba: new Uint8Array(NES_FB_BYTES), dirty: false };
      }
      return { width: NES_WIDTH, height: NES_HEIGHT, rgba: new Uint8Array(rgbaOut), dirty: frameDirty };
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
      const safeOpts = opts && typeof opts === "object" ? opts : {};
      const preserveSram =
        safeOpts.preserveSram !== undefined ? Boolean(safeOpts.preserveSram) : true;
      const res = loadIntoCore(core, pinnedRomBytes, { preserveSram, restoreOnFail: true });
      if (!res.ok) return res;
      paused = false;
      pad1 = 0;
      pad2 = 0;
      syncFramebufferFromCore(core);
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
      const stateLen = ex.nes_save_state() >>> 0;
      if (stateLen === 0) {
        const code = mapErrCode(ex.nes_get_last_error() >>> 0) ?? "snapshot_failed";
        return { ok: false, code, reason: `core save state failed: ${code}` };
      }
      const statePtr = ex.nes_get_state_ptr() >>> 0;
      const sramPtr = ex.nes_get_sram_ptr() >>> 0;
      const sramLen = ex.nes_get_sram_len() >>> 0;
      const mem = new Uint8Array(core.memory.buffer);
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
          frameCount: ex.nes_get_frame_count() >>> 0,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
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
      // Read exclusively from the sanitized deep-frozen clone (eliminates TOCTOU).
      const safeEnv = check.value;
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
      const expectedStateLen = ex.nes_get_state_len() >>> 0;
      const expectedSramLen = ex.nes_get_sram_len() >>> 0;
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
      if (!STRICT_BASE64_RE.test(p.stateBase64) || !STRICT_BASE64_RE.test(p.sramBase64)) {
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
        nextState = base64ToBytes(p.stateBase64);
        nextSram = base64ToBytes(p.sramBase64);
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
      const statePtr = ex.nes_get_state_ptr() >>> 0;
      new Uint8Array(core.memory.buffer).set(nextState, statePtr);
      const errNum = ex.nes_load_state(nextState.length) >>> 0;
      if (errNum !== 0) {
        const code = mapErrCode(errNum) ?? "invalid_state";
        lastErrorCode = code;
        return { ok: false, code, reason: `core rejected save state: ${code}` };
      }
      if ((ex.nes_get_frame_count() >>> 0) !== p.frameCount) {
        lastErrorCode = "invalid_state";
        return {
          ok: false,
          code: "invalid_state",
          reason: "restored frameCount disagrees with save payload",
        };
      }
      pad1 = p.pad1;
      pad2 = p.pad2;
      ex.nes_set_input(pad1, pad2);
      paused = p.paused;
      syncFramebufferFromCore();
      frameDirty = (ex.nes_get_frame_dirty() >>> 0) !== 0;
      const restoredErrNum = ex.nes_get_last_error() >>> 0;
      lastErrorCode =
        restoredErrNum !== 0
          ? mapErrCode(restoredErrNum)
          : (ex.nes_get_halted() >>> 0) !== 0
            ? "halted"
            : null;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = core ? core.exports : null;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: loaded && ex ? ex.nes_get_frame_count() >>> 0 : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: loaded && ex ? ex.nes_get_fuel_used() >>> 0 : 0,
        memBytes: core ? core.memory.buffer.byteLength : 0,
        cycles: loaded && ex ? ex.nes_get_cycles() >>> 0 : 0,
        pc: loaded && ex ? ex.nes_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? (ex.nes_get_halted() >>> 0) !== 0 : false),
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
      if (!loaded || !core) return new Uint8Array(NES_SRAM_BYTES);
      const ptr = core.exports.nes_get_sram_ptr() >>> 0;
      const len = core.exports.nes_get_sram_len() >>> 0;
      return new Uint8Array(core.memory.buffer.slice(ptr, ptr + len));
    },
    getRegisters() {
      if (!loaded || !core) return null;
      const ex = core.exports;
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
    },
    getRomInfo: () => romInfo,
  });
}

export const createAdapter = createNesAdapter;
