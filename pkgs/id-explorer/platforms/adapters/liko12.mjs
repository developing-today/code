// Clean-room bounded LIKO-12 runtime adapter (Contract #3 + #4, WASM ABI v1).
//
// Executes LIKO-12 DiskOS Lua-subset cartridges inside a zero-import, zero-allocator
// Zig 0.16.0 -> wasm32-freestanding core (`liko12_core.wasm`, `plaza_abi_version() === 1`).
// No JS Lua interpreter fallback; no ambient filesystem/network/wall-clock access.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 192;
const HEIGHT = 128;
const FB_PIXELS = WIDTH * HEIGHT;
const MAX_ROM_BYTES = 1_048_576;
const MAX_SECTIONS = 32;
const MAX_SPRITESHEET_DIM = 256;
const STORAGE_BYTES = 4096;
const BUDGET_MS = 1000 / 60;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_STRING_LEN = 16_384;
const MAX_TABLE_ENTRIES = 4096;
const MAX_TOTAL_ALLOC = 16_384;
const MAX_AUDIO_EVENTS = 128;

const WASM_PAGE_BYTES = 65_536;
const LIKO12_CORE_MAX_MEMORY_BYTES = 16 * 1024 * 1024;
const LIKO12_MAX_CORE_WASM_BYTES = 2 * 1024 * 1024;
const WASM_SECTION_ORDER = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 10];

const REQUIRED_CORE_EXPORTS = [
  "plaza_abi_version",
  "liko12_reset",
  "liko12_load_rom",
  "liko12_run_frame",
  "liko12_step",
  "liko12_set_button",
  "liko12_set_input",
  "liko12_render_rgba",
  "liko12_save_state",
  "liko12_load_state",
  "liko12_get_fb_ptr",
  "liko12_get_fb_len",
  "liko12_get_fb_idx_ptr",
  "liko12_get_rom_ptr",
  "liko12_get_rom_cap",
  "liko12_get_storage_ptr",
  "liko12_get_storage_len",
  "liko12_get_audio_ptr",
  "liko12_get_audio_count",
  "liko12_get_state_ptr",
  "liko12_get_state_len",
  "liko12_get_state_cap",
  "liko12_get_pc",
  "liko12_get_frame_count",
  "liko12_get_fuel_used",
  "liko12_get_draw_color",
  "liko12_get_rng_state",
  "liko12_get_global_count",
  "liko12_get_func_count",
  "liko12_get_halted",
  "liko12_get_frame_dirty",
  "liko12_clear_frame_dirty",
  "liko12_get_last_error",
  "liko12_read_byte",
];

const CORE_ERROR_CODES = {
  1: "syntax_error",
  2: "ast_depth",
  3: "token_limit",
  4: "forbidden_api",
  5: "fuel_exhausted",
  6: "alloc_limit",
  7: "memory_limit",
  8: "string_limit",
  9: "missing_format_arg",
  10: "numeric_overflow",
  11: "division_by_zero",
  12: "value_error",
  13: "type_error",
  14: "readonly_stdlib",
  15: "stack_overflow",
  16: "runtime_error",
  17: "memory_limit",
  18: "stack_overflow",
  100: "invalid_magic",
  101: "bytecode_forbidden",
  102: "binary_or_null",
  103: "invalid_utf8",
  104: "path_traversal",
  105: "invalid_section",
  106: "duplicate_section",
  107: "too_many_sections",
  108: "missing_luacode",
  109: "invalid_spritesheet",
};

const KEY_TO_BTN = Object.freeze({
  ArrowLeft: 1,
  ArrowRight: 2,
  ArrowUp: 3,
  ArrowDown: 4,
  z: 5, Z: 5,
  x: 6, X: 6,
  Enter: 7, " ": 7,
});

const STDLIB_ID_TO_NAME = { 1: "math", 2: "string", 3: "table" };
const STDLIB_NAME_TO_ID = { math: 1, string: 2, table: 3 };

const _moduleCache = new Map();
const _utf8Dec = new TextDecoder("utf-8", { fatal: true });
const _utf8Enc = new TextEncoder();

export const LIKO12_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "liko12",
  profileId: "liko12-diskos-v1",
  displayName: "LIKO-12 (DiskOS Subset)",
  runtimeId: "liko12-lua-subset",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "LIKO-12",
    tier: "clean-room-subset",
    guestFormat: "LIKO-12 virtual disk (.lk12)",
    scope:
      "Clean-room sandboxed DiskOS Lua-subset AST interpreter (192x128 16-color, fixed_bytecode_vm = false, event-driven WebAudio tone synthesis). Excludes LuaJIT, bytecode, FFI, native DLL bindings, and LOVE host APIs. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/liko12.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/liko12.mjs",
  status: "experimental",
  extensions: [".lk12"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: 4_194_304,
    maxFuelPerFrame: DEFAULT_MAX_FUEL,
    targetHz: 60,
    width: WIDTH,
    height: HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-2", "keyboard", "pointer"],
    stepMode: "frame",
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/LIKO-12/LIKO-12/tree/a222562d110cda1c0267369044daeec407eb99dc",
    revision: "a222562d110cda1c0267369044daeec407eb99dc",
    vendorUrl: "https://github.com/developing-today-vendored/LIKO-12/tree/a222562d110cda1c0267369044daeec407eb99dc",
    licenseUrl: "https://github.com/LIKO-12/LIKO-12/blob/a222562d110cda1c0267369044daeec407eb99dc/LICENSE",
    noticesPath: "pkgs/id-explorer/platforms/notices/liko12.json",
  },
  cabinetRoute: "/try/system/liko12/",
});

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return new Uint8Array(input);
  if (input instanceof ArrayBuffer) return new Uint8Array(input.slice(0));
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer.slice(input.byteOffset, input.byteOffset + input.byteLength));
  return null;
}

function readLebU32(bytes, st, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (st.pos >= limit) {
      return { ok: false, code: "truncated_section", reason: "unexpected EOF in LEB128 u32" };
    }
    const b = bytes[st.pos++];
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      if (i === 4 && (b & 0xf0) !== 0) {
        return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 overflow" };
      }
      return { ok: true, value: result >>> 0 };
    }
    shift += 7;
  }
  return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 exceeds 5 bytes" };
}

function hasUnsafePath(val) {
  if (typeof val !== "string") return true;
  if (/[\x00-\x1f\x7f]/.test(val)) return true;
  if (val.includes("..") || val.includes("/") || val.includes("\\")) return true;
  if (/^[a-zA-Z]:/.test(val)) return true;
  return false;
}

/**
 * Strictly parse a LIKO-12 .lk12 virtual disk.
 * Exported for standalone validation & cartridge-compiler.test.mjs.
 */
export function parseLk12Disk(inputBytes) {
  if (!(inputBytes instanceof Uint8Array) && !(inputBytes instanceof ArrayBuffer)) {
    return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
  }
  const bytes = inputBytes instanceof Uint8Array ? new Uint8Array(inputBytes) : new Uint8Array(inputBytes.slice(0));
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "LIKO-12 disk is empty" };
  }
  if (bytes.length > MAX_ROM_BYTES) {
    return { ok: false, code: "oversized_cartridge", reason: `LIKO-12 disk exceeds ${MAX_ROM_BYTES} bytes` };
  }
  for (let i = 0; i + 2 < bytes.length; i++) {
    if (bytes[i] === 0x1b && (
      (bytes[i + 1] === 0x4c && bytes[i + 2] === 0x4a) ||
      (i + 3 < bytes.length && bytes[i + 1] === 0x4c && bytes[i + 2] === 0x75 && bytes[i + 3] === 0x61)
    )) {
      return { ok: false, code: "bytecode_forbidden", reason: "binary Lua/LuaJIT bytecode is forbidden" };
    }
    if (bytes[i] === 0x00) {
      return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
    }
  }
  if (bytes[bytes.length - 1] === 0x00 || (bytes.length >= 2 && bytes[bytes.length - 2] === 0x00)) {
    return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
  }

  let text;
  try {
    text = _utf8Dec.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LIKO-12 disk is not valid UTF-8" };
  }

  const lines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  const headerLine = lines[0] || "";
  const headerMatch = headerLine.match(/^LK12;(OSData|OSGame);(.*)$/);
  if (!headerMatch) {
    return { ok: false, code: "invalid_magic", reason: "missing LK12;OSData; or LK12;OSGame; header" };
  }
  const diskKind = headerMatch[1];
  const headerParts = headerMatch[2].split(";").filter((p) => p.length > 0);
  const metadata = new Map();
  for (const part of headerParts) {
    const eq = part.indexOf("=");
    if (eq > 0) {
      const k = part.slice(0, eq).trim();
      const v = part.slice(eq + 1).trim();
      if (hasUnsafePath(k) || hasUnsafePath(v)) {
        return { ok: false, code: "path_traversal", reason: `unsafe metadata '${k}=${v}' in LK12 header` };
      }
      metadata.set(k, v);
    } else if (/[\x00-\x1f\x7f]/.test(part)) {
      return { ok: false, code: "corrupt_header", reason: "control character in LK12 header" };
    } else if (hasUnsafePath(part)) {
      return { ok: false, code: "path_traversal", reason: `unsafe header field '${part}'` };
    }
  }

  const sections = new Map();
  let curSection = null;
  let curLines = [];
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i];
    const secMatch = line.match(/^___(.*)___([ \t]*)$/);
    if (secMatch) {
      const name = secMatch[1];
      const trailing = secMatch[2];
      if (hasUnsafePath(name)) {
        return { ok: false, code: "path_traversal", reason: `unsafe section name '${name}'` };
      }
      if (trailing.length > 0 || name === "" || name === "." || !/^[a-zA-Z0-9_.-]+$/.test(name)) {
        return { ok: false, code: "invalid_section", reason: `invalid section name '${name}'` };
      }
      if (curSection !== null) sections.set(curSection, curLines.join("\n"));
      if (sections.has(name) || curSection === name) {
        return { ok: false, code: "duplicate_section", reason: `duplicate section '${name}' in LIKO-12 disk` };
      }
      if (sections.size >= MAX_SECTIONS) {
        return { ok: false, code: "too_many_sections", reason: `LIKO-12 disk exceeds ${MAX_SECTIONS} sections` };
      }
      curSection = name;
      curLines = [];
      continue;
    }
    if (curSection !== null) curLines.push(line);
  }
  if (curSection !== null) sections.set(curSection, curLines.join("\n"));

  const code = sections.get("luacode") ?? "";
  if (!code.trim()) {
    return { ok: false, code: "missing_luacode", reason: "LIKO-12 disk missing ___luacode___ section" };
  }

  let spriteW = 0;
  let spriteH = 0;
  let sprites = new Uint8Array(0);
  if (sections.has("spritesheet")) {
    const rawSheet = sections.get("spritesheet").trim();
    if (rawSheet) {
      const sheetLines = rawSheet.split("\n").map((l) => l.trim()).filter(Boolean);
      let startIdx = 0;
      const dimMatch = sheetLines[0].match(/^(\d+)x(\d+)$/i);
      if (dimMatch) {
        spriteW = parseInt(dimMatch[1], 10);
        spriteH = parseInt(dimMatch[2], 10);
        startIdx = 1;
      } else {
        spriteW = sheetLines[0].length;
        spriteH = sheetLines.length;
      }
      if (spriteW < 1 || spriteH < 1 || spriteW > MAX_SPRITESHEET_DIM || spriteH > MAX_SPRITESHEET_DIM) {
        return {
          ok: false,
          code: "invalid_spritesheet",
          reason: `spritesheet dimensions ${spriteW}x${spriteH} exceed ${MAX_SPRITESHEET_DIM}x${MAX_SPRITESHEET_DIM}`,
        };
      }
      const dataLines = sheetLines.slice(startIdx);
      if (dataLines.length < spriteH) {
        return { ok: false, code: "invalid_spritesheet", reason: "truncated spritesheet rows" };
      }
      sprites = new Uint8Array(spriteW * spriteH);
      for (let y = 0; y < spriteH; y++) {
        const row = dataLines[y];
        if (row.length < spriteW) {
          return { ok: false, code: "invalid_spritesheet", reason: `truncated spritesheet row ${y}` };
        }
        for (let x = 0; x < spriteW; x++) {
          const nib = parseInt(row[x], 16);
          if (!Number.isInteger(nib) || nib < 0 || nib > 15) {
            return { ok: false, code: "invalid_spritesheet", reason: `invalid hex pixel '${row[x]}' at (${x},${y})` };
          }
          sprites[y * spriteW + x] = nib;
        }
      }
    }
  }

  return {
    ok: true,
    diskKind,
    metadata,
    code,
    sectionCount: sections.size,
    spriteW,
    spriteH,
    sprites,
  };
}

/**
 * Pure-JS pre-compile validator for the LIKO-12 WASM core binary.
 */
export function validateLiko12CoreWasm(
  input,
  { maxMemoryBytes = LIKO12_CORE_MAX_MEMORY_BYTES, maxCoreBytes = LIKO12_MAX_CORE_WASM_BYTES } = {},
) {
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "core WASM must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length > maxCoreBytes) {
    return { ok: false, code: "core_too_large", reason: `WASM binary size ${bytes.length} exceeds limit ${maxCoreBytes}` };
  }
  if (bytes.length < 8) {
    return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  }
  if (
    bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_wasm_header", reason: "invalid WASM v1 magic/version" };
  }

  const maxPages = Math.floor(maxMemoryBytes / WASM_PAGE_BYTES);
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
      return { ok: false, code: "imports_forbidden", reason: "LIKO-12 core WASM must not contain an import section (section 2)" };
    }
    if (secId !== 0) {
      const order = WASM_SECTION_ORDER[secId];
      if (seenSections.has(secId) || order <= lastSectionOrder) {
        return { ok: false, code: "invalid_section_order", reason: `duplicate or out-of-order WASM section ${secId}` };
      }
      seenSections.add(secId);
      lastSectionOrder = order;
    }
    if (secId === 5) {
      const countRes = readLebU32(bytes, st, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value !== 1) {
        return { ok: false, code: "invalid_memory_count", reason: `WASM memory section must declare exactly 1 memory, found ${countRes.value}` };
      }
      if (st.pos >= secEnd) {
        return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
      }
      const flags = bytes[st.pos++];
      if (flags !== 0x01) {
        return { ok: false, code: "unbounded_memory", reason: `WASM memory must declare explicit maximum (flags=0x01), got 0x${flags.toString(16)}` };
      }
      const minRes = readLebU32(bytes, st, secEnd);
      if (!minRes.ok) return minRes;
      const maxRes = readLebU32(bytes, st, secEnd);
      if (!maxRes.ok) return maxRes;
      if (minRes.value > maxRes.value) {
        return { ok: false, code: "invalid_memory_limits", reason: "WASM memory min > max" };
      }
      if (maxRes.value > maxPages) {
        return { ok: false, code: "memory_too_large", reason: `WASM memory max ${maxRes.value} pages exceeds limit ${maxPages} pages` };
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

function compileCoreModule(rawCoreBytes) {
  if (rawCoreBytes instanceof WebAssembly.Module) {
    if (WebAssembly.Module.imports(rawCoreBytes).length !== 0) {
      return { ok: false, code: "imports_forbidden", reason: "LIKO-12 core WASM must have zero imports" };
    }
    return { ok: true, mod: rawCoreBytes, digest: null };
  }
  const valid = validateLiko12CoreWasm(rawCoreBytes);
  if (!valid.ok) return valid;
  const cached = _moduleCache.get(valid.digest);
  if (cached) return { ok: true, mod: cached, digest: valid.digest };
  const bytes = toBytes(rawCoreBytes);
  let mod;
  try {
    mod = new WebAssembly.Module(bytes);
  } catch (err) {
    return { ok: false, code: "wasm_compile_error", reason: err && err.message ? err.message : "failed to compile WASM module" };
  }
  if (WebAssembly.Module.imports(mod).length !== 0) {
    return { ok: false, code: "imports_forbidden", reason: "LIKO-12 core WASM must have zero imports" };
  }
  _moduleCache.set(valid.digest, mod);
  return { ok: true, mod, digest: valid.digest };
}

function instantiateCore(mod) {
  let inst;
  try {
    inst = new WebAssembly.Instance(mod, {});
  } catch (err) {
    return { ok: false, code: "wasm_instantiate_error", reason: err && err.message ? err.message : "failed to instantiate WASM core" };
  }
  const ex = inst.exports;
  if (!(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory", reason: "LIKO-12 core WASM does not export memory" };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof ex[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `LIKO-12 core WASM missing required export '${name}'` };
    }
  }
  const abi = ex.plaza_abi_version();
  if (abi !== 1) {
    return { ok: false, code: "unsupported_abi_version", reason: `LIKO-12 core ABI version ${abi} !== 1` };
  }
  return { ok: true, exports: ex, memory: ex.memory };
}

// ---------- Snapshot Base64 & LK12 Binary <-> JSON Codec ----------

function base64FromBytes(bytes) {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  return btoa(bin);
}

function bytesFromBase64(b64) {
  if (typeof b64 !== "string") throw new Error("base64 must be string");
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function decodeLk12StateToJson(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 16 + FB_PIXELS + STORAGE_BYTES + 64) throw new Error("truncated LK12 state");
  if (bytes[0] !== 0x4c || bytes[1] !== 0x4b || bytes[2] !== 0x31 || bytes[3] !== 0x32) {
    throw new Error("bad LK12 state magic");
  }
  const frameCount = dv.getUint32(4, true);
  const rngState = dv.getUint32(8, true);
  const drawColor = bytes[12];
  const halted = bytes[13] !== 0;
  const audioCount = dv.getUint16(14, true);
  let pos = 16;

  const fb = bytes.subarray(pos, pos + FB_PIXELS);
  pos += FB_PIXELS;
  const storage = bytes.subarray(pos, pos + STORAGE_BYTES);
  pos += STORAGE_BYTES;
  const palMap = Array.from(bytes.subarray(pos, pos + 16));
  pos += 16;
  const paltMap = Array.from(bytes.subarray(pos, pos + 16));
  pos += 16;
  const buttons = Array.from(bytes.subarray(pos, pos + 16));
  pos += 16;
  const prevButtons = Array.from(bytes.subarray(pos, pos + 16));
  pos += 16;

  const audioEvents = [];
  for (let i = 0; i < audioCount; i++) {
    const id = dv.getInt32(pos, true);
    const frame = dv.getUint32(pos + 4, true);
    pos += 8;
    audioEvents.push({ kind: "sfx", id, frame, muted: true });
  }

  // Decode VMST binary section
  const readU32 = () => { const v = dv.getUint32(pos, true); pos += 4; return v; };
  const readStr = () => {
    const len = readU32();
    const s = _utf8Dec.decode(bytes.subarray(pos, pos + len));
    pos += len;
    return s;
  };
  const readVal = () => {
    const tag = bytes[pos++];
    switch (tag) {
      case 0: return { t: "nil" };
      case 1: return { t: "bool", v: bytes[pos++] !== 0 };
      case 2: { const v = dv.getFloat64(pos, true); pos += 8; return { t: "num", v }; }
      case 3: return { t: "str", v: readStr() };
      case 4: return { t: "ref", id: readU32() };
      case 5: {
        const sid = bytes[pos++];
        return { t: "stdlib", name: STDLIB_ID_TO_NAME[sid] || "math" };
      }
      case 6: return { t: "fn", id: readU32() };
      default: return { t: "nil" };
    }
  };

  /* funcCount */ readU32();
  const tblN = readU32();
  /* envN */ readU32();
  /* clsN */ readU32();
  const userGN = readU32();
  const delGN = readU32();

  const userGlobals = [];
  for (let i = 0; i < userGN; i++) {
    const name = readStr();
    const val = readVal();
    userGlobals.push([name, val]);
  }
  for (let i = 0; i < delGN; i++) readStr();

  const heap = [];
  for (let i = 0; i < tblN; i++) {
    const ec = readU32();
    const entries = [];
    for (let j = 0; j < ec; j++) {
      const k = readVal();
      const v = readVal();
      entries.push([k, v]);
    }
    heap.push({ t: "tbl", entries });
  }

  return {
    fbBase64: base64FromBytes(fb),
    storageBase64: base64FromBytes(storage),
    palMap,
    paltMap,
    drawColor,
    buttons,
    prevButtons,
    frameCount,
    halted,
    rngState,
    audioEvents,
    heap,
    userGlobals,
  };
}

const FORBIDDEN_VAR_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const EMPTY_FROZEN_VARS = Object.freeze({});

function freezeVariableTree(root) {
  if (root === null || typeof root !== "object") return root;
  const stack = [root];
  const seen = new Set();
  while (stack.length > 0) {
    const cur = stack.pop();
    if (cur === null || typeof cur !== "object" || seen.has(cur)) continue;
    seen.add(cur);
    if (Array.isArray(cur)) {
      for (let i = 0; i < cur.length; i++) {
        const el = cur[i];
        if (el !== null && typeof el === "object" && !seen.has(el)) {
          stack.push(el);
        }
      }
    } else {
      const keys = Object.keys(cur);
      for (let i = 0; i < keys.length; i++) {
        const v = cur[keys[i]];
        if (v !== null && typeof v === "object" && !seen.has(v)) {
          stack.push(v);
        }
      }
    }
    Object.freeze(cur);
  }
  return root;
}

function extractLk12Variables(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.length < 16 + FB_PIXELS + STORAGE_BYTES + 64) return EMPTY_FROZEN_VARS;
  if (bytes[0] !== 0x4c || bytes[1] !== 0x4b || bytes[2] !== 0x31 || bytes[3] !== 0x32) return EMPTY_FROZEN_VARS;
  const audioCount = dv.getUint16(14, true);
  let pos = 16 + FB_PIXELS + STORAGE_BYTES + 64 + audioCount * 8;
  if (pos + 24 > bytes.length) return EMPTY_FROZEN_VARS;
  const readU32 = () => { const v = dv.getUint32(pos, true); pos += 4; return v; };
  const readStr = () => { const len = readU32(); const s = _utf8Dec.decode(bytes.subarray(pos, pos + len)); pos += len; return s; };
  const readVal = () => {
    const tag = bytes[pos++];
    switch (tag) {
      case 0: return { t: "nil" };
      case 1: return { t: "bool", v: bytes[pos++] !== 0 };
      case 2: { const v = dv.getFloat64(pos, true); pos += 8; return { t: "num", v }; }
      case 3: return { t: "str", v: readStr() };
      case 4: return { t: "ref", id: readU32() };
      case 5: { pos += 1; return { t: "stdlib" }; }
      case 6: { readU32(); return { t: "fn" }; }
      default: return { t: "nil" };
    }
  };
  /* funcCount */ readU32();
  const tblN = readU32();
  /* envN */ readU32();
  /* clsN */ readU32();
  const userGN = readU32();
  const delGN = readU32();

  const userGlobals = [];
  for (let i = 0; i < userGN; i++) userGlobals.push([readStr(), readVal()]);
  for (let i = 0; i < delGN; i++) { const len = readU32(); pos += len; }
  const heap = [];
  for (let i = 0; i < tblN; i++) {
    const ec = readU32();
    const entries = [];
    for (let j = 0; j < ec; j++) entries.push([readVal(), readVal()]);
    heap.push(entries);
  }
  const resolveVal = (v, depth, seen) => {
    if (!v || typeof v !== "object") return undefined;
    if (v.t === "nil") return null;
    if (v.t === "bool" || v.t === "str") return v.v;
    if (v.t === "num") return Number.isFinite(v.v) ? (Object.is(v.v, -0) ? 0 : v.v) : null;
    if (v.t === "ref") {
      const idx = v.id;
      if (depth >= 3 || !Number.isInteger(idx) || idx < 0 || idx >= heap.length || seen.has(idx)) {
        return undefined;
      }
      seen.add(idx);
      const obj = Object.create(null);
      for (const [tk, tv] of heap[idx]) {
        const rk = tk && (tk.t === "str" || tk.t === "num") ? String(tk.v) : null;
        if (!rk || FORBIDDEN_VAR_KEYS.has(rk)) continue;
        const rv = resolveVal(tv, depth + 1, seen);
        if (rv !== undefined) obj[rk] = rv;
      }
      seen.delete(idx);
      return obj;
    }
    return undefined;
  };
  const out = {};
  const seen = new Set();
  for (const [name, val] of userGlobals) {
    if (typeof name !== "string" || FORBIDDEN_VAR_KEYS.has(name)) continue;
    const rv = resolveVal(val, 0, seen);
    if (rv !== undefined) out[name] = rv;
  }
  return freezeVariableTree(out);
}

function lookupVariablePath(vars, path) {
  if (!vars || typeof path !== "string" || path.length === 0) return undefined;
  const parts = path.split(".");
  let cur = vars;
  for (const seg of parts) {
    if (!seg || FORBIDDEN_VAR_KEYS.has(seg)) return undefined;
    if (cur === null || cur === undefined || typeof cur !== "object") return undefined;
    if (!Object.prototype.hasOwnProperty.call(cur, seg)) return undefined;
    cur = cur[seg];
  }
  return cur;
}

function validateAndEncodeJsonToLk12(s, funcCount) {
  if (!s || typeof s !== "object") return { ok: false, code: "invalid_payload", reason: "missing vm state" };
  if (!Array.isArray(s.heap) || s.heap.length > MAX_TOTAL_ALLOC ||
      !Array.isArray(s.userGlobals) || s.userGlobals.length > MAX_TABLE_ENTRIES) {
    return { ok: false, code: "invalid_payload", reason: "invalid heap/globals in save" };
  }
  if (!Number.isInteger(s.frameCount) || s.frameCount < 0) {
    return { ok: false, code: "invalid_payload", reason: "invalid frameCount in save" };
  }
  const nextPalMap = new Uint8Array(16);
  for (let i = 0; i < 16; i++) nextPalMap[i] = i;
  if (s.palMap !== undefined) {
    if (!Array.isArray(s.palMap) || s.palMap.length !== 16) {
      return { ok: false, code: "invalid_payload", reason: "invalid palMap in save" };
    }
    for (let i = 0; i < 16; i++) {
      const v = s.palMap[i];
      if (!Number.isInteger(v) || v < 0 || v > 15) {
        return { ok: false, code: "invalid_payload", reason: "palMap entry out of 0..15 range in save" };
      }
      nextPalMap[i] = v;
    }
  }
  const nextPaltMap = new Uint8Array(16);
  nextPaltMap[0] = 1;
  if (s.paltMap !== undefined) {
    if (!Array.isArray(s.paltMap) || s.paltMap.length !== 16) {
      return { ok: false, code: "invalid_payload", reason: "invalid paltMap in save" };
    }
    for (let i = 0; i < 16; i++) {
      const v = s.paltMap[i];
      if (v !== 0 && v !== 1 && typeof v !== "boolean") {
        return { ok: false, code: "invalid_payload", reason: "invalid paltMap entry in save" };
      }
      nextPaltMap[i] = v ? 1 : 0;
    }
  }
  if (s.drawColor !== undefined && (!Number.isInteger(s.drawColor) || s.drawColor < 0 || s.drawColor > 15)) {
    return { ok: false, code: "invalid_payload", reason: "invalid drawColor in save" };
  }
  const nextButtons = new Uint8Array(16);
  if (s.buttons !== undefined) {
    if (!Array.isArray(s.buttons) || s.buttons.length !== 16) {
      return { ok: false, code: "invalid_payload", reason: "invalid buttons in save" };
    }
    for (let i = 0; i < 16; i++) {
      const v = s.buttons[i];
      if (v !== 0 && v !== 1 && typeof v !== "boolean") {
        return { ok: false, code: "invalid_payload", reason: "invalid buttons entry in save" };
      }
      nextButtons[i] = v ? 1 : 0;
    }
  }
  const nextPrevButtons = new Uint8Array(16);
  if (s.prevButtons !== undefined) {
    if (!Array.isArray(s.prevButtons) || s.prevButtons.length !== 16) {
      return { ok: false, code: "invalid_payload", reason: "invalid prevButtons in save" };
    }
    for (let i = 0; i < 16; i++) {
      const v = s.prevButtons[i];
      if (v !== 0 && v !== 1 && typeof v !== "boolean") {
        return { ok: false, code: "invalid_payload", reason: "invalid prevButtons entry in save" };
      }
      nextPrevButtons[i] = v ? 1 : 0;
    }
  }
  if (s.halted !== undefined && typeof s.halted !== "boolean") {
    return { ok: false, code: "invalid_payload", reason: "invalid halted flag in save" };
  }
  if (s.rngState !== undefined && (!Number.isInteger(s.rngState) || s.rngState < 0 || s.rngState > 0xffffffff)) {
    return { ok: false, code: "invalid_payload", reason: "invalid rngState in save" };
  }
  const nextAudioEvents = [];
  if (s.audioEvents !== undefined) {
    if (!Array.isArray(s.audioEvents) || s.audioEvents.length > MAX_AUDIO_EVENTS) {
      return { ok: false, code: "invalid_payload", reason: "invalid audioEvents in save" };
    }
    for (const ev of s.audioEvents) {
      if (!ev || typeof ev !== "object" || Array.isArray(ev)) {
        return { ok: false, code: "invalid_payload", reason: "invalid audioEvent entry in save" };
      }
      for (const k of Object.keys(ev)) {
        if (k !== "kind" && k !== "id" && k !== "frame" && k !== "muted") {
          return { ok: false, code: "invalid_payload", reason: `unexpected audioEvent field '${k}' in save` };
        }
      }
      if (
        ev.kind !== "sfx" ||
        !Number.isInteger(ev.id) ||
        !Number.isInteger(ev.frame) || ev.frame < 0 ||
        (ev.muted !== undefined && typeof ev.muted !== "boolean")
      ) {
        return { ok: false, code: "invalid_payload", reason: "malformed audioEvent entry in save" };
      }
      nextAudioEvents.push({ id: ev.id, frame: ev.frame });
    }
  }

  let totalHeapSlots = 0;
  for (let id = 0; id < s.heap.length; id++) {
    const node = s.heap[id];
    if (!node || typeof node !== "object" || node.t !== "tbl" ||
        !Array.isArray(node.entries) || node.entries.length > MAX_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "corrupt or oversized heap table in save" };
    }
    totalHeapSlots += 1 + node.entries.length;
    if (totalHeapSlots > MAX_TOTAL_ALLOC) {
      return { ok: false, code: "alloc_limit", reason: `restored heap exceeds allocation cap (${MAX_TOTAL_ALLOC})` };
    }
  }

  // O(N) 3-color cycle check across heap table references
  const color = new Uint8Array(s.heap.length);
  for (let id = 0; id < s.heap.length; id++) {
    if (color[id] !== 0) continue;
    const stack = [{ id, idx: 0, edges: null }];
    color[id] = 1;
    while (stack.length > 0) {
      const top = stack[stack.length - 1];
      if (top.edges === null) {
        const node = s.heap[top.id];
        const edges = [];
        for (const pair of node.entries) {
          if (!Array.isArray(pair) || pair.length !== 2) {
            return { ok: false, code: "invalid_payload", reason: "corrupt table entry in save" };
          }
          for (const end of pair) {
            if (end && typeof end === "object" && end.t === "ref") {
              if (!Object.prototype.hasOwnProperty.call(end, "id") || !Number.isInteger(end.id) || end.id < 0 || end.id >= s.heap.length) {
                return { ok: false, code: "corrupt_heap_ref", reason: "heap ref out of bounds" };
              }
              edges.push(end.id);
            }
          }
        }
        top.edges = edges;
      }
      if (top.idx < top.edges.length) {
        const nxt = top.edges[top.idx++];
        if (color[nxt] === 1) return { ok: false, code: "cyclic_heap", reason: "cycle detected in save heap" };
        if (color[nxt] === 0) { color[nxt] = 1; stack.push({ id: nxt, idx: 0, edges: null }); }
      } else {
        color[top.id] = 2;
        stack.pop();
      }
    }
  }

  let nextFb;
  let nextStorage;
  try {
    nextFb = bytesFromBase64(s.fbBase64);
    nextStorage = bytesFromBase64(s.storageBase64);
  } catch {
    return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save" };
  }
  if (nextFb.length !== FB_PIXELS || nextStorage.length !== STORAGE_BYTES) {
    return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
  }
  for (let i = 0; i < nextFb.length; i++) {
    if (nextFb[i] >= 16) {
      return { ok: false, code: "invalid_payload", reason: "framebuffer pixel index out of 0..15 range in save" };
    }
  }

  // Validate all values and serialize to binary LK12
  let buf = new Uint8Array(131072);
  let dv = new DataView(buf.buffer);
  let pos = 0;
  const ensure = (extra) => {
    const need = pos + extra;
    if (need <= buf.length) return;
    let nextCap = buf.length;
    while (nextCap < need) nextCap *= 2;
    const next = new Uint8Array(nextCap);
    next.set(buf.subarray(0, pos));
    buf = next;
    dv = new DataView(buf.buffer);
  };
  const pushBytes = (u8) => { ensure(u8.length); buf.set(u8, pos); pos += u8.length; };
  const pushU8 = (v) => { ensure(1); buf[pos++] = v & 0xff; };
  const pushU16 = (v) => { ensure(2); dv.setUint16(pos, v & 0xffff, true); pos += 2; };
  const pushU32 = (v) => { ensure(4); dv.setUint32(pos, v >>> 0, true); pos += 4; };
  const pushI32 = (v) => { ensure(4); dv.setInt32(pos, v | 0, true); pos += 4; };
  const pushF64 = (v) => { ensure(8); dv.setFloat64(pos, v, true); pos += 8; };
  const pushStr = (str) => { const b = _utf8Enc.encode(str); pushU32(b.length); pushBytes(b); };

  const encodeVal = (v) => {
    if (!v || typeof v !== "object") return { ok: false, code: "invalid_payload", reason: "bad value tag" };
    switch (v.t) {
      case "nil": pushU8(0); return { ok: true };
      case "bool":
        if (typeof v.v !== "boolean") return { ok: false, code: "invalid_payload", reason: "bad boolean" };
        pushU8(1); pushU8(v.v ? 1 : 0); return { ok: true };
      case "num":
        if (typeof v.v !== "number" || !Number.isFinite(v.v)) return { ok: false, code: "invalid_payload", reason: "bad number" };
        pushU8(2); pushF64(v.v); return { ok: true };
      case "str":
        if (typeof v.v !== "string" || v.v.length > MAX_STRING_LEN) return { ok: false, code: "invalid_payload", reason: "bad string" };
        pushU8(3); pushStr(v.v); return { ok: true };
      case "ref":
        if (!Object.prototype.hasOwnProperty.call(v, "id") || !Number.isInteger(v.id) || v.id < 0 || v.id >= s.heap.length) {
          return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap ref" };
        }
        pushU8(4); pushU32(v.id); return { ok: true };
      case "stdlib": {
        const sid = typeof v.name === "string" && Object.prototype.hasOwnProperty.call(STDLIB_NAME_TO_ID, v.name)
          ? STDLIB_NAME_TO_ID[v.name] : 0;
        if (!sid) return { ok: false, code: "invalid_payload", reason: `unknown stdlib '${String(v.name)}'` };
        pushU8(5); pushU8(sid); return { ok: true };
      }
      case "fn":
        if (!Number.isInteger(v.id) || v.id < 1 || v.id > funcCount) {
          return { ok: false, code: "invalid_payload", reason: `missing function id ${v.id}` };
        }
        pushU8(6); pushU32(v.id); return { ok: true };
      default:
        return { ok: false, code: "invalid_payload", reason: `unknown tag '${v.t}'` };
    }
  };

  // Header (16 bytes)
  const hdr = new Uint8Array(16);
  hdr[0] = 0x4c; hdr[1] = 0x4b; hdr[2] = 0x31; hdr[3] = 0x32; // "LK12"
  const hdv = new DataView(hdr.buffer);
  hdv.setUint32(4, s.frameCount >>> 0, true);
  hdv.setUint32(8, (s.rngState !== undefined ? s.rngState : 0x85ebca6b) >>> 0, true);
  hdr[12] = s.drawColor !== undefined ? s.drawColor : 15;
  hdr[13] = s.halted ? 1 : 0;
  hdv.setUint16(14, nextAudioEvents.length, true);
  pushBytes(hdr);
  pushBytes(nextFb);
  pushBytes(nextStorage);
  pushBytes(nextPalMap);
  pushBytes(nextPaltMap);
  pushBytes(nextButtons);
  pushBytes(nextPrevButtons);
  for (const ev of nextAudioEvents) {
    pushI32(ev.id);
    pushU32(ev.frame);
  }

  // VMST header
  pushU32(funcCount);
  pushU32(s.heap.length);
  pushU32(0); // envs
  pushU32(0); // closures
  pushU32(s.userGlobals.length);
  pushU32(0); // deletedGlobals

  for (const pair of s.userGlobals) {
    if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
      return { ok: false, code: "invalid_payload", reason: "bad userGlobal entry" };
    }
    pushStr(pair[0]);
    const er = encodeVal(pair[1]);
    if (!er.ok) return er;
  }
  for (let id = 0; id < s.heap.length; id++) {
    const entries = s.heap[id].entries;
    pushU32(entries.length);
    for (const pair of entries) {
      if (!Array.isArray(pair) || pair.length !== 2) {
        return { ok: false, code: "invalid_payload", reason: "corrupt table entry in save" };
      }
      const ek = encodeVal(pair[0]);
      if (!ek.ok) return ek;
      const ev = encodeVal(pair[1]);
      if (!ev.ok) return ev;
    }
  }

  return { ok: true, bytes: buf.subarray(0, pos) };
}

/**
 * Create a Contract #3 + #4 compliant clean-room LIKO-12 WASM adapter.
 */
export function createLiko12Adapter(options = {}, extraOpts = undefined) {
  const { descriptor: validatedDesc } = resolveSingleSystemAdapterDescriptor(
    options,
    "liko12",
    "LIKO-12",
    LIKO12_SYSTEM_DESCRIPTOR,
  );
  const primaryOpts =
    options !== null && options !== undefined && typeof options === "object" && !Array.isArray(options)
      ? options
      : {};
  const secondaryOpts =
    extraOpts !== null && extraOpts !== undefined && typeof extraOpts === "object" && !Array.isArray(extraOpts)
      ? extraOpts
      : {};
  const rawMaxFuel = secondaryOpts.maxFuelPerFrame ?? primaryOpts.maxFuelPerFrame;
  const maxFuelPerFrame =
    Number.isInteger(rawMaxFuel) && rawMaxFuel > 0
      ? rawMaxFuel
      : validatedDesc.limits.maxFuelPerFrame || DEFAULT_MAX_FUEL;
  const descRes = validateSystemDescriptor(validatedDesc);
  if (!descRes.ok) throw new Error(`invalid LIKO-12 descriptor: ${descRes.errors.join("; ")}`);
  const descriptor = descRes.value;

  let coreWasmBytes =
    secondaryOpts.coreWasmModule ||
    primaryOpts.coreWasmModule ||
    secondaryOpts.coreWasmBytes ||
    primaryOpts.coreWasmBytes ||
    null;
  let coreMod = null;
  let core = null;

  let loaded = false;
  let paused = false;
  let pinnedBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let lastErrorCode = null;
  let varCacheGen = 0;
  let cachedVarsGen = -1;
  let cachedVars = null;

  function ensureCoreModule(overrideBytes) {
    const raw = overrideBytes || coreWasmBytes;
    if (!raw) {
      return { ok: false, code: "missing_core_wasm", reason: "LIKO-12 adapter requires coreWasmBytes or coreWasmModule (zero JS VM fallback)" };
    }
    const res = compileCoreModule(raw);
    if (!res.ok) return res;
    if (overrideBytes) coreWasmBytes = overrideBytes;
    coreMod = res.mod;
    return res;
  }

  function loadIntoFreshCore(bytesCopy, overrideCoreBytes) {
    const disk = parseLk12Disk(bytesCopy);
    if (!disk.ok) return disk;
    const modRes = ensureCoreModule(overrideCoreBytes);
    if (!modRes.ok) return modRes;
    const instRes = instantiateCore(modRes.mod);
    if (!instRes.ok) return instRes;

    const ex = instRes.exports;
    const mem = new Uint8Array(instRes.memory.buffer);
    ex.liko12_reset();
    const romPtr = ex.liko12_get_rom_ptr();
    const romCap = ex.liko12_get_rom_cap();
    if (bytesCopy.length > romCap) {
      return { ok: false, code: "oversized_cartridge", reason: `LIKO-12 disk exceeds core ROM cap ${romCap}` };
    }
    mem.set(bytesCopy, romPtr);
    const rc = ex.liko12_load_rom(bytesCopy.length);
    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      return { ok: false, code, reason: `LIKO-12 core rejected disk (${code})` };
    }
    return { ok: true, core: instRes };
  }

  function validate(bytes) {
    const disk = parseLk12Disk(bytes);
    if (!disk.ok) return disk;
    const rawBytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    if (coreWasmBytes) {
      const modRes = ensureCoreModule(null);
      if (!modRes.ok) return modRes;
      const instRes = instantiateCore(modRes.mod);
      if (!instRes.ok) return instRes;
      const ex = instRes.exports;
      ex.liko12_reset();
      new Uint8Array(instRes.memory.buffer).set(rawBytes, ex.liko12_get_rom_ptr());
      const rc = ex.liko12_load_rom(rawBytes.length);
      if (rc !== 0) {
        const code = CORE_ERROR_CODES[rc] || "syntax_error";
        return { ok: false, code, reason: `LIKO-12 validation failed (${code})` };
      }
    }
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: sha256Hex(rawBytes),
      sizeBytes: rawBytes.length,
      diskKind: disk.diskKind,
      sectionCount: disk.sectionCount,
    };
  }

  function readAudioEventsFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.liko12_get_audio_count();
    const ptr = ex.liko12_get_audio_ptr();
    const dv = new DataView(core.memory.buffer, ptr, count * 8);
    const out = [];
    for (let i = 0; i < count; i++) {
      out.push(Object.freeze({
        kind: "sfx",
        id: dv.getInt32(i * 8, true),
        frame: dv.getUint32(i * 8 + 4, true),
        muted: true,
      }));
    }
    return Object.freeze(out);
  }

  function runOneFrame() {
    if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    const ex = core.exports;
    if (ex.liko12_get_halted() !== 0) {
      const code = CORE_ERROR_CODES[ex.liko12_get_last_error()] || lastErrorCode || "halted";
      return { ok: false, ran: false, code, frameCount: ex.liko12_get_frame_count(), frameDirty: ex.liko12_get_frame_dirty() !== 0 };
    }
    const t0 = nowMs();
    const rc = ex.liko12_run_frame(maxFuelPerFrame);
    const elapsed = nowMs() - t0;
    guestMs = elapsed;
    frameMs = elapsed;
    abiMs = 0;
    if (elapsed > BUDGET_MS) budgetMisses += 1;
    const fc = ex.liko12_get_frame_count();
    const dirty = ex.liko12_get_frame_dirty() !== 0;
    if (rc !== 0) {
      const code = CORE_ERROR_CODES[rc] || "runtime_error";
      lastErrorCode = code;
      return { ok: false, ran: false, code, reason: `LIKO-12 runtime error (${code})`, frameCount: fc, frameDirty: dirty };
    }
    lastErrorCode = null;
    return { ok: true, ran: true, frameCount: fc, frameDirty: dirty };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate,
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const t0 = nowMs();
      if (!(bytes instanceof Uint8Array) && !(bytes instanceof ArrayBuffer)) {
        lastErrorCode = "invalid_input";
        return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
      }
      const copy = bytes instanceof Uint8Array ? new Uint8Array(bytes) : new Uint8Array(bytes.slice(0));
      const res = loadIntoFreshCore(copy, meta.coreWasmModule || meta.coreWasmBytes || null);
      loadMs = nowMs() - t0;
      if (!res.ok) {
        lastErrorCode = res.code;
        return res;
      }
      pinnedBytes = copy;
      loadedSha256 = sha256Hex(copy);
      loadedCartId = typeof meta.cartId === "string" && meta.cartId.trim() ? meta.cartId.trim() : `liko12/${loadedSha256.slice(0, 12)}`;
      core = res.core;
      loaded = true;
      paused = false;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
      varCacheGen += 1;
      return { ok: true, sha256: loadedSha256, cartId: loadedCartId };
    },
    runFrame() {
      if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) {
        const ex = core.exports;
        return { ok: true, ran: false, paused: true, frameCount: ex.liko12_get_frame_count(), frameDirty: ex.liko12_get_frame_dirty() !== 0 };
      }
      varCacheGen += 1;
      return runOneFrame();
    },
    step() {
      varCacheGen += 1;
      return runOneFrame();
    },
    tickTimer() {
      if (!loaded || !core) return { ok: false, frameCount: 0 };
      return { ok: true, paused, frameCount: core.exports.liko12_get_frame_count() };
    },
    setInput(state) {
      if (!loaded || !core || !state || typeof state !== "object") return false;
      if (Array.isArray(state.buttons)) {
        for (let b = 0; b < 16; b++) {
          core.exports.liko12_set_button(b, state.buttons[b] ? 1 : 0);
        }
      }
      return true;
    },
    keyDown(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      core.exports.liko12_set_button(KEY_TO_BTN[key], 1);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      core.exports.liko12_set_button(KEY_TO_BTN[key], 0);
      return true;
    },
    sendText() {
      return { ok: false, reason: "liko12 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const ex = core.exports;
      const dirty = ex.liko12_get_frame_dirty() !== 0;
      ex.liko12_render_rgba();
      const ptr = ex.liko12_get_fb_ptr();
      const len = ex.liko12_get_fb_len();
      const rgba = new Uint8Array(core.memory.buffer, ptr, len).slice();
      ex.liko12_clear_frame_dirty();
      return { width: WIDTH, height: HEIGHT, rgba, dirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      const res = loadIntoFreshCore(new Uint8Array(pinnedBytes), null);
      if (!res.ok) { lastErrorCode = res.code; return res; }
      core = res.core;
      paused = false;
      lastErrorCode = null;
      varCacheGen += 1;
      return { ok: true, sha256: loadedSha256 };
    },
    eject() {
      loaded = false;
      paused = false;
      pinnedBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      core = null;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
      varCacheGen += 1;
      cachedVars = null;
    },
    snapshot() {
      if (!loaded || !core) return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      try {
        const ex = core.exports;
        const len = ex.liko12_save_state();
        if (len === 0) return { ok: false, code: "snapshot_failed", reason: "WASM core failed to serialize state" };
        const ptr = ex.liko12_get_state_ptr();
        const bin = new Uint8Array(core.memory.buffer, ptr, len).slice();
        const vmState = decodeLk12StateToJson(bin);
        const envelope = createSaveEnvelope({
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          cartId: loadedCartId,
          sha256: loadedSha256,
          stateVersion: 1,
          payload: { paused, vmState },
        });
        return { ok: true, envelope };
      } catch (err) {
        if (err instanceof RangeError) {
          return { ok: false, code: "payload_too_complex", reason: err.message };
        }
        return { ok: false, code: "snapshot_failed", reason: err.message };
      }
    },
    restore(blob) {
      if (!loaded || !core) return { ok: false, code: "not_loaded", reason: "load cartridge before restoring snapshot" };
      let valid;
      try {
        valid = validateSaveEnvelope(blob, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: loadedSha256,
        });
      } catch (err) {
        lastErrorCode = "invalid_payload";
        return {
          ok: false,
          code: "invalid_payload",
          reason: (err && err.message) || "save envelope validation failed",
        };
      }
      if (!valid.ok) { lastErrorCode = valid.code; return valid; }
      if (valid.value.stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return { ok: false, code: "future_state_version", reason: `save stateVersion ${valid.value.stateVersion} newer than supported 1` };
      }
      if (valid.value.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `save stateVersion ${valid.value.stateVersion} is not supported (expected 1)` };
      }
      const p = valid.value.payload;
      if (!p || typeof p !== "object" || typeof p.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "invalid liko12 save payload" };
      }
      const ex = core.exports;
      const encRes = validateAndEncodeJsonToLk12(p.vmState, ex.liko12_get_func_count());
      if (!encRes.ok) { lastErrorCode = encRes.code; return encRes; }
      const stateCap = ex.liko12_get_state_cap();
      if (encRes.bytes.length > stateCap) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "encoded state exceeds WASM state buffer" };
      }
      const statePtr = ex.liko12_get_state_ptr();
      new Uint8Array(core.memory.buffer).set(encRes.bytes, statePtr);
      const rc = ex.liko12_load_state(encRes.bytes.length);
      if (rc !== 0) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "WASM core rejected restored state" };
      }
      paused = p.paused;
      lastErrorCode = null;
      varCacheGen += 1;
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
        frameCount: ex ? ex.liko12_get_frame_count() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: ex ? ex.liko12_get_fuel_used() : 0,
        memBytes: ex ? FB_PIXELS + STORAGE_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? ex.liko12_get_halted() !== 0 : true),
        frameDirty: ex ? ex.liko12_get_frame_dirty() !== 0 : false,
        audioEvents: ex ? ex.liko12_get_audio_count() : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getStorage() {
      if (!loaded || !core) return new Uint8Array(STORAGE_BYTES);
      const ex = core.exports;
      return new Uint8Array(core.memory.buffer, ex.liko12_get_storage_ptr(), ex.liko12_get_storage_len()).slice();
    },
    getAudioEvents: readAudioEventsFromCore,
    getVariables() {
      if (!loaded || !core) return EMPTY_FROZEN_VARS;
      if (cachedVars && cachedVarsGen === varCacheGen) return cachedVars;
      try {
        const ex = core.exports;
        const len = ex.liko12_save_state();
        if (len === 0) return EMPTY_FROZEN_VARS;
        const bin = new Uint8Array(core.memory.buffer, ex.liko12_get_state_ptr(), len);
        cachedVars = extractLk12Variables(bin);
        cachedVarsGen = varCacheGen;
        return cachedVars;
      } catch {
        return EMPTY_FROZEN_VARS;
      }
    },
    readVariable(path) {
      if (!loaded || !core) return undefined;
      if (!cachedVars || cachedVarsGen !== varCacheGen) {
        try {
          const ex = core.exports;
          const len = ex.liko12_save_state();
          if (len === 0) return undefined;
          const bin = new Uint8Array(core.memory.buffer, ex.liko12_get_state_ptr(), len);
          cachedVars = extractLk12Variables(bin);
          cachedVarsGen = varCacheGen;
        } catch {
          return undefined;
        }
      }
      return lookupVariablePath(cachedVars, path);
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
          vramSize: FB_PIXELS,
          regions: [],
        };
      }
      const ex = core.exports;
      return {
        pc: ex.liko12_get_pc(),
        registers: {
          drawColor: ex.liko12_get_draw_color(),
          rngState: ex.liko12_get_rng_state() >>> 0,
          globalCount: ex.liko12_get_global_count(),
          fuelUsed: ex.liko12_get_fuel_used(),
        },
        flags: {
          halted: ex.liko12_get_halted() !== 0,
          paused,
        },
        cycleCount: 0,
        frameCount: ex.liko12_get_frame_count(),
        memorySize: FB_PIXELS + STORAGE_BYTES,
        vramSize: FB_PIXELS,
        regions: [
          { name: "framebuffer", offset: 0, size: FB_PIXELS },
          { name: "storage", offset: FB_PIXELS, size: STORAGE_BYTES },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new Uint8Array(0);
      const totalSize = FB_PIXELS + STORAGE_BYTES;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) return new Uint8Array(0);
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) return new Uint8Array(0);
      const end = Math.min(totalSize, start + len);
      const out = new Uint8Array(end - start);
      const ex = core.exports;
      for (let i = 0; i < out.length; i++) {
        out[i] = ex.liko12_read_byte(start + i);
      }
      return out;
    },
    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      const totalSize = FB_PIXELS + STORAGE_BYTES;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= totalSize) return false;
      try {
        const ex = core.exports;
        const ptr =
          offset < FB_PIXELS
            ? (ex.liko12_get_fb_idx_ptr() >>> 0) + offset
            : (ex.liko12_get_storage_ptr() >>> 0) + (offset - FB_PIXELS);
        if (ptr >= core.memory.buffer.byteLength) return false;
        new Uint8Array(core.memory.buffer)[ptr] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },
    getVramSnapshot() {
      if (!loaded || !core) return { width: WIDTH, height: HEIGHT, pixels: new Uint8Array(0) };
      const ex = core.exports;
      ex.liko12_render_rgba();
      const pixels = new Uint8Array(core.memory.buffer, ex.liko12_get_fb_ptr(), ex.liko12_get_fb_len()).slice();
      return { width: WIDTH, height: HEIGHT, pixels };
    },
  });
}

export function createAdapter(options, extraOpts) {
  return createLiko12Adapter(options, extraOpts);
}
