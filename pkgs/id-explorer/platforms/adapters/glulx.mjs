// Clean-room bounded Glulx (v2/v3) & Blorb adapter (Contract #3, Epic #31813, #31698).
//
// Implemented strictly from the public Glulx specification
// (https://www.eblong.com/zarf/glulx/Glulx-Spec.html).
// Includes strict Blorb (FORM...IFRS) chunk extraction and a default-deny
// mediated Glk subset (text-buffer windows, character/string output, line
// input, gestalt, select, exit). File, sound, and external Glk selectors are
// default-denied and counted via getGlkDenials().

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const GLULX_MAX_ROM_BYTES = 2_097_152;
export const GLULX_MAX_MEMORY_BYTES = 4_194_304;
export const GLULX_DEFAULT_FUEL_PER_TURN = 100_000;
export const GLULX_MAX_CALL_DEPTH = 64;
export const GLULX_MAX_OUTPUT_CHARS = 65_536;
export const GLULX_MAX_INPUT_HISTORY = 256;
export const GLULX_MAX_INPUT_LINE_CHARS = 1024;
export const GLULX_MAX_ARGC = 256;
export const GLULX_MAX_WINDOWS = 64;
export const GLULX_PREVIEW_WIDTH = 320;
export const GLULX_PREVIEW_HEIGHT = 200;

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
      "Clean-room 32-bit Glulx v2/v3 bytecode interpreter with default-deny mediated Glk text-buffer subset (line input, text output, gestalt, select, exit; file/sound/external Glk selectors denied). Not an ID/Roc app platform.",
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
    upstreamUrl: "https://www.eblong.com/zarf/glulx/Glulx-Spec.html",
    revision: "clean-room-spec-v1",
    noticesPath: "pkgs/id-explorer/platforms/notices/glulx.json",
  },
  cabinetRoute: "/try/system/glulx/",
});

const PREVIEW_FONT = Object.freeze({
  " ": [0, 0, 0, 0, 0, 0, 0],
  "!": [4, 4, 4, 4, 4, 0, 4],
  ",": [0, 0, 0, 0, 4, 4, 8],
  "-": [0, 0, 0, 31, 0, 0, 0],
  ".": [0, 0, 0, 0, 0, 12, 12],
  ":": [0, 12, 12, 0, 12, 12, 0],
  "?": [14, 17, 1, 2, 4, 0, 4],
  ">": [8, 4, 2, 1, 2, 4, 8],
  "0": [14, 17, 19, 21, 25, 17, 14],
  "1": [4, 12, 4, 4, 4, 4, 14],
  "2": [14, 17, 1, 2, 4, 8, 31],
  "3": [31, 2, 4, 2, 1, 17, 14],
  "4": [2, 6, 10, 18, 31, 2, 2],
  "5": [31, 16, 30, 1, 1, 17, 14],
  "6": [6, 8, 16, 30, 17, 17, 14],
  "7": [31, 1, 2, 4, 8, 8, 8],
  "8": [14, 17, 17, 14, 17, 17, 14],
  "9": [14, 17, 17, 15, 1, 2, 12],
  A: [14, 17, 17, 31, 17, 17, 17],
  B: [30, 17, 17, 30, 17, 17, 30],
  C: [14, 17, 16, 16, 16, 17, 14],
  D: [28, 18, 17, 17, 17, 18, 28],
  E: [31, 16, 16, 30, 16, 16, 31],
  F: [31, 16, 16, 30, 16, 16, 16],
  G: [14, 17, 16, 23, 17, 17, 15],
  H: [17, 17, 17, 31, 17, 17, 17],
  I: [14, 4, 4, 4, 4, 4, 14],
  J: [7, 2, 2, 2, 2, 18, 12],
  K: [17, 18, 20, 24, 20, 18, 17],
  L: [16, 16, 16, 16, 16, 16, 31],
  M: [17, 27, 21, 21, 17, 17, 17],
  N: [17, 25, 21, 19, 17, 17, 17],
  O: [14, 17, 17, 17, 17, 17, 14],
  P: [30, 17, 17, 30, 16, 16, 16],
  Q: [14, 17, 17, 17, 21, 18, 13],
  R: [30, 17, 17, 30, 20, 18, 17],
  S: [15, 16, 16, 14, 1, 1, 30],
  T: [31, 4, 4, 4, 4, 4, 4],
  U: [17, 17, 17, 17, 17, 17, 14],
  V: [17, 17, 17, 17, 17, 10, 4],
  W: [17, 17, 17, 21, 21, 27, 17],
  X: [17, 17, 10, 4, 10, 17, 17],
  Y: [17, 17, 10, 4, 4, 4, 4],
  Z: [31, 1, 2, 4, 8, 16, 31],
});

function renderTextPreview(rgba, text, width, height) {
  for (let i = 0; i < rgba.length; i += 4) {
    rgba[i] = 0x11;
    rgba[i + 1] = 0x18;
    rgba[i + 2] = 0x27;
    rgba[i + 3] = 0xff;
  }
  const cols = Math.floor((width - 8) / 6);
  const rows = Math.floor((height - 8) / 9);
  const wrapped = [];
  for (const rawLine of text.split("\n")) {
    if (rawLine.length === 0) {
      wrapped.push("");
      continue;
    }
    for (let i = 0; i < rawLine.length; i += cols) wrapped.push(rawLine.slice(i, i + cols));
  }
  const visible = wrapped.slice(Math.max(0, wrapped.length - rows));
  for (let r = 0; r < visible.length; r++) {
    const line = visible[r].toUpperCase();
    const y0 = 4 + r * 9;
    for (let c = 0; c < line.length; c++) {
      const glyph = PREVIEW_FONT[line[c]];
      if (!glyph) continue;
      const x0 = 4 + c * 6;
      for (let gy = 0; gy < 7; gy++) {
        const py = y0 + gy;
        if (py >= height) break;
        const rowBits = glyph[gy];
        for (let gx = 0; gx < 5; gx++) {
          if ((rowBits >> (4 - gx)) & 1) {
            const px = x0 + gx;
            if (px >= width) continue;
            const idx = (py * width + px) * 4;
            rgba[idx] = 0xd1;
            rgba[idx + 1] = 0xfa;
            rgba[idx + 2] = 0xe5;
            rgba[idx + 3] = 0xff;
          }
        }
      }
    }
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

function writeU32BE(bytes, offset, val) {
  bytes[offset] = (val >>> 24) & 0xff;
  bytes[offset + 1] = (val >>> 16) & 0xff;
  bytes[offset + 2] = (val >>> 8) & 0xff;
  bytes[offset + 3] = val & 0xff;
}

function readI16BE(bytes, offset) {
  const u = ((bytes[offset] << 8) | bytes[offset + 1]) & 0xffff;
  return u >= 0x8000 ? u - 0x10000 : u;
}

function readI8(bytes, offset) {
  const u = bytes[offset] & 0xff;
  return u >= 0x80 ? u - 0x100 : u;
}

/**
 * Extract the GLUL chunk from a Blorb container (FORM...IFRS), strictly bounded.
 */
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
  let rawBytes;
  if (input instanceof Uint8Array) {
    rawBytes = input;
  } else if (input instanceof ArrayBuffer) {
    rawBytes = new Uint8Array(input);
  } else {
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

export function createGlulxAdapter(systemDescriptor = GLULX_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "glulx", "Glulx");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const maxMem = descriptor.limits.maxMemoryBytes;
  const rgbaOut = new Uint8Array(GLULX_PREVIEW_WIDTH * GLULX_PREVIEW_HEIGHT * 4);

  let state = null;
  let pinnedRawBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let lastErrorCode = null;
  let frameDirty = false;

  function appendText(s) {
    if (!s) return;
    state.textOutput += s;
    if (state.textOutput.length > GLULX_MAX_OUTPUT_CHARS) {
      state.textOutput = state.textOutput.slice(state.textOutput.length - GLULX_MAX_OUTPUT_CHARS);
    }
    frameDirty = true;
  }

  function readMem8(addr) {
    const a = addr >>> 0;
    return a < state.mem.length ? state.mem[a] : 0;
  }
  function readMem16(addr) {
    const a = addr >>> 0;
    if (a + 1 >= state.mem.length) return 0;
    return ((state.mem[a] << 8) | state.mem[a + 1]) & 0xffff;
  }
  function readMem32(addr) {
    const a = addr >>> 0;
    if (a + 3 >= state.mem.length) return 0;
    return readU32BE(state.mem, a);
  }
  function writeMem8(addr, val) {
    const a = addr >>> 0;
    if (a < state.ramStart || a >= state.mem.length) return;
    state.mem[a] = val & 0xff;
  }
  function writeMem16(addr, val) {
    const a = addr >>> 0;
    if (a < state.ramStart || a + 1 >= state.mem.length) return;
    state.mem[a] = (val >>> 8) & 0xff;
    state.mem[a + 1] = val & 0xff;
  }
  function writeMem32(addr, val) {
    const a = addr >>> 0;
    if (a < state.ramStart || a + 3 >= state.mem.length) return;
    writeU32BE(state.mem, a, val >>> 0);
  }

  function pushStk32(val) {
    if (state.sp + 4 > state.stack.length) {
      throw new Error("stack_overflow");
    }
    writeU32BE(state.stack, state.sp, val >>> 0);
    state.sp += 4;
  }
  function popStk32() {
    if (state.sp - 4 < state.va) {
      return 0;
    }
    state.sp -= 4;
    return readU32BE(state.stack, state.sp);
  }
  function readLocal32(off) {
    const pos = state.localsPos + off;
    if (pos + 4 > state.va) return 0;
    return readU32BE(state.stack, pos);
  }
  function writeLocal32(off, val) {
    const pos = state.localsPos + off;
    if (pos + 4 > state.va) return;
    writeU32BE(state.stack, pos, val >>> 0);
  }

  function pushCallStub(destType, destAddr, pc, framePtr) {
    pushStk32(destType);
    pushStk32(destAddr);
    pushStk32(pc);
    pushStk32(framePtr);
  }

  function enterFunction(funcAddr, args) {
    if (state.callDepth >= GLULX_MAX_CALL_DEPTH) {
      throw new Error("call_stack_overflow");
    }
    if (funcAddr < 0 || funcAddr >= state.mem.length) {
      throw new Error("invalid_function_address");
    }
    const funcType = readMem8(funcAddr);
    if (funcType !== 0xc0 && funcType !== 0xc1) {
      throw new Error("invalid_function_type");
    }
    let cursor = funcAddr + 1;
    const localsSpec = [];
    let localsBytes = 0;
    let terminated = false;
    while (cursor + 1 < state.mem.length) {
      const lType = readMem8(cursor++);
      const lCount = readMem8(cursor++);
      if (lType === 0 && lCount === 0) {
        terminated = true;
        break;
      }
      if (lType !== 4) {
        throw new Error("unsupported_local_type");
      }
      localsSpec.push({ lType, lCount });
      localsBytes += lCount * 4;
    }
    if (!terminated) {
      throw new Error("unterminated_locals");
    }

    const frameStart = state.sp;
    const formatBytes = localsSpec.length * 2 + 2;
    const padBytes = (4 - (formatBytes % 4)) % 4;
    const localsPos = frameStart + 8 + formatBytes + padBytes;
    const va = localsPos + localsBytes;
    if (va > state.stack.length) {
      throw new Error("stack_overflow");
    }

    // Frame header: FrameLen, LocalsPos (relative to FrameStart).
    writeU32BE(state.stack, frameStart, va - frameStart);
    writeU32BE(state.stack, frameStart + 4, localsPos - frameStart);
    let fp = frameStart + 8;
    for (const s of localsSpec) {
      state.stack[fp++] = s.lType;
      state.stack[fp++] = s.lCount;
    }
    state.stack[fp++] = 0;
    state.stack[fp++] = 0;
    state.stack.fill(0, localsPos, va);

    state.fp = frameStart;
    state.localsPos = localsPos;
    state.va = va;
    state.sp = va;
    state.pc = cursor;
    state.callDepth += 1;

    if (funcType === 0xc1) {
      // Local-arg function: copy args into locals.
      for (let i = 0; i < args.length && i * 4 < localsBytes; i++) {
        writeU32BE(state.stack, localsPos + i * 4, args[i] >>> 0);
      }
    } else if (funcType === 0xc0) {
      // Stack-arg function: push args reversed, then arg count.
      for (let i = args.length - 1; i >= 0; i--) pushStk32(args[i] >>> 0);
      pushStk32(args.length >>> 0);
    } else {
      throw new Error("invalid_function_type");
    }
  }

  function doCall(funcAddr, args, destType, destAddr) {
    if (funcAddr === 0) {
      storeValue(destType, destAddr, 0);
      return;
    }
    pushCallStub(destType, destAddr, state.pc, state.fp);
    enterFunction(funcAddr, args);
  }

  function doReturn(retVal) {
    if (state.callDepth <= 1) {
      state.halted = true;
      return;
    }
    if (state.fp < 16 || state.fp > state.stack.length || (state.fp & 3) !== 0) {
      throw new Error("stack_underflow");
    }
    // Call stub layout pushed by pushCallStub(): destType, destAddr, oldPc, oldFp.
    const stubPos = state.fp - 16;
    const destType = readU32BE(state.stack, stubPos);
    const destAddr = readU32BE(state.stack, stubPos + 4);
    const oldPc = readU32BE(state.stack, stubPos + 8);
    const oldFp = readU32BE(state.stack, stubPos + 12);
    if ((oldFp & 3) !== 0 || oldFp + 8 > stubPos) {
      throw new Error("stack_underflow");
    }
    const oldFrameLen = readU32BE(state.stack, oldFp);
    const oldLocalsRel = readU32BE(state.stack, oldFp + 4);
    if (
      (oldFrameLen & 3) !== 0 ||
      (oldLocalsRel & 3) !== 0 ||
      oldLocalsRel < 8 ||
      oldFrameLen < oldLocalsRel ||
      oldFp + oldFrameLen > stubPos
    ) {
      throw new Error("stack_underflow");
    }

    state.sp = stubPos;
    state.fp = oldFp;
    state.localsPos = oldFp + oldLocalsRel;
    state.va = oldFp + oldFrameLen;
    state.pc = oldPc;
    state.callDepth -= 1;

    storeValue(destType, destAddr, retVal >>> 0);
  }

  function storeValue(destType, destAddr, val) {
    const v = val >>> 0;
    if (destType === 0) return;
    if (destType === 1) {
      writeMem32(destAddr, v);
    } else if (destType === 2) {
      writeLocal32(destAddr, v);
    } else if (destType === 3) {
      pushStk32(v);
    }
  }

  function readModes(count) {
    const modes = [];
    const numBytes = Math.ceil(count / 2);
    for (let i = 0; i < numBytes; i++) {
      const b = readMem8(state.pc++);
      modes.push(b & 0x0f);
      if (modes.length < count) modes.push((b >> 4) & 0x0f);
    }
    return modes;
  }

  function loadOperand(mode) {
    switch (mode) {
      case 0:
        return 0;
      case 1:
        return readI8(state.mem, state.pc++) >>> 0;
      case 2: {
        const v = readI16BE(state.mem, state.pc);
        state.pc += 2;
        return v >>> 0;
      }
      case 3: {
        const v = readMem32(state.pc);
        state.pc += 4;
        return v >>> 0;
      }
      case 5:
        return readMem32(readMem8(state.pc++));
      case 6: {
        const addr = readMem16(state.pc);
        state.pc += 2;
        return readMem32(addr);
      }
      case 7: {
        const addr = readMem32(state.pc);
        state.pc += 4;
        return readMem32(addr);
      }
      case 8:
        return popStk32();
      case 9:
        return readLocal32(readMem8(state.pc++));
      case 10: {
        const off = readMem16(state.pc);
        state.pc += 2;
        return readLocal32(off);
      }
      case 11: {
        const off = readMem32(state.pc);
        state.pc += 4;
        return readLocal32(off);
      }
      case 13:
        return readMem32(state.ramStart + readMem8(state.pc++));
      case 14: {
        const off = readMem16(state.pc);
        state.pc += 2;
        return readMem32(state.ramStart + off);
      }
      case 15: {
        const off = readMem32(state.pc);
        state.pc += 4;
        return readMem32(state.ramStart + off);
      }
      default:
        throw new Error("invalid_addr_mode");
    }
  }

  function decodeStoreOperand(mode) {
    switch (mode) {
      case 0:
        return { destType: 0, destAddr: 0 };
      case 5:
        return { destType: 1, destAddr: readMem8(state.pc++) };
      case 6: {
        const a = readMem16(state.pc);
        state.pc += 2;
        return { destType: 1, destAddr: a };
      }
      case 7: {
        const a = readMem32(state.pc);
        state.pc += 4;
        return { destType: 1, destAddr: a };
      }
      case 8:
        return { destType: 3, destAddr: 0 };
      case 9:
        return { destType: 2, destAddr: readMem8(state.pc++) };
      case 10: {
        const o = readMem16(state.pc);
        state.pc += 2;
        return { destType: 2, destAddr: o };
      }
      case 11: {
        const o = readMem32(state.pc);
        state.pc += 4;
        return { destType: 2, destAddr: o };
      }
      case 13:
        return { destType: 1, destAddr: state.ramStart + readMem8(state.pc++) };
      case 14: {
        const o = readMem16(state.pc);
        state.pc += 2;
        return { destType: 1, destAddr: state.ramStart + o };
      }
      case 15: {
        const o = readMem32(state.pc);
        state.pc += 4;
        return { destType: 1, destAddr: state.ramStart + o };
      }
      default:
        throw new Error("invalid_store_mode");
    }
  }

  function doBranch(offset) {
    const off = offset | 0;
    if (off === 0) doReturn(0);
    else if (off === 1) doReturn(1);
    else state.pc = (state.pc + off - 2) >>> 0;
  }

  function readCString(addr) {
    let s = "";
    let a = addr >>> 0;
    let guard = 0;
    while (a < state.mem.length && guard < 4096) {
      const b = state.mem[a++];
      if (b === 0) break;
      s += String.fromCharCode(b);
      guard += 1;
    }
    return s;
  }

  function streamStringAt(addr) {
    const tag = readMem8(addr);
    if (tag === 0xe0) {
      appendText(readCString(addr + 1));
    } else if (tag === 0xe2) {
      let s = "";
      let a = (addr + 4) >>> 0;
      let guard = 0;
      while (a + 3 < state.mem.length && guard < 4096) {
        const cp = readMem32(a);
        a += 4;
        if (cp === 0) break;
        if (cp <= 0x10ffff) s += String.fromCodePoint(cp);
        guard += 1;
      }
      appendText(s);
    }
  }

  function recordGlkDenial(selector) {
    state.glkDenials += 1;
    const key = `0x${(selector >>> 0).toString(16)}`;
    state.glkDenialsBySelector[key] = (state.glkDenialsBySelector[key] || 0) + 1;
  }

  function handleGlk(selector, args) {
    switch (selector >>> 0) {
      case 0x0001: // glk_exit
        state.halted = true;
        return 0;
      case 0x0004: // glk_gestalt
        return 0;
      case 0x0023: { // glk_window_open
        if (state.windows.length >= GLULX_MAX_WINDOWS) return 0;
        const winId = state.nextWinId++;
        state.windows.push(winId);
        return winId;
      }
      case 0x002f: // glk_set_window
        state.activeWin = args[0] >>> 0;
        return 0;
      case 0x002c: // glk_window_get_stream
        return (args[0] ?? 0) >>> 0;
      case 0x0047: // glk_stream_set_current
        state.activeStream = (args[0] ?? 0) >>> 0;
        return 0;
      case 0x0048: // glk_stream_get_current
        return state.activeStream >>> 0;
      case 0x0080: // glk_put_char
      case 0x0081: { // glk_put_char_stream
        const ch = (selector === 0x0080 ? args[0] : args[1]) & 0xff;
        if (ch === 10 || ch === 13) appendText("\n");
        else if (ch >= 32 && ch <= 126) appendText(String.fromCharCode(ch));
        return 0;
      }
      case 0x0082: // glk_put_string
      case 0x0083: { // glk_put_string_stream
        const addr = (selector === 0x0082 ? args[0] : args[1]) >>> 0;
        const tag = readMem8(addr);
        if (tag === 0xe0) appendText(readCString(addr + 1));
        else appendText(readCString(addr));
        return 0;
      }
      case 0x0084: // glk_put_buffer
      case 0x0085: { // glk_put_buffer_stream
        const addr = (selector === 0x0084 ? args[0] : args[1]) >>> 0;
        const len = Math.min(4096, (selector === 0x0084 ? args[1] : args[2]) >>> 0);
        let s = "";
        for (let i = 0; i < len && addr + i < state.mem.length; i++) {
          const b = state.mem[addr + i];
          if (b === 10 || b === 13) s += "\n";
          else if (b >= 32 && b <= 126) s += String.fromCharCode(b);
        }
        appendText(s);
        return 0;
      }
      case 0x00d0: { // glk_request_line_event(win, buf, maxlen, initlen)
        state.lineRequest = {
          win: args[0] >>> 0,
          bufAddr: args[1] >>> 0,
          maxLen: args[2] >>> 0,
        };
        return 0;
      }
      case 0x00c0: { // glk_select(eventStructAddr)
        const evAddr = args[0] >>> 0;
        state.waitingForInput = true;
        state.pendingSelectAddr = evAddr;
        return 0;
      }
      default:
        // Default-deny file, sound, graphics, timer, and external Glk selectors.
        recordGlkDenial(selector);
        return 0;
    }
  }

  function decodeOpcode() {
    const b0 = readMem8(state.pc++);
    if (b0 < 0x80) return b0;
    if (b0 < 0xc0) return ((b0 & 0x3f) << 8) | readMem8(state.pc++);
    const b1 = readMem8(state.pc++);
    const b2 = readMem8(state.pc++);
    const b3 = readMem8(state.pc++);
    return (((b0 & 0x3f) << 24) | (b1 << 16) | (b2 << 8) | b3) >>> 0;
  }

  function executeOneInstruction() {
    if (state.halted || state.waitingForInput) return false;
    const op = decodeOpcode();
    state.cycles += 1;
    state.fuelUsed += 1;

    switch (op) {
      case 0x00: // nop
        break;
      case 0x10: // add L1 L2 S1
      case 0x11: // sub
      case 0x12: // mul
      case 0x13: // div
      case 0x14: // mod
      case 0x18: // bitand
      case 0x19: // bitor
      case 0x1a: // bitxor
      case 0x1c: // shiftl
      case 0x1d: // sshiftr
      case 0x1e: { // ushiftr
        const m = readModes(3);
        const a = loadOperand(m[0]);
        const b = loadOperand(m[1]);
        const dst = decodeStoreOperand(m[2]);
        let r = 0;
        if (op === 0x10) r = (a + b) >>> 0;
        else if (op === 0x11) r = (a - b) >>> 0;
        else if (op === 0x12) r = Math.imul(a | 0, b | 0) >>> 0;
        else if (op === 0x13) r = (b | 0) === 0 ? 0 : Math.trunc((a | 0) / (b | 0)) >>> 0;
        else if (op === 0x14) r = (b | 0) === 0 ? 0 : ((a | 0) % (b | 0)) >>> 0;
        else if (op === 0x18) r = (a & b) >>> 0;
        else if (op === 0x19) r = (a | b) >>> 0;
        else if (op === 0x1a) r = (a ^ b) >>> 0;
        else if (op === 0x1c) r = (b >>> 0) >= 32 ? 0 : (a << (b & 31)) >>> 0;
        else if (op === 0x1d) r = (b >>> 0) >= 32 ? ((a | 0) < 0 ? 0xffffffff : 0) : ((a | 0) >> (b & 31)) >>> 0;
        else if (op === 0x1e) r = (b >>> 0) >= 32 ? 0 : (a >>> (b & 31)) >>> 0;
        storeValue(dst.destType, dst.destAddr, r);
        break;
      }
      case 0x15: // neg L1 S1
      case 0x1b: { // bitnot L1 S1
        const m = readModes(2);
        const a = loadOperand(m[0]);
        const dst = decodeStoreOperand(m[1]);
        storeValue(dst.destType, dst.destAddr, op === 0x15 ? (-(a | 0)) >>> 0 : (~a) >>> 0);
        break;
      }
      case 0x20: { // jump L1
        const m = readModes(1);
        doBranch(loadOperand(m[0]));
        break;
      }
      case 0x22: // jz L1 L2
      case 0x23: { // jnz L1 L2
        const m = readModes(2);
        const a = loadOperand(m[0]);
        const off = loadOperand(m[1]);
        if (op === 0x22 ? a === 0 : a !== 0) doBranch(off);
        break;
      }
      case 0x24: // jeq
      case 0x25: // jne
      case 0x26: // jlt
      case 0x27: // jge
      case 0x28: // jgt
      case 0x29: // jle
      case 0x2a: // jltu
      case 0x2b: // jgeu
      case 0x2c: // jgtu
      case 0x2d: { // jleu
        const m = readModes(3);
        const a = loadOperand(m[0]);
        const b = loadOperand(m[1]);
        const off = loadOperand(m[2]);
        let cond = false;
        if (op === 0x24) cond = a === b;
        else if (op === 0x25) cond = a !== b;
        else if (op === 0x26) cond = (a | 0) < (b | 0);
        else if (op === 0x27) cond = (a | 0) >= (b | 0);
        else if (op === 0x28) cond = (a | 0) > (b | 0);
        else if (op === 0x29) cond = (a | 0) <= (b | 0);
        else if (op === 0x2a) cond = (a >>> 0) < (b >>> 0);
        else if (op === 0x2b) cond = (a >>> 0) >= (b >>> 0);
        else if (op === 0x2c) cond = (a >>> 0) > (b >>> 0);
        else if (op === 0x2d) cond = (a >>> 0) <= (b >>> 0);
        if (cond) doBranch(off);
        break;
      }
      case 0x30: { // call L1 L2 S1
        const m = readModes(3);
        const addr = loadOperand(m[0]);
        const argc = loadOperand(m[1]);
        const dst = decodeStoreOperand(m[2]);
        if (!Number.isInteger(argc) || argc < 0 || argc > GLULX_MAX_ARGC) {
          throw new Error("invalid_argc");
        }
        if (state.sp - argc * 4 < state.va) {
          throw new Error("stack_underflow");
        }
        const args = [];
        for (let i = 0; i < argc; i++) args.push(popStk32());
        doCall(addr, args, dst.destType, dst.destAddr);
        break;
      }
      case 0x31: { // return L1
        const m = readModes(1);
        doReturn(loadOperand(m[0]));
        break;
      }
      case 0x40: // copy L1 S1
      case 0x41: // copys
      case 0x42: // copyb
      case 0x44: // sexs
      case 0x45: { // sexb
        const m = readModes(2);
        const a = loadOperand(m[0]);
        const dst = decodeStoreOperand(m[1]);
        let r = a >>> 0;
        if (op === 0x41) r = a & 0xffff;
        else if (op === 0x42) r = a & 0xff;
        else if (op === 0x44) r = ((a << 16) >> 16) >>> 0;
        else if (op === 0x45) r = ((a << 24) >> 24) >>> 0;
        storeValue(dst.destType, dst.destAddr, r);
        break;
      }
      case 0x48: // aload L1 L2 S1
      case 0x49: // aloads
      case 0x4a: // aloadb
      case 0x4b: { // aloadbit
        const m = readModes(3);
        const base = loadOperand(m[0]);
        const idx = loadOperand(m[1]) | 0;
        const dst = decodeStoreOperand(m[2]);
        let r = 0;
        if (op === 0x48) r = readMem32((base + idx * 4) >>> 0);
        else if (op === 0x49) r = readMem16((base + idx * 2) >>> 0);
        else if (op === 0x4a) r = readMem8((base + idx) >>> 0);
        else {
          const byteAddr = (base + Math.floor(idx / 8)) >>> 0;
          const bit = ((idx % 8) + 8) % 8;
          r = (readMem8(byteAddr) >> bit) & 1;
        }
        storeValue(dst.destType, dst.destAddr, r);
        break;
      }
      case 0x4c: // astore L1 L2 L3
      case 0x4d: // astores
      case 0x4e: // astoreb
      case 0x4f: { // astorebit
        const m = readModes(3);
        const base = loadOperand(m[0]);
        const idx = loadOperand(m[1]) | 0;
        const val = loadOperand(m[2]);
        if (op === 0x4c) writeMem32((base + idx * 4) >>> 0, val);
        else if (op === 0x4d) writeMem16((base + idx * 2) >>> 0, val);
        else if (op === 0x4e) writeMem8((base + idx) >>> 0, val);
        else {
          const byteAddr = (base + Math.floor(idx / 8)) >>> 0;
          const bit = ((idx % 8) + 8) % 8;
          const cur = readMem8(byteAddr);
          writeMem8(byteAddr, val ? cur | (1 << bit) : cur & ~(1 << bit));
        }
        break;
      }
      case 0x50: { // stkcount S1
        const m = readModes(1);
        const dst = decodeStoreOperand(m[0]);
        storeValue(dst.destType, dst.destAddr, (state.sp - state.va) / 4);
        break;
      }
      case 0x70: { // streamchar L1
        const m = readModes(1);
        const ch = loadOperand(m[0]) & 0xff;
        if (ch === 10 || ch === 13) appendText("\n");
        else if (ch >= 32 && ch <= 126) appendText(String.fromCharCode(ch));
        break;
      }
      case 0x71: { // streamnum L1
        const m = readModes(1);
        appendText(String(loadOperand(m[0]) | 0));
        break;
      }
      case 0x72: { // streamstr L1
        const m = readModes(1);
        streamStringAt(loadOperand(m[0]));
        break;
      }
      case 0x73: { // streamunichar L1
        const m = readModes(1);
        const cp = loadOperand(m[0]);
        if (cp === 10 || cp === 13) appendText("\n");
        else if (cp >= 32 && cp <= 0x10ffff) appendText(String.fromCodePoint(cp));
        break;
      }
      case 0x100: { // gestalt L1 L2 S1
        const m = readModes(3);
        const sel = loadOperand(m[0]);
        loadOperand(m[1]);
        const dst = decodeStoreOperand(m[2]);
        let r = 0;
        if (sel === 0) r = 0x00030103; // Glulx spec version
        else if (sel === 1) r = 0x00010000; // terp version
        else if (sel === 2) r = 1; // resize mem
        else if (sel === 5) r = 1; // unicode
        storeValue(dst.destType, dst.destAddr, r);
        break;
      }
      case 0x102: { // getmemsize S1
        const m = readModes(1);
        const dst = decodeStoreOperand(m[0]);
        storeValue(dst.destType, dst.destAddr, state.mem.length);
        break;
      }
      case 0x103: { // setmemsize L1 S1
        const m = readModes(2);
        const nextSize = loadOperand(m[0]);
        const dst = decodeStoreOperand(m[1]);
        if (nextSize >= state.extStart && nextSize <= maxMem && (nextSize & 0xff) === 0) {
          const grown = new Uint8Array(nextSize);
          grown.set(state.mem.subarray(0, Math.min(state.mem.length, nextSize)));
          state.mem = grown;
          storeValue(dst.destType, dst.destAddr, 0);
        } else {
          storeValue(dst.destType, dst.destAddr, 1);
        }
        break;
      }
      case 0x104: { // jumpabs L1
        const m = readModes(1);
        state.pc = loadOperand(m[0]) >>> 0;
        break;
      }
      case 0x120: // quit
        state.halted = true;
        break;
      case 0x130: { // glk L1 L2 S1
        const m = readModes(3);
        const selector = loadOperand(m[0]);
        const argc = loadOperand(m[1]);
        const dst = decodeStoreOperand(m[2]);
        if (!Number.isInteger(argc) || argc < 0 || argc > GLULX_MAX_ARGC) {
          throw new Error("invalid_argc");
        }
        if (state.sp - argc * 4 < state.va) {
          throw new Error("stack_underflow");
        }
        const args = [];
        for (let i = 0; i < argc; i++) args.push(popStk32());
        const r = handleGlk(selector, args);
        storeValue(dst.destType, dst.destAddr, r);
        break;
      }
      case 0x148: { // getiosys S1 S2
        const m = readModes(2);
        const d1 = decodeStoreOperand(m[0]);
        const d2 = decodeStoreOperand(m[1]);
        storeValue(d1.destType, d1.destAddr, state.iosysMode);
        storeValue(d2.destType, d2.destAddr, state.iosysRock);
        break;
      }
      case 0x149: { // setiosys L1 L2
        const m = readModes(2);
        state.iosysMode = loadOperand(m[0]);
        state.iosysRock = loadOperand(m[1]);
        break;
      }
      case 0x160: // callf L1 S1
      case 0x161: // callfi L1 L2 S1
      case 0x162: // callfii L1 L2 L3 S1
      case 0x163: { // callfiii L1 L2 L3 L4 S1
        const argc = op - 0x160;
        const m = readModes(argc + 2);
        const addr = loadOperand(m[0]);
        const args = [];
        for (let i = 0; i < argc; i++) args.push(loadOperand(m[1 + i]));
        const dst = decodeStoreOperand(m[1 + argc]);
        doCall(addr, args, dst.destType, dst.destAddr);
        break;
      }
      default:
        throw new Error("unimplemented_opcode");
    }
    return true;
  }

  function runUntilPause() {
    if (!loaded || !state) {
      return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    }
    if (state.halted) {
      return { ok: true, ran: false, code: "halted", frameCount: state.frameCount, frameDirty: false };
    }
    if (state.waitingForInput) {
      return { ok: true, ran: false, code: "waiting_for_input", frameCount: state.frameCount, frameDirty: false };
    }
    const t0 = performance.now();
    state.fuelUsed = 0;
    frameDirty = false;
    try {
      while (!state.halted && !state.waitingForInput) {
        if (state.fuelUsed >= maxFuel) {
          state.halted = true;
          paused = true;
          lastErrorCode = "fuel_exhausted";
          guestMs = performance.now() - t0;
          frameMs = guestMs;
          return {
            ok: false,
            ran: true,
            code: "fuel_exhausted",
            frameCount: state.frameCount,
            frameDirty,
            fuelUsed: state.fuelUsed,
          };
        }
        executeOneInstruction();
      }
    } catch (err) {
      state.halted = true;
      paused = true;
      lastErrorCode = err && err.message ? err.message : "vm_trap";
      guestMs = performance.now() - t0;
      frameMs = guestMs;
      return { ok: false, ran: true, code: lastErrorCode, frameCount: state.frameCount, frameDirty };
    }
    state.frameCount += 1;
    guestMs = performance.now() - t0;
    frameMs = guestMs;
    return {
      ok: true,
      ran: true,
      code: state.halted ? "halted" : "waiting_for_input",
      frameCount: state.frameCount,
      frameDirty,
      fuelUsed: state.fuelUsed,
    };
  }

  function loadStory(bytes) {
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
    const clonedRaw =
      bytes instanceof ArrayBuffer ? new Uint8Array(bytes.slice(0)) : new Uint8Array(bytes);
    const storySlice = clonedRaw.subarray(val.storyOffset, val.storyOffset + val.storyLength);
    const mem = new Uint8Array(val.endMem);
    mem.set(storySlice.subarray(0, Math.min(storySlice.length, val.endMem)));

    const prevState = state;
    const nextState = {
      mem,
      ramStart: val.ramStart,
      extStart: val.extStart,
      stack: new Uint8Array(val.stackSize),
      sp: 0,
      fp: 0,
      localsPos: 0,
      va: 0,
      pc: val.startFunc,
      callDepth: 0,
      iosysMode: 2, // Glk by default for clean mediated output
      iosysRock: 0,
      nextWinId: 1,
      windows: [],
      activeWin: 0,
      activeStream: 0,
      lineRequest: null,
      pendingSelectAddr: 0,
      waitingForInput: false,
      halted: false,
      textOutput: "",
      inputHistory: [],
      glkDenials: 0,
      glkDenialsBySelector: Object.create(null),
      frameCount: 0,
      cycles: 0,
      fuelUsed: 0,
    };
    state = nextState;
    try {
      enterFunction(val.startFunc, []);
    } catch (err) {
      state = prevState;
      const code = err && err.message ? err.message : "invalid_start_function";
      lastErrorCode = code;
      return { ok: false, code, reason: `Glulx STARTFUNC failed: ${code}` };
    }

    pinnedRawBytes = clonedRaw;
    loadedSha256 = val.digest;
    loaded = true;
    paused = false;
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
    };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) =>
      validateGlulxStory(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        maxMemoryBytes: descriptor.limits.maxMemoryBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const res = loadStory(bytes);
      if (res.ok) {
        loadedCartId =
          typeof meta.cartId === "string" && meta.cartId.trim()
            ? meta.cartId.trim()
            : `${descriptor.systemId}/custom`;
      }
      return res;
    },
    runFrame() {
      if (paused && loaded && state) {
        return { ok: true, ran: false, frameCount: state.frameCount, frameDirty: false };
      }
      return runUntilPause();
    },
    step() {
      return runUntilPause();
    },
    tickTimer() {
      if (!loaded || !state) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: state.frameCount };
    },
    setInput() {},
    keyDown() {
      return false;
    },
    keyUp() {
      return false;
    },
    sendText(line) {
      if (!loaded || !state) {
        return { ok: false, code: "not_loaded", reason: "no Glulx story loaded" };
      }
      if (typeof line !== "string") {
        return { ok: false, code: "invalid_input", reason: "text input must be a string" };
      }
      if (paused) {
        return { ok: false, code: "paused", reason: "VM is paused" };
      }
      if (!state.waitingForInput) {
        return { ok: false, code: "not_waiting", reason: "VM is not awaiting Glk input" };
      }
      const clean = line.replace(/\r?\n/g, "");
      if (state.inputHistory.length >= GLULX_MAX_INPUT_HISTORY) state.inputHistory.shift();
      state.inputHistory.push(clean.slice(0, GLULX_MAX_INPUT_LINE_CHARS));

      let written = 0;
      if (state.lineRequest) {
        const { bufAddr, maxLen } = state.lineRequest;
        written = Math.max(0, Math.min(clean.length, maxLen, state.mem.length - bufAddr));
        for (let i = 0; i < written; i++) {
          writeMem8(bufAddr + i, clean.charCodeAt(i) & 0xff);
        }
        if (state.pendingSelectAddr !== 0) {
          writeMem32(state.pendingSelectAddr, 3); // evtype_LineInput
          writeMem32(state.pendingSelectAddr + 4, state.lineRequest.win);
          writeMem32(state.pendingSelectAddr + 8, written);
          writeMem32(state.pendingSelectAddr + 12, 0);
        }
        state.lineRequest = null;
      }
      appendText(clean.slice(0, GLULX_MAX_INPUT_LINE_CHARS) + "\n");
      state.pendingSelectAddr = 0;
      state.waitingForInput = false;
      return runUntilPause();
    },
    getFrame() {
      renderTextPreview(rgbaOut, state ? state.textOutput : "", GLULX_PREVIEW_WIDTH, GLULX_PREVIEW_HEIGHT);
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
      if (!pinnedRawBytes) {
        return { ok: false, code: "not_loaded", reason: "no story pinned to reset" };
      }
      return loadStory(pinnedRawBytes);
    },
    eject() {
      state = null;
      pinnedRawBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loaded = false;
      paused = false;
      frameDirty = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active Glulx story to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          memBase64: bytesToBase64(state.mem),
          stackBase64: bytesToBase64(state.stack),
          sp: state.sp,
          fp: state.fp,
          localsPos: state.localsPos,
          va: state.va,
          pc: state.pc,
          callDepth: state.callDepth,
          iosysMode: state.iosysMode,
          iosysRock: state.iosysRock,
          nextWinId: state.nextWinId,
          windows: [...state.windows],
          activeWin: state.activeWin,
          activeStream: state.activeStream,
          lineRequest: state.lineRequest ? { ...state.lineRequest } : null,
          pendingSelectAddr: state.pendingSelectAddr,
          waitingForInput: state.waitingForInput,
          halted: state.halted,
          textOutput: state.textOutput,
          inputHistory: [...state.inputHistory],
          frameCount: state.frameCount,
          cycles: state.cycles,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !state || !loadedSha256) {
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
        typeof p.memBase64 !== "string" ||
        typeof p.stackBase64 !== "string" ||
        !Number.isInteger(p.pc) ||
        !Number.isInteger(p.sp) ||
        !Number.isInteger(p.fp) ||
        !Number.isInteger(p.localsPos) ||
        !Number.isInteger(p.va) ||
        !Number.isInteger(p.callDepth) ||
        !Number.isInteger(p.iosysMode) ||
        !Number.isInteger(p.iosysRock) ||
        !Number.isInteger(p.nextWinId) ||
        !Number.isInteger(p.activeWin) ||
        !Number.isInteger(p.activeStream) ||
        !Number.isInteger(p.pendingSelectAddr) ||
        !Array.isArray(p.windows) ||
        !p.windows.every((w) => Number.isInteger(w) && w >= 0) ||
        typeof p.textOutput !== "string" ||
        !Array.isArray(p.inputHistory) ||
        !p.inputHistory.every((h) => typeof h === "string") ||
        typeof p.waitingForInput !== "boolean" ||
        typeof p.halted !== "boolean" ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        (p.cycles !== undefined && (!Number.isInteger(p.cycles) || p.cycles < 0)) ||
        typeof p.paused !== "boolean"
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Glulx save payload invalid" };
      }
      let nextMem, nextStack;
      try {
        nextMem = base64ToBytes(p.memBase64);
        nextStack = base64ToBytes(p.stackBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in Glulx save payload" };
      }
      if (
        nextMem.length < state.extStart ||
        nextMem.length > maxMem ||
        (nextMem.length & 0xff) !== 0 ||
        nextStack.length !== state.stack.length
      ) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "Glulx save buffer size mismatch" };
      }
      const lineReqValid =
        p.lineRequest === null ||
        p.lineRequest === undefined ||
        (typeof p.lineRequest === "object" &&
          !Array.isArray(p.lineRequest) &&
          Number.isInteger(p.lineRequest.win) &&
          p.lineRequest.win >= 0 &&
          Number.isInteger(p.lineRequest.bufAddr) &&
          p.lineRequest.bufAddr >= 0 &&
          p.lineRequest.bufAddr <= nextMem.length &&
          Number.isInteger(p.lineRequest.maxLen) &&
          p.lineRequest.maxLen >= 0);
      if (
        p.pc < 0 ||
        p.pc >= nextMem.length ||
        p.fp < 0 ||
        p.fp > nextStack.length ||
        (p.fp & 3) !== 0 ||
        (p.callDepth >= 2 && p.fp < 16) ||
        p.localsPos < p.fp ||
        p.localsPos > nextStack.length ||
        (p.localsPos & 3) !== 0 ||
        p.va < p.localsPos ||
        p.va > p.sp ||
        (p.va & 3) !== 0 ||
        p.sp > nextStack.length ||
        (p.sp & 3) !== 0 ||
        p.callDepth < 0 ||
        p.callDepth > GLULX_MAX_CALL_DEPTH ||
        p.iosysMode < 0 ||
        p.nextWinId < 1 ||
        p.activeWin < 0 ||
        p.activeStream < 0 ||
        p.pendingSelectAddr < 0 ||
        p.pendingSelectAddr > nextMem.length ||
        p.windows.length > GLULX_MAX_WINDOWS ||
        !lineReqValid
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Glulx save registers out of bounds" };
      }
      // Atomic commit after all validation passes.
      state.mem = nextMem;
      state.stack.set(nextStack);
      state.sp = p.sp;
      state.fp = p.fp;
      state.localsPos = p.localsPos;
      state.va = p.va;
      state.pc = p.pc >>> 0;
      state.callDepth = p.callDepth;
      state.iosysMode = p.iosysMode;
      state.iosysRock = p.iosysRock;
      state.nextWinId = p.nextWinId;
      state.windows = [...p.windows];
      state.activeWin = p.activeWin;
      state.activeStream = p.activeStream;
      state.lineRequest = p.lineRequest
        ? { win: p.lineRequest.win, bufAddr: p.lineRequest.bufAddr, maxLen: p.lineRequest.maxLen }
        : null;
      state.pendingSelectAddr = p.pendingSelectAddr;
      state.waitingForInput = p.waitingForInput;
      state.halted = p.halted;
      state.textOutput = p.textOutput.slice(-GLULX_MAX_OUTPUT_CHARS);
      state.inputHistory = p.inputHistory
        .slice(-GLULX_MAX_INPUT_HISTORY)
        .map((h) => h.slice(0, GLULX_MAX_INPUT_LINE_CHARS));
      state.frameCount = p.frameCount;
      state.cycles = Number.isInteger(p.cycles) ? p.cycles : 0;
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
        executionTier: "browser-js-interpreter",
        frameCount: state ? state.frameCount : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs: 0,
        renderMs: 0,
        budgetMs: 0,
        budgetMisses: 0,
        fuelUsed: state ? state.fuelUsed : 0,
        memBytes: state ? state.mem.length + state.stack.length : 0,
        cycles: state ? state.cycles : 0,
        pc: state ? state.pc : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !state || state.halted || paused,
        frameDirty,
        audioEvents: 0,
        paused,
        loaded,
        stepMode: "turn",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getTextOutput: () => (state ? state.textOutput : ""),
    getInputHistory: () => Object.freeze(state ? [...state.inputHistory] : []),
    isWaitingForInput: () => Boolean(state && state.waitingForInput),
    getGlkDenials: () =>
      state
        ? Object.freeze({
            total: state.glkDenials,
            bySelector: Object.freeze({ ...state.glkDenialsBySelector }),
          })
        : Object.freeze({ total: 0, bySelector: Object.freeze({}) }),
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
          regions: [],
        };
      }
      const memLen = state.mem.length;
      const ramStart = Math.min(state.ramStart, memLen);
      return {
        pc: state.pc,
        sp: state.sp,
        registers: {
          SP: state.sp,
          FP: state.fp,
          VA: state.va,
          localsPos: state.localsPos,
          callDepth: state.callDepth,
          ramStart: state.ramStart,
          iosysMode: state.iosysMode,
          activeWin: state.activeWin,
        },
        flags: {
          waitingForInput: state.waitingForInput,
          halted: state.halted,
          paused,
        },
        cycleCount: state.cycles,
        frameCount: state.frameCount,
        memorySize: memLen,
        regions: [
          { name: "rom", offset: 0, size: ramStart },
          { name: "ram", offset: ramStart, size: Math.max(0, memLen - ramStart) },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const totalSize = state.mem.length;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return state.mem.slice(start, end);
    },
    getVramSnapshot() {
      return {
        width: GLULX_PREVIEW_WIDTH,
        height: GLULX_PREVIEW_HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "glulx",
    "Glulx",
    GLULX_SYSTEM_DESCRIPTOR,
  );
  return createGlulxAdapter(descriptor);
}
