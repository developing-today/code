// Clean-room bounded LIKO-12 runtime adapter (Contract #3, Epic #31813 / #31705).
//
// Implements a clean-room subset of the public LIKO-12 / DiskOS specification:
// - Bounded .lk12 virtual disk parser (LK12;OSData; / LK12;OSGame; header and
//   ___section___ blocks: luacode, spritesheet, metadata).
// - Hard-rejects oversized disks (> 1 MiB), invalid magic, > 32 sections,
//   path traversal in headers/labels, invalid UTF-8 / null bytes, LuaJIT/Lua
//   binary bytecode (\x1bLJ, \x1bLua), and oversized spritesheets.
// - Fail-closed static AST security validator blocking require, ffi, io, os,
//   debug, package, load, loadstring, loadfile, dofile, getmetatable,
//   setmetatable, rawget, rawset, _G, _ENV, love, globalThis, process, eval.
// - Map-backed sandboxed Lua-subset AST interpreter with fuel/depth/allocation
//   limits, zero JS prototype exposure, zero eval/new Function, zero native DLLs,
//   zero LuaJIT FFI, zero LOVE host fs/net/wall-clock.
// - 192x128 16-color LIKO-12 palette framebuffer, clean-room 4x6 bitmap font,
//   private 4096 B save slot, and full id.vm-save/v1 state serialization with
//   O(N) 3-color cycle check on restore.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

const WIDTH = 192;
const HEIGHT = 128;
const FB_PIXELS = WIDTH * HEIGHT;
const MAX_ROM_BYTES = 1_048_576;
const MAX_SECTIONS = 32;
const MAX_SPRITESHEET_DIM = 256;
const STORAGE_BYTES = 4096;
const BUDGET_MS = 1000 / 60;
const DEFAULT_MAX_FUEL = 250_000;
const MAX_CALL_DEPTH = 48;
const MAX_AST_DEPTH = 48;
const MAX_TOKENS = 65_536;
const MAX_STRING_LEN = 16_384;
const MAX_IDENT_LEN = 256;
const MAX_TABLE_ENTRIES = 4096;
const MAX_TOTAL_ALLOC = 16_384;
const MAX_AUDIO_EVENTS = 128;

// Official public LIKO-12 16-color palette (based on public DiskOS palette).
const LIKO12_PALETTE = new Uint8Array([
  0x14, 0x0c, 0x1c, // 0 black
  0x44, 0x24, 0x34, // 1 dark brown/purple
  0x30, 0x34, 0x6d, // 2 dark blue
  0x4e, 0x4a, 0x4e, // 3 dark gray
  0x85, 0x4c, 0x30, // 4 brown
  0x34, 0x65, 0x24, // 5 dark green
  0xd0, 0x46, 0x48, // 6 red
  0x75, 0x71, 0x61, // 7 gray
  0x59, 0x7d, 0xce, // 8 blue
  0xd2, 0x7d, 0x2c, // 9 orange
  0x85, 0x95, 0xa1, // 10 light gray
  0x6d, 0xaa, 0x2c, // 11 green
  0xd2, 0xaa, 0x99, // 12 peach
  0x6d, 0xc2, 0xca, // 13 cyan
  0xda, 0xd4, 0x5e, // 14 yellow
  0xde, 0xee, 0xd6, // 15 white
]);

const KEY_TO_BTN = Object.freeze({
  ArrowLeft: 1,
  ArrowRight: 2,
  ArrowUp: 3,
  ArrowDown: 4,
  z: 5, Z: 5,
  x: 6, X: 6,
  Enter: 7, " ": 7,
});

const FORBIDDEN_GLOBALS = new Set([
  "require", "ffi", "io", "os", "debug", "package",
  "load", "loadstring", "loadfile", "dofile",
  "getmetatable", "setmetatable", "rawget", "rawset", "rawequal",
  "getfenv", "setfenv", "collectgarbage",
  "_G", "_ENV", "love", "globalThis", "process", "eval", "Function",
]);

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

export const LIKO12_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "liko12",
  profileId: "liko12-diskos-v1",
  displayName: "LIKO-12 (DiskOS Subset)",
  runtimeId: "liko12-lua-subset",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "LIKO-12",
    tier: "clean-room-subset",
    guestFormat: "LIKO-12 virtual disk (.lk12)",
    scope:
      "Clean-room sandboxed DiskOS Lua-subset AST interpreter (192x128 16-color, fixed_bytecode_vm = false, muted-metadata audio). Excludes LuaJIT, bytecode, FFI, native DLL bindings, and LOVE host APIs. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/liko12.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/liko12.mjs",
  status: "experimental",
  extensions: [".lk12"],
  limits: {
    maxRomBytes: MAX_ROM_BYTES,
    maxMemoryBytes: 4_194_304,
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
    upstreamUrl: "https://github.com/LIKO-12/LIKO-12",
    revision: "a222562d110cda1c0267369044daeec407eb99dc",
    noticesPath: "pkgs/id-explorer/platforms/notices/liko12.json",
  },
  cabinetRoute: "/try/system/liko12/",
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

function hasUnsafePath(val) {
  if (typeof val !== "string") return true;
  if (/[\x00-\x1f\x7f]/.test(val)) return true;
  if (val.includes("..") || val.includes("/") || val.includes("\\")) return true;
  if (/^[a-zA-Z]:/.test(val)) return true;
  return false;
}

/**
 * Strictly parse a LIKO-12 .lk12 virtual disk.
 * Rejects LuaJIT/Lua bytecode, invalid magic, oversized files/spritesheets,
 * excessive sections, path traversal in header fields, and invalid UTF-8.
 */
export function parseLk12Disk(inputBytes) {
  if (!(inputBytes instanceof Uint8Array) && !(inputBytes instanceof ArrayBuffer)) {
    return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
  }
  const bytes = inputBytes instanceof Uint8Array ? new Uint8Array(inputBytes) : new Uint8Array(inputBytes.slice(0));
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "LIKO-12 disk is empty" };
  }
  if (bytes.length > MAX_ROM_BYTES) {
    return { ok: false, code: "oversized_cartridge", reason: `LIKO-12 disk exceeds ${MAX_ROM_BYTES} bytes` };
  }
  // Check raw bytecode signatures (\x1bLJ = LuaJIT, \x1bLua = PUC Lua).
  for (let i = 0; i + 2 < bytes.length; i++) {
    if (bytes[i] === 0x1b && (
      (bytes[i + 1] === 0x4c && bytes[i + 2] === 0x4a) ||
      (i + 3 < bytes.length && bytes[i + 1] === 0x4c && bytes[i + 2] === 0x75 && bytes[i + 3] === 0x61)
    )) {
      return { ok: false, code: "bytecode_forbidden", reason: "binary Lua/LuaJIT bytecode is forbidden" };
    }
    if (bytes[i] === 0x00) {
      return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
    }
  }
  if (bytes[bytes.length - 1] === 0x00 || (bytes.length >= 2 && bytes[bytes.length - 2] === 0x00)) {
    return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
  }

  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LIKO-12 disk is not valid UTF-8" };
  }

  const lines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  const headerLine = lines[0] || "";
  const headerMatch = headerLine.match(/^LK12;(OSData|OSGame);(.*)$/);
  if (!headerMatch) {
    return { ok: false, code: "invalid_magic", reason: "missing LK12;OSData; or LK12;OSGame; header" };
  }
  const diskKind = headerMatch[1];
  const headerParts = headerMatch[2].split(";").filter((p) => p.length > 0);
  const metadata = new Map();
  for (const part of headerParts) {
    const eq = part.indexOf("=");
    if (eq > 0) {
      const k = part.slice(0, eq).trim();
      const v = part.slice(eq + 1).trim();
      if (hasUnsafePath(k) || hasUnsafePath(v)) {
        return { ok: false, code: "path_traversal", reason: `unsafe metadata '${k}=${v}' in LK12 header` };
      }
      metadata.set(k, v);
    } else if (/[\x00-\x1f\x7f]/.test(part)) {
      return { ok: false, code: "corrupt_header", reason: "control character in LK12 header" };
    } else if (hasUnsafePath(part)) {
      return { ok: false, code: "path_traversal", reason: `unsafe header field '${part}'` };
    }
  }

  // Parse ___section___ blocks.
  const sections = new Map();
  let curSection = null;
  let curLines = [];
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i];
    const secMatch = line.match(/^___(.*)___([ \t]*)$/);
    if (secMatch) {
      const name = secMatch[1];
      const trailing = secMatch[2];
      if (hasUnsafePath(name)) {
        return { ok: false, code: "path_traversal", reason: `unsafe section name '${name}'` };
      }
      if (trailing.length > 0 || name === "" || name === "." || !/^[a-zA-Z0-9_.-]+$/.test(name)) {
        return { ok: false, code: "invalid_section", reason: `invalid section name '${name}'` };
      }
      if (curSection !== null) {
        sections.set(curSection, curLines.join("\n"));
      }
      if (sections.has(name) || curSection === name) {
        return { ok: false, code: "duplicate_section", reason: `duplicate section '${name}' in LIKO-12 disk` };
      }
      if (sections.size >= MAX_SECTIONS) {
        return { ok: false, code: "too_many_sections", reason: `LIKO-12 disk exceeds ${MAX_SECTIONS} sections` };
      }
      curSection = name;
      curLines = [];
      continue;
    }
    if (curSection !== null) {
      curLines.push(line);
    }
  }
  if (curSection !== null) {
    sections.set(curSection, curLines.join("\n"));
  }

  const code = sections.get("luacode") ?? "";
  if (!code.trim()) {
    return { ok: false, code: "missing_luacode", reason: "LIKO-12 disk missing ___luacode___ section" };
  }

  // Optional spritesheet parsing (hex nibbles per pixel, WxH validated).
  let spriteW = 0;
  let spriteH = 0;
  let sprites = new Uint8Array(0);
  if (sections.has("spritesheet")) {
    const rawSheet = sections.get("spritesheet").trim();
    if (rawSheet) {
      const sheetLines = rawSheet.split("\n").map((l) => l.trim()).filter(Boolean);
      let startIdx = 0;
      const dimMatch = sheetLines[0].match(/^(\d+)x(\d+)$/i);
      if (dimMatch) {
        spriteW = parseInt(dimMatch[1], 10);
        spriteH = parseInt(dimMatch[2], 10);
        startIdx = 1;
      } else {
        spriteW = sheetLines[0].length;
        spriteH = sheetLines.length;
      }
      if (spriteW < 1 || spriteH < 1 || spriteW > MAX_SPRITESHEET_DIM || spriteH > MAX_SPRITESHEET_DIM) {
        return {
          ok: false,
          code: "invalid_spritesheet",
          reason: `spritesheet dimensions ${spriteW}x${spriteH} exceed ${MAX_SPRITESHEET_DIM}x${MAX_SPRITESHEET_DIM}`,
        };
      }
      const dataLines = sheetLines.slice(startIdx);
      if (dataLines.length < spriteH) {
        return { ok: false, code: "invalid_spritesheet", reason: "truncated spritesheet rows" };
      }
      sprites = new Uint8Array(spriteW * spriteH);
      for (let y = 0; y < spriteH; y++) {
        const row = dataLines[y];
        if (row.length < spriteW) {
          return { ok: false, code: "invalid_spritesheet", reason: `truncated spritesheet row ${y}` };
        }
        for (let x = 0; x < spriteW; x++) {
          const nib = parseInt(row[x], 16);
          if (!Number.isInteger(nib) || nib < 0 || nib > 15) {
            return { ok: false, code: "invalid_spritesheet", reason: `invalid hex pixel '${row[x]}' at (${x},${y})` };
          }
          sprites[y * spriteW + x] = nib;
        }
      }
    }
  }

  return {
    ok: true,
    diskKind,
    metadata,
    code,
    sectionCount: sections.size,
    spriteW,
    spriteH,
    sprites,
  };
}

// ---------- Lua-subset Lexer ----------

const LUA_KEYWORDS = new Set([
  "and", "break", "do", "else", "elseif", "end",
  "false", "for", "function", "if", "in", "local",
  "nil", "not", "or", "repeat", "return", "then",
  "true", "until", "while",
]);

function lexLua(source) {
  const tokens = [];
  let i = 0;
  let line = 1;
  const n = source.length;

  while (i < n) {
    if (tokens.length > MAX_TOKENS) throw makeError("token_limit", "source exceeds token limit");
    const ch = source[i];
    if (ch === " " || ch === "\t" || ch === "\r") { i++; continue; }
    if (ch === "\n") { line++; i++; continue; }
    if (ch === "-" && source[i + 1] === "-") {
      if (source.slice(i + 2, i + 4) === "[[") {
        i += 4;
        while (i < n && source.slice(i, i + 2) !== "]]") {
          if (source[i] === "\n") line++;
          i++;
        }
        i += 2;
      } else {
        while (i < n && source[i] !== "\n") i++;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      const startLine = line;
      const quote = ch;
      i++;
      let val = "";
      let closed = false;
      while (i < n) {
        if (source[i] === quote) { i++; closed = true; break; }
        if (source[i] === "\\") {
          i++;
          if (i >= n) break;
          const esc = source[i++];
          if (esc === "n") val += "\n";
          else if (esc === "t") val += "\t";
          else if (esc === "r") val += "\r";
          else val += esc;
        } else {
          if (source[i] === "\n") line++;
          val += source[i++];
        }
        if (val.length > MAX_STRING_LEN) throw makeError("memory_limit", "string literal too long");
      }
      if (!closed) throw makeError("syntax_error", `unterminated string at line ${startLine}`);
      tokens.push({ type: "STR", value: val, line: startLine });
      continue;
    }
    if (ch >= "0" && ch <= "9") {
      const start = i;
      if (ch === "0" && (source[i + 1] === "x" || source[i + 1] === "X")) {
        i += 2;
        const hexStart = i;
        while (i < n && /[0-9a-fA-F]/.test(source[i])) i++;
        if (i === hexStart) {
          throw makeError("syntax_error", `invalid hex literal at line ${line}`);
        }
        const hexVal = parseInt(source.slice(hexStart, i), 16);
        if (!Number.isFinite(hexVal)) throw makeError("syntax_error", `invalid hex literal at line ${line}`);
        tokens.push({ type: "NUM", value: hexVal, line });
      } else {
        while (i < n && /[0-9]/.test(source[i])) i++;
        if (source[i] === "." && source[i + 1] !== ".") {
          i++;
          while (i < n && /[0-9]/.test(source[i])) i++;
        }
        if (source[i] === "e" || source[i] === "E") {
          i++;
          if (source[i] === "+" || source[i] === "-") i++;
          while (i < n && /[0-9]/.test(source[i])) i++;
        }
        const num = Number(source.slice(start, i));
        if (!Number.isFinite(num)) throw makeError("syntax_error", `invalid number at line ${line}`);
        tokens.push({ type: "NUM", value: num, line });
      }
      continue;
    }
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
      tokens.push({ type: LUA_KEYWORDS.has(word) ? "KW" : "ID", value: word, line });
      continue;
    }
    const two = source.slice(i, i + 2);
    if (["==", "~=", "<=", ">=", "..", "//", "<<", ">>"].includes(two)) {
      tokens.push({ type: "OP", value: two, line });
      i += 2;
      continue;
    }
    if ("+-*/%^#&|~<>=".includes(ch)) {
      tokens.push({ type: "OP", value: ch, line });
      i++;
      continue;
    }
    if ("(){}[],.;:".includes(ch)) {
      tokens.push({ type: "PUNCT", value: ch, line });
      i++;
      continue;
    }
    throw makeError("syntax_error", `unexpected character '${ch}' at line ${line}`);
  }
  tokens.push({ type: "EOF", value: "", line });
  return tokens;
}

// ---------- Lua-subset Recursive-Descent Parser ----------

function parseLua(source) {
  const tokens = lexLua(source);
  let pos = 0;
  const peek = (off = 0) => tokens[pos + off] || tokens[tokens.length - 1];
  const consume = () => tokens[pos++];
  const match = (type, value) => {
    const t = peek();
    if (t.type === type && (value === undefined || t.value === value)) { pos++; return t; }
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

  function isBlockEnd(t) {
    return t.type === "EOF" || (t.type === "KW" && ["end", "else", "elseif", "until"].includes(t.value));
  }

  function parseBlock(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
    const stmts = [];
    while (!isBlockEnd(peek())) {
      if (match("PUNCT", ";")) continue;
      stmts.push(parseStmt(depth + 1));
      match("PUNCT", ";");
    }
    return stmts;
  }

  function parseParams() {
    expect("PUNCT", "(");
    const params = [];
    while (!(peek().type === "PUNCT" && peek().value === ")")) {
      params.push(expect("ID").value);
      if (!match("PUNCT", ",")) break;
    }
    expect("PUNCT", ")");
    return params;
  }

  function parseStmt(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "nesting too deep");
    const t = peek();
    if (t.type === "KW" && t.value === "local") {
      consume();
      if (match("KW", "function")) {
        const name = expect("ID").value;
        const params = parseParams();
        const body = parseBlock(depth + 1);
        expect("KW", "end");
        return { type: "LocalFunc", name, params, body, line: t.line };
      }
      const names = [expect("ID").value];
      while (match("PUNCT", ",")) names.push(expect("ID").value);
      const values = [];
      if (match("OP", "=")) {
        do { values.push(parseExpr(depth + 1)); } while (match("PUNCT", ","));
      }
      return { type: "Local", names, values, line: t.line };
    }
    if (t.type === "KW" && t.value === "function") {
      consume();
      let target = { type: "Ident", name: expect("ID").value, line: t.line };
      while (match("PUNCT", ".")) {
        target = { type: "Member", object: target, prop: expect("ID").value, line: t.line };
      }
      const params = parseParams();
      const body = parseBlock(depth + 1);
      expect("KW", "end");
      return { type: "Assign", targets: [target], values: [{ type: "FuncExpr", params, body, line: t.line }], line: t.line };
    }
    if (t.type === "KW" && t.value === "if") {
      consume();
      const test = parseExpr(depth + 1);
      expect("KW", "then");
      const branches = [{ test, body: parseBlock(depth + 1) }];
      let orelse = [];
      while (match("KW", "elseif")) {
        const eTest = parseExpr(depth + 1);
        expect("KW", "then");
        branches.push({ test: eTest, body: parseBlock(depth + 1) });
      }
      if (match("KW", "else")) {
        orelse = parseBlock(depth + 1);
      }
      expect("KW", "end");
      return { type: "If", branches, orelse, line: t.line };
    }
    if (t.type === "KW" && t.value === "while") {
      consume();
      const test = parseExpr(depth + 1);
      expect("KW", "do");
      const body = parseBlock(depth + 1);
      expect("KW", "end");
      return { type: "While", test, body, line: t.line };
    }
    if (t.type === "KW" && t.value === "repeat") {
      consume();
      const body = parseBlock(depth + 1);
      expect("KW", "until");
      const test = parseExpr(depth + 1);
      return { type: "Repeat", body, test, line: t.line };
    }
    if (t.type === "KW" && t.value === "for") {
      consume();
      const first = expect("ID").value;
      if (match("OP", "=")) {
        const start = parseExpr(depth + 1);
        expect("PUNCT", ",");
        const stop = parseExpr(depth + 1);
        const step = match("PUNCT", ",") ? parseExpr(depth + 1) : null;
        expect("KW", "do");
        const body = parseBlock(depth + 1);
        expect("KW", "end");
        return { type: "ForNum", name: first, start, stop, step, body, line: t.line };
      }
      const names = [first];
      while (match("PUNCT", ",")) names.push(expect("ID").value);
      expect("KW", "in");
      const iterExprs = [parseExpr(depth + 1)];
      while (match("PUNCT", ",")) iterExprs.push(parseExpr(depth + 1));
      expect("KW", "do");
      const body = parseBlock(depth + 1);
      expect("KW", "end");
      return { type: "ForIn", names, iterExprs, body, line: t.line };
    }
    if (t.type === "KW" && t.value === "return") {
      consume();
      const values = [];
      if (!isBlockEnd(peek()) && !(peek().type === "PUNCT" && peek().value === ";")) {
        do { values.push(parseExpr(depth + 1)); } while (match("PUNCT", ","));
      }
      return { type: "Return", values, line: t.line };
    }
    if (t.type === "KW" && t.value === "break") {
      consume();
      return { type: "Break", line: t.line };
    }
    if (t.type === "KW" && t.value === "do") {
      consume();
      const body = parseBlock(depth + 1);
      expect("KW", "end");
      return { type: "Do", body, line: t.line };
    }

    const first = parsePostfix(depth + 1);
    if (peek().type === "OP" && peek().value === "=" || peek().type === "PUNCT" && peek().value === ",") {
      const targets = [first];
      while (match("PUNCT", ",")) targets.push(parsePostfix(depth + 1));
      expect("OP", "=");
      const values = [];
      do { values.push(parseExpr(depth + 1)); } while (match("PUNCT", ","));
      return { type: "Assign", targets, values, line: t.line };
    }
    return { type: "ExprStmt", expr: first, line: t.line };
  }

  function parseExpr(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression nesting too deep");
    return parseOr(depth);
  }
  function parseOr(depth) {
    let l = parseAnd(depth);
    let d = depth;
    while (match("KW", "or")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      l = { type: "BinOp", op: "or", left: l, right: parseAnd(d), line: l.line };
    }
    return l;
  }
  function parseAnd(depth) {
    let l = parseCompare(depth);
    let d = depth;
    while (match("KW", "and")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      l = { type: "BinOp", op: "and", left: l, right: parseCompare(d), line: l.line };
    }
    return l;
  }
  function parseCompare(depth) {
    let l = parseBitOr(depth);
    let d = depth;
    while (peek().type === "OP" && ["==", "~=", "<", "<=", ">", ">="].includes(peek().value)) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      l = { type: "BinOp", op, left: l, right: parseBitOr(d), line: l.line };
    }
    return l;
  }
  function parseBitOr(depth) {
    let l = parseBitXor(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "|") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      l = { type: "BinOp", op: "|", left: l, right: parseBitXor(d), line: l.line };
    }
    return l;
  }
  function parseBitXor(depth) {
    let l = parseBitAnd(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "~") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      l = { type: "BinOp", op: "~", left: l, right: parseBitAnd(d), line: l.line };
    }
    return l;
  }
  function parseBitAnd(depth) {
    let l = parseShift(depth);
    let d = depth;
    while (peek().type === "OP" && peek().value === "&") {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      consume();
      l = { type: "BinOp", op: "&", left: l, right: parseShift(d), line: l.line };
    }
    return l;
  }
  function parseShift(depth) {
    let l = parseConcat(depth);
    let d = depth;
    while (peek().type === "OP" && (peek().value === "<<" || peek().value === ">>")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      l = { type: "BinOp", op, left: l, right: parseConcat(d), line: l.line };
    }
    return l;
  }
  function parseConcat(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const l = parseAdd(depth);
    if (peek().type === "OP" && peek().value === "..") {
      consume();
      return { type: "BinOp", op: "..", left: l, right: parseConcat(depth + 1), line: l.line };
    }
    return l;
  }
  function parseAdd(depth) {
    let l = parseMul(depth);
    let d = depth;
    while (peek().type === "OP" && (peek().value === "+" || peek().value === "-")) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      l = { type: "BinOp", op, left: l, right: parseMul(d), line: l.line };
    }
    return l;
  }
  function parseMul(depth) {
    let l = parseUnary(depth);
    let d = depth;
    while (peek().type === "OP" && ["*", "/", "//", "%"].includes(peek().value)) {
      if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
      const op = consume().value;
      l = { type: "BinOp", op, left: l, right: parseUnary(d), line: l.line };
    }
    return l;
  }
  function parseUnary(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const t = peek();
    if ((t.type === "KW" && t.value === "not") || (t.type === "OP" && ["-", "#", "~"].includes(t.value))) {
      consume();
      return { type: "Unary", op: t.value, arg: parseUnary(depth + 1), line: t.line };
    }
    return parsePow(depth);
  }
  function parsePow(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const l = parsePostfix(depth);
    if (peek().type === "OP" && peek().value === "^") {
      consume();
      return { type: "BinOp", op: "^", left: l, right: parseUnary(depth + 1), line: l.line };
    }
    return l;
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
        while (!(peek().type === "PUNCT" && peek().value === ")")) {
          args.push(parseExpr(d));
          if (!match("PUNCT", ",")) break;
        }
        expect("PUNCT", ")");
        expr = { type: "Call", callee: expr, args, line: t.line };
      } else if (t.type === "PUNCT" && t.value === ".") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        const prop = expect("ID").value;
        expr = { type: "Member", object: expr, prop, line: t.line };
      } else if (t.type === "PUNCT" && t.value === "[") {
        if (++d > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
        consume();
        const index = parseExpr(d);
        expect("PUNCT", "]");
        expr = { type: "Index", object: expr, index, line: t.line };
      } else {
        break;
      }
    }
    return expr;
  }
  function parsePrimary(depth) {
    if (depth > MAX_AST_DEPTH) throw makeError("ast_depth", "expression too deeply nested");
    const t = peek();
    if (t.type === "NUM") { consume(); return { type: "Literal", value: t.value, line: t.line }; }
    if (t.type === "STR") { consume(); return { type: "Literal", value: t.value, line: t.line }; }
    if (t.type === "KW" && t.value === "true") { consume(); return { type: "Literal", value: true, line: t.line }; }
    if (t.type === "KW" && t.value === "false") { consume(); return { type: "Literal", value: false, line: t.line }; }
    if (t.type === "KW" && t.value === "nil") { consume(); return { type: "Literal", value: null, line: t.line }; }
    if (t.type === "ID") { consume(); return { type: "Ident", name: t.value, line: t.line }; }
    if (t.type === "KW" && t.value === "function") {
      consume();
      const params = parseParams();
      const body = parseBlock(depth + 1);
      expect("KW", "end");
      return { type: "FuncExpr", params, body, line: t.line };
    }
    if (t.type === "PUNCT" && t.value === "(") {
      consume();
      const e = parseExpr(depth + 1);
      expect("PUNCT", ")");
      return e;
    }
    if (t.type === "PUNCT" && t.value === "{") {
      consume();
      const fields = [];
      while (!(peek().type === "PUNCT" && peek().value === "}")) {
        if (peek().type === "PUNCT" && peek().value === "[") {
          consume();
          const key = parseExpr(depth + 1);
          expect("PUNCT", "]");
          expect("OP", "=");
          const value = parseExpr(depth + 1);
          fields.push({ key, value });
        } else if (peek().type === "ID" && peek(1).type === "OP" && peek(1).value === "=") {
          const k = consume().value;
          consume();
          const value = parseExpr(depth + 1);
          fields.push({ key: { type: "Literal", value: k, line: t.line }, value });
        } else {
          fields.push({ key: null, value: parseExpr(depth + 1) });
        }
        if (!match("PUNCT", ",") && !match("PUNCT", ";")) break;
      }
      expect("PUNCT", "}");
      return { type: "Table", fields, line: t.line };
    }
    throw makeError("syntax_error", `unexpected token '${t.value}' at line ${t.line}`);
  }

  const body = parseBlock(0);
  expect("EOF");
  return { type: "Chunk", body };
}

// ---------- Fail-Closed Static Security Validator ----------

function validateLuaAstSecurity(node) {
  if (!node || typeof node !== "object") return;
  if (Array.isArray(node)) {
    for (const item of node) validateLuaAstSecurity(item);
    return;
  }
  if (node.type === "Ident" && FORBIDDEN_GLOBALS.has(node.name)) {
    throw makeError("forbidden_api", `'${node.name}' is forbidden in LIKO-12 sandbox`);
  }
  if (node.type === "Member" && (node.prop === "__proto__" || node.prop === "constructor" || node.prop === "prototype")) {
    throw makeError("forbidden_api", `property '${node.prop}' is forbidden in LIKO-12 sandbox`);
  }
  for (const key of Object.keys(node)) {
    if (key === "type" || key === "line") continue;
    const val = node[key];
    if (val && typeof val === "object") validateLuaAstSecurity(val);
  }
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

const BREAK_SIG = { sig: "break" };
const luaTruthy = (v) => v !== null && v !== false;

function luaStr(v) {
  if (v === null || v === undefined) return "nil";
  if (v === true) return "true";
  if (v === false) return "false";
  if (typeof v === "number" || typeof v === "string") return String(v);
  return `<${v.kind || "val"}>`;
}

function createLiko12Vm(disk, maxFuel) {
  const fb = new Uint8Array(FB_PIXELS);
  const storage = new Uint8Array(STORAGE_BYTES);
  const palMap = new Uint8Array(16);
  const paltMap = new Uint8Array(16);
  for (let i = 0; i < 16; i++) palMap[i] = i;
  paltMap[0] = 1;

  let drawColor = 15;
  const buttons = new Uint8Array(16);
  const prevButtons = new Uint8Array(16);
  const audioEvents = [];
  let frameCount = 0;
  let fuelUsed = 0;
  let callDepth = 0;
  let totalAlloc = 0;
  let halted = false;
  let dirty = true;
  let lastError = null;
  let rngState = 0x85ebca6b;

  const globals = new Map();
  const funcsById = new Map();
  const astFuncMap = new Map();

  function spendFuel(n = 1) {
    if (!Number.isFinite(n) || n < 0 || fuelUsed + n > maxFuel) {
      throw makeError("fuel_exhausted", `exceeded fuel budget (${maxFuel})`);
    }
    fuelUsed += n;
  }
  function chargeAlloc(n = 1) {
    totalAlloc += n;
    if (totalAlloc > MAX_TOTAL_ALLOC) throw makeError("alloc_limit", `exceeded allocation cap (${MAX_TOTAL_ALLOC})`);
  }

  function requireFinite(v, code = "numeric_overflow", msg = "non-finite numeric result") {
    if (!Number.isFinite(v)) throw makeError(code, msg);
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

  function mapColor(c) {
    const raw = toNum(c ?? drawColor);
    if (!Number.isFinite(raw)) return palMap[drawColor & 0x0f] & 0x0f;
    const idx = ((Math.trunc(raw) % 16) + 16) % 16;
    return palMap[idx] & 0x0f;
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
    const c = mapColor(col);
    setPixelIndex(nx, ny, c);
  }
  function getPixel(x, y) {
    const nx = toNum(x);
    const ny = toNum(y);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) return 0;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    if (ix < 0 || ix >= WIDTH || iy < 0 || iy >= HEIGHT) return 0;
    return fb[iy * WIDTH + ix];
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
    const c = mapColor(col);
    if (!Number.isFinite(nx1) || !Number.isFinite(ny1) || !Number.isFinite(nx2) || !Number.isFinite(ny2)) return;
    drawLineColor(nx1, ny1, nx2, ny2, c);
  }
  function drawRectFill(x, y, w, h, col) {
    const nx = toCoord(x);
    const ny = toCoord(y);
    const nw = toCoord(w);
    const nh = toCoord(h);
    const c = mapColor(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny) || !Number.isFinite(nw) || !Number.isFinite(nh)) return;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    const iw = Math.trunc(nw);
    const ih = Math.trunc(nh);
    if (iw <= 0 || ih <= 0) return;
    const x0 = Math.max(0, ix);
    const y0 = Math.max(0, iy);
    const x1 = Math.min(WIDTH, ix + iw);
    const y1 = Math.min(HEIGHT, iy + ih);
    const cw = x1 - x0;
    const ch = y1 - y0;
    if (!(cw > 0 && ch > 0)) return;
    spendFuel(Math.max(1, Math.ceil((cw * ch) / 8)));
    for (let py = y0; py < y1; py++) {
      const row = py * WIDTH;
      for (let px = x0; px < x1; px++) fb[row + px] = c;
    }
    dirty = true;
  }
  function drawRect(x, y, w, h, col) {
    const nx = toCoord(x);
    const ny = toCoord(y);
    const nw = toCoord(w);
    const nh = toCoord(h);
    const c = mapColor(col);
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
  function drawCircleFill(cx, cy, r, col) {
    const ncx = toCoord(cx);
    const ncy = toCoord(cy);
    const nr = toCoord(r);
    const c = mapColor(col);
    if (!Number.isFinite(ncx) || !Number.isFinite(ncy) || !Number.isFinite(nr)) return;
    const ix = Math.trunc(ncx);
    const iy = Math.trunc(ncy);
    const ir = Math.trunc(nr);
    if (ir < 0) return;
    if (ix + ir < 0 || ix - ir >= WIDTH || iy + ir < 0 || iy - ir >= HEIGHT) return;
    const rr = Math.min(ir, Math.max(WIDTH, HEIGHT) * 2);
    const r2 = rr * rr;
    const y0 = Math.max(0, iy - rr);
    const y1 = Math.min(HEIGHT - 1, iy + rr);
    const x0 = Math.max(0, ix - rr);
    const x1 = Math.min(WIDTH - 1, ix + rr);
    if (x0 > x1 || y0 > y1) return;
    const rowFuel = Math.max(1, Math.ceil((x1 - x0 + 1) / 8));
    let wrote = false;
    for (let py = y0; py <= y1; py++) {
      spendFuel(rowFuel);
      const dy = py - iy;
      const dy2 = dy * dy;
      const row = py * WIDTH;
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
  function drawCircle(cx, cy, r, col) {
    const ncx = toCoord(cx);
    const ncy = toCoord(cy);
    const nr = toCoord(r);
    const c = mapColor(col);
    if (!Number.isFinite(ncx) || !Number.isFinite(ncy) || !Number.isFinite(nr)) return;
    const ix = Math.trunc(ncx);
    const iy = Math.trunc(ncy);
    const ir = Math.trunc(nr);
    if (ir < 0) return;
    if (ix + ir < 0 || ix - ir >= WIDTH || iy + ir < 0 || iy - ir >= HEIGHT) return;
    if (ir > Math.max(WIDTH, HEIGHT) * 2) {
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
      else { x--; err += 2 * (y - x + 1); }
    }
  }
  function drawPrint(text, x, y, col) {
    const nx = toNum(x ?? 0);
    const ny = toNum(y ?? 0);
    const c = mapColor(col);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) return;
    const str = luaStr(text);
    spendFuel(Math.max(1, Math.ceil(str.length * 2)));
    let cx = Math.trunc(nx);
    let cy = Math.trunc(ny);
    const startX = cx;
    for (let k = 0; k < str.length; k++) {
      const ch = str[k];
      if (ch === "\n") { cx = startX; cy += 6; continue; }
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
  function drawSprite(id, x, y, scale = 1, flipX = false, flipY = false) {
    if (!disk.sprites.length || disk.spriteW < 8 || disk.spriteH < 8) return;
    const numId = toNum(id);
    const nx = toNum(x);
    const ny = toNum(y);
    const rawScale = toNum(scale || 1);
    if (!Number.isFinite(numId) || !Number.isFinite(nx) || !Number.isFinite(ny) || !Number.isFinite(rawScale)) return;
    const idx = Math.trunc(numId);
    if (idx < 0) return;
    const cols = Math.floor(disk.spriteW / 8);
    const sx0 = (idx % cols) * 8;
    const sy0 = Math.floor(idx / cols) * 8;
    if (sy0 + 8 > disk.spriteH) return;
    const ix = Math.trunc(nx);
    const iy = Math.trunc(ny);
    const sc = Math.max(1, Math.min(4, Math.trunc(rawScale)));
    if (ix + 8 * sc <= 0 || ix >= WIDTH || iy + 8 * sc <= 0 || iy >= HEIGHT) {
      spendFuel(1);
      return;
    }
    spendFuel(16);
    for (let py = 0; py < 8; py++) {
      const sy = sy0 + (flipY ? 7 - py : py);
      for (let px = 0; px < 8; px++) {
        const sx = sx0 + (flipX ? 7 - px : px);
        const col = disk.sprites[sy * disk.spriteW + sx];
        if (paltMap[col]) continue;
        drawRectFill(ix + px * sc, iy + py * sc, sc, sc, col);
      }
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

  function makeTable(entries = [], readonly = false, stdlibName = null) {
    const map = new Map(entries);
    return readonly ? { kind: "table", map, readonly: true, stdlibName } : { kind: "table", map };
  }
  function makeNative(fn) {
    return { kind: "native", fn };
  }

  // DiskOS safe API table.
  const clearFn = makeNative((a) => {
    spendFuel(Math.max(1, Math.ceil(FB_PIXELS / 128)));
    const c = a.length > 0 ? mapColor(a[0]) : 0;
    fb.fill(c);
    dirty = true;
    return null;
  });
  const pointFn = makeNative((a) => { setPixel(a[0], a[1], a[2]); return null; });
  const rectFn = makeNative((a) => { drawRect(a[0], a[1], a[2], a[3], a[4]); return null; });
  const rectFillFn = makeNative((a) => { drawRectFill(a[0], a[1], a[2], a[3], a[4]); return null; });
  const circFn = makeNative((a) => { drawCircle(a[0], a[1], a[2], a[3]); return null; });
  const circFillFn = makeNative((a) => { drawCircleFill(a[0], a[1], a[2], a[3]); return null; });

  function minArgs(a) {
    if (a.length === 0) throw makeError("value_error", "min expects at least one argument");
    spendFuel(Math.max(1, Math.ceil(a.length / 8)));
    let best = requireFinite(toNum(a[0]), "value_error");
    for (let i = 1; i < a.length; i++) {
      const v = requireFinite(toNum(a[i]), "value_error");
      if (v < best) best = v;
    }
    return best;
  }
  function maxArgs(a) {
    if (a.length === 0) throw makeError("value_error", "max expects at least one argument");
    spendFuel(Math.max(1, Math.ceil(a.length / 8)));
    let best = requireFinite(toNum(a[0]), "value_error");
    for (let i = 1; i < a.length; i++) {
      const v = requireFinite(toNum(a[i]), "value_error");
      if (v > best) best = v;
    }
    return best;
  }

  const mathTbl = makeTable([
    ["pi", Math.PI],
    ["abs", makeNative((a) => requireFinite(Math.abs(toNum(a[0])), "value_error"))],
    ["floor", makeNative((a) => requireFinite(Math.floor(toNum(a[0])), "value_error"))],
    ["ceil", makeNative((a) => requireFinite(Math.ceil(toNum(a[0])), "value_error"))],
    ["sin", makeNative((a) => requireFinite(Math.sin(toNum(a[0])), "value_error"))],
    ["cos", makeNative((a) => requireFinite(Math.cos(toNum(a[0])), "value_error"))],
    ["sqrt", makeNative((a) => {
      const v = toNum(a[0]);
      if (!Number.isFinite(v) || v < 0) throw makeError("value_error", "math.sqrt domain error");
      return Math.sqrt(v);
    })],
    ["min", makeNative(minArgs)],
    ["max", makeNative(maxArgs)],
    ["random", makeNative((a) => {
      const r = nextRng() / 0x100000000;
      if (a.length === 0) return r;
      if (a.length === 1) {
        const hi = Math.trunc(requireFinite(toNum(a[0]), "value_error"));
        if (hi < 1) throw makeError("value_error", "math.random interval is empty");
        return requireFinite(1 + Math.floor(r * hi), "value_error");
      }
      const lo = Math.trunc(requireFinite(toNum(a[0]), "value_error"));
      const hi = Math.trunc(requireFinite(toNum(a[1]), "value_error"));
      if (lo > hi) throw makeError("value_error", "math.random interval is empty");
      const span = requireFinite(hi - lo + 1, "value_error");
      return requireFinite(lo + Math.floor(r * span), "value_error");
    })],
  ], true, "math");

  const stringTbl = makeTable([
    ["len", makeNative((a) => luaStr(a[0]).length)],
    ["upper", makeNative((a) => {
      const s = luaStr(a[0]);
      spendFuel(Math.max(1, Math.ceil(s.length / 4)));
      const out = s.toUpperCase();
      if (out.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
      return out;
    })],
    ["lower", makeNative((a) => {
      const s = luaStr(a[0]);
      spendFuel(Math.max(1, Math.ceil(s.length / 4)));
      const out = s.toLowerCase();
      if (out.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
      return out;
    })],
    ["sub", makeNative((a) => {
      const s = luaStr(a[0]);
      let start = Math.trunc(toNum(a[1] ?? 1));
      let end = a[2] !== undefined ? Math.trunc(toNum(a[2])) : s.length;
      if (!Number.isFinite(start) || !Number.isFinite(end)) return "";
      if (start < 0) start = s.length + start + 1;
      if (end < 0) end = s.length + end + 1;
      start = Math.max(1, start);
      end = Math.min(s.length, end);
      if (end < start) return "";
      spendFuel(Math.max(1, Math.ceil((end - start + 1) / 32)));
      return s.slice(start - 1, end);
    })],
    ["format", makeNative((a) => {
      if (a.length < 1 || a[0] === undefined || a[0] === null) {
        throw makeError("missing_format_arg", "string.format expects format string");
      }
      const fmt = luaStr(a[0]);
      spendFuel(Math.max(1, Math.ceil(fmt.length / 8)));
      let idx = 1;
      let out = "";
      for (let i = 0; i < fmt.length; i++) {
        let piece;
        if (fmt[i] === "%" && i + 1 < fmt.length && (fmt[i + 1] === "s" || fmt[i + 1] === "d")) {
          const spec = fmt[i + 1];
          i++;
          if (idx >= a.length) {
            throw makeError("missing_format_arg", `string.format missing argument #${idx}`);
          }
          const val = a[idx++];
          piece = spec === "d" ? String(Math.trunc(toNum(val ?? 0))) : luaStr(val);
          if (piece.length > 8) spendFuel(Math.ceil(piece.length / 8));
        } else {
          piece = fmt[i];
        }
        if (out.length + piece.length > MAX_STRING_LEN) {
          throw makeError("string_limit", `string.format output exceeds ${MAX_STRING_LEN} chars`);
        }
        out += piece;
      }
      return out;
    })],
  ], true, "string");

  const tableTbl = makeTable([
    ["insert", makeNative((a) => {
      const tbl = a[0];
      if (!tbl || tbl.kind !== "table") throw makeError("type_error", "table.insert expects table");
      if (tbl.readonly) throw makeError("readonly_stdlib", "cannot modify read-only stdlib table");
      if (tbl.map.size >= MAX_TABLE_ENTRIES) throw makeError("memory_limit", "table exceeds cap");
      let idx = 1;
      while (tbl.map.has(idx)) {
        if ((idx & 7) === 0) spendFuel(1);
        idx++;
      }
      tbl.map.set(idx, a[1] ?? null);
      chargeAlloc(1);
      return null;
    })],
    ["remove", makeNative((a) => {
      const tbl = a[0];
      if (!tbl || tbl.kind !== "table") throw makeError("type_error", "table.remove expects table");
      if (tbl.readonly) throw makeError("readonly_stdlib", "cannot modify read-only stdlib table");
      let idx = a.length > 1 ? Math.trunc(toNum(a[1])) : 0;
      if (idx === 0) {
        while (tbl.map.has(idx + 1)) {
          idx++;
          if ((idx & 7) === 0) spendFuel(1);
        }
      }
      const val = tbl.map.get(idx) ?? null;
      tbl.map.delete(idx);
      return val;
    })],
  ], true, "table");

  const stdlibByName = new Map([
    ["math", mathTbl],
    ["string", stringTbl],
    ["table", tableTbl],
  ]);

  const initialGlobals = [
    ["clear", clearFn], ["cls", clearFn],
    ["point", pointFn], ["pset", pointFn],
    ["pget", makeNative((a) => getPixel(a[0], a[1]))],
    ["color", makeNative((a) => {
      if (a.length > 0 && a[0] !== null) {
        const raw = toNum(a[0]);
        if (Number.isFinite(raw)) {
          drawColor = ((Math.trunc(raw) % 16) + 16) % 16;
        }
      }
      return drawColor;
    })],
    ["rect", rectFn],
    ["rectFill", rectFillFn], ["rectfill", rectFillFn],
    ["circle", circFn], ["circ", circFn],
    ["circleFill", circFillFn], ["circfill", circFillFn],
    ["line", makeNative((a) => { drawLine(a[0], a[1], a[2], a[3], a[4]); return null; })],
    ["print", makeNative((a) => { drawPrint(a[0], a[1], a[2], a[3]); return null; })],
    ["spr", makeNative((a) => { drawSprite(a[0], a[1], a[2], a[3], a[4], a[5]); return null; })],
    ["pal", makeNative((a) => {
      if (a.length === 0) {
        for (let i = 0; i < 16; i++) palMap[i] = i;
      } else if (a.length >= 2) {
        const r0 = toNum(a[0]);
        const r1 = toNum(a[1]);
        if (Number.isFinite(r0) && Number.isFinite(r1)) {
          const c0 = ((Math.trunc(r0) % 16) + 16) % 16;
          const c1 = ((Math.trunc(r1) % 16) + 16) % 16;
          palMap[c0] = c1;
        }
      }
      return null;
    })],
    ["palt", makeNative((a) => {
      if (a.length === 0) {
        paltMap.fill(0);
        paltMap[0] = 1;
      } else {
        const r = toNum(a[0]);
        if (Number.isFinite(r)) {
          const c = ((Math.trunc(r) % 16) + 16) % 16;
          paltMap[c] = a[1] === false ? 0 : 1;
        }
      }
      return null;
    })],
    ["btn", makeNative((a) => {
      const b = Math.trunc(toNum(a[0] ?? 0));
      return b >= 0 && b < 16 && buttons[b] === 1;
    })],
    ["btnp", makeNative((a) => {
      const b = Math.trunc(toNum(a[0] ?? 0));
      return b >= 0 && b < 16 && buttons[b] === 1 && prevButtons[b] === 0;
    })],
    ["SFX", makeNative((a) => {
      if (audioEvents.length < MAX_AUDIO_EVENTS) {
        const raw = toNum(a[0] ?? 0);
        audioEvents.push({
          kind: "sfx",
          id: Number.isFinite(raw) ? Math.trunc(raw) : 0,
          frame: frameCount,
          muted: true,
        });
      }
      return null;
    })],
    ["sfx", makeNative((a) => {
      if (audioEvents.length < MAX_AUDIO_EVENTS) {
        const raw = toNum(a[0] ?? 0);
        audioEvents.push({
          kind: "sfx",
          id: Number.isFinite(raw) ? Math.trunc(raw) : 0,
          frame: frameCount,
          muted: true,
        });
      }
      return null;
    })],
    ["save_data", makeNative((a) => {
      const idx = Math.trunc(toNum(a[0]));
      if (idx >= 0 && idx < STORAGE_BYTES) storage[idx] = Math.trunc(toNum(a[1])) & 0xff;
      return null;
    })],
    ["load_data", makeNative((a) => {
      const idx = Math.trunc(toNum(a[0]));
      return idx >= 0 && idx < STORAGE_BYTES ? storage[idx] : 0;
    })],
    ["flr", makeNative((a) => requireFinite(Math.floor(toNum(a[0])), "value_error"))],
    ["abs", makeNative((a) => requireFinite(Math.abs(toNum(a[0])), "value_error"))],
    ["min", makeNative(minArgs)],
    ["max", makeNative(maxArgs)],
    ["sin", makeNative((a) => requireFinite(Math.sin(toNum(a[0])), "value_error"))],
    ["cos", makeNative((a) => requireFinite(Math.cos(toNum(a[0])), "value_error"))],
    ["sqrt", makeNative((a) => requireFinite(Math.sqrt(Math.max(0, toNum(a[0]))), "value_error"))],
    ["tostr", makeNative((a) => luaStr(a[0]))],
    ["tonum", makeNative((a) => {
      const v = toNum(a[0]);
      return Number.isFinite(v) ? v : null;
    })],
    ["type", makeNative((a) => {
      const v = a[0];
      if (v === null || v === undefined) return "nil";
      if (typeof v === "boolean") return "boolean";
      if (typeof v === "number") return "number";
      if (typeof v === "string") return "string";
      if (v.kind === "table") return "table";
      return "function";
    })],
    ["pairs", makeNative((a) => ({ kind: "iter", mode: "pairs", tbl: a[0] }))],
    ["ipairs", makeNative((a) => ({ kind: "iter", mode: "ipairs", tbl: a[0] }))],
    ["math", mathTbl],
    ["string", stringTbl],
    ["table", tableTbl],
  ];
  for (const [k, v] of initialGlobals) globals.set(k, v);

  function makeEnv(parent) { return { vars: new Map(), parent }; }
  function envGet(env, name) {
    meterKey(name);
    let cur = env;
    while (cur) {
      const lv = cur.vars.get(name);
      if (lv !== undefined) return lv;
      cur = cur.parent;
    }
    const gv = globals.get(name);
    return gv !== undefined ? gv : null;
  }
  function envSet(env, name, val) {
    meterKey(name);
    let cur = env;
    while (cur) {
      if (cur.vars.has(name)) { cur.vars.set(name, val); return; }
      cur = cur.parent;
    }
    globals.set(name, val);
  }

  function evalTableLen(v) {
    if (typeof v === "string") return v.length;
    if (v && v.kind === "table") {
      let i = 0;
      while (v.map.has(i + 1)) {
        i++;
        if ((i & 7) === 0) spendFuel(1);
      }
      return i;
    }
    throw makeError("type_error", "attempt to get length of invalid value");
  }

  function applyBinOp(op, l, r) {
    if (op === "+") return requireFinite(toNum(l) + toNum(r));
    if (op === "-") return requireFinite(toNum(l) - toNum(r));
    if (op === "*") return requireFinite(toNum(l) * toNum(r));
    if (op === "/") {
      const d = toNum(r);
      if (d === 0) throw makeError("division_by_zero", "division by zero");
      return requireFinite(toNum(l) / d);
    }
    if (op === "//") {
      const d = toNum(r);
      if (d === 0) throw makeError("division_by_zero", "integer division by zero");
      return requireFinite(Math.floor(toNum(l) / d));
    }
    if (op === "%") {
      const d = toNum(r);
      if (d === 0) throw makeError("division_by_zero", "modulo by zero");
      return requireFinite(((toNum(l) % d) + d) % d);
    }
    if (op === "^") {
      const res = Math.pow(toNum(l), toNum(r));
      if (!Number.isFinite(res)) throw makeError("numeric_overflow", "exponentiation overflow");
      return res;
    }
    if (op === "..") {
      const ls = luaStr(l);
      const rs = luaStr(r);
      if (ls.length + rs.length > MAX_STRING_LEN) throw makeError("memory_limit", "string too long");
      spendFuel(Math.max(1, Math.ceil((ls.length + rs.length) / 32)));
      return ls + rs;
    }
    if (op === "==") {
      if (typeof l === "string" && typeof r === "string") meterStrCmp(l, r);
      return l === r;
    }
    if (op === "~=") {
      if (typeof l === "string" && typeof r === "string") meterStrCmp(l, r);
      return l !== r;
    }
    if (op === "<" || op === "<=" || op === ">" || op === ">=") {
      if (typeof l === "number" && typeof r === "number") {
        if (op === "<") return l < r;
        if (op === "<=") return l <= r;
        if (op === ">") return l > r;
        return l >= r;
      }
      if (typeof l === "string" && typeof r === "string") {
        meterStrCmp(l, r);
        if (op === "<") return l < r;
        if (op === "<=") return l <= r;
        if (op === ">") return l > r;
        return l >= r;
      }
      throw makeError("type_error", `attempt to compare ${typeof l} with ${typeof r}`);
    }
    if (op === "&") return (Math.trunc(requireFinite(toNum(l))) & Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "|") return (Math.trunc(requireFinite(toNum(l))) | Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "~") return (Math.trunc(requireFinite(toNum(l))) ^ Math.trunc(requireFinite(toNum(r)))) | 0;
    if (op === "<<") return (Math.trunc(requireFinite(toNum(l))) << (Math.trunc(requireFinite(toNum(r))) & 31)) | 0;
    if (op === ">>") return (Math.trunc(requireFinite(toNum(l))) >> (Math.trunc(requireFinite(toNum(r))) & 31)) | 0;
    throw makeError("runtime_error", `unknown op '${op}'`);
  }

  function invoke(callee, args) {
    if (!callee || typeof callee !== "object") throw makeError("type_error", "attempt to call non-function");
    if (callee.kind === "native") return callee.fn(args);
    if (callee.kind === "func") {
      if (++callDepth > MAX_CALL_DEPTH) throw makeError("stack_overflow", `call depth exceeded (${MAX_CALL_DEPTH})`);
      try {
        if (callee.params.length > 0) spendFuel(callee.params.length * 2);
        const fnEnv = makeEnv(null);
        for (let i = 0; i < callee.params.length; i++) {
          meterKey(callee.params[i]);
          fnEnv.vars.set(callee.params[i], args[i] !== undefined ? args[i] : null);
        }
        const res = execBlock(fnEnv, callee.body);
        if (res && res.sig === "return") return res.values[0] !== undefined ? res.values[0] : null;
        return null;
      } finally {
        callDepth--;
      }
    }
    throw makeError("type_error", "attempt to call non-function");
  }

  function evalExpr(env, node) {
    spendFuel(1);
    switch (node.type) {
      case "Literal": return node.value;
      case "Ident": return envGet(env, node.name);
      case "FuncExpr":
        return astFuncMap.get(node);
      case "Table": {
        if (node.fields.length > MAX_TABLE_ENTRIES) throw makeError("memory_limit", "table literal too large");
        chargeAlloc(node.fields.length + 1);
        const tbl = makeTable();
        let seq = 1;
        for (const f of node.fields) {
          const val = evalExpr(env, f.value);
          if (f.key === null) tbl.map.set(seq++, val);
          else {
            const k = evalExpr(env, f.key);
            meterKey(k);
            tbl.map.set(k, val);
          }
        }
        return tbl;
      }
      case "Unary": {
        const v = evalExpr(env, node.arg);
        if (node.op === "not") return !luaTruthy(v);
        if (node.op === "-") return requireFinite(-toNum(v), "type_error");
        if (node.op === "~") return ~Math.trunc(requireFinite(toNum(v), "type_error"));
        if (node.op === "#") return evalTableLen(v);
        throw makeError("runtime_error", `unknown unary '${node.op}'`);
      }
      case "BinOp": {
        if (node.op === "and") {
          const l = evalExpr(env, node.left);
          return luaTruthy(l) ? evalExpr(env, node.right) : l;
        }
        if (node.op === "or") {
          const l = evalExpr(env, node.left);
          return luaTruthy(l) ? l : evalExpr(env, node.right);
        }
        return applyBinOp(node.op, evalExpr(env, node.left), evalExpr(env, node.right));
      }
      case "Member": {
        const obj = evalExpr(env, node.object);
        if (!obj || obj.kind !== "table") throw makeError("type_error", `attempt to index non-table with '${node.prop}'`);
        meterKey(node.prop);
        const v = obj.map.get(node.prop);
        return v !== undefined ? v : null;
      }
      case "Index": {
        const obj = evalExpr(env, node.object);
        if (!obj || obj.kind !== "table") throw makeError("type_error", "attempt to index non-table");
        const k = evalExpr(env, node.index);
        meterKey(k);
        const v = obj.map.get(k);
        return v !== undefined ? v : null;
      }
      case "Call": {
        const callee = evalExpr(env, node.callee);
        const args = node.args.map((a) => evalExpr(env, a));
        return invoke(callee, args);
      }
      default:
        throw makeError("runtime_error", `unsupported expr '${node.type}'`);
    }
  }

  function assignTarget(env, target, val) {
    if (target.type === "Ident") envSet(env, target.name, val);
    else if (target.type === "Member") {
      const obj = evalExpr(env, target.object);
      if (!obj || obj.kind !== "table") throw makeError("type_error", "attempt to index non-table");
      if (obj.readonly) throw makeError("readonly_stdlib", "cannot modify read-only stdlib table");
      meterKey(target.prop);
      const existed = obj.map.has(target.prop);
      if (!existed && obj.map.size >= MAX_TABLE_ENTRIES) {
        throw makeError("memory_limit", "table exceeds cap");
      }
      if (val === null) {
        if (existed) obj.map.delete(target.prop);
      } else {
        if (!existed) chargeAlloc(1);
        obj.map.set(target.prop, val);
      }
    } else if (target.type === "Index") {
      const obj = evalExpr(env, target.object);
      if (!obj || obj.kind !== "table") throw makeError("type_error", "attempt to index non-table");
      if (obj.readonly) throw makeError("readonly_stdlib", "cannot modify read-only stdlib table");
      const k = evalExpr(env, target.index);
      meterKey(k);
      const existed = obj.map.has(k);
      if (!existed && obj.map.size >= MAX_TABLE_ENTRIES) {
        throw makeError("memory_limit", "table exceeds cap");
      }
      if (val === null) {
        if (existed) obj.map.delete(k);
      } else {
        if (!existed) chargeAlloc(1);
        obj.map.set(k, val);
      }
    } else {
      throw makeError("syntax_error", "invalid assignment target");
    }
  }

  function execBlock(env, stmts) {
    for (const stmt of stmts) {
      spendFuel(1);
      switch (stmt.type) {
        case "Break": return BREAK_SIG;
        case "Return": return { sig: "return", values: stmt.values.map((v) => evalExpr(env, v)) };
        case "Do": {
          const res = execBlock(makeEnv(env), stmt.body);
          if (res) return res;
          break;
        }
        case "LocalFunc": {
          meterKey(stmt.name);
          env.vars.set(stmt.name, astFuncMap.get(stmt));
          break;
        }
        case "Local": {
          const vals = stmt.values.map((v) => evalExpr(env, v));
          if (stmt.names.length > 0) spendFuel(stmt.names.length * 2);
          for (let i = 0; i < stmt.names.length; i++) {
            meterKey(stmt.names[i]);
            env.vars.set(stmt.names[i], vals[i] !== undefined ? vals[i] : null);
          }
          break;
        }
        case "Assign": {
          const vals = stmt.values.map((v) => evalExpr(env, v));
          if (stmt.targets.length > 0) spendFuel(stmt.targets.length * 2);
          for (let i = 0; i < stmt.targets.length; i++) {
            assignTarget(env, stmt.targets[i], vals[i] !== undefined ? vals[i] : null);
          }
          break;
        }
        case "ExprStmt":
          evalExpr(env, stmt.expr);
          break;
        case "If": {
          let matched = false;
          for (const br of stmt.branches) {
            if (luaTruthy(evalExpr(env, br.test))) {
              const res = execBlock(makeEnv(env), br.body);
              if (res) return res;
              matched = true;
              break;
            }
          }
          if (!matched && stmt.orelse.length > 0) {
            const res = execBlock(makeEnv(env), stmt.orelse);
            if (res) return res;
          }
          break;
        }
        case "While": {
          while (luaTruthy(evalExpr(env, stmt.test))) {
            spendFuel(1);
            const res = execBlock(makeEnv(env), stmt.body);
            if (res === BREAK_SIG) break;
            if (res && res.sig === "return") return res;
          }
          break;
        }
        case "Repeat": {
          do {
            spendFuel(1);
            const res = execBlock(makeEnv(env), stmt.body);
            if (res === BREAK_SIG) break;
            if (res && res.sig === "return") return res;
          } while (!luaTruthy(evalExpr(env, stmt.test)));
          break;
        }
        case "ForNum": {
          const start = requireFinite(toNum(evalExpr(env, stmt.start)), "type_error", "for start must be finite");
          const stop = requireFinite(toNum(evalExpr(env, stmt.stop)), "type_error", "for stop must be finite");
          const step = stmt.step ? requireFinite(toNum(evalExpr(env, stmt.step)), "type_error", "for step must be finite") : 1;
          if (step === 0) throw makeError("value_error", "for step cannot be zero");
          for (let v = start; step > 0 ? v <= stop : v >= stop; v += step) {
            spendFuel(1);
            const lenv = makeEnv(env);
            meterKey(stmt.name);
            lenv.vars.set(stmt.name, v);
            const res = execBlock(lenv, stmt.body);
            if (res === BREAK_SIG) break;
            if (res && res.sig === "return") return res;
          }
          break;
        }
        case "ForIn": {
          const iter = evalExpr(env, stmt.iterExprs[0]);
          if (!iter || iter.kind !== "iter" || !iter.tbl || iter.tbl.kind !== "table") {
            throw makeError("type_error", "for-in requires pairs() or ipairs()");
          }
          if (iter.mode === "ipairs") {
            let i = 1;
            while (iter.tbl.map.has(i)) {
              spendFuel(1);
              const lenv = makeEnv(env);
              if (stmt.names[0]) { meterKey(stmt.names[0]); lenv.vars.set(stmt.names[0], i); }
              if (stmt.names[1]) { meterKey(stmt.names[1]); lenv.vars.set(stmt.names[1], iter.tbl.map.get(i)); }
              const res = execBlock(lenv, stmt.body);
              if (res === BREAK_SIG) break;
              if (res && res.sig === "return") return res;
              i++;
            }
          } else {
            for (const [k, v] of iter.tbl.map.entries()) {
              spendFuel(1);
              const lenv = makeEnv(env);
              if (stmt.names[0]) { meterKey(stmt.names[0]); lenv.vars.set(stmt.names[0], k); }
              if (stmt.names[1]) { meterKey(stmt.names[1]); lenv.vars.set(stmt.names[1], v); }
              const res = execBlock(lenv, stmt.body);
              if (res === BREAK_SIG) break;
              if (res && res.sig === "return") return res;
            }
          }
          break;
        }
        default:
          throw makeError("runtime_error", `unsupported stmt '${stmt.type}'`);
      }
    }
    return null;
  }

  // Parse, statically security-check, pre-register all AST functions deterministically,
  // execute top-level, and call _init() if present.
  const ast = parseLua(disk.code);
  validateLuaAstSecurity(ast);
  let staticFuncId = 1;
  function registerAstFuncs(node) {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) {
      for (const item of node) registerAstFuncs(item);
      return;
    }
    if (node.type === "FuncExpr" || node.type === "LocalFunc") {
      const id = staticFuncId++;
      const fn = Object.freeze({ kind: "func", id, params: node.params, body: node.body });
      funcsById.set(id, fn);
      astFuncMap.set(node, fn);
    }
    for (const key of Object.keys(node)) {
      if (key === "type" || key === "line" || key === "params") continue;
      const val = node[key];
      if (val && typeof val === "object") registerAstFuncs(val);
    }
  }
  registerAstFuncs(ast);
  fuelUsed = 0;
  totalAlloc = 0;
  execBlock(makeEnv(null), ast.body);
  const initFn = globals.get("_init");
  if (initFn && initFn.kind === "func") invoke(initFn, []);

  // Preserve initial native globals map so unmodified bindings skip serialization
  // while any user-overwritten globals or user tables are tracked and serialized cleanly.
  const initialGlobalMap = new Map(initialGlobals);

  function countLiveAlloc(rootMap = globals) {
    const seen = new Set();
    const stack = [];
    for (const v of rootMap.values()) {
      if (v && typeof v === "object" && v.kind === "table") stack.push(v);
    }
    let total = 0;
    while (stack.length > 0) {
      const tbl = stack.pop();
      if (seen.has(tbl)) continue;
      seen.add(tbl);
      if (!tbl.readonly) total += 1 + tbl.map.size;
      for (const [k, v] of tbl.map.entries()) {
        if (k && typeof k === "object" && k.kind === "table") stack.push(k);
        if (v && typeof v === "object" && v.kind === "table") stack.push(v);
      }
    }
    return total;
  }

  function serializeState() {
    const heap = [];
    const objToId = new WeakMap();
    const queue = [];

    function encRef(val) {
      if (val === null || val === undefined) return { t: "nil" };
      if (typeof val === "boolean") return { t: "bool", v: val };
      if (typeof val === "number") return { t: "num", v: val };
      if (typeof val === "string") return { t: "str", v: val };
      if (val.kind === "func") return { t: "fn", id: val.id };
      if (val.kind === "native") return { t: "skip" };
      if (val.kind === "table") {
        if (val.readonly && val.stdlibName) return { t: "stdlib", name: val.stdlibName };
        if (objToId.has(val)) return { t: "ref", id: objToId.get(val) };
        const id = heap.length;
        objToId.set(val, id);
        heap.push(null);
        queue.push({ id, val });
        return { t: "ref", id };
      }
      return { t: "nil" };
    }

    const userGlobals = [];
    for (const [k, v] of globals.entries()) {
      if (initialGlobalMap.has(k) && initialGlobalMap.get(k) === v) continue;
      const ev = encRef(v);
      if (ev.t !== "skip") userGlobals.push([k, ev]);
    }

    for (let qHead = 0; qHead < queue.length; qHead++) {
      const { id, val } = queue[qHead];
      const entries = [];
      for (const [k, v] of val.map.entries()) {
        if ((k && typeof k === "object" && k.kind === "native") ||
            (v && typeof v === "object" && v.kind === "native")) {
          continue;
        }
        const ek = encRef(k);
        const ev = encRef(v);
        if (ek.t !== "skip" && ev.t !== "skip") entries.push([ek, ev]);
      }
      heap[id] = { t: "tbl", entries };
    }
    return {
      fbBase64: base64FromBytes(fb),
      storageBase64: base64FromBytes(storage),
      palMap: [...palMap],
      paltMap: [...paltMap],
      drawColor,
      buttons: [...buttons],
      prevButtons: [...prevButtons],
      frameCount,
      halted,
      rngState,
      audioEvents: audioEvents.map((e) => ({ ...e })),
      heap,
      userGlobals,
    };
  }

  function restoreState(s) {
    if (!s || typeof s !== "object") return { ok: false, code: "invalid_payload", reason: "missing vm state" };
    if (!Array.isArray(s.heap) || s.heap.length > MAX_TOTAL_ALLOC ||
        !Array.isArray(s.userGlobals) || s.userGlobals.length > MAX_TABLE_ENTRIES) {
      return { ok: false, code: "invalid_payload", reason: "invalid heap/globals in save" };
    }
    if (!Number.isInteger(s.frameCount) || s.frameCount < 0) {
      return { ok: false, code: "invalid_payload", reason: "invalid frameCount in save" };
    }
    const nextPalMap = new Uint8Array(16);
    for (let i = 0; i < 16; i++) nextPalMap[i] = i;
    if (s.palMap !== undefined) {
      if (!Array.isArray(s.palMap) || s.palMap.length !== 16) {
        return { ok: false, code: "invalid_payload", reason: "invalid palMap in save" };
      }
      for (let i = 0; i < 16; i++) {
        const v = s.palMap[i];
        if (!Number.isInteger(v) || v < 0 || v > 15) {
          return { ok: false, code: "invalid_payload", reason: "palMap entry out of 0..15 range in save" };
        }
        nextPalMap[i] = v;
      }
    }
    const nextPaltMap = new Uint8Array(16);
    nextPaltMap[0] = 1;
    if (s.paltMap !== undefined) {
      if (!Array.isArray(s.paltMap) || s.paltMap.length !== 16) {
        return { ok: false, code: "invalid_payload", reason: "invalid paltMap in save" };
      }
      for (let i = 0; i < 16; i++) {
        const v = s.paltMap[i];
        if (v !== 0 && v !== 1 && typeof v !== "boolean") {
          return { ok: false, code: "invalid_payload", reason: "invalid paltMap entry in save" };
        }
        nextPaltMap[i] = v ? 1 : 0;
      }
    }
    if (s.drawColor !== undefined && (!Number.isInteger(s.drawColor) || s.drawColor < 0 || s.drawColor > 15)) {
      return { ok: false, code: "invalid_payload", reason: "invalid drawColor in save" };
    }
    const nextButtons = new Uint8Array(16);
    if (s.buttons !== undefined) {
      if (!Array.isArray(s.buttons) || s.buttons.length !== 16) {
        return { ok: false, code: "invalid_payload", reason: "invalid buttons in save" };
      }
      for (let i = 0; i < 16; i++) {
        const v = s.buttons[i];
        if (v !== 0 && v !== 1 && typeof v !== "boolean") {
          return { ok: false, code: "invalid_payload", reason: "invalid buttons entry in save" };
        }
        nextButtons[i] = v ? 1 : 0;
      }
    }
    const nextPrevButtons = new Uint8Array(16);
    if (s.prevButtons !== undefined) {
      if (!Array.isArray(s.prevButtons) || s.prevButtons.length !== 16) {
        return { ok: false, code: "invalid_payload", reason: "invalid prevButtons in save" };
      }
      for (let i = 0; i < 16; i++) {
        const v = s.prevButtons[i];
        if (v !== 0 && v !== 1 && typeof v !== "boolean") {
          return { ok: false, code: "invalid_payload", reason: "invalid prevButtons entry in save" };
        }
        nextPrevButtons[i] = v ? 1 : 0;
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
          if (k !== "kind" && k !== "id" && k !== "frame" && k !== "muted") {
            return { ok: false, code: "invalid_payload", reason: `unexpected audioEvent field '${k}' in save` };
          }
        }
        if (
          ev.kind !== "sfx" ||
          !Number.isInteger(ev.id) ||
          !Number.isInteger(ev.frame) || ev.frame < 0 ||
          (ev.muted !== undefined && typeof ev.muted !== "boolean")
        ) {
          return { ok: false, code: "invalid_payload", reason: "malformed audioEvent entry in save" };
        }
        nextAudioEvents.push({
          kind: "sfx",
          id: ev.id,
          frame: ev.frame,
          muted: true,
        });
      }
    }

    // Count total slots across ALL heap tables (including unreferenced) before DFS.
    let totalHeapSlots = 0;
    for (let id = 0; id < s.heap.length; id++) {
      const node = s.heap[id];
      if (!node || typeof node !== "object" || node.t !== "tbl" ||
          !Array.isArray(node.entries) || node.entries.length > MAX_TABLE_ENTRIES) {
        return { ok: false, code: "invalid_payload", reason: "corrupt or oversized heap table in save" };
      }
      totalHeapSlots += 1 + node.entries.length;
      if (totalHeapSlots > MAX_TOTAL_ALLOC) {
        return { ok: false, code: "alloc_limit", reason: `restored heap exceeds allocation cap (${MAX_TOTAL_ALLOC})` };
      }
    }

    // O(N) 3-color cycle check across heap table references.
    const color = new Uint8Array(s.heap.length);
    for (let id = 0; id < s.heap.length; id++) {
      if (color[id] !== 0) continue;
      const stack = [{ id, idx: 0, edges: null }];
      color[id] = 1;
      while (stack.length > 0) {
        const top = stack[stack.length - 1];
        if (top.edges === null) {
          const node = s.heap[top.id];
          const edges = [];
          for (const pair of node.entries) {
            if (!Array.isArray(pair) || pair.length !== 2) {
              return { ok: false, code: "invalid_payload", reason: "corrupt table entry in save" };
            }
            for (const end of pair) {
              if (end && end.t === "ref") {
                if (!Number.isInteger(end.id) || end.id < 0 || end.id >= s.heap.length) {
                  return { ok: false, code: "corrupt_heap_ref", reason: "heap ref out of bounds" };
                }
                edges.push(end.id);
              }
            }
          }
          top.edges = edges;
        }
        if (top.idx < top.edges.length) {
          const nxt = top.edges[top.idx++];
          if (color[nxt] === 1) return { ok: false, code: "cyclic_heap", reason: "cycle detected in save heap" };
          if (color[nxt] === 0) { color[nxt] = 1; stack.push({ id: nxt, idx: 0, edges: null }); }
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
    if (nextFb.length !== FB_PIXELS || nextStorage.length !== STORAGE_BYTES) {
      return { ok: false, code: "invalid_payload_size", reason: "save buffer length mismatch" };
    }
    for (let i = 0; i < nextFb.length; i++) {
      if (nextFb[i] >= 16) {
        return { ok: false, code: "invalid_payload", reason: "framebuffer pixel index out of 0..15 range in save" };
      }
    }

    // Two-pass iterative heap decoding: Pass 1 creates shells for ALL 0..s.heap.length - 1 tables.
    const decHeap = new Map();
    for (let id = 0; id < s.heap.length; id++) {
      decHeap.set(id, makeTable());
    }

    function decLeafOrRef(v) {
      if (!v || typeof v !== "object") throw makeError("invalid_payload", "bad value tag");
      switch (v.t) {
        case "nil": return null;
        case "bool":
          if (typeof v.v !== "boolean") throw makeError("invalid_payload", "bad boolean");
          return v.v;
        case "num":
          if (typeof v.v !== "number" || !Number.isFinite(v.v)) throw makeError("invalid_payload", "bad number");
          return v.v;
        case "str":
          if (typeof v.v !== "string" || v.v.length > MAX_STRING_LEN) throw makeError("invalid_payload", "bad string");
          return v.v;
        case "fn": {
          if (!Number.isInteger(v.id)) throw makeError("invalid_payload", "bad function id");
          const fn = funcsById.get(v.id);
          if (!fn) throw makeError("invalid_payload", `missing function id ${v.id}`);
          return fn;
        }
        case "stdlib": {
          if (typeof v.name !== "string" || !stdlibByName.has(v.name)) {
            throw makeError("invalid_payload", `unknown stdlib '${String(v.name)}'`);
          }
          return stdlibByName.get(v.name);
        }
        case "ref": {
          if (!Number.isInteger(v.id) || v.id < 0 || v.id >= s.heap.length) {
            throw makeError("corrupt_heap_ref", "invalid heap ref");
          }
          return decHeap.get(v.id);
        }
        default:
          throw makeError("invalid_payload", `unknown tag '${v.t}'`);
      }
    }

    // Pass 2: iteratively populate and validate ALL 0..s.heap.length - 1 heap tables (including unreferenced) and userGlobals.
    const nextUserGlobals = new Map();
    try {
      for (let id = 0; id < s.heap.length; id++) {
        const tbl = decHeap.get(id);
        for (const pair of s.heap[id].entries) {
          if (!Array.isArray(pair) || pair.length !== 2) {
            throw makeError("invalid_payload", "corrupt table entry in save");
          }
          tbl.map.set(decLeafOrRef(pair[0]), decLeafOrRef(pair[1]));
        }
      }
      for (const pair of s.userGlobals) {
        if (!Array.isArray(pair) || pair.length !== 2 || typeof pair[0] !== "string" || pair[0].length === 0 || pair[0].length > MAX_STRING_LEN) {
          throw makeError("invalid_payload", "bad userGlobal entry");
        }
        nextUserGlobals.set(pair[0], decLeafOrRef(pair[1]));
      }
    } catch (err) {
      return { ok: false, code: err.code || "invalid_payload", reason: err.message };
    }

    const nextLiveAlloc = countLiveAlloc(nextUserGlobals);
    if (nextLiveAlloc > MAX_TOTAL_ALLOC) {
      return { ok: false, code: "alloc_limit", reason: `restored heap exceeds allocation cap (${MAX_TOTAL_ALLOC})` };
    }

    // Atomic commit.
    fb.set(nextFb);
    storage.set(nextStorage);
    palMap.set(nextPalMap);
    paltMap.set(nextPaltMap);
    drawColor = s.drawColor !== undefined ? s.drawColor : 15;
    buttons.set(nextButtons);
    prevButtons.set(nextPrevButtons);
    globals.clear();
    for (const [k, v] of initialGlobals) globals.set(k, v);
    for (const [k, v] of nextUserGlobals.entries()) globals.set(k, v);
    totalAlloc = nextLiveAlloc;
    frameCount = s.frameCount;
    halted = s.halted ?? false;
    rngState = s.rngState !== undefined ? (s.rngState >>> 0) : 0x85ebca6b;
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
        rgba[o] = LIKO12_PALETTE[p];
        rgba[o + 1] = LIKO12_PALETTE[p + 1];
        rgba[o + 2] = LIKO12_PALETTE[p + 2];
        rgba[o + 3] = 255;
      }
      return rgba;
    },
    isDirty: () => dirty,
    clearDirty: () => { dirty = false; },
    isHalted: () => halted,
    getFrameCount: () => frameCount,
    getFuelUsed: () => fuelUsed,
    getStorage: () => new Uint8Array(storage),
    getAudioEvents: () => Object.freeze(audioEvents.map((e) => Object.freeze({ ...e }))),
    setButton(id, pressed) {
      if (id >= 0 && id < 16) buttons[id] = pressed ? 1 : 0;
    },
    stepFrame() {
      if (halted) return { ok: false, ran: false, code: lastError || "halted" };
      fuelUsed = 0;
      totalAlloc = countLiveAlloc();
      try {
        if (totalAlloc > MAX_TOTAL_ALLOC) {
          throw makeError("alloc_limit", `exceeded allocation cap (${MAX_TOTAL_ALLOC})`);
        }
        const upd = globals.get("_update");
        if (upd && upd.kind === "func") invoke(upd, [1 / 60]);
        const drw = globals.get("_draw");
        if (drw && drw.kind === "func") invoke(drw, []);
        frameCount += 1;
        prevButtons.set(buttons);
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
      frameCount,
      fuelUsed,
      halted,
      drawColor,
      rngState,
      globalCount: globals.size,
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
 * Create a Contract #3 compliant clean-room LIKO-12 adapter.
 */
export function createLiko12Adapter(options = {}) {
  const { descriptor: validatedDesc, isDirectDescriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "liko12",
    "LIKO-12",
    LIKO12_SYSTEM_DESCRIPTOR,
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
  if (!descRes.ok) throw new Error(`invalid LIKO-12 descriptor: ${descRes.errors.join("; ")}`);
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
    const disk = parseLk12Disk(bytes);
    if (!disk.ok) return disk;
    try {
      const ast = parseLua(disk.code);
      validateLuaAstSecurity(ast);
    } catch (err) {
      return { ok: false, code: err.code || "syntax_error", reason: err.message };
    }
    const rawBytes = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    return {
      ok: true,
      profileId: descriptor.profileId,
      digest: sha256Hex(rawBytes),
      sizeBytes: rawBytes.length,
      diskKind: disk.diskKind,
      sectionCount: disk.sectionCount,
    };
  }

  function compileAndInit(bytesCopy) {
    const disk = parseLk12Disk(bytesCopy);
    if (!disk.ok) return disk;
    try {
      return { ok: true, vm: createLiko12Vm(disk, maxFuelPerFrame) };
    } catch (err) {
      return { ok: false, code: err.code || "runtime_error", reason: err.message };
    }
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
      loadedCartId = typeof safeMeta.cartId === "string" && safeMeta.cartId.trim() ? safeMeta.cartId.trim() : `liko12/${loadedSha256.slice(0, 12)}`;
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
      if (Array.isArray(state.buttons)) {
        for (let b = 0; b < 16; b++) {
          vm.setButton(b, Boolean(state.buttons[b]));
        }
      }
      return true;
    },
    keyDown(key) {
      if (!loaded || !vm || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      vm.setButton(KEY_TO_BTN[key], true);
      return true;
    },
    keyUp(key) {
      if (!loaded || !vm || !Object.prototype.hasOwnProperty.call(KEY_TO_BTN, key)) return false;
      vm.setButton(KEY_TO_BTN[key], false);
      return true;
    },
    sendText() {
      return { ok: false, reason: "liko12 does not accept text stream input" };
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
        return { ok: false, code: "invalid_payload", reason: "invalid liko12 save payload" };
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
        memBytes: vm ? FB_PIXELS + STORAGE_BYTES : 0,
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
          vramSize: FB_PIXELS,
          regions: [],
        };
      }
      const info = vm.getDebugInfo();
      return {
        pc: 0,
        registers: {
          drawColor: info.drawColor,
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
        memorySize: FB_PIXELS + STORAGE_BYTES,
        vramSize: FB_PIXELS,
        regions: [
          { name: "framebuffer", offset: 0, size: FB_PIXELS },
          { name: "storage", offset: FB_PIXELS, size: STORAGE_BYTES },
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
  return createLiko12Adapter(options);
}
