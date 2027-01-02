// Clean-room bounded Z-machine (v3/v5/v8) WASM-backed adapter (Contract #1-#4).
//
// Executes Z-machine v3/v5/v8 story files inside an import-free Zig 0.16.0
// wasm32-freestanding core (plaza_abi_version() -> 1) implemented strictly
// from the public Z-Machine Standards Document 1.1.
// Zero GPL Frotz code, zero commercial Infocom story files, zero ambient node:fs.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const ZM_SUPPORTED_VERSIONS = Object.freeze([3, 5, 8]);
export const ZM_MAX_ROM_BYTES = 524_288;
export const ZM_MAX_MEMORY_BYTES = 524_288;
export const ZM_CORE_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB linear WASM memory cap
export const ZM_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const ZM_PAGE_BYTES = 65_536;
export const ZM_DEFAULT_FUEL_PER_TURN = 100_000;
export const ZM_MAX_CALL_DEPTH = 64;
export const ZM_MAX_EVAL_STACK = 1024;
export const ZM_MAX_OUTPUT_CHARS = 65_536;
export const ZM_MAX_INPUT_HISTORY = 256;
export const ZM_MAX_INPUT_LINE_CHARS = 1024;
export const ZM_PREVIEW_WIDTH = 320;
export const ZM_PREVIEW_HEIGHT = 200;
export const ZM_FB_BYTES = ZM_PREVIEW_WIDTH * ZM_PREVIEW_HEIGHT * 4;
export const ZM_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/zmachine/core/zmachine_core.wasm", import.meta.url)
    : null;

export const ZMACHINE_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "zmachine",
  profileId: "zmachine-v3-v5-v8",
  displayName: "Z-machine (v3/v5/v8)",
  runtimeId: "zmachine",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Z-Machine",
    tier: "clean-room-subset",
    guestFormat: "Z-code interactive fiction story (.z3, .z5, .z8)",
    scope:
      "Clean-room Z-Machine 1.1 text-stream subset supporting v3, v5, and v8 only (fail-closed on v1/v2/v4/v6/v7; audio omitted). Turn-stepped story VM only; not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/zmachine.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/zmachine.mjs",
  status: "active",
  extensions: [".z3", ".z5", ".z8"],
  limits: {
    maxRomBytes: ZM_MAX_ROM_BYTES,
    maxMemoryBytes: ZM_MAX_MEMORY_BYTES,
    maxFuelPerFrame: ZM_DEFAULT_FUEL_PER_TURN,
    targetHz: 60,
    width: ZM_PREVIEW_WIDTH,
    height: ZM_PREVIEW_HEIGHT,
  },
  capabilities: {
    display: "text-stream",
    displayFormat: "zscii-text-preview",
    input: ["keyboard-text"],
    stepMode: "turn",
    audio: "none",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/curiousdannii/ifvms.js/tree/6ac63e6b61144d4353a168df16c4ad5c22526f88",
    revision: "6ac63e6b61144d4353a168df16c4ad5c22526f88",
    vendorUrl: "https://github.com/developing-today-vendored/ifvms.js/tree/6ac63e6b61144d4353a168df16c4ad5c22526f88",
    licenseUrl: "https://github.com/curiousdannii/ifvms.js/blob/6ac63e6b61144d4353a168df16c4ad5c22526f88/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/zmachine.json",
  },
  cabinetRoute: "/try/system/zmachine/",
});

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_header",
  2: "rom_too_large",
  3: "unsupported_version",
  4: "invalid_bounds",
  5: "invalid_payload",
  6: "fuel_exhausted",
  7: "eval_stack_overflow",
  8: "call_stack_overflow",
  9: "invalid_call_address",
  10: "not_waiting",
  11: "not_loaded",
});

const REQUIRED_CORE_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "zmachine_reset",
  "zmachine_load_rom",
  "zmachine_step_instruction",
  "zmachine_run_frame",
  "zmachine_set_input",
  "zmachine_send_text",
  "zmachine_render_preview",
  "zmachine_get_fb_ptr",
  "zmachine_get_fb_len",
  "zmachine_get_rom_ptr",
  "zmachine_get_rom_cap",
  "zmachine_get_mem_ptr",
  "zmachine_get_mem_len",
  "zmachine_get_text_out_ptr",
  "zmachine_get_text_out_len",
  "zmachine_get_text_in_ptr",
  "zmachine_get_text_in_cap",
  "zmachine_get_state_ptr",
  "zmachine_get_state_len",
  "zmachine_save_state",
  "zmachine_load_state",
  "zmachine_get_pc",
  "zmachine_get_sp",
  "zmachine_get_version",
  "zmachine_get_call_depth",
  "zmachine_get_static_mem_base",
  "zmachine_get_globals_addr",
  "zmachine_get_obj_table_addr",
  "zmachine_get_dict_addr",
  "zmachine_get_rng_state",
  "zmachine_read_byte",
  "zmachine_get_cycles",
  "zmachine_get_cycles_hi",
  "zmachine_get_frame_count",
  "zmachine_get_fuel_used",
  "zmachine_get_waiting_for_input",
  "zmachine_get_halted",
  "zmachine_get_last_error",
  "zmachine_get_frame_dirty",
]);

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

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

const TEXT_DECODER = new TextDecoder("utf-8");
const TEXT_ENCODER = new TextEncoder();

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
  if (input instanceof Uint8Array) {
    if (input.buffer && input.buffer.detached) return null;
    return input;
  }
  if (input instanceof ArrayBuffer) {
    if (input.detached) return null;
    return new Uint8Array(input);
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
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function readU16BE(bytes, addr) {
  return ((bytes[addr] << 8) | bytes[addr + 1]) & 0xffff;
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

/**
 * Pure-JS pre-compile validator for the Z-machine WASM core binary.
 */
export function validateZmachineCoreWasm(
  input,
  { maxMemoryBytes = ZM_CORE_MAX_MEMORY_BYTES, maxCoreBytes = ZM_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / ZM_PAGE_BYTES);
  const st = { pos: 8 };
  let definedMemory = false;
  let declaredPages = 0;
  let lastSectionOrder = 0;
  const seenSections = new Set();

  while (st.pos < bytes.length) {
    const secId = bytes[st.pos++];
    if (secId > 12) {
      return { ok: false, code: "invalid_section_id", reason: `unknown WASM section id ${secId}` };
    }
    const sizeRes = readLebU32(bytes, st, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = st.pos + sizeRes.value;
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
        reason: "Z-machine core WASM must not contain an import section (section 2)",
      };
    }
    if (secId !== 0) {
      const order = WASM_SECTION_ORDER[secId];
      if (seenSections.has(secId) || order <= lastSectionOrder) {
        return {
          ok: false,
          code: "invalid_section_order",
          reason: `duplicate or out-of-order WASM section ${secId}`,
        };
      }
      seenSections.add(secId);
      lastSectionOrder = order;
    }
    if (secId === 5) {
      const countRes = readLebU32(bytes, st, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value !== 1) {
        return {
          ok: false,
          code: "invalid_memory_count",
          reason: `WASM memory section must declare exactly 1 memory, found ${countRes.value}`,
        };
      }
      if (st.pos >= secEnd) {
        return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
      }
      const flags = bytes[st.pos++];
      if (flags !== 0x01) {
        return {
          ok: false,
          code: "unbounded_memory",
          reason: `WASM memory must declare an explicit maximum limit (flags=0x01), got 0x${flags.toString(16)}`,
        };
      }
      const minRes = readLebU32(bytes, st, secEnd);
      if (!minRes.ok) return minRes;
      const maxRes = readLebU32(bytes, st, secEnd);
      if (!maxRes.ok) return maxRes;
      if (minRes.value > maxRes.value) {
        return { ok: false, code: "invalid_memory_limits", reason: "WASM memory min > max" };
      }
      if (maxRes.value > maxPages) {
        return {
          ok: false,
          code: "memory_too_large",
          reason: `WASM memory max ${maxRes.value} pages exceeds limit ${maxPages} pages`,
        };
      }
      if (st.pos !== secEnd) {
        return { ok: false, code: "trailing_section_bytes", reason: "trailing bytes in WASM memory section" };
      }
      definedMemory = true;
      declaredPages = maxRes.value;
    }
    st.pos = secEnd;
  }

  if (!definedMemory) {
    return { ok: false, code: "missing_memory", reason: "WASM binary missing memory section (section 5)" };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    declaredPages,
  };
}

/**
 * Validate a Z-machine story file header and memory bounds strictly.
 */
export function validateZmachineStory(
  input,
  {
    maxRomBytes = ZM_MAX_ROM_BYTES,
    maxMemoryBytes = ZM_MAX_MEMORY_BYTES,
    profileId = ZMACHINE_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "story bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length < 64) {
    return { ok: false, code: "truncated_header", reason: "Z-machine story shorter than 64-byte header" };
  }
  if (bytes.length > maxRomBytes || bytes.length > maxMemoryBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Z-machine story size ${bytes.length} exceeds limit ${Math.min(maxRomBytes, maxMemoryBytes)}`,
    };
  }
  const version = bytes[0];
  if (version !== 3 && version !== 5 && version !== 8) {
    return {
      ok: false,
      code: "unsupported_version",
      reason: `unsupported Z-machine version ${version}; only v3, v5, and v8 are supported`,
    };
  }
  const highMemBase = readU16BE(bytes, 0x04);
  const initialPc = readU16BE(bytes, 0x06);
  const dictAddr = readU16BE(bytes, 0x08);
  const objTableAddr = readU16BE(bytes, 0x0a);
  const globalsAddr = readU16BE(bytes, 0x0c);
  const staticMemBase = readU16BE(bytes, 0x0e);
  const abbrevAddr = readU16BE(bytes, 0x18);

  if (staticMemBase < 64 || staticMemBase > bytes.length) {
    return { ok: false, code: "invalid_bounds", reason: "static memory base out of story bounds" };
  }
  if (highMemBase < staticMemBase || highMemBase > bytes.length) {
    return { ok: false, code: "invalid_bounds", reason: "high memory base out of story bounds" };
  }
  if (initialPc < 64 || initialPc >= bytes.length) {
    return { ok: false, code: "invalid_bounds", reason: "initial PC out of story bounds" };
  }
  if (dictAddr !== 0 && (dictAddr < 64 || dictAddr + 4 > bytes.length)) {
    return { ok: false, code: "invalid_bounds", reason: "dictionary address out of bounds" };
  }
  const minObjHeader = version === 3 ? 62 : 126;
  if (objTableAddr !== 0 && (objTableAddr < 64 || objTableAddr + minObjHeader > bytes.length)) {
    return { ok: false, code: "invalid_bounds", reason: "object table address out of bounds" };
  }
  if (globalsAddr !== 0 && (globalsAddr < 64 || globalsAddr + 480 > staticMemBase)) {
    return { ok: false, code: "invalid_bounds", reason: "globals table out of dynamic memory bounds" };
  }
  if (abbrevAddr !== 0 && (abbrevAddr < 64 || abbrevAddr + 64 > bytes.length)) {
    return { ok: false, code: "invalid_bounds", reason: "abbreviation table out of bounds" };
  }

  return {
    ok: true,
    version,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
  };
}

function instantiateZmachineCore(coreSource, maxMemoryBytes = ZM_CORE_MAX_MEMORY_BYTES) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateZmachineCoreWasm(coreSource, { maxMemoryBytes });
    if (!check.ok) return check;
    coreDigest = check.digest;
  }

  let mod;
  try {
    mod = isPrecomp ? coreSource : new WebAssembly.Module(coreSource);
  } catch (err) {
    return { ok: false, code: "wasm_compile_error", reason: `WASM compile failed: ${safeErrorMessage(err)}` };
  }

  // Layer 2 defense-in-depth: confirm zero imports on compiled module.
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `Z-machine core WASM must have 0 imports, found ${imports.length}`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_error",
      reason: `WASM instantiate failed: ${safeErrorMessage(err)}`,
    };
  }

  const exportsObj = instance.exports;
  if (!(exportsObj.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "Z-machine core WASM missing exported memory" };
  }
  if (exportsObj.memory.buffer.byteLength > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `exported WASM memory ${exportsObj.memory.buffer.byteLength} exceeds ${maxMemoryBytes}`,
    };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof exportsObj[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `Z-machine core WASM missing export '${name}'` };
    }
  }
  const abiVer = exportsObj.plaza_abi_version() >>> 0;
  if (abiVer !== 1) {
    return { ok: false, code: "abi_version_mismatch", reason: `expected plaza_abi_version() === 1, got ${abiVer}` };
  }

  return {
    ok: true,
    memory: exportsObj.memory,
    exports: exportsObj,
    coreDigest,
  };
}

export function createZmachineAdapter(arg = ZMACHINE_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createZmachineAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = ZMACHINE_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;
  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createZmachineAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`);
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
      `Unknown createZmachineAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "zmachine", "Z-machine");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(ZM_FB_BYTES);

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid Z-machine core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error(
          "Invalid Z-machine core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module"
        );
      }
      const cloned = new Uint8Array(rawCore);
      const check = validateZmachineCoreWasm(cloned, { maxMemoryBytes: ZM_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) {
        throw new Error(`Invalid Z-machine core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  let core = null;
  let pinnedStoryBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadedVersion = 0;
  let loaded = false;
  let paused = false;
  let inputHistory = [];
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let lastErrorCode = null;
  let frameDirty = false;

  function decodeCoreError(code) {
    const abs = code < 0 ? -code : code;
    return CORE_ERROR_CODES[abs] || `core_error_${abs}`;
  }

  function readCycles() {
    if (!core) return 0;
    const lo = core.exports.zmachine_get_cycles() >>> 0;
    const hi = core.exports.zmachine_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  function readTextOutput() {
    if (!loaded || !core) return "";
    const ptr = core.exports.zmachine_get_text_out_ptr() >>> 0;
    const len = core.exports.zmachine_get_text_out_len() >>> 0;
    if (len === 0) return "";
    const view = sliceWasmBytes(core, ptr, len);
    if (!view) return "";
    return TEXT_DECODER.decode(view);
  }

  function syncFramebufferFromCore() {
    if (!core) {
      // Fill with default slate background (#0f172a) when unloaded
      for (let i = 0; i < rgbaOut.length; i += 4) {
        rgbaOut[i] = 0x0f;
        rgbaOut[i + 1] = 0x17;
        rgbaOut[i + 2] = 0x2a;
        rgbaOut[i + 3] = 0xff;
      }
      return false;
    }
    const ptr = core.exports.zmachine_get_fb_ptr() >>> 0;
    const len = core.exports.zmachine_get_fb_len() >>> 0;
    const view = sliceWasmBytes(core, ptr, len);
    if (!view || len !== ZM_FB_BYTES) return false;
    rgbaOut.set(view);
    return true;
  }

  function interpretRunRc(rc, t0) {
    guestMs = performance.now() - t0;
    frameMs = guestMs;
    const fc = core.exports.zmachine_get_frame_count() >>> 0;
    const fu = core.exports.zmachine_get_fuel_used() >>> 0;
    frameDirty = (core.exports.zmachine_get_frame_dirty() >>> 0) !== 0;

    if (rc === 1) {
      return { ok: true, ran: false, code: "halted", frameCount: fc, frameDirty: false };
    }
    if (rc === 2) {
      return { ok: true, ran: false, code: "waiting_for_input", frameCount: fc, frameDirty: false };
    }
    if (rc < 0) {
      const errCode = decodeCoreError(rc);
      paused = true;
      lastErrorCode = errCode;
      return {
        ok: false,
        ran: true,
        code: errCode,
        frameCount: fc,
        frameDirty,
        fuelUsed: fu,
      };
    }
    lastErrorCode = null;
    const isHalted = (core.exports.zmachine_get_halted() >>> 0) !== 0;
    return {
      ok: true,
      ran: true,
      code: isHalted ? "halted" : "waiting_for_input",
      frameCount: fc,
      frameDirty,
      fuelUsed: fu,
    };
  }

  function loadStory(bytes, meta) {
    const startMs = performance.now();
    const val = validateZmachineStory(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      profileId: descriptor.profileId,
    });
    if (!val.ok) {
      lastErrorCode = val.code;
      return val;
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
        reason:
          "Z-machine core WASM bytes must be supplied via createZmachineAdapter({ coreWasmBytes }) or load(rom, { coreWasmBytes })",
      };
    }

    const inst = instantiateZmachineCore(candidateCoreBytes, ZM_CORE_MAX_MEMORY_BYTES);
    if (!inst.ok) {
      lastErrorCode = inst.code;
      return inst;
    }

    const cloned = new Uint8Array(toBytes(bytes));
    const romPtr = inst.exports.zmachine_get_rom_ptr() >>> 0;
    const romCap = inst.exports.zmachine_get_rom_cap() >>> 0;
    if (cloned.length > romCap) {
      lastErrorCode = "rom_too_large";
      return { ok: false, code: "rom_too_large", reason: "story exceeds core ROM buffer capacity" };
    }
    const romDest = sliceWasmBytes(inst, romPtr, cloned.length);
    if (!romDest) {
      lastErrorCode = "abi_bounds_error";
      return { ok: false, code: "abi_bounds_error", reason: "failed to map core ROM buffer" };
    }
    romDest.set(cloned);

    let rc;
    try {
      rc = inst.exports.zmachine_load_rom(cloned.length);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: `zmachine_load_rom trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const errCode = decodeCoreError(rc);
      lastErrorCode = errCode;
      return { ok: false, code: errCode, reason: `Z-machine core rejected story (${errCode})` };
    }

    // Atomic commit
    core = inst;
    pinnedStoryBytes = cloned;
    loadedSha256 = val.digest;
    loadedVersion = val.version;
    loaded = true;
    paused = false;
    inputHistory = [];
    frameDirty = true;
    frameMs = 0;
    guestMs = 0;
    lastErrorCode = null;
    loadMs = performance.now() - startMs;
    return {
      ok: true,
      digest: loadedSha256,
      sizeBytes: val.sizeBytes,
      version: val.version,
      coreDigest: inst.coreDigest,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate: (bytes) =>
      validateZmachineStory(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const res = loadStory(bytes, meta);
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
      if (paused) {
        return {
          ok: true,
          ran: false,
          frameCount: core.exports.zmachine_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      const t0 = performance.now();
      let rc;
      try {
        rc = core.exports.zmachine_run_frame(maxFuel);
      } catch (err) {
        paused = true;
        lastErrorCode = "wasm_trap";
        guestMs = performance.now() - t0;
        frameMs = guestMs;
        return {
          ok: false,
          ran: true,
          code: "wasm_trap",
          reason: safeErrorMessage(err),
          frameCount: core.exports.zmachine_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      return interpretRunRc(rc, t0);
    },
    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      const t0 = performance.now();
      let rc;
      try {
        rc = core.exports.zmachine_run_frame(maxFuel);
      } catch (err) {
        paused = true;
        lastErrorCode = "wasm_trap";
        guestMs = performance.now() - t0;
        frameMs = guestMs;
        return {
          ok: false,
          ran: true,
          code: "wasm_trap",
          reason: safeErrorMessage(err),
          frameCount: core.exports.zmachine_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      return interpretRunRc(rc, t0);
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.zmachine_get_frame_count() >>> 0 };
    },
    setInput(mask) {
      if (core) core.exports.zmachine_set_input(mask >>> 0);
    },
    keyDown() {
      return false;
    },
    keyUp() {
      return false;
    },
    sendText(line) {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no story loaded" };
      }
      if (typeof line !== "string") {
        return { ok: false, code: "invalid_input", reason: "text input must be a string" };
      }
      if (paused) {
        return { ok: false, code: "paused", reason: "VM is paused" };
      }
      if ((core.exports.zmachine_get_waiting_for_input() >>> 0) === 0) {
        return { ok: false, code: "not_waiting", reason: "VM is not awaiting line input" };
      }
      const clean = line.replace(/\r?\n/g, "").toLowerCase();
      const cappedStr = clean.slice(0, ZM_MAX_INPUT_LINE_CHARS);
      if (inputHistory.length >= ZM_MAX_INPUT_HISTORY) {
        inputHistory.shift();
      }
      inputHistory.push(cappedStr);

      const inPtr = core.exports.zmachine_get_text_in_ptr() >>> 0;
      const inCap = core.exports.zmachine_get_text_in_cap() >>> 0;
      const writeLen = Math.min(cappedStr.length, inCap);
      const inView = sliceWasmBytes(core, inPtr, writeLen);
      if (!inView) {
        lastErrorCode = "abi_bounds_error";
        return { ok: false, code: "abi_bounds_error", reason: "failed to map core input buffer" };
      }
      for (let i = 0; i < writeLen; i++) {
        inView[i] = cappedStr.charCodeAt(i) & 0x7f;
      }

      const t0 = performance.now();
      let rc;
      try {
        rc = core.exports.zmachine_send_text(writeLen, maxFuel);
      } catch (err) {
        paused = true;
        lastErrorCode = "wasm_trap";
        guestMs = performance.now() - t0;
        frameMs = guestMs;
        return {
          ok: false,
          ran: true,
          code: "wasm_trap",
          reason: safeErrorMessage(err),
          frameCount: core.exports.zmachine_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      return interpretRunRc(rc, t0);
    },
    getFrame() {
      syncFramebufferFromCore();
      return {
        width: ZM_PREVIEW_WIDTH,
        height: ZM_PREVIEW_HEIGHT,
        rgba: rgbaOut,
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
      if (!loaded || !core || !pinnedStoryBytes) {
        return { ok: false, code: "not_loaded", reason: "no story pinned to reset" };
      }
      core.exports.zmachine_reset();
      paused = false;
      inputHistory = [];
      frameDirty = true;
      frameMs = 0;
      guestMs = 0;
      lastErrorCode = null;
      return {
        ok: true,
        digest: loadedSha256,
        sizeBytes: pinnedStoryBytes.length,
        version: loadedVersion,
      };
    },
    eject() {
      core = null;
      pinnedStoryBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loadedVersion = 0;
      loaded = false;
      paused = false;
      inputHistory = [];
      frameDirty = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active story to snapshot" };
      }
      const stateLen = core.exports.zmachine_save_state() >>> 0;
      const statePtr = core.exports.zmachine_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        lastErrorCode = "snapshot_failed";
        return { ok: false, code: "snapshot_failed", reason: "Z-machine core failed to serialize state" };
      }
      const stateCopy = new Uint8Array(stateView);
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          stateBase64: bytesToBase64(stateCopy),
          stateSha256: sha256Hex(stateCopy),
          paused,
          inputHistory: [...inputHistory],
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching story before restoring" };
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
        return { ok: false, code: "unsupported_state_version", reason: "unsupported Z-machine save version" };
      }
      const p = envelope.payload;
      if (
        !p ||
        typeof p !== "object" ||
        typeof p.stateBase64 !== "string" ||
        typeof p.stateSha256 !== "string" ||
        typeof p.paused !== "boolean" ||
        !Array.isArray(p.inputHistory) ||
        !p.inputHistory.every((h) => typeof h === "string")
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save payload invalid" };
      }
      let nextState;
      try {
        nextState = base64ToBytes(p.stateBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in Z-machine save payload" };
      }
      if (sha256Hex(nextState) !== p.stateSha256) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save stateSha256 mismatch" };
      }

      const statePtr = core.exports.zmachine_get_state_ptr() >>> 0;
      const stateDest = sliceWasmBytes(core, statePtr, nextState.length);
      if (!stateDest) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save state exceeds core state buffer" };
      }
      stateDest.set(nextState);

      let rc;
      try {
        rc = core.exports.zmachine_load_state(nextState.length);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `zmachine_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `Z-machine core rejected save state (${errCode})` };
      }

      paused = p.paused;
      inputHistory = p.inputHistory
        .slice(-ZM_MAX_INPUT_HISTORY)
        .map((h) => h.slice(0, ZM_MAX_INPUT_LINE_CHARS));
      frameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      const isHalted = !loaded || !core || (core.exports.zmachine_get_halted() >>> 0) !== 0 || paused;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: core ? core.exports.zmachine_get_frame_count() >>> 0 : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: 0,
        budgetMisses: 0,
        fuelUsed: core ? core.exports.zmachine_get_fuel_used() >>> 0 : 0,
        memBytes: core ? core.exports.zmachine_get_mem_len() >>> 0 : 0,
        cycles: readCycles(),
        pc: core ? core.exports.zmachine_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: isHalted,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "turn",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getTextOutput: () => readTextOutput(),
    getInputHistory: () => Object.freeze([...inputHistory]),
    isWaitingForInput: () => Boolean(loaded && core && (core.exports.zmachine_get_waiting_for_input() >>> 0) !== 0),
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
          regions: [],
        };
      }
      const memLen = core.exports.zmachine_get_mem_len() >>> 0;
      const staticMemBase = core.exports.zmachine_get_static_mem_base() >>> 0;
      const staticBase = Math.min(staticMemBase, memLen);
      const sp = core.exports.zmachine_get_sp() >>> 0;
      return {
        pc: core.exports.zmachine_get_pc() >>> 0,
        sp,
        registers: {
          version: core.exports.zmachine_get_version() >>> 0,
          callDepth: core.exports.zmachine_get_call_depth() >>> 0,
          evalStackLen: sp,
          staticMemBase,
          globalsAddr: core.exports.zmachine_get_globals_addr() >>> 0,
          objTableAddr: core.exports.zmachine_get_obj_table_addr() >>> 0,
          dictAddr: core.exports.zmachine_get_dict_addr() >>> 0,
          rngState: core.exports.zmachine_get_rng_state() >>> 0,
        },
        flags: {
          waitingForInput: (core.exports.zmachine_get_waiting_for_input() >>> 0) !== 0,
          halted: (core.exports.zmachine_get_halted() >>> 0) !== 0,
          paused,
        },
        cycleCount: readCycles(),
        frameCount: core.exports.zmachine_get_frame_count() >>> 0,
        memorySize: memLen,
        regions: [
          { name: "header", offset: 0x0000, size: Math.min(64, memLen) },
          { name: "dynamic_mem", offset: 0x0000, size: staticBase },
          { name: "static_high_mem", offset: staticBase, size: Math.max(0, memLen - staticBase) },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const totalSize = core.exports.zmachine_get_mem_len() >>> 0;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      const memPtr = core.exports.zmachine_get_mem_ptr() >>> 0;
      const memView = sliceWasmBytes(core, memPtr, totalSize);
      if (!memView) return new Uint8Array(0);
      return memView.slice(start, end);
    },
    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      const totalSize = core.exports.zmachine_get_mem_len() >>> 0;
      if (offset < 0 || offset >= totalSize) return false;
      try {
        const memPtr = core.exports.zmachine_get_mem_ptr() >>> 0;
        const view = sliceWasmBytes(core, memPtr + offset, 1);
        if (!view) return false;
        view[0] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },
    getVramSnapshot() {
      if (loaded && core) {
        syncFramebufferFromCore();
      }
      return {
        width: ZM_PREVIEW_WIDTH,
        height: ZM_PREVIEW_HEIGHT,
        pixels: loaded && core ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "zmachine",
    "Z-machine",
    ZMACHINE_SYSTEM_DESCRIPTOR
  );
  const coreWasmModule =
    extraOpts &&
    typeof extraOpts === "object" &&
    !Array.isArray(extraOpts) &&
    "coreWasmModule" in extraOpts &&
    extraOpts.coreWasmModule !== undefined
      ? extraOpts.coreWasmModule
      : options &&
          typeof options === "object" &&
          !Array.isArray(options) &&
          "coreWasmModule" in options &&
          options.coreWasmModule !== undefined
        ? options.coreWasmModule
        : undefined;
  const coreWasmBytes =
    extraOpts &&
    typeof extraOpts === "object" &&
    !Array.isArray(extraOpts) &&
    "coreWasmBytes" in extraOpts &&
    extraOpts.coreWasmBytes !== undefined
      ? extraOpts.coreWasmBytes
      : options &&
          typeof options === "object" &&
          !Array.isArray(options) &&
          "coreWasmBytes" in options &&
          options.coreWasmBytes !== undefined
        ? options.coreWasmBytes
        : undefined;
  if (coreWasmModule !== undefined) {
    return createZmachineAdapter({
      systemDescriptor: descriptor,
      coreWasmModule,
    });
  }
  if (coreWasmBytes !== undefined) {
    return createZmachineAdapter({
      systemDescriptor: descriptor,
      coreWasmBytes,
    });
  }
  return createZmachineAdapter(descriptor);
}
