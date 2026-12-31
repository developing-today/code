// Pure-ESM Cartridge Source Compiler, Assembler, Packer & Isolated-Builder Admission
// covering all 25 cartridge systems registered in platforms/system-registry.mjs.
//
// Zero Node-only imports (no node:fs, node:child_process, node:zlib) so this module
// runs identically in Cloudflare Workers, browsers, and Node.js.

import { checkSpdxPolicy, defaultRegistry } from "./system-registry.mjs";
import { sha256Hex } from "./sha256.mjs";

// Local Vircon32 & ZZT binary format constants (kept self-contained so this module
// has zero static imports of ./adapters/*.mjs and bundles cleanly into Cloudflare workerd).
const V32_HEADER_SIZE = 128;
const V32_MAGIC = "V32-CART";
const V32_SUPPORTED_VERSION = 1;
const V32_MAX_PROGRAM_BYTES = 1024 * 1024;
const V32_MAX_TEXTURE_BYTES = 2 * 1024 * 1024;
const V32_MAX_SOUND_BYTES = 1024 * 1024;
const V32_MAX_TEXTURES = 64;
const V32_MAX_SOUNDS = 64;

const V32_OP = Object.freeze({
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

function encodeV32Instruction(op, dst = 0, src = 0, usesImm = false, imm = 0, aux = 0) {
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

const ZZT_BOARD_W = 60;
const ZZT_BOARD_H = 25;
const ZZT_TILES_PER_BOARD = ZZT_BOARD_W * ZZT_BOARD_H;
const ZZT_HEADER_SIZE = 512;
const ZZT_MAX_BOARDS = 100;
const ZZT_MAX_STATS = 151;
const ZZT_MAX_CODE_BYTES = 32_768;
const ZZT_ELEM = Object.freeze({
  EMPTY: 0,
  PLAYER: 4,
  SOLID: 21,
  OBJECT: 36,
});

const utf8Encode = new TextEncoder();
const utf8Decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export const SOURCE_BUILD_SCHEMA = "id.source.build/v1";

export const COMPILER_MODES = Object.freeze({
  IN_RUNTIME: "in-runtime",
  ISOLATED_BUILDER: "isolated-builder",
});

const MAX_SOURCE_FILES = 128;
const MAX_SOURCE_TOTAL_BYTES = 4 << 20; // 4 MiB
const MAX_PROOF_RECORD_BYTES = 1 << 20; // 1 MiB
const HEX_64_RE = /^[0-9a-f]{64}$/;
const HEX_128_RE = /^[0-9a-f]{128}$/;

function unhex(text) {
  const out = new Uint8Array(text.length / 2);
  for (let i = 0; i < out.length; i += 1) {
    out[i] = Number.parseInt(text.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function isSafeSourcePath(path) {
  if (typeof path !== "string" || path.length === 0 || path.length > 256) return false;
  if (/[\x00-\x1f\x7f\\]/.test(path)) return false;
  if (path.startsWith("/") || path.endsWith("/") || path.includes("//")) return false;
  const parts = path.split("/");
  if (parts.length > 16) return false;
  for (const part of parts) {
    if (!part || part === "." || part === "..") return false;
  }
  return true;
}

function decodeBase64(b64) {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

function normalizeFiles(files) {
  let rawList;
  if (Array.isArray(files)) {
    rawList = files.map((item) => ({
      path: item?.path,
      content: item?.content,
      bytes: item?.bytes,
      base64: item?.base64,
    }));
  } else if (files && typeof files === "object" && !ArrayBuffer.isView(files)) {
    rawList = Object.entries(files).map(([path, value]) => ({
      path,
      content: typeof value === "string" ? value : undefined,
      bytes: value instanceof Uint8Array ? value : undefined,
    }));
  } else {
    return { ok: false, code: "invalid_source_files", reason: "files must be a non-empty array or record" };
  }

  if (rawList.length === 0) {
    return { ok: false, code: "empty_source_files", reason: "at least one source file is required" };
  }
  if (rawList.length > MAX_SOURCE_FILES) {
    return { ok: false, code: "too_many_source_files", reason: `maximum ${MAX_SOURCE_FILES} source files allowed` };
  }

  const seen = new Set();
  const normalized = [];
  let totalBytes = 0;
  for (const item of rawList) {
    if (!isSafeSourcePath(item.path)) {
      return { ok: false, code: "invalid_source_path", reason: `unsafe source path: ${String(item.path)}` };
    }
    if (seen.has(item.path)) {
      return { ok: false, code: "duplicate_source_path", reason: `duplicate source path: ${item.path}` };
    }
    seen.add(item.path);

    let bytes;
    if (item.bytes instanceof Uint8Array) {
      bytes = new Uint8Array(item.bytes);
    } else if (typeof item.content === "string") {
      bytes = utf8Encode.encode(item.content);
    } else if (typeof item.base64 === "string") {
      try {
        bytes = decodeBase64(item.base64);
      } catch {
        return { ok: false, code: "invalid_source_encoding", reason: `invalid base64 for ${item.path}` };
      }
    } else {
      return { ok: false, code: "invalid_source_content", reason: `file '${item.path}' must provide content, bytes, or base64` };
    }

    totalBytes += bytes.byteLength;
    if (totalBytes > MAX_SOURCE_TOTAL_BYTES) {
      return { ok: false, code: "source_too_large", reason: `total source size exceeds ${MAX_SOURCE_TOTAL_BYTES} bytes` };
    }

    normalized.push({
      path: item.path,
      bytes,
      sizeBytes: bytes.byteLength,
      sha256: sha256Hex(bytes),
    });
  }

  normalized.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  return { ok: true, files: normalized };
}

function selectEntryFile(normalizedFiles, explicitEntry, acceptedExtensions) {
  if (explicitEntry !== undefined && explicitEntry !== null && explicitEntry !== "") {
    if (!isSafeSourcePath(explicitEntry)) {
      return { ok: false, code: "invalid_source_path", reason: `unsafe entry path: ${String(explicitEntry)}` };
    }
    const found = normalizedFiles.find((f) => f.path === explicitEntry);
    if (!found) {
      return { ok: false, code: "missing_entry_file", reason: `entry file '${explicitEntry}' not found in files` };
    }
    return { ok: true, entry: found };
  }
  if (Array.isArray(acceptedExtensions) && acceptedExtensions.length > 0) {
    for (const ext of acceptedExtensions) {
      if (ext === ".ts") {
        const mainMatch = normalizedFiles.find((f) => {
          const lp = f.path.toLowerCase();
          return lp === "main.ts" || lp.endsWith("/main.ts");
        });
        if (mainMatch) return { ok: true, entry: mainMatch };
        const progMatch = normalizedFiles.find((f) => {
          const lp = f.path.toLowerCase();
          return lp.endsWith(".ts") && !lp.endsWith(".g.ts") && !lp.endsWith(".d.ts");
        });
        if (progMatch) return { ok: true, entry: progMatch };
      }
      const match = normalizedFiles.find((f) => f.path.toLowerCase().endsWith(ext));
      if (match) return { ok: true, entry: match };
    }
  }
  return { ok: true, entry: normalizedFiles[0] };
}

function decodeUtf8Text(bytes, label = "source") {
  try {
    return utf8Decode.decode(bytes);
  } catch {
    throw new Error(`${label} is not valid UTF-8`);
  }
}

function concatBytes(parts) {
  let total = 0;
  for (const p of parts) total += p.byteLength;
  const out = new Uint8Array(total);
  let off = 0;
  for (const p of parts) {
    out.set(p, off);
    off += p.byteLength;
  }
  return out;
}

// ============================================================================
// Pure-JS IEEE 802.3 CRC-32 & Stored-Method-0 ZIP Writer (for Pyxel .pyxapp)
// ============================================================================
const CRC32_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i += 1) {
  let c = i;
  for (let k = 0; k < 8; k += 1) {
    c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  }
  CRC32_TABLE[i] = c >>> 0;
}

function crc32(bytes) {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i += 1) {
    c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function buildStoredZip(entries) {
  const sorted = [...entries].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  const locals = [];
  const centrals = [];
  let offset = 0;

  for (const entry of sorted) {
    const nameBytes = utf8Encode.encode(entry.name);
    const raw = entry.data instanceof Uint8Array ? entry.data : utf8Encode.encode(entry.data);
    const crc = crc32(raw);

    const lh = new Uint8Array(30 + nameBytes.length);
    const lv = new DataView(lh.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint16(6, 0, true);
    lv.setUint16(8, 0, true); // method 0 (stored)
    lv.setUint16(10, 0, true); // deterministic time
    lv.setUint16(12, 0x0021, true); // deterministic date (1980-01-01)
    lv.setUint32(14, crc, true);
    lv.setUint32(18, raw.length, true);
    lv.setUint32(22, raw.length, true);
    lv.setUint16(26, nameBytes.length, true);
    lv.setUint16(28, 0, true);
    lh.set(nameBytes, 30);

    const ch = new Uint8Array(46 + nameBytes.length);
    const cv = new DataView(ch.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 0x0314, true);
    cv.setUint16(6, 20, true);
    cv.setUint16(8, 0, true);
    cv.setUint16(10, 0, true);
    cv.setUint16(12, 0, true);
    cv.setUint16(14, 0x0021, true);
    cv.setUint32(16, crc, true);
    cv.setUint32(20, raw.length, true);
    cv.setUint32(24, raw.length, true);
    cv.setUint16(28, nameBytes.length, true);
    cv.setUint16(30, 0, true);
    cv.setUint16(32, 0, true);
    cv.setUint16(34, 0, true);
    cv.setUint16(36, 0, true);
    cv.setUint32(38, 0o100644 << 16, true);
    cv.setUint32(42, offset, true);
    ch.set(nameBytes, 46);

    locals.push(lh, raw);
    centrals.push(ch);
    offset += lh.length + raw.length;
  }

  const cdBytes = concatBytes(centrals);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(4, 0, true);
  ev.setUint16(6, 0, true);
  ev.setUint16(8, sorted.length, true);
  ev.setUint16(10, sorted.length, true);
  ev.setUint32(12, cdBytes.length, true);
  ev.setUint32(16, offset, true);
  ev.setUint16(20, 0, true);

  return concatBytes([...locals, cdBytes, eocd]);
}

// ============================================================================
// Integer Literal Parsing Helper
// ============================================================================
function parseNumericLiteral(tok) {
  if (typeof tok !== "string" || !tok) return null;
  const s = tok.trim();
  if (/^-?0x[0-9a-f]+$/i.test(s)) return Number.parseInt(s, 16);
  if (/^\$[0-9a-f]+$/i.test(s)) return Number.parseInt(s.slice(1), 16);
  if (/^0b[01]+$/i.test(s)) return Number.parseInt(s.slice(2), 2);
  if (/^%[01]+$/.test(s)) return Number.parseInt(s.slice(1), 2);
  if (/^-?\d+$/.test(s)) return Number.parseInt(s, 10);
  if (/^[0-9][0-9a-f]*h$/i.test(s)) return Number.parseInt(s.slice(0, -1), 16);
  return null;
}

// ============================================================================
// 1. PICO-8 (.p8) Packer
// ============================================================================
function compilePico8(files, entry) {
  const rawText = decodeUtf8Text(entry.bytes, entry.path).replace(/\r\n?/g, "\n");
  if (/^pico-8 cartridge/i.test(rawText.trimStart())) {
    return utf8Encode.encode(rawText);
  }
  const sections = [
    "pico-8 cartridge // http://www.pico-8.com",
    "version 41",
    "__lua__",
    rawText.trimEnd(),
  ];
  const sectionMap = [
    ["gfx.hex", "__gfx__"],
    ["gff.hex", "__gff__"],
    ["map.hex", "__map__"],
    ["sfx.hex", "__sfx__"],
    ["music.hex", "__music__"],
    ["label.hex", "__label__"],
  ];
  for (const [name, header] of sectionMap) {
    const f = files.find((item) => item.path === name || item.path.endsWith("/" + name));
    if (f) {
      sections.push(header, decodeUtf8Text(f.bytes, f.path).replace(/\r\n?/g, "\n").trimEnd());
    }
  }
  sections.push("");
  return utf8Encode.encode(sections.join("\n"));
}

// ============================================================================
// 2. LowRes NX (.nx) Validator/Packer
// ============================================================================
function compileLowresNx(_files, entry) {
  const text = decodeUtf8Text(entry.bytes, entry.path).replace(/\r\n?/g, "\n");
  return utf8Encode.encode(text);
}

// ============================================================================
// 3. LIKO-12 (.lk12) Packer
// ============================================================================
function compileLiko12(files, entry, options) {
  const rawText = decodeUtf8Text(entry.bytes, entry.path).replace(/\r\n?/g, "\n");
  const firstLine = rawText.split("\n", 1)[0] || "";
  if (/^LK12;(OSData|OSGame);/.test(firstLine)) {
    return utf8Encode.encode(rawText);
  }
  const title = (typeof options?.title === "string" && options.title.trim())
    ? options.title.trim().replace(/[;\r\n]/g, "")
    : "Cartridge";
  const parts = [
    `LK12;OSGame;${title};192x128`,
    "___luacode___",
    rawText.trimEnd(),
  ];
  const spriteFile = files.find((f) => f.path === "spritesheet.txt" || f.path.endsWith("/spritesheet.txt"));
  if (spriteFile) {
    parts.push("___spritesheet___", decodeUtf8Text(spriteFile.bytes, spriteFile.path).replace(/\r\n?/g, "\n").trimEnd());
  }
  parts.push("");
  return utf8Encode.encode(parts.join("\n"));
}

// ============================================================================
// 4. TIC-80 (.tic) Binary Chunk Packer
// ============================================================================
function makeTicChunk(type, payload, bank = 0) {
  const len = payload.byteLength;
  if (len > 65535) throw new Error(`TIC-80 chunk size ${len} exceeds 65535`);
  const out = new Uint8Array(4 + len);
  out[0] = ((bank & 7) << 5) | (type & 31);
  out[1] = len & 0xff;
  out[2] = (len >> 8) & 0xff;
  out[3] = 0;
  out.set(payload, 4);
  return out;
}

function compileTic80(files, entry) {
  if (entry.path.toLowerCase().endsWith(".tic")) {
    return new Uint8Array(entry.bytes);
  }
  const luaText = decodeUtf8Text(entry.bytes, entry.path).replace(/\r\n?/g, "\n");
  const codeBytes = utf8Encode.encode(luaText);
  if (codeBytes.length === 0) throw new Error("TIC-80 Lua source must not be empty");
  const chunks = [];
  const maxBankSize = 65535;
  let offset = 0;
  let bank = 0;
  while (offset < codeBytes.length) {
    if (bank > 7) throw new Error("TIC-80 Lua code exceeds 8 banks");
    const slice = codeBytes.subarray(offset, Math.min(offset + maxBankSize, codeBytes.length));
    chunks.push(makeTicChunk(5, slice, bank)); // CHUNK_CODE = 5
    offset += slice.length;
    bank += 1;
  }
  const binaryAssets = [
    ["tiles.bin", 1],
    ["sprites.bin", 2],
    ["map.bin", 4],
    ["flags.bin", 6],
    ["sfx.bin", 9],
    ["palette.bin", 12],
  ];
  for (const [name, chunkType] of binaryAssets) {
    const f = files.find((item) => item.path === name || item.path.endsWith("/" + name));
    if (f) chunks.push(makeTicChunk(chunkType, f.bytes, 0));
  }
  return concatBytes(chunks);
}

// ============================================================================
// 5. Pyxel (.pyxapp) Pure-JS Stored-Method-0 ZIP Packer
// ============================================================================
function parsePyxelStartupScript(bytes) {
  let startupText;
  try {
    startupText = utf8Decode.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_entry_script", reason: ".pyxapp_startup_script is not valid UTF-8" };
  }
  const target = startupText.trim();
  if (
    !target ||
    target.length > 256 ||
    /[\r\n]/.test(target) ||
    !isSafeSourcePath(target) ||
    !target.endsWith(".py")
  ) {
    return { ok: false, code: "invalid_entry_script", reason: `Invalid .pyxapp_startup_script target '${target}'` };
  }
  return { ok: true, target };
}

function getPyxelStartupPrefix(entryPath) {
  if (entryPath === ".pyxapp_startup_script") return "";
  if (entryPath.endsWith("/.pyxapp_startup_script")) {
    const slash = entryPath.indexOf("/");
    if (slash + 1 + ".pyxapp_startup_script".length === entryPath.length) {
      return entryPath.slice(0, slash + 1);
    }
  }
  return null;
}

function compilePyxel(files, entry) {
  const zipEntries = files.map((f) => ({ name: f.path, data: f.bytes }));
  const startupFile = files.find((f) => getPyxelStartupPrefix(f.path) !== null);
  if (startupFile) {
    const prefix = getPyxelStartupPrefix(startupFile.path);
    const parsed = parsePyxelStartupScript(startupFile.bytes);
    if (!parsed.ok) {
      throw new Error(parsed.reason);
    }
    const fullTarget = prefix + parsed.target;
    if (fullTarget.length > 256) {
      throw new Error(`Invalid .pyxapp_startup_script target '${fullTarget}'`);
    }
    if (!files.some((f) => f.path === fullTarget)) {
      throw new Error(`.pyxapp_startup_script target '${fullTarget}' does not exist in source files`);
    }
  } else {
    const pyEntry = entry.path.endsWith(".py")
      ? entry.path
      : files.find((f) => f.path.endsWith(".py"))?.path;
    if (!pyEntry) {
      throw new Error("Pyxel source must contain at least one .py entry file");
    }
    zipEntries.push({
      name: ".pyxapp_startup_script",
      data: utf8Encode.encode(pyEntry + "\n"),
    });
  }
  return buildStoredZip(zipEntries);
}

// ============================================================================
// 6–8. CHIP-8 / Super-CHIP / XO-CHIP (.ch8) 2-Pass Assembler
// ============================================================================
function parseChip8Reg(tok) {
  const m = /^V([0-9a-f])$/i.exec(tok);
  return m ? Number.parseInt(m[1], 16) : null;
}

function compileChip8(files, entry, systemId) {
  const source = decodeUtf8Text(entry.bytes, entry.path);
  const rawLines = source.split(/\r?\n/);
  const items = [];
  const labels = new Map();
  let pc = 0x200;

  for (const rawLine of rawLines) {
    const line = rawLine.replace(/[;#].*$/, "").trim();
    if (!line) continue;

    // Labels: `label:` or `: label`
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate CHIP-8 label '${name}'`);
      labels.set(name, pc);
      continue;
    }
    if (line.startsWith(":")) {
      const name = line.slice(1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate CHIP-8 label '${name}'`);
      labels.set(name, pc);
      continue;
    }

    const parts = line.split(/[\s,]+/).filter(Boolean);
    const op = parts[0].toUpperCase();
    const args = parts.slice(1);

    if (op === "DB" || op === ".BYTE") {
      if (args.length === 0) throw new Error(`Empty DB directive in '${line}'`);
      items.push({ kind: "db", args, line });
      pc += args.length;
    } else if (op === "DW" || op === ".WORD") {
      if (args.length === 0) throw new Error(`Empty DW directive in '${line}'`);
      items.push({ kind: "dw", args, line });
      pc += args.length * 2;
    } else if (op === "LD" && args[0]?.toUpperCase() === "I" && args[1]?.toUpperCase() === "LONG") {
      if (systemId !== "xochip") throw new Error("LD I, LONG requires xochip");
      items.push({ kind: "ins", op: "LD_I_LONG", args: [args[2]], line });
      pc += 4;
    } else {
      items.push({ kind: "ins", op, args, line });
      pc += 2;
    }
  }

  const resolve = (tok, line) => {
    const n = parseNumericLiteral(tok);
    if (n !== null) return n;
    if (labels.has(tok)) return labels.get(tok);
    throw new Error(`Unknown CHIP-8 operand '${tok}' in '${line}'`);
  };

  const out = [];
  const emit16 = (word) => out.push((word >> 8) & 0xff, word & 0xff);

  for (const item of items) {
    if (item.kind === "db") {
      for (const a of item.args) out.push(resolve(a, item.line) & 0xff);
      continue;
    }
    if (item.kind === "dw") {
      for (const a of item.args) emit16(resolve(a, item.line) & 0xffff);
      continue;
    }

    const { op, args, line } = item;
    if (op === "CLS") emit16(0x00e0);
    else if (op === "RET") emit16(0x00ee);
    else if (op === "EXIT") emit16(0x00fd);
    else if (op === "LOW" || op === "LOWRES") emit16(0x00fe);
    else if (op === "HIGH" || op === "HIRES") emit16(0x00ff);
    else if (op === "SCRR") emit16(0x00fb);
    else if (op === "SCRL") emit16(0x00fc);
    else if (op === "SCRD") emit16(0x00c0 | (resolve(args[0], line) & 0x0f));
    else if (op === "SCRU") emit16(0x00d0 | (resolve(args[0], line) & 0x0f));
    else if (op === "AUDIO") emit16(0xf002);
    else if (op === "PLANE") emit16(0xf001 | ((resolve(args[0], line) & 0x03) << 8));
    else if (op === "PITCH") {
      const vx = parseChip8Reg(args[0]);
      if (vx === null) throw new Error(`Expected Vx in '${line}'`);
      emit16(0xf03a | (vx << 8));
    } else if (op === "LD_I_LONG") {
      emit16(0xf000);
      emit16(resolve(args[0], line) & 0xffff);
    } else if (op === "JP") {
      if (args.length === 2 && args[0].toUpperCase() === "V0") {
        emit16(0xb000 | (resolve(args[1], line) & 0x0fff));
      } else {
        emit16(0x1000 | (resolve(args[0], line) & 0x0fff));
      }
    } else if (op === "CALL") {
      emit16(0x2000 | (resolve(args[0], line) & 0x0fff));
    } else if (op === "SE" || op === "SNE") {
      const vx = parseChip8Reg(args[0]);
      if (vx === null) throw new Error(`Expected Vx in '${line}'`);
      const vy = parseChip8Reg(args[1]);
      if (vy !== null) {
        emit16((op === "SE" ? 0x5000 : 0x9000) | (vx << 8) | (vy << 4));
      } else {
        emit16((op === "SE" ? 0x3000 : 0x4000) | (vx << 8) | (resolve(args[1], line) & 0xff));
      }
    } else if (op === "LD") {
      const a0 = args[0]?.toUpperCase();
      const a1 = args[1]?.toUpperCase();
      if (a0 === "I") {
        emit16(0xa000 | (resolve(args[1], line) & 0x0fff));
      } else if (a0 === "DT") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf015 | (vx << 8));
      } else if (a0 === "ST") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf018 | (vx << 8));
      } else if (a0 === "F") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf029 | (vx << 8));
      } else if (a0 === "HF") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf030 | (vx << 8));
      } else if (a0 === "B") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf033 | (vx << 8));
      } else if (a0 === "[I]") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf055 | (vx << 8));
      } else if (a0 === "R") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf075 | (vx << 8));
      } else {
        const vx = parseChip8Reg(args[0]);
        if (vx === null) throw new Error(`Invalid LD destination in '${line}'`);
        const vy = parseChip8Reg(args[1]);
        if (vy !== null) emit16(0x8000 | (vx << 8) | (vy << 4));
        else if (a1 === "DT") emit16(0xf007 | (vx << 8));
        else if (a1 === "K") emit16(0xf00a | (vx << 8));
        else if (a1 === "[I]") emit16(0xf065 | (vx << 8));
        else if (a1 === "R") emit16(0xf085 | (vx << 8));
        else emit16(0x6000 | (vx << 8) | (resolve(args[1], line) & 0xff));
      }
    } else if (op === "ADD") {
      if (args[0]?.toUpperCase() === "I") {
        const vx = parseChip8Reg(args[1]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        emit16(0xf01e | (vx << 8));
      } else {
        const vx = parseChip8Reg(args[0]);
        if (vx === null) throw new Error(`Expected Vx in '${line}'`);
        const vy = parseChip8Reg(args[1]);
        if (vy !== null) emit16(0x8004 | (vx << 8) | (vy << 4));
        else emit16(0x7000 | (vx << 8) | (resolve(args[1], line) & 0xff));
      }
    } else if (op === "OR" || op === "AND" || op === "XOR" || op === "SUB" || op === "SUBN") {
      const vx = parseChip8Reg(args[0]);
      const vy = parseChip8Reg(args[1]);
      if (vx === null || vy === null) throw new Error(`Expected Vx, Vy in '${line}'`);
      const sub = { OR: 1, AND: 2, XOR: 3, SUB: 5, SUBN: 7 }[op];
      emit16(0x8000 | (vx << 8) | (vy << 4) | sub);
    } else if (op === "SHR" || op === "SHL") {
      const vx = parseChip8Reg(args[0]);
      const vy = args[1] ? parseChip8Reg(args[1]) : vx;
      if (vx === null || vy === null) throw new Error(`Expected Vx in '${line}'`);
      emit16(0x8000 | (vx << 8) | (vy << 4) | (op === "SHR" ? 6 : 0xe));
    } else if (op === "RND") {
      const vx = parseChip8Reg(args[0]);
      if (vx === null) throw new Error(`Expected Vx in '${line}'`);
      emit16(0xc000 | (vx << 8) | (resolve(args[1], line) & 0xff));
    } else if (op === "DRW") {
      const vx = parseChip8Reg(args[0]);
      const vy = parseChip8Reg(args[1]);
      if (vx === null || vy === null) throw new Error(`Expected Vx, Vy, n in '${line}'`);
      emit16(0xd000 | (vx << 8) | (vy << 4) | (resolve(args[2], line) & 0x0f));
    } else if (op === "SKP" || op === "SKNP") {
      const vx = parseChip8Reg(args[0]);
      if (vx === null) throw new Error(`Expected Vx in '${line}'`);
      emit16((op === "SKP" ? 0xe09e : 0xe0a1) | (vx << 8));
    } else {
      throw new Error(`Unknown CHIP-8 mnemonic '${op}' in '${line}'`);
    }
  }

  if (out.length === 0) throw new Error("CHIP-8 source produced empty ROM");
  return Uint8Array.from(out);
}

// ============================================================================
// 9. Uxntal (.rom) 2-Pass Assembler
// ============================================================================
const UXN_BASE_OPCODES = Object.freeze({
  BRK: 0x00, INC: 0x01, POP: 0x02, NIP: 0x03, SWP: 0x04, ROT: 0x05, DUP: 0x06, OVR: 0x07,
  EQU: 0x08, NEQ: 0x09, GTH: 0x0a, LTH: 0x0b, JMP: 0x0c, JCN: 0x0d, JSR: 0x0e, STH: 0x0f,
  LDZ: 0x10, STZ: 0x11, LDR: 0x12, STR: 0x13, LDA: 0x14, STA: 0x15, DEI: 0x16, DEO: 0x17,
  ADD: 0x18, SUB: 0x19, MUL: 0x1a, DIV: 0x1b, AND: 0x1c, ORA: 0x1d, EOR: 0x1e, SFT: 0x1f,
});

function parseUxnOpcode(tok) {
  if (tok === "BRK") return 0x00;
  const litMatch = /^LIT(2)?(r)?$/.exec(tok);
  if (litMatch) {
    let op = 0x80;
    if (litMatch[1]) op |= 0x20;
    if (litMatch[2]) op |= 0x40;
    return op;
  }
  const m = /^([A-Z]{3})([2kr]*)$/.exec(tok);
  if (!m) return null;
  const base = UXN_BASE_OPCODES[m[1]];
  if (base === undefined || base === 0x00) return null;
  let op = base;
  for (const flag of m[2]) {
    if (flag === "2") op |= 0x20;
    else if (flag === "r") op |= 0x40;
    else if (flag === "k") op |= 0x80;
  }
  return op;
}

function stripUxnComments(src) {
  let out = "";
  let depth = 0;
  for (let i = 0; i < src.length; i += 1) {
    const ch = src[i];
    if (ch === "(") {
      depth += 1;
      out += " ";
    } else if (ch === ")") {
      if (depth === 0) throw new Error("Unbalanced ')' in Uxntal source");
      depth -= 1;
      out += " ";
    } else if (depth === 0) {
      out += ch;
    }
  }
  if (depth !== 0) throw new Error("Unclosed '(' comment in Uxntal source");
  return out;
}

function compileUxn(_files, entry) {
  const source = stripUxnComments(decodeUtf8Text(entry.bytes, entry.path));
  const tokens = source.split(/\s+/).filter(Boolean);
  if (tokens.length === 0) throw new Error("Empty Uxntal source");

  const labels = new Map();
  let scope = "";
  let pc = 0x0100;

  const qualify = (name) => (name.startsWith("&") ? `${scope}/${name.slice(1)}` : name);

  // Pass 1: collect label addresses
  for (const tok of tokens) {
    if (tok.startsWith("|")) {
      const addr = Number.parseInt(tok.slice(1), 16);
      if (!Number.isInteger(addr) || addr < 0 || addr > 0xffff) throw new Error(`Invalid Uxntal pad '${tok}'`);
      pc = addr;
    } else if (tok.startsWith("$")) {
      const skip = Number.parseInt(tok.slice(1), 16);
      if (!Number.isInteger(skip) || skip < 0) throw new Error(`Invalid Uxntal relative pad '${tok}'`);
      pc += skip;
    } else if (tok.startsWith("@")) {
      scope = tok.slice(1);
      if (!scope) throw new Error("Empty Uxntal label");
      labels.set(scope, pc);
    } else if (tok.startsWith("&")) {
      const sub = `${scope}/${tok.slice(1)}`;
      labels.set(sub, pc);
    } else if (tok.startsWith("#")) {
      const hex = tok.slice(1);
      if (/^[0-9a-f]{2}$/i.test(hex)) pc += 2;
      else if (/^[0-9a-f]{4}$/i.test(hex)) pc += 3;
      else throw new Error(`Invalid Uxntal literal '${tok}'`);
    } else if (tok.startsWith(";")) {
      pc += 3;
    } else if (tok.startsWith(",") || tok.startsWith(".")) {
      pc += 2;
    } else if (tok.startsWith(":")) {
      pc += 2;
    } else if (tok.startsWith('"')) {
      pc += tok.length - 1;
    } else if (parseUxnOpcode(tok) !== null) {
      pc += 1;
    } else if (/^[0-9a-f]{2}$/i.test(tok)) {
      pc += 1;
    } else if (/^[0-9a-f]{4}$/i.test(tok)) {
      pc += 2;
    } else {
      throw new Error(`Unknown Uxntal token '${tok}'`);
    }
  }

  // Pass 2: emit bytes relative to 0x0100
  const rom = [];
  scope = "";
  pc = 0x0100;
  const emit = (b) => {
    if (pc < 0x0100) throw new Error("Uxntal cannot emit ROM bytes below 0x0100");
    const idx = pc - 0x0100;
    while (rom.length < idx) rom.push(0);
    rom[idx] = b & 0xff;
    pc += 1;
  };
  const lookup = (rawName) => {
    const name = qualify(rawName);
    if (!labels.has(name)) throw new Error(`Unknown Uxntal label '${rawName}'`);
    return labels.get(name);
  };

  for (const tok of tokens) {
    if (tok.startsWith("|")) {
      pc = Number.parseInt(tok.slice(1), 16);
    } else if (tok.startsWith("$")) {
      pc += Number.parseInt(tok.slice(1), 16);
    } else if (tok.startsWith("@")) {
      scope = tok.slice(1);
    } else if (tok.startsWith("&")) {
      // label already recorded
    } else if (tok.startsWith("#")) {
      const hex = tok.slice(1);
      if (hex.length === 2) {
        emit(0x80);
        emit(Number.parseInt(hex, 16));
      } else {
        const v = Number.parseInt(hex, 16);
        emit(0xa0);
        emit((v >> 8) & 0xff);
        emit(v & 0xff);
      }
    } else if (tok.startsWith(";")) {
      const addr = lookup(tok.slice(1));
      emit(0xa0);
      emit((addr >> 8) & 0xff);
      emit(addr & 0xff);
    } else if (tok.startsWith(",")) {
      const addr = lookup(tok.slice(1));
      const rel = addr - (pc + 2);
      if (rel < -128 || rel > 127) throw new Error(`Uxntal relative branch out of range for '${tok}'`);
      emit(0x80);
      emit(rel & 0xff);
    } else if (tok.startsWith(".")) {
      const addr = lookup(tok.slice(1));
      emit(0x80);
      emit(addr & 0xff);
    } else if (tok.startsWith(":")) {
      const addr = lookup(tok.slice(1));
      emit((addr >> 8) & 0xff);
      emit(addr & 0xff);
    } else if (tok.startsWith('"')) {
      for (let i = 1; i < tok.length; i += 1) emit(tok.charCodeAt(i) & 0xff);
    } else {
      const op = parseUxnOpcode(tok);
      if (op !== null) {
        emit(op);
      } else if (/^[0-9a-f]{2}$/i.test(tok)) {
        emit(Number.parseInt(tok, 16));
      } else if (/^[0-9a-f]{4}$/i.test(tok)) {
        const v = Number.parseInt(tok, 16);
        emit((v >> 8) & 0xff);
        emit(v & 0xff);
      }
    }
  }

  if (rom.length === 0) throw new Error("Uxntal source produced empty ROM");
  return Uint8Array.from(rom);
}

// ============================================================================
// 10. Vircon32 (.v32) 2-Pass Assembler + Header Packer
// ============================================================================
function parseV32Reg(tok) {
  const m = /^R([0-9]|1[0-5])$/i.exec(tok);
  return m ? Number(m[1]) : null;
}

function compileVircon32(_files, entry, options) {
  const source = decodeUtf8Text(entry.bytes, entry.path);
  const rawLines = source.split(/\r?\n/);
  const instructions = [];
  const labels = new Map();

  for (const rawLine of rawLines) {
    const line = rawLine.replace(/;.*$/, "").trim();
    if (!line) continue;
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate Vircon32 label '${name}'`);
      labels.set(name, instructions.length * 2);
      continue;
    }
    const tokens = line.split(/[\s,]+/).filter(Boolean);
    const mnemonic = tokens[0].toUpperCase();
    const op = V32_OP[mnemonic];
    if (op === undefined) throw new Error(`Unknown Vircon32 mnemonic '${mnemonic}' in '${line}'`);
    instructions.push({ mnemonic, op, args: tokens.slice(1), line });
  }

  if (instructions.length === 0) throw new Error("Vircon32 source contains no instructions");

  const words = [];
  for (const ins of instructions) {
    const { mnemonic, op, args, line } = ins;
    const resolveImm = (tok) => {
      const lit = parseNumericLiteral(tok);
      if (lit !== null) return lit >>> 0;
      if (labels.has(tok)) return labels.get(tok) >>> 0;
      throw new Error(`Unknown Vircon32 operand '${tok}' in '${line}'`);
    };

    let pair;
    if (mnemonic === "HLT" || mnemonic === "WAIT" || mnemonic === "NOP" || mnemonic === "RET") {
      pair = encodeV32Instruction(op, 0, 0, false, 0, 0);
    } else if (mnemonic === "JMP" || mnemonic === "CALL" || mnemonic === "PUSH") {
      const r = parseV32Reg(args[0]);
      if (r !== null) pair = encodeV32Instruction(op, 0, r, false, 0, 0);
      else pair = encodeV32Instruction(op, 0, 0, true, resolveImm(args[0]), 0);
    } else if (mnemonic === "POP") {
      const dst = parseV32Reg(args[0]);
      if (dst === null) throw new Error(`Expected register in '${line}'`);
      pair = encodeV32Instruction(op, dst, 0, false, 0, 0);
    } else if (mnemonic === "OUT") {
      const port = resolveImm(args[0]);
      const r = parseV32Reg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, 0, r, false, 0, port);
      else pair = encodeV32Instruction(op, 0, 0, true, resolveImm(args[1]), port);
    } else if (mnemonic === "IN") {
      const dst = parseV32Reg(args[0]);
      if (dst === null) throw new Error(`Expected destination register in '${line}'`);
      const r = parseV32Reg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, dst, r, false, 0, 0);
      else pair = encodeV32Instruction(op, dst, 0, true, resolveImm(args[1]), 0);
    } else {
      const dst = parseV32Reg(args[0]);
      if (dst === null) throw new Error(`Expected destination register in '${line}'`);
      const r = parseV32Reg(args[1]);
      if (r !== null) pair = encodeV32Instruction(op, dst, r, false, 0, 0);
      else pair = encodeV32Instruction(op, dst, 0, true, resolveImm(args[1]), 0);
    }
    words.push(pair[0], pair[1]);
  }

  const progWords = new Uint32Array(words);
  const progBytes = new Uint8Array(progWords.buffer, progWords.byteOffset, progWords.byteLength);
  const title = (typeof options?.title === "string" && options.title.trim()) ? options.title.trim() : "Vircon32 Cart";
  const out = new Uint8Array(V32_HEADER_SIZE + progBytes.length);
  const dv = new DataView(out.buffer);
  for (let i = 0; i < Math.min(8, V32_MAGIC.length); i += 1) out[i] = V32_MAGIC.charCodeAt(i);
  dv.setUint32(0x08, V32_SUPPORTED_VERSION, true);
  dv.setUint32(0x0c, 1, true);
  for (let i = 0; i < Math.min(63, title.length); i += 1) out[0x10 + i] = title.charCodeAt(i);
  dv.setUint32(0x50, 0, true);
  dv.setUint32(0x54, 0, true);
  dv.setUint32(0x58, V32_HEADER_SIZE, true);
  dv.setUint32(0x5c, progBytes.length, true);
  out.set(progBytes, V32_HEADER_SIZE);
  return out;
}

// ============================================================================
// 11. ZZT (.zzt) World Binary Packer
// ============================================================================
class ZztWriter {
  constructor() {
    this.buf = [];
  }
  u8(v) { this.buf.push(v & 0xff); }
  u16(v) { this.buf.push(v & 0xff, (v >> 8) & 0xff); }
  i16(v) { this.u16(v & 0xffff); }
  u32(v) { this.u16(v & 0xffff); this.u16((v >>> 16) & 0xffff); }
  zeros(n) { for (let i = 0; i < n; i += 1) this.buf.push(0); }
  pascal(str, maxLen) {
    const clean = String(str || "").slice(0, maxLen);
    this.u8(clean.length);
    for (let i = 0; i < maxLen; i += 1) this.u8(i < clean.length ? clean.charCodeAt(i) & 0xff : 0);
  }
  rawAscii(str) {
    for (let i = 0; i < str.length; i += 1) this.u8(str.charCodeAt(i) & 0xff);
  }
  toBytes() { return new Uint8Array(this.buf); }
}

function encodeZztRle(elems, colors) {
  const w = new ZztWriter();
  let i = 0;
  while (i < ZZT_TILES_PER_BOARD) {
    const e = elems[i];
    const c = colors[i];
    let run = 1;
    while (i + run < ZZT_TILES_PER_BOARD && elems[i + run] === e && colors[i + run] === c && run < 255) {
      run += 1;
    }
    w.u8(run);
    w.u8(e);
    w.u8(c);
    i += run;
  }
  return w.toBytes();
}

function buildZztBoard(spec) {
  const elems = new Uint8Array(ZZT_TILES_PER_BOARD);
  const colors = new Uint8Array(ZZT_TILES_PER_BOARD);
  for (let y = 0; y < ZZT_BOARD_H; y += 1) {
    for (let x = 0; x < ZZT_BOARD_W; x += 1) {
      const idx = y * ZZT_BOARD_W + x;
      if (x === 0 || y === 0 || x === ZZT_BOARD_W - 1 || y === ZZT_BOARD_H - 1) {
        elems[idx] = ZZT_ELEM.SOLID;
        colors[idx] = 0x09;
      } else {
        elems[idx] = ZZT_ELEM.EMPTY;
        colors[idx] = 0x00;
      }
    }
  }
  const enterX = Number.isInteger(spec.enterX) ? spec.enterX : 10;
  const enterY = Number.isInteger(spec.enterY) ? spec.enterY : 10;
  elems[(enterY - 1) * ZZT_BOARD_W + (enterX - 1)] = ZZT_ELEM.PLAYER;
  colors[(enterY - 1) * ZZT_BOARD_W + (enterX - 1)] = 0x1f;

  const stats = Array.isArray(spec.stats) && spec.stats.length > 0
    ? spec.stats
    : [{ x: enterX, y: enterY, cycle: 1, code: "" }];

  for (let i = 1; i < stats.length; i += 1) {
    const s = stats[i];
    if (s.x >= 1 && s.x <= ZZT_BOARD_W && s.y >= 1 && s.y <= ZZT_BOARD_H) {
      elems[(s.y - 1) * ZZT_BOARD_W + (s.x - 1)] = ZZT_ELEM.OBJECT;
      colors[(s.y - 1) * ZZT_BOARD_W + (s.x - 1)] = 0x0e;
    }
  }

  const body = new ZztWriter();
  body.pascal(spec.name || "Board", 50);
  const rle = encodeZztRle(elems, colors);
  for (const b of rle) body.u8(b);

  const exits = Array.isArray(spec.exits) && spec.exits.length === 4 ? spec.exits : [0, 0, 0, 0];
  body.u8(5);
  body.u8(0);
  body.u8(exits[0]);
  body.u8(exits[1]);
  body.u8(exits[2]);
  body.u8(exits[3]);
  body.u8(0);
  body.pascal(spec.message || "", 58);
  body.u8(enterX);
  body.u8(enterY);
  body.i16(0);
  body.zeros(16);
  body.i16(stats.length - 1);

  for (const s of stats) {
    const code = s.code ? String(s.code).replace(/\r\n?/g, "\r").replace(/\n/g, "\r") : "";
    body.u8(s.x || enterX);
    body.u8(s.y || enterY);
    body.i16(s.stepX || 0);
    body.i16(s.stepY || 0);
    body.i16(s.cycle ?? 1);
    body.u8(s.p1 || 0);
    body.u8(s.p2 || 0);
    body.u8(s.p3 || 0);
    body.i16(s.follower ?? -1);
    body.i16(s.leader ?? -1);
    body.u8(s.underElem || 0);
    body.u8(s.underColor || 0);
    body.u32(0);
    body.i16(s.currentInstruction || 0);
    body.i16(code.length);
    body.zeros(8);
    if (code.length > 0) body.rawAscii(code);
  }

  const bodyBytes = body.toBytes();
  const out = new ZztWriter();
  out.u16(bodyBytes.length);
  for (const b of bodyBytes) out.u8(b);
  return out.toBytes();
}

function compileZzt(_files, entry, options) {
  const text = decodeUtf8Text(entry.bytes, entry.path).trim();
  let spec;
  if (text.startsWith("{")) {
    spec = JSON.parse(text);
  } else {
    spec = {
      worldName: options?.title || "ZZT World",
      boards: [
        {
          name: options?.title || "Main Hall",
          enterX: 10,
          enterY: 10,
          stats: [
            { x: 10, y: 10, cycle: 1, code: "" },
            { x: 14, y: 10, cycle: 1, p1: 1, code: text },
          ],
        },
      ],
    };
  }
  const boardSpecs = Array.isArray(spec.boards) && spec.boards.length > 0 ? spec.boards : [{ name: "Board 0" }];
  const boards = boardSpecs.map(buildZztBoard);

  const hdr = new ZztWriter();
  hdr.i16(-1); // classic ZZT worldType
  hdr.i16(boards.length - 1);
  hdr.i16(spec.ammo ?? 10);
  hdr.i16(spec.gems ?? 0);
  hdr.zeros(7);
  hdr.i16(spec.health ?? 100);
  hdr.i16(spec.startBoard ?? 0);
  hdr.i16(2);
  hdr.i16(0);
  hdr.i16(0);
  hdr.i16(0);
  hdr.i16(0);
  hdr.pascal(spec.worldName || "ZZT World", 20);
  hdr.zeros(10 * 21);
  hdr.i16(0);
  hdr.i16(0);
  hdr.u8(0);
  while (hdr.buf.length < ZZT_HEADER_SIZE) hdr.u8(0);

  return concatBytes([hdr.toBytes(), ...boards]);
}

// ============================================================================
// 12. MakeCode Arcade (.mkcd / PXT-TS main.ts / pxt.json) Compiler & Packer
// ============================================================================
const ARCADE_MAX_DEPTH = 32;
const ARCADE_MAX_SPRITES = 64;
const ARCADE_MAX_SPRITE_DIM = 64;
const ARCADE_MAX_EXPR_DEPTH = 24;
const ARCADE_MAX_PARSE_DEPTH = 64;
const ARCADE_MAX_CMDS = 8192;
const ARCADE_MAX_COMPILED_CMDS = 4096;
const PXT_DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const ARCADE_IDENT_FIELDS = new Set(["op", "name", "id", "var", "sprite", "kind", "prop"]);
const ARCADE_FORBIDDEN_TOP_KEYS = new Set([
  "extensions", "packages", "cloud", "dependencies", "pxt", "github", "cdn",
  "url", "href", "src", "script", "eval", "import", "fetch", "network",
]);
const ARCADE_FORBIDDEN_URL_RE = /(?:https?:|wss?:|ftp:|file:|vbscript:|blob:|javascript:|data:)/i;
const ARCADE_FORBIDDEN_PROTO_REL_URL_RE = /(?:^|[\s"'(=])\/\/[a-z0-9.-]+\.[a-z]{2,}(?:[/:?#\s"')>,;]|$)/i;
const ARCADE_FORBIDDEN_TOKEN_RE = /\b(?:eval|Function|fetch|XMLHttpRequest|WebSocket|globalThis|localStorage|require|import|cookie)\b/;
const ARCADE_FORBIDDEN_CALL_RE = new RegExp(
  "\\b(?:ev" + "al|func" + "tion|fet" + "ch|xmlhttp" + "request|web" + "socket|globalthis|localstorage|req" + "uire|imp" + "ort)\\s*\\(|\\b(?:window|document|process|globalthis|localstorage)\\s*[.\\[]|\\b(?:ev" + "al|xmlhttp" + "request|web" + "socket|globalthis|localstorage)\\b",
  "i",
);
const ARCADE_FORBIDDEN_IDENT_RE = new RegExp(
  "\\b(?:window|document|process|ev" + "al|func" + "tion|fet" + "ch|xmlhttp" + "request|web" + "socket|globalthis|localstorage|req" + "uire|imp" + "ort|cookie)\\b",
  "i",
);
const ARCADE_HEX_ROW_RE = /^[0-9a-fA-F.]+$/;
const ARCADE_CMD_EXPR_FIELDS = [
  "value", "by", "cond", "count", "color", "x", "y", "w", "h",
  "x0", "y0", "x1", "y1", "dx", "dy", "vx", "vy", "text", "freq", "durationMs",
];
const PXT_FORBIDDEN_IDENT_RE = new RegExp(
  "^(?:window|document|process|ev" + "al|func" + "tion|fet" + "ch|xmlhttp" + "request|web" + "socket|globalthis|localstorage|req" + "uire|imp" + "ort|cookie)$",
  "i",
);
const PXT_FORBIDDEN_HOST_CALLS = new Set(["eval", "Function", "fetch", "require", "import"]);
const PXT_FORBIDDEN_HOST_IDENTS = new Set(["XMLHttpRequest", "WebSocket", "globalThis", "localStorage", "document", "window"]);
const PXT_FORBIDDEN_STR_URL_RE = /(?:https?:|wss?:|ftp:|file:|vbscript:|blob:|javascript:|data:|\/\/[a-z0-9.-]+\.[a-z]{2,})/gi;
const PXT_FORBIDDEN_STR_TOKEN_RE = /\b(?:eval|Function|fetch|XMLHttpRequest|WebSocket|globalThis|localStorage|require|import|cookie|window|document|process)\b/gi;
const PXT_ARCADE_MAX_SPRITES = ARCADE_MAX_SPRITES;
const PXT_ARCADE_MAX_FUNCS = 64;
const PXT_BUTTON_MAP = Object.freeze({
  a: "a",
  b: "b",
  up: "up",
  down: "down",
  left: "left",
  right: "right",
});
const PXT_FALLBACK_KIND_COLOR = Object.freeze({
  player: "7",
  food: "5",
  enemy: "2",
  projectile: "4",
});
const PXT_MUSIC_PRESETS = Object.freeze({
  bading: { freq: 523, durationMs: 80 },
  pewpew: { freq: 880, durationMs: 60 },
  powerdown: { freq: 220, durationMs: 140 },
  powerup: { freq: 660, durationMs: 120 },
  magicwand: { freq: 784, durationMs: 100 },
  jumpup: { freq: 587, durationMs: 80 },
  jumpdown: { freq: 330, durationMs: 80 },
  wawawawaa: { freq: 196, durationMs: 180 },
  beamup: { freq: 698, durationMs: 100 },
  smallcrash: { freq: 147, durationMs: 90 },
  bigcrash: { freq: 110, durationMs: 160 },
  buzzer: { freq: 165, durationMs: 120 },
  siren: { freq: 740, durationMs: 120 },
});

function hasArcadeForbiddenUrl(str) {
  const noCtrl = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "");
  const compact = noCtrl.replace(/\s+/g, "");
  return ARCADE_FORBIDDEN_URL_RE.test(compact) || ARCADE_FORBIDDEN_PROTO_REL_URL_RE.test(noCtrl);
}

function hasArcadeForbiddenToken(str) {
  const stripped = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "").replace(/\/\*[\s\S]*?\*\//g, " ");
  return (
    ARCADE_FORBIDDEN_TOKEN_RE.test(str) ||
    ARCADE_FORBIDDEN_CALL_RE.test(str) ||
    ARCADE_FORBIDDEN_TOKEN_RE.test(stripped) ||
    ARCADE_FORBIDDEN_CALL_RE.test(stripped)
  );
}

function preflightArcadeJsonScan(text, maxDepth = ARCADE_MAX_DEPTH) {
  let depth = 0;
  let inStr = false;
  let esc = false;
  let strStart = -1;
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i);
    if (inStr) {
      if (esc) {
        esc = false;
      } else if (ch === 0x5c) {
        esc = true;
      } else if (ch === 0x22) {
        const token = text.slice(strStart + 1, i);
        if (PXT_DANGEROUS_KEYS.has(token)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${token}' in bundle` };
        }
        if (hasArcadeForbiddenUrl(token)) {
          return { ok: false, code: "forbidden_url", reason: "embedded URL/scheme rejected in offline bundle" };
        }
        if (hasArcadeForbiddenToken(token)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden host/script token in bundle" };
        }
        inStr = false;
      }
      continue;
    }
    if (ch === 0x22) {
      inStr = true;
      strStart = i;
    } else if (ch === 0x7b || ch === 0x5b) {
      depth += 1;
      if (depth > maxDepth) {
        return { ok: false, code: "json_too_deep", reason: `JSON nesting exceeds max depth ${maxDepth}` };
      }
    } else if (ch === 0x7d || ch === 0x5d) {
      depth -= 1;
      if (depth < 0) return { ok: false, code: "invalid_json", reason: "unbalanced closing bracket" };
    }
  }
  if (inStr || depth !== 0) {
    return { ok: false, code: "invalid_json", reason: "truncated or unbalanced JSON" };
  }
  return { ok: true };
}

function validateArcadeNoDangerousRecursive(val, depth = 0, parentKey = "") {
  if (depth > ARCADE_MAX_DEPTH) {
    return { ok: false, code: "json_too_deep", reason: "bundle object nesting too deep" };
  }
  if (val === null || typeof val !== "object") {
    if (typeof val === "string") {
      if (ARCADE_IDENT_FIELDS.has(parentKey)) {
        if (PXT_DANGEROUS_KEYS.has(val)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden identifier '${val}'` };
        }
        if (ARCADE_FORBIDDEN_IDENT_RE.test(val)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden identifier token rejected" };
        }
      }
      if (hasArcadeForbiddenUrl(val)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected" };
      if (hasArcadeForbiddenToken(val)) return { ok: false, code: "forbidden_token", reason: "forbidden token rejected" };
    }
    return { ok: true };
  }
  if (Array.isArray(val)) {
    for (const item of val) {
      const r = validateArcadeNoDangerousRecursive(item, depth + 1, parentKey);
      if (!r.ok) return r;
    }
    return { ok: true };
  }
  for (const key of Object.getOwnPropertyNames(val)) {
    if (PXT_DANGEROUS_KEYS.has(key)) return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}'` };
    if (hasArcadeForbiddenUrl(key)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected in key" };
    if (hasArcadeForbiddenToken(key) || ARCADE_FORBIDDEN_IDENT_RE.test(key)) {
      return { ok: false, code: "forbidden_token", reason: "forbidden token rejected in key" };
    }
    const r = validateArcadeNoDangerousRecursive(val[key], depth + 1, key);
    if (!r.ok) return r;
  }
  return { ok: true };
}

function validateArcadeSpriteMap(rawSprites) {
  if (!rawSprites || typeof rawSprites !== "object" || Array.isArray(rawSprites)) {
    return { ok: false, code: "invalid_sprites", reason: "sprites must be an object map" };
  }
  const names = Object.keys(rawSprites);
  if (names.length > ARCADE_MAX_SPRITES) {
    return { ok: false, code: "too_many_sprites", reason: `sprite count ${names.length} exceeds ${ARCADE_MAX_SPRITES}` };
  }
  for (const name of names) {
    if (PXT_DANGEROUS_KEYS.has(name)) {
      return { ok: false, code: "forbidden_key", reason: `forbidden sprite key '${name}'` };
    }
    const def = rawSprites[name];
    if (!def || typeof def !== "object" || !Array.isArray(def.rows) || def.rows.length === 0) {
      return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' must have non-empty rows array` };
    }
    const h = def.rows.length;
    if (h > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' height ${h} exceeds ${ARCADE_MAX_SPRITE_DIM}` };
    }
    const w = typeof def.rows[0] === "string" ? def.rows[0].length : 0;
    if (w === 0 || w > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' width ${w} out of bounds [1, ${ARCADE_MAX_SPRITE_DIM}]` };
    }
    for (let y = 0; y < h; y++) {
      const row = def.rows[y];
      if (typeof row !== "string" || row.length !== w || !ARCADE_HEX_ROW_RE.test(row)) {
        return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' row ${y} invalid` };
      }
    }
  }
  return { ok: true };
}

function validateArcadeExprDepth(expr, depth = 0) {
  if (depth > ARCADE_MAX_EXPR_DEPTH) {
    return { ok: false, code: "expr_depth_exceeded", reason: `expression depth exceeds max ${ARCADE_MAX_EXPR_DEPTH}` };
  }
  if (!expr || typeof expr !== "object" || Array.isArray(expr)) {
    return { ok: true };
  }
  if (Object.prototype.hasOwnProperty.call(expr, "not")) {
    return validateArcadeExprDepth(expr.not, depth + 1);
  }
  if (Object.prototype.hasOwnProperty.call(expr, "bin") && Array.isArray(expr.bin)) {
    const r1 = validateArcadeExprDepth(expr.bin[1], depth + 1);
    if (!r1.ok) return r1;
    return validateArcadeExprDepth(expr.bin[2], depth + 1);
  }
  if (Object.prototype.hasOwnProperty.call(expr, "rand") && Array.isArray(expr.rand)) {
    const r1 = validateArcadeExprDepth(expr.rand[0], depth + 1);
    if (!r1.ok) return r1;
    return validateArcadeExprDepth(expr.rand[1], depth + 1);
  }
  return { ok: true };
}

function validateArcadeCmdListExprDepth(cmds, cmdDepth = 0, cmdBudget = { count: 0 }) {
  if (cmdDepth > ARCADE_MAX_DEPTH) {
    return { ok: false, code: "json_too_deep", reason: `command nesting exceeds max depth ${ARCADE_MAX_DEPTH}` };
  }
  if (!Array.isArray(cmds)) return { ok: true };
  for (const cmd of cmds) {
    cmdBudget.count += 1;
    if (cmdBudget.count > ARCADE_MAX_CMDS) {
      return {
        ok: false,
        code: "pool_exhausted",
        reason: `MakeCode Arcade bundle command count exceeds max ${ARCADE_MAX_CMDS}`,
      };
    }
    if (!cmd || typeof cmd !== "object" || Array.isArray(cmd)) continue;
    for (const field of ARCADE_CMD_EXPR_FIELDS) {
      if (Object.prototype.hasOwnProperty.call(cmd, field)) {
        const er = validateArcadeExprDepth(cmd[field], 0);
        if (!er.ok) return er;
      }
    }
    if (Array.isArray(cmd.then)) {
      const r = validateArcadeCmdListExprDepth(cmd.then, cmdDepth + 1, cmdBudget);
      if (!r.ok) return r;
    }
    if (Array.isArray(cmd.else)) {
      const r = validateArcadeCmdListExprDepth(cmd.else, cmdDepth + 1, cmdBudget);
      if (!r.ok) return r;
    }
    if (Array.isArray(cmd.body)) {
      const r = validateArcadeCmdListExprDepth(cmd.body, cmdDepth + 1, cmdBudget);
      if (!r.ok) return r;
    }
  }
  return { ok: true };
}

function validateArcadeBundleExprDepth(data) {
  const cmdBudget = { count: 0 };
  const rStart = validateArcadeCmdListExprDepth(data.onStart, 0, cmdBudget);
  if (!rStart.ok) return rStart;
  const rUpdate = validateArcadeCmdListExprDepth(data.onUpdate, 0, cmdBudget);
  if (!rUpdate.ok) return rUpdate;
  if (data.functions && typeof data.functions === "object" && !Array.isArray(data.functions)) {
    for (const fnBody of Object.values(data.functions)) {
      const rFn = validateArcadeCmdListExprDepth(fnBody, 0, cmdBudget);
      if (!rFn.ok) return rFn;
    }
  }
  return { ok: true };
}

function sanitizeArcadeIdent(raw, prefix = "v_") {
  let s = String(raw || "").replace(/[^A-Za-z0-9_]/g, "_");
  if (!s || /^[0-9]/.test(s)) s = `${prefix}${s}`;
  if (s.length > 48) s = s.slice(0, 48);
  if (PXT_DANGEROUS_KEYS.has(s) || PXT_FORBIDDEN_IDENT_RE.test(s)) {
    s = `${prefix}${s}`.slice(0, 48);
  }
  return s;
}

function isUnsafeArcadeString(candidate) {
  if (!candidate) return false;
  if (PXT_DANGEROUS_KEYS.has(candidate) || PXT_DANGEROUS_KEYS.has(candidate.toLowerCase())) {
    return true;
  }
  if (hasArcadeForbiddenUrl(candidate) || hasArcadeForbiddenToken(candidate)) {
    return true;
  }
  const jsonToken = JSON.stringify(candidate).slice(1, -1);
  if (
    PXT_DANGEROUS_KEYS.has(jsonToken) ||
    hasArcadeForbiddenUrl(jsonToken) ||
    hasArcadeForbiddenToken(jsonToken)
  ) {
    return true;
  }
  return false;
}

function sanitizeArcadeString(raw, maxLen = 64, fallback = "") {
  let s = String(raw ?? "")
    .replace(/[\t\r\n]+/g, " ")
    .replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "");
  for (let pass = 0; pass < 8; pass++) {
    const prev = s;
    s = s
      .replace(/\/\*[\s\S]*?\*\//g, " ")
      .replace(PXT_FORBIDDEN_STR_URL_RE, "")
      .replace(PXT_FORBIDDEN_STR_TOKEN_RE, "")
      .replace(/\s+/g, " ")
      .trim();
    if (s === prev) break;
  }
  if (s.length > maxLen) s = s.slice(0, maxLen).trim();
  if (isUnsafeArcadeString(s)) {
    s = "";
  }
  if (!s) {
    const fb = String(fallback ?? "")
      .replace(/[\t\r\n]+/g, " ")
      .replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "")
      .trim()
      .slice(0, maxLen)
      .trim();
    return isUnsafeArcadeString(fb) ? "" : fb;
  }
  return s;
}

function parsePxtImgRows(rawTemplate, contextLabel = "img") {
  const lines = String(rawTemplate || "").split(/\r?\n/);
  const cleaned = [];
  for (const line of lines) {
    const compact = line.replace(/[ \t\r]+/g, "");
    if (!compact) continue;
    if (!/^[0-9a-fA-F.]+$/.test(compact)) {
      throw new Error(`MakeCode Arcade ${contextLabel} contains invalid pixel characters: '${compact.slice(0, 24)}'`);
    }
    cleaned.push(compact.toLowerCase());
  }
  if (cleaned.length === 0) {
    throw new Error(`MakeCode Arcade ${contextLabel} literal is empty`);
  }
  const height = Math.min(cleaned.length, 64);
  const sliced = cleaned.slice(0, height);
  let maxWidth = 0;
  for (const row of sliced) {
    if (row.length > maxWidth) maxWidth = row.length;
  }
  const width = Math.min(Math.max(maxWidth, 1), 64);
  const rows = sliced.map((r) => (r.length >= width ? r.slice(0, width) : r.padEnd(width, ".")));
  return { rows, width, height };
}

function makeFallbackSpriteRows(kind) {
  const ch = PXT_FALLBACK_KIND_COLOR[String(kind || "").toLowerCase()] || "9";
  const c = ch;
  return {
    width: 8,
    height: 8,
    rows: [
      `..${c}${c}${c}${c}..`,
      `.${c}${c}${c}${c}${c}${c}.`,
      `${c}${c}1${c}${c}1${c}${c}`,
      `${c}${c}${c}${c}${c}${c}${c}${c}`,
      `${c}${c}${c}${c}${c}${c}${c}${c}`,
      `${c}${c}1${c}${c}1${c}${c}`,
      `.${c}${c}${c}${c}${c}${c}.`,
      `..${c}${c}${c}${c}..`,
    ],
  };
}

function tokenizePxtTs(src, fileLabel = "main.ts") {
  const tokens = [];
  let titleFromComment = null;
  let i = 0;
  const n = src.length;
  let line = 1;

  while (i < n) {
    const ch = src[i];
    if (ch === " " || ch === "\t" || ch === "\r") {
      i++;
      continue;
    }
    if (ch === "\n") {
      line++;
      i++;
      continue;
    }
    // Line comment
    if (ch === "/" && i + 1 < n && src[i + 1] === "/") {
      const start = i + 2;
      i += 2;
      while (i < n && src[i] !== "\n") i++;
      if (!titleFromComment) {
        const comment = src.slice(start, i).trim();
        const m = /^title:\s*(.+)$/i.exec(comment);
        if (m) titleFromComment = m[1].trim();
      }
      continue;
    }
    // Block comment
    if (ch === "/" && i + 1 < n && src[i + 1] === "*") {
      const openLine = line;
      i += 2;
      let closed = false;
      while (i < n) {
        if (src[i] === "\n") line++;
        if (src[i] === "*" && i + 1 < n && src[i + 1] === "/") {
          i += 2;
          closed = true;
          break;
        }
        i++;
      }
      if (!closed) {
        throw new Error(`${fileLabel}:${openLine}: unclosed block comment`);
      }
      continue;
    }
    // String literal
    if (ch === '"' || ch === "'") {
      const quote = ch;
      const openLine = line;
      i++;
      let val = "";
      let closed = false;
      while (i < n) {
        const c = src[i];
        if (c === "\n") {
          throw new Error(`${fileLabel}:${openLine}: unclosed string literal`);
        }
        if (c === "\\") {
          if (i + 1 >= n) break;
          const esc = src[i + 1];
          if (esc === "n") val += "\n";
          else if (esc === "t") val += "\t";
          else if (esc === "r") val += "\r";
          else val += esc;
          i += 2;
          continue;
        }
        if (c === quote) {
          i++;
          closed = true;
          break;
        }
        val += c;
        i++;
      }
      if (!closed) {
        throw new Error(`${fileLabel}:${openLine}: unclosed string literal`);
      }
      tokens.push({ type: "string", value: val, line: openLine });
      continue;
    }
    // Template literal
    if (ch === "`") {
      const openLine = line;
      i++;
      let val = "";
      let closed = false;
      while (i < n) {
        const c = src[i];
        if (c === "\n") line++;
        if (c === "\\") {
          if (i + 1 >= n) break;
          val += src[i + 1];
          i += 2;
          continue;
        }
        if (c === "`") {
          i++;
          closed = true;
          break;
        }
        val += c;
        i++;
      }
      if (!closed) {
        throw new Error(`${fileLabel}:${openLine}: unclosed template literal`);
      }
      tokens.push({ type: "template", value: val, line: openLine });
      continue;
    }
    // Number
    if (ch >= "0" && ch <= "9") {
      const start = i;
      if (ch === "0" && i + 1 < n && (src[i + 1] === "x" || src[i + 1] === "X")) {
        i += 2;
        while (i < n && /[0-9a-fA-F]/.test(src[i])) i++;
        const num = parseInt(src.slice(start, i), 16);
        tokens.push({ type: "number", value: Number.isFinite(num) ? num : 0, line });
      } else {
        while (i < n && src[i] >= "0" && src[i] <= "9") i++;
        if (i < n && src[i] === "." && i + 1 < n && src[i + 1] >= "0" && src[i + 1] <= "9") {
          i++;
          while (i < n && src[i] >= "0" && src[i] <= "9") i++;
        }
        const num = Number(src.slice(start, i));
        tokens.push({ type: "number", value: Number.isFinite(num) ? num : 0, line });
      }
      continue;
    }
    // Identifier
    if ((ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_" || ch === "$") {
      const start = i;
      i++;
      while (
        i < n &&
        ((src[i] >= "a" && src[i] <= "z") ||
          (src[i] >= "A" && src[i] <= "Z") ||
          (src[i] >= "0" && src[i] <= "9") ||
          src[i] === "_" ||
          src[i] === "$")
      ) {
        i++;
      }
      tokens.push({ type: "ident", value: src.slice(start, i), line });
      continue;
    }
    // 3-char operators
    const three = src.slice(i, i + 3);
    if (three === "===" || three === "!==") {
      tokens.push({ type: "punct", value: three, line });
      i += 3;
      continue;
    }
    // 2-char operators
    const two = src.slice(i, i + 2);
    if (
      two === "==" ||
      two === "!=" ||
      two === "<=" ||
      two === ">=" ||
      two === "&&" ||
      two === "||" ||
      two === "+=" ||
      two === "-=" ||
      two === "*=" ||
      two === "/=" ||
      two === "++" ||
      two === "--" ||
      two === "=>"
    ) {
      tokens.push({ type: "punct", value: two, line });
      i += 2;
      continue;
    }
    // 1-char punctuation
    if ("(){}[],;:.?+-*/%!<>|&=".includes(ch)) {
      tokens.push({ type: "punct", value: ch, line });
      i++;
      continue;
    }
    throw new Error(`${fileLabel}:${line}: unexpected character '${ch}'`);
  }

  return { tokens, titleFromComment };
}

function verifyPxtTokensSafeAndBalanced(tokens, fileLabel = "main.ts") {
  const stack = [];
  const match = { "(": ")", "{": "}", "[": "]" };
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.type === "punct") {
      if (t.value === "(" || t.value === "{" || t.value === "[") {
        stack.push({ ch: t.value, line: t.line });
      } else if (t.value === ")" || t.value === "}" || t.value === "]") {
        if (stack.length === 0) {
          throw new Error(`${fileLabel}:${t.line}: unmatched closing '${t.value}'`);
        }
        const top = stack.pop();
        if (match[top.ch] !== t.value) {
          throw new Error(`${fileLabel}:${t.line}: mismatched delimiter '${top.ch}' (line ${top.line}) and '${t.value}'`);
        }
      }
    } else if (t.type === "ident") {
      const next = tokens[i + 1];
      const prev = i > 0 ? tokens[i - 1] : null;
      const isMemberProp = prev && prev.type === "punct" && prev.value === ".";
      if (!isMemberProp && PXT_FORBIDDEN_HOST_CALLS.has(t.value) && next && next.type === "punct" && next.value === "(") {
        throw new Error(`${fileLabel}:${t.line}: offline sandbox forbids host/network call '${t.value}(...)'`);
      }
      if (!isMemberProp && t.value === "new" && next && next.type === "ident" && (next.value === "Function" || next.value === "XMLHttpRequest" || next.value === "WebSocket")) {
        throw new Error(`${fileLabel}:${t.line}: offline sandbox forbids 'new ${next.value}'`);
      }
      if (!isMemberProp && t.value === "process" && next && next.type === "punct" && (next.value === "." || next.value === "[")) {
        throw new Error(`${fileLabel}:${t.line}: offline sandbox forbids host API 'process${next.value}...'`);
      }
      if (!isMemberProp && PXT_FORBIDDEN_HOST_IDENTS.has(t.value)) {
        throw new Error(`${fileLabel}:${t.line}: offline sandbox forbids host API '${t.value}'`);
      }
    }
  }
  if (stack.length > 0) {
    const top = stack[stack.length - 1];
    throw new Error(`${fileLabel}:${top.line}: unclosed '${top.ch}'`);
  }
}

function extractPxtAssetImages(files) {
  const assets = new Map();
  for (const f of files) {
    if (!f.path.toLowerCase().endsWith(".ts")) continue;
    let src;
    try {
      src = decodeUtf8Text(f.bytes, f.path);
    } catch {
      continue;
    }
    let toks;
    try {
      toks = tokenizePxtTs(src, f.path).tokens;
    } catch {
      continue;
    }
    for (let i = 0; i < toks.length; i++) {
      // Pattern 1: case "Name": return img`...`
      if (toks[i].type === "ident" && toks[i].value === "case") {
        const names = [];
        let j = i;
        while (j < toks.length && toks[j].type === "ident" && toks[j].value === "case") {
          if (j + 2 < toks.length && toks[j + 1].type === "string" && toks[j + 2].type === "punct" && toks[j + 2].value === ":") {
            names.push(toks[j + 1].value);
            j += 3;
          } else {
            break;
          }
        }
        if (
          names.length > 0 &&
          j + 2 < toks.length &&
          toks[j].type === "ident" &&
          toks[j].value === "return" &&
          toks[j + 1].type === "ident" &&
          toks[j + 1].value === "img" &&
          toks[j + 2].type === "template"
        ) {
          try {
            const parsed = parsePxtImgRows(toks[j + 2].value, `asset '${names[0]}'`);
            for (const nm of names) {
              assets.set(nm, parsed);
              assets.set(nm.toLowerCase(), parsed);
            }
          } catch {
            // Skip malformed optional asset in companion file
          }
          i = j + 2;
          continue;
        }
      }
      // Pattern 2: const/let Name = img`...`
      if (
        (toks[i].type === "ident" && (toks[i].value === "const" || toks[i].value === "let")) &&
        i + 4 < toks.length &&
        toks[i + 1].type === "ident" &&
        toks[i + 2].type === "punct" &&
        toks[i + 2].value === "=" &&
        toks[i + 3].type === "ident" &&
        toks[i + 3].value === "img" &&
        toks[i + 4].type === "template"
      ) {
        try {
          const parsed = parsePxtImgRows(toks[i + 4].value, `asset '${toks[i + 1].value}'`);
          assets.set(toks[i + 1].value, parsed);
          assets.set(toks[i + 1].value.toLowerCase(), parsed);
        } catch {
          // Ignore malformed asset
        }
      }
    }
  }
  return assets;
}

function scalePxtVelocity(expr) {
  if (typeof expr === "number" && Number.isFinite(expr)) {
    return Math.round((expr / 30) * 100) / 100;
  }
  return { bin: ["/", expr, 30] };
}

function compileMakeCodePxtTs(files, programFile, pxtMeta, options) {
  const src = decodeUtf8Text(programFile.bytes, programFile.path);
  if (!src.trim()) {
    throw new Error("MakeCode Arcade TypeScript source is empty");
  }
  const { tokens, titleFromComment } = tokenizePxtTs(src, programFile.path);
  if (tokens.length === 0) {
    throw new Error("MakeCode Arcade TypeScript source is empty");
  }
  verifyPxtTokensSafeAndBalanced(tokens, programFile.path);

  const assetImages = extractPxtAssetImages(files);

  // Build AST via clean bounded recursive descent parser
  let pos = 0;
  let parseDepth = 0;
  const withParseDepth = (fn) => {
    parseDepth += 1;
    if (parseDepth > ARCADE_MAX_PARSE_DEPTH) {
      parseDepth -= 1;
      throw new Error(`${programFile.path}: MakeCode Arcade source exceeds maximum nesting depth`);
    }
    try {
      return fn();
    } finally {
      parseDepth -= 1;
    }
  };
  const peek = (offset = 0) => tokens[pos + offset] || null;
  const at = (type, value) => {
    const t = peek();
    return Boolean(t && t.type === type && (value === undefined || t.value === value));
  };
  const next = () => tokens[pos++];
  const expect = (type, value) => {
    const t = peek();
    if (!t || t.type !== type || (value !== undefined && t.value !== value)) {
      const got = t ? `'${t.value}' (line ${t.line})` : "end of file";
      throw new Error(`${programFile.path}: expected ${value !== undefined ? `'${value}'` : type}, got ${got}`);
    }
    return next();
  };
  const matchPunct = (v) => {
    if (at("punct", v)) {
      next();
      return true;
    }
    return false;
  };
  const matchIdent = (v) => {
    if (at("ident", v)) {
      next();
      return true;
    }
    return false;
  };

  function skipTypeAnnotation() {
    if (!matchPunct(":")) return;
    let angleDepth = 0;
    let parenDepth = 0;
    let bracketDepth = 0;
    while (pos < tokens.length) {
      const t = peek();
      if (t.type === "punct") {
        if (t.value === "<") { angleDepth++; next(); continue; }
        if (t.value === ">" && angleDepth > 0) { angleDepth--; next(); continue; }
        if (t.value === "(") { parenDepth++; next(); continue; }
        if (t.value === ")") {
          if (parenDepth === 0) break;
          parenDepth--;
          next();
          continue;
        }
        if (t.value === "[") { bracketDepth++; next(); continue; }
        if (t.value === "]") {
          if (bracketDepth === 0) break;
          bracketDepth--;
          next();
          continue;
        }
        if (angleDepth === 0 && parenDepth === 0 && bracketDepth === 0) {
          if (t.value === "=" || t.value === "," || t.value === ";" || t.value === "{" || t.value === "}") {
            break;
          }
          if (t.value === "." || t.value === "|" || t.value === "&" || t.value === "=>") {
            next();
            continue;
          }
          break;
        }
      } else if (t.type === "ident") {
        next();
        continue;
      } else {
        if (angleDepth === 0 && parenDepth === 0 && bracketDepth === 0) break;
      }
      next();
    }
  }

  function skipBalancedBlock() {
    expect("punct", "{");
    let depth = 1;
    while (pos < tokens.length && depth > 0) {
      const t = next();
      if (t.type === "punct" && t.value === "{") depth++;
      else if (t.type === "punct" && t.value === "}") depth--;
    }
  }

  function parseParamList() {
    expect("punct", "(");
    const params = [];
    while (!at("punct", ")") && pos < tokens.length) {
      if (at("ident")) {
        const pName = next().value;
        matchPunct("?");
        skipTypeAnnotation();
        if (matchPunct("=")) parseExpr();
        params.push(pName);
      } else {
        next();
      }
      if (!matchPunct(",")) break;
    }
    expect("punct", ")");
    return params;
  }

  function parseBlock() {
    return withParseDepth(() => {
      expect("punct", "{");
      const body = [];
      while (!at("punct", "}") && pos < tokens.length) {
        const stmt = parseStmt();
        if (stmt) body.push(stmt);
      }
      expect("punct", "}");
      return body;
    });
  }

  function parseStmt() {
    return withParseDepth(() => {
      while (matchPunct(";")) { /* skip empty semicolons */ }
      if (pos >= tokens.length || at("punct", "}")) return null;

      if (matchIdent("export")) {
        // Allow export const/let/function/namespace
      }

      if (at("ident", "namespace")) {
        next();
        if (at("ident")) next();
        skipBalancedBlock();
        return { kind: "noop" };
      }
      if (at("ident", "enum") || at("ident", "interface")) {
        next();
        if (at("ident")) next();
        skipBalancedBlock();
        return { kind: "noop" };
      }
      if (at("ident", "type") && peek(1)?.type === "ident" && peek(2)?.value === "=") {
        const contPuncts = new Set(["=", "|", "&", "<", ","]);
        let curLine = peek().line;
        let prev = next();
        let delimDepth = 0;
        while (pos < tokens.length) {
          const cur = peek();
          if (delimDepth === 0 && cur.type === "punct" && (cur.value === ";" || cur.value === "}")) {
            break;
          }
          if (delimDepth === 0 && cur.line !== curLine && !(prev.type === "punct" && contPuncts.has(prev.value))) {
            break;
          }
          prev = next();
          curLine = prev.line;
          if (prev.type === "punct") {
            if (prev.value === "{" || prev.value === "(" || prev.value === "[") delimDepth++;
            else if (prev.value === "}" || prev.value === ")" || prev.value === "]") delimDepth = Math.max(0, delimDepth - 1);
          }
        }
        matchPunct(";");
        return { kind: "noop" };
      }

      if (at("ident", "function")) {
        next();
        const name = expect("ident").value;
        const params = parseParamList();
        skipTypeAnnotation();
        const body = parseBlock();
        return { kind: "funcDecl", name, params, body };
      }

      if (at("ident", "let") || at("ident", "const") || at("ident", "var")) {
        next();
        const name = expect("ident").value;
        skipTypeAnnotation();
        let init = { kind: "lit", value: 0 };
        if (matchPunct("=")) {
          init = parseExpr();
        }
        matchPunct(";");
        return { kind: "varDecl", name, init };
      }

      if (at("ident", "if")) {
        next();
        expect("punct", "(");
        const cond = parseExpr();
        expect("punct", ")");
        const thenBody = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
        let elseBody = [];
        if (matchIdent("else")) {
          elseBody = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
        }
        return { kind: "if", cond, thenBody, elseBody };
      }

      if (at("ident", "while")) {
        next();
        expect("punct", "(");
        const cond = parseExpr();
        expect("punct", ")");
        const body = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
        return { kind: "while", cond, body };
      }

      if (at("ident", "for")) {
        next();
        expect("punct", "(");
        let init = null;
        if (!at("punct", ";")) {
          if (at("ident", "let") || at("ident", "const") || at("ident", "var")) {
            next();
            const name = expect("ident").value;
            skipTypeAnnotation();
            if (matchIdent("of") || matchIdent("in")) {
              const iterable = parseExpr();
              expect("punct", ")");
              const body = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
              return { kind: "forOf", name, iterable, body };
            }
            const initExpr = matchPunct("=") ? parseExpr() : { kind: "lit", value: 0 };
            init = { kind: "varDecl", name, init: initExpr };
          } else if (at("ident") && peek(1)?.type === "ident" && (peek(1).value === "of" || peek(1).value === "in")) {
            const name = next().value;
            next();
            const iterable = parseExpr();
            expect("punct", ")");
            const body = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
            return { kind: "forOf", name, iterable, body };
          } else {
            init = parseExprStmtNoSemi();
          }
        }
        expect("punct", ";");
        const cond = at("punct", ";") ? { kind: "lit", value: true } : parseExpr();
        expect("punct", ";");
        const update = at("punct", ")") ? null : parseExprStmtNoSemi();
        expect("punct", ")");
        const body = at("punct", "{") ? parseBlock() : [parseStmt()].filter(Boolean);
        return { kind: "for", init, cond, update, body };
      }

      if (at("ident", "return")) {
        next();
        if (!at("punct", ";") && !at("punct", "}")) {
          parseExpr();
        }
        matchPunct(";");
        return { kind: "noop" };
      }

      if (at("ident", "break") || at("ident", "continue")) {
        next();
        matchPunct(";");
        return { kind: "noop" };
      }

      if (at("punct", "{")) {
        const body = parseBlock();
        return { kind: "block", body };
      }

      const stmt = parseExprStmtNoSemi();
      matchPunct(";");
      return stmt;
    });
  }

  function parseExprStmtNoSemi() {
    const expr = parseExpr();
    const t = peek();
    if (t && t.type === "punct" && (t.value === "=" || t.value === "+=" || t.value === "-=" || t.value === "*=" || t.value === "/=")) {
      const op = next().value;
      const rhs = parseExpr();
      return { kind: "assign", target: expr, op, value: rhs };
    }
    if (t && t.type === "punct" && (t.value === "++" || t.value === "--")) {
      const op = next().value;
      return { kind: "update", target: expr, op };
    }
    return { kind: "exprStmt", expr };
  }

  function parseExpr() {
    return withParseDepth(() => parseOr());
  }

  function parseOr() {
    let left = parseAnd();
    while (matchPunct("||")) {
      left = { kind: "bin", op: "||", left, right: parseAnd() };
    }
    return left;
  }

  function parseAnd() {
    let left = parseEq();
    while (matchPunct("&&")) {
      left = { kind: "bin", op: "&&", left, right: parseEq() };
    }
    return left;
  }

  function parseEq() {
    let left = parseRel();
    while (at("punct", "==") || at("punct", "!=") || at("punct", "===") || at("punct", "!==")) {
      const raw = next().value;
      const op = raw === "===" ? "==" : raw === "!==" ? "!=" : raw;
      left = { kind: "bin", op, left, right: parseRel() };
    }
    return left;
  }

  function parseRel() {
    let left = parseAdd();
    while (at("punct", "<") || at("punct", "<=") || at("punct", ">") || at("punct", ">=")) {
      const op = next().value;
      left = { kind: "bin", op, left, right: parseAdd() };
    }
    return left;
  }

  function parseAdd() {
    let left = parseMul();
    while (at("punct", "+") || at("punct", "-")) {
      const op = next().value;
      left = { kind: "bin", op, left, right: parseMul() };
    }
    return left;
  }

  function parseMul() {
    let left = parseUnary();
    while (at("punct", "*") || at("punct", "/") || at("punct", "%")) {
      const op = next().value;
      left = { kind: "bin", op, left, right: parseUnary() };
    }
    return left;
  }

  function parseUnary() {
    if (matchPunct("!")) {
      return withParseDepth(() => ({ kind: "not", arg: parseUnary() }));
    }
    if (matchPunct("-")) {
      return withParseDepth(() => {
        const arg = parseUnary();
        if (arg.kind === "lit" && typeof arg.value === "number") {
          return { kind: "lit", value: -arg.value };
        }
        return { kind: "bin", op: "-", left: { kind: "lit", value: 0 }, right: arg };
      });
    }
    if (matchPunct("+")) {
      return withParseDepth(() => parseUnary());
    }
    return parsePostfix();
  }

  function parsePostfix() {
    let node = parsePrimary();
    while (pos < tokens.length) {
      if (matchPunct(".")) {
        const prop = expect("ident").value;
        node = { kind: "member", object: node, property: prop };
        if (at("template")) {
          const tpl = next().value;
          node = { kind: "taggedTemplate", tag: node, raw: tpl };
        }
      } else if (at("punct", "(")) {
        next();
        const args = [];
        while (!at("punct", ")") && pos < tokens.length) {
          args.push(parseExpr());
          if (!matchPunct(",")) break;
        }
        expect("punct", ")");
        node = { kind: "call", callee: node, args };
      } else if (at("punct", "[")) {
        next();
        const idx = parseExpr();
        expect("punct", "]");
        node = { kind: "index", object: node, index: idx };
      } else if (at("template") && node.kind === "ident") {
        const tpl = next().value;
        node = { kind: "taggedTemplate", tag: node, raw: tpl };
      } else {
        break;
      }
    }
    return node;
  }

  function parsePrimary() {
    const t = peek();
    if (!t) {
      throw new Error(`${programFile.path}: unexpected end of input in expression`);
    }
    if (t.type === "number") {
      next();
      return { kind: "lit", value: t.value };
    }
    if (t.type === "string" || t.type === "template") {
      next();
      return { kind: "lit", value: t.value };
    }
    if (t.type === "ident") {
      if (t.value === "true") { next(); return { kind: "lit", value: true }; }
      if (t.value === "false") { next(); return { kind: "lit", value: false }; }
      if (t.value === "null" || t.value === "undefined") { next(); return { kind: "lit", value: null }; }
      if (t.value === "function") {
        next();
        if (at("ident")) next(); // optional fn name
        const params = parseParamList();
        skipTypeAnnotation();
        const body = parseBlock();
        return { kind: "fnExpr", params, body };
      }
      // Single-arg arrow function: x => ...
      if (peek(1)?.type === "punct" && peek(1).value === "=>") {
        const pName = next().value;
        next(); // =>
        const body = at("punct", "{") ? parseBlock() : [{ kind: "exprStmt", expr: parseExpr() }];
        return { kind: "fnExpr", params: [pName], body };
      }
      next();
      return { kind: "ident", name: t.value };
    }
    if (t.type === "punct" && t.value === "(") {
      // Check for arrow function `(a, b) => ...`
      const saved = pos;
      let isArrow = false;
      let depth = 0;
      let scan = pos;
      while (scan < tokens.length) {
        if (tokens[scan].type === "punct" && tokens[scan].value === "(") {
          depth++;
          if (depth > ARCADE_MAX_PARSE_DEPTH) break;
        } else if (tokens[scan].type === "punct" && tokens[scan].value === ")") {
          depth--;
          if (depth === 0) {
            if (tokens[scan + 1]?.type === "punct" && tokens[scan + 1].value === "=>") {
              isArrow = true;
            }
            break;
          }
        }
        scan++;
      }
      if (isArrow) {
        const params = parseParamList();
        expect("punct", "=>");
        const body = at("punct", "{") ? parseBlock() : [{ kind: "exprStmt", expr: parseExpr() }];
        return { kind: "fnExpr", params, body };
      }
      pos = saved;
      next(); // (
      const inner = parseExpr();
      expect("punct", ")");
      return inner;
    }
    if (t.type === "punct" && t.value === "[") {
      next();
      const elems = [];
      while (!at("punct", "]") && pos < tokens.length) {
        elems.push(parseExpr());
        if (!matchPunct(",")) break;
      }
      expect("punct", "]");
      return { kind: "array", elements: elems };
    }
    throw new Error(`${programFile.path}:${t.line}: unexpected token '${t.value}' in expression`);
  }

  const astStmts = [];
  while (pos < tokens.length) {
    const stmt = parseStmt();
    if (stmt) astStmts.push(stmt);
  }

  // ---- Lower AST -> id.arcade-bundle/v1 ----
  const sprites = {};
  const spriteKeyToDef = new Map();
  let spriteDefSeq = 0;
  let projEntitySeq = 0;
  let intervalSeq = 0;

  // Map PXT variable name -> { id, kind, width, height }
  const spriteVars = new Map();
  // List of all created sprite entities for onOverlap expansion
  const spriteEntities = [];
  const clampSprites = new Set();
  const functions = {};
  const declaredFuncs = new Map();

  let bgColor = 15;
  let bgColorSet = false;
  let hasDynamicBg = false;
  let usesLife = false;
  let lifeInitialized = false;

  const onStart = [];
  const onUpdateMoves = [];
  const onUpdateButtonEvents = [];
  const onUpdateUser = [];
  const deferredOverlaps = [];
  const deferredLifeZero = [];
  const trackedButtonEvents = new Set();

  let emittedCmdCount = 0;
  function chargeCmdBudget(delta = 1) {
    emittedCmdCount += delta;
    if (emittedCmdCount > ARCADE_MAX_COMPILED_CMDS) {
      throw new Error(
        `${programFile.path}: MakeCode Arcade compiled program exceeds maximum command budget (${ARCADE_MAX_COMPILED_CMDS})`,
      );
    }
  }
  function emitCmd(targetArr, cmd) {
    chargeCmdBudget(1);
    targetArr.push(cmd);
  }
  function emitCmdFront(targetArr, cmd) {
    chargeCmdBudget(1);
    targetArr.unshift(cmd);
  }

  function registerSpriteDef(parsedSprite) {
    const key = parsedSprite.rows.join("|");
    if (spriteKeyToDef.has(key)) {
      return {
        defName: spriteKeyToDef.get(key),
        width: parsedSprite.width,
        height: parsedSprite.height,
      };
    }
    if (spriteDefSeq >= PXT_ARCADE_MAX_SPRITES) {
      const firstDef = Object.keys(sprites)[0];
      return { defName: firstDef, width: parsedSprite.width, height: parsedSprite.height };
    }
    const defName = `spr_${spriteDefSeq++}`;
    sprites[defName] = { rows: parsedSprite.rows };
    spriteKeyToDef.set(key, defName);
    return { defName, width: parsedSprite.width, height: parsedSprite.height };
  }

  function resolveMemberChain(node) {
    const parts = [];
    let cur = node;
    while (cur && cur.kind === "member") {
      parts.unshift(cur.property);
      cur = cur.object;
    }
    if (cur && cur.kind === "ident") {
      parts.unshift(cur.name);
      return parts;
    }
    return null;
  }

  function resolveSpriteKind(node) {
    if (!node) return "player";
    const chain = resolveMemberChain(node);
    if (chain && chain.length >= 2 && chain[0] === "SpriteKind") {
      return sanitizeArcadeIdent(chain[1].toLowerCase(), "k_");
    }
    if (node.kind === "ident") {
      return sanitizeArcadeIdent(node.name.toLowerCase(), "k_");
    }
    if (node.kind === "lit" && typeof node.value === "string") {
      return sanitizeArcadeIdent(node.value.toLowerCase(), "k_");
    }
    return "player";
  }

  function resolveImageNode(node, kindHint = "player") {
    if (node && node.kind === "taggedTemplate") {
      const chain = resolveMemberChain(node.tag);
      if (chain && chain.length === 1 && chain[0] === "img") {
        return registerSpriteDef(parsePxtImgRows(node.raw, "img"));
      }
      if (chain && chain.length === 2 && chain[0] === "assets" && (chain[1] === "image" || chain[1] === "tile")) {
        const assetName = String(node.raw || "").trim();
        const found = assetImages.get(assetName) || assetImages.get(assetName.toLowerCase());
        if (found) return registerSpriteDef(found);
        return registerSpriteDef(makeFallbackSpriteRows(kindHint));
      }
    }
    if (node && node.kind === "ident") {
      const found = assetImages.get(node.name) || assetImages.get(node.name.toLowerCase());
      if (found) return registerSpriteDef(found);
    }
    return registerSpriteDef(makeFallbackSpriteRows(kindHint));
  }

  function resolveSpriteEntityId(node, paramAliases) {
    if (!node || node.kind !== "ident") return null;
    if (paramAliases && paramAliases.has(node.name)) {
      return paramAliases.get(node.name);
    }
    const info = spriteVars.get(node.name);
    return info ? info.id : null;
  }

  function registerSpriteEntity(varName, defInfo, kind) {
    const id = sanitizeArcadeIdent(varName, "s_");
    const existing = spriteEntities.find((e) => e.id === id);
    if (existing) {
      existing.kind = kind;
      existing.width = defInfo.width;
      existing.height = defInfo.height;
      spriteVars.set(varName, existing);
      return existing;
    }
    const ent = { id, kind, width: defInfo.width, height: defInfo.height, varName };
    spriteVars.set(varName, ent);
    spriteEntities.push(ent);
    return ent;
  }

  function lowerExpr(node, paramAliases = null, exprDepth = 0) {
    if (exprDepth > ARCADE_MAX_EXPR_DEPTH) {
      throw new Error(`${programFile.path}: MakeCode Arcade expression exceeds maximum nesting depth (${ARCADE_MAX_EXPR_DEPTH})`);
    }
    if (!node) return 0;
    if (node.kind === "lit") {
      if (typeof node.value === "string") {
        return sanitizeArcadeString(node.value, 32, "");
      }
      if (typeof node.value === "number" && Number.isFinite(node.value)) {
        return node.value;
      }
      if (typeof node.value === "boolean" || node.value === null) {
        return node.value;
      }
      return 0;
    }
    if (node.kind === "ident") {
      return { var: sanitizeArcadeIdent(node.name, "v_") };
    }
    if (node.kind === "not") {
      return { not: lowerExpr(node.arg, paramAliases, exprDepth + 1) };
    }
    if (node.kind === "bin") {
      const l = lowerExpr(node.left, paramAliases, exprDepth + 1);
      const r = lowerExpr(node.right, paramAliases, exprDepth + 1);
      if (typeof l === "number" && typeof r === "number") {
        if (node.op === "+") return l + r;
        if (node.op === "-") return l - r;
        if (node.op === "*") return l * r;
        if (node.op === "/" && r !== 0) return l / r;
        if (node.op === "%" && r !== 0) return l % r;
      }
      return { bin: [node.op, l, r] };
    }
    if (node.kind === "member") {
      const entId = resolveSpriteEntityId(node.object, paramAliases);
      if (entId) {
        const p = node.property;
        if (p === "x" || p === "left") return { prop: [entId, "x"] };
        if (p === "y" || p === "top") return { prop: [entId, "y"] };
        if (p === "vx") return { prop: [entId, "vx"] };
        if (p === "vy") return { prop: [entId, "vy"] };
        const entInfo = spriteEntities.find((e) => e.id === entId);
        if (p === "width") return entInfo ? entInfo.width : 8;
        if (p === "height") return entInfo ? entInfo.height : 8;
        if (p === "right") return { bin: ["+", { prop: [entId, "x"] }, entInfo ? entInfo.width : 8] };
        if (p === "bottom") return { bin: ["+", { prop: [entId, "y"] }, entInfo ? entInfo.height : 8] };
      }
      const chain = resolveMemberChain(node);
      if (chain && chain.length === 2 && chain[0] === "Math") {
        if (chain[1] === "PI") return 3.14159;
      }
      return 0;
    }
    if (node.kind === "call") {
      const chain = resolveMemberChain(node.callee);
      if (chain) {
        const key = chain.join(".");
        if (key === "randint" || key === "Math.randomRange") {
          const lo = lowerExpr(node.args[0] || { kind: "lit", value: 0 }, paramAliases, exprDepth + 1);
          const hi = lowerExpr(node.args[1] || { kind: "lit", value: 1 }, paramAliases, exprDepth + 1);
          return { rand: [lo, hi] };
        }
        if (key === "info.score") {
          return { score: true };
        }
        if (key === "info.life") {
          usesLife = true;
          return { var: "__life" };
        }
        if (key === "scene.screenWidth") return 160;
        if (key === "scene.screenHeight") return 120;
        if (chain.length === 3 && chain[0] === "controller" && chain[2] === "isPressed") {
          const btn = PXT_BUTTON_MAP[chain[1].toLowerCase()];
          if (btn) return { btn };
        }
        if (key === "Math.min" && node.args.length >= 2) {
          const a = lowerExpr(node.args[0], paramAliases, exprDepth + 1);
          const b = lowerExpr(node.args[1], paramAliases, exprDepth + 1);
          if (typeof a === "number" && typeof b === "number") return Math.min(a, b);
          return a;
        }
        if (key === "Math.max" && node.args.length >= 2) {
          const a = lowerExpr(node.args[0], paramAliases, exprDepth + 1);
          const b = lowerExpr(node.args[1], paramAliases, exprDepth + 1);
          if (typeof a === "number" && typeof b === "number") return Math.max(a, b);
          return a;
        }
        if (key === "Math.abs" && node.args.length >= 1) {
          const a = lowerExpr(node.args[0], paramAliases, exprDepth + 1);
          if (typeof a === "number") return Math.abs(a);
          return a;
        }
        if ((key === "Math.floor" || key === "Math.round" || key === "Math.ceil") && node.args.length >= 1) {
          const a = lowerExpr(node.args[0], paramAliases, exprDepth + 1);
          if (typeof a === "number") {
            return key === "Math.floor" ? Math.floor(a) : key === "Math.ceil" ? Math.ceil(a) : Math.round(a);
          }
          return a;
        }
      }
      return 0;
    }
    return 0;
  }

  function lowerSpriteCreateCall(varName, callNode, outCmds, paramAliases) {
    const chain = resolveMemberChain(callNode.callee);
    if (!chain || chain[0] !== "sprites") return false;
    const method = chain[1];
    if (method === "create") {
      const kind = resolveSpriteKind(callNode.args[1]);
      const defInfo = resolveImageNode(callNode.args[0], kind);
      const ent = registerSpriteEntity(varName, defInfo, kind);
      const cx = Math.floor((160 - defInfo.width) / 2);
      const cy = Math.floor((120 - defInfo.height) / 2);
      emitCmd(outCmds, { op: "sprite.create", id: ent.id, sprite: defInfo.defName, x: cx, y: cy, kind: ent.kind });
      return true;
    }
    if (method === "createProjectileFromSide") {
      const defInfo = resolveImageNode(callNode.args[0], "projectile");
      const ent = registerSpriteEntity(varName, defInfo, "projectile");
      const vxExpr = lowerExpr(callNode.args[1] || { kind: "lit", value: 0 }, paramAliases);
      const vyExpr = lowerExpr(callNode.args[2] || { kind: "lit", value: 0 }, paramAliases);
      let sx = { rand: [8, Math.max(8, 152 - defInfo.width)] };
      let sy = { rand: [8, Math.max(8, 112 - defInfo.height)] };
      if (typeof vxExpr === "number" && vxExpr > 0) sx = 0;
      else if (typeof vxExpr === "number" && vxExpr < 0) sx = Math.max(0, 160 - defInfo.width);
      if (typeof vyExpr === "number" && vyExpr > 0) sy = 0;
      else if (typeof vyExpr === "number" && vyExpr < 0) sy = Math.max(0, 120 - defInfo.height);
      emitCmd(outCmds, { op: "sprite.create", id: ent.id, sprite: defInfo.defName, x: sx, y: sy, kind: "projectile" });
      emitCmd(outCmds, { op: "sprite.setVel", id: ent.id, vx: scalePxtVelocity(vxExpr), vy: scalePxtVelocity(vyExpr) });
      return true;
    }
    if (method === "createProjectileFromSprite") {
      const defInfo = resolveImageNode(callNode.args[0], "projectile");
      const ent = registerSpriteEntity(varName, defInfo, "projectile");
      const fromId = resolveSpriteEntityId(callNode.args[1], paramAliases);
      const vxExpr = lowerExpr(callNode.args[2] || { kind: "lit", value: 0 }, paramAliases);
      const vyExpr = lowerExpr(callNode.args[3] || { kind: "lit", value: 0 }, paramAliases);
      const sx = fromId ? { prop: [fromId, "x"] } : 80;
      const sy = fromId ? { prop: [fromId, "y"] } : 60;
      emitCmd(outCmds, { op: "sprite.create", id: ent.id, sprite: defInfo.defName, x: sx, y: sy, kind: "projectile" });
      emitCmd(outCmds, { op: "sprite.setVel", id: ent.id, vx: scalePxtVelocity(vxExpr), vy: scalePxtVelocity(vyExpr) });
      return true;
    }
    return false;
  }

  function lowerStmts(stmts, outCmds, paramAliases = null, isTopLevel = false, blockDepth = 0) {
    if (blockDepth > ARCADE_MAX_DEPTH) {
      throw new Error(`${programFile.path}: MakeCode Arcade block nesting exceeds maximum depth (${ARCADE_MAX_DEPTH})`);
    }
    for (const stmt of stmts) {
      if (!stmt || stmt.kind === "noop") continue;

      if (stmt.kind === "block") {
        lowerStmts(stmt.body, outCmds, paramAliases, false, blockDepth + 1);
        continue;
      }

      if (stmt.kind === "funcDecl") {
        const safeFn = sanitizeArcadeIdent(stmt.name, "fn_");
        if (Object.keys(functions).length < PXT_ARCADE_MAX_FUNCS) {
          const fnBody = [];
          lowerStmts(stmt.body, fnBody, paramAliases, false, blockDepth + 1);
          functions[safeFn] = fnBody;
          declaredFuncs.set(stmt.name, safeFn);
        }
        continue;
      }

      if (stmt.kind === "varDecl") {
        if (stmt.init && stmt.init.kind === "call" && lowerSpriteCreateCall(stmt.name, stmt.init, outCmds, paramAliases)) {
          continue;
        }
        if (stmt.init && stmt.init.kind === "lit" && stmt.init.value === null) {
          emitCmd(outCmds, { op: "set", name: sanitizeArcadeIdent(stmt.name, "v_"), value: 0 });
          continue;
        }
        emitCmd(outCmds, {
          op: "set",
          name: sanitizeArcadeIdent(stmt.name, "v_"),
          value: lowerExpr(stmt.init, paramAliases),
        });
        continue;
      }

      if (stmt.kind === "assign") {
        if (stmt.target.kind === "ident") {
          if (stmt.op === "=" && stmt.value.kind === "call" && lowerSpriteCreateCall(stmt.target.name, stmt.value, outCmds, paramAliases)) {
            continue;
          }
          const safeVar = sanitizeArcadeIdent(stmt.target.name, "v_");
          const val = lowerExpr(stmt.value, paramAliases);
          if (stmt.op === "=") {
            emitCmd(outCmds, { op: "set", name: safeVar, value: val });
          } else if (stmt.op === "+=") {
            emitCmd(outCmds, { op: "inc", name: safeVar, by: val });
          } else if (stmt.op === "-=") {
            emitCmd(outCmds, {
              op: "inc",
              name: safeVar,
              by: typeof val === "number" ? -val : { bin: ["-", 0, val] },
            });
          } else {
            const binOp = stmt.op[0];
            emitCmd(outCmds, { op: "set", name: safeVar, value: { bin: [binOp, { var: safeVar }, val] } });
          }
          continue;
        }
        if (stmt.target.kind === "member") {
          const entId = resolveSpriteEntityId(stmt.target.object, paramAliases);
          if (entId) {
            const prop = stmt.target.property;
            const val = lowerExpr(stmt.value, paramAliases);
            if (prop === "x" || prop === "left") {
              if (stmt.op === "=") emitCmd(outCmds, { op: "sprite.setPos", id: entId, x: val });
              else if (stmt.op === "+=") emitCmd(outCmds, { op: "sprite.move", id: entId, dx: val, dy: 0 });
              else if (stmt.op === "-=") emitCmd(outCmds, { op: "sprite.move", id: entId, dx: typeof val === "number" ? -val : { bin: ["-", 0, val] }, dy: 0 });
            } else if (prop === "y" || prop === "top") {
              if (stmt.op === "=") emitCmd(outCmds, { op: "sprite.setPos", id: entId, y: val });
              else if (stmt.op === "+=") emitCmd(outCmds, { op: "sprite.move", id: entId, dx: 0, dy: val });
              else if (stmt.op === "-=") emitCmd(outCmds, { op: "sprite.move", id: entId, dx: 0, dy: typeof val === "number" ? -val : { bin: ["-", 0, val] } });
            } else if (prop === "vx") {
              emitCmd(outCmds, { op: "sprite.setVel", id: entId, vx: scalePxtVelocity(val) });
            } else if (prop === "vy") {
              emitCmd(outCmds, { op: "sprite.setVel", id: entId, vy: scalePxtVelocity(val) });
            }
          }
          continue;
        }
        continue;
      }

      if (stmt.kind === "update") {
        if (stmt.target.kind === "ident") {
          const safeVar = sanitizeArcadeIdent(stmt.target.name, "v_");
          emitCmd(outCmds, { op: "inc", name: safeVar, by: stmt.op === "++" ? 1 : -1 });
        }
        continue;
      }

      if (stmt.kind === "if") {
        const cond = lowerExpr(stmt.cond, paramAliases);
        const thenCmds = [];
        const elseCmds = [];
        lowerStmts(stmt.thenBody, thenCmds, paramAliases, false, blockDepth + 1);
        if (stmt.elseBody.length > 0) {
          lowerStmts(stmt.elseBody, elseCmds, paramAliases, false, blockDepth + 1);
        }
        const cmd = { op: "if", cond, then: thenCmds };
        if (elseCmds.length > 0) cmd.else = elseCmds;
        emitCmd(outCmds, cmd);
        continue;
      }

      if (stmt.kind === "while") {
        const bodyCmds = [];
        lowerStmts(stmt.body, bodyCmds, paramAliases, false, blockDepth + 1);
        emitCmd(outCmds, { op: "while", cond: lowerExpr(stmt.cond, paramAliases), body: bodyCmds });
        continue;
      }

      if (stmt.kind === "for") {
        if (stmt.init) lowerStmts([stmt.init], outCmds, paramAliases, false, blockDepth + 1);
        const bodyCmds = [];
        lowerStmts(stmt.body, bodyCmds, paramAliases, false, blockDepth + 1);
        if (stmt.update) lowerStmts([stmt.update], bodyCmds, paramAliases, false, blockDepth + 1);
        emitCmd(outCmds, { op: "while", cond: lowerExpr(stmt.cond, paramAliases), body: bodyCmds });
        continue;
      }

      if (stmt.kind === "forOf") {
        if (stmt.iterable && stmt.iterable.kind === "array" && Array.isArray(stmt.iterable.elements)) {
          const safeVar = sanitizeArcadeIdent(stmt.name, "v_");
          const boundedElems = stmt.iterable.elements.slice(0, 16);
          for (const elem of boundedElems) {
            emitCmd(outCmds, { op: "set", name: safeVar, value: lowerExpr(elem, paramAliases) });
            lowerStmts(stmt.body, outCmds, paramAliases, false, blockDepth + 1);
          }
        } else {
          // Dynamic/unsupported iterable (e.g. tiles.getTilesByType): validate expr safely, lower as bounded no-op.
          lowerExpr(stmt.iterable, paramAliases);
        }
        continue;
      }

      if (stmt.kind === "exprStmt" && stmt.expr && stmt.expr.kind === "call") {
        const call = stmt.expr;
        const chain = resolveMemberChain(call.callee);

        // Unassigned sprites.createProjectileFromSide / FromSprite / create
        if (chain && chain[0] === "sprites" && (chain[1] === "create" || chain[1] === "createProjectileFromSide" || chain[1] === "createProjectileFromSprite")) {
          const autoName = `proj_${projEntitySeq++}`;
          lowerSpriteCreateCall(autoName, call, outCmds, paramAliases);
          continue;
        }

        // Sprite instance method call: s.setPosition / setVelocity / setStayInScreen / setFlag / say / destroy / setKind
        if (call.callee.kind === "member") {
          const entId = resolveSpriteEntityId(call.callee.object, paramAliases);
          if (entId) {
            const m = call.callee.property;
            if (m === "setPosition") {
              const x = lowerExpr(call.args[0] || { kind: "lit", value: 0 }, paramAliases);
              const y = lowerExpr(call.args[1] || { kind: "lit", value: 0 }, paramAliases);
              emitCmd(outCmds, { op: "sprite.setPos", id: entId, x, y });
            } else if (m === "setVelocity") {
              const vx = scalePxtVelocity(lowerExpr(call.args[0] || { kind: "lit", value: 0 }, paramAliases));
              const vy = scalePxtVelocity(lowerExpr(call.args[1] || { kind: "lit", value: 0 }, paramAliases));
              emitCmd(outCmds, { op: "sprite.setVel", id: entId, vx, vy });
            } else if (m === "setStayInScreen") {
              const flagVal = call.args[0];
              if (!flagVal || flagVal.kind !== "lit" || flagVal.value !== false) {
                clampSprites.add(entId);
              }
            } else if (m === "setFlag") {
              const flagChain = resolveMemberChain(call.args[0]);
              const flagOn = call.args[1];
              if (flagChain && flagChain[flagChain.length - 1] === "StayInScreen" && (!flagOn || flagOn.kind !== "lit" || flagOn.value !== false)) {
                clampSprites.add(entId);
              }
            } else if (m === "say" || m === "sayText") {
              const rawTxt = lowerExpr(call.args[0] || { kind: "lit", value: "" }, paramAliases);
              const text = typeof rawTxt === "string" ? sanitizeArcadeString(rawTxt, 24, "") : rawTxt;
              emitCmd(outCmds, { op: "sprite.say", id: entId, text });
            } else if (m === "destroy") {
              emitCmd(outCmds, { op: "sprite.setPos", id: entId, x: -128, y: -128 });
              emitCmd(outCmds, { op: "sprite.setVel", id: entId, vx: 0, vy: 0 });
            } else if (m === "setKind") {
              const ent = spriteEntities.find((e) => e.id === entId);
              if (ent) ent.kind = resolveSpriteKind(call.args[0]);
            }
            continue;
          }
        }

        if (!chain) continue;
        const full = chain.join(".");

        if (full === "scene.setBackgroundColor") {
          const c = lowerExpr(call.args[0] || { kind: "lit", value: 0 }, paramAliases);
          if (typeof c === "number" && Number.isInteger(c)) {
            const clamped = c & 0x0f;
            if (isTopLevel && !bgColorSet) {
              bgColor = clamped;
              bgColorSet = true;
            } else if (!isTopLevel) {
              hasDynamicBg = true;
            } else {
              bgColor = clamped;
            }
            emitCmd(outCmds, { op: "set", name: "__bg", value: clamped });
            emitCmd(outCmds, { op: "scene.bg", color: clamped });
          } else {
            hasDynamicBg = true;
            emitCmd(outCmds, { op: "set", name: "__bg", value: c });
            emitCmd(outCmds, { op: "scene.bg", color: c });
          }
          continue;
        }

        if (full === "controller.moveSprite") {
          const entId = resolveSpriteEntityId(call.args[0], paramAliases);
          if (entId) {
            const vx = call.args[1] ? lowerExpr(call.args[1], paramAliases) : 100;
            const vy = call.args[2] ? lowerExpr(call.args[2], paramAliases) : 100;
            const stepX = scalePxtVelocity(vx);
            const stepY = scalePxtVelocity(vy);
            if (stepX !== 0) {
              const negX = typeof stepX === "number" ? -stepX : { bin: ["-", 0, stepX] };
              const leftThen = [];
              emitCmd(leftThen, { op: "sprite.move", id: entId, dx: negX, dy: 0 });
              emitCmd(onUpdateMoves, { op: "if", cond: { btn: "left" }, then: leftThen });
              const rightThen = [];
              emitCmd(rightThen, { op: "sprite.move", id: entId, dx: stepX, dy: 0 });
              emitCmd(onUpdateMoves, { op: "if", cond: { btn: "right" }, then: rightThen });
            }
            if (stepY !== 0) {
              const negY = typeof stepY === "number" ? -stepY : { bin: ["-", 0, stepY] };
              const upThen = [];
              emitCmd(upThen, { op: "sprite.move", id: entId, dx: 0, dy: negY });
              emitCmd(onUpdateMoves, { op: "if", cond: { btn: "up" }, then: upThen });
              const downThen = [];
              emitCmd(downThen, { op: "sprite.move", id: entId, dx: 0, dy: stepY });
              emitCmd(onUpdateMoves, { op: "if", cond: { btn: "down" }, then: downThen });
            }
          }
          continue;
        }

        if (chain.length === 3 && chain[0] === "controller" && chain[2] === "onEvent") {
          const btn = PXT_BUTTON_MAP[chain[1].toLowerCase()];
          const evChain = resolveMemberChain(call.args[0]);
          const evKind = evChain ? evChain[evChain.length - 1].toLowerCase() : "pressed";
          const fnArg = call.args[1];
          if (btn && fnArg && fnArg.kind === "fnExpr") {
            const bodyCmds = [];
            lowerStmts(fnArg.body, bodyCmds, paramAliases, false, blockDepth + 1);
            const prevVar = `__prev_btn_${btn}`;
            if (!trackedButtonEvents.has(btn)) {
              trackedButtonEvents.add(btn);
              emitCmd(onStart, { op: "set", name: prevVar, value: false });
            }
            let cond = { btn };
            if (evKind === "pressed") {
              cond = { bin: ["&&", { btn }, { not: { var: prevVar } }] };
            } else if (evKind === "released") {
              cond = { bin: ["&&", { not: { btn } }, { var: prevVar }] };
            }
            emitCmd(onUpdateButtonEvents, { op: "if", cond, then: bodyCmds });
          }
          continue;
        }

        if (full === "game.onUpdate" || full === "forever") {
          const fnArg = call.args[0];
          if (fnArg && fnArg.kind === "fnExpr") {
            lowerStmts(fnArg.body, onUpdateUser, paramAliases, false, blockDepth + 1);
          }
          continue;
        }

        if (full === "game.onUpdateInterval") {
          const msVal = lowerExpr(call.args[0] || { kind: "lit", value: 500 }, paramAliases);
          const fnArg = call.args[1];
          if (fnArg && fnArg.kind === "fnExpr") {
            const frames = typeof msVal === "number" && msVal > 0 ? Math.max(1, Math.round(msVal / (1000 / 30))) : 15;
            const ivVar = `__iv_${intervalSeq++}`;
            emitCmd(onStart, { op: "set", name: ivVar, value: 0 });
            const bodyCmds = [];
            emitCmd(bodyCmds, { op: "set", name: ivVar, value: 0 });
            lowerStmts(fnArg.body, bodyCmds, paramAliases, false, blockDepth + 1);
            emitCmd(onUpdateUser, { op: "inc", name: ivVar, by: 1 });
            emitCmd(onUpdateUser, { op: "if", cond: { bin: [">=", { var: ivVar }, frames] }, then: bodyCmds });
          }
          continue;
        }

        if (full === "sprites.onOverlap") {
          const kindA = resolveSpriteKind(call.args[0]);
          const kindB = resolveSpriteKind(call.args[1]);
          const fnArg = call.args[2];
          if (fnArg && fnArg.kind === "fnExpr") {
            deferredOverlaps.push({
              kindA,
              kindB,
              paramA: fnArg.params[0] || null,
              paramB: fnArg.params[1] || null,
              body: fnArg.body,
            });
          }
          continue;
        }

        if (full === "info.setScore") {
          emitCmd(outCmds, { op: "info.setScore", value: lowerExpr(call.args[0] || { kind: "lit", value: 0 }, paramAliases) });
          continue;
        }
        if (full === "info.changeScoreBy") {
          emitCmd(outCmds, { op: "info.changeScore", by: lowerExpr(call.args[0] || { kind: "lit", value: 1 }, paramAliases) });
          continue;
        }
        if (full === "info.setLife") {
          usesLife = true;
          lifeInitialized = true;
          emitCmd(outCmds, { op: "set", name: "__life", value: lowerExpr(call.args[0] || { kind: "lit", value: 3 }, paramAliases) });
          continue;
        }
        if (full === "info.changeLifeBy") {
          usesLife = true;
          emitCmd(outCmds, { op: "inc", name: "__life", by: lowerExpr(call.args[0] || { kind: "lit", value: -1 }, paramAliases) });
          continue;
        }
        if (full === "info.onLifeZero") {
          usesLife = true;
          const fnArg = call.args[0];
          if (fnArg && fnArg.kind === "fnExpr") {
            deferredLifeZero.push(fnArg.body);
          }
          continue;
        }

        if (full === "music.playTone") {
          const freq = lowerExpr(call.args[0] || { kind: "lit", value: 440 }, paramAliases);
          const durationMs = lowerExpr(call.args[1] || { kind: "lit", value: 120 }, paramAliases);
          emitCmd(outCmds, { op: "music.playTone", freq, durationMs });
          continue;
        }
        if (chain[0] === "music") {
          if (chain.length === 3 && chain[2] === "play") {
            const preset = PXT_MUSIC_PRESETS[chain[1].toLowerCase()] || { freq: 440, durationMs: 80 };
            emitCmd(outCmds, { op: "music.playTone", freq: preset.freq, durationMs: preset.durationMs });
          } else if (chain.length === 2 && (chain[1] === "play" || chain[1] === "playMelody" || chain[1] === "playSoundEffect")) {
            emitCmd(outCmds, { op: "music.playTone", freq: 440, durationMs: 80 });
          }
          continue;
        }

        if (chain.length === 1 && declaredFuncs.has(chain[0])) {
          emitCmd(outCmds, { op: "call", name: declaredFuncs.get(chain[0]) });
          continue;
        }
      }
    }
  }

  lowerStmts(astStmts, onStart, null, true);

  if (usesLife && !lifeInitialized) {
    emitCmdFront(onStart, { op: "set", name: "__life", value: 3 });
  }
  if (deferredLifeZero.length > 0) {
    emitCmdFront(onStart, { op: "set", name: "__life_zero", value: false });
  }
  if (hasDynamicBg) {
    emitCmdFront(onStart, { op: "set", name: "__bg", value: bgColor });
  }

  // Assemble onUpdate in deterministic phase order:
  // 1. Per-frame background clear
  // 2. Controller movement + button events (+ previous-state tracking)
  // 3. Screen-stay clamps
  // 4. User game.onUpdate / forever / game.onUpdateInterval blocks
  // 5. Overlap handlers expanded over concrete (kindA, kindB) pairs
  // 6. Life-zero check
  const onUpdate = [];
  emitCmd(onUpdate, { op: "scene.bg", color: hasDynamicBg ? { var: "__bg" } : bgColor });
  for (const c of onUpdateMoves) onUpdate.push(c);
  for (const c of onUpdateButtonEvents) onUpdate.push(c);
  for (const btn of trackedButtonEvents) {
    emitCmd(onUpdate, { op: "set", name: `__prev_btn_${btn}`, value: { btn } });
  }
  for (const entId of clampSprites) {
    emitCmd(onUpdate, { op: "sprite.clamp", id: entId });
  }
  for (const c of onUpdateUser) onUpdate.push(c);

  let overlapPairChecks = 0;
  for (const ov of deferredOverlaps) {
    if (!ov.body || ov.body.length === 0) continue;
    const listA = spriteEntities.filter((e) => e.kind === ov.kindA);
    const listB = spriteEntities.filter((e) => e.kind === ov.kindB);
    for (const entA of listA) {
      for (const entB of listB) {
        if (entA.id === entB.id) continue;
        overlapPairChecks += 1;
        if (overlapPairChecks > ARCADE_MAX_COMPILED_CMDS) {
          throw new Error(
            `${programFile.path}: MakeCode Arcade compiled program exceeds maximum command budget (${ARCADE_MAX_COMPILED_CMDS})`,
          );
        }
        const aliases = new Map();
        if (ov.paramA) aliases.set(ov.paramA, entA.id);
        if (ov.paramB) aliases.set(ov.paramB, entB.id);
        const bodyCmds = [];
        lowerStmts(ov.body, bodyCmds, aliases, false);
        if (bodyCmds.length > 0) {
          emitCmd(onUpdate, {
            op: "if",
            cond: { overlaps: [entA.id, entB.id] },
            then: bodyCmds,
          });
        }
      }
    }
  }

  if (deferredLifeZero.length > 0) {
    const lzBody = [];
    emitCmd(lzBody, { op: "set", name: "__life_zero", value: true });
    for (const bodyAst of deferredLifeZero) {
      lowerStmts(bodyAst, lzBody, null, false);
    }
    emitCmd(onUpdate, {
      op: "if",
      cond: { bin: ["&&", { bin: ["<=", { var: "__life" }, 0] }, { not: { var: "__life_zero" } }] },
      then: lzBody,
    });
  }

  const rawTitle =
    (pxtMeta && typeof pxtMeta.name === "string" && pxtMeta.name.trim() && pxtMeta.name.trim().toLowerCase() !== "untitled"
      ? pxtMeta.name
      : null) ||
    (pxtMeta && typeof pxtMeta.description === "string" && pxtMeta.description.trim() ? pxtMeta.description : null) ||
    options?.title ||
    titleFromComment ||
    "Arcade Game";

  const bundle = {
    schema: "id.arcade-bundle/v1",
    title: sanitizeArcadeString(rawTitle, 64, "Arcade Game"),
    bgColor: bgColor & 0x0f,
    sprites,
    onStart,
    onUpdate,
    ...(Object.keys(functions).length > 0 ? { functions } : {}),
  };

  const jsonText = JSON.stringify(bundle);
  const scan = preflightArcadeJsonScan(jsonText, ARCADE_MAX_DEPTH);
  if (!scan.ok) {
    throw new Error(`${programFile.path}: compiled bundle exceeds offline sandbox bounds (${scan.code}): ${scan.reason}`);
  }
  const exprCheck = validateArcadeBundleExprDepth(bundle);
  if (!exprCheck.ok) {
    throw new Error(`${programFile.path}: compiled bundle exceeds bounds (${exprCheck.code}): ${exprCheck.reason}`);
  }
  return utf8Encode.encode(jsonText);
}

function findCompanionPxtJson(files, tsPath) {
  const dir = tsPath.includes("/") ? tsPath.slice(0, tsPath.lastIndexOf("/") + 1) : "";
  const sameDir = files.find((f) => f.path.toLowerCase() === `${dir}pxt.json`.toLowerCase());
  if (sameDir) return sameDir;
  return files.find((f) => f.path.toLowerCase() === "pxt.json" || f.path.toLowerCase().endsWith("/pxt.json")) || null;
}

function findCompanionMainTs(files, refPath) {
  const dir = refPath.includes("/") ? refPath.slice(0, refPath.lastIndexOf("/") + 1) : "";
  const isMain = (p) => {
    const lower = p.toLowerCase();
    return lower === "main.ts" || lower.endsWith("/main.ts");
  };
  const isProgramTs = (p) => {
    const lower = p.toLowerCase();
    return lower.endsWith(".ts") && !lower.endsWith(".g.ts") && !lower.endsWith(".d.ts");
  };
  return (
    files.find((f) => f.path.toLowerCase() === `${dir}main.ts`.toLowerCase()) ||
    files.find((f) => isMain(f.path)) ||
    files.find((f) => f.path.toLowerCase().startsWith(dir.toLowerCase()) && isProgramTs(f.path)) ||
    files.find((f) => isProgramTs(f.path)) ||
    null
  );
}

function packArcadeBundleJson(parsed, options, rawText = null) {
  if (typeof rawText === "string") {
    const scan = preflightArcadeJsonScan(rawText, ARCADE_MAX_DEPTH);
    if (!scan.ok) {
      throw new Error(`MakeCode Arcade bundle rejected (${scan.code}): ${scan.reason}`);
    }
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("MakeCode Arcade source must be a JSON object");
  }
  for (const key of Object.getOwnPropertyNames(parsed)) {
    if (PXT_DANGEROUS_KEYS.has(key)) {
      throw new Error(`MakeCode Arcade bundle contains forbidden key '${key}'`);
    }
    if (ARCADE_FORBIDDEN_TOP_KEYS.has(key.toLowerCase())) {
      throw new Error(`MakeCode Arcade bundle contains forbidden offline field '${key}'`);
    }
  }
  const bundle = {
    schema: parsed.schema || "id.arcade-bundle/v1",
    title: parsed.title || options?.title || "Arcade Game",
    ...(Number.isInteger(parsed.bgColor) ? { bgColor: parsed.bgColor & 0x0f } : {}),
    sprites: parsed.sprites ?? {},
    onStart: parsed.onStart ?? [],
    onUpdate: parsed.onUpdate ?? [],
    ...(parsed.functions !== undefined ? { functions: parsed.functions } : {}),
  };
  return utf8Encode.encode(JSON.stringify(bundle));
}

function compileMakeCodeArcade(files, entry, options) {
  const lowerPath = entry.path.toLowerCase();
  if (lowerPath.endsWith(".mkcd")) {
    const text = decodeUtf8Text(entry.bytes, entry.path);
    const scan = preflightArcadeJsonScan(text, ARCADE_MAX_DEPTH);
    if (!scan.ok) {
      throw new Error(`MakeCode Arcade bundle rejected (${scan.code}): ${scan.reason}`);
    }
    const parsed = JSON.parse(text);
    return packArcadeBundleJson(parsed, options, text);
  }
  if (lowerPath.endsWith(".json")) {
    const text = decodeUtf8Text(entry.bytes, entry.path);
    const parsed = JSON.parse(text);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      throw new Error("MakeCode Arcade source must be a JSON object");
    }
    if (
      parsed.schema === "id.arcade-bundle/v1" ||
      (Array.isArray(parsed.onStart) && Array.isArray(parsed.onUpdate))
    ) {
      return packArcadeBundleJson(parsed, options, text);
    }
    const baseName = lowerPath.includes("/") ? lowerPath.slice(lowerPath.lastIndexOf("/") + 1) : lowerPath;
    if (
      baseName === "pxt.json" ||
      Array.isArray(parsed.files) ||
      Array.isArray(parsed.supportedTargets) ||
      typeof parsed.preferredEditor === "string"
    ) {
      const programFile = findCompanionMainTs(files, entry.path);
      if (!programFile) {
        throw new Error("MakeCode Arcade pxt.json requires a companion main.ts source file");
      }
      return compileMakeCodePxtTs(files, programFile, parsed, options);
    }
    throw new Error("MakeCode Arcade JSON source must be an id.arcade-bundle/v1 bundle or pxt.json manifest");
  }
  if (lowerPath.endsWith(".ts")) {
    let programFile = entry;
    if (lowerPath.endsWith(".g.ts") || lowerPath.endsWith(".d.ts")) {
      const mainTs = findCompanionMainTs(files, entry.path);
      if (!mainTs) {
        throw new Error("MakeCode Arcade pxt.json requires a companion main.ts source file");
      }
      programFile = mainTs;
    } else if (!options?._explicitEntry) {
      const pxtCandidate = findCompanionPxtJson(files, entry.path);
      if (pxtCandidate) {
        const mainTs = findCompanionMainTs(files, pxtCandidate.path);
        if (mainTs) programFile = mainTs;
      }
    }
    let pxtMeta = null;
    const pxtFile = findCompanionPxtJson(files, programFile.path);
    if (pxtFile) {
      const pxtText = decodeUtf8Text(pxtFile.bytes, pxtFile.path);
      const parsedMeta = JSON.parse(pxtText);
      if (!parsedMeta || typeof parsedMeta !== "object" || Array.isArray(parsedMeta)) {
        throw new Error(`MakeCode Arcade ${pxtFile.path} must be a JSON object`);
      }
      pxtMeta = parsedMeta;
    }
    return compileMakeCodePxtTs(files, programFile, pxtMeta, options);
  }
  throw new Error(`Unsupported MakeCode Arcade source file '${entry.path}'`);
}

// ============================================================================
// 13. Z-Machine (.z3 / .z5 / .z8) Story Compiler
// ============================================================================
const Z_A0 = "abcdefghijklmnopqrstuvwxyz";
const Z_A2 = " \n0123456789.,!?_#'\"/\\-:()";

function encodeZChars(str) {
  const z = [];
  for (const ch of str) {
    if (ch === " ") {
      z.push(0);
    } else if (ch === "\n") {
      z.push(5, 7);
    } else if (ch >= "a" && ch <= "z") {
      z.push(Z_A0.indexOf(ch) + 6);
    } else if (ch >= "A" && ch <= "Z") {
      z.push(4, Z_A0.indexOf(ch.toLowerCase()) + 6);
    } else {
      const a2 = Z_A2.indexOf(ch);
      if (a2 >= 2) z.push(5, a2 + 6);
      else {
        const c = ch.charCodeAt(0) & 0x3ff;
        z.push(5, 6, (c >> 5) & 0x1f, c & 0x1f);
      }
    }
  }
  while (z.length % 3 !== 0) z.push(5);
  if (z.length === 0) z.push(5, 5, 5);
  const bytes = [];
  for (let i = 0; i < z.length; i += 3) {
    const end = i + 3 >= z.length ? 0x8000 : 0;
    const word = end | ((z[i] & 0x1f) << 10) | ((z[i + 1] & 0x1f) << 5) | (z[i + 2] & 0x1f);
    bytes.push((word >> 8) & 0xff, word & 0xff);
  }
  return bytes;
}

function compileZmachine(_files, entry, options) {
  const text = decodeUtf8Text(entry.bytes, entry.path).trim();
  let version = options?.version ?? 3;
  const statements = [];

  if (text.startsWith("{")) {
    const spec = JSON.parse(text);
    version = spec.version ?? version;
    const lines = Array.isArray(spec.lines)
      ? spec.lines
      : [spec.title || "Story", spec.text || "Hello from Z-machine."];
    for (const line of lines) {
      statements.push({ op: "PRINT", arg: String(line) });
      statements.push({ op: "NEWLINE" });
    }
    statements.push({ op: "QUIT" });
  } else {
    for (const rawLine of text.split(/\r?\n/)) {
      const line = rawLine.replace(/;.*$/, "").trim();
      if (!line) continue;
      if (line.endsWith(":")) {
        statements.push({ op: "LABEL", name: line.slice(0, -1).trim() });
      } else if (/^PRINTLN\s+"(.*)"$/i.test(line)) {
        const m = /^PRINTLN\s+"(.*)"$/i.exec(line);
        statements.push({ op: "PRINT", arg: m[1].replace(/\\n/g, "\n") });
        statements.push({ op: "NEWLINE" });
      } else if (/^PRINT\s+"(.*)"$/i.test(line)) {
        const m = /^PRINT\s+"(.*)"$/i.exec(line);
        statements.push({ op: "PRINT", arg: m[1].replace(/\\n/g, "\n") });
      } else if (/^NEWLINE$/i.test(line)) {
        statements.push({ op: "NEWLINE" });
      } else if (/^QUIT$/i.test(line)) {
        statements.push({ op: "QUIT" });
      } else if (/^JUMP\s+([a-zA-Z_][a-zA-Z0-9_]*)$/i.test(line)) {
        const m = /^JUMP\s+([a-zA-Z_][a-zA-Z0-9_]*)$/i.exec(line);
        statements.push({ op: "JUMP", target: m[1] });
      } else {
        throw new Error(`Unknown Z-machine statement '${line}'`);
      }
    }
  }

  if (version !== 3 && version !== 5 && version !== 8) {
    throw new Error(`Unsupported Z-machine version: ${version}`);
  }

  const mem = new Array(64).fill(0);
  // Globals table (480 bytes) in dynamic memory
  const globalsAddr = mem.length;
  for (let i = 0; i < 480; i += 1) mem.push(0);
  const staticMemBase = mem.length;
  const highMemBase = mem.length;
  const initialPc = mem.length;

  const labels = new Map();
  const fixups = [];
  for (const st of statements) {
    if (st.op === "LABEL") {
      labels.set(st.name, mem.length);
    } else if (st.op === "PRINT") {
      mem.push(0xb2);
      for (const b of encodeZChars(st.arg)) mem.push(b);
    } else if (st.op === "NEWLINE") {
      mem.push(0xbb);
    } else if (st.op === "QUIT") {
      mem.push(0xba);
    } else if (st.op === "JUMP") {
      mem.push(0x8c);
      fixups.push({ pos: mem.length, target: st.target });
      mem.push(0, 0);
    }
  }
  if (!statements.some((s) => s.op === "QUIT")) mem.push(0xba);

  for (const f of fixups) {
    const addr = labels.get(f.target);
    if (addr === undefined) throw new Error(`Unknown Z-machine label '${f.target}'`);
    const offset = (addr - (f.pos + 2) + 2) & 0xffff;
    mem[f.pos] = (offset >> 8) & 0xff;
    mem[f.pos + 1] = offset & 0xff;
  }

  const mult = version === 3 ? 2 : version === 5 ? 4 : 8;
  while (mem.length % mult !== 0) mem.push(0);

  const out = new Uint8Array(mem);
  const dv = new DataView(out.buffer);
  out[0x00] = version;
  dv.setUint16(0x04, highMemBase, false);
  dv.setUint16(0x06, initialPc, false);
  dv.setUint16(0x08, 0, false); // dictAddr
  dv.setUint16(0x0a, 0, false); // objTableAddr
  dv.setUint16(0x0c, globalsAddr, false);
  dv.setUint16(0x0e, staticMemBase, false);
  dv.setUint16(0x1a, out.length / mult, false);
  let sum = 0;
  for (let i = 0x40; i < out.length; i += 1) sum = (sum + out[i]) & 0xffff;
  dv.setUint16(0x1c, sum, false);
  return out;
}

// ============================================================================
// 14. Glulx (.ulx / .gblorb) Story Compiler
// ============================================================================
function wrapGlulxInBlorb(ulxBytes) {
  // IFF FORM / IFRS with RIdx + GLUL chunk
  const ridxBody = new Uint8Array(16);
  const ridxDv = new DataView(ridxBody.buffer);
  ridxDv.setUint32(0, 1, false); // 1 resource
  // "Exec"
  ridxBody[4] = 0x45; ridxBody[5] = 0x78; ridxBody[6] = 0x65; ridxBody[7] = 0x63;
  ridxDv.setUint32(8, 0, false); // resource number 0
  // Offset of GLUL chunk inside FORM: 12 ("FORM" + size + "IFRS") + 8 ("RIdx" + size) + 16 = 36
  ridxDv.setUint32(12, 36, false);

  const glulPad = ulxBytes.length % 2 === 1 ? 1 : 0;
  const formPayloadLen = 4 + 8 + ridxBody.length + 8 + ulxBytes.length + glulPad;
  const out = new Uint8Array(8 + formPayloadLen);
  const dv = new DataView(out.buffer);
  out.set(utf8Encode.encode("FORM"), 0);
  dv.setUint32(4, formPayloadLen, false);
  out.set(utf8Encode.encode("IFRS"), 8);
  out.set(utf8Encode.encode("RIdx"), 12);
  dv.setUint32(16, ridxBody.length, false);
  out.set(ridxBody, 20);
  out.set(utf8Encode.encode("GLUL"), 36);
  dv.setUint32(40, ulxBytes.length, false);
  out.set(ulxBytes, 44);
  return out;
}

function compileGlulx(_files, entry, options) {
  const text = decodeUtf8Text(entry.bytes, entry.path).trim();
  const strings = [];
  const ops = [];

  let wantBlorb = options?.format === "gblorb" || entry.path.toLowerCase().endsWith(".gblorb");

  if (text.startsWith("{")) {
    const spec = JSON.parse(text);
    if (spec.format === "gblorb") wantBlorb = true;
    const lines = Array.isArray(spec.lines)
      ? spec.lines
      : [spec.title || "Glulx Story", spec.text || "Hello from Glulx."];
    for (const line of lines) {
      const id = `s_${strings.length}`;
      strings.push({ id, value: String(line) + "\n" });
      ops.push({ op: "PRINT", id });
    }
    ops.push({ op: "QUIT" });
  } else {
    for (const rawLine of text.split(/\r?\n/)) {
      const line = rawLine.replace(/;.*$/, "").trim();
      if (!line) continue;
      if (line.endsWith(":")) {
        ops.push({ op: "LABEL", name: line.slice(0, -1).trim() });
      } else if (/^PRINTLN\s+"(.*)"$/i.test(line)) {
        const m = /^PRINTLN\s+"(.*)"$/i.exec(line);
        const id = `s_${strings.length}`;
        strings.push({ id, value: m[1].replace(/\\n/g, "\n") + "\n" });
        ops.push({ op: "PRINT", id });
      } else if (/^PRINT\s+"(.*)"$/i.test(line)) {
        const m = /^PRINT\s+"(.*)"$/i.exec(line);
        const id = `s_${strings.length}`;
        strings.push({ id, value: m[1].replace(/\\n/g, "\n") });
        ops.push({ op: "PRINT", id });
      } else if (/^QUIT$/i.test(line)) {
        ops.push({ op: "QUIT" });
      } else if (/^JUMP\s+([a-zA-Z_][a-zA-Z0-9_]*)$/i.test(line)) {
        const m = /^JUMP\s+([a-zA-Z_][a-zA-Z0-9_]*)$/i.exec(line);
        ops.push({ op: "JUMP", target: m[1] });
      } else {
        throw new Error(`Unknown Glulx statement '${line}'`);
      }
    }
  }

  const bytes = new Array(256).fill(0);
  const labels = new Map();
  const fixups = [];
  const u8 = (v) => bytes.push(v & 0xff);
  const u32 = (v) => bytes.push((v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff);
  const startFunc = bytes.length;

  // Stack-local function header (0xC1) with 0 locals: [0xC1, 0x00, 0x00]
  u8(0xc1);
  u8(0x00);
  u8(0x00);

  // Set I/O system to Glk (0x131 setiosys 2, 0)
  u8(0x81); u8(0x31); // opcode 0x131
  u8(0x11); // mode 1 (imm8), mode 1 (imm8)
  u8(2); u8(0);

  for (const ins of ops) {
    if (ins.op === "LABEL") {
      labels.set(ins.name, bytes.length);
    } else if (ins.op === "PRINT") {
      // streamstr (0x72), mode 3 (imm32)
      u8(0x72);
      u8(0x03);
      fixups.push({ kind: "abs32", pos: bytes.length, name: ins.id });
      u32(0);
    } else if (ins.op === "JUMP") {
      u8(0x20);
      u8(0x03);
      fixups.push({ kind: "branch32", pos: bytes.length, name: ins.target });
      u32(0);
    } else if (ins.op === "QUIT") {
      u8(0x81); u8(0x20); // quit 0x120
    }
  }
  if (!ops.some((i) => i.op === "QUIT")) {
    u8(0x81); u8(0x20);
  }

  // Emit E0 C-strings
  for (const s of strings) {
    labels.set(s.id, bytes.length);
    u8(0xe0);
    for (let i = 0; i < s.value.length; i += 1) u8(s.value.charCodeAt(i) & 0xff);
    u8(0);
  }

  while (bytes.length % 256 !== 0) u8(0);
  const ramStart = bytes.length;
  // Minimal 256-byte RAM page
  for (let i = 0; i < 256; i += 1) u8(0);
  const extStart = bytes.length;
  const endMem = extStart;
  const stackSize = 4096;

  for (const f of fixups) {
    const target = labels.get(f.name);
    if (target === undefined) throw new Error(`Unknown Glulx label '${f.name}'`);
    const val = f.kind === "abs32" ? target >>> 0 : (target - (f.pos + 4) + 2) >>> 0;
    bytes[f.pos] = (val >>> 24) & 0xff;
    bytes[f.pos + 1] = (val >>> 16) & 0xff;
    bytes[f.pos + 2] = (val >>> 8) & 0xff;
    bytes[f.pos + 3] = val & 0xff;
  }

  const ulx = new Uint8Array(bytes);
  const dv = new DataView(ulx.buffer);
  ulx[0] = 0x47; ulx[1] = 0x6c; ulx[2] = 0x75; ulx[3] = 0x6c; // "Glul"
  dv.setUint32(4, 0x00030103, false); // v3.1.3
  dv.setUint32(8, ramStart, false);
  dv.setUint32(12, extStart, false);
  dv.setUint32(16, endMem, false);
  dv.setUint32(20, stackSize, false);
  dv.setUint32(24, startFunc, false);
  dv.setUint32(28, 0, false); // decoding table
  // Compute 32-bit big-endian sum checksum at offset 32
  dv.setUint32(32, 0, false);
  let sum = 0;
  for (let i = 0; i < ulx.length; i += 4) {
    sum = (sum + dv.getUint32(i, false)) >>> 0;
  }
  dv.setUint32(32, sum, false);

  return wantBlorb ? wrapGlulxInBlorb(ulx) : ulx;
}

// ============================================================================
// 15. NES (.nes) 6502 2-Pass Assembler + iNES 1.0 Packer
// ============================================================================
const NES_IMPLIED = Object.freeze({
  BRK: 0x00, PHP: 0x08, CLC: 0x18, PLP: 0x28, SEC: 0x38, RTI: 0x40, PHA: 0x48,
  CLI: 0x58, RTS: 0x60, PLA: 0x68, SEI: 0x78, DEY: 0x88, TXA: 0x8a, TYA: 0x98,
  TXS: 0x9a, TAY: 0xa8, TAX: 0xaa, CLV: 0xb8, TSX: 0xba, INY: 0xc8, DEX: 0xca,
  CLD: 0xd8, INX: 0xe8, NOP: 0xea, SED: 0xf8,
});

const NES_BRANCH = Object.freeze({
  BPL: 0x10, BMI: 0x30, BVC: 0x50, BVS: 0x70, BCC: 0x90, BCS: 0xb0, BNE: 0xd0, BEQ: 0xf0,
});

const NES_OPS = Object.freeze({
  LDA: { imm: 0xa9, zp: 0xa5, zpx: 0xb5, abs: 0xad, abx: 0xbd, aby: 0xb9 },
  LDX: { imm: 0xa2, zp: 0xa6, zpy: 0xb6, abs: 0xae, aby: 0xbe },
  LDY: { imm: 0xa0, zp: 0xa4, zpx: 0xb4, abs: 0xac, abx: 0xbc },
  STA: { zp: 0x85, zpx: 0x95, abs: 0x8d, abx: 0x9d, aby: 0x99 },
  STX: { zp: 0x86, zpy: 0x96, abs: 0x8e },
  STY: { zp: 0x84, zpx: 0x94, abs: 0x8c },
  ADC: { imm: 0x69, zp: 0x65, zpx: 0x75, abs: 0x6d, abx: 0x7d, aby: 0x79 },
  SBC: { imm: 0xe9, zp: 0xe5, zpx: 0xf5, abs: 0xed, abx: 0xfd, aby: 0xf9 },
  CMP: { imm: 0xc9, zp: 0xc5, zpx: 0xd5, abs: 0xcd, abx: 0xdd, aby: 0xd9 },
  CPX: { imm: 0xe0, zp: 0xe4, abs: 0xec },
  CPY: { imm: 0xc0, zp: 0xc4, abs: 0xcc },
  AND: { imm: 0x29, zp: 0x25, zpx: 0x35, abs: 0x2d, abx: 0x3d, aby: 0x39 },
  ORA: { imm: 0x09, zp: 0x05, zpx: 0x15, abs: 0x0d, abx: 0x1d, aby: 0x19 },
  EOR: { imm: 0x49, zp: 0x45, zpx: 0x55, abs: 0x4d, abx: 0x5d, aby: 0x59 },
  BIT: { zp: 0x24, abs: 0x2c },
  INC: { zp: 0xe6, zpx: 0xf6, abs: 0xee, abx: 0xfe },
  DEC: { zp: 0xc6, zpx: 0xd6, abs: 0xce, abx: 0xde },
  ASL: { acc: 0x0a, zp: 0x06, zpx: 0x16, abs: 0x0e, abx: 0x1e },
  LSR: { acc: 0x4a, zp: 0x46, zpx: 0x56, abs: 0x4e, abx: 0x5e },
  ROL: { acc: 0x2a, zp: 0x26, zpx: 0x36, abs: 0x2e, abx: 0x3e },
  ROR: { acc: 0x6a, zp: 0x66, zpx: 0x76, abs: 0x6e, abx: 0x7e },
  JMP: { abs: 0x4c },
  JSR: { abs: 0x20 },
});

function compileNes(_files, entry) {
  const source = decodeUtf8Text(entry.bytes, entry.path);
  const rawLines = source.split(/\r?\n/);
  const baseAddr = 0xc000;
  const prg = new Uint8Array(16384);
  const chr = new Uint8Array(8192);
  const labels = new Map();
  const parsed = [];
  let pc = baseAddr;

  const parseOperandMode = (op, rawArg) => {
    const arg = (rawArg || "").trim();
    if (!arg || arg.toUpperCase() === "A") return { mode: "acc", expr: null };
    if (arg.startsWith("#")) return { mode: "imm", expr: arg.slice(1).trim() };
    const idxX = /^(.+),\s*X$/i.exec(arg);
    if (idxX) {
      const expr = idxX[1].trim();
      const lit = parseNumericLiteral(expr);
      return { mode: lit !== null && lit >= 0 && lit <= 0xff && NES_OPS[op]?.zpx !== undefined ? "zpx" : "abx", expr };
    }
    const idxY = /^(.+),\s*Y$/i.exec(arg);
    if (idxY) {
      const expr = idxY[1].trim();
      const lit = parseNumericLiteral(expr);
      return { mode: lit !== null && lit >= 0 && lit <= 0xff && NES_OPS[op]?.zpy !== undefined ? "zpy" : "aby", expr };
    }
    const lit = parseNumericLiteral(arg);
    if (lit !== null && lit >= 0 && lit <= 0xff && NES_OPS[op]?.zp !== undefined) {
      return { mode: "zp", expr: arg };
    }
    return { mode: "abs", expr: arg };
  };

  for (const rawLine of rawLines) {
    const line = rawLine.replace(/;.*$/, "").trim();
    if (!line) continue;
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate 6502 label '${name}'`);
      labels.set(name, pc);
      continue;
    }
    const m = /^(\.?[A-Za-z_][A-Za-z0-9_]*)(?:\s+(.*))?$/.exec(line);
    if (!m) throw new Error(`Invalid 6502 line '${line}'`);
    const op = m[1].toUpperCase();
    const rest = (m[2] || "").trim();

    if (op === ".ORG" || op === "ORG") {
      const addr = parseNumericLiteral(rest);
      if (addr === null || addr < baseAddr || addr > 0xffff) throw new Error(`Invalid 6502 .org '${rest}'`);
      pc = addr;
    } else if (op === ".BYTE" || op === ".DB" || op === "DB") {
      const args = rest.split(",").map((s) => s.trim()).filter(Boolean);
      parsed.push({ kind: "db", pc, args, line });
      pc += args.length;
    } else if (op === ".WORD" || op === ".DW" || op === "DW") {
      const args = rest.split(",").map((s) => s.trim()).filter(Boolean);
      parsed.push({ kind: "dw", pc, args, line });
      pc += args.length * 2;
    } else if (NES_IMPLIED[op] !== undefined) {
      parsed.push({ kind: "imp", pc, opcode: NES_IMPLIED[op], line });
      pc += 1;
    } else if (NES_BRANCH[op] !== undefined) {
      parsed.push({ kind: "branch", pc, opcode: NES_BRANCH[op], expr: rest, line });
      pc += 2;
    } else if (NES_OPS[op] !== undefined) {
      const { mode, expr } = parseOperandMode(op, rest);
      const opcode = NES_OPS[op][mode];
      if (opcode === undefined) throw new Error(`Unsupported addressing mode '${mode}' for ${op} in '${line}'`);
      const size = mode === "acc" ? 1 : (mode === "imm" || mode === "zp" || mode === "zpx" || mode === "zpy") ? 2 : 3;
      parsed.push({ kind: "op", pc, opcode, mode, expr, size, line });
      pc += size;
    } else {
      throw new Error(`Unknown 6502 mnemonic '${op}' in '${line}'`);
    }
  }

  if (parsed.length === 0) throw new Error("6502 source contains no instructions");

  const resolve = (expr, line) => {
    const lit = parseNumericLiteral(expr);
    if (lit !== null) return lit;
    if (labels.has(expr)) return labels.get(expr);
    throw new Error(`Unknown 6502 symbol '${expr}' in '${line}'`);
  };

  const writeByte = (addr, val) => {
    if (addr < baseAddr || addr > 0xffff) throw new Error(`6502 address $${addr.toString(16)} out of PRG range`);
    prg[addr - baseAddr] = val & 0xff;
  };

  for (const ins of parsed) {
    if (ins.kind === "db") {
      ins.args.forEach((a, i) => writeByte(ins.pc + i, resolve(a, ins.line)));
    } else if (ins.kind === "dw") {
      ins.args.forEach((a, i) => {
        const v = resolve(a, ins.line);
        writeByte(ins.pc + i * 2, v & 0xff);
        writeByte(ins.pc + i * 2 + 1, (v >> 8) & 0xff);
      });
    } else if (ins.kind === "imp") {
      writeByte(ins.pc, ins.opcode);
    } else if (ins.kind === "branch") {
      const target = resolve(ins.expr, ins.line);
      const rel = target - (ins.pc + 2);
      if (rel < -128 || rel > 127) throw new Error(`6502 branch out of range in '${ins.line}'`);
      writeByte(ins.pc, ins.opcode);
      writeByte(ins.pc + 1, rel & 0xff);
    } else if (ins.kind === "op") {
      writeByte(ins.pc, ins.opcode);
      if (ins.size === 2) {
        writeByte(ins.pc + 1, resolve(ins.expr, ins.line) & 0xff);
      } else if (ins.size === 3) {
        const v = resolve(ins.expr, ins.line);
        writeByte(ins.pc + 1, v & 0xff);
        writeByte(ins.pc + 2, (v >> 8) & 0xff);
      }
    }
  }

  // Interrupt vectors at $FFFA (NMI), $FFFC (RESET), $FFFE (IRQ)
  const nmiAddr = labels.get("nmi") ?? labels.get("NMI") ?? baseAddr;
  const resetAddr = labels.get("reset") ?? labels.get("RESET") ?? labels.get("start") ?? baseAddr;
  const irqAddr = labels.get("irq") ?? labels.get("IRQ") ?? baseAddr;
  writeByte(0xfffa, nmiAddr & 0xff); writeByte(0xfffb, (nmiAddr >> 8) & 0xff);
  writeByte(0xfffc, resetAddr & 0xff); writeByte(0xfffd, (resetAddr >> 8) & 0xff);
  writeByte(0xfffe, irqAddr & 0xff); writeByte(0xffff, (irqAddr >> 8) & 0xff);

  const header = new Uint8Array(16);
  header[0] = 0x4e; header[1] = 0x45; header[2] = 0x53; header[3] = 0x1a; // "NES\x1a"
  header[4] = 1; // 1 x 16 KiB PRG-ROM
  header[5] = 1; // 1 x 8 KiB CHR-ROM
  header[6] = 0; // Mapper 0, horizontal mirroring
  header[7] = 0;
  return concatBytes([header, prg, chr]);
}

// ============================================================================
// 16–17. Game Boy / Game Boy Color (.gb / .gbc) SM83 2-Pass Assembler
// ============================================================================
const SM83_IMPLIED = Object.freeze({
  NOP: 0x00, HALT: 0x76, DI: 0xf3, EI: 0xfb, RET: 0xc9, RETI: 0xd9,
  SCF: 0x37, CCF: 0x3f, CPL: 0x2f, DAA: 0x27,
});
const SM83_R8 = Object.freeze({ B: 0, C: 1, D: 2, E: 3, H: 4, L: 5, "(HL)": 6, A: 7 });
const SM83_R16_LD = Object.freeze({ BC: 0x01, DE: 0x11, HL: 0x21, SP: 0x31 });
const SM83_R16_PUSH = Object.freeze({ BC: 0xc5, DE: 0xd5, HL: 0xe5, AF: 0xf5 });
const SM83_R16_POP = Object.freeze({ BC: 0xc1, DE: 0xd1, HL: 0xe1, AF: 0xf1 });
const SM83_R16_INC = Object.freeze({ BC: 0x03, DE: 0x13, HL: 0x23, SP: 0x33 });
const SM83_R16_DEC = Object.freeze({ BC: 0x0b, DE: 0x1b, HL: 0x2b, SP: 0x3b });
const SM83_JR_CC = Object.freeze({ NZ: 0x20, Z: 0x28, NC: 0x30, C: 0x38 });
const SM83_JP_CC = Object.freeze({ NZ: 0xc2, Z: 0xca, NC: 0xd2, C: 0xda });
const SM83_ALU_R8 = Object.freeze({ ADD: 0x80, ADC: 0x88, SUB: 0x90, SBC: 0x98, AND: 0xa0, XOR: 0xa8, OR: 0xb0, CP: 0xb8 });
const SM83_ALU_IMM = Object.freeze({ ADD: 0xc6, ADC: 0xce, SUB: 0xd6, SBC: 0xde, AND: 0xe6, XOR: 0xee, OR: 0xf6, CP: 0xfe });

function compileGb(_files, entry, systemId, options) {
  const source = decodeUtf8Text(entry.bytes, entry.path);
  const rom = new Uint8Array(32768);
  const labels = new Map();
  const parsed = [];
  let pc = 0x0150;

  for (const rawLine of source.split(/\r?\n/)) {
    const line = rawLine.replace(/;.*$/, "").trim();
    if (!line) continue;
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate SM83 label '${name}'`);
      labels.set(name, pc);
      continue;
    }
    const m = /^(\.?[A-Za-z_][A-Za-z0-9_]*)(?:\s+(.*))?$/.exec(line);
    if (!m) throw new Error(`Invalid SM83 line '${line}'`);
    const op = m[1].toUpperCase();
    const rest = (m[2] || "").trim();
    const args = rest ? rest.split(",").map((s) => s.trim()) : [];

    if (op === ".ORG" || op === "ORG") {
      const addr = parseNumericLiteral(rest);
      if (addr === null || addr < 0 || addr >= rom.length) throw new Error(`Invalid SM83 .org '${rest}'`);
      pc = addr;
    } else if (op === ".DB" || op === ".BYTE" || op === "DB") {
      parsed.push({ kind: "db", pc, args, line });
      pc += args.length;
    } else if (op === ".DW" || op === ".WORD" || op === "DW") {
      parsed.push({ kind: "dw", pc, args, line });
      pc += args.length * 2;
    } else if (SM83_IMPLIED[op] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [SM83_IMPLIED[op]], line });
      pc += 1;
    } else if (op === "JP") {
      if (args.length === 1 && args[0].toUpperCase() === "(HL)") {
        parsed.push({ kind: "raw", pc, bytes: [0xe9], line });
        pc += 1;
      } else if (args.length === 2 && SM83_JP_CC[args[0].toUpperCase()] !== undefined) {
        parsed.push({ kind: "u16", pc, opcode: SM83_JP_CC[args[0].toUpperCase()], expr: args[1], line });
        pc += 3;
      } else {
        parsed.push({ kind: "u16", pc, opcode: 0xc3, expr: args[0], line });
        pc += 3;
      }
    } else if (op === "CALL") {
      parsed.push({ kind: "u16", pc, opcode: 0xcd, expr: args[0], line });
      pc += 3;
    } else if (op === "JR") {
      if (args.length === 2 && SM83_JR_CC[args[0].toUpperCase()] !== undefined) {
        parsed.push({ kind: "rel8", pc, opcode: SM83_JR_CC[args[0].toUpperCase()], expr: args[1], line });
      } else {
        parsed.push({ kind: "rel8", pc, opcode: 0x18, expr: args[0], line });
      }
      pc += 2;
    } else if (op === "PUSH" && SM83_R16_PUSH[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [SM83_R16_PUSH[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "POP" && SM83_R16_POP[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [SM83_R16_POP[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "INC") {
      const a0 = args[0]?.toUpperCase();
      if (SM83_R16_INC[a0] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [SM83_R16_INC[a0]], line });
      } else if (SM83_R8[a0] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [0x04 | (SM83_R8[a0] << 3)], line });
      } else {
        throw new Error(`Invalid SM83 INC operand in '${line}'`);
      }
      pc += 1;
    } else if (op === "DEC") {
      const a0 = args[0]?.toUpperCase();
      if (SM83_R16_DEC[a0] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [SM83_R16_DEC[a0]], line });
      } else if (SM83_R8[a0] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [0x05 | (SM83_R8[a0] << 3)], line });
      } else {
        throw new Error(`Invalid SM83 DEC operand in '${line}'`);
      }
      pc += 1;
    } else if (op === "LD") {
      const a0 = args[0]?.toUpperCase();
      const a1 = args[1]?.toUpperCase();
      if (SM83_R16_LD[a0] !== undefined) {
        parsed.push({ kind: "u16", pc, opcode: SM83_R16_LD[a0], expr: args[1], line });
        pc += 3;
      } else if (SM83_R8[a0] !== undefined && SM83_R8[a1] !== undefined && !(a0 === "(HL)" && a1 === "(HL)")) {
        parsed.push({ kind: "raw", pc, bytes: [0x40 | (SM83_R8[a0] << 3) | SM83_R8[a1]], line });
        pc += 1;
      } else if (SM83_R8[a0] !== undefined) {
        parsed.push({ kind: "u8", pc, opcode: 0x06 | (SM83_R8[a0] << 3), expr: args[1], line });
        pc += 2;
      } else if (a0 === "A" && a1 === "(BC)") {
        parsed.push({ kind: "raw", pc, bytes: [0x0a], line }); pc += 1;
      } else if (a0 === "A" && a1 === "(DE)") {
        parsed.push({ kind: "raw", pc, bytes: [0x1a], line }); pc += 1;
      } else if (a0 === "(BC)" && a1 === "A") {
        parsed.push({ kind: "raw", pc, bytes: [0x02], line }); pc += 1;
      } else if (a0 === "(DE)" && a1 === "A") {
        parsed.push({ kind: "raw", pc, bytes: [0x12], line }); pc += 1;
      } else if (a0 === "A" && /^\(.+\)$/.test(args[1] || "")) {
        parsed.push({ kind: "u16", pc, opcode: 0xfa, expr: args[1].slice(1, -1).trim(), line }); pc += 3;
      } else if (/^\(.+\)$/.test(args[0] || "") && a1 === "A") {
        parsed.push({ kind: "u16", pc, opcode: 0xea, expr: args[0].slice(1, -1).trim(), line }); pc += 3;
      } else {
        throw new Error(`Unsupported SM83 LD form in '${line}'`);
      }
    } else if (op === "LDH") {
      const a0 = args[0]?.toUpperCase();
      const a1 = args[1]?.toUpperCase();
      if (a0 === "A" && /^\(.+\)$/.test(args[1] || "")) {
        parsed.push({ kind: "u8", pc, opcode: 0xf0, expr: args[1].slice(1, -1).trim(), line });
      } else if (/^\(.+\)$/.test(args[0] || "") && a1 === "A") {
        parsed.push({ kind: "u8", pc, opcode: 0xe0, expr: args[0].slice(1, -1).trim(), line });
      } else {
        throw new Error(`Unsupported SM83 LDH form in '${line}'`);
      }
      pc += 2;
    } else if (SM83_ALU_R8[op] !== undefined) {
      const srcArg = args.length === 2 && args[0].toUpperCase() === "A" ? args[1] : args[0];
      const upper = srcArg?.toUpperCase();
      if (SM83_R8[upper] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [SM83_ALU_R8[op] | SM83_R8[upper]], line });
        pc += 1;
      } else {
        parsed.push({ kind: "u8", pc, opcode: SM83_ALU_IMM[op], expr: srcArg, line });
        pc += 2;
      }
    } else {
      throw new Error(`Unknown SM83 mnemonic '${op}' in '${line}'`);
    }
  }

  if (parsed.length === 0) throw new Error("SM83 source contains no instructions");

  const resolve = (expr, line) => {
    const lit = parseNumericLiteral(expr);
    if (lit !== null) return lit;
    if (labels.has(expr)) return labels.get(expr);
    throw new Error(`Unknown SM83 symbol '${expr}' in '${line}'`);
  };

  for (const ins of parsed) {
    if (ins.kind === "db") {
      ins.args.forEach((a, i) => { rom[ins.pc + i] = resolve(a, ins.line) & 0xff; });
    } else if (ins.kind === "dw") {
      ins.args.forEach((a, i) => {
        const v = resolve(a, ins.line);
        rom[ins.pc + i * 2] = v & 0xff;
        rom[ins.pc + i * 2 + 1] = (v >> 8) & 0xff;
      });
    } else if (ins.kind === "raw") {
      ins.bytes.forEach((b, i) => { rom[ins.pc + i] = b & 0xff; });
    } else if (ins.kind === "u8") {
      rom[ins.pc] = ins.opcode;
      rom[ins.pc + 1] = resolve(ins.expr, ins.line) & 0xff;
    } else if (ins.kind === "u16") {
      const v = resolve(ins.expr, ins.line);
      rom[ins.pc] = ins.opcode;
      rom[ins.pc + 1] = v & 0xff;
      rom[ins.pc + 2] = (v >> 8) & 0xff;
    } else if (ins.kind === "rel8") {
      const target = resolve(ins.expr, ins.line);
      const rel = target - (ins.pc + 2);
      if (rel < -128 || rel > 127) throw new Error(`SM83 JR out of range in '${ins.line}'`);
      rom[ins.pc] = ins.opcode;
      rom[ins.pc + 1] = rel & 0xff;
    }
  }

  // Entry vector at 0x0100: NOP; JP start
  const startAddr = labels.get("start") ?? labels.get("main") ?? 0x0150;
  rom[0x0100] = 0x00;
  rom[0x0101] = 0xc3;
  rom[0x0102] = startAddr & 0xff;
  rom[0x0103] = (startAddr >> 8) & 0xff;

  // Clean-room header (zero proprietary Nintendo logo bytes at 0x0104..0x0133)
  rom.fill(0x00, 0x0104, 0x014e);
  const title = (typeof options?.title === "string" && options.title.trim()) ? options.title.trim() : "HOMEBREW";
  rom.set(utf8Encode.encode(title.slice(0, 15)), 0x0134);
  const cgbFlag = systemId === "gbc" ? (options?.cgbFlag ?? 0x80) : 0x00;
  rom[0x0143] = cgbFlag & 0xff;
  rom[0x0144] = 0x44; // 'D'
  rom[0x0145] = 0x54; // 'T'
  rom[0x0146] = 0x00;
  rom[0x0147] = 0x00; // ROM ONLY
  rom[0x0148] = 0x00; // 32 KiB
  rom[0x0149] = 0x00; // no RAM
  rom[0x014a] = 0x01;
  rom[0x014b] = 0x33;
  rom[0x014c] = 0x00;

  // Pan Docs header complement checksum over 0x0134..0x014C
  let x = 0;
  for (let i = 0x0134; i <= 0x014c; i += 1) x = (x - rom[i] - 1) & 0xff;
  rom[0x014d] = x;

  // Global checksum (0x014E..0x014F)
  rom[0x014e] = 0;
  rom[0x014f] = 0;
  let sum = 0;
  for (let i = 0; i < rom.length; i += 1) sum = (sum + rom[i]) & 0xffff;
  rom[0x014e] = (sum >> 8) & 0xff;
  rom[0x014f] = sum & 0xff;

  return rom;
}

// ============================================================================
// 18. DOS (.com) 8086 2-Pass Assembler
// ============================================================================
const X86_REG8 = Object.freeze({ AL: 0, CL: 1, DL: 2, BL: 3, AH: 4, CH: 5, DH: 6, BH: 7 });
const X86_REG16 = Object.freeze({ AX: 0, CX: 1, DX: 2, BX: 3, SP: 4, BP: 5, SI: 6, DI: 7 });
const X86_IMPLIED = Object.freeze({
  NOP: 0x90, HLT: 0xf4, RET: 0xc3, CLI: 0xfa, STI: 0xfb, CLD: 0xfc, STD: 0xfd,
  STOSB: 0xaa, STOSW: 0xab,
});
const X86_JCC = Object.freeze({
  JC: 0x72, JNC: 0x73, JZ: 0x74, JE: 0x74, JNZ: 0x75, JNE: 0x75, LOOP: 0xe2,
});
const X86_ALU_R16 = Object.freeze({
  ADD: 0x01, OR: 0x09, AND: 0x21, SUB: 0x29, XOR: 0x31, CMP: 0x39,
});

function splitDbArgs(rest) {
  const args = [];
  let cur = "";
  let inQuotes = false;
  for (let i = 0; i < rest.length; i += 1) {
    const ch = rest[i];
    if (ch === '"' || ch === "'") {
      inQuotes = !inQuotes;
      cur += ch;
    } else if (ch === "," && !inQuotes) {
      if (cur.trim()) args.push(cur.trim());
      cur = "";
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) args.push(cur.trim());
  return args;
}

function compileDos(_files, entry) {
  const source = decodeUtf8Text(entry.bytes, entry.path);
  const labels = new Map();
  const parsed = [];
  let pc = 0x0100;

  for (const rawLine of source.split(/\r?\n/)) {
    const line = rawLine.replace(/;.*$/, "").trim();
    if (!line) continue;
    if (line.endsWith(":")) {
      const name = line.slice(0, -1).trim();
      if (!name || labels.has(name)) throw new Error(`Invalid or duplicate 8086 label '${name}'`);
      labels.set(name, pc);
      continue;
    }
    const m = /^(\.?[A-Za-z_][A-Za-z0-9_]*)(?:\s+(.*))?$/.exec(line);
    if (!m) throw new Error(`Invalid 8086 line '${line}'`);
    const op = m[1].toUpperCase();
    const rest = (m[2] || "").trim();
    const args = rest ? rest.split(",").map((s) => s.trim()) : [];

    if (op === ".ORG" || op === "ORG") {
      const addr = parseNumericLiteral(rest);
      if (addr !== 0x0100) throw new Error("DOS .COM origin must be 0x0100");
      pc = addr;
    } else if (op === "DB" || op === ".DB" || op === ".BYTE") {
      const dbArgs = splitDbArgs(rest);
      let len = 0;
      for (const a of dbArgs) {
        if ((a.startsWith('"') && a.endsWith('"')) || (a.startsWith("'") && a.endsWith("'"))) {
          len += a.length - 2;
        } else {
          len += 1;
        }
      }
      parsed.push({ kind: "db", pc, args: dbArgs, line });
      pc += len;
    } else if (op === "DW" || op === ".DW" || op === ".WORD") {
      parsed.push({ kind: "dw", pc, args, line });
      pc += args.length * 2;
    } else if (op === "REP") {
      const sub = rest.toUpperCase();
      if (sub === "STOSB") parsed.push({ kind: "raw", pc, bytes: [0xf3, 0xaa], line });
      else if (sub === "STOSW") parsed.push({ kind: "raw", pc, bytes: [0xf3, 0xab], line });
      else throw new Error(`Unsupported REP instruction '${line}'`);
      pc += 2;
    } else if (X86_IMPLIED[op] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [X86_IMPLIED[op]], line });
      pc += 1;
    } else if (op === "INT") {
      parsed.push({ kind: "u8", pc, opcode: 0xcd, expr: args[0], line });
      pc += 2;
    } else if (op === "INC" && X86_REG16[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [0x40 + X86_REG16[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "DEC" && X86_REG16[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [0x48 + X86_REG16[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "PUSH" && X86_REG16[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [0x50 + X86_REG16[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "POP" && X86_REG16[args[0]?.toUpperCase()] !== undefined) {
      parsed.push({ kind: "raw", pc, bytes: [0x58 + X86_REG16[args[0].toUpperCase()]], line });
      pc += 1;
    } else if (op === "MOV") {
      const dst = args[0]?.toUpperCase();
      const src = args[1]?.toUpperCase();
      if (X86_REG8[dst] !== undefined && X86_REG8[src] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [0x88, 0xc0 | (X86_REG8[src] << 3) | X86_REG8[dst]], line });
        pc += 2;
      } else if (X86_REG8[dst] !== undefined) {
        parsed.push({ kind: "u8", pc, opcode: 0xb0 + X86_REG8[dst], expr: args[1], line });
        pc += 2;
      } else if (X86_REG16[dst] !== undefined && X86_REG16[src] !== undefined) {
        parsed.push({ kind: "raw", pc, bytes: [0x89, 0xc0 | (X86_REG16[src] << 3) | X86_REG16[dst]], line });
        pc += 2;
      } else if (X86_REG16[dst] !== undefined) {
        parsed.push({ kind: "u16", pc, opcode: 0xb8 + X86_REG16[dst], expr: args[1], line });
        pc += 3;
      } else {
        throw new Error(`Unsupported 8086 MOV form in '${line}'`);
      }
    } else if (X86_ALU_R16[op] !== undefined) {
      const dst = args[0]?.toUpperCase();
      const src = args[1]?.toUpperCase();
      if (X86_REG16[dst] === undefined || X86_REG16[src] === undefined) {
        throw new Error(`Expected 16-bit registers for ${op} in '${line}'`);
      }
      parsed.push({ kind: "raw", pc, bytes: [X86_ALU_R16[op], 0xc0 | (X86_REG16[src] << 3) | X86_REG16[dst]], line });
      pc += 2;
    } else if (op === "JMP") {
      parsed.push({ kind: "rel16", pc, opcode: 0xe9, expr: args[0], line });
      pc += 3;
    } else if (op === "CALL") {
      parsed.push({ kind: "rel16", pc, opcode: 0xe8, expr: args[0], line });
      pc += 3;
    } else if (X86_JCC[op] !== undefined) {
      parsed.push({ kind: "rel8", pc, opcode: X86_JCC[op], expr: args[0], line });
      pc += 2;
    } else {
      throw new Error(`Unknown 8086 mnemonic '${op}' in '${line}'`);
    }
  }

  if (parsed.length === 0) throw new Error("8086 source contains no instructions");

  const resolve = (expr, line) => {
    const lit = parseNumericLiteral(expr);
    if (lit !== null) return lit;
    if (labels.has(expr)) return labels.get(expr);
    throw new Error(`Unknown 8086 symbol '${expr}' in '${line}'`);
  };

  const out = [];
  for (const ins of parsed) {
    if (ins.kind === "db") {
      for (const a of ins.args) {
        if ((a.startsWith('"') && a.endsWith('"')) || (a.startsWith("'") && a.endsWith("'"))) {
          for (let i = 1; i < a.length - 1; i += 1) out.push(a.charCodeAt(i) & 0xff);
        } else {
          out.push(resolve(a, ins.line) & 0xff);
        }
      }
    } else if (ins.kind === "dw") {
      for (const a of ins.args) {
        const v = resolve(a, ins.line);
        out.push(v & 0xff, (v >> 8) & 0xff);
      }
    } else if (ins.kind === "raw") {
      out.push(...ins.bytes);
    } else if (ins.kind === "u8") {
      out.push(ins.opcode, resolve(ins.expr, ins.line) & 0xff);
    } else if (ins.kind === "u16") {
      const v = resolve(ins.expr, ins.line);
      out.push(ins.opcode, v & 0xff, (v >> 8) & 0xff);
    } else if (ins.kind === "rel8") {
      const target = resolve(ins.expr, ins.line);
      const rel = target - (ins.pc + 2);
      if (rel < -128 || rel > 127) throw new Error(`8086 short jump out of range in '${ins.line}'`);
      out.push(ins.opcode, rel & 0xff);
    } else if (ins.kind === "rel16") {
      const target = resolve(ins.expr, ins.line);
      const rel = (target - (ins.pc + 3)) & 0xffff;
      out.push(ins.opcode, rel & 0xff, (rel >> 8) & 0xff);
    }
  }

  return Uint8Array.from(out);
}

// ============================================================================
// Clean-Room Pure-ESM WebAssembly Text Format (.wat) -> WASM 1.0 Compiler
// (Supports WASM-4 & MicroW8 cartridges in-runtime with zero external toolchain)
// ============================================================================
const WAT_VAL_TYPES = Object.freeze({
  i32: 0x7f,
  i64: 0x7e,
  f32: 0x7d,
  f64: 0x7c,
});

const WAT_MEM_OPS = Object.freeze({
  "i32.load": [0x28, 2],
  "i64.load": [0x29, 3],
  "f32.load": [0x2a, 2],
  "f64.load": [0x2b, 3],
  "i32.load8_s": [0x2c, 0],
  "i32.load8_u": [0x2d, 0],
  "i32.load16_s": [0x2e, 1],
  "i32.load16_u": [0x2f, 1],
  "i64.load8_s": [0x30, 0],
  "i64.load8_u": [0x31, 0],
  "i64.load16_s": [0x32, 1],
  "i64.load16_u": [0x33, 1],
  "i64.load32_s": [0x34, 2],
  "i64.load32_u": [0x35, 2],
  "i32.store": [0x36, 2],
  "i64.store": [0x37, 3],
  "f32.store": [0x38, 2],
  "f64.store": [0x39, 3],
  "i32.store8": [0x3a, 0],
  "i32.store16": [0x3b, 1],
  "i64.store8": [0x3c, 0],
  "i64.store16": [0x3d, 1],
  "i64.store32": [0x3e, 2],
});

const WAT_SIMPLE_OPS = Object.freeze({
  unreachable: 0x00,
  nop: 0x01,
  return: 0x0f,
  drop: 0x1a,
  select: 0x1b,
  "i32.eqz": 0x45,
  "i32.eq": 0x46,
  "i32.ne": 0x47,
  "i32.lt_s": 0x48,
  "i32.lt_u": 0x49,
  "i32.gt_s": 0x4a,
  "i32.gt_u": 0x4b,
  "i32.le_s": 0x4c,
  "i32.le_u": 0x4d,
  "i32.ge_s": 0x4e,
  "i32.ge_u": 0x4f,
  "i64.eqz": 0x50,
  "i64.eq": 0x51,
  "i64.ne": 0x52,
  "i64.lt_s": 0x53,
  "i64.lt_u": 0x54,
  "i64.gt_s": 0x55,
  "i64.gt_u": 0x56,
  "i64.le_s": 0x57,
  "i64.le_u": 0x58,
  "i64.ge_s": 0x59,
  "i64.ge_u": 0x5a,
  "f32.eq": 0x5b,
  "f32.ne": 0x5c,
  "f32.lt": 0x5d,
  "f32.gt": 0x5e,
  "f32.le": 0x5f,
  "f32.ge": 0x60,
  "f64.eq": 0x61,
  "f64.ne": 0x62,
  "f64.lt": 0x63,
  "f64.gt": 0x64,
  "f64.le": 0x65,
  "f64.ge": 0x66,
  "i32.clz": 0x67,
  "i32.ctz": 0x68,
  "i32.popcnt": 0x69,
  "i32.add": 0x6a,
  "i32.sub": 0x6b,
  "i32.mul": 0x6c,
  "i32.div_s": 0x6d,
  "i32.div_u": 0x6e,
  "i32.rem_s": 0x6f,
  "i32.rem_u": 0x70,
  "i32.and": 0x71,
  "i32.or": 0x72,
  "i32.xor": 0x73,
  "i32.shl": 0x74,
  "i32.shr_s": 0x75,
  "i32.shr_u": 0x76,
  "i32.rotl": 0x77,
  "i32.rotr": 0x78,
  "i64.clz": 0x79,
  "i64.ctz": 0x7a,
  "i64.popcnt": 0x7b,
  "i64.add": 0x7c,
  "i64.sub": 0x7d,
  "i64.mul": 0x7e,
  "i64.div_s": 0x7f,
  "i64.div_u": 0x80,
  "i64.rem_s": 0x81,
  "i64.rem_u": 0x82,
  "i64.and": 0x83,
  "i64.or": 0x84,
  "i64.xor": 0x85,
  "i64.shl": 0x86,
  "i64.shr_s": 0x87,
  "i64.shr_u": 0x88,
  "i64.rotl": 0x89,
  "i64.rotr": 0x8a,
  "f32.abs": 0x8b,
  "f32.neg": 0x8c,
  "f32.ceil": 0x8d,
  "f32.floor": 0x8e,
  "f32.trunc": 0x8f,
  "f32.nearest": 0x90,
  "f32.sqrt": 0x91,
  "f32.add": 0x92,
  "f32.sub": 0x93,
  "f32.mul": 0x94,
  "f32.div": 0x95,
  "f32.min": 0x96,
  "f32.max": 0x97,
  "f32.copysign": 0x98,
  "f64.abs": 0x99,
  "f64.neg": 0x9a,
  "f64.ceil": 0x9b,
  "f64.floor": 0x9c,
  "f64.trunc": 0x9d,
  "f64.nearest": 0x9e,
  "f64.sqrt": 0x9f,
  "f64.add": 0xa0,
  "f64.sub": 0xa1,
  "f64.mul": 0xa2,
  "f64.div": 0xa3,
  "f64.min": 0xa4,
  "f64.max": 0xa5,
  "f64.copysign": 0xa6,
  "i32.wrap_i64": 0xa7,
  "i32.trunc_f32_s": 0xa8,
  "i32.trunc_f32_u": 0xa9,
  "i32.trunc_f64_s": 0xaa,
  "i32.trunc_f64_u": 0xab,
  "i64.extend_i32_s": 0xac,
  "i64.extend_i32_u": 0xad,
  "i64.trunc_f32_s": 0xae,
  "i64.trunc_f32_u": 0xaf,
  "i64.trunc_f64_s": 0xb0,
  "i64.trunc_f64_u": 0xb1,
  "f32.convert_i32_s": 0xb2,
  "f32.convert_i32_u": 0xb3,
  "f32.convert_i64_s": 0xb4,
  "f32.convert_i64_u": 0xb5,
  "f32.demote_f64": 0xb6,
  "f64.convert_i32_s": 0xb7,
  "f64.convert_i32_u": 0xb8,
  "f64.convert_i64_s": 0xb9,
  "f64.convert_i64_u": 0xba,
  "f64.promote_f32": 0xbb,
  "i32.reinterpret_f32": 0xbc,
  "i64.reinterpret_f64": 0xbd,
  "f32.reinterpret_i32": 0xbe,
  "f64.reinterpret_i64": 0xbf,
});

function watEncodeU32(out, value) {
  if (!Number.isInteger(value) || value < 0 || value > 0xffffffff) {
    throw new Error(`WAT u32 out of range: ${value}`);
  }
  let v = value >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
}

function watEncodeI32(out, value) {
  let v = value | 0;
  while (true) {
    const b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      out.push(b);
      return;
    }
    out.push(b | 0x80);
  }
}

function watEncodeI64(out, bigVal) {
  let v = BigInt.asIntN(64, bigVal);
  while (true) {
    const b = Number(v & 0x7fn);
    v >>= 7n;
    if ((v === 0n && (b & 0x40) === 0) || (v === -1n && (b & 0x40) !== 0)) {
      out.push(b);
      return;
    }
    out.push(b | 0x80);
  }
}

function watEncodeF32(out, num) {
  const buf = new ArrayBuffer(4);
  new DataView(buf).setFloat32(0, num, true);
  const bytes = new Uint8Array(buf);
  out.push(bytes[0], bytes[1], bytes[2], bytes[3]);
}

function watEncodeF64(out, num) {
  const buf = new ArrayBuffer(8);
  new DataView(buf).setFloat64(0, num, true);
  const bytes = new Uint8Array(buf);
  for (let i = 0; i < 8; i += 1) out.push(bytes[i]);
}

function watEncodeBytesVec(out, bytes) {
  watEncodeU32(out, bytes.length);
  for (let i = 0; i < bytes.length; i += 1) out.push(bytes[i]);
}

function watEncodeName(out, name) {
  watEncodeBytesVec(out, utf8Encode.encode(name));
}

function watEncodeSection(out, id, payload) {
  out.push(id);
  watEncodeU32(out, payload.length);
  for (let i = 0; i < payload.length; i += 1) out.push(payload[i]);
}

function watCleanNumToken(raw) {
  if (typeof raw !== "string" || raw.length === 0) return null;
  if (raw.includes("__") || raw.startsWith("_") || raw.endsWith("_")) return null;
  return raw.replace(/_/g, "");
}

function watParseU32(raw, label = "u32") {
  const s = watCleanNumToken(raw);
  if (s === null) throw new Error(`WAT invalid ${label}: '${raw}'`);
  let big;
  if (/^0[xX][0-9a-fA-F]+$/.test(s)) {
    big = BigInt(s);
  } else if (/^\d+$/.test(s)) {
    big = BigInt(s);
  } else {
    throw new Error(`WAT invalid ${label}: '${raw}'`);
  }
  if (big < 0n || big > 0xffffffffn) throw new Error(`WAT ${label} out of range: '${raw}'`);
  return Number(big);
}

function watParseI32(raw) {
  const s = watCleanNumToken(raw);
  if (s === null) throw new Error(`WAT invalid i32 literal: '${raw}'`);
  let sign = 1n;
  let body = s;
  if (body.startsWith("+")) body = body.slice(1);
  else if (body.startsWith("-")) {
    sign = -1n;
    body = body.slice(1);
  }
  let big;
  if (/^0[xX][0-9a-fA-F]+$/.test(body)) {
    big = sign * BigInt(body);
  } else if (/^\d+$/.test(body)) {
    big = sign * BigInt(body);
  } else {
    throw new Error(`WAT invalid i32 literal: '${raw}'`);
  }
  if (big < -2147483648n || big > 4294967295n) {
    throw new Error(`WAT i32 literal out of range: '${raw}'`);
  }
  return Number(BigInt.asIntN(32, big));
}

function watParseI64(raw) {
  const s = watCleanNumToken(raw);
  if (s === null) throw new Error(`WAT invalid i64 literal: '${raw}'`);
  let sign = 1n;
  let body = s;
  if (body.startsWith("+")) body = body.slice(1);
  else if (body.startsWith("-")) {
    sign = -1n;
    body = body.slice(1);
  }
  let big;
  if (/^0[xX][0-9a-fA-F]+$/.test(body)) {
    big = sign * BigInt(body);
  } else if (/^\d+$/.test(body)) {
    big = sign * BigInt(body);
  } else {
    throw new Error(`WAT invalid i64 literal: '${raw}'`);
  }
  if (big < -9223372036854775808n || big > 18446744073709551615n) {
    throw new Error(`WAT i64 literal out of range: '${raw}'`);
  }
  return BigInt.asIntN(64, big);
}

function watParseFloat(raw) {
  const s = watCleanNumToken(raw);
  if (s === null) throw new Error(`WAT invalid float literal: '${raw}'`);
  if (s === "inf" || s === "+inf") return Infinity;
  if (s === "-inf") return -Infinity;
  if (s === "nan" || s === "+nan" || s === "-nan" || /^[+-]?nan:0x[0-9a-fA-F]+$/i.test(s)) return NaN;
  const hexFloat = /^([+-]?)0[xX]([0-9a-fA-F]+)(?:\.([0-9a-fA-F]*))?(?:[pP]([+-]?\d+))?$/.exec(s);
  if (hexFloat) {
    const neg = hexFloat[1] === "-" ? -1 : 1;
    const intPart = Number.parseInt(hexFloat[2], 16);
    const fracStr = hexFloat[3] || "";
    let fracPart = 0;
    for (let i = 0; i < fracStr.length; i += 1) {
      fracPart += Number.parseInt(fracStr[i], 16) * Math.pow(16, -(i + 1));
    }
    const exp = hexFloat[4] ? Number.parseInt(hexFloat[4], 10) : 0;
    return neg * (intPart + fracPart) * Math.pow(2, exp);
  }
  if (/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(s)) {
    const v = Number(s);
    if (!Number.isNaN(v)) return v;
  }
  throw new Error(`WAT invalid float literal: '${raw}'`);
}

function watTokenize(source) {
  const tokens = [];
  const len = source.length;
  let i = 0;

  while (i < len) {
    const ch = source[i];
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\n") {
      i += 1;
      continue;
    }
    if (ch === ";" && source[i + 1] === ";") {
      i += 2;
      while (i < len && source[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "(" && source[i + 1] === ";") {
      let depth = 1;
      i += 2;
      while (i < len && depth > 0) {
        if (source[i] === "(" && source[i + 1] === ";") {
          depth += 1;
          i += 2;
        } else if (source[i] === ";" && source[i + 1] === ")") {
          depth -= 1;
          i += 2;
        } else {
          i += 1;
        }
      }
      if (depth !== 0) throw new Error("WAT unterminated block comment '(; ... ;)'");
      continue;
    }
    if (ch === "(") {
      tokens.push({ kind: "lparen" });
      i += 1;
      continue;
    }
    if (ch === ")") {
      tokens.push({ kind: "rparen" });
      i += 1;
      continue;
    }
    if (ch === '"') {
      i += 1;
      const bytes = [];
      let closed = false;
      while (i < len) {
        const c = source[i];
        if (c === '"') {
          i += 1;
          closed = true;
          break;
        }
        if (c === "\\") {
          i += 1;
          if (i >= len) throw new Error("WAT unterminated string escape");
          const esc = source[i];
          if (esc === "t") { bytes.push(0x09); i += 1; }
          else if (esc === "n") { bytes.push(0x0a); i += 1; }
          else if (esc === "r") { bytes.push(0x0d); i += 1; }
          else if (esc === '"') { bytes.push(0x22); i += 1; }
          else if (esc === "'") { bytes.push(0x27); i += 1; }
          else if (esc === "\\") { bytes.push(0x5c); i += 1; }
          else if (esc === "u" && source[i + 1] === "{") {
            const endBrace = source.indexOf("}", i + 2);
            if (endBrace < 0) throw new Error("WAT unterminated \\u{...} string escape");
            const hexCode = watCleanNumToken(source.slice(i + 2, endBrace));
            if (!hexCode || !/^[0-9a-fA-F]+$/.test(hexCode)) {
              throw new Error(`WAT invalid unicode escape '\\u{${source.slice(i + 2, endBrace)}}'`);
            }
            const cp = Number.parseInt(hexCode, 16);
            if (!Number.isInteger(cp) || cp < 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) {
              throw new Error(`WAT invalid unicode scalar value 0x${hexCode}`);
            }
            const encoded = utf8Encode.encode(String.fromCodePoint(cp));
            for (let k = 0; k < encoded.length; k += 1) bytes.push(encoded[k]);
            i = endBrace + 1;
          } else if (i + 1 < len && /^[0-9a-fA-F]{2}$/.test(source.slice(i, i + 2))) {
            bytes.push(Number.parseInt(source.slice(i, i + 2), 16));
            i += 2;
          } else {
            throw new Error(`WAT invalid string escape '\\${esc}'`);
          }
          continue;
        }
        const code = source.charCodeAt(i);
        if (code < 0x20 || code === 0x7f) {
          throw new Error("WAT unescaped control character in string literal");
        }
        const cp = source.codePointAt(i);
        const charStr = String.fromCodePoint(cp);
        const encoded = utf8Encode.encode(charStr);
        for (let k = 0; k < encoded.length; k += 1) bytes.push(encoded[k]);
        i += charStr.length;
      }
      if (!closed) throw new Error("WAT unterminated string literal");
      const rawBytes = Uint8Array.from(bytes);
      let text = null;
      try {
        text = utf8Decode.decode(rawBytes);
      } catch {
        text = null;
      }
      tokens.push({ kind: "string", bytes: rawBytes, text });
      continue;
    }

    const start = i;
    while (i < len) {
      const c = source[i];
      if (
        c === " " || c === "\t" || c === "\r" || c === "\n" ||
        c === "(" || c === ")" || c === '"' ||
        (c === ";" && source[i + 1] === ";")
      ) {
        break;
      }
      i += 1;
    }
    const atom = source.slice(start, i);
    if (!atom) throw new Error(`WAT unexpected character '${ch}'`);
    tokens.push({ kind: "atom", value: atom });
  }
  return tokens;
}

function watParseSexprs(tokens) {
  const stack = [[]];
  for (const tok of tokens) {
    if (tok.kind === "lparen") {
      if (stack.length > 256) throw new Error("WAT S-expression nesting exceeds maximum depth");
      const next = [];
      stack[stack.length - 1].push(next);
      stack.push(next);
    } else if (tok.kind === "rparen") {
      if (stack.length <= 1) throw new Error("WAT unexpected ')'");
      stack.pop();
    } else {
      stack[stack.length - 1].push(tok);
    }
  }
  if (stack.length !== 1) throw new Error("WAT unclosed '(' in module");
  return stack[0];
}

function watIsAtom(node, expected = null) {
  if (!node || Array.isArray(node) || node.kind !== "atom") return false;
  return expected === null ? true : node.value === expected;
}

function watIsIdent(node) {
  return watIsAtom(node) && node.value.startsWith("$") && node.value.length > 1;
}

function watIsString(node) {
  return Boolean(node && !Array.isArray(node) && node.kind === "string");
}

function watRequireUtf8String(node, label) {
  if (!watIsString(node) || node.text === null) {
    throw new Error(`WAT expected valid UTF-8 string for ${label}`);
  }
  return node.text;
}

function watParseValType(node, label = "value type") {
  if (!watIsAtom(node) || !Object.prototype.hasOwnProperty.call(WAT_VAL_TYPES, node.value)) {
    throw new Error(`WAT invalid ${label}: '${node?.value ?? "list"}'`);
  }
  return WAT_VAL_TYPES[node.value];
}

function watParseMemoryLimits(nodes, startIdx, defaultMaxPages = null) {
  let idx = startIdx;
  if (idx >= nodes.length || !watIsAtom(nodes[idx])) {
    throw new Error("WAT memory declaration requires initial page count");
  }
  const min = watParseU32(nodes[idx++].value, "memory min pages");
  let max = null;
  if (idx < nodes.length && watIsAtom(nodes[idx])) {
    max = watParseU32(nodes[idx++].value, "memory max pages");
    if (max < min) throw new Error(`WAT memory max (${max}) < min (${min})`);
  } else if (defaultMaxPages !== null && min <= defaultMaxPages) {
    max = defaultMaxPages;
  }
  if (idx !== nodes.length) {
    throw new Error("WAT unexpected trailing tokens in memory declaration");
  }
  return { min, max };
}

function watParseGlobalType(node) {
  if (Array.isArray(node)) {
    if (node.length !== 2 || !watIsAtom(node[0], "mut")) {
      throw new Error("WAT invalid mutable global type (expected '(mut <valtype>)')");
    }
    return { valtype: watParseValType(node[1], "global type"), mutable: true };
  }
  return { valtype: watParseValType(node, "global type"), mutable: false };
}

function watParseTypeUse(nodes, startIdx, types, typeNameToIdx, internType) {
  let idx = startIdx;
  let explicitTypeIdx = null;
  if (idx < nodes.length && Array.isArray(nodes[idx]) && watIsAtom(nodes[idx][0], "type")) {
    const tNode = nodes[idx++];
    if (tNode.length !== 2 || !watIsAtom(tNode[1])) {
      throw new Error("WAT invalid (type ...) reference");
    }
    const ref = tNode[1].value;
    if (ref.startsWith("$")) {
      if (!typeNameToIdx.has(ref)) throw new Error(`WAT unknown type identifier '${ref}'`);
      explicitTypeIdx = typeNameToIdx.get(ref);
    } else {
      explicitTypeIdx = watParseU32(ref, "type index");
      if (explicitTypeIdx >= types.length) throw new Error(`WAT type index ${explicitTypeIdx} out of range`);
    }
  }

  const params = [];
  const paramNames = [];
  while (idx < nodes.length && Array.isArray(nodes[idx]) && watIsAtom(nodes[idx][0], "param")) {
    const pNode = nodes[idx++];
    if (pNode.length < 2) throw new Error("WAT empty (param ...)");
    if (watIsIdent(pNode[1])) {
      if (pNode.length !== 3) throw new Error("WAT named (param $id <type>) must have exactly one type");
      paramNames.push(pNode[1].value);
      params.push(watParseValType(pNode[2], "param type"));
    } else {
      for (let k = 1; k < pNode.length; k += 1) {
        paramNames.push(null);
        params.push(watParseValType(pNode[k], "param type"));
      }
    }
  }

  const results = [];
  while (idx < nodes.length && Array.isArray(nodes[idx]) && watIsAtom(nodes[idx][0], "result")) {
    const rNode = nodes[idx++];
    if (rNode.length < 2) throw new Error("WAT empty (result ...)");
    for (let k = 1; k < rNode.length; k += 1) {
      results.push(watParseValType(rNode[k], "result type"));
    }
  }
  if (results.length > 1) {
    throw new Error("WAT MVP functions support at most one result value");
  }

  let typeIdx;
  if (explicitTypeIdx !== null) {
    const sig = types[explicitTypeIdx];
    if (params.length > 0 || results.length > 0) {
      if (
        sig.params.length !== params.length ||
        sig.results.length !== results.length ||
        sig.params.some((v, k) => v !== params[k]) ||
        sig.results.some((v, k) => v !== results[k])
      ) {
        throw new Error("WAT inline param/result signature does not match referenced (type ...)");
      }
    } else {
      for (const p of sig.params) {
        params.push(p);
        paramNames.push(null);
      }
      for (const r of sig.results) results.push(r);
    }
    typeIdx = explicitTypeIdx;
  } else {
    typeIdx = internType(params, results);
  }

  return { typeIdx, params, results, paramNames, nextIdx: idx };
}

/**
 * Clean-room pure-ESM WebAssembly Text Format (.wat) -> WebAssembly 1.0 binary compiler.
 */
export function compileWatToWasm(sourceText, options = {}) {
  if (typeof sourceText !== "string" || !sourceText.trim()) {
    throw new Error("WAT source must be a non-empty string");
  }
  const defaultMemoryMaxPages = Number.isInteger(options?.defaultMemoryMaxPages)
    ? options.defaultMemoryMaxPages
    : null;

  const tokens = watTokenize(sourceText);
  const topExprs = watParseSexprs(tokens);
  if (topExprs.length !== 1 || !Array.isArray(topExprs[0]) || !watIsAtom(topExprs[0][0], "module")) {
    throw new Error("WAT source must contain a single top-level (module ...) form");
  }

  const moduleForm = topExprs[0];
  let fieldStart = 1;
  if (fieldStart < moduleForm.length && watIsIdent(moduleForm[fieldStart])) {
    fieldStart += 1;
  }

  const types = [];
  const typeNameToIdx = new Map();
  const internType = (params, results) => {
    for (let i = 0; i < types.length; i += 1) {
      const t = types[i];
      if (
        t.params.length === params.length &&
        t.results.length === results.length &&
        t.params.every((v, k) => v === params[k]) &&
        t.results.every((v, k) => v === results[k])
      ) {
        return i;
      }
    }
    const idx = types.length;
    types.push({ params: [...params], results: [...results] });
    return idx;
  };

  const fields = moduleForm.slice(fieldStart);

  // Pass 0: register explicit (type ...) declarations so forward type refs work
  for (const field of fields) {
    if (!Array.isArray(field) || field.length === 0 || !watIsAtom(field[0])) {
      throw new Error("WAT module field must be a non-empty S-expression");
    }
    if (field[0].value !== "type") continue;
    let idx = 1;
    let typeId = null;
    if (idx < field.length && watIsIdent(field[idx])) {
      typeId = field[idx++].value;
      if (typeNameToIdx.has(typeId)) throw new Error(`WAT duplicate type identifier '${typeId}'`);
    }
    if (idx !== field.length - 1 || !Array.isArray(field[idx]) || !watIsAtom(field[idx][0], "func")) {
      throw new Error("WAT (type ...) expects (func (param ...)* (result ...)*)");
    }
    const funcForm = field[idx];
    const params = [];
    const results = [];
    for (let k = 1; k < funcForm.length; k += 1) {
      const part = funcForm[k];
      if (Array.isArray(part) && watIsAtom(part[0], "param")) {
        if (watIsIdent(part[1])) {
          if (part.length !== 3) throw new Error("WAT named param requires a single type");
          params.push(watParseValType(part[2], "param type"));
        } else {
          for (let j = 1; j < part.length; j += 1) params.push(watParseValType(part[j], "param type"));
        }
      } else if (Array.isArray(part) && watIsAtom(part[0], "result")) {
        for (let j = 1; j < part.length; j += 1) results.push(watParseValType(part[j], "result type"));
      } else {
        throw new Error("WAT unexpected form inside (type (func ...))");
      }
    }
    const typeIdx = types.length;
    types.push({ params, results });
    if (typeId) typeNameToIdx.set(typeId, typeIdx);
  }

  const funcImports = [];
  const memImports = [];
  const globalImports = [];
  const definedFuncs = [];
  const definedMems = [];
  const definedGlobals = [];
  const explicitExports = [];
  const dataSegments = [];
  let startRef = null;

  // Pass 1: collect imports, definitions, exports, data, start
  for (const field of fields) {
    const tag = field[0].value;
    if (tag === "type") continue;

    if (tag === "import") {
      if (field.length !== 4 || !Array.isArray(field[3]) || field[3].length === 0 || !watIsAtom(field[3][0])) {
        throw new Error("WAT (import \"mod\" \"name\" (func|memory|global ...)) malformed");
      }
      const mod = watRequireUtf8String(field[1], "import module");
      const name = watRequireUtf8String(field[2], "import field");
      const desc = field[3];
      const descKind = desc[0].value;
      let dIdx = 1;
      let id = null;
      if (dIdx < desc.length && watIsIdent(desc[dIdx])) id = desc[dIdx++].value;

      if (descKind === "func") {
        const sig = watParseTypeUse(desc, dIdx, types, typeNameToIdx, internType);
        if (sig.nextIdx !== desc.length) throw new Error("WAT unexpected trailing tokens in func import");
        funcImports.push({ mod, name, id, typeIdx: sig.typeIdx, inlineExports: [] });
      } else if (descKind === "memory") {
        const limits = watParseMemoryLimits(desc, dIdx, null);
        memImports.push({ mod, name, id, min: limits.min, max: limits.max, inlineExports: [] });
      } else if (descKind === "global") {
        if (dIdx !== desc.length - 1) throw new Error("WAT malformed global import");
        const gType = watParseGlobalType(desc[dIdx]);
        globalImports.push({ mod, name, id, ...gType, inlineExports: [] });
      } else {
        throw new Error(`WAT unsupported import descriptor '${descKind}'`);
      }
      continue;
    }

    if (tag === "func") {
      let idx = 1;
      let id = null;
      if (idx < field.length && watIsIdent(field[idx])) id = field[idx++].value;

      const inlineExports = [];
      while (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "export")) {
        const ex = field[idx++];
        if (ex.length !== 2) throw new Error("WAT inline (export \"name\") expects one string");
        inlineExports.push(watRequireUtf8String(ex[1], "export name"));
      }

      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "import")) {
        const imp = field[idx++];
        if (imp.length !== 3) throw new Error("WAT inline (import \"mod\" \"name\") expects two strings");
        const mod = watRequireUtf8String(imp[1], "import module");
        const name = watRequireUtf8String(imp[2], "import field");
        const sig = watParseTypeUse(field, idx, types, typeNameToIdx, internType);
        if (sig.nextIdx !== field.length) throw new Error("WAT imported func cannot have body");
        funcImports.push({ mod, name, id, typeIdx: sig.typeIdx, inlineExports });
        continue;
      }

      const sig = watParseTypeUse(field, idx, types, typeNameToIdx, internType);
      idx = sig.nextIdx;

      const localDecls = [];
      while (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "local")) {
        const lNode = field[idx++];
        if (lNode.length < 2) throw new Error("WAT empty (local ...)");
        if (watIsIdent(lNode[1])) {
          if (lNode.length !== 3) throw new Error("WAT named (local $id <type>) must have one type");
          localDecls.push({ name: lNode[1].value, valtype: watParseValType(lNode[2], "local type") });
        } else {
          for (let k = 1; k < lNode.length; k += 1) {
            localDecls.push({ name: null, valtype: watParseValType(lNode[k], "local type") });
          }
        }
      }

      definedFuncs.push({
        id,
        typeIdx: sig.typeIdx,
        params: sig.params,
        results: sig.results,
        paramNames: sig.paramNames,
        localDecls,
        bodyNodes: field.slice(idx),
        inlineExports,
      });
      continue;
    }

    if (tag === "memory") {
      let idx = 1;
      let id = null;
      if (idx < field.length && watIsIdent(field[idx])) id = field[idx++].value;

      const inlineExports = [];
      while (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "export")) {
        const ex = field[idx++];
        if (ex.length !== 2) throw new Error("WAT inline (export \"name\") expects one string");
        inlineExports.push(watRequireUtf8String(ex[1], "export name"));
      }

      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "import")) {
        const imp = field[idx++];
        if (imp.length !== 3) throw new Error("WAT inline memory import expects module and field strings");
        const mod = watRequireUtf8String(imp[1], "import module");
        const name = watRequireUtf8String(imp[2], "import field");
        const limits = watParseMemoryLimits(field, idx, null);
        memImports.push({ mod, name, id, min: limits.min, max: limits.max, inlineExports });
        continue;
      }

      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "data")) {
        const dNode = field[idx++];
        if (idx !== field.length) throw new Error("WAT unexpected trailing tokens after inline memory data");
        const chunks = [];
        for (let k = 1; k < dNode.length; k += 1) {
          if (!watIsString(dNode[k])) throw new Error("WAT inline (data ...) expects string literals");
          chunks.push(dNode[k].bytes);
        }
        const raw = concatBytes(chunks);
        const pages = Math.max(1, Math.ceil(raw.byteLength / 65536));
        const max = defaultMemoryMaxPages !== null && pages <= defaultMemoryMaxPages ? defaultMemoryMaxPages : pages;
        definedMems.push({ id, min: pages, max, inlineExports });
        dataSegments.push({
          memRef: null,
          offsetNodes: [[{ kind: "atom", value: "i32.const" }, { kind: "atom", value: "0" }]],
          bytes: raw,
        });
        continue;
      }

      const limits = watParseMemoryLimits(field, idx, defaultMemoryMaxPages);
      definedMems.push({ id, min: limits.min, max: limits.max, inlineExports });
      continue;
    }

    if (tag === "global") {
      let idx = 1;
      let id = null;
      if (idx < field.length && watIsIdent(field[idx])) id = field[idx++].value;

      const inlineExports = [];
      while (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "export")) {
        const ex = field[idx++];
        if (ex.length !== 2) throw new Error("WAT inline (export \"name\") expects one string");
        inlineExports.push(watRequireUtf8String(ex[1], "export name"));
      }

      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "import")) {
        const imp = field[idx++];
        if (imp.length !== 3) throw new Error("WAT inline global import expects module and field strings");
        const mod = watRequireUtf8String(imp[1], "import module");
        const name = watRequireUtf8String(imp[2], "import field");
        if (idx !== field.length - 1) throw new Error("WAT malformed inline global import");
        const gType = watParseGlobalType(field[idx]);
        globalImports.push({ mod, name, id, ...gType, inlineExports });
        continue;
      }

      if (idx >= field.length) throw new Error("WAT global missing type and initializer");
      const gType = watParseGlobalType(field[idx++]);
      const initNodes = field.slice(idx);
      if (initNodes.length === 0) throw new Error("WAT global missing initializer expression");
      definedGlobals.push({ id, ...gType, initNodes, inlineExports });
      continue;
    }

    if (tag === "export") {
      if (field.length !== 3 || !Array.isArray(field[2]) || field[2].length !== 2 || !watIsAtom(field[2][0]) || !watIsAtom(field[2][1])) {
        throw new Error("WAT (export \"name\" (func|memory|global $id)) malformed");
      }
      const name = watRequireUtf8String(field[1], "export name");
      const kind = field[2][0].value;
      if (kind !== "func" && kind !== "memory" && kind !== "global") {
        throw new Error(`WAT unsupported export kind '${kind}'`);
      }
      explicitExports.push({ name, kind, ref: field[2][1].value });
      continue;
    }

    if (tag === "data") {
      let idx = 1;
      if (idx < field.length && watIsIdent(field[idx])) idx += 1;
      let memRef = null;
      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "memory")) {
        if (field[idx].length !== 2 || !watIsAtom(field[idx][1])) {
          throw new Error("WAT invalid (memory ...) index in (data ...)");
        }
        memRef = field[idx][1].value;
        idx += 1;
      }
      let offsetNodes;
      if (idx < field.length && Array.isArray(field[idx]) && watIsAtom(field[idx][0], "offset")) {
        offsetNodes = field[idx].slice(1);
        idx += 1;
      } else if (idx < field.length && Array.isArray(field[idx])) {
        offsetNodes = [field[idx]];
        idx += 1;
      } else {
        throw new Error("WAT (data ...) requires an offset expression such as (i32.const 0)");
      }
      const chunks = [];
      while (idx < field.length) {
        if (!watIsString(field[idx])) {
          throw new Error("WAT (data ...) payload must consist of string literals");
        }
        chunks.push(field[idx].bytes);
        idx += 1;
      }
      dataSegments.push({ memRef, offsetNodes, bytes: concatBytes(chunks) });
      continue;
    }

    if (tag === "start") {
      if (field.length !== 2 || !watIsAtom(field[1])) {
        throw new Error("WAT (start $func) expects a single function reference");
      }
      if (startRef !== null) throw new Error("WAT duplicate (start ...) section");
      startRef = field[1].value;
      continue;
    }

    throw new Error(`WAT unsupported module field '${tag}'`);
  }

  // Build unified index spaces (imports precede defined entries per W3C WASM spec)
  const funcNameToIdx = new Map();
  const memNameToIdx = new Map();
  const globalNameToIdx = new Map();
  const allExports = [];

  const registerId = (map, id, idx, kind) => {
    if (!id) return;
    if (map.has(id)) throw new Error(`WAT duplicate ${kind} identifier '${id}'`);
    map.set(id, idx);
  };

  for (let i = 0; i < funcImports.length; i += 1) {
    registerId(funcNameToIdx, funcImports[i].id, i, "function");
    for (const ex of funcImports[i].inlineExports) allExports.push({ name: ex, kind: 0x00, idx: i });
  }
  for (let i = 0; i < definedFuncs.length; i += 1) {
    const fIdx = funcImports.length + i;
    registerId(funcNameToIdx, definedFuncs[i].id, fIdx, "function");
    for (const ex of definedFuncs[i].inlineExports) allExports.push({ name: ex, kind: 0x00, idx: fIdx });
  }

  for (let i = 0; i < memImports.length; i += 1) {
    registerId(memNameToIdx, memImports[i].id, i, "memory");
    for (const ex of memImports[i].inlineExports) allExports.push({ name: ex, kind: 0x02, idx: i });
  }
  for (let i = 0; i < definedMems.length; i += 1) {
    const mIdx = memImports.length + i;
    registerId(memNameToIdx, definedMems[i].id, mIdx, "memory");
    for (const ex of definedMems[i].inlineExports) allExports.push({ name: ex, kind: 0x02, idx: mIdx });
  }

  for (let i = 0; i < globalImports.length; i += 1) {
    registerId(globalNameToIdx, globalImports[i].id, i, "global");
    for (const ex of globalImports[i].inlineExports) allExports.push({ name: ex, kind: 0x03, idx: i });
  }
  for (let i = 0; i < definedGlobals.length; i += 1) {
    const gIdx = globalImports.length + i;
    registerId(globalNameToIdx, definedGlobals[i].id, gIdx, "global");
    for (const ex of definedGlobals[i].inlineExports) allExports.push({ name: ex, kind: 0x03, idx: gIdx });
  }

  const totalFuncs = funcImports.length + definedFuncs.length;
  const totalMems = memImports.length + definedMems.length;
  const totalGlobals = globalImports.length + definedGlobals.length;

  const resolveIndex = (ref, nameMap, total, kind) => {
    if (typeof ref !== "string" || !ref) throw new Error(`WAT missing ${kind} index`);
    if (ref.startsWith("$")) {
      if (!nameMap.has(ref)) throw new Error(`WAT unknown ${kind} identifier '${ref}'`);
      return nameMap.get(ref);
    }
    const idx = watParseU32(ref, `${kind} index`);
    if (idx >= total) throw new Error(`WAT ${kind} index ${idx} out of range (${total})`);
    return idx;
  };

  for (const ex of explicitExports) {
    if (ex.kind === "func") {
      allExports.push({ name: ex.name, kind: 0x00, idx: resolveIndex(ex.ref, funcNameToIdx, totalFuncs, "function") });
    } else if (ex.kind === "memory") {
      allExports.push({ name: ex.name, kind: 0x02, idx: resolveIndex(ex.ref, memNameToIdx, totalMems, "memory") });
    } else if (ex.kind === "global") {
      allExports.push({ name: ex.name, kind: 0x03, idx: resolveIndex(ex.ref, globalNameToIdx, totalGlobals, "global") });
    }
  }

  const seenExportNames = new Set();
  for (const ex of allExports) {
    if (seenExportNames.has(ex.name)) throw new Error(`WAT duplicate export name '${ex.name}'`);
    seenExportNames.add(ex.name);
  }

  const parseMemArgs = (nodes, pos, naturalAlignLog2) => {
    let offset = 0;
    let alignLog2 = naturalAlignLog2;
    let idx = pos;
    let seenOffset = false;
    let seenAlign = false;
    while (idx < nodes.length && watIsAtom(nodes[idx])) {
      const val = nodes[idx].value;
      if (!seenOffset && val.startsWith("offset=")) {
        offset = watParseU32(val.slice(7), "memory offset");
        seenOffset = true;
        idx += 1;
      } else if (!seenAlign && val.startsWith("align=")) {
        const alignBytes = watParseU32(val.slice(6), "memory align");
        if (alignBytes === 0 || (alignBytes & (alignBytes - 1)) !== 0) {
          throw new Error(`WAT invalid memory alignment '${val}' (must be power of 2)`);
        }
        const log2 = Math.round(Math.log2(alignBytes));
        if (log2 > naturalAlignLog2) {
          throw new Error(`WAT memory alignment ${alignBytes} exceeds natural width ${1 << naturalAlignLog2}`);
        }
        alignLog2 = log2;
        seenAlign = true;
        idx += 1;
      } else {
        break;
      }
    }
    return { offset, alignLog2, nextPos: idx };
  };

  const compileInstructions = (nodes, out, localNameToIdx, localCount, labelStack, isConstExpr = false) => {
    const resolveLocal = (ref) => {
      if (isConstExpr) throw new Error("WAT local instructions are not allowed in constant expressions");
      return resolveIndex(ref, localNameToIdx, localCount, "local");
    };
    const resolveLabel = (ref) => {
      if (typeof ref !== "string" || !ref) throw new Error("WAT missing branch label");
      if (ref.startsWith("$")) {
        for (let depth = 0; depth < labelStack.length; depth += 1) {
          if (labelStack[labelStack.length - 1 - depth].name === ref) return depth;
        }
        throw new Error(`WAT unknown branch label '${ref}'`);
      }
      const depth = watParseU32(ref, "branch depth");
      if (depth > labelStack.length) throw new Error(`WAT branch depth ${depth} exceeds block nesting`);
      return depth;
    };

    const parseBlockHeader = (seq, startIdx) => {
      let idx = startIdx;
      let labelName = null;
      if (idx < seq.length && watIsIdent(seq[idx])) labelName = seq[idx++].value;
      let blockType = 0x40;
      if (idx < seq.length && Array.isArray(seq[idx]) && watIsAtom(seq[idx][0], "result")) {
        const rNode = seq[idx++];
        if (rNode.length !== 2) throw new Error("WAT block (result ...) expects a single value type");
        blockType = watParseValType(rNode[1], "block result type");
      }
      return { labelName, blockType, nextIdx: idx };
    };

    const emitOpWithImmediates = (op, seq, immPos) => {
      if (op === "i32.const") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error("WAT i32.const requires an integer literal");
        out.push(0x41);
        watEncodeI32(out, watParseI32(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "i64.const") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error("WAT i64.const requires an integer literal");
        out.push(0x42);
        watEncodeI64(out, watParseI64(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "f32.const") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error("WAT f32.const requires a float literal");
        out.push(0x43);
        watEncodeF32(out, watParseFloat(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "f64.const") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error("WAT f64.const requires a float literal");
        out.push(0x44);
        watEncodeF64(out, watParseFloat(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "global.get" || op === "get_global") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires global index/id`);
        out.push(0x23);
        watEncodeU32(out, resolveIndex(seq[immPos].value, globalNameToIdx, totalGlobals, "global"));
        return immPos + 1;
      }
      if (isConstExpr) {
        throw new Error(`WAT instruction '${op}' is not valid in constant expression`);
      }
      if (op === "global.set" || op === "set_global") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires global index/id`);
        out.push(0x24);
        watEncodeU32(out, resolveIndex(seq[immPos].value, globalNameToIdx, totalGlobals, "global"));
        return immPos + 1;
      }
      if (op === "local.get" || op === "get_local") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires local index/id`);
        out.push(0x20);
        watEncodeU32(out, resolveLocal(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "local.set" || op === "set_local") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires local index/id`);
        out.push(0x21);
        watEncodeU32(out, resolveLocal(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "local.tee" || op === "tee_local") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires local index/id`);
        out.push(0x22);
        watEncodeU32(out, resolveLocal(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "call") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error("WAT call requires function index/id");
        out.push(0x10);
        watEncodeU32(out, resolveIndex(seq[immPos].value, funcNameToIdx, totalFuncs, "function"));
        return immPos + 1;
      }
      if (op === "br" || op === "br_if") {
        if (immPos >= seq.length || !watIsAtom(seq[immPos])) throw new Error(`WAT ${op} requires label or depth`);
        out.push(op === "br" ? 0x0c : 0x0d);
        watEncodeU32(out, resolveLabel(seq[immPos].value));
        return immPos + 1;
      }
      if (op === "br_table") {
        const targets = [];
        let k = immPos;
        while (k < seq.length && watIsAtom(seq[k])) {
          targets.push(resolveLabel(seq[k].value));
          k += 1;
        }
        if (targets.length === 0) throw new Error("WAT br_table requires at least a default target label");
        const def = targets.pop();
        out.push(0x0e);
        watEncodeU32(out, targets.length);
        for (const t of targets) watEncodeU32(out, t);
        watEncodeU32(out, def);
        return k;
      }
      if (op === "memory.size") {
        out.push(0x3f, 0x00);
        return immPos;
      }
      if (op === "memory.grow") {
        out.push(0x40, 0x00);
        return immPos;
      }
      if (Object.prototype.hasOwnProperty.call(WAT_MEM_OPS, op)) {
        const [opcode, natAlign] = WAT_MEM_OPS[op];
        const { offset, alignLog2, nextPos } = parseMemArgs(seq, immPos, natAlign);
        out.push(opcode);
        watEncodeU32(out, alignLog2);
        watEncodeU32(out, offset);
        return nextPos;
      }
      if (Object.prototype.hasOwnProperty.call(WAT_SIMPLE_OPS, op)) {
        out.push(WAT_SIMPLE_OPS[op]);
        return immPos;
      }
      throw new Error(`WAT unknown or unsupported instruction '${op}'`);
    };

    let idx = 0;
    while (idx < nodes.length) {
      const node = nodes[idx];

      // Folded S-expression instruction: `(op ...)`
      if (Array.isArray(node)) {
        if (node.length === 0 || !watIsAtom(node[0])) {
          throw new Error("WAT folded instruction must begin with an opcode atom");
        }
        const op = node[0].value;
        if (op === "block" || op === "loop") {
          if (isConstExpr) throw new Error(`WAT '${op}' not allowed in constant expression`);
          const hdr = parseBlockHeader(node, 1);
          out.push(op === "block" ? 0x02 : 0x03, hdr.blockType);
          labelStack.push({ name: hdr.labelName, kind: op });
          compileInstructions(node.slice(hdr.nextIdx), out, localNameToIdx, localCount, labelStack, false);
          labelStack.pop();
          out.push(0x0b);
          idx += 1;
          continue;
        }
        if (op === "if") {
          if (isConstExpr) throw new Error("WAT 'if' not allowed in constant expression");
          const hdr = parseBlockHeader(node, 1);
          let k = hdr.nextIdx;
          const condNodes = [];
          while (
            k < node.length &&
            !(Array.isArray(node[k]) && watIsAtom(node[k][0], "then"))
          ) {
            condNodes.push(node[k]);
            k += 1;
          }
          if (condNodes.length > 0) {
            compileInstructions(condNodes, out, localNameToIdx, localCount, labelStack, false);
          }
          if (k >= node.length || !Array.isArray(node[k]) || !watIsAtom(node[k][0], "then")) {
            throw new Error("WAT folded (if ...) requires a (then ...) clause");
          }
          const thenBody = node[k++].slice(1);
          let elseBody = null;
          if (k < node.length) {
            if (!Array.isArray(node[k]) || !watIsAtom(node[k][0], "else")) {
              throw new Error("WAT unexpected clause after (then ...) in folded (if ...)");
            }
            elseBody = node[k++].slice(1);
          }
          if (k !== node.length) throw new Error("WAT unexpected trailing tokens in folded (if ...)");
          out.push(0x04, hdr.blockType);
          labelStack.push({ name: hdr.labelName, kind: "if" });
          compileInstructions(thenBody, out, localNameToIdx, localCount, labelStack, false);
          if (elseBody !== null) {
            out.push(0x05);
            compileInstructions(elseBody, out, localNameToIdx, localCount, labelStack, false);
          }
          labelStack.pop();
          out.push(0x0b);
          idx += 1;
          continue;
        }

        // Standard folded op: parse immediates, emit nested operand sub-expressions first, then emit op
        // Note: immediates appear right after opcode before nested S-expression operands.
        let immEnd = 1;
        if (
          op === "i32.const" || op === "i64.const" || op === "f32.const" || op === "f64.const" ||
          op === "local.get" || op === "local.set" || op === "local.tee" ||
          op === "get_local" || op === "set_local" || op === "tee_local" ||
          op === "global.get" || op === "global.set" ||
          op === "get_global" || op === "set_global" ||
          op === "call" || op === "br" || op === "br_if"
        ) {
          if (node.length < 2 || !watIsAtom(node[1])) {
            throw new Error(`WAT folded (${op} ...) missing immediate operand`);
          }
          immEnd = 2;
        } else if (op === "br_table") {
          while (immEnd < node.length && watIsAtom(node[immEnd])) immEnd += 1;
        } else if (Object.prototype.hasOwnProperty.call(WAT_MEM_OPS, op)) {
          while (
            immEnd < node.length &&
            watIsAtom(node[immEnd]) &&
            (node[immEnd].value.startsWith("offset=") || node[immEnd].value.startsWith("align="))
          ) {
            immEnd += 1;
          }
        }

        const foldedOperands = node.slice(immEnd);
        for (const arg of foldedOperands) {
          if (!Array.isArray(arg)) {
            throw new Error(`WAT unexpected non-expression argument '${arg?.value ?? ""}' in folded (${op} ...)`);
          }
          compileInstructions([arg], out, localNameToIdx, localCount, labelStack, isConstExpr);
        }
        const consumed = emitOpWithImmediates(op, node.slice(0, immEnd), 1);
        if (consumed !== immEnd) {
          throw new Error(`WAT malformed immediates in folded (${op} ...)`);
        }
        idx += 1;
        continue;
      }

      // Flat instruction
      if (!watIsAtom(node)) {
        throw new Error("WAT unexpected string literal in instruction stream");
      }
      const op = node.value;
      if (op === "block" || op === "loop" || op === "if") {
        if (isConstExpr) throw new Error(`WAT '${op}' not allowed in constant expression`);
        const hdr = parseBlockHeader(nodes, idx + 1);
        out.push(op === "block" ? 0x02 : op === "loop" ? 0x03 : 0x04, hdr.blockType);
        labelStack.push({ name: hdr.labelName, kind: op });
        idx = hdr.nextIdx;
        continue;
      }
      if (op === "else") {
        if (isConstExpr || labelStack.length === 0 || labelStack[labelStack.length - 1].kind !== "if") {
          throw new Error("WAT 'else' without matching 'if'");
        }
        idx += 1;
        if (idx < nodes.length && watIsIdent(nodes[idx])) {
          const expectedName = labelStack[labelStack.length - 1].name;
          if (expectedName && nodes[idx].value !== expectedName) {
            throw new Error(`WAT 'else' label '${nodes[idx].value}' does not match '${expectedName}'`);
          }
          idx += 1;
        }
        labelStack[labelStack.length - 1].kind = "else";
        out.push(0x05);
        continue;
      }
      if (op === "end") {
        if (isConstExpr || labelStack.length === 0) {
          throw new Error("WAT unexpected 'end' without matching block/loop/if");
        }
        const top = labelStack.pop();
        idx += 1;
        if (idx < nodes.length && watIsIdent(nodes[idx])) {
          if (top.name && nodes[idx].value !== top.name) {
            throw new Error(`WAT 'end' label '${nodes[idx].value}' does not match '${top.name}'`);
          }
          idx += 1;
        }
        out.push(0x0b);
        continue;
      }

      idx = emitOpWithImmediates(op, nodes, idx + 1);
    }
  };

  // Emit WebAssembly 1.0 binary
  const binary = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

  // Section 1: Type
  if (types.length > 0) {
    const sec = [];
    watEncodeU32(sec, types.length);
    for (const t of types) {
      sec.push(0x60);
      watEncodeU32(sec, t.params.length);
      for (const p of t.params) sec.push(p);
      watEncodeU32(sec, t.results.length);
      for (const r of t.results) sec.push(r);
    }
    watEncodeSection(binary, 1, sec);
  }

  // Section 2: Import
  const totalImports = funcImports.length + memImports.length + globalImports.length;
  if (totalImports > 0) {
    const sec = [];
    watEncodeU32(sec, totalImports);
    for (const imp of funcImports) {
      watEncodeName(sec, imp.mod);
      watEncodeName(sec, imp.name);
      sec.push(0x00);
      watEncodeU32(sec, imp.typeIdx);
    }
    for (const imp of memImports) {
      watEncodeName(sec, imp.mod);
      watEncodeName(sec, imp.name);
      sec.push(0x02);
      if (imp.max !== null) {
        sec.push(0x01);
        watEncodeU32(sec, imp.min);
        watEncodeU32(sec, imp.max);
      } else {
        sec.push(0x00);
        watEncodeU32(sec, imp.min);
      }
    }
    for (const imp of globalImports) {
      watEncodeName(sec, imp.mod);
      watEncodeName(sec, imp.name);
      sec.push(0x03, imp.valtype, imp.mutable ? 0x01 : 0x00);
    }
    watEncodeSection(binary, 2, sec);
  }

  // Section 3: Function
  if (definedFuncs.length > 0) {
    const sec = [];
    watEncodeU32(sec, definedFuncs.length);
    for (const fn of definedFuncs) watEncodeU32(sec, fn.typeIdx);
    watEncodeSection(binary, 3, sec);
  }

  // Section 5: Memory
  if (definedMems.length > 0) {
    const sec = [];
    watEncodeU32(sec, definedMems.length);
    for (const mem of definedMems) {
      if (mem.max !== null) {
        sec.push(0x01);
        watEncodeU32(sec, mem.min);
        watEncodeU32(sec, mem.max);
      } else {
        sec.push(0x00);
        watEncodeU32(sec, mem.min);
      }
    }
    watEncodeSection(binary, 5, sec);
  }

  // Section 6: Global
  if (definedGlobals.length > 0) {
    const sec = [];
    watEncodeU32(sec, definedGlobals.length);
    for (const g of definedGlobals) {
      sec.push(g.valtype, g.mutable ? 0x01 : 0x00);
      compileInstructions(g.initNodes, sec, new Map(), 0, [], true);
      sec.push(0x0b);
    }
    watEncodeSection(binary, 6, sec);
  }

  // Section 7: Export
  if (allExports.length > 0) {
    const sec = [];
    watEncodeU32(sec, allExports.length);
    for (const ex of allExports) {
      watEncodeName(sec, ex.name);
      sec.push(ex.kind);
      watEncodeU32(sec, ex.idx);
    }
    watEncodeSection(binary, 7, sec);
  }

  // Section 8: Start
  if (startRef !== null) {
    const sec = [];
    watEncodeU32(sec, resolveIndex(startRef, funcNameToIdx, totalFuncs, "function"));
    watEncodeSection(binary, 8, sec);
  }

  // Section 10: Code
  if (definedFuncs.length > 0) {
    const sec = [];
    watEncodeU32(sec, definedFuncs.length);
    for (const fn of definedFuncs) {
      const localNameToIdx = new Map();
      for (let p = 0; p < fn.paramNames.length; p += 1) {
        if (fn.paramNames[p]) {
          if (localNameToIdx.has(fn.paramNames[p])) {
            throw new Error(`WAT duplicate param name '${fn.paramNames[p]}'`);
          }
          localNameToIdx.set(fn.paramNames[p], p);
        }
      }
      for (let l = 0; l < fn.localDecls.length; l += 1) {
        const lName = fn.localDecls[l].name;
        if (lName) {
          if (localNameToIdx.has(lName)) {
            throw new Error(`WAT duplicate local name '${lName}'`);
          }
          localNameToIdx.set(lName, fn.params.length + l);
        }
      }

      // Run-length compress local declarations
      const compressedLocals = [];
      for (const decl of fn.localDecls) {
        if (compressedLocals.length > 0 && compressedLocals[compressedLocals.length - 1].valtype === decl.valtype) {
          compressedLocals[compressedLocals.length - 1].count += 1;
        } else {
          compressedLocals.push({ count: 1, valtype: decl.valtype });
        }
      }

      const body = [];
      watEncodeU32(body, compressedLocals.length);
      for (const group of compressedLocals) {
        watEncodeU32(body, group.count);
        body.push(group.valtype);
      }

      const labelStack = [];
      compileInstructions(
        fn.bodyNodes,
        body,
        localNameToIdx,
        fn.params.length + fn.localDecls.length,
        labelStack,
        false,
      );
      if (labelStack.length !== 0) {
        throw new Error("WAT unclosed block/loop/if in function body");
      }
      body.push(0x0b);

      watEncodeU32(sec, body.length);
      for (let k = 0; k < body.length; k += 1) sec.push(body[k]);
    }
    watEncodeSection(binary, 10, sec);
  }

  // Section 11: Data
  if (dataSegments.length > 0) {
    if (totalMems === 0) throw new Error("WAT (data ...) segment requires a declared or imported memory");
    const sec = [];
    watEncodeU32(sec, dataSegments.length);
    for (const seg of dataSegments) {
      const memIdx = seg.memRef !== null
        ? resolveIndex(seg.memRef, memNameToIdx, totalMems, "memory")
        : 0;
      if (memIdx !== 0) throw new Error("WAT MVP active data segments only support memory index 0");
      watEncodeU32(sec, memIdx);
      compileInstructions(seg.offsetNodes, sec, new Map(), 0, [], true);
      sec.push(0x0b);
      watEncodeBytesVec(sec, seg.bytes);
    }
    watEncodeSection(binary, 11, sec);
  }

  return Uint8Array.from(binary);
}

function compileWatCartridge(_files, entry, systemId) {
  const sourceText = decodeUtf8Text(entry.bytes, entry.path);
  return compileWatToWasm(sourceText, {
    defaultMemoryMaxPages: systemId === "microw8" ? 4 : null,
  });
}

// ============================================================================
// System Compiler Registry (All 25 Built-in Systems)
// ============================================================================
const ISOLATED_TOOLCHAINS = Object.freeze({
  wasm4: Object.freeze({
    id: "wasm4-native-toolchain",
    languages: Object.freeze(["zig", "c", "rust", "wat", "assemblyscript"]),
    outputExtension: ".wasm",
  }),
  microw8: Object.freeze({
    id: "microw8-native-toolchain",
    languages: Object.freeze(["c", "zig", "rust", "wat", "curlywas"]),
    outputExtension: ".wasm",
  }),
  gba: Object.freeze({
    id: "gba-arm-toolchain",
    languages: Object.freeze(["c", "zig", "arm-asm"]),
    outputExtension: ".gba",
  }),
  snes: Object.freeze({
    id: "snes-65816-toolchain",
    languages: Object.freeze(["c", "65816-asm"]),
    outputExtension: ".sfc",
  }),
  genesis: Object.freeze({
    id: "genesis-m68k-toolchain",
    languages: Object.freeze(["c", "m68k-asm"]),
    outputExtension: ".md",
  }),
  psx: Object.freeze({
    id: "psx-mipsel-toolchain",
    languages: Object.freeze(["c", "mips-asm"]),
    outputExtension: ".exe",
  }),
  n64: Object.freeze({
    id: "n64-mips64-toolchain",
    languages: Object.freeze(["c", "mips64-asm"]),
    outputExtension: ".z64",
  }),
});

const IN_RUNTIME_SPECS = Object.freeze({
  pico8: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".p8", ".lua"]),
    compile: compilePico8,
  }),
  "lowres-nx": Object.freeze({
    acceptedSourceExtensions: Object.freeze([".nx", ".bas"]),
    compile: compileLowresNx,
  }),
  liko12: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".lk12", ".lua"]),
    compile: compileLiko12,
  }),
  tic80: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".lua", ".tic"]),
    compile: compileTic80,
  }),
  pyxel: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".py"]),
    compile: compilePyxel,
  }),
  chip8: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".8o", ".asm", ".ch8s"]),
    compile: (files, entry) => compileChip8(files, entry, "chip8"),
  }),
  superchip: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".8o", ".asm", ".ch8s"]),
    compile: (files, entry) => compileChip8(files, entry, "superchip"),
  }),
  xochip: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".8o", ".asm", ".ch8s"]),
    compile: (files, entry) => compileChip8(files, entry, "xochip"),
  }),
  uxn: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".tal"]),
    compile: compileUxn,
  }),
  vircon32: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".asm", ".v32s"]),
    compile: compileVircon32,
  }),
  zzt: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".json", ".oop", ".zzt.json"]),
    compile: compileZzt,
  }),
  "makecode-arcade": Object.freeze({
    acceptedSourceExtensions: Object.freeze([".mkcd", ".ts", ".json"]),
    compile: compileMakeCodeArcade,
  }),
  zmachine: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".zasm", ".json", ".txt"]),
    compile: compileZmachine,
  }),
  glulx: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".gasm", ".json", ".txt"]),
    compile: compileGlulx,
  }),
  nes: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".asm", ".s", ".6502"]),
    compile: compileNes,
  }),
  gb: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".asm", ".s", ".sm83"]),
    compile: (files, entry, options) => compileGb(files, entry, "gb", options),
  }),
  gbc: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".asm", ".s", ".sm83"]),
    compile: (files, entry, options) => compileGb(files, entry, "gbc", options),
  }),
  dos: Object.freeze({
    acceptedSourceExtensions: Object.freeze([".asm", ".s", ".8086"]),
    compile: compileDos,
  }),
});

const registryEntries = {};
const compilerList = [];

for (const sys of defaultRegistry.list()) {
  const isInRuntime = Object.prototype.hasOwnProperty.call(IN_RUNTIME_SPECS, sys.systemId);
  const isolated = ISOLATED_TOOLCHAINS[sys.systemId] || null;
  if (!isInRuntime && !isolated) {
    throw new Error(`System '${sys.systemId}' missing from CARTRIDGE_COMPILER_REGISTRY`);
  }
  const info = Object.freeze({
    systemId: sys.systemId,
    profileId: sys.profileId,
    displayName: sys.displayName,
    mode: isInRuntime ? COMPILER_MODES.IN_RUNTIME : COMPILER_MODES.ISOLATED_BUILDER,
    defaultExtension: sys.extensions[0],
    extensions: sys.extensions,
    maxRomBytes: sys.limits.maxRomBytes,
    acceptedSourceExtensions: isInRuntime
      ? IN_RUNTIME_SPECS[sys.systemId].acceptedSourceExtensions
      : Object.freeze([".zig", ".c", ".rs", ".wat", ".s", ".asm"]),
    ...(isolated ? { toolchain: isolated } : {}),
  });
  registryEntries[sys.systemId] = info;
  compilerList.push(info);
}

export const CARTRIDGE_COMPILER_REGISTRY = Object.freeze(registryEntries);
const FROZEN_COMPILER_LIST = Object.freeze(compilerList);

export function listSupportedCartridgeCompilers() {
  return FROZEN_COMPILER_LIST;
}

export const listCartridgeCompilers = listSupportedCartridgeCompilers;

export function getCartridgeCompilerInfo(systemId) {
  if (typeof systemId !== "string") return null;
  return Object.prototype.hasOwnProperty.call(CARTRIDGE_COMPILER_REGISTRY, systemId)
    ? CARTRIDGE_COMPILER_REGISTRY[systemId]
    : null;
}

export const getCartridgeCompiler = getCartridgeCompilerInfo;

// ============================================================================
// Self-Contained Pure-JS Format Validators (All 25 Systems, Workerd-Safe)
// ============================================================================
const WASM4_ALLOWED_FUNC_IMPORTS = new Set([
  "blit", "blitSub", "line", "hline", "vline", "oval", "rect",
  "text", "textUtf8", "textUtf16", "tone", "diskr", "diskw",
  "trace", "traceUtf8", "traceUtf16", "tracef",
]);

const MICROW8_ALLOWED_FUNC_IMPORTS = new Set([
  "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sqrt",
  "pow", "exp", "log", "floor", "ceil", "fmod", "cls", "setPixel",
  "getPixel", "hline", "line", "rectangle", "rectangleOutline",
  "circle", "circleOutline",
]);

const GB_MAPPER_ALLOWLIST = new Set([
  0x00, 0x01, 0x02, 0x03, 0x11, 0x12, 0x13,
  0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e,
]);

const GB_ROM_SIZE_BYTES = Object.freeze({
  0x00: 32 * 1024,
  0x01: 64 * 1024,
  0x02: 128 * 1024,
  0x03: 256 * 1024,
  0x04: 512 * 1024,
  0x05: 1024 * 1024,
  0x06: 2048 * 1024,
});

const GB_RAM_SIZE_BYTES = Object.freeze({
  0x00: 0,
  0x01: 2048,
  0x02: 8192,
  0x03: 32768,
});

const NES_SUPPORTED_MAPPERS = new Set([0, 2, 3]);
const GENESIS_CONSOLE_SIGNATURES = new Set(["SEGA MEGA DRIVE ", "SEGA GENESIS    "]);

function readU16LE(b, o) {
  return b[o] | (b[o + 1] << 8);
}

function readI16LE(b, o) {
  const v = b[o] | (b[o + 1] << 8);
  return v >= 0x8000 ? v - 0x10000 : v;
}

function readU16BE(b, o) {
  return (b[o] << 8) | b[o + 1];
}

function readU32LE(b, o) {
  return ((b[o] | (b[o + 1] << 8) | (b[o + 2] << 16) | (b[o + 3] << 24)) >>> 0);
}

function readU32BE(b, o) {
  return (((b[o] << 24) | (b[o + 1] << 16) | (b[o + 2] << 8) | b[o + 3]) >>> 0);
}

function asciiAt(b, o, len) {
  let out = "";
  for (let i = 0; i < len; i += 1) out += String.fromCharCode(b[o + i]);
  return out;
}

function readLebU32(bytes, state, limit) {
  let result = 0;
  let shift = 0;
  for (let i = 0; i < 5; i += 1) {
    if (state.pos >= limit) {
      return { ok: false, code: "truncated_leb128", reason: "unexpected EOF in LEB128" };
    }
    const byte = bytes[state.pos++];
    if (i === 4 && (byte & 0xf0) !== 0) {
      return { ok: false, code: "invalid_leb128", reason: "LEB128 u32 overflow" };
    }
    result = (result | ((byte & 0x7f) << shift)) >>> 0;
    if ((byte & 0x80) === 0) return { ok: true, value: result };
    shift += 7;
  }
  return { ok: false, code: "invalid_leb128", reason: "LEB128 exceeds 5 bytes" };
}

function readWasmUtf8Name(bytes, state, limit) {
  const lenRes = readLebU32(bytes, state, limit);
  if (!lenRes.ok) return lenRes;
  if (state.pos + lenRes.value > limit) {
    return { ok: false, code: "truncated_name", reason: "WASM UTF-8 name exceeds section bounds" };
  }
  const slice = bytes.subarray(state.pos, state.pos + lenRes.value);
  state.pos += lenRes.value;
  try {
    return { ok: true, value: utf8Decode.decode(slice) };
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "invalid UTF-8 in WASM name" };
  }
}

function validateWasm4Pure(bytes) {
  if (bytes.length < 8) return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  if (bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d) {
    return { ok: false, code: "bad_magic", reason: "invalid WASM magic header" };
  }
  if (bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00) {
    return { ok: false, code: "bad_version", reason: "unsupported WASM binary version (expected 1)" };
  }
  const state = { pos: 8 };
  const seenSections = new Set();
  let hasMemoryImport = false;
  while (state.pos < bytes.length) {
    const id = bytes[state.pos++];
    if (id > 12) return { ok: false, code: "invalid_section_id", reason: `unknown WASM section id ${id}` };
    if (id !== 0) {
      if (seenSections.has(id)) return { ok: false, code: "duplicate_section", reason: `duplicate WASM section id ${id}` };
      seenSections.add(id);
    }
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const sectionEnd = state.pos + sizeRes.value;
    if (sectionEnd > bytes.length) return { ok: false, code: "truncated_section", reason: `section ${id} exceeds binary length` };
    if (id === 5) return { ok: false, code: "guest_memory_forbidden", reason: "WASM-4 cartridges must import env.memory" };
    if (id === 8) return { ok: false, code: "start_section_forbidden", reason: "WASM-4 cartridges must not declare a Start section" };
    if (id === 2) {
      const countRes = readLebU32(bytes, state, sectionEnd);
      if (!countRes.ok) return countRes;
      for (let i = 0; i < countRes.value; i += 1) {
        const modRes = readWasmUtf8Name(bytes, state, sectionEnd);
        if (!modRes.ok) return modRes;
        const fieldRes = readWasmUtf8Name(bytes, state, sectionEnd);
        if (!fieldRes.ok) return fieldRes;
        if (state.pos >= sectionEnd) return { ok: false, code: "truncated_import", reason: "unexpected EOF in import descriptor" };
        const kind = bytes[state.pos++];
        if (modRes.value !== "env") return { ok: false, code: "disallowed_import_module", reason: `disallowed import module '${modRes.value}'` };
        if (kind === 0) {
          if (!WASM4_ALLOWED_FUNC_IMPORTS.has(fieldRes.value)) {
            return { ok: false, code: "disallowed_import", reason: `disallowed import function 'env.${fieldRes.value}'` };
          }
          const typeIdx = readLebU32(bytes, state, sectionEnd);
          if (!typeIdx.ok) return typeIdx;
        } else if (kind === 2) {
          if (fieldRes.value !== "memory") return { ok: false, code: "disallowed_import", reason: `disallowed memory import 'env.${fieldRes.value}'` };
          if (hasMemoryImport) return { ok: false, code: "duplicate_memory_import", reason: "duplicate env.memory import" };
          if (state.pos >= sectionEnd) return { ok: false, code: "truncated_limits", reason: "unexpected EOF in memory limits" };
          const flags = bytes[state.pos++];
          if (flags !== 0x00 && flags !== 0x01) return { ok: false, code: "disallowed_memory_flags", reason: `unsupported memory limit flags 0x${flags.toString(16)}` };
          const minRes = readLebU32(bytes, state, sectionEnd);
          if (!minRes.ok) return minRes;
          if (minRes.value > 1) return { ok: false, code: "oversized_memory", reason: `imported env.memory min pages ${minRes.value} exceeds 1` };
          if (flags === 0x01) {
            const maxRes = readLebU32(bytes, state, sectionEnd);
            if (!maxRes.ok) return maxRes;
            if (maxRes.value > 1 || maxRes.value < minRes.value) {
              return { ok: false, code: "oversized_memory", reason: `imported env.memory max pages ${maxRes.value} exceeds 1` };
            }
          }
          hasMemoryImport = true;
        } else {
          return { ok: false, code: "disallowed_import_kind", reason: `disallowed import kind ${kind}` };
        }
      }
      if (state.pos !== sectionEnd) return { ok: false, code: "corrupt_section", reason: "import section trailing bytes" };
    }
    state.pos = sectionEnd;
  }
  return { ok: true };
}

function validateMicrow8Pure(bytes, maxMemoryBytes = 256 * 1024) {
  if (bytes.length < 8) return { ok: false, code: "truncated_header", reason: "WASM binary shorter than 8-byte header" };
  if (
    bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00
  ) {
    return { ok: false, code: "bad_wasm_header", reason: "invalid WASM v1 magic/version" };
  }
  const maxPages = Math.floor(maxMemoryBytes / 65536);
  const state = { pos: 8 };
  let importedMemory = false;
  let definedMemory = false;
  while (state.pos < bytes.length) {
    const secId = bytes[state.pos++];
    const sizeRes = readLebU32(bytes, state, bytes.length);
    if (!sizeRes.ok) return sizeRes;
    const secEnd = state.pos + sizeRes.value;
    if (secEnd > bytes.length) return { ok: false, code: "truncated_section", reason: `WASM section ${secId} exceeds EOF` };
    if (secId === 8) return { ok: false, code: "start_section_forbidden", reason: "WASM start section is forbidden" };
    if (secId === 2) {
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      for (let i = 0; i < countRes.value; i += 1) {
        const modRes = readWasmUtf8Name(bytes, state, secEnd);
        if (!modRes.ok) return modRes;
        const nameRes = readWasmUtf8Name(bytes, state, secEnd);
        if (!nameRes.ok) return nameRes;
        if (state.pos >= secEnd) return { ok: false, code: "truncated_import", reason: "truncated import descriptor" };
        const kind = bytes[state.pos++];
        if (modRes.value !== "env") return { ok: false, code: "disallowed_import", reason: `disallowed import module '${modRes.value}'` };
        if (kind === 0) {
          if (!MICROW8_ALLOWED_FUNC_IMPORTS.has(nameRes.value)) {
            return { ok: false, code: "disallowed_import", reason: `disallowed env import '${nameRes.value}'` };
          }
          const idxRes = readLebU32(bytes, state, secEnd);
          if (!idxRes.ok) return idxRes;
        } else if (kind === 2) {
          if (nameRes.value !== "memory") return { ok: false, code: "disallowed_import", reason: `disallowed memory import '${nameRes.value}'` };
          if (importedMemory || definedMemory) return { ok: false, code: "duplicate_memory", reason: "multiple memory declarations forbidden" };
          if (state.pos >= secEnd) return { ok: false, code: "truncated_import", reason: "truncated memory limits" };
          const flags = bytes[state.pos++];
          const minRes = readLebU32(bytes, state, secEnd);
          if (!minRes.ok) return minRes;
          let maxVal = minRes.value;
          if ((flags & 0x01) !== 0) {
            const maxRes = readLebU32(bytes, state, secEnd);
            if (!maxRes.ok) return maxRes;
            maxVal = maxRes.value;
          }
          if (minRes.value > maxPages || maxVal > maxPages || minRes.value > maxVal) {
            return { ok: false, code: "memory_too_large", reason: `imported memory limits (${minRes.value}..${maxVal}) exceed ${maxPages} pages` };
          }
          importedMemory = true;
        } else {
          return { ok: false, code: "disallowed_import", reason: `disallowed import kind ${kind}` };
        }
      }
      if (state.pos !== secEnd) return { ok: false, code: "corrupt_section", reason: "import section trailing bytes" };
    } else if (secId === 5) {
      const countRes = readLebU32(bytes, state, secEnd);
      if (!countRes.ok) return countRes;
      if (countRes.value > 1 || (countRes.value === 1 && importedMemory) || definedMemory) {
        return { ok: false, code: "duplicate_memory", reason: "multiple memory declarations forbidden" };
      }
      for (let i = 0; i < countRes.value; i += 1) {
        if (state.pos >= secEnd) return { ok: false, code: "truncated_section", reason: "truncated memory limits" };
        const flags = bytes[state.pos++];
        const minRes = readLebU32(bytes, state, secEnd);
        if (!minRes.ok) return minRes;
        if ((flags & 0x01) === 0) return { ok: false, code: "memory_limit_exceeded", reason: "guest memory section must declare a max page limit" };
        const maxRes = readLebU32(bytes, state, secEnd);
        if (!maxRes.ok) return maxRes;
        if (minRes.value > maxPages || maxRes.value > maxPages || minRes.value > maxRes.value) {
          return { ok: false, code: "memory_too_large", reason: `memory limits exceed ${maxPages} pages` };
        }
        definedMemory = true;
      }
      if (state.pos !== secEnd) return { ok: false, code: "corrupt_section", reason: "memory section trailing bytes" };
    }
    state.pos = secEnd;
  }
  return { ok: true };
}

function validateTic80Pure(bytes) {
  let offset = 0;
  let hasCodeChunk = false;
  while (offset < bytes.length) {
    if (offset + 4 > bytes.length) {
      return { ok: false, code: "truncated_chunk_header", reason: `truncated chunk header at byte ${offset}` };
    }
    const type = bytes[offset] & 0x1f;
    const size = bytes[offset + 1] | (bytes[offset + 2] << 8);
    offset += 4;
    if (offset + size > bytes.length) {
      return { ok: false, code: "truncated_chunk_payload", reason: `chunk type ${type} exceeds cartridge length` };
    }
    if (type === 16) {
      return { ok: false, code: "unsupported_compression", reason: "TIC-80 CODE_ZIP (chunk 16) is not supported" };
    }
    if (type === 5) hasCodeChunk = true;
    offset += size;
  }
  if (!hasCodeChunk) {
    return { ok: false, code: "missing_code_chunk", reason: "TIC-80 cartridge contains no CODE chunk (type 5)" };
  }
  return { ok: true };
}

function validatePico8Pure(bytes) {
  const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes).replace(/^\uFEFF/, "");
  const lines = text.split(/\r?\n/);
  const firstLine = (lines[0] || "").trim().toLowerCase();
  if (!firstLine.startsWith("pico-8 cartridge")) {
    return { ok: false, code: "invalid_header", reason: "missing 'pico-8 cartridge' header" };
  }
  const secondLine = (lines[1] || "").trim().toLowerCase();
  if (!/^version\s+\d+\s*$/.test(secondLine)) {
    return { ok: false, code: "invalid_header", reason: "missing 'version <n>' line in .p8 header" };
  }
  const knownSections = new Set(["__lua__", "__gfx__", "__gff__", "__map__", "__sfx__", "__music__", "__label__"]);
  const sections = new Map();
  let current = null;
  for (let i = 2; i < lines.length; i += 1) {
    const trimmed = lines[i].trim();
    if (knownSections.has(trimmed)) {
      current = trimmed;
      if (!sections.has(current)) sections.set(current, []);
      continue;
    }
    if (current) sections.get(current).push(lines[i]);
  }
  const hexRules = [
    ["__gfx__", 128, 128],
    ["__gff__", 2, 256],
    ["__map__", 32, 256],
    ["__label__", 128, 128],
  ];
  for (const [sec, maxRows, maxCols] of hexRules) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r += 1) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (r >= maxRows || ln.length > maxCols || !/^[0-9a-fA-F]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }
  for (const sec of ["__sfx__", "__music__"]) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r += 1) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (!/^[0-9a-fA-F\s]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }
  const luaSrc = (sections.get("__lua__") || []).join("\n");
  if (/^\s*#include\b/m.test(luaSrc)) {
    return { ok: false, code: "unsupported_multicart", reason: "#include multi-cart references are not supported" };
  }
  return { ok: true };
}

function validateLiko12Pure(bytes) {
  for (let i = 0; i < bytes.length; i += 1) {
    if (bytes[i] === 0x00) return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
    if (bytes[i] === 0x1b && i + 2 < bytes.length && (
      (bytes[i + 1] === 0x4c && bytes[i + 2] === 0x4a) ||
      (i + 3 < bytes.length && bytes[i + 1] === 0x4c && bytes[i + 2] === 0x75 && bytes[i + 3] === 0x61)
    )) {
      return { ok: false, code: "bytecode_forbidden", reason: "binary Lua/LuaJIT bytecode is forbidden" };
    }
  }
  let text;
  try {
    text = utf8Decode.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LIKO-12 disk is not valid UTF-8" };
  }
  const lines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  const headerMatch = (lines[0] || "").match(/^LK12;(OSData|OSGame);(.*)$/);
  if (!headerMatch) {
    return { ok: false, code: "invalid_magic", reason: "missing LK12;OSData; or LK12;OSGame; header" };
  }
  const hasUnsafePath = (s) => s.includes("..") || s.includes("/") || s.includes("\\") || /[\x00-\x1f\x7f]/.test(s);
  for (const part of headerMatch[2].split(";").filter(Boolean)) {
    const eq = part.indexOf("=");
    if (eq > 0) {
      if (hasUnsafePath(part.slice(0, eq).trim()) || hasUnsafePath(part.slice(eq + 1).trim())) {
        return { ok: false, code: "path_traversal", reason: `unsafe metadata '${part}' in LK12 header` };
      }
    } else if (hasUnsafePath(part)) {
      return { ok: false, code: "path_traversal", reason: `unsafe header field '${part}'` };
    }
  }
  const sections = new Map();
  let curSection = null;
  let curLines = [];
  for (let i = 1; i < lines.length; i += 1) {
    const secMatch = lines[i].match(/^___(.*)___([ \t]*)$/);
    if (secMatch) {
      const name = secMatch[1];
      if (hasUnsafePath(name)) return { ok: false, code: "path_traversal", reason: `unsafe section name '${name}'` };
      if (secMatch[2].length > 0 || name === "" || name === "." || !/^[a-zA-Z0-9_.-]+$/.test(name)) {
        return { ok: false, code: "invalid_section", reason: `invalid section name '${name}'` };
      }
      if (curSection !== null) sections.set(curSection, curLines.join("\n"));
      if (sections.has(name) || curSection === name) {
        return { ok: false, code: "duplicate_section", reason: `duplicate section '${name}'` };
      }
      if (sections.size >= 32) return { ok: false, code: "too_many_sections", reason: "too many LIKO-12 sections" };
      curSection = name;
      curLines = [];
      continue;
    }
    if (curSection !== null) curLines.push(lines[i]);
  }
  if (curSection !== null) sections.set(curSection, curLines.join("\n"));
  if (!(sections.get("luacode") ?? "").trim()) {
    return { ok: false, code: "missing_luacode", reason: "LIKO-12 disk missing ___luacode___ section" };
  }
  return { ok: true };
}

function validatePyxelPure(bytes) {
  if (bytes.length < 22) return { ok: false, code: "corrupt_zip", reason: "file too short to be a valid ZIP archive" };
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const minEocdPos = Math.max(0, bytes.length - 22 - 65535);
  let eocdPos = -1;
  let totalEntries = 0;
  let cdSize = 0;
  let cdOffset = 0;
  for (let i = bytes.length - 22; i >= minEocdPos; i -= 1) {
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
      return { ok: false, code: "unsupported_zip", reason: "multi-disk ZIP archives are rejected" };
    }
    if (cTotalEntries === 0xffff || cCdSize === 0xffffffff || cCdOffset === 0xffffffff) {
      return { ok: false, code: "unsupported_zip", reason: "ZIP64 archives are rejected" };
    }
    if (cTotalEntries === 0) return { ok: false, code: "empty_zip", reason: "ZIP archive contains no entries" };
    if (cTotalEntries > 256) return { ok: false, code: "too_many_entries", reason: "ZIP archive exceeds 256 entries" };
    if (cCdOffset + cCdSize > i || cCdOffset + 46 > i || view.getUint32(cCdOffset, true) !== 0x02014b50) {
      return { ok: false, code: "corrupt_zip", reason: "invalid central directory offset/signature" };
    }
    eocdPos = i;
    totalEntries = cTotalEntries;
    cdSize = cCdSize;
    cdOffset = cCdOffset;
    break;
  }
  if (eocdPos < 0) return { ok: false, code: "corrupt_zip", reason: "missing ZIP End of Central Directory record" };

  let cursor = cdOffset;
  let totalUncompressed = 0;
  let hasPythonOrStartup = false;
  const seenLower = new Set();
  const exactPaths = new Set();
  let startupCheck = null;

  const inflateDeflateBounded = (src, maxOutBytes) => {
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
    const buildHuff = (lengths) => {
      let maxLen = 0;
      for (let k = 0; k < lengths.length; k += 1) if (lengths[k] > maxLen) maxLen = lengths[k];
      if (maxLen === 0) return { maxLen: 0, counts: new Int32Array(1), symbols: new Int32Array(0) };
      if (maxLen > 15) return null;
      const counts = new Int32Array(maxLen + 1);
      for (let k = 0; k < lengths.length; k += 1) if (lengths[k] > 0) counts[lengths[k]] += 1;
      let left = 1;
      for (let l = 1; l <= maxLen; l += 1) {
        left = (left << 1) - counts[l];
        if (left < 0) return null;
      }
      const offsets = new Int32Array(maxLen + 1);
      for (let l = 1; l < maxLen; l += 1) offsets[l + 1] = offsets[l] + counts[l];
      const symbols = new Int32Array(lengths.length);
      for (let sym = 0; sym < lengths.length; sym += 1) {
        const l = lengths[sym];
        if (l > 0) symbols[offsets[l]++] = sym;
      }
      return { maxLen, counts, symbols };
    };
    const fixedLitArr = new Uint8Array(288);
    for (let k = 0; k <= 143; k += 1) fixedLitArr[k] = 8;
    for (let k = 144; k <= 255; k += 1) fixedLitArr[k] = 9;
    for (let k = 256; k <= 279; k += 1) fixedLitArr[k] = 7;
    for (let k = 280; k <= 287; k += 1) fixedLitArr[k] = 8;
    const fixedLit = buildHuff(fixedLitArr);
    const fixedDistArr = new Uint8Array(32);
    fixedDistArr.fill(5);
    const fixedDist = buildHuff(fixedDistArr);

    let bytePos = 0;
    let bitBuf = 0;
    let bitLen = 0;
    const readBits = (n) => {
      if (n === 0) return 0;
      while (bitLen < n) {
        if (bytePos >= src.length) return -1;
        bitBuf |= src[bytePos++] << bitLen;
        bitLen += 8;
      }
      const val = bitBuf & ((1 << n) - 1);
      bitBuf >>>= n;
      bitLen -= n;
      return val;
    };
    const decodeSym = (huff) => {
      if (!huff || huff.maxLen === 0) return -1;
      let code = 0;
      let first = 0;
      let index = 0;
      for (let l = 1; l <= huff.maxLen; l += 1) {
        const b = readBits(1);
        if (b < 0) return -1;
        code |= b;
        const count = huff.counts[l];
        if (code - count < first) return huff.symbols[index + (code - first)];
        index += count;
        first = (first + count) << 1;
        code <<= 1;
      }
      return -1;
    };

    const out = [];
    let bfinal = 0;
    let blocks = 0;
    while (!bfinal) {
      if (++blocks > 64) return { ok: false, code: "zip_bomb", reason: "excessive deflate blocks in .pyxapp_startup_script" };
      bfinal = readBits(1);
      const btype = readBits(2);
      if (bfinal < 0 || btype < 0) return { ok: false, code: "corrupt_zip", reason: "truncated deflate stream" };
      if (btype === 0) {
        const drop = bitLen & 7;
        bitBuf >>>= drop;
        bitLen -= drop;
        if (bitLen > 0) {
          bytePos -= bitLen >> 3;
          bitBuf = 0;
          bitLen = 0;
        }
        if (bytePos + 4 > src.length) return { ok: false, code: "corrupt_zip", reason: "truncated stored deflate block" };
        const len = src[bytePos] | (src[bytePos + 1] << 8);
        const nlen = src[bytePos + 2] | (src[bytePos + 3] << 8);
        bytePos += 4;
        if ((len ^ 0xffff) !== nlen || bytePos + len > src.length) {
          return { ok: false, code: "corrupt_zip", reason: "corrupt stored deflate block" };
        }
        if (out.length + len > maxOutBytes) return { ok: false, code: "zip_bomb", reason: ".pyxapp_startup_script exceeds size limit" };
        for (let k = 0; k < len; k += 1) out.push(src[bytePos++]);
      } else if (btype === 1 || btype === 2) {
        let litHuff = fixedLit;
        let distHuff = fixedDist;
        if (btype === 2) {
          const hlit = readBits(5) + 257;
          const hdist = readBits(5) + 1;
          const hclen = readBits(4) + 4;
          if (hlit > 286 || hdist > 30 || hclen < 4) return { ok: false, code: "corrupt_zip", reason: "invalid dynamic Huffman header" };
          const clLengths = new Uint8Array(19);
          for (let k = 0; k < hclen; k += 1) {
            const v = readBits(3);
            if (v < 0) return { ok: false, code: "corrupt_zip", reason: "truncated dynamic Huffman table" };
            clLengths[CL_ORDER[k]] = v;
          }
          const clHuff = buildHuff(clLengths);
          if (!clHuff) return { ok: false, code: "corrupt_zip", reason: "invalid code-length Huffman tree" };
          const totalCodes = hlit + hdist;
          const lengths = new Uint8Array(totalCodes);
          let idx = 0;
          while (idx < totalCodes) {
            const sym = decodeSym(clHuff);
            if (sym < 0) return { ok: false, code: "corrupt_zip", reason: "invalid code-length symbol" };
            if (sym < 16) {
              lengths[idx++] = sym;
            } else if (sym === 16) {
              const rep = readBits(2) + 3;
              if (idx === 0 || rep < 3 || idx + rep > totalCodes) return { ok: false, code: "corrupt_zip", reason: "invalid repeat length" };
              const prev = lengths[idx - 1];
              for (let k = 0; k < rep; k += 1) lengths[idx++] = prev;
            } else if (sym === 17) {
              const rep = readBits(3) + 3;
              if (rep < 3 || idx + rep > totalCodes) return { ok: false, code: "corrupt_zip", reason: "invalid zero repeat" };
              idx += rep;
            } else if (sym === 18) {
              const rep = readBits(7) + 11;
              if (rep < 11 || idx + rep > totalCodes) return { ok: false, code: "corrupt_zip", reason: "invalid long zero repeat" };
              idx += rep;
            } else {
              return { ok: false, code: "corrupt_zip", reason: "invalid code-length symbol" };
            }
          }
          litHuff = buildHuff(lengths.subarray(0, hlit));
          distHuff = buildHuff(lengths.subarray(hlit));
          if (!litHuff || !distHuff) return { ok: false, code: "corrupt_zip", reason: "invalid dynamic Huffman tree" };
        }
        while (true) {
          const sym = decodeSym(litHuff);
          if (sym < 0) return { ok: false, code: "corrupt_zip", reason: "invalid Huffman symbol" };
          if (sym < 256) {
            if (out.length + 1 > maxOutBytes) return { ok: false, code: "zip_bomb", reason: ".pyxapp_startup_script exceeds size limit" };
            out.push(sym);
          } else if (sym === 256) {
            break;
          } else if (sym <= 285) {
            const li = sym - 257;
            const extraLen = readBits(LENGTH_EXTRA[li]);
            const dsym = decodeSym(distHuff);
            if (extraLen < 0 || dsym < 0 || dsym >= 30) return { ok: false, code: "corrupt_zip", reason: "invalid distance symbol" };
            const extraDist = readBits(DIST_EXTRA[dsym]);
            if (extraDist < 0) return { ok: false, code: "corrupt_zip", reason: "truncated distance bits" };
            const length = LENGTH_BASE[li] + extraLen;
            const dist = DIST_BASE[dsym] + extraDist;
            if (dist <= 0 || dist > out.length) return { ok: false, code: "corrupt_zip", reason: "distance exceeds output window" };
            if (out.length + length > maxOutBytes) return { ok: false, code: "zip_bomb", reason: ".pyxapp_startup_script exceeds size limit" };
            for (let k = 0; k < length; k += 1) out.push(out[out.length - dist]);
          } else {
            return { ok: false, code: "corrupt_zip", reason: "invalid literal/length symbol" };
          }
        }
      } else {
        return { ok: false, code: "corrupt_zip", reason: "reserved deflate block type" };
      }
    }
    return { ok: true, bytes: Uint8Array.from(out) };
  };

  for (let i = 0; i < totalEntries; i += 1) {
    if (cursor + 46 > cdOffset + cdSize || view.getUint32(cursor, true) !== 0x02014b50) {
      return { ok: false, code: "corrupt_zip", reason: "corrupt central directory header" };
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
    if (headerEnd > cdOffset + cdSize) return { ok: false, code: "corrupt_zip", reason: "central directory entry exceeds bounds" };
    if (diskStart !== 0 || (gpFlag & 0x0009) !== 0) return { ok: false, code: "unsupported_zip", reason: "unsupported ZIP flags" };
    if (method !== 0 && method !== 8) return { ok: false, code: "unsupported_compression", reason: `unsupported ZIP method ${method}` };
    if (((verMadeBy >> 8) & 0xff) === 3 && ((extAttr >>> 16) & 0o170000) === 0o120000) {
      return { ok: false, code: "symlink_forbidden", reason: "ZIP symlink entry rejected" };
    }
    let entryName;
    try {
      entryName = utf8Decode.decode(bytes.subarray(cursor + 46, cursor + 46 + nameLen));
    } catch {
      return { ok: false, code: "path_traversal", reason: "entry filename is not valid UTF-8" };
    }
    const trimmedName = entryName.replace(/\/+$/, "");
    if (trimmedName && !isSafeSourcePath(trimmedName)) {
      return { ok: false, code: "path_traversal", reason: `unsafe ZIP entry path '${entryName}'` };
    }
    const lowerKey = trimmedName.toLowerCase();
    if (seenLower.has(lowerKey)) return { ok: false, code: "duplicate_entry", reason: `duplicate ZIP entry '${entryName}'` };
    seenLower.add(lowerKey);
    if (!entryName.endsWith("/") && trimmedName) {
      exactPaths.add(trimmedName);
    }
    const startupPrefix = getPyxelStartupPrefix(trimmedName);
    const isStartupEntry =
      startupPrefix !== null ||
      lowerKey === ".pyxapp_startup_script" ||
      (lowerKey.endsWith("/.pyxapp_startup_script") &&
        lowerKey.indexOf("/") + 1 + ".pyxapp_startup_script".length === lowerKey.length);
    if (isStartupEntry || lowerKey.endsWith(".py")) hasPythonOrStartup = true;

    if (localOffset + 30 > cdOffset || view.getUint32(localOffset, true) !== 0x04034b50) {
      return { ok: false, code: "corrupt_zip", reason: "invalid local file header" };
    }
    const localMethod = view.getUint16(localOffset + 8, true);
    const localCrc = view.getUint32(localOffset + 14, true);
    const localCompSize = view.getUint32(localOffset + 18, true);
    const localUncompSize = view.getUint32(localOffset + 22, true);
    const localNameLen = view.getUint16(localOffset + 26, true);
    const localExtraLen = view.getUint16(localOffset + 28, true);
    const dataStart = localOffset + 30 + localNameLen + localExtraLen;
    const dataEnd = dataStart + compSize;
    if (dataEnd > cdOffset || localMethod !== method || localCrc !== crcExpected || localCompSize !== compSize || localUncompSize !== uncompSize || localNameLen !== nameLen) {
      return { ok: false, code: "header_mismatch", reason: `local/central header mismatch for '${entryName}'` };
    }
    let startupBytes = null;
    if (method === 0) {
      const entryData = bytes.subarray(dataStart, dataEnd);
      const actualCrc = crc32(entryData);
      if (actualCrc !== crcExpected) {
        return { ok: false, code: "corrupt_zip", reason: `CRC-32 mismatch for '${entryName}'` };
      }
      if (isStartupEntry) startupBytes = entryData;
    } else if (isStartupEntry) {
      if (uncompSize > 4096) {
        return { ok: false, code: "invalid_entry_script", reason: ".pyxapp_startup_script exceeds 4096 bytes" };
      }
      const inflated = inflateDeflateBounded(bytes.subarray(dataStart, dataEnd), 4096);
      if (!inflated.ok) return inflated;
      if (inflated.bytes.length !== uncompSize) {
        return { ok: false, code: "corrupt_zip", reason: `uncompressed size mismatch for '${entryName}'` };
      }
      if (crc32(inflated.bytes) !== crcExpected) {
        return { ok: false, code: "corrupt_zip", reason: `CRC-32 mismatch for '${entryName}'` };
      }
      startupBytes = inflated.bytes;
    }
    if (isStartupEntry && startupBytes !== null) {
      const parsed = parsePyxelStartupScript(startupBytes);
      if (!parsed.ok) return parsed;
      const effectivePrefix =
        startupPrefix !== null
          ? startupPrefix
          : trimmedName.includes("/")
            ? trimmedName.slice(0, trimmedName.indexOf("/") + 1)
            : "";
      const fullTarget = effectivePrefix + parsed.target;
      if (fullTarget.length > 256) {
        return { ok: false, code: "invalid_entry_script", reason: `unsafe .pyxapp_startup_script target '${fullTarget}'` };
      }
      if (!startupCheck) {
        startupCheck = { fullTarget };
      }
    }
    totalUncompressed += uncompSize;
    if (totalUncompressed > 4 * 1024 * 1024) return { ok: false, code: "zip_bomb", reason: "ZIP uncompressed size exceeds 4 MiB" };
    cursor = headerEnd;
  }
  if (!hasPythonOrStartup) {
    return { ok: false, code: "missing_startup_script", reason: "Pyxel archive contains no .py or .pyxapp_startup_script entry" };
  }
  if (startupCheck && !exactPaths.has(startupCheck.fullTarget)) {
    return {
      ok: false,
      code: "missing_entry_script",
      reason: `.pyxapp_startup_script target '${startupCheck.fullTarget}' not found in archive`,
    };
  }
  return { ok: true };
}

function validateLowresNxPure(bytes) {
  for (let i = 0; i < bytes.length; i += 1) {
    if (bytes[i] === 0x00) return { ok: false, code: "binary_or_null", reason: "LowRes NX program contains null byte" };
  }
  let text;
  try {
    text = utf8Decode.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LowRes NX program is not valid UTF-8" };
  }
  const lines = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n");
  if (lines.length > 4096) return { ok: false, code: "too_many_lines", reason: "LowRes NX program exceeds 4096 lines" };
  let hasStmt = false;
  const blockStack = [];
  for (let idx = 0; idx < lines.length; idx += 1) {
    // Strip string literals and comments for control-flow scanning
    const stripped = lines[idx]
      .replace(/"(?:[^"\\]|\\.)*"/g, '""')
      .replace(/'.*$/, "")
      .trim();
    if (!stripped || /^REM\b/i.test(stripped)) continue;
    const afterLabel = stripped.replace(/^[A-Za-z0-9_]+:\s*/, "").trim();
    if (!afterLabel) continue;
    hasStmt = true;
    const upper = afterLabel.toUpperCase();
    if (/^IF\b.*\bTHEN\s*$/.test(upper)) {
      blockStack.push("IF");
    } else if (/^END\s+IF\b|^ENDIF\b/.test(upper)) {
      if (blockStack.pop() !== "IF") {
        return { ok: false, code: "unmatched_block", reason: `unmatched END IF at line ${idx + 1}` };
      }
    } else if (/^FOR\b/.test(upper)) {
      blockStack.push("FOR");
    } else if (/^NEXT\b/.test(upper)) {
      if (blockStack.pop() !== "FOR") {
        return { ok: false, code: "unmatched_block", reason: `unmatched NEXT at line ${idx + 1}` };
      }
    } else if (/^WHILE\b/.test(upper)) {
      blockStack.push("WHILE");
    } else if (/^WEND\b/.test(upper)) {
      if (blockStack.pop() !== "WHILE") {
        return { ok: false, code: "unmatched_block", reason: `unmatched WEND at line ${idx + 1}` };
      }
    } else if (/^REPEAT\b/.test(upper)) {
      blockStack.push("REPEAT");
    } else if (/^UNTIL\b/.test(upper)) {
      if (blockStack.pop() !== "REPEAT") {
        return { ok: false, code: "unmatched_block", reason: `unmatched UNTIL at line ${idx + 1}` };
      }
    } else if (/^DO\b/.test(upper)) {
      blockStack.push("DO");
    } else if (/^LOOP\b/.test(upper)) {
      if (blockStack.pop() !== "DO") {
        return { ok: false, code: "unmatched_block", reason: `unmatched LOOP at line ${idx + 1}` };
      }
    } else if (/^SUB\b/.test(upper)) {
      blockStack.push("SUB");
    } else if (/^END\s+SUB\b/.test(upper)) {
      if (blockStack.pop() !== "SUB") {
        return { ok: false, code: "unmatched_block", reason: `unmatched END SUB at line ${idx + 1}` };
      }
    }
  }
  if (!hasStmt) return { ok: false, code: "empty_program", reason: "LowRes NX program has no executable statements" };
  if (blockStack.length > 0) {
    return { ok: false, code: "unclosed_block", reason: `unclosed ${blockStack[blockStack.length - 1]} block in LowRes NX program` };
  }
  return { ok: true };
}

function validateVircon32Pure(bytes) {
  if (bytes.length < V32_HEADER_SIZE) {
    return { ok: false, code: "truncated_header", reason: `V32 header requires ${V32_HEADER_SIZE} bytes` };
  }
  if (asciiAt(bytes, 0, 8) !== V32_MAGIC) {
    return { ok: false, code: "bad_magic", reason: "missing V32-CART magic header" };
  }
  const version = readU32LE(bytes, 0x08);
  if (version !== V32_SUPPORTED_VERSION) {
    return { ok: false, code: "unsupported_version", reason: `unsupported V32-CART version ${version}` };
  }
  const numTextures = readU32LE(bytes, 0x50);
  const numSounds = readU32LE(bytes, 0x54);
  if (numTextures > V32_MAX_TEXTURES || numSounds > V32_MAX_SOUNDS) {
    return { ok: false, code: "invalid_section_count", reason: "texture/sound count exceeds limits" };
  }
  const progOff = readU32LE(bytes, 0x58);
  const progSize = readU32LE(bytes, 0x5c);
  const texOff = readU32LE(bytes, 0x60);
  const texSize = readU32LE(bytes, 0x64);
  const sndOff = readU32LE(bytes, 0x68);
  const sndSize = readU32LE(bytes, 0x6c);
  if (progSize === 0) return { ok: false, code: "empty_program", reason: "program ROM section is empty" };
  if (progSize > V32_MAX_PROGRAM_BYTES || texSize > V32_MAX_TEXTURE_BYTES || sndSize > V32_MAX_SOUND_BYTES) {
    return { ok: false, code: "section_too_large", reason: "Vircon32 section exceeds limit" };
  }
  if ((progSize & 7) !== 0) return { ok: false, code: "misaligned_section", reason: "program ROM size must be a multiple of 8 bytes" };
  const validRange = (off, sz) => sz === 0 || (off >= V32_HEADER_SIZE && off + sz <= bytes.length);
  if (!validRange(progOff, progSize) || !validRange(texOff, texSize) || !validRange(sndOff, sndSize)) {
    return { ok: false, code: "oob_section", reason: "Vircon32 section out of bounds" };
  }
  const overlaps = (aOff, aSz, bOff, bSz) => aSz > 0 && bSz > 0 && aOff < bOff + bSz && bOff < aOff + aSz;
  if (overlaps(progOff, progSize, texOff, texSize) || overlaps(progOff, progSize, sndOff, sndSize) || overlaps(texOff, texSize, sndOff, sndSize)) {
    return { ok: false, code: "overlapping_sections", reason: "cartridge sections overlap" };
  }
  return { ok: true };
}

function validateZztPure(bytes) {
  if (bytes.length < ZZT_HEADER_SIZE) return { ok: false, code: "truncated_header", reason: `ZZT header requires ${ZZT_HEADER_SIZE} bytes` };
  const worldType = readI16LE(bytes, 0);
  if (worldType !== -1) return { ok: false, code: "bad_magic", reason: `expected classic ZZT worldType -1, got ${worldType}` };
  const numBoardsMinus1 = readI16LE(bytes, 2);
  const totalBoards = numBoardsMinus1 + 1;
  if (numBoardsMinus1 < 0 || totalBoards > ZZT_MAX_BOARDS) {
    return { ok: false, code: "invalid_board_count", reason: `board count ${totalBoards} out of range` };
  }
  let cursor = ZZT_HEADER_SIZE;
  for (let b = 0; b < totalBoards; b += 1) {
    if (cursor + 2 > bytes.length) return { ok: false, code: "truncated_board", reason: `missing size prefix for board ${b}` };
    const boardSize = readU16LE(bytes, cursor);
    cursor += 2;
    if (boardSize === 0 || boardSize > bytes.length - cursor) {
      return { ok: false, code: "oob_board", reason: `board ${b} size ${boardSize} exceeds EOF` };
    }
    const boardEnd = cursor + boardSize;
    let p = cursor;
    if (p + 51 > boardEnd) return { ok: false, code: "truncated_board", reason: `board ${b} header truncated` };
    p += 51;
    let tileIdx = 0;
    while (tileIdx < ZZT_TILES_PER_BOARD) {
      if (p + 3 > boardEnd) return { ok: false, code: "truncated_rle", reason: `board ${b} RLE truncated` };
      const count = bytes[p] === 0 ? 256 : bytes[p];
      p += 3;
      if (count > ZZT_TILES_PER_BOARD - tileIdx) return { ok: false, code: "rle_bomb", reason: `board ${b} RLE overflow` };
      tileIdx += count;
    }
    if (p + 88 > boardEnd) return { ok: false, code: "truncated_board", reason: `board ${b} properties truncated` };
    const numStatsMinus1 = readI16LE(bytes, p + 86);
    p += 88;
    const totalStats = numStatsMinus1 + 1;
    if (numStatsMinus1 < 0 || totalStats > ZZT_MAX_STATS) {
      return { ok: false, code: "invalid_stat_count", reason: `board ${b} stat count ${totalStats} out of range` };
    }
    for (let s = 0; s < totalStats; s += 1) {
      if (p + 33 > boardEnd) return { ok: false, code: "truncated_stat", reason: `board ${b} stat ${s} truncated` };
      const codeLen = readI16LE(bytes, p + 23);
      p += 33;
      if (codeLen > ZZT_MAX_CODE_BYTES) return { ok: false, code: "code_too_large", reason: `board ${b} stat ${s} code too large` };
      if (codeLen > 0) {
        if (p + codeLen > boardEnd) return { ok: false, code: "truncated_stat", reason: `board ${b} stat ${s} code truncated` };
        p += codeLen;
      }
    }
    cursor = boardEnd;
  }
  return { ok: true };
}

function validateMakeCodeArcadePure(bytes) {
  let text;
  try {
    text = utf8Decode.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "arcade bundle must be valid UTF-8 JSON" };
  }
  const scan = preflightArcadeJsonScan(text, ARCADE_MAX_DEPTH);
  if (!scan.ok) return scan;

  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return { ok: false, code: "invalid_json", reason: "arcade bundle JSON parse failed" };
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return { ok: false, code: "invalid_schema", reason: "arcade bundle root must be an object" };
  }
  const recCheck = validateArcadeNoDangerousRecursive(data, 0);
  if (!recCheck.ok) return recCheck;

  for (const key of Object.keys(data)) {
    if (ARCADE_FORBIDDEN_TOP_KEYS.has(key.toLowerCase())) {
      return { ok: false, code: "forbidden_field", reason: `forbidden offline bundle field '${key}'` };
    }
  }
  if (data.schema !== "id.arcade-bundle/v1") {
    return { ok: false, code: "schema_mismatch", reason: `expected schema 'id.arcade-bundle/v1', got '${String(data.schema)}'` };
  }
  if (typeof data.title !== "string" || !data.title.trim() || data.title.length > 64) {
    return { ok: false, code: "invalid_title", reason: "bundle title must be 1..64 chars" };
  }
  const spritesInput = "sprites" in data ? data.sprites : {};
  const sprRes = validateArcadeSpriteMap(spritesInput);
  if (!sprRes.ok) return sprRes;

  if (!Array.isArray(data.onStart) || !Array.isArray(data.onUpdate)) {
    return { ok: false, code: "invalid_program", reason: "bundle must provide onStart and onUpdate arrays" };
  }
  if (data.functions && typeof data.functions === "object" && !Array.isArray(data.functions)) {
    for (const [k, v] of Object.entries(data.functions)) {
      if (!Array.isArray(v)) {
        return { ok: false, code: "invalid_program", reason: `function '${k}' must be a command array` };
      }
    }
  }
  const exprCheck = validateArcadeBundleExprDepth(data);
  if (!exprCheck.ok) return exprCheck;

  return { ok: true };
}

function validateZmachinePure(bytes) {
  if (bytes.length < 64) return { ok: false, code: "truncated_header", reason: "Z-machine story shorter than 64-byte header" };
  const version = bytes[0];
  if (version !== 3 && version !== 5 && version !== 8) {
    return { ok: false, code: "unsupported_version", reason: `unsupported Z-machine version ${version}` };
  }
  const highMemBase = readU16BE(bytes, 0x04);
  const initialPc = readU16BE(bytes, 0x06);
  const dictAddr = readU16BE(bytes, 0x08);
  const objTableAddr = readU16BE(bytes, 0x0a);
  const globalsAddr = readU16BE(bytes, 0x0c);
  const staticMemBase = readU16BE(bytes, 0x0e);
  const abbrevAddr = readU16BE(bytes, 0x18);
  if (staticMemBase < 64 || staticMemBase > bytes.length) return { ok: false, code: "invalid_bounds", reason: "static memory base out of bounds" };
  if (highMemBase < staticMemBase || highMemBase > bytes.length) return { ok: false, code: "invalid_bounds", reason: "high memory base out of bounds" };
  if (initialPc < 64 || initialPc >= bytes.length) return { ok: false, code: "invalid_bounds", reason: "initial PC out of bounds" };
  if (dictAddr !== 0 && (dictAddr < 64 || dictAddr + 4 > bytes.length)) return { ok: false, code: "invalid_bounds", reason: "dictionary address out of bounds" };
  const minObjHeader = version === 3 ? 62 : 126;
  if (objTableAddr !== 0 && (objTableAddr < 64 || objTableAddr + minObjHeader > bytes.length)) return { ok: false, code: "invalid_bounds", reason: "object table out of bounds" };
  if (globalsAddr !== 0 && (globalsAddr < 64 || globalsAddr + 480 > staticMemBase)) return { ok: false, code: "invalid_bounds", reason: "globals table out of dynamic memory bounds" };
  if (abbrevAddr !== 0 && (abbrevAddr < 64 || abbrevAddr + 64 > bytes.length)) return { ok: false, code: "invalid_bounds", reason: "abbreviation table out of bounds" };
  return { ok: true };
}

function validateGlulxPure(bytes, maxRomBytes, maxMemoryBytes = 16 * 1024 * 1024) {
  if (bytes.length < 12) return { ok: false, code: "truncated_header", reason: "Glulx binary shorter than minimum header" };
  let story = bytes;
  if (asciiAt(bytes, 0, 4) === "FORM") {
    const declaredSize = readU32BE(bytes, 4);
    if (declaredSize < 4 || declaredSize + 8 > bytes.length || asciiAt(bytes, 8, 4) !== "IFRS") {
      return { ok: false, code: "invalid_blorb", reason: "invalid Blorb FORM/IFRS container" };
    }
    const end = declaredSize + 8;
    let pos = 12;
    let found = null;
    let chunksSeen = 0;
    while (pos + 8 <= end && chunksSeen < 1024) {
      const id = asciiAt(bytes, pos, 4);
      const len = readU32BE(bytes, pos + 4);
      const dataStart = pos + 8;
      const dataEnd = dataStart + len;
      if (dataEnd > end) return { ok: false, code: "invalid_blorb", reason: `Blorb chunk '${id}' exceeds FORM bounds` };
      if (id === "GLUL") {
        if (len > maxRomBytes) return { ok: false, code: "rom_too_large", reason: "Blorb GLUL chunk exceeds limit" };
        found = bytes.subarray(dataStart, dataEnd);
        break;
      }
      pos = dataEnd + (len & 1);
      chunksSeen += 1;
    }
    if (!found) return { ok: false, code: "missing_glul_chunk", reason: "Blorb container has no GLUL chunk" };
    story = found;
  }
  if (story.length < 36) return { ok: false, code: "truncated_header", reason: "Glulx header shorter than 36 bytes" };
  if (asciiAt(story, 0, 4) !== "Glul") return { ok: false, code: "bad_magic", reason: "Glulx magic bytes must be 'Glul'" };
  const major = readU32BE(story, 4) >>> 16;
  if (major !== 2 && major !== 3) return { ok: false, code: "unsupported_version", reason: `unsupported Glulx major version ${major}` };
  const ramStart = readU32BE(story, 8);
  const extStart = readU32BE(story, 12);
  const endMem = readU32BE(story, 16);
  const stackSize = readU32BE(story, 20);
  const startFunc = readU32BE(story, 24);
  if (ramStart < 256 || (ramStart & 0xff) !== 0) return { ok: false, code: "invalid_bounds", reason: "RAMSTART invalid" };
  if (extStart < ramStart || (extStart & 0xff) !== 0 || extStart > story.length) return { ok: false, code: "invalid_bounds", reason: "EXTSTART invalid" };
  if (endMem < extStart || (endMem & 0xff) !== 0 || endMem > maxMemoryBytes) return { ok: false, code: "invalid_bounds", reason: "ENDMEM invalid" };
  if (stackSize < 256 || (stackSize & 0xff) !== 0 || stackSize > maxMemoryBytes) return { ok: false, code: "invalid_bounds", reason: "STACKSIZE invalid" };
  if (startFunc < 36 || startFunc >= story.length) return { ok: false, code: "invalid_bounds", reason: "STARTFUNC out of bounds" };
  return { ok: true };
}

function validateNesPure(bytes, maxRomBytes) {
  if (bytes.length < 16) return { ok: false, code: "truncated_rom", reason: "iNES header requires 16 bytes" };
  if (bytes[0] !== 0x4e || bytes[1] !== 0x45 || bytes[2] !== 0x53 || bytes[3] !== 0x1a) {
    return { ok: false, code: "bad_magic", reason: "missing iNES 'NES\\x1A' header" };
  }
  const flags6 = bytes[6];
  const flags7 = bytes[7];
  const isNes2 = (flags7 & 0x0c) === 0x08;
  if ((flags6 & 0x04) !== 0) return { ok: false, code: "unsupported_trainer", reason: "512-byte iNES trainer is not supported" };
  if ((flags6 & 0x08) !== 0) return { ok: false, code: "unsupported_flags", reason: "4-screen mirroring flag is not supported" };
  if ((flags7 & 0x03) !== 0) return { ok: false, code: "unsupported_flags", reason: "VS/PlayChoice console flags are not supported" };
  let mapper = (flags6 >> 4) | (flags7 & 0xf0);
  if (isNes2) mapper |= (bytes[8] & 0x0f) << 8;
  if (!NES_SUPPORTED_MAPPERS.has(mapper)) return { ok: false, code: "unsupported_mapper", reason: `unsupported NES mapper ${mapper}` };
  let prgBytes;
  let chrBytes;
  if (isNes2) {
    const prgMsb = bytes[9] & 0x0f;
    if (prgMsb === 0x0f) {
      const exp = (bytes[4] >> 2) & 0x3f;
      if (exp > 19) return { ok: false, code: "nes2_unsupported_size", reason: "NES 2.0 PRG exponent exceeds safe limit" };
      prgBytes = (2 ** exp) * ((bytes[4] & 0x03) * 2 + 1);
    } else {
      prgBytes = ((prgMsb << 8) | bytes[4]) * 16384;
    }
    const chrMsb = (bytes[9] >> 4) & 0x0f;
    if (chrMsb === 0x0f) {
      const exp = (bytes[5] >> 2) & 0x3f;
      if (exp > 19) return { ok: false, code: "nes2_unsupported_size", reason: "NES 2.0 CHR exponent exceeds safe limit" };
      chrBytes = (2 ** exp) * ((bytes[5] & 0x03) * 2 + 1);
    } else {
      chrBytes = ((chrMsb << 8) | bytes[5]) * 8192;
    }
  } else {
    prgBytes = bytes[4] * 16384;
    chrBytes = bytes[5] * 8192;
  }
  if (prgBytes === 0 || prgBytes < 16384 || (prgBytes % 16384) !== 0) {
    return { ok: false, code: "truncated_rom", reason: `invalid PRG-ROM size ${prgBytes}` };
  }
  if (chrBytes !== 0 && (chrBytes % 8192) !== 0) {
    return { ok: false, code: "nes2_unsupported_size", reason: `invalid CHR-ROM size ${chrBytes}` };
  }
  if (prgBytes > maxRomBytes || chrBytes > maxRomBytes) return { ok: false, code: "rom_too_large", reason: "PRG/CHR exceeds limit" };
  if (16 + prgBytes + chrBytes > bytes.length) {
    return { ok: false, code: "truncated_rom", reason: `expected at least ${16 + prgBytes + chrBytes} bytes, got ${bytes.length}` };
  }
  return { ok: true };
}

function validateGbPure(bytes, profileId) {
  if (bytes.length < 32768) return { ok: false, code: "truncated_rom", reason: `ROM size ${bytes.length} is below 32768 bytes` };
  const declaredRomBytes = GB_ROM_SIZE_BYTES[bytes[0x0148]];
  if (!declaredRomBytes || declaredRomBytes !== bytes.length) {
    return { ok: false, code: "invalid_rom_size", reason: `ROM size code 0x${bytes[0x0148].toString(16)} does not match ${bytes.length}` };
  }
  if (GB_RAM_SIZE_BYTES[bytes[0x0149]] === undefined) {
    return { ok: false, code: "invalid_ram_size", reason: `unsupported RAM size code 0x${bytes[0x0149].toString(16)}` };
  }
  if (!GB_MAPPER_ALLOWLIST.has(bytes[0x0147])) {
    return { ok: false, code: "unsupported_mapper", reason: `unsupported cartridge type 0x${bytes[0x0147].toString(16)}` };
  }
  let x = 0;
  for (let i = 0x0134; i <= 0x014c; i += 1) x = (x - bytes[i] - 1) & 0xff;
  if (x !== bytes[0x014d]) {
    return { ok: false, code: "bad_header_checksum", reason: `header checksum mismatch: expected 0x${x.toString(16)}, got 0x${bytes[0x014d].toString(16)}` };
  }
  if (profileId === "dmg-homebrew" && bytes[0x0143] === 0xc0) {
    return { ok: false, code: "profile_mismatch", reason: "CGB-only ROM (0x0143=0xC0) is rejected by DMG profile" };
  }
  return { ok: true };
}

function validateGbaPure(bytes) {
  if (bytes.length < 192) return { ok: false, code: "truncated_rom", reason: `ROM size ${bytes.length} is smaller than 192-byte GBA header` };
  if (bytes[0xb2] !== 0x96) return { ok: false, code: "bad_fixed_byte", reason: `GBA header fixed byte at 0xB2 must be 0x96` };
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i += 1) chk = (chk - bytes[i]) & 0xff;
  chk = (chk - 0x19) & 0xff;
  if (chk !== bytes[0xbd]) return { ok: false, code: "bad_header_checksum", reason: "GBA complement checksum mismatch" };
  const entryWord = readU32LE(bytes, 0);
  if (((entryWord & 0xff000000) >>> 0) !== 0xea000000) {
    return { ok: false, code: "invalid_entry_branch", reason: "GBA entry word at 0x00 must be an unconditional ARM B instruction" };
  }
  const GBA_ROM_BASE = 0x08000000;
  const signedOff = (entryWord << 8) >> 6;
  const entryTarget = ((GBA_ROM_BASE + 8) + signedOff) >>> 0;
  if (entryTarget < GBA_ROM_BASE || entryTarget - GBA_ROM_BASE + 4 > bytes.length) {
    return { ok: false, code: "entry_out_of_bounds", reason: "GBA entry branch target outside loaded ROM" };
  }
  return { ok: true };
}

function validateDosPure(bytes) {
  if (bytes.length >= 2 && ((bytes[0] === 0x4d && bytes[1] === 0x5a) || (bytes[0] === 0x5a && bytes[1] === 0x4d))) {
    return { ok: false, code: "unsupported_mz_exe", reason: "DOS MZ/ZM EXE files are not supported; supply a flat .COM executable" };
  }
  if (
    bytes.length >= 4 &&
    ((bytes[0] === 0x7f && bytes[1] === 0x45 && bytes[2] === 0x4c && bytes[3] === 0x46) ||
      (bytes[0] === 0x00 && bytes[1] === 0x61 && bytes[2] === 0x73 && bytes[3] === 0x6d))
  ) {
    return { ok: false, code: "invalid_format", reason: "ELF and WebAssembly binaries are not valid DOS .COM executables" };
  }
  return { ok: true };
}

function validateSnesPure(bytes, maxRomBytes) {
  let romBytes = bytes;
  if (bytes.length >= 32768 + 512 && bytes.length % 1024 === 512) {
    romBytes = bytes.subarray(512);
  }
  if (romBytes.length < 32768) return { ok: false, code: "truncated_rom", reason: "SNES ROM smaller than 32 KiB minimum" };
  if (romBytes.length > maxRomBytes) return { ok: false, code: "rom_too_large", reason: "SNES ROM exceeds limit" };
  if (romBytes.length % 32768 !== 0) return { ok: false, code: "misaligned_rom", reason: "SNES ROM size is not a multiple of 32 KiB" };
  if ((romBytes[0x7fd5] & 0x01) !== 0) return { ok: false, code: "unsupported_hirom", reason: "only LoROM is supported" };
  const complement = romBytes[0x7fdc] | (romBytes[0x7fdd] << 8);
  const checksum = romBytes[0x7fde] | (romBytes[0x7fdf] << 8);
  if (((complement ^ checksum) & 0xffff) !== 0xffff) return { ok: false, code: "bad_checksum", reason: "SNES header checksum/complement mismatch" };
  const resetVector = romBytes[0x7ffc] | (romBytes[0x7ffd] << 8);
  if (resetVector < 0x8000) return { ok: false, code: "invalid_reset_vector", reason: "SNES reset vector must be in LoROM space $8000..$FFFF" };
  return { ok: true };
}

function validateGenesisPure(bytes) {
  if (bytes.length < 512) return { ok: false, code: "truncated_rom", reason: "ROM size smaller than 512-byte Genesis header" };
  if ((bytes.length & 1) !== 0) return { ok: false, code: "unaligned_rom", reason: "Genesis ROM size must be 16-bit word aligned" };
  const sig = asciiAt(bytes, 0x0100, 16);
  if (!GENESIS_CONSOLE_SIGNATURES.has(sig)) {
    return { ok: false, code: "bad_magic", reason: "Genesis header at 0x0100 must be 'SEGA MEGA DRIVE ' or 'SEGA GENESIS    '" };
  }
  const initialSsp = readU32BE(bytes, 0x0000);
  const initialPc = readU32BE(bytes, 0x0004);
  if ((initialSsp & 1) !== 0 || (initialPc & 1) !== 0 || initialPc < 0x0200 || initialPc >= bytes.length) {
    return { ok: false, code: "invalid_reset_vector", reason: "Invalid 68000 reset vector" };
  }
  const romStart = readU32BE(bytes, 0x01a0);
  const romEnd = readU32BE(bytes, 0x01a4);
  if (romStart !== 0 || romEnd < romStart) return { ok: false, code: "invalid_rom_bounds", reason: "Invalid Genesis ROM bounds" };
  return { ok: true };
}

function validatePsxPure(bytes) {
  const PSX_HEADER_BYTES = 2048;
  const PSX_RAM_BYTES = 2 * 1024 * 1024;
  if (bytes.length <= PSX_HEADER_BYTES) return { ok: false, code: "truncated_rom", reason: "PS-X EXE must exceed 2048-byte header" };
  if (asciiAt(bytes, 0, 8) !== "PS-X EXE") return { ok: false, code: "bad_magic", reason: "PS-X EXE header must begin with 'PS-X EXE'" };
  const initialPc = readU32LE(bytes, 0x10);
  const loadAddr = readU32LE(bytes, 0x18);
  const textSize = readU32LE(bytes, 0x1c);
  if ((initialPc & 3) !== 0 || initialPc < 0x80010000 || initialPc > 0x801ffffc) {
    return { ok: false, code: "invalid_entry_pc", reason: "PS-X EXE initial PC must be 4-byte aligned within KSEG0 RAM" };
  }
  if ((loadAddr & 3) !== 0 || loadAddr < 0x80010000 || loadAddr > 0x801ffffc) {
    return { ok: false, code: "invalid_load_addr", reason: "PS-X EXE load address must be 4-byte aligned within KSEG0 RAM" };
  }
  const ramOff = loadAddr & 0x1fffff;
  if (textSize === 0 || (textSize & 3) !== 0 || PSX_HEADER_BYTES + textSize > bytes.length || ramOff + textSize > PSX_RAM_BYTES) {
    return { ok: false, code: "invalid_text_size", reason: "PS-X EXE text_size is invalid or out of bounds" };
  }
  return { ok: true };
}

function validateN64Pure(bytes) {
  const N64_MIN_ROM_BYTES = 4096;
  const N64_RDRAM_BYTES = 4 * 1024 * 1024;
  if (bytes.length < N64_MIN_ROM_BYTES) return { ok: false, code: "truncated_rom", reason: `N64 .z64 ROM shorter than ${N64_MIN_ROM_BYTES} bytes` };
  if ((bytes.length & 3) !== 0) return { ok: false, code: "misaligned_rom", reason: "N64 .z64 ROM length must be 32-bit word aligned" };
  const b0 = bytes[0], b1 = bytes[1], b2 = bytes[2], b3 = bytes[3];
  if ((b0 === 0x37 && b1 === 0x80 && b2 === 0x40 && b3 === 0x12) || (b0 === 0x40 && b1 === 0x12 && b2 === 0x37 && b3 === 0x80)) {
    return { ok: false, code: "unsupported_byte_order", reason: "Only big-endian .z64 ROMs (0x80371240) are supported" };
  }
  if (b0 !== 0x80 || b1 !== 0x37 || b2 !== 0x12 || b3 !== 0x40) {
    return { ok: false, code: "bad_magic", reason: "Invalid .z64 magic header (expected 0x80371240)" };
  }
  const entryPoint = readU32BE(bytes, 8);
  if ((entryPoint & 3) !== 0 || entryPoint < 0x80000400 || entryPoint > 0x803ffffc) {
    return { ok: false, code: "invalid_entry_point", reason: "N64 entry point must be 4-byte aligned in KSEG0 RDRAM" };
  }
  const entryPhys = entryPoint & 0x003fffff;
  if (entryPhys + (bytes.length - N64_MIN_ROM_BYTES) > N64_RDRAM_BYTES) {
    return { ok: false, code: "invalid_entry_point", reason: "ROM payload at entry point overflows 4 MiB RDRAM" };
  }
  return { ok: true };
}

export function validateCartridgeArtifact(systemId, bytes, opts = {}) {
  const info = getCartridgeCompilerInfo(systemId);
  if (!info) {
    return { ok: false, code: "unknown_system", reason: `Unknown cartridge system '${String(systemId)}'` };
  }
  if (!(bytes instanceof Uint8Array)) {
    return { ok: false, code: "invalid_artifact_type", reason: "Artifact bytes must be a Uint8Array" };
  }
  if (bytes.byteLength === 0) {
    return { ok: false, code: "empty_artifact", reason: "Artifact bytes must not be empty" };
  }
  if (bytes.byteLength > info.maxRomBytes) {
    return {
      ok: false,
      code: "artifact_too_large",
      reason: `${systemId} artifact (${bytes.byteLength} B) exceeds maxRomBytes (${info.maxRomBytes} B)`,
    };
  }

  let res;
  switch (systemId) {
    case "wasm4":
      res = validateWasm4Pure(bytes);
      break;
    case "microw8":
      res = validateMicrow8Pure(bytes);
      break;
    case "chip8":
    case "superchip":
    case "xochip":
      res = { ok: true };
      break;
    case "tic80":
      res = validateTic80Pure(bytes);
      break;
    case "pico8":
      res = validatePico8Pure(bytes);
      break;
    case "liko12":
      res = validateLiko12Pure(bytes);
      break;
    case "pyxel":
      res = validatePyxelPure(bytes);
      break;
    case "lowres-nx":
      res = validateLowresNxPure(bytes);
      break;
    case "uxn":
      res = { ok: true };
      break;
    case "vircon32":
      res = validateVircon32Pure(bytes);
      break;
    case "zzt":
      res = validateZztPure(bytes);
      break;
    case "makecode-arcade":
      res = validateMakeCodeArcadePure(bytes);
      break;
    case "zmachine":
      res = validateZmachinePure(bytes);
      break;
    case "glulx":
      res = validateGlulxPure(bytes, info.maxRomBytes);
      break;
    case "nes":
      res = validateNesPure(bytes, info.maxRomBytes);
      break;
    case "gb":
      res = validateGbPure(bytes, opts?.profileId || "dmg-homebrew");
      break;
    case "gbc":
      res = validateGbPure(bytes, opts?.profileId || "cgb-homebrew");
      break;
    case "gba":
      res = validateGbaPure(bytes);
      break;
    case "dos":
      res = validateDosPure(bytes);
      break;
    case "snes":
      res = validateSnesPure(bytes, info.maxRomBytes);
      break;
    case "genesis":
      res = validateGenesisPure(bytes);
      break;
    case "psx":
      res = validatePsxPure(bytes);
      break;
    case "n64":
      res = validateN64Pure(bytes);
      break;
    default:
      return { ok: false, code: "unknown_system", reason: `Unsupported system '${systemId}'` };
  }

  if (!res?.ok) {
    return {
      ok: false,
      code: res?.code || "validation_failed",
      reason: res?.reason || `${systemId} validation failed`,
    };
  }
  return {
    ok: true,
    systemId,
    profileId: info.profileId,
    digest: res.digest || sha256Hex(bytes),
    sizeBytes: bytes.byteLength,
  };
}

// ============================================================================
// Isolated-Builder Plan & Cryptographic Admission (id.source.build/v1)
// ============================================================================
export function prepareCartridgeIsolatedBuild(params) {
  if (!params || typeof params !== "object" || Array.isArray(params)) {
    return {
      ok: false,
      code: "invalid_request",
      reason: "prepareCartridgeIsolatedBuild requires an options object",
    };
  }
  const { systemId, files, entry = null, options = {}, service = null } = params;
  const info = getCartridgeCompilerInfo(systemId);
  if (!info) {
    return { ok: false, code: "unknown_system", reason: `Unknown cartridge system '${String(systemId)}'` };
  }
  const sysDesc = defaultRegistry.get(systemId);
  const normRes = normalizeFiles(files);
  if (!normRes.ok) return normRes;

  const entryRes = selectEntryFile(normRes.files, entry, info.acceptedSourceExtensions);
  if (!entryRes.ok) return entryRes;

  const inputs = normRes.files.map((f) => ({
    path: f.path,
    sha256: f.sha256,
    sizeBytes: f.sizeBytes,
  }));
  const sourceHash = sha256Hex(utf8Encode.encode(JSON.stringify(inputs)));
  const toolchain = info.toolchain || Object.freeze({
    id: `in-runtime-${systemId}`,
    languages: info.acceptedSourceExtensions,
    outputExtension: info.defaultExtension,
  });

  const isolation = {
    network: false,
    hostAccess: false,
    ...(service && typeof service.builder === "string" && HEX_64_RE.test(service.builder)
      ? { builder: service.builder }
      : {}),
    ...(service && typeof service.isolate === "string" && HEX_64_RE.test(service.isolate)
      ? { isolate: service.isolate }
      : {}),
  };

  const recipe = {
    schema: SOURCE_BUILD_SCHEMA,
    systemId,
    profileId: info.profileId,
    entry: entryRes.entry.path,
    sourceHash,
    toolchain: toolchain.id,
    outputExtension: info.defaultExtension,
    maxRomBytes: sysDesc.limits.maxRomBytes,
  };

  const planBody = {
    schema: SOURCE_BUILD_SCHEMA,
    targetKind: "cartridge",
    systemId,
    profileId: info.profileId,
    sourceHash,
    toolchain,
    entry: entryRes.entry.path,
    files: inputs,
    inputs,
    limits: {
      maxRomBytes: sysDesc.limits.maxRomBytes,
      maxMemoryBytes: sysDesc.limits.maxMemoryBytes,
    },
    isolation,
    recipe,
  };
  const buildKey = sha256Hex(utf8Encode.encode(JSON.stringify(planBody)));
  const buildPlan = Object.freeze({ ...planBody, buildKey });
  return { ok: true, buildPlan, normalizedFiles: normRes.files, entryFile: entryRes.entry };
}

export const prepareCartridgeBuildPlan = prepareCartridgeIsolatedBuild;

export function buildCartridgeProofStatement(buildPlan, artifactBytes, at) {
  if (!buildPlan || buildPlan.schema !== SOURCE_BUILD_SCHEMA || typeof buildPlan.buildKey !== "string") {
    throw new Error("Invalid buildPlan for proof statement");
  }
  if (!(artifactBytes instanceof Uint8Array) || artifactBytes.byteLength === 0) {
    throw new Error("artifactBytes must be a non-empty Uint8Array");
  }
  if (!Number.isSafeInteger(at) || at <= 0) {
    throw new Error("at must be a positive safe integer timestamp");
  }
  return JSON.stringify({
    schema: SOURCE_BUILD_SCHEMA,
    buildKey: buildPlan.buildKey,
    systemId: buildPlan.systemId,
    profileId: buildPlan.profileId,
    sourceHash: buildPlan.sourceHash,
    artifactSha256: sha256Hex(artifactBytes),
    sizeBytes: artifactBytes.byteLength,
    at,
  });
}

export async function admitCartridgeIsolatedBuild(params) {
  if (!params || typeof params !== "object" || Array.isArray(params)) {
    return { ok: false, code: "invalid_request", reason: "admitCartridgeIsolatedBuild requires an options object" };
  }
  const {
    systemId,
    files,
    entry = null,
    options = {},
    service = null,
    proof = null,
    artifactBytes = null,
    verifyProof = null,
  } = params;
  const prep = prepareCartridgeIsolatedBuild({ systemId, files, entry, options, service });
  if (!prep.ok) return prep;
  const { buildPlan } = prep;
  const info = getCartridgeCompilerInfo(systemId);

  if (!proof || typeof proof !== "object") {
    return {
      ok: false,
      code: "isolated_build_required",
      status: "isolated-build-required",
      mode: COMPILER_MODES.ISOLATED_BUILDER,
      compilerMode: "isolated-plan",
      systemId,
      profileId: info.profileId,
      extension: info.defaultExtension,
      reason: `System '${systemId}' requires a signed isolated build proof`,
      buildPlan,
    };
  }

  const rawBytes = proof.bytes instanceof Uint8Array ? proof.bytes : artifactBytes;
  if (!(rawBytes instanceof Uint8Array) || rawBytes.byteLength === 0) {
    return { ok: false, code: "missing_artifact_bytes", reason: "buildProof requires non-empty Uint8Array artifact bytes" };
  }
  if (rawBytes.byteLength > info.maxRomBytes) {
    return {
      ok: false,
      code: "artifact_too_large",
      reason: `Artifact size ${rawBytes.byteLength} exceeds maxRomBytes (${info.maxRomBytes})`,
    };
  }

  const bytes = new Uint8Array(rawBytes);

  // Cryptographic Ed25519 verification matching src/roc-build.mjs pattern
  if (typeof verifyProof === "function") {
    const custom = await verifyProof(buildPlan, proof, bytes);
    if (!custom?.ok) {
      return { ok: false, code: "invalid_proof_signature", reason: custom?.reason || "proof verification failed" };
    }
  } else {
    const builderHex = service?.builder;
    if (typeof builderHex !== "string" || !HEX_64_RE.test(builderHex)) {
      return { ok: false, code: "missing_builder_key", reason: "service.builder must be a 64-hex Ed25519 public key" };
    }
    if (
      typeof proof.record !== "string" ||
      proof.record.length === 0 ||
      proof.record.length > MAX_PROOF_RECORD_BYTES ||
      typeof proof.signature !== "string" ||
      !HEX_128_RE.test(proof.signature)
    ) {
      return { ok: false, code: "invalid_proof_format", reason: "proof must include record string and 128-hex Ed25519 signature" };
    }
    let validSig = false;
    try {
      const pubKey = await crypto.subtle.importKey("raw", unhex(builderHex), "Ed25519", false, ["verify"]);
      validSig = await crypto.subtle.verify("Ed25519", pubKey, unhex(proof.signature), utf8Encode.encode(proof.record));
    } catch {
      validSig = false;
    }
    if (!validSig) {
      return { ok: false, code: "invalid_proof_signature", reason: "Ed25519 builder signature verification failed" };
    }

    let parsedRecord;
    try {
      parsedRecord = JSON.parse(proof.record);
    } catch {
      return { ok: false, code: "invalid_proof_record", reason: "proof.record is not valid JSON" };
    }
    if (
      !parsedRecord ||
      parsedRecord.schema !== SOURCE_BUILD_SCHEMA ||
      !Number.isSafeInteger(parsedRecord.at) ||
      parsedRecord.at <= 0 ||
      parsedRecord.at > Date.now() + 60_000
    ) {
      return { ok: false, code: "invalid_proof_record", reason: "proof.record has invalid schema or timestamp" };
    }
    const expectedRecord = buildCartridgeProofStatement(buildPlan, bytes, parsedRecord.at);
    if (proof.record !== expectedRecord) {
      return { ok: false, code: "proof_mismatch", reason: "proof.record does not match canonical buildPlan and artifact bytes" };
    }
  }

  // Validate admitted artifact using the real adapter validator
  const validation = validateCartridgeArtifact(systemId, bytes, options);
  if (!validation.ok) {
    return {
      ok: false,
      code: validation.code || "invalid_artifact",
      reason: `Admitted ${systemId} artifact failed validation: ${validation.reason}`,
    };
  }

  const artifactSha256 = sha256Hex(bytes);
  const stem = buildPlan.entry.split("/").pop().replace(/\.[^.]+$/, "") || systemId;
  return {
    ok: true,
    mode: COMPILER_MODES.ISOLATED_BUILDER,
    compilerMode: "isolated-proof",
    status: "compiled",
    systemId,
    profileId: info.profileId,
    extension: info.defaultExtension,
    artifactFilename: `${stem}${info.defaultExtension}`,
    artifactBytes: bytes,
    artifactSha256,
    sizeBytes: bytes.byteLength,
    validation,
    buildPlan,
    buildProof: {
      record: proof.record,
      signature: proof.signature,
    },
  };
}

// ============================================================================
// Main Entry Point: compileCartridgeSource (All 25 Systems)
// ============================================================================
export async function compileCartridgeSource(params) {
  if (!params || typeof params !== "object" || Array.isArray(params)) {
    return { ok: false, code: "invalid_request", reason: "compileCartridgeSource requires an options object" };
  }
  const {
    systemId,
    files,
    entry = null,
    options = {},
    spdx = null,
    buildProof = null,
    artifactBytes = null,
    service = null,
    verifyProof = null,
  } = params;
  if (spdx !== null && spdx !== undefined) {
    const spdxRes = checkSpdxPolicy(spdx);
    if (!spdxRes.ok) {
      return { ok: false, code: "disallowed_spdx", reason: spdxRes.reason };
    }
  }

  const info = getCartridgeCompilerInfo(systemId);
  if (!info) {
    return { ok: false, code: "unknown_system", reason: `Unknown cartridge system '${String(systemId)}'` };
  }

  if (info.mode === COMPILER_MODES.ISOLATED_BUILDER) {
    if (!buildProof) {
      const prep = prepareCartridgeIsolatedBuild({ systemId, files, entry, options, service });
      if (!prep.ok) return prep;

      // Clean-room pure-ESM in-runtime .wat compiler for WASM-4 & MicroW8 cartridges
      if (
        (systemId === "wasm4" || systemId === "microw8") &&
        prep.entryFile.path.toLowerCase().endsWith(".wat")
      ) {
        let compiledBytes;
        try {
          compiledBytes = compileWatCartridge(prep.normalizedFiles, prep.entryFile, systemId);
        } catch (err) {
          return {
            ok: false,
            code: "compile_error",
            reason: err instanceof Error ? err.message : String(err),
          };
        }
        const validation = validateCartridgeArtifact(systemId, compiledBytes, options || {});
        if (!validation.ok) {
          return {
            ok: false,
            code: validation.code || "validation_failed",
            reason: `Compiled ${systemId} .wat artifact failed adapter validation: ${validation.reason}`,
          };
        }
        const stem = prep.entryFile.path.split("/").pop().replace(/\.[^.]+$/, "") || systemId;
        return {
          ok: true,
          mode: COMPILER_MODES.IN_RUNTIME,
          compilerMode: "in-runtime",
          status: "compiled",
          systemId,
          profileId: info.profileId,
          extension: info.defaultExtension,
          artifactFilename: `${stem}${info.defaultExtension}`,
          artifactBytes: compiledBytes,
          artifactSha256: sha256Hex(compiledBytes),
          sizeBytes: compiledBytes.byteLength,
          validation,
          buildPlan: prep.buildPlan,
        };
      }

      return {
        ok: false,
        code: "isolated_build_required",
        status: "isolated-build-required",
        mode: COMPILER_MODES.ISOLATED_BUILDER,
        compilerMode: "isolated-plan",
        systemId,
        profileId: info.profileId,
        extension: info.defaultExtension,
        reason: `System '${systemId}' requires an isolated builder (${info.toolchain.id})`,
        buildPlan: prep.buildPlan,
      };
    }
    return admitCartridgeIsolatedBuild({
      systemId,
      files,
      entry,
      options,
      service,
      proof: buildProof,
      artifactBytes,
      verifyProof,
    });
  }

  // In-runtime deterministic compiler/assembler/packer
  const prep = prepareCartridgeIsolatedBuild({ systemId, files, entry, options, service });
  if (!prep.ok) return prep;
  const { buildPlan, normalizedFiles, entryFile } = prep;

  let compiledBytes;
  try {
    const compileOpts = { ...(options || {}), _explicitEntry: Boolean(entry) };
    compiledBytes = IN_RUNTIME_SPECS[systemId].compile(normalizedFiles, entryFile, compileOpts);
  } catch (err) {
    return {
      ok: false,
      code: "compile_error",
      reason: err instanceof Error ? err.message : String(err),
    };
  }

  const validation = validateCartridgeArtifact(systemId, compiledBytes, options || {});
  if (!validation.ok) {
    return {
      ok: false,
      code: validation.code || "validation_failed",
      reason: `Compiled ${systemId} artifact failed adapter validation: ${validation.reason}`,
    };
  }

  const extension = (systemId === "glulx" && (options?.format === "gblorb" || entryFile.path.toLowerCase().endsWith(".gblorb")))
    ? ".gblorb"
    : (systemId === "zmachine" && options?.version === 5)
      ? ".z5"
      : (systemId === "zmachine" && options?.version === 8)
        ? ".z8"
        : info.defaultExtension;
  const stem = entryFile.path.split("/").pop().replace(/\.[^.]+$/, "") || systemId;

  return {
    ok: true,
    mode: COMPILER_MODES.IN_RUNTIME,
    compilerMode: "in-runtime",
    status: "compiled",
    systemId,
    profileId: info.profileId,
    extension,
    artifactFilename: `${stem}${extension}`,
    artifactBytes: compiledBytes,
    artifactSha256: sha256Hex(compiledBytes),
    sizeBytes: compiledBytes.byteLength,
    validation,
    buildPlan,
  };
}
