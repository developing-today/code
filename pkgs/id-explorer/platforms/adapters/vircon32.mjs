// Clean-room bounded Vircon32 virtual console adapter backed by an import-free
// Zig 0.16.0 wasm32-freestanding core (Contract #3 + #4, Epic #31813, #31703).
//
// All guest CPU execution, 640x360 RGBA8888 mediated GPU commands with
// proportional fuel accounting, 1 MiB RAM, 64 KiB Memory Card, and muted SPU
// metadata ring execute inside `vircon32_core.wasm` (plaza_abi_version() === 1).
// Zero host WASM imports, zero ambient FS/network/DOM/eval/wall-clock APIs.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
} from "../system-registry.mjs";

export const V32_WIDTH = 640;
export const V32_HEIGHT = 360;
export const V32_PIXELS = V32_WIDTH * V32_HEIGHT;
export const V32_FB_BYTES = V32_PIXELS * 4; // 921,600
export const V32_HEADER_SIZE = 128;
export const V32_MAGIC = "V32-CART";
export const V32_SUPPORTED_VERSION = 1;
export const V32_MAX_ROM_BYTES = 4 * 1024 * 1024; // 4 MiB
export const V32_MAX_PROGRAM_BYTES = 1024 * 1024; // 1 MiB
export const V32_MAX_TEXTURE_BYTES = 2 * 1024 * 1024;
export const V32_MAX_SOUND_BYTES = 1024 * 1024;
export const V32_MAX_TEXTURES = 64;
export const V32_MAX_SOUNDS = 64;
export const V32_RAM_WORDS = 262_144; // 1 MiB
export const V32_RAM_BYTES = V32_RAM_WORDS * 4;
export const V32_MEMCARD_WORDS = 16_384; // 64 KiB
export const V32_MEMCARD_BYTES = V32_MEMCARD_WORDS * 4;
export const V32_ROM_BASE_ADDR = 0x2000_0000;
export const V32_DEFAULT_FUEL_PER_FRAME = 200_000;
export const V32_CORE_MAX_MEMORY_BYTES = 16 * 1024 * 1024; // 16 MiB (256 WASM pages)
export const V32_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
export const V32_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/vircon32/core/vircon32_core.wasm", import.meta.url)
    : null;

const WASM_PAGE_BYTES = 65536;
const AUDIO_EVENT_BYTES = 16;
const BUDGET_MS = 1000 / 60;

export const VIRCON32_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "vircon32",
  profileId: "vircon32-v1",
  displayName: "Vircon32 virtual console (clean-room subset)",
  runtimeId: "vircon32-cleanroom-cpu",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Vircon32",
    tier: "clean-room-subset",
    guestFormat: "Clean-room V32-CART subset binary (.v32)",
    scope:
      "Clean-room 32-bit word-addressed CPU/GPU subset (640x360 RGBA, event-driven WebAudio tone synthesis) compiled to import-free wasm32-freestanding. Explicitly NOT binary-compatible with upstream Vircon32 .v32 cartridges, ISA, or BIOS assets. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/vircon32.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/vircon32.mjs",
  status: "experimental",
  extensions: [".v32"],
  limits: {
    maxRomBytes: V32_MAX_ROM_BYTES,
    maxMemoryBytes: V32_RAM_BYTES,
    maxFuelPerFrame: V32_DEFAULT_FUEL_PER_FRAME,
    targetHz: 60,
    width: V32_WIDTH,
    height: V32_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "rgba8888",
    input: ["gamepad-1", "keyboard"],
    stepMode: "instruction",
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/vircon32/ComputerSoftware/tree/2752f5452402316c1416a7febaa7393bef698e94",
    revision: "2752f5452402316c1416a7febaa7393bef698e94",
    vendorUrl: "https://github.com/developing-today-vendored/vircon32-ComputerSoftware/tree/2752f5452402316c1416a7febaa7393bef698e94",
    licenseUrl: "https://github.com/vircon32/ComputerSoftware/blob/2752f5452402316c1416a7febaa7393bef698e94/License.md",
    noticesPath: "pkgs/id-explorer/platforms/notices/vircon32.json",
  },
  cabinetRoute: "/try/system/vircon32/",
});

export const V32_OP = Object.freeze({
  HLT: 0x00,
  WAIT: 0x01,
  NOP: 0x02,
  JMP: 0x03,
  JT: 0x04,
  JF: 0x05,
  CALL: 0x06,
  RET: 0x07,
  PUSH: 0x08,
  POP: 0x09,
  MOV: 0x0a,
  LEA: 0x0b,
  LOAD: 0x0c,
  STORE: 0x0d,
  ADD: 0x10,
  SUB: 0x11,
  MUL: 0x12,
  IDIV: 0x13,
  MOD: 0x14,
  NEG: 0x15,
  ABS: 0x16,
  AND: 0x18,
  OR: 0x19,
  XOR: 0x1a,
  NOT: 0x1b,
  SHL: 0x1c,
  SHR: 0x1d,
  IEQ: 0x20,
  INE: 0x21,
  IGT: 0x22,
  IGE: 0x23,
  ILT: 0x24,
  ILE: 0x25,
  IN: 0x30,
  OUT: 0x31,
});

export const V32_PORT = Object.freeze({
  GPU_COLOR: 0x00,
  GPU_X0: 0x01,
  GPU_Y0: 0x02,
  GPU_X1: 0x03,
  GPU_Y1: 0x04,
  GPU_W: 0x05,
  GPU_H: 0x06,
  GPU_TEX_ID: 0x07,
  GPU_CMD: 0x08,
  PAD_BUTTONS: 0x10,
  FRAME_COUNT: 0x11,
  MEMCARD_ADDR: 0x20,
  MEMCARD_DATA: 0x21,
  MEMCARD_STATUS: 0x22,
  SPU_CHANNEL: 0x30,
  SPU_SOUND_ID: 0x31,
  SPU_TRIGGER: 0x32,
});

export const V32_GPU_CMD = Object.freeze({
  CLEAR: 1,
  PIXEL: 2,
  FILL_RECT: 3,
  LINE: 4,
  BLIT_TEX: 5,
});

export const V32_BUTTON = Object.freeze({
  LEFT: 1 << 0,
  RIGHT: 1 << 1,
  UP: 1 << 2,
  DOWN: 1 << 3,
  A: 1 << 4,
  B: 1 << 5,
  X: 1 << 6,
  Y: 1 << 7,
  L: 1 << 8,
  R: 1 << 9,
});

const KEY_TO_BUTTON = Object.freeze({
  ArrowLeft: V32_BUTTON.LEFT,
  ArrowRight: V32_BUTTON.RIGHT,
  ArrowUp: V32_BUTTON.UP,
  ArrowDown: V32_BUTTON.DOWN,
  z: V32_BUTTON.A,
  Z: V32_BUTTON.A,
  x: V32_BUTTON.B,
  X: V32_BUTTON.B,
  a: V32_BUTTON.X,
  A: V32_BUTTON.X,
  s: V32_BUTTON.Y,
  S: V32_BUTTON.Y,
  q: V32_BUTTON.L,
  Q: V32_BUTTON.L,
  w: V32_BUTTON.R,
  W: V32_BUTTON.R,
});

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
  0: null,
  1: "fuel_exhausted",
  2: "oob_rom_fetch",
  3: "misaligned_ip",
  4: "stack_overflow",
  5: "stack_underflow",
  6: "oob_memory_read",
  7: "oob_memory_write",
  8: "rom_write_fault",
  9: "div_by_zero",
  10: "invalid_port",
  11: "oob_memcard",
  12: "invalid_texture",
  13: "invalid_opcode",
  14: "invalid_payload",
});

function decodeCoreError(rc) {
  const id = rc < 0 ? -rc : rc;
  return ERR_CODE_BY_ID[id] ?? "core_error";
}

function safeErrorMessage(err) {
  if (err && typeof err === "object" && typeof err.message === "string") {
    return err.message.slice(0, 200);
  }
  return String(err).slice(0, 200);
}

const NativeUint8Array = Uint8Array;
const NativeUint32Array = Uint32Array;
const NativeArrayBuffer = ArrayBuffer;
const NativeBuffer = typeof Buffer !== "undefined" ? Buffer : null;
const NativeBufferFrom = NativeBuffer ? NativeBuffer.from.bind(NativeBuffer) : null;
const NativeBufferToString = NativeBuffer ? NativeBuffer.prototype.toString : null;
const STRICT_BASE64_RE =
  /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=|[A-Za-z0-9+/][AQgw]==)?$/;

export function encodeV32Instruction(op, dst = 0, src = 0, usesImm = false, imm = 0, aux = 0) {
  const w0 =
    (((op & 0x3f) << 26) |
      ((dst & 0x0f) << 22) |
      ((src & 0x0f) << 18) |
      ((usesImm ? 1 : 0) << 17) |
      (aux & 0x1ffff)) >>>
    0;
  const w1 = imm >>> 0;
  return [w0, w1];
}

function toBytes(input) {
  if (input instanceof NativeUint8Array) {
    try {
      return new NativeUint8Array(input.buffer, input.byteOffset, input.byteLength);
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

function readU32LE(bytes, offset) {
  return (
    (bytes[offset] |
      (bytes[offset + 1] << 8) |
      (bytes[offset + 2] << 16) |
      (bytes[offset + 3] << 24)) >>>
    0
  );
}

function readAscii(bytes, offset, len) {
  let out = "";
  for (let i = 0; i < len; i++) {
    const c = bytes[offset + i];
    if (c === 0) break;
    if (c >= 0x20 && c <= 0x7e) out += String.fromCharCode(c);
  }
  return out.trim();
}

function rangeValid(offset, size, total, headerSize) {
  if (size === 0) return { ok: true };
  if (offset < headerSize) return { ok: false, code: "oob_section", reason: "section overlaps header" };
  if ((offset & 3) !== 0 || (size & 3) !== 0) {
    return { ok: false, code: "misaligned_section", reason: "section offset/size must be 4-byte aligned" };
  }
  if (offset > total || size > total - offset) {
    return { ok: false, code: "oob_section", reason: "section extends past end of cartridge" };
  }
  return { ok: true };
}

function rangesOverlap(aStart, aSize, bStart, bSize) {
  if (aSize === 0 || bSize === 0) return false;
  return aStart < bStart + bSize && bStart < aStart + aSize;
}

// ---------------- Pre-Compile WASM & ROM Validators ----------------

export function validateVircon32CoreWasm(
  input,
  { maxMemoryBytes = V32_CORE_MAX_MEMORY_BYTES, maxCoreBytes = V32_MAX_CORE_WASM_BYTES } = {}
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
        reason: "Vircon32 core WASM must not contain an import section (section 2)",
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
      reason: "Vircon32 core WASM must declare a bounded linear memory section",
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
 * Validate and parse a Vircon32 V32-CART binary ROM.
 */
export function parseV32Rom(rawInput, { maxRomBytes = V32_MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `V32 ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  if (bytes.length < V32_HEADER_SIZE) {
    return {
      ok: false,
      code: "truncated_header",
      reason: `V32 header requires ${V32_HEADER_SIZE} bytes, got ${bytes.length}`,
    };
  }
  for (let i = 0; i < V32_MAGIC.length; i++) {
    if (bytes[i] !== V32_MAGIC.charCodeAt(i)) {
      return { ok: false, code: "bad_magic", reason: "missing V32-CART magic header" };
    }
  }
  const version = readU32LE(bytes, 0x08);
  if (version !== V32_SUPPORTED_VERSION) {
    return {
      ok: false,
      code: "unsupported_version",
      reason: `unsupported V32-CART version ${version} (expected ${V32_SUPPORTED_VERSION})`,
    };
  }
  const revision = readU32LE(bytes, 0x0c);
  const title = readAscii(bytes, 0x10, 64);
  const numTextures = readU32LE(bytes, 0x50);
  const numSounds = readU32LE(bytes, 0x54);
  if (numTextures > V32_MAX_TEXTURES || numSounds > V32_MAX_SOUNDS) {
    return {
      ok: false,
      code: "invalid_section_count",
      reason: `texture/sound count exceeds limits (${numTextures}/${numSounds})`,
    };
  }

  const progOff = readU32LE(bytes, 0x58);
  const progSize = readU32LE(bytes, 0x5c);
  const texOff = readU32LE(bytes, 0x60);
  const texSize = readU32LE(bytes, 0x64);
  const sndOff = readU32LE(bytes, 0x68);
  const sndSize = readU32LE(bytes, 0x6c);

  if (progSize === 0) {
    return { ok: false, code: "empty_program", reason: "program ROM section is empty" };
  }
  if (progSize > V32_MAX_PROGRAM_BYTES) {
    return { ok: false, code: "program_too_large", reason: "program ROM exceeds 1 MiB limit" };
  }
  if (texSize > V32_MAX_TEXTURE_BYTES || sndSize > V32_MAX_SOUND_BYTES) {
    return { ok: false, code: "section_too_large", reason: "texture or sound section exceeds limit" };
  }

  const pCheck = rangeValid(progOff, progSize, bytes.length, V32_HEADER_SIZE);
  if (!pCheck.ok) return pCheck;
  const tCheck = rangeValid(texOff, texSize, bytes.length, V32_HEADER_SIZE);
  if (!tCheck.ok) return tCheck;
  const sCheck = rangeValid(sndOff, sndSize, bytes.length, V32_HEADER_SIZE);
  if (!sCheck.ok) return sCheck;

  if ((progSize & 7) !== 0) {
    return {
      ok: false,
      code: "misaligned_section",
      reason: "program ROM size must be a multiple of 8 bytes (2-word instructions)",
    };
  }

  if (
    rangesOverlap(progOff, progSize, texOff, texSize) ||
    rangesOverlap(progOff, progSize, sndOff, sndSize) ||
    rangesOverlap(texOff, texSize, sndOff, sndSize)
  ) {
    return { ok: false, code: "overlapping_sections", reason: "cartridge sections overlap" };
  }

  const programWords = new NativeUint32Array(progSize / 4);
  for (let i = 0; i < programWords.length; i++) {
    programWords[i] = readU32LE(bytes, progOff + i * 4);
  }

  const textures = [];
  if (numTextures > 0) {
    if (texSize === 0) {
      return { ok: false, code: "oob_section", reason: "numTextures > 0 but texture section is empty" };
    }
    let cursor = texOff;
    const texEnd = texOff + texSize;
    for (let t = 0; t < numTextures; t++) {
      if (texEnd - cursor < 8) {
        return { ok: false, code: "oob_section", reason: `truncated texture ${t} header` };
      }
      const w = readU32LE(bytes, cursor);
      const h = readU32LE(bytes, cursor + 4);
      cursor += 8;
      if (w === 0 || h === 0 || w > 256 || h > 256) {
        return { ok: false, code: "invalid_texture", reason: `texture ${t} has invalid dimensions ${w}x${h}` };
      }
      const pixBytes = w * h * 4;
      if (pixBytes > texEnd - cursor) {
        return { ok: false, code: "oob_section", reason: `texture ${t} pixel data truncated` };
      }
      const pixels = new NativeUint32Array(w * h);
      for (let i = 0; i < pixels.length; i++) {
        pixels[i] = readU32LE(bytes, cursor + i * 4);
      }
      cursor += pixBytes;
      textures.push({ width: w, height: h, pixels });
    }
  }

  if (numSounds > 0 && sndSize === 0) {
    return { ok: false, code: "oob_section", reason: "numSounds > 0 but sound section is empty" };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    version,
    revision,
    title,
    numTextures,
    numSounds,
    programWords,
    textures,
  };
}

function sliceWasmBytes(core, ptr, len) {
  const buf = core.memory.buffer;
  if (ptr + len > buf.byteLength) return null;
  return new NativeUint8Array(buf, ptr, len);
}

function instantiateVircon32Core(coreSource, maxMemoryBytes) {
  const isPrecomp = coreSource instanceof WebAssembly.Module;
  let coreDigest = null;
  if (!isPrecomp) {
    const check = validateVircon32CoreWasm(coreSource, { maxMemoryBytes });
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
      reason: `failed to compile Vircon32 core WASM: ${safeErrorMessage(err)}`,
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
      reason: `failed to instantiate Vircon32 core WASM: ${safeErrorMessage(err)}`,
    };
  }

  const ex = instance.exports;
  if (!ex || typeof ex.memory !== "object" || !(ex.memory instanceof WebAssembly.Memory)) {
    return { ok: false, code: "missing_memory_export", reason: "Vircon32 core WASM must export memory" };
  }
  if (typeof ex.plaza_abi_version !== "function") {
    return { ok: false, code: "abi_mismatch", reason: "Vircon32 core WASM plaza_abi_version must return 1" };
  }
  let abiVersion;
  try {
    abiVersion = ex.plaza_abi_version();
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
  }
  if (abiVersion !== 1) {
    return { ok: false, code: "abi_mismatch", reason: "Vircon32 core WASM plaza_abi_version must return 1" };
  }

  const requiredExports = [
    "v32_reset",
    "v32_load_program",
    "v32_register_texture",
    "v32_step_instruction",
    "v32_run_frame",
    "v32_set_input",
    "v32_key_down",
    "v32_key_up",
    "v32_save_state",
    "v32_load_state",
    "v32_get_fb_ptr",
    "v32_get_fb_len",
    "v32_get_ram_ptr",
    "v32_get_ram_len",
    "v32_get_rom_ptr",
    "v32_get_rom_cap",
    "v32_get_tex_ptr",
    "v32_get_tex_cap",
    "v32_get_memcard_ptr",
    "v32_get_memcard_len",
    "v32_get_regs_ptr",
    "v32_get_regs_len",
    "v32_get_state_ptr",
    "v32_get_state_len",
    "v32_get_audio_ptr",
    "v32_get_audio_count",
    "v32_get_ip",
    "v32_get_sp",
    "v32_get_bp",
    "v32_get_gpu_color",
    "v32_get_cycles",
    "v32_get_cycles_hi",
    "v32_get_frame_count",
    "v32_get_fuel_used",
    "v32_get_frame_dirty",
    "v32_get_halted",
    "v32_get_waiting",
    "v32_get_last_error",
    "v32_read_byte",
  ];
  for (const name of requiredExports) {
    if (typeof ex[name] !== "function") {
      return {
        ok: false,
        code: "missing_core_export",
        reason: `Vircon32 core WASM missing required export '${name}'`,
      };
    }
  }

  const memLen = ex.memory.buffer.byteLength;
  if (memLen > maxMemoryBytes) {
    return {
      ok: false,
      code: "memory_too_large",
      reason: `Vircon32 core linear memory size ${memLen} exceeds limit ${maxMemoryBytes}`,
    };
  }

  let fbPtr, fbLen, ramPtr, ramLen, romPtr, romCap, texPtr, texCap, mcPtr, mcLen, regsPtr, regsLen, statePtr, stateLen;
  try {
    fbPtr = ex.v32_get_fb_ptr() >>> 0;
    fbLen = ex.v32_get_fb_len() >>> 0;
    ramPtr = ex.v32_get_ram_ptr() >>> 0;
    ramLen = ex.v32_get_ram_len() >>> 0;
    romPtr = ex.v32_get_rom_ptr() >>> 0;
    romCap = ex.v32_get_rom_cap() >>> 0;
    texPtr = ex.v32_get_tex_ptr() >>> 0;
    texCap = ex.v32_get_tex_cap() >>> 0;
    mcPtr = ex.v32_get_memcard_ptr() >>> 0;
    mcLen = ex.v32_get_memcard_len() >>> 0;
    regsPtr = ex.v32_get_regs_ptr() >>> 0;
    regsLen = ex.v32_get_regs_len() >>> 0;
    statePtr = ex.v32_get_state_ptr() >>> 0;
    stateLen = ex.v32_get_state_len() >>> 0;
  } catch (err) {
    return { ok: false, code: "abi_error", reason: `ABI pointer query trapped: ${safeErrorMessage(err)}` };
  }

  if (fbLen !== V32_FB_BYTES || fbPtr + fbLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid framebuffer bounds" };
  }
  if (ramLen !== V32_RAM_BYTES || ramPtr + ramLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid RAM bounds" };
  }
  if (romCap < V32_MAX_PROGRAM_BYTES || romPtr + romCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid ROM buffer bounds" };
  }
  if (texCap < V32_MAX_TEXTURE_BYTES || texPtr + texCap > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid texture buffer bounds" };
  }
  if (mcLen !== V32_MEMCARD_BYTES || mcPtr + mcLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid memcard bounds" };
  }
  if (regsLen !== 64 || regsPtr + regsLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid register buffer bounds" };
  }
  if (stateLen === 0 || stateLen < ramLen || statePtr + stateLen > memLen) {
    return { ok: false, code: "abi_bounds_error", reason: "invalid state buffer bounds" };
  }

  return { ok: true, instance, exports: ex, memory: ex.memory, coreDigest };
}

const ALLOWED_ADAPTER_OPTION_KEYS = new Set(["systemDescriptor", "coreWasmBytes", "coreWasmModule"]);

export function createVircon32Adapter(arg = VIRCON32_SYSTEM_DESCRIPTOR) {
  if (!arg || typeof arg !== "object" || Array.isArray(arg)) {
    throw new Error(
      "Invalid createVircon32Adapter argument: expected descriptor object or { systemDescriptor, coreWasmBytes, coreWasmModule }"
    );
  }
  let rawDescriptor = VIRCON32_SYSTEM_DESCRIPTOR;
  let hasProvidedCoreBytes = false;
  let defaultCoreWasmBytes = null;

  if ("systemId" in arg) {
    rawDescriptor = arg;
  } else {
    for (const key of Object.keys(arg)) {
      if (!ALLOWED_ADAPTER_OPTION_KEYS.has(key)) {
        throw new Error(`Unknown createVircon32Adapter option '${key}'`);
      }
    }
    if (arg.systemDescriptor !== undefined) rawDescriptor = arg.systemDescriptor;
    const rawCore = arg.coreWasmModule !== undefined ? arg.coreWasmModule : arg.coreWasmBytes;
    if (rawCore !== undefined) {
      hasProvidedCoreBytes = true;
      defaultCoreWasmBytes = rawCore;
    }
  }

  const descriptor = assertDescriptorForSystem(rawDescriptor, "vircon32", "Vircon32");
  const maxFuel = descriptor.limits.maxFuelPerFrame;

  let core = null;
  let pinnedCoreBytes = null;
  let pinnedRomBytes = null;
  let loadedRomBytes = 0;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadedTitle = "";
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;

  if (hasProvidedCoreBytes && defaultCoreWasmBytes !== null) {
    if (defaultCoreWasmBytes instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(defaultCoreWasmBytes).length !== 0) {
        throw new Error("Invalid Vircon32 coreWasmModule: module must have 0 imports");
      }
      pinnedCoreBytes = defaultCoreWasmBytes;
    } else {
      const b = toBytes(defaultCoreWasmBytes);
      if (!b) throw new Error("coreWasmBytes must be a Uint8Array, ArrayBuffer, or WebAssembly.Module");
      const check = validateVircon32CoreWasm(b, { maxMemoryBytes: V32_CORE_MAX_MEMORY_BYTES });
      if (!check.ok) throw new Error(`Invalid Vircon32 coreWasmBytes: ${check.reason}`);
      pinnedCoreBytes = new NativeUint8Array(b);
    }
  }

  function getCycles64() {
    if (!core) return 0;
    const lo = core.exports.v32_get_cycles() >>> 0;
    const hi = core.exports.v32_get_cycles_hi() >>> 0;
    return hi * 4294967296 + lo;
  }

  function initFromBytes(clonedBytes, coreWasmOverride) {
    const parsed = parseV32Rom(clonedBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      return parsed;
    }

    const coreSource = coreWasmOverride !== undefined ? coreWasmOverride : pinnedCoreBytes;
    if (!coreSource) {
      return {
        ok: false,
        code: "missing_core_wasm",
        reason: "Vircon32 WASM core bytes (coreWasmBytes or coreWasmModule) must be supplied to createVircon32Adapter or load()",
      };
    }
    const isPrecomp = coreSource instanceof WebAssembly.Module;
    const coreInput = isPrecomp ? coreSource : toBytes(coreSource);
    if (!coreInput) {
      return { ok: false, code: "invalid_input", reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
    }
    const nextCore = instantiateVircon32Core(coreInput, V32_CORE_MAX_MEMORY_BYTES);
    if (!nextCore.ok) {
      return nextCore;
    }

    const ex = nextCore.exports;
    // Copy program words into WASM ROM buffer.
    const romPtr = ex.v32_get_rom_ptr() >>> 0;
    const progBytes = new NativeUint8Array(
      parsed.programWords.buffer,
      parsed.programWords.byteOffset,
      parsed.programWords.byteLength
    );
    const romView = sliceWasmBytes(nextCore, romPtr, progBytes.length);
    if (!romView) {
      return { ok: false, code: "abi_bounds_error", reason: "program ROM copy out of WASM memory bounds" };
    }
    romView.set(progBytes);

    // Copy textures into WASM texture pool and register metadata.
    const texPtr = ex.v32_get_tex_ptr() >>> 0;
    let pixelOffset = 0;
    for (let t = 0; t < parsed.textures.length; t++) {
      const tex = parsed.textures[t];
      const pixByteLen = tex.pixels.byteLength;
      const texView = sliceWasmBytes(nextCore, texPtr + pixelOffset * 4, pixByteLen);
      if (!texView) {
        return { ok: false, code: "abi_bounds_error", reason: "texture pool copy out of WASM memory bounds" };
      }
      texView.set(new NativeUint8Array(tex.pixels.buffer, tex.pixels.byteOffset, pixByteLen));
      const trc = ex.v32_register_texture(t, tex.width, tex.height, pixelOffset);
      if (trc !== 0) {
        return { ok: false, code: decodeCoreError(trc), reason: `failed to register texture ${t}` };
      }
      pixelOffset += tex.pixels.length;
    }

    let rc;
    try {
      rc = ex.v32_load_program(parsed.programWords.length, parsed.textures.length);
    } catch (err) {
      return { ok: false, code: "wasm_trap", reason: `v32_load_program trapped: ${safeErrorMessage(err)}` };
    }
    if (rc !== 0) {
      const code = decodeCoreError(rc);
      return { ok: false, code, reason: `Vircon32 core rejected program (${code})` };
    }

    core = nextCore;
    pinnedCoreBytes = isPrecomp ? coreInput : new NativeUint8Array(coreInput);
    pinnedRomBytes = clonedBytes;
    loadedRomBytes = parsed.programWords.byteLength;
    loadedSha256 = parsed.digest;
    loadedTitle = parsed.title;
    loaded = true;
    paused = false;
    lastErrorCode = null;
    return { ok: true, sha256: parsed.digest, sizeBytes: parsed.sizeBytes, title: parsed.title };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate(rawBytes) {
      const res = parseV32Rom(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
      if (!res.ok) return res;
      return {
        ok: true,
        digest: res.digest,
        sizeBytes: res.sizeBytes,
        profileId: descriptor.profileId,
        title: res.title,
      };
    },
    load(rawBytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const bytes = toBytes(rawBytes);
      if (!bytes) {
        return { ok: false, code: "invalid_input", reason: "ROM must be Uint8Array or ArrayBuffer" };
      }
      const cloned = new NativeUint8Array(bytes);
      const coreOverride =
        meta.coreWasmModule !== undefined ? meta.coreWasmModule : meta.coreWasmBytes;
      const res = initFromBytes(cloned, coreOverride);
      if (!res.ok) {
        // Atomic: do not corrupt prior loaded cart state on failure.
        return res;
      }
      loadedCartId =
        typeof meta.cartId === "string" && meta.cartId.trim()
          ? meta.cartId.trim()
          : `vircon32/${res.sha256.slice(0, 12)}`;
      return { ...res, cartId: loadedCartId };
    },
    runFrame() {
      if (!loaded || !core) {
        return { ok: false, code: "not_loaded", reason: "no Vircon32 cartridge loaded" };
      }
      const ex = core.exports;
      if (paused) {
        return {
          ok: true,
          paused: true,
          ran: false,
          frameCount: ex.v32_get_frame_count() >>> 0,
          fuelUsed: 0,
          frameDirty: ex.v32_get_frame_dirty() !== 0,
        };
      }
      if (ex.v32_get_halted() !== 0) {
        const errId = ex.v32_get_last_error() >>> 0;
        const errCode = ERR_CODE_BY_ID[errId] ?? null;
        return {
          ok: errCode === null,
          ran: false,
          halted: true,
          code: errCode,
          frameCount: ex.v32_get_frame_count() >>> 0,
          fuelUsed: 0,
          frameDirty: ex.v32_get_frame_dirty() !== 0,
        };
      }

      let rc;
      try {
        rc = ex.v32_run_frame(maxFuel);
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return {
          ok: false,
          code: "wasm_trap",
          reason: `v32_run_frame trapped: ${safeErrorMessage(err)}`,
          fuelUsed: ex.v32_get_fuel_used() >>> 0,
          frameCount: ex.v32_get_frame_count() >>> 0,
          cycles: getCycles64(),
          ip: ex.v32_get_ip() >>> 0,
        };
      }

      if (rc < 0) {
        const code = decodeCoreError(rc);
        lastErrorCode = code;
        return {
          ok: false,
          code,
          fuelUsed: ex.v32_get_fuel_used() >>> 0,
          frameCount: ex.v32_get_frame_count() >>> 0,
          cycles: getCycles64(),
          ip: ex.v32_get_ip() >>> 0,
        };
      }

      return {
        ok: true,
        ran: true,
        frameCount: ex.v32_get_frame_count() >>> 0,
        fuelUsed: ex.v32_get_fuel_used() >>> 0,
        cycles: getCycles64(),
        halted: ex.v32_get_halted() !== 0,
        frameDirty: ex.v32_get_frame_dirty() !== 0,
      };
    },
    step() {
      if (!loaded || !core) {
        return { ok: false, ran: false, code: "not_loaded" };
      }
      const ex = core.exports;
      let rc;
      try {
        rc = ex.v32_step_instruction();
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, ran: false, code: "wasm_trap", reason: safeErrorMessage(err) };
      }
      const cyc = getCycles64();
      const ip = ex.v32_get_ip() >>> 0;
      if (rc < 0) {
        const code = decodeCoreError(rc);
        lastErrorCode = code;
        return { ok: false, ran: false, halted: true, code, cycles: cyc, ip };
      }
      if (rc === 0) {
        return { ok: true, ran: false, halted: true, code: null, cycles: cyc, ip };
      }
      if (rc === 2) {
        return { ok: true, ran: true, halted: true, cycles: cyc, ip };
      }
      if (rc === 3) {
        return { ok: true, ran: true, waited: true, cycles: cyc, ip };
      }
      return { ok: true, ran: true, cycles: cyc, ip };
    },
    tickTimer() {
      if (!loaded || !core || paused || core.exports.v32_get_halted() !== 0) {
        return { ok: true, ticked: false, paused };
      }
      return { ok: true, ticked: true, frameCount: core.exports.v32_get_frame_count() >>> 0 };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !core) return;
      if (typeof input.buttons === "number") {
        core.exports.v32_set_input(input.buttons & 0x3ff);
      }
    },
    keyDown(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      core.exports.v32_key_down(mask);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      core.exports.v32_key_up(mask);
      return true;
    },
    sendText() {
      return { ok: false, reason: "vircon32 uses gamepad/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return {
          width: V32_WIDTH,
          height: V32_HEIGHT,
          rgba: new NativeUint8Array(V32_FB_BYTES),
          dirty: false,
        };
      }
      const fbPtr = core.exports.v32_get_fb_ptr() >>> 0;
      const view = sliceWasmBytes(core, fbPtr, V32_FB_BYTES);
      return {
        width: V32_WIDTH,
        height: V32_HEIGHT,
        rgba: view ? new NativeUint8Array(view) : new NativeUint8Array(V32_FB_BYTES),
        dirty: core.exports.v32_get_frame_dirty() !== 0,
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
        return { ok: false, code: "not_loaded", reason: "no Vircon32 ROM pinned to reset" };
      }
      const res = initFromBytes(new NativeUint8Array(pinnedRomBytes), pinnedCoreBytes);
      return res.ok ? { ...res, cartId: loadedCartId } : res;
    },
    eject() {
      core = null;
      pinnedRomBytes = null;
      loadedRomBytes = 0;
      loadedSha256 = null;
      loadedCartId = null;
      loadedTitle = "";
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active Vircon32 ROM to snapshot" };
      }
      let stateLen;
      try {
        stateLen = core.exports.v32_save_state() >>> 0;
      } catch (err) {
        lastErrorCode = "wasm_trap";
        return { ok: false, code: "wasm_trap", reason: `v32_save_state trapped: ${safeErrorMessage(err)}` };
      }
      const statePtr = core.exports.v32_get_state_ptr() >>> 0;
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
          errorCode: lastErrorCode,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !core || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching Vircon32 ROM before restoring" };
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
          reason: `Vircon32 save stateVersion ${env.stateVersion} is newer than supported 1`,
        };
      }
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported Vircon32 save stateVersion ${env.stateVersion}`,
        };
      }

      const payload = env.payload;
      if (
        !payload ||
        typeof payload !== "object" ||
        typeof payload.paused !== "boolean" ||
        !(payload.errorCode === null || payload.errorCode === undefined || (typeof payload.errorCode === "string" && payload.errorCode.length <= 64))
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Vircon32 save payload invalid" };
      }
      if (typeof payload.stateBase64 !== "string" || !isCanonicalBase64(payload.stateBase64)) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "stateBase64 is not canonical RFC 4648 base64" };
      }
      const expectedStateLen = core.exports.v32_get_state_len() >>> 0;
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
      const statePtr = core.exports.v32_get_state_ptr() >>> 0;
      const backupLen = core.exports.v32_save_state() >>> 0;
      const stateView = sliceWasmBytes(core, statePtr, expectedStateLen);
      if (!stateView || backupLen !== expectedStateLen) {
        return { ok: false, code: "abi_bounds_error", reason: "failed to backup current state" };
      }
      const backupBytes = new NativeUint8Array(stateView);
      const prevPaused = paused;
      const prevErr = lastErrorCode;

      stateView.set(decoded);
      let rc;
      try {
        rc = core.exports.v32_load_state(decoded.length);
      } catch (err) {
        stateView.set(backupBytes);
        core.exports.v32_load_state(backupBytes.length);
        paused = prevPaused;
        lastErrorCode = prevErr;
        return { ok: false, code: "wasm_trap", reason: `v32_load_state trapped: ${safeErrorMessage(err)}` };
      }
      if (rc !== 0) {
        stateView.set(backupBytes);
        core.exports.v32_load_state(backupBytes.length);
        paused = prevPaused;
        lastErrorCode = prevErr;
        const errCode = decodeCoreError(rc);
        return { ok: false, code: errCode, reason: `Vircon32 core rejected saved state (${errCode})` };
      }

      paused = payload.paused;
      const restoredErrId = core.exports.v32_get_last_error() >>> 0;
      lastErrorCode =
        typeof payload.errorCode === "string"
          ? payload.errorCode
          : ERR_CODE_BY_ID[restoredErrId] ?? null;
      return { ok: true };
    },
    getDiagnostics() {
      const ex = loaded && core ? core.exports : null;
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-wasm-sync",
        frameCount: ex ? ex.v32_get_frame_count() >>> 0 : 0,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: ex ? ex.v32_get_fuel_used() >>> 0 : 0,
        memBytes: ex ? V32_RAM_BYTES + V32_MEMCARD_BYTES + loadedRomBytes : 0,
        cycles: ex ? getCycles64() : 0,
        pc: ex ? ex.v32_get_ip() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !ex ? false : ex.v32_get_halted() !== 0,
        frameDirty: ex ? ex.v32_get_frame_dirty() !== 0 : false,
        audioEvents: ex ? ex.v32_get_audio_count() >>> 0 : 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },
    getRegisters() {
      if (!loaded || !core) return new NativeUint32Array(16);
      const ptr = core.exports.v32_get_regs_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, 64);
      if (!bytes) return new NativeUint32Array(16);
      const out = new NativeUint32Array(16);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      for (let i = 0; i < 16; i++) out[i] = dv.getUint32(i * 4, true);
      return out;
    },
    getMemoryCard() {
      if (!loaded || !core) return new NativeUint32Array(0);
      const ptr = core.exports.v32_get_memcard_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, V32_MEMCARD_BYTES);
      if (!bytes) return new NativeUint32Array(0);
      const copy = new NativeUint8Array(bytes);
      return new NativeUint32Array(copy.buffer);
    },
    getAudioEvents() {
      if (!loaded || !core) return Object.freeze([]);
      const ex = core.exports;
      const count = ex.v32_get_audio_count() >>> 0;
      if (count === 0) return Object.freeze([]);
      const ptr = ex.v32_get_audio_ptr() >>> 0;
      const bytes = sliceWasmBytes(core, ptr, count * AUDIO_EVENT_BYTES);
      if (!bytes) return Object.freeze([]);
      const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
      const out = new Array(count);
      for (let i = 0; i < count; i++) {
        const base = i * AUDIO_EVENT_BYTES;
        out[i] = Object.freeze({
          frame: dv.getUint32(base, true),
          channel: dv.getUint32(base + 4, true),
          soundId: dv.getUint32(base + 8, true),
          volume: dv.getUint32(base + 12, true),
        });
      }
      return Object.freeze(out);
    },
    getTitle() {
      return loadedTitle;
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
          vramSize: V32_FB_BYTES,
          regions: [],
        };
      }
      const ex = core.exports;
      const regsPtr = ex.v32_get_regs_ptr() >>> 0;
      const regsBytes = sliceWasmBytes(core, regsPtr, 64);
      const registers = {};
      if (regsBytes) {
        const dv = new DataView(regsBytes.buffer, regsBytes.byteOffset, regsBytes.byteLength);
        for (let i = 0; i < 16; i++) {
          registers[`R${i}`] = dv.getUint32(i * 4, true);
        }
      }
      const ip = ex.v32_get_ip() >>> 0;
      const sp = ex.v32_get_sp() >>> 0;
      const bp = ex.v32_get_bp() >>> 0;
      registers.IP = ip;
      registers.SP = sp;
      registers.BP = bp;
      registers.gpuColor = ex.v32_get_gpu_color() >>> 0;
      return {
        pc: ip,
        sp,
        registers,
        flags: {
          halted: ex.v32_get_halted() !== 0,
          waitingForFrame: ex.v32_get_waiting() !== 0,
          paused,
        },
        cycleCount: getCycles64(),
        frameCount: ex.v32_get_frame_count() >>> 0,
        memorySize: V32_RAM_BYTES,
        vramSize: V32_FB_BYTES,
        regions: [{ name: "ram", offset: 0, size: V32_RAM_BYTES }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !core) return new NativeUint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new NativeUint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= V32_RAM_BYTES) {
        return new NativeUint8Array(0);
      }
      const end = Math.min(V32_RAM_BYTES, start + len);
      const ramPtr = core.exports.v32_get_ram_ptr() >>> 0;
      const view = sliceWasmBytes(core, ramPtr + start, end - start);
      return view ? new NativeUint8Array(view) : new NativeUint8Array(0);
    },
    writeMemory(offset, byte) {
      if (!loaded || !core) return false;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= V32_RAM_BYTES) return false;
      try {
        const ramPtr = core.exports.v32_get_ram_ptr() >>> 0;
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
        return { width: V32_WIDTH, height: V32_HEIGHT, pixels: new NativeUint8Array(0) };
      }
      const fbPtr = core.exports.v32_get_fb_ptr() >>> 0;
      const view = sliceWasmBytes(core, fbPtr, V32_FB_BYTES);
      return {
        width: V32_WIDTH,
        height: V32_HEIGHT,
        pixels: view ? new NativeUint8Array(view) : new NativeUint8Array(0),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "vircon32",
    "Vircon32",
    VIRCON32_SYSTEM_DESCRIPTOR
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
    return createVircon32Adapter({ systemDescriptor: descriptor, coreWasmModule });
  }
  if (coreWasmBytes !== undefined) {
    return createVircon32Adapter({ systemDescriptor: descriptor, coreWasmBytes });
  }
  return createVircon32Adapter(descriptor);
}
