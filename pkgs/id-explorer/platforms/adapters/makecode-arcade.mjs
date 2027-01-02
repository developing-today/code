// Clean-room bounded Arcade Block Simulator adapter backed by an import-free
// Zig 0.16.0 wasm32-freestanding core (Contract #3 + #4, Epic #31813, #31707).
//
// Compatible offline subset inspired by the public arcade simulator model
// (upstream microsoft/pxt-arcade, MIT). Independent clean-room implementation;
// NOT affiliated with, endorsed by, or sponsored by Microsoft or MakeCode.
//
// All bundle JSON parsing, AST execution, sprite physics/collision, 160x120
// 4bpp rendering + RGBA8888 compositing, xorshift32 RNG, proportional GPU fuel,
// and muted audio metadata ring execute inside `makecode_arcade_core.wasm`
// (plaza_abi_version() === 1). Zero host WASM imports, zero JS simulation
// fallback, zero ambient FS/net/DOM/wall-clock APIs.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const ARCADE_SCHEMA = "id.arcade-bundle/v1";
export const ARCADE_WIDTH = 160;
export const ARCADE_HEIGHT = 120;
export const ARCADE_PIXELS = ARCADE_WIDTH * ARCADE_HEIGHT;
export const ARCADE_FB_BYTES = ARCADE_PIXELS * 4; // 76,800
export const ARCADE_MAX_BYTES = 524_288; // 512 KiB
export const ARCADE_MAX_DEPTH = 32;
export const ARCADE_MAX_SPRITES = 64;
export const ARCADE_MAX_SPRITE_DIM = 64;
export const ARCADE_MAX_EXPR_DEPTH = 24;
export const ARCADE_MAX_CALL_DEPTH = 32;
export const ARCADE_MAX_VARS = 256;
export const ARCADE_DEFAULT_FUEL_PER_FRAME = 50_000;
export const ARCADE_CORE_MAX_MEMORY_BYTES = 4 * 1024 * 1024; // 4 MiB (64 WASM pages)
export const ARCADE_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const ARCADE_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/makecode-arcade/core/makecode_arcade_core.wasm", import.meta.url)
    : null;

const WASM_PAGE_BYTES = 65536;
const AUDIO_EVENT_BYTES = 24;
const STATE_MAGIC = 0x4d4b4331; // "MKC1"
const STATE_VERSION = 1;
const STATE_HEADER_LEN = 64;
const MAX_VARS_JSON_LEN = 262_144;
const MAX_ENTITIES_JSON_LEN = 262_144;
const MAX_FB_B64_LEN = Math.ceil(ARCADE_PIXELS / 3) * 4;
const MAX_ERROR_CODE_LEN = 64;
const BUDGET_MS = 1000 / 30;

export const MAKECODE_ARCADE_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "makecode-arcade",
  profileId: "pxt-arcade-subset-v1",
  displayName: "Arcade Block Simulator (compatible subset)",
  runtimeId: "arcade-sim-cleanroom",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "MakeCode Arcade",
    tier: "clean-room-subset",
    guestFormat: "Offline Arcade Block Simulator bundle (.mkcd, schema id.arcade-bundle/v1)",
    scope:
      "Clean-room strictly offline JSON bundle subset (id.arcade-bundle/v1, 160x120 16-color, event-driven WebAudio tone synthesis); not affiliated with Microsoft/MakeCode and does not execute TypeScript, UF2, or PNG carts. Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/makecode-arcade.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/makecode-arcade.mjs",
  status: "experimental",
  extensions: [".mkcd"],
  limits: {
    maxRomBytes: ARCADE_MAX_BYTES,
    maxMemoryBytes: ARCADE_MAX_BYTES,
    maxFuelPerFrame: ARCADE_DEFAULT_FUEL_PER_FRAME,
    targetHz: 30,
    width: ARCADE_WIDTH,
    height: ARCADE_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-1", "keyboard"],
    stepMode: "frame",
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/microsoft/pxt-arcade/tree/29da381f035c6e5278de0ee89469629e3543e1f7",
    revision: "29da381f035c6e5278de0ee89469629e3543e1f7",
    vendorUrl: "https://github.com/developing-today-vendored/makecode-pxt-arcade/tree/29da381f035c6e5278de0ee89469629e3543e1f7",
    licenseUrl: "https://github.com/microsoft/pxt-arcade/blob/29da381f035c6e5278de0ee89469629e3543e1f7/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/makecode-arcade.json",
  },
  cabinetRoute: "/try/system/makecode-arcade/",
});

export const ARCADE_BUTTON = Object.freeze({
  UP: 1 << 0,
  DOWN: 1 << 1,
  LEFT: 1 << 2,
  RIGHT: 1 << 3,
  A: 1 << 4,
  B: 1 << 5,
});

const KEY_TO_BUTTON = Object.freeze(Object.assign(Object.create(null), {
  ArrowUp: ARCADE_BUTTON.UP,
  w: ARCADE_BUTTON.UP,
  W: ARCADE_BUTTON.UP,
  ArrowDown: ARCADE_BUTTON.DOWN,
  s: ARCADE_BUTTON.DOWN,
  S: ARCADE_BUTTON.DOWN,
  ArrowLeft: ARCADE_BUTTON.LEFT,
  a: ARCADE_BUTTON.LEFT,
  A: ARCADE_BUTTON.LEFT,
  ArrowRight: ARCADE_BUTTON.RIGHT,
  d: ARCADE_BUTTON.RIGHT,
  D: ARCADE_BUTTON.RIGHT,
  z: ARCADE_BUTTON.A,
  Z: ARCADE_BUTTON.A,
  " ": ARCADE_BUTTON.A,
  x: ARCADE_BUTTON.B,
  X: ARCADE_BUTTON.B,
  Enter: ARCADE_BUTTON.B,
}));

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
  1: "fuel_exhausted",
  2: "expr_depth_exceeded",
  3: "call_depth_exceeded",
  4: "var_limit_exceeded",
  5: "sprite_limit_exceeded",
  6: "forbidden_key",
  7: "unknown_command",
  8: "invalid_program",
  9: "pool_exhausted",
  10: "invalid_payload",
});

const ERR_ID_BY_CODE = Object.freeze({
  fuel_exhausted: 1,
  expr_depth_exceeded: 2,
  call_depth_exceeded: 3,
  var_limit_exceeded: 4,
  sprite_limit_exceeded: 5,
  forbidden_key: 6,
  unknown_command: 7,
  invalid_program: 8,
  pool_exhausted: 9,
  invalid_payload: 10,
});

function decodeCoreError(rc) {
  const codeId = rc < 0 ? -rc : rc;
  return ERR_CODE_BY_ID[codeId] || "runtime_error";
}

function safeErrorMessage(err) {
  if (err && typeof err === "object" && typeof err.message === "string") {
    return err.message.slice(0, 200);
  }
  return String(err).slice(0, 200);
}

const NativeUint8Array = Uint8Array;
const NativeArrayBuffer = ArrayBuffer;
const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder("utf-8");

const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const IDENT_FIELDS = new Set(["op", "name", "id", "var", "sprite", "kind", "prop"]);
const FORBIDDEN_TOP_KEYS = new Set(["extensions", "packages", "cloud", "dependencies", "pxt", "github", "url", "cdn"]);
const FORBIDDEN_URL_RE = /(?:https?:|wss?:|ftp:|file:|vbscript:|blob:|javascript:|data:)/i;
const FORBIDDEN_PROTO_REL_URL_RE = /(?:^|[\s"'(=])\/\/[a-z0-9.-]+\.[a-z]{2,}(?:[/:?#\s"')>,;]|$)/i;
const FORBIDDEN_TOKEN_RE = /\b(?:eval|Function|fetch|XMLHttpRequest|WebSocket|globalThis|localStorage|require|import|cookie)\b/;
const FORBIDDEN_CALL_RE = new RegExp(
  "\\b(?:ev" + "al|func" + "tion|fet" + "ch|xmlhttp" + "request|web" + "socket|globalthis|localstorage|req" + "uire|imp" + "ort)\\s*\\(|\\b(?:window|document|process|globalthis|localstorage)\\s*[.\\[]|\\b(?:ev" + "al|xmlhttp" + "request|web" + "socket|globalthis|localstorage)\\b",
  "i",
);
const FORBIDDEN_IDENT_RE = new RegExp(
  "\\b(?:window|document|process|ev" + "al|func" + "tion|fet" + "ch|xmlhttp" + "request|web" + "socket|globalthis|localstorage|req" + "uire|imp" + "ort|cookie)\\b",
  "i",
);
const HEX_ROW_RE = /^[0-9a-fA-F.]+$/;

function hasForbiddenUrl(str) {
  const noCtrl = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "");
  const compact = noCtrl.replace(/\s+/g, "");
  return FORBIDDEN_URL_RE.test(compact) || FORBIDDEN_PROTO_REL_URL_RE.test(noCtrl);
}

function hasForbiddenToken(str) {
  const stripped = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "").replace(/\/\*[\s\S]*?\*\//g, " ");
  return (
    FORBIDDEN_TOKEN_RE.test(str) ||
    FORBIDDEN_CALL_RE.test(str) ||
    FORBIDDEN_TOKEN_RE.test(stripped) ||
    FORBIDDEN_CALL_RE.test(stripped)
  );
}

function hasDangerousKeysRecursive(val, depth = 0) {
  if (depth > ARCADE_MAX_DEPTH) return true;
  if (val === null || typeof val !== "object") return false;
  if (Array.isArray(val)) {
    for (let i = 0; i < val.length; i++) {
      if (hasDangerousKeysRecursive(val[i], depth + 1)) return true;
    }
    return false;
  }
  const keys = Object.getOwnPropertyNames(val);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if (DANGEROUS_KEYS.has(k)) return true;
    if (hasDangerousKeysRecursive(val[k], depth + 1)) return true;
  }
  return false;
}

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
  if (ArrayBuffer.isView(input)) {
    try {
      return new NativeUint8Array(input.buffer, input.byteOffset, input.byteLength);
    } catch {
      return null;
    }
  }
  return null;
}

function bytesToBase64(bytes) {
  let bin = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    bin += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(bin);
}

function base64ToBytes(b64, maxLen = MAX_FB_B64_LEN) {
  if (typeof b64 !== "string" || b64.length > maxLen) {
    throw new Error("base64 length exceeds limit");
  }
  const bin = atob(b64);
  const out = new NativeUint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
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
    if (DANGEROUS_KEYS.has(key)) continue;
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

// ---------------- Pre-Compile WASM Validator ----------------

export function validateMakeCodeArcadeCoreWasm(
  input,
  { maxMemoryBytes = ARCADE_CORE_MAX_MEMORY_BYTES, maxCoreBytes = ARCADE_MAX_CORE_WASM_BYTES } = {},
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
        reason: "MakeCode Arcade core WASM must not contain an import section (section 2)",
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
      reason: "MakeCode Arcade core WASM must declare a bounded linear memory section",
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

function sliceWasmBytes(core, ptr, len) {
  const buf = core.memory.buffer;
  if (ptr + len > buf.byteLength) return null;
  return new NativeUint8Array(buf, ptr, len);
}

function instantiateMakeCodeCore(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateMakeCodeArcadeCoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile MakeCode Arcade core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "imports_forbidden",
      reason: `defense-in-depth check rejected ${imports.length} WASM imports`,
    };
  }

  let instance;
  try {
    instance = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return {
      ok: false,
      code: "wasm_instantiate_error",
      reason: `failed to instantiate MakeCode Arcade core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "MakeCode Arcade core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "MakeCode Arcade core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "MakeCode Arcade core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "makecode_reset",
    "makecode_load_rom",
    "makecode_step_instruction",
    "makecode_run_frame",
    "makecode_composite_fb",
    "makecode_set_input",
    "makecode_key_down",
    "makecode_key_up",
    "makecode_save_state",
    "makecode_load_state",
    "makecode_get_fb_ptr",
    "makecode_get_fb_len",
    "makecode_get_fb_idx_ptr",
    "makecode_get_fb_idx_len",
    "makecode_get_rom_ptr",
    "makecode_get_rom_cap",
    "makecode_get_state_ptr",
    "makecode_get_state_len",
    "makecode_get_audio_ptr",
    "makecode_get_audio_count",
    "makecode_get_pc",
    "makecode_read_byte",
    "makecode_get_score",
    "makecode_get_bg_color",
    "makecode_get_buttons",
    "makecode_get_entity_count",
    "makecode_get_var_count",
    "makecode_get_rng",
    "makecode_get_frame_count",
    "makecode_get_fuel_used",
    "makecode_get_flags",
    "makecode_get_last_error",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `MakeCode Arcade core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `MakeCode Arcade core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, fbIdxPtr, fbIdxLen, romPtr, romCap, statePtr, stateLen;
  try {
    fbPtr = ex.makecode_get_fb_ptr() >>> 0;
    fbLen = ex.makecode_get_fb_len() >>> 0;
    fbIdxPtr = ex.makecode_get_fb_idx_ptr() >>> 0;
    fbIdxLen = ex.makecode_get_fb_idx_len() >>> 0;
    romPtr = ex.makecode_get_rom_ptr() >>> 0;
    romCap = ex.makecode_get_rom_cap() >>> 0;
    statePtr = ex.makecode_get_state_ptr() >>> 0;
    stateLen = ex.makecode_get_state_len() >>> 0;
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `ABI pointer query trapped: ${safeErrorMessage(err)}` };
  }

  if (fbLen !== ARCADE_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid framebuffer bounds (${fbPtr}+${fbLen})` };
  }
  if (fbIdxLen !== ARCADE_PIXELS || fbIdxPtr + fbIdxLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid indexed framebuffer bounds (${fbIdxPtr}+${fbIdxLen})` };
  }
  if (romCap < ARCADE_MAX_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid ROM buffer bounds (${romPtr}+${romCap})` };
  }
  if (stateLen < STATE_HEADER_LEN + ARCADE_PIXELS || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: `invalid state buffer bounds (${statePtr}+${stateLen})` };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

// ---------------- Offline Bundle Security Validator ----------------

function preflightJsonScan(text, maxDepth = ARCADE_MAX_DEPTH) {
  let depth = 0;
  let inStr = false;
  let esc = false;
  let strStart = -1;
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i);
    if (inStr) {
      if (esc) {
        esc = false;
      } else if (ch === 0x5c) {
        esc = true;
      } else if (ch === 0x22) {
        const token = text.slice(strStart + 1, i);
        if (DANGEROUS_KEYS.has(token)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${token}' in bundle` };
        }
        if (hasForbiddenUrl(token)) {
          return { ok: false, code: "forbidden_url", reason: "embedded URL/scheme rejected in offline bundle" };
        }
        if (hasForbiddenToken(token)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden host/script token in bundle" };
        }
        inStr = false;
      }
      continue;
    }
    if (ch === 0x22) {
      inStr = true;
      strStart = i;
    } else if (ch === 0x7b || ch === 0x5b) {
      depth += 1;
      if (depth > maxDepth) {
        return { ok: false, code: "json_too_deep", reason: `JSON nesting exceeds max depth ${maxDepth}` };
      }
    } else if (ch === 0x7d || ch === 0x5d) {
      depth -= 1;
      if (depth < 0) return { ok: false, code: "invalid_json", reason: "unbalanced closing bracket" };
    }
  }
  if (inStr || depth !== 0) {
    return { ok: false, code: "invalid_json", reason: "truncated or unbalanced JSON" };
  }
  return { ok: true };
}

function validateSpriteMap(rawSprites) {
  if (!rawSprites || typeof rawSprites !== "object" || Array.isArray(rawSprites)) {
    return { ok: false, code: "invalid_sprites", reason: "sprites must be an object map" };
  }
  const names = Object.keys(rawSprites);
  if (names.length > ARCADE_MAX_SPRITES) {
    return { ok: false, code: "too_many_sprites", reason: `sprite count ${names.length} exceeds ${ARCADE_MAX_SPRITES}` };
  }
  const sprites = new Map();
  for (const name of names) {
    if (DANGEROUS_KEYS.has(name)) {
      return { ok: false, code: "forbidden_key", reason: `forbidden sprite key '${name}'` };
    }
    const def = rawSprites[name];
    if (!def || typeof def !== "object" || !Array.isArray(def.rows) || def.rows.length === 0) {
      return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' must have non-empty rows array` };
    }
    const h = def.rows.length;
    if (h > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' height ${h} exceeds ${ARCADE_MAX_SPRITE_DIM}` };
    }
    const w = typeof def.rows[0] === "string" ? def.rows[0].length : 0;
    if (w === 0 || w > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' width ${w} out of bounds [1, ${ARCADE_MAX_SPRITE_DIM}]` };
    }
    const pixels = new NativeUint8Array(w * h);
    for (let y = 0; y < h; y++) {
      const row = def.rows[y];
      if (typeof row !== "string" || row.length !== w || !HEX_ROW_RE.test(row)) {
        return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' row ${y} invalid` };
      }
      for (let x = 0; x < w; x++) {
        const ch = row[x];
        pixels[y * w + x] = ch === "." ? 0 : Number.parseInt(ch, 16) & 0x0f;
      }
    }
    sprites.set(name, { name, width: w, height: h, pixels });
  }
  return { ok: true, sprites };
}

function validateNoDangerousRecursive(val, depth = 0, parentKey = "") {
  if (depth > ARCADE_MAX_DEPTH) {
    return { ok: false, code: "json_too_deep", reason: "bundle object nesting too deep" };
  }
  if (val === null || typeof val !== "object") {
    if (typeof val === "string") {
      if (IDENT_FIELDS.has(parentKey)) {
        if (DANGEROUS_KEYS.has(val)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden identifier '${val}'` };
        }
        if (FORBIDDEN_IDENT_RE.test(val)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden identifier token rejected" };
        }
      }
      if (hasForbiddenUrl(val)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected" };
      if (hasForbiddenToken(val)) return { ok: false, code: "forbidden_token", reason: "forbidden token rejected" };
    }
    return { ok: true };
  }
  if (Array.isArray(val)) {
    for (const item of val) {
      const r = validateNoDangerousRecursive(item, depth + 1, parentKey);
      if (!r.ok) return r;
    }
    return { ok: true };
  }
  for (const key of Object.getOwnPropertyNames(val)) {
    if (DANGEROUS_KEYS.has(key)) return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}'` };
    if (hasForbiddenUrl(key)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected in key" };
    if (hasForbiddenToken(key) || FORBIDDEN_IDENT_RE.test(key)) {
      return { ok: false, code: "forbidden_token", reason: "forbidden token rejected in key" };
    }
    const r = validateNoDangerousRecursive(val[key], depth + 1, key);
    if (!r.ok) return r;
  }
  return { ok: true };
}

/**
 * Strictly validate and parse an offline Arcade Block Simulator .mkcd JSON bundle.
 */
export function parseArcadeBundle(rawInput, { maxRomBytes = ARCADE_MAX_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "bundle must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_bundle", reason: "arcade bundle is empty" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "bundle_too_large", reason: `bundle ${bytes.length} exceeds ${maxRomBytes}` };
  }
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "arcade bundle must be valid UTF-8 JSON" };
  }

  const scan = preflightJsonScan(text, ARCADE_MAX_DEPTH);
  if (!scan.ok) return scan;

  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return { ok: false, code: "invalid_json", reason: "arcade bundle JSON parse failed" };
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return { ok: false, code: "invalid_schema", reason: "arcade bundle root must be an object" };
  }

  const recCheck = validateNoDangerousRecursive(data, 0);
  if (!recCheck.ok) return recCheck;

  for (const key of Object.keys(data)) {
    if (FORBIDDEN_TOP_KEYS.has(key.toLowerCase())) {
      return { ok: false, code: "forbidden_field", reason: `forbidden offline bundle field '${key}'` };
    }
  }
  if (data.schema !== ARCADE_SCHEMA) {
    return { ok: false, code: "schema_mismatch", reason: `expected schema '${ARCADE_SCHEMA}', got '${String(data.schema)}'` };
  }
  if (typeof data.title !== "string" || !data.title.trim() || data.title.length > 64) {
    return { ok: false, code: "invalid_title", reason: "bundle title must be 1..64 chars" };
  }
  const spritesInput = "sprites" in data ? data.sprites : {};
  const sprRes = validateSpriteMap(spritesInput);
  if (!sprRes.ok) return sprRes;

  if (!Array.isArray(data.onStart) || !Array.isArray(data.onUpdate)) {
    return { ok: false, code: "invalid_program", reason: "bundle must provide onStart and onUpdate command arrays" };
  }
  const functions = new Map();
  if (data.functions && typeof data.functions === "object" && !Array.isArray(data.functions)) {
    for (const [k, v] of Object.entries(data.functions)) {
      if (!Array.isArray(v)) {
        return { ok: false, code: "invalid_program", reason: `function '${k}' must be a command array` };
      }
      functions.set(k, v);
    }
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    title: data.title.trim(),
    bgColor: Number.isInteger(data.bgColor) ? data.bgColor & 0x0f : 15,
    sprites: sprRes.sprites,
    onStart: data.onStart,
    onUpdate: data.onUpdate,
    functions,
  };
}

// ---------------- Binary State Codec (WASM state_buf <-> stateVersion 1) ----------------

function decodeBinaryState(bytes) {
  if (bytes.length < STATE_HEADER_LEN + ARCADE_PIXELS) return null;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (dv.getUint32(0, true) !== STATE_MAGIC || dv.getUint32(4, true) !== STATE_VERSION) {
    return null;
  }
  const bgColor = dv.getUint32(8, true) & 0x0f;
  const buttons = dv.getUint32(12, true) & 0x3f;
  const score = dv.getInt32(16, true);
  const rng = dv.getUint32(20, true) >>> 0;
  const frameCount = dv.getUint32(24, true) >>> 0;
  const fuelUsed = dv.getUint32(28, true) >>> 0;
  const flags = dv.getUint32(32, true) >>> 0;
  const errId = dv.getUint32(36, true) >>> 0;
  const varCount = dv.getUint32(40, true) >>> 0;
  const entityCount = dv.getUint32(44, true) >>> 0;

  const fb = bytes.subarray(STATE_HEADER_LEN, STATE_HEADER_LEN + ARCADE_PIXELS);
  let pos = STATE_HEADER_LEN + ARCADE_PIXELS;

  const varsEntries = new Array(varCount);
  for (let i = 0; i < varCount; i++) {
    const klen = bytes[pos++];
    const key = utf8Decoder.decode(bytes.subarray(pos, pos + klen));
    pos += klen;
    const tag = bytes[pos++];
    let val = 0;
    if (tag === 0) {
      val = null;
    } else if (tag === 1) {
      val = dv.getFloat64(pos, true);
      pos += 8;
    } else if (tag === 2) {
      val = bytes[pos++] !== 0;
    } else if (tag === 3) {
      const slen = dv.getUint16(pos, true);
      pos += 2;
      val = utf8Decoder.decode(bytes.subarray(pos, pos + slen));
      pos += slen;
    }
    varsEntries[i] = [key, val];
  }

  const entities = new Array(entityCount);
  for (let i = 0; i < entityCount; i++) {
    const idLen = bytes[pos++];
    const id = utf8Decoder.decode(bytes.subarray(pos, pos + idLen));
    pos += idLen;
    const sprLen = bytes[pos++];
    const sprite = utf8Decoder.decode(bytes.subarray(pos, pos + sprLen));
    pos += sprLen;
    const kindLen = bytes[pos++];
    const kind = utf8Decoder.decode(bytes.subarray(pos, pos + kindLen));
    pos += kindLen;
    const sayLen = bytes[pos++];
    const say = utf8Decoder.decode(bytes.subarray(pos, pos + sayLen));
    pos += sayLen;
    const x = dv.getFloat64(pos, true);
    const y = dv.getFloat64(pos + 8, true);
    const vx = dv.getFloat64(pos + 16, true);
    const vy = dv.getFloat64(pos + 24, true);
    pos += 32;
    entities[i] = { id, sprite, kind, x, y, vx, vy, say };
  }

  return {
    bgColor,
    buttons,
    score,
    rng,
    frameCount,
    fuelUsed,
    started: (flags & 1) !== 0,
    halted: (flags & 2) !== 0,
    frameDirty: (flags & 4) !== 0,
    errorCode: errId === 0 ? null : decodeCoreError(errId),
    fb,
    varsEntries,
    entities,
  };
}

function encodeBinaryState(dst, st) {
  const cap = dst.length;
  if (cap < STATE_HEADER_LEN + ARCADE_PIXELS) return -1;
  dst.fill(0, 0, STATE_HEADER_LEN);
  const dv = new DataView(dst.buffer, dst.byteOffset, dst.byteLength);
  dv.setUint32(0, STATE_MAGIC, true);
  dv.setUint32(4, STATE_VERSION, true);
  dv.setUint32(8, st.bgColor & 0x0f, true);
  dv.setUint32(12, st.buttons & 0x3f, true);
  dv.setInt32(16, st.score | 0, true);
  dv.setUint32(20, (st.rng >>> 0) || 1, true);
  dv.setUint32(24, st.frameCount >>> 0, true);
  dv.setUint32(28, st.fuelUsed >>> 0, true);
  const flags = (st.started ? 1 : 0) | (st.halted ? 2 : 0) | 4;
  dv.setUint32(32, flags, true);
  const errId = st.errorCode ? (ERR_ID_BY_CODE[st.errorCode] || 10) : 0;
  dv.setUint32(36, errId, true);
  dv.setUint32(40, st.vars.length, true);
  dv.setUint32(44, st.entities.length, true);
  dv.setUint32(48, 0, true);

  dst.set(st.fb, STATE_HEADER_LEN);
  let pos = STATE_HEADER_LEN + ARCADE_PIXELS;

  for (const [k, v] of st.vars) {
    const kb = utf8Encoder.encode(k);
    if (kb.length > 64 || pos + 2 + kb.length > cap) return -1;
    dst[pos++] = kb.length;
    dst.set(kb, pos);
    pos += kb.length;
    if (v === null || v === undefined) {
      dst[pos++] = 0;
    } else if (typeof v === "boolean") {
      if (pos + 2 > cap) return -1;
      dst[pos++] = 2;
      dst[pos++] = v ? 1 : 0;
    } else if (typeof v === "string") {
      const sb = utf8Encoder.encode(v);
      if (sb.length > 256 || pos + 3 + sb.length > cap) return -1;
      dst[pos++] = 3;
      dv.setUint16(pos, sb.length, true);
      pos += 2;
      dst.set(sb, pos);
      pos += sb.length;
    } else {
      if (pos + 9 > cap) return -1;
      dst[pos++] = 1;
      dv.setFloat64(pos, Number(v), true);
      pos += 8;
    }
  }

  for (const e of st.entities) {
    const idb = utf8Encoder.encode(e.id);
    const sprb = utf8Encoder.encode(e.sprite);
    const kb = utf8Encoder.encode(e.kind);
    const sayb = utf8Encoder.encode(e.say);
    if (
      idb.length > 64 ||
      sprb.length > 64 ||
      kb.length > 64 ||
      sayb.length > 24 ||
      pos + 4 + idb.length + sprb.length + kb.length + sayb.length + 32 > cap
    ) {
      return -1;
    }
    dst[pos++] = idb.length;
    dst.set(idb, pos);
    pos += idb.length;
    dst[pos++] = sprb.length;
    dst.set(sprb, pos);
    pos += sprb.length;
    dst[pos++] = kb.length;
    dst.set(kb, pos);
    pos += kb.length;
    dst[pos++] = sayb.length;
    dst.set(sayb, pos);
    pos += sayb.length;
    dv.setFloat64(pos, e.x, true);
    dv.setFloat64(pos + 8, e.y, true);
    dv.setFloat64(pos + 16, e.vx, true);
    dv.setFloat64(pos + 24, e.vy, true);
    pos += 32;
  }

  return pos;
}

// ---------------- Adapter Factory ----------------

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createMakeCodeArcadeAdapter(arg = MAKECODE_ARCADE_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createMakeCodeArcadeAdapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }",
    );
  }
  let rawDescriptor = MAKECODE_ARCADE_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let defaultCoreWasmBytes = null;

  if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createMakeCodeArcadeAdapter option '${key}'`);
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    const rawCore = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCore !== undefined) {
      hasProvidedCoreBytes = true;
      defaultCoreWasmBytes = rawCore;
    }
  }

  const descriptor = assertDescriptorForSystem(
    rawDescriptor,
    "makecode-arcade",
    "MakeCode Arcade",
  );
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new NativeUint8Array(ARCADE_FB_BYTES);

  let core = null;
  let pinnedCoreBytes = null;
  let pinnedBytes = null;
  let loadedTitle = "";
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;
  let activeErrorCode = null;

  if (hasProvidedCoreBytes && defaultCoreWasmBytes !== null) {
    if (defaultCoreWasmBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(defaultCoreWasmBytes).length !== 0) {
        throw new Error("Invalid MakeCode Arcade coreWasmModule: module must have 0 imports");
      }
      pinnedCoreBytes = defaultCoreWasmBytes;
    } else {
      const b = toBytes(defaultCoreWasmBytes);
      if (!b) throw new Error("coreWasmBytes must be a Uint8Array, ArrayBuffer, or WebAssembly.Module");
      const check = validateMakeCodeArcadeCoreWasm(b, { maxMemoryBytes: ARCADE_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) throw new Error(`Invalid MakeCode Arcade coreWasmBytes: ${check.reason}`);
      pinnedCoreBytes = new NativeUint8Array(b);
    }
  }

  function syncFramebufferFromCore() {
    if (!core) return;
    core.exports.makecode_composite_fb();
    const fbPtr = core.exports.makecode_get_fb_ptr() >>> 0;
    const view = sliceWasmBytes(core, fbPtr, ARCADE_FB_BYTES);
    if (view) rgbaOut.set(view);
  }

  function initFromBytes(clonedBytes, coreWasmOverride) {
    const parsed = parseArcadeBundle(clonedBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;

    const coreSource = coreWasmOverride !== undefined ? coreWasmOverride : pinnedCoreBytes;
    if (!coreSource) {
      lastErrorCode = "missing_core_wasm";
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "MakeCode Arcade WASM core bytes (coreWasmBytes or coreWasmModule) must be supplied to createMakeCodeArcadeAdapter or load()",
      };
    }
    const isPrecomp = coreSource instanceof WebAssembly.Module;
    const coreInput = isPrecomp ? coreSource : toBytes(coreSource);
    if (!coreInput) {
      lastErrorCode = "invalid_input";
      return { ok: false, code: "invalid_input", reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
    }
    const nextCore = instantiateMakeCodeCore(coreInput, ARCADE_CORE_MAX_MEMORY_BYTES);
    if (!nextCore.ok) {
      lastErrorCode = nextCore.code;
      return nextCore;
    }

    const romPtr = nextCore.exports.makecode_get_rom_ptr() >>> 0;
    const romView = sliceWasmBytes(nextCore, romPtr, clonedBytes.length);
    if (!romView) {
      lastErrorCode = "abi_bounds_error";
      return { ok: false, code: "abi_bounds_error", reason: "ROM copy out of WASM memory bounds" };
    }
    romView.set(clonedBytes);

    let rc;
    try {
      rc = nextCore.exports.makecode_load_rom(clonedBytes.length);
    } catch (err) {
      lastErrorCode = "wasm_trap";
      return { ok: false, code: "wasm_trap", reason: `makecode_load_rom trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const code = decodeCoreError(rc);
      lastErrorCode = code;
      return { ok: false, code, reason: `MakeCode Arcade core rejected bundle (${code})` };
    }

    core = nextCore;
    pinnedCoreBytes = isPrecomp ? coreInput : new NativeUint8Array(coreInput);
    pinnedBytes = clonedBytes;
    loadedTitle = parsed.title;
    loadedSha256 = parsed.digest;
    loaded = true;
    paused = false;
    lastErrorCode = null;
    activeErrorCode = null;
    return { ok: true, sha256: parsed.digest, sizeBytes: parsed.sizeBytes, title: parsed.title };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate(rawBytes) {
      const res = parseArcadeBundle(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
      if (!res.ok) return res;
      return { ok: true, digest: res.digest, sizeBytes: res.sizeBytes, profileId: descriptor.profileId, title: res.title };
    },
    load(rawBytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const bytes = toBytes(rawBytes);
      if (!bytes) return { ok: false, code: "invalid_input", reason: "bundle must be Uint8Array or ArrayBuffer" };
      const cloned = new NativeUint8Array(bytes);
      const coreOverride =
        meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
      const res = initFromBytes(cloned, coreOverride);
      if (!res.ok) return res;
      loadedCartId =
        typeof meta.cartId === "string" && meta.cartId.trim()
          ? meta.cartId.trim()
          : `makecode-arcade/${res.sha256.slice(0, 12)}`;
      return { ...res, cartId: loadedCartId };
    },
    runFrame() {
      if (!loaded || !core) return { ok: false, code: "not_loaded", reason: "no arcade bundle loaded" };
      const ex = core.exports;
      if (paused) {
        return { ok: true, paused: true, ran: false, frameCount: ex.makecode_get_frame_count() >>> 0, fuelUsed: 0 };
      }
      const flags = ex.makecode_get_flags() >>> 0;
      if ((flags & 2) !== 0) {
        return {
          ok: activeErrorCode === null,
          halted: true,
          ran: false,
          code: activeErrorCode,
          frameCount: ex.makecode_get_frame_count() >>> 0,
        };
      }
      let rc;
      try {
        rc = ex.makecode_run_frame(maxFuel);
      } catch (err) {
        activeErrorCode = "wasm_trap";
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          code: "wasm_trap",
          reason: `makecode_run_frame trapped: ${safeErrorMessage(err)}`,
          fuelUsed: ex.makecode_get_fuel_used() >>> 0,
          frameCount: ex.makecode_get_frame_count() >>> 0,
        };
      }
      const fuelUsed = ex.makecode_get_fuel_used() >>> 0;
      const frameCount = ex.makecode_get_frame_count() >>> 0;
      if (rc !== 0) {
        const code = decodeCoreError(rc);
        activeErrorCode = code;
        lastErrorCode = code;
        return { ok: false, code, fuelUsed, frameCount };
      }
      return { ok: true, ran: true, frameCount, fuelUsed, frameDirty: true };
    },
    step() {
      return this.runFrame();
    },
    tickTimer() {
      if (!loaded || !core) return { ok: true, ticked: false, paused };
      const ex = core.exports;
      const isHalted = (ex.makecode_get_flags() & 2) !== 0;
      if (paused || isHalted) return { ok: true, ticked: false, paused };
      return { ok: true, ticked: true, frameCount: ex.makecode_get_frame_count() >>> 0 };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      if (typeof input.buttons === "number") {
        core.exports.makecode_set_input(input.buttons & 0x3f);
      }
    },
    keyDown(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      core.exports.makecode_key_down(mask);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      core.exports.makecode_key_up(mask);
      return true;
    },
    sendText() {
      return { ok: false, reason: "arcade simulator uses gamepad/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: ARCADE_WIDTH, height: ARCADE_HEIGHT, rgba: new NativeUint8Array(ARCADE_FB_BYTES), dirty: false };
      }
      syncFramebufferFromCore();
      const dirty = (core.exports.makecode_get_flags() & 4) !== 0;
      return { width: ARCADE_WIDTH, height: ARCADE_HEIGHT, rgba: rgbaOut.slice(), dirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes || !pinnedCoreBytes) {
        return { ok: false, code: "not_loaded", reason: "no arcade bundle pinned to reset" };
      }
      const res = initFromBytes(new NativeUint8Array(pinnedBytes), pinnedCoreBytes);
      return res.ok ? { ...res, cartId: loadedCartId } : res;
    },
    eject() {
      core = null;
      pinnedBytes = null;
      loadedTitle = "";
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
      activeErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active arcade bundle to snapshot" };
      }
      const ex = core.exports;
      let stateLen;
      try {
        stateLen = ex.makecode_save_state();
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `makecode_save_state trapped: ${safeErrorMessage(err)}` };
      }
      if (stateLen <= 0) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to save arcade state" };
      }
      const statePtr = ex.makecode_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen >>> 0);
      if (!stateView) {
        return { ok: false, code: "abi_bounds_error", reason: "saved state out of WASM bounds" };
      }
      const decoded = decodeBinaryState(stateView);
      if (!decoded) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to decode binary state" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          varsJson: JSON.stringify(decoded.varsEntries),
          entitiesJson: JSON.stringify(decoded.entities),
          fbBase64: bytesToBase64(decoded.fb),
          bgColor: decoded.bgColor,
          buttons: decoded.buttons,
          score: decoded.score,
          rng: decoded.rng,
          started: decoded.started,
          halted: decoded.halted,
          errorCode: activeErrorCode,
          frameCount: decoded.frameCount,
          fuelUsed: decoded.fuelUsed,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching arcade bundle before restoring" };
      }
      // Single-read TOCTOU snapshot so getters on envelope / envelope.payload are read strictly once.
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
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported arcade save version ${env.stateVersion}` };
      }
      const p = env.payload;
      if (
        !p ||
        typeof p.varsJson !== "string" ||
        p.varsJson.length > MAX_VARS_JSON_LEN ||
        typeof p.entitiesJson !== "string" ||
        p.entitiesJson.length > MAX_ENTITIES_JSON_LEN ||
        typeof p.fbBase64 !== "string" ||
        p.fbBase64.length > MAX_FB_B64_LEN ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        typeof p.halted !== "boolean" ||
        typeof p.paused !== "boolean" ||
        !(p.errorCode === null || p.errorCode === undefined || (typeof p.errorCode === "string" && p.errorCode.length <= MAX_ERROR_CODE_LEN))
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "arcade save payload invalid" };
      }
      let nextVars, nextEntities, nextFb;
      try {
        nextFb = base64ToBytes(p.fbBase64, MAX_FB_B64_LEN);
        if (nextFb.length !== ARCADE_PIXELS) throw new Error("bad fb length");
        const vArr = JSON.parse(p.varsJson);
        const eArr = JSON.parse(p.entitiesJson);
        if (hasDangerousKeysRecursive(vArr) || hasDangerousKeysRecursive(eArr)) {
          throw new Error("forbidden key in arcade save payload");
        }
        if (!Array.isArray(vArr) || vArr.length > ARCADE_MAX_VARS) {
          throw new Error("bad vars array");
        }
        if (!Array.isArray(eArr) || eArr.length > ARCADE_MAX_SPRITES) {
          throw new Error("bad entities array");
        }
        const varMap = new Map();
        for (const entry of vArr) {
          if (
            !Array.isArray(entry) ||
            entry.length !== 2 ||
            typeof entry[0] !== "string" ||
            entry[0].length > 64 ||
            DANGEROUS_KEYS.has(entry[0]) ||
            (typeof entry[1] === "string" && entry[1].length > 256)
          ) {
            throw new Error("bad var entry");
          }
          varMap.set(entry[0], entry[1]);
        }
        nextVars = Array.from(varMap.entries());
        const entMap = new Map();
        for (const e of eArr) {
          if (
            !e ||
            typeof e !== "object" ||
            Array.isArray(e) ||
            typeof e.id !== "string" ||
            e.id.length > 64 ||
            DANGEROUS_KEYS.has(e.id) ||
            typeof e.sprite !== "string" ||
            e.sprite.length > 64 ||
            (e.kind !== undefined && (typeof e.kind !== "string" || e.kind.length > 64)) ||
            !Number.isFinite(e.x) ||
            !Number.isFinite(e.y) ||
            !Number.isFinite(e.vx) ||
            !Number.isFinite(e.vy) ||
            (e.say !== undefined && (typeof e.say !== "string" || e.say.length > 24))
          ) {
            throw new Error("bad entity entry");
          }
          entMap.set(e.id, {
            id: e.id,
            sprite: e.sprite,
            kind: e.kind ?? "player",
            x: e.x,
            y: e.y,
            vx: e.vx,
            vy: e.vy,
            say: e.say ?? "",
          });
        }
        nextEntities = Array.from(entMap.values());
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt arcade save payload data" };
      }

      const ex = core.exports;
      const statePtr = ex.makecode_get_state_ptr() >>> 0;
      const stateCap = ex.makecode_get_state_len() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateCap);
      if (!stateView) {
        return { ok: false, code: "abi_bounds_error", reason: "state buffer out of WASM bounds" };
      }

      const nextErrorCode = typeof p.errorCode === "string" ? p.errorCode : null;
      const encodedLen = encodeBinaryState(stateView, {
        fb: nextFb,
        vars: nextVars,
        entities: nextEntities,
        bgColor: (Number(p.bgColor) || 0) & 0x0f,
        buttons: (Number(p.buttons) || 0) & 0x3f,
        score: Number.isFinite(Number(p.score)) ? Number(p.score) : 0,
        rng: (Number(p.rng) >>> 0) || 1,
        started: Boolean(p.started),
        halted: p.halted,
        errorCode: nextErrorCode,
        frameCount: p.frameCount,
        fuelUsed: Number.isFinite(Number(p.fuelUsed)) ? Math.max(0, Number(p.fuelUsed)) : 0,
      });
      if (encodedLen <= 0) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "arcade save payload exceeds state buffer" };
      }

      let rc;
      try {
        rc = ex.makecode_load_state(encodedLen >>> 0);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `makecode_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        const code = decodeCoreError(rc);
        lastErrorCode = code;
        return { ok: false, code, reason: `MakeCode Arcade core rejected saved state (${code})` };
      }

      paused = p.paused;
      activeErrorCode = nextErrorCode;
      lastErrorCode = nextErrorCode;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = loaded && core ? core.exports : null;
      const flags = ex ? ex.makecode_get_flags() >>> 0 : 0;
      const frameCount = ex ? ex.makecode_get_frame_count() >>> 0 : 0;
      const entCount = ex ? ex.makecode_get_entity_count() >>> 0 : 0;
      const varCount = ex ? ex.makecode_get_var_count() >>> 0 : 0;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: ex ? ex.makecode_get_fuel_used() >>> 0 : 0,
        memBytes: ex ? ARCADE_PIXELS + entCount * 64 + varCount * 16 : 0,
        cycles: frameCount,
        pc: ex ? ex.makecode_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !ex ? false : (flags & 2) !== 0,
        frameDirty: ex ? (flags & 4) !== 0 : false,
        audioEvents: ex ? ex.makecode_get_audio_count() >>> 0 : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getAudioEvents() {
      if (!loaded || !core) return Object.freeze([]);
      const ex = core.exports;
      const count = ex.makecode_get_audio_count() >>> 0;
      if (count === 0) return Object.freeze([]);
      const ptr = ex.makecode_get_audio_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, count * AUDIO_EVENT_BYTES);
      if (!bytes) return Object.freeze([]);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const base = i * AUDIO_EVENT_BYTES;
        out[i] = Object.freeze({
          frame: dv.getUint32(base, true) >>> 0,
          freq: dv.getFloat64(base + 8, true),
          durationMs: dv.getFloat64(base + 16, true),
        });
      }
      return Object.freeze(out);
    },
    getGameState() {
      if (!loaded || !core) return null;
      const ex = core.exports;
      const stateLen = ex.makecode_save_state();
      if (stateLen <= 0) return null;
      const statePtr = ex.makecode_get_state_ptr() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, stateLen >>> 0);
      if (!stateView) return null;
      const decoded = decodeBinaryState(stateView);
      if (!decoded) return null;
      return Object.freeze({
        title: loadedTitle,
        score: decoded.score,
        frameCount: decoded.frameCount,
        vars: Object.fromEntries(decoded.varsEntries),
        entities: decoded.entities.map((e) => Object.freeze({ ...e })),
      });
    },
    getDebugState() {
      if (!loaded || !core) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: ARCADE_PIXELS,
          regions: [],
        };
      }
      const ex = core.exports;
      const flags = ex.makecode_get_flags() >>> 0;
      const frameCount = ex.makecode_get_frame_count() >>> 0;
      return {
        pc: ex.makecode_get_pc() >>> 0,
        registers: {
          score: ex.makecode_get_score() | 0,
          bgColor: ex.makecode_get_bg_color() >>> 0,
          buttons: ex.makecode_get_buttons() >>> 0,
          entityCount: ex.makecode_get_entity_count() >>> 0,
          varCount: ex.makecode_get_var_count() >>> 0,
          rng: ex.makecode_get_rng() >>> 0,
          fuelUsed: ex.makecode_get_fuel_used() >>> 0,
        },
        flags: {
          started: (flags & 1) !== 0,
          halted: (flags & 2) !== 0,
          paused,
        },
        cycleCount: frameCount,
        frameCount,
        memorySize: ARCADE_PIXELS,
        vramSize: ARCADE_PIXELS,
        regions: [{ name: "framebuffer", offset: 0, size: ARCADE_PIXELS }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new NativeUint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= ARCADE_PIXELS) {
        return new NativeUint8Array(0);
      }
      const end = Math.min(ARCADE_PIXELS, start + len);
      const fbIdxPtr = core.exports.makecode_get_fb_idx_ptr() >>> 0;
      const view = sliceWasmBytes(core, fbIdxPtr + start, end - start);
      return view ? new NativeUint8Array(view) : new NativeUint8Array(0);
    },
    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= ARCADE_PIXELS) return false;
      try {
        const fbIdxPtr = core.exports.makecode_get_fb_idx_ptr() >>> 0;
        const view = sliceWasmBytes(core, fbIdxPtr + offset, 1);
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
        width: ARCADE_WIDTH,
        height: ARCADE_HEIGHT,
        pixels: loaded && core ? new NativeUint8Array(rgbaOut) : new NativeUint8Array(0),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "makecode-arcade",
    "MakeCode Arcade",
    MAKECODE_ARCADE_SYSTEM_DESCRIPTOR,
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
    return createMakeCodeArcadeAdapter({ systemDescriptor: descriptor, coreWasmModule });
  }
  if (coreWasmBytes !== undefined) {
    return createMakeCodeArcadeAdapter({ systemDescriptor: descriptor, coreWasmBytes });
  }
  return createMakeCodeArcadeAdapter(descriptor);
}
