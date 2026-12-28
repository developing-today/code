// Clean-room bounded Z-machine (v3/v5/v8) adapter (Contract #3, Epic #31813, #31698).
//
// Implemented strictly from the public Z-Machine Standards Document 1.1
// (https://inform-fiction.org/zmachine/standards/z1point1/).
// Zero GPL Frotz code and zero commercial Infocom story files.
// Supports versions 3, 5, and 8; fails closed on v1/v2/v4/v6/v7 and others.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const ZM_SUPPORTED_VERSIONS = Object.freeze([3, 5, 8]);
export const ZM_MAX_ROM_BYTES = 524_288;
export const ZM_MAX_MEMORY_BYTES = 524_288;
export const ZM_DEFAULT_FUEL_PER_TURN = 100_000;
export const ZM_MAX_CALL_DEPTH = 64;
export const ZM_MAX_EVAL_STACK = 1024;
export const ZM_MAX_OUTPUT_CHARS = 65_536;
export const ZM_MAX_INPUT_HISTORY = 256;
export const ZM_MAX_INPUT_LINE_CHARS = 1024;
export const ZM_PREVIEW_WIDTH = 320;
export const ZM_PREVIEW_HEIGHT = 200;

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
      "Clean-room Z-Machine 1.1 text-stream subset supporting v3, v5, and v8 only (fail-closed on v1/v2/v4/v6/v7; audio omitted). Turn-stepped story VM only; not an ID/Roc app platform.",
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
    upstreamUrl: "https://inform-fiction.org/zmachine/standards/z1point1/",
    revision: "clean-room-spec-v1",
    noticesPath: "pkgs/id-explorer/platforms/notices/zmachine.json",
  },
  cabinetRoute: "/try/system/zmachine/",
});

const A0 = "abcdefghijklmnopqrstuvwxyz";
const A1 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const A2 = " \n0123456789.,!?_#'\"/\\-:()";

// Minimal clean-room 5x7 uppercase glyph strokes for text-stream RGBA preview.
const PREVIEW_FONT = Object.freeze({
  " ": [0, 0, 0, 0, 0, 0, 0],
  "!": [4, 4, 4, 4, 4, 0, 4],
  ",": [0, 0, 0, 0, 4, 4, 8],
  "-": [0, 0, 0, 31, 0, 0, 0],
  ".": [0, 0, 0, 0, 0, 12, 12],
  "/": [1, 2, 4, 8, 16, 0, 0],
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
  // Dark slate terminal background (#0f172a), amber/light foreground (#e2e8f0).
  for (let i = 0; i < rgba.length; i += 4) {
    rgba[i] = 0x0f;
    rgba[i + 1] = 0x17;
    rgba[i + 2] = 0x2a;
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
    for (let i = 0; i < rawLine.length; i += cols) {
      wrapped.push(rawLine.slice(i, i + cols));
    }
  }
  const visible = wrapped.slice(Math.max(0, wrapped.length - rows));
  for (let r = 0; r < visible.length; r++) {
    const line = visible[r].toUpperCase();
    const y0 = 4 + r * 9;
    for (let c = 0; c < line.length; c++) {
      const ch = line[c];
      const glyph = PREVIEW_FONT[ch];
      if (!glyph) continue;
      const x0 = 4 + c * 6;
      for (let gy = 0; gy < 7; gy++) {
        const rowBits = glyph[gy];
        const py = y0 + gy;
        if (py >= height) break;
        for (let gx = 0; gx < 5; gx++) {
          if ((rowBits >> (4 - gx)) & 1) {
            const px = x0 + gx;
            if (px >= width) continue;
            const idx = (py * width + px) * 4;
            rgba[idx] = 0xe2;
            rgba[idx + 1] = 0xe8;
            rgba[idx + 2] = 0xf0;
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
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function readU16BE(bytes, addr) {
  return ((bytes[addr] << 8) | bytes[addr + 1]) & 0xffff;
}

function writeU16BE(bytes, addr, val) {
  bytes[addr] = (val >> 8) & 0xff;
  bytes[addr + 1] = val & 0xff;
}

function toI16(v) {
  const u = v & 0xffff;
  return u >= 0x8000 ? u - 0x10000 : u;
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
  let bytes;
  if (input instanceof Uint8Array) {
    bytes = input;
  } else if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else {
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

function encodeZword(word, version) {
  const maxChars = version === 3 ? 6 : 9;
  const wordCount = version === 3 ? 2 : 3;
  const zchars = [];
  for (let i = 0; i < word.length && zchars.length < maxChars; i++) {
    const ch = word[i].toLowerCase();
    const a0 = A0.indexOf(ch);
    if (a0 >= 0) {
      zchars.push(a0 + 6);
      continue;
    }
    const a2 = A2.indexOf(ch);
    if (a2 >= 2) {
      if (zchars.length + 2 > maxChars) break;
      zchars.push(5, a2 + 6);
      continue;
    }
    if (zchars.length + 4 > maxChars) break;
    const code = ch.charCodeAt(0) & 0x3ff;
    zchars.push(5, 6, (code >> 5) & 0x1f, code & 0x1f);
  }
  while (zchars.length < maxChars) zchars.push(5);
  const out = [];
  for (let w = 0; w < wordCount; w++) {
    const c0 = zchars[w * 3] & 0x1f;
    const c1 = zchars[w * 3 + 1] & 0x1f;
    const c2 = zchars[w * 3 + 2] & 0x1f;
    const endBit = w === wordCount - 1 ? 0x8000 : 0;
    out.push(endBit | (c0 << 10) | (c1 << 5) | c2);
  }
  return out;
}

export function createZmachineAdapter(systemDescriptor = ZMACHINE_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "zmachine", "Z-machine");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(ZM_PREVIEW_WIDTH * ZM_PREVIEW_HEIGHT * 4);

  let state = null;
  let pinnedStoryBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let lastErrorCode = null;
  let frameDirty = false;

  function initState(bytes, version) {
    const mem = new Uint8Array(bytes);
    const staticMemBase = readU16BE(mem, 0x0e);
    const dictAddr = readU16BE(mem, 0x08);
    const objTableAddr = readU16BE(mem, 0x0a);
    const globalsAddr = readU16BE(mem, 0x0c);
    const abbrevAddr = readU16BE(mem, 0x18);
    const initialPc = readU16BE(mem, 0x06);

    // Advertise clean-room capability flags: no sound, no split screen graphics.
    if (version === 3) {
      mem[0x01] = (mem[0x01] | 0x20) & ~0x40;
    } else {
      mem[0x01] = mem[0x01] & ~0x10;
    }
    mem[0x1e] = 6; // interpreter number (IBM PC generic)
    mem[0x1f] = 0x41; // 'A'

    return {
      version,
      mem,
      staticMemBase,
      dictAddr,
      objTableAddr,
      globalsAddr,
      abbrevAddr,
      pc: initialPc,
      stack: [],
      frames: [],
      rngState: 0x12345678,
      textOutput: "",
      inputHistory: [],
      waitingForInput: false,
      readState: null,
      halted: false,
      frameCount: 0,
      cycles: 0,
      fuelUsed: 0,
    };
  }

  function packedMult() {
    if (state.version === 3) return 2;
    if (state.version === 5) return 4;
    return 8;
  }

  function appendText(s) {
    if (!s) return;
    state.textOutput += s;
    if (state.textOutput.length > ZM_MAX_OUTPUT_CHARS) {
      state.textOutput = state.textOutput.slice(state.textOutput.length - ZM_MAX_OUTPUT_CHARS);
    }
    frameDirty = true;
  }

  function readByte(addr) {
    const a = addr >>> 0;
    if (a >= state.mem.length) return 0;
    return state.mem[a];
  }

  function readWord(addr) {
    const a = addr >>> 0;
    if (a + 1 >= state.mem.length) return 0;
    return ((state.mem[a] << 8) | state.mem[a + 1]) & 0xffff;
  }

  function writeByte(addr, val) {
    const a = addr >>> 0;
    if (a >= state.staticMemBase || a >= state.mem.length) return;
    state.mem[a] = val & 0xff;
  }

  function writeWord(addr, val) {
    const a = addr >>> 0;
    if (a + 1 >= state.staticMemBase || a + 1 >= state.mem.length) return;
    state.mem[a] = (val >> 8) & 0xff;
    state.mem[a + 1] = val & 0xff;
  }

  function pushEval(val) {
    if (state.stack.length >= ZM_MAX_EVAL_STACK) {
      throw new Error("eval_stack_overflow");
    }
    state.stack.push(val & 0xffff);
  }

  function popEval() {
    const frameBase = state.frames.length > 0 ? state.frames[state.frames.length - 1].stackBase : 0;
    if (state.stack.length <= frameBase) {
      return 0;
    }
    return state.stack.pop() & 0xffff;
  }

  function getVar(num, peek = false) {
    const v = num & 0xff;
    if (v === 0) {
      if (peek) {
        const frameBase = state.frames.length > 0 ? state.frames[state.frames.length - 1].stackBase : 0;
        return state.stack.length > frameBase ? state.stack[state.stack.length - 1] & 0xffff : 0;
      }
      return popEval();
    }
    if (v <= 0x0f) {
      if (state.frames.length === 0) return 0;
      const locals = state.frames[state.frames.length - 1].locals;
      return (v - 1 < locals.length ? locals[v - 1] : 0) & 0xffff;
    }
    return readWord(state.globalsAddr + (v - 0x10) * 2);
  }

  function setVar(num, val, replaceTop = false) {
    const v = num & 0xff;
    const masked = val & 0xffff;
    if (v === 0) {
      if (replaceTop) {
        const frameBase = state.frames.length > 0 ? state.frames[state.frames.length - 1].stackBase : 0;
        if (state.stack.length > frameBase) {
          state.stack[state.stack.length - 1] = masked;
        } else {
          pushEval(masked);
        }
      } else {
        pushEval(masked);
      }
      return;
    }
    if (v <= 0x0f) {
      if (state.frames.length === 0) return;
      const locals = state.frames[state.frames.length - 1].locals;
      if (v - 1 < locals.length) locals[v - 1] = masked;
      return;
    }
    writeWord(state.globalsAddr + (v - 0x10) * 2, masked);
  }

  function storeResult(val) {
    const target = readByte(state.pc);
    state.pc += 1;
    setVar(target, val);
  }

  function doBranch(cond) {
    const b1 = readByte(state.pc);
    state.pc += 1;
    const branchOnTrue = (b1 & 0x80) !== 0;
    let offset;
    if ((b1 & 0x40) !== 0) {
      offset = b1 & 0x3f;
    } else {
      const b2 = readByte(state.pc);
      state.pc += 1;
      let raw = ((b1 & 0x3f) << 8) | b2;
      if (raw & 0x2000) raw -= 0x4000;
      offset = raw;
    }
    if (Boolean(cond) === branchOnTrue) {
      if (offset === 0) {
        doReturn(0);
      } else if (offset === 1) {
        doReturn(1);
      } else {
        state.pc = (state.pc + offset - 2) >>> 0;
      }
    }
  }

  function doCall(packedAddr, args, storeVar) {
    if (packedAddr === 0) {
      if (storeVar !== null) setVar(storeVar, 0);
      return;
    }
    if (state.frames.length >= ZM_MAX_CALL_DEPTH) {
      throw new Error("call_stack_overflow");
    }
    const addr = packedAddr * packedMult();
    if (addr >= state.mem.length) {
      throw new Error("invalid_call_address");
    }
    const numLocals = readByte(addr);
    let cursor = addr + 1;
    const locals = [];
    for (let i = 0; i < numLocals && i < 15; i++) {
      if (state.version === 3) {
        locals.push(readWord(cursor));
        cursor += 2;
      } else {
        locals.push(0);
      }
    }
    for (let i = 0; i < args.length && i < locals.length; i++) {
      locals[i] = args[i] & 0xffff;
    }
    state.frames.push({
      returnPc: state.pc,
      storeVar,
      stackBase: state.stack.length,
      locals,
      argCount: args.length,
    });
    state.pc = cursor;
  }

  function doReturn(val) {
    if (state.frames.length === 0) {
      state.halted = true;
      return;
    }
    const frame = state.frames.pop();
    state.stack.length = frame.stackBase;
    state.pc = frame.returnPc;
    if (frame.storeVar !== null) {
      setVar(frame.storeVar, val);
    }
  }

  function decodeZString(startAddr, depth = 0, budget = { remaining: 4096 }) {
    if (depth > 4 || budget.remaining <= 0) return { text: "", endAddr: startAddr };
    const zchars = [];
    let addr = startAddr;
    let guard = 0;
    while (addr + 1 < state.mem.length && guard < 1024 && budget.remaining > 0) {
      const w = readWord(addr);
      addr += 2;
      budget.remaining -= 1;
      zchars.push((w >> 10) & 0x1f, (w >> 5) & 0x1f, w & 0x1f);
      if (w & 0x8000) break;
      guard += 1;
    }
    let out = "";
    let alpha = 0;
    let i = 0;
    while (i < zchars.length && out.length < ZM_MAX_OUTPUT_CHARS) {
      const c = zchars[i++];
      if (c === 0) {
        out += " ";
        alpha = 0;
      } else if (c >= 1 && c <= 3) {
        if (i >= zchars.length) break;
        const idx = 32 * (c - 1) + zchars[i++];
        if (state.abbrevAddr !== 0 && budget.remaining > 0) {
          budget.remaining -= 1;
          const abAddr = readWord(state.abbrevAddr + idx * 2) * 2;
          out += decodeZString(abAddr, depth + 1, budget).text;
        }
        alpha = 0;
      } else if (c === 4) {
        alpha = 1;
      } else if (c === 5) {
        alpha = 2;
      } else if (c === 6 && alpha === 2) {
        if (i + 1 >= zchars.length) break;
        const code = (zchars[i] << 5) | zchars[i + 1];
        i += 2;
        if (code === 13) out += "\n";
        else if (code >= 32 && code <= 126) out += String.fromCharCode(code);
        alpha = 0;
      } else if (c >= 6 && c <= 31) {
        const table = alpha === 0 ? A0 : alpha === 1 ? A1 : A2;
        out += table[c - 6] || "";
        alpha = 0;
      }
    }
    return { text: out, endAddr: addr };
  }

  function objAddr(obj) {
    if (obj <= 0 || state.objTableAddr === 0) return 0;
    if (state.version === 3) {
      return state.objTableAddr + 62 + (obj - 1) * 9;
    }
    return state.objTableAddr + 126 + (obj - 1) * 14;
  }

  function objGetParent(obj) {
    const a = objAddr(obj);
    if (!a) return 0;
    return state.version === 3 ? readByte(a + 4) : readWord(a + 6);
  }
  function objSetParent(obj, val) {
    const a = objAddr(obj);
    if (!a) return;
    if (state.version === 3) writeByte(a + 4, val);
    else writeWord(a + 6, val);
  }
  function objGetSibling(obj) {
    const a = objAddr(obj);
    if (!a) return 0;
    return state.version === 3 ? readByte(a + 5) : readWord(a + 8);
  }
  function objSetSibling(obj, val) {
    const a = objAddr(obj);
    if (!a) return;
    if (state.version === 3) writeByte(a + 5, val);
    else writeWord(a + 8, val);
  }
  function objGetChild(obj) {
    const a = objAddr(obj);
    if (!a) return 0;
    return state.version === 3 ? readByte(a + 6) : readWord(a + 10);
  }
  function objSetChild(obj, val) {
    const a = objAddr(obj);
    if (!a) return;
    if (state.version === 3) writeByte(a + 6, val);
    else writeWord(a + 10, val);
  }
  function objPropTable(obj) {
    const a = objAddr(obj);
    if (!a) return 0;
    return state.version === 3 ? readWord(a + 7) : readWord(a + 12);
  }
  function objTestAttr(obj, attr) {
    const a = objAddr(obj);
    const maxAttr = state.version === 3 ? 32 : 48;
    if (!a || attr < 0 || attr >= maxAttr) return false;
    return (readByte(a + (attr >> 3)) & (0x80 >> (attr & 7))) !== 0;
  }
  function objSetAttr(obj, attr, on) {
    const a = objAddr(obj);
    const maxAttr = state.version === 3 ? 32 : 48;
    if (!a || attr < 0 || attr >= maxAttr) return;
    const byteAddr = a + (attr >> 3);
    const mask = 0x80 >> (attr & 7);
    const cur = readByte(byteAddr);
    writeByte(byteAddr, on ? cur | mask : cur & ~mask);
  }

  function objRemove(obj) {
    const parent = objGetParent(obj);
    if (parent === 0) return;
    const first = objGetChild(parent);
    if (first === obj) {
      objSetChild(parent, objGetSibling(obj));
    } else {
      let cur = first;
      let guard = 0;
      while (cur !== 0 && guard < 1024) {
        const next = objGetSibling(cur);
        if (next === obj) {
          objSetSibling(cur, objGetSibling(obj));
          break;
        }
        cur = next;
        guard += 1;
      }
    }
    objSetParent(obj, 0);
    objSetSibling(obj, 0);
  }

  function readPropEntry(addr) {
    const sizeByte = readByte(addr);
    if (sizeByte === 0) return { propNum: 0, len: 0, dataAddr: addr, nextAddr: addr };
    if (state.version === 3) {
      const propNum = sizeByte & 0x1f;
      const len = (sizeByte >> 5) + 1;
      return { propNum, len, dataAddr: addr + 1, nextAddr: addr + 1 + len };
    }
    const propNum = sizeByte & 0x3f;
    if ((sizeByte & 0x80) !== 0) {
      const b2 = readByte(addr + 1);
      const len = (b2 & 0x3f) === 0 ? 64 : b2 & 0x3f;
      return { propNum, len, dataAddr: addr + 2, nextAddr: addr + 2 + len };
    }
    const len = (sizeByte & 0x40) !== 0 ? 2 : 1;
    return { propNum, len, dataAddr: addr + 1, nextAddr: addr + 1 + len };
  }

  function objFirstProp(obj) {
    const pt = objPropTable(obj);
    if (!pt) return 0;
    return pt + 1 + readByte(pt) * 2;
  }

  function findProp(obj, propNum) {
    let addr = objFirstProp(obj);
    if (!addr) return null;
    for (let i = 0; i < 64; i++) {
      const e = readPropEntry(addr);
      if (e.propNum === 0) return null;
      if (e.propNum === propNum) return e;
      if (e.propNum < propNum) return null;
      addr = e.nextAddr;
    }
    return null;
  }

  function getPropValue(obj, propNum) {
    const e = findProp(obj, propNum);
    if (!e) {
      return readWord(state.objTableAddr + (propNum - 1) * 2);
    }
    return e.len === 1 ? readByte(e.dataAddr) : readWord(e.dataAddr);
  }

  function getPropLen(dataAddr) {
    if (dataAddr === 0) return 0;
    const prev = readByte(dataAddr - 1);
    if (state.version === 3) return (prev >> 5) + 1;
    if (prev & 0x80) return (prev & 0x3f) === 0 ? 64 : prev & 0x3f;
    return (prev & 0x40) !== 0 ? 2 : 1;
  }

  function dictLookup(word, dictAddr) {
    const d = dictAddr || state.dictAddr;
    if (!d) return 0;
    const numSep = readByte(d);
    const entryLen = readByte(d + 1 + numSep);
    const numEntriesRaw = toI16(readWord(d + 2 + numSep));
    const numEntries = Math.abs(numEntriesRaw);
    const firstEntry = d + 4 + numSep;
    const encoded = encodeZword(word, state.version);
    for (let i = 0; i < numEntries; i++) {
      const ea = firstEntry + i * entryLen;
      let match = true;
      for (let w = 0; w < encoded.length; w++) {
        if (readWord(ea + w * 2) !== encoded[w]) {
          match = false;
          break;
        }
      }
      if (match) return ea;
    }
    return 0;
  }

  function tokenise(textBuf, parseBuf, dictAddr = 0, flag = false) {
    if (!parseBuf) return;
    const d = dictAddr || state.dictAddr;
    const numSep = d ? readByte(d) : 0;
    const seps = new Set();
    for (let i = 0; i < numSep; i++) seps.add(String.fromCharCode(readByte(d + 1 + i)));

    const maxTokens = readByte(parseBuf);
    const startOffset = state.version === 3 ? 1 : 2;
    const textLen =
      state.version === 3
        ? (() => {
            let n = 0;
            while (textBuf + 1 + n < state.staticMemBase && readByte(textBuf + 1 + n) !== 0 && n < 255) n++;
            return n;
          })()
        : readByte(textBuf + 1);

    let line = "";
    for (let i = 0; i < textLen; i++) {
      line += String.fromCharCode(readByte(textBuf + startOffset + i));
    }

    const tokens = [];
    let i = 0;
    while (i < line.length && tokens.length < maxTokens) {
      while (i < line.length && line[i] === " ") i++;
      if (i >= line.length) break;
      if (seps.has(line[i])) {
        tokens.push({ word: line[i], pos: i });
        i += 1;
        continue;
      }
      const begin = i;
      while (i < line.length && line[i] !== " " && !seps.has(line[i])) i++;
      tokens.push({ word: line.slice(begin, i), pos: begin });
    }

    writeByte(parseBuf + 1, tokens.length);
    for (let t = 0; t < tokens.length; t++) {
      const tok = tokens[t];
      const ea = dictLookup(tok.word, d);
      const slot = parseBuf + 2 + t * 4;
      if (!flag || ea !== 0) {
        writeWord(slot, ea);
      }
      writeByte(slot + 2, tok.word.length);
      writeByte(slot + 3, startOffset + tok.pos);
    }
  }

  function nextRandom(range) {
    if (range <= 0) {
      state.rngState = range === 0 ? 0x12345678 : (Math.abs(range) >>> 0) || 1;
      return 0;
    }
    let x = state.rngState >>> 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    state.rngState = x >>> 0;
    return (state.rngState % range) + 1;
  }

  function readOperandsFromTypes(typeByte, out) {
    for (let i = 3; i >= 0; i--) {
      const t = (typeByte >> (i * 2)) & 0x03;
      if (t === 3) break;
      if (t === 0) {
        out.push(readWord(state.pc));
        state.pc += 2;
      } else if (t === 1) {
        out.push(readByte(state.pc));
        state.pc += 1;
      } else {
        out.push(getVar(readByte(state.pc)));
        state.pc += 1;
      }
    }
  }

  function executeOneInstruction() {
    if (state.halted || state.waitingForInput) return false;
    const op = readByte(state.pc);
    state.pc += 1;
    state.cycles += 1;
    state.fuelUsed += 1;

    // Extended (v5+): 0xbe
    if (op === 0xbe && state.version >= 5) {
      const extOp = readByte(state.pc);
      state.pc += 1;
      const types = readByte(state.pc);
      state.pc += 1;
      const args = [];
      readOperandsFromTypes(types, args);
      const a = args[0] ?? 0;
      const b = args[1] ?? 0;
      switch (extOp) {
        case 0: // save
        case 1: // restore
          storeResult(0);
          break;
        case 2: { // log_shift
          const places = toI16(b);
          let res;
          if (places >= 16 || places <= -16) {
            res = 0;
          } else if (places >= 0) {
            res = (a << places) & 0xffff;
          } else {
            res = ((a & 0xffff) >>> -places) & 0xffff;
          }
          storeResult(res);
          break;
        }
        case 3: { // art_shift
          const places = toI16(b);
          let res;
          if (places >= 16) {
            res = 0;
          } else if (places <= -16) {
            res = toI16(a) < 0 ? 0xffff : 0;
          } else if (places >= 0) {
            res = (a << places) & 0xffff;
          } else {
            res = (toI16(a) >> -places) & 0xffff;
          }
          storeResult(res);
          break;
        }
        case 4: // set_font
          storeResult(0);
          break;
        case 9: // save_undo
        case 10: // restore_undo
          storeResult(0xffff);
          break;
        default:
          break;
      }
      return true;
    }

    // Variable form: 0xc0..0xff
    if (op >= 0xc0) {
      const isVar = (op & 0x20) !== 0;
      const num = op & 0x1f;
      const doubleTypes = isVar && (num === 12 || num === 26);
      const t1 = readByte(state.pc);
      state.pc += 1;
      const t2 = doubleTypes ? readByte(state.pc++) : 0xff;
      const args = [];
      readOperandsFromTypes(t1, args);
      if (doubleTypes) readOperandsFromTypes(t2, args);
      if (!isVar) {
        exec2OP(num, args);
      } else {
        execVAR(num, args);
      }
      return true;
    }

    // Short form: 0x80..0xbf
    if (op >= 0x80) {
      const opType = (op >> 4) & 0x03;
      const num = op & 0x0f;
      if (opType === 3) {
        exec0OP(num);
      } else {
        const arg =
          opType === 0
            ? (() => {
                const v = readWord(state.pc);
                state.pc += 2;
                return v;
              })()
            : opType === 1
            ? readByte(state.pc++)
            : getVar(readByte(state.pc++));
        exec1OP(num, arg);
      }
      return true;
    }

    // Long form (2OP): 0x00..0x7f
    const num = op & 0x1f;
    const a = (op & 0x40) === 0 ? readByte(state.pc++) : getVar(readByte(state.pc++));
    const b = (op & 0x20) === 0 ? readByte(state.pc++) : getVar(readByte(state.pc++));
    exec2OP(num, [a, b]);
    return true;
  }

  function exec2OP(num, args) {
    const a = args[0] ?? 0;
    const b = args[1] ?? 0;
    switch (num) {
      case 1: // je
        doBranch(args.slice(1).some((x) => x === a));
        break;
      case 2: // jl
        doBranch(toI16(a) < toI16(b));
        break;
      case 3: // jg
        doBranch(toI16(a) > toI16(b));
        break;
      case 4: { // dec_chk
        const next = (toI16(getVar(a, true)) - 1) & 0xffff;
        setVar(a, next, a === 0);
        doBranch(toI16(next) < toI16(b));
        break;
      }
      case 5: { // inc_chk
        const next = (toI16(getVar(a, true)) + 1) & 0xffff;
        setVar(a, next, a === 0);
        doBranch(toI16(next) > toI16(b));
        break;
      }
      case 6: // jin
        doBranch(objGetParent(a) === b);
        break;
      case 7: // test
        doBranch((a & b) === b);
        break;
      case 8: // or
        storeResult(a | b);
        break;
      case 9: // and
        storeResult(a & b);
        break;
      case 10: // test_attr
        doBranch(objTestAttr(a, b));
        break;
      case 11: // set_attr
        objSetAttr(a, b, true);
        break;
      case 12: // clear_attr
        objSetAttr(a, b, false);
        break;
      case 13: // store
        setVar(a, b, a === 0);
        break;
      case 14: // insert_obj
        objRemove(a);
        objSetParent(a, b);
        objSetSibling(a, objGetChild(b));
        objSetChild(b, a);
        break;
      case 15: // loadw
        storeResult(readWord((a + b * 2) & 0xffff));
        break;
      case 16: // loadb
        storeResult(readByte((a + b) & 0xffff));
        break;
      case 17: // get_prop
        storeResult(getPropValue(a, b));
        break;
      case 18: { // get_prop_addr
        const e = findProp(a, b);
        storeResult(e ? e.dataAddr : 0);
        break;
      }
      case 19: { // get_next_prop
        if (b === 0) {
          const first = objFirstProp(a);
          storeResult(first ? readPropEntry(first).propNum : 0);
        } else {
          const e = findProp(a, b);
          storeResult(e ? readPropEntry(e.nextAddr).propNum : 0);
        }
        break;
      }
      case 20: // add
        storeResult((toI16(a) + toI16(b)) & 0xffff);
        break;
      case 21: // sub
        storeResult((toI16(a) - toI16(b)) & 0xffff);
        break;
      case 22: // mul
        storeResult(Math.imul(toI16(a), toI16(b)) & 0xffff);
        break;
      case 23: // div
        storeResult(toI16(b) === 0 ? 0 : Math.trunc(toI16(a) / toI16(b)) & 0xffff);
        break;
      case 24: // mod
        storeResult(toI16(b) === 0 ? 0 : (toI16(a) % toI16(b)) & 0xffff);
        break;
      case 25: { // call_2s
        const target = readByte(state.pc++);
        doCall(a, [b], target);
        break;
      }
      case 26: // call_2n
        doCall(a, [b], null);
        break;
      default:
        break;
    }
  }

  function exec1OP(num, a) {
    switch (num) {
      case 0: // jz
        doBranch(a === 0);
        break;
      case 1: { // get_sibling
        const s = objGetSibling(a);
        storeResult(s);
        doBranch(s !== 0);
        break;
      }
      case 2: { // get_child
        const c = objGetChild(a);
        storeResult(c);
        doBranch(c !== 0);
        break;
      }
      case 3: // get_parent
        storeResult(objGetParent(a));
        break;
      case 4: // get_prop_len
        storeResult(getPropLen(a));
        break;
      case 5: { // inc
        const next = (toI16(getVar(a, true)) + 1) & 0xffff;
        setVar(a, next, a === 0);
        break;
      }
      case 6: { // dec
        const next = (toI16(getVar(a, true)) - 1) & 0xffff;
        setVar(a, next, a === 0);
        break;
      }
      case 7: // print_addr
        appendText(decodeZString(a).text);
        break;
      case 8: { // call_1s
        const target = readByte(state.pc++);
        doCall(a, [], target);
        break;
      }
      case 9: // remove_obj
        objRemove(a);
        break;
      case 10: { // print_obj
        const pt = objPropTable(a);
        if (pt) appendText(decodeZString(pt + 1).text);
        break;
      }
      case 11: // ret
        doReturn(a);
        break;
      case 12: // jump
        state.pc = (state.pc + toI16(a) - 2) >>> 0;
        break;
      case 13: // print_paddr
        appendText(decodeZString(a * packedMult()).text);
        break;
      case 14: // load
        storeResult(getVar(a, true));
        break;
      case 15: // v3: not, v5+: call_1n
        if (state.version === 3) storeResult((~a) & 0xffff);
        else doCall(a, [], null);
        break;
      default:
        break;
    }
  }

  function exec0OP(num) {
    switch (num) {
      case 0: // rtrue
        doReturn(1);
        break;
      case 1: // rfalse
        doReturn(0);
        break;
      case 2: { // print
        const res = decodeZString(state.pc);
        state.pc = res.endAddr;
        appendText(res.text);
        break;
      }
      case 3: { // print_ret
        const res = decodeZString(state.pc);
        state.pc = res.endAddr;
        appendText(res.text + "\n");
        doReturn(1);
        break;
      }
      case 4: // nop
        break;
      case 5: // save (v3 branch)
        if (state.version === 3) doBranch(false);
        else storeResult(0);
        break;
      case 6: // restore (v3 branch)
        if (state.version === 3) doBranch(false);
        else storeResult(0);
        break;
      case 7: // restart
        if (pinnedStoryBytes) {
          state = initState(pinnedStoryBytes, state.version);
        }
        break;
      case 8: // ret_popped
        doReturn(popEval());
        break;
      case 9: // pop (v3) / catch (v5+)
        if (state.version === 3) popEval();
        else storeResult(state.frames.length);
        break;
      case 10: // quit
        state.halted = true;
        break;
      case 11: // new_line
        appendText("\n");
        break;
      case 12: // show_status
        break;
      case 13: { // verify
        const declaredLen = readU16BE(state.mem, 0x1a) * (state.version === 3 ? 2 : state.version === 5 ? 4 : 8);
        const declaredSum = readU16BE(state.mem, 0x1c);
        const end = Math.min(state.mem.length, declaredLen || state.mem.length);
        let sum = 0;
        for (let i = 0x40; i < end; i++) sum = (sum + state.mem[i]) & 0xffff;
        doBranch(sum === declaredSum);
        break;
      }
      case 15: // piracy
        doBranch(true);
        break;
      default:
        break;
    }
  }

  function execVAR(num, args) {
    const a = args[0] ?? 0;
    const b = args[1] ?? 0;
    const c = args[2] ?? 0;
    switch (num) {
      case 0: // call / call_vs
      case 12: { // call_vs2
        const target = readByte(state.pc++);
        doCall(a, args.slice(1), target);
        break;
      }
      case 1: // storew
        writeWord((a + b * 2) & 0xffff, c);
        break;
      case 2: // storeb
        writeByte((a + b) & 0xffff, c);
        break;
      case 3: { // put_prop
        const e = findProp(a, b);
        if (!e) break;
        if (e.len === 1) writeByte(e.dataAddr, c);
        else writeWord(e.dataAddr, c);
        break;
      }
      case 4: { // sread / read
        const storeVar = state.version >= 5 ? readByte(state.pc++) : null;
        state.waitingForInput = true;
        state.readState = { textBuf: a, parseBuf: b, storeVar };
        break;
      }
      case 5: // print_char
        if (a === 13) appendText("\n");
        else if (a >= 32 && a <= 126) appendText(String.fromCharCode(a));
        break;
      case 6: // print_num
        appendText(String(toI16(a)));
        break;
      case 7: // random
        storeResult(nextRandom(toI16(a)));
        break;
      case 8: // push
        pushEval(a);
        break;
      case 9: // pull
        setVar(a, popEval(), a === 0);
        break;
      case 25: // call_vn
      case 26: // call_vn2
        doCall(a, args.slice(1), null);
        break;
      case 27: // tokenise
        tokenise(a, b, c, Boolean(args[3]));
        break;
      case 29: { // copy_table
        const size = toI16(c);
        if (b === 0) {
          for (let i = 0; i < Math.abs(size); i++) writeByte(a + i, 0);
        } else if (size >= 0) {
          const tmp = new Uint8Array(size);
          for (let i = 0; i < size; i++) tmp[i] = readByte(a + i);
          for (let i = 0; i < size; i++) writeByte(b + i, tmp[i]);
        } else {
          const n = -size;
          // Z-Machine Standard 1.1 §15: when size < 0, copying MUST always proceed
          // forwards (low to high addresses), even if overlapping regions corrupt first.
          for (let i = 0; i < n; i++) writeByte(b + i, readByte(a + i));
        }
        break;
      }
      case 31: // check_arg_count
        doBranch(state.frames.length > 0 && state.frames[state.frames.length - 1].argCount >= a);
        break;
      default:
        // Safe no-op for screen/window/style/sound/stream controls in text-stream host.
        break;
    }
  }

  function runUntilPause() {
    if (!loaded || !state) {
      return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    }
    if (state.halted) {
      return { ok: true, ran: false, code: "halted", frameCount: state.frameCount, frameDirty: false };
    }
    if (state.waitingForInput) {
      return {
        ok: true,
        ran: false,
        code: "waiting_for_input",
        frameCount: state.frameCount,
        frameDirty: false,
      };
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
      return {
        ok: false,
        ran: true,
        code: lastErrorCode,
        frameCount: state.frameCount,
        frameDirty,
      };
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
    const val = validateZmachineStory(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      maxMemoryBytes: descriptor.limits.maxMemoryBytes,
      profileId: descriptor.profileId,
    });
    if (!val.ok) {
      lastErrorCode = val.code;
      return val;
    }
    const cloned = bytes instanceof ArrayBuffer ? new Uint8Array(bytes.slice(0)) : new Uint8Array(bytes);
    state = initState(cloned, val.version);
    pinnedStoryBytes = cloned;
    loadedSha256 = val.digest;
    loaded = true;
    paused = false;
    frameDirty = true;
    frameMs = 0;
    guestMs = 0;
    lastErrorCode = null;
    loadMs = performance.now() - startMs;
    return { ok: true, digest: loadedSha256, sizeBytes: val.sizeBytes, version: val.version };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) =>
      validateZmachineStory(bytes, {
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
      // Honest stepMode: "turn" — advances one turn to next input/halt.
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
        return { ok: false, code: "not_loaded", reason: "no story loaded" };
      }
      if (typeof line !== "string") {
        return { ok: false, code: "invalid_input", reason: "text input must be a string" };
      }
      if (paused) {
        return { ok: false, code: "paused", reason: "VM is paused" };
      }
      if (!state.waitingForInput || !state.readState) {
        return { ok: false, code: "not_waiting", reason: "VM is not awaiting line input" };
      }
      const clean = line.replace(/\r?\n/g, "").toLowerCase();
      if (state.inputHistory.length >= ZM_MAX_INPUT_HISTORY) {
        state.inputHistory.shift();
      }
      state.inputHistory.push(clean.slice(0, ZM_MAX_INPUT_LINE_CHARS));

      const { textBuf, parseBuf, storeVar } = state.readState;
      const maxLen = Math.max(0, readByte(textBuf));
      const trimmed = clean.slice(0, maxLen);
      if (state.version === 3) {
        for (let i = 0; i < trimmed.length; i++) {
          writeByte(textBuf + 1 + i, trimmed.charCodeAt(i) & 0x7f);
        }
        writeByte(textBuf + 1 + trimmed.length, 0);
      } else {
        for (let i = 0; i < trimmed.length; i++) {
          writeByte(textBuf + 2 + i, trimmed.charCodeAt(i) & 0x7f);
        }
        writeByte(textBuf + 1, trimmed.length);
      }
      if (parseBuf !== 0) {
        tokenise(textBuf, parseBuf, 0, false);
      }
      if (storeVar !== null) {
        setVar(storeVar, 13);
      }
      appendText(trimmed + "\n");
      state.waitingForInput = false;
      state.readState = null;
      return runUntilPause();
    },
    getFrame() {
      const text = state ? state.textOutput : "";
      renderTextPreview(rgbaOut, text, ZM_PREVIEW_WIDTH, ZM_PREVIEW_HEIGHT);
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
      if (!pinnedStoryBytes) {
        return { ok: false, code: "not_loaded", reason: "no story pinned to reset" };
      }
      return loadStory(pinnedStoryBytes);
    },
    eject() {
      state = null;
      pinnedStoryBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      loaded = false;
      paused = false;
      frameDirty = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active story to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          version: state.version,
          memBase64: bytesToBase64(state.mem),
          pc: state.pc,
          stack: [...state.stack],
          frames: state.frames.map((f) => ({
            returnPc: f.returnPc,
            storeVar: f.storeVar,
            stackBase: f.stackBase,
            locals: [...f.locals],
            argCount: f.argCount,
          })),
          rngState: state.rngState,
          textOutput: state.textOutput,
          inputHistory: [...state.inputHistory],
          waitingForInput: state.waitingForInput,
          readState: state.readState ? { ...state.readState } : null,
          halted: state.halted,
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
        return { ok: false, code: "unsupported_state_version", reason: "unsupported Z-machine save version" };
      }
      const p = envelope.payload;
      if (
        !p ||
        p.version !== state.version ||
        typeof p.memBase64 !== "string" ||
        !Number.isInteger(p.pc) ||
        !Array.isArray(p.stack) ||
        !Array.isArray(p.frames) ||
        typeof p.textOutput !== "string" ||
        !Array.isArray(p.inputHistory) ||
        !p.inputHistory.every((h) => typeof h === "string") ||
        typeof p.waitingForInput !== "boolean" ||
        typeof p.halted !== "boolean" ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        (p.cycles !== undefined && (!Number.isInteger(p.cycles) || p.cycles < 0)) ||
        (p.rngState !== undefined && !Number.isFinite(p.rngState)) ||
        typeof p.paused !== "boolean"
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save payload invalid" };
      }
      let nextMem;
      try {
        nextMem = base64ToBytes(p.memBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in Z-machine save payload" };
      }
      if (nextMem.length !== state.mem.length) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "Z-machine save memory length mismatch" };
      }
      if (p.pc < 0 || p.pc >= nextMem.length) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save PC out of bounds" };
      }
      if (p.stack.length > ZM_MAX_EVAL_STACK || !p.stack.every((x) => Number.isInteger(x))) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save eval stack invalid" };
      }
      const nextStack = p.stack.map((x) => x & 0xffff);
      if (p.frames.length > ZM_MAX_CALL_DEPTH) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save call stack exceeds limit" };
      }
      const nextFrames = [];
      let prevStackBase = 0;
      for (const f of p.frames) {
        if (
          !f ||
          typeof f !== "object" ||
          Array.isArray(f) ||
          !Number.isInteger(f.returnPc) ||
          f.returnPc < 0 ||
          f.returnPc > nextMem.length ||
          !(f.storeVar === null || (Number.isInteger(f.storeVar) && f.storeVar >= 0 && f.storeVar <= 255)) ||
          !Number.isInteger(f.stackBase) ||
          f.stackBase < prevStackBase ||
          f.stackBase > nextStack.length ||
          !Array.isArray(f.locals) ||
          f.locals.length > 15 ||
          !f.locals.every((x) => Number.isInteger(x)) ||
          !Number.isInteger(f.argCount) ||
          f.argCount < 0 ||
          f.argCount > 15
        ) {
          lastErrorCode = "invalid_payload";
          return { ok: false, code: "invalid_payload", reason: "Z-machine save call frame invalid" };
        }
        prevStackBase = f.stackBase;
        nextFrames.push({
          returnPc: f.returnPc,
          storeVar: f.storeVar,
          stackBase: f.stackBase,
          locals: f.locals.map((x) => x & 0xffff),
          argCount: f.argCount,
        });
      }
      const rsValid =
        p.readState === null ||
        p.readState === undefined ||
        (typeof p.readState === "object" &&
          !Array.isArray(p.readState) &&
          Number.isInteger(p.readState.textBuf) &&
          p.readState.textBuf >= 0 &&
          p.readState.textBuf < nextMem.length &&
          Number.isInteger(p.readState.parseBuf) &&
          p.readState.parseBuf >= 0 &&
          p.readState.parseBuf <= nextMem.length &&
          (p.readState.storeVar === null ||
            (Number.isInteger(p.readState.storeVar) && p.readState.storeVar >= 0 && p.readState.storeVar <= 255)));
      if (!rsValid) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Z-machine save readState invalid" };
      }
      // Atomic commit after all validation passes.
      state.mem.set(nextMem);
      state.pc = p.pc >>> 0;
      state.stack = nextStack;
      state.frames = nextFrames;
      state.rngState = (p.rngState >>> 0) || 1;
      state.textOutput = p.textOutput.slice(-ZM_MAX_OUTPUT_CHARS);
      state.inputHistory = p.inputHistory
        .slice(-ZM_MAX_INPUT_HISTORY)
        .map((h) => h.slice(0, ZM_MAX_INPUT_LINE_CHARS));
      state.waitingForInput = p.waitingForInput;
      state.readState = p.readState
        ? { textBuf: p.readState.textBuf, parseBuf: p.readState.parseBuf, storeVar: p.readState.storeVar }
        : null;
      state.halted = p.halted;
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
        memBytes: state ? state.mem.length : 0,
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
      const staticBase = Math.min(state.staticMemBase, memLen);
      return {
        pc: state.pc,
        sp: state.stack.length,
        registers: {
          version: state.version,
          callDepth: state.frames.length,
          evalStackLen: state.stack.length,
          staticMemBase: state.staticMemBase,
          globalsAddr: state.globalsAddr,
          objTableAddr: state.objTableAddr,
          dictAddr: state.dictAddr,
          rngState: state.rngState,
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
          { name: "header", offset: 0x0000, size: Math.min(64, memLen) },
          { name: "dynamic_mem", offset: 0x0000, size: staticBase },
          { name: "static_high_mem", offset: staticBase, size: Math.max(0, memLen - staticBase) },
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
        width: ZM_PREVIEW_WIDTH,
        height: ZM_PREVIEW_HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "zmachine",
    "Z-machine",
    ZMACHINE_SYSTEM_DESCRIPTOR,
  );
  return createZmachineAdapter(descriptor);
}
