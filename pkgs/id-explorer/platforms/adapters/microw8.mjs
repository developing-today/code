// Clean-room bounded MicroW8 adapter (Contract #3, Epic #31813, #31700).
//
// Implements the public MicroW8 specification (https://exoticorn.github.io/microw8/docs/) with:
// - Raw .wasm and .uw8 container validation with strict anti-decompression-bomb guards
//   checked BEFORE any decoding or allocation (<= 256 KiB uncompressed, <= 16:1 ratio)
// - Pure-JS pre-compile W3C WASM binary validator (allowlisted env imports only,
//   no start section, no duplicate memory, <= 4 pages / 256 KiB linear memory)
// - Defense-in-depth WebAssembly.Module.imports() check
// - 320x240 8bpp indexed framebuffer @ 0x00078, 256-color RGBA palette @ 0x13000
// - Deterministic TIME_MS @ 0x40, BUTTONS @ 0x44, MOUSE_X/Y @ 0x48/0x4a
// - Safe allowlisted env math/graphics helpers only (zero fs/net/eval/console/clock escapes)

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { createTelemetryCollector } from "../vm-telemetry.mjs";
import {
  DEFAULT_MAX_TABLES,
  DEFAULT_MAX_TABLE_ELEMENTS,
  createInterpretedMemory,
  instantiateWasmInterpreted,
  parseWasmModule,
} from "../wasm-interpreter.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  defaultRegistry,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
  formatCanonicalBoardId,
  createReplayMetadata,
} from "../system-registry.mjs";

export const MW8_WIDTH = 320;
export const MW8_HEIGHT = 240;
export const MW8_PAGE_BYTES = 65536;
export const MW8_MAX_PAGES = 4;
export const MW8_MAX_MEMORY_BYTES = MW8_PAGE_BYTES * MW8_MAX_PAGES; // 262144
export const MW8_MAX_ROM_BYTES = 262_144;
export const MW8_MAX_COMPRESSION_RATIO = 16;

export const MW8_TIME_MS_ADDR = 0x00040;
export const MW8_BUTTONS_ADDR = 0x00044;
export const MW8_MOUSE_X_ADDR = 0x00048;
export const MW8_MOUSE_Y_ADDR = 0x0004a;
export const MW8_MOUSE_BUTTONS_ADDR = 0x0004c;
export const MW8_FB_ADDR = 0x00078;
export const MW8_FB_BYTES = MW8_WIDTH * MW8_HEIGHT; // 76800
export const MW8_PALETTE_ADDR = 0x13000;
export const MW8_PALETTE_BYTES = 256 * 4; // 1024
export const MW8_AUDIO_SAMPLE_RATE = 44_100;
export const MW8_AUDIO_FRAMES_PER_FRAME = 735;
const BUDGET_MS = 1000 / 60;

export const MICROW8_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "microw8",
  profileId: "microw8-v1",
  displayName: "MicroW8",
  runtimeId: "microw8",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "MicroW8",
    tier: "cartridge-runtime",
    guestFormat: "MicroW8 WebAssembly / compressed cartridge (.wasm, .uw8)",
    scope:
      "Clean-room MicroW8 cart ABI (320x240 8bpp, 256 KiB memory cap / 4 WASM pages, anti-bomb .uw8 validation, allowlisted env math/gfx helpers, optional snd(i32)->f32 44.1 kHz PCM synthesis). Runs MicroW8 cartridges only; not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/microw8.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/microw8.mjs",
  status: "active",
  extensions: [".wasm", ".uw8"],
  limits: {
    maxRomBytes: MW8_MAX_ROM_BYTES,
    maxMemoryBytes: MW8_MAX_MEMORY_BYTES,
    maxFuelPerFrame: 1_000_000,
    targetHz: 60,
    width: MW8_WIDTH,
    height: MW8_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "8bpp-256color",
    input: ["gamepad-8", "mouse"],
    stepMode: "frame",
    audio: "pcm",
    save: true,
    resetSameRom: true,
  },
  license: defaultRegistry.get("microw8").license,
  cabinetRoute: "/try/system/microw8/",
});

export const MW8_BUTTON = Object.freeze({
  UP: 1 << 0,
  DOWN: 1 << 1,
  LEFT: 1 << 2,
  RIGHT: 1 << 3,
  A: 1 << 4,
  B: 1 << 5,
  X: 1 << 6,
  Y: 1 << 7,
});

const KEY_TO_BUTTON = Object.freeze({
  ArrowUp: MW8_BUTTON.UP,
  ArrowDown: MW8_BUTTON.DOWN,
  ArrowLeft: MW8_BUTTON.LEFT,
  ArrowRight: MW8_BUTTON.RIGHT,
  z: MW8_BUTTON.A,
  Z: MW8_BUTTON.A,
  x: MW8_BUTTON.B,
  X: MW8_BUTTON.B,
  a: MW8_BUTTON.X,
  A: MW8_BUTTON.X,
  s: MW8_BUTTON.Y,
  S: MW8_BUTTON.Y,
});

export const MICROW8_ALLOWED_FUNC_IMPORTS = Object.freeze(
  new Set([
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "sqrt",
    "pow",
    "exp",
    "log",
    "floor",
    "ceil",
    "fmod",
    "cls",
    "setPixel",
    "getPixel",
    "hline",
    "line",
    "rectangle",
    "rectangleOutline",
    "circle",
    "circleOutline",
  ])
);
export const MICROW8_OPTIONAL_TELEMETRY_IMPORT = "id_telemetry_v1";

// Clean-room deterministic 256-color palette (16 primary + 6x6x6 cube + 24 grayscale).
function buildDefaultPalette() {
  const pal = new Uint8Array(MW8_PALETTE_BYTES);
  const set = (idx, r, g, b) => {
    const o = idx * 4;
    pal[o] = r & 0xff;
    pal[o + 1] = g & 0xff;
    pal[o + 2] = b & 0xff;
    pal[o + 3] = 0xff;
  };
  const base16 = [
    [0x0f, 0x17, 0x2a], [0xf8, 0xfa, 0xfc], [0xef, 0x44, 0x44], [0xf9, 0x73, 0x16],
    [0xfb, 0xbf, 0x24], [0x84, 0xcc, 0x16], [0x22, 0xc5, 0x5e], [0x14, 0xb8, 0xa6],
    [0x38, 0xbd, 0xf8], [0x3b, 0x82, 0xf6], [0x63, 0x66, 0xf1], [0xa8, 0x55, 0xf7],
    [0xec, 0x48, 0x99], [0x64, 0x74, 0x8b], [0x33, 0x41, 0x55], [0x1e, 0x29, 0x3b],
  ];
  for (let i = 0; i < 16; i++) set(i, base16[i][0], base16[i][1], base16[i][2]);
  let idx = 16;
  for (let r = 0; r < 6; r++) {
    for (let g = 0; g < 6; g++) {
      for (let b = 0; b < 6; b++) {
        set(idx++, r * 51, g * 51, b * 51);
      }
    }
  }
  for (let i = 0; i < 24; i++) {
    const v = Math.round((i / 23) * 255);
    set(idx++, v, v, v);
  }
  return pal;
}

const DEFAULT_PALETTE = buildDefaultPalette();

const NativeUint8Array = Uint8Array;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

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

function base64ToBytes(b64) {
  if (typeof b64 !== "string" || (b64.length & 3) !== 0) {
    throw new Error("non-canonical base64");
  }
  if (NativeBufferFrom && NativeBufferToString) {
    const buf = NativeBufferFrom(b64, "base64");
    if (NativeBufferToString.call(buf, "base64") !== b64) {
      throw new Error("non-canonical base64");
    }
    return new NativeUint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  }
  if (!STRICT_BASE64_RE.test(b64)) {
    throw new Error("non-canonical base64");
  }
  const binary = atob(b64);
  const out = new NativeUint8Array(binary.length);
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

function readUtf8Name(bytes, state, end, decoder) {
  const lenRes = readLebU32(bytes, state, end);
  if (!lenRes.ok) return lenRes;
  if (state.pos + lenRes.value > end) {
    return { ok: false, code: "truncated_name", reason: "UTF-8 name exceeds section bounds" };
  }
  const slice = bytes.subarray(state.pos, state.pos + lenRes.value);
  state.pos += lenRes.value;
  try {
    return { ok: true, value: decoder.decode(slice) };
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "invalid UTF-8 in WASM name" };
  }
}

function unwrapUw8IfNeeded(bytes, maxRomBytes) {
  if (bytes.length < 4) {
    return { ok: false, code: "truncated_header", reason: "binary shorter than 4-byte magic" };
  }
  // Raw WASM: \0asm
  if (bytes[0] === 0x00 && bytes[1] === 0x61 && bytes[2] === 0x73 && bytes[3] === 0x6d) {
    return { ok: true, wasm: bytes, format: "wasm" };
  }
  // MicroW8 .uw8 container: "UW8\0" + u32 LE uncompressedSize + u8 compression + 3 reserved + payload
  if (bytes[0] === 0x55 && bytes[1] === 0x57 && bytes[2] === 0x38 && bytes[3] === 0x00) {
    if (bytes.length < 12) {
      return { ok: false, code: "truncated_header", reason: ".uw8 container shorter than 12-byte header" };
    }
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const uncompressedSize = view.getUint32(4, true);
    const compression = bytes[8];
    const payload = bytes.subarray(12);
    if (uncompressedSize === 0 || uncompressedSize > maxRomBytes) {
      return {
        ok: false,
        code: "oversized_rom",
        reason: `.uw8 declared uncompressed size ${uncompressedSize} exceeds limit ${maxRomBytes}`,
      };
    }
    if (payload.length === 0) {
      return { ok: false, code: "corrupt_container", reason: ".uw8 container payload is empty" };
    }
    if (uncompressedSize / payload.length > MW8_MAX_COMPRESSION_RATIO) {
      return {
        ok: false,
        code: "decompression_bomb",
        reason: `.uw8 compression ratio exceeds ${MW8_MAX_COMPRESSION_RATIO}:1 safety guard`,
      };
    }
    if (compression !== 0) {
      return {
        ok: false,
        code: "unsupported_compression",
        reason: `.uw8 compression mode ${compression} is not supported`,
      };
    }
    if (payload.length !== uncompressedSize) {
      return {
        ok: false,
        code: "corrupt_container",
        reason: `.uw8 uncompressed payload length ${payload.length} != declared ${uncompressedSize}`,
      };
    }
    return { ok: true, wasm: payload, format: "uw8" };
  }
  return { ok: false, code: "bad_magic", reason: "expected WASM (\\0asm) or MicroW8 (UW8\\0) magic" };
}

/**
 * Pure-JS pre-compile validator for MicroW8 .wasm and .uw8 cartridges.
 * Enforces anti-decompression-bomb guards, import allowlist, memory cap (<= 4 pages),
 * no duplicate memory, and no start section.
 */
export function validateMicrow8Binary(
  input,
  {
    maxRomBytes = MW8_MAX_ROM_BYTES,
    maxMemoryBytes = MW8_MAX_MEMORY_BYTES,
    maxTables = DEFAULT_MAX_TABLES,
    maxTableElements = DEFAULT_MAX_TABLE_ELEMENTS,
    profileId = MICROW8_SYSTEM_DESCRIPTOR.profileId,
  } = {}
) {
  let raw;
  if (input instanceof Uint8Array) {
    raw = input;
  } else if (input instanceof ArrayBuffer) {
    raw = new Uint8Array(input);
  } else {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (raw.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${raw.length} exceeds limit ${maxRomBytes}`,
    };
  }

  const unwrap = unwrapUw8IfNeeded(raw, maxRomBytes);
  if (!unwrap.ok) return unwrap;
  const bytes = unwrap.wasm;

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

  const maxPages = Math.floor(maxMemoryBytes / MW8_PAGE_BYTES);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const state = { pos: 8 };
  let importedMemory = false;
  let definedMemory = false;
  let declaredPages = 0;
  let totalTables = 0;
  let totalTableElements = 0;

  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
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
      // Import section.
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      for (let i = 0; i < countRes.value; i++) {
        const modRes = readUtf8Name(bytes, state, secEnd, decoder);
        if (!modRes.ok) return modRes;
        const nameRes = readUtf8Name(bytes, state, secEnd, decoder);
        if (!nameRes.ok) return nameRes;
        if (state.pos >= secEnd) {
          return { ok: false, code: "truncated_import", reason: "truncated import descriptor" };
        }
        const kind = bytes[state.pos++];
        if (modRes.value !== "env") {
          return {
            ok: false,
            code: "disallowed_import",
            reason: `disallowed import module '${modRes.value}'`,
          };
        }
        if (kind === 0) {
          // Function import.
          if (
            !MICROW8_ALLOWED_FUNC_IMPORTS.has(nameRes.value) &&
            nameRes.value !== MICROW8_OPTIONAL_TELEMETRY_IMPORT
          ) {
            return {
              ok: false,
              code: "disallowed_import",
              reason: `disallowed env import '${nameRes.value}'`,
            };
          }
          const idxRes = readLebU32(bytes, state, secEnd);
          if (!idxRes.ok) return idxRes;
        } else if (kind === 2) {
          // Memory import.
          if (nameRes.value !== "memory") {
            return { ok: false, code: "disallowed_import", reason: `disallowed memory import '${nameRes.value}'` };
          }
          if (importedMemory || definedMemory) {
            return { ok: false, code: "duplicate_memory", reason: "multiple memory declarations forbidden" };
          }
          if (state.pos >= secEnd) {
            return { ok: false, code: "truncated_import", reason: "truncated memory limits" };
          }
          const flags = bytes[state.pos++];
          const minRes = readLebU32(bytes, state, secEnd);
          if (!minRes.ok) return minRes;
          let maxVal = minRes.value;
          if ((flags & 0x01) !== 0) {
            const maxRes = readLebU32(bytes, state, secEnd);
            if (!maxRes.ok) return maxRes;
            maxVal = maxRes.value;
          }
          if (minRes.value > maxPages || maxVal > maxPages || minRes.value > maxVal) {
            return {
              ok: false,
              code: "memory_too_large",
              reason: `imported memory limits (${minRes.value}..${maxVal} pages) exceed ${maxPages} pages`,
            };
          }
          importedMemory = true;
          declaredPages = Math.max(declaredPages, minRes.value);
        } else {
          return { ok: false, code: "disallowed_import", reason: `disallowed import kind ${kind}` };
        }
      }
      if (state.pos !== secEnd) {
        return { ok: false, code: "corrupt_section", reason: "import section trailing bytes" };
      }
    } else if (secId === 4) {
      // Table section bounds validation (cumulative table count + cumulative elements).
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > secEnd - state.pos) {
        return {
          ok: false,
          code: "corrupt_section",
          reason: "table section count exceeds section bounds",
        };
      }
      if (totalTables + countRes.value > maxTables) {
        return {
          ok: false,
          code: "oversized_table",
          reason: `table count (${totalTables + countRes.value}) exceeds limit ${maxTables}`,
        };
      }
      for (let i = 0; i < countRes.value; i++) {
        if (state.pos >= secEnd) {
          return { ok: false, code: "truncated_section", reason: "truncated table descriptor" };
        }
        const elemType = bytes[state.pos++];
        if (elemType !== 0x70) {
          return {
            ok: false,
            code: "unsupported_table_type",
            reason: `unsupported table element type 0x${elemType.toString(16)}`,
          };
        }
        if (state.pos >= secEnd) {
          return { ok: false, code: "truncated_section", reason: "truncated table limits" };
        }
        const flags = bytes[state.pos++];
        if (flags !== 0x00 && flags !== 0x01) {
          return {
            ok: false,
            code: "disallowed_table_flags",
            reason: `unsupported table limit flags 0x${flags.toString(16)}`,
          };
        }
        const minRes = readLebU32(bytes, state, secEnd);
        if (!minRes.ok) return minRes;
        if (flags === 0x01) {
          const maxRes = readLebU32(bytes, state, secEnd);
          if (!maxRes.ok) return maxRes;
          if (maxRes.value < minRes.value) {
            return {
              ok: false,
              code: "invalid_table_limits",
              reason: `table max elements (${maxRes.value}) < min (${minRes.value})`,
            };
          }
        }
        if (minRes.value > maxTableElements || totalTableElements + minRes.value > maxTableElements) {
          return {
            ok: false,
            code: "oversized_table",
            reason: `cumulative table min elements (${totalTableElements + minRes.value}) exceeds limit ${maxTableElements}`,
          };
        }
        totalTables += 1;
        totalTableElements += minRes.value;
      }
      if (state.pos !== secEnd) {
        return { ok: false, code: "corrupt_section", reason: "table section trailing bytes" };
      }
    } else if (secId === 5) {
      // Memory section.
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > 1 || (countRes.value === 1 && importedMemory) || definedMemory) {
        return { ok: false, code: "duplicate_memory", reason: "multiple memory declarations forbidden" };
      }
      for (let i = 0; i < countRes.value; i++) {
        if (state.pos >= secEnd) {
          return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
        }
        const flags = bytes[state.pos++];
        const minRes = readLebU32(bytes, state, secEnd);
        if (!minRes.ok) return minRes;
        if ((flags & 0x01) === 0) {
          return {
            ok: false,
            code: "memory_limit_exceeded",
            reason: "guest memory section must declare a maximum page limit",
          };
        }
        const maxRes = readLebU32(bytes, state, secEnd);
        if (!maxRes.ok) return maxRes;
        const maxVal = maxRes.value;
        if (minRes.value === 0) {
          return {
            ok: false,
            code: "memory_too_small",
            reason: "guest memory must declare at least 1 page",
          };
        }
        if (minRes.value > maxPages || maxVal > maxPages || minRes.value > maxVal) {
          return {
            ok: false,
            code: "memory_too_large",
            reason: `guest memory limits (${minRes.value}..${maxVal} pages) exceed ${maxPages} pages`,
          };
        }
        definedMemory = true;
        declaredPages = Math.max(declaredPages, minRes.value);
      }
      if (state.pos !== secEnd) {
        return { ok: false, code: "corrupt_section", reason: "memory section trailing bytes" };
      }
    }

    state.pos = secEnd;
  }

  return {
    ok: true,
    format: unwrap.format,
    importedMemory,
    definedMemory,
    declaredPages,
    wasmOffset: bytes.byteOffset - raw.byteOffset,
    wasmLength: bytes.length,
    digest: sha256Hex(raw),
    sizeBytes: raw.length,
    profileId,
  };
}

function isDynamicWasmDisallowedError(err) {
  if (typeof WebAssembly === "undefined" || typeof WebAssembly.Module !== "function") {
    return true;
  }
  const msg = String(err?.message || err || "");
  return (
    /wasm code generation disallowed/i.test(msg) ||
    /dynamic wasm/i.test(msg) ||
    /code generation from strings disallowed/i.test(msg) ||
    /WebAssembly\.Module.*not allowed/i.test(msg)
  );
}

export function createMicrow8Adapter(systemDescriptor = MICROW8_SYSTEM_DESCRIPTOR, runtimeOptions = {}) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "microw8", "MicroW8");
  const forceInterpreter = Boolean(
    runtimeOptions && typeof runtimeOptions === "object" && runtimeOptions.forceInterpreter === true,
  );
  const declaredFuel = descriptor.limits.maxFuelPerFrame;
  const fuelCap = Math.min(
    MICROW8_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame,
    Number.isSafeInteger(declaredFuel) && declaredFuel > 0
      ? declaredFuel
      : MICROW8_SYSTEM_DESCRIPTOR.limits.maxFuelPerFrame,
  );
  const requestedFuel = runtimeOptions && typeof runtimeOptions === "object" ? runtimeOptions.fuel : undefined;
  const interpreterFuel =
    Number.isSafeInteger(requestedFuel) && requestedFuel > 0
      ? Math.min(requestedFuel, fuelCap)
      : fuelCap;
  const rgbaOut = new Uint8Array(MW8_WIDTH * MW8_HEIGHT * 4);

  let active = null;
  let pinnedRomBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let frameDirty = false;
  let lastErrorCode = null;

  function ensurePalette(memBytes) {
    if (memBytes.length < MW8_PALETTE_ADDR + MW8_PALETTE_BYTES) return;
    let any = false;
    for (let i = 0; i < MW8_PALETTE_BYTES; i++) {
      if (memBytes[MW8_PALETTE_ADDR + i] !== 0) {
        any = true;
        break;
      }
    }
    if (!any) {
      memBytes.set(DEFAULT_PALETTE, MW8_PALETTE_ADDR);
    }
  }

  function makeSafeImports(memoryRef) {
    const getMem = () => new Uint8Array(memoryRef.current.buffer);
    const setPx = (x, y, c) => {
      if (!Number.isFinite(x) || !Number.isFinite(y)) return;
      const xi = Math.trunc(x);
      const yi = Math.trunc(y);
      if (xi < 0 || xi >= MW8_WIDTH || yi < 0 || yi >= MW8_HEIGHT) return;
      const mem = getMem();
      const addr = MW8_FB_ADDR + yi * MW8_WIDTH + xi;
      if (addr < mem.length) mem[addr] = c & 0xff;
    };
    const drawHline = (x0, x1, y, c) => {
      const yi = y | 0;
      if (yi < 0 || yi >= MW8_HEIGHT) return;
      const mem = getMem();
      let a = Math.max(0, Math.min(x0 | 0, x1 | 0));
      let b = Math.min(MW8_WIDTH - 1, Math.max(x0 | 0, x1 | 0));
      const row = MW8_FB_ADDR + yi * MW8_WIDTH;
      for (let x = a; x <= b; x++) {
        if (row + x < mem.length) mem[row + x] = c & 0xff;
      }
    };

    const env = {
      sin: Math.sin,
      cos: Math.cos,
      tan: Math.tan,
      asin: Math.asin,
      acos: Math.acos,
      atan: Math.atan,
      atan2: Math.atan2,
      sqrt: Math.sqrt,
      pow: Math.pow,
      exp: Math.exp,
      log: Math.log,
      floor: Math.floor,
      ceil: Math.ceil,
      fmod: (a, b) => (b === 0 ? 0 : a % b),
      cls(color) {
        const mem = getMem();
        const end = Math.min(mem.length, MW8_FB_ADDR + MW8_FB_BYTES);
        mem.fill(color & 0xff, MW8_FB_ADDR, end);
      },
      setPixel: setPx,
      getPixel(x, y) {
        const xi = x | 0;
        const yi = y | 0;
        if (xi < 0 || xi >= MW8_WIDTH || yi < 0 || yi >= MW8_HEIGHT) return 0;
        const mem = getMem();
        const addr = MW8_FB_ADDR + yi * MW8_WIDTH + xi;
        return addr < mem.length ? mem[addr] : 0;
      },
      hline: drawHline,
      line(x0, y0, x1, y1, color) {
        let ax = Math.trunc(x0);
        let ay = Math.trunc(y0);
        const bx = Math.trunc(x1);
        const by = Math.trunc(y1);
        const dx = Math.abs(bx - ax);
        const sx = ax < bx ? 1 : -1;
        const dy = -Math.abs(by - ay);
        const sy = ay < by ? 1 : -1;
        let err = dx + dy;
        let guard = 0;
        while (guard++ < 1024) {
          setPx(ax, ay, color);
          if (ax === bx && ay === by) break;
          const e2 = err * 2;
          if (e2 >= dy) { err += dy; ax += sx; }
          if (e2 <= dx) { err += dx; ay += sy; }
        }
      },
      rectangle(x, y, w, h, color) {
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h)) return;
        const x0 = Math.max(0, Math.trunc(x));
        const y0 = Math.max(0, Math.trunc(y));
        const x1 = Math.min(MW8_WIDTH, Math.trunc(x + w));
        const y1 = Math.min(MW8_HEIGHT, Math.trunc(y + h));
        const mem = getMem();
        const col = color & 0xff;
        for (let py = y0; py < y1; py++) {
          const row = MW8_FB_ADDR + py * MW8_WIDTH;
          for (let px = x0; px < x1; px++) {
            if (row + px < mem.length) mem[row + px] = col;
          }
        }
      },
      rectangleOutline(x, y, w, h, color) {
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h)) return;
        const wi = Math.trunc(w);
        const hi = Math.trunc(h);
        if (wi <= 0 || hi <= 0) return;
        const x0 = Math.trunc(x);
        const y0 = Math.trunc(y);
        const x1 = Math.trunc(x + wi) - 1;
        const y1 = Math.trunc(y + hi) - 1;
        if (x1 < 0 || x0 >= MW8_WIDTH || y1 < 0 || y0 >= MW8_HEIGHT) return;
        const hx0 = Math.max(0, x0);
        const hx1 = Math.min(MW8_WIDTH - 1, x1);
        drawHline(hx0, hx1, y0, color);
        if (y1 !== y0) drawHline(hx0, hx1, y1, color);
        const vy0 = Math.max(0, y0);
        const vy1 = Math.min(MW8_HEIGHT - 1, y1);
        const drawLeft = x0 >= 0 && x0 < MW8_WIDTH;
        const drawRight = x1 >= 0 && x1 < MW8_WIDTH && x1 !== x0;
        if (drawLeft || drawRight) {
          for (let py = vy0; py <= vy1; py++) {
            if (drawLeft) setPx(x0, py, color);
            if (drawRight) setPx(x1, py, color);
          }
        }
      },
      circle(cx, cy, r, color) {
        if (!Number.isFinite(cx) || !Number.isFinite(cy) || !Number.isFinite(r) || r <= 0) return;
        const cxi = Math.trunc(cx);
        const cyi = Math.trunc(cy);
        const ri = Math.min(Math.floor(r), MW8_WIDTH + MW8_HEIGHT);
        const r2 = ri * ri;
        const dyStart = Math.max(-ri, -cyi);
        const dyEnd = Math.min(ri, MW8_HEIGHT - 1 - cyi);
        for (let dy = dyStart; dy <= dyEnd; dy++) {
          const dx = Math.floor(Math.sqrt(Math.max(0, r2 - dy * dy)));
          const x0 = Math.max(0, cxi - dx);
          const x1 = Math.min(MW8_WIDTH - 1, cxi + dx);
          if (x0 <= x1) drawHline(x0, x1, cyi + dy, color);
        }
      },
      circleOutline(cx, cy, r, color) {
        if (!Number.isFinite(cx) || !Number.isFinite(cy) || !Number.isFinite(r) || r < 0) return;
        const cxi = Math.trunc(cx);
        const cyi = Math.trunc(cy);
        const ri = Math.min(Math.floor(r), MW8_WIDTH + MW8_HEIGHT);
        let x = ri;
        let y = 0;
        let err = 1 - x;
        let guard = 0;
        const maxIter = ri + 1;
        while (x >= y && guard++ < maxIter) {
          setPx(cxi + x, cyi + y, color);
          setPx(cxi + y, cyi + x, color);
          setPx(cxi - y, cyi + x, color);
          setPx(cxi - x, cyi + y, color);
          setPx(cxi - x, cyi - y, color);
          setPx(cxi - y, cyi - x, color);
          setPx(cxi + y, cyi - x, color);
          setPx(cxi + x, cyi - y, color);
          y += 1;
          if (err < 0) err += 2 * y + 1;
          else { x -= 1; err += 2 * (y - x + 1); }
        }
      },
    };
    return env;
  }

  function compileAndInstantiate(bytes) {
    const startMs = performance.now();
    const validation = validateMicrow8Binary(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      profileId: descriptor.profileId,
    });
    if (!validation.ok) {
      lastErrorCode = validation.code;
      return validation;
    }

    const clonedRaw =
      bytes instanceof ArrayBuffer ? new Uint8Array(bytes.slice(0)) : new Uint8Array(bytes);
    const wasmBytes = clonedRaw.subarray(
      validation.wasmOffset,
      validation.wasmOffset + validation.wasmLength
    );

    let useInterpreter =
      forceInterpreter ||
      typeof WebAssembly === "undefined" ||
      typeof WebAssembly.Module !== "function";
    let mod = null;
    let parsedMod = null;

    if (!useInterpreter) {
      try {
        mod = new WebAssembly.Module(wasmBytes);
      } catch (err) {
        if (isDynamicWasmDisallowedError(err)) {
          useInterpreter = true;
        } else {
          lastErrorCode = "wasm_compile_error";
          return { ok: false, code: "wasm_compile_error", reason: "WebAssembly.Module compilation failed" };
        }
      }
    }

    if (useInterpreter) {
      try {
        parsedMod = parseWasmModule(wasmBytes, {
          maxMemoryPages: MW8_MAX_PAGES,
          maxMemories: 1,
          maxTables: DEFAULT_MAX_TABLES,
          maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
        });
      } catch {
        lastErrorCode = "wasm_compile_error";
        return { ok: false, code: "wasm_compile_error", reason: "WebAssembly.Module compilation failed" };
      }
    }

    // Defense-in-depth import inspection.
    const runtimeImports = useInterpreter ? parsedMod.imports : WebAssembly.Module.imports(mod);
    for (const imp of runtimeImports) {
      if (imp.module !== "env") {
        lastErrorCode = "disallowed_import";
        return { ok: false, code: "disallowed_import", reason: `disallowed module '${imp.module}'` };
      }
      if (imp.kind === "function") {
        if (
          !MICROW8_ALLOWED_FUNC_IMPORTS.has(imp.name) &&
          imp.name !== MICROW8_OPTIONAL_TELEMETRY_IMPORT
        ) {
          lastErrorCode = "disallowed_import";
          return { ok: false, code: "disallowed_import", reason: `disallowed function '${imp.name}'` };
        }
      } else if (imp.kind === "memory") {
        if (imp.name !== "memory") {
          lastErrorCode = "disallowed_import";
          return { ok: false, code: "disallowed_import", reason: `disallowed memory '${imp.name}'` };
        }
      } else {
        lastErrorCode = "disallowed_import";
        return { ok: false, code: "disallowed_import", reason: `disallowed import kind '${imp.kind}'` };
      }
    }
    const wantsTelemetry = runtimeImports.some(
      (imp) =>
        imp.module === "env" &&
        imp.kind === "function" &&
        imp.name === MICROW8_OPTIONAL_TELEMETRY_IMPORT,
    );

    const memoryRef = { current: null };
    const telemetry = createTelemetryCollector();
    const frameCountRef = { current: 0 };
    const env = makeSafeImports(memoryRef);
    if (wantsTelemetry) {
      env[MICROW8_OPTIONAL_TELEMETRY_IMPORT] = (
        kindCode,
        boardId,
        valueLo,
        valueHi = 0,
        aux1 = 0,
      ) => {
        telemetry.pushAbiCall(frameCountRef.current, kindCode, boardId, valueLo, valueHi, aux1, 0, 0);
      };
    }
    let hostMemory = null;
    if (validation.importedMemory) {
      if (useInterpreter) {
        hostMemory = createInterpretedMemory(MW8_MAX_PAGES, MW8_MAX_PAGES);
      } else {
        try {
          hostMemory = new WebAssembly.Memory({ initial: MW8_MAX_PAGES, maximum: MW8_MAX_PAGES });
        } catch {
          useInterpreter = true;
          parsedMod =
            parsedMod ||
            parseWasmModule(wasmBytes, {
              maxMemoryPages: MW8_MAX_PAGES,
              maxMemories: 1,
              maxTables: DEFAULT_MAX_TABLES,
              maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
            });
          hostMemory = createInterpretedMemory(MW8_MAX_PAGES, MW8_MAX_PAGES);
        }
      }
      memoryRef.current = hostMemory;
      env.memory = hostMemory;
    }

    let instance;
    let interpreterResetFuel = null;
    try {
      if (useInterpreter) {
        const res = instantiateWasmInterpreted(parsedMod, { env }, {
          maxMemoryPages: MW8_MAX_PAGES,
          maxMemories: 1,
          maxTables: DEFAULT_MAX_TABLES,
          maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
          resetFuelPerCall: false,
          ...(interpreterFuel !== undefined ? { fuel: interpreterFuel } : {}),
        });
        instance = res.instance;
        interpreterResetFuel = res.resetFuel;
      } else {
        try {
          instance = new WebAssembly.Instance(mod, { env });
        } catch (err) {
          if (!isDynamicWasmDisallowedError(err)) throw err;
          parsedMod =
            parsedMod ||
            parseWasmModule(wasmBytes, {
              maxMemoryPages: MW8_MAX_PAGES,
              maxMemories: 1,
              maxTables: DEFAULT_MAX_TABLES,
              maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
            });
          const res = instantiateWasmInterpreted(parsedMod, { env }, {
            maxMemoryPages: MW8_MAX_PAGES,
            maxMemories: 1,
            maxTables: DEFAULT_MAX_TABLES,
            maxTableElements: DEFAULT_MAX_TABLE_ELEMENTS,
            resetFuelPerCall: false,
            ...(interpreterFuel !== undefined ? { fuel: interpreterFuel } : {}),
          });
          instance = res.instance;
          interpreterResetFuel = res.resetFuel;
          useInterpreter = true;
        }
      }
    } catch (err) {
      if (err?.code === "fuel_exhausted") {
        lastErrorCode = "fuel_exhausted";
        return { ok: false, code: "fuel_exhausted", reason: "MicroW8 start section exhausted fuel budget" };
      }
      lastErrorCode = "wasm_instantiate_error";
      return { ok: false, code: "wasm_instantiate_error", reason: "WebAssembly.Instance creation failed" };
    }

    const guestMemory = hostMemory || instance.exports.memory || null;
    if (!guestMemory || !(guestMemory.buffer instanceof ArrayBuffer)) {
      lastErrorCode = "missing_memory";
      return { ok: false, code: "missing_memory", reason: "MicroW8 cartridge provides no linear memory" };
    }
    if (guestMemory.buffer.byteLength > descriptor.limits.maxMemoryBytes) {
      lastErrorCode = "memory_too_large";
      return { ok: false, code: "memory_too_large", reason: "guest memory exceeds 256 KiB cap" };
    }
    memoryRef.current = guestMemory;

    const memBytesInitial = new Uint8Array(guestMemory.buffer);
    ensurePalette(memBytesInitial);

    if (typeof instance.exports.start === "function") {
      try {
        interpreterResetFuel?.(interpreterFuel);
        instance.exports.start();
      } catch (err) {
        const code = err?.code === "fuel_exhausted" ? "fuel_exhausted" : "wasm_trap";
        lastErrorCode = code;
        return { ok: false, code, reason: `MicroW8 start() stopped: ${code}` };
      }
    }

    if (guestMemory.buffer.byteLength > descriptor.limits.maxMemoryBytes) {
      lastErrorCode = "memory_too_large";
      return { ok: false, code: "memory_too_large", reason: "guest memory exceeds 256 KiB cap" };
    }
    const memBytes = new Uint8Array(guestMemory.buffer);
    const memView = new DataView(guestMemory.buffer);

    active = {
      instance,
      memory: guestMemory,
      memBytes,
      memView,
      resetFuel: interpreterResetFuel,
      interpreterFuel,
      prevFb: new Uint8Array(MW8_FB_BYTES),
      buttons: 0,
      mouseX: 0,
      mouseY: 0,
      mouseButtons: 0,
      frameCount: 0,
      frameCountRef,
      telemetry,
      sampleIndex: 0,
      audioPcm: null,
    };
    pinnedRomBytes = clonedRaw;
    loadedSha256 = validation.digest;
    loaded = true;
    paused = false;
    frameDirty = true;
    frameMs = 0;
    guestMs = 0;
    abiMs = 0;
    budgetMisses = 0;
    lastErrorCode = null;
    loadMs = performance.now() - startMs;
    return {
      ok: true,
      digest: loadedSha256,
      sizeBytes: validation.sizeBytes,
      format: validation.format,
    };
  }

  function executeOneFrame() {
    if (!loaded || !active) {
      return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    }
    const t0 = performance.now();
    if (active.memBytes.buffer !== active.memory.buffer || active.memory.buffer.byteLength !== active.memBytes.length) {
      active.memBytes = new Uint8Array(active.memory.buffer);
      active.memView = new DataView(active.memory.buffer);
    }
    // Write deterministic input/time registers before calling upd().
    const timeMs = Math.round((active.frameCount * 1000) / 60);
    if (active.memView.byteLength >= MW8_MOUSE_BUTTONS_ADDR + 4) {
      active.memView.setUint32(MW8_TIME_MS_ADDR, timeMs >>> 0, true);
      active.memView.setUint32(MW8_BUTTONS_ADDR, active.buttons >>> 0, true);
      active.memView.setInt16(MW8_MOUSE_X_ADDR, active.mouseX | 0, true);
      active.memView.setInt16(MW8_MOUSE_Y_ADDR, active.mouseY | 0, true);
      active.memView.setUint32(MW8_MOUSE_BUTTONS_ADDR, active.mouseButtons >>> 0, true);
    }

    const tg0 = performance.now();
    try {
      active.resetFuel?.(active.interpreterFuel);
      if (typeof active.instance.exports.upd === "function") {
        active.instance.exports.upd();
      }
      if (typeof active.instance.exports.snd === "function") {
        const sndFn = active.instance.exports.snd;
        const pcm = new Int16Array(MW8_AUDIO_FRAMES_PER_FRAME * 2);
        for (let i = 0; i < MW8_AUDIO_FRAMES_PER_FRAME; i += 1) {
          const raw = Number(sndFn(active.sampleIndex | 0));
          active.sampleIndex += 1;
          const clamped = Number.isFinite(raw) ? Math.max(-1, Math.min(1, raw)) : 0;
          const s16 = Math.round(clamped * 32767);
          pcm[i * 2] = s16;
          pcm[i * 2 + 1] = s16;
        }
        active.audioPcm = pcm;
      } else {
        active.audioPcm = null;
      }
    } catch (err) {
      paused = true;
      const code = err?.code === "fuel_exhausted" ? "fuel_exhausted" : "wasm_trap";
      lastErrorCode = code;
      return { ok: false, ran: false, code, frameCount: active.frameCount, frameDirty: false };
    }
    const tg1 = performance.now();

    // Refresh view in case guest grew memory within max pages.
    if (active.memBytes.buffer !== active.memory.buffer || active.memory.buffer.byteLength !== active.memBytes.length) {
      active.memBytes = new Uint8Array(active.memory.buffer);
      active.memView = new DataView(active.memory.buffer);
    }

    let dirty = false;
    const fbEnd = Math.min(active.memBytes.length, MW8_FB_ADDR + MW8_FB_BYTES);
    for (let i = MW8_FB_ADDR, j = 0; i < fbEnd; i++, j++) {
      const b = active.memBytes[i];
      if (b !== active.prevFb[j]) {
        dirty = true;
        active.prevFb[j] = b;
      }
    }

    active.frameCount += 1;
    if (active.frameCountRef) {
      active.frameCountRef.current = active.frameCount;
    }
    frameDirty = dirty;
    const tEnd = performance.now();
    guestMs = tg1 - tg0;
    frameMs = tEnd - t0;
    abiMs = Math.max(0, frameMs - guestMs);
    if (frameMs > BUDGET_MS) budgetMisses += 1;

    return { ok: true, ran: true, frameCount: active.frameCount, frameDirty, guestMs, abiMs, frameMs };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate: (bytes) =>
      validateMicrow8Binary(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const res = compileAndInstantiate(bytes);
      if (res.ok) {
        loadedCartId =
          typeof meta.cartId === "string" && meta.cartId.trim()
            ? meta.cartId.trim()
            : `${descriptor.systemId}/custom`;
      }
      return res;
    },
    runFrame() {
      if (!loaded || !active) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      if (paused) {
        return { ok: true, ran: false, frameCount: active.frameCount, frameDirty: false };
      }
      return executeOneFrame();
    },
    step() {
      // Honest stepMode: "frame".
      return executeOneFrame();
    },
    tickTimer() {
      if (!loaded || !active) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: active.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !active) return;
      if (typeof input.buttons === "number") active.buttons = input.buttons & 0xff;
      if (typeof input.mouseX === "number") active.mouseX = input.mouseX | 0;
      if (typeof input.mouseY === "number") active.mouseY = input.mouseY | 0;
      if (typeof input.mouseButtons === "number") active.mouseButtons = input.mouseButtons | 0;
    },
    keyDown(key) {
      if (!loaded || !active) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      active.buttons |= mask;
      return true;
    },
    keyUp(key) {
      if (!loaded || !active) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      active.buttons &= ~mask;
      return true;
    },
    sendText() {
      return { ok: false, reason: "microw8 does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !active) {
        return {
          width: MW8_WIDTH,
          height: MW8_HEIGHT,
          rgba: new Uint8Array(MW8_WIDTH * MW8_HEIGHT * 4),
          dirty: false,
        };
      }
      const { memBytes } = active;
      let outIdx = 0;
      const total = MW8_WIDTH * MW8_HEIGHT;
      for (let i = 0; i < total; i++) {
        const fbAddr = MW8_FB_ADDR + i;
        const ci = fbAddr < memBytes.length ? memBytes[fbAddr] : 0;
        const po = MW8_PALETTE_ADDR + ci * 4;
        if (po + 3 < memBytes.length) {
          rgbaOut[outIdx++] = memBytes[po];
          rgbaOut[outIdx++] = memBytes[po + 1];
          rgbaOut[outIdx++] = memBytes[po + 2];
          rgbaOut[outIdx++] = 255;
        } else {
          rgbaOut[outIdx++] = 0;
          rgbaOut[outIdx++] = 0;
          rgbaOut[outIdx++] = 0;
          rgbaOut[outIdx++] = 255;
        }
      }
      return { width: MW8_WIDTH, height: MW8_HEIGHT, rgba: rgbaOut, dirty: frameDirty };
    },
    getAudioPcm() {
      if (!loaded || !active || !active.audioPcm) return null;
      return {
        sampleRate: MW8_AUDIO_SAMPLE_RATE,
        channels: 2,
        samples: new Int16Array(active.audioPcm),
      };
    },
    pause() {
      paused = true;
    },
    resume() {
      paused = false;
    },
    resetSameRom() {
      if (!pinnedRomBytes) {
        return { ok: false, code: "not_loaded", reason: "no ROM pinned to reset" };
      }
      return compileAndInstantiate(pinnedRomBytes);
    },
    eject() {
      active = null;
      pinnedRomBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      frameDirty = false;
      paused = false;
      loaded = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !active || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          memoryBase64: bytesToBase64(active.memBytes),
          buttons: active.buttons,
          mouseX: active.mouseX,
          mouseY: active.mouseY,
          mouseButtons: active.mouseButtons,
          frameCount: active.frameCount,
          sampleIndex: active.sampleIndex,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !active || !loadedSha256) {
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
        return { ok: false, code: "unsupported_state_version", reason: "unsupported MicroW8 save version" };
      }
      const p = envelope.payload;
      if (
        !p ||
        typeof p.memoryBase64 !== "string" ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        typeof p.paused !== "boolean"
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "MicroW8 save payload invalid" };
      }
      let nextMem;
      try {
        nextMem = base64ToBytes(p.memoryBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in MicroW8 save payload" };
      }
      if (nextMem.length !== active.memBytes.length) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "MicroW8 save memory length mismatch" };
      }
      active.memBytes.set(nextMem);
      active.buttons = Number.isInteger(p.buttons) ? p.buttons & 0xff : 0;
      active.mouseX = Number.isInteger(p.mouseX) ? p.mouseX | 0 : 0;
      active.mouseY = Number.isInteger(p.mouseY) ? p.mouseY | 0 : 0;
      active.mouseButtons = Number.isInteger(p.mouseButtons) ? p.mouseButtons | 0 : 0;
      active.frameCount = p.frameCount;
      active.sampleIndex =
        Number.isInteger(p.sampleIndex) && p.sampleIndex >= 0 ? p.sampleIndex : 0;
      active.audioPcm = null;
      paused = p.paused;
      frameDirty = true;
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: active ? active.frameCount : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: 0,
        memBytes: active ? active.memory.buffer.byteLength : 0,
        cycles: 0,
        pc: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getTelemetryEvents() {
      return active && active.telemetry ? active.telemetry.list() : Object.freeze([]);
    },
    getDebugState() {
      if (!loaded || !active) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: MW8_FB_BYTES,
          regions: [],
        };
      }
      const memSize =
        active.memory && active.memory.buffer && !active.memory.buffer.detached
          ? active.memory.buffer.byteLength
          : 0;
      const timeMs =
        memSize >= MW8_TIME_MS_ADDR + 4
          ? new DataView(active.memory.buffer).getUint32(MW8_TIME_MS_ADDR, true)
          : 0;
      return {
        pc: 0,
        registers: {
          TIME_MS: timeMs,
          BUTTONS: active.buttons,
          MOUSE_X: active.mouseX,
          MOUSE_Y: active.mouseY,
          MOUSE_BTN: active.mouseButtons,
        },
        flags: {
          paused,
          halted: !loaded || paused,
        },
        cycleCount: 0,
        frameCount: active.frameCount,
        memorySize: memSize,
        vramSize: MW8_FB_BYTES,
        regions: [
          { name: "io_regs", offset: 0x0000, size: Math.min(MW8_FB_ADDR, memSize) },
          {
            name: "framebuffer",
            offset: MW8_FB_ADDR,
            size: Math.min(MW8_FB_BYTES, Math.max(0, memSize - MW8_FB_ADDR)),
          },
          {
            name: "palette",
            offset: MW8_PALETTE_ADDR,
            size: memSize >= MW8_PALETTE_ADDR + MW8_PALETTE_BYTES ? MW8_PALETTE_BYTES : 0,
          },
          {
            name: "user_ram",
            offset: MW8_PALETTE_ADDR + MW8_PALETTE_BYTES,
            size: Math.max(0, memSize - (MW8_PALETTE_ADDR + MW8_PALETTE_BYTES)),
          },
        ],
      };
    },
    readMemory(offset, length) {
      if (
        !loaded ||
        !active ||
        !active.memory ||
        !active.memory.buffer ||
        active.memory.buffer.detached
      ) {
        return new Uint8Array(0);
      }
      const totalSize = active.memory.buffer.byteLength;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return new Uint8Array(active.memory.buffer).slice(start, end);
    },
    writeMemory(offset, byte) {
      if (
        !loaded ||
        !active ||
        !active.memory ||
        !active.memory.buffer ||
        active.memory.buffer.detached
      ) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      const totalSize = active.memory.buffer.byteLength;
      if (offset < 0 || offset >= totalSize) return false;
      new Uint8Array(active.memory.buffer)[offset] = byte & 0xff;
      return true;
    },
    getVramSnapshot() {
      if (!loaded || !active) {
        return { width: MW8_WIDTH, height: MW8_HEIGHT, pixels: new Uint8Array(0), palette: [] };
      }
      const palette = [];
      if (
        active.memory &&
        active.memory.buffer &&
        !active.memory.buffer.detached &&
        active.memory.buffer.byteLength >= MW8_PALETTE_ADDR + MW8_PALETTE_BYTES
      ) {
        const bytes = new Uint8Array(active.memory.buffer, MW8_PALETTE_ADDR, MW8_PALETTE_BYTES);
        for (let i = 0; i < 256; i++) {
          const r = bytes[i * 4];
          const g = bytes[i * 4 + 1];
          const b = bytes[i * 4 + 2];
          palette.push((r << 16) | (g << 8) | b);
        }
      }
      return {
        width: MW8_WIDTH,
        height: MW8_HEIGHT,
        pixels: new Uint8Array(rgbaOut),
        palette,
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "microw8",
    "MicroW8",
    MICROW8_SYSTEM_DESCRIPTOR,
  );
  const runtimeOptions =
    options && typeof options === "object" && !Array.isArray(options)
      ? {
          forceInterpreter: options.forceInterpreter === true,
          ...(typeof options.fuel === "number" ? { fuel: options.fuel } : {}),
        }
      : {};
  return createMicrow8Adapter(descriptor, runtimeOptions);
}
