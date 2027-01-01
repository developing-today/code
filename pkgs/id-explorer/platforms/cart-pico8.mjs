// Shared browser, Worker and host parser. No emulator or I/O dependencies.
import { inflateCart } from "./cart-zlib.mjs";
import { sha256Hex } from "./sha256.mjs";

const SPRITES_BYTES = 128 * 128;
const FLAGS_BYTES = 256;
const MAP_WIDTH = 128;
const MAP_HEIGHT = 64;
const MAP_BYTES = MAP_WIDTH * MAP_HEIGHT;
const MAX_ROM_BYTES = 262_144;
const MAX_PNG_DIM = 4096;
const MAX_PNG_IDAT_BYTES = 262_144;
const MAX_PNG_UNCOMPRESSED_BYTES = 4 * 1024 * 1024;
const MAX_PNG_COMPRESSION_RATIO = 200;
const PNG_SIG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const _utf8Dec = new TextDecoder("utf-8", { fatal: false });
const _utf8Enc = new TextEncoder();

function toBytes(input) {
  if (input instanceof Uint8Array) return new Uint8Array(input);
  if (input instanceof ArrayBuffer) return new Uint8Array(input.slice(0));
  if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer.slice(input.byteOffset, input.byteOffset + input.byteLength));
  return null;
}

// ---------- PNG container validator + .p8 parser (exported standalone) ----------

function isPngSignature(bytes) {
  if (bytes.length < 8) return false;
  for (let i = 0; i < 8; i++) if (bytes[i] !== PNG_SIG[i]) return false;
  return true;
}

function readU32BE(bytes, off) {
  return ((bytes[off] << 24) | (bytes[off + 1] << 16) | (bytes[off + 2] << 8) | bytes[off + 3]) >>> 0;
}

const CRC32_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  CRC32_TABLE[n] = c >>> 0;
}

function crc32(bytes, start, end) {
  let c = 0xffffffff;
  for (let i = start; i < end; i++) c = CRC32_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function validatePngContainer(bytes, maxRomBytes) {
  if (bytes.length < 8 + 12 + 13) return { ok: false, code: "invalid_png", reason: "truncated PNG container" };
  let off = 8;
  let sawIhdr = false;
  let sawIend = false;
  let totalIdat = 0;
  const chunks = [];
  let ended = false;
  let palette = false;
  let ihdrWidth = 0;
  let ihdrHeight = 0;
  let ihdrBitDepth = 0;
  let ihdrColorType = 0;

  while (off < bytes.length) {
    if (off + 8 > bytes.length) return { ok: false, code: "invalid_png", reason: `truncated PNG chunk header at byte ${off}` };
    const len = readU32BE(bytes, off);
    const typeOff = off + 4;
    const type = String.fromCharCode(bytes[typeOff], bytes[typeOff + 1], bytes[typeOff + 2], bytes[typeOff + 3]);
    off += 8;
    if (len > bytes.length - off || bytes.length - off - len < 4) {
      return { ok: false, code: "invalid_png", reason: `truncated PNG chunk '${type}' declaring ${len} bytes` };
    }
    const dataOff = off;
    const crcOff = off + len;
    if (crc32(bytes, typeOff, crcOff) !== readU32BE(bytes, crcOff)) {
      return { ok: false, code: "invalid_png", reason: `PNG chunk '${type}' CRC32 mismatch` };
    }
    off = crcOff + 4;

    if (!sawIhdr) {
      if (type !== "IHDR" || len !== 13) return { ok: false, code: "invalid_png", reason: "first PNG chunk must be 13-byte IHDR" };
      ihdrWidth = readU32BE(bytes, dataOff);
      ihdrHeight = readU32BE(bytes, dataOff + 4);
      ihdrBitDepth = bytes[dataOff + 8];
      ihdrColorType = bytes[dataOff + 9];
      const compression = bytes[dataOff + 10];
      const filter = bytes[dataOff + 11];
      const interlace = bytes[dataOff + 12];
      if (ihdrWidth === 0 || ihdrHeight === 0 || compression !== 0 || filter !== 0 || (interlace !== 0 && interlace !== 1)) {
        return { ok: false, code: "invalid_png", reason: "invalid PNG IHDR dimensions or flags" };
      }
      const validDepths = { 0: [1, 2, 4, 8, 16], 2: [8, 16], 3: [1, 2, 4, 8], 4: [8, 16], 6: [8, 16] }[ihdrColorType];
      if (!validDepths || !validDepths.includes(ihdrBitDepth)) {
        return { ok: false, code: "invalid_png", reason: `invalid PNG colorType/bitDepth (${ihdrColorType}/${ihdrBitDepth})` };
      }
      sawIhdr = true;
    } else if (type === "IHDR") {
      return { ok: false, code: "invalid_png", reason: "duplicate PNG IHDR chunk" };
    } else if (type === "IDAT") {
      if (ended || chunks.length >= 4096) {
        return { ok: false, code: "invalid_png", reason: "noncontiguous or excessive PNG data chunks" };
      }
      chunks.push(bytes.subarray(dataOff, crcOff));
      totalIdat += len;
      if (totalIdat > MAX_PNG_IDAT_BYTES) {
        return { ok: false, code: "decompression_bomb", reason: `PNG IDAT exceeds cap (${MAX_PNG_IDAT_BYTES} bytes)` };
      }
    } else if (type === "IEND") {
      if (len !== 0) return { ok: false, code: "invalid_png", reason: "nonempty IEND chunk" };
      if (off !== bytes.length) {
        return { ok: false, code: "invalid_png", reason: `unexpected trailing bytes after PNG IEND chunk (${bytes.length - off} bytes)` };
      }
      sawIend = true;
      break;
    } else if (type === "PLTE") {
      if (chunks.length || palette || !len || len % 3 || len > 768) {
        return { ok: false, code: "invalid_png", reason: "invalid PNG palette" };
      }
      palette = true;
    } else if (!/^[a-z][a-zA-Z][A-Z][a-zA-Z]$/.test(type) || type === "tRNS" && ihdrColorType === 6) {
      return { ok: false, code: "invalid_png", reason: "unexpected PNG chunk" };
    } else if (chunks.length) {
      ended = true;
    }
  }

  if (!sawIhdr || !sawIend) return { ok: false, code: "invalid_png", reason: "PNG container missing required IHDR or IEND chunk" };
  if (totalIdat === 0) return { ok: false, code: "invalid_png", reason: "PNG container contains no IDAT payload" };
  const channels = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 }[ihdrColorType];
  const bytesPerRow = Math.ceil((ihdrWidth * channels * ihdrBitDepth) / 8) + 1;
  const estUncompressed = ihdrHeight * bytesPerRow;
  if (
    ihdrWidth > MAX_PNG_DIM || ihdrHeight > MAX_PNG_DIM ||
    estUncompressed > MAX_PNG_UNCOMPRESSED_BYTES ||
    estUncompressed / Math.max(1, totalIdat) > MAX_PNG_COMPRESSION_RATIO
  ) {
    return {
      ok: false,
      code: "decompression_bomb",
      reason: `PNG declares excessive uncompressed size (${ihdrWidth}x${ihdrHeight} ~= ${estUncompressed} bytes vs ${totalIdat} IDAT bytes)`,
    };
  }
  if (ihdrWidth === 160 && ihdrHeight === 205 && ihdrBitDepth === 8 && ihdrColorType === 6 && bytes[28] === 0) {
    return decodeP8Image(bytes, chunks, totalIdat, maxRomBytes);
  }
  return {
    ok: false,
    code: "unsupported_p8_png",
    reason: "requires a noninterlaced 160x205 RGBA8 .p8.png cartridge",
  };
}

function decodeP8Image(bytes, chunks, size, maxRomBytes) {
  const unsupported = reason => ({ ok: false, code: "unsupported_p8_png", reason });
  const invalid = reason => ({ ok: false, code: "invalid_png", reason });
  const packed = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) { packed.set(chunk, at); at += chunk.length; }
  const stride = 160 * 4 + 1;
  let raw;
  try {
    raw = inflateCart(packed, stride * 205);
  } catch {
    return invalid("invalid or over-budget PNG scanlines");
  }
  if (raw.length !== stride * 205) return invalid("incorrect PNG row count");

  // Each cartridge byte is stored in the low two bits of B, G, R, A.
  // Work on the original scanlines, before color correction or alpha premultiplication.
  const cart = new Uint8Array(160 * 205);
  for (let y = 0; y < 205; y++) {
    const start = y * stride + 1;
    const filter = raw[start - 1];
    if (filter > 4) return invalid("unknown PNG filter");
    for (let i = start; i < start + stride - 1; i++) {
      const left = i >= start + 4 ? raw[i - 4] : 0;
      const top = y ? raw[i - stride] : 0;
      const corner = y && i >= start + 4 ? raw[i - stride - 4] : 0;
      if (filter === 1) raw[i] += left;
      if (filter === 2) raw[i] += top;
      if (filter === 3) raw[i] += (left + top) >> 1;
      if (filter === 4) {
        const da = Math.abs(top - corner), db = Math.abs(left - corner);
        const dc = Math.abs(left + top - 2 * corner);
        raw[i] += da <= db && da <= dc ? left : db <= dc ? top : corner;
      }
    }
    for (let x = 0; x < 160; x++) {
      const i = start + 4 * x;
      cart[y * 160 + x] = (raw[i + 2] & 3) | ((raw[i + 1] & 3) << 2) |
        ((raw[i] & 3) << 4) | ((raw[i + 3] & 3) << 6);
    }
  }
  const code = cart.subarray(0x4300, 0x8000);
  const zero = code.indexOf(0);
  const lua = zero < 0 ? code : code.subarray(0, zero);
  if (!lua.length || (zero >= 0 && code.subarray(zero).some(Boolean)) ||
      lua.some(c => c > 126 || (c < 32 && ![9, 10, 13].includes(c)))) {
    return unsupported("requires plain ASCII Lua without a compressed code stream");
  }
  const source = _utf8Dec.decode(lua);
  if (!source.trim() || /^[:\x00]c:|^\s*__[a-z]+__\s*$/m.test(source)) {
    return unsupported("invalid Lua region or embedded section marker");
  }
  if (cart.subarray(0x3100, 0x4300).some(Boolean)) {
    return unsupported("embedded audio data is outside this PNG profile");
  }
  const lines = ["pico-8 cartridge", "version " + cart[0x8000], "__lua__", source, "__gfx__"];
  const hex = "0123456789abcdef";
  const section = (from, end, row, reversed) => {
    for (let i = from; i < end; i += row) {
      let s = "";
      for (const b of cart.subarray(i, i + row)) {
        s += reversed ? hex[b & 15] + hex[b >> 4] : hex[b >> 4] + hex[b & 15];
      }
      lines.push(s);
    }
  };
  section(0, 0x2000, 64, true);
  lines.push("__gff__");
  section(0x3000, 0x3100, 128, false);
  lines.push("__map__");
  section(0x2000, 0x3000, 128, false);
  const coreBytes = _utf8Enc.encode(lines.join("\n") + "\n");
  const parsed = parseP8Cartridge(coreBytes, { maxRomBytes });
  if (!parsed.ok) return parsed;
  return { ...parsed, coreBytes, digest: sha256Hex(bytes), sizeBytes: bytes.length };
}

function stripLuaCommentsAndStrings(src) {
  let out = "";
  let i = 0;
  const n = src.length;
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
    if (ch === "-" && src[i + 1] === "-") {
      const eq = matchLongBracket(i + 2);
      if (eq >= 0) i = skipLongBracket(i + 2, eq);
      else { while (i < n && src[i] !== "\n") i += 1; }
      out += " ";
    } else if (ch === "/" && src[i + 1] === "/") {
      while (i < n && src[i] !== "\n") i += 1;
      out += " ";
    } else if (ch === '"' || ch === "'") {
      const q = ch;
      i += 1;
      while (i < n && src[i] !== q) {
        if (src[i] === "\\") i += 2;
        else i += 1;
      }
      i += 1;
      out += '""';
    } else if (ch === "[") {
      const eq = matchLongBracket(i);
      if (eq >= 0) { i = skipLongBracket(i, eq); out += '""'; }
      else { out += ch; i += 1; }
    } else {
      out += ch;
      i += 1;
    }
  }
  return out;
}

export function parseP8Cartridge(rawInput, { maxRomBytes = MAX_ROM_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) return { ok: false, code: "invalid_input", reason: "cartridge must be a Uint8Array or ArrayBuffer" };
  if (bytes.length === 0) return { ok: false, code: "empty_cartridge", reason: "PICO-8 cartridge is empty" };
  if (bytes.length > maxRomBytes) return { ok: false, code: "rom_too_large", reason: `PICO-8 cartridge exceeds ${maxRomBytes} bytes` };
  if (isPngSignature(bytes)) return validatePngContainer(bytes, maxRomBytes);

  const text = _utf8Dec.decode(bytes).replace(/^\uFEFF/, "");
  const lines = text.split(/\r?\n/);
  const firstLine = (lines[0] || "").trim().toLowerCase();
  if (!firstLine.startsWith("pico-8 cartridge")) {
    return { ok: false, code: "invalid_header", reason: "missing 'pico-8 cartridge' header" };
  }
  const secondLine = (lines[1] || "").trim().toLowerCase();
  if (!/^version\s+\d+\s*$/.test(secondLine)) {
    return { ok: false, code: "invalid_header", reason: "missing 'version <n>' line in .p8 header" };
  }

  const sections = new Map();
  let current = null;
  const knownSections = new Set(["__lua__", "__gfx__", "__gff__", "__map__", "__sfx__", "__music__", "__label__"]);
  for (let i = 2; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (knownSections.has(trimmed)) {
      current = trimmed;
      if (!sections.has(current)) sections.set(current, []);
      continue;
    }
    if (current) sections.get(current).push(lines[i]);
  }

  const hexSectionRules = [
    ["__gfx__", 128, 128],
    ["__gff__", 2, 256],
    ["__map__", 32, 256],
    ["__label__", 128, 128],
  ];
  for (const [sec, maxRows, maxCols] of hexSectionRules) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r++) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (r >= maxRows || ln.length > maxCols || !/^[0-9a-fA-F]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }
  for (const sec of ["__sfx__", "__music__"]) {
    const secLines = sections.get(sec) || [];
    for (let r = 0; r < secLines.length; r++) {
      const ln = secLines[r].trim();
      if (!ln) continue;
      if (!/^[0-9a-fA-F\s]+$/.test(ln)) {
        return { ok: false, code: "malformed_section", reason: `malformed hex data in ${sec} line ${r + 1}` };
      }
    }
  }

  const luaLines = sections.get("__lua__") || [];
  const source = luaLines.join("\n");
  if (/#include\b/.test(stripLuaCommentsAndStrings(source))) {
    return { ok: false, code: "unsupported_multicart", reason: "#include multi-cart references are not supported in the clean-room adapter" };
  }

  const sprites = new Uint8Array(SPRITES_BYTES);
  const gfxLines = sections.get("__gfx__") || [];
  for (let y = 0; y < Math.min(128, gfxLines.length); y++) {
    const ln = gfxLines[y].trim();
    for (let x = 0; x < Math.min(128, ln.length); x++) sprites[y * 128 + x] = parseInt(ln[x], 16) & 0x0f;
  }
  const flags = new Uint8Array(FLAGS_BYTES);
  const gffLines = sections.get("__gff__") || [];
  let flagIdx = 0;
  for (let r = 0; r < Math.min(2, gffLines.length); r++) {
    const ln = gffLines[r].trim();
    for (let c = 0; c + 1 < ln.length && flagIdx < FLAGS_BYTES; c += 2) flags[flagIdx++] = parseInt(ln.slice(c, c + 2), 16) & 0xff;
  }
  const map = new Uint8Array(MAP_BYTES);
  const mapLines = sections.get("__map__") || [];
  for (let y = 0; y < Math.min(32, mapLines.length); y++) {
    const ln = mapLines[y].trim();
    for (let x = 0; x < 128 && x * 2 + 1 < ln.length; x++) map[y * MAP_WIDTH + x] = parseInt(ln.slice(x * 2, x * 2 + 2), 16) & 0xff;
  }
  for (let y = 64; y < 128; y++) {
    const mapRow = 32 + Math.floor((y - 64) / 2);
    const colBase = (y & 1) * 64;
    for (let x = 0; x < 64; x++) {
      const lo = sprites[y * 128 + x * 2] & 0x0f;
      const hi = sprites[y * 128 + x * 2 + 1] & 0x0f;
      map[mapRow * MAP_WIDTH + colBase + x] = (hi << 4) | lo;
    }
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    source,
    sprites,
    flags,
    map,
    sfxCount: (sections.get("__sfx__") || []).filter((l) => l.trim().length > 0).length,
    musicCount: (sections.get("__music__") || []).filter((l) => l.trim().length > 0).length,
  };
}
