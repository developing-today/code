// Clean-room bounded Vircon32 virtual console adapter (Contract #3, Epic #31813, #31703).
//
// Implements:
// - Strict V32-CART binary header & section validator (parseV32Rom)
// - Bounded 32-bit word-addressed CPU (16 GPRs, IP/SP/BP, 1 MiB RAM, 64 KiB memory card)
// - Mediated GPU rendering to 640x360 RGBA framebuffer (clear, pixel, fillRect, line, texture blit)
// - Mediated Gamepad, Memory Card (isolated per ROM sha256), and muted SPU metadata ring
// - True single-instruction stepping (stepMode: "instruction", instructionStep: true)
// - Zero ambient FS/network/DOM/eval/wall-clock dependencies.
//
// Note: Upstream vircon32/ComputerSoftware (9b3f003acfa1) & ConsoleSoftware (a1bb910e74b5)
// are dual-licensed BSD-3-Clause code / CC-BY-4.0 assets. This is an independent
// clean-room subset runtime using zero proprietary BIOS or third-party assets.
// Binary-compatibility caveat: this 128-byte V32-CART header and 2-word instruction
// layout is NOT binary-compatible with upstream Vircon32 .v32 cartridges, ISA, or BIOS assets.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const V32_WIDTH = 640;
export const V32_HEIGHT = 360;
export const V32_PIXELS = V32_WIDTH * V32_HEIGHT;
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
const V32_FUEL_CLEAR = Math.max(1000, Math.ceil((V32_WIDTH * V32_HEIGHT) / 8)); // 28800
const V32_FUEL_PIXEL = 2;
const MAX_ERROR_CODE_LEN = 64;
const MAX_AUDIO_EVENTS = 256;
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
      "Clean-room 32-bit word-addressed CPU/GPU subset (640x360 RGBA, muted SPU metadata). Explicitly NOT binary-compatible with upstream Vircon32 .v32 cartridges, ISA, or BIOS assets. Not an ID/Roc app platform.",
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
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/vircon32/ComputerSoftware",
    revision: "9b3f003acfa1cbc38e7dda22ec4fed2351fe1690",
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
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  return null;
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

// Sparse word-list encoder: keeps snapshots compact (1 node via JSON/base64 or compact flat bytes).
function encodeU32RleBase64(words) {
  // Encode runs as [count, value] u32 pairs in a byte buffer, then base64.
  const runs = [];
  let i = 0;
  const n = words.length;
  while (i < n) {
    const val = words[i] >>> 0;
    let count = 1;
    while (i + count < n && (words[i + count] >>> 0) === val && count < 0xffff_ffff) {
      count += 1;
    }
    runs.push(count, val);
    i += count;
  }
  const u32 = new Uint32Array(runs);
  const bytes = new Uint8Array(u32.buffer, u32.byteOffset, u32.byteLength);
  let binary = "";
  const chunk = 0x8000;
  for (let p = 0; p < bytes.length; p += chunk) {
    binary += String.fromCharCode(...bytes.subarray(p, p + chunk));
  }
  return btoa(binary);
}

function decodeU32RleBase64(b64, expectedLen) {
  if (typeof b64 !== "string") return null;
  const maxB64Len = Math.ceil((expectedLen * 8) / 3) * 4;
  if (b64.length > maxB64Len) return null;
  let binary;
  try {
    binary = atob(b64);
  } catch {
    return null;
  }
  if ((binary.length & 7) !== 0) return null;
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const out = new Uint32Array(expectedLen);
  let pos = 0;
  for (let p = 0; p < bytes.length; p += 8) {
    const count = dv.getUint32(p, true);
    const val = dv.getUint32(p + 4, true);
    if (count === 0 || count > expectedLen - pos) return null;
    out.fill(val, pos, pos + count);
    pos += count;
  }
  if (pos !== expectedLen) return null;
  return out;
}

/**
 * Validate and parse a Vircon32 V32-CART binary ROM.
 * Textures in the clean-room texture section use simple records:
 *   [u32 width, u32 height, width*height u32 RGBA8888 words]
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

  const programWords = new Uint32Array(progSize / 4);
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
      const pixels = new Uint32Array(w * h);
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

function createInitialState(parsed) {
  return {
    regs: new Uint32Array(16),
    ip: 0,
    sp: V32_RAM_WORDS,
    bp: V32_RAM_WORDS,
    ram: new Uint32Array(V32_RAM_WORDS),
    rom: new Uint32Array(parsed.programWords),
    textures: parsed.textures,
    memcard: new Uint32Array(V32_MEMCARD_WORDS),
    fb: new Uint32Array(V32_PIXELS), // packed 0xRRGGBBAA
    gpuColor: 0xff_ff_ff_ff >>> 0,
    gpuX0: 0,
    gpuY0: 0,
    gpuX1: 0,
    gpuY1: 0,
    gpuW: 0,
    gpuH: 0,
    gpuTexId: 0,
    padButtons: 0,
    memcardAddr: 0,
    spuChannel: 0,
    spuSoundId: 0,
    audioEvents: [],
    waitingForFrame: false,
    halted: false,
    errorCode: null,
    frameCount: 0,
    cycles: 0,
    fuelUsed: 0,
    frameDirty: true,
  };
}

function unpackRgbaToBytes(fbWords, out) {
  let o = 0;
  for (let i = 0; i < fbWords.length; i++) {
    const c = fbWords[i] >>> 0;
    out[o++] = (c >>> 24) & 0xff;
    out[o++] = (c >>> 16) & 0xff;
    out[o++] = (c >>> 8) & 0xff;
    out[o++] = c & 0xff;
  }
}

export function createVircon32Adapter(systemDescriptor = VIRCON32_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "vircon32", "Vircon32");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(V32_PIXELS * 4);

  let state = null;
  let pinnedRomBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loadedTitle = "";
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;

  function setPixel(x, y, color) {
    if (x < 0 || x >= V32_WIDTH || y < 0 || y >= V32_HEIGHT) return;
    state.fb[y * V32_WIDTH + x] = color >>> 0;
    state.frameDirty = true;
  }

  function execGpuCmd(cmd, budget = null) {
    const color = state.gpuColor >>> 0;
    if (cmd === V32_GPU_CMD.CLEAR) {
      if (budget) {
        if (budget.used + V32_FUEL_CLEAR > budget.limit) {
          return { ok: false, code: "fuel_exhausted" };
        }
        budget.used += V32_FUEL_CLEAR;
      }
      state.fb.fill(color);
      state.frameDirty = true;
    } else if (cmd === V32_GPU_CMD.PIXEL) {
      if (budget) {
        if (budget.used + V32_FUEL_PIXEL > budget.limit) {
          return { ok: false, code: "fuel_exhausted" };
        }
        budget.used += V32_FUEL_PIXEL;
      }
      setPixel(state.gpuX0 | 0, state.gpuY0 | 0, color);
    } else if (cmd === V32_GPU_CMD.FILL_RECT) {
      const x0 = Math.max(0, state.gpuX0 | 0);
      const y0 = Math.max(0, state.gpuY0 | 0);
      const x1 = Math.min(V32_WIDTH, (state.gpuX0 | 0) + Math.max(0, state.gpuW | 0));
      const y1 = Math.min(V32_HEIGHT, (state.gpuY0 | 0) + Math.max(0, state.gpuH | 0));
      const area = Math.max(0, x1 - x0) * Math.max(0, y1 - y0);
      if (budget) {
        const cost = area > 0 ? Math.ceil(area / 8) : 2;
        if (budget.used + cost > budget.limit) {
          return { ok: false, code: "fuel_exhausted" };
        }
        budget.used += cost;
      }
      for (let y = y0; y < y1; y++) {
        const row = y * V32_WIDTH;
        for (let x = x0; x < x1; x++) {
          state.fb[row + x] = color;
        }
      }
      state.frameDirty = true;
    } else if (cmd === V32_GPU_CMD.LINE) {
      let x0 = state.gpuX0 | 0;
      let y0 = state.gpuY0 | 0;
      const x1 = state.gpuX1 | 0;
      const y1 = state.gpuY1 | 0;
      const dx = Math.abs(x1 - x0);
      const dy = -Math.abs(y1 - y0);
      const sx = x0 < x1 ? 1 : -1;
      const sy = y0 < y1 ? 1 : -1;
      let err = dx + dy;
      let steps = 0;
      const maxSteps = V32_WIDTH + V32_HEIGHT + 4;
      const estimatedSteps = Math.min(maxSteps, Math.max(dx, -dy) + 1);
      if (budget) {
        const cost = Math.max(4, estimatedSteps * 4);
        if (budget.used + cost > budget.limit) {
          return { ok: false, code: "fuel_exhausted" };
        }
        budget.used += cost;
      }
      const fb = state.fb;
      let dirty = false;
      while (steps++ < maxSteps) {
        if (x0 >= 0 && x0 < V32_WIDTH && y0 >= 0 && y0 < V32_HEIGHT) {
          fb[y0 * V32_WIDTH + x0] = color;
          dirty = true;
        }
        if (x0 === x1 && y0 === y1) break;
        const e2 = err * 2;
        if (e2 >= dy) {
          err += dy;
          x0 += sx;
        }
        if (e2 <= dx) {
          err += dx;
          y0 += sy;
        }
      }
      if (dirty) state.frameDirty = true;
    } else if (cmd === V32_GPU_CMD.BLIT_TEX) {
      const tex = state.textures[state.gpuTexId | 0];
      if (!tex) return { ok: false, code: "invalid_texture" };
      const bx = state.gpuX0 | 0;
      const by = state.gpuY0 | 0;
      const texW = tex.width;
      const texPixels = tex.pixels;
      const cx0 = Math.max(0, bx);
      const cy0 = Math.max(0, by);
      const cx1 = Math.min(V32_WIDTH, bx + texW);
      const cy1 = Math.min(V32_HEIGHT, by + tex.height);
      const area = Math.max(0, cx1 - cx0) * Math.max(0, cy1 - cy0);
      if (budget && area > 0) {
        const cost = Math.ceil(area / 8);
        if (budget.used + cost > budget.limit) {
          return { ok: false, code: "fuel_exhausted" };
        }
        budget.used += cost;
      }
      const fb = state.fb;
      for (let py = cy0; py < cy1; py++) {
        const ty = py - by;
        const fbRow = py * V32_WIDTH;
        const texRow = ty * texW;
        for (let px = cx0; px < cx1; px++) {
          const c = texPixels[texRow + (px - bx)];
          if ((c & 0xff) === 0) continue; // transparent alpha
          fb[fbRow + px] = c;
        }
      }
      state.frameDirty = true;
    } else {
      return { ok: false, code: "invalid_port" };
    }
    return { ok: true };
  }

  function readMem(addr) {
    const u = addr >>> 0;
    if (u < V32_RAM_WORDS) {
      return { ok: true, value: state.ram[u] | 0 };
    }
    if (u >= V32_ROM_BASE_ADDR && u - V32_ROM_BASE_ADDR < state.rom.length) {
      return { ok: true, value: state.rom[u - V32_ROM_BASE_ADDR] | 0 };
    }
    return { ok: false, code: "oob_memory_read" };
  }

  function writeMem(addr, val) {
    const u = addr >>> 0;
    if (u < V32_RAM_WORDS) {
      state.ram[u] = val >>> 0;
      return { ok: true };
    }
    if (u >= V32_ROM_BASE_ADDR && u - V32_ROM_BASE_ADDR < state.rom.length) {
      return { ok: false, code: "rom_write_fault" };
    }
    return { ok: false, code: "oob_memory_write" };
  }

  function readPort(port) {
    switch (port >>> 0) {
      case V32_PORT.GPU_COLOR: return { ok: true, value: state.gpuColor | 0 };
      case V32_PORT.GPU_X0: return { ok: true, value: state.gpuX0 | 0 };
      case V32_PORT.GPU_Y0: return { ok: true, value: state.gpuY0 | 0 };
      case V32_PORT.GPU_X1: return { ok: true, value: state.gpuX1 | 0 };
      case V32_PORT.GPU_Y1: return { ok: true, value: state.gpuY1 | 0 };
      case V32_PORT.GPU_W: return { ok: true, value: state.gpuW | 0 };
      case V32_PORT.GPU_H: return { ok: true, value: state.gpuH | 0 };
      case V32_PORT.GPU_TEX_ID: return { ok: true, value: state.gpuTexId | 0 };
      case V32_PORT.PAD_BUTTONS: return { ok: true, value: state.padButtons | 0 };
      case V32_PORT.FRAME_COUNT: return { ok: true, value: state.frameCount | 0 };
      case V32_PORT.MEMCARD_ADDR: return { ok: true, value: state.memcardAddr | 0 };
      case V32_PORT.MEMCARD_DATA: {
        const a = state.memcardAddr >>> 0;
        if (a >= V32_MEMCARD_WORDS) return { ok: false, code: "oob_memcard" };
        return { ok: true, value: state.memcard[a] | 0 };
      }
      case V32_PORT.MEMCARD_STATUS: return { ok: true, value: 1 };
      case V32_PORT.SPU_CHANNEL: return { ok: true, value: state.spuChannel | 0 };
      case V32_PORT.SPU_SOUND_ID: return { ok: true, value: state.spuSoundId | 0 };
      default: return { ok: false, code: "invalid_port" };
    }
  }

  function writePort(port, val, budget = null) {
    const v = val | 0;
    switch (port >>> 0) {
      case V32_PORT.GPU_COLOR: state.gpuColor = val >>> 0; return { ok: true };
      case V32_PORT.GPU_X0: state.gpuX0 = v; return { ok: true };
      case V32_PORT.GPU_Y0: state.gpuY0 = v; return { ok: true };
      case V32_PORT.GPU_X1: state.gpuX1 = v; return { ok: true };
      case V32_PORT.GPU_Y1: state.gpuY1 = v; return { ok: true };
      case V32_PORT.GPU_W: state.gpuW = v; return { ok: true };
      case V32_PORT.GPU_H: state.gpuH = v; return { ok: true };
      case V32_PORT.GPU_TEX_ID: state.gpuTexId = v; return { ok: true };
      case V32_PORT.GPU_CMD: return execGpuCmd(v, budget);
      case V32_PORT.MEMCARD_ADDR: {
        if ((val >>> 0) >= V32_MEMCARD_WORDS) return { ok: false, code: "oob_memcard" };
        state.memcardAddr = val >>> 0;
        return { ok: true };
      }
      case V32_PORT.MEMCARD_DATA: {
        const a = state.memcardAddr >>> 0;
        if (a >= V32_MEMCARD_WORDS) return { ok: false, code: "oob_memcard" };
        state.memcard[a] = val >>> 0;
        return { ok: true };
      }
      case V32_PORT.SPU_CHANNEL: state.spuChannel = val & 0x0f; return { ok: true };
      case V32_PORT.SPU_SOUND_ID: state.spuSoundId = val >>> 0; return { ok: true };
      case V32_PORT.SPU_TRIGGER: {
        if (state.audioEvents.length >= MAX_AUDIO_EVENTS) {
          state.audioEvents.shift();
        }
        state.audioEvents.push({
          frame: state.frameCount,
          channel: state.spuChannel,
          soundId: state.spuSoundId,
          volume: val & 0xff,
        });
        return { ok: true };
      }
      default: return { ok: false, code: "invalid_port" };
    }
  }

  function fault(code) {
    state.halted = true;
    state.errorCode = code;
    lastErrorCode = code;
    return { ok: false, ran: false, code, cycles: state.cycles, ip: state.ip };
  }

  function stepOne(budget = null) {
    if (!loaded || !state) {
      return { ok: false, ran: false, code: "not_loaded" };
    }
    if (state.halted) {
      return { ok: state.errorCode === null, ran: false, halted: true, code: state.errorCode, cycles: state.cycles, ip: state.ip };
    }
    if (state.ip < 0 || state.ip + 1 >= state.rom.length) {
      return fault("oob_rom_fetch");
    }
    if ((state.ip & 1) !== 0) {
      return fault("misaligned_ip");
    }
    const w0 = state.rom[state.ip] >>> 0;
    const w1 = state.rom[state.ip + 1] >>> 0;
    const op = (w0 >>> 26) & 0x3f;
    const dst = (w0 >>> 22) & 0x0f;
    const src = (w0 >>> 18) & 0x0f;
    const usesImm = ((w0 >>> 17) & 1) === 1;
    const rhs = usesImm ? (w1 | 0) : (state.regs[src] | 0);
    const nextIp = state.ip + 2;

    state.ip = nextIp;
    state.cycles += 1;

    switch (op) {
      case V32_OP.NOP:
        break;
      case V32_OP.HLT:
        state.halted = true;
        return { ok: true, ran: true, halted: true, cycles: state.cycles, ip: state.ip };
      case V32_OP.WAIT:
        state.waitingForFrame = true;
        return { ok: true, ran: true, waited: true, cycles: state.cycles, ip: state.ip };
      case V32_OP.JMP: {
        const target = rhs >>> 0;
        if (target >= state.rom.length) return fault("oob_rom_fetch");
        if ((target & 1) !== 0) return fault("misaligned_ip");
        state.ip = target;
        break;
      }
      case V32_OP.JT: {
        if ((state.regs[dst] | 0) !== 0) {
          const target = rhs >>> 0;
          if (target >= state.rom.length) return fault("oob_rom_fetch");
          if ((target & 1) !== 0) return fault("misaligned_ip");
          state.ip = target;
        }
        break;
      }
      case V32_OP.JF: {
        if ((state.regs[dst] | 0) === 0) {
          const target = rhs >>> 0;
          if (target >= state.rom.length) return fault("oob_rom_fetch");
          if ((target & 1) !== 0) return fault("misaligned_ip");
          state.ip = target;
        }
        break;
      }
      case V32_OP.CALL: {
        if (state.sp === 0) return fault("stack_overflow");
        const target = rhs >>> 0;
        if (target >= state.rom.length) return fault("oob_rom_fetch");
        if ((target & 1) !== 0) return fault("misaligned_ip");
        state.sp -= 1;
        state.ram[state.sp] = nextIp >>> 0;
        state.ip = target;
        break;
      }
      case V32_OP.RET: {
        if (state.sp >= V32_RAM_WORDS) return fault("stack_underflow");
        const target = state.ram[state.sp] >>> 0;
        state.sp += 1;
        if (target >= state.rom.length) return fault("oob_rom_fetch");
        if ((target & 1) !== 0) return fault("misaligned_ip");
        state.ip = target;
        break;
      }
      case V32_OP.PUSH: {
        if (state.sp === 0) return fault("stack_overflow");
        state.sp -= 1;
        state.ram[state.sp] = rhs >>> 0;
        break;
      }
      case V32_OP.POP: {
        if (state.sp >= V32_RAM_WORDS) return fault("stack_underflow");
        state.regs[dst] = state.ram[state.sp] >>> 0;
        state.sp += 1;
        break;
      }
      case V32_OP.MOV:
        state.regs[dst] = rhs >>> 0;
        break;
      case V32_OP.LEA: {
        const offset = w1 | 0;
        state.regs[dst] = ((state.regs[src] | 0) + offset) >>> 0;
        break;
      }
      case V32_OP.LOAD: {
        const r = readMem(rhs);
        if (!r.ok) return fault(r.code);
        state.regs[dst] = r.value >>> 0;
        break;
      }
      case V32_OP.STORE: {
        const addr = usesImm ? (w1 >>> 0) : (state.regs[dst] >>> 0);
        const val = usesImm ? (state.regs[dst] >>> 0) : (state.regs[src] >>> 0);
        const w = writeMem(addr, val);
        if (!w.ok) return fault(w.code);
        break;
      }
      case V32_OP.ADD:
        state.regs[dst] = ((state.regs[dst] | 0) + rhs) >>> 0;
        break;
      case V32_OP.SUB:
        state.regs[dst] = ((state.regs[dst] | 0) - rhs) >>> 0;
        break;
      case V32_OP.MUL:
        state.regs[dst] = Math.imul(state.regs[dst] | 0, rhs) >>> 0;
        break;
      case V32_OP.IDIV: {
        if (rhs === 0) return fault("div_by_zero");
        state.regs[dst] = ((state.regs[dst] | 0) / rhs) | 0;
        break;
      }
      case V32_OP.MOD: {
        if (rhs === 0) return fault("div_by_zero");
        state.regs[dst] = ((state.regs[dst] | 0) % rhs) | 0;
        break;
      }
      case V32_OP.NEG:
        state.regs[dst] = (-(rhs | 0)) >>> 0;
        break;
      case V32_OP.ABS:
        state.regs[dst] = Math.abs(rhs | 0) >>> 0;
        break;
      case V32_OP.AND:
        state.regs[dst] = (state.regs[dst] & rhs) >>> 0;
        break;
      case V32_OP.OR:
        state.regs[dst] = (state.regs[dst] | rhs) >>> 0;
        break;
      case V32_OP.XOR:
        state.regs[dst] = (state.regs[dst] ^ rhs) >>> 0;
        break;
      case V32_OP.NOT:
        state.regs[dst] = (~rhs) >>> 0;
        break;
      case V32_OP.SHL:
        state.regs[dst] = (state.regs[dst] << (rhs & 31)) >>> 0;
        break;
      case V32_OP.SHR:
        state.regs[dst] = (state.regs[dst] >>> (rhs & 31)) >>> 0;
        break;
      case V32_OP.IEQ:
        state.regs[dst] = (state.regs[dst] | 0) === rhs ? 1 : 0;
        break;
      case V32_OP.INE:
        state.regs[dst] = (state.regs[dst] | 0) !== rhs ? 1 : 0;
        break;
      case V32_OP.IGT:
        state.regs[dst] = (state.regs[dst] | 0) > rhs ? 1 : 0;
        break;
      case V32_OP.IGE:
        state.regs[dst] = (state.regs[dst] | 0) >= rhs ? 1 : 0;
        break;
      case V32_OP.ILT:
        state.regs[dst] = (state.regs[dst] | 0) < rhs ? 1 : 0;
        break;
      case V32_OP.ILE:
        state.regs[dst] = (state.regs[dst] | 0) <= rhs ? 1 : 0;
        break;
      case V32_OP.IN: {
        const port = usesImm ? (w1 >>> 0) : (state.regs[src] >>> 0);
        const r = readPort(port);
        if (!r.ok) return fault(r.code);
        state.regs[dst] = r.value >>> 0;
        break;
      }
      case V32_OP.OUT: {
        const port = w0 & 0x1ffff;
        const w = writePort(port, rhs, budget);
        if (!w.ok) return fault(w.code);
        break;
      }
      default:
        return fault("invalid_opcode");
    }
    return { ok: true, ran: true, cycles: state.cycles, ip: state.ip };
  }

  function initFromBytes(clonedBytes) {
    const parsed = parseV32Rom(clonedBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) {
      return parsed;
    }
    state = createInitialState(parsed);
    pinnedRomBytes = clonedBytes;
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
      const cloned = new Uint8Array(bytes);
      const res = initFromBytes(cloned);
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
      if (!loaded || !state) {
        return { ok: false, code: "not_loaded", reason: "no Vircon32 cartridge loaded" };
      }
      if (paused) {
        return {
          ok: true,
          paused: true,
          ran: false,
          frameCount: state.frameCount,
          fuelUsed: 0,
          frameDirty: state.frameDirty,
        };
      }
      if (state.halted) {
        return {
          ok: state.errorCode === null,
          ran: false,
          halted: true,
          code: state.errorCode,
          frameCount: state.frameCount,
          fuelUsed: 0,
          frameDirty: state.frameDirty,
        };
      }
      state.waitingForFrame = false;
      state.fuelUsed = 0;
      const budget = { used: 0, limit: maxFuel };
      while (budget.used < budget.limit) {
        budget.used += 1;
        const res = stepOne(budget);
        state.fuelUsed = budget.used;
        if (!res.ok) {
          return {
            ok: false,
            code: res.code,
            fuelUsed: budget.used,
            frameCount: state.frameCount,
            cycles: state.cycles,
            ip: state.ip,
          };
        }
        if (state.waitingForFrame || state.halted) {
          break;
        }
      }
      if (!state.waitingForFrame && !state.halted && budget.used >= budget.limit) {
        state.halted = true;
        state.errorCode = "fuel_exhausted";
        lastErrorCode = "fuel_exhausted";
        return {
          ok: false,
          code: "fuel_exhausted",
          fuelUsed: budget.used,
          frameCount: state.frameCount,
          cycles: state.cycles,
          ip: state.ip,
        };
      }
      state.frameCount += 1;
      const dirty = state.frameDirty;
      return {
        ok: true,
        ran: true,
        frameCount: state.frameCount,
        fuelUsed: budget.used,
        cycles: state.cycles,
        halted: state.halted,
        frameDirty: dirty,
      };
    },
    step() {
      if (!loaded || !state) {
        return { ok: false, ran: false, code: "not_loaded" };
      }
      const res = stepOne();
      if (res.ok) state.fuelUsed = 1;
      return res;
    },
    tickTimer() {
      if (!loaded || !state || paused || state.halted) {
        return { ok: true, ticked: false, paused };
      }
      return { ok: true, ticked: true, frameCount: state.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (typeof input.buttons === "number") {
        state.padButtons = input.buttons & 0x3ff;
      }
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      state.padButtons |= mask;
      return true;
    },
    keyUp(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      state.padButtons &= ~mask;
      return true;
    },
    sendText() {
      return { ok: false, reason: "vircon32 uses gamepad/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !state) {
        return {
          width: V32_WIDTH,
          height: V32_HEIGHT,
          rgba: new Uint8Array(V32_PIXELS * 4),
          dirty: false,
        };
      }
      unpackRgbaToBytes(state.fb, rgbaOut);
      return {
        width: V32_WIDTH,
        height: V32_HEIGHT,
        rgba: rgbaOut.slice(),
        dirty: state.frameDirty,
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
        return { ok: false, code: "not_loaded", reason: "no Vircon32 ROM pinned to reset" };
      }
      const res = initFromBytes(new Uint8Array(pinnedRomBytes));
      return res.ok ? { ...res, cartId: loadedCartId } : res;
    },
    eject() {
      state = null;
      pinnedRomBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loadedTitle = "";
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active Vircon32 ROM to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          regs: Array.from(state.regs),
          ip: state.ip,
          sp: state.sp,
          bp: state.bp,
          ramRle: encodeU32RleBase64(state.ram),
          memcardRle: encodeU32RleBase64(state.memcard),
          fbRle: encodeU32RleBase64(state.fb),
          gpuColor: state.gpuColor,
          gpuX0: state.gpuX0,
          gpuY0: state.gpuY0,
          gpuX1: state.gpuX1,
          gpuY1: state.gpuY1,
          gpuW: state.gpuW,
          gpuH: state.gpuH,
          gpuTexId: state.gpuTexId,
          padButtons: state.padButtons,
          memcardAddr: state.memcardAddr,
          spuChannel: state.spuChannel,
          spuSoundId: state.spuSoundId,
          waitingForFrame: state.waitingForFrame,
          halted: state.halted,
          errorCode: state.errorCode,
          frameCount: state.frameCount,
          cycles: state.cycles,
          fuelUsed: state.fuelUsed,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching Vircon32 ROM before restoring" };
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
      const env = check.value;
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported Vircon32 save stateVersion ${env.stateVersion}`,
        };
      }
      const p = env.payload;
      if (
        !p ||
        !Array.isArray(p.regs) ||
        p.regs.length !== 16 ||
        !p.regs.every((v) => Number.isInteger(v) && v >= 0 && v <= 0xffff_ffff) ||
        !Number.isInteger(p.ip) ||
        p.ip < 0 ||
        p.ip > state.rom.length ||
        (p.ip & 1) !== 0 ||
        !Number.isInteger(p.sp) ||
        p.sp < 0 ||
        p.sp > V32_RAM_WORDS ||
        !Number.isInteger(p.bp) ||
        p.bp < 0 ||
        p.bp > V32_RAM_WORDS ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        !Number.isInteger(p.cycles) ||
        p.cycles < 0 ||
        typeof p.halted !== "boolean" ||
        typeof p.paused !== "boolean" ||
        !(p.errorCode === null || p.errorCode === undefined || (typeof p.errorCode === "string" && p.errorCode.length <= MAX_ERROR_CODE_LEN))
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Vircon32 save payload invalid" };
      }
      const nextRam = decodeU32RleBase64(p.ramRle, V32_RAM_WORDS);
      const nextMemcard = decodeU32RleBase64(p.memcardRle, V32_MEMCARD_WORDS);
      const nextFb = decodeU32RleBase64(p.fbRle, V32_PIXELS);
      if (!nextRam || !nextMemcard || !nextFb) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt RLE buffer in Vircon32 save payload" };
      }
      // Atomic commit after full validation.
      state.regs.set(p.regs);
      state.ip = p.ip;
      state.sp = p.sp;
      state.bp = p.bp;
      state.ram.set(nextRam);
      state.memcard.set(nextMemcard);
      state.fb.set(nextFb);
      state.gpuColor = (p.gpuColor >>> 0) || 0;
      state.gpuX0 = p.gpuX0 | 0;
      state.gpuY0 = p.gpuY0 | 0;
      state.gpuX1 = p.gpuX1 | 0;
      state.gpuY1 = p.gpuY1 | 0;
      state.gpuW = p.gpuW | 0;
      state.gpuH = p.gpuH | 0;
      state.gpuTexId = p.gpuTexId | 0;
      state.padButtons = p.padButtons & 0x3ff;
      state.memcardAddr = Math.min(V32_MEMCARD_WORDS - 1, Math.max(0, p.memcardAddr | 0));
      state.spuChannel = p.spuChannel & 0x0f;
      state.spuSoundId = p.spuSoundId >>> 0;
      state.waitingForFrame = Boolean(p.waitingForFrame);
      state.halted = p.halted;
      state.errorCode = typeof p.errorCode === "string" ? p.errorCode : null;
      state.frameCount = p.frameCount;
      state.cycles = p.cycles;
      state.fuelUsed = Number.isInteger(p.fuelUsed) && p.fuelUsed >= 0 ? p.fuelUsed : 0;
      paused = p.paused;
      state.frameDirty = true;
      lastErrorCode = state.errorCode;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-js-interpreter",
        frameCount: state ? state.frameCount : 0,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: state ? state.fuelUsed : 0,
        memBytes: state ? V32_RAM_BYTES + V32_MEMCARD_BYTES + state.rom.byteLength : 0,
        cycles: state ? state.cycles : 0,
        pc: state ? state.ip : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !state ? false : state.halted,
        frameDirty: state ? state.frameDirty : false,
        audioEvents: state ? state.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },
    getRegisters() {
      return state ? new Uint32Array(state.regs) : new Uint32Array(16);
    },
    getMemoryCard() {
      return state ? new Uint32Array(state.memcard) : new Uint32Array(0);
    },
    getAudioEvents() {
      return Object.freeze(state ? state.audioEvents.map((ev) => Object.freeze({ ...ev })) : []);
    },
    getTitle() {
      return loadedTitle;
    },
    getDebugState() {
      if (!loaded || !state) {
        return {
          pc: 0,
          sp: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: V32_PIXELS * 4,
          regions: [],
        };
      }
      const registers = {};
      for (let i = 0; i < 16; i++) {
        registers[`R${i}`] = state.regs[i] >>> 0;
      }
      registers.IP = state.ip >>> 0;
      registers.SP = state.sp >>> 0;
      registers.BP = state.bp >>> 0;
      registers.gpuColor = state.gpuColor >>> 0;
      return {
        pc: state.ip >>> 0,
        sp: state.sp >>> 0,
        registers,
        flags: {
          halted: state.halted,
          waitingForFrame: state.waitingForFrame,
          paused,
        },
        cycleCount: state.cycles,
        frameCount: state.frameCount,
        memorySize: state.ram.byteLength,
        vramSize: V32_PIXELS * 4,
        regions: [{ name: "ram", offset: 0, size: state.ram.byteLength }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const totalSize = state.ram.byteLength;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return new Uint8Array(state.ram.buffer, state.ram.byteOffset, state.ram.byteLength).slice(
        start,
        end
      );
    },
    getVramSnapshot() {
      return {
        width: V32_WIDTH,
        height: V32_HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "vircon32",
    "Vircon32",
    VIRCON32_SYSTEM_DESCRIPTOR,
  );
  return createVircon32Adapter(descriptor);
}
