// Shared browser, Worker and host parser. No emulator or I/O dependencies.
import { inflateCart } from "./cart-zlib.mjs";
import { sha256Hex } from "./sha256.mjs";

const TILES_BYTES = 8192;
const SPRITES_BYTES = 8192;
const MAP_BYTES = 240 * 136;
const FLAGS_BYTES = 512;
const PALETTE_BYTES = 48;
const SFX_BYTES = 4224;
const MAX_ROM_BYTES = 524_288;
export const TIC_CHUNK = Object.freeze({
  TILES: 1,
  SPRITES: 2,
  COVER_DEP: 3,
  MAP: 4,
  CODE: 5,
  FLAGS: 6,
  SFX: 9,
  WAVEFORMS: 10,
  PALETTE: 12,
  MUSIC: 14,
  CODE_ZIP: 16,
  DEFAULT: 17,
  SCREEN: 18,
});

const DEFAULT_PALETTE = new Uint8Array([
  0x1a, 0x1c, 0x2c, 0x5d, 0x27, 0x5d, 0xb1, 0x3e, 0x53, 0xef, 0x7d, 0x57,
  0xff, 0xcd, 0x75, 0xa7, 0xf0, 0x70, 0x38, 0xb7, 0x64, 0x25, 0x71, 0x79,
  0x29, 0x36, 0x6f, 0x3b, 0x5d, 0xc9, 0x41, 0xa6, 0xf6, 0x73, 0xef, 0xf7,
  0xf4, 0xf4, 0xf4, 0x94, 0xb0, 0xc2, 0x56, 0x6c, 0x86, 0x33, 0x3c, 0x57,
]);

const _utf8Dec = new TextDecoder("utf-8", { fatal: false });

function toBytes(input) {
  if (input instanceof Uint8Array) return new Uint8Array(input);
  if (input instanceof ArrayBuffer) return new Uint8Array(input.slice(0));
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer.slice(input.byteOffset, input.byteOffset + input.byteLength));
  return null;
}

// ---------- Binary .tic chunk parser (exported standalone) ----------

export function parseTicCartridge(rawInput, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "cartridge must be a Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_cartridge", reason: "TIC-80 cartridge is empty" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "rom_too_large", reason: `TIC-80 cartridge exceeds ${maxRomBytes} bytes` };
  }

  const tiles = new Uint8Array(TILES_BYTES);
  const sprites = new Uint8Array(SPRITES_BYTES);
  const map = new Uint8Array(MAP_BYTES);
  const flags = new Uint8Array(FLAGS_BYTES);
  const sfx = new Uint8Array(SFX_BYTES);
  const palette = new Uint8Array(DEFAULT_PALETTE);
  const codeChunks = new Map();
  const chunks = [];
  let hasCodeChunk = false;
  let zipped = null;
  let hasPaletteChunk = false;
  let skippedChunks = 0;

  let offset = 0;
  while (offset < bytes.length) {
    if (offset + 4 > bytes.length) {
      return { ok: false, code: "truncated_chunk_header", reason: `truncated chunk header at byte ${offset}` };
    }
    const b0 = bytes[offset];
    const bank = (b0 >> 5) & 0x07;
    const type = b0 & 0x1f;
    const size = bytes[offset + 1] | (bytes[offset + 2] << 8);
    const reserved = bytes[offset + 3];
    offset += 4;

    if (offset + size > bytes.length) {
      return {
        ok: false,
        code: "truncated_chunk_payload",
        reason: `chunk type ${type} bank ${bank} declares ${size} bytes, only ${bytes.length - offset} remain`,
      };
    }

    const payload = bytes.subarray(offset, offset + size);
    offset += size;
    chunks.push({ bank, type, size, reserved });

    if (type === TIC_CHUNK.CODE_ZIP) {
      if (bank !== 0 || reserved !== 0 || zipped || hasCodeChunk) {
        return { ok: false, code: "unsupported_compression", reason: "expected one bank-zero compressed Lua section" };
      }
      zipped = { payload, start: offset - size - 4, end: offset };
    } else if (type === TIC_CHUNK.TILES) {
      if (bank === 0) tiles.set(payload.subarray(0, Math.min(size, TILES_BYTES)));
    } else if (type === TIC_CHUNK.SPRITES) {
      if (bank === 0) sprites.set(payload.subarray(0, Math.min(size, SPRITES_BYTES)));
    } else if (type === TIC_CHUNK.MAP) {
      if (bank === 0) map.set(payload.subarray(0, Math.min(size, MAP_BYTES)));
    } else if (type === TIC_CHUNK.FLAGS) {
      if (bank === 0) flags.set(payload.subarray(0, Math.min(size, FLAGS_BYTES)));
    } else if (type === TIC_CHUNK.SFX) {
      if (bank === 0) sfx.set(payload.subarray(0, Math.min(size, SFX_BYTES)));
    } else if (type === TIC_CHUNK.PALETTE) {
      if (bank === 0 && size >= 3) {
        palette.set(payload.subarray(0, Math.min(size, PALETTE_BYTES)));
        hasPaletteChunk = true;
      }
    } else if (type === TIC_CHUNK.CODE) {
      if (zipped) return { ok: false, code: "unsupported_compression", reason: "mixed CODE and CODE_ZIP" };
      hasCodeChunk = true;
      const existing = codeChunks.get(bank);
      if (existing) {
        const merged = new Uint8Array(existing.length + payload.length);
        merged.set(existing);
        merged.set(payload, existing.length);
        codeChunks.set(bank, merged);
      } else {
        codeChunks.set(bank, new Uint8Array(payload));
      }
    } else if (
      type === TIC_CHUNK.COVER_DEP || type === TIC_CHUNK.WAVEFORMS ||
      type === TIC_CHUNK.MUSIC || type === TIC_CHUNK.DEFAULT || type === TIC_CHUNK.SCREEN
    ) {
      // Optional metadata.
    } else {
      skippedChunks += 1;
    }
  }

  // Expand only after the entire chunk table has been checked. Normalize to
  // a single ordinary Lua chunk so the existing parser and pinned Wasm core
  // both enforce their original language, memory and frame constraints.
  if (zipped) {
    let lua;
    try {
      lua = inflateCart(zipped.payload, 65535);
    } catch {
      return { ok: false, code: "unsupported_compression", reason: "invalid or over-budget CODE_ZIP" };
    }
    const size = bytes.length - zipped.payload.length + lua.length;
    if (!lua.length || size > Math.min(maxRomBytes, MAX_ROM_BYTES)) {
      return { ok: false, code: "unsupported_compression", reason: "empty or oversized expanded Lua cartridge" };
    }
    const normalized = new Uint8Array(size);
    normalized.set(bytes.subarray(0, zipped.start));
    normalized.set([TIC_CHUNK.CODE, lua.length & 255, lua.length >> 8, 0], zipped.start);
    normalized.set(lua, zipped.start + 4);
    normalized.set(bytes.subarray(zipped.end), zipped.start + 4 + lua.length);
    const parsed = parseTicCartridge(normalized, { maxRomBytes });
    if (!parsed.ok) return parsed;
    return { ...parsed, chunks, digest: sha256Hex(bytes), sizeBytes: bytes.length, coreBytes: normalized };
  }

  if (!hasCodeChunk) {
    return { ok: false, code: "missing_code_chunk", reason: "TIC-80 cartridge contains no CODE chunk (type 5)" };
  }

  const orderedBanks = [...codeChunks.keys()].sort((a, b) => a - b);
  let totalCodeBytes = Math.max(0, orderedBanks.length - 1);
  for (const bank of orderedBanks) totalCodeBytes += codeChunks.get(bank).length;
  const codeBytes = new Uint8Array(totalCodeBytes);
  let pos = 0;
  for (let bIdx = 0; bIdx < orderedBanks.length; bIdx++) {
    if (bIdx > 0) codeBytes[pos++] = 0x0a;
    const part = codeChunks.get(orderedBanks[bIdx]);
    codeBytes.set(part, pos);
    pos += part.length;
  }

  const source = _utf8Dec.decode(codeBytes).replace(/\0+$/, "");
  const scriptLang = findScriptLangDirective(source);
  if (scriptLang !== "lua") {
    return {
      ok: false,
      code: "unsupported_script_language",
      reason: `TIC-80 script language '${scriptLang}' is not supported (clean-room adapter supports lua only)`,
    };
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    scriptLang,
    source,
    tiles,
    sprites,
    map,
    flags,
    sfx,
    palette,
    hasPaletteChunk,
    chunks,
    skippedChunks,
  };
}

function findScriptLangDirective(src) {
  const n = src.length;
  let i = 0;
  let atLineStart = true;

  function matchLongBracket(start) {
    if (src[start] !== "[") return -1;
    let eq = 0;
    let p = start + 1;
    while (p < n && src[p] === "=") { eq += 1; p += 1; }
    return src[p] === "[" ? eq : -1;
  }

  function skipLongBracket(start, eq) {
    const closer = "]" + "=".repeat(eq) + "]";
    const endIdx = src.indexOf(closer, start + eq + 2);
    return endIdx < 0 ? n : endIdx + closer.length;
  }

  while (i < n) {
    const ch = src[i];
    if (ch === "\n") { atLineStart = true; i += 1; continue; }
    if (ch === " " || ch === "\t" || ch === "\r" || ch === "\f" || ch === "\v" || ch === "\0") { i += 1; continue; }
    if (ch === "-" && src[i + 1] === "-") {
      const eq = matchLongBracket(i + 2);
      if (eq >= 0) {
        i = skipLongBracket(i + 2, eq);
        atLineStart = false;
      } else {
        const lineEnd = src.indexOf("\n", i + 2);
        const end = lineEnd < 0 ? n : lineEnd;
        if (atLineStart) {
          const m = src.slice(i + 2, end).match(/^\s*script\s*:\s*([a-z0-9_-]+)/i);
          if (m && m[1].toLowerCase() !== "lua") return m[1].toLowerCase();
        }
        i = end;
        atLineStart = false;
      }
      continue;
    }
    if (atLineStart && ((ch === "/" && src[i + 1] === "/") || ch === ";" || ch === "#")) {
      let startBody = ch === "/" ? i + 2 : i + 1;
      if (ch === ";") { while (startBody < n && src[startBody] === ";") startBody += 1; }
      const lineEnd = src.indexOf("\n", startBody);
      const end = lineEnd < 0 ? n : lineEnd;
      const m = src.slice(startBody, end).match(/^\s*script\s*:\s*([a-z0-9_-]+)/i);
      if (m && m[1].toLowerCase() !== "lua") return m[1].toLowerCase();
      i = end;
      atLineStart = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const q = ch;
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === "\\") i += 2;
        else i += 1;
      }
      i = i < n ? i + 1 : n;
      atLineStart = false;
      continue;
    }
    if (ch === "[") {
      const eq = matchLongBracket(i);
      if (eq >= 0) { i = skipLongBracket(i, eq); atLineStart = false; continue; }
    }
    atLineStart = false;
    i += 1;
  }
  return "lua";
}
