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
export const NES_MAX_MEMORY_BYTES = 16 * 1024 * 1024; // 16 MiB
export const NES_DEFAULT_FUEL_PER_FRAME = 60_000;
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

const KEY_TO_BUTTON = Object.freeze({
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
});

const CORE_ERROR_CODES = Object.freeze({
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
});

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
export function validateNesCoreWasm(input, { maxMemoryBytes = NES_MAX_MEMORY_BYTES } = {}) {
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
  let sawMemorySection = false;
  let declaredMinPages = 0;
  let declaredMaxPages = 0;

  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = state.pos + sizeRes.value;
    if (secEnd > bytes.length) {
      return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    }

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
      state.pos = secEnd;
    } else if (secId === 8) {
      return {
        ok: false,
        code: "disallowed_start_section",
        reason: "NES WASM core must not contain a Start section",
      };
    } else if (secId === 5) {
      if (sawMemorySection) {
        return {
          ok: false,
          code: "duplicate_memory_section",
          reason: "WASM binary contains duplicate Memory section",
        };
      }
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
      state.pos = secEnd;
    } else if (secId > 12) {
      return { ok: false, code: "invalid_section_id", reason: `invalid WASM section id: ${secId}` };
    } else {
      state.pos = secEnd;
    }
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
export function validateNesRom(
  input,
  { maxRomBytes = NES_MAX_ROM_BYTES, profileId = NES_SYSTEM_DESCRIPTOR.profileId } = {}
) {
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
  const maxFuelPerFrame =
    Number.isInteger(overrides.maxFuelPerFrame) && overrides.maxFuelPerFrame > 0
      ? overrides.maxFuelPerFrame
      : NES_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame;
  const maxRomBytes =
    Number.isInteger(overrides.maxRomBytes) && overrides.maxRomBytes > 0
      ? overrides.maxRomBytes
      : NES_SYSTEM_DESCRIPTOR.limits.maxRomBytes;
  const desc = {
    ...NES_SYSTEM_DESCRIPTOR,
    limits: {
      ...NES_SYSTEM_DESCRIPTOR.limits,
      maxRomBytes,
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
 * @param {{ wasmBytes?: Uint8Array | ArrayBuffer, maxFuelPerFrame?: number, maxRomBytes?: number }} [options]
 */
export function createNesAdapter(options = {}) {
  const descriptor = buildDescriptor(options);
  const hasConstructorWasm = options.wasmBytes !== undefined && options.wasmBytes !== null;
  const constructorWasmBytes = hasConstructorWasm ? cloneBytes(options.wasmBytes) : null;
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

  function ensureCore(overrideWasm = undefined, overrideInvalid = false) {
    if (core) return { ok: true, core };
    const fail = (err) => {
      coreInitError = err;
      return err;
    };
    const isInvalid =
      overrideWasm !== undefined ? overrideInvalid : hasConstructorWasm && !pinnedWasmBytes;
    const wasmSource = overrideWasm !== undefined ? overrideWasm : pinnedWasmBytes;
    if (isInvalid) {
      return fail({
        ok: false,
        code: "invalid_input",
        reason: "WASM bytes must be Uint8Array or ArrayBuffer",
      });
    }
    if (!wasmSource) {
      return fail({
        ok: false,
        code: "missing_core_wasm",
        reason: "NES core WASM bytes not provided (pass { wasmBytes } to createNesAdapter or load)",
      });
    }
    const validation = validateNesCoreWasm(wasmSource, {
      maxMemoryBytes: descriptor.limits.maxMemoryBytes,
    });
    if (!validation.ok) {
      return fail(validation);
    }
    const bytes = toUint8Array(wasmSource);
    let mod;
    let instance;
    try {
      mod = new WebAssembly.Module(bytes);
      const imports = WebAssembly.Module.imports(mod);
      if (imports.length > 0) {
        return fail({
          ok: false,
          code: "disallowed_import",
          reason: `NES WASM core declares ${imports.length} runtime import(s)`,
        });
      }
      instance = new WebAssembly.Instance(mod, {});
    } catch (err) {
      return fail({
        ok: false,
        code: "wasm_instantiate_failed",
        reason: err instanceof Error ? err.message : String(err),
      });
    }
    const ex = instance.exports;
    if (!(ex.memory instanceof WebAssembly.Memory)) {
      return fail({ ok: false, code: "missing_export", reason: "NES WASM core missing memory export" });
    }
    for (const fnName of [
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
    ]) {
      if (typeof ex[fnName] !== "function") {
        return fail({ ok: false, code: "missing_export", reason: `NES WASM core missing export '${fnName}'` });
      }
    }
    if (ex.plaza_abi_version() !== 1) {
      return fail({
        ok: false,
        code: "abi_version_mismatch",
        reason: `expected plaza_abi_version 1, got ${ex.plaza_abi_version()}`,
      });
    }
    if (ex.nes_get_fb_len() !== NES_FB_BYTES) {
      return fail({
        ok: false,
        code: "fb_size_mismatch",
        reason: `expected framebuffer ${NES_FB_BYTES} bytes, got ${ex.nes_get_fb_len()}`,
      });
    }
    if (ex.memory.buffer.byteLength > descriptor.limits.maxMemoryBytes) {
      return fail({
        ok: false,
        code: "memory_too_large",
        reason: `linear memory ${ex.memory.buffer.byteLength} exceeds cap ${descriptor.limits.maxMemoryBytes}`,
      });
    }
    core = { instance, exports: ex, memory: ex.memory };
    coreInitError = null;
    return { ok: true, core };
  }

  function mapErrCode(num) {
    return CORE_ERROR_CODES[num] ?? `core_error_${num}`;
  }

  function syncFramebufferFromCore() {
    if (!core) return;
    const ptr = core.exports.nes_get_fb_ptr();
    const len = core.exports.nes_get_fb_len();
    const mem = new Uint8Array(core.memory.buffer);
    rgbaOut.set(mem.subarray(ptr, ptr + len));
  }

  function loadIntoCore(bytes, { preserveSram = false } = {}) {
    const coreRes = ensureCore();
    if (!coreRes.ok) {
      lastErrorCode = coreRes.code;
      return coreRes;
    }
    const ex = coreRes.core.exports;
    const romCap = ex.nes_get_rom_cap();
    if (bytes.length > romCap) {
      lastErrorCode = "rom_too_large";
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${bytes.length} exceeds core capacity ${romCap}`,
      };
    }

    let savedSram = null;
    if (preserveSram && loaded) {
      const sramPtr = ex.nes_get_sram_ptr();
      const sramLen = ex.nes_get_sram_len();
      savedSram = new Uint8Array(coreRes.core.memory.buffer.slice(sramPtr, sramPtr + sramLen));
    }

    const romPtr = ex.nes_get_rom_ptr();
    new Uint8Array(coreRes.core.memory.buffer).set(bytes, romPtr);
    const errNum = ex.nes_load_rom(bytes.length);
    if (errNum !== 0) {
      if (loaded && pinnedRomBytes) {
        new Uint8Array(coreRes.core.memory.buffer).set(pinnedRomBytes, romPtr);
      }
      const code = mapErrCode(errNum);
      lastErrorCode = code;
      return { ok: false, code, reason: `core rejected ROM: ${code}` };
    }
    if (savedSram) {
      const sramPtr = ex.nes_get_sram_ptr();
      new Uint8Array(coreRes.core.memory.buffer).set(savedSram, sramPtr);
    }
    ex.nes_set_input(pad1, pad2);
    syncFramebufferFromCore();
    frameDirty = false;
    return { ok: true };
  }

  function applyInputMaskFromObject(input) {
    if (typeof input.gamepad1 === "number") {
      pad1 = input.gamepad1 & 0xff;
    } else if (typeof input.buttons === "number") {
      pad1 = input.buttons & 0xff;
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
    if (typeof input.gamepad2 === "number") {
      pad2 = input.gamepad2 & 0xff;
    }
    if (core) {
      core.exports.nes_set_input(pad1, pad2);
    }
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) =>
      validateNesRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, meta = {}) {
      const t0 = performance.now();
      const validation = validateNesRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      });
      if (!validation.ok) {
        lastErrorCode = validation.code;
        return validation;
      }
      const cloned = cloneBytes(bytes);
      if (!cloned) {
        const err = { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
        lastErrorCode = err.code;
        return err;
      }
      const hasMetaWasm = meta != null && meta.wasmBytes !== undefined && meta.wasmBytes !== null;
      let activeWasm = pinnedWasmBytes;
      let activeWasmInvalid = !hasMetaWasm && hasConstructorWasm && !pinnedWasmBytes;
      if (hasMetaWasm) {
        const clonedMetaWasm = cloneBytes(meta.wasmBytes);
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
        if (core) {
          const wasmCheck = validateNesCoreWasm(clonedMetaWasm, {
            maxMemoryBytes: descriptor.limits.maxMemoryBytes,
          });
          if (!wasmCheck.ok) {
            lastErrorCode = wasmCheck.code;
            return wasmCheck;
          }
        }
        activeWasm = clonedMetaWasm;
        activeWasmInvalid = false;
      }
      const coreRes = ensureCore(activeWasm, activeWasmInvalid);
      if (!coreRes.ok) {
        lastErrorCode = coreRes.code;
        return coreRes;
      }
      // If a cartridge is already loaded, keep a snapshot so a failed load never corrupts it.
      const loadRes = loadIntoCore(cloned, { preserveSram: false });
      if (!loadRes.ok) {
        return loadRes;
      }
      if (hasMetaWasm) {
        pinnedWasmBytes = activeWasm;
      }
      pinnedRomBytes = cloned;
      loadedSha256 = validation.digest;
      loadedCartId =
        typeof meta.cartId === "string" && meta.cartId.trim()
          ? meta.cartId.trim()
          : `${descriptor.systemId}/custom`;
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
      core.exports.nes_set_input(0, 0);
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
        return { ok: true, ran: false, frameCount: ex.nes_get_frame_count(), frameDirty: false };
      }
      const t0 = performance.now();
      const tGuest0 = performance.now();
      const okFlag = ex.nes_run_frame(descriptor.limits.maxFuelPerFrame);
      const tGuest1 = performance.now();
      const errNum = ex.nes_get_last_error();
      const code = mapErrCode(errNum);
      if (okFlag === 0) {
        lastErrorCode = code ?? "halted";
        syncFramebufferFromCore();
        frameDirty = ex.nes_get_frame_dirty() !== 0;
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
          frameCount: ex.nes_get_frame_count(),
          fuelUsed: ex.nes_get_fuel_used(),
          halted: ex.nes_get_halted() !== 0,
          frameDirty,
        };
      }
      syncFramebufferFromCore();
      frameDirty = ex.nes_get_frame_dirty() !== 0;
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
        frameCount: ex.nes_get_frame_count(),
        fuelUsed: ex.nes_get_fuel_used(),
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
      const cycles = ex.nes_step_instruction();
      const t1 = performance.now();
      guestMs = t1 - t0;
      frameMs = guestMs;
      abiMs = 0;
      const errNum = ex.nes_get_last_error();
      const code = mapErrCode(errNum);
      if (cycles === 0) {
        lastErrorCode = code ?? "halted";
        return {
          ok: false,
          ran: false,
          code: lastErrorCode,
          cycles: 0,
          pc: ex.nes_get_pc(),
          frameCount: ex.nes_get_frame_count(),
          halted: ex.nes_get_halted() !== 0,
          frameDirty,
        };
      }
      syncFramebufferFromCore();
      frameDirty = ex.nes_get_frame_dirty() !== 0;
      lastErrorCode = null;
      return {
        ok: true,
        ran: true,
        cycles,
        pc: ex.nes_get_pc(),
        totalCycles: ex.nes_get_cycles(),
        frameCount: ex.nes_get_frame_count(),
        halted: ex.nes_get_halted() !== 0,
        frameDirty,
      };
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.nes_get_frame_count() };
    },
    setInput(input = {}) {
      if (!input || typeof input !== "object") return;
      applyInputMaskFromObject(input);
    },
    keyDown(key) {
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      pad1 |= mask;
      if (core) core.exports.nes_set_input(pad1, pad2);
      return true;
    },
    keyUp(key) {
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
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
    resetSameRom({ preserveSram = true } = {}) {
      if (!pinnedRomBytes || !loaded) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      const res = loadIntoCore(pinnedRomBytes, { preserveSram });
      if (!res.ok) return res;
      paused = false;
      lastErrorCode = null;
      return { ok: true, digest: loadedSha256, sizeBytes: pinnedRomBytes.length };
    },
    eject() {
      if (core) core.exports.nes_eject();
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
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const ex = core.exports;
      const stateLen = ex.nes_save_state();
      if (stateLen === 0) {
        const code = mapErrCode(ex.nes_get_last_error()) ?? "snapshot_failed";
        return { ok: false, code, reason: `core save state failed: ${code}` };
      }
      const statePtr = ex.nes_get_state_ptr();
      const sramPtr = ex.nes_get_sram_ptr();
      const sramLen = ex.nes_get_sram_len();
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
          frameCount: ex.nes_get_frame_count(),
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
      if (envelope.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported NES save stateVersion ${envelope.stateVersion}`,
        };
      }
      const p = envelope.payload;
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

      let nextState;
      let nextSram;
      try {
        nextState = base64ToBytes(p.stateBase64);
        nextSram = base64ToBytes(p.sramBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save payload" };
      }

      const ex = core.exports;
      const expectedStateLen = ex.nes_get_state_len();
      const expectedSramLen = ex.nes_get_sram_len();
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
      const statePtr = ex.nes_get_state_ptr();
      new Uint8Array(core.memory.buffer).set(nextState, statePtr);
      const errNum = ex.nes_load_state(nextState.length);
      if (errNum !== 0) {
        const code = mapErrCode(errNum);
        lastErrorCode = code;
        return { ok: false, code, reason: `core rejected save state: ${code}` };
      }
      if (ex.nes_get_frame_count() !== p.frameCount) {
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
      frameDirty = ex.nes_get_frame_dirty() !== 0;
      const restoredErrNum = ex.nes_get_last_error();
      lastErrorCode =
        restoredErrNum !== 0
          ? mapErrCode(restoredErrNum)
          : ex.nes_get_halted() !== 0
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
        frameCount: loaded && ex ? ex.nes_get_frame_count() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: loaded && ex ? ex.nes_get_fuel_used() : 0,
        memBytes: core ? core.memory.buffer.byteLength : 0,
        cycles: loaded && ex ? ex.nes_get_cycles() : 0,
        pc: loaded && ex ? ex.nes_get_pc() : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? ex.nes_get_halted() !== 0 : false),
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
      const ptr = core.exports.nes_get_sram_ptr();
      const len = core.exports.nes_get_sram_len();
      return new Uint8Array(core.memory.buffer.slice(ptr, ptr + len));
    },
    getRegisters() {
      if (!loaded || !core) return null;
      const ex = core.exports;
      return Object.freeze({
        pc: ex.nes_get_pc(),
        a: ex.nes_get_a(),
        x: ex.nes_get_x(),
        y: ex.nes_get_y(),
        sp: ex.nes_get_sp(),
        p: ex.nes_get_p(),
        cycles: ex.nes_get_cycles(),
        scanline: ex.nes_get_scanline(),
        halted: ex.nes_get_halted() !== 0,
      });
    },
    getRomInfo: () => romInfo,
  });
}

export const createAdapter = createNesAdapter;
