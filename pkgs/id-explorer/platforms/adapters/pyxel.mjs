// Clean-room bounded Pyxel runtime adapter (Contract #3, Epic #31813 / #31696).
//
// Implements a clean-room subset of the public Pyxel API:
// - Strict bounded .pyxapp (ZIP) parser with pure-JS RFC 1951 DEFLATE inflater
//   (stored method 0 + fixed/dynamic Huffman method 8), IEEE 802.3 CRC-32 check,
//   anti-zip-bomb output/ratio caps enforced DURING decompression, overlapping
//   range detection, symlink/path-traversal/zip64/encryption rejection, and
//   .pyxapp_startup_script validation.
// - Fail-closed static AST security validator blocking forbidden imports
//   (os, sys, socket, subprocess, urllib, http, pathlib, io, ctypes, etc.),
//   forbidden builtins (open, eval, exec, compile, __import__, getattr, etc.),
//   and dunder attribute access (__) BEFORE executing line 1.
// - Map-backed sandboxed Python/Pyxel-subset AST interpreter with fuel limit,
//   call-depth limit, container allocation limits, zero JS prototype exposure,
//   zero eval/new Function, zero external Python runtimes or CDN URLs, zero ambient FS/net/wall-clock.
// - Dynamic screen sizing via pyxel.init(w, h) bounded 1..256 (default 160x120),
//   Pyxel 16-color palette, clean-room 4x6 ASCII bitmap font, private 4096 B
//   save slot, and full id.vm-save/v1 state serialization with O(N) 3-color
//   cycle check on restore.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const MAX_ROM_BYTES = 2_097_152;
const MAX_ENTRY_BYTES = 524_288;
const MAX_TOTAL_UNCOMPRESSED = 2_097_152;
const MAX_ZIP_ENTRIES = 64;
const MAX_COMPRESSION_RATIO = 20;
const RATIO_CHECK_FLOOR = 1024;
const MAX_DIM = 256;
const DEFAULT_WIDTH = 160;
const DEFAULT_HEIGHT = 120;
const STORAGE_BYTES = 4096;
const BUDGET_MS = 1000 / 30;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_CALL_DEPTH = 48;
const MAX_AST_DEPTH = 48;
const MAX_TOKENS = 65_536;
const MAX_FSTRING_INTERPS = 1024;
const MAX_DEFLATE_BLOCKS_PER_ENTRY = 2048;
const MAX_DEFLATE_ARCHIVE_WORK = 16_384;
const MAX_CONSECUTIVE_EMPTY_DEFLATE_BLOCKS = 32;
const MAX_STRING_LEN = 16_384;
const MAX_IDENT_LEN = 256;
const MAX_CONTAINER_LEN = 4096;
const MAX_TOTAL_ALLOC = 16_384;
const MAX_AUDIO_EVENTS = 128;

// Official public Pyxel 16-color RGB palette.
const PYXEL_PALETTE = new Uint8Array([
  0x00, 0x00, 0x00, // 0 black
  0x2b, 0x33, 0x5f, // 1 navy
  0x7e, 0x20, 0x72, // 2 purple
  0x19, 0x95, 0x9c, // 3 green/teal
  0x8b, 0x48, 0x52, // 4 brown
  0x39, 0x5c, 0x98, // 5 dark blue
  0xa9, 0xc1, 0xff, // 6 light blue
  0xee, 0xee, 0xee, // 7 white
  0xd4, 0x18, 0x6c, // 8 red
  0xd3, 0x84, 0x41, // 9 orange
  0xe9, 0xc3, 0x5b, // 10 yellow
  0x70, 0xc6, 0xa9, // 11 lime/mint
  0x76, 0x96, 0xde, // 12 cyan/sky
  0xa3, 0xa3, 0xa3, // 13 gray
  0xff, 0x97, 0x98, // 14 pink
  0xed, 0xc7, 0xb0, // 15 peach
]);

// Key constants matching public Pyxel numbering scheme (compact subset).
const PYXEL_KEYS = Object.freeze({
  KEY_UNKNOWN: 0,
  KEY_BACKSPACE: 8,
  KEY_TAB: 9,
  KEY_RETURN: 13,
  KEY_ESCAPE: 27,
  KEY_SPACE: 32,
  KEY_0: 48, KEY_1: 49, KEY_2: 50, KEY_3: 51, KEY_4: 52,
  KEY_5: 53, KEY_6: 54, KEY_7: 55, KEY_8: 56, KEY_9: 57,
  KEY_A: 97, KEY_B: 98, KEY_C: 99, KEY_D: 100, KEY_E: 101,
  KEY_F: 102, KEY_G: 103, KEY_H: 104, KEY_I: 105, KEY_J: 106,
  KEY_K: 107, KEY_L: 108, KEY_M: 109, KEY_N: 110, KEY_O: 111,
  KEY_P: 112, KEY_Q: 113, KEY_R: 114, KEY_S: 115, KEY_T: 116,
  KEY_U: 117, KEY_V: 118, KEY_W: 119, KEY_X: 120, KEY_Y: 121,
  KEY_Z: 122,
  KEY_RIGHT: 0x4000004f,
  KEY_LEFT: 0x40000050,
  KEY_DOWN: 0x40000051,
  KEY_UP: 0x40000052,
  MOUSE_BUTTON_LEFT: 0x50000001,
  MOUSE_BUTTON_MIDDLE: 0x50000002,
  MOUSE_BUTTON_RIGHT: 0x50000003,
  COLOR_BLACK: 0,
  COLOR_NAVY: 1,
  COLOR_PURPLE: 2,
  COLOR_GREEN: 3,
  COLOR_BROWN: 4,
  COLOR_DARK_BLUE: 5,
  COLOR_LIGHT_BLUE: 6,
  COLOR_WHITE: 7,
  COLOR_RED: 8,
  COLOR_ORANGE: 9,
  COLOR_YELLOW: 10,
  COLOR_LIME: 11,
  COLOR_CYAN: 12,
  COLOR_GRAY: 13,
  COLOR_PINK: 14,
  COLOR_PEACH: 15,
});

const DOM_KEY_TO_PYXEL = Object.freeze({
  ArrowRight: PYXEL_KEYS.KEY_RIGHT,
  ArrowLeft: PYXEL_KEYS.KEY_LEFT,
  ArrowDown: PYXEL_KEYS.KEY_DOWN,
  ArrowUp: PYXEL_KEYS.KEY_UP,
  " ": PYXEL_KEYS.KEY_SPACE,
  Enter: PYXEL_KEYS.KEY_RETURN,
  Escape: PYXEL_KEYS.KEY_ESCAPE,
  Backspace: PYXEL_KEYS.KEY_BACKSPACE,
  Tab: PYXEL_KEYS.KEY_TAB,
});

function mapDomKey(key) {
  if (typeof key === "number" && Number.isInteger(key)) return key;
  if (typeof key !== "string" || !key) return null;
  if (Object.prototype.hasOwnProperty.call(DOM_KEY_TO_PYXEL, key)) {
    return DOM_KEY_TO_PYXEL[key];
  }
  if (key.length === 1) {
    const code = key.toLowerCase().charCodeAt(0);
    if (code >= 32 && code <= 122) return code;
  }
  return null;
}

// Clean-room 4x6 ASCII bitmap font (3 bits wide + 1px spacing, 5 rows + 1px spacing; MSB in bit 2).
// Stored as 6 bytes per glyph, each byte is 3-bit row (bit 2 = x+0, bit 1 = x+1, bit 0 = x+2).
const FONT_4X6 = Object.freeze({
  0x20: [0, 0, 0, 0, 0, 0],
  0x21: [2, 2, 2, 0, 2, 0],
  0x22: [5, 5, 0, 0, 0, 0],
  0x23: [5, 7, 5, 7, 5, 0],
  0x24: [3, 6, 2, 3, 6, 0],
  0x25: [5, 1, 2, 4, 5, 0],
  0x26: [2, 5, 2, 5, 3, 0],
  0x27: [2, 2, 0, 0, 0, 0],
  0x28: [1, 2, 2, 2, 1, 0],
  0x29: [4, 2, 2, 2, 4, 0],
  0x2a: [0, 5, 2, 5, 0, 0],
  0x2b: [0, 2, 7, 2, 0, 0],
  0x2c: [0, 0, 0, 2, 4, 0],
  0x2d: [0, 0, 7, 0, 0, 0],
  0x2e: [0, 0, 0, 0, 2, 0],
  0x2f: [1, 1, 2, 4, 4, 0],
  0x30: [7, 5, 5, 5, 7, 0],
  0x31: [2, 6, 2, 2, 7, 0],
  0x32: [7, 1, 7, 4, 7, 0],
  0x33: [7, 1, 7, 1, 7, 0],
  0x34: [5, 5, 7, 1, 1, 0],
  0x35: [7, 4, 7, 1, 7, 0],
  0x36: [7, 4, 7, 5, 7, 0],
  0x37: [7, 1, 1, 2, 2, 0],
  0x38: [7, 5, 7, 5, 7, 0],
  0x39: [7, 5, 7, 1, 7, 0],
  0x3a: [0, 2, 0, 2, 0, 0],
  0x3b: [0, 2, 0, 2, 4, 0],
  0x3c: [1, 2, 4, 2, 1, 0],
  0x3d: [0, 7, 0, 7, 0, 0],
  0x3e: [4, 2, 1, 2, 4, 0],
  0x3f: [7, 1, 2, 0, 2, 0],
  0x40: [7, 5, 7, 4, 7, 0],
  0x41: [2, 5, 7, 5, 5, 0],
  0x42: [6, 5, 6, 5, 6, 0],
  0x43: [7, 4, 4, 4, 7, 0],
  0x44: [6, 5, 5, 5, 6, 0],
  0x45: [7, 4, 6, 4, 7, 0],
  0x46: [7, 4, 6, 4, 4, 0],
  0x47: [7, 4, 5, 5, 7, 0],
  0x48: [5, 5, 7, 5, 5, 0],
  0x49: [7, 2, 2, 2, 7, 0],
  0x4a: [1, 1, 1, 5, 7, 0],
  0x4b: [5, 5, 6, 5, 5, 0],
  0x4c: [4, 4, 4, 4, 7, 0],
  0x4d: [5, 7, 7, 5, 5, 0],
  0x4e: [7, 5, 5, 5, 5, 0],
  0x4f: [7, 5, 5, 5, 7, 0],
  0x50: [7, 5, 7, 4, 4, 0],
  0x51: [7, 5, 5, 7, 1, 0],
  0x52: [6, 5, 6, 5, 5, 0],
  0x53: [7, 4, 7, 1, 7, 0],
  0x54: [7, 2, 2, 2, 2, 0],
  0x55: [5, 5, 5, 5, 7, 0],
  0x56: [5, 5, 5, 5, 2, 0],
  0x57: [5, 5, 7, 7, 5, 0],
  0x58: [5, 5, 2, 5, 5, 0],
  0x59: [5, 5, 2, 2, 2, 0],
  0x5a: [7, 1, 2, 4, 7, 0],
  0x5b: [6, 4, 4, 4, 6, 0],
  0x5c: [4, 4, 2, 1, 1, 0],
  0x5d: [3, 1, 1, 1, 3, 0],
  0x5e: [2, 5, 0, 0, 0, 0],
  0x5f: [0, 0, 0, 0, 7, 0],
});

const ALLOWED_IMPORTS = new Set(["pyxel", "math"]);
const FORBIDDEN_BUILTINS = new Set([
  "open", "eval", "exec", "compile", "__import__",
  "getattr", "setattr", "delattr", "globals", "locals",
  "vars", "dir", "type", "breakpoint", "input",
  "memoryview", "object", "super", "classmethod", "staticmethod",
  "property", "bytes", "bytearray",
]);

export const PYXEL_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "pyxel",
  profileId: "pyxel-subset-v1",
  displayName: "Pyxel (Subset)",
  runtimeId: "pyxel-ast-subset",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "Pyxel",
    tier: "clean-room-subset",
    guestFormat: "Pyxel application archive / script (.pyxapp, .py)",
    scope:
      "Clean-room sandboxed Python/Pyxel AST subset (not full CPython or browser CPython WASM runtimes; fixed_bytecode_vm = false; blocks arbitrary stdlib imports, dunders, fs/net/exec/wall-clock; muted-metadata audio). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/pyxel.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/pyxel.mjs",
  status: "experimental",
  extensions: [".pyxapp"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: 16_777_216,
    maxFuelPerFrame: DEFAULT_MAX_FUEL,
    targetHz: 30,
    width: MAX_DIM,
    height: MAX_DIM,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-4", "keyboard", "pointer"],
    stepMode: "frame",
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/kitao/pyxel",
    revision: "f1cc9a06d5bcc268976ae0391185e4dfcf943927",
    noticesPath: "pkgs/id-explorer/platforms/notices/pyxel.json",
  },
  cabinetRoute: "/try/system/pyxel/",
});

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

// IEEE 802.3 CRC-32 lookup table.
const CRC32_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  }
  CRC32_TABLE[i] = c >>> 0;
}

function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

// Pure-JS bounded RFC 1951 DEFLATE (raw) decompressor.
// Enforces hard output cap AND compression ratio cap dynamically while inflating.
const LENGTH_BASE = [
  3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
  35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LENGTH_EXTRA = [
  0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
  3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE = [
  1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
  257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA = [
  0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
  7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
const CL_ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

function makeError(code, reason) {
  const err = new Error(reason);
  err.code = code;
  return err;
}

function buildHuffman(lengths) {
  let maxLen = 0;
  for (let i = 0; i < lengths.length; i++) {
    if (lengths[i] > maxLen) maxLen = lengths[i];
  }
  if (maxLen === 0) return { maxLen: 0, table: [] };
  if (maxLen > 15) throw makeError("corrupt_deflate", "Huffman code length exceeds 15 bits");
  const counts = new Int32Array(maxLen + 1);
  for (let i = 0; i < lengths.length; i++) {
    if (lengths[i] > 0) counts[lengths[i]]++;
  }
  // Check oversubscribed tree.
  let left = 1;
  for (let len = 1; len <= maxLen; len++) {
    left <<= 1;
    left -= counts[len];
    if (left < 0) throw makeError("corrupt_deflate", "oversubscribed Huffman tree");
  }
  const offsets = new Int32Array(maxLen + 1);
  for (let len = 1; len < maxLen; len++) {
    offsets[len + 1] = offsets[len] + counts[len];
  }
  const symbols = new Int32Array(lengths.length);
  for (let sym = 0; sym < lengths.length; sym++) {
    const l = lengths[sym];
    if (l > 0) {
      symbols[offsets[l]++] = sym;
    }
  }
  return { maxLen, counts, symbols };
}

const FIXED_LIT_LEN = (() => {
  const arr = new Uint8Array(288);
  for (let i = 0; i <= 143; i++) arr[i] = 8;
  for (let i = 144; i <= 255; i++) arr[i] = 9;
  for (let i = 256; i <= 279; i++) arr[i] = 7;
  for (let i = 280; i <= 287; i++) arr[i] = 8;
  return buildHuffman(arr);
})();

const FIXED_DIST = (() => {
  const arr = new Uint8Array(32);
  arr.fill(5);
  return buildHuffman(arr);
})();

function inflateRawBounded(
  src,
  maxOutBytes,
  maxRatio = MAX_COMPRESSION_RATIO,
  budget = { work: 0, maxWork: MAX_DEFLATE_ARCHIVE_WORK }
) {
  let bytePos = 0;
  let bitBuf = 0;
  let bitLen = 0;

  function needBits(n) {
    while (bitLen < n) {
      if (bytePos >= src.length) {
        throw makeError("corrupt_deflate", "unexpected end of deflate stream");
      }
      bitBuf |= src[bytePos++] << bitLen;
      bitLen += 8;
    }
  }

  function readBits(n) {
    if (n === 0) return 0;
    needBits(n);
    const val = bitBuf & ((1 << n) - 1);
    bitBuf >>>= n;
    bitLen -= n;
    return val;
  }

  function alignByte() {
    const drop = bitLen & 7;
    bitBuf >>>= drop;
    bitLen -= drop;
  }

  function decodeSym(huff) {
    if (huff.maxLen === 0) {
      throw makeError("corrupt_deflate", "empty Huffman tree");
    }
    let code = 0;
    let first = 0;
    let index = 0;
    for (let len = 1; len <= huff.maxLen; len++) {
      needBits(1);
      code |= bitBuf & 1;
      bitBuf >>>= 1;
      bitLen -= 1;
      const count = huff.counts[len];
      if (code - count < first) {
        return huff.symbols[index + (code - first)];
      }
      index += count;
      first += count;
      first <<= 1;
      code <<= 1;
    }
    throw makeError("corrupt_deflate", "invalid Huffman symbol");
  }

  const maxAllowed = Math.max(0, Math.min(maxOutBytes, MAX_ENTRY_BYTES));
  const out = [];
  let outLen = 0;

  function checkOutputGrowth(add) {
    outLen += add;
    if (outLen > maxAllowed) {
      throw makeError("zip_bomb", `decompressed entry exceeds cap (${maxAllowed} bytes)`);
    }
    if (outLen > RATIO_CHECK_FLOOR && src.length > 0 && outLen > src.length * maxRatio) {
      throw makeError("zip_bomb", `compression ratio exceeds ${maxRatio}:1 cap`);
    }
  }

  let bfinal = 0;
  let blocks = 0;
  let consecutiveEmptyBlocks = 0;
  while (!bfinal) {
    if (++blocks > MAX_DEFLATE_BLOCKS_PER_ENTRY) {
      throw makeError("zip_bomb", `excessive deflate block count (>${MAX_DEFLATE_BLOCKS_PER_ENTRY})`);
    }
    const blockStartOut = outLen;
    bfinal = readBits(1);
    const btype = readBits(2);
    budget.work += btype === 2 ? 16 : 1;
    if (budget.work > budget.maxWork) {
      throw makeError("zip_bomb", `archive deflate work budget exceeded (${budget.maxWork})`);
    }
    if (btype === 0) {
      alignByte();
      if (bitLen > 0) {
        // Put any unread buffered full bytes back into bytePos.
        bytePos -= bitLen >> 3;
        bitBuf = 0;
        bitLen = 0;
      }
      if (bytePos + 4 > src.length) {
        throw makeError("corrupt_deflate", "truncated stored deflate block header");
      }
      const len = src[bytePos] | (src[bytePos + 1] << 8);
      const nlen = src[bytePos + 2] | (src[bytePos + 3] << 8);
      bytePos += 4;
      if ((len ^ 0xffff) !== nlen) {
        throw makeError("corrupt_deflate", "stored block length complement mismatch");
      }
      if (bytePos + len > src.length) {
        throw makeError("corrupt_deflate", "truncated stored deflate block payload");
      }
      checkOutputGrowth(len);
      for (let i = 0; i < len; i++) {
        out.push(src[bytePos++]);
      }
    } else if (btype === 1 || btype === 2) {
      let litHuff = FIXED_LIT_LEN;
      let distHuff = FIXED_DIST;
      if (btype === 2) {
        const hlit = readBits(5) + 257;
        const hdist = readBits(5) + 1;
        const hclen = readBits(4) + 4;
        if (hlit > 286 || hdist > 30) {
          throw makeError("corrupt_deflate", "invalid dynamic Huffman header counts");
        }
        const clLengths = new Uint8Array(19);
        for (let i = 0; i < hclen; i++) {
          clLengths[CL_ORDER[i]] = readBits(3);
        }
        const clHuff = buildHuffman(clLengths);
        const totalCodes = hlit + hdist;
        const lengths = new Uint8Array(totalCodes);
        let idx = 0;
        while (idx < totalCodes) {
          const sym = decodeSym(clHuff);
          if (sym < 16) {
            lengths[idx++] = sym;
          } else if (sym === 16) {
            if (idx === 0) throw makeError("corrupt_deflate", "repeat length with no previous code");
            const rep = readBits(2) + 3;
            const prev = lengths[idx - 1];
            if (idx + rep > totalCodes) throw makeError("corrupt_deflate", "code length repeat overflow");
            for (let k = 0; k < rep; k++) lengths[idx++] = prev;
          } else if (sym === 17) {
            const rep = readBits(3) + 3;
            if (idx + rep > totalCodes) throw makeError("corrupt_deflate", "zero repeat overflow");
            idx += rep;
          } else if (sym === 18) {
            const rep = readBits(7) + 11;
            if (idx + rep > totalCodes) throw makeError("corrupt_deflate", "long zero repeat overflow");
            idx += rep;
          } else {
            throw makeError("corrupt_deflate", "invalid code-length symbol");
          }
        }
        litHuff = buildHuffman(lengths.subarray(0, hlit));
        distHuff = buildHuffman(lengths.subarray(hlit));
      }

      while (true) {
        const sym = decodeSym(litHuff);
        if (sym < 256) {
          checkOutputGrowth(1);
          out.push(sym);
        } else if (sym === 256) {
          break;
        } else if (sym <= 285) {
          const li = sym - 257;
          const length = LENGTH_BASE[li] + readBits(LENGTH_EXTRA[li]);
          const dsym = decodeSym(distHuff);
          if (dsym >= 30) throw makeError("corrupt_deflate", "invalid distance symbol");
          const dist = DIST_BASE[dsym] + readBits(DIST_EXTRA[dsym]);
          if (dist <= 0 || dist > outLen) {
            throw makeError("corrupt_deflate", "distance exceeds output window");
          }
          checkOutputGrowth(length);
          for (let k = 0; k < length; k++) {
            out.push(out[out.length - dist]);
          }
        } else {
          throw makeError("corrupt_deflate", "invalid literal/length symbol");
        }
      }
    } else {
      throw makeError("corrupt_deflate", "reserved deflate block type");
    }
    if (outLen === blockStartOut) {
      if (++consecutiveEmptyBlocks > MAX_CONSECUTIVE_EMPTY_DEFLATE_BLOCKS) {
        throw makeError("zip_bomb", "excessive consecutive empty deflate blocks");
      }
    } else {
      consecutiveEmptyBlocks = 0;
    }
  }

  return Uint8Array.from(out);
}

// Validate a ZIP entry path strictly against traversal/absolute/null/control chars.
function validateZipPath(rawPath) {
  if (typeof rawPath !== "string" || !rawPath.length || rawPath.length > 256) {
    return { ok: false, code: "path_traversal", reason: "invalid entry path length" };
  }
  if (/[\x00-\x1f\x7f]/.test(rawPath)) {
    return { ok: false, code: "path_traversal", reason: "control or null byte in entry path" };
  }
  if (rawPath.includes("\\")) {
    return { ok: false, code: "path_traversal", reason: "backslash forbidden in entry path" };
  }
  if (rawPath.startsWith("/")) {
    return { ok: false, code: "path_traversal", reason: "absolute entry path forbidden" };
  }
  if (/^[a-zA-Z]:/.test(rawPath)) {
    return { ok: false, code: "path_traversal", reason: "drive-letter entry path forbidden" };
  }
  const isDir = rawPath.endsWith("/");
  const trimmed = isDir ? rawPath.slice(0, -1) : rawPath;
  if (!trimmed) {
    return { ok: false, code: "path_traversal", reason: "empty entry path" };
  }
  const parts = trimmed.split("/");
  for (const part of parts) {
    if (!part || part === "." || part === "..") {
      return { ok: false, code: "path_traversal", reason: `unsafe path segment '${part}' in '${rawPath}'` };
    }
  }
  return { ok: true, normalized: parts.join("/") + (isDir ? "/" : ""), isDir };
}

function decodeStrictUtf8(bytes, label) {
  try {
    const decoder = new TextDecoder("utf-8", { fatal: true });
    const text = decoder.decode(bytes);
    if (text.includes("\0")) {
      return { ok: false, code: "binary_or_null", reason: `${label} contains null byte` };
    }
    return { ok: true, text };
  } catch {
    return { ok: false, code: "invalid_utf8", reason: `${label} is not valid UTF-8` };
  }
}

/**
 * Strictly parse and validate a .pyxapp (ZIP) package.
 * @param {Uint8Array | ArrayBuffer} inputBytes
 */
export function parsePyxapp(inputBytes) {
  if (!(inputBytes instanceof Uint8Array) && !(inputBytes instanceof ArrayBuffer)) {
    return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
  }
  const bytes = inputBytes instanceof Uint8Array ? new Uint8Array(inputBytes) : new Uint8Array(inputBytes.slice(0));
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "Pyxel package is empty" };
  }
  if (bytes.length > MAX_ROM_BYTES) {
    return { ok: false, code: "oversized_cartridge", reason: `Pyxel package exceeds ${MAX_ROM_BYTES} bytes` };
  }
  if (bytes.length < 22) {
    return { ok: false, code: "corrupt_zip", reason: "file too short to be a valid ZIP archive" };
  }

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  // Locate End of Central Directory (EOCD) signature 0x06054b50.
  const minEocdPos = Math.max(0, bytes.length - 22 - 65535);
  let eocdPos = -1;
  let totalEntries = 0;
  let cdSize = 0;
  let cdOffset = 0;
  let lastEocdError = null;
  for (let i = bytes.length - 22; i >= minEocdPos; i--) {
    if (view.getUint32(i, true) !== 0x06054b50) continue;
    const commentLen = view.getUint16(i + 20, true);
    if (i + 22 + commentLen !== bytes.length) continue;

    const cDiskNo = view.getUint16(i + 4, true);
    const cCdDisk = view.getUint16(i + 6, true);
    const cEntriesOnDisk = view.getUint16(i + 8, true);
    const cTotalEntries = view.getUint16(i + 10, true);
    const cCdSize = view.getUint32(i + 12, true);
    const cCdOffset = view.getUint32(i + 16, true);

    if (cDiskNo !== 0 || cCdDisk !== 0 || cEntriesOnDisk !== cTotalEntries) {
      if (!lastEocdError) lastEocdError = { ok: false, code: "unsupported_zip", reason: "multi-disk ZIP archives are rejected" };
      continue;
    }
    if (cTotalEntries === 0xffff || cCdSize === 0xffffffff || cCdOffset === 0xffffffff) {
      if (!lastEocdError) lastEocdError = { ok: false, code: "unsupported_zip", reason: "ZIP64 archives are rejected" };
      continue;
    }
    if (cTotalEntries === 0) {
      if (!lastEocdError) lastEocdError = { ok: false, code: "empty_zip", reason: "ZIP archive contains no entries" };
      continue;
    }
    if (cTotalEntries > MAX_ZIP_ENTRIES) {
      if (!lastEocdError) lastEocdError = { ok: false, code: "too_many_entries", reason: `ZIP archive exceeds ${MAX_ZIP_ENTRIES} entries` };
      continue;
    }
    if (cCdOffset + cCdSize > i || cCdOffset + 46 > i || view.getUint32(cCdOffset, true) !== 0x02014b50) {
      if (!lastEocdError) lastEocdError = { ok: false, code: "corrupt_zip", reason: "central directory overlaps EOCD or invalid signature" };
      continue;
    }

    eocdPos = i;
    totalEntries = cTotalEntries;
    cdSize = cCdSize;
    cdOffset = cCdOffset;
    break;
  }
  if (eocdPos < 0) {
    return lastEocdError || { ok: false, code: "corrupt_zip", reason: "missing ZIP End of Central Directory record" };
  }

  const decoder = new TextDecoder("utf-8", { fatal: true });
  const files = new Map();
  const seenLower = new Set();
  const ranges = [];
  const inflateBudget = { work: 0, maxWork: MAX_DEFLATE_ARCHIVE_WORK };
  let cursor = cdOffset;
  let totalUncompressed = 0;

  for (let i = 0; i < totalEntries; i++) {
    if (cursor + 46 > cdOffset + cdSize) {
      return { ok: false, code: "corrupt_zip", reason: "truncated central directory header" };
    }
    if (view.getUint32(cursor, true) !== 0x02014b50) {
      return { ok: false, code: "corrupt_zip", reason: "invalid central directory header signature" };
    }
    const verMadeBy = view.getUint16(cursor + 4, true);
    const gpFlag = view.getUint16(cursor + 8, true);
    const method = view.getUint16(cursor + 10, true);
    const crcExpected = view.getUint32(cursor + 16, true);
    const compSize = view.getUint32(cursor + 20, true);
    const uncompSize = view.getUint32(cursor + 24, true);
    const nameLen = view.getUint16(cursor + 28, true);
    const extraLen = view.getUint16(cursor + 30, true);
    const commentLen = view.getUint16(cursor + 32, true);
    const diskStart = view.getUint16(cursor + 34, true);
    const extAttr = view.getUint32(cursor + 38, true);
    const localOffset = view.getUint32(cursor + 42, true);

    const headerEnd = cursor + 46 + nameLen + extraLen + commentLen;
    if (headerEnd > cdOffset + cdSize) {
      return { ok: false, code: "corrupt_zip", reason: "central directory entry exceeds directory bounds" };
    }
    if (diskStart !== 0) {
      return { ok: false, code: "unsupported_zip", reason: "multi-disk entry rejected" };
    }
    if ((gpFlag & 0x0001) !== 0) {
      return { ok: false, code: "encrypted_zip", reason: "encrypted ZIP entries are rejected" };
    }
    if ((gpFlag & 0x0008) !== 0) {
      return { ok: false, code: "unsupported_zip", reason: "streaming data-descriptor entries are rejected" };
    }
    if (method !== 0 && method !== 8) {
      return { ok: false, code: "unsupported_compression", reason: `unsupported ZIP compression method ${method}` };
    }
    if (compSize === 0xffffffff || uncompSize === 0xffffffff || localOffset === 0xffffffff) {
      return { ok: false, code: "unsupported_zip", reason: "ZIP64 entry fields are rejected" };
    }
    // Check Unix symlink attribute (version made by UNIX=3, file mode S_IFLNK=0120000).
    const madeByOs = (verMadeBy >> 8) & 0xff;
    if (madeByOs === 3 && ((extAttr >>> 16) & 0o170000) === 0o120000) {
      return { ok: false, code: "symlink_forbidden", reason: "ZIP symlink entry rejected" };
    }

    let entryName;
    try {
      entryName = decoder.decode(bytes.subarray(cursor + 46, cursor + 46 + nameLen));
    } catch {
      return { ok: false, code: "path_traversal", reason: "entry filename is not valid UTF-8" };
    }
    const pathRes = validateZipPath(entryName);
    if (!pathRes.ok) return pathRes;
    const lowerKey = pathRes.normalized.toLowerCase();
    if (seenLower.has(lowerKey)) {
      return { ok: false, code: "duplicate_entry", reason: `duplicate ZIP entry '${pathRes.normalized}'` };
    }
    seenLower.add(lowerKey);

    if (localOffset + 30 > cdOffset) {
      return { ok: false, code: "corrupt_zip", reason: "local file header overlaps central directory" };
    }
    if (view.getUint32(localOffset, true) !== 0x04034b50) {
      return { ok: false, code: "corrupt_zip", reason: "invalid local file header signature" };
    }
    const localFlag = view.getUint16(localOffset + 6, true);
    const localMethod = view.getUint16(localOffset + 8, true);
    const localCrc = view.getUint32(localOffset + 14, true);
    const localCompSize = view.getUint32(localOffset + 18, true);
    const localUncompSize = view.getUint32(localOffset + 22, true);
    const localNameLen = view.getUint16(localOffset + 26, true);
    const localExtraLen = view.getUint16(localOffset + 28, true);
    const dataStart = localOffset + 30 + localNameLen + localExtraLen;
    const dataEnd = dataStart + compSize;

    if (dataEnd > cdOffset) {
      return { ok: false, code: "corrupt_zip", reason: "local entry data overlaps central directory" };
    }
    if (
      (localFlag & 0x0009) !== 0 ||
      localMethod !== method ||
      localCrc !== crcExpected ||
      localCompSize !== compSize ||
      localUncompSize !== uncompSize ||
      localNameLen !== nameLen
    ) {
      return { ok: false, code: "header_mismatch", reason: `local/central header mismatch for '${pathRes.normalized}'` };
    }
    let localName;
    try {
      localName = decoder.decode(bytes.subarray(localOffset + 30, localOffset + 30 + localNameLen));
    } catch {
      return { ok: false, code: "path_traversal", reason: "local filename is not valid UTF-8" };
    }
    if (localName !== entryName) {
      return { ok: false, code: "header_mismatch", reason: `local/central filename mismatch for '${pathRes.normalized}'` };
    }

    ranges.push({ start: localOffset, end: dataEnd, name: pathRes.normalized });

    if (uncompSize > MAX_ENTRY_BYTES) {
      return { ok: false, code: "zip_bomb", reason: `entry '${pathRes.normalized}' exceeds ${MAX_ENTRY_BYTES} byte cap` };
    }
    if (totalUncompressed + uncompSize > MAX_TOTAL_UNCOMPRESSED) {
      return { ok: false, code: "zip_bomb", reason: `total uncompressed size exceeds ${MAX_TOTAL_UNCOMPRESSED} bytes` };
    }
    if (uncompSize > RATIO_CHECK_FLOOR && (compSize === 0 || uncompSize > compSize * MAX_COMPRESSION_RATIO)) {
      return { ok: false, code: "zip_bomb", reason: `entry '${pathRes.normalized}' exceeds ${MAX_COMPRESSION_RATIO}:1 ratio cap` };
    }

    if (!pathRes.isDir) {
      const compData = bytes.subarray(dataStart, dataEnd);
      let raw;
      if (method === 0) {
        if (compSize !== uncompSize) {
          return { ok: false, code: "corrupt_zip", reason: `stored entry size mismatch for '${pathRes.normalized}'` };
        }
        raw = new Uint8Array(compData);
      } else {
        try {
          raw = inflateRawBounded(
            compData,
            Math.min(MAX_ENTRY_BYTES, MAX_TOTAL_UNCOMPRESSED - totalUncompressed),
            MAX_COMPRESSION_RATIO,
            inflateBudget
          );
        } catch (err) {
          return { ok: false, code: err.code || "corrupt_deflate", reason: err.message };
        }
      }
      if (raw.length !== uncompSize) {
        return { ok: false, code: "corrupt_zip", reason: `uncompressed size mismatch for '${pathRes.normalized}'` };
      }
      const actualCrc = crc32(raw);
      if (actualCrc !== crcExpected) {
        return { ok: false, code: "crc_mismatch", reason: `CRC-32 mismatch for '${pathRes.normalized}'` };
      }
      totalUncompressed += raw.length;
      files.set(pathRes.normalized, raw);
    }

    cursor = headerEnd;
  }

  if (cursor !== cdOffset + cdSize) {
    return { ok: false, code: "corrupt_zip", reason: "central directory trailing bytes mismatch" };
  }

  // Detect overlapping entry byte ranges.
  ranges.sort((a, b) => a.start - b.start);
  for (let i = 1; i < ranges.length; i++) {
    if (ranges[i].start < ranges[i - 1].end) {
      return {
        ok: false,
        code: "overlapping_entries",
        reason: `overlapping ZIP entry byte ranges: '${ranges[i - 1].name}' and '${ranges[i].name}'`,
      };
    }
  }

  // Require .pyxapp_startup_script (either at root or inside single top-level dir).
  let startupKey = null;
  let rootPrefix = "";
  for (const key of files.keys()) {
    if (key === ".pyxapp_startup_script") {
      startupKey = key;
      rootPrefix = "";
      break;
    }
    const parts = key.split("/");
    if (parts.length === 2 && parts[1] === ".pyxapp_startup_script") {
      startupKey = key;
      rootPrefix = parts[0] + "/";
      break;
    }
  }
  if (!startupKey) {
    return { ok: false, code: "missing_startup_script", reason: "missing .pyxapp_startup_script in .pyxapp archive" };
  }

  const startupUtf8 = decodeStrictUtf8(files.get(startupKey), ".pyxapp_startup_script");
  if (!startupUtf8.ok) return startupUtf8;
  const relScript = startupUtf8.text.trim();
  const scriptPathCheck = validateZipPath(relScript);
  if (!scriptPathCheck.ok || scriptPathCheck.isDir) {
    return { ok: false, code: "path_traversal", reason: `invalid startup script path '${relScript}'` };
  }
  const fullScriptKey = rootPrefix + scriptPathCheck.normalized;
  if (!files.has(fullScriptKey)) {
    return { ok: false, code: "missing_entry_script", reason: `startup script '${relScript}' not found in archive` };
  }
  if (!fullScriptKey.endsWith(".py")) {
    return { ok: false, code: "invalid_entry_script", reason: `startup script '${relScript}' must end with .py` };
  }

  const sourceRes = decodeStrictUtf8(files.get(fullScriptKey), fullScriptKey);
  if (!sourceRes.ok) return sourceRes;

  return {
    ok: true,
    startupScript: fullScriptKey,
    source: sourceRes.text,
    files,
    entryCount: files.size,
    totalUncompressed,
  };
}

// ---------- Python-subset Lexer (with INDENT / DEDENT) ----------

const PY_KEYWORDS = new Set([
  "import", "from", "as", "def", "return", "class",
  "if", "elif", "else", "while", "for", "in",
  "break", "continue", "pass", "global",
  "and", "or", "not", "True", "False", "None",
]);

function lexPython(source, budget = null) {
  const tokens = [];
  const indentStack = [0];
  let parenDepth = 0;
  let i = 0;
  let line = 1;
  const n = source.length;
  let atLineStart = true;

  function pushToken(tok) {
    tokens.push(tok);
    if (budget) {
      if (++budget.tokens > MAX_TOKENS) {
        throw makeError("token_limit", "source exceeds maximum token limit");
      }
    } else if (tokens.length > MAX_TOKENS) {
      throw makeError("token_limit", "source exceeds maximum token limit");
    }
  }

  if (budget && budget.tokens > MAX_TOKENS) {
    throw makeError("token_limit", "source exceeds maximum token limit");
  }

  while (i < n) {
    if (budget ? budget.tokens > MAX_TOKENS : tokens.length > MAX_TOKENS) {
      throw makeError("token_limit", "source exceeds maximum token limit");
    }
    if (atLineStart && parenDepth === 0) {
      let col = 0;
      let j = i;
      while (j < n && (source[j] === " " || source[j] === "\t")) {
        if (source[j] === "\t") col += 4 - (col % 4);
        else col += 1;
        j++;
      }
      if (j >= n) {
        i = j;
        break;
      }
      if (source[j] === "\r") {
        i = j + (source[j + 1] === "\n" ? 2 : 1);
        line++;
        continue;
      }
      if (source[j] === "\n") {
        i = j + 1;
        line++;
        continue;
      }
      if (source[j] === "#") {
        while (j < n && source[j] !== "\n" && source[j] !== "\r") j++;
        i = j;
        continue;
      }
      i = j;
      atLineStart = false;
      const top = indentStack[indentStack.length - 1];
      if (col > top) {
        indentStack.push(col);
        pushToken({ type: "INDENT", value: col, line });
      } else {
        while (col < indentStack[indentStack.length - 1]) {
          indentStack.pop();
          pushToken({ type: "DEDENT", value: col, line });
        }
        if (col !== indentStack[indentStack.length - 1]) {
          throw makeError("syntax_error", `inconsistent indentation at line ${line}`);
        }
      }
    }

    const ch = source[i];
    if (ch === " " || ch === "\t") {
      i++;
      continue;
    }
    if (ch === "#") {
      while (i < n && source[i] !== "\n" && source[i] !== "\r") i++;
      continue;
    }
    if (ch === "\\") {
      if (source[i + 1] === "\n") {
        i += 2;
        line++;
        continue;
      }
      if (source[i + 1] === "\r" && source[i + 2] === "\n") {
        i += 3;
        line++;
        continue;
      }
      throw makeError("syntax_error", `unexpected backslash at line ${line}`);
    }
    if (ch === "\r" || ch === "\n") {
      if (ch === "\r" && source[i + 1] === "\n") i += 2;
      else i += 1;
      line++;
      if (parenDepth === 0) {
        if (tokens.length > 0 && tokens[tokens.length - 1].type !== "NEWLINE") {
          pushToken({ type: "NEWLINE", value: "\n", line });
        }
        atLineStart = true;
      }
      continue;
    }

    // f-string prefix
    if ((ch === "f" || ch === "F") && (source[i + 1] === '"' || source[i + 1] === "'")) {
      const startLine = line;
      i++;
      const quote = source[i];
      const triple = source[i + 1] === quote && source[i + 2] === quote;
      i += triple ? 3 : 1;
      let val = "";
      let chunkStart = i;
      let closed = false;
      while (i < n) {
        if (triple && source[i] === quote && source[i + 1] === quote && source[i + 2] === quote) {
          val += source.slice(chunkStart, i);
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          i += 3;
          closed = true;
          break;
        }
        if (!triple && source[i] === quote) {
          val += source.slice(chunkStart, i);
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          i++;
          closed = true;
          break;
        }
        if (source[i] === "\\") {
          val += source.slice(chunkStart, i);
          i++;
          if (i >= n) {
            chunkStart = i;
            break;
          }
          const esc = source[i++];
          if (esc === "n") val += "\n";
          else if (esc === "t") val += "\t";
          else if (esc === "r") val += "\r";
          else val += esc;
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          chunkStart = i;
        } else {
          if (source[i] === "\n") line++;
          i++;
          if (val.length + (i - chunkStart) > MAX_STRING_LEN) {
            throw makeError("memory_limit", "string literal too long");
          }
        }
      }
      if (!closed) throw makeError("syntax_error", `unterminated f-string at line ${startLine}`);
      pushToken({ type: "FSTRING", value: val, line: startLine });
      continue;
    }

    // Regular strings
    if (ch === '"' || ch === "'") {
      const startLine = line;
      const quote = ch;
      const triple = source[i + 1] === quote && source[i + 2] === quote;
      i += triple ? 3 : 1;
      let val = "";
      let chunkStart = i;
      let closed = false;
      while (i < n) {
        if (triple && source[i] === quote && source[i + 1] === quote && source[i + 2] === quote) {
          val += source.slice(chunkStart, i);
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          i += 3;
          closed = true;
          break;
        }
        if (!triple && source[i] === quote) {
          val += source.slice(chunkStart, i);
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          i++;
          closed = true;
          break;
        }
        if (source[i] === "\\") {
          val += source.slice(chunkStart, i);
          i++;
          if (i >= n) {
            chunkStart = i;
            break;
          }
          const esc = source[i++];
          if (esc === "n") val += "\n";
          else if (esc === "t") val += "\t";
          else if (esc === "r") val += "\r";
          else val += esc;
          if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
          chunkStart = i;
        } else {
          if (source[i] === "\n") line++;
          i++;
          if (val.length + (i - chunkStart) > MAX_STRING_LEN) {
            throw makeError("memory_limit", "string literal too long");
          }
        }
      }
      if (!closed) throw makeError("syntax_error", `unterminated string at line ${startLine}`);
      pushToken({ type: "STRING", value: val, line: startLine });
      continue;
    }

    // Numbers
    if ((ch >= "0" && ch <= "9") || (ch === "." && source[i + 1] >= "0" && source[i + 1] <= "9")) {
      const start = i;
      if (ch === "0" && (source[i + 1] === "x" || source[i + 1] === "X")) {
        i += 2;
        const hexStart = i;
        while (i < n && /[0-9a-fA-F_]/.test(source[i])) i++;
        const digits = source.slice(hexStart, i).replace(/_/g, "");
        if (digits.length === 0) {
          throw makeError("syntax_error", `invalid hex literal at line ${line}`);
        }
        const hexVal = parseInt(digits, 16);
        if (!Number.isFinite(hexVal)) {
          throw makeError("syntax_error", `hex literal overflow at line ${line}`);
        }
        pushToken({ type: "NUMBER", value: hexVal, line });
      } else {
        while (i < n && /[0-9_]/.test(source[i])) i++;
        if (source[i] === "." && source[i + 1] !== ".") {
          i++;
          while (i < n && /[0-9_]/.test(source[i])) i++;
        }
        if (source[i] === "e" || source[i] === "E") {
          i++;
          if (source[i] === "+" || source[i] === "-") i++;
          while (i < n && /[0-9]/.test(source[i])) i++;
        }
        const raw = source.slice(start, i).replace(/_/g, "");
        const num = Number(raw);
        if (!Number.isFinite(num)) throw makeError("syntax_error", `invalid number '${raw}' at line ${line}`);
        pushToken({ type: "NUMBER", value: num, line });
      }
      continue;
    }

    // Identifiers & keywords
    if ((ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_") {
      const start = i;
      while (i < n) {
        const cc = source.charCodeAt(i);
        if (!((cc >= 97 && cc <= 122) || (cc >= 65 && cc <= 90) || (cc >= 48 && cc <= 57) || cc === 95)) break;
        i++;
        if (i - start > MAX_IDENT_LEN) {
          throw makeError("syntax_error", `identifier exceeds maximum length (${MAX_IDENT_LEN}) at line ${line}`);
        }
      }
      const word = source.slice(start, i);
      pushToken({ type: PY_KEYWORDS.has(word) ? "KW" : "ID", value: word, line });
      continue;
    }

    // 3-char operators
    const three = source.slice(i, i + 3);
    if (three === "//=" || three === "**=" || three === "<<=" || three === ">>=") {
      pushToken({ type: "OP", value: three, line });
      i += 3;
      continue;
    }
    // 2-char operators
    const two = source.slice(i, i + 2);
    if (
      two === "//" || two === "**" || two === "==" || two === "!=" ||
      two === "<=" || two === ">=" || two === "+=" || two === "-=" ||
      two === "*=" || two === "/=" || two === "%=" || two === "<<" ||
      two === ">>" || two === "->"
    ) {
      pushToken({ type: "OP", value: two, line });
      i += 2;
      continue;
    }

    // 1-char delimiters / operators
    if ("()[]{}".includes(ch)) {
      if ("([{".includes(ch)) parenDepth++;
      else parenDepth = Math.max(0, parenDepth - 1);
      pushToken({ type: "PUNCT", value: ch, line });
      i++;
      continue;
    }
    if (",:.;".includes(ch)) {
      pushToken({ type: "PUNCT", value: ch, line });
      i++;
      continue;
    }
    if ("+-*/%<>=&|^~".includes(ch)) {
      pushToken({ type: "OP", value: ch, line });
      i++;
      continue;
    }
    throw makeError("syntax_error", `unexpected character '${ch}' at line ${line}`);
  }

  if (tokens.length > 0 && tokens[tokens.length - 1].type !== "NEWLINE") {
    pushToken({ type: "NEWLINE", value: "\n", line });
  }
  while (indentStack.length > 1) {
    indentStack.pop();
    pushToken({ type: "DEDENT", value: 0, line });
  }
  pushToken({ type: "EOF", value: "", line });
  return tokens;
}

// ---------- Python-subset Recursive-Descent Parser ----------

function parsePython(source, baseDepth = 0, budget = { tokens: 0, fstringInterps: 0 }) {
  if (baseDepth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
  const tokens = lexPython(source, budget);
  let pos = 0;

  const peek = (off = 0) => tokens[pos + off] || tokens[tokens.length - 1];
  const consume = () => tokens[pos++];
  const match = (type, value) => {
    const t = peek();
    if (t.type === type && (value === undefined || t.value === value)) {
      pos++;
      return t;
    }
    return null;
  };
  const expect = (type, value) => {
    const t = match(type, value);
    if (!t) {
      const got = peek();
      throw makeError("syntax_error", `expected ${value ?? type} at line ${got.line}, got '${got.value}'`);
    }
    return t;
  };

  function skipNewlines() {
    while (peek().type === "NEWLINE") pos++;
  }

  function parseBlock(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
    if (peek().type === "NEWLINE") {
      skipNewlines();
      expect("INDENT");
      const stmts = [];
      while (peek().type !== "DEDENT" && peek().type !== "EOF") {
        skipNewlines();
        if (peek().type === "DEDENT" || peek().type === "EOF") break;
        stmts.push(...parseStatement(depth + 1));
      }
      expect("DEDENT");
      return stmts;
    }
    // Single-line suite
    return parseSimpleStmts(depth + 1);
  }

  function parseParams(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
    expect("PUNCT", "(");
    const params = [];
    while (!(peek().type === "PUNCT" && peek().value === ")")) {
      const nameTok = expect("ID");
      let def = null;
      if (match("PUNCT", ":")) {
        parseExpr(depth + 1); // ignore type annotation
      }
      if (match("OP", "=")) {
        def = parseExpr(depth + 1);
      }
      params.push({ name: nameTok.value, default: def });
      if (!match("PUNCT", ",")) break;
    }
    expect("PUNCT", ")");
    return params;
  }

  function parseStatement(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
    const t = peek();
    if (t.type === "KW" && t.value === "def") {
      consume();
      const name = expect("ID").value;
      const params = parseParams(depth + 1);
      if (match("OP", "->")) {
        parseExpr(depth + 1); // ignore return type annotation
      }
      expect("PUNCT", ":");
      const body = parseBlock(depth + 1);
      return [{ type: "Def", name, params, body, line: t.line }];
    }
    if (t.type === "KW" && t.value === "class") {
      consume();
      const name = expect("ID").value;
      const bases = [];
      if (match("PUNCT", "(")) {
        while (!(peek().type === "PUNCT" && peek().value === ")")) {
          bases.push(parseExpr(depth + 1));
          if (!match("PUNCT", ",")) break;
        }
        expect("PUNCT", ")");
      }
      expect("PUNCT", ":");
      const body = parseBlock(depth + 1);
      return [{ type: "Class", name, bases, body, line: t.line }];
    }
    if (t.type === "KW" && t.value === "if") {
      consume();
      const test = parseExpr(depth + 1);
      expect("PUNCT", ":");
      const body = parseBlock(depth + 1);
      const branches = [{ test, body }];
      let orelse = [];
      while (true) {
        skipNewlines();
        if (peek().type === "KW" && peek().value === "elif") {
          consume();
          const eTest = parseExpr(depth + 1);
          expect("PUNCT", ":");
          branches.push({ test: eTest, body: parseBlock(depth + 1) });
        } else if (peek().type === "KW" && peek().value === "else") {
          consume();
          expect("PUNCT", ":");
          orelse = parseBlock(depth + 1);
          break;
        } else {
          break;
        }
      }
      return [{ type: "If", branches, orelse, line: t.line }];
    }
    if (t.type === "KW" && t.value === "while") {
      consume();
      const test = parseExpr(depth + 1);
      expect("PUNCT", ":");
      const body = parseBlock(depth + 1);
      return [{ type: "While", test, body, line: t.line }];
    }
    if (t.type === "KW" && t.value === "for") {
      consume();
      const targets = [expect("ID").value];
      while (match("PUNCT", ",")) {
        targets.push(expect("ID").value);
      }
      expect("KW", "in");
      const iter = parseExpr(depth + 1);
      expect("PUNCT", ":");
      const body = parseBlock(depth + 1);
      return [{ type: "For", targets, iter, body, line: t.line }];
    }
    return parseSimpleStmts(depth);
  }

  function parseSimpleStmts(depth) {
    const out = [];
    out.push(parseSimpleStmt(depth));
    while (match("PUNCT", ";")) {
      if (peek().type === "NEWLINE" || peek().type === "EOF") break;
      out.push(parseSimpleStmt(depth));
    }
    if (peek().type === "NEWLINE") consume();
    return out;
  }

  function parseDottedName() {
    const parts = [expect("ID").value];
    while (match("PUNCT", ".")) {
      parts.push(expect("ID").value);
    }
    return parts.join(".");
  }

  function parseSimpleStmt(depth) {
    const t = peek();
    if (t.type === "KW" && t.value === "pass") {
      consume();
      return { type: "Pass", line: t.line };
    }
    if (t.type === "KW" && t.value === "break") {
      consume();
      return { type: "Break", line: t.line };
    }
    if (t.type === "KW" && t.value === "continue") {
      consume();
      return { type: "Continue", line: t.line };
    }
    if (t.type === "KW" && t.value === "return") {
      consume();
      if (peek().type === "NEWLINE" || peek().type === "PUNCT" && peek().value === ";" || peek().type === "EOF") {
        return { type: "Return", value: null, line: t.line };
      }
      return { type: "Return", value: parseTupleOrExpr(depth + 1), line: t.line };
    }
    if (t.type === "KW" && t.value === "global") {
      consume();
      const names = [expect("ID").value];
      while (match("PUNCT", ",")) names.push(expect("ID").value);
      return { type: "Global", names, line: t.line };
    }
    if (t.type === "KW" && t.value === "import") {
      consume();
      const entries = [];
      do {
        const mod = parseDottedName();
        const alias = match("KW", "as") ? expect("ID").value : null;
        entries.push({ mod, alias });
      } while (match("PUNCT", ","));
      return { type: "Import", entries, line: t.line };
    }
    if (t.type === "KW" && t.value === "from") {
      consume();
      let level = 0;
      while (match("PUNCT", ".")) level++;
      const mod = (peek().type === "ID") ? parseDottedName() : "";
      expect("KW", "import");
      const names = [];
      if (match("OP", "*")) {
        names.push({ name: "*", alias: null });
      } else {
        do {
          const name = expect("ID").value;
          const alias = match("KW", "as") ? expect("ID").value : null;
          names.push({ name, alias });
        } while (match("PUNCT", ","));
      }
      return { type: "ImportFrom", level, mod, names, line: t.line };
    }

    const lhs = parseTupleOrExpr(depth + 1);
    const opTok = peek();
    if (opTok.type === "OP" && opTok.value === "=") {
      consume();
      const value = parseTupleOrExpr(depth + 1);
      return { type: "Assign", target: lhs, value, line: t.line };
    }
    if (opTok.type === "OP" && ["+=", "-=", "*=", "/=", "//=", "%="].includes(opTok.value)) {
      consume();
      const value = parseExpr(depth + 1);
      return { type: "AugAssign", op: opTok.value, target: lhs, value, line: t.line };
    }
    return { type: "ExprStmt", expr: lhs, line: t.line };
  }

  function parseTupleOrExpr(depth) {
    const first = parseExpr(depth);
    if (peek().type === "PUNCT" && peek().value === ",") {
      const items = [first];
      while (match("PUNCT", ",")) {
        if (
          peek().type === "NEWLINE" ||
          peek().type === "EOF" ||
          (peek().type === "PUNCT" && ";)]}".includes(peek().value)) ||
          (peek().type === "OP" && peek().value === "=")
        ) {
          break;
        }
        items.push(parseExpr(depth));
      }
      return { type: "Tuple", items, line: first.line };
    }
    return first;
  }

  function parseExpr(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const expr = parseOr(depth);
    if (peek().type === "KW" && peek().value === "if") {
      const line = consume().line;
      const test = parseOr(depth + 1);
      expect("KW", "else");
      const orelse = parseExpr(depth + 1);
      return { type: "Ternary", test, body: expr, orelse, line };
    }
    return expr;
  }

  function parseOr(depth) {
    let left = parseAnd(depth);
    let d = depth;
    while (peek().type === "KW" && peek().value === "or") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      left = { type: "BoolOp", op, left, right: parseAnd(d), line: left.line };
    }
    return left;
  }

  function parseAnd(depth) {
    let left = parseNot(depth);
    let d = depth;
    while (peek().type === "KW" && peek().value === "and") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      left = { type: "BoolOp", op, left, right: parseNot(d), line: left.line };
    }
    return left;
  }

  function parseNot(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    if (peek().type === "KW" && peek().value === "not") {
      const t = consume();
      return { type: "Unary", op: "not", arg: parseNot(depth + 1), line: t.line };
    }
    return parseCompare(depth);
  }

  function parseCompare(depth) {
    const left = parseBitOr(depth);
    const ops = [];
    const comps = [];
    let d = depth;
    while (true) {
      const t = peek();
      if (t.type === "OP" && ["==", "!=", "<", "<=", ">", ">="].includes(t.value)) {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        ops.push(consume().value);
        comps.push(parseBitOr(d));
      } else if (t.type === "KW" && t.value === "in") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        ops.push("in");
        comps.push(parseBitOr(d));
      } else if (t.type === "KW" && t.value === "not" && peek(1).type === "KW" && peek(1).value === "in") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        consume();
        ops.push("not in");
        comps.push(parseBitOr(d));
      } else {
        break;
      }
    }
    if (ops.length === 0) return left;
    return { type: "Compare", left, ops, comps, line: left.line };
  }

  function parseBitOr(depth) {
    let left = parseBitXor(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "|") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      left = { type: "BinOp", op: "|", left, right: parseBitXor(d), line: left.line };
    }
    return left;
  }

  function parseBitXor(depth) {
    let left = parseBitAnd(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "^") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      left = { type: "BinOp", op: "^", left, right: parseBitAnd(d), line: left.line };
    }
    return left;
  }

  function parseBitAnd(depth) {
    let left = parseShift(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "&") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      left = { type: "BinOp", op: "&", left, right: parseShift(d), line: left.line };
    }
    return left;
  }

  function parseShift(depth) {
    let left = parseAdd(depth);
    let d = depth;
    while (peek().type === "OP" && (peek().value === "<<" || peek().value === ">>")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      left = { type: "BinOp", op, left, right: parseAdd(d), line: left.line };
    }
    return left;
  }

  function parseAdd(depth) {
    let left = parseMul(depth);
    let d = depth;
    while (peek().type === "OP" && (peek().value === "+" || peek().value === "-")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      left = { type: "BinOp", op, left, right: parseMul(d), line: left.line };
    }
    return left;
  }

  function parseMul(depth) {
    let left = parseUnary(depth);
    let d = depth;
    while (peek().type === "OP" && ["*", "/", "//", "%"].includes(peek().value)) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      left = { type: "BinOp", op, left, right: parseUnary(d), line: left.line };
    }
    return left;
  }

  function parseUnary(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const t = peek();
    if (t.type === "OP" && (t.value === "-" || t.value === "+" || t.value === "~")) {
      consume();
      return { type: "Unary", op: t.value, arg: parseUnary(depth + 1), line: t.line };
    }
    return parsePow(depth);
  }

  function parsePow(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const base = parsePostfix(depth);
    if (peek().type === "OP" && peek().value === "**") {
      consume();
      return { type: "BinOp", op: "**", left: base, right: parseUnary(depth + 1), line: base.line };
    }
    return base;
  }

  function parsePostfix(depth) {
    let expr = parsePrimary(depth);
    let d = depth;
    while (true) {
      const t = peek();
      if (t.type === "PUNCT" && t.value === "(") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        const args = [];
        const kwargs = [];
        while (!(peek().type === "PUNCT" && peek().value === ")")) {
          if (peek().type === "ID" && peek(1).type === "OP" && peek(1).value === "=") {
            const k = consume().value;
            consume();
            kwargs.push({ name: k, value: parseExpr(d) });
          } else {
            args.push(parseExpr(d));
          }
          if (!match("PUNCT", ",")) break;
        }
        expect("PUNCT", ")");
        expr = { type: "Call", callee: expr, args, kwargs, line: t.line };
      } else if (t.type === "PUNCT" && t.value === ".") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        const attr = expect("ID").value;
        expr = { type: "Member", object: expr, attr, line: t.line };
      } else if (t.type === "PUNCT" && t.value === "[") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        let start = null;
        let stop = null;
        let step = null;
        let isSlice = false;
        if (!(peek().type === "PUNCT" && peek().value === ":")) {
          start = parseExpr(d);
        }
        if (match("PUNCT", ":")) {
          isSlice = true;
          if (!(peek().type === "PUNCT" && (peek().value === ":" || peek().value === "]"))) {
            stop = parseExpr(d);
          }
          if (match("PUNCT", ":")) {
            if (!(peek().type === "PUNCT" && peek().value === "]")) {
              step = parseExpr(d);
            }
          }
        }
        expect("PUNCT", "]");
        expr = isSlice
          ? { type: "Slice", object: expr, start, stop, step, line: t.line }
          : { type: "Index", object: expr, index: start, line: t.line };
      } else {
        break;
      }
    }
    return expr;
  }

  function parseFStringParts(raw, line, outerDepth = 0) {
    if (outerDepth > MAX_AST_DEPTH) throw makeError("ast_depth", "f-string too deeply nested");
    const parts = [];
    let i = 0;
    let buf = "";
    let litStart = 0;
    while (i < raw.length) {
      const ch = raw[i];
      if (ch === "{") {
        if (i > litStart) buf += raw.slice(litStart, i);
        if (raw[i + 1] === "{") {
          buf += "{";
          i += 2;
          litStart = i;
          continue;
        }
        if (buf) {
          parts.push({ type: "Literal", value: buf, line });
          buf = "";
        }
        i++;
        let depth = 1;
        const exprStart = i;
        let exprEnd = i;
        while (i < raw.length && depth > 0) {
          if (raw[i] === "{") depth++;
          else if (raw[i] === "}") {
            depth--;
            if (depth === 0) {
              exprEnd = i;
              i++;
              break;
            }
          }
          i++;
        }
        const exprSrc = raw.slice(exprStart, exprEnd).trim();
        if (depth !== 0 || !exprSrc) {
          throw makeError("syntax_error", `invalid f-string interpolation at line ${line}`);
        }
        if (++budget.fstringInterps > MAX_FSTRING_INTERPS) {
          throw makeError("token_limit", `source exceeds maximum f-string interpolation limit (${MAX_FSTRING_INTERPS})`);
        }
        const subProg = parsePython(exprSrc, outerDepth + 1, budget);
        if (subProg.body.length !== 1 || subProg.body[0].type !== "ExprStmt") {
          throw makeError("syntax_error", `invalid f-string expression at line ${line}`);
        }
        parts.push(subProg.body[0].expr);
        litStart = i;
      } else if (ch === "}" && raw[i + 1] === "}") {
        if (i > litStart) buf += raw.slice(litStart, i);
        buf += "}";
        i += 2;
        litStart = i;
      } else {
        i++;
      }
    }
    if (i > litStart) buf += raw.slice(litStart, i);
    if (buf) parts.push({ type: "Literal", value: buf, line });
    return { type: "FString", parts, line };
  }

  function parsePrimary(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const t = peek();
    if (t.type === "NUMBER") {
      consume();
      return { type: "Literal", value: t.value, line: t.line };
    }
    if (t.type === "STRING") {
      consume();
      return { type: "Literal", value: t.value, line: t.line };
    }
    if (t.type === "FSTRING") {
      consume();
      return parseFStringParts(t.value, t.line, depth + 1);
    }
    if (t.type === "KW" && t.value === "True") {
      consume();
      return { type: "Literal", value: true, line: t.line };
    }
    if (t.type === "KW" && t.value === "False") {
      consume();
      return { type: "Literal", value: false, line: t.line };
    }
    if (t.type === "KW" && t.value === "None") {
      consume();
      return { type: "Literal", value: null, line: t.line };
    }
    if (t.type === "ID") {
      consume();
      return { type: "Ident", name: t.value, line: t.line };
    }
    if (t.type === "PUNCT" && t.value === "(") {
      consume();
      if (match("PUNCT", ")")) return { type: "Tuple", items: [], line: t.line };
      const inner = parseTupleOrExpr(depth + 1);
      expect("PUNCT", ")");
      return inner;
    }
    if (t.type === "PUNCT" && t.value === "[") {
      consume();
      const items = [];
      while (!(peek().type === "PUNCT" && peek().value === "]")) {
        items.push(parseExpr(depth + 1));
        if (!match("PUNCT", ",")) break;
      }
      expect("PUNCT", "]");
      return { type: "List", items, line: t.line };
    }
    if (t.type === "PUNCT" && t.value === "{") {
      consume();
      const entries = [];
      while (!(peek().type === "PUNCT" && peek().value === "}")) {
        const key = parseExpr(depth + 1);
        expect("PUNCT", ":");
        const value = parseExpr(depth + 1);
        entries.push({ key, value });
        if (!match("PUNCT", ",")) break;
      }
      expect("PUNCT", "}");
      return { type: "Dict", entries, line: t.line };
    }
    throw makeError("syntax_error", `unexpected token '${t.value}' (${t.type}) at line ${t.line}`);
  }

  const body = [];
  while (peek().type !== "EOF") {
    skipNewlines();
    if (peek().type === "EOF") break;
    body.push(...parseStatement(baseDepth));
  }
  return { type: "Program", body };
}

// ---------- Fail-Closed Static Security Validator ----------

function validateAstSecurity(node) {
  if (!node || typeof node !== "object") return;
  if (Array.isArray(node)) {
    for (const item of node) validateAstSecurity(item);
    return;
  }
  switch (node.type) {
    case "Import":
      for (const e of node.entries) {
        const root = e.mod.split(".")[0];
        if (!ALLOWED_IMPORTS.has(root) || e.mod !== root) {
          throw makeError("forbidden_import", `import '${e.mod}' is forbidden in Pyxel sandbox`);
        }
      }
      break;
    case "ImportFrom": {
      if (node.level > 0) {
        throw makeError("forbidden_import", "relative imports are forbidden in Pyxel sandbox");
      }
      const root = node.mod.split(".")[0];
      if (!ALLOWED_IMPORTS.has(root) || node.mod !== root) {
        throw makeError("forbidden_import", `from '${node.mod}' import is forbidden in Pyxel sandbox`);
      }
      for (const n of node.names) {
        if (n.name.startsWith("__") || FORBIDDEN_BUILTINS.has(n.name)) {
          throw makeError("forbidden_import", `import symbol '${n.name}' is forbidden`);
        }
      }
      break;
    }
    case "Member":
      if (node.attr.startsWith("__") || node.attr === "constructor" || node.attr === "prototype") {
        throw makeError("forbidden_attribute", `attribute '${node.attr}' is forbidden in Pyxel sandbox`);
      }
      break;
    case "Ident":
      if (FORBIDDEN_BUILTINS.has(node.name)) {
        throw makeError("forbidden_builtin", `builtin '${node.name}' is forbidden in Pyxel sandbox`);
      }
      if (node.name.startsWith("__")) {
        throw makeError("forbidden_attribute", `dunder identifier '${node.name}' is forbidden in Pyxel sandbox`);
      }
      break;
    case "Def":
      if (node.name.startsWith("__") && node.name !== "__init__") {
        throw makeError("forbidden_attribute", `dunder definition '${node.name}' is forbidden`);
      }
      break;
    case "Class":
      if (node.name.startsWith("__")) {
        throw makeError("forbidden_attribute", `dunder class name '${node.name}' is forbidden`);
      }
      break;
    default:
      break;
  }
  for (const key of Object.keys(node)) {
    if (key === "type" || key === "line") continue;
    const val = node[key];
    if (val && typeof val === "object") {
      validateAstSecurity(val);
    }
  }
}

// ---------- Host VM State & Helpers ----------

function base64FromBytes(bytes) {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

function bytesFromBase64(b64) {
  if (typeof b64 !== "string") throw new Error("base64 must be a string");
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const BREAK_SIG = { sig: "break" };
const CONTINUE_SIG = { sig: "continue" };

function pyTruthy(v) {
  if (v === null || v === undefined || v === false || v === 0 || v === "") return false;
  if (typeof v === "object") {
    if (v.kind === "list" || v.kind === "tuple") return v.items.length > 0;
    if (v.kind === "dict") return v.map.size > 0;
  }
  return true;
}

function pyEqual(a, b, onStep = null, state = null, depth = 0) {
  if (state !== null && onStep) onStep();
  if (typeof a === "number" && typeof b === "number") return a === b;
  if (typeof a === "string" && typeof b === "string") {
    const minLen = Math.min(a.length, b.length);
    if (onStep && minLen > 32) onStep(Math.ceil(minLen / 64));
    return a === b;
  }
  if (a === b) return true;
  if (typeof a === "boolean" && typeof b === "number") return (a ? 1 : 0) === b;
  if (typeof a === "number" && typeof b === "boolean") return a === (b ? 1 : 0);
  if (a && b && typeof a === "object" && typeof b === "object") {
    if (a.kind === b.kind && (a.kind === "list" || a.kind === "tuple")) {
      if (a.items.length !== b.items.length) return false;
      if (depth > MAX_CALL_DEPTH) return false;
      const st = state || { active: new Map(), memo: new Map(), usedCycle: false };
      let memoA = st.memo.get(a);
      if (memoA && memoA.has(b)) return true;
      let activeA = st.active.get(a);
      if (activeA && activeA.has(b)) {
        st.usedCycle = true;
        return true;
      }
      if (!activeA) {
        activeA = new Set();
        st.active.set(a, activeA);
      }
      activeA.add(b);
      const prevCycle = st.usedCycle;
      st.usedCycle = false;
      try {
        for (let i = 0; i < a.items.length; i++) {
          if (!pyEqual(a.items[i], b.items[i], onStep, st, depth + 1)) {
            st.usedCycle = prevCycle || st.usedCycle;
            return false;
          }
        }
        if (!st.usedCycle) {
          memoA = st.memo.get(a);
          if (!memoA) {
            memoA = new Set();
            st.memo.set(a, memoA);
          }
          memoA.add(b);
        }
        st.usedCycle = prevCycle || st.usedCycle;
        return true;
      } finally {
        activeA.delete(b);
        if (activeA.size === 0) st.active.delete(a);
      }
    }
  }
  return false;
}

function pyStr(v, seen = null, depth = 0, onStep = null) {
  if (v === null || v === undefined) return "None";
  if (v === true) return "True";
  if (v === false) return "False";
  if (typeof v === "number") return String(v);
  if (typeof v === "string") return v;
  if (depth > MAX_CALL_DEPTH) return "...";
  if (v.kind === "list") {
    const active = seen || new Set();
    if (active.has(v)) return "[...]";
    active.add(v);
    try {
      let out = "[";
      for (let i = 0; i < v.items.length; i++) {
        if (onStep) onStep(1);
        if (i > 0) out += ", ";
        const part = pyStr(v.items[i], active, depth + 1, onStep);
        if (onStep && part.length > 16) onStep(Math.ceil(part.length / 16));
        out += part;
        if (out.length > MAX_STRING_LEN) return out.slice(0, MAX_STRING_LEN - 4) + "...]";
      }
      return out + "]";
    } finally {
      active.delete(v);
    }
  }
  if (v.kind === "tuple") {
    const active = seen || new Set();
    if (active.has(v)) return "(...)";
    active.add(v);
    try {
      let out = "(";
      for (let i = 0; i < v.items.length; i++) {
        if (onStep) onStep(1);
        if (i > 0) out += ", ";
        const part = pyStr(v.items[i], active, depth + 1, onStep);
        if (onStep && part.length > 16) onStep(Math.ceil(part.length / 16));
        out += part;
        if (out.length > MAX_STRING_LEN) return out.slice(0, MAX_STRING_LEN - 4) + "...)";
      }
      return out + ")";
    } finally {
      active.delete(v);
    }
  }
  if (v.kind === "dict") {
    const active = seen || new Set();
    if (active.has(v)) return "{...}";
    active.add(v);
    try {
      let out = "{";
      let first = true;
      for (const [k, val] of v.map.entries()) {
        if (onStep) onStep(1);
        if (!first) out += ", ";
        first = false;
        const ks = pyStr(k, active, depth + 1, onStep);
        const vs = pyStr(val, active, depth + 1, onStep);
        if (onStep && ks.length + vs.length > 16) onStep(Math.ceil((ks.length + vs.length) / 16));
        out += `${ks}: ${vs}`;
        if (out.length > MAX_STRING_LEN) return out.slice(0, MAX_STRING_LEN - 4) + "...}";
      }
      return out + "}";
    } finally {
      active.delete(v);
    }
  }
  return `<${v.kind || "obj"}>`;
}

function createPyxelVm(parsed, maxFuel) {
  let screenW = DEFAULT_WIDTH;
  let screenH = DEFAULT_HEIGHT;
  let fb = new Uint8Array(screenW * screenH);
  const storage = new Uint8Array(STORAGE_BYTES);
  const keysDown = new Set();
  const prevKeysDown = new Set();
  const audioEvents = [];
  let frameCount = 0;
  let fuelUsed = 0;
  let fuelBudget = maxFuel;
  let callDepth = 0;
  let totalAlloc = 0;
  let halted = false;
  let dirty = true;
  let updateFn = null;
  let drawFn = null;
  let lastError = null;
  let rngState = 0x9e3779b9;

  const globals = new Map();
  const funcsByName = new Map();
  const classesByName = new Map();
  const astDefMap = new Map();
  const astClassMap = new Map();

  function spendFuel(n = 1) {
    if (!Number.isFinite(n) || n < 0 || fuelUsed + n > fuelBudget) {
      throw makeError("fuel_exhausted", `exceeded fuel budget (${fuelBudget})`);
    }
    fuelUsed += n;
  }

  function chargeAlloc(n = 1) {
    totalAlloc += n;
    if (totalAlloc > MAX_TOTAL_ALLOC) {
      throw makeError("alloc_limit", `exceeded allocation cap (${MAX_TOTAL_ALLOC})`);
    }
  }

  function countLiveAlloc(rootMap = globals, extraRoots = [updateFn, drawFn]) {
    const seen = new Set();
    const stack = [];
    for (const v of rootMap.values()) {
      if (v && typeof v === "object") stack.push(v);
    }
    if (extraRoots) {
      for (const v of extraRoots) {
        if (v && typeof v === "object") stack.push(v);
      }
    }
    let total = 0;
    while (stack.length > 0) {
      const obj = stack.pop();
      if (seen.has(obj)) continue;
      seen.add(obj);
      if (obj.kind === "list" || obj.kind === "tuple") {
        total += obj.items.length;
        for (const it of obj.items) if (it && typeof it === "object") stack.push(it);
      } else if (obj.kind === "dict") {
        total += obj.map.size;
        for (const [k, v] of obj.map.entries()) {
          if (k && typeof k === "object") stack.push(k);
          if (v && typeof v === "object") stack.push(v);
        }
      } else if (obj.kind === "instance") {
        total += 1 + obj.fields.size;
        for (const v of obj.fields.values()) if (v && typeof v === "object") stack.push(v);
      } else if (obj.kind === "bound") {
        if (obj.self && typeof obj.self === "object") stack.push(obj.self);
      }
    }
    return total;
  }

  function toNum(v) {
    if (typeof v === "number") return v;
    if (typeof v === "string") {
      spendFuel(Math.max(1, Math.ceil(v.length / 4)));
      return Number(v);
    }
    if (typeof v === "boolean") return v ? 1 : 0;
    if (v === null || v === undefined) return Number(v);
    return Number.NaN;
  }

  function toCoord(v) {
    if (v === null || v === undefined) return Number.NaN;
    return toNum(v);
  }

  function meterStrCmp(l, r) {
    const minLen = Math.min(l.length, r.length);
    if (minLen > 32) spendFuel(Math.ceil(minLen / 64));
  }

  function meterKey(k) {
    if (typeof k === "string" && k.length > 32) {
      spendFuel(Math.ceil(k.length / 64));
    }
  }

  function clampCol(col) {
    const n = toNum(col);
    return Number.isFinite(n) ? (((Math.trunc(n) % 16) + 16) % 16) : 0;
  }

  function setPixelIndex(x, y, c) {
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    const ix = Math.trunc(x);
    const iy = Math.trunc(y);
    if (ix < 0 || ix >= screenW || iy < 0 || iy >= screenH) return;
    fb[iy * screenW + ix] = c;
    dirty = true;
  }

  function setPixel(x, y, col) {
    const nx = toNum(x);
    const ny = toNum(y);
    const c = clampCol(col);
    setPixelIndex(nx, ny, c);
  }

  function getPixel(x, y) {
    const nx = toNum(x);
    const ny = toNum(y);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) return 0;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    if (ix < 0 || ix >= screenW || iy < 0 || iy >= screenH) return 0;
    return fb[iy * screenW + ix];
  }

  function drawLineColor(x1, y1, x2, y2, c) {
    if (!Number.isFinite(x1) || !Number.isFinite(y1) || !Number.isFinite(x2) || !Number.isFinite(y2)) return;
    let ax = Math.trunc(x1);
    let ay = Math.trunc(y1);
    const bx = Math.trunc(x2);
    const by = Math.trunc(y2);
    spendFuel(Math.max(1, Math.ceil(Math.min(4096, Math.max(Math.abs(bx - ax), Math.abs(by - ay)) + 1) / 4)));
    const dx = Math.abs(bx - ax);
    const dy = -Math.abs(by - ay);
    if (!Number.isFinite(dx + dy)) return;
    const sx = ax < bx ? 1 : -1;
    const sy = ay < by ? 1 : -1;
    let err = dx + dy;
    let guard = 0;
    while (guard++ < 4096) {
      setPixelIndex(ax, ay, c);
      if (ax === bx && ay === by) break;
      const e2 = 2 * err;
      if (e2 >= dy) { err += dy; ax += sx; }
      if (e2 <= dx) { err += dx; ay += sy; }
    }
  }

  function drawLine(x1, y1, x2, y2, col) {
    const nx1 = toCoord(x1);
    const ny1 = toCoord(y1);
    const nx2 = toCoord(x2);
    const ny2 = toCoord(y2);
    const c = clampCol(col);
    if (!Number.isFinite(nx1) || !Number.isFinite(ny1) || !Number.isFinite(nx2) || !Number.isFinite(ny2)) return;
    drawLineColor(nx1, ny1, nx2, ny2, c);
  }

  function drawRect(x, y, w, h, col) {
    const nx = toCoord(x);
    const ny = toCoord(y);
    const nw = toCoord(w);
    const nh = toCoord(h);
    const c = clampCol(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny) || !Number.isFinite(nw) || !Number.isFinite(nh)) return;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    const iw = Math.trunc(nw);
    const ih = Math.trunc(nh);
    if (iw <= 0 || ih <= 0) return;
    const x0 = Math.max(0, ix);
    const y0 = Math.max(0, iy);
    const x1 = Math.min(screenW, ix + iw);
    const y1 = Math.min(screenH, iy + ih);
    const cw = x1 - x0;
    const ch = y1 - y0;
    if (!(cw > 0 && ch > 0)) return;
    spendFuel(Math.max(1, Math.ceil((cw * ch) / 8)));
    for (let py = y0; py < y1; py++) {
      const row = py * screenW;
      for (let px = x0; px < x1; px++) fb[row + px] = c;
    }
    dirty = true;
  }

  function drawRectB(x, y, w, h, col) {
    const nx = toCoord(x);
    const ny = toCoord(y);
    const nw = toCoord(w);
    const nh = toCoord(h);
    const c = clampCol(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny) || !Number.isFinite(nw) || !Number.isFinite(nh)) return;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    const iw = Math.trunc(nw);
    const ih = Math.trunc(nh);
    if (iw <= 0 || ih <= 0) return;
    drawLineColor(ix, iy, ix + iw - 1, iy, c);
    drawLineColor(ix, iy + ih - 1, ix + iw - 1, iy + ih - 1, c);
    drawLineColor(ix, iy, ix, iy + ih - 1, c);
    drawLineColor(ix + iw - 1, iy, ix + iw - 1, iy + ih - 1, c);
  }

  function drawCirc(cx, cy, r, col) {
    const ncx = toCoord(cx);
    const ncy = toCoord(cy);
    const nr = toCoord(r);
    const c = clampCol(col);
    if (!Number.isFinite(ncx) || !Number.isFinite(ncy) || !Number.isFinite(nr)) return;
    const ix = Math.trunc(ncx);
    const iy = Math.trunc(ncy);
    const ir = Math.trunc(nr);
    if (ir < 0) return;
    if (ix + ir < 0 || ix - ir >= screenW || iy + ir < 0 || iy - ir >= screenH) return;
    const rr = Math.min(ir, MAX_DIM * 2);
    const r2 = rr * rr;
    const y0 = Math.max(0, iy - rr);
    const y1 = Math.min(screenH - 1, iy + rr);
    const x0 = Math.max(0, ix - rr);
    const x1 = Math.min(screenW - 1, ix + rr);
    if (x0 > x1 || y0 > y1) return;
    const rowFuel = Math.max(1, Math.ceil((x1 - x0 + 1) / 8));
    let wrote = false;
    for (let py = y0; py <= y1; py++) {
      spendFuel(rowFuel);
      const dy = py - iy;
      const dy2 = dy * dy;
      const row = py * screenW;
      for (let px = x0; px <= x1; px++) {
        const dx = px - ix;
        if (dx * dx + dy2 <= r2) {
          fb[row + px] = c;
          wrote = true;
        }
      }
    }
    if (wrote) dirty = true;
  }

  function drawCircB(cx, cy, r, col) {
    const ncx = toCoord(cx);
    const ncy = toCoord(cy);
    const nr = toCoord(r);
    const c = clampCol(col);
    if (!Number.isFinite(ncx) || !Number.isFinite(ncy) || !Number.isFinite(nr)) return;
    const ix = Math.trunc(ncx);
    const iy = Math.trunc(ncy);
    const ir = Math.trunc(nr);
    if (ir < 0) return;
    if (ix + ir < 0 || ix - ir >= screenW || iy + ir < 0 || iy - ir >= screenH) return;
    if (ir > MAX_DIM * 2) {
      spendFuel(1);
      return;
    }
    let x = ir;
    let y = 0;
    let err = 1 - x;
    let iter = 0;
    const maxIter = ir + 2;
    while (x >= y && iter++ < maxIter) {
      spendFuel(1);
      setPixelIndex(ix + x, iy + y, c);
      setPixelIndex(ix + y, iy + x, c);
      setPixelIndex(ix - y, iy + x, c);
      setPixelIndex(ix - x, iy + y, c);
      setPixelIndex(ix - x, iy - y, c);
      setPixelIndex(ix - y, iy - x, c);
      setPixelIndex(ix + y, iy - x, c);
      setPixelIndex(ix + x, iy - y, c);
      y++;
      if (err < 0) err += 2 * y + 1;
      else {
        x--;
        err += 2 * (y - x + 1);
      }
    }
  }

  function drawText(x, y, s, col) {
    const nx = toCoord(x);
    const ny = toCoord(y);
    const c = clampCol(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) return;
    const str = pyStr(s, null, 0, spendFuel);
    spendFuel(Math.max(1, Math.ceil(str.length * 2)));
    let cx = Math.trunc(nx);
    let cy = Math.trunc(ny);
    const startX = cx;
    for (let k = 0; k < str.length; k++) {
      const ch = str[k];
      if (ch === "\n") {
        cx = startX;
        cy += 6;
        continue;
      }
      let code = ch.charCodeAt(0);
      if (code >= 0x61 && code <= 0x7a) code -= 0x20;
      const glyph = FONT_4X6[code] || FONT_4X6[0x20];
      for (let ry = 0; ry < 6; ry++) {
        const row = glyph[ry];
        for (let rx = 0; rx < 3; rx++) {
          if (row & (4 >> rx)) setPixelIndex(cx + rx, cy + ry, c);
        }
      }
      cx += 4;
    }
  }

  function nextRng() {
    let x = rngState | 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    rngState = x >>> 0;
    return rngState;
  }

  // Build sandboxed pyxel module (Map-backed).
  const pyxelMethods = new Map([
    ["init", (args) => {
      const w = Math.trunc(toNum(args[0]));
      const h = Math.trunc(toNum(args[1]));
      if (!Number.isFinite(w) || !Number.isFinite(h) || w < 1 || w > MAX_DIM || h < 1 || h > MAX_DIM) {
        throw makeError("invalid_screen_size", `pyxel.init(${w}, ${h}) outside 1..${MAX_DIM}`);
      }
      spendFuel(Math.max(1, Math.ceil((w * h) / 64)));
      screenW = w;
      screenH = h;
      fb = new Uint8Array(screenW * screenH);
      dirty = true;
      return null;
    }],
    ["cls", (args) => {
      spendFuel(Math.max(1, Math.ceil(fb.length / 128)));
      const col = args.length > 0 ? clampCol(args[0]) : 0;
      fb.fill(col);
      dirty = true;
      return null;
    }],
    ["pset", (args) => { setPixel(args[0], args[1], args[2]); return null; }],
    ["pget", (args) => getPixel(args[0], args[1])],
    ["line", (args) => { drawLine(args[0], args[1], args[2], args[3], args[4]); return null; }],
    ["rect", (args) => { drawRect(args[0], args[1], args[2], args[3], args[4]); return null; }],
    ["rectb", (args) => { drawRectB(args[0], args[1], args[2], args[3], args[4]); return null; }],
    ["circ", (args) => { drawCirc(args[0], args[1], args[2], args[3]); return null; }],
    ["circb", (args) => { drawCircB(args[0], args[1], args[2], args[3]); return null; }],
    ["text", (args) => { drawText(args[0], args[1], args[2], args[3]); return null; }],
    ["btn", (args) => keysDown.has(Math.trunc(toNum(args[0])))],
    ["btnp", (args) => {
      const k = Math.trunc(toNum(args[0]));
      return keysDown.has(k) && !prevKeysDown.has(k);
    }],
    ["btnr", (args) => {
      const k = Math.trunc(toNum(args[0]));
      return !keysDown.has(k) && prevKeysDown.has(k);
    }],
    ["run", (args) => {
      updateFn = args[0] || null;
      drawFn = args[1] || null;
      return null;
    }],
    ["flip", () => null],
    ["show", () => { halted = true; return null; }],
    ["quit", () => { halted = true; return null; }],
    ["play", (args) => {
      if (audioEvents.length < MAX_AUDIO_EVENTS) {
        const ch = toNum(args[0] ?? 0);
        const snd = toNum(args[1] ?? 0);
        audioEvents.push({
          kind: "play",
          channel: Number.isFinite(ch) ? Math.trunc(ch) : 0,
          sound: Number.isFinite(snd) ? Math.trunc(snd) : 0,
          frame: frameCount,
          muted: true,
        });
      }
      return null;
    }],
    ["rndi", (args) => {
      const a = Math.trunc(toNum(args[0]));
      const b = Math.trunc(toNum(args[1]));
      if (!Number.isFinite(a) || !Number.isFinite(b)) throw makeError("value_error", "rndi() non-finite bound");
      if (b < a) return a;
      return a + (nextRng() % (b - a + 1));
    }],
    ["save_data", (args) => {
      const idx = Math.trunc(toNum(args[0]));
      if (Number.isInteger(idx) && idx >= 0 && idx < STORAGE_BYTES) {
        storage[idx] = Math.trunc(toNum(args[1])) & 0xff;
      }
      return null;
    }],
    ["load_data", (args) => {
      const idx = Math.trunc(toNum(args[0]));
      return Number.isInteger(idx) && idx >= 0 && idx < STORAGE_BYTES ? storage[idx] : 0;
    }],
  ]);

  function requireFinite(v, code = "overflow", msg = "non-finite numeric result") {
    if (!Number.isFinite(v)) throw makeError(code, msg);
    return v;
  }

  const mathMembers = new Map([
    ["pi", Math.PI],
    ["e", Math.E],
    ["sin", { kind: "native", fn: (a) => requireFinite(Math.sin(toNum(a[0])), "value_error") }],
    ["cos", { kind: "native", fn: (a) => requireFinite(Math.cos(toNum(a[0])), "value_error") }],
    ["tan", { kind: "native", fn: (a) => requireFinite(Math.tan(toNum(a[0])), "value_error") }],
    ["sqrt", { kind: "native", fn: (a) => {
      const v = toNum(a[0]);
      if (!Number.isFinite(v) || v < 0) throw makeError("value_error", "math domain error");
      return Math.sqrt(v);
    } }],
    ["floor", { kind: "native", fn: (a) => requireFinite(Math.floor(toNum(a[0])), "value_error") }],
    ["ceil", { kind: "native", fn: (a) => requireFinite(Math.ceil(toNum(a[0])), "value_error") }],
    ["fabs", { kind: "native", fn: (a) => requireFinite(Math.abs(toNum(a[0])), "value_error") }],
    ["atan2", { kind: "native", fn: (a) => requireFinite(Math.atan2(toNum(a[0]), toNum(a[1])), "value_error") }],
    ["hypot", { kind: "native", fn: (a) => requireFinite(Math.hypot(toNum(a[0]), toNum(a[1])), "value_error") }],
  ]);

  const pyxelModule = { kind: "module", name: "pyxel" };
  const mathModule = { kind: "module", name: "math" };

  const builtins = new Map([
    ["abs", (a) => requireFinite(Math.abs(toNum(a[0])), "value_error")],
    ["min", (a) => {
      const vals = a.length === 1 && a[0] && (a[0].kind === "list" || a[0].kind === "tuple") ? a[0].items : a;
      if (vals.length === 0) throw makeError("value_error", "min() empty");
      spendFuel(Math.max(1, Math.ceil(vals.length / 8)));
      let best = requireFinite(toNum(vals[0]), "value_error");
      for (let i = 1; i < vals.length; i++) {
        const v = requireFinite(toNum(vals[i]), "value_error");
        if (v < best) best = v;
      }
      return best;
    }],
    ["max", (a) => {
      const vals = a.length === 1 && a[0] && (a[0].kind === "list" || a[0].kind === "tuple") ? a[0].items : a;
      if (vals.length === 0) throw makeError("value_error", "max() empty");
      spendFuel(Math.max(1, Math.ceil(vals.length / 8)));
      let best = requireFinite(toNum(vals[0]), "value_error");
      for (let i = 1; i < vals.length; i++) {
        const v = requireFinite(toNum(vals[i]), "value_error");
        if (v > best) best = v;
      }
      return best;
    }],
    ["int", (a) => {
      if (a.length === 0) return 0;
      let v;
      if (a.length >= 2 && a[1] !== undefined) {
        if (typeof a[0] !== "string") {
          throw makeError("type_error", "int() can't convert non-string with explicit base");
        }
        if (typeof a[1] !== "number" && typeof a[1] !== "boolean") {
          throw makeError("type_error", "int() base must be an integer");
        }
        spendFuel(Math.max(1, Math.ceil(a[0].length / 4)));
        const rawRadix = toNum(a[1]);
        if (!Number.isInteger(rawRadix) || (rawRadix !== 0 && (rawRadix < 2 || rawRadix > 36))) {
          throw makeError("value_error", "int() base must be >= 2 and <= 36, or 0");
        }
        let s = a[0].trim();
        let sign = 1;
        if (s.startsWith("+")) s = s.slice(1);
        else if (s.startsWith("-")) { sign = -1; s = s.slice(1); }
        let radix = rawRadix;
        if (radix === 0) {
          if (s.startsWith("0x") || s.startsWith("0X")) { radix = 16; s = s.slice(2); }
          else if (s.startsWith("0b") || s.startsWith("0B")) { radix = 2; s = s.slice(2); }
          else if (s.startsWith("0o") || s.startsWith("0O")) { radix = 8; s = s.slice(2); }
          else {
            radix = 10;
            if (s.length > 1 && s[0] === "0" && !/^0+$/.test(s)) {
              throw makeError("value_error", "invalid int conversion");
            }
          }
        } else if (radix === 16 && (s.startsWith("0x") || s.startsWith("0X"))) {
          s = s.slice(2);
        } else if (radix === 2 && (s.startsWith("0b") || s.startsWith("0B"))) {
          s = s.slice(2);
        } else if (radix === 8 && (s.startsWith("0o") || s.startsWith("0O"))) {
          s = s.slice(2);
        }
        if (!s.length) throw makeError("value_error", "invalid int conversion");
        for (let i = 0; i < s.length; i++) {
          const ch = s.charCodeAt(i);
          let digit = -1;
          if (ch >= 48 && ch <= 57) digit = ch - 48;
          else if (ch >= 65 && ch <= 90) digit = ch - 55;
          else if (ch >= 97 && ch <= 122) digit = ch - 87;
          if (digit < 0 || digit >= radix) {
            throw makeError("value_error", "invalid int conversion");
          }
        }
        v = parseInt(s, radix) * sign;
      } else if (typeof a[0] === "string") {
        spendFuel(Math.max(1, Math.ceil(a[0].length / 4)));
        v = parseInt(a[0], 10);
      } else {
        v = Math.trunc(toNum(a[0]));
      }
      if (!Number.isFinite(v)) throw makeError("value_error", "invalid int conversion");
      return v === 0 ? 0 : v;
    }],
    ["float", (a) => {
      if (a.length === 0) return 0;
      const v = toNum(a[0]);
      if (!Number.isFinite(v)) throw makeError("value_error", "invalid float conversion");
      return v;
    }],
    ["str", (a) => (a.length === 0 ? "" : pyStr(a[0], null, 0, spendFuel))],
    ["bool", (a) => (a.length === 0 ? false : pyTruthy(a[0]))],
    ["len", (a) => {
      const v = a[0];
      if (typeof v === "string") return v.length;
      if (v && (v.kind === "list" || v.kind === "tuple")) return v.items.length;
      if (v && v.kind === "dict") return v.map.size;
      throw makeError("type_error", "object has no len()");
    }],
    ["range", (a) => {
      let start = 0;
      let stop = 0;
      let step = 1;
      if (a.length === 1) stop = Math.trunc(requireFinite(toNum(a[0]), "value_error"));
      else if (a.length === 2) {
        start = Math.trunc(requireFinite(toNum(a[0]), "value_error"));
        stop = Math.trunc(requireFinite(toNum(a[1]), "value_error"));
      } else if (a.length >= 3) {
        start = Math.trunc(requireFinite(toNum(a[0]), "value_error"));
        stop = Math.trunc(requireFinite(toNum(a[1]), "value_error"));
        step = Math.trunc(requireFinite(toNum(a[2]), "value_error"));
      }
      if (!Number.isSafeInteger(start) || !Number.isSafeInteger(stop) || !Number.isSafeInteger(step)) {
        throw makeError("value_error", "range() bounds exceed safe integer precision");
      }
      if (step === 0) throw makeError("value_error", "range() step cannot be zero");
      const bStart = BigInt(start);
      const bStop = BigInt(stop);
      const bStep = BigInt(step);
      let bCount = 0n;
      if (bStep > 0n) {
        if (bStop > bStart) bCount = (bStop - bStart + bStep - 1n) / bStep;
      } else if (bStart > bStop) {
        bCount = (bStart - bStop + (-bStep) - 1n) / (-bStep);
      }
      if (bCount > BigInt(MAX_CONTAINER_LEN)) {
        throw makeError("memory_limit", "range() exceeds container cap");
      }
      const count = Number(bCount);
      spendFuel(Math.max(1, Math.ceil(count / 8)));
      chargeAlloc(count);
      const items = new Array(count);
      for (let idx = 0; idx < count; idx++) {
        const v = Number(bStart + BigInt(idx) * bStep);
        if (!Number.isSafeInteger(v)) {
          throw makeError("value_error", "range() value exceeds safe integer precision");
        }
        items[idx] = v;
      }
      return { kind: "list", items };
    }],
    ["round", (a) => requireFinite(Math.round(toNum(a[0])), "value_error")],
    ["chr", (a) => String.fromCodePoint(Math.trunc(requireFinite(toNum(a[0]), "value_error")) & 0x7f)],
    ["ord", (a) => {
      if (typeof a[0] !== "string" || a[0].length !== 1) throw makeError("type_error", "ord() expects 1-char string");
      return a[0].charCodeAt(0);
    }],
    ["print", () => null],
  ]);

  function getPyxelMember(attr) {
    if (attr === "width") return screenW;
    if (attr === "height") return screenH;
    if (attr === "frame_count") return frameCount;
    if (Object.prototype.hasOwnProperty.call(PYXEL_KEYS, attr)) return PYXEL_KEYS[attr];
    if (pyxelMethods.has(attr)) return { kind: "native", fn: pyxelMethods.get(attr) };
    throw makeError("attribute_error", `pyxel has no attribute '${attr}'`);
  }

  function makeEnv(parent) {
    return { vars: new Map(), globals: new Set(), parent };
  }

  function envGet(env, name) {
    meterKey(name);
    if (env.globals.has(name)) {
      const gv = globals.get(name);
      if (gv !== undefined) return gv;
      throw makeError("name_error", `name '${name}' is not defined`);
    }
    let cur = env;
    while (cur) {
      const lv = cur.vars.get(name);
      if (lv !== undefined) return lv;
      cur = cur.parent;
    }
    const gv = globals.get(name);
    if (gv !== undefined) return gv;
    const bv = builtins.get(name);
    if (bv !== undefined) return { kind: "native", fn: bv };
    throw makeError("name_error", `name '${name}' is not defined`);
  }

  function envSet(env, name, val) {
    meterKey(name);
    if (env.parent === null || env.globals.has(name)) {
      globals.set(name, val);
    } else {
      env.vars.set(name, val);
    }
  }

  function resolveSeqIndex(idx, len) {
    if (typeof idx !== "number" && typeof idx !== "boolean") {
      throw makeError("type_error", "sequence index must be a number");
    }
    const n = toNum(idx);
    if (!Number.isFinite(n)) {
      throw makeError("index_error", "sequence index is not finite");
    }
    let i = Math.trunc(n);
    if (i < 0) i += len;
    if (!Number.isInteger(i) || i < 0 || i >= len) {
      throw makeError("index_error", "sequence index out of range");
    }
    return i;
  }

  function assignTarget(env, target, val) {
    spendFuel(1);
    if (target.type === "Ident") {
      envSet(env, target.name, val);
    } else if (target.type === "Tuple") {
      if (!val || (val.kind !== "tuple" && val.kind !== "list") || val.items.length !== target.items.length) {
        throw makeError("value_error", "unpack length mismatch");
      }
      for (let i = 0; i < target.items.length; i++) {
        assignTarget(env, target.items[i], val.items[i]);
      }
    } else if (target.type === "Member") {
      const obj = evalExpr(env, target.object);
      if (obj && obj.kind === "instance") {
        meterKey(target.attr);
        if (!obj.fields.has(target.attr)) {
          if (obj.fields.size >= MAX_CONTAINER_LEN) throw makeError("alloc_limit", "instance fields exceed cap");
          chargeAlloc(1);
        }
        obj.fields.set(target.attr, val);
      } else {
        throw makeError("attribute_error", "cannot set attribute on value");
      }
    } else if (target.type === "Index") {
      const obj = evalExpr(env, target.object);
      const idx = evalExpr(env, target.index);
      if (obj && obj.kind === "list") {
        const i = resolveSeqIndex(idx, obj.items.length);
        obj.items[i] = val;
      } else if (obj && obj.kind === "dict") {
        meterKey(idx);
        if (!obj.map.has(idx)) {
          if (obj.map.size >= MAX_CONTAINER_LEN) {
            throw makeError("memory_limit", "dict exceeds container cap");
          }
          chargeAlloc(1);
        }
        obj.map.set(idx, val);
      } else {
        throw makeError("type_error", "object does not support item assignment");
      }
    } else {
      throw makeError("syntax_error", "invalid assignment target");
    }
  }

  function applyBinOp(op, l, r) {
    if (op === "+") {
      if (typeof l === "string" && typeof r === "string") {
        if (l.length + r.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
        spendFuel(Math.max(1, Math.ceil((l.length + r.length) / 32)));
        return l + r;
      }
      if (l && r && l.kind === "list" && r.kind === "list") {
        const totalLen = l.items.length + r.items.length;
        if (totalLen > MAX_CONTAINER_LEN) throw makeError("memory_limit", "list too long");
        spendFuel(Math.max(1, Math.ceil(totalLen / 32)));
        chargeAlloc(totalLen);
        return { kind: "list", items: [...l.items, ...r.items] };
      }
      return requireFinite(toNum(l) + toNum(r));
    }
    if (op === "-") return requireFinite(toNum(l) - toNum(r));
    if (op === "*") {
      if (typeof l === "string" && typeof r === "number") {
        if (!Number.isFinite(r)) throw makeError("runtime_error", "string repeat count not finite");
        const rep = Math.max(0, Math.trunc(r));
        if (l.length * rep > MAX_STRING_LEN) throw makeError("memory_limit", "string repeat too long");
        spendFuel(Math.max(1, Math.ceil((l.length * rep) / 32)));
        return l.repeat(rep);
      }
      return requireFinite(toNum(l) * toNum(r));
    }
    if (op === "/") {
      const denom = toNum(r);
      if (denom === 0) throw makeError("division_by_zero", "division by zero");
      return requireFinite(toNum(l) / denom);
    }
    if (op === "//") {
      const denom = toNum(r);
      if (denom === 0) throw makeError("division_by_zero", "integer division by zero");
      return requireFinite(Math.floor(toNum(l) / denom));
    }
    if (op === "%") {
      const denom = toNum(r);
      if (denom === 0) throw makeError("division_by_zero", "modulo by zero");
      return requireFinite(((toNum(l) % denom) + denom) % denom);
    }
    if (op === "**") {
      const res = Math.pow(toNum(l), toNum(r));
      if (!Number.isFinite(res)) throw makeError("overflow", "exponent overflow");
      return res;
    }
    if (op === "&") return (Math.trunc(requireFinite(toNum(l))) & Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "|") return (Math.trunc(requireFinite(toNum(l))) | Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "^") return (Math.trunc(requireFinite(toNum(l))) ^ Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "<<") return (Math.trunc(requireFinite(toNum(l))) << (Math.trunc(requireFinite(toNum(r))) & 31)) | 0;
    if (op === ">>") return (Math.trunc(requireFinite(toNum(l))) >> (Math.trunc(requireFinite(toNum(r))) & 31)) | 0;
    throw makeError("runtime_error", `unknown operator '${op}'`);
  }

  function evalMember(obj, attr) {
    if (obj && obj.kind === "module") {
      if (obj.name === "pyxel") return getPyxelMember(attr);
      if (obj.name === "math") {
        if (mathMembers.has(attr)) return mathMembers.get(attr);
        throw makeError("attribute_error", `math has no attribute '${attr}'`);
      }
    }
    if (obj && obj.kind === "instance") {
      meterKey(attr);
      const fVal = obj.fields.get(attr);
      if (fVal !== undefined) return fVal;
      const cls = classesByName.get(obj.clsName);
      if (cls) {
        const mFn = cls.methods.get(attr);
        if (mFn !== undefined) return { kind: "bound", fn: mFn, self: obj };
      }
      throw makeError("attribute_error", `instance '${obj.clsName}' has no attribute '${attr}'`);
    }
    if (obj && obj.kind === "list") {
      if (attr === "append") return { kind: "native", fn: (a) => {
        if (a.length !== 1) throw makeError("type_error", "list.append() takes exactly one argument");
        if (obj.items.length >= MAX_CONTAINER_LEN) throw makeError("memory_limit", "list exceeds cap");
        chargeAlloc(1);
        obj.items.push(a[0]);
        return null;
      } };
      if (attr === "pop") return { kind: "native", fn: (a) => {
        if (obj.items.length === 0) throw makeError("index_error", "pop from empty list");
        if (a.length === 0) return obj.items.pop();
        const i = resolveSeqIndex(a[0], obj.items.length);
        spendFuel(Math.max(1, Math.ceil((obj.items.length - i) / 8)));
        return obj.items.splice(i, 1)[0];
      } };
      if (attr === "clear") return { kind: "native", fn: () => { obj.items.length = 0; return null; } };
    }
    if (obj && obj.kind === "dict") {
      if (attr === "get") return { kind: "native", fn: (a) => {
        if (a.length < 1 || a.length > 2) throw makeError("type_error", "dict.get() takes 1 or 2 arguments");
        const k = a[0];
        meterKey(k);
        const v = obj.map.get(k);
        return v !== undefined ? v : (a.length >= 2 && a[1] !== undefined ? a[1] : null);
      } };
      if (attr === "keys") return { kind: "native", fn: () => {
        const n = obj.map.size;
        spendFuel(Math.max(1, Math.ceil(n / 8)));
        chargeAlloc(n);
        return { kind: "list", items: [...obj.map.keys()] };
      } };
      if (attr === "values") return { kind: "native", fn: () => {
        const n = obj.map.size;
        spendFuel(Math.max(1, Math.ceil(n / 8)));
        chargeAlloc(n);
        return { kind: "list", items: [...obj.map.values()] };
      } };
      if (attr === "items") return { kind: "native", fn: () => {
        const n = obj.map.size;
        spendFuel(Math.max(1, Math.ceil(n / 8)));
        chargeAlloc(n * 3);
        const out = [];
        for (const [k, v] of obj.map.entries()) out.push({ kind: "tuple", items: [k, v] });
        return { kind: "list", items: out };
      } };
    }
    if (typeof obj === "string") {
      if (attr === "upper") return { kind: "native", fn: () => {
        spendFuel(Math.max(1, Math.ceil(obj.length / 4)));
        const out = obj.toUpperCase();
        if (out.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
        return out;
      } };
      if (attr === "lower") return { kind: "native", fn: () => {
        spendFuel(Math.max(1, Math.ceil(obj.length / 4)));
        const out = obj.toLowerCase();
        if (out.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
        return out;
      } };
      if (attr === "strip") return { kind: "native", fn: () => {
        spendFuel(Math.max(1, Math.ceil(obj.length / 8)));
        return obj.trim();
      } };
    }
    throw makeError("attribute_error", `object has no attribute '${attr}'`);
  }

  function invokeCallable(callee, args, kwargs = []) {
    if (!callee || typeof callee !== "object") {
      throw makeError("type_error", "object is not callable");
    }
    if (callee.kind === "native") {
      return callee.fn(args, kwargs);
    }
    if (callee.kind === "bound") {
      return invokeCallable(callee.fn, [callee.self, ...args], kwargs);
    }
    if (callee.kind === "class") {
      chargeAlloc(1);
      const inst = { kind: "instance", clsName: callee.name, fields: new Map() };
      const initFn = callee.methods.get("__init__");
      if (initFn) invokeCallable(initFn, [inst, ...args], kwargs);
      return inst;
    }
    if (callee.kind === "func") {
      if (++callDepth > MAX_CALL_DEPTH) {
        throw makeError("stack_overflow", `call depth exceeded (${MAX_CALL_DEPTH})`);
      }
      try {
        if (kwargs.length > 0) spendFuel(kwargs.length);
        if (callee.params.length > 0) spendFuel(callee.params.length);
        const fnEnv = makeEnv(null);
        const kwMap = new Map();
        for (const kw of kwargs) {
          meterKey(kw.name);
          kwMap.set(kw.name, kw.value);
        }
        for (let i = 0; i < callee.params.length; i++) {
          const p = callee.params[i];
          meterKey(p.name);
          if (i < args.length) fnEnv.vars.set(p.name, args[i]);
          else {
            const kv = kwMap.get(p.name);
            if (kv !== undefined) fnEnv.vars.set(p.name, kv);
            else if (p.default) fnEnv.vars.set(p.name, evalExpr(makeEnv(null), p.default));
            else throw makeError("type_error", `missing argument '${p.name}' for '${callee.name}'`);
          }
        }
        const res = execBlock(fnEnv, callee.body);
        if (res && res.sig === "return") return res.value;
        return null;
      } finally {
        callDepth--;
      }
    }
    throw makeError("type_error", "object is not callable");
  }

  function evalExpr(env, node) {
    spendFuel(1);
    switch (node.type) {
      case "Literal": return node.value;
      case "Ident": return envGet(env, node.name);
      case "FString": {
        let out = "";
        for (const part of node.parts) {
          const piece = pyStr(evalExpr(env, part), null, 0, spendFuel);
          if (piece.length > 32) spendFuel(Math.ceil(piece.length / 32));
          out += piece;
          if (out.length > MAX_STRING_LEN) throw makeError("memory_limit", "f-string too long");
        }
        return out;
      }
      case "List": {
        if (node.items.length > MAX_CONTAINER_LEN) throw makeError("memory_limit", "list too long");
        chargeAlloc(node.items.length);
        return { kind: "list", items: node.items.map((x) => evalExpr(env, x)) };
      }
      case "Tuple": {
        if (node.items.length > MAX_CONTAINER_LEN) throw makeError("memory_limit", "tuple too long");
        chargeAlloc(node.items.length);
        return { kind: "tuple", items: node.items.map((x) => evalExpr(env, x)) };
      }
      case "Dict": {
        if (node.entries.length > MAX_CONTAINER_LEN) throw makeError("memory_limit", "dict too large");
        chargeAlloc(node.entries.length);
        const map = new Map();
        for (const e of node.entries) {
          const k = evalExpr(env, e.key);
          meterKey(k);
          map.set(k, evalExpr(env, e.value));
        }
        return { kind: "dict", map };
      }
      case "Unary": {
        const v = evalExpr(env, node.arg);
        if (node.op === "not") return !pyTruthy(v);
        if (node.op === "-") return requireFinite(-toNum(v), "type_error");
        if (node.op === "+") return requireFinite(+toNum(v), "type_error");
        if (node.op === "~") return ~Math.trunc(requireFinite(toNum(v), "type_error"));
        throw makeError("runtime_error", `unknown unary op '${node.op}'`);
      }
      case "BinOp":
        return applyBinOp(node.op, evalExpr(env, node.left), evalExpr(env, node.right));
      case "BoolOp": {
        const l = evalExpr(env, node.left);
        if (node.op === "and") return pyTruthy(l) ? evalExpr(env, node.right) : l;
        return pyTruthy(l) ? l : evalExpr(env, node.right);
      }
      case "Compare": {
        let cur = evalExpr(env, node.left);
        for (let i = 0; i < node.ops.length; i++) {
          const op = node.ops[i];
          const nxt = evalExpr(env, node.comps[i]);
          let ok = false;
          if (op === "==") ok = pyEqual(cur, nxt, spendFuel);
          else if (op === "!=") ok = !pyEqual(cur, nxt, spendFuel);
          else if (op === "<" || op === "<=" || op === ">" || op === ">=") {
            const curNum = typeof cur === "number" || typeof cur === "boolean";
            const nxtNum = typeof nxt === "number" || typeof nxt === "boolean";
            if (curNum && nxtNum) {
              const a = toNum(cur);
              const b = toNum(nxt);
              if (op === "<") ok = a < b;
              else if (op === "<=") ok = a <= b;
              else if (op === ">") ok = a > b;
              else ok = a >= b;
            } else if (typeof cur === "string" && typeof nxt === "string") {
              meterStrCmp(cur, nxt);
              if (op === "<") ok = cur < nxt;
              else if (op === "<=") ok = cur <= nxt;
              else if (op === ">") ok = cur > nxt;
              else ok = cur >= nxt;
            } else {
              throw makeError("type_error", `'${op}' not supported between instances of '${typeof cur}' and '${typeof nxt}'`);
            }
          } else if (op === "in" || op === "not in") {
            let found = false;
            if (typeof nxt === "string") {
              const needle = pyStr(cur, null, 0, spendFuel);
              spendFuel(Math.max(1, Math.ceil((nxt.length + needle.length) / 16)));
              found = nxt.includes(needle);
            } else if (nxt && (nxt.kind === "list" || nxt.kind === "tuple")) {
              for (let j = 0; j < nxt.items.length; j++) {
                if ((j & 3) === 0) spendFuel(1);
                if (pyEqual(nxt.items[j], cur, spendFuel)) {
                  found = true;
                  break;
                }
              }
            } else if (nxt && nxt.kind === "dict") {
              meterKey(cur);
              found = nxt.map.has(cur);
            }
            ok = op === "in" ? found : !found;
          }
          if (!ok) return false;
          cur = nxt;
        }
        return true;
      }
      case "Ternary":
        return pyTruthy(evalExpr(env, node.test)) ? evalExpr(env, node.body) : evalExpr(env, node.orelse);
      case "Member":
        return evalMember(evalExpr(env, node.object), node.attr);
      case "Index": {
        const obj = evalExpr(env, node.object);
        const idx = evalExpr(env, node.index);
        if (typeof obj === "string") {
          const i = resolveSeqIndex(idx, obj.length);
          return obj[i];
        }
        if (obj && (obj.kind === "list" || obj.kind === "tuple")) {
          const i = resolveSeqIndex(idx, obj.items.length);
          return obj.items[i];
        }
        if (obj && obj.kind === "dict") {
          meterKey(idx);
          const v = obj.map.get(idx);
          if (v === undefined) throw makeError("key_error", `key '${pyStr(idx, null, 0, spendFuel)}' not found`);
          return v;
        }
        throw makeError("type_error", "object is not subscriptable");
      }
      case "Slice": {
        const obj = evalExpr(env, node.object);
        const seq = typeof obj === "string" ? obj : (obj && (obj.kind === "list" || obj.kind === "tuple") ? obj.items : null);
        if (seq === null) throw makeError("type_error", "object is not sliceable");
        const len = seq.length;
        const stepVal = node.step ? evalExpr(env, node.step) : null;
        let step = 1;
        if (stepVal !== null) {
          const rawStep = toNum(stepVal);
          if (!Number.isFinite(rawStep)) throw makeError("value_error", "slice step must be finite");
          step = Math.trunc(rawStep);
        }
        if (step === 0) throw makeError("value_error", "slice step cannot be zero");
        const startVal = node.start ? evalExpr(env, node.start) : null;
        let start;
        if (startVal !== null) {
          const rawStart = toNum(startVal);
          if (!Number.isFinite(rawStart)) throw makeError("value_error", "slice start must be finite");
          start = Math.trunc(rawStart);
        } else {
          start = step > 0 ? 0 : len - 1;
        }
        const stopVal = node.stop ? evalExpr(env, node.stop) : null;
        let stop;
        if (stopVal !== null) {
          const rawStop = toNum(stopVal);
          if (!Number.isFinite(rawStop)) throw makeError("value_error", "slice stop must be finite");
          stop = Math.trunc(rawStop);
        } else {
          stop = step > 0 ? len : -len - 1;
        }
        if (start < 0) start += len;
        if (stop < 0) stop += len;
        let sliceLen = 0;
        if (step > 0) {
          start = Math.max(0, Math.min(len, start));
          stop = Math.max(0, Math.min(len, stop));
          sliceLen = stop > start ? Math.ceil((stop - start) / step) : 0;
        } else {
          start = Math.max(-1, Math.min(len - 1, start));
          stop = Math.max(-1, Math.min(len - 1, stop));
          sliceLen = start > stop ? Math.ceil((start - stop) / (-step)) : 0;
        }
        if (typeof obj === "string") {
          if (sliceLen > MAX_STRING_LEN) throw makeError("memory_limit", "string slice too long");
          spendFuel(Math.max(1, Math.ceil(sliceLen / 8)));
          if (step === 1) return obj.slice(start, stop);
          const out = [];
          if (step > 0) {
            for (let i = start; i < stop; i += step) out.push(seq[i]);
          } else {
            for (let i = start; i > stop; i += step) out.push(seq[i]);
          }
          return out.join("");
        }
        if (sliceLen > MAX_CONTAINER_LEN) throw makeError("memory_limit", "slice exceeds container cap");
        spendFuel(Math.max(1, Math.ceil(sliceLen / 8)));
        chargeAlloc(sliceLen);
        const out = [];
        if (step > 0) {
          for (let i = start; i < stop; i += step) out.push(seq[i]);
        } else {
          for (let i = start; i > stop; i += step) out.push(seq[i]);
        }
        return { kind: obj.kind, items: out };
      }
      case "Call": {
        const callee = evalExpr(env, node.callee);
        const args = node.args.map((a) => evalExpr(env, a));
        const kwargs = node.kwargs.map((kw) => ({ name: kw.name, value: evalExpr(env, kw.value) }));
        return invokeCallable(callee, args, kwargs);
      }
      default:
        throw makeError("runtime_error", `unsupported expression '${node.type}'`);
    }
  }

  function execBlock(env, stmts) {
    for (const stmt of stmts) {
      spendFuel(1);
      switch (stmt.type) {
        case "Pass": break;
        case "Break": return BREAK_SIG;
        case "Continue": return CONTINUE_SIG;
        case "Return": return { sig: "return", value: stmt.value ? evalExpr(env, stmt.value) : null };
        case "Global":
          if (stmt.names.length > 0) spendFuel(stmt.names.length);
          for (const g of stmt.names) {
            meterKey(g);
            env.globals.add(g);
          }
          break;
        case "Import":
          if (stmt.entries.length > 0) spendFuel(stmt.entries.length);
          for (const e of stmt.entries) {
            const mod = e.mod === "pyxel" ? pyxelModule : mathModule;
            envSet(env, e.alias || e.mod, mod);
          }
          break;
        case "ImportFrom":
          if (stmt.names.length > 0) spendFuel(stmt.names.length * 2);
          for (const n of stmt.names) {
            if (n.name === "*") continue;
            const val = stmt.mod === "pyxel" ? getPyxelMember(n.name) : mathMembers.get(n.name);
            if (val === undefined) throw makeError("import_error", `cannot import '${n.name}' from '${stmt.mod}'`);
            envSet(env, n.alias || n.name, val);
          }
          break;
        case "Def": {
          const fn = astDefMap.get(stmt);
          if (!fn) throw makeError("runtime_error", `unregistered function '${stmt.name}'`);
          envSet(env, stmt.name, fn);
          break;
        }
        case "Class": {
          if (stmt.body.length > 0) spendFuel(stmt.body.length);
          const cls = astClassMap.get(stmt);
          if (!cls) throw makeError("runtime_error", `unregistered class '${stmt.name}'`);
          envSet(env, stmt.name, cls);
          break;
        }
        case "Assign":
          assignTarget(env, stmt.target, evalExpr(env, stmt.value));
          break;
        case "AugAssign": {
          const cur = evalExpr(env, stmt.target);
          const rhs = evalExpr(env, stmt.value);
          const op = stmt.op.slice(0, -1);
          assignTarget(env, stmt.target, applyBinOp(op, cur, rhs));
          break;
        }
        case "ExprStmt":
          evalExpr(env, stmt.expr);
          break;
        case "If": {
          let ran = false;
          for (const br of stmt.branches) {
            if (pyTruthy(evalExpr(env, br.test))) {
              const res = execBlock(env, br.body);
              if (res) return res;
              ran = true;
              break;
            }
          }
          if (!ran && stmt.orelse.length > 0) {
            const res = execBlock(env, stmt.orelse);
            if (res) return res;
          }
          break;
        }
        case "While": {
          while (pyTruthy(evalExpr(env, stmt.test))) {
            spendFuel(1);
            const res = execBlock(env, stmt.body);
            if (res === BREAK_SIG) break;
            if (res && res.sig === "return") return res;
          }
          break;
        }
        case "For": {
          const iter = evalExpr(env, stmt.iter);
          let iterable = null;
          if (typeof iter === "string") iterable = iter;
          else if (iter && (iter.kind === "list" || iter.kind === "tuple")) iterable = iter.items;
          else if (iter && iter.kind === "dict") iterable = iter.map.keys();
          else throw makeError("type_error", "object is not iterable");
          for (const item of iterable) {
            spendFuel(1);
            if (stmt.targets.length === 1) {
              envSet(env, stmt.targets[0], item);
            } else {
              if (!item || (item.kind !== "tuple" && item.kind !== "list") || item.items.length !== stmt.targets.length) {
                throw makeError("value_error", "for unpack mismatch");
              }
              spendFuel(stmt.targets.length);
              for (let k = 0; k < stmt.targets.length; k++) envSet(env, stmt.targets[k], item.items[k]);
            }
            const res = execBlock(env, stmt.body);
            if (res === BREAK_SIG) break;
            if (res && res.sig === "return") return res;
          }
          break;
        }
        default:
          throw makeError("runtime_error", `unsupported statement '${stmt.type}'`);
      }
    }
    return null;
  }

  // Parse, statically security-check, and pre-register all Def/Class AST nodes deterministically.
  const ast = parsePython(parsed.source);
  validateAstSecurity(ast);

  const funcNameCounters = new Map();
  const classNameCounters = new Map();

  function allocUniqueKey(map, counters, baseName) {
    let n = counters.get(baseName);
    if (n === undefined) {
      if (!map.has(baseName)) {
        counters.set(baseName, 2);
        return baseName;
      }
      n = 2;
    }
    while (map.has(`${baseName}#${n}`)) n++;
    counters.set(baseName, n + 1);
    return `${baseName}#${n}`;
  }

  function registerClassNode(node) {
    if (astClassMap.has(node)) return;
    const clsKey = allocUniqueKey(classesByName, classNameCounters, node.name);
    const methods = new Map();
    for (const s of node.body) {
      if (s.type === "Def") {
        const fnName = `${clsKey}.${s.name}`;
        const fn = Object.freeze({ kind: "func", name: fnName, params: s.params, body: s.body });
        methods.set(s.name, fn);
        funcsByName.set(fnName, fn);
        astDefMap.set(s, fn);
      }
    }
    const cls = Object.freeze({ kind: "class", name: clsKey, methods });
    classesByName.set(clsKey, cls);
    astClassMap.set(node, cls);
  }

  function registerDefNode(node) {
    if (astDefMap.has(node)) return;
    const fnKey = allocUniqueKey(funcsByName, funcNameCounters, node.name);
    const fn = Object.freeze({ kind: "func", name: fnKey, params: node.params, body: node.body });
    funcsByName.set(fnKey, fn);
    astDefMap.set(node, fn);
  }

  // Pass 1: register top-level Def/Class nodes first so canonical bare names remain stable.
  for (const stmt of ast.body) {
    if (stmt.type === "Def") registerDefNode(stmt);
    else if (stmt.type === "Class") registerClassNode(stmt);
  }
  // Pass 2: walk entire AST deterministically so runtime-created nested Def/Class restore cleanly.
  function registerNestedDefs(node) {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) {
      for (const item of node) registerNestedDefs(item);
      return;
    }
    if (node.type === "Class") {
      registerClassNode(node);
      for (const s of node.body) {
        if (s.type === "Def") registerNestedDefs(s.body);
        else registerNestedDefs(s);
      }
      return;
    }
    if (node.type === "Def") {
      registerDefNode(node);
    }
    for (const key of Object.keys(node)) {
      if (key === "type" || key === "line" || key === "params") continue;
      const val = node[key];
      if (val && typeof val === "object") registerNestedDefs(val);
    }
  }
  registerNestedDefs(ast);

  // Run module top-level once.
  const topEnv = makeEnv(null);
  fuelUsed = 0;
  totalAlloc = 0;
  execBlock(topEnv, ast.body);

  // Serialize VM heap iteratively using explicit worklist queue (Map-backed, cycle-safe, O(1) call stack).
  function serializeState() {
    const heap = [];
    const objToId = new WeakMap();
    const queue = [];

    function encRef(val) {
      if (val === null) return { t: "none" };
      if (typeof val === "boolean") return { t: "bool", v: val };
      if (typeof val === "number") return { t: "num", v: val };
      if (typeof val === "string") return { t: "str", v: val };
      if (typeof val === "object") {
        if (val.kind === "module") return { t: "mod", name: val.name };
        if (val.kind === "func") return { t: "fn", name: val.name };
        if (val.kind === "class") return { t: "cls", name: val.name };
        if (val.kind === "bound" && val.fn && val.fn.kind === "func" && val.self && val.self.kind === "instance") {
          return { t: "bound", fn: val.fn.name, self: encRef(val.self) };
        }
        if (val.kind !== "list" && val.kind !== "tuple" && val.kind !== "dict" && val.kind !== "instance") {
          return { t: "none" };
        }
        if (objToId.has(val)) return { t: "ref", id: objToId.get(val) };
        const id = heap.length;
        objToId.set(val, id);
        heap.push(null);
        queue.push({ id, val });
        return { t: "ref", id };
      }
      return { t: "none" };
    }

    function encCallback(cb) {
      if (!cb || typeof cb !== "object") return null;
      if (cb.kind === "func") return { t: "fn", name: cb.name };
      if (cb.kind === "bound" && cb.fn && cb.fn.kind === "func" && cb.self && cb.self.kind === "instance") {
        return { t: "bound", fn: cb.fn.name, self: encRef(cb.self) };
      }
      return null;
    }

    const globalEntries = [];
    for (const [k, v] of globals.entries()) {
      globalEntries.push([k, encRef(v)]);
    }
    const encodedUpdateFn = encCallback(updateFn);
    const encodedDrawFn = encCallback(drawFn);

    for (let qHead = 0; qHead < queue.length; qHead++) {
      const { id, val } = queue[qHead];
      if (val.kind === "list" || val.kind === "tuple") {
        const items = new Array(val.items.length);
        for (let i = 0; i < val.items.length; i++) items[i] = encRef(val.items[i]);
        heap[id] = { t: val.kind, items };
      } else if (val.kind === "dict") {
        const entries = [];
        for (const [k, v] of val.map.entries()) entries.push([encRef(k), encRef(v)]);
        heap[id] = { t: "dict", entries };
      } else if (val.kind === "instance") {
        const fields = [];
        for (const [k, v] of val.fields.entries()) fields.push([k, encRef(v)]);
        heap[id] = { t: "inst", clsName: val.clsName, fields };
      }
    }

    return {
      screenW,
      screenH,
      fbBase64: base64FromBytes(fb),
      storageBase64: base64FromBytes(storage),
      keysDown: [...keysDown],
      prevKeysDown: [...prevKeysDown],
      frameCount,
      halted,
      rngState,
      audioEvents: audioEvents.map((e) => ({ ...e })),
      updateFn: encodedUpdateFn,
      drawFn: encodedDrawFn,
      heap,
      globals: globalEntries,
    };
  }

  // Validate & deserialize VM state iteratively with O(N) 3-color DFS cycle check and full heap validation.
  function restoreState(s) {
    if (!s || typeof s !== "object") return { ok: false, code: "invalid_payload", reason: "missing vm state" };
    if (!Number.isInteger(s.screenW) || s.screenW < 1 || s.screenW > MAX_DIM ||
        !Number.isInteger(s.screenH) || s.screenH < 1 || s.screenH > MAX_DIM) {
      return { ok: false, code: "invalid_payload", reason: "invalid screen dimensions in save" };
    }
    if (!Number.isInteger(s.frameCount) || s.frameCount < 0) {
      return { ok: false, code: "invalid_payload", reason: "invalid frameCount in save" };
    }
    if (!Array.isArray(s.heap) || s.heap.length > MAX_TOTAL_ALLOC ||
        !Array.isArray(s.globals) || s.globals.length > MAX_CONTAINER_LEN) {
      return { ok: false, code: "invalid_payload", reason: "invalid heap/globals in save" };
    }
    const nextKeysDown = [];
    if (s.keysDown !== undefined) {
      if (!Array.isArray(s.keysDown) || s.keysDown.length > 256) {
        return { ok: false, code: "invalid_payload", reason: "invalid keysDown in save" };
      }
      for (const k of s.keysDown) {
        if (!Number.isInteger(k)) {
          return { ok: false, code: "invalid_payload", reason: "invalid key code in save" };
        }
        nextKeysDown.push(k);
      }
    }
    const nextPrevKeysDown = [];
    if (s.prevKeysDown !== undefined) {
      if (!Array.isArray(s.prevKeysDown) || s.prevKeysDown.length > 256) {
        return { ok: false, code: "invalid_payload", reason: "invalid prevKeysDown in save" };
      }
      for (const k of s.prevKeysDown) {
        if (!Number.isInteger(k)) {
          return { ok: false, code: "invalid_payload", reason: "invalid prev key code in save" };
        }
        nextPrevKeysDown.push(k);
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
          if (k !== "kind" && k !== "channel" && k !== "sound" && k !== "frame" && k !== "muted") {
            return { ok: false, code: "invalid_payload", reason: `unexpected audioEvent field '${k}' in save` };
          }
        }
        if (
          ev.kind !== "play" ||
          !Number.isInteger(ev.channel) ||
          !Number.isInteger(ev.sound) ||
          !Number.isInteger(ev.frame) || ev.frame < 0 ||
          (ev.muted !== undefined && typeof ev.muted !== "boolean")
        ) {
          return { ok: false, code: "invalid_payload", reason: "malformed audioEvent entry in save" };
        }
        nextAudioEvents.push({
          kind: "play",
          channel: ev.channel,
          sound: ev.sound,
          frame: ev.frame,
          muted: true,
        });
      }
    }

    // Count total element slots across ALL heap entries (including unreferenced) before DFS.
    let totalHeapSlots = 0;
    for (let id = 0; id < s.heap.length; id++) {
      const node = s.heap[id];
      if (!node || typeof node !== "object") {
        return { ok: false, code: "invalid_payload", reason: "invalid heap node in save" };
      }
      if (node.t === "list" || node.t === "tuple") {
        if (!Array.isArray(node.items) || node.items.length > MAX_CONTAINER_LEN) {
          return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap list/tuple in save" };
        }
        totalHeapSlots += node.items.length;
      } else if (node.t === "dict") {
        if (!Array.isArray(node.entries) || node.entries.length > MAX_CONTAINER_LEN) {
          return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap dict in save" };
        }
        totalHeapSlots += node.entries.length;
      } else if (node.t === "inst") {
        if (typeof node.clsName !== "string" || !classesByName.has(node.clsName) ||
            !Array.isArray(node.fields) || node.fields.length > MAX_CONTAINER_LEN) {
          return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap instance in save" };
        }
        totalHeapSlots += 1 + node.fields.length;
      } else {
        return { ok: false, code: "invalid_payload", reason: `unknown heap node tag '${String(node.t)}' in save` };
      }
      if (totalHeapSlots > MAX_TOTAL_ALLOC) {
        return { ok: false, code: "alloc_limit", reason: `restored heap exceeds allocation cap (${MAX_TOTAL_ALLOC})` };
      }
    }

    // Iterative O(N) 3-color cycle check (0=unvisited, 1=visiting, 2=done) across heap graph.
    const color = new Uint8Array(s.heap.length);
    function extractChildRef(val, out) {
      if (!val || typeof val !== "object") return true;
      if (val.t === "ref") {
        if (!Number.isInteger(val.id) || val.id < 0 || val.id >= s.heap.length) return false;
        out.push(val.id);
        return true;
      }
      if (val.t === "bound") {
        if (typeof val.fn !== "string" || !funcsByName.has(val.fn)) return false;
        if (!val.self || typeof val.self !== "object" || val.self.t !== "ref") return false;
        if (!Number.isInteger(val.self.id) || val.self.id < 0 || val.self.id >= s.heap.length) return false;
        const targetNode = s.heap[val.self.id];
        if (!targetNode || targetNode.t !== "inst") return false;
        out.push(val.self.id);
        return true;
      }
      return true;
    }

    for (let id = 0; id < s.heap.length; id++) {
      if (color[id] !== 0) continue;
      const stack = [{ id, idx: 0, edges: null }];
      color[id] = 1;
      while (stack.length > 0) {
        const top = stack[stack.length - 1];
        if (top.edges === null) {
          const node = s.heap[top.id];
          const edges = [];
          if (node.t === "list" || node.t === "tuple") {
            for (const it of node.items) {
              if (!extractChildRef(it, edges)) {
                return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap reference in save" };
              }
            }
          } else if (node.t === "dict") {
            for (const pair of node.entries) {
              if (!Array.isArray(pair) || pair.length !== 2) {
                return { ok: false, code: "invalid_payload", reason: "bad dict entry in save" };
              }
              if (!extractChildRef(pair[0], edges) || !extractChildRef(pair[1], edges)) {
                return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap reference in save" };
              }
            }
          } else if (node.t === "inst") {
            for (const pair of node.fields) {
              if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
                return { ok: false, code: "invalid_payload", reason: "bad instance field in save" };
              }
              if (!extractChildRef(pair[1], edges)) {
                return { ok: false, code: "corrupt_heap_ref", reason: "invalid heap reference in save" };
              }
            }
          }
          top.edges = edges;
        }
        if (top.idx < top.edges.length) {
          const nxt = top.edges[top.idx++];
          if (color[nxt] === 1) {
            return { ok: false, code: "cyclic_heap", reason: "cycle detected in save heap graph" };
          }
          if (color[nxt] === 0) {
            color[nxt] = 1;
            stack.push({ id: nxt, idx: 0, edges: null });
          }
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
    if (nextFb.length !== s.screenW * s.screenH || nextStorage.length !== STORAGE_BYTES) {
      return { ok: false, code: "invalid_payload_size", reason: "save buffer size mismatch" };
    }
    for (let i = 0; i < nextFb.length; i++) {
      if (nextFb[i] >= 16) {
        return { ok: false, code: "invalid_payload", reason: "framebuffer pixel index out of 0..15 range in save" };
      }
    }

    // Two-pass iterative heap decoding: Pass 1 creates shells for ALL 0..s.heap.length - 1 nodes.
    const decodedHeap = new Map();
    for (let id = 0; id < s.heap.length; id++) {
      const node = s.heap[id];
      if (node.t === "list") decodedHeap.set(id, { kind: "list", items: [] });
      else if (node.t === "tuple") decodedHeap.set(id, { kind: "tuple", items: [] });
      else if (node.t === "dict") decodedHeap.set(id, { kind: "dict", map: new Map() });
      else if (node.t === "inst") decodedHeap.set(id, { kind: "instance", clsName: node.clsName, fields: new Map() });
      else return { ok: false, code: "invalid_payload", reason: `unknown heap node tag '${String(node && node.t)}' in save` };
    }

    function decLeafOrRef(val) {
      if (!val || typeof val !== "object") throw makeError("invalid_payload", "bad encoded value");
      switch (val.t) {
        case "none": return null;
        case "bool":
          if (typeof val.v !== "boolean") throw makeError("invalid_payload", "bad boolean");
          return val.v;
        case "num":
          if (typeof val.v !== "number" || !Number.isFinite(val.v)) throw makeError("invalid_payload", "bad number");
          return val.v;
        case "str":
          if (typeof val.v !== "string" || val.v.length > MAX_STRING_LEN) throw makeError("invalid_payload", "bad string");
          return val.v;
        case "mod":
          if (val.name === "pyxel") return pyxelModule;
          if (val.name === "math") return mathModule;
          throw makeError("invalid_payload", `unknown module '${String(val.name)}'`);
        case "fn": {
          if (typeof val.name !== "string") throw makeError("invalid_payload", "bad function name");
          const fn = funcsByName.get(val.name);
          if (!fn) throw makeError("invalid_payload", `missing function ${val.name}`);
          return fn;
        }
        case "cls": {
          if (typeof val.name !== "string") throw makeError("invalid_payload", "bad class name");
          const cls = classesByName.get(val.name);
          if (!cls) throw makeError("invalid_payload", `missing class ${val.name}`);
          return cls;
        }
        case "bound": {
          if (typeof val.fn !== "string") throw makeError("invalid_payload", "bad bound method name");
          const fn = funcsByName.get(val.fn);
          if (!fn) throw makeError("invalid_payload", `missing bound function ${val.fn}`);
          if (!val.self || typeof val.self !== "object" || val.self.t !== "ref") {
            throw makeError("corrupt_heap_ref", "bound method self must be a heap ref");
          }
          if (!Number.isInteger(val.self.id) || val.self.id < 0 || val.self.id >= s.heap.length) {
            throw makeError("corrupt_heap_ref", "invalid bound self heap ref");
          }
          const selfNode = s.heap[val.self.id];
          if (!selfNode || selfNode.t !== "inst") {
            throw makeError("invalid_payload", "bound method self must reference an instance");
          }
          const cls = classesByName.get(selfNode.clsName);
          const prefix = `${selfNode.clsName}.`;
          if (!cls || !val.fn.startsWith(prefix) || cls.methods.get(val.fn.slice(prefix.length)) !== fn) {
            throw makeError("invalid_payload", `bound method '${val.fn}' does not belong to class '${selfNode.clsName}'`);
          }
          return { kind: "bound", fn, self: decodedHeap.get(val.self.id) };
        }
        case "ref": {
          if (!Number.isInteger(val.id) || val.id < 0 || val.id >= s.heap.length) {
            throw makeError("corrupt_heap_ref", "invalid heap ref");
          }
          return decodedHeap.get(val.id);
        }
        default:
          throw makeError("invalid_payload", `unknown tag ${val.t}`);
      }
    }

    function decodeCallback(raw, label) {
      if (raw === null) return null;
      if (typeof raw === "string") {
        const fn = funcsByName.get(raw);
        if (!fn) throw makeError("invalid_payload", `unknown ${label}`);
        return fn;
      }
      if (raw && typeof raw === "object" && (raw.t === "fn" || raw.t === "bound")) {
        return decLeafOrRef(raw);
      }
      throw makeError("invalid_payload", `invalid ${label}`);
    }

    // Pass 2: iteratively populate and validate ALL 0..s.heap.length - 1 heap nodes (including unreferenced) and roots.
    const nextGlobals = new Map();
    let nextUpdate = null;
    let nextDraw = null;
    try {
      for (let id = 0; id < s.heap.length; id++) {
        const node = s.heap[id];
        const shell = decodedHeap.get(id);
        if (node.t === "list" || node.t === "tuple") {
          for (let i = 0; i < node.items.length; i++) {
            shell.items.push(decLeafOrRef(node.items[i]));
          }
        } else if (node.t === "dict") {
          for (const pair of node.entries) {
            if (!Array.isArray(pair) || pair.length !== 2) {
              throw makeError("invalid_payload", "bad dict entry in save");
            }
            shell.map.set(decLeafOrRef(pair[0]), decLeafOrRef(pair[1]));
          }
        } else if (node.t === "inst") {
          for (const pair of node.fields) {
            if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
              throw makeError("invalid_payload", "bad instance field in save");
            }
            shell.fields.set(pair[0], decLeafOrRef(pair[1]));
          }
        }
      }
      for (const pair of s.globals) {
        if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
          throw makeError("invalid_payload", "bad global entry");
        }
        nextGlobals.set(pair[0], decLeafOrRef(pair[1]));
      }
      nextUpdate = decodeCallback(s.updateFn, "updateFn");
      nextDraw = decodeCallback(s.drawFn, "drawFn");
    } catch (err) {
      return { ok: false, code: err.code || "invalid_payload", reason: err.message };
    }

    const nextLiveAlloc = countLiveAlloc(nextGlobals, [nextUpdate, nextDraw]);
    if (nextLiveAlloc > MAX_TOTAL_ALLOC) {
      return { ok: false, code: "alloc_limit", reason: `restored heap exceeds allocation cap (${MAX_TOTAL_ALLOC})` };
    }

    // Atomic commit.
    screenW = s.screenW;
    screenH = s.screenH;
    fb = nextFb;
    storage.set(nextStorage);
    globals.clear();
    for (const [k, v] of nextGlobals.entries()) globals.set(k, v);
    keysDown.clear();
    for (const k of nextKeysDown) keysDown.add(k);
    prevKeysDown.clear();
    for (const k of nextPrevKeysDown) prevKeysDown.add(k);
    frameCount = s.frameCount;
    halted = s.halted ?? false;
    rngState = s.rngState !== undefined ? (s.rngState >>> 0) : 0x9e3779b9;
    audioEvents.length = 0;
    for (const ev of nextAudioEvents) audioEvents.push(ev);
    updateFn = nextUpdate;
    drawFn = nextDraw;
    totalAlloc = nextLiveAlloc;
    dirty = true;
    lastError = null;
    return { ok: true };
  }

  return {
    getDims: () => ({ width: screenW, height: screenH }),
    getRgba() {
      const rgba = new Uint8Array(screenW * screenH * 4);
      for (let i = 0; i < fb.length; i++) {
        const p = fb[i] * 3;
        const o = i * 4;
        rgba[o] = PYXEL_PALETTE[p];
        rgba[o + 1] = PYXEL_PALETTE[p + 1];
        rgba[o + 2] = PYXEL_PALETTE[p + 2];
        rgba[o + 3] = 255;
      }
      return rgba;
    },
    isDirty: () => dirty,
    clearDirty: () => { dirty = false; },
    isHalted: () => halted,
    getFrameCount: () => frameCount,
    getFuelUsed: () => fuelUsed,
    getLastError: () => lastError,
    getStorage: () => new Uint8Array(storage),
    getAudioEvents: () => Object.freeze(audioEvents.map((e) => Object.freeze({ ...e }))),
    clearKeys() {
      keysDown.clear();
    },
    setKey(code, pressed) {
      if (pressed) keysDown.add(code);
      else keysDown.delete(code);
    },
    stepFrame() {
      if (halted) return { ok: false, ran: false, code: lastError || "halted" };
      fuelUsed = 0;
      totalAlloc = countLiveAlloc();
      try {
        if (totalAlloc > MAX_TOTAL_ALLOC) {
          throw makeError("alloc_limit", `exceeded allocation cap (${MAX_TOTAL_ALLOC})`);
        }
        if (updateFn) invokeCallable(updateFn, []);
        if (drawFn) invokeCallable(drawFn, []);
        frameCount += 1;
        prevKeysDown.clear();
        for (const k of keysDown) prevKeysDown.add(k);
        return { ok: true, ran: true, frameCount, frameDirty: dirty };
      } catch (err) {
        halted = true;
        lastError = err.code || "runtime_error";
        return { ok: false, ran: false, code: lastError, reason: err.message };
      }
    },
    serializeState,
    restoreState,
    getDebugInfo: () => ({
      width: screenW,
      height: screenH,
      frameCount,
      fuelUsed,
      halted,
      rngState,
      globalCount: globals.size,
      fbLength: fb.length,
      storageLength: storage.length,
    }),
    readMemory(offset, length) {
      const fbLen = fb.length;
      const totalSize = fbLen + storage.length;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      const out = new Uint8Array(end - start);
      let pos = start;
      let outPos = 0;
      if (pos < fbLen) {
        const take = Math.min(end - pos, fbLen - pos);
        out.set(fb.subarray(pos, pos + take), outPos);
        pos += take;
        outPos += take;
      }
      if (pos < end) {
        const storageOff = pos - fbLen;
        const take = end - pos;
        out.set(storage.subarray(storageOff, storageOff + take), outPos);
      }
      return out;
    },
  };
}

/**
 * Create a Contract #3 compliant clean-room Pyxel adapter.
 */
export function createPyxelAdapter(options = {}) {
  const { descriptor: validatedDesc, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "pyxel",
    "Pyxel",
    PYXEL_SYSTEM_DESCRIPTOR,
  );
  const rawMaxFuel =
    !isDirectDescriptor && options !== null && typeof options === "object" && !Array.isArray(options)
      ? options.maxFuelPerFrame
      : undefined;
  const maxFuelPerFrame =
    Number.isInteger(rawMaxFuel) && rawMaxFuel > 0
      ? rawMaxFuel
      : validatedDesc.limits.maxFuelPerFrame || DEFAULT_MAX_FUEL;
  const descRes = validateSystemDescriptor(validatedDesc);
  if (!descRes.ok) throw new Error(`invalid Pyxel descriptor: ${descRes.errors.join("; ")}`);
  const descriptor = descRes.value;

  let loaded = false;
  let paused = false;
  let pinnedBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let vm = null;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let lastErrorCode = null;

  function validate(bytes) {
    const parsed = parsePyxapp(bytes);
    if (!parsed.ok) return parsed;
    try {
      const ast = parsePython(parsed.source);
      validateAstSecurity(ast);
    } catch (err) {
      return { ok: false, code: err.code || "syntax_error", reason: err.message };
    }
    const rawBytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: sha256Hex(rawBytes),
      sizeBytes: rawBytes.length,
      startupScript: parsed.startupScript,
      entryCount: parsed.entryCount,
      totalUncompressed: parsed.totalUncompressed,
    };
  }

  function compileAndInit(bytesCopy) {
    const parsed = parsePyxapp(bytesCopy);
    if (!parsed.ok) return parsed;
    try {
      const nextVm = createPyxelVm(parsed, maxFuelPerFrame);
      return { ok: true, vm: nextVm };
    } catch (err) {
      return { ok: false, code: err.code || "runtime_error", reason: err.message };
    }
  }

  function runOneFrame() {
    if (!loaded || !vm) {
      return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    }
    const t0 = nowMs();
    const res = vm.stepFrame();
    const elapsed = nowMs() - t0;
    guestMs = elapsed;
    frameMs = elapsed;
    abiMs = 0;
    if (elapsed > BUDGET_MS) budgetMisses += 1;
    if (!res.ok) {
      lastErrorCode = res.code;
      return { ...res, frameCount: vm.getFrameCount(), frameDirty: vm.isDirty() };
    }
    lastErrorCode = null;
    return res;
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
      const res = compileAndInit(copy);
      loadMs = nowMs() - t0;
      if (!res.ok) {
        lastErrorCode = res.code;
        return res;
      }
      // Atomic swap after full validation, static security check, and init.
      pinnedBytes = copy;
      loadedSha256 = sha256Hex(copy);
      const safeMeta = meta && typeof meta === "object" ? meta : {};
      loadedCartId = typeof safeMeta.cartId === "string" && safeMeta.cartId.trim() ? safeMeta.cartId.trim() : `pyxel/${loadedSha256.slice(0, 12)}`;
      vm = res.vm;
      loaded = true;
      paused = false;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
      return { ok: true, sha256: loadedSha256, cartId: loadedCartId };
    },
    runFrame() {
      if (!loaded || !vm) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
      if (paused) return { ok: true, ran: false, paused: true, frameCount: vm.getFrameCount(), frameDirty: vm.isDirty() };
      return runOneFrame();
    },
    step() {
      return runOneFrame();
    },
    tickTimer() {
      if (!loaded || !vm) return { ok: false, frameCount: 0 };
      return { ok: true, paused, frameCount: vm.getFrameCount() };
    },
    setInput(state) {
      if (!loaded || !vm || !state || typeof state !== "object") return false;
      if (Array.isArray(state.keysDown)) {
        vm.clearKeys();
        for (const k of state.keysDown) {
          const code = mapDomKey(k);
          if (code !== null) vm.setKey(code, true);
        }
      }
      return true;
    },
    keyDown(key) {
      if (!loaded || !vm) return false;
      const code = mapDomKey(key);
      if (code === null) return false;
      vm.setKey(code, true);
      return true;
    },
    keyUp(key) {
      if (!loaded || !vm) return false;
      const code = mapDomKey(key);
      if (code === null) return false;
      vm.setKey(code, false);
      return true;
    },
    sendText() {
      return { ok: false, reason: "pyxel does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !vm) {
        return {
          width: DEFAULT_WIDTH,
          height: DEFAULT_HEIGHT,
          rgba: new Uint8Array(DEFAULT_WIDTH * DEFAULT_HEIGHT * 4),
          dirty: false,
        };
      }
      const dims = vm.getDims();
      const dirty = vm.isDirty();
      const rgba = vm.getRgba();
      vm.clearDirty();
      return { width: dims.width, height: dims.height, rgba, dirty };
    },
    pause() {
      paused = true;
    },
    resume() {
      paused = false;
    },
    resetSameRom() {
      if (!pinnedBytes) {
        return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      }
      const res = compileAndInit(new Uint8Array(pinnedBytes));
      if (!res.ok) {
        lastErrorCode = res.code;
        return res;
      }
      vm = res.vm;
      paused = false;
      lastErrorCode = null;
      return { ok: true, sha256: loadedSha256 };
    },
    eject() {
      loaded = false;
      paused = false;
      pinnedBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      vm = null;
      loadMs = 0;
      frameMs = 0;
      guestMs = 0;
      abiMs = 0;
      budgetMisses = 0;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !vm) {
        return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
      }
      try {
        const envelope = createSaveEnvelope({
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          cartId: loadedCartId,
          sha256: loadedSha256,
          stateVersion: 1,
          payload: { paused, vmState: vm.serializeState() },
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
      if (!loaded || !vm) {
        return { ok: false, code: "not_loaded", reason: "load cartridge before restoring snapshot" };
      }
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
      if (!valid.ok) {
        lastErrorCode = valid.code;
        return valid;
      }
      if (valid.value.stateVersion > 1) {
        lastErrorCode = "future_state_version";
        return {
          ok: false,
          code: "future_state_version",
          reason: `save stateVersion ${valid.value.stateVersion} is newer than supported 1`,
        };
      }
      if (valid.value.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return {
          ok: false,
          code: "unsupported_state_version",
          reason: `save stateVersion ${valid.value.stateVersion} is not supported (expected 1)`,
        };
      }
      const p = valid.value.payload;
      if (!p || typeof p !== "object" || typeof p.paused !== "boolean") {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "invalid pyxel save payload" };
      }
      const res = vm.restoreState(p.vmState);
      if (!res.ok) {
        lastErrorCode = res.code;
        return res;
      }
      paused = p.paused;
      lastErrorCode = null;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "js-interpreter-bounded",
        frameCount: vm ? vm.getFrameCount() : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: vm ? vm.getFuelUsed() : 0,
        memBytes: vm ? vm.getDims().width * vm.getDims().height + STORAGE_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (vm ? vm.isHalted() : true),
        frameDirty: vm ? vm.isDirty() : false,
        audioEvents: vm ? vm.getAudioEvents().length : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getStorage: () => (vm ? vm.getStorage() : new Uint8Array(STORAGE_BYTES)),
    getAudioEvents: () => (vm ? vm.getAudioEvents() : Object.freeze([])),
    getDebugState() {
      if (!loaded || !vm) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: 0,
          regions: [],
        };
      }
      const info = vm.getDebugInfo();
      return {
        pc: 0,
        registers: {
          width: info.width,
          height: info.height,
          rngState: info.rngState,
          globalCount: info.globalCount,
          fuelUsed: info.fuelUsed,
        },
        flags: {
          halted: info.halted,
          paused,
        },
        cycleCount: 0,
        frameCount: info.frameCount,
        memorySize: info.fbLength + info.storageLength,
        vramSize: info.fbLength,
        regions: [
          { name: "framebuffer", offset: 0, size: info.fbLength },
          { name: "storage", offset: info.fbLength, size: info.storageLength },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !vm) return new Uint8Array(0);
      return vm.readMemory(offset, length);
    },
    getVramSnapshot() {
      if (!loaded || !vm) {
        return { width: 0, height: 0, pixels: new Uint8Array(0) };
      }
      const dims = vm.getDims();
      return {
        width: dims.width,
        height: dims.height,
        pixels: vm.getRgba(),
      };
    },
  });
}

export function createAdapter(options) {
  return createPyxelAdapter(options);
}
