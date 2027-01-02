// Clean-room bounded Glulx (v2/v3) & Blorb WASM-backed adapter (Contract #1-#4).
//
// Executes Glulx v2/v3 (.ulx, .gblorb, .blb) stories inside an import-free
// Zig 0.16.0 wasm32-freestanding core (plaza_abi_version() -> 1) implemented
// strictly from the public Glulx specification with mediated default-deny Glk.
// Zero ambient node:fs imports.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const GLULX_MAX_ROM_BYTES = 2_097_152;
export const GLULX_MAX_MEMORY_BYTES = 4_194_304;
export const GLULX_CORE_MAX_MEMORY_BYTES = 24 * 1024 * 1024; // 24 MiB linear WASM memory cap
export const GLULX_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const GLULX_PAGE_BYTES = 65_536;
export const GLULX_DEFAULT_FUEL_PER_TURN = 100_000;
export const GLULX_MAX_CALL_DEPTH = 64;
export const GLULX_MAX_OUTPUT_CHARS = 65_536;
export const GLULX_MAX_INPUT_HISTORY = 256;
export const GLULX_MAX_INPUT_LINE_CHARS = 1024;
export const GLULX_MAX_ARGC = 256;
export const GLULX_MAX_WINDOWS = 64;
export const GLULX_PREVIEW_WIDTH = 320;
export const GLULX_PREVIEW_HEIGHT = 200;
export const GLULX_FB_BYTES = GLULX_PREVIEW_WIDTH * GLULX_PREVIEW_HEIGHT * 4;
export const GLULX_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/glulx/core/glulx_core.wasm", import.meta.url)
    : null;

export const GLULX_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "glulx",
  profileId: "glulx-v3",
  displayName: "Glulx 32-bit VM",
  runtimeId: "glulx",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Glulx",
    tier: "clean-room-subset",
    guestFormat: "Glulx story / Blorb archive (.ulx, .gblorb, .blb)",
    scope:
      "Clean-room 32-bit Glulx v2/v3 bytecode interpreter with default-deny mediated Glk text-buffer subset (line input, text output, gestalt, select, exit; file/sound/external Glk selectors denied). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/glulx.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/glulx.mjs",
  status: "active",
  extensions: [".ulx", ".gblorb", ".blb"],
  limits: {
    maxRomBytes: GLULX_MAX_ROM_BYTES,
    maxMemoryBytes: GLULX_MAX_MEMORY_BYTES,
    maxFuelPerFrame: GLULX_DEFAULT_FUEL_PER_TURN,
    targetHz: 60,
    width: GLULX_PREVIEW_WIDTH,
    height: GLULX_PREVIEW_HEIGHT,
  },
  capabilities: {
    display: "text-stream",
    displayFormat: "glk-text-preview",
    input: ["keyboard-text"],
    stepMode: "turn",
    audio: "none",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/erkyrath/quixe/tree/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
    revision: "d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
    vendorUrl: "https://github.com/developing-today-vendored/quixe/tree/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f",
    licenseUrl: "https://github.com/erkyrath/quixe/blob/d1710c27b0ac293d40bc67cb1b3de38c1ef7fa9f/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/glulx.json",
  },
  cabinetRoute: "/try/system/glulx/",
});

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "truncated_header",
  2: "rom_too_large",
  3: "bad_magic",
  4: "unsupported_version",
  5: "invalid_bounds",
  6: "invalid_blorb",
  7: "missing_glul_chunk",
  8: "invalid_payload",
  9: "invalid_payload_size",
  10: "fuel_exhausted",
  11: "stack_overflow",
  12: "stack_underflow",
  13: "call_stack_overflow",
  14: "invalid_function_address",
  15: "invalid_function_type",
  16: "unsupported_local_type",
  17: "unterminated_locals",
  18: "invalid_addr_mode",
  19: "invalid_store_mode",
  20: "invalid_argc",
  21: "unimplemented_opcode",
  22: "not_waiting",
  23: "not_loaded",
});

const REQUIRED_CORE_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "glulx_reset",
  "glulx_load_rom",
  "glulx_step_instruction",
  "glulx_run_frame",
  "glulx_set_input",
  "glulx_send_text",
  "glulx_render_preview",
  "glulx_get_fb_ptr",
  "glulx_get_fb_len",
  "glulx_get_rom_ptr",
  "glulx_get_rom_cap",
  "glulx_get_mem_ptr",
  "glulx_get_mem_len",
  "glulx_get_stack_ptr",
  "glulx_get_stack_len",
  "glulx_get_text_out_ptr",
  "glulx_get_text_out_len",
  "glulx_get_text_in_ptr",
  "glulx_get_text_in_cap",
  "glulx_get_glk_denials_ptr",
  "glulx_get_glk_denials_count",
  "glulx_get_glk_denials_total",
  "glulx_get_windows_count",
  "glulx_get_state_ptr",
  "glulx_get_state_len",
  "glulx_save_state",
  "glulx_load_state",
  "glulx_get_pc",
  "glulx_get_sp",
  "glulx_get_fp",
  "glulx_get_va",
  "glulx_get_locals_pos",
  "glulx_get_call_depth",
  "glulx_get_ram_start",
  "glulx_get_iosys_mode",
  "glulx_get_active_win",
  "glulx_read_byte",
  "glulx_get_cycles",
  "glulx_get_cycles_hi",
  "glulx_get_frame_count",
  "glulx_get_fuel_used",
  "glulx_get_waiting_for_input",
  "glulx_get_halted",
  "glulx_get_last_error",
  "glulx_get_frame_dirty",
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
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

function ascii4(bytes, offset) {
  return String.fromCharCode(
    bytes[offset],
    bytes[offset + 1],
    bytes[offset + 2],
    bytes[offset + 3]
  );
}

function readU32BE(bytes, offset) {
  return (
    ((bytes[offset] << 24) |
      (bytes[offset + 1] << 16) |
      (bytes[offset + 2] << 8) |
      bytes[offset + 3]) >>>
    0
  );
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
 * Pure-JS pre-compile validator for the Glulx WASM core binary.
 */
export function validateGlulxCoreWasm(
  input,
  { maxMemoryBytes = GLULX_CORE_MAX_MEMORY_BYTES, maxCoreBytes = GLULX_MAX_CORE_WASM_BYTES } = {}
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

  const maxPages = Math.floor(maxMemoryBytes / GLULX_PAGE_BYTES);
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
        reason: "Glulx core WASM must not contain an import section (section 2)",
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

function extractGlulFromBlorb(bytes, maxRomBytes) {
  if (bytes.length < 12) {
    return { ok: false, code: "invalid_blorb", reason: "Blorb container shorter than 12 bytes" };
  }
  const declaredSize = readU32BE(bytes, 4);
  if (declaredSize < 4 || declaredSize + 8 > bytes.length) {
    return { ok: false, code: "invalid_blorb", reason: "Blorb FORM length exceeds container size" };
  }
  if (ascii4(bytes, 8) !== "IFRS") {
    return { ok: false, code: "invalid_blorb", reason: "Blorb form type is not IFRS" };
  }
  const end = declaredSize + 8;
  let pos = 12;
  let chunksSeen = 0;
  while (pos + 8 <= end && chunksSeen < 1024) {
    const id = ascii4(bytes, pos);
    const len = readU32BE(bytes, pos + 4);
    const dataStart = pos + 8;
    const dataEnd = dataStart + len;
    if (dataEnd > end) {
      return { ok: false, code: "invalid_blorb", reason: `Blorb chunk '${id}' exceeds FORM bounds` };
    }
    if (id === "GLUL") {
      if (len > maxRomBytes) {
        return {
          ok: false,
          code: "rom_too_large",
          reason: `Blorb GLUL chunk size ${len} exceeds limit ${maxRomBytes}`,
        };
      }
      return { ok: true, glul: bytes.subarray(dataStart, dataEnd), container: "gblorb" };
    }
    pos = dataEnd + (len & 1);
    chunksSeen += 1;
  }
  return { ok: false, code: "missing_glul_chunk", reason: "Blorb container has no GLUL chunk" };
}

/**
 * Validate a Glulx (.ulx) or Blorb (.gblorb) story file strictly.
 */
export function validateGlulxStory(
  input,
  {
    maxRomBytes = GLULX_MAX_ROM_BYTES,
    maxMemoryBytes = GLULX_MAX_MEMORY_BYTES,
    profileId = GLULX_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  const rawBytes = toBytes(input);
  if (!rawBytes) {
    return { ok: false, code: "invalid_input", reason: "story bytes must be Uint8Array or ArrayBuffer" };
  }
  if (rawBytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Glulx file size ${rawBytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (rawBytes.length < 12) {
    return { ok: false, code: "truncated_header", reason: "Glulx binary shorter than minimum header" };
  }

  let story = rawBytes;
  let container = "ulx";
  if (ascii4(rawBytes, 0) === "FORM") {
    const ext = extractGlulFromBlorb(rawBytes, maxRomBytes);
    if (!ext.ok) return ext;
    story = ext.glul;
    container = ext.container;
  }

  if (story.length < 36) {
    return { ok: false, code: "truncated_header", reason: "Glulx header shorter than 36 bytes" };
  }
  if (ascii4(story, 0) !== "Glul") {
    return { ok: false, code: "bad_magic", reason: "Glulx magic bytes must be 'Glul'" };
  }
  const version = readU32BE(story, 4);
  const major = version >>> 16;
  if (major !== 2 && major !== 3) {
    return {
      ok: false,
      code: "unsupported_version",
      reason: `unsupported Glulx major version ${major}; only v2 and v3 are supported`,
    };
  }
  const ramStart = readU32BE(story, 8);
  const extStart = readU32BE(story, 12);
  const endMem = readU32BE(story, 16);
  const stackSize = readU32BE(story, 20);
  const startFunc = readU32BE(story, 24);

  if (ramStart < 256 || (ramStart & 0xff) !== 0) {
    return { ok: false, code: "invalid_bounds", reason: "RAMSTART must be >= 256 and 256-byte aligned" };
  }
  if (extStart < ramStart || (extStart & 0xff) !== 0 || extStart > story.length) {
    return { ok: false, code: "invalid_bounds", reason: "EXTSTART out of bounds or unaligned" };
  }
  if (endMem < extStart || (endMem & 0xff) !== 0 || endMem > maxMemoryBytes) {
    return { ok: false, code: "invalid_bounds", reason: "ENDMEM out of bounds, unaligned, or exceeds maxMemoryBytes" };
  }
  if (stackSize < 256 || (stackSize & 0xff) !== 0 || stackSize > maxMemoryBytes) {
    return { ok: false, code: "invalid_bounds", reason: "STACKSIZE must be >= 256, 256-byte aligned, and within limit" };
  }
  if (startFunc < 36 || startFunc >= story.length) {
    return { ok: false, code: "invalid_bounds", reason: "STARTFUNC out of story bounds" };
  }

  return {
    ok: true,
    version,
    major,
    container,
    ramStart,
    extStart,
    endMem,
    stackSize,
    startFunc,
    digest: sha256Hex(rawBytes),
    sizeBytes: rawBytes.length,
    storyOffset: container === "gblorb" ? story.byteOffset - rawBytes.byteOffset : 0,
    storyLength: story.length,
    profileId,
  };
}

function instantiateGlulxCore(coreSource, maxMemoryBytes = GLULX_CORE_MAX_MEMORY_BYTES) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateGlulxCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `Glulx core WASM must have 0 imports, found ${imports.length}`,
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
    return { ok: false, code: "missing_memory_export", reason: "Glulx core WASM missing exported memory" };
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
      return { ok: false, code: "missing_export", reason: `Glulx core WASM missing export '${name}'` };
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

export function createGlulxAdapter(arg = GLULX_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createGlulxAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = GLULX_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let providedCoreBytes = undefined;
  if ("coreWasmModule" in arg || "coreWasmBytes" in arg || "systemDescriptor" in arg) {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createGlulxAdapter option '${key}' (allowed: systemDescriptor, coreWasmBytes, coreWasmModule)`);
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
      `Unknown createGlulxAdapter option(s): ${keys.length ? keys.join(", ") : "(empty object)"}`
    );
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "glulx", "Glulx");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(GLULX_FB_BYTES);

  let defaultCoreBytes = null;
  if (hasProvidedCoreBytes) {
    if (providedCoreBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(providedCoreBytes).length !== 0) {
        throw new Error("Invalid Glulx core WASM (imports_forbidden): module must have 0 imports");
      }
      defaultCoreBytes = providedCoreBytes;
    } else {
      const rawCore = toBytes(providedCoreBytes);
      if (!rawCore) {
        throw new Error("Invalid Glulx core WASM (invalid_input): coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module");
      }
      const cloned = new Uint8Array(rawCore);
      const check = validateGlulxCoreWasm(cloned, { maxMemoryBytes: GLULX_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) {
        throw new Error(`Invalid Glulx core WASM (${check.code}): ${check.reason}`);
      }
      defaultCoreBytes = cloned;
    }
  }

  let core = null;
  let pinnedRawBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadedContainer = "ulx";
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
    const lo = core.exports.glulx_get_cycles() >>> 0;
    const hi = core.exports.glulx_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  function readTextOutput() {
    if (!loaded || !core) return "";
    const ptr = core.exports.glulx_get_text_out_ptr() >>> 0;
    const len = core.exports.glulx_get_text_out_len() >>> 0;
    if (len === 0) return "";
    const view = sliceWasmBytes(core, ptr, len);
    if (!view) return "";
    return TEXT_DECODER.decode(view);
  }

  function syncFramebufferFromCore() {
    if (!core) {
      for (let i = 0; i < rgbaOut.length; i += 4) {
        rgbaOut[i] = 0x11;
        rgbaOut[i + 1] = 0x18;
        rgbaOut[i + 2] = 0x27;
        rgbaOut[i + 3] = 0xff;
      }
      return false;
    }
    const ptr = core.exports.glulx_get_fb_ptr() >>> 0;
    const len = core.exports.glulx_get_fb_len() >>> 0;
    const view = sliceWasmBytes(core, ptr, len);
    if (!view || len !== GLULX_FB_BYTES) return false;
    rgbaOut.set(view);
    return true;
  }

  function interpretRunRc(rc, t0) {
    guestMs = performance.now() - t0;
    frameMs = guestMs;
    const fc = core.exports.glulx_get_frame_count() >>> 0;
    const fu = core.exports.glulx_get_fuel_used() >>> 0;
    frameDirty = (core.exports.glulx_get_frame_dirty() >>> 0) !== 0;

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
    const isHalted = (core.exports.glulx_get_halted() >>> 0) !== 0;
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
    const val = validateGlulxStory(bytes, {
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
          "Glulx core WASM bytes must be supplied via createGlulxAdapter({ coreWasmBytes }) or load(rom, { coreWasmBytes })",
      };
    }

    // Fresh instance per load() guarantees 100% atomicity if STARTFUNC fails.
    const inst = instantiateGlulxCore(candidateCoreBytes, GLULX_CORE_MAX_MEMORY_BYTES);
    if (!inst.ok) {
      lastErrorCode = inst.code;
      return inst;
    }

    const clonedRaw = new Uint8Array(toBytes(bytes));
    const romPtr = inst.exports.glulx_get_rom_ptr() >>> 0;
    const romCap = inst.exports.glulx_get_rom_cap() >>> 0;
    if (clonedRaw.length > romCap) {
      lastErrorCode = "rom_too_large";
      return { ok: false, code: "rom_too_large", reason: "story exceeds core ROM buffer capacity" };
    }
    const romDest = sliceWasmBytes(inst, romPtr, clonedRaw.length);
    if (!romDest) {
      lastErrorCode = "abi_bounds_error";
      return { ok: false, code: "abi_bounds_error", reason: "failed to map core ROM buffer" };
    }
    romDest.set(clonedRaw);

    let rc;
    try {
      rc = inst.exports.glulx_load_rom(clonedRaw.length);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: `glulx_load_rom trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const errCode = decodeCoreError(rc);
      lastErrorCode = errCode;
      return { ok: false, code: errCode, reason: `Glulx STARTFUNC/load failed: ${errCode}` };
    }

    // Atomic commit
    core = inst;
    pinnedRawBytes = clonedRaw;
    loadedSha256 = val.digest;
    loadedContainer = val.container;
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
      container: val.container,
      version: val.version,
      coreDigest: inst.coreDigest,
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate: (bytes) =>
      validateGlulxStory(bytes, {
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
          frameCount: core.exports.glulx_get_frame_count() >>> 0,
          frameDirty: false,
        };
      }
      const t0 = performance.now();
      let rc;
      try {
        rc = core.exports.glulx_run_frame(maxFuel);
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
          frameCount: core.exports.glulx_get_frame_count() >>> 0,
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
        rc = core.exports.glulx_run_frame(maxFuel);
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
          frameCount: core.exports.glulx_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      return interpretRunRc(rc, t0);
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: core.exports.glulx_get_frame_count() >>> 0 };
    },
    setInput(mask) {
      if (core) core.exports.glulx_set_input(mask >>> 0);
    },
    keyDown() {
      return false;
    },
    keyUp() {
      return false;
    },
    sendText(line) {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no Glulx story loaded" };
      }
      if (typeof line !== "string") {
        return { ok: false, code: "invalid_input", reason: "text input must be a string" };
      }
      if (paused) {
        return { ok: false, code: "paused", reason: "VM is paused" };
      }
      if ((core.exports.glulx_get_waiting_for_input() >>> 0) === 0) {
        return { ok: false, code: "not_waiting", reason: "VM is not awaiting Glk input" };
      }
      const clean = line.replace(/\r?\n/g, "");
      const cappedStr = clean.slice(0, GLULX_MAX_INPUT_LINE_CHARS);
      if (inputHistory.length >= GLULX_MAX_INPUT_HISTORY) inputHistory.shift();
      inputHistory.push(cappedStr);

      const inPtr = core.exports.glulx_get_text_in_ptr() >>> 0;
      const inCap = core.exports.glulx_get_text_in_cap() >>> 0;
      const writeLen = Math.min(cappedStr.length, inCap);
      const inView = sliceWasmBytes(core, inPtr, writeLen);
      if (!inView) {
        lastErrorCode = "abi_bounds_error";
        return { ok: false, code: "abi_bounds_error", reason: "failed to map core input buffer" };
      }
      for (let i = 0; i < writeLen; i++) {
        inView[i] = cappedStr.charCodeAt(i) & 0xff;
      }

      const t0 = performance.now();
      let rc;
      try {
        rc = core.exports.glulx_send_text(writeLen, maxFuel);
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
          frameCount: core.exports.glulx_get_frame_count() >>> 0,
          frameDirty,
        };
      }
      return interpretRunRc(rc, t0);
    },
    getFrame() {
      syncFramebufferFromCore();
      return {
        width: GLULX_PREVIEW_WIDTH,
        height: GLULX_PREVIEW_HEIGHT,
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
      if (!loaded || !core || !pinnedRawBytes) {
        return { ok: false, code: "not_loaded", reason: "no story pinned to reset" };
      }
      core.exports.glulx_reset();
      paused = false;
      inputHistory = [];
      frameDirty = true;
      frameMs = 0;
      guestMs = 0;
      lastErrorCode = null;
      return {
        ok: true,
        digest: loadedSha256,
        sizeBytes: pinnedRawBytes.length,
        container: loadedContainer,
        version: loadedVersion,
      };
    },
    eject() {
      core = null;
      pinnedRawBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loadedContainer = "ulx";
      loadedVersion = 0;
      loaded = false;
      paused = false;
      inputHistory = [];
      frameDirty = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active Glulx story to snapshot" };
      }
      const stateLen = core.exports.glulx_save_state() >>> 0;
      const statePtr = core.exports.glulx_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen);
      if (!stateView || stateLen === 0) {
        lastErrorCode = "snapshot_failed";
        return { ok: false, code: "snapshot_failed", reason: "Glulx core failed to serialize state" };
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
          windowsCount: core.exports.glulx_get_windows_count() >>> 0,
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
        return { ok: false, code: "unsupported_state_version", reason: "unsupported Glulx save version" };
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
        return { ok: false, code: "invalid_payload", reason: "Glulx save payload invalid" };
      }
      let nextState;
      try {
        nextState = base64ToBytes(p.stateBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in Glulx save payload" };
      }
      if (sha256Hex(nextState) !== p.stateSha256) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Glulx save stateSha256 mismatch" };
      }

      const statePtr = core.exports.glulx_get_state_ptr() >>> 0;
      const stateDest = sliceWasmBytes(core, statePtr, nextState.length);
      if (!stateDest) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Glulx save state exceeds core state buffer" };
      }
      stateDest.set(nextState);

      let rc;
      try {
        rc = core.exports.glulx_load_state(nextState.length);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `glulx_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        const errCode = decodeCoreError(rc);
        lastErrorCode = errCode;
        return { ok: false, code: errCode, reason: `Glulx core rejected save state (${errCode})` };
      }

      paused = p.paused;
      inputHistory = p.inputHistory
        .slice(-GLULX_MAX_INPUT_HISTORY)
        .map((h) => h.slice(0, GLULX_MAX_INPUT_LINE_CHARS));
      frameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      const isHalted = !loaded || !core || (core.exports.glulx_get_halted() >>> 0) !== 0 || paused;
      const memLen = core ? core.exports.glulx_get_mem_len() >>> 0 : 0;
      const stackLen = core ? core.exports.glulx_get_stack_len() >>> 0 : 0;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: core ? core.exports.glulx_get_frame_count() >>> 0 : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: 0,
        budgetMisses: 0,
        fuelUsed: core ? core.exports.glulx_get_fuel_used() >>> 0 : 0,
        memBytes: memLen + stackLen,
        cycles: readCycles(),
        pc: core ? core.exports.glulx_get_pc() >>> 0 : 0,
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
    isWaitingForInput: () => Boolean(loaded && core && (core.exports.glulx_get_waiting_for_input() >>> 0) !== 0),
    getGlkDenials() {
      if (!loaded || !core) {
        return Object.freeze({ total: 0, bySelector: Object.freeze({}) });
      }
      const total = core.exports.glulx_get_glk_denials_total() >>> 0;
      const count = core.exports.glulx_get_glk_denials_count() >>> 0;
      const ptr = core.exports.glulx_get_glk_denials_ptr() >>> 0;
      const bySelector = Object.create(null);
      if (count > 0) {
        const view = sliceWasmBytes(core, ptr, count * 8);
        if (view) {
          const dv = new DataView(view.buffer, view.byteOffset, view.byteLength);
          for (let i = 0; i < count; i++) {
            const sel = dv.getUint32(i * 8, true);
            const cnt = dv.getUint32(i * 8 + 4, true);
            bySelector[`0x${sel.toString(16)}`] = cnt;
          }
        }
      }
      return Object.freeze({
        total,
        bySelector: Object.freeze(bySelector),
      });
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
          regions: [],
        };
      }
      const memLen = core.exports.glulx_get_mem_len() >>> 0;
      const ramStart = Math.min(core.exports.glulx_get_ram_start() >>> 0, memLen);
      const sp = core.exports.glulx_get_sp() >>> 0;
      return {
        pc: core.exports.glulx_get_pc() >>> 0,
        sp,
        registers: {
          SP: sp,
          FP: core.exports.glulx_get_fp() >>> 0,
          VA: core.exports.glulx_get_va() >>> 0,
          localsPos: core.exports.glulx_get_locals_pos() >>> 0,
          callDepth: core.exports.glulx_get_call_depth() >>> 0,
          ramStart: core.exports.glulx_get_ram_start() >>> 0,
          iosysMode: core.exports.glulx_get_iosys_mode() >>> 0,
          activeWin: core.exports.glulx_get_active_win() >>> 0,
        },
        flags: {
          waitingForInput: (core.exports.glulx_get_waiting_for_input() >>> 0) !== 0,
          halted: (core.exports.glulx_get_halted() >>> 0) !== 0,
          paused,
        },
        cycleCount: readCycles(),
        frameCount: core.exports.glulx_get_frame_count() >>> 0,
        memorySize: memLen,
        regions: [
          { name: "rom", offset: 0, size: ramStart },
          { name: "ram", offset: ramStart, size: Math.max(0, memLen - ramStart) },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const totalSize = core.exports.glulx_get_mem_len() >>> 0;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      const memPtr = core.exports.glulx_get_mem_ptr() >>> 0;
      const memView = sliceWasmBytes(core, memPtr, totalSize);
      if (!memView) return new Uint8Array(0);
      return memView.slice(start, end);
    },
    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      const totalSize = core.exports.glulx_get_mem_len() >>> 0;
      if (offset < 0 || offset >= totalSize) return false;
      try {
        const memPtr = core.exports.glulx_get_mem_ptr() >>> 0;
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
        width: GLULX_PREVIEW_WIDTH,
        height: GLULX_PREVIEW_HEIGHT,
        pixels: loaded && core ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "glulx",
    "Glulx",
    GLULX_SYSTEM_DESCRIPTOR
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
    return createGlulxAdapter({
      systemDescriptor: descriptor,
      coreWasmModule,
    });
  }
  if (coreWasmBytes !== undefined) {
    return createGlulxAdapter({
      systemDescriptor: descriptor,
      coreWasmBytes,
    });
  }
  return createGlulxAdapter(descriptor);
}
