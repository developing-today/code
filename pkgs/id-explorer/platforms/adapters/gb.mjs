// Clean-room Game Boy (DMG) & Game Boy Color (CGB) System Adapter
// (Contract #1-#4, Epic #31813, issue #31717).
//
// Hosts the shared import-free Zig 0.16.0 wasm32-freestanding SM83 emulator core
// (pkgs/id-explorer/platforms/fixtures/gb/core/gb_core.wasm).
// Firmware-free post-boot initialization — zero proprietary Nintendo boot ROM
// or trademarked header logo bytes.
//
// Immutable profile separation:
//   - "gb"  / "dmg-homebrew": DMG mode. Rejects CGB-only (0xC0) ROMs and rejects
//     any "gbc" save envelope without mutating live state.
//   - "gbc" / "cgb-homebrew": CGB mode. Accepts CGB-only (0xC0), CGB-enhanced
//     (0x80), and DMG-only (0x00) ROMs. DMG-only ROMs run explicitly in
//     DMG-compat palette mode on CGB hardware (cgbMode: "dmg-compat"). Rejects
//     any "gb" save envelope without mutating live state.

import { assertDescriptorForSystem, deepFreeze, formatCanonicalBoardId, createReplayMetadata } from "../system-registry.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import { sha256Hex } from "../sha256.mjs";

export const GB_WIDTH = 160;
export const GB_HEIGHT = 144;
export const GB_FB_BYTES = GB_WIDTH * GB_HEIGHT * 4; // 92,160 bytes RGBA8888
export const GB_MAX_ROM_BYTES = 2 * 1024 * 1024; // 2 MiB
export const GB_MAX_MEMORY_BYTES = 16 * 1024 * 1024; // 16 MiB (256 WASM pages)
export const GB_T_CYCLES_PER_FRAME = 70224;
export const GB_MAX_FUEL_PER_FRAME = 100000;
export const GBC_MAX_FUEL_PER_FRAME = 200000;
export const GB_TARGET_HZ = 60;
export const GB_BUDGET_MS = 1000 / GB_TARGET_HZ;

const MODE_DMG = 0;
const MODE_CGB = 1;

const WASM_PAGE_BYTES = 65536;
const WASM_MAX_PAGES = Math.floor(GB_MAX_MEMORY_BYTES / WASM_PAGE_BYTES); // 256

const ERROR_CODE_NAMES = Object.freeze({
  0: "ok",
  1: "truncated_rom",
  2: "rom_too_large",
  3: "bad_header_checksum",
  4: "unsupported_mapper",
  5: "invalid_rom_size",
  6: "invalid_ram_size",
  7: "profile_mismatch",
  8: "not_loaded",
  9: "bad_state",
  10: "state_mode_mismatch",
  11: "state_version_mismatch",
  12: "invalid_mode",
  13: "fuel_exhausted",
});

const STATE_OFF_JOYPAD = 16 + 15; // 31 (matches gb_core.zig STATE_OFF_SCALARS + 15)
const STATE_OFF_SRAM = 16 + 64 + 16384 + 32768; // 49232 (matches gb_core.zig)

const REQUIRED_CORE_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "gb_load_rom",
  "gb_get_rom_ptr",
  "gb_get_rom_cap",
  "gb_get_fb_ptr",
  "gb_get_fb_len",
  "gb_get_sram_ptr",
  "gb_get_sram_len",
  "gb_get_state_ptr",
  "gb_get_state_len",
  "gb_save_state",
  "gb_load_state",
  "gb_reset",
  "gb_step_instruction",
  "gb_run_frame",
  "gb_set_input",
  "gb_get_pc",
  "gb_get_cycles",
  "gb_get_frame_count",
  "gb_get_halted",
  "gb_get_fuel_used",
  "gb_get_frame_dirty",
  "gb_get_mode",
  "gb_get_last_error",
]);

// Stack-free lookup table for strict RFC 4648 Section 3.5 canonical base64 decoding.
const B64_DECODE_LUT = (() => {
  const lut = new Int8Array(128).fill(-1);
  for (let i = 0; i < 26; i++) {
    lut[65 + i] = i; // A-Z
    lut[97 + i] = 26 + i; // a-z
  }
  for (let i = 0; i < 10; i++) {
    lut[48 + i] = 52 + i; // 0-9
  }
  lut[43] = 62; // +
  lut[47] = 63; // /
  return lut;
})();

const SHARED_LICENSE = Object.freeze({
  spdx: "MIT",
  upstreamUrl: "https://github.com/LIJI32/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
  revision: "ea667ad79aa28409f034b1fd6da7304e1844750d",
  vendorUrl: "https://github.com/developing-today-vendored/SameBoy/tree/ea667ad79aa28409f034b1fd6da7304e1844750d",
  licenseUrl: "https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/LICENSE",
  noticesPath: "pkgs/id-explorer/platforms/notices/gb.json",
});

const GB_LIMITS = Object.freeze({
  maxRomBytes: GB_MAX_ROM_BYTES,
  maxMemoryBytes: GB_MAX_MEMORY_BYTES,
  maxFuelPerFrame: GB_MAX_FUEL_PER_FRAME,
  targetHz: GB_TARGET_HZ,
  width: GB_WIDTH,
  height: GB_HEIGHT,
});

const GBC_LIMITS = Object.freeze({
  maxRomBytes: GB_MAX_ROM_BYTES,
  maxMemoryBytes: GB_MAX_MEMORY_BYTES,
  maxFuelPerFrame: GBC_MAX_FUEL_PER_FRAME,
  targetHz: GB_TARGET_HZ,
  width: GB_WIDTH,
  height: GB_HEIGHT,
});

const SHARED_CAPABILITIES = Object.freeze({
  display: "framebuffer",
  displayFormat: "rgba8888",
  input: Object.freeze(["gamepad-8"]),
  stepMode: "instruction",
  audio: "pcm",
  save: true,
  resetSameRom: true,
});

export const GB_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "gb",
  profileId: "dmg-homebrew",
  displayName: "Game Boy (DMG) Homebrew",
  runtimeId: "gb-sm83-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Game Boy (DMG)",
    tier: "homebrew-subset",
    guestFormat: "Game Boy DMG homebrew ROM (.gb)",
    scope:
      "Clean-room Zig WASM Sharp SM83 firmware-free DMG homebrew subset (160x144, mappers ROM-only/MBC1/MBC3/MBC5, rejects CGB-only ROMs, no Nintendo boot ROM, 4-channel stereo APU 44.1 kHz PCM). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/gb.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/gb.mjs",
  status: "experimental",
  extensions: [".gb"],
  limits: GB_LIMITS,
  capabilities: SHARED_CAPABILITIES,
  license: SHARED_LICENSE,
  cabinetRoute: "/try/system/gb/",
});

export const GBC_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "gbc",
  profileId: "cgb-homebrew",
  displayName: "Game Boy Color (CGB) Homebrew",
  runtimeId: "gb-sm83-wasm",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Game Boy Color (CGB)",
    tier: "homebrew-subset",
    guestFormat: "Game Boy Color / DMG-compat homebrew ROM (.gbc, .gb)",
    scope:
      "Clean-room Zig WASM Sharp SM83 firmware-free CGB homebrew subset (160x144 RGB555, mappers ROM-only/MBC1/MBC3/MBC5, accepts DMG-compat ROMs, no Nintendo boot ROM, 4-channel stereo APU 44.1 kHz PCM). Not an ID app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/gbc.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/gb.mjs",
  status: "experimental",
  extensions: [".gbc", ".gb"],
  limits: GBC_LIMITS,
  capabilities: SHARED_CAPABILITIES,
  license: SHARED_LICENSE,
  cabinetRoute: "/try/system/gbc/",
});

// Active-high gamepad bitmask matching gb_core.zig (prototype-free null-proto maps):
// bit0=Right, bit1=Left, bit2=Up, bit3=Down, bit4=A, bit5=B, bit6=Select, bit7=Start
const BUTTON_BITS = Object.freeze(
  Object.assign(Object.create(null), {
    right: 0x01,
    left: 0x02,
    up: 0x04,
    down: 0x08,
    a: 0x10,
    b: 0x20,
    select: 0x40,
    start: 0x80,
  })
);

const KEY_TO_BIT = Object.freeze(
  Object.assign(Object.create(null), {
    ArrowRight: BUTTON_BITS.right,
    d: BUTTON_BITS.right,
    D: BUTTON_BITS.right,
    KeyD: BUTTON_BITS.right,
    ArrowLeft: BUTTON_BITS.left,
    a: BUTTON_BITS.left,
    A: BUTTON_BITS.left,
    KeyA: BUTTON_BITS.left,
    ArrowUp: BUTTON_BITS.up,
    w: BUTTON_BITS.up,
    W: BUTTON_BITS.up,
    KeyW: BUTTON_BITS.up,
    ArrowDown: BUTTON_BITS.down,
    s: BUTTON_BITS.down,
    S: BUTTON_BITS.down,
    KeyS: BUTTON_BITS.down,
    z: BUTTON_BITS.a,
    Z: BUTTON_BITS.a,
    KeyZ: BUTTON_BITS.a,
    j: BUTTON_BITS.a,
    J: BUTTON_BITS.a,
    KeyJ: BUTTON_BITS.a,
    " ": BUTTON_BITS.a,
    Space: BUTTON_BITS.a,
    x: BUTTON_BITS.b,
    X: BUTTON_BITS.b,
    KeyX: BUTTON_BITS.b,
    k: BUTTON_BITS.b,
    K: BUTTON_BITS.b,
    KeyK: BUTTON_BITS.b,
    Shift: BUTTON_BITS.select,
    ShiftLeft: BUTTON_BITS.select,
    ShiftRight: BUTTON_BITS.select,
    Backspace: BUTTON_BITS.select,
    Enter: BUTTON_BITS.start,
    Return: BUTTON_BITS.start,
  })
);

// Cart type allowlist (0x0147)
const MAPPER_INFO = Object.freeze({
  0x00: { mapper: "rom-only", hasRam: false, hasBattery: false },
  0x01: { mapper: "mbc1", hasRam: false, hasBattery: false },
  0x02: { mapper: "mbc1", hasRam: true, hasBattery: false },
  0x03: { mapper: "mbc1", hasRam: true, hasBattery: true },
  0x11: { mapper: "mbc3", hasRam: false, hasBattery: false },
  0x12: { mapper: "mbc3", hasRam: true, hasBattery: false },
  0x13: { mapper: "mbc3", hasRam: true, hasBattery: true },
  0x19: { mapper: "mbc5", hasRam: false, hasBattery: false },
  0x1a: { mapper: "mbc5", hasRam: true, hasBattery: false },
  0x1b: { mapper: "mbc5", hasRam: true, hasBattery: true },
  0x1c: { mapper: "mbc5", hasRam: false, hasBattery: false },
  0x1d: { mapper: "mbc5", hasRam: true, hasBattery: false },
  0x1e: { mapper: "mbc5", hasRam: true, hasBattery: true },
});

const ROM_SIZE_BYTES = Object.freeze({
  0x00: 32 * 1024,
  0x01: 64 * 1024,
  0x02: 128 * 1024,
  0x03: 256 * 1024,
  0x04: 512 * 1024,
  0x05: 1024 * 1024,
  0x06: 2048 * 1024,
});

const RAM_SIZE_BYTES = Object.freeze({
  0x00: 0,
  0x01: 2048,
  0x02: 8192,
  0x03: 32768,
});

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const TA_GET_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "buffer").get;
const TA_GET_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteOffset").get;
const TA_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteLength").get;
const TA_GET_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "length").get;
const DV_GET_BUFFER = Object.getOwnPropertyDescriptor(DataView.prototype, "buffer").get;
const DV_GET_OFFSET = Object.getOwnPropertyDescriptor(DataView.prototype, "byteOffset").get;
const DV_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(DataView.prototype, "byteLength").get;
const AB_GET_BYTE_LENGTH = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength").get;
const AB_GET_DETACHED = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "detached")?.get;
const UINT8_SLICE = Uint8Array.prototype.slice;

function getIntrinsicViewParts(input) {
  let buf;
  let off;
  let len;
  let elemLen = 0;
  try {
    buf = TA_GET_BUFFER.call(input);
    off = TA_GET_OFFSET.call(input);
    len = TA_GET_BYTE_LENGTH.call(input);
    elemLen = TA_GET_LENGTH.call(input);
  } catch {
    buf = DV_GET_BUFFER.call(input);
    off = DV_GET_OFFSET.call(input);
    len = DV_GET_BYTE_LENGTH.call(input);
    elemLen = 0;
  }
  return { buf, off, len, elemLen };
}

function toBytes(input) {
  if (input === null || typeof input !== "object") return null;
  try {
    if (ArrayBuffer.isView(input)) {
      const { buf, off, len } = getIntrinsicViewParts(input);
      if (AB_GET_DETACHED && AB_GET_DETACHED.call(buf) === true) return null;
      const bufLen = AB_GET_BYTE_LENGTH.call(buf);
      if (off < 0 || len < 0 || off > bufLen || len > bufLen - off) return null;
      return new Uint8Array(buf, off, len);
    }
    if (AB_GET_DETACHED && AB_GET_DETACHED.call(input) === true) return null;
    const len = AB_GET_BYTE_LENGTH.call(input);
    return new Uint8Array(input, 0, len);
  } catch {
    return null;
  }
}

const FORBIDDEN_ENVELOPE_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const MAX_ENVELOPE_DEPTH = 16;
const MAX_ENVELOPE_NODES = 256;
const MAX_ENVELOPE_PROPERTIES = 512;

function safeErrorMessage(err) {
  try {
    if (err && typeof err === "object" && typeof err.message === "string") {
      return err.message;
    }
    if (typeof err === "string") return err;
    return typeof err;
  } catch {
    return "untrusted error";
  }
}

function isPlainObject(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value) || ArrayBuffer.isView(value)) {
    return false;
  }
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

/**
 * Single-read, depth-bounded, node-bounded, prototype-safe pre-snapshot of an untrusted
 * save envelope. Defeats getter TOCTOU, stack-overflow deep object bombs, circular refs,
 * prototype pollution via own __proto__/constructor/prototype on objects/arrays/TypedArrays,
 * and non-plain envelope/payload disguises before calling validateSaveEnvelope().
 */
function sanitizeUntrustedEnvelope(raw) {
  if (raw === null || typeof raw !== "object") {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must be a plain object" };
  }
  for (const key of FORBIDDEN_ENVELOPE_KEYS) {
    if (Object.hasOwn(raw, key)) {
      return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
    }
  }
  if (!isPlainObject(raw)) {
    return { ok: false, code: "invalid_envelope", reason: "save envelope must be a plain object" };
  }

  const activeStack = new Set();
  const state = { nodes: 0, props: 0 };

  function walk(value, depth) {
    if (typeof value === "function" || typeof value === "symbol" || typeof value === "bigint") {
      return {
        ok: false,
        code: "invalid_envelope",
        reason: `save envelope may not contain ${typeof value} values`,
      };
    }
    if (value === null || typeof value !== "object") {
      return { ok: true, value };
    }
    if (activeStack.has(value)) {
      return { ok: false, code: "circular_payload", reason: "payload contains circular reference" };
    }
    if (depth > MAX_ENVELOPE_DEPTH) {
      return {
        ok: false,
        code: "payload_too_complex",
        reason: `save envelope exceeds max depth (${MAX_ENVELOPE_DEPTH})`,
      };
    }
    state.nodes += 1;
    if (state.nodes > MAX_ENVELOPE_NODES) {
      return {
        ok: false,
        code: "payload_too_complex",
        reason: `save envelope exceeds max nodes (${MAX_ENVELOPE_NODES})`,
      };
    }

    activeStack.add(value);
    try {
      for (const dk of FORBIDDEN_ENVELOPE_KEYS) {
        if (Object.hasOwn(value, dk)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${dk}' in save envelope` };
        }
      }

      if (ArrayBuffer.isView(value)) {
        let viewLen = 0;
        try {
          const { buf, elemLen } = getIntrinsicViewParts(value);
          if (AB_GET_DETACHED && AB_GET_DETACHED.call(buf) === true) {
            return { ok: false, code: "invalid_envelope", reason: "save envelope contains detached buffer view" };
          }
          viewLen = elemLen;
        } catch {
          return { ok: false, code: "invalid_envelope", reason: "save envelope contains detached or unsupported buffer view" };
        }
        if (viewLen >= 0 && viewLen <= MAX_ENVELOPE_PROPERTIES) {
          const ownKeys = Object.getOwnPropertyNames(value);
          if (ownKeys.length > MAX_ENVELOPE_PROPERTIES + viewLen) {
            return {
              ok: false,
              code: "payload_too_complex",
              reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
            };
          }
          for (let i = 0; i < ownKeys.length; i++) {
            const key = ownKeys[i];
            if (FORBIDDEN_ENVELOPE_KEYS.has(key)) {
              return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
            }
            if (viewLen > 0) {
              const idx = Number(key);
              if (Number.isInteger(idx) && idx >= 0 && idx < viewLen && String(idx) === key) {
                continue;
              }
            }
            state.props += 1;
            if (state.props > MAX_ENVELOPE_PROPERTIES) {
              return {
                ok: false,
                code: "payload_too_complex",
                reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
              };
            }
            const childRes = walk(value[key], depth + 1);
            if (!childRes.ok) return childRes;
          }
        }
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "TypedArray/DataView values are not permitted in GB/GBC save envelopes",
        };
      }

      if (Array.isArray(value)) {
        const len = value.length;
        if (!Number.isInteger(len) || len < 0 || len > MAX_ENVELOPE_PROPERTIES) {
          return {
            ok: false,
            code: "payload_too_complex",
            reason: `save envelope array exceeds max length (${MAX_ENVELOPE_PROPERTIES})`,
          };
        }
        const ownKeys = Object.getOwnPropertyNames(value);
        if (ownKeys.length > MAX_ENVELOPE_PROPERTIES + 1) {
          return {
            ok: false,
            code: "payload_too_complex",
            reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
          };
        }
        const out = new Array(len).fill(undefined);
        for (let i = 0; i < ownKeys.length; i++) {
          const key = ownKeys[i];
          if (FORBIDDEN_ENVELOPE_KEYS.has(key)) {
            return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
          }
          if (key === "length") continue;
          state.props += 1;
          if (state.props > MAX_ENVELOPE_PROPERTIES) {
            return {
              ok: false,
              code: "payload_too_complex",
              reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
            };
          }
          const rawVal = value[key]; // single read
          const childRes = walk(rawVal, depth + 1);
          if (!childRes.ok) return childRes;
          const idx = Number(key);
          if (Number.isInteger(idx) && idx >= 0 && idx < len && String(idx) === key) {
            out[idx] = childRes.value;
          }
        }
        return { ok: true, value: out };
      }

      if (!isPlainObject(value)) {
        return {
          ok: false,
          code: "invalid_envelope",
          reason: "save envelope may only contain plain objects, arrays, and primitives",
        };
      }

      const ownKeys = Object.getOwnPropertyNames(value);
      if (ownKeys.length > MAX_ENVELOPE_PROPERTIES) {
        return {
          ok: false,
          code: "payload_too_complex",
          reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
        };
      }
      const out = {};
      for (let i = 0; i < ownKeys.length; i++) {
        const key = ownKeys[i];
        if (FORBIDDEN_ENVELOPE_KEYS.has(key)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}' in save envelope` };
        }
        state.props += 1;
        if (state.props > MAX_ENVELOPE_PROPERTIES) {
          return {
            ok: false,
            code: "payload_too_complex",
            reason: `save envelope exceeds max properties (${MAX_ENVELOPE_PROPERTIES})`,
          };
        }
        const isEnum = Object.prototype.propertyIsEnumerable.call(value, key);
        const rawVal = value[key]; // single read
        const childRes = walk(rawVal, depth + 1);
        if (!childRes.ok) return childRes;
        if (isEnum) {
          Object.defineProperty(out, key, {
            value: childRes.value,
            enumerable: true,
            writable: true,
            configurable: true,
          });
        }
      }
      return { ok: true, value: out };
    } finally {
      activeStack.delete(value);
    }
  }

  const res = walk(raw, 0);
  if (!res.ok) return res;
  return { ok: true, value: res.value };
}

function checkMemBounds(memObj, ptr, len) {
  try {
    if (!memObj || !memObj.buffer || memObj.buffer.detached === true) return false;
    const byteLen = memObj.buffer.byteLength;
    return ptr >= 0 && len >= 0 && ptr <= byteLen && len <= byteLen - ptr;
  } catch {
    return false;
  }
}

function readUleb128(bytes, offset, end) {
  let result = 0;
  let shift = 0;
  let pos = offset;
  while (pos < end) {
    const b = bytes[pos++];
    if (shift === 28 && (b & 0xf0) !== 0) {
      return { ok: false, code: "malformed_wasm", reason: "LEB128 32-bit integer overflow" };
    }
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      return { ok: true, value: result >>> 0, next: pos };
    }
    shift += 7;
    if (shift > 28) {
      return { ok: false, code: "malformed_wasm", reason: "LEB128 integer overflow" };
    }
  }
  return { ok: false, code: "truncated_wasm", reason: "unexpected EOF reading LEB128" };
}

function bytesToBase64(bytes) {
  if (typeof Buffer !== "undefined") {
    return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
  }
  let bin = "";
  const chunk = 0x4000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

/**
 * Stack-free linear O(N) RFC 4648 Section 3.5 canonical base64 decoder.
 * Rejects non-strings, invalid length mod 4, whitespace, non-alphabet chars,
 * misplaced "=", and non-zero unused trailing padding bits without regex backtracking.
 * When expectedBytes is supplied, fails fast in O(1) if the encoded or decoded length
 * does not match expectedBytes.
 */
export function decodeStrictBase64(b64, expectedBytes) {
  if (typeof b64 !== "string") return null;
  const len = b64.length;
  if ((len & 3) !== 0) return null;
  if (expectedBytes !== undefined) {
    if (typeof expectedBytes !== "number" || !Number.isInteger(expectedBytes) || expectedBytes < 0) {
      return null;
    }
    const expectedB64Len = Math.ceil(expectedBytes / 3) * 4;
    if (len !== expectedB64Len) return null;
  }
  if (len === 0) return new Uint8Array(0);

  const last1 = b64.charCodeAt(len - 1);
  const last2 = b64.charCodeAt(len - 2);
  let pad = 0;
  if (last1 === 61) {
    pad = last2 === 61 ? 2 : 1;
  }
  const outLen = (len / 4) * 3 - pad;
  if (expectedBytes !== undefined && outLen !== expectedBytes) return null;

  let out;
  try {
    out = new Uint8Array(outLen);
  } catch {
    return null;
  }

  const fullEnd = pad === 0 ? len : len - 4;
  let o = 0;
  for (let i = 0; i < fullEnd; i += 4) {
    const c0 = b64.charCodeAt(i);
    const c1 = b64.charCodeAt(i + 1);
    const c2 = b64.charCodeAt(i + 2);
    const c3 = b64.charCodeAt(i + 3);
    if ((c0 | c1 | c2 | c3) > 127) return null;
    const v0 = B64_DECODE_LUT[c0];
    const v1 = B64_DECODE_LUT[c1];
    const v2 = B64_DECODE_LUT[c2];
    const v3 = B64_DECODE_LUT[c3];
    if ((v0 | v1 | v2 | v3) < 0) return null;
    out[o++] = (v0 << 2) | (v1 >> 4);
    out[o++] = ((v1 & 0x0f) << 4) | (v2 >> 2);
    out[o++] = ((v2 & 0x03) << 6) | v3;
  }

  if (pad === 2) {
    const c0 = b64.charCodeAt(fullEnd);
    const c1 = b64.charCodeAt(fullEnd + 1);
    if ((c0 | c1) > 127) return null;
    const v0 = B64_DECODE_LUT[c0];
    const v1 = B64_DECODE_LUT[c1];
    if ((v0 | v1) < 0) return null;
    // RFC 4648 Section 3.5: low 4 bits of preceding char before "==" must be 0 ([AQgw]).
    if ((v1 & 0x0f) !== 0) return null;
    out[o] = (v0 << 2) | (v1 >> 4);
  } else if (pad === 1) {
    const c0 = b64.charCodeAt(fullEnd);
    const c1 = b64.charCodeAt(fullEnd + 1);
    const c2 = b64.charCodeAt(fullEnd + 2);
    if ((c0 | c1 | c2) > 127) return null;
    const v0 = B64_DECODE_LUT[c0];
    const v1 = B64_DECODE_LUT[c1];
    const v2 = B64_DECODE_LUT[c2];
    if ((v0 | v1 | v2) < 0) return null;
    // RFC 4648 Section 3.5: low 2 bits of preceding char before "=" must be 0 ([AEIMQUYcgkosw048]).
    if ((v2 & 0x03) !== 0) return null;
    out[o++] = (v0 << 2) | (v1 >> 4);
    out[o] = ((v1 & 0x0f) << 4) | (v2 >> 2);
  }

  return out;
}

/**
 * Strict pre-compile raw binary validator for the import-free GB/GBC WASM core.
 * Rejects corrupt/truncated bytes, import sections (secId 2 with imports),
 * start sections (secId 8), duplicate memory sections, and memory exceeding cap.
 */
export function validateGbCoreWasm(input, rawOpts) {
  let rawMaxMem;
  try {
    const opts = rawOpts && typeof rawOpts === "object" ? rawOpts : null;
    rawMaxMem = opts ? opts.maxMemoryBytes : undefined; // single read
  } catch (err) {
    return {
      ok: false,
      code: "invalid_options",
      reason: `failed reading WASM validator options: ${safeErrorMessage(err)}`,
    };
  }
  const maxMemoryBytes = rawMaxMem !== undefined ? rawMaxMem : GB_MAX_MEMORY_BYTES;
  if (
    typeof maxMemoryBytes !== "number" ||
    !Number.isFinite(maxMemoryBytes) ||
    maxMemoryBytes < WASM_PAGE_BYTES
  ) {
    return {
      ok: false,
      code: "invalid_limit",
      reason: `maxMemoryBytes must be a finite number >= ${WASM_PAGE_BYTES}`,
    };
  }
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "WASM input must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length < 8) {
    return { ok: false, code: "truncated_wasm", reason: "WASM binary shorter than 8-byte header" };
  }
  if (
    bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_wasm_magic", reason: "invalid WASM magic or version header" };
  }

  const maxPages = Math.min(WASM_MAX_PAGES, Math.floor(maxMemoryBytes / WASM_PAGE_BYTES));
  let pos = 8;
  let seenMemory = false;
  let minPages = 0;
  let declaredMaxPages = null;

  while (pos < bytes.length) {
    const secId = bytes[pos++];
    if (secId > 12) {
      return { ok: false, code: "malformed_wasm", reason: `invalid WASM section id ${secId}` };
    }
    const sizeRes = readUleb128(bytes, pos, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secSize = sizeRes.value;
    const secStart = sizeRes.next;
    const secEnd = secStart + secSize;
    if (secEnd > bytes.length) {
      return { ok: false, code: "truncated_wasm", reason: `section ${secId} extends past EOF` };
    }

    if (secId === 2) {
      // Import section — core must be strictly import-free.
      const cntRes = readUleb128(bytes, secStart, secEnd);
      if (!cntRes.ok) return cntRes;
      if (cntRes.value > 0) {
        return {
          ok: false,
          code: "forbidden_wasm_import",
          reason: `GB/GBC core WASM must be import-free (found ${cntRes.value} import(s))`,
        };
      }
      return {
        ok: false,
        code: "forbidden_wasm_import",
        reason: "GB/GBC core WASM must not contain an import section",
      };
    }

    if (secId === 8) {
      return {
        ok: false,
        code: "forbidden_wasm_start",
        reason: "GB/GBC core WASM must not contain a start section",
      };
    }

    if (secId === 5) {
      if (seenMemory) {
        return { ok: false, code: "duplicate_wasm_memory", reason: "duplicate memory section" };
      }
      seenMemory = true;
      const cntRes = readUleb128(bytes, secStart, secEnd);
      if (!cntRes.ok) return cntRes;
      if (cntRes.value !== 1) {
        return {
          ok: false,
          code: "invalid_wasm_memory",
          reason: `expected exactly 1 memory entry, got ${cntRes.value}`,
        };
      }
      let p = cntRes.next;
      if (p >= secEnd) {
        return { ok: false, code: "truncated_wasm", reason: "truncated memory limits flags" };
      }
      const flags = bytes[p++];
      if (flags > 0x01) {
        return {
          ok: false,
          code: "forbidden_wasm_memory",
          reason: `invalid or forbidden memory limits flags 0x${flags.toString(16)}`,
        };
      }
      const hasMax = (flags & 0x01) !== 0;
      const minRes = readUleb128(bytes, p, secEnd);
      if (!minRes.ok) return minRes;
      minPages = minRes.value;
      p = minRes.next;
      if (minPages > maxPages) {
        return {
          ok: false,
          code: "wasm_memory_exceeds_cap",
          reason: `WASM initial memory ${minPages} pages exceeds cap ${maxPages} pages`,
        };
      }
      if (!hasMax) {
        return {
          ok: false,
          code: "unbounded_wasm_memory",
          reason: "GB/GBC core WASM must declare bounded maximum memory",
        };
      }
      const maxRes = readUleb128(bytes, p, secEnd);
      if (!maxRes.ok) return maxRes;
      if (maxRes.next !== secEnd) {
        return {
          ok: false,
          code: "malformed_wasm",
          reason: "trailing bytes in WASM memory section",
        };
      }
      declaredMaxPages = maxRes.value;
      if (declaredMaxPages > maxPages || declaredMaxPages < minPages) {
        return {
          ok: false,
          code: "wasm_memory_exceeds_cap",
          reason: `WASM max memory ${declaredMaxPages} pages invalid or exceeds cap ${maxPages}`,
        };
      }
    }

    pos = secEnd;
  }

  if (!seenMemory) {
    return {
      ok: false,
      code: "missing_memory",
      reason: "GB/GBC core WASM must declare a bounded memory section",
    };
  }

  return {
    ok: true,
    sizeBytes: bytes.length,
    minPages,
    maxPages: declaredMaxPages,
    sha256: sha256Hex(bytes),
  };
}

/**
 * Strict .gb / .gbc cartridge header and complement checksum validator.
 */
export function validateGbRom(input, rawOpts) {
  let rawProfileId;
  let rawMaxRom;
  try {
    const opts = rawOpts && typeof rawOpts === "object" ? rawOpts : null;
    rawProfileId = opts ? opts.profileId : undefined; // single read
    rawMaxRom = opts ? opts.maxRomBytes : undefined; // single read
  } catch (err) {
    return {
      ok: false,
      code: "invalid_options",
      reason: `failed reading ROM validator options: ${safeErrorMessage(err)}`,
    };
  }
  const profileId = rawProfileId !== undefined ? rawProfileId : "dmg-homebrew";
  const maxRomBytes = rawMaxRom !== undefined ? rawMaxRom : GB_MAX_ROM_BYTES;
  if (profileId !== "dmg-homebrew" && profileId !== "cgb-homebrew") {
    const label = typeof profileId === "string" ? profileId : typeof profileId;
    return {
      ok: false,
      code: "invalid_profile",
      reason: `unknown GB/GBC profileId '${label}' (expected 'dmg-homebrew' or 'cgb-homebrew')`,
    };
  }
  if (typeof maxRomBytes !== "number" || !Number.isFinite(maxRomBytes) || maxRomBytes < 32768) {
    return {
      ok: false,
      code: "invalid_limit",
      reason: "maxRomBytes must be a finite number >= 32768",
    };
  }
  const bytes = toBytes(input);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "ROM input must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length < 0x150 || bytes.length < 32768) {
    return {
      ok: false,
      code: "truncated_rom",
      reason: `ROM size ${bytes.length} bytes is below minimum 32768 bytes`,
    };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `ROM size ${bytes.length} bytes exceeds limit ${maxRomBytes} bytes`,
    };
  }

  const romSizeCode = bytes[0x0148];
  const declaredRomBytes = ROM_SIZE_BYTES[romSizeCode];
  if (!declaredRomBytes || declaredRomBytes !== bytes.length) {
    return {
      ok: false,
      code: "invalid_rom_size",
      reason: `ROM size code 0x${romSizeCode.toString(16).padStart(2, "0")} does not match actual size ${bytes.length}`,
    };
  }

  const ramSizeCode = bytes[0x0149];
  const sramSizeBytes = RAM_SIZE_BYTES[ramSizeCode];
  if (sramSizeBytes === undefined) {
    return {
      ok: false,
      code: "invalid_ram_size",
      reason: `unsupported or oversized RAM size code 0x${ramSizeCode.toString(16).padStart(2, "0")}`,
    };
  }

  const cartType = bytes[0x0147];
  const mapperInfo = MAPPER_INFO[cartType];
  if (!mapperInfo) {
    return {
      ok: false,
      code: "unsupported_mapper",
      reason: `unsupported cartridge type 0x${cartType.toString(16).padStart(2, "0")}`,
    };
  }

  // Pan Docs header complement checksum over 0x0134..0x014C
  let x = 0;
  for (let i = 0x0134; i <= 0x014c; i++) {
    x = (x - bytes[i] - 1) & 0xff;
  }
  const actualChecksum = bytes[0x014d];
  if (x !== actualChecksum) {
    return {
      ok: false,
      code: "bad_header_checksum",
      reason: `header checksum mismatch: expected 0x${x.toString(16).padStart(2, "0")}, got 0x${actualChecksum.toString(16).padStart(2, "0")}`,
    };
  }

  const cgbFlag = bytes[0x0143];
  if (profileId === "dmg-homebrew" && cgbFlag === 0xc0) {
    return {
      ok: false,
      code: "profile_mismatch",
      reason: "CGB-only ROM (0x0143=0xC0) is rejected by DMG profile 'dmg-homebrew'",
    };
  }

  const titleBytes = [];
  for (let i = 0x0134; i <= 0x0142; i++) {
    const ch = bytes[i];
    if (ch === 0) break;
    if (ch >= 0x20 && ch <= 0x7e) titleBytes.push(ch);
  }
  const title = String.fromCharCode(...titleBytes).trim() || "UNTITLED";

  let cgbMode = "dmg";
  if (profileId === "cgb-homebrew") {
    if (cgbFlag === 0xc0) cgbMode = "cgb-only";
    else if (cgbFlag === 0x80) cgbMode = "cgb-enhanced";
    else cgbMode = "dmg-compat";
  }

  return {
    ok: true,
    profileId,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    title,
    cgbFlag,
    cgbMode,
    cartType,
    mapper: mapperInfo.mapper,
    romSizeBytes: declaredRomBytes,
    sramSizeBytes: mapperInfo.hasRam ? sramSizeBytes : 0,
    hasBattery: mapperInfo.hasBattery,
    headerChecksum: actualChecksum,
  };
}

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

function compileCoreModule(coreWasmBytes, maxMemoryBytes) {
  const isPrecomp = coreWasmBytes instanceof WebAssembly.Module;
  let precheck = null;
  if (!isPrecomp) {
    precheck = validateGbCoreWasm(coreWasmBytes, { maxMemoryBytes });
    if (!precheck.ok) return precheck;
  }
  let mod;
  try {
    mod = isPrecomp ? coreWasmBytes : new WebAssembly.Module(coreWasmBytes);
  } catch (err) {
    return { ok: false, code: "wasm_compile_error", reason: safeErrorMessage(err) };
  }
  const imports = WebAssembly.Module.imports(mod);
  if (imports.length !== 0) {
    return {
      ok: false,
      code: "forbidden_wasm_import",
      reason: `WASM module declares ${imports.length} forbidden import(s)`,
    };
  }
  return { ok: true, module: mod, meta: precheck };
}

function normalizeInputMask(input) {
  if (typeof input === "number" && Number.isFinite(input)) {
    return input & 0xff;
  }
  if (Array.isArray(input)) {
    let mask = 0;
    for (const name of input) {
      if (typeof name === "string") {
        const bit = BUTTON_BITS[name.toLowerCase()];
        if (bit) mask |= bit;
      }
    }
    return mask;
  }
  if (input && typeof input === "object") {
    let mask = 0;
    for (const [key, bit] of Object.entries(BUTTON_BITS)) {
      if (input[key]) mask |= bit;
    }
    return mask;
  }
  return 0;
}

function callCoreU32(fn, ...args) {
  const value = fn(...args);
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new TypeError("WASM core export did not return a finite number");
  }
  return value >>> 0;
}

function makeProfiledAdapter(descriptor, hardwareMode, rawOptions) {
  const options = rawOptions && typeof rawOptions === "object" ? rawOptions : null;
  const pinnedCoreWasmOpt = options
    ? options.coreWasmModule !== undefined
      ? options.coreWasmModule
      : options.coreWasmBytes !== undefined
        ? options.coreWasmBytes
        : options.coreWasm
    : undefined;
  const hasPinnedCore = pinnedCoreWasmOpt !== undefined && pinnedCoreWasmOpt !== null;
  const pinnedCoreWasm = (() => {
    if (!hasPinnedCore) return null;
    if (pinnedCoreWasmOpt instanceof WebAssembly.Module) return pinnedCoreWasmOpt;
    const b = toBytes(pinnedCoreWasmOpt);
    if (!b) return null;
    try {
      return UINT8_SLICE.call(b);
    } catch {
      return null;
    }
  })();
  let cachedModule = null;

  let instance = null;
  let exports = null;
  let loaded = false;
  let paused = false;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadedTitle = null;
  let loadedSramLen = 0;
  let loadedMapper = null;
  let loadedCgbMode = null;

  let inputMask = 0;
  let frameCount = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let renderMs = 0;
  let budgetMisses = 0;
  let fuelUsed = 0;
  let frameDirty = false;
  let lastErrorCode = null;

  function ensureCoreModule(overrideBytes) {
    const hasOverride = overrideBytes !== undefined && overrideBytes !== null;
    let src;
    if (hasOverride) {
      if (overrideBytes instanceof WebAssembly.Module) {
        src = overrideBytes;
      } else {
        const raw = toBytes(overrideBytes);
        if (!raw) {
          return { ok: false, code: "invalid_input", reason: "coreWasm must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
        }
        try {
          src = UINT8_SLICE.call(raw);
        } catch {
          return { ok: false, code: "invalid_input", reason: "coreWasm bytes could not be copied" };
        }
      }
    } else if (hasPinnedCore) {
      if (!pinnedCoreWasm) {
        return { ok: false, code: "invalid_input", reason: "coreWasm must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
      }
      src = pinnedCoreWasm;
    } else {
      return { ok: false, code: "missing_core_wasm", reason: "gb_core.wasm bytes were not provided" };
    }
    if (!hasOverride && cachedModule) {
      return { ok: true, module: cachedModule };
    }
    const res = compileCoreModule(src, descriptor.limits.maxMemoryBytes);
    if (!res.ok) return res;
    if (!hasOverride) cachedModule = res.module;
    return res;
  }

  function memView() {
    return new Uint8Array(exports.memory.buffer);
  }

  return Object.freeze({
    describe() {
      return descriptor;
    },
    getCanonicalBoardId(cartSlug) {
      return formatCanonicalBoardId(descriptor.systemId, cartSlug);
    },
    getReplayMetadata() {
      return createReplayMetadata(descriptor);
    },

    validate(bytes) {
      return validateGbRom(bytes, {
        profileId: descriptor.profileId,
        maxRomBytes: descriptor.limits.maxRomBytes,
      });
    },

    load(bytes, rawOpts) {
      const t0 = nowMs();
      const rawRom = toBytes(bytes);
      if (!rawRom) {
        lastErrorCode = "invalid_input";
        return { ok: false, code: "invalid_input", reason: "ROM input must be Uint8Array or ArrayBuffer" };
      }
      if (rawRom.length > descriptor.limits.maxRomBytes) {
        lastErrorCode = "rom_too_large";
        return {
          ok: false,
          code: "rom_too_large",
          reason: `ROM size ${rawRom.length} bytes exceeds limit ${descriptor.limits.maxRomBytes} bytes`,
        };
      }
      let romBytes;
      try {
        romBytes = UINT8_SLICE.call(rawRom);
      } catch {
        lastErrorCode = "invalid_input";
        return { ok: false, code: "invalid_input", reason: "ROM bytes could not be copied" };
      }
      const val = validateGbRom(romBytes, {
        profileId: descriptor.profileId,
        maxRomBytes: descriptor.limits.maxRomBytes,
      });
      if (!val.ok) {
        lastErrorCode = val.code;
        return val;
      }

      let rawCoreWasm;
      let rawCartId;
      try {
        const opts = rawOpts && typeof rawOpts === "object" ? rawOpts : null;
        rawCoreWasm = opts
          ? opts.coreWasmModule !== undefined
            ? opts.coreWasmModule
            : opts.coreWasmBytes !== undefined
              ? opts.coreWasmBytes
              : opts.coreWasm
          : undefined;
        rawCartId = opts ? opts.cartId : undefined; // single read
      } catch (err) {
        lastErrorCode = "invalid_options";
        return {
          ok: false,
          code: "invalid_options",
          reason: `failed reading load options: ${safeErrorMessage(err)}`,
        };
      }

      const modRes = ensureCoreModule(rawCoreWasm);
      if (!modRes.ok) {
        lastErrorCode = modRes.code;
        return modRes;
      }

      let nextInstance;
      try {
        nextInstance = new WebAssembly.Instance(modRes.module, {});
      } catch (err) {
        lastErrorCode = "wasm_instantiate_error";
        return { ok: false, code: "wasm_instantiate_error", reason: safeErrorMessage(err) };
      }

      const ex = nextInstance.exports;
      if (!(ex.memory instanceof WebAssembly.Memory)) {
        lastErrorCode = "invalid_core_exports";
        return { ok: false, code: "invalid_core_exports", reason: "gb_core.wasm missing exported linear memory" };
      }
      for (const name of REQUIRED_CORE_EXPORTS) {
        if (typeof ex[name] !== "function") {
          lastErrorCode = "invalid_core_exports";
          return { ok: false, code: "invalid_core_exports", reason: `gb_core.wasm missing required export '${name}'` };
        }
      }
      let abiVersion;
      try {
        abiVersion = callCoreU32(ex.plaza_abi_version);
      } catch (err) {
        lastErrorCode = "invalid_abi_version";
        return { ok: false, code: "invalid_abi_version", reason: `plaza_abi_version trapped: ${safeErrorMessage(err)}` };
      }
      if (abiVersion !== 1) {
        lastErrorCode = "invalid_abi_version";
        return { ok: false, code: "invalid_abi_version", reason: `expected Plaza ABI v1, got ${abiVersion}` };
      }

      let sramLen;
      try {
        const romPtr = callCoreU32(ex.gb_get_rom_ptr);
        const romCap = callCoreU32(ex.gb_get_rom_cap);
        if (romBytes.length > romCap) {
          lastErrorCode = "rom_too_large";
          return { ok: false, code: "rom_too_large", reason: `ROM exceeds core capacity ${romCap}` };
        }
        if (!checkMemBounds(ex.memory, romPtr, romBytes.length)) {
          lastErrorCode = "memory_out_of_bounds";
          return { ok: false, code: "memory_out_of_bounds", reason: "ROM buffer out of WASM linear memory bounds" };
        }
        new Uint8Array(ex.memory.buffer).set(romBytes, romPtr);
        const rc = callCoreU32(ex.gb_load_rom, romBytes.length, hardwareMode);
        if (rc !== 0) {
          const code = ERROR_CODE_NAMES[rc] || "load_failed";
          lastErrorCode = code;
          return { ok: false, code, reason: `gb_load_rom failed with code ${rc} (${code})` };
        }

        const fbPtr = callCoreU32(ex.gb_get_fb_ptr);
        const fbLen = callCoreU32(ex.gb_get_fb_len);
        const sramPtr = callCoreU32(ex.gb_get_sram_ptr);
        sramLen = callCoreU32(ex.gb_get_sram_len);
        const statePtr = callCoreU32(ex.gb_get_state_ptr);
        const stateLen = callCoreU32(ex.gb_get_state_len);
        if (
          fbLen !== GB_FB_BYTES ||
          !checkMemBounds(ex.memory, fbPtr, fbLen) ||
          !checkMemBounds(ex.memory, sramPtr, sramLen) ||
          !checkMemBounds(ex.memory, statePtr, stateLen)
        ) {
          lastErrorCode = "memory_out_of_bounds";
          return { ok: false, code: "memory_out_of_bounds", reason: "core exported buffers exceed WASM linear memory bounds" };
        }
      } catch (err) {
        lastErrorCode = "wasm_runtime_error";
        return { ok: false, code: "wasm_runtime_error", reason: safeErrorMessage(err) };
      }

      const defaultCartId = `${descriptor.systemId}/cart-${val.digest.slice(0, 12)}`;
      const trimmedCartId = typeof rawCartId === "string" ? rawCartId.trim() : "";
      const nextCartId = trimmedCartId.length > 0 ? trimmedCartId : defaultCartId;

      // All validation passed — commit live state atomically.
      instance = nextInstance;
      exports = ex;
      loaded = true;
      paused = false;
      loadedSha256 = val.digest;
      loadedCartId = nextCartId;
      loadedTitle = val.title;
      loadedSramLen = sramLen;
      loadedMapper = val.mapper;
      loadedCgbMode = val.cgbMode;
      inputMask = 0;
      frameCount = 0;
      fuelUsed = 0;
      frameDirty = true;
      budgetMisses = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      renderMs = 0;
      loadMs = Math.max(0, nowMs() - t0);
      lastErrorCode = null;

      return {
        ok: true,
        digest: val.digest,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        title: val.title,
        mapper: val.mapper,
        cgbMode: val.cgbMode,
        sramSizeBytes: loadedSramLen,
      };
    },

    runFrame() {
      if (!loaded || !exports) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", frameCount, frameDirty: false, cycles: 0 };
      }
      if (paused) {
        return { ok: true, paused: true, frameCount, frameDirty: false, fuelUsed: 0, cycles: 0 };
      }
      const t0 = nowMs();
      const completed = exports.gb_run_frame(descriptor.limits.maxFuelPerFrame) >>> 0;
      const t1 = nowMs();

      guestMs = Math.max(0, t1 - t0);
      frameMs = guestMs;
      abiMs = 0;
      renderMs = 0;
      fuelUsed = exports.gb_get_fuel_used() >>> 0;
      frameCount = exports.gb_get_frame_count() >>> 0;
      frameDirty = (exports.gb_get_frame_dirty() >>> 0) !== 0;

      if (completed === 0 || frameMs > GB_BUDGET_MS) {
        budgetMisses += 1;
      }

      if (completed === 0) {
        const errCode = exports.gb_get_last_error() >>> 0;
        lastErrorCode = ERROR_CODE_NAMES[errCode] || "fuel_exhausted";
        return {
          ok: true,
          completed: false,
          error: lastErrorCode,
          frameCount,
          fuelUsed,
          cycles: fuelUsed,
          frameDirty,
          halted: (exports.gb_get_halted() >>> 0) !== 0,
        };
      }

      lastErrorCode = null;
      return {
        ok: true,
        completed: true,
        frameCount,
        fuelUsed,
        cycles: fuelUsed,
        frameDirty,
        halted: (exports.gb_get_halted() >>> 0) !== 0,
      };
    },

    stepFrame() {
      if (!loaded || !exports) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", frameCount, frameDirty: false, cycles: 0 };
      }
      const stepBudget = Math.max(descriptor.limits.maxFuelPerFrame, GBC_MAX_FUEL_PER_FRAME);
      const t0 = nowMs();
      const completed = exports.gb_run_frame(stepBudget) >>> 0;
      const t1 = nowMs();

      guestMs = Math.max(0, t1 - t0);
      frameMs = guestMs;
      abiMs = 0;
      renderMs = 0;
      fuelUsed = exports.gb_get_fuel_used() >>> 0;
      frameCount = exports.gb_get_frame_count() >>> 0;
      frameDirty = (exports.gb_get_frame_dirty() >>> 0) !== 0;

      if (completed === 0) {
        const errCode = exports.gb_get_last_error() >>> 0;
        lastErrorCode = ERROR_CODE_NAMES[errCode] || "fuel_exhausted";
        return {
          ok: true,
          completed: false,
          paused,
          error: lastErrorCode,
          frameCount,
          fuelUsed,
          cycles: fuelUsed,
          frameDirty,
          halted: (exports.gb_get_halted() >>> 0) !== 0,
        };
      }

      lastErrorCode = null;
      return {
        ok: true,
        completed: true,
        paused,
        frameCount,
        fuelUsed,
        cycles: fuelUsed,
        frameDirty,
        halted: (exports.gb_get_halted() >>> 0) !== 0,
      };
    },

    step() {
      if (!loaded || !exports) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", cycles: 0, pc: 0, halted: false };
      }
      const t0 = nowMs();
      const cycles = exports.gb_step_instruction() >>> 0;
      guestMs = Math.max(0, nowMs() - t0);
      fuelUsed = cycles;
      frameCount = exports.gb_get_frame_count() >>> 0;
      frameDirty = (exports.gb_get_frame_dirty() >>> 0) !== 0;
      return {
        ok: true,
        cycles,
        pc: exports.gb_get_pc() >>> 0,
        totalCycles: exports.gb_get_cycles() >>> 0,
        halted: (exports.gb_get_halted() >>> 0) !== 0,
        frameCount,
      };
    },

    tickTimer(_ms) {
      // SM83 DIV/TIMA timers are cycle-locked inside gb_core.wasm (no host clock leak).
      return { ok: true, timers: 0 };
    },

    setInput(input) {
      inputMask = normalizeInputMask(input);
      if (loaded && exports) {
        exports.gb_set_input(inputMask);
      }
      return { ok: true, inputMask };
    },

    keyDown(code) {
      const bit = typeof code === "string" ? KEY_TO_BIT[code] : undefined;
      if (bit) {
        inputMask |= bit;
        if (loaded && exports) exports.gb_set_input(inputMask);
        return { ok: true, inputMask };
      }
      return { ok: false, code: "unmapped_key", inputMask };
    },

    keyUp(code) {
      const bit = typeof code === "string" ? KEY_TO_BIT[code] : undefined;
      if (bit) {
        inputMask &= ~bit;
        if (loaded && exports) exports.gb_set_input(inputMask);
        return { ok: true, inputMask };
      }
      return { ok: false, code: "unmapped_key", inputMask };
    },

    sendText(_text) {
      return {
        ok: false,
        code: "unsupported_input",
        reason: "GB/GBC accepts 8-button gamepad input only",
      };
    },

    getFrame() {
      if (!loaded || !exports) {
        return {
          width: GB_WIDTH,
          height: GB_HEIGHT,
          rgba: new Uint8Array(GB_FB_BYTES),
          dirty: false,
        };
      }
      const t0 = nowMs();
      const ptr = exports.gb_get_fb_ptr() >>> 0;
      const len = exports.gb_get_fb_len() >>> 0;
      if (len !== GB_FB_BYTES || !checkMemBounds(exports.memory, ptr, len)) {
        lastErrorCode = "memory_out_of_bounds";
        return {
          width: GB_WIDTH,
          height: GB_HEIGHT,
          rgba: new Uint8Array(GB_FB_BYTES),
          dirty: false,
        };
      }
      const rgba = new Uint8Array(len);
      rgba.set(memView().subarray(ptr, ptr + len));
      renderMs = Math.max(0, nowMs() - t0);
      return {
        width: GB_WIDTH,
        height: GB_HEIGHT,
        rgba,
        dirty: frameDirty,
      };
    },

    pause() {
      paused = true;
      return { ok: true, paused: true };
    },

    resume() {
      paused = false;
      return { ok: true, paused: false };
    },

    resetSameRom() {
      if (!loaded || !exports) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", reason: "no ROM loaded" };
      }
      const rc = exports.gb_reset(hardwareMode) >>> 0;
      if (rc !== 0) {
        const code = ERROR_CODE_NAMES[rc] || "reset_failed";
        lastErrorCode = code;
        return { ok: false, code, reason: `gb_reset failed with code ${rc}` };
      }
      inputMask = 0;
      paused = false;
      frameCount = 0;
      fuelUsed = 0;
      frameDirty = true;
      lastErrorCode = null;
      return { ok: true, profileId: descriptor.profileId, digest: loadedSha256 };
    },

    eject() {
      instance = null;
      exports = null;
      loaded = false;
      paused = false;
      loadedSha256 = null;
      loadedCartId = null;
      loadedTitle = null;
      loadedSramLen = 0;
      loadedMapper = null;
      loadedCgbMode = null;
      inputMask = 0;
      frameCount = 0;
      fuelUsed = 0;
      frameDirty = false;
      lastErrorCode = null;
      return { ok: true };
    },

    snapshot() {
      if (!loaded || !exports || !loadedSha256) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      const stateLen = exports.gb_save_state() >>> 0;
      if (stateLen === 0) {
        lastErrorCode = "snapshot_failed";
        return { ok: false, code: "snapshot_failed", reason: "gb_save_state returned 0" };
      }
      const statePtr = exports.gb_get_state_ptr() >>> 0;
      const sramPtr = exports.gb_get_sram_ptr() >>> 0;
      const sramLen = exports.gb_get_sram_len() >>> 0;
      if (
        !checkMemBounds(exports.memory, statePtr, stateLen) ||
        (sramLen > 0 && !checkMemBounds(exports.memory, sramPtr, sramLen))
      ) {
        lastErrorCode = "memory_out_of_bounds";
        return { ok: false, code: "memory_out_of_bounds", reason: "state or SRAM buffer out of WASM linear memory bounds" };
      }
      const mem = memView();
      const stateBytes = mem.slice(statePtr, statePtr + stateLen);
      const sramBytes = sramLen > 0 ? mem.slice(sramPtr, sramPtr + sramLen) : new Uint8Array(0);

      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          mode: hardwareMode,
          stateBase64: bytesToBase64(stateBytes),
          sramBase64: bytesToBase64(sramBytes),
          sramLen,
          inputMask,
          frameCount,
          paused,
        },
      });
      return { ok: true, envelope };
    },

    restore(envelope) {
      if (!loaded || !exports || !loadedSha256) {
        lastErrorCode = "not_loaded";
        return { ok: false, code: "not_loaded", reason: "load matching cartridge before restoring" };
      }

      let check;
      try {
        const rawEnvelope =
          envelope !== null &&
          typeof envelope === "object" &&
          !Array.isArray(envelope) &&
          envelope.ok === true &&
          envelope.envelope !== null &&
          typeof envelope.envelope === "object" &&
          !Object.prototype.hasOwnProperty.call(envelope, "schema") &&
          Object.keys(envelope).length === 2
            ? envelope.envelope
            : envelope;
        const sanitized = sanitizeUntrustedEnvelope(rawEnvelope);
        if (!sanitized.ok) {
          lastErrorCode = sanitized.code;
          return sanitized;
        }
        check = validateSaveEnvelope(sanitized.value, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: loadedSha256,
        });
      } catch (err) {
        lastErrorCode = "invalid_envelope";
        return {
          ok: false,
          code: "invalid_envelope",
          reason: `untrusted save envelope threw during validation: ${safeErrorMessage(err)}`,
        };
      }
      if (!check || !check.ok) {
        const code = check?.code || "invalid_envelope";
        lastErrorCode = code;
        return check || { ok: false, code, reason: "save envelope validation failed" };
      }

      const env = check.value;
      if (!isPlainObject(env)) {
        lastErrorCode = "invalid_envelope";
        return { ok: false, code: "invalid_envelope", reason: "validated envelope must be a plain object" };
      }
      if (!Object.hasOwn(env, "systemId") || env.systemId !== descriptor.systemId) {
        lastErrorCode = "system_mismatch";
        return { ok: false, code: "system_mismatch", reason: "validated envelope systemId mismatch" };
      }
      if (!Object.hasOwn(env, "profileId") || env.profileId !== descriptor.profileId) {
        lastErrorCode = "profile_mismatch";
        return { ok: false, code: "profile_mismatch", reason: "validated envelope profileId mismatch" };
      }
      if (!Object.hasOwn(env, "sha256") || env.sha256 !== loadedSha256) {
        lastErrorCode = "digest_mismatch";
        return { ok: false, code: "digest_mismatch", reason: "validated envelope sha256 mismatch" };
      }
      const stateVersion = Object.hasOwn(env, "stateVersion") ? env.stateVersion : -1;
      if (stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return {
          ok: false,
          code: "future_state_version",
          reason: `save stateVersion ${stateVersion} is newer than supported 1; preserved unmodified`,
        };
      }
      if (stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported GB/GBC save stateVersion ${stateVersion}`,
        };
      }

      const p = Object.hasOwn(env, "payload") ? env.payload : null;
      if (!isPlainObject(p)) {
        lastErrorCode = "bad_state";
        return {
          ok: false,
          code: "bad_state",
          reason: "snapshot payload must be a plain object",
        };
      }
      const modeVal = Object.hasOwn(p, "mode") ? p.mode : undefined;
      if (modeVal !== hardwareMode) {
        lastErrorCode = "state_mode_mismatch";
        return {
          ok: false,
          code: "state_mode_mismatch",
          reason: "snapshot hardware mode does not match active profile",
        };
      }

      const expectedLen = exports.gb_get_state_len() >>> 0;
      const stateBase64 = Object.hasOwn(p, "stateBase64") ? p.stateBase64 : undefined;
      const decoded = decodeStrictBase64(stateBase64, expectedLen);
      if (!decoded || decoded.length !== expectedLen) {
        lastErrorCode = "bad_state";
        return { ok: false, code: "bad_state", reason: "snapshot stateBase64 invalid or length mismatch" };
      }
      if (decoded.length <= STATE_OFF_JOYPAD) {
        lastErrorCode = "bad_state";
        return { ok: false, code: "bad_state", reason: "snapshot state buffer too short" };
      }
      const stateJoypad = decoded[STATE_OFF_JOYPAD] & 0xff;
      const payloadInputMask = Object.hasOwn(p, "inputMask") ? p.inputMask : undefined;
      if (payloadInputMask !== undefined) {
        if (
          typeof payloadInputMask !== "number" ||
          !Number.isInteger(payloadInputMask) ||
          payloadInputMask < 0 ||
          payloadInputMask > 0xff ||
          payloadInputMask !== stateJoypad
        ) {
          lastErrorCode = "bad_state";
          return {
            ok: false,
            code: "bad_state",
            reason: "snapshot inputMask invalid or mismatches embedded joypad state",
          };
        }
      }

      const coreSramLen = exports.gb_get_sram_len() >>> 0;
      const payloadSramLen = Object.hasOwn(p, "sramLen") ? p.sramLen : undefined;
      if (payloadSramLen !== undefined && payloadSramLen !== coreSramLen) {
        lastErrorCode = "bad_state";
        return { ok: false, code: "bad_state", reason: "snapshot sramLen does not match cartridge SRAM size" };
      }
      const payloadSramBase64 = Object.hasOwn(p, "sramBase64") ? p.sramBase64 : undefined;
      if (payloadSramBase64 !== undefined) {
        const sramDecoded = decodeStrictBase64(payloadSramBase64, coreSramLen);
        if (!sramDecoded || sramDecoded.length !== coreSramLen) {
          lastErrorCode = "bad_state";
          return { ok: false, code: "bad_state", reason: "snapshot sramBase64 invalid or length mismatch" };
        }
        if (STATE_OFF_SRAM + coreSramLen > decoded.length) {
          lastErrorCode = "bad_state";
          return { ok: false, code: "bad_state", reason: "snapshot state buffer too short for SRAM" };
        }
        for (let i = 0; i < coreSramLen; i++) {
          if (sramDecoded[i] !== decoded[STATE_OFF_SRAM + i]) {
            lastErrorCode = "bad_state";
            return { ok: false, code: "bad_state", reason: "snapshot sramBase64 does not match embedded state SRAM" };
          }
        }
      }

      // Preserve existing state_buf bytes in case gb_load_state rejects CRC/header.
      const statePtr = exports.gb_get_state_ptr() >>> 0;
      if (!checkMemBounds(exports.memory, statePtr, expectedLen)) {
        lastErrorCode = "memory_out_of_bounds";
        return { ok: false, code: "memory_out_of_bounds", reason: "state buffer out of WASM linear memory bounds" };
      }
      const mem = memView();
      const backup = mem.slice(statePtr, statePtr + expectedLen);
      mem.set(decoded, statePtr);
      const rc = exports.gb_load_state(decoded.length, hardwareMode) >>> 0;
      if (rc !== 0) {
        if (checkMemBounds(exports.memory, statePtr, expectedLen)) {
          memView().set(backup, statePtr);
        }
        const code = ERROR_CODE_NAMES[rc] || "bad_state";
        lastErrorCode = code;
        return { ok: false, code, reason: `gb_load_state failed with code ${rc} (${code})` };
      }

      inputMask = stateJoypad;
      frameCount = exports.gb_get_frame_count() >>> 0;
      paused = Object.hasOwn(p, "paused") ? Boolean(p.paused) : false;
      frameDirty = (exports.gb_get_frame_dirty() >>> 0) !== 0;
      lastErrorCode = null;
      return { ok: true, frameCount, profileId: descriptor.profileId };
    },

    getDiagnostics() {
      return {
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loadedSha256 ? loadedSha256.slice(0, 16) : null,
        executionTier: "browser-wasm-sync",
        frameCount,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs,
        budgetMs: GB_BUDGET_MS,
        budgetMisses,
        fuelUsed,
        memBytes: exports ? exports.memory.buffer.byteLength : 0,
        cycles: exports ? exports.gb_get_cycles() >>> 0 : 0,
        pc: exports ? exports.gb_get_pc() >>> 0 : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: exports ? (exports.gb_get_halted() >>> 0) !== 0 : false,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      };
    },

    getDebugState() {
      if (!loaded || !exports) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: GB_FB_BYTES,
          regions: [],
        };
      }
      try {
        const pc = exports.gb_get_pc() >>> 0;
        const sp = typeof exports.gb_get_sp === "function" ? exports.gb_get_sp() >>> 0 : 0;
        const af = typeof exports.gb_get_af === "function" ? exports.gb_get_af() >>> 0 : 0;
        const bc = typeof exports.gb_get_bc === "function" ? exports.gb_get_bc() >>> 0 : 0;
        const de = typeof exports.gb_get_de === "function" ? exports.gb_get_de() >>> 0 : 0;
        const hl = typeof exports.gb_get_hl === "function" ? exports.gb_get_hl() >>> 0 : 0;
        const ly = typeof exports.gb_get_ly === "function" ? exports.gb_get_ly() >>> 0 : 0;
        const f = af & 0xff;
        const modeVal = exports.gb_get_mode() >>> 0;
        const mapperVal =
          loadedMapper !== null && loadedMapper !== undefined
            ? loadedMapper
            : typeof exports.gb_get_mapper === "function"
              ? exports.gb_get_mapper() >>> 0
              : 0;
        const hasBusReader = typeof exports.gb_read_byte === "function";
        const linearSize =
          exports.memory && exports.memory.buffer && !exports.memory.buffer.detached
            ? exports.memory.buffer.byteLength
            : 0;
        const memorySize = hasBusReader ? 0x10000 : linearSize;
        const regions = hasBusReader
          ? [
              { name: "ROM0", offset: 0x0000, size: 0x4000 },
              { name: "ROMX", offset: 0x4000, size: 0x4000 },
              { name: "VRAM", offset: 0x8000, size: 0x2000 },
              { name: "SRAM", offset: 0xa000, size: 0x2000 },
              { name: "WRAM", offset: 0xc000, size: 0x2000 },
              { name: "OAM", offset: 0xfe00, size: 0x00a0 },
              { name: "IO", offset: 0xff00, size: 0x0080 },
              { name: "HRAM", offset: 0xff80, size: 0x007f },
            ]
          : [
              { name: "rom", offset: exports.gb_get_rom_ptr() >>> 0, size: exports.gb_get_rom_cap() >>> 0 },
              { name: "sram", offset: exports.gb_get_sram_ptr() >>> 0, size: exports.gb_get_sram_len() >>> 0 },
              { name: "framebuffer", offset: exports.gb_get_fb_ptr() >>> 0, size: exports.gb_get_fb_len() >>> 0 },
              { name: "state_buf", offset: exports.gb_get_state_ptr() >>> 0, size: exports.gb_get_state_len() >>> 0 },
            ];
        return {
          pc,
          sp,
          registers: {
            AF: af,
            BC: bc,
            DE: de,
            HL: hl,
            SP: sp,
            LY: ly,
            mode: modeVal === MODE_CGB ? "CGB" : "DMG",
            mapper: mapperVal,
          },
          flags: {
            Z: (f >> 7) & 1,
            N: (f >> 6) & 1,
            H: (f >> 5) & 1,
            C: (f >> 4) & 1,
            halted: (exports.gb_get_halted() >>> 0) !== 0,
            paused,
          },
          cycleCount: exports.gb_get_cycles() >>> 0,
          frameCount,
          memorySize,
          vramSize: GB_FB_BYTES,
          regions,
        };
      } catch {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: { halted: true },
          cycleCount: 0,
          frameCount,
          memorySize: 0,
          vramSize: GB_FB_BYTES,
          regions: [],
        };
      }
    },

    readMemory(offset, length) {
      if (!loaded || !exports) return new Uint8Array(0);
      if (!Number.isFinite(offset) || !Number.isFinite(length)) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0) return new Uint8Array(0);
      if (typeof exports.gb_read_byte === "function") {
        const totalSize = 0x10000;
        if (start >= totalSize) return new Uint8Array(0);
        const end = Math.min(totalSize, start + len);
        const out = new Uint8Array(end - start);
        try {
          for (let i = 0; i < out.length; i++) {
            out[i] = exports.gb_read_byte(start + i) & 0xff;
          }
          return out;
        } catch {
          return new Uint8Array(0);
        }
      }
      if (!exports.memory || !exports.memory.buffer || exports.memory.buffer.detached) {
        return new Uint8Array(0);
      }
      const totalSize = exports.memory.buffer.byteLength;
      if (start >= totalSize) return new Uint8Array(0);
      const end = Math.min(totalSize, start + len);
      try {
        return new Uint8Array(exports.memory.buffer).slice(start, end);
      } catch {
        return new Uint8Array(0);
      }
    },

    writeMemory(offset, byte) {
      if (
        !loaded ||
        !exports ||
        !exports.memory ||
        !exports.memory.buffer ||
        exports.memory.buffer.detached
      ) {
        return false;
      }
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= 0x10000) return false;
      if (
        typeof exports.gb_save_state !== "function" ||
        typeof exports.gb_load_state !== "function" ||
        typeof exports.gb_get_state_ptr !== "function"
      ) {
        return false;
      }
      try {
        const stateLen = exports.gb_save_state() >>> 0;
        const crcOff = stateLen - 4;
        if (stateLen !== 174707 || crcOff <= 0) return false;
        const statePtr = exports.gb_get_state_ptr() >>> 0;
        if (!checkMemBounds(exports.memory, statePtr, stateLen)) return false;
        const buf = new Uint8Array(exports.memory.buffer, statePtr, stateLen);
        const expectedMode = buf[5];
        const cgbActive = buf[6] !== 0;
        const sramLen =
          (buf[12] | (buf[13] << 8) | (buf[14] << 16) | (buf[15] << 24)) >>> 0;
        const vramBank = buf[16 + 20] & 1;
        const wramBank = buf[16 + 21];

        let stateOff = -1;
        if (offset >= 0x8000 && offset <= 0x9fff) {
          stateOff = 80 + (cgbActive ? vramBank * 0x2000 : 0) + (offset - 0x8000);
        } else if (offset >= 0xa000 && offset <= 0xbfff) {
          const ramEnabled = (buf[16 + 12] & 32) !== 0;
          const rel = offset - 0xa000;
          if (!ramEnabled || rel >= sramLen) return false;
          stateOff = 49232 + rel;
        } else if (offset >= 0xc000 && offset <= 0xcfff) {
          stateOff = 16464 + (offset - 0xc000);
        } else if (offset >= 0xd000 && offset <= 0xdfff) {
          const bank = cgbActive ? wramBank : 1;
          stateOff = 16464 + bank * 0x1000 + (offset - 0xd000);
        } else if (offset >= 0xe000 && offset <= 0xefff) {
          stateOff = 16464 + (offset - 0xe000);
        } else if (offset >= 0xf000 && offset <= 0xfdff) {
          const bank = cgbActive ? wramBank : 1;
          stateOff = 16464 + bank * 0x1000 + (offset - 0xf000);
        } else if (offset >= 0xfe00 && offset <= 0xfe9f) {
          stateOff = 82000 + (offset - 0xfe00);
        } else if (offset >= 0xff80 && offset <= 0xfffe) {
          stateOff = 82288 + (offset - 0xff80);
        } else if (offset === 0xffff) {
          stateOff = 16 + 13;
        } else {
          return false;
        }

        if (stateOff < 0 || stateOff >= crcOff) return false;
        buf[stateOff] = byte & 0xff;
        let h = 2166136261 >>> 0;
        for (let i = 0; i < crcOff; i++) {
          h = Math.imul((h ^ buf[i]) >>> 0, 16777619) >>> 0;
        }
        buf[crcOff] = h & 0xff;
        buf[crcOff + 1] = (h >>> 8) & 0xff;
        buf[crcOff + 2] = (h >>> 16) & 0xff;
        buf[crcOff + 3] = (h >>> 24) & 0xff;
        const rc = exports.gb_load_state(stateLen, expectedMode) >>> 0;
        return rc === 0;
      } catch {
        return false;
      }
    },

    getVramSnapshot() {
      if (!loaded || !exports || !exports.memory || !exports.memory.buffer || exports.memory.buffer.detached) {
        return { width: GB_WIDTH, height: GB_HEIGHT, pixels: new Uint8Array(0) };
      }
      try {
        const ptr = exports.gb_get_fb_ptr() >>> 0;
        const len = exports.gb_get_fb_len() >>> 0;
        if (len !== GB_FB_BYTES || !checkMemBounds(exports.memory, ptr, len)) {
          return { width: GB_WIDTH, height: GB_HEIGHT, pixels: new Uint8Array(0) };
        }
        return {
          width: GB_WIDTH,
          height: GB_HEIGHT,
          pixels: new Uint8Array(exports.memory.buffer).slice(ptr, ptr + len),
        };
      } catch {
        return { width: GB_WIDTH, height: GB_HEIGHT, pixels: new Uint8Array(0) };
      }
    },

    getAudioPcm() {
      if (!loaded || !exports || !exports.memory || !exports.memory.buffer || exports.memory.buffer.detached) {
        return null;
      }
      if (
        typeof exports.gb_get_audio_len !== "function" ||
        typeof exports.gb_get_audio_ptr !== "function" ||
        typeof exports.gb_get_audio_sample_rate !== "function"
      ) {
        return null;
      }
      const len = exports.gb_get_audio_len() >>> 0;
      if (len === 0) return null;
      const ptr = exports.gb_get_audio_ptr() >>> 0;
      const sampleRate = exports.gb_get_audio_sample_rate() >>> 0;
      const byteLen = len * 4;
      const memBuf = exports.memory.buffer;
      if (!checkMemBounds(exports.memory, ptr, byteLen) || (ptr & 1) !== 0) return null;
      return {
        sampleRate,
        channels: 2,
        samples: new Int16Array(memBuf, ptr, len * 2).slice(),
      };
    },
  });
}

export function createGbAdapter(rawOptions) {
  return makeProfiledAdapter(GB_SYSTEM_DESCRIPTOR, MODE_DMG, rawOptions);
}

export function createGbcAdapter(rawOptions) {
  return makeProfiledAdapter(GBC_SYSTEM_DESCRIPTOR, MODE_CGB, rawOptions);
}

export function createAdapter(rawOptions) {
  if (rawOptions === undefined || rawOptions === null || typeof rawOptions !== "object") {
    return createGbAdapter(null);
  }
  if (Array.isArray(rawOptions)) {
    return createGbAdapter(null);
  }
  const isDirectDescriptor =
    !("descriptor" in rawOptions) &&
    !("systemDescriptor" in rawOptions) &&
    !("coreWasm" in rawOptions) &&
    !("coreWasmBytes" in rawOptions) &&
    !("coreWasmModule" in rawOptions) &&
    ("limits" in rawOptions ||
      "capabilities" in rawOptions ||
      "license" in rawOptions ||
      "cabinetRoute" in rawOptions ||
      "displayName" in rawOptions);
  if (isDirectDescriptor) {
    const checked = assertDescriptorForSystem(rawOptions, ["gb", "gbc"], "GB/GBC");
    return checked.systemId === "gbc" ? createGbcAdapter(null) : createGbAdapter(null);
  }

  const rawSysId = rawOptions.systemId; // single read
  const rawSysDesc = rawOptions.systemDescriptor; // single read
  const rawDesc = rawOptions.descriptor; // single read

  if (rawSysId !== undefined && rawSysId !== "gb" && rawSysId !== "gbc") {
    const label = typeof rawSysId === "string" ? rawSysId : typeof rawSysId;
    throw new Error(`Unsupported GB/GBC systemId: ${label}`);
  }
  let descSysId;
  const chosenDesc = rawSysDesc !== undefined ? rawSysDesc : rawDesc;
  if (rawSysDesc !== undefined && rawDesc !== undefined) {
    assertDescriptorForSystem(rawDesc, ["gb", "gbc"], "GB/GBC");
  }
  if (chosenDesc !== undefined) {
    const checked = assertDescriptorForSystem(chosenDesc, ["gb", "gbc"], "GB/GBC");
    descSysId = checked.systemId;
  }
  if (rawSysId !== undefined && descSysId !== undefined && rawSysId !== descSysId) {
    throw new Error(`Unsupported GB/GBC systemId: ${rawSysId}`);
  }
  const sysId = rawSysId !== undefined ? rawSysId : descSysId !== undefined ? descSysId : "gb";
  if (sysId === "gbc") return createGbcAdapter(rawOptions);
  return createGbAdapter(rawOptions);
}
