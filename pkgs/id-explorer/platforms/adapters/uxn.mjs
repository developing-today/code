// Clean-room bounded Uxn / Varvara adapter backed by an import-free Zig 0.16.0
// wasm32-freestanding core (Contract #3 + #4, Epic #31813, #31697).
//
// All guest CPU execution, Varvara Screen 2-layer 2bpp rendering, Audio0..3
// metadata ring, Controller/Mouse vectors, and 9-slot default-deny device
// tracking execute inside `uxn_core.wasm` (plaza_abi_version() === 1).
// Zero host WASM imports, zero ambient FS/network/DOM/eval APIs.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { decodeTelemetryKind, decodeTelemetryValue64 } from "../vm-telemetry.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const UXN_RAM_BYTES = 65536;
export const UXN_LOAD_ADDR = 0x0100;
export const UXN_MAX_ROM_BYTES = UXN_RAM_BYTES - UXN_LOAD_ADDR; // 65280
export const UXN_STACK_BYTES = 256;
export const UXN_DEV_BYTES = 256;
export const UXN_WIDTH = 256;
export const UXN_HEIGHT = 160;
export const UXN_FB_BYTES = UXN_WIDTH * UXN_HEIGHT * 4; // 163,840
export const UXN_DEFAULT_FUEL_PER_FRAME = 200_000;
export const UXN_CORE_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB (64 WASM pages)
export const UXN_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const UXN_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/uxn/core/uxn_core.wasm", import.meta.url)
    : null;

const WASM_PAGE_BYTES = 65536;
const BUDGET_MS = 1000 / 60;
const AUDIO_EVENT_BYTES = 16;
const DENIAL_SLOT_NAMES = Object.freeze([
  "system.expansion",
  "console",
  "reserved-0x70",
  "file0",
  "file1",
  "datetime",
  "reserved-0xd0",
  "reserved-0xe0",
  "reserved-0xf0",
]);
const VECTOR_KIND_NAMES = Object.freeze(["reset", "screen", "controller", "mouse"]);

export const UXN_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "uxn",
  profileId: "uxn-varvara-v1",
  displayName: "Uxn / Varvara",
  runtimeId: "uxn",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Uxn / Varvara",
    tier: "clean-room-subset",
    guestFormat: "Uxn bytecode ROM (.rom)",
    scope:
      "Clean-room Uxn CPU (all 32 opcodes + short/return/keep modes) compiled to import-free wasm32-freestanding with default-deny Varvara device subset (System without expansion, Screen, Controller, Mouse, event-driven WebAudio Audio0..3 tone synthesis; Console, File0/1, Datetime, Expansion, and Net denied). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/uxn.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/uxn.mjs",
  status: "active",
  extensions: [".rom"],
  limits: {
    maxRomBytes: UXN_MAX_ROM_BYTES,
    maxMemoryBytes: UXN_RAM_BYTES,
    maxFuelPerFrame: UXN_DEFAULT_FUEL_PER_FRAME,
    targetHz: 60,
    width: UXN_WIDTH,
    height: UXN_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "2bpp-2layer-4color",
    input: ["controller", "keyboard", "mouse"],
    stepMode: "instruction",
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/asiekierka/uxnds/tree/1f543bca0e6f9884b51556d3bbff57a33405cd63",
    revision: "1f543bca0e6f9884b51556d3bbff57a33405cd63",
    vendorUrl: "https://github.com/developing-today-vendored/uxnds/tree/1f543bca0e6f9884b51556d3bbff57a33405cd63",
    licenseUrl: "https://github.com/asiekierka/uxnds/blob/1f543bca0e6f9884b51556d3bbff57a33405cd63/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/uxn.json",
  },
  cabinetRoute: "/try/system/uxn/",
});

export const UXN_BUTTON = Object.freeze({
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
  Control: UXN_BUTTON.A,
  z: UXN_BUTTON.A,
  Z: UXN_BUTTON.A,
  Alt: UXN_BUTTON.B,
  x: UXN_BUTTON.B,
  X: UXN_BUTTON.B,
  Shift: UXN_BUTTON.SELECT,
  Enter: UXN_BUTTON.START,
  ArrowUp: UXN_BUTTON.UP,
  ArrowDown: UXN_BUTTON.DOWN,
  ArrowLeft: UXN_BUTTON.LEFT,
  ArrowRight: UXN_BUTTON.RIGHT,
});

// W3C WebAssembly v1 canonical section order (DataCount 12 precedes Code 10).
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

const ERR_CODE_BY_ID = Object.freeze({
  1: "empty_rom",
  2: "rom_too_large",
  3: "invalid_payload",
  4: "fuel_exhausted",
});

function decodeCoreError(rc) {
  const codeId = rc < 0 ? -rc : rc;
  return ERR_CODE_BY_ID[codeId] || "core_error";
}

function safeErrorMessage(err) {
  if (err && typeof err === "object" && typeof err.message === "string") {
    return err.message.slice(0, 200);
  }
  return String(err).slice(0, 200);
}

const NativeUint8Array = Uint8Array;
const NativeArrayBuffer = ArrayBuffer;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

function toBytes(input) {
  if (input instanceof NativeUint8Array) {
    try {
      const len = input.byteLength;
      return new NativeUint8Array(input.buffer, input.byteOffset, len);
    } catch {
      return null;
    }
  }
  if (input instanceof NativeArrayBuffer) {
    try {
      return new NativeUint8Array(input);
    } catch {
      return null;
    }
  }
  return null;
}

function encodeBase64(bytes) {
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
  return typeof b64 === "string" && (b64.length & 3) === 0 && STRICT_BASE64_RE.test(b64);
}

function decodeBase64(b64) {
  if (!isCanonicalBase64(b64)) return null;
  if (NativeBufferFrom && NativeBufferToString) {
    const buf = NativeBufferFrom(b64, "base64");
    if (NativeBufferToString.call(buf, "base64") !== b64) return null;
    return new NativeUint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function snapshotPlainValueOnce(value, depth, seen, budget) {
  if (depth > 8) return { ok: false, code: "invalid_envelope", reason: "envelope nesting too deep" };
  if (budget.nodes++ > 4096) return { ok: false, code: "invalid_envelope", reason: "envelope too large" };
  if (value === null || typeof value !== "object") {
    return { ok: true, value };
  }
  if (seen.has(value)) {
    return { ok: false, code: "invalid_envelope", reason: "cyclic envelope object" };
  }
  seen.add(value);
  if (Array.isArray(value)) {
    const out = new Array(value.length);
    for (let i = 0; i < value.length; i++) {
      const child = snapshotPlainValueOnce(value[i], depth + 1, seen, budget);
      if (!child.ok) return child;
      out[i] = child.value;
    }
    seen.delete(value);
    return { ok: true, value: out };
  }
  const out = {};
  for (const key of Object.keys(value)) {
    if (key === "__proto__" || key === "constructor" || key === "prototype") continue;
    let raw;
    try {
      raw = value[key];
    } catch {
      return { ok: false, code: "invalid_envelope", reason: `getter threw on key '${key}'` };
    }
    const child = snapshotPlainValueOnce(raw, depth + 1, seen, budget);
    if (!child.ok) return child;
    out[key] = child.value;
  }
  seen.delete(value);
  return { ok: true, value: out };
}

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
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
  return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
}

// ---------------- Pre-Compile WASM & ROM Validators ----------------

/**
 * Pure-JS pre-compile validator for the Uxn WASM core binary.
 */
export function validateUxnCoreWasm(
  input,
  { maxMemoryBytes = UXN_CORE_MAX_MEMORY_BYTES, maxCoreBytes = UXN_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / WASM_PAGE_BYTES);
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
        reason: "Uxn core WASM must not contain an import section (section 2)",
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
      reason: "Uxn core WASM must declare a bounded linear memory section",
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
 * Validate a Uxn ROM buffer before loading.
 * @param {unknown} input
 * @param {{ maxRomBytes?: number, profileId?: string }} [opts]
 */
export function validateUxnRom(
  input,
  { maxRomBytes = UXN_MAX_ROM_BYTES, profileId = UXN_SYSTEM_DESCRIPTOR.profileId } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_rom", reason: "Uxn ROM must not be empty" };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Uxn ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
  };
}

function sliceWasmBytes(core, ptr, len) {
  const buf = core.memory.buffer;
  if (ptr + len > buf.byteLength) return null;
  return new NativeUint8Array(buf, ptr, len);
}

function instantiateUxnCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateUxnCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile Uxn core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate Uxn core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "Uxn core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "Uxn core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "Uxn core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "uxn_reset",
    "uxn_load_rom",
    "uxn_step_instruction",
    "uxn_run_frame",
    "uxn_composite_fb",
    "uxn_set_buttons",
    "uxn_set_key",
    "uxn_set_mouse",
    "uxn_key_down",
    "uxn_key_up",
    "uxn_save_state",
    "uxn_load_state",
    "uxn_get_fb_ptr",
    "uxn_get_fb_len",
    "uxn_get_ram_ptr",
    "uxn_get_ram_len",
    "uxn_get_rom_ptr",
    "uxn_get_rom_cap",
    "uxn_get_wst_ptr",
    "uxn_get_wst_len",
    "uxn_get_rst_ptr",
    "uxn_get_rst_len",
    "uxn_get_dev_ptr",
    "uxn_get_dev_len",
    "uxn_get_pal_ptr",
    "uxn_get_pal_len",
    "uxn_get_state_ptr",
    "uxn_get_state_len",
    "uxn_get_audio_ptr",
    "uxn_get_audio_count",
    "uxn_get_denials_ptr",
    "uxn_get_denials_total",
    "uxn_get_pc",
    "uxn_get_wst_ptr_val",
    "uxn_get_rst_ptr_val",
    "uxn_get_vector_kind",
    "uxn_get_flags",
    "uxn_get_exit_code",
    "uxn_get_cycles",
    "uxn_get_cycles_hi",
    "uxn_get_frame_count",
    "uxn_get_fuel_used",
    "uxn_get_frame_dirty",
    "uxn_get_halted",
    "uxn_get_exited",
    "uxn_get_last_error",
    "uxn_read_byte",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `Uxn core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `Uxn core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, ramPtr, ramLen, romPtr, romCap, wstPtr, wstLen, rstPtr, rstLen, palPtr, palLen, statePtr, stateLen;
  try {
    fbPtr = ex.uxn_get_fb_ptr() >>> 0;
    fbLen = ex.uxn_get_fb_len() >>> 0;
    ramPtr = ex.uxn_get_ram_ptr() >>> 0;
    ramLen = ex.uxn_get_ram_len() >>> 0;
    romPtr = ex.uxn_get_rom_ptr() >>> 0;
    romCap = ex.uxn_get_rom_cap() >>> 0;
    wstPtr = ex.uxn_get_wst_ptr() >>> 0;
    wstLen = ex.uxn_get_wst_len() >>> 0;
    rstPtr = ex.uxn_get_rst_ptr() >>> 0;
    rstLen = ex.uxn_get_rst_len() >>> 0;
    palPtr = ex.uxn_get_pal_ptr() >>> 0;
    palLen = ex.uxn_get_pal_len() >>> 0;
    statePtr = ex.uxn_get_state_ptr() >>> 0;
    stateLen = ex.uxn_get_state_len() >>> 0;
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `ABI pointer query trapped: ${safeErrorMessage(err)}` };
  }

  if (fbLen !== UXN_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid framebuffer bounds (${fbPtr}+${fbLen})` };
  }
  if (ramLen !== UXN_RAM_BYTES || ramPtr + ramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid RAM bounds (${ramPtr}+${ramLen})` };
  }
  if (romCap < UXN_MAX_ROM_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid ROM buffer bounds (${romPtr}+${romCap})` };
  }
  if (wstLen !== UXN_STACK_BYTES || wstPtr + wstLen > memLen || rstLen !== UXN_STACK_BYTES || rstPtr + rstLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid stack buffer bounds" };
  }
  if (palLen !== 12 || palPtr + palLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid palette buffer bounds" };
  }
  if (stateLen === 0 || stateLen < ramLen || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid state buffer bounds (${statePtr}+${stateLen})` };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createUxnAdapter(arg = UXN_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createUxnAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = UXN_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let defaultCoreWasmBytes = null;

  if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createUxnAdapter option '${key}'`);
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    const rawCore = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCore !== undefined) {
      hasProvidedCoreBytes = true;
      defaultCoreWasmBytes = rawCore;
    }
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "uxn", "Uxn");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new NativeUint8Array(UXN_FB_BYTES);

  let core = null;
  let pinnedCoreBytes = null;
  let pinnedRomBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let telemetryOptIn = false;
  let loaded = false;
  let paused = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let budgetMisses = 0;
  let lastErrorCode = null;

  if (hasProvidedCoreBytes && defaultCoreWasmBytes !== null) {
    if (defaultCoreWasmBytes instanceof WebAssembly.Module) {
      const imps = WebAssembly.Module.imports(defaultCoreWasmBytes);
      if (imps.length !== 0) {
        throw new Error(`Invalid Uxn coreWasmModule: rejected ${imps.length} WASM import(s)`);
      }
      pinnedCoreBytes = defaultCoreWasmBytes;
    } else {
      const b = toBytes(defaultCoreWasmBytes);
      if (!b) throw new Error("coreWasmBytes must be a Uint8Array, ArrayBuffer, or WebAssembly.Module");
      const check = validateUxnCoreWasm(b, { maxMemoryBytes: UXN_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) throw new Error(`Invalid Uxn coreWasmBytes: ${check.reason}`);
      pinnedCoreBytes = new NativeUint8Array(b);
    }
  }

  function syncFramebufferFromCore() {
    if (!core) return;
    core.exports.uxn_composite_fb();
    const fbPtr = core.exports.uxn_get_fb_ptr() >>> 0;
    const view = sliceWasmBytes(core, fbPtr, UXN_FB_BYTES);
    if (view) rgbaOut.set(view);
  }

  function initFromRom(bytes, coreWasmOverride, enableTelemetry = telemetryOptIn) {
    const startMs = typeof performance !== "undefined" ? performance.now() : 0;
    const validation = validateUxnRom(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      profileId: descriptor.profileId,
    });
    if (!validation.ok) {
      lastErrorCode = validation.code;
      return validation;
    }

    const coreSource = coreWasmOverride !== undefined ? coreWasmOverride : pinnedCoreBytes;
    if (!coreSource) {
      lastErrorCode = "missing_core_wasm";
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "Uxn WASM core bytes (coreWasmBytes or coreWasmModule) must be supplied to createUxnAdapter or load()",
      };
    }
    const isPrecomp = coreSource instanceof WebAssembly.Module;
    const coreInput = isPrecomp ? coreSource : toBytes(coreSource);
    if (!coreInput) {
      lastErrorCode = "invalid_input";
      return {
        ok: false,
        code: "invalid_input",
        reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module",
      };
    }
    const nextCore = instantiateUxnCore(coreInput, UXN_CORE_MAX_MEMORY_BYTES);
    if (!nextCore.ok) {
      lastErrorCode = nextCore.code;
      return nextCore;
    }

    const clonedRom = new NativeUint8Array(bytes instanceof ArrayBuffer ? bytes.slice(0) : bytes);
    const romPtr = nextCore.exports.uxn_get_rom_ptr() >>> 0;
    const romView = sliceWasmBytes(nextCore, romPtr, clonedRom.length);
    if (!romView) {
      lastErrorCode = "abi_bounds_error";
      return { ok: false, code: "abi_bounds_error", reason: "ROM copy out of WASM memory bounds" };
    }
    romView.set(clonedRom);

    const optIn = Boolean(enableTelemetry);
    if (typeof nextCore.exports.uxn_set_telemetry_enabled === "function") {
      try {
        nextCore.exports.uxn_set_telemetry_enabled(optIn ? 1 : 0);
      } catch {
        // optional telemetry toggle failed; remain fail-closed
      }
    }

    let rc;
    try {
      rc = nextCore.exports.uxn_load_rom(clonedRom.length);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: `uxn_load_rom trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const code = decodeCoreError(rc);
      lastErrorCode = code;
      return { ok: false, code, reason: `Uxn core rejected ROM (${code})` };
    }

    core = nextCore;
    pinnedCoreBytes = isPrecomp ? coreInput : new NativeUint8Array(coreInput);
    pinnedRomBytes = clonedRom;
    telemetryOptIn = optIn;
    loadedSha256 = validation.digest;
    loaded = true;
    paused = false;
    frameMs = 0;
    guestMs = 0;
    budgetMisses = 0;
    lastErrorCode = null;
    loadMs = typeof performance !== "undefined" ? performance.now() - startMs : 0;
    return { ok: true, digest: loadedSha256, sizeBytes: validation.sizeBytes };
  }

  function getCycles64() {
    if (!core) return 0;
    const lo = core.exports.uxn_get_cycles() >>> 0;
    const hi = core.exports.uxn_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate: (bytes) =>
      validateUxnRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const coreOverride =
        meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
      const optIn = Boolean(
        meta.enableTelemetry === true ||
          (meta.quirks && typeof meta.quirks === "object" && meta.quirks.idTelemetryV1 === true),
      );
      const res = initFromRom(bytes, coreOverride, optIn);
      if (res.ok) {
        loadedCartId =
          typeof meta.cartId === "string" && meta.cartId.trim()
            ? meta.cartId.trim()
            : `${descriptor.systemId}/custom`;
      }
      return res;
    },
    runFrame() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      const ex = core.exports;
      if (paused) {
        return { ok: true, ran: false, frameCount: ex.uxn_get_frame_count() >>> 0, frameDirty: false };
      }
      const isExited = ex.uxn_get_exited() !== 0;
      const isHalted = ex.uxn_get_halted() !== 0;
      if (isExited || isHalted) {
        return {
          ok: true,
          ran: false,
          code: isExited ? "exited" : "halted",
          frameCount: ex.uxn_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }

      const t0 = typeof performance !== "undefined" ? performance.now() : 0;
      let rc;
      try {
        rc = ex.uxn_run_frame(maxFuel);
      } catch (err) {
        paused = true;
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: true,
          code: "wasm_trap",
          reason: `uxn_run_frame trapped: ${safeErrorMessage(err)}`,
          frameCount: ex.uxn_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      guestMs = typeof performance !== "undefined" ? performance.now() - t0 : 0;
      frameMs = guestMs;

      if (rc !== 0) {
        const code = decodeCoreError(rc);
        paused = true;
        lastErrorCode = code;
        return {
          ok: false,
          ran: true,
          code,
          frameCount: ex.uxn_get_frame_count() >>> 0,
          frameDirty: ex.uxn_get_frame_dirty() !== 0,
          fuelUsed: ex.uxn_get_fuel_used() >>> 0,
        };
      }

      if (frameMs > BUDGET_MS) budgetMisses += 1;
      return {
        ok: true,
        ran: true,
        frameCount: ex.uxn_get_frame_count() >>> 0,
        frameDirty: ex.uxn_get_frame_dirty() !== 0,
        fuelUsed: ex.uxn_get_fuel_used() >>> 0,
        frameMs,
        guestMs,
      };
    },
    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      const ex = core.exports;
      const isExited = ex.uxn_get_exited() !== 0;
      const isHalted = ex.uxn_get_halted() !== 0;
      if (isExited || isHalted) {
        return {
          ok: true,
          ran: false,
          code: isExited ? "exited" : "halted",
          frameCount: ex.uxn_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      const t0 = typeof performance !== "undefined" ? performance.now() : 0;
      let ran;
      try {
        ran = ex.uxn_step_instruction();
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          ran: false,
          code: "wasm_trap",
          reason: `uxn_step_instruction trapped: ${safeErrorMessage(err)}`,
          frameCount: ex.uxn_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      guestMs = typeof performance !== "undefined" ? performance.now() - t0 : 0;
      frameMs = guestMs;
      return {
        ok: true,
        ran: ran !== 0,
        frameCount: ex.uxn_get_frame_count() >>> 0,
        frameDirty: ex.uxn_get_frame_dirty() !== 0,
        pc: ex.uxn_get_pc() >>> 0,
        cycles: getCycles64(),
      };
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.uxn_get_frame_count() >>> 0 };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      const ex = core.exports;
      if (typeof input.buttons === "number") {
        ex.uxn_set_buttons(input.buttons & 0xff);
      }
      if (typeof input.key === "number") {
        ex.uxn_set_key(input.key & 0xff);
      }
      let mask = 0;
      let mx = 0;
      let my = 0;
      let ms = 0;
      let sx = 0;
      let sy = 0;
      if (typeof input.mouseX === "number") {
        mx = input.mouseX | 0;
        mask |= 1;
      }
      if (typeof input.mouseY === "number") {
        my = input.mouseY | 0;
        mask |= 2;
      }
      if (typeof input.mouseState === "number") {
        ms = input.mouseState & 0xff;
        mask |= 4;
      }
      if (typeof input.scrollX === "number") {
        sx = input.scrollX | 0;
        mask |= 8;
      }
      if (typeof input.scrollY === "number") {
        sy = input.scrollY | 0;
        mask |= 16;
      }
      if (mask !== 0) {
        ex.uxn_set_mouse(mx, my, ms, sx, sy, mask);
      }
    },
    keyDown(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key] || 0;
      let ascii = 0;
      if (typeof key === "string" && key.length === 1) {
        const code = key.charCodeAt(0);
        if (code >= 0x20 && code <= 0x7e) ascii = code;
      }
      if (mask === 0 && ascii === 0) return false;
      core.exports.uxn_key_down(mask, ascii);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key] || 0;
      if (!mask) return false;
      core.exports.uxn_key_up(mask);
      return true;
    },
    sendText() {
      return { ok: false, reason: "uxn uses controller/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return {
          width: UXN_WIDTH,
          height: UXN_HEIGHT,
          rgba: new NativeUint8Array(UXN_FB_BYTES),
          dirty: false,
        };
      }
      syncFramebufferFromCore();
      return {
        width: UXN_WIDTH,
        height: UXN_HEIGHT,
        rgba: rgbaOut,
        dirty: core.exports.uxn_get_frame_dirty() !== 0,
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
      return initFromRom(pinnedRomBytes, pinnedCoreBytes);
    },
    eject() {
      core = null;
      pinnedRomBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      telemetryOptIn = false;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active ROM to snapshot" };
      }
      let stateLen;
      try {
        stateLen = core.exports.uxn_save_state() >>> 0;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `uxn_save_state trapped: ${safeErrorMessage(err)}` };
      }
      const statePtr = core.exports.uxn_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to read saved state buffer" };
      }
      const stateCopy = new NativeUint8Array(stateView);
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
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching ROM before restoring" };
      }
      const snap = snapshotPlainValueOnce(envelope, 0, new Set(), { nodes: 0 });
      if (!snap.ok) {
        lastErrorCode = snap.code;
        return snap;
      }
      const cleanEnv = snap.value;

      const check = validateSaveEnvelope(cleanEnv, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      const env = check.value || cleanEnv;
      if (env.stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return {
          ok: false,
          code: "future_state_version",
          reason: `Uxn save stateVersion ${env.stateVersion} is newer than supported 1`,
        };
      }
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported Uxn save stateVersion ${env.stateVersion}`,
        };
      }

      const payload = env.payload;
      if (!payload || typeof payload !== "object" || typeof payload.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Uxn save payload invalid" };
      }
      if (typeof payload.stateBase64 !== "string" || !isCanonicalBase64(payload.stateBase64)) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "stateBase64 is not canonical RFC 4648 base64" };
      }
      const expectedStateLen = core.exports.uxn_get_state_len() >>> 0;
      const maxBase64Len = Math.ceil(expectedStateLen / 3) * 4;
      if (payload.stateBase64.length > maxBase64Len) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "stateBase64 exceeds expected state size" };
      }
      const decoded = decodeBase64(payload.stateBase64);
      if (!decoded || decoded.length !== expectedStateLen) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "decoded state length mismatch" };
      }
      if (typeof payload.stateSha256 === "string" && sha256Hex(decoded) !== payload.stateSha256) {
        lastErrorCode = "state_checksum_mismatch";
        return { ok: false, code: "state_checksum_mismatch", reason: "state payload SHA-256 mismatch" };
      }

      // Backup current state for atomic rollback on failure.
      const statePtr = core.exports.uxn_get_state_ptr() >>> 0;
      const backupLen = core.exports.uxn_save_state() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, expectedStateLen);
      if (!stateView || backupLen !== expectedStateLen) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to backup current state" };
      }
      const backupBytes = new NativeUint8Array(stateView);
      const prevPaused = paused;

      stateView.set(decoded);
      let rc;
      try {
        rc = core.exports.uxn_load_state(decoded.length);
      } catch (err) {
        stateView.set(backupBytes);
        core.exports.uxn_load_state(backupBytes.length);
        paused = prevPaused;
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `uxn_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        stateView.set(backupBytes);
        core.exports.uxn_load_state(backupBytes.length);
        paused = prevPaused;
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `Uxn core rejected saved state (${errCode})` };
      }

      paused = payload.paused;
      lastErrorCode = null;
      syncFramebufferFromCore();
      return { ok: true };
    },
    getDiagnostics() {
      const ex = loaded && core ? core.exports : null;
      const coreHalted = ex ? ex.uxn_get_halted() !== 0 || ex.uxn_get_exited() !== 0 : false;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: ex ? ex.uxn_get_frame_count() >>> 0 : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: ex ? ex.uxn_get_fuel_used() >>> 0 : 0,
        memBytes: ex ? UXN_RAM_BYTES + UXN_STACK_BYTES * 2 + UXN_DEV_BYTES : 0,
        cycles: ex ? getCycles64() : 0,
        pc: ex ? ex.uxn_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !ex || coreHalted || paused,
        frameDirty: ex ? ex.uxn_get_frame_dirty() !== 0 : false,
        audioEvents: ex ? ex.uxn_get_audio_count() >>> 0 : 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },
    getDeviceDenials() {
      if (!loaded || !core) return Object.freeze({ total: 0, byDevice: Object.freeze({}) });
      const ex = core.exports;
      const total = ex.uxn_get_denials_total() >>> 0;
      const ptr = ex.uxn_get_denials_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, DENIAL_SLOT_NAMES.length * 4);
      const byDevice = {};
      if (bytes) {
        const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        for (let i = 0; i < DENIAL_SLOT_NAMES.length; i++) {
          const count = dv.getUint32(i * 4, true);
          if (count > 0) {
            byDevice[DENIAL_SLOT_NAMES[i]] = count;
          }
        }
      }
      return Object.freeze({
        total,
        byDevice: Object.freeze(byDevice),
      });
    },
    getAudioEvents() {
      if (!loaded || !core) return Object.freeze([]);
      const ex = core.exports;
      const count = ex.uxn_get_audio_count() >>> 0;
      if (count === 0) return Object.freeze([]);
      const ptr = ex.uxn_get_audio_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, count * AUDIO_EVENT_BYTES);
      if (!bytes) return Object.freeze([]);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const base = i * AUDIO_EVENT_BYTES;
        out[i] = Object.freeze({
          channel: dv.getUint8(base),
          pitch: dv.getUint8(base + 1),
          adsr: dv.getUint16(base + 4, true),
          length: dv.getUint16(base + 6, true),
          addr: dv.getUint16(base + 8, true),
          volume: dv.getUint8(base + 2),
          frameCount: dv.getUint32(base + 12, true),
        });
      }
      return Object.freeze(out);
    },
    getStacks() {
      if (!loaded || !core) {
        return { wst: new NativeUint8Array(0), rst: new NativeUint8Array(0), wstPtr: 0, rstPtr: 0 };
      }
      const ex = core.exports;
      const wstView = sliceWasmBytes(core, ex.uxn_get_wst_ptr() >>> 0, UXN_STACK_BYTES);
      const rstView = sliceWasmBytes(core, ex.uxn_get_rst_ptr() >>> 0, UXN_STACK_BYTES);
      return {
        wst: wstView ? new NativeUint8Array(wstView) : new NativeUint8Array(UXN_STACK_BYTES),
        rst: rstView ? new NativeUint8Array(rstView) : new NativeUint8Array(UXN_STACK_BYTES),
        wstPtr: ex.uxn_get_wst_ptr_val() >>> 0,
        rstPtr: ex.uxn_get_rst_ptr_val() >>> 0,
      };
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
          vramSize: UXN_WIDTH * UXN_HEIGHT * 2,
          regions: [],
        };
      }
      const ex = core.exports;
      const wstPtrVal = ex.uxn_get_wst_ptr_val() >>> 0;
      const rstPtrVal = ex.uxn_get_rst_ptr_val() >>> 0;
      const vkind = ex.uxn_get_vector_kind() >>> 0;
      const flagsBits = ex.uxn_get_flags() >>> 0;
      return {
        pc: ex.uxn_get_pc() >>> 0,
        sp: wstPtrVal,
        registers: {
          WST_PTR: wstPtrVal,
          RST_PTR: rstPtrVal,
          vectorKind: VECTOR_KIND_NAMES[vkind] || "screen",
          exitCode: ex.uxn_get_exit_code() >>> 0,
          totalDenials: ex.uxn_get_denials_total() >>> 0,
        },
        flags: {
          vectorActive: (flagsBits & 1) !== 0,
          resetDone: (flagsBits & 2) !== 0,
          halted: (flagsBits & 8) !== 0,
          exited: (flagsBits & 4) !== 0,
          paused,
        },
        cycleCount: getCycles64(),
        frameCount: ex.uxn_get_frame_count() >>> 0,
        memorySize: UXN_RAM_BYTES,
        vramSize: UXN_WIDTH * UXN_HEIGHT * 2,
        regions: [
          { name: "zero_page", offset: 0x0000, size: 0x0100 },
          { name: "rom_ram", offset: 0x0100, size: UXN_RAM_BYTES - 0x0100 },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new NativeUint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= UXN_RAM_BYTES) {
        return new NativeUint8Array(0);
      }
      const end = Math.min(UXN_RAM_BYTES, start + len);
      const ramPtr = core.exports.uxn_get_ram_ptr() >>> 0;
      const view = sliceWasmBytes(core, ramPtr + start, end - start);
      return view ? new NativeUint8Array(view) : new NativeUint8Array(0);
    },
    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= UXN_RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.uxn_get_ram_ptr() >>> 0;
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
        return { width: UXN_WIDTH, height: UXN_HEIGHT, pixels: new NativeUint8Array(0), palette: [] };
      }
      syncFramebufferFromCore();
      const palPtr = core.exports.uxn_get_pal_ptr() >>> 0;
      const palBytes = sliceWasmBytes(core, palPtr, 12);
      const palette = [];
      if (palBytes) {
        for (let i = 0; i < 4; i++) {
          palette.push(((palBytes[i] & 0xff) << 16) | ((palBytes[4 + i] & 0xff) << 8) | (palBytes[8 + i] & 0xff));
        }
      }
      return {
        width: UXN_WIDTH,
        height: UXN_HEIGHT,
        pixels: new NativeUint8Array(rgbaOut),
        palette,
      };
    },
    getTelemetryEvents() {
      if (
        !loaded ||
        !core ||
        !telemetryOptIn ||
        typeof core.exports.uxn_get_telemetry_count !== "function" ||
        typeof core.exports.uxn_get_telemetry_ptr !== "function"
      ) {
        return Object.freeze([]);
      }
      try {
        const count = Math.min(64, core.exports.uxn_get_telemetry_count() >>> 0);
        if (count === 0) return Object.freeze([]);
        const ptr = core.exports.uxn_get_telemetry_ptr() >>> 0;
        const buf = core.memory.buffer;
        if (ptr + count * 24 > buf.byteLength) return Object.freeze([]);
        const dv = new DataView(buf, ptr, count * 24);
        const out = [];
        for (let i = 0; i < count; i++) {
          const base = i * 24;
          const frame = dv.getUint32(base, true);
          const kind = decodeTelemetryKind(dv.getUint8(base + 4));
          const flags = dv.getUint8(base + 5);
          const boardId = dv.getUint16(base + 6, true);
          const valueLo = dv.getUint32(base + 8, true);
          const valueHi = dv.getInt32(base + 12, true);
          const aux1 = dv.getInt32(base + 16, true);
          const aux2 = dv.getInt32(base + 20, true);
          const value = decodeTelemetryValue64(valueLo, valueHi);
          if (kind !== null && value !== null) {
            out.push(Object.freeze({ frame, kind, boardId, value, aux1, aux2, flags }));
          }
        }
        return Object.freeze(out);
      } catch {
        return Object.freeze([]);
      }
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "uxn",
    "Uxn",
    UXN_SYSTEM_DESCRIPTOR
  );
  const coreWasmModule =
    extraOpts && typeof extraOpts === "object" && extraOpts.coreWasmModule !== undefined
      ? extraOpts.coreWasmModule
      : options && typeof options === "object" && options.coreWasmModule !== undefined
        ? options.coreWasmModule
        : undefined;
  const coreWasmBytes =
    extraOpts && typeof extraOpts === "object" && extraOpts.coreWasmBytes !== undefined
      ? extraOpts.coreWasmBytes
      : options && typeof options === "object" && options.coreWasmBytes !== undefined
        ? options.coreWasmBytes
        : undefined;
  if (coreWasmModule !== undefined) {
    return createUxnAdapter({ systemDescriptor: descriptor, coreWasmModule });
  }
  if (coreWasmBytes !== undefined) {
    return createUxnAdapter({ systemDescriptor: descriptor, coreWasmBytes });
  }
  return createUxnAdapter(descriptor);
}
