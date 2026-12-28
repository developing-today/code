// Clean-room bounded Uxn / Varvara adapter (Contract #3, Epic #31813, #31697).
//
// Implements the public Uxn CPU (all 32 opcodes + short/return/keep modes +
// BRK/LIT/JCI/JMI/JSI) and a default-deny bounded subset of Varvara devices:
// - Allowed: System (0x00..0x0f EXCEPT expansion 0x02..0x03), Screen (0x20..0x2f),
//   Audio0..3 muted metadata rings (0x30..0x6f), Controller (0x80..0x8f),
//   Mouse (0x90..0x9f).
// - Default-denied: System/expansion (0x02..0x03), Console (0x10..0x1f),
//   Reserved (0x70..0x7f), File0 (0xa0..0xaf), File1 (0xb0..0xbf),
//   Datetime (0xc0..0xcf), Reserved/Net (0xd0..0xff).
//   Reads return 0, writes are dropped with zero side effects, and every
//   attempt increments the internal denial counter exposed via getDeviceDenials().

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const UXN_RAM_BYTES = 65536;
export const UXN_LOAD_ADDR = 0x0100;
export const UXN_MAX_ROM_BYTES = UXN_RAM_BYTES - UXN_LOAD_ADDR; // 65280
export const UXN_STACK_BYTES = 256;
export const UXN_DEV_BYTES = 256;
export const UXN_WIDTH = 256;
export const UXN_HEIGHT = 160;
export const UXN_DEFAULT_FUEL_PER_FRAME = 200_000;
const MAX_AUDIO_EVENTS = 256;
const BUDGET_MS = 1000 / 60;

export const UXN_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "uxn",
  profileId: "uxn-varvara-v1",
  displayName: "Uxn / Varvara",
  runtimeId: "uxn",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Uxn / Varvara",
    tier: "clean-room-subset",
    guestFormat: "Uxn bytecode ROM (.rom)",
    scope:
      "Clean-room Uxn CPU (all 32 opcodes + short/return/keep modes) with default-deny Varvara device subset (System without expansion, Screen, Controller, Mouse, muted Audio0..3 metadata; Console, File0/1, Datetime, Expansion, and Net denied). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/uxn.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/uxn.mjs",
  status: "active",
  extensions: [".rom"],
  limits: {
    maxRomBytes: UXN_MAX_ROM_BYTES,
    maxMemoryBytes: UXN_RAM_BYTES,
    maxFuelPerFrame: UXN_DEFAULT_FUEL_PER_FRAME,
    targetHz: 60,
    width: UXN_WIDTH,
    height: UXN_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "2bpp-2layer-4color",
    input: ["controller", "keyboard", "mouse"],
    stepMode: "instruction",
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://wiki.xxiivv.com/site/uxn.html",
    revision: "clean-room-spec-v1",
    noticesPath: "pkgs/id-explorer/platforms/notices/uxn.json",
  },
  cabinetRoute: "/try/system/uxn/",
});

export const UXN_BUTTON = Object.freeze({
  A: 0x01,
  B: 0x02,
  SELECT: 0x04,
  START: 0x08,
  UP: 0x10,
  DOWN: 0x20,
  LEFT: 0x40,
  RIGHT: 0x80,
});

const KEY_TO_BUTTON = Object.freeze({
  Control: UXN_BUTTON.A,
  z: UXN_BUTTON.A,
  Z: UXN_BUTTON.A,
  Alt: UXN_BUTTON.B,
  x: UXN_BUTTON.B,
  X: UXN_BUTTON.B,
  Shift: UXN_BUTTON.SELECT,
  Enter: UXN_BUTTON.START,
  ArrowUp: UXN_BUTTON.UP,
  ArrowDown: UXN_BUTTON.DOWN,
  ArrowLeft: UXN_BUTTON.LEFT,
  ArrowRight: UXN_BUTTON.RIGHT,
});

const BLEND_TABLE = Object.freeze([
  [0, 0, 0, 0],
  [0, 1, 2, 3],
  [0, 2, 3, 1],
  [0, 3, 1, 2],
  [1, 0, 1, 1],
  [1, 1, 1, 1],
  [1, 2, 1, 2],
  [1, 3, 1, 3],
  [2, 0, 2, 2],
  [2, 1, 2, 1],
  [2, 2, 2, 2],
  [2, 3, 2, 3],
  [3, 0, 3, 3],
  [3, 1, 3, 1],
  [3, 2, 3, 2],
  [3, 3, 3, 3],
]);

// Canonical Uxn/Varvara default 4-color RGB444 palette (#0f7 / #f07 / #0af / #fff style clean colors).
const DEFAULT_PALETTE_R = new Uint8Array([0x0f, 0xff, 0x00, 0xaa]);
const DEFAULT_PALETTE_G = new Uint8Array([0x17, 0xff, 0xaa, 0x55]);
const DEFAULT_PALETTE_B = new Uint8Array([0x2a, 0xff, 0xcc, 0xee]);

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
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function toU16Signed(v) {
  const u = v & 0xffff;
  return u >= 0x8000 ? u - 0x10000 : u;
}

function toI8(v) {
  const u = v & 0xff;
  return u >= 0x80 ? u - 0x100 : u;
}

function deniedDeviceName(port) {
  const p = port & 0xff;
  if (p === 0x02 || p === 0x03) return "system.expansion";
  const page = p & 0xf0;
  if (page === 0x10) return "console";
  if (page === 0x70) return "reserved-0x70";
  if (page === 0xa0) return "file0";
  if (page === 0xb0) return "file1";
  if (page === 0xc0) return "datetime";
  if (page >= 0xd0) return `reserved-0x${page.toString(16)}`;
  return null;
}

/**
 * Validate a Uxn ROM buffer before loading.
 * @param {unknown} input
 * @param {{ maxRomBytes?: number, profileId?: string }} [opts]
 */
export function validateUxnRom(
  input,
  { maxRomBytes = UXN_MAX_ROM_BYTES, profileId = UXN_SYSTEM_DESCRIPTOR.profileId } = {}
) {
  let bytes;
  if (input instanceof Uint8Array) {
    bytes = input;
  } else if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else {
    return { ok: false, code: "invalid_input", reason: "ROM bytes must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_rom", reason: "Uxn ROM must not be empty" };
  }
  if (bytes.length > maxRomBytes) {
    return {
      ok: false,
      code: "rom_too_large",
      reason: `Uxn ROM size ${bytes.length} exceeds limit ${maxRomBytes}`,
    };
  }
  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    profileId,
  };
}

/**
 * Expand a 4-bit Varvara color nibble (0..15) to 8-bit RGB (0..255).
 */
function expandNibble(n) {
  const v = n & 0x0f;
  return (v << 4) | v;
}

function createInitialState() {
  return {
    ram: new Uint8Array(UXN_RAM_BYTES),
    wst: new Uint8Array(UXN_STACK_BYTES),
    rst: new Uint8Array(UXN_STACK_BYTES),
    wstPtr: 0,
    rstPtr: 0,
    dev: new Uint8Array(UXN_DEV_BYTES),
    bg: new Uint8Array(UXN_WIDTH * UXN_HEIGHT),
    fg: new Uint8Array(UXN_WIDTH * UXN_HEIGHT),
    palR: new Uint8Array(DEFAULT_PALETTE_R),
    palG: new Uint8Array(DEFAULT_PALETTE_G),
    palB: new Uint8Array(DEFAULT_PALETTE_B),
    pc: UXN_LOAD_ADDR,
    vectorActive: true,
    vectorKind: "reset",
    resetDone: false,
    exited: false,
    exitCode: 0,
    halted: false,
    frameCount: 0,
    cycles: 0,
    fuelUsed: 0,
    frameDirty: true,
    pendingControllerVector: false,
    pendingMouseVector: false,
    audioEvents: [],
    denialCounts: Object.create(null),
    totalDenials: 0,
  };
}

export function createUxnAdapter(systemDescriptor = UXN_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(systemDescriptor, "uxn", "Uxn");
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(UXN_WIDTH * UXN_HEIGHT * 4);

  let state = null;
  let pinnedRomBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let budgetMisses = 0;
  let lastErrorCode = null;

  function devPeek16(addr) {
    return ((state.dev[addr & 0xff] << 8) | state.dev[(addr + 1) & 0xff]) & 0xffff;
  }

  function devPoke16(addr, val) {
    state.dev[addr & 0xff] = (val >> 8) & 0xff;
    state.dev[(addr + 1) & 0xff] = val & 0xff;
  }

  function updatePaletteFromDev() {
    const r = devPeek16(0x08);
    const g = devPeek16(0x0a);
    const b = devPeek16(0x0c);
    for (let i = 0; i < 4; i++) {
      const shift = (3 - i) * 4;
      state.palR[i] = expandNibble((r >> shift) & 0x0f);
      state.palG[i] = expandNibble((g >> shift) & 0x0f);
      state.palB[i] = expandNibble((b >> shift) & 0x0f);
    }
    state.frameDirty = true;
  }

  function recordDenial(deviceName) {
    state.totalDenials += 1;
    state.denialCounts[deviceName] = (state.denialCounts[deviceName] || 0) + 1;
  }

  function putPixel(layerBuf, x, y, color) {
    if (x < 0 || x >= UXN_WIDTH || y < 0 || y >= UXN_HEIGHT) return;
    layerBuf[y * UXN_WIDTH + x] = color & 3;
    state.frameDirty = true;
  }

  function handleScreenPixel(ctrl) {
    const x = toU16Signed(devPeek16(0x28));
    const y = toU16Signed(devPeek16(0x2a));
    const color = ctrl & 0x03;
    const isFg = (ctrl & 0x40) !== 0;
    const isFill = (ctrl & 0x80) !== 0;
    const flipX = (ctrl & 0x10) !== 0;
    const flipY = (ctrl & 0x20) !== 0;
    const layer = isFg ? state.fg : state.bg;

    if (isFill) {
      const x0 = flipX ? Math.max(0, x) : 0;
      const x1 = flipX ? UXN_WIDTH : Math.min(UXN_WIDTH, x);
      const y0 = flipY ? Math.max(0, y) : 0;
      const y1 = flipY ? UXN_HEIGHT : Math.min(UXN_HEIGHT, y);
      for (let py = y0; py < y1; py++) {
        const row = py * UXN_WIDTH;
        for (let px = x0; px < x1; px++) {
          layer[row + px] = color;
        }
      }
      state.frameDirty = true;
    } else {
      putPixel(layer, x, y, color);
      const auto = state.dev[0x26];
      if (auto & 0x01) devPoke16(0x28, (x + 1) & 0xffff);
      if (auto & 0x02) devPoke16(0x2a, (y + 1) & 0xffff);
    }
  }

  function drawSprite1bpp(layer, x, y, addr, ctrl) {
    const flipX = (ctrl & 0x10) !== 0;
    const flipY = (ctrl & 0x20) !== 0;
    const color = ctrl & 0x0f;
    const opaque = (color % 5) !== 0;
    const rowTable = BLEND_TABLE[color];
    for (let v = 0; v < 8; v++) {
      const ch = state.ram[(addr + v) & 0xffff];
      const py = y + (flipY ? 7 - v : v);
      for (let h = 0; h < 8; h++) {
        const bit = (ch >> (7 - h)) & 1;
        if (!opaque && bit === 0) continue;
        const px = x + (flipX ? 7 - h : h);
        putPixel(layer, px, py, rowTable[bit]);
      }
    }
  }

  function drawSprite2bpp(layer, x, y, addr, ctrl) {
    const flipX = (ctrl & 0x10) !== 0;
    const flipY = (ctrl & 0x20) !== 0;
    const color = ctrl & 0x0f;
    const opaque = (color % 5) !== 0;
    const rowTable = BLEND_TABLE[color];
    for (let v = 0; v < 8; v++) {
      const ch1 = state.ram[(addr + v) & 0xffff];
      const ch2 = state.ram[(addr + v + 8) & 0xffff];
      const py = y + (flipY ? 7 - v : v);
      for (let h = 0; h < 8; h++) {
        const shift = 7 - h;
        const ch = ((ch1 >> shift) & 1) | (((ch2 >> shift) & 1) << 1);
        if (!opaque && ch === 0) continue;
        const px = x + (flipX ? 7 - h : h);
        putPixel(layer, px, py, rowTable[ch]);
      }
    }
  }

  function handleScreenSprite(ctrl) {
    const auto = state.dev[0x26];
    const autoX = (auto & 0x01) !== 0;
    const autoY = (auto & 0x02) !== 0;
    const autoAddr = (auto & 0x04) !== 0;
    const count = ((auto >> 4) & 0x0f) + 1;
    const is2bpp = (ctrl & 0x80) !== 0;
    const isFg = (ctrl & 0x40) !== 0;
    const flipX = (ctrl & 0x10) !== 0;
    const flipY = (ctrl & 0x20) !== 0;
    const layer = isFg ? state.fg : state.bg;

    let x = toU16Signed(devPeek16(0x28));
    let y = toU16Signed(devPeek16(0x2a));
    let addr = devPeek16(0x2c);
    const stepAddr = is2bpp ? 16 : 8;
    const dx = autoY ? (flipX ? -8 : 8) : 0;
    const dy = autoX ? (flipY ? -8 : 8) : 0;

    for (let i = 0; i < count; i++) {
      if (is2bpp) {
        drawSprite2bpp(layer, x, y, addr, ctrl);
      } else {
        drawSprite1bpp(layer, x, y, addr, ctrl);
      }
      x += dx;
      y += dy;
      if (autoAddr) addr = (addr + stepAddr) & 0xffff;
    }

    if (autoX) devPoke16(0x28, (toU16Signed(devPeek16(0x28)) + (flipX ? -8 : 8)) & 0xffff);
    if (autoY) devPoke16(0x2a, (toU16Signed(devPeek16(0x2a)) + (flipY ? -8 : 8)) & 0xffff);
    if (autoAddr) devPoke16(0x2c, addr);
  }

  function handleDei(port) {
    const p = port & 0xff;
    const denied = deniedDeviceName(p);
    if (denied) {
      recordDenial(denied);
      return 0;
    }
    if (p === 0x04) return state.wstPtr & 0xff;
    if (p === 0x05) return state.rstPtr & 0xff;
    if (p === 0x22) return (UXN_WIDTH >> 8) & 0xff;
    if (p === 0x23) return UXN_WIDTH & 0xff;
    if (p === 0x24) return (UXN_HEIGHT >> 8) & 0xff;
    if (p === 0x25) return UXN_HEIGHT & 0xff;
    return state.dev[p];
  }

  function handleDeo(port, val, triggerEffects = true) {
    const p = port & 0xff;
    const v = val & 0xff;
    const denied = deniedDeviceName(p);
    if (denied) {
      recordDenial(denied);
      return;
    }
    state.dev[p] = v;
    if (!triggerEffects) return;

    if (p === 0x04) {
      state.wstPtr = v;
    } else if (p === 0x05) {
      state.rstPtr = v;
    } else if (p >= 0x08 && p <= 0x0d) {
      updatePaletteFromDev();
    } else if (p === 0x0f && v !== 0) {
      state.exitCode = v;
      state.exited = true;
      state.halted = true;
      state.vectorActive = false;
    } else if (p === 0x2e) {
      handleScreenPixel(v);
    } else if (p === 0x2f) {
      handleScreenSprite(v);
    } else if ((p >= 0x30 && p <= 0x6f) && (p & 0x0f) === 0x0f) {
      const base = p & 0xf0;
      const channel = (base - 0x30) >> 4;
      const event = {
        channel,
        pitch: v,
        adsr: ((state.dev[base + 0x08] << 8) | state.dev[base + 0x09]) & 0xffff,
        length: ((state.dev[base + 0x0a] << 8) | state.dev[base + 0x0b]) & 0xffff,
        addr: ((state.dev[base + 0x0c] << 8) | state.dev[base + 0x0d]) & 0xffff,
        volume: state.dev[base + 0x0e],
        frameCount: state.frameCount,
      };
      if (state.audioEvents.length >= MAX_AUDIO_EVENTS) {
        state.audioEvents.shift();
      }
      state.audioEvents.push(event);
    }
  }

  function executeOneInstruction() {
    if (!state.vectorActive || state.exited) {
      return { executed: false, brk: false };
    }

    const op = state.ram[state.pc & 0xffff];
    state.pc = (state.pc + 1) & 0xffff;
    state.cycles += 1;
    state.fuelUsed += 1;

    // Immediate/special opcodes.
    if (op === 0x00) {
      // BRK
      state.vectorActive = false;
      if (state.vectorKind === "reset") {
        state.resetDone = true;
      }
      return { executed: true, brk: true };
    }
    if (op === 0x20) {
      // JCI
      const off = (state.ram[state.pc] << 8) | state.ram[(state.pc + 1) & 0xffff];
      state.pc = (state.pc + 2) & 0xffff;
      state.wstPtr = (state.wstPtr - 1) & 0xff;
      const cond = state.wst[state.wstPtr];
      if (cond !== 0) state.pc = (state.pc + off) & 0xffff;
      return { executed: true, brk: false };
    }
    if (op === 0x40) {
      // JMI
      const off = (state.ram[state.pc] << 8) | state.ram[(state.pc + 1) & 0xffff];
      state.pc = (state.pc + 2 + off) & 0xffff;
      return { executed: true, brk: false };
    }
    if (op === 0x60) {
      // JSI
      const off = (state.ram[state.pc] << 8) | state.ram[(state.pc + 1) & 0xffff];
      const ret = (state.pc + 2) & 0xffff;
      state.rst[state.rstPtr] = (ret >> 8) & 0xff;
      state.rstPtr = (state.rstPtr + 1) & 0xff;
      state.rst[state.rstPtr] = ret & 0xff;
      state.rstPtr = (state.rstPtr + 1) & 0xff;
      state.pc = (ret + off) & 0xffff;
      return { executed: true, brk: false };
    }
    if (op === 0x80 || op === 0xa0 || op === 0xc0 || op === 0xe0) {
      // LIT, LIT2, LITr, LIT2r
      const useRst = (op & 0x40) !== 0;
      const isShort = (op & 0x20) !== 0;
      const stk = useRst ? state.rst : state.wst;
      if (useRst) {
        stk[state.rstPtr] = state.ram[state.pc];
        state.rstPtr = (state.rstPtr + 1) & 0xff;
        state.pc = (state.pc + 1) & 0xffff;
        if (isShort) {
          stk[state.rstPtr] = state.ram[state.pc];
          state.rstPtr = (state.rstPtr + 1) & 0xff;
          state.pc = (state.pc + 1) & 0xffff;
        }
      } else {
        stk[state.wstPtr] = state.ram[state.pc];
        state.wstPtr = (state.wstPtr + 1) & 0xff;
        state.pc = (state.pc + 1) & 0xffff;
        if (isShort) {
          stk[state.wstPtr] = state.ram[state.pc];
          state.wstPtr = (state.wstPtr + 1) & 0xff;
          state.pc = (state.pc + 1) & 0xffff;
        }
      }
      return { executed: true, brk: false };
    }

    const s2 = (op & 0x20) !== 0;
    const sr = (op & 0x40) !== 0;
    const sk = (op & 0x80) !== 0;

    const src = sr ? state.rst : state.wst;
    const dst = sr ? state.wst : state.rst;

    let srcPtr = sr ? state.rstPtr : state.wstPtr;
    const readPtr = { p: srcPtr };

    const pop8 = () => {
      readPtr.p = (readPtr.p - 1) & 0xff;
      const val = src[readPtr.p];
      if (!sk) srcPtr = readPtr.p;
      return val;
    };
    const pop16 = () => {
      const lo = pop8();
      const hi = pop8();
      return ((hi << 8) | lo) & 0xffff;
    };
    const pop = () => (s2 ? pop16() : pop8());

    const push8 = (val) => {
      src[srcPtr] = val & 0xff;
      srcPtr = (srcPtr + 1) & 0xff;
    };
    const push16 = (val) => {
      push8((val >> 8) & 0xff);
      push8(val & 0xff);
    };
    const push = (val) => {
      if (s2) push16(val);
      else push8(val);
    };

    const pushOther8 = (val) => {
      if (sr) {
        state.wst[state.wstPtr] = val & 0xff;
        state.wstPtr = (state.wstPtr + 1) & 0xff;
      } else {
        state.rst[state.rstPtr] = val & 0xff;
        state.rstPtr = (state.rstPtr + 1) & 0xff;
      }
    };
    const pushOther16 = (val) => {
      pushOther8((val >> 8) & 0xff);
      pushOther8(val & 0xff);
    };

    const commitSrcPtr = () => {
      if (sr) state.rstPtr = srcPtr;
      else state.wstPtr = srcPtr;
    };

    const base = op & 0x1f;
    let a, b, c;

    switch (base) {
      case 0x01: // INC
        a = pop();
        push(a + 1);
        break;
      case 0x02: // POP
        pop();
        break;
      case 0x03: // NIP
        b = pop();
        pop();
        push(b);
        break;
      case 0x04: // SWP
        b = pop();
        a = pop();
        push(b);
        push(a);
        break;
      case 0x05: // ROT
        c = pop();
        b = pop();
        a = pop();
        push(b);
        push(c);
        push(a);
        break;
      case 0x06: // DUP
        a = pop();
        push(a);
        push(a);
        break;
      case 0x07: // OVR
        b = pop();
        a = pop();
        push(a);
        push(b);
        push(a);
        break;
      case 0x08: // EQU
        b = pop();
        a = pop();
        push8(a === b ? 1 : 0);
        break;
      case 0x09: // NEQ
        b = pop();
        a = pop();
        push8(a !== b ? 1 : 0);
        break;
      case 0x0a: // GTH
        b = pop();
        a = pop();
        push8(a > b ? 1 : 0);
        break;
      case 0x0b: // LTH
        b = pop();
        a = pop();
        push8(a < b ? 1 : 0);
        break;
      case 0x0c: // JMP
        a = pop();
        state.pc = s2 ? a & 0xffff : (state.pc + toI8(a)) & 0xffff;
        break;
      case 0x0d: // JCN
        a = pop();
        b = pop8();
        if (b !== 0) {
          state.pc = s2 ? a & 0xffff : (state.pc + toI8(a)) & 0xffff;
        }
        break;
      case 0x0e: // JSR
        a = pop();
        pushOther16(state.pc);
        state.pc = s2 ? a & 0xffff : (state.pc + toI8(a)) & 0xffff;
        break;
      case 0x0f: // STH
        a = pop();
        if (s2) pushOther16(a);
        else pushOther8(a);
        break;
      case 0x10: // LDZ
        a = pop8();
        if (s2) push16((state.ram[a] << 8) | state.ram[(a + 1) & 0xff]);
        else push8(state.ram[a]);
        break;
      case 0x11: // STZ
        a = pop8();
        if (s2) {
          b = pop16();
          state.ram[a] = (b >> 8) & 0xff;
          state.ram[(a + 1) & 0xff] = b & 0xff;
        } else {
          b = pop8();
          state.ram[a] = b;
        }
        break;
      case 0x12: // LDR
        a = (state.pc + toI8(pop8())) & 0xffff;
        if (s2) push16((state.ram[a] << 8) | state.ram[(a + 1) & 0xffff]);
        else push8(state.ram[a]);
        break;
      case 0x13: // STR
        a = (state.pc + toI8(pop8())) & 0xffff;
        if (s2) {
          b = pop16();
          state.ram[a] = (b >> 8) & 0xff;
          state.ram[(a + 1) & 0xff] = b & 0xff;
        } else {
          b = pop8();
          state.ram[a] = b;
        }
        break;
      case 0x14: // LDA
        a = pop16();
        if (s2) push16((state.ram[a] << 8) | state.ram[(a + 1) & 0xffff]);
        else push8(state.ram[a]);
        break;
      case 0x15: // STA
        a = pop16();
        if (s2) {
          b = pop16();
          state.ram[a] = (b >> 8) & 0xff;
          state.ram[(a + 1) & 0xff] = b & 0xff;
        } else {
          b = pop8();
          state.ram[a] = b;
        }
        break;
      case 0x16: // DEI
        a = pop8();
        // Commit srcPtr before DEI in case of wst/rst read semantics.
        commitSrcPtr();
        if (s2) {
          const hi = handleDei(a);
          const lo = handleDei((a + 1) & 0xff);
          push16((hi << 8) | lo);
        } else {
          push8(handleDei(a));
        }
        break;
      case 0x17: // DEO
        a = pop8();
        if (s2) {
          b = pop16();
          commitSrcPtr();
          handleDeo(a, (b >> 8) & 0xff, true);
          handleDeo((a + 1) & 0xff, b & 0xff, true);
          // Re-sync srcPtr if System/wst or System/rst was written.
          if (a === 0x04 || a === 0x05 || ((a + 1) & 0xff) === 0x04 || ((a + 1) & 0xff) === 0x05) {
            return { executed: true, brk: false };
          }
        } else {
          b = pop8();
          commitSrcPtr();
          handleDeo(a, b, true);
          if (a === 0x04 || a === 0x05) {
            return { executed: true, brk: false };
          }
        }
        break;
      case 0x18: // ADD
        b = pop();
        a = pop();
        push(a + b);
        break;
      case 0x19: // SUB
        b = pop();
        a = pop();
        push(a - b);
        break;
      case 0x1a: // MUL
        b = pop();
        a = pop();
        push(a * b);
        break;
      case 0x1b: // DIV
        b = pop();
        a = pop();
        push(b === 0 ? 0 : Math.floor(a / b));
        break;
      case 0x1c: // AND
        b = pop();
        a = pop();
        push(a & b);
        break;
      case 0x1d: // ORA
        b = pop();
        a = pop();
        push(a | b);
        break;
      case 0x1e: // EOR
        b = pop();
        a = pop();
        push(a ^ b);
        break;
      case 0x1f: // SFT
        b = pop8();
        a = pop();
        push((a >>> (b & 0x0f)) << ((b >> 4) & 0x0f));
        break;
      default:
        break;
    }

    commitSrcPtr();
    return { executed: true, brk: false };
  }

  function startVector(kind, addr) {
    state.pc = addr & 0xffff;
    state.vectorActive = true;
    state.vectorKind = kind;
  }

  function runVectorUntilBrk(fuelRemaining) {
    let used = 0;
    while (state.vectorActive && !state.exited) {
      if (used >= fuelRemaining) {
        return { completed: false, fuelExhausted: true, used };
      }
      executeOneInstruction();
      used += 1;
    }
    return { completed: true, fuelExhausted: false, used };
  }

  function initFromRom(bytes) {
    const startMs = performance.now();
    const validation = validateUxnRom(bytes, {
      maxRomBytes: descriptor.limits.maxRomBytes,
      profileId: descriptor.profileId,
    });
    if (!validation.ok) {
      lastErrorCode = validation.code;
      return validation;
    }
    const cloned = bytes instanceof ArrayBuffer ? new Uint8Array(bytes.slice(0)) : new Uint8Array(bytes);
    const next = createInitialState();
    next.ram.set(cloned, UXN_LOAD_ADDR);
    state = next;
    pinnedRomBytes = cloned;
    loadedSha256 = validation.digest;
    loaded = true;
    paused = false;
    frameMs = 0;
    guestMs = 0;
    budgetMisses = 0;
    lastErrorCode = null;
    loadMs = performance.now() - startMs;
    return { ok: true, digest: loadedSha256, sizeBytes: validation.sizeBytes };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate: (bytes) =>
      validateUxnRom(bytes, {
        maxRomBytes: descriptor.limits.maxRomBytes,
        profileId: descriptor.profileId,
      }),
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const res = initFromRom(bytes);
      if (res.ok) {
        loadedCartId =
          typeof meta.cartId === "string" && meta.cartId.trim()
            ? meta.cartId.trim()
            : `${descriptor.systemId}/custom`;
      }
      return res;
    },
    runFrame() {
      if (!loaded || !state) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      if (paused) {
        return { ok: true, ran: false, frameCount: state.frameCount, frameDirty: false };
      }
      if (state.exited || state.halted) {
        return {
          ok: true,
          ran: false,
          code: state.exited ? "exited" : "halted",
          frameCount: state.frameCount,
          frameDirty: false,
        };
      }

      const t0 = performance.now();
      state.fuelUsed = 0;
      state.frameDirty = false;
      let remaining = maxFuel;

      // Finish reset vector (or interrupted vector) first.
      if (state.vectorActive) {
        const res = runVectorUntilBrk(remaining);
        remaining -= res.used;
        if (res.fuelExhausted) {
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
            frameDirty: state.frameDirty,
            fuelUsed: state.fuelUsed,
          };
        }
      }

      // Deliver pending controller vector if queued.
      if (state.pendingControllerVector && !state.exited) {
        state.pendingControllerVector = false;
        const ctrlVec = devPeek16(0x80);
        if (ctrlVec !== 0) {
          startVector("controller", ctrlVec);
          const res = runVectorUntilBrk(remaining);
          remaining -= res.used;
          if (res.fuelExhausted) {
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
              frameDirty: state.frameDirty,
              fuelUsed: state.fuelUsed,
            };
          }
        }
      }

      // Deliver pending mouse vector if queued.
      if (state.pendingMouseVector && !state.exited) {
        state.pendingMouseVector = false;
        const mouseVec = devPeek16(0x90);
        if (mouseVec !== 0) {
          startVector("mouse", mouseVec);
          const res = runVectorUntilBrk(remaining);
          remaining -= res.used;
          if (res.fuelExhausted) {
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
              frameDirty: state.frameDirty,
              fuelUsed: state.fuelUsed,
            };
          }
        }
      }

      // Run screen vector for this frame.
      if (!state.exited) {
        const screenVec = devPeek16(0x20);
        if (screenVec !== 0) {
          startVector("screen", screenVec);
          const res = runVectorUntilBrk(remaining);
          if (res.fuelExhausted) {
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
              frameDirty: state.frameDirty,
              fuelUsed: state.fuelUsed,
            };
          }
        }
      }

      state.frameCount += 1;
      state.dev[0x83] = 0; // clear one-shot controller key byte after frame
      guestMs = performance.now() - t0;
      frameMs = guestMs;
      if (frameMs > BUDGET_MS) budgetMisses += 1;
      return {
        ok: true,
        ran: true,
        frameCount: state.frameCount,
        frameDirty: state.frameDirty,
        fuelUsed: state.fuelUsed,
        frameMs,
        guestMs,
      };
    },
    step() {
      // True instruction-level step: executes exactly one Uxn opcode.
      if (!loaded || !state) {
        return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      }
      if (state.exited || state.halted) {
        return {
          ok: true,
          ran: false,
          code: state.exited ? "exited" : "halted",
          frameCount: state.frameCount,
          frameDirty: false,
        };
      }
      const t0 = performance.now();
      state.frameDirty = false;
      if (!state.vectorActive) {
        const screenVec = devPeek16(0x20);
        if (screenVec === 0) {
          return { ok: true, ran: false, frameCount: state.frameCount, frameDirty: false };
        }
        startVector("screen", screenVec);
      }
      const res = executeOneInstruction();
      if (res.brk && state.vectorKind === "screen") {
        state.frameCount += 1;
      }
      guestMs = performance.now() - t0;
      frameMs = guestMs;
      return {
        ok: true,
        ran: res.executed,
        frameCount: state.frameCount,
        frameDirty: state.frameDirty,
        pc: state.pc,
        cycles: state.cycles,
      };
    },
    tickTimer() {
      if (!loaded || !state) return { ok: false, frameCount: 0 };
      return { ok: true, frameCount: state.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (typeof input.buttons === "number") {
        const next = input.buttons & 0xff;
        if (next !== state.dev[0x82]) {
          state.dev[0x82] = next;
          state.pendingControllerVector = true;
        }
      }
      if (typeof input.key === "number") {
        state.dev[0x83] = input.key & 0xff;
        if (state.dev[0x83] !== 0) state.pendingControllerVector = true;
      }
      if (typeof input.mouseX === "number") {
        devPoke16(0x92, input.mouseX | 0);
        state.pendingMouseVector = true;
      }
      if (typeof input.mouseY === "number") {
        devPoke16(0x94, input.mouseY | 0);
        state.pendingMouseVector = true;
      }
      if (typeof input.mouseState === "number") {
        state.dev[0x96] = input.mouseState & 0xff;
        state.pendingMouseVector = true;
      }
      if (typeof input.scrollX === "number") {
        devPoke16(0x9a, input.scrollX | 0);
        state.pendingMouseVector = true;
      }
      if (typeof input.scrollY === "number") {
        devPoke16(0x9c, input.scrollY | 0);
        state.pendingMouseVector = true;
      }
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      let handled = false;
      if (mask) {
        state.dev[0x82] |= mask;
        state.pendingControllerVector = true;
        handled = true;
      }
      if (typeof key === "string" && key.length === 1) {
        const code = key.charCodeAt(0);
        if (code >= 0x20 && code <= 0x7e) {
          state.dev[0x83] = code;
          state.pendingControllerVector = true;
          handled = true;
        }
      }
      return handled;
    },
    keyUp(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      state.dev[0x82] &= ~mask;
      state.pendingControllerVector = true;
      return true;
    },
    sendText() {
      return { ok: false, reason: "uxn uses controller/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !state) {
        return {
          width: UXN_WIDTH,
          height: UXN_HEIGHT,
          rgba: new Uint8Array(UXN_WIDTH * UXN_HEIGHT * 4),
          dirty: false,
        };
      }
      const { bg, fg, palR, palG, palB } = state;
      const total = UXN_WIDTH * UXN_HEIGHT;
      let outIdx = 0;
      for (let i = 0; i < total; i++) {
        const ci = fg[i] !== 0 ? fg[i] : bg[i];
        rgbaOut[outIdx++] = palR[ci];
        rgbaOut[outIdx++] = palG[ci];
        rgbaOut[outIdx++] = palB[ci];
        rgbaOut[outIdx++] = 255;
      }
      return { width: UXN_WIDTH, height: UXN_HEIGHT, rgba: rgbaOut, dirty: state.frameDirty };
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
      return initFromRom(pinnedRomBytes);
    },
    eject() {
      state = null;
      pinnedRomBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active ROM to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          ramBase64: bytesToBase64(state.ram),
          wstBase64: bytesToBase64(state.wst),
          rstBase64: bytesToBase64(state.rst),
          devBase64: bytesToBase64(state.dev),
          bgBase64: bytesToBase64(state.bg),
          fgBase64: bytesToBase64(state.fg),
          wstPtr: state.wstPtr,
          rstPtr: state.rstPtr,
          palR: Array.from(state.palR),
          palG: Array.from(state.palG),
          palB: Array.from(state.palB),
          pc: state.pc,
          vectorActive: state.vectorActive,
          vectorKind: state.vectorKind,
          resetDone: state.resetDone,
          exited: state.exited,
          exitCode: state.exitCode,
          halted: state.halted,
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
        return { ok: false, code: "not_loaded", reason: "load matching ROM before restoring" };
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
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `unsupported Uxn save stateVersion ${envelope.stateVersion}`,
        };
      }
      const p = envelope.payload;
      if (
        !p ||
        typeof p.ramBase64 !== "string" ||
        typeof p.wstBase64 !== "string" ||
        typeof p.rstBase64 !== "string" ||
        typeof p.devBase64 !== "string" ||
        typeof p.bgBase64 !== "string" ||
        typeof p.fgBase64 !== "string" ||
        !Number.isInteger(p.wstPtr) ||
        p.wstPtr < 0 ||
        p.wstPtr > 0xff ||
        !Number.isInteger(p.rstPtr) ||
        p.rstPtr < 0 ||
        p.rstPtr > 0xff ||
        !Number.isInteger(p.pc) ||
        p.pc < 0 ||
        p.pc > 0xffff ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        !Number.isInteger(p.cycles) ||
        p.cycles < 0 ||
        typeof p.vectorActive !== "boolean" ||
        typeof p.halted !== "boolean" ||
        typeof p.exited !== "boolean" ||
        typeof p.paused !== "boolean"
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Uxn save payload missing required fields or out of bounds" };
      }
      const hasAnyPal = p.palR !== undefined || p.palG !== undefined || p.palB !== undefined;
      const hasAllPal = p.palR !== undefined && p.palG !== undefined && p.palB !== undefined;
      const validPal = (arr) =>
        Array.isArray(arr) &&
        arr.length === 4 &&
        arr.every((v) => Number.isInteger(v) && v >= 0 && v <= 255);
      if (
        hasAnyPal &&
        (!hasAllPal || !validPal(p.palR) || !validPal(p.palG) || !validPal(p.palB))
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "Uxn save palette array invalid" };
      }
      let nextRam, nextWst, nextRst, nextDev, nextBg, nextFg;
      try {
        nextRam = base64ToBytes(p.ramBase64);
        nextWst = base64ToBytes(p.wstBase64);
        nextRst = base64ToBytes(p.rstBase64);
        nextDev = base64ToBytes(p.devBase64);
        nextBg = base64ToBytes(p.bgBase64);
        nextFg = base64ToBytes(p.fgBase64);
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt base64 in Uxn save payload" };
      }
      if (
        nextRam.length !== UXN_RAM_BYTES ||
        nextWst.length !== UXN_STACK_BYTES ||
        nextRst.length !== UXN_STACK_BYTES ||
        nextDev.length !== UXN_DEV_BYTES ||
        nextBg.length !== UXN_WIDTH * UXN_HEIGHT ||
        nextFg.length !== UXN_WIDTH * UXN_HEIGHT
      ) {
        lastErrorCode = "invalid_payload_size";
        return { ok: false, code: "invalid_payload_size", reason: "Uxn save buffer length mismatch" };
      }
      // Atomic commit after validation succeeds.
      state.ram.set(nextRam);
      state.wst.set(nextWst);
      state.rst.set(nextRst);
      state.dev.set(nextDev);
      state.bg.set(nextBg);
      state.fg.set(nextFg);
      state.wstPtr = p.wstPtr;
      state.rstPtr = p.rstPtr;
      if (hasAllPal) {
        state.palR.set(p.palR);
        state.palG.set(p.palG);
        state.palB.set(p.palB);
      } else {
        state.palR.set(DEFAULT_PALETTE_R);
        state.palG.set(DEFAULT_PALETTE_G);
        state.palB.set(DEFAULT_PALETTE_B);
      }
      state.pc = p.pc;
      state.vectorActive = p.vectorActive;
      state.vectorKind = p.vectorKind === "reset" || p.vectorKind === "controller" || p.vectorKind === "mouse" ? p.vectorKind : "screen";
      state.resetDone = Boolean(p.resetDone);
      state.exited = p.exited;
      state.exitCode = Number.isInteger(p.exitCode) ? p.exitCode & 0xff : 0;
      state.halted = p.halted;
      state.frameCount = p.frameCount;
      state.cycles = p.cycles;
      state.fuelUsed = Number.isInteger(p.fuelUsed) && p.fuelUsed >= 0 ? p.fuelUsed : 0;
      paused = p.paused;
      state.frameDirty = true;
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
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: state ? state.fuelUsed : 0,
        memBytes: state ? UXN_RAM_BYTES + UXN_STACK_BYTES * 2 + UXN_DEV_BYTES : 0,
        cycles: state ? state.cycles : 0,
        pc: state ? state.pc : 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !state || state.halted || state.exited || paused,
        frameDirty: state ? state.frameDirty : false,
        audioEvents: state ? state.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "instruction",
        instructionStep: true,
        lastErrorCode,
      });
    },
    getDeviceDenials() {
      if (!state) return Object.freeze({ total: 0, byDevice: Object.freeze({}) });
      return Object.freeze({
        total: state.totalDenials,
        byDevice: Object.freeze({ ...state.denialCounts }),
      });
    },
    getAudioEvents() {
      return Object.freeze(state ? state.audioEvents.map((ev) => Object.freeze({ ...ev })) : []);
    },
    getStacks() {
      if (!state) return { wst: new Uint8Array(0), rst: new Uint8Array(0), wstPtr: 0, rstPtr: 0 };
      return {
        wst: new Uint8Array(state.wst),
        rst: new Uint8Array(state.rst),
        wstPtr: state.wstPtr,
        rstPtr: state.rstPtr,
      };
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
          vramSize: UXN_WIDTH * UXN_HEIGHT * 2,
          regions: [],
        };
      }
      return {
        pc: state.pc,
        sp: state.wstPtr,
        registers: {
          WST_PTR: state.wstPtr,
          RST_PTR: state.rstPtr,
          vectorKind: state.vectorKind,
          exitCode: state.exitCode,
          totalDenials: state.totalDenials,
        },
        flags: {
          vectorActive: state.vectorActive,
          resetDone: state.resetDone,
          halted: state.halted,
          exited: state.exited,
          paused,
        },
        cycleCount: state.cycles,
        frameCount: state.frameCount,
        memorySize: state.ram.length,
        vramSize: UXN_WIDTH * UXN_HEIGHT * 2,
        regions: [
          { name: "zero_page", offset: 0x0000, size: 0x0100 },
          { name: "rom_ram", offset: 0x0100, size: Math.max(0, state.ram.length - 0x0100) },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const totalSize = state.ram.length;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return state.ram.slice(start, end);
    },
    getVramSnapshot() {
      if (!loaded || !state) {
        return { width: UXN_WIDTH, height: UXN_HEIGHT, pixels: new Uint8Array(0), palette: [] };
      }
      const palette = [];
      for (let i = 0; i < 4; i++) {
        palette.push(((state.palR[i] & 0xff) << 16) | ((state.palG[i] & 0xff) << 8) | (state.palB[i] & 0xff));
      }
      return {
        width: UXN_WIDTH,
        height: UXN_HEIGHT,
        pixels: new Uint8Array(rgbaOut),
        palette,
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "uxn",
    "Uxn",
    UXN_SYSTEM_DESCRIPTOR,
  );
  return createUxnAdapter(descriptor);
}
