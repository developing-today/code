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
  formatCanonicalBoardId,
  createReplayMetadata,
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
      "Clean-room sandboxed structured-BASIC subset interpreter (160x128 16-color, fixed_bytecode_vm = false, frame-yielding WAIT VBL, event-driven WebAudio tone synthesis, zero upstream C/ObjC code). Not an ID app platform.",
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
    audio: "tone",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/timoinutilis/lowres-nx/tree/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
    revision: "63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
    vendorUrl: "https://github.com/developing-today-vendored/lowres-nx/tree/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822",
    licenseUrl: "https://github.com/timoinutilis/lowres-nx/blob/63d5988f74e1eea2ecd6ea0445a8ce260b0a9822/LICENSE",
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
          if (rawLine[i + 1] === '"') {
            val += '"';
            if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "escaped string literal too long");
            i += 2;
            continue;
          }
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
  if (tokens.length > MAX_TOKENS_PER_LINE) throw makeError("syntax_error", "too many tokens");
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

// Compile a bounded, non-recursive subset of BASIC subprograms to the same
// instructions as handwritten code. Never run guest statements in JavaScript.
// A scalar lvalue aliases its caller. A literal gets a private writable slot.
// The original cartridge, not this expansion, remains the replay identity.
function lowerSubprograms(lines) {
  const subs = new Map(), main = [], occupied = new Set(), arrays = new Set();
  const fail = (n, message) => { throw makeError("syntax_error", message + " at line " + n); };
  const scalar = t => t?.type === "ID" && !["CALL", "SUB", "END", "FOR", "TO", "STEP", "NEXT", "LET",
    "PRINT", "WAIT", "MOD", "AND", "OR", "NOT", "VBL"].includes(t.value);
  const punct = (t, value) => t?.type === "PUNCT" && t.value === value;
  function render(t) {
    if (t.type === "STR") return '"' + t.value.replaceAll('"', '""') + '"';
    if (t.type === "NUM" && !Number.isSafeInteger(t.value)) fail(t.line, "expected integer");
    return String(t.value);
  }
  function signature(tokens, n, declaration) {
    const name = tokens[1];
    if (!scalar(name) || name.value.endsWith("$")) fail(n, "invalid subprogram name");
    const args = [];
    if (tokens.length !== 2) {
      if (!punct(tokens[2], "(") || !punct(tokens.at(-1), ")")) fail(n, "expected argument list");
      const end = tokens.length - 1;
      for (let i = 3; i < end;) {
        const t = tokens[i++];
        if (scalar(t)) {
          let ref = t.value;
          if (!declaration && punct(tokens[i], "(")) {
            if (!arrays.has(t.value)) fail(n, "expected a previously declared one-dimensional array");
            const index = tokens[i + 1];
            if (index?.type !== "NUM" || !punct(tokens[i + 2], ")") || i + 2 >= end) {
              fail(n, "expected a constant array subscript");
            }
            ref += "(" + render(index) + ")";
            i += 3;
          }
          args.push({ ref, string: t.value.endsWith("$") });
        } else if (!declaration && (t.type === "NUM" || t.type === "STR")) {
          args.push({ value: render(t), string: t.type === "STR" });
        } else fail(n, "expected a scalar argument");
        if (i < end && (!punct(tokens[i++], ",") || i === end)) fail(n, "invalid argument separator");
      }
    }
    return { name: name.value, args, line: n };
  }

  let current = null;
  const loops = [];
  for (const [i, raw] of lines.entries()) {
    const n = i + 1, tokens = tokenizeLine(raw, n);
    if (!tokens.length) continue;
    for (const t of tokens) {
      if (t.type !== "ID") continue;
      if (FORBIDDEN_COMMANDS.has(t.value)) throw makeError("forbidden_command", "forbidden command at line " + n);
      occupied.add(t.value);
    }
    const kw = tokens[0].type === "ID" ? tokens[0].value : null;
    if (kw === "SUB") {
      if (current) fail(n, "nested SUB");
      const def = signature(tokens, n, true);
      if (subs.has(def.name)) fail(n, "duplicate SUB");
      const locals = new Set(def.args.map(a => a.ref));
      if (locals.size !== def.args.length) fail(n, "duplicate parameter");
      current = { ...def, locals, body: [] };
      subs.set(def.name, current);
    } else if (kw === "END" && tokens[1]?.type === "ID" && tokens[1].value === "SUB") {
      if (!current || tokens.length !== 2 || loops.length) fail(n, "unexpected END SUB");
      current = null;
    } else if (current) {
      // Restrict control flow to paired FORs. A jump must never leave a
      // local scope or enter an expansion from a different call site.
      if (kw === "CALL") fail(n, "nested CALL is unsupported");
      const stmt = parseSingleStmt(tokens, n);
      if (stmt.op === "FOR") {
        if (!scalar(tokens[1])) fail(n, "invalid loop variable");
        if (loops.length >= MAX_LOOP_DEPTH) throw makeError("stack_overflow", "SUB loop depth exceeded");
        loops.push(stmt.varName);
      } else if (stmt.op === "NEXT") {
        if (!loops.length || (stmt.varName && stmt.varName !== loops.at(-1))) fail(n, "unmatched NEXT");
        loops.pop();
      } else if (!["ASSIGN", "PRINT"].includes(stmt.op) || stmt.indices) {
        fail(n, "unsupported SUB statement");
      }
      for (let j = 0; j < tokens.length; j++) {
        const t = tokens[j];
        if (t.type !== "ID") continue;
        if (j === 0 && ["LET", "PRINT", "FOR", "NEXT"].includes(kw)) continue;
        if (kw === "FOR" && ["TO", "STEP"].includes(t.value)) continue;
        if (!scalar(t) || punct(tokens[j + 1], "(")) fail(n, "expected local scalar");
        current.locals.add(t.value);
        if (current.locals.size > MAX_VARS) throw makeError("memory_limit", "too many local variables");
      }
      current.body.push(tokens);
    } else if (kw === "CALL") {
      main.push(signature(tokens, n, false));
    } else {
      if (tokens.some(t => t.type === "ID" && ["CALL", "SUB", "GLOBAL"].includes(t.value))) {
        fail(n, "expected standalone CALL or SUB");
      }
      if (kw === "DIM") {
        for (const item of parseSingleStmt(tokens, n).decls) {
          if (item.dims.length === 1) arrays.add(item.name);
        }
      }
      main.push(raw);
    }
  }
  if (current) fail(current.line, "unclosed SUB");

  const output = [];
  let bytes = 0, next = 0;
  function emit(line) {
    bytes += utf8ByteLength(line) + (output.length ? 1 : 0);
    if (bytes > MAX_ROM_BYTES) throw makeError("oversized_cartridge", "expanded program exceeds ROM limit");
    if (output.length >= MAX_LINES) throw makeError("too_many_lines", "expanded program exceeds line limit");
    output.push(line);
  }
  for (const item of main) {
    if (typeof item === "string") { emit(item); continue; }
    const def = subs.get(item.name);
    if (!def || item.args.length !== def.args.length) fail(item.line, "missing SUB or wrong argument count");
    const bindings = new Map();
    let p = 0;
    for (const local of def.locals) {
      const arg = item.args[p++], string = local.endsWith("$");
      if (arg && arg.string !== string) fail(item.line, "wrong argument type");
      if (arg?.ref) {
        // The array's actual dimension can be a runtime expression. Resolve
        // the element before entering the body even when never read there.
        // A self-assignment checks both access paths without a scratch slot.
        if (arg.ref.includes("(")) emit(arg.ref + "=" + arg.ref);
        bindings.set(local, arg.ref);
        continue;
      }
      let slot;
      do { slot = "NXLOCAL" + next++ + (string ? "$" : ""); } while (occupied.has(slot));
      bindings.set(local, slot);
      emit(slot + "=" + (arg?.value ?? (string ? '""' : "0")));
    }
    for (const row of def.body) {
      emit(row.map(t => t.type === "ID" ? bindings.get(t.value) ?? t.value : render(t)).join(" "));
    }
  }
  return output;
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

  let rawLines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  if (rawLines.length > MAX_LINES) {
    return { ok: false, code: "too_many_lines", reason: `LowRes NX program exceeds ${MAX_LINES} lines` };
  }

  const stmts = [];
  const labels = new Map();
  const lineCount = rawLines.length;
  let coreBytes;
  try {
    if (rawLines.some(line => /^[ \t]*(?:SUB|CALL)[ \t]+[A-Za-z_]/i.test(line))) {
      rawLines = lowerSubprograms(rawLines);
      coreBytes = new TextEncoder().encode(rawLines.join("\n"));
    }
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
      if (blockStack.filter(block => block.kind === "FOR").length >= MAX_LOOP_DEPTH) {
        return { ok: false, code: "stack_overflow", reason: "FOR loop depth exceeded" };
      }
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

  return { ok: true, stmts, labels, lineCount, stmtCount: stmts.length, coreBytes };
}

// ---------- WASM Core Validation & ABI v1 Binding ----------

export const LOWRES_NX_CORE_WASM_URL =
  typeof import.meta.url === "string"
    ? new URL("../fixtures/lowres-nx/core/lowres_nx_core.wasm", import.meta.url)
    : null;
export const LOWRES_NX_CORE_MAX_MEMORY_BYTES = 8 * 1024 * 1024; // 8 MiB (128 pages)
export const LOWRES_NX_MAX_CORE_WASM_BYTES = 4 * 1024 * 1024;
const WASM_PAGE_BYTES = 65_536;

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

const CORE_ERROR_CODES = Object.freeze({
  0: null,
  1: "invalid_input",
  2: "empty_cartridge",
  3: "oversized_cartridge",
  4: "binary_or_null",
  5: "invalid_utf8",
  6: "too_many_lines",
  7: "too_many_labels",
  8: "empty_program",
  9: "missing_label",
  10: "forbidden_command",
  11: "syntax_error",
  12: "value_error",
  13: "memory_limit",
  14: "fuel_exhausted",
  15: "stack_overflow",
  16: "stack_underflow",
  17: "division_by_zero",
  18: "math_error",
  19: "index_error",
  20: "type_error",
  21: "undefined_symbol",
  22: "next_mismatch",
  23: "runtime_error",
  24: "halted",
  25: "invalid_payload",
});

const REQUIRED_CORE_EXPORTS = Object.freeze([
  "plaza_abi_version",
  "lowres_nx_reset",
  "lowres_nx_load_rom",
  "lowres_nx_run_frame",
  "lowres_nx_step",
  "lowres_nx_step_instruction",
  "lowres_nx_set_input",
  "lowres_nx_render_rgba",
  "lowres_nx_get_fb_ptr",
  "lowres_nx_get_fb_len",
  "lowres_nx_get_fb_idx_ptr",
  "lowres_nx_get_palette_ptr",
  "lowres_nx_get_rom_ptr",
  "lowres_nx_get_rom_cap",
  "lowres_nx_get_storage_ptr",
  "lowres_nx_get_storage_len",
  "lowres_nx_get_audio_ptr",
  "lowres_nx_get_audio_count",
  "lowres_nx_get_state_ptr",
  "lowres_nx_get_state_len",
  "lowres_nx_get_state_cap",
  "lowres_nx_save_state",
  "lowres_nx_load_state",
  "lowres_nx_get_pc",
  "lowres_nx_get_stmt_count",
  "lowres_nx_get_gosub_depth",
  "lowres_nx_get_for_depth",
  "lowres_nx_get_ink",
  "lowres_nx_get_cursor_x",
  "lowres_nx_get_cursor_y",
  "lowres_nx_get_joy_mask",
  "lowres_nx_get_wait_frames",
  "lowres_nx_get_frame_count",
  "lowres_nx_get_fuel_used",
  "lowres_nx_get_var_count",
  "lowres_nx_get_halted",
  "lowres_nx_get_frame_dirty",
  "lowres_nx_clear_frame_dirty",
  "lowres_nx_get_last_error",
  "lowres_nx_read_byte",
]);

const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder("utf-8");

function toBytes(input) {
  if (input instanceof Uint8Array) {
    if (input.buffer && input.buffer.detached) return null;
    return input;
  }
  if (input instanceof ArrayBuffer) {
    if (input.detached) return null;
    return new Uint8Array(input);
  }
  return null;
}

function readLebU32(bytes, state, end) {
  let result = 0;
  let shift = 0;
  let count = 0;
  while (state.pos < end) {
    const byte = bytes[state.pos++];
    count++;
    if (count > 5) {
      return { ok: false, code: "malformed_leb128", reason: "LEB128 u32 exceeds 5 bytes" };
    }
    if (count === 5 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "malformed_leb128", reason: "LEB128 u32 overflows 32 bits" };
    }
    result = (result | ((byte & 0x7f) << shift)) >>> 0;
    if ((byte & 0x80) === 0) {
      return { ok: true, value: result };
    }
    shift += 7;
  }
  return { ok: false, code: "truncated_leb128", reason: "unexpected EOF while reading LEB128 u32" };
}

/**
 * Pure-JS pre-compile validator for the LowRes NX WASM core binary.
 */
export function validateLowresNxCoreWasm(
  input,
  { maxMemoryBytes = LOWRES_NX_CORE_MAX_MEMORY_BYTES, maxCoreBytes = LOWRES_NX_MAX_CORE_WASM_BYTES } = {},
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
      return { ok: false, code: "imports_forbidden", reason: "LowRes NX core WASM must not contain an import section (section 2)" };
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
      return { ok: false, code: "imports_forbidden", reason: "LowRes NX core WASM must have zero imports" };
    }
    return { ok: true, mod: rawCoreBytes, digest: null };
  }
  const valid = validateLowresNxCoreWasm(rawCoreBytes);
  if (!valid.ok) return valid;
  const bytes = toBytes(rawCoreBytes);
  let mod;
  try {
    mod = new WebAssembly.Module(bytes);
  } catch (err) {
    return { ok: false, code: "wasm_compile_error", reason: err && err.message ? err.message : "failed to compile WASM module" };
  }
  if (WebAssembly.Module.imports(mod).length !== 0) {
    return { ok: false, code: "imports_forbidden", reason: "LowRes NX core WASM must have zero imports" };
  }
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
    return { ok: false, code: "missing_memory", reason: "LowRes NX core WASM does not export memory" };
  }
  for (const name of REQUIRED_CORE_EXPORTS) {
    if (typeof ex[name] !== "function") {
      return { ok: false, code: "missing_export", reason: `LowRes NX core WASM missing required export '${name}'` };
    }
  }
  const abi = ex.plaza_abi_version();
  if (abi !== 1) {
    return { ok: false, code: "unsupported_abi_version", reason: `LowRes NX core ABI version ${abi} !== 1` };
  }
  return { ok: true, exports: ex, memory: ex.memory };
}

// ---------- Snapshot Base64 & LNX1 Binary State Codec ----------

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

function decodeLnx1StateToJson(bytes) {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let pos = 0;
  if (bytes.length < 40) throw new Error("truncated LNX1 state");
  if (bytes[0] !== 0x4c || bytes[1] !== 0x4e || bytes[2] !== 0x58 || bytes[3] !== 0x31) {
    throw new Error("bad LNX1 magic");
  }
  pos = 4;
  const pc = dv.getUint32(pos, true); pos += 4;
  const frameCount = dv.getUint32(pos, true); pos += 4;
  const waitFrames = dv.getUint32(pos, true); pos += 4;
  const rngState = dv.getUint32(pos, true); pos += 4;
  const ink = bytes[pos++];
  const cursorX = bytes[pos++];
  const cursorY = bytes[pos++];
  const joyMask = bytes[pos++];
  const prevJoyMask = bytes[pos++];
  const halted = bytes[pos++] !== 0;
  pos += 2; // reserved
  const varCount = dv.getUint16(pos, true); pos += 2;
  const arrCount = dv.getUint16(pos, true); pos += 2;
  const forDepth = bytes[pos++];
  const whileDepth = bytes[pos++];
  const doDepth = bytes[pos++];
  const gosubDepth = bytes[pos++];
  const audioCount = dv.getUint16(pos, true); pos += 2;
  pos += 2; // reserved2

  const fb = bytes.subarray(pos, pos + FB_PIXELS); pos += FB_PIXELS;
  const pal = bytes.subarray(pos, pos + 48); pos += 48;
  const sto = bytes.subarray(pos, pos + STORAGE_BYTES); pos += STORAGE_BYTES;

  const vars = [];
  for (let i = 0; i < varCount; i++) {
    const nl = dv.getUint16(pos, true); pos += 2;
    const name = TEXT_DECODER.decode(bytes.subarray(pos, pos + nl)); pos += nl;
    const tag = bytes[pos++];
    if (tag === 0) {
      const val = dv.getFloat64(pos, true); pos += 8;
      vars.push([name, val]);
    } else {
      const sl = dv.getUint16(pos, true); pos += 2;
      const val = TEXT_DECODER.decode(bytes.subarray(pos, pos + sl)); pos += sl;
      vars.push([name, val]);
    }
  }

  const arrays = [];
  for (let i = 0; i < arrCount; i++) {
    const nl = dv.getUint16(pos, true); pos += 2;
    const name = TEXT_DECODER.decode(bytes.subarray(pos, pos + nl)); pos += nl;
    const isStr = bytes[pos++] !== 0;
    const ndims = bytes[pos++];
    const dim0 = dv.getUint32(pos, true); pos += 4;
    const dim1 = dv.getUint32(pos, true); pos += 4;
    const dims = ndims === 2 ? [dim0, dim1] : [dim0];
    const tot = ndims === 2 ? dim0 * dim1 : dim0;
    const data = new Array(tot);
    if (isStr) {
      for (let k = 0; k < tot; k++) {
        const sl = dv.getUint16(pos, true); pos += 2;
        data[k] = TEXT_DECODER.decode(bytes.subarray(pos, pos + sl)); pos += sl;
      }
    } else {
      for (let k = 0; k < tot; k++) {
        data[k] = dv.getFloat64(pos, true); pos += 8;
      }
    }
    arrays.push([name, { dims, isStr, data }]);
  }

  const forStack = [];
  for (let i = 0; i < forDepth; i++) {
    const nl = dv.getUint16(pos, true); pos += 2;
    const varName = TEXT_DECODER.decode(bytes.subarray(pos, pos + nl)); pos += nl;
    const stop = dv.getFloat64(pos, true); pos += 8;
    const step = dv.getFloat64(pos, true); pos += 8;
    const startIdx = dv.getUint32(pos, true); pos += 4;
    const endIdx = dv.getUint32(pos, true); pos += 4;
    forStack.push({ varName, stop, step, startIdx, endIdx });
  }

  const whileStack = [];
  for (let i = 0; i < whileDepth; i++) {
    const startIdx = dv.getUint32(pos, true); pos += 4;
    const endIdx = dv.getUint32(pos, true); pos += 4;
    whileStack.push({ startIdx, endIdx });
  }

  const doStack = [];
  for (let i = 0; i < doDepth; i++) {
    const startIdx = dv.getUint32(pos, true); pos += 4;
    const endIdx = dv.getUint32(pos, true); pos += 4;
    doStack.push({ startIdx, endIdx });
  }

  const gosubStack = [];
  for (let i = 0; i < gosubDepth; i++) {
    gosubStack.push(dv.getUint32(pos, true)); pos += 4;
  }

  const audioEvents = [];
  for (let i = 0; i < audioCount; i++) {
    const voice = dv.getInt32(pos, true); pos += 4;
    const pitch = dv.getInt32(pos, true); pos += 4;
    const frame = dv.getUint32(pos, true); pos += 4;
    audioEvents.push({ kind: "play", voice, pitch, frame, muted: true });
  }

  return {
    fbBase64: base64FromBytes(fb),
    paletteBase64: base64FromBytes(pal),
    storageBase64: base64FromBytes(sto),
    vars,
    arrays,
    ink,
    cursorX,
    cursorY,
    pc,
    forStack,
    whileStack,
    doStack,
    gosubStack,
    joyMask,
    prevJoyMask,
    frameCount,
    waitFrames,
    halted,
    rngState,
    audioEvents,
  };
}

function validateAndEncodeJsonToLnx1(s, stmtCount, targetBuf) {
  if (!s || typeof s !== "object") return { ok: false, code: "invalid_payload", reason: "missing vm state" };
  if (!Number.isInteger(s.pc) || s.pc < 0 || s.pc > stmtCount) {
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
  if (
    s.waitFrames !== undefined &&
    (!Number.isInteger(s.waitFrames) || s.waitFrames < 0 || s.waitFrames > MAX_WAIT_FRAMES)
  ) {
    return { ok: false, code: "invalid_payload", reason: "invalid waitFrames in save" };
  }
  if (
    !Number.isInteger(s.cursorX) || s.cursorX < 0 || s.cursorX > MAX_CURSOR_X ||
    !Number.isInteger(s.cursorY) || s.cursorY < 0 || s.cursorY > MAX_CURSOR_Y
  ) {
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
      nextAudioEvents.push({ voice: ev.voice, pitch: ev.pitch, frame: ev.frame });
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

  const seenVars = new Set();
  const encVars = [];
  let nextVarStrBytes = 0;
  for (const pair of s.vars) {
    if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
      return { ok: false, code: "invalid_payload", reason: "invalid var entry in save" };
    }
    if (seenVars.has(pair[0])) {
      return { ok: false, code: "invalid_payload", reason: `duplicate variable '${pair[0]}' in save` };
    }
    seenVars.add(pair[0]);
    const nameBytes = TEXT_ENCODER.encode(pair[0]);
    const v = pair[1];
    if (typeof v === "number") {
      if (!Number.isFinite(v)) {
        return { ok: false, code: "invalid_payload", reason: "non-finite var in save" };
      }
      encVars.push({ nameBytes, isStr: false, num: v });
    } else if (typeof v === "string") {
      if (v.length > MAX_STRING_LEN) {
        return { ok: false, code: "invalid_payload", reason: "string var exceeds length cap in save" };
      }
      const b = utf8ByteLength(v);
      nextVarStrBytes += b;
      if (nextVarStrBytes > MAX_VAR_STR_BYTES) {
        return { ok: false, code: "memory_limit", reason: `restored var strings exceed byte cap (${MAX_VAR_STR_BYTES})` };
      }
      encVars.push({ nameBytes, isStr: true, strBytes: TEXT_ENCODER.encode(v) });
    } else {
      return { ok: false, code: "invalid_payload", reason: "invalid var type in save" };
    }
  }

  const seenArrays = new Set();
  const encArrays = [];
  let nextTotal = 0;
  let nextArrayStrBytes = 0;
  for (const pair of s.arrays) {
    if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN || !pair[1] || typeof pair[1] !== "object") {
      return { ok: false, code: "invalid_payload", reason: "invalid array entry in save" };
    }
    if (seenArrays.has(pair[0])) {
      return { ok: false, code: "invalid_payload", reason: `duplicate array '${pair[0]}' in save` };
    }
    seenArrays.add(pair[0]);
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
    const encData = new Array(expectedLen);
    for (let i = 0; i < data.length; i++) {
      const el = data[i];
      if (isStr) {
        if (typeof el !== "string" || el.length > MAX_STRING_LEN) {
          return { ok: false, code: "invalid_payload", reason: "invalid string array element in save" };
        }
        const b = utf8ByteLength(el);
        nextArrayStrBytes += b;
        if (nextArrayStrBytes > MAX_ARRAY_STR_BYTES) {
          return { ok: false, code: "memory_limit", reason: `restored array strings exceed byte cap (${MAX_ARRAY_STR_BYTES})` };
        }
        encData[i] = TEXT_ENCODER.encode(el);
      } else {
        if (typeof el !== "number" || !Number.isFinite(el)) {
          return { ok: false, code: "invalid_payload", reason: "invalid numeric array element in save" };
        }
        encData[i] = el;
      }
    }
    nextTotal += expectedLen;
    if (nextTotal > MAX_TOTAL_ARRAY_ELEMS) {
      return { ok: false, code: "memory_limit", reason: "restored arrays exceed element cap" };
    }
    encArrays.push({ nameBytes: TEXT_ENCODER.encode(pair[0]), dims, isStr, encData });
  }

  const nextForStack = [];
  if (!Array.isArray(s.forStack) || s.forStack.length > MAX_LOOP_DEPTH) {
    return { ok: false, code: "invalid_payload", reason: "invalid forStack in save" };
  }
  for (const f of s.forStack) {
    if (
      !f || typeof f !== "object" || typeof f.varName !== "string" || f.varName.length === 0 || f.varName.length > MAX_IDENT_LEN ||
      typeof f.stop !== "number" || !Number.isFinite(f.stop) ||
      typeof f.step !== "number" || !Number.isFinite(f.step) || f.step === 0 ||
      !Number.isInteger(f.startIdx) || f.startIdx < 0 || f.startIdx >= stmtCount ||
      !Number.isInteger(f.endIdx) || f.endIdx < 0 || f.endIdx >= stmtCount ||
      f.startIdx > f.endIdx
    ) {
      return { ok: false, code: "invalid_payload", reason: "invalid forStack frame in save" };
    }
    nextForStack.push({ nameBytes: TEXT_ENCODER.encode(f.varName), stop: f.stop, step: f.step, startIdx: f.startIdx, endIdx: f.endIdx });
  }

  const nextWhileStack = [];
  if (!Array.isArray(s.whileStack) || s.whileStack.length > MAX_LOOP_DEPTH) {
    return { ok: false, code: "invalid_payload", reason: "invalid whileStack in save" };
  }
  for (const w of s.whileStack) {
    if (
      !w || typeof w !== "object" ||
      !Number.isInteger(w.startIdx) || w.startIdx < 0 || w.startIdx >= stmtCount ||
      !Number.isInteger(w.endIdx) || w.endIdx < 0 || w.endIdx >= stmtCount ||
      w.startIdx > w.endIdx
    ) {
      return { ok: false, code: "invalid_payload", reason: "invalid whileStack frame in save" };
    }
    nextWhileStack.push({ startIdx: w.startIdx, endIdx: w.endIdx });
  }

  const nextDoStack = [];
  if (!Array.isArray(s.doStack) || s.doStack.length > MAX_LOOP_DEPTH) {
    return { ok: false, code: "invalid_payload", reason: "invalid doStack in save" };
  }
  for (const d of s.doStack) {
    if (
      !d || typeof d !== "object" ||
      !Number.isInteger(d.startIdx) || d.startIdx < 0 || d.startIdx >= stmtCount ||
      !Number.isInteger(d.endIdx) || d.endIdx < 0 || d.endIdx >= stmtCount ||
      d.startIdx > d.endIdx
    ) {
      return { ok: false, code: "invalid_payload", reason: "invalid doStack frame in save" };
    }
    nextDoStack.push({ startIdx: d.startIdx, endIdx: d.endIdx });
  }

  const nextGosubStack = [];
  for (const g of s.gosubStack) {
    if (!Number.isInteger(g) || g < 0 || g > stmtCount) {
      return { ok: false, code: "invalid_payload", reason: "gosubStack return pc out of range in save" };
    }
    nextGosubStack.push(g);
  }

  // Encode into targetBuf (WASM state_buf)
  const dv = new DataView(targetBuf.buffer, targetBuf.byteOffset, targetBuf.byteLength);
  let pos = 0;
  const ensure = (n) => pos + n <= targetBuf.byteLength;
  if (!ensure(40 + FB_PIXELS + 48 + STORAGE_BYTES)) {
    return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
  }
  targetBuf[pos++] = 0x4c; // 'L'
  targetBuf[pos++] = 0x4e; // 'N'
  targetBuf[pos++] = 0x58; // 'X'
  targetBuf[pos++] = 0x31; // '1'
  dv.setUint32(pos, s.pc, true); pos += 4;
  dv.setUint32(pos, s.frameCount, true); pos += 4;
  dv.setUint32(pos, s.waitFrames ?? 0, true); pos += 4;
  dv.setUint32(pos, s.rngState !== undefined ? (s.rngState >>> 0) : 0x243f6a88, true); pos += 4;
  targetBuf[pos++] = s.ink !== undefined ? s.ink : 7;
  targetBuf[pos++] = s.cursorX;
  targetBuf[pos++] = s.cursorY;
  targetBuf[pos++] = s.joyMask !== undefined ? s.joyMask : 0;
  targetBuf[pos++] = s.prevJoyMask !== undefined ? s.prevJoyMask : 0;
  targetBuf[pos++] = s.halted ? 1 : 0;
  dv.setUint16(pos, 0, true); pos += 2;
  dv.setUint16(pos, encVars.length, true); pos += 2;
  dv.setUint16(pos, encArrays.length, true); pos += 2;
  targetBuf[pos++] = nextForStack.length;
  targetBuf[pos++] = nextWhileStack.length;
  targetBuf[pos++] = nextDoStack.length;
  targetBuf[pos++] = nextGosubStack.length;
  dv.setUint16(pos, nextAudioEvents.length, true); pos += 2;
  dv.setUint16(pos, 0, true); pos += 2;

  targetBuf.set(nextFb, pos); pos += FB_PIXELS;
  targetBuf.set(nextPal, pos); pos += 48;
  targetBuf.set(nextStorage, pos); pos += STORAGE_BYTES;

  for (const v of encVars) {
    const need = 2 + v.nameBytes.length + 1 + (v.isStr ? 2 + v.strBytes.length : 8);
    if (!ensure(need)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint16(pos, v.nameBytes.length, true); pos += 2;
    targetBuf.set(v.nameBytes, pos); pos += v.nameBytes.length;
    if (v.isStr) {
      targetBuf[pos++] = 1;
      dv.setUint16(pos, v.strBytes.length, true); pos += 2;
      targetBuf.set(v.strBytes, pos); pos += v.strBytes.length;
    } else {
      targetBuf[pos++] = 0;
      dv.setFloat64(pos, v.num, true); pos += 8;
    }
  }

  for (const a of encArrays) {
    if (!ensure(2 + a.nameBytes.length + 10)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint16(pos, a.nameBytes.length, true); pos += 2;
    targetBuf.set(a.nameBytes, pos); pos += a.nameBytes.length;
    targetBuf[pos++] = a.isStr ? 1 : 0;
    targetBuf[pos++] = a.dims.length;
    dv.setUint32(pos, a.dims[0], true); pos += 4;
    dv.setUint32(pos, a.dims.length === 2 ? a.dims[1] : 1, true); pos += 4;
    if (a.isStr) {
      for (const sb of a.encData) {
        if (!ensure(2 + sb.length)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
        dv.setUint16(pos, sb.length, true); pos += 2;
        targetBuf.set(sb, pos); pos += sb.length;
      }
    } else {
      if (!ensure(a.encData.length * 8)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
      for (const num of a.encData) {
        dv.setFloat64(pos, num, true); pos += 8;
      }
    }
  }

  for (const f of nextForStack) {
    if (!ensure(2 + f.nameBytes.length + 24)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint16(pos, f.nameBytes.length, true); pos += 2;
    targetBuf.set(f.nameBytes, pos); pos += f.nameBytes.length;
    dv.setFloat64(pos, f.stop, true); pos += 8;
    dv.setFloat64(pos, f.step, true); pos += 8;
    dv.setUint32(pos, f.startIdx, true); pos += 4;
    dv.setUint32(pos, f.endIdx, true); pos += 4;
  }

  for (const w of nextWhileStack) {
    if (!ensure(8)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint32(pos, w.startIdx, true); pos += 4;
    dv.setUint32(pos, w.endIdx, true); pos += 4;
  }

  for (const d of nextDoStack) {
    if (!ensure(8)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint32(pos, d.startIdx, true); pos += 4;
    dv.setUint32(pos, d.endIdx, true); pos += 4;
  }

  for (const g of nextGosubStack) {
    if (!ensure(4)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setUint32(pos, g, true); pos += 4;
  }

  for (const ev of nextAudioEvents) {
    if (!ensure(12)) return { ok: false, code: "memory_limit", reason: "state buffer capacity exceeded" };
    dv.setInt32(pos, ev.voice, true); pos += 4;
    dv.setInt32(pos, ev.pitch, true); pos += 4;
    dv.setUint32(pos, ev.frame, true); pos += 4;
  }

  return { ok: true, byteLength: pos };
}

/**
 * Create a Contract #3 & #4 compliant clean-room LowRes NX WASM-backed adapter.
 */
export function createLowresNxAdapter(options = {}, extraOpts = {}) {
  const { descriptor: validatedDesc, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "lowres-nx",
    "LowRes NX",
    LOWRES_NX_SYSTEM_DESCRIPTOR,
  );
  const baseOpts = !isDirectDescriptor && options !== null && typeof options === "object" && !Array.isArray(options)
    ? options
    : {};
  const extra = extraOpts !== null && typeof extraOpts === "object" && !Array.isArray(extraOpts)
    ? extraOpts
    : {};
  const rawMaxFuel = extra.maxFuelPerFrame !== undefined ? extra.maxFuelPerFrame : baseOpts.maxFuelPerFrame;
  const maxFuelPerFrame =
    Number.isInteger(rawMaxFuel) && rawMaxFuel > 0
      ? rawMaxFuel
      : validatedDesc.limits.maxFuelPerFrame || DEFAULT_MAX_FUEL;
  const descRes = validateSystemDescriptor(validatedDesc);
  if (!descRes.ok) throw new Error(`invalid LowRes NX descriptor: ${descRes.errors.join("; ")}`);
  const descriptor = descRes.value;

  const rawCoreWasmBytes =
    extra.coreWasmModule !== undefined
      ? extra.coreWasmModule
      : baseOpts.coreWasmModule !== undefined
        ? baseOpts.coreWasmModule
        : extra.coreWasmBytes !== undefined
          ? extra.coreWasmBytes
          : baseOpts.coreWasmBytes;
  let defaultCoreBytes = rawCoreWasmBytes !== undefined ? rawCoreWasmBytes : null;
  let cachedMod = null;
  let cachedModDigest = null;

  let core = null;
  let loaded = false;
  let paused = false;
  let pinnedBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let joyMask = 0;
  let loadMs = 0;
  let frameMs = 0;
  let guestMs = 0;
  let abiMs = 0;
  let budgetMisses = 0;
  let lastErrorCode = null;
  let varCacheGen = 0;
  let cachedVarsGen = -1;
  let cachedVars = null;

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

  function extractLnx1Variables(bytes) {
    if (bytes.length < 40 || bytes[0] !== 0x4c || bytes[1] !== 0x4e || bytes[2] !== 0x58 || bytes[3] !== 0x31) {
      return EMPTY_FROZEN_VARS;
    }
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const varCount = dv.getUint16(28, true);
    let pos = 40 + FB_PIXELS + 48 + STORAGE_BYTES;
    if (pos > bytes.length) return EMPTY_FROZEN_VARS;
    const out = {};
    for (let i = 0; i < varCount; i++) {
      if (pos + 2 > bytes.length) break;
      const nl = dv.getUint16(pos, true); pos += 2;
      if (pos + nl + 1 > bytes.length) break;
      const name = TEXT_DECODER.decode(bytes.subarray(pos, pos + nl)); pos += nl;
      const tag = bytes[pos++];
      let val;
      if (tag === 0) {
        if (pos + 8 > bytes.length) break;
        const v = dv.getFloat64(pos, true); pos += 8;
        val = Number.isFinite(v) ? (Object.is(v, -0) ? 0 : v) : null;
      } else {
        if (pos + 2 > bytes.length) break;
        const sl = dv.getUint16(pos, true); pos += 2;
        if (pos + sl > bytes.length) break;
        val = TEXT_DECODER.decode(bytes.subarray(pos, pos + sl)); pos += sl;
      }
      if (name && !FORBIDDEN_VAR_KEYS.has(name)) {
        out[name] = val;
      }
    }
    return freezeVariableTree(out);
  }

  function ensureCompiledModule(overrideBytes) {
    const raw = overrideBytes !== undefined && overrideBytes !== null ? overrideBytes : defaultCoreBytes;
    if (!raw) {
      return { ok: false, code: "missing_core_wasm", reason: "coreWasmBytes or coreWasmModule is required to run lowres-nx WASM core" };
    }
    if (raw instanceof WebAssembly.Module) {
      if (WebAssembly.Module.imports(raw).length !== 0) {
        return { ok: false, code: "imports_forbidden", reason: "LowRes NX core WASM must have zero imports" };
      }
      return { ok: true, mod: raw };
    }
    const bytes = toBytes(raw);
    if (!bytes) {
      return { ok: false, code: "invalid_input", reason: "coreWasmBytes must be Uint8Array, ArrayBuffer, or WebAssembly.Module" };
    }
    const digest = sha256Hex(bytes);
    if (cachedMod && cachedModDigest === digest) {
      return { ok: true, mod: cachedMod };
    }
    const comp = compileCoreModule(bytes);
    if (!comp.ok) return comp;
    cachedMod = comp.mod;
    cachedModDigest = comp.digest;
    return { ok: true, mod: cachedMod };
  }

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

  function readAudioEventsFromCore() {
    if (!core) return Object.freeze([]);
    const ex = core.exports;
    const count = ex.lowres_nx_get_audio_count() >>> 0;
    if (count === 0) return Object.freeze([]);
    const ptr = ex.lowres_nx_get_audio_ptr() >>> 0;
    const dv = new DataView(core.memory.buffer, ptr, count * 16);
    const out = new Array(count);
    for (let i = 0; i < count; i++) {
      const off = i * 16;
      out[i] = Object.freeze({
        kind: "play",
        voice: dv.getInt32(off, true),
        pitch: dv.getInt32(off + 4, true),
        frame: dv.getUint32(off + 8, true),
        muted: true,
      });
    }
    return Object.freeze(out);
  }

  function readRgbaFromCore() {
    if (!core) return new Uint8Array(FB_PIXELS * 4);
    const ex = core.exports;
    ex.lowres_nx_render_rgba();
    const ptr = ex.lowres_nx_get_fb_ptr() >>> 0;
    const len = ex.lowres_nx_get_fb_len() >>> 0;
    return new Uint8Array(core.memory.buffer.slice(ptr, ptr + len));
  }

  function runOneFrame() {
    if (!loaded || !core) return { ok: false, ran: false, code: "not_loaded", frameCount: 0, frameDirty: false };
    const ex = core.exports;
    const t0 = nowMs();
    const errCode = ex.lowres_nx_run_frame(maxFuelPerFrame) >>> 0;
    const elapsed = nowMs() - t0;
    guestMs = elapsed;
    frameMs = elapsed;
    abiMs = 0;
    if (elapsed > BUDGET_MS) budgetMisses += 1;
    const fc = ex.lowres_nx_get_frame_count() >>> 0;
    const dirty = ex.lowres_nx_get_frame_dirty() !== 0;
    if (errCode !== 0) {
      const code = CORE_ERROR_CODES[errCode] || "runtime_error";
      lastErrorCode = code;
      return { ok: false, ran: false, code, reason: `lowres-nx core error: ${code}`, frameCount: fc, frameDirty: dirty };
    }
    lastErrorCode = null;
    return { ok: true, ran: true, frameCount: fc, frameDirty: dirty };
  }

  return Object.freeze({
    describe: () => descriptor,
    getCanonicalBoardId: (cartSlug) => formatCanonicalBoardId(descriptor.systemId, cartSlug),
    getReplayMetadata: () => createReplayMetadata(descriptor),
    validate,
    load(bytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const t0 = nowMs();
      if (!(bytes instanceof Uint8Array) && !(bytes instanceof ArrayBuffer)) {
        lastErrorCode = "invalid_input";
        return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
      }
      const copy = bytes instanceof Uint8Array ? new Uint8Array(bytes) : new Uint8Array(bytes.slice(0));
      const parsed = parseLowresNx(copy);
      if (!parsed.ok) {
        loadMs = nowMs() - t0;
        lastErrorCode = parsed.code;
        return parsed;
      }

      const metaCore =
        meta.coreWasmModule !== undefined && meta.coreWasmModule !== null
          ? meta.coreWasmModule
          : meta.coreWasmBytes;
      const modRes = ensureCompiledModule(metaCore);
      if (!modRes.ok) {
        loadMs = nowMs() - t0;
        lastErrorCode = modRes.code;
        return modRes;
      }

      const instRes = instantiateCore(modRes.mod);
      if (!instRes.ok) {
        loadMs = nowMs() - t0;
        lastErrorCode = instRes.code;
        return instRes;
      }

      const ex = instRes.exports;
      const romPtr = ex.lowres_nx_get_rom_ptr() >>> 0;
      const romCap = ex.lowres_nx_get_rom_cap() >>> 0;
      const program = parsed.coreBytes ?? copy;
      if (program.length > romCap) {
        loadMs = nowMs() - t0;
        lastErrorCode = "oversized_cartridge";
        return { ok: false, code: "oversized_cartridge", reason: `ROM exceeds core capacity (${romCap})` };
      }
      new Uint8Array(instRes.memory.buffer, romPtr, program.length).set(program);
      const rc = ex.lowres_nx_load_rom(program.length) >>> 0;
      loadMs = nowMs() - t0;
      if (rc !== 0) {
        const code = CORE_ERROR_CODES[rc] || "syntax_error";
        lastErrorCode = code;
        return { ok: false, code, reason: `lowres-nx core rejected program (${code})` };
      }

      if (metaCore !== undefined && metaCore !== null) {
        defaultCoreBytes = metaCore;
      }
      core = instRes;
      pinnedBytes = copy;
      loadedSha256 = sha256Hex(copy);
      loadedCartId = typeof meta.cartId === "string" && meta.cartId.trim()
        ? meta.cartId.trim()
        : `lowres-nx/${loadedSha256.slice(0, 12)}`;
      loaded = true;
      paused = false;
      joyMask = 0;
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
        return {
          ok: true,
          ran: false,
          paused: true,
          frameCount: ex.lowres_nx_get_frame_count() >>> 0,
          frameDirty: ex.lowres_nx_get_frame_dirty() !== 0,
        };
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
      return { ok: true, paused, frameCount: core.exports.lowres_nx_get_frame_count() >>> 0 };
    },
    setInput(state) {
      if (!loaded || !core || !state || typeof state !== "object") return false;
      if (typeof state.joyMask === "number") {
        joyMask = (Math.trunc(Number(state.joyMask)) & 0xff) >>> 0;
        core.exports.lowres_nx_set_input(joyMask);
        return true;
      }
      return true;
    },
    keyDown(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BIT, key)) return false;
      joyMask = (joyMask | KEY_TO_BIT[key]) & 0xff;
      core.exports.lowres_nx_set_input(joyMask);
      return true;
    },
    keyUp(key) {
      if (!loaded || !core || !Object.prototype.hasOwnProperty.call(KEY_TO_BIT, key)) return false;
      joyMask = (joyMask & ~KEY_TO_BIT[key]) & 0xff;
      core.exports.lowres_nx_set_input(joyMask);
      return true;
    },
    sendText() {
      return { ok: false, reason: "lowres-nx does not accept text stream input" };
    },
    getFrame() {
      if (!loaded || !core) {
        return { width: WIDTH, height: HEIGHT, rgba: new Uint8Array(FB_PIXELS * 4), dirty: false };
      }
      const ex = core.exports;
      const dirty = ex.lowres_nx_get_frame_dirty() !== 0;
      const rgba = readRgbaFromCore();
      ex.lowres_nx_clear_frame_dirty();
      return { width: WIDTH, height: HEIGHT, rgba, dirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes || !core) return { ok: false, code: "not_loaded", reason: "no cartridge pinned to reset" };
      core.exports.lowres_nx_reset();
      joyMask = 0;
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
      joyMask = 0;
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
        const n = ex.lowres_nx_save_state() >>> 0;
        if (n === 0) return { ok: false, code: "snapshot_failed", reason: "WASM core failed to serialize state" };
        const ptr = ex.lowres_nx_get_state_ptr() >>> 0;
        const raw = new Uint8Array(core.memory.buffer, ptr, n);
        const vmState = decodeLnx1StateToJson(raw);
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
        return { ok: false, code: "invalid_payload", reason: "invalid lowres-nx save payload" };
      }
      const ex = core.exports;
      const stmtCount = ex.lowres_nx_get_stmt_count() >>> 0;
      const ptr = ex.lowres_nx_get_state_ptr() >>> 0;
      const cap = ex.lowres_nx_get_state_cap() >>> 0;
      const stateView = new Uint8Array(core.memory.buffer, ptr, cap);
      const encRes = validateAndEncodeJsonToLnx1(p.vmState, stmtCount, stateView);
      if (!encRes.ok) { lastErrorCode = encRes.code; return encRes; }
      const ok = ex.lowres_nx_load_state(encRes.byteLength) !== 0;
      if (!ok) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "WASM core rejected restored state" };
      }
      joyMask = ex.lowres_nx_get_joy_mask() >>> 0;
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
        frameCount: ex ? (ex.lowres_nx_get_frame_count() >>> 0) : 0,
        loadMs,
        frameMs,
        guestMs,
        abiMs,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses,
        fuelUsed: ex ? (ex.lowres_nx_get_fuel_used() >>> 0) : 0,
        memBytes: core ? FB_PIXELS + 48 + STORAGE_BYTES : 0,
        cycles: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !loaded || paused || (ex ? ex.lowres_nx_get_halted() !== 0 : true),
        frameDirty: ex ? ex.lowres_nx_get_frame_dirty() !== 0 : false,
        audioEvents: ex ? (ex.lowres_nx_get_audio_count() >>> 0) : 0,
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
      const ptr = ex.lowres_nx_get_storage_ptr() >>> 0;
      const len = ex.lowres_nx_get_storage_len() >>> 0;
      return new Uint8Array(core.memory.buffer.slice(ptr, ptr + len));
    },
    getAudioEvents: readAudioEventsFromCore,
    getVariables() {
      if (!loaded || !core) return EMPTY_FROZEN_VARS;
      if (cachedVars && cachedVarsGen === varCacheGen) return cachedVars;
      try {
        const ex = core.exports;
        const n = ex.lowres_nx_save_state() >>> 0;
        if (n === 0) return EMPTY_FROZEN_VARS;
        const ptr = ex.lowres_nx_get_state_ptr() >>> 0;
        const raw = new Uint8Array(core.memory.buffer, ptr, n);
        cachedVars = extractLnx1Variables(raw);
        cachedVarsGen = varCacheGen;
        return cachedVars;
      } catch {
        return EMPTY_FROZEN_VARS;
      }
    },
    readVariable(name) {
      if (!loaded || !core || typeof name !== "string" || name.length === 0 || FORBIDDEN_VAR_KEYS.has(name)) {
        return undefined;
      }
      if (!cachedVars || cachedVarsGen !== varCacheGen) {
        try {
          const ex = core.exports;
          const n = ex.lowres_nx_save_state() >>> 0;
          if (n === 0) return undefined;
          const ptr = ex.lowres_nx_get_state_ptr() >>> 0;
          const raw = new Uint8Array(core.memory.buffer, ptr, n);
          cachedVars = extractLnx1Variables(raw);
          cachedVarsGen = varCacheGen;
        } catch {
          return undefined;
        }
      }
      if (Object.prototype.hasOwnProperty.call(cachedVars, name)) return cachedVars[name];
      const upper = name.toUpperCase();
      if (!FORBIDDEN_VAR_KEYS.has(upper) && Object.prototype.hasOwnProperty.call(cachedVars, upper)) {
        return cachedVars[upper];
      }
      return undefined;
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
          vramSize: FB_PIXELS,
          regions: [],
        };
      }
      const ex = core.exports;
      return {
        pc: ex.lowres_nx_get_pc() >>> 0,
        sp: ex.lowres_nx_get_gosub_depth() >>> 0,
        registers: {
          ink: ex.lowres_nx_get_ink() >>> 0,
          cursorX: ex.lowres_nx_get_cursor_x() | 0,
          cursorY: ex.lowres_nx_get_cursor_y() | 0,
          joyMask: ex.lowres_nx_get_joy_mask() >>> 0,
          waitFrames: ex.lowres_nx_get_wait_frames() >>> 0,
          forDepth: ex.lowres_nx_get_for_depth() >>> 0,
          varCount: ex.lowres_nx_get_var_count() >>> 0,
          fuelUsed: ex.lowres_nx_get_fuel_used() >>> 0,
        },
        flags: {
          halted: ex.lowres_nx_get_halted() !== 0,
          paused,
        },
        cycleCount: 0,
        frameCount: ex.lowres_nx_get_frame_count() >>> 0,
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
      if (!loaded || !core) return new Uint8Array(0);
      const totalSize = FB_PIXELS + 48 + STORAGE_BYTES;
      if (!Number.isFinite(offset) || !Number.isFinite(length)) return new Uint8Array(0);
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) return new Uint8Array(0);
      const end = Math.min(totalSize, start + len);
      const out = new Uint8Array(end - start);
      const ex = core.exports;
      for (let i = 0; i < out.length; i++) {
        out[i] = ex.lowres_nx_read_byte(start + i) & 0xff;
      }
      return out;
    },
    writeMemory(offset, byte) {
      if (!loaded || !core || !core.memory || !core.memory.buffer || core.memory.buffer.detached) {
        return false;
      }
      const totalSize = FB_PIXELS + 48 + STORAGE_BYTES;
      if (!Number.isInteger(offset) || !Number.isInteger(byte)) return false;
      if (offset < 0 || offset >= totalSize) return false;
      try {
        const ex = core.exports;
        let ptr;
        if (offset < FB_PIXELS) {
          ptr = (ex.lowres_nx_get_fb_idx_ptr() >>> 0) + offset;
        } else if (offset < FB_PIXELS + 48) {
          ptr = (ex.lowres_nx_get_palette_ptr() >>> 0) + (offset - FB_PIXELS);
        } else {
          ptr = (ex.lowres_nx_get_storage_ptr() >>> 0) + (offset - FB_PIXELS - 48);
        }
        if (ptr >= core.memory.buffer.byteLength) return false;
        new Uint8Array(core.memory.buffer)[ptr] = byte & 0xff;
        return true;
      } catch {
        return false;
      }
    },
    getVramSnapshot() {
      return {
        width: WIDTH,
        height: HEIGHT,
        pixels: loaded && core ? readRgbaFromCore() : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options, extraOpts) {
  return createLowresNxAdapter(options, extraOpts);
}
