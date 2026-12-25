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
import { deepFreeze, validateSystemDescriptor } from "../system-registry.mjs";

export const GBA_WIDTH = 240;
export const GBA_HEIGHT = 160;
export const GBA_FB_BYTES = GBA_WIDTH * GBA_HEIGHT * 4; // 153,600
export const GBA_MIN_ROM_BYTES = 0xc0; // 192
export const GBA_MAX_ROM_BYTES = 1_048_576; // 1 MiB
export const GBA_MAX_MEMORY_BYTES = 16_777_216; // 16 MiB
export const GBA_PAGE_BYTES = 65_536;
export const GBA_CYCLES_PER_FRAME = 280_896;
export const GBA_DEFAULT_MAX_FUEL = 400_000;
export const GBA_ROM_BASE = 0x08000000;
export const GBA_CORE_WASM_URL = new URL("../fixtures/gba/core/gba_core.wasm", import.meta.url);

const BUDGET_MS = 1000 / 60;

export const GBA_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "gba",
  profileId: "gba-hle-homebrew",
  displayName: "Game Boy Advance (Homebrew)",
  runtimeId: "gba-arm7tdmi-wasm",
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
    audio: "none",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/mgba-emu/mgba",
    revision: "85da8d5b88a2dbb3dc8b49f6c4011942e7d8427b",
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

const KEY_TO_BUTTON = Object.freeze({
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
});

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

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  return null;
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

/**
 * Pure-JS pre-compile validator for the GBA WASM core binary.
 * Requires strictly import-free WASM (no secId === 2 section), no start section
 * (secId === 8), no unknown section IDs (> 12), and at most one bounded memory
 * section with valid flags within maxMemoryBytes.
 */
export function validateGbaCoreWasm(
  input,
  { maxMemoryBytes = GBA_MAX_MEMORY_BYTES } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "core WASM must be Uint8Array or ArrayBuffer" };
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
    } else if (secId === 5) {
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
  if (entryTarget < GBA_ROM_BASE || entryTarget - GBA_ROM_BASE >= bytes.length) {
    return {
      ok: false,
      code: "entry_out_of_bounds",
      reason: `GBA entry branch target 0x${entryTarget.toString(16)} is outside loaded ROM (${bytes.length} bytes)`,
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

function instantiateGbaCore(coreBytes, maxMemoryBytes) {
  const check = validateGbaCoreWasm(coreBytes, { maxMemoryBytes });
  if (!check.ok) {
    return check;
  }
  let mod;
  try {
    mod = new WebAssembly.Module(coreBytes);
  } catch (err) {
    return {
      ok: false,
      code: "wasm_compile_error",
      reason: `failed to compile GBA core WASM: ${err?.message || String(err)}`,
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
  const instance = new WebAssembly.Instance(mod, {});
  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "GBA core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function" || ex.plaza_abi_version() !== 1) {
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
  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest: check.digest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes"]);

/**
 * Create a GBA homebrew adapter instance conforming to Contract #3.
 * Accepts either no arguments, a systemDescriptor object (with systemId),
 * or { systemDescriptor?, coreWasmBytes? }.
 */
export function createGbaAdapter(arg = GBA_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error("Invalid createGbaAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes }");
  }
  let rawDescriptor = GBA_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;
  if ("coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createGbaAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes)`);
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    if (arg.coreWasmBytes !== undefined) {
      hasProvidedCoreBytes = true;
      providedCoreBytes = arg.coreWasmBytes;
    }
  } else if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    const keys = Object.keys(arg);
    throw new Error(
      `Unknown createGbaAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"} (expected { systemDescriptor?, coreWasmBytes? } or a system descriptor with systemId)`
    );
  }

  const descRes = validateSystemDescriptor(rawDescriptor);
  if (!descRes.ok) {
    throw new Error(`Invalid GBA system descriptor: ${descRes.errors.join("; ")}`);
  }
  const descriptor = descRes.value;
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(GBA_FB_BYTES);

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    const rawCore = toBytes(providedCoreBytes);
    if (!rawCore) {
      throw new Error("Invalid GBA core WASM (invalid_input): coreWasmBytes must be Uint8Array or ArrayBuffer");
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
      const raw = toBytes(overrideBytes);
      if (!raw) {
        return {
          ok: false,
          code: "invalid_input",
          reason: "coreWasmBytes must be Uint8Array or ArrayBuffer",
        };
      }
      return { ok: true, bytes: new Uint8Array(raw) };
    }
    if (defaultCoreBytes) {
      return { ok: true, bytes: new Uint8Array(defaultCoreBytes) };
    }
    return {
      ok: false,
      code: "missing_core_wasm",
      reason: "no GBA core WASM bytes provided (pass coreWasmBytes to createGbaAdapter() or load())",
    };
  }

  function syncFramebufferFromCore() {
    if (!core) return;
    const t0 = performance.now();
    const ptr = core.exports.gba_get_fb_ptr() >>> 0;
    const len = core.exports.gba_get_fb_len() >>> 0;
    const copyLen = Math.min(len, GBA_FB_BYTES);
    const view = new Uint8Array(core.memory.buffer, ptr, copyLen);
    rgbaOut.set(view);
    renderMs = performance.now() - t0;
  }

  function initFromRom(bytes, meta = {}) {
    const t0 = performance.now();
    const romValidation = validateGbaRom(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      profileId: descriptor.profileId,
    });
    if (!romValidation.ok) {
      lastErrorCode = romValidation.code;
      return romValidation;
    }

    const coreRes = resolveCoreBytes(
      meta && typeof meta === "object" ? meta.coreWasmBytes : undefined
    );
    if (!coreRes.ok) {
      lastErrorCode = coreRes.code;
      return coreRes;
    }
    const coreBytes = coreRes.bytes;

    const instRes = instantiateGbaCore(coreBytes, descriptor.limits.maxMemoryBytes);
    if (!instRes.ok) {
      lastErrorCode = instRes.code;
      return instRes;
    }

    const romCap = instRes.exports.gba_get_rom_cap() >>> 0;
    const clonedRom = new Uint8Array(toBytes(bytes));
    if (clonedRom.length > romCap) {
      lastErrorCode = "rom_too_large";
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM size ${clonedRom.length} exceeds WASM core rom_cap ${romCap}`,
      };
    }

    const romPtr = instRes.exports.gba_get_rom_ptr() >>> 0;
    const memView = new Uint8Array(instRes.memory.buffer);
    memView.fill(0, romPtr, romPtr + romCap);
    memView.set(clonedRom, romPtr);

    const loadRc = instRes.exports.gba_load_rom(clonedRom.length);
    if (loadRc !== 0) {
      const code = CORE_ERROR_CODES[-loadRc] || "rom_load_failed";
      lastErrorCode = code;
      return { ok: false, code, reason: `GBA core rejected ROM (error ${-loadRc})` };
    }

    // Atomic commit on success.
    core = instRes;
    pinnedRomBytes = clonedRom;
    pinnedCoreBytes = coreBytes;
    loadedSha256 = romValidation.digest;
    loadedCartId =
      typeof meta.cartId === "string" && meta.cartId.trim()
        ? meta.cartId.trim()
        : `${descriptor.systemId}/custom`;
    loaded = true;
    paused = false;
    inputMask = 0;
    core.exports.gba_set_input(0);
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

    load(bytes, meta = {}) {
      return initFromRom(bytes, meta);
    },

    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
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
      syncFramebufferFromCore();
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
    },

    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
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
      const rc = core.exports.gba_step_instruction();
      guestMs = performance.now() - t0;
      frameMs = guestMs;
      const errNum = core.exports.gba_get_last_error() >>> 0;
      lastErrorCode = CORE_ERROR_CODES[errNum] ?? null;
      const dirty =
        typeof core.exports.gba_get_frame_dirty === "function"
          ? core.exports.gba_get_frame_dirty() !== 0
          : false;
      if (dirty) syncFramebufferFromCore();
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
    },

    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.gba_get_frame_count() >>> 0 };
    },

    setInput(input = {}) {
      if (!loaded || !core) return;
      if (typeof input.buttons === "number") {
        inputMask = input.buttons & 0x03ff;
        core.exports.gba_set_input(inputMask);
      } else if (typeof input.activeLow === "number") {
        inputMask = (~input.activeLow) & 0x03ff;
        core.exports.gba_set_input(inputMask);
      }
    },

    keyDown(key) {
      if (!loaded || !core) return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask |= bit;
      core.exports.gba_set_input(inputMask);
      return true;
    },

    keyUp(key) {
      if (!loaded || !core) return false;
      const bit = KEY_TO_BUTTON[key];
      if (!bit) return false;
      inputMask &= ~bit;
      core.exports.gba_set_input(inputMask);
      return true;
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
      const len = core.exports.gba_save_state() >>> 0;
      const ptr = core.exports.gba_get_state_ptr() >>> 0;
      const stateBytes = new Uint8Array(core.memory.buffer, ptr, len);
      const copy = new Uint8Array(stateBytes);

      const sramPtr = core.exports.gba_get_sram_ptr() >>> 0;
      const sramLen = core.exports.gba_get_sram_len() >>> 0;
      const sramCopy = new Uint8Array(core.memory.buffer, sramPtr, sramLen);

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
      const check = validateSaveEnvelope(envelope, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      if (envelope.stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return {
          ok: false,
          code: "future_state_version",
          reason: `save stateVersion ${envelope.stateVersion} is newer than supported 1; preserved unmodified`,
        };
      }
      if (envelope.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported GBA save stateVersion ${envelope.stateVersion}`,
        };
      }
      const p = envelope.payload;
      if (!p || typeof p.stateBase64 !== "string" || typeof p.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "GBA save payload missing required fields" };
      }
      if (p.inputMask !== undefined && !Number.isInteger(p.inputMask)) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "GBA save payload inputMask must be an integer" };
      }
      if (p.sramSha256 !== undefined && (typeof p.sramSha256 !== "string" || !/^[0-9a-f]{64}$/i.test(p.sramSha256))) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "GBA save payload sramSha256 must be a 64-hex SHA-256 string" };
      }

      let rawState;
      try {
        rawState = base64ToBytes(p.stateBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in GBA save payload" };
      }

      const expectedLen = core.exports.gba_get_state_len() >>> 0;
      if (rawState.length !== expectedLen) {
        lastErrorCode = "invalid_payload_size";
        return {
          ok: false,
          code: "invalid_payload_size",
          reason: `GBA save state length ${rawState.length} != expected ${expectedLen}`,
        };
      }

      if (p.sramSha256 !== undefined) {
        const sramLen = core.exports.gba_get_sram_len() >>> 0;
        if (sramLen > rawState.length) {
          lastErrorCode = "invalid_payload_size";
          return {
            ok: false,
            code: "invalid_payload_size",
            reason: "GBA save state shorter than SRAM region",
          };
        }
        const actualSramSha = sha256Hex(rawState.subarray(rawState.length - sramLen));
        if (actualSramSha !== p.sramSha256.toLowerCase()) {
          lastErrorCode = "digest_mismatch";
          return {
            ok: false,
            code: "digest_mismatch",
            reason: "GBA save payload sramSha256 mismatch",
          };
        }
      }

      const ptr = core.exports.gba_get_state_ptr() >>> 0;
      const memView = new Uint8Array(core.memory.buffer, ptr, expectedLen);
      // Preserve existing state buffer in case WASM rejects header atomically.
      const prevStateBuf = new Uint8Array(memView);
      memView.set(rawState);
      const rc = core.exports.gba_load_state(rawState.length);
      if (rc !== 0) {
        memView.set(prevStateBuf);
        const code = CORE_ERROR_CODES[-rc] || "bad_state_header";
        return { ok: false, code, reason: `GBA core rejected save state (error ${-rc})` };
      }

      paused = p.paused;
      if (p.inputMask !== undefined) {
        inputMask = p.inputMask & 0x03ff;
        core.exports.gba_set_input(inputMask);
      }
      syncFramebufferFromCore();
      frameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },

    getDiagnostics() {
      const cyclesLo = core ? core.exports.gba_get_cycles() >>> 0 : 0;
      const cyclesHi =
        core && typeof core.exports.gba_get_cycles_hi === "function"
          ? core.exports.gba_get_cycles_hi() >>> 0
          : 0;
      const budgetMisses =
        core && typeof core.exports.gba_get_budget_misses === "function"
          ? core.exports.gba_get_budget_misses() >>> 0
          : 0;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: core ? core.exports.gba_get_frame_count() >>> 0 : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: core ? core.exports.gba_get_fuel_used() >>> 0 : 0,
        memBytes: core ? core.memory.buffer.byteLength : 0,
        cycles: cyclesHi * 0x100000000 + cyclesLo,
        pc: core ? core.exports.gba_get_pc() >>> 0 : 0,
        timers: core && typeof core.exports.gba_get_vcount === "function" ? core.exports.gba_get_vcount() >>> 0 : 0,
        audioUnderruns: 0,
        halted: !core || core.exports.gba_get_halted() !== 0 || paused,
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
      const ptr = core.exports.gba_get_sram_ptr() >>> 0;
      const len = core.exports.gba_get_sram_len() >>> 0;
      return new Uint8Array(new Uint8Array(core.memory.buffer, ptr, len));
    },
  });
}

export const createAdapter = createGbaAdapter;
