// Clean-room bounded LowRes NX runtime adapter (Contract #3, Epic #31813 / #31708).
//
// M0 RESOLVED LICENSE EVIDENCE:
// Upstream timoinutilis/lowres-nx commit 77c84f09cff9 (2020-09-05T10:32:32Z,
// "Changed to zlib license") relicensed from LGPL-3.0 -> zlib across LICENSE
// (+17/-165) and 105 source files (core/*). Tags v1.1 (9553ba19cdd8),
// v1.2 (12aeb1690108), and HEAD (63d5988f74e1eea2ecd6ea0445a8ce260b0a9822)
// are all zlib. Tag v1.0 (d45b99c63d8f) was LGPL-3.0 and is NEVER used.
//
// This adapter is authored 100% clean-room under MIT (repo NOTICE) with zero
// upstream C/ObjC code, zero eval/new Function, zero ambient FS/net/wall-clock.
// Implements:
// - Bounded .nx structured BASIC parser & static validator (rejects > 512 KiB,
//   binary/null bytes, invalid UTF-8, forbidden host commands, syntax errors,
//   unmatched blocks, missing/duplicate labels).
// - Real structured BASIC interpreter with WAIT VBL frame-yielding execution,
//   Map-backed variables & bounded 1D/2D DIM arrays (16384 total element cap),
//   GOSUB stack cap (64), fuel budget per frame, clean division-by-zero handling.
// - 160x128 16-color palette framebuffer (mutable via PAL), clean-room 4x6
//   ASCII bitmap font, private 4096 B storage slot, and full id.vm-save/v1
//   state serialization (pc, stacks, vars, arrays, palette, framebuffer, storage).

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 160;
const HEIGHT = 128;
const FB_PIXELS = WIDTH * HEIGHT;
const MAX_ROM_BYTES = 524_288;
const MAX_LINES = 4096;
const MAX_LABELS = 512;
const MAX_GOSUB_DEPTH = 64;
const MAX_LOOP_DEPTH = 32;
const MAX_TOTAL_ARRAY_ELEMS = 16_384;
const MAX_STRING_LEN = 4096;
const MAX_IDENT_LEN = 256;
const MAX_TOKENS_PER_LINE = 512;
const STORAGE_BYTES = 4096;
const BUDGET_MS = 1000 / 60;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_AUDIO_EVENTS = 128;
const MAX_VARS = 512;
const MAX_VAR_STR_BYTES = 65_536;
const MAX_ARRAY_STR_BYTES = 131_072;
const MAX_CURSOR_X = Math.floor(WIDTH / 4);
const MAX_CURSOR_Y = Math.floor(HEIGHT / 6);
const MAX_WAIT_FRAMES = 600;

// Zero-allocation exact UTF-8 byte length matching WHATWG TextEncoder (surrogate-pair aware).
function utf8ByteLength(str) {
  let bytes = 0;
  for (let i = 0; i < str.length; i++) {
    const c = str.charCodeAt(i);
    if (c <= 0x7f) {
      bytes += 1;
    } else if (c <= 0x7ff) {
      bytes += 2;
    } else if (c >= 0xd800 && c <= 0xdbff) {
      if (i + 1 < str.length) {
        const next = str.charCodeAt(i + 1);
        if (next >= 0xdc00 && next <= 0xdfff) {
          bytes += 4;
          i++;
          continue;
        }
      }
      bytes += 3;
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

// Default crisp 16-color LowRes NX-style RGB palette (mutable via PAL idx,r,g,b).
const DEFAULT_PALETTE = new Uint8Array([
  0x0a, 0x0e, 0x1a, // 0 deep navy black
  0x1d, 0x2b, 0x53, // 1 dark blue
  0x7e, 0x25, 0x53, // 2 plum
  0x00, 0x87, 0x51, // 3 emerald
  0xab, 0x52, 0x36, // 4 brown
  0x5f, 0x57, 0x4f, // 5 dark gray
  0xc2, 0xc3, 0xc7, // 6 light gray
  0xff, 0xf1, 0xe8, // 7 white
  0xff, 0x00, 0x4d, // 8 red
  0xff, 0xa3, 0x00, // 9 orange
  0xff, 0xec, 0x27, // 10 yellow
  0x00, 0xe4, 0x36, // 11 green
  0x29, 0xad, 0xff, // 12 sky blue
  0x83, 0x76, 0x9c, // 13 slate
  0xff, 0x77, 0xa8, // 14 pink
  0xff, 0xcc, 0xaa, // 15 peach
]);

const FORBIDDEN_COMMANDS = new Set([
  "SYSTEM", "SHELL", "OPEN", "CLOSE", "LOAD", "SAVE", "CHAIN",
  "EXEC", "FILES", "KILL", "MKDIR", "CHDIR", "EVAL", "IMPORT",
]);

// Button bitmasks for JOY(0) / BUTTON(0, n)
const BTN_UP = 1;
const BTN_DOWN = 2;
const BTN_LEFT = 4;
const BTN_RIGHT = 8;
const BTN_A = 16;
const BTN_B = 32;

const KEY_TO_BIT = Object.freeze({
  ArrowUp: BTN_UP,
  ArrowDown: BTN_DOWN,
  ArrowLeft: BTN_LEFT,
  ArrowRight: BTN_RIGHT,
  z: BTN_A, Z: BTN_A, " ": BTN_A,
  x: BTN_B, X: BTN_B, Enter: BTN_B,
});

// Clean-room 4x6 ASCII bitmap font (3 bits wide + 1px spacing).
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

export const LOWRES_NX_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "lowres-nx",
  profileId: "lowres-nx-basic-v1",
  displayName: "LowRes NX (BASIC Subset)",
  runtimeId: "lowres-nx-basic",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "LowRes NX",
    tier: "clean-room-subset",
    guestFormat: "LowRes NX structured BASIC program (.nx)",
    scope:
      "Clean-room sandboxed structured-BASIC subset interpreter (160x128 16-color, fixed_bytecode_vm = false, frame-yielding WAIT VBL, muted-metadata audio, zero upstream C/ObjC code). Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/lowres-nx.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/lowres-nx.mjs",
  status: "experimental",
  extensions: [".nx"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: 262_144,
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
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/timoinutilis/lowres-nx",
    revision: "63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
    noticesPath: "pkgs/id-explorer/platforms/notices/lowres-nx.json",
  },
  cabinetRoute: "/try/system/lowres-nx/",
});

function makeError(code, reason) {
  const err = new Error(reason);
  err.code = code;
  return err;
}

function nowMs() {
  return typeof performance !== "undefined" && typeof performance.now === "function"
    ? performance.now()
    : 0;
}

// ---------- BASIC Line Tokenizer ----------

function tokenizeLine(rawLine, lineNo) {
  const tokens = [];
  let i = 0;
  const n = rawLine.length;

  while (i < n) {
    if (tokens.length > MAX_TOKENS_PER_LINE) {
      throw makeError("syntax_error", `line ${lineNo} exceeds token limit`);
    }
    const ch = rawLine[i];
    if (ch === " " || ch === "\t") { i++; continue; }
    // Comment starts with '
    if (ch === "'") break;
    // String literal
    if (ch === '"') {
      i++;
      let val = "";
      let closed = false;
      while (i < n) {
        if (rawLine[i] === '"') {
          if (rawLine[i + 1] === '"') { val += '"'; i += 2; continue; }
          i++;
          closed = true;
          break;
        }
        val += rawLine[i++];
        if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", `string literal too long at line ${lineNo}`);
      }
      if (!closed) throw makeError("syntax_error", `unterminated string at line ${lineNo}`);
      tokens.push({ type: "STR", value: val, line: lineNo });
      continue;
    }
    // Hex/binary literals (&H / &B)
    if (ch === "&" && (rawLine[i + 1] === "H" || rawLine[i + 1] === "h")) {
      i += 2;
      const start = i;
      while (i < n && /[0-9a-fA-F]/.test(rawLine[i])) i++;
      if (i === start) throw makeError("syntax_error", `invalid hex literal at line ${lineNo}`);
      const val = parseInt(rawLine.slice(start, i), 16);
      if (!Number.isFinite(val)) throw makeError("syntax_error", `hex literal overflow at line ${lineNo}`);
      tokens.push({ type: "NUM", value: val, line: lineNo });
      continue;
    }
    // Number literal
    if ((ch >= "0" && ch <= "9") || (ch === "." && rawLine[i + 1] >= "0" && rawLine[i + 1] <= "9")) {
      const start = i;
      while (i < n && /[0-9]/.test(rawLine[i])) i++;
      if (rawLine[i] === ".") {
        i++;
        while (i < n && /[0-9]/.test(rawLine[i])) i++;
      }
      const num = Number(rawLine.slice(start, i));
      if (!Number.isFinite(num)) throw makeError("syntax_error", `invalid number at line ${lineNo}`);
      tokens.push({ type: "NUM", value: num, line: lineNo });
      continue;
    }
    // Identifier / keyword (optional trailing $)
    if ((ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_") {
      const start = i;
      while (i < n) {
        const cc = rawLine.charCodeAt(i);
        if (!((cc >= 97 && cc <= 122) || (cc >= 65 && cc <= 90) || (cc >= 48 && cc <= 57) || cc === 95)) break;
        i++;
        if (i - start > MAX_IDENT_LEN) {
          throw makeError("syntax_error", `identifier exceeds maximum length (${MAX_IDENT_LEN}) at line ${lineNo}`);
        }
      }
      if (rawLine[i] === "$") {
        i++;
        if (i - start > MAX_IDENT_LEN) {
          throw makeError("syntax_error", `identifier exceeds maximum length (${MAX_IDENT_LEN}) at line ${lineNo}`);
        }
      }
      const raw = rawLine.slice(start, i);
      const upper = raw.toUpperCase();
      if (upper === "REM") break;
      tokens.push({ type: "ID", value: upper, raw, line: lineNo });
      continue;
    }
    // Two-char comparison operators
    const two = rawLine.slice(i, i + 2);
    if (two === "<>" || two === "<=" || two === ">=") {
      tokens.push({ type: "OP", value: two, line: lineNo });
      i += 2;
      continue;
    }
    if ("+-*/\\^=<>".includes(ch)) {
      tokens.push({ type: "OP", value: ch, line: lineNo });
      i++;
      continue;
    }
    if ("(),:;".includes(ch)) {
      tokens.push({ type: "PUNCT", value: ch, line: lineNo });
      i++;
      continue;
    }
    throw makeError("syntax_error", `unexpected character '${ch}' at line ${lineNo}`);
  }
  return tokens;
}

// Split a line's token array on top-level ':' (leaving labels intact).
function splitStatements(tokens) {
  const groups = [];
  let cur = [];
  let parenDepth = 0;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.type === "PUNCT" && t.value === "(") parenDepth++;
    else if (t.type === "PUNCT" && t.value === ")") parenDepth = Math.max(0, parenDepth - 1);
    else if (t.type === "PUNCT" && t.value === ":" && parenDepth === 0) {
      if (cur.length > 0) groups.push(cur);
      cur = [];
      continue;
    }
    cur.push(t);
  }
  if (cur.length > 0) groups.push(cur);
  return groups;
}

// Parse a BASIC expression from tokens[pos..] using a lightweight Pratt/RD parser.
function parseExprFrom(tokens, startPos, lineNo) {
  let pos = startPos;
  const peek = () => tokens[pos] || null;
  const consume = () => tokens[pos++];
  const matchOp = (...ops) => {
    const t = peek();
    if (t && t.type === "OP" && ops.includes(t.value)) { pos++; return t.value; }
    return null;
  };
  const matchId = (...ids) => {
    const t = peek();
    if (t && t.type === "ID" && ids.includes(t.value)) { pos++; return t.value; }
    return null;
  };

  function parseOr(depth) {
    if (depth > 48) throw makeError("syntax_error", `expression too deep at line ${lineNo}`);
    let l = parseAnd(depth + 1);
    let op;
    while ((op = matchId("OR", "XOR"))) l = { type: "Bin", op, left: l, right: parseAnd(depth + 1) };
    return l;
  }
  function parseAnd(depth) {
    let l = parseNot(depth + 1);
    while (matchId("AND")) l = { type: "Bin", op: "AND", left: l, right: parseNot(depth + 1) };
    return l;
  }
  function parseNot(depth) {
    if (matchId("NOT")) return { type: "Unary", op: "NOT", arg: parseNot(depth + 1) };
    return parseCmp(depth + 1);
  }
  function parseCmp(depth) {
    let l = parseAdd(depth + 1);
    const op = matchOp("=", "<>", "<", "<=", ">", ">=");
    if (op) return { type: "Bin", op, left: l, right: parseAdd(depth + 1) };
    return l;
  }
  function parseAdd(depth) {
    let l = parseMul(depth + 1);
    while (true) {
      const op = matchOp("+", "-");
      if (!op) break;
      l = { type: "Bin", op, left: l, right: parseMul(depth + 1) };
    }
    return l;
  }
  function parseMul(depth) {
    let l = parseUnary(depth + 1);
    while (true) {
      const op = matchOp("*", "/", "\\") || matchId("MOD");
      if (!op) break;
      l = { type: "Bin", op, left: l, right: parseUnary(depth + 1) };
    }
    return l;
  }
  function parseUnary(depth) {
    const op = matchOp("+", "-");
    if (op) return { type: "Unary", op, arg: parseUnary(depth + 1) };
    return parsePow(depth + 1);
  }
  function parsePow(depth) {
    const l = parsePrimary(depth + 1);
    if (matchOp("^")) return { type: "Bin", op: "^", left: l, right: parseUnary(depth + 1) };
    return l;
  }
  function parsePrimary(depth) {
    if (depth > 48) throw makeError("syntax_error", `expression too deep at line ${lineNo}`);
    const t = peek();
    if (!t) throw makeError("syntax_error", `unexpected end of expression at line ${lineNo}`);
    if (t.type === "NUM") { consume(); return { type: "Lit", value: t.value }; }
    if (t.type === "STR") { consume(); return { type: "Lit", value: t.value }; }
    if (t.type === "PUNCT" && t.value === "(") {
      consume();
      const e = parseOr(depth + 1);
      const close = consume();
      if (!close || close.type !== "PUNCT" || close.value !== ")") {
        throw makeError("syntax_error", `missing ')' at line ${lineNo}`);
      }
      return e;
    }
    if (t.type === "ID") {
      consume();
      // Special two-word function: BUTTON TAP(0, n)
      let name = t.value;
      if (name === "BUTTON" && peek() && peek().type === "ID" && peek().value === "TAP") {
        consume();
        name = "BUTTON TAP";
      }
      if (FORBIDDEN_COMMANDS.has(name)) {
        throw makeError("forbidden_command", `forbidden command '${name}' at line ${lineNo}`);
      }
      if (peek() && peek().type === "PUNCT" && peek().value === "(") {
        consume();
        const args = [];
        if (!(peek() && peek().type === "PUNCT" && peek().value === ")")) {
          while (true) {
            args.push(parseOr(depth + 1));
            if (peek() && peek().type === "PUNCT" && peek().value === ",") { consume(); continue; }
            break;
          }
        }
        const close = consume();
        if (!close || close.type !== "PUNCT" || close.value !== ")") {
          throw makeError("syntax_error", `missing ')' in call '${name}' at line ${lineNo}`);
        }
        return { type: "Call", name, args };
      }
      return { type: "Var", name };
    }
    throw makeError("syntax_error", `unexpected token '${t.value}' at line ${lineNo}`);
  }

  const expr = parseOr(0);
  return { expr, nextPos: pos };
}

function parseArgList(tokens, startPos, lineNo) {
  const args = [];
  let pos = startPos;
  while (pos < tokens.length) {
    const r = parseExprFrom(tokens, pos, lineNo);
    args.push(r.expr);
    pos = r.nextPos;
    if (pos < tokens.length && tokens[pos].type === "PUNCT" && tokens[pos].value === ",") {
      pos++;
      continue;
    }
    break;
  }
  if (pos < tokens.length) {
    throw makeError("syntax_error", `unexpected token '${tokens[pos].value}' at line ${lineNo}`);
  }
  return args;
}

function parseSingleStmt(tokens, lineNo) {
  const first = tokens[0];
  if (!first || first.type !== "ID") {
    throw makeError("syntax_error", `expected statement at line ${lineNo}`);
  }
  const kw = first.value;
  if (FORBIDDEN_COMMANDS.has(kw)) {
    throw makeError("forbidden_command", `command '${kw}' is forbidden in LowRes NX sandbox`);
  }

  if (kw === "CLS") return { op: "CLS", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "PAL") return { op: "PAL", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "INK" || kw === "COLOR") return { op: "INK", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "PLOT") return { op: "PLOT", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "LINE") return { op: "LINE", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "BOX") return { op: "BOX", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "BOXF") return { op: "BOXF", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "TEXT") return { op: "TEXT", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "PRINT") return { op: "PRINT", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "LOCATE") return { op: "LOCATE", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "POKE") return { op: "POKE", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "PLAY" || kw === "SOUND") return { op: "PLAY", args: parseArgList(tokens, 1, lineNo), line: lineNo };
  if (kw === "END" || kw === "STOP") {
    if (tokens.length > 1) throw makeError("syntax_error", `unexpected token after ${kw} at line ${lineNo}`);
    return { op: "END", line: lineNo };
  }
  if (kw === "RETURN") {
    if (tokens.length > 1) throw makeError("syntax_error", `unexpected token after RETURN at line ${lineNo}`);
    return { op: "RETURN", line: lineNo };
  }
  if (kw === "WEND") {
    if (tokens.length > 1) throw makeError("syntax_error", `unexpected token after WEND at line ${lineNo}`);
    return { op: "WEND", line: lineNo };
  }
  if (kw === "ELSE") {
    if (tokens.length > 1) throw makeError("syntax_error", `unexpected token after ELSE at line ${lineNo}`);
    return { op: "ELSE", line: lineNo };
  }

  if (kw === "WAIT") {
    if (tokens.length === 1) {
      return { op: "WAIT_VBL", frames: 1, line: lineNo };
    }
    if (tokens.length === 2 && tokens[1].type === "ID" && tokens[1].value === "VBL") {
      return { op: "WAIT_VBL", frames: 1, line: lineNo };
    }
    for (let i = 1; i < tokens.length; i++) {
      if (tokens[i].type === "ID" && FORBIDDEN_COMMANDS.has(tokens[i].value)) {
        throw makeError("forbidden_command", `command '${tokens[i].value}' is forbidden at line ${lineNo}`);
      }
    }
    if (tokens.length === 2 && tokens[1].type === "NUM") {
      const n = tokens[1].value;
      if (!Number.isInteger(n) || n < 1 || n > MAX_WAIT_FRAMES) {
        throw makeError("value_error", `WAIT frame count must be an integer in 1..${MAX_WAIT_FRAMES} at line ${lineNo}`);
      }
      return { op: "WAIT_VBL", frames: n, line: lineNo };
    }
    throw makeError("syntax_error", `WAIT expects VBL or numeric frame count at line ${lineNo}`);
  }

  if (kw === "GOTO" || kw === "GOSUB") {
    if (tokens.length !== 2 || (tokens[1].type !== "ID" && tokens[1].type !== "NUM")) {
      throw makeError("syntax_error", `${kw} expects label at line ${lineNo}`);
    }
    return { op: kw, label: String(tokens[1].value).toUpperCase(), line: lineNo };
  }

  if (kw === "EXIT") {
    const target = tokens[1] && tokens[1].type === "ID" ? tokens[1].value : "";
    if (tokens.length !== 2 || !["FOR", "WHILE", "DO"].includes(target)) {
      throw makeError("syntax_error", `EXIT expects FOR, WHILE, or DO at line ${lineNo}`);
    }
    return { op: "EXIT", target, line: lineNo };
  }

  if (kw === "NEXT") {
    if (tokens.length > 2 || (tokens.length === 2 && tokens[1].type !== "ID")) {
      throw makeError("syntax_error", `invalid NEXT syntax at line ${lineNo}`);
    }
    const v = tokens[1] && tokens[1].type === "ID" ? tokens[1].value : null;
    return { op: "NEXT", varName: v, line: lineNo };
  }

  if (kw === "DIM") {
    const decls = [];
    let pos = 1;
    while (pos < tokens.length) {
      const nameTok = tokens[pos++];
      if (!nameTok || nameTok.type !== "ID") throw makeError("syntax_error", `expected array name in DIM at line ${lineNo}`);
      if (!tokens[pos] || tokens[pos].value !== "(") throw makeError("syntax_error", `expected '(' in DIM at line ${lineNo}`);
      pos++;
      const dims = [];
      while (true) {
        const r = parseExprFrom(tokens, pos, lineNo);
        dims.push(r.expr);
        pos = r.nextPos;
        if (tokens[pos] && tokens[pos].value === ",") { pos++; continue; }
        break;
      }
      if (!tokens[pos] || tokens[pos].value !== ")") throw makeError("syntax_error", `expected ')' in DIM at line ${lineNo}`);
      pos++;
      if (dims.length < 1 || dims.length > 2) throw makeError("syntax_error", `DIM supports 1D or 2D arrays at line ${lineNo}`);
      decls.push({ name: nameTok.value, dims });
      if (tokens[pos] && tokens[pos].value === ",") { pos++; continue; }
      break;
    }
    if (pos < tokens.length) throw makeError("syntax_error", `unexpected token in DIM at line ${lineNo}`);
    return { op: "DIM", decls, line: lineNo };
  }

  if (kw === "FOR") {
    const varTok = tokens[1];
    if (!varTok || varTok.type !== "ID" || !tokens[2] || tokens[2].value !== "=") {
      throw makeError("syntax_error", `invalid FOR syntax at line ${lineNo}`);
    }
    const r1 = parseExprFrom(tokens, 3, lineNo);
    let pos = r1.nextPos;
    if (!tokens[pos] || tokens[pos].type !== "ID" || tokens[pos].value !== "TO") {
      throw makeError("syntax_error", `expected TO in FOR at line ${lineNo}`);
    }
    pos++;
    const r2 = parseExprFrom(tokens, pos, lineNo);
    pos = r2.nextPos;
    let stepExpr = null;
    if (tokens[pos] && tokens[pos].type === "ID" && tokens[pos].value === "STEP") {
      pos++;
      const r3 = parseExprFrom(tokens, pos, lineNo);
      stepExpr = r3.expr;
      pos = r3.nextPos;
    }
    if (pos < tokens.length) throw makeError("syntax_error", `unexpected token in FOR at line ${lineNo}`);
    return { op: "FOR", varName: varTok.value, start: r1.expr, stop: r2.expr, step: stepExpr, line: lineNo };
  }

  if (kw === "WHILE") {
    const r = parseExprFrom(tokens, 1, lineNo);
    if (r.nextPos < tokens.length) throw makeError("syntax_error", `unexpected token in WHILE at line ${lineNo}`);
    return { op: "WHILE", cond: r.expr, line: lineNo };
  }

  if (kw === "DO") {
    if (tokens.length === 1) return { op: "DO", kind: "PLAIN", cond: null, line: lineNo };
    const mod = tokens[1].type === "ID" ? tokens[1].value : "";
    if (mod !== "WHILE" && mod !== "UNTIL") throw makeError("syntax_error", `invalid DO clause at line ${lineNo}`);
    const r = parseExprFrom(tokens, 2, lineNo);
    if (r.nextPos < tokens.length) throw makeError("syntax_error", `unexpected token in DO at line ${lineNo}`);
    return { op: "DO", kind: mod, cond: r.expr, line: lineNo };
  }

  if (kw === "LOOP") {
    if (tokens.length === 1) return { op: "LOOP", kind: "PLAIN", cond: null, line: lineNo };
    const mod = tokens[1].type === "ID" ? tokens[1].value : "";
    if (mod !== "WHILE" && mod !== "UNTIL") throw makeError("syntax_error", `invalid LOOP clause at line ${lineNo}`);
    const r = parseExprFrom(tokens, 2, lineNo);
    if (r.nextPos < tokens.length) throw makeError("syntax_error", `unexpected token in LOOP at line ${lineNo}`);
    return { op: "LOOP", kind: mod, cond: r.expr, line: lineNo };
  }

  if (kw === "ENDIF") {
    if (tokens.length > 1) throw makeError("syntax_error", `unexpected token after ENDIF at line ${lineNo}`);
    return { op: "ENDIF", line: lineNo };
  }

  // ELSEIF cond THEN
  if (kw === "ELSEIF") {
    const thenIdx = tokens.findIndex((t, idx) => idx >= 1 && t.type === "ID" && t.value === "THEN");
    if (thenIdx < 0) throw makeError("syntax_error", `ELSEIF missing THEN at line ${lineNo}`);
    if (thenIdx !== tokens.length - 1) throw makeError("syntax_error", `unexpected token after ELSEIF ... THEN at line ${lineNo}`);
    const r = parseExprFrom(tokens, 1, lineNo);
    if (r.nextPos !== thenIdx) throw makeError("syntax_error", `invalid ELSEIF condition at line ${lineNo}`);
    return { op: "ELSEIF", cond: r.expr, line: lineNo };
  }

  // IF cond THEN [single-line...]
  if (kw === "IF") {
    const thenIdx = tokens.findIndex((t, idx) => idx >= 1 && t.type === "ID" && t.value === "THEN");
    if (thenIdx < 0) throw makeError("syntax_error", `IF missing THEN at line ${lineNo}`);
    const r = parseExprFrom(tokens, 1, lineNo);
    if (r.nextPos !== thenIdx) throw makeError("syntax_error", `invalid IF condition at line ${lineNo}`);
    if (thenIdx === tokens.length - 1) {
      return { op: "IF_BLOCK", cond: r.expr, line: lineNo };
    }
    // Single-line IF ... THEN <stmt> [ELSE <stmt>]
    const rest = tokens.slice(thenIdx + 1);
    const elseIdx = rest.findIndex((t) => t.type === "ID" && t.value === "ELSE");
    const thenTokens = elseIdx >= 0 ? rest.slice(0, elseIdx) : rest;
    const elseTokens = elseIdx >= 0 ? rest.slice(elseIdx + 1) : null;
    if (thenTokens.length === 0) throw makeError("syntax_error", `empty THEN branch at line ${lineNo}`);
    if (elseTokens !== null && elseTokens.length === 0) throw makeError("syntax_error", `empty ELSE branch at line ${lineNo}`);
    const INLINE_FORBIDDEN_OPS = new Set([
      "IF_BLOCK", "IF_INLINE", "ELSEIF", "ELSE", "ENDIF",
      "FOR", "NEXT", "WHILE", "WEND", "DO", "LOOP",
    ]);
    const thenStmt = parseSingleStmt(thenTokens, lineNo);
    if (INLINE_FORBIDDEN_OPS.has(thenStmt.op)) {
      throw makeError("syntax_error", `block statement '${thenStmt.op}' is not allowed inside single-line IF at line ${lineNo}`);
    }
    let elseStmt = null;
    if (elseTokens) {
      elseStmt = parseSingleStmt(elseTokens, lineNo);
      if (INLINE_FORBIDDEN_OPS.has(elseStmt.op)) {
        throw makeError("syntax_error", `block statement '${elseStmt.op}' is not allowed inside single-line IF ELSE at line ${lineNo}`);
      }
    }
    return { op: "IF_INLINE", cond: r.expr, thenStmt, elseStmt, line: lineNo };
  }

  // Optional LET prefix for assignment
  let idx = 0;
  if (kw === "LET") idx = 1;
  const targetTok = tokens[idx++];
  if (!targetTok || targetTok.type !== "ID") throw makeError("syntax_error", `invalid assignment at line ${lineNo}`);
  if (FORBIDDEN_COMMANDS.has(targetTok.value)) {
    throw makeError("forbidden_command", `command '${targetTok.value}' is forbidden`);
  }
  // Check array element assignment: A(i[, j]) = expr
  let indices = null;
  if (tokens[idx] && tokens[idx].type === "PUNCT" && tokens[idx].value === "(") {
    idx++;
    indices = [];
    while (true) {
      const r = parseExprFrom(tokens, idx, lineNo);
      indices.push(r.expr);
      idx = r.nextPos;
      if (tokens[idx] && tokens[idx].value === ",") { idx++; continue; }
      break;
    }
    if (!tokens[idx] || tokens[idx].value !== ")") throw makeError("syntax_error", `missing ')' at line ${lineNo}`);
    idx++;
  }
  if (!tokens[idx] || tokens[idx].type !== "OP" || tokens[idx].value !== "=") {
    throw makeError("syntax_error", `unknown statement '${first.raw}' at line ${lineNo}`);
  }
  idx++;
  const r = parseExprFrom(tokens, idx, lineNo);
  if (r.nextPos < tokens.length) throw makeError("syntax_error", `unexpected trailing token at line ${lineNo}`);
  return { op: "ASSIGN", name: targetTok.value, indices, value: r.expr, line: lineNo };
}

/**
 * Parse and statically validate a LowRes NX (.nx) BASIC program.
 */
export function parseLowresNx(inputBytes) {
  if (!(inputBytes instanceof Uint8Array) && !(inputBytes instanceof ArrayBuffer)) {
    return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
  }
  const bytes = inputBytes instanceof Uint8Array ? new Uint8Array(inputBytes) : new Uint8Array(inputBytes.slice(0));
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "LowRes NX program is empty" };
  }
  if (bytes.length > MAX_ROM_BYTES) {
    return { ok: false, code: "oversized_cartridge", reason: `LowRes NX program exceeds ${MAX_ROM_BYTES} bytes` };
  }
  for (let i = 0; i < bytes.length; i++) {
    if (bytes[i] === 0) {
      return { ok: false, code: "binary_or_null", reason: "LowRes NX program contains null byte" };
    }
  }

  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LowRes NX program is not valid UTF-8" };
  }

  const rawLines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  if (rawLines.length > MAX_LINES) {
    return { ok: false, code: "too_many_lines", reason: `LowRes NX program exceeds ${MAX_LINES} lines` };
  }

  const stmts = [];
  const labels = new Map();

  try {
    for (let li = 0; li < rawLines.length; li++) {
      const lineNo = li + 1;
      const tokens = tokenizeLine(rawLines[li], lineNo);
      if (tokens.length === 0) continue;

      // Strip leading label (NAME:)
      let start = 0;
      if (
        tokens.length >= 2 &&
        (tokens[0].type === "ID" || tokens[0].type === "NUM") &&
        tokens[1].type === "PUNCT" &&
        tokens[1].value === ":"
      ) {
        const lbl = String(tokens[0].value).toUpperCase();
        if (labels.has(lbl)) throw makeError("syntax_error", `duplicate label '${lbl}' at line ${lineNo}`);
        if (labels.size >= MAX_LABELS) throw makeError("too_many_labels", `exceeds ${MAX_LABELS} labels`);
        labels.set(lbl, stmts.length);
        start = 2;
      }
      if (start >= tokens.length) continue;

      const subGroups = splitStatements(tokens.slice(start));
      for (const grp of subGroups) {
        // Merge two-word END IF -> ENDIF
        if (grp.length === 2 && grp[0].type === "ID" && grp[0].value === "END" && grp[1].type === "ID" && grp[1].value === "IF") {
          stmts.push({ op: "ENDIF", line: lineNo });
          continue;
        }
        stmts.push(parseSingleStmt(grp, lineNo));
      }
    }
  } catch (err) {
    return { ok: false, code: err.code || "syntax_error", reason: err.message };
  }

  if (stmts.length === 0) {
    return { ok: false, code: "empty_program", reason: "LowRes NX program has no executable statements" };
  }

  // Validate labels referenced by GOTO/GOSUB (recursively through IF_INLINE)
  // and match structured blocks via a unified LIFO nesting stack.
  function validateStmtLabels(stmt) {
    if (!stmt) return null;
    if ((stmt.op === "GOTO" || stmt.op === "GOSUB") && !labels.has(stmt.label)) {
      return { ok: false, code: "missing_label", reason: `unknown label '${stmt.label}' at line ${stmt.line}` };
    }
    if (stmt.op === "IF_INLINE") {
      const r1 = validateStmtLabels(stmt.thenStmt);
      if (r1) return r1;
      const r2 = validateStmtLabels(stmt.elseStmt);
      if (r2) return r2;
    }
    return null;
  }

  const blockStack = [];
  for (let i = 0; i < stmts.length; i++) {
    const s = stmts[i];
    const lblErr = validateStmtLabels(s);
    if (lblErr) return lblErr;
    if (s.op === "IF_BLOCK") {
      blockStack.push({ kind: "IF", ifIdx: i, branches: [i], elseIdx: -1 });
    } else if (s.op === "ELSEIF") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "IF") {
        return { ok: false, code: "syntax_error", reason: `ELSEIF without matching IF at line ${s.line}` };
      }
      if (top.elseIdx >= 0) return { ok: false, code: "syntax_error", reason: `ELSEIF after ELSE at line ${s.line}` };
      top.branches.push(i);
    } else if (s.op === "ELSE") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "IF") {
        return { ok: false, code: "syntax_error", reason: `ELSE without matching IF at line ${s.line}` };
      }
      if (top.elseIdx >= 0) return { ok: false, code: "syntax_error", reason: `duplicate ELSE at line ${s.line}` };
      top.elseIdx = i;
    } else if (s.op === "ENDIF") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "IF") {
        return { ok: false, code: "syntax_error", reason: `END IF without matching IF at line ${s.line}` };
      }
      blockStack.pop();
      const targetAfterElse = top.elseIdx >= 0 ? top.elseIdx + 1 : i;
      for (let b = 0; b < top.branches.length; b++) {
        const bIdx = top.branches[b];
        const nextIdx = b + 1 < top.branches.length ? top.branches[b + 1] : targetAfterElse;
        stmts[bIdx].falseJump = nextIdx;
        if (b > 0) stmts[bIdx].endJump = i + 1;
      }
      if (top.elseIdx >= 0) stmts[top.elseIdx].endJump = i + 1;
      stmts[i].endJump = i + 1;
    } else if (s.op === "WHILE") {
      blockStack.push({ kind: "WHILE", startIdx: i });
    } else if (s.op === "WEND") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "WHILE") {
        return { ok: false, code: "syntax_error", reason: `WEND without matching WHILE at line ${s.line}` };
      }
      blockStack.pop();
      stmts[top.startIdx].endIdx = i;
      stmts[i].startIdx = top.startIdx;
    } else if (s.op === "DO") {
      blockStack.push({ kind: "DO", startIdx: i });
    } else if (s.op === "LOOP") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "DO") {
        return { ok: false, code: "syntax_error", reason: `LOOP without matching DO at line ${s.line}` };
      }
      blockStack.pop();
      stmts[top.startIdx].endIdx = i;
      stmts[i].startIdx = top.startIdx;
    } else if (s.op === "FOR") {
      blockStack.push({ kind: "FOR", startIdx: i });
    } else if (s.op === "NEXT") {
      const top = blockStack[blockStack.length - 1];
      if (!top || top.kind !== "FOR") {
        return { ok: false, code: "syntax_error", reason: `NEXT without matching FOR at line ${s.line}` };
      }
      blockStack.pop();
      stmts[top.startIdx].endIdx = i;
      stmts[i].startIdx = top.startIdx;
    }
  }
  if (blockStack.length > 0) {
    const unclosed = blockStack[blockStack.length - 1];
    return { ok: false, code: "syntax_error", reason: `unclosed ${unclosed.kind} block` };
  }

  return { ok: true, stmts, labels, lineCount: rawLines.length, stmtCount: stmts.length };
}

// ---------- VM Helpers ----------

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

function createLowresNxVm(program, maxFuel) {
  const fb = new Uint8Array(FB_PIXELS);
  const palette = new Uint8Array(DEFAULT_PALETTE);
  const storage = new Uint8Array(STORAGE_BYTES);
  const vars = new Map();
  const varStrByteLen = new Map();
  const arrays = new Map();
  let totalArrayElems = 0;
  let totalVarStrBytes = 0;
  let totalArrayStrBytes = 0;
  let ink = 7;
  let cursorX = 0;
  let cursorY = 0;
  let pc = 0;
  let forStack = [];
  let whileStack = [];
  let doStack = [];
  let gosubStack = [];
  let joyMask = 0;
  let prevJoyMask = 0;
  let frameCount = 0;
  let waitFrames = 0;
  let fuelUsed = 0;
  let halted = false;
  let dirty = true;
  let lastError = null;
  let rngState = 0x243f6a88;
  const audioEvents = [];

  function spendFuel(n = 1) {
    if (!Number.isFinite(n) || n < 0 || fuelUsed + n > maxFuel) {
      throw makeError("fuel_exhausted", `exceeded fuel budget (${maxFuel})`);
    }
    fuelUsed += n;
  }

  function requireFiniteNum(v, msg = "non-finite arithmetic result") {
    if (!Number.isFinite(v)) throw makeError("math_error", msg);
    return v;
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

  function meterStrCmp(l, r) {
    const minLen = Math.min(l.length, r.length);
    if (minLen > 32) spendFuel(Math.ceil(minLen / 64));
  }

  function setVar(name, val) {
    if (typeof val === "number") {
      if (!Number.isFinite(val)) throw makeError("math_error", `non-finite assignment to '${name}'`);
    } else if (typeof val === "string") {
      if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", `string var '${name}' exceeds length cap (${MAX_STRING_LEN})`);
    } else {
      throw makeError("type_error", `invalid value type for '${name}'`);
    }
    const hasPrev = vars.has(name);
    if (!hasPrev && vars.size >= MAX_VARS) {
      throw makeError("memory_limit", `variables exceed entry cap (${MAX_VARS})`);
    }
    const prevBytes = varStrByteLen.get(name) ?? 0;
    let nextBytes = 0;
    if (typeof val === "string") {
      if (val.length > 16) spendFuel(Math.ceil(val.length / 8));
      nextBytes = utf8ByteLength(val);
    }
    const nextTotal = totalVarStrBytes - prevBytes + nextBytes;
    if (nextTotal > MAX_VAR_STR_BYTES) {
      throw makeError("memory_limit", `variable strings exceed byte cap (${MAX_VAR_STR_BYTES})`);
    }
    totalVarStrBytes = nextTotal;
    if (typeof val === "string") varStrByteLen.set(name, nextBytes);
    else varStrByteLen.delete(name);
    vars.set(name, val);
  }

  function resolveArrayFlatIndex(arr, name, rawVals) {
    if (rawVals.length !== arr.dims.length) {
      throw makeError("index_error", `array '${name}' dimension mismatch`);
    }
    if (typeof rawVals[0] !== "number" || !Number.isFinite(rawVals[0])) {
      throw makeError("index_error", `array '${name}' non-numeric subscript`);
    }
    const i0 = Math.trunc(rawVals[0]);
    if (!Number.isInteger(i0) || i0 < 0 || i0 >= arr.dims[0]) {
      throw makeError("index_error", `array '${name}' subscript out of range`);
    }
    if (rawVals.length === 2) {
      if (typeof rawVals[1] !== "number" || !Number.isFinite(rawVals[1])) {
        throw makeError("index_error", `array '${name}' non-numeric subscript`);
      }
      const i1 = Math.trunc(rawVals[1]);
      if (!Number.isInteger(i1) || i1 < 0 || i1 >= arr.dims[1]) {
        throw makeError("index_error", `array '${name}' subscript out of range`);
      }
      return i0 * arr.dims[1] + i1;
    }
    return i0;
  }

  function nextRng() {
    let x = rngState | 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    rngState = x >>> 0;
    return rngState;
  }

  function clampCol(c) {
    const n = toNum(c ?? ink);
    if (!Number.isFinite(n)) return ink & 15;
    return ((Math.trunc(n) % 16) + 16) % 16;
  }

  function setPixelIndex(x, y, c) {
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    const ix = Math.trunc(x);
    const iy = Math.trunc(y);
    if (ix < 0 || ix >= WIDTH || iy < 0 || iy >= HEIGHT) return;
    fb[iy * WIDTH + ix] = c;
    dirty = true;
  }

  function setPixel(x, y, col) {
    const nx = toNum(x);
    const ny = toNum(y);
    const c = clampCol(col);
    setPixelIndex(nx, ny, c);
  }

  function drawLine(x1, y1, x2, y2, col) {
    const nx1 = toNum(x1);
    const ny1 = toNum(y1);
    const nx2 = toNum(x2);
    const ny2 = toNum(y2);
    const c = clampCol(col);
    if (!Number.isFinite(nx1) || !Number.isFinite(ny1) || !Number.isFinite(nx2) || !Number.isFinite(ny2)) return;
    let ax = Math.trunc(nx1);
    let ay = Math.trunc(ny1);
    const bx = Math.trunc(nx2);
    const by = Math.trunc(ny2);
    const steps = Math.min(4096, Math.max(Math.abs(bx - ax), Math.abs(by - ay)) + 1);
    spendFuel(Math.max(1, Math.ceil(steps / 4)));
    if ((ax < 0 && bx < 0) || (ax >= WIDTH && bx >= WIDTH) || (ay < 0 && by < 0) || (ay >= HEIGHT && by >= HEIGHT)) {
      return;
    }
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

  function drawBox(x1, y1, x2, y2, col, fill) {
    const nx1 = toNum(x1);
    const ny1 = toNum(y1);
    const nx2 = toNum(x2);
    const ny2 = toNum(y2);
    const c = clampCol(col);
    if (!Number.isFinite(nx1) || !Number.isFinite(ny1) || !Number.isFinite(nx2) || !Number.isFinite(ny2)) return;
    const ax = Math.trunc(Math.min(nx1, nx2));
    const ay = Math.trunc(Math.min(ny1, ny2));
    const bx = Math.trunc(Math.max(nx1, nx2));
    const by = Math.trunc(Math.max(ny1, ny2));
    if (fill) {
      const sx = Math.max(0, ax);
      const sy = Math.max(0, ay);
      const ex = Math.min(WIDTH - 1, bx);
      const ey = Math.min(HEIGHT - 1, by);
      const cw = ex - sx + 1;
      const ch = ey - sy + 1;
      if (cw <= 0 || ch <= 0) {
        spendFuel(1);
        return;
      }
      spendFuel(Math.max(1, Math.ceil((cw * ch) / 8)));
      for (let py = sy; py <= ey; py++) {
        const row = py * WIDTH;
        for (let px = sx; px <= ex; px++) fb[row + px] = c;
      }
      dirty = true;
    } else {
      const hx0 = Math.max(0, ax);
      const hx1 = Math.min(WIDTH - 1, bx);
      const vy0 = Math.max(0, ay);
      const vy1 = Math.min(HEIGHT - 1, by);
      const hSpan = Math.min(4096, bx - ax + 1);
      const vSpan = Math.min(4096, by - ay + 1);
      spendFuel(Math.max(1, Math.ceil((2 * hSpan + 2 * vSpan) / 4)));
      if (ay >= 0 && ay < HEIGHT && hx0 <= hx1) {
        const row = ay * WIDTH;
        for (let px = hx0; px <= hx1; px++) fb[row + px] = c;
        dirty = true;
      }
      if (by >= 0 && by < HEIGHT && hx0 <= hx1) {
        const row = by * WIDTH;
        for (let px = hx0; px <= hx1; px++) fb[row + px] = c;
        dirty = true;
      }
      if (ax >= 0 && ax < WIDTH && vy0 <= vy1) {
        for (let py = vy0; py <= vy1; py++) fb[py * WIDTH + ax] = c;
        dirty = true;
      }
      if (bx >= 0 && bx < WIDTH && vy0 <= vy1) {
        for (let py = vy0; py <= vy1; py++) fb[py * WIDTH + bx] = c;
        dirty = true;
      }
    }
  }

  function drawText(x, y, s, col) {
    const nx = toNum(x);
    const ny = toNum(y);
    const c = clampCol(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) return;
    const str = String(s);
    spendFuel(Math.max(1, Math.ceil(str.length * 2)));
    let cx = Math.trunc(nx);
    const cy = Math.trunc(ny);
    if (cy + 6 <= 0 || cy >= HEIGHT) return;
    for (let k = 0; k < str.length; k++) {
      if (cx >= WIDTH) break;
      if (cx + 3 >= 0) {
        let code = str.charCodeAt(k);
        if (code >= 0x61 && code <= 0x7a) code -= 0x20;
        const glyph = FONT_4X6[code] || FONT_4X6[0x20];
        for (let ry = 0; ry < 6; ry++) {
          const row = glyph[ry];
          for (let rx = 0; rx < 3; rx++) {
            if (row & (4 >> rx)) setPixelIndex(cx + rx, cy + ry, c);
          }
        }
      }
      cx += 4;
    }
  }

  function evalCall(name, args) {
    const vals = args.map(evalExpr);
    switch (name) {
      case "JOY": return Math.trunc(toNum(vals[0] ?? 0)) === 0 ? joyMask : 0;
      case "UP": return Math.trunc(toNum(vals[0] ?? 0)) === 0 && (joyMask & BTN_UP) ? 1 : 0;
      case "DOWN": return Math.trunc(toNum(vals[0] ?? 0)) === 0 && (joyMask & BTN_DOWN) ? 1 : 0;
      case "LEFT": return Math.trunc(toNum(vals[0] ?? 0)) === 0 && (joyMask & BTN_LEFT) ? 1 : 0;
      case "RIGHT": return Math.trunc(toNum(vals[0] ?? 0)) === 0 && (joyMask & BTN_RIGHT) ? 1 : 0;
      case "BUTTON": {
        const pad = Math.trunc(toNum(vals[0] ?? 0));
        const b = Math.trunc(toNum(vals[1] ?? 0));
        if (pad !== 0) return 0;
        const bit = b === 0 ? BTN_A : b === 1 ? BTN_B : 0;
        return (joyMask & bit) ? 1 : 0;
      }
      case "BUTTON TAP":
      case "BUTTONTAP": {
        const pad = Math.trunc(toNum(vals[0] ?? 0));
        const b = Math.trunc(toNum(vals[1] ?? 0));
        if (pad !== 0) return 0;
        const bit = b === 0 ? BTN_A : b === 1 ? BTN_B : 0;
        return ((joyMask & bit) && !(prevJoyMask & bit)) ? 1 : 0;
      }
      case "PEEK": {
        const addr = Math.trunc(toNum(vals[0] ?? 0));
        return addr >= 0 && addr < STORAGE_BYTES ? storage[addr] : 0;
      }
      case "ABS": return requireFiniteNum(Math.abs(toNum(vals[0] ?? 0)));
      case "INT": return requireFiniteNum(Math.floor(toNum(vals[0] ?? 0)));
      case "SGN": {
        const v = requireFiniteNum(toNum(vals[0] ?? 0));
        return v > 0 ? 1 : v < 0 ? -1 : 0;
      }
      case "SQR": {
        const v = toNum(vals[0] ?? 0);
        if (!Number.isFinite(v) || v < 0) throw makeError("value_error", "SQR domain error");
        return Math.sqrt(v);
      }
      case "SIN": return requireFiniteNum(Math.sin(toNum(vals[0] ?? 0)));
      case "COS": return requireFiniteNum(Math.cos(toNum(vals[0] ?? 0)));
      case "TAN": return requireFiniteNum(Math.tan(toNum(vals[0] ?? 0)));
      case "MIN": return requireFiniteNum(Math.min(toNum(vals[0] ?? 0), toNum(vals[1] ?? 0)));
      case "MAX": return requireFiniteNum(Math.max(toNum(vals[0] ?? 0), toNum(vals[1] ?? 0)));
      case "LEN": return String(vals[0] ?? "").length;
      case "MID$": {
        const s = String(vals[0] ?? "");
        const start = Math.max(1, Math.trunc(toNum(vals[1] ?? 1))) - 1;
        const len = vals.length >= 3 ? Math.max(0, Math.trunc(toNum(vals[2]))) : s.length;
        const out = s.slice(start, start + len);
        if (out.length > 32) spendFuel(Math.ceil(out.length / 32));
        return out;
      }
      case "LEFT$": {
        const out = String(vals[0] ?? "").slice(0, Math.max(0, Math.trunc(toNum(vals[1] ?? 0))));
        if (out.length > 32) spendFuel(Math.ceil(out.length / 32));
        return out;
      }
      case "RIGHT$": {
        const s = String(vals[0] ?? "");
        const n = Math.max(0, Math.trunc(toNum(vals[1] ?? 0)));
        const out = n === 0 ? "" : s.slice(-n);
        if (out.length > 32) spendFuel(Math.ceil(out.length / 32));
        return out;
      }
      case "STR$": return String(vals[0] ?? "");
      case "VAL": {
        const v = toNum(vals[0]);
        return Number.isFinite(v) ? v : 0;
      }
      case "ASC": {
        const s = String(vals[0] ?? "");
        return s.length > 0 ? s.charCodeAt(0) : 0;
      }
      case "CHR$": return String.fromCharCode(Math.trunc(toNum(vals[0] ?? 0)) & 0x7f);
      case "TIMER": return frameCount;
      case "RND": {
        const n = Math.trunc(toNum(vals[0] ?? 1));
        if (!Number.isFinite(n) || n <= 0) return nextRng() / 0x100000000;
        return nextRng() % (n + 1);
      }
      default: {
        // Array read!
        const arr = arrays.get(name);
        if (!arr) throw makeError("undefined_symbol", `unknown function or array '${name}'`);
        const flat = resolveArrayFlatIndex(arr, name, vals);
        return arr.data[flat];
      }
    }
  }

  function evalExpr(node) {
    spendFuel(1);
    switch (node.type) {
      case "Lit": return node.value;
      case "Var":
        if (node.name === "TIMER") return frameCount;
        if (node.name === "PI") return Math.PI;
        if (vars.has(node.name)) return vars.get(node.name);
        return node.name.endsWith("$") ? "" : 0;
      case "Unary": {
        const v = evalExpr(node.arg);
        if (node.op === "-") return requireFiniteNum(-toNum(v));
        if (node.op === "+") return requireFiniteNum(+toNum(v));
        if (node.op === "NOT") return toNum(v) === 0 ? 1 : 0;
        throw makeError("runtime_error", `unknown unary op '${node.op}'`);
      }
      case "Bin": {
        const l = evalExpr(node.left);
        const r = evalExpr(node.right);
        switch (node.op) {
          case "+":
            if (typeof l === "string" || typeof r === "string") {
              const s = String(l) + String(r);
              if (s.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
              if (s.length > 32) spendFuel(Math.ceil(s.length / 32));
              return s;
            }
            return requireFiniteNum(toNum(l) + toNum(r));
          case "-": return requireFiniteNum(toNum(l) - toNum(r));
          case "*": return requireFiniteNum(toNum(l) * toNum(r));
          case "/": {
            const d = toNum(r);
            if (d === 0) throw makeError("division_by_zero", "division by zero");
            return requireFiniteNum(toNum(l) / d);
          }
          case "\\": {
            const d = Math.trunc(toNum(r));
            if (d === 0) throw makeError("division_by_zero", "integer division by zero");
            return requireFiniteNum(Math.trunc(Math.trunc(toNum(l)) / d));
          }
          case "MOD": {
            const d = toNum(r);
            if (d === 0) throw makeError("division_by_zero", "MOD by zero");
            return requireFiniteNum(((toNum(l) % d) + d) % d);
          }
          case "^": {
            return requireFiniteNum(Math.pow(toNum(l), toNum(r)), "exponent overflow");
          }
          case "=":
            if (typeof l === "string" && typeof r === "string") meterStrCmp(l, r);
            return l === r ? 1 : 0;
          case "<>":
            if (typeof l === "string" && typeof r === "string") meterStrCmp(l, r);
            return l !== r ? 1 : 0;
          case "<":
          case "<=":
          case ">":
          case ">=": {
            let a = l;
            let b = r;
            if (typeof l === "string" && typeof r === "string") {
              meterStrCmp(l, r);
            } else {
              a = toNum(l);
              b = toNum(r);
            }
            if (node.op === "<") return a < b ? 1 : 0;
            if (node.op === "<=") return a <= b ? 1 : 0;
            if (node.op === ">") return a > b ? 1 : 0;
            return a >= b ? 1 : 0;
          }
          case "AND": return (Math.trunc(requireFiniteNum(toNum(l))) | 0) & (Math.trunc(requireFiniteNum(toNum(r))) | 0);
          case "OR": return (Math.trunc(requireFiniteNum(toNum(l))) | 0) | (Math.trunc(requireFiniteNum(toNum(r))) | 0);
          case "XOR": return (Math.trunc(requireFiniteNum(toNum(l))) | 0) ^ (Math.trunc(requireFiniteNum(toNum(r))) | 0);
          default: throw makeError("runtime_error", `unknown op '${node.op}'`);
        }
      }
      case "Call":
        return evalCall(node.name, node.args);
      default:
        throw makeError("runtime_error", `unsupported expr '${node.type}'`);
    }
  }

  function execStmt(s) {
    switch (s.op) {
      case "CLS": {
        spendFuel(Math.max(1, Math.ceil(FB_PIXELS / 64)));
        const c = s.args.length > 0 ? clampCol(evalExpr(s.args[0])) : 0;
        fb.fill(c);
        cursorX = 0;
        cursorY = 0;
        dirty = true;
        pc++;
        return false;
      }
      case "PAL": {
        const vals = s.args.map(evalExpr);
        const idx = clampCol(vals[0]);
        palette[idx * 3] = Math.max(0, Math.min(255, Math.trunc(toNum(vals[1] ?? 0))));
        palette[idx * 3 + 1] = Math.max(0, Math.min(255, Math.trunc(toNum(vals[2] ?? 0))));
        palette[idx * 3 + 2] = Math.max(0, Math.min(255, Math.trunc(toNum(vals[3] ?? 0))));
        dirty = true;
        pc++;
        return false;
      }
      case "INK":
        if (s.args.length > 0) ink = clampCol(evalExpr(s.args[0]));
        pc++;
        return false;
      case "PLOT": {
        const vals = s.args.map(evalExpr);
        setPixel(vals[0], vals[1], vals.length >= 3 ? vals[2] : ink);
        pc++;
        return false;
      }
      case "LINE": {
        const vals = s.args.map(evalExpr);
        drawLine(vals[0], vals[1], vals[2], vals[3], vals.length >= 5 ? vals[4] : ink);
        pc++;
        return false;
      }
      case "BOX": {
        const vals = s.args.map(evalExpr);
        drawBox(vals[0], vals[1], vals[2], vals[3], vals.length >= 5 ? vals[4] : ink, false);
        pc++;
        return false;
      }
      case "BOXF": {
        const vals = s.args.map(evalExpr);
        drawBox(vals[0], vals[1], vals[2], vals[3], vals.length >= 5 ? vals[4] : ink, true);
        pc++;
        return false;
      }
      case "TEXT": {
        const vals = s.args.map(evalExpr);
        drawText(vals[0], vals[1], vals[2] ?? "", vals.length >= 4 ? vals[3] : ink);
        pc++;
        return false;
      }
      case "LOCATE": {
        const vals = s.args.map(evalExpr);
        const lx = toNum(vals[0] ?? 0);
        const ly = toNum(vals[1] ?? 0);
        cursorX = Number.isFinite(lx) ? Math.max(0, Math.min(MAX_CURSOR_X, Math.trunc(lx))) : 0;
        cursorY = Number.isFinite(ly) ? Math.max(0, Math.min(MAX_CURSOR_Y, Math.trunc(ly))) : 0;
        pc++;
        return false;
      }
      case "PRINT": {
        const txt = s.args.map((a) => String(evalExpr(a))).join(" ");
        drawText(cursorX * 4, cursorY * 6, txt, ink);
        cursorX = 0;
        cursorY = (cursorY + 1) % Math.floor(HEIGHT / 6);
        pc++;
        return false;
      }
      case "POKE": {
        const vals = s.args.map(evalExpr);
        const addr = Math.trunc(toNum(vals[0] ?? 0));
        if (addr >= 0 && addr < STORAGE_BYTES) storage[addr] = Math.trunc(toNum(vals[1] ?? 0)) & 0xff;
        pc++;
        return false;
      }
      case "PLAY": {
        const vals = s.args.map(evalExpr);
        if (audioEvents.length < MAX_AUDIO_EVENTS) {
          const voice = toNum(vals[0] ?? 0);
          const pitch = toNum(vals[1] ?? 0);
          audioEvents.push({
            kind: "play",
            voice: Number.isFinite(voice) ? Math.trunc(voice) : 0,
            pitch: Number.isFinite(pitch) ? Math.trunc(pitch) : 0,
            frame: frameCount,
            muted: true,
          });
        }
        pc++;
        return false;
      }
      case "WAIT_VBL":
        pc++;
        waitFrames = Math.max(0, (s.frames ?? 1) - 1);
        return true; // yield frame cleanly!
      case "END":
        halted = true;
        return true;
      case "GOTO":
        pc = program.labels.get(s.label);
        return false;
      case "GOSUB":
        if (gosubStack.length >= MAX_GOSUB_DEPTH) {
          throw makeError("stack_overflow", `GOSUB stack depth exceeded (${MAX_GOSUB_DEPTH})`);
        }
        gosubStack.push(pc + 1);
        pc = program.labels.get(s.label);
        return false;
      case "RETURN":
        if (gosubStack.length === 0) throw makeError("stack_underflow", "RETURN without GOSUB");
        pc = gosubStack.pop();
        return false;
      case "DIM": {
        for (const decl of s.decls) {
          const dims = decl.dims.map((d) => {
            const raw = evalExpr(d);
            if (typeof raw !== "number" || !Number.isFinite(raw)) {
              throw makeError("memory_limit", `DIM '${decl.name}' non-finite bound`);
            }
            return Math.trunc(raw) + 1;
          });
          if (dims.some((d) => !Number.isInteger(d) || d < 1 || d > MAX_TOTAL_ARRAY_ELEMS)) {
            throw makeError("memory_limit", `DIM '${decl.name}' out of bounds`);
          }
          const size = dims.reduce((a, b) => a * b, 1);
          const prev = arrays.get(decl.name);
          const nextTotal = totalArrayElems - (prev ? prev.data.length : 0) + size;
          if (!Number.isFinite(size) || size > MAX_TOTAL_ARRAY_ELEMS || nextTotal > MAX_TOTAL_ARRAY_ELEMS) {
            throw makeError("memory_limit", `DIM '${decl.name}' exceeds ${MAX_TOTAL_ARRAY_ELEMS} total element cap`);
          }
          spendFuel(Math.max(1, Math.ceil(size / 8)));
          if (prev && prev.isStr) totalArrayStrBytes -= prev.strBytes;
          totalArrayElems = nextTotal;
          const isStr = decl.name.endsWith("$");
          arrays.set(decl.name, {
            dims,
            isStr,
            data: new Array(size).fill(isStr ? "" : 0),
            elemBytes: isStr ? new Uint16Array(size) : null,
            strBytes: 0,
          });
        }
        pc++;
        return false;
      }
      case "ASSIGN": {
        const val = evalExpr(s.value);
        if (s.indices === null) {
          setVar(s.name, val);
        } else {
          const arr = arrays.get(s.name);
          if (!arr) throw makeError("undefined_symbol", `undeclared array '${s.name}'`);
          const rawIdxs = s.indices.map(evalExpr);
          const flat = resolveArrayFlatIndex(arr, s.name, rawIdxs);
          if (arr.isStr) {
            if (typeof val !== "string") {
              throw makeError("type_error", `string array '${s.name}' requires string element`);
            }
            if (val.length > MAX_STRING_LEN) {
              throw makeError("memory_limit", `string array '${s.name}' element exceeds length cap (${MAX_STRING_LEN})`);
            }
            if (val.length > 16) spendFuel(Math.ceil(val.length / 8));
            const prevBytes = arr.elemBytes[flat];
            const nextBytes = utf8ByteLength(val);
            const nextArrTotal = totalArrayStrBytes - prevBytes + nextBytes;
            if (nextArrTotal > MAX_ARRAY_STR_BYTES) {
              throw makeError("memory_limit", `array strings exceed byte cap (${MAX_ARRAY_STR_BYTES})`);
            }
            totalArrayStrBytes = nextArrTotal;
            arr.strBytes = arr.strBytes - prevBytes + nextBytes;
            arr.elemBytes[flat] = nextBytes;
          } else {
            if (typeof val !== "number" || !Number.isFinite(val)) {
              throw makeError("type_error", `numeric array '${s.name}' requires finite number`);
            }
          }
          arr.data[flat] = val;
        }
        pc++;
        return false;
      }
      case "IF_INLINE": {
        const cond = toNum(evalExpr(s.cond)) !== 0;
        if (cond) return execStmt(s.thenStmt);
        if (s.elseStmt) return execStmt(s.elseStmt);
        pc++;
        return false;
      }
      case "IF_BLOCK":
        pc = toNum(evalExpr(s.cond)) !== 0 ? pc + 1 : s.falseJump;
        return false;
      case "ELSEIF":
        if (s.endJump !== undefined && pc > 0) {
          // Arriving sequentially from a true branch skips to END IF.
          pc = s.endJump;
        } else {
          pc = toNum(evalExpr(s.cond)) !== 0 ? pc + 1 : s.falseJump;
        }
        return false;
      case "ELSE":
        pc = s.endJump;
        return false;
      case "ENDIF":
        pc++;
        return false;
      case "FOR": {
        const start = requireFiniteNum(toNum(evalExpr(s.start)), "non-finite FOR start");
        const stop = requireFiniteNum(toNum(evalExpr(s.stop)), "non-finite FOR stop");
        const step = s.step ? requireFiniteNum(toNum(evalExpr(s.step)), "non-finite FOR step") : 1;
        if (step === 0) throw makeError("value_error", "FOR STEP cannot be zero");
        setVar(s.varName, start);
        if ((step > 0 && start > stop) || (step < 0 && start < stop)) {
          pc = s.endIdx + 1;
        } else {
          if (forStack.length >= MAX_LOOP_DEPTH) throw makeError("stack_overflow", "FOR nesting too deep");
          forStack.push({ varName: s.varName, stop, step, startIdx: pc, endIdx: s.endIdx });
          pc++;
        }
        return false;
      }
      case "NEXT": {
        if (forStack.length === 0) throw makeError("syntax_error", "NEXT without active FOR");
        const top = forStack[forStack.length - 1];
        if (s.varName !== null && s.varName !== top.varName) {
          throw makeError("next_mismatch", `NEXT ${s.varName} does not match active FOR ${top.varName}`);
        }
        const nextVal = requireFiniteNum(toNum(vars.get(top.varName) ?? 0) + top.step, "non-finite FOR increment");
        setVar(top.varName, nextVal);
        if ((top.step > 0 && nextVal <= top.stop) || (top.step < 0 && nextVal >= top.stop)) {
          pc = top.startIdx + 1;
        } else {
          forStack.pop();
          pc++;
        }
        return false;
      }
      case "WHILE": {
        if (toNum(evalExpr(s.cond)) === 0) {
          pc = s.endIdx + 1;
        } else {
          if (whileStack.length >= MAX_LOOP_DEPTH) throw makeError("stack_overflow", "WHILE nesting too deep");
          whileStack.push({ startIdx: pc, endIdx: s.endIdx });
          pc++;
        }
        return false;
      }
      case "WEND": {
        if (whileStack.length === 0) throw makeError("syntax_error", "WEND without active WHILE");
        const top = whileStack.pop();
        pc = top.startIdx;
        return false;
      }
      case "DO": {
        if (s.kind === "WHILE" && toNum(evalExpr(s.cond)) === 0) {
          pc = s.endIdx + 1;
        } else if (s.kind === "UNTIL" && toNum(evalExpr(s.cond)) !== 0) {
          pc = s.endIdx + 1;
        } else {
          if (doStack.length >= MAX_LOOP_DEPTH) throw makeError("stack_overflow", "DO nesting too deep");
          doStack.push({ startIdx: pc, endIdx: s.endIdx });
          pc++;
        }
        return false;
      }
      case "LOOP": {
        if (doStack.length === 0) throw makeError("syntax_error", "LOOP without active DO");
        const top = doStack.pop();
        if (s.kind === "WHILE" && toNum(evalExpr(s.cond)) === 0) pc++;
        else if (s.kind === "UNTIL" && toNum(evalExpr(s.cond)) !== 0) pc++;
        else pc = top.startIdx;
        return false;
      }
      case "EXIT": {
        if (s.target === "FOR") {
          if (forStack.length === 0) throw makeError("syntax_error", "EXIT FOR outside loop");
          pc = forStack.pop().endIdx + 1;
        } else if (s.target === "WHILE") {
          if (whileStack.length === 0) throw makeError("syntax_error", "EXIT WHILE outside loop");
          pc = whileStack.pop().endIdx + 1;
        } else if (s.target === "DO") {
          if (doStack.length === 0) throw makeError("syntax_error", "EXIT DO outside loop");
          pc = doStack.pop().endIdx + 1;
        }
        return false;
      }
      default:
        throw makeError("runtime_error", `unsupported stmt '${s.op}'`);
    }
  }

  // Handle ELSEIF arriving cleanly from a previous true branch vs from falseJump.
  function execStep() {
    const s = program.stmts[pc];
    if (s.op === "ELSEIF") {
      // Check if previous executed statement was falseJump pointing here — handled below!
      pc = s.endJump;
      return false;
    }
    if (s.op === "IF_BLOCK") {
      const cond = toNum(evalExpr(s.cond)) !== 0;
      if (cond) {
        pc++;
        return false;
      }
      let target = s.falseJump;
      while (target < program.stmts.length && program.stmts[target].op === "ELSEIF") {
        const br = program.stmts[target];
        if (toNum(evalExpr(br.cond)) !== 0) {
          pc = target + 1;
          return false;
        }
        target = br.falseJump;
      }
      pc = target;
      return false;
    }
    return execStmt(s);
  }

  function stepFrame() {
    if (halted) return { ok: false, ran: false, code: lastError || "halted" };
    if (waitFrames > 0) {
      waitFrames -= 1;
      frameCount += 1;
      prevJoyMask = joyMask;
      return { ok: true, ran: true, frameCount, frameDirty: dirty };
    }
    fuelUsed = 0;
    try {
      while (pc >= 0 && pc < program.stmts.length) {
        spendFuel(1);
        const yielded = execStep();
        if (yielded) break;
      }
      if (waitFrames === 0 && pc >= program.stmts.length) halted = true;
      frameCount += 1;
      prevJoyMask = joyMask;
      return { ok: true, ran: true, frameCount, frameDirty: dirty };
    } catch (err) {
      halted = true;
      lastError = err.code || "runtime_error";
      return { ok: false, ran: false, code: lastError, reason: err.message };
    }
  }

  function serializeState() {
    return {
      fbBase64: base64FromBytes(fb),
      paletteBase64: base64FromBytes(palette),
      storageBase64: base64FromBytes(storage),
      vars: [...vars.entries()],
      arrays: [...arrays.entries()].map(([k, v]) => [k, { dims: [...v.dims], isStr: v.isStr, data: [...v.data] }]),
      ink,
      cursorX,
      cursorY,
      pc,
      forStack: forStack.map((f) => ({ ...f })),
      whileStack: whileStack.map((w) => ({ ...w })),
      doStack: doStack.map((d) => ({ ...d })),
      gosubStack: [...gosubStack],
      joyMask,
      prevJoyMask,
      frameCount,
      waitFrames,
      halted,
      rngState,
      audioEvents: audioEvents.map((e) => ({ ...e })),
    };
  }

  function restoreState(s) {
    if (!s || typeof s !== "object") return { ok: false, code: "invalid_payload", reason: "missing vm state" };
    if (!Number.isInteger(s.pc) || s.pc < 0 || s.pc > program.stmts.length) {
      return { ok: false, code: "invalid_payload", reason: "pc out of range in save" };
    }
    if (!Number.isInteger(s.frameCount) || s.frameCount < 0) {
      return { ok: false, code: "invalid_payload", reason: "invalid frameCount in save" };
    }
    if (!Array.isArray(s.vars) || !Array.isArray(s.arrays) || !Array.isArray(s.gosubStack)) {
      return { ok: false, code: "invalid_payload", reason: "invalid vars/arrays/stack in save" };
    }
    if (s.vars.length > MAX_VARS) {
      return { ok: false, code: "memory_limit", reason: `restored vars exceed entry cap (${MAX_VARS})` };
    }
    if (s.waitFrames !== undefined &&
        (!Number.isInteger(s.waitFrames) || s.waitFrames < 0 || s.waitFrames > MAX_WAIT_FRAMES)) {
      return { ok: false, code: "invalid_payload", reason: "invalid waitFrames in save" };
    }
    if (!Number.isInteger(s.cursorX) || s.cursorX < 0 || s.cursorX > MAX_CURSOR_X ||
        !Number.isInteger(s.cursorY) || s.cursorY < 0 || s.cursorY > MAX_CURSOR_Y) {
      return { ok: false, code: "invalid_payload", reason: "cursor out of range in save" };
    }
    if (s.gosubStack.length > MAX_GOSUB_DEPTH) {
      return { ok: false, code: "stack_overflow", reason: "gosubStack exceeds limit in save" };
    }
    if (s.ink !== undefined && (!Number.isInteger(s.ink) || s.ink < 0 || s.ink > 15)) {
      return { ok: false, code: "invalid_payload", reason: "invalid ink in save" };
    }
    if (s.joyMask !== undefined && (!Number.isInteger(s.joyMask) || s.joyMask < 0 || s.joyMask > 0xff)) {
      return { ok: false, code: "invalid_payload", reason: "invalid joyMask in save" };
    }
    if (s.prevJoyMask !== undefined && (!Number.isInteger(s.prevJoyMask) || s.prevJoyMask < 0 || s.prevJoyMask > 0xff)) {
      return { ok: false, code: "invalid_payload", reason: "invalid prevJoyMask in save" };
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
          if (k !== "kind" && k !== "voice" && k !== "pitch" && k !== "frame" && k !== "muted") {
            return { ok: false, code: "invalid_payload", reason: `unexpected audioEvent field '${k}' in save` };
          }
        }
        if (
          ev.kind !== "play" ||
          !Number.isInteger(ev.voice) ||
          !Number.isInteger(ev.pitch) ||
          !Number.isInteger(ev.frame) || ev.frame < 0 ||
          (ev.muted !== undefined && typeof ev.muted !== "boolean")
        ) {
          return { ok: false, code: "invalid_payload", reason: "malformed audioEvent entry in save" };
        }
        nextAudioEvents.push({
          kind: "play",
          voice: ev.voice,
          pitch: ev.pitch,
          frame: ev.frame,
          muted: true,
        });
      }
    }
    let nextFb, nextPal, nextStorage;
    try {
      nextFb = bytesFromBase64(s.fbBase64);
      nextPal = bytesFromBase64(s.paletteBase64);
      nextStorage = bytesFromBase64(s.storageBase64);
    } catch {
      return { ok: false, code: "invalid_payload", reason: "corrupt base64 in save" };
    }
    if (nextFb.length !== FB_PIXELS || nextPal.length !== 48 || nextStorage.length !== STORAGE_BYTES) {
      return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
    }
    for (let i = 0; i < nextFb.length; i++) {
      if (nextFb[i] >= 16) {
        return { ok: false, code: "invalid_payload", reason: "framebuffer pixel index out of 0..15 range in save" };
      }
    }
    const nextVars = new Map();
    const nextVarStrByteLen = new Map();
    let nextVarStrBytes = 0;
    for (const pair of s.vars) {
      if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
        return { ok: false, code: "invalid_payload", reason: "invalid var entry in save" };
      }
      if (nextVars.has(pair[0])) {
        return { ok: false, code: "invalid_payload", reason: `duplicate variable '${pair[0]}' in save` };
      }
      const v = pair[1];
      if (typeof v === "number") {
        if (!Number.isFinite(v)) {
          return { ok: false, code: "invalid_payload", reason: "non-finite var in save" };
        }
      } else if (typeof v === "string") {
        if (v.length > MAX_STRING_LEN) {
          return { ok: false, code: "invalid_payload", reason: "string var exceeds length cap in save" };
        }
        const b = utf8ByteLength(v);
        nextVarStrBytes += b;
        if (nextVarStrBytes > MAX_VAR_STR_BYTES) {
          return { ok: false, code: "memory_limit", reason: `restored var strings exceed byte cap (${MAX_VAR_STR_BYTES})` };
        }
        nextVarStrByteLen.set(pair[0], b);
      } else {
        return { ok: false, code: "invalid_payload", reason: "invalid var type in save" };
      }
      nextVars.set(pair[0], v);
    }
    const nextArrays = new Map();
    let nextTotal = 0;
    let nextArrayStrBytes = 0;
    for (const pair of s.arrays) {
      if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN || !pair[1] || typeof pair[1] !== "object") {
        return { ok: false, code: "invalid_payload", reason: "invalid array entry in save" };
      }
      if (nextArrays.has(pair[0])) {
        return { ok: false, code: "invalid_payload", reason: `duplicate array '${pair[0]}' in save` };
      }
      const { dims, isStr, data } = pair[1];
      if (typeof isStr !== "boolean" || isStr !== pair[0].endsWith("$")) {
        return { ok: false, code: "invalid_payload", reason: `array '${pair[0]}' isStr mismatch in save` };
      }
      if (!Array.isArray(dims) || dims.length < 1 || dims.length > 2 || !Array.isArray(data)) {
        return { ok: false, code: "invalid_payload", reason: "invalid array shape in save" };
      }
      if (!dims.every((d) => Number.isInteger(d) && d >= 1 && d <= MAX_TOTAL_ARRAY_ELEMS)) {
        return { ok: false, code: "invalid_payload", reason: "invalid array dimensions in save" };
      }
      const expectedLen = dims.reduce((a, b) => a * b, 1);
      if (!Number.isInteger(expectedLen) || !Number.isFinite(expectedLen) || expectedLen > MAX_TOTAL_ARRAY_ELEMS || expectedLen !== data.length) {
        return { ok: false, code: "invalid_payload_size", reason: "array data length mismatch in save" };
      }
      let arrStrBytes = 0;
      const elemBytes = isStr ? new Uint16Array(expectedLen) : null;
      for (let i = 0; i < data.length; i++) {
        const el = data[i];
        if (isStr) {
          if (typeof el !== "string" || el.length > MAX_STRING_LEN) {
            return { ok: false, code: "invalid_payload", reason: "invalid string array element in save" };
          }
          const b = utf8ByteLength(el);
          elemBytes[i] = b;
          arrStrBytes += b;
          nextArrayStrBytes += b;
          if (nextArrayStrBytes > MAX_ARRAY_STR_BYTES) {
            return { ok: false, code: "memory_limit", reason: `restored array strings exceed byte cap (${MAX_ARRAY_STR_BYTES})` };
          }
        } else {
          if (typeof el !== "number" || !Number.isFinite(el)) {
            return { ok: false, code: "invalid_payload", reason: "invalid numeric array element in save" };
          }
        }
      }
      nextTotal += expectedLen;
      if (nextTotal > MAX_TOTAL_ARRAY_ELEMS) {
        return { ok: false, code: "memory_limit", reason: "restored arrays exceed element cap" };
      }
      nextArrays.set(pair[0], { dims: [...dims], isStr, data: [...data], elemBytes, strBytes: arrStrBytes });
    }

    const nextForStack = [];
    if (!Array.isArray(s.forStack) || s.forStack.length > MAX_LOOP_DEPTH) {
      return { ok: false, code: "invalid_payload", reason: "invalid forStack in save" };
    }
    for (const f of s.forStack) {
      if (!f || typeof f !== "object" || typeof f.varName !== "string" || f.varName.length === 0 || f.varName.length > MAX_STRING_LEN ||
          typeof f.stop !== "number" || !Number.isFinite(f.stop) ||
          typeof f.step !== "number" || !Number.isFinite(f.step) || f.step === 0 ||
          !Number.isInteger(f.startIdx) || f.startIdx < 0 || f.startIdx >= program.stmts.length ||
          !Number.isInteger(f.endIdx) || f.endIdx < 0 || f.endIdx >= program.stmts.length ||
          f.startIdx > f.endIdx) {
        return { ok: false, code: "invalid_payload", reason: "invalid forStack frame in save" };
      }
      nextForStack.push({ varName: f.varName, stop: f.stop, step: f.step, startIdx: f.startIdx, endIdx: f.endIdx });
    }

    const nextWhileStack = [];
    if (!Array.isArray(s.whileStack) || s.whileStack.length > MAX_LOOP_DEPTH) {
      return { ok: false, code: "invalid_payload", reason: "invalid whileStack in save" };
    }
    for (const w of s.whileStack) {
      if (!w || typeof w !== "object" ||
          !Number.isInteger(w.startIdx) || w.startIdx < 0 || w.startIdx >= program.stmts.length ||
          !Number.isInteger(w.endIdx) || w.endIdx < 0 || w.endIdx >= program.stmts.length ||
          w.startIdx > w.endIdx) {
        return { ok: false, code: "invalid_payload", reason: "invalid whileStack frame in save" };
      }
      nextWhileStack.push({ startIdx: w.startIdx, endIdx: w.endIdx });
    }

    const nextDoStack = [];
    if (!Array.isArray(s.doStack) || s.doStack.length > MAX_LOOP_DEPTH) {
      return { ok: false, code: "invalid_payload", reason: "invalid doStack in save" };
    }
    for (const d of s.doStack) {
      if (!d || typeof d !== "object" ||
          !Number.isInteger(d.startIdx) || d.startIdx < 0 || d.startIdx >= program.stmts.length ||
          !Number.isInteger(d.endIdx) || d.endIdx < 0 || d.endIdx >= program.stmts.length ||
          d.startIdx > d.endIdx) {
        return { ok: false, code: "invalid_payload", reason: "invalid doStack frame in save" };
      }
      nextDoStack.push({ startIdx: d.startIdx, endIdx: d.endIdx });
    }

    const nextGosubStack = [];
    for (const g of s.gosubStack) {
      if (!Number.isInteger(g) || g < 0 || g > program.stmts.length) {
        return { ok: false, code: "invalid_payload", reason: "gosubStack return pc out of range in save" };
      }
      nextGosubStack.push(g);
    }

    // Atomic commit.
    fb.set(nextFb);
    palette.set(nextPal);
    storage.set(nextStorage);
    vars.clear();
    for (const [k, v] of nextVars.entries()) vars.set(k, v);
    varStrByteLen.clear();
    for (const [k, b] of nextVarStrByteLen.entries()) varStrByteLen.set(k, b);
    arrays.clear();
    for (const [k, v] of nextArrays.entries()) arrays.set(k, v);
    totalArrayElems = nextTotal;
    totalVarStrBytes = nextVarStrBytes;
    totalArrayStrBytes = nextArrayStrBytes;
    ink = s.ink !== undefined ? s.ink : 7;
    cursorX = s.cursorX;
    cursorY = s.cursorY;
    pc = s.pc;
    forStack = nextForStack;
    whileStack = nextWhileStack;
    doStack = nextDoStack;
    gosubStack = nextGosubStack;
    joyMask = s.joyMask !== undefined ? s.joyMask : 0;
    prevJoyMask = s.prevJoyMask !== undefined ? s.prevJoyMask : 0;
    frameCount = s.frameCount;
    waitFrames = s.waitFrames ?? 0;
    halted = s.halted ?? false;
    rngState = s.rngState !== undefined ? (s.rngState >>> 0) : 0x243f6a88;
    audioEvents.length = 0;
    for (const ev of nextAudioEvents) audioEvents.push(ev);
    dirty = true;
    lastError = null;
    return { ok: true };
  }

  return {
    getRgba() {
      const rgba = new Uint8Array(FB_PIXELS * 4);
      for (let i = 0; i < FB_PIXELS; i++) {
        const p = fb[i] * 3;
        const o = i * 4;
        rgba[o] = palette[p];
        rgba[o + 1] = palette[p + 1];
        rgba[o + 2] = palette[p + 2];
        rgba[o + 3] = 255;
      }
      return rgba;
    },
    isDirty: () => dirty,
    clearDirty: () => { dirty = false; },
    isHalted: () => halted,
    getFrameCount: () => frameCount,
    getFuelUsed: () => fuelUsed,
    getPc: () => pc,
    getStorage: () => new Uint8Array(storage),
    getAudioEvents: () => Object.freeze(audioEvents.map((e) => Object.freeze({ ...e }))),
    setKeyBit(bit, pressed) {
      if (pressed) joyMask |= bit;
      else joyMask &= ~bit;
    },
    setJoyMask(mask) {
      joyMask = (Math.trunc(Number(mask)) & 0xff) >>> 0;
    },
    stepFrame,
    serializeState,
    restoreState,
    getDebugInfo: () => ({
      pc,
      gosubDepth: gosubStack.length,
      forDepth: forStack.length,
      ink,
      cursorX,
      cursorY,
      joyMask,
      waitFrames,
      frameCount,
      fuelUsed,
      halted,
      varCount: vars.size,
    }),
    readMemory(offset, length) {
      const fbLen = fb.length;
      const palLen = palette.length;
      const totalSize = fbLen + palLen + storage.length;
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
      if (pos < end && pos < fbLen + palLen) {
        const palOff = pos - fbLen;
        const take = Math.min(end - pos, palLen - palOff);
        out.set(palette.subarray(palOff, palOff + take), outPos);
        pos += take;
        outPos += take;
      }
      if (pos < end) {
        const storageOff = pos - fbLen - palLen;
        const take = end - pos;
        out.set(storage.subarray(storageOff, storageOff + take), outPos);
      }
      return out;
    },
  };
}

/**
 * Create a Contract #3 compliant clean-room LowRes NX adapter.
 */
export function createLowresNxAdapter(options = {}) {
  const { descriptor: validatedDesc, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "lowres-nx",
    "LowRes NX",
    LOWRES_NX_SYSTEM_DESCRIPTOR,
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
  if (!descRes.ok) throw new Error(`invalid LowRes NX descriptor: ${descRes.errors.join("; ")}`);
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
    const parsed = parseLowresNx(bytes);
    if (!parsed.ok) return parsed;
    const rawBytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: sha256Hex(rawBytes),
      sizeBytes: rawBytes.length,
      lineCount: parsed.lineCount,
      stmtCount: parsed.stmtCount,
    };
  }

  function compileAndInit(bytesCopy) {
    const parsed = parseLowresNx(bytesCopy);
    if (!parsed.ok) return parsed;
    return { ok: true, vm: createLowresNxVm(parsed, maxFuelPerFrame) };
  }

  function runOneFrame() {
    if (!loaded || !vm) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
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
      pinnedBytes = copy;
      loadedSha256 = sha256Hex(copy);
      const safeMeta = meta && typeof meta === "object" ? meta : {};
      loadedCartId = typeof safeMeta.cartId === "string" && safeMeta.cartId.trim() ? safeMeta.cartId.trim() : `lowres-nx/${loadedSha256.slice(0, 12)}`;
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
    step: runOneFrame,
    tickTimer() {
      if (!loaded || !vm) return { ok: false, frameCount: 0 };
      return { ok: true, paused, frameCount: vm.getFrameCount() };
    },
    setInput(state) {
      if (!loaded || !vm || !state || typeof state !== "object") return false;
      if (typeof state.joyMask === "number") {
        vm.setJoyMask(state.joyMask);
        return true;
      }
      return true;
    },
    keyDown(key) {
      if (!loaded || !vm || !Object.prototype.hasOwnProperty.call(KEY_TO_BIT, key)) return false;
      vm.setKeyBit(KEY_TO_BIT[key], true);
      return true;
    },
    keyUp(key) {
      if (!loaded || !vm || !Object.prototype.hasOwnProperty.call(KEY_TO_BIT, key)) return false;
      vm.setKeyBit(KEY_TO_BIT[key], false);
      return true;
    },
    sendText() {
      return { ok: false, reason: "lowres-nx does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !vm) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const dirty = vm.isDirty();
      const rgba = vm.getRgba();
      vm.clearDirty();
      return { width: WIDTH, height: HEIGHT, rgba, dirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      const res = compileAndInit(new Uint8Array(pinnedBytes));
      if (!res.ok) { lastErrorCode = res.code; return res; }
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
      if (!loaded || !vm) return { ok: false, code: "not_loaded", reason: "no active cartridge to snapshot" };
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
      if (!loaded || !vm) return { ok: false, code: "not_loaded", reason: "load cartridge before restoring snapshot" };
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
        return { ok: false, code: "invalid_payload", reason: "invalid lowres-nx save payload" };
      }
      const res = vm.restoreState(p.vmState);
      if (!res.ok) { lastErrorCode = res.code; return res; }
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
        memBytes: vm ? FB_PIXELS + 48 + STORAGE_BYTES : 0,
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
          sp: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: FB_PIXELS,
          regions: [],
        };
      }
      const info = vm.getDebugInfo();
      return {
        pc: info.pc,
        sp: info.gosubDepth,
        registers: {
          ink: info.ink,
          cursorX: info.cursorX,
          cursorY: info.cursorY,
          joyMask: info.joyMask,
          waitFrames: info.waitFrames,
          forDepth: info.forDepth,
          varCount: info.varCount,
          fuelUsed: info.fuelUsed,
        },
        flags: {
          halted: info.halted,
          paused,
        },
        cycleCount: 0,
        frameCount: info.frameCount,
        memorySize: FB_PIXELS + 48 + STORAGE_BYTES,
        vramSize: FB_PIXELS,
        regions: [
          { name: "framebuffer", offset: 0, size: FB_PIXELS },
          { name: "palette", offset: FB_PIXELS, size: 48 },
          { name: "storage", offset: FB_PIXELS + 48, size: STORAGE_BYTES },
        ],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !vm) return new Uint8Array(0);
      return vm.readMemory(offset, length);
    },
    getVramSnapshot() {
      return {
        width: WIDTH,
        height: HEIGHT,
        pixels: loaded && vm ? vm.getRgba() : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  return createLowresNxAdapter(options);
}
