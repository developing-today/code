import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';
import {
  createMockGeminiServer,
  generateSelfSignedCert,
} from '../../lib/probes/gemini.mjs';
import { createMockGopherServer } from '../../lib/probes/gopher.mjs';
import { startMockHttpServer } from '../../lib/probes/http.mjs';
import { createMockSshBannerServer } from '../../lib/probes/ssh.mjs';
import {
  TELNET,
  TELNET_OPT,
  TTYPE,
  TelnetStreamParser,
  checkPlaintextGate,
  createMockTelnetServer,
} from '../../lib/probes/telnet.mjs';
import { buildSyntheticWasm } from '../../lib/probes/wasm.mjs';

const SOURCE_REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../../../..');

// ---------------------------------------------------------------------------
// 1. Pure-JS BLAKE3-256 (RFC / official spec compliant, zero external deps)
// ---------------------------------------------------------------------------

const B3_IV = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);

const B3_MSG_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const B3_CHUNK_START = 1;
const B3_CHUNK_END = 2;
const B3_PARENT = 4;
const B3_ROOT = 8;

function rotr32(x, n) {
  return ((x >>> n) | (x << (32 - n))) >>> 0;
}

function b3G(state, a, b, c, d, mx, my) {
  state[a] = (state[a] + state[b] + mx) >>> 0;
  state[d] = rotr32(state[d] ^ state[a], 16);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotr32(state[b] ^ state[c], 12);
  state[a] = (state[a] + state[b] + my) >>> 0;
  state[d] = rotr32(state[d] ^ state[a], 8);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotr32(state[b] ^ state[c], 7);
}

function b3Round(state, m) {
  b3G(state, 0, 4, 8, 12, m[0], m[1]);
  b3G(state, 1, 5, 9, 13, m[2], m[3]);
  b3G(state, 2, 6, 10, 14, m[4], m[5]);
  b3G(state, 3, 7, 11, 15, m[6], m[7]);
  b3G(state, 0, 5, 10, 15, m[8], m[9]);
  b3G(state, 1, 6, 11, 12, m[10], m[11]);
  b3G(state, 2, 7, 8, 13, m[12], m[13]);
  b3G(state, 3, 4, 9, 14, m[14], m[15]);
}

function b3Compress(cv, blockWords, counter, blockLen, flags) {
  const state = new Uint32Array([
    cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
    B3_IV[0], B3_IV[1], B3_IV[2], B3_IV[3],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0,
    blockLen >>> 0, flags >>> 0,
  ]);
  let m = new Uint32Array(blockWords);
  for (let r = 0; r < 7; r++) {
    b3Round(state, m);
    if (r < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i++) next[i] = m[B3_MSG_PERM[i]];
      m = next;
    }
  }
  for (let i = 0; i < 8; i++) {
    state[i] = (state[i] ^ state[i + 8]) >>> 0;
    state[i + 8] = (state[i + 8] ^ cv[i]) >>> 0;
  }
  return state;
}

function bytesToWords16(buf, offset, len) {
  const block = new Uint8Array(64);
  block.set(buf.subarray(offset, offset + len), 0);
  const words = new Uint32Array(16);
  const dv = new DataView(block.buffer);
  for (let i = 0; i < 16; i++) words[i] = dv.getUint32(i * 4, true);
  return words;
}

function wordsToBytes32(words) {
  const out = new Uint8Array(32);
  const dv = new DataView(out.buffer);
  for (let i = 0; i < 8; i++) dv.setUint32(i * 4, words[i], true);
  return out;
}

export function blake3Bytes(input) {
  const data = typeof input === 'string'
    ? new Uint8Array(Buffer.from(input, 'utf8'))
    : new Uint8Array(input.buffer, input.byteOffset, input.byteLength);

  function compressChunk(chunkBytes, chunkCounter) {
    let cv = new Uint32Array(B3_IV);
    let pos = 0;
    const total = chunkBytes.length;
    let blocks = 0;
    while (total - pos > 64) {
      const words = bytesToWords16(chunkBytes, pos, 64);
      const flags = blocks === 0 ? B3_CHUNK_START : 0;
      const out = b3Compress(cv, words, chunkCounter, 64, flags);
      cv = out.subarray(0, 8);
      pos += 64;
      blocks += 1;
    }
    const rem = total - pos;
    const words = bytesToWords16(chunkBytes, pos, rem);
    const flags = (blocks === 0 ? B3_CHUNK_START : 0) | B3_CHUNK_END;
    return { cv, words, counter: chunkCounter, blockLen: rem, flags };
  }

  function parentOutput(leftCv, rightCv) {
    const words = new Uint32Array(16);
    words.set(leftCv, 0);
    words.set(rightCv, 8);
    return { cv: new Uint32Array(B3_IV), words, counter: 0, blockLen: 64, flags: B3_PARENT };
  }

  function outputCv(out) {
    return b3Compress(out.cv, out.words, out.counter, out.blockLen, out.flags).subarray(0, 8);
  }

  const cvStack = [];
  let chunkCounter = 0;
  let offset = 0;

  if (data.length <= 1024) {
    const out = compressChunk(data, 0);
    const rootState = b3Compress(out.cv, out.words, out.counter, out.blockLen, out.flags | B3_ROOT);
    return wordsToBytes32(rootState.subarray(0, 8));
  }

  while (data.length - offset > 1024) {
    const out = compressChunk(data.subarray(offset, offset + 1024), chunkCounter);
    let cv = outputCv(out);
    let totalChunks = chunkCounter + 1;
    while ((totalChunks & 1) === 0) {
      const left = cvStack.pop();
      cv = outputCv(parentOutput(left, cv));
      totalChunks >>>= 1;
    }
    cvStack.push(cv);
    chunkCounter += 1;
    offset += 1024;
  }

  let out = compressChunk(data.subarray(offset), chunkCounter);
  while (cvStack.length > 0) {
    const left = cvStack.pop();
    out = parentOutput(left, outputCv(out));
  }
  const rootState = b3Compress(out.cv, out.words, out.counter, out.blockLen, out.flags | B3_ROOT);
  return wordsToBytes32(rootState.subarray(0, 8));
}

export function blake3Hex(input) {
  return Buffer.from(blake3Bytes(input)).toString('hex');
}

// ---------------------------------------------------------------------------
// 2. Deterministic PDF 1.4 Generator (#31, #56)
// ---------------------------------------------------------------------------

function escapePdfText(str) {
  return String(str)
    .replace(/[\x00-\x1f\x7f]/g, ' ')
    .replace(/\\/g, '\\\\')
    .replace(/\(/g, '\\(')
    .replace(/\)/g, '\\)');
}

export function generateDeterministicPdf14(title, blocks = [], { corrupt = false, nondeterministic = false } = {}) {
  const safeTitle = escapePdfText(title || 'Untitled Document');
  const lines = [
    'BT',
    '/F2 16 Tf',
    '54 738 Td',
    `(${safeTitle}) Tj`,
    '/F1 11 Tf',
  ];
  let yOffset = -24;
  for (const blk of blocks) {
    const text = escapePdfText(typeof blk === 'string' ? blk : (blk?.text ?? ''));
    lines.push(`0 ${yOffset} Td`);
    lines.push(`(${text}) Tj`);
    yOffset = -16;
  }
  if (nondeterministic) {
    lines.push('0 -16 Td');
    lines.push(`(nonce=${Date.now()}-${Math.random().toString(36).slice(2)}) Tj`);
  }
  lines.push('ET');
  const streamContent = `${lines.join('\n')}\n`;
  const streamLen = Buffer.byteLength(streamContent, 'utf8');

  const header = corrupt ? '%PDF-0.9-BROKEN\n' : '%PDF-1.4\n';
  const objects = [
    '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n',
    '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n',
    '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R /F2 5 0 R /F3 6 0 R >> >> /Contents 7 0 R >>\nendobj\n',
    '4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n',
    '5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>\nendobj\n',
    '6 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>\nendobj\n',
    `7 0 obj\n<< /Length ${streamLen} >>\nstream\n${streamContent}endstream\nendobj\n`,
  ];

  const chunks = [header];
  const offsets = [0];
  let cursor = Buffer.byteLength(header, 'utf8');
  for (const obj of objects) {
    offsets.push(cursor);
    chunks.push(obj);
    cursor += Buffer.byteLength(obj, 'utf8');
  }

  const xrefOffset = cursor;
  const xrefLines = [
    'xref\n',
    `0 ${objects.length + 1}\n`,
    '0000000000 65535 f \n',
  ];
  for (let i = 1; i < offsets.length; i++) {
    xrefLines.push(`${String(offsets[i]).padStart(10, '0')} 00000 n \n`);
  }
  const trailer = [
    'trailer\n',
    `<< /Size ${objects.length + 1} /Root 1 0 R >>\n`,
    'startxref\n',
    `${xrefOffset}\n`,
    '%%EOF\n',
  ].join('');

  return Buffer.from(chunks.join('') + xrefLines.join('') + trailer, 'utf8');
}

function isPdfWsByte(b) {
  return b === 0x20 || b === 0x09 || b === 0x0d || b === 0x0a || b === 0x0c || b === 0x00;
}

function isPdfDelimByte(b) {
  return b === 0x28 || b === 0x29 || b === 0x3c || b === 0x3e
    || b === 0x5b || b === 0x5d || b === 0x7b || b === 0x7d
    || b === 0x2f || b === 0x25;
}

function parsePdfLiteralString(buf, start) {
  if (buf[start] !== 0x28) return null;
  let i = start + 1;
  let depth = 1;
  let out = '';
  while (i < buf.length) {
    const b = buf[i++];
    if (b === 0x5c) {
      if (i >= buf.length) break;
      const esc = buf[i];
      if (esc === 0x0d) {
        i += 1 + (buf[i + 1] === 0x0a ? 1 : 0);
      } else if (esc === 0x0a) {
        i += 1;
      } else if (esc >= 0x30 && esc <= 0x37) {
        let val = esc - 0x30;
        i += 1;
        for (let k = 0; k < 2 && i < buf.length && buf[i] >= 0x30 && buf[i] <= 0x37; k++) {
          val = ((val * 8) + (buf[i++] - 0x30)) & 0xff;
        }
        out += String.fromCharCode(val);
      } else {
        i += 1;
        if (esc === 0x6e) out += '\n';
        else if (esc === 0x72) out += '\r';
        else if (esc === 0x74) out += '\t';
        else if (esc === 0x62) out += '\b';
        else if (esc === 0x66) out += '\f';
        else out += String.fromCharCode(esc);
      }
    } else if (b === 0x28) {
      depth += 1;
      out += '(';
    } else if (b === 0x29) {
      depth -= 1;
      if (depth === 0) return { text: out, next: i };
      out += ')';
    } else {
      out += String.fromCharCode(b);
    }
  }
  return null;
}

function extractPdfStreamTextRuns(streamBuf, out) {
  let i = 0;
  let inArray = false;
  let arrayBuf = '';
  let pendingLit = null;
  let pendingArr = null;
  while (i < streamBuf.length) {
    const b = streamBuf[i];
    if (isPdfWsByte(b)) {
      i += 1;
    } else if (b === 0x25) {
      while (i < streamBuf.length && streamBuf[i] !== 0x0a && streamBuf[i] !== 0x0d) i += 1;
    } else if (b === 0x28) {
      const parsed = parsePdfLiteralString(streamBuf, i);
      if (!parsed) break;
      if (inArray) {
        arrayBuf += parsed.text;
      } else {
        pendingLit = parsed.text;
        pendingArr = null;
      }
      i = parsed.next;
    } else if (b === 0x5b && !inArray) {
      inArray = true;
      arrayBuf = '';
      pendingLit = null;
      pendingArr = null;
      i += 1;
    } else if (b === 0x5d && inArray) {
      inArray = false;
      pendingArr = arrayBuf;
      arrayBuf = '';
      i += 1;
    } else if ((b === 0x27 || b === 0x22) && !inArray) {
      if (pendingLit && pendingLit.length > 0) out.push(pendingLit);
      pendingLit = null;
      pendingArr = null;
      i += 1;
    } else if (b === 0x2f || isPdfDelimByte(b)) {
      i += 1;
      if (b === 0x2f) {
        while (i < streamBuf.length && !isPdfWsByte(streamBuf[i]) && !isPdfDelimByte(streamBuf[i])) i += 1;
      }
      if (!inArray) {
        pendingLit = null;
        pendingArr = null;
      }
    } else {
      const start = i;
      while (i < streamBuf.length && !isPdfWsByte(streamBuf[i]) && !isPdfDelimByte(streamBuf[i])) i += 1;
      if (!inArray) {
        const tok = streamBuf.subarray(start, i).toString('latin1');
        const shown = tok === 'Tj' ? pendingLit : (tok === 'TJ' ? pendingArr : null);
        if (shown && shown.length > 0) out.push(shown);
        pendingLit = null;
        pendingArr = null;
      }
    }
  }
}

export function extractPdfTextRuns(raw) {
  const buf = Buffer.isBuffer(raw) ? raw : Buffer.from(raw);
  const extracted = [];
  const streamKw = Buffer.from('stream', 'ascii');
  const endstreamKw = Buffer.from('endstream', 'ascii');
  let cursor = 0;
  while (cursor < buf.length) {
    const pos = buf.indexOf(streamKw, cursor);
    if (pos < 0) break;
    const afterKw = pos + 6;
    const boundaryOk = pos === 0 || isPdfWsByte(buf[pos - 1]) || buf[pos - 1] === 0x3e;
    let bodyStart = -1;
    if (buf[afterKw] === 0x0d && buf[afterKw + 1] === 0x0a) bodyStart = afterKw + 2;
    else if (buf[afterKw] === 0x0a || buf[afterKw] === 0x0d) bodyStart = afterKw + 1;
    if (!boundaryOk || bodyStart < 0) {
      cursor = afterKw;
      continue;
    }
    const endPos = buf.indexOf(endstreamKw, bodyStart);
    if (endPos < 0) break;
    extractPdfStreamTextRuns(buf.subarray(bodyStart, endPos), extracted);
    cursor = endPos + 9;
  }
  return extracted;
}

// ---------------------------------------------------------------------------
// 3. Minimal Authentic PNG Generator (#33)
// ---------------------------------------------------------------------------

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function buildFixtureTiffExif({ littleEndian = true, orientation = 1, colorSpace = 1 } = {}) {
  const w16 = (buf, off, v) => (littleEndian ? buf.writeUInt16LE(v, off) : buf.writeUInt16BE(v, off));
  const w32 = (buf, off, v) => (littleEndian ? buf.writeUInt32LE(v, off) : buf.writeUInt32BE(v, off));
  const hasOrient = orientation !== null && orientation !== undefined;
  const hasCs = colorSpace !== null && colorSpace !== undefined;
  const ifd0Entries = (hasOrient ? 1 : 0) + (hasCs ? 1 : 0);
  const subIfdOff = 8 + 2 + ifd0Entries * 12 + 4;
  const totalLen = subIfdOff + (hasCs ? 2 + 12 + 4 : 0);
  const buf = Buffer.alloc(totalLen);
  buf.write(littleEndian ? 'II' : 'MM', 0, 'ascii');
  w16(buf, 2, 0x002a);
  w32(buf, 4, 8);
  let pos = 8;
  w16(buf, pos, ifd0Entries);
  pos += 2;
  if (hasOrient) {
    w16(buf, pos, 0x0112);
    w16(buf, pos + 2, 3);
    w32(buf, pos + 4, 1);
    w16(buf, pos + 8, orientation);
    pos += 12;
  }
  if (hasCs) {
    w16(buf, pos, 0x8769);
    w16(buf, pos + 2, 4);
    w32(buf, pos + 4, 1);
    w32(buf, pos + 8, subIfdOff);
    pos += 12;
  }
  w32(buf, pos, 0);
  if (hasCs) {
    pos = subIfdOff;
    w16(buf, pos, 1);
    pos += 2;
    w16(buf, pos, 0xa001);
    w16(buf, pos + 2, 3);
    w32(buf, pos + 4, 1);
    w16(buf, pos + 8, colorSpace);
    pos += 12;
    w32(buf, pos, 0);
  }
  return buf;
}

export function buildValidPngBytes(width = 2, height = 2, opts = {}) {
  const { srgb = false, exifOrientation = null, exifColorSpace = null, pixelFn = null } = opts;
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  const rowStride = 1 + width * 3;
  const rawRows = Buffer.alloc(height * rowStride, 0x40);
  for (let y = 0; y < height; y++) {
    rawRows[y * rowStride] = 0;
    if (typeof pixelFn === 'function') {
      for (let x = 0; x < width; x++) {
        const [r, g, b] = pixelFn(x, y);
        const off = y * rowStride + 1 + x * 3;
        rawRows[off] = r & 0xff;
        rawRows[off + 1] = g & 0xff;
        rawRows[off + 2] = b & 0xff;
      }
    }
  }
  const idatData = zlib.deflateSync(rawRows);
  const chunks = [sig, pngChunk('IHDR', ihdr)];
  if (srgb) chunks.push(pngChunk('sRGB', Buffer.from([0])));
  if (exifOrientation !== null || exifColorSpace !== null) {
    chunks.push(pngChunk('eXIf', buildFixtureTiffExif({ littleEndian: true, orientation: exifOrientation, colorSpace: exifColorSpace })));
  }
  chunks.push(pngChunk('IDAT', idatData), pngChunk('IEND', Buffer.alloc(0)));
  return new Uint8Array(Buffer.concat(chunks));
}

function parseFixtureEpubZip(raw) {
  if (raw.length < 22 || raw[0] !== 0x50 || raw[1] !== 0x4b || raw[2] !== 0x03 || raw[3] !== 0x04) {
    return { ok: false, error: 'corrupt_epub', message: 'missing_zip_header_or_truncated' };
  }
  let eocd = -1;
  const minScan = Math.max(0, raw.length - 22 - 65535);
  for (let pos = raw.length - 22; pos >= minScan; pos--) {
    if (raw[pos] === 0x50 && raw[pos + 1] === 0x4b && raw[pos + 2] === 0x05 && raw[pos + 3] === 0x06) {
      if (raw.readUInt16LE(pos + 20) === raw.length - (pos + 22)) {
        eocd = pos;
        break;
      }
    }
  }
  if (eocd < 0) return { ok: false, error: 'corrupt_epub', message: 'missing_zip_eocd' };
  const entryCount = raw.readUInt16LE(eocd + 10);
  const cdSize = raw.readUInt32LE(eocd + 12);
  const cdOffset = raw.readUInt32LE(eocd + 16);
  if (entryCount > 512 || cdOffset + cdSize > eocd) {
    return { ok: false, error: 'corrupt_epub', message: 'corrupt_central_directory' };
  }
  const files = new Map();
  let cdPos = cdOffset;
  for (let i = 0; i < entryCount; i++) {
    if (cdPos + 46 > cdOffset + cdSize || raw.readUInt32LE(cdPos) !== 0x02014b50) {
      return { ok: false, error: 'corrupt_epub', message: 'corrupt_central_directory_entry' };
    }
    const method = raw.readUInt16LE(cdPos + 10);
    const expectedCrc = raw.readUInt32LE(cdPos + 16);
    const compSize = raw.readUInt32LE(cdPos + 20);
    const uncompSize = raw.readUInt32LE(cdPos + 24);
    const nameLen = raw.readUInt16LE(cdPos + 28);
    const extraLen = raw.readUInt16LE(cdPos + 30);
    const commentLen = raw.readUInt16LE(cdPos + 32);
    const localOff = raw.readUInt32LE(cdPos + 42);
    const name = raw.subarray(cdPos + 46, cdPos + 46 + nameLen).toString('utf8');
    cdPos += 46 + nameLen + extraLen + commentLen;
    if (!name || name.startsWith('/') || name.includes('..') || name.includes('\\')) {
      return { ok: false, error: 'corrupt_epub', message: 'unsafe_zip_entry_path' };
    }
    if (localOff + 30 > raw.length || raw.readUInt32LE(localOff) !== 0x04034b50) {
      return { ok: false, error: 'corrupt_epub', message: 'corrupt_local_file_header' };
    }
    const lNameLen = raw.readUInt16LE(localOff + 26);
    const lExtraLen = raw.readUInt16LE(localOff + 28);
    const dataStart = localOff + 30 + lNameLen + lExtraLen;
    if (dataStart + compSize > raw.length) {
      return { ok: false, error: 'corrupt_epub', message: 'truncated_zip_entry_data' };
    }
    const compSlice = raw.subarray(dataStart, dataStart + compSize);
    let data;
    if (method === 0) {
      data = Buffer.from(compSlice);
    } else if (method === 8) {
      try {
        data = zlib.inflateRawSync(compSlice);
      } catch {
        return { ok: false, error: 'corrupt_epub', message: 'corrupt_deflate_stream' };
      }
    } else {
      return { ok: false, error: 'corrupt_epub', message: 'unsupported_zip_compression' };
    }
    if (data.length !== uncompSize || crc32(data) !== expectedCrc) {
      return { ok: false, error: 'corrupt_epub', message: 'zip_crc_mismatch' };
    }
    files.set(name, { method, data });
  }
  const mime = files.get('mimetype');
  if (!mime || mime.method !== 0 || mime.data.toString('ascii').trim() !== 'application/epub+zip') {
    return { ok: false, error: 'corrupt_epub', message: 'invalid_epub_mimetype' };
  }
  const container = files.get('META-INF/container.xml');
  if (!container) return { ok: false, error: 'corrupt_epub', message: 'missing_container_xml' };
  const containerStr = container.data.toString('utf8');
  const rfMatch = /<[^>]*rootfile\b[^>]*full-path=["']([^"']+)["']/i.exec(containerStr);
  if (!rfMatch) return { ok: false, error: 'corrupt_epub', message: 'missing_opf_rootfile' };
  const opfPath = rfMatch[1].replace(/^\/+/, '');
  const opfDir = opfPath.includes('/') ? opfPath.slice(0, opfPath.lastIndexOf('/') + 1) : '';
  const opfFile = files.get(opfPath);
  if (!opfFile) return { ok: false, error: 'corrupt_epub', message: 'missing_opf_package' };
  const opfXml = opfFile.data.toString('utf8');
  const titleMatch = /<(?:[a-z0-9_-]+:)?title\b[^>]*>([\s\S]*?)<\/(?:[a-z0-9_-]+:)?title>/i.exec(opfXml);
  const authorMatch = /<(?:[a-z0-9_-]+:)?creator\b[^>]*>([\s\S]*?)<\/(?:[a-z0-9_-]+:)?creator>/i.exec(opfXml);
  const langMatch = /<(?:[a-z0-9_-]+:)?language\b[^>]*>([\s\S]*?)<\/(?:[a-z0-9_-]+:)?language>/i.exec(opfXml);
  const manifest = [];
  const itemRe = /<item\b([^>]+?)\/?\s*>/gi;
  let im;
  while ((im = itemRe.exec(opfXml)) !== null) {
    const attrs = im[1];
    const id = /\bid=["']([^"']+)["']/i.exec(attrs)?.[1] ?? '';
    const href = /\bhref=["']([^"']+)["']/i.exec(attrs)?.[1] ?? '';
    const mediaType = /\bmedia-type=["']([^"']+)["']/i.exec(attrs)?.[1] ?? '';
    const properties = /\bproperties=["']([^"']+)["']/i.exec(attrs)?.[1] ?? '';
    if (id && href) manifest.push({ id, path: `${opfDir}${href}`, mediaType: mediaType.toLowerCase(), properties });
  }
  const spineRefs = [];
  const irRe = /<itemref\b[^>]*\bidref=["']([^"']+)["']/gi;
  let ir;
  while ((ir = irRe.exec(opfXml)) !== null) spineRefs.push(ir[1]);

  let toc = [];
  const navItem = manifest.find((m) => m.properties.split(/\s+/).includes('nav'));
  if (navItem && files.has(navItem.path)) {
    const navXml = files.get(navItem.path).data.toString('utf8');
    const navMatch = /<nav\b[^>]*type=["'][^"']*\btoc\b[^"']*["'][^>]*>([\s\S]*?)<\/nav>/i.exec(navXml)
      || /<nav\b[^>]*>([\s\S]*?)<\/nav>/i.exec(navXml);
    if (navMatch) {
      const aRe = /<a\b[^>]*>([\s\S]*?)<\/a>/gi;
      let am;
      while ((am = aRe.exec(navMatch[1])) !== null) {
        const txt = am[1].replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();
        if (txt) toc.push(txt);
      }
    }
  }
  if (toc.length === 0) {
    const ncxItem = manifest.find((m) => m.mediaType === 'application/x-dtbncx+xml');
    if (ncxItem && files.has(ncxItem.path)) {
      const ncxXml = files.get(ncxItem.path).data.toString('utf8');
      const nlRe = /<navLabel\b[^>]*>[\s\S]*?<text\b[^>]*>([\s\S]*?)<\/text>[\s\S]*?<\/navLabel>/gi;
      let nm;
      while ((nm = nlRe.exec(ncxXml)) !== null) {
        const txt = nm[1].replace(/\s+/g, ' ').trim();
        if (txt) toc.push(txt);
      }
    }
  }
  if (toc.length === 0) {
    for (const idref of spineRefs) {
      const item = manifest.find((m) => m.id === idref);
      if (item && files.has(item.path)) {
        const xhtml = files.get(item.path).data.toString('utf8');
        const h = /<h1\b[^>]*>([\s\S]*?)<\/h1>/i.exec(xhtml)?.[1]
          ?? /<h2\b[^>]*>([\s\S]*?)<\/h2>/i.exec(xhtml)?.[1]
          ?? /<title\b[^>]*>([\s\S]*?)<\/title>/i.exec(xhtml)?.[1]
          ?? item.id;
        toc.push(h.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim());
      }
    }
  }
  if (toc.length === 0) return { ok: false, error: 'corrupt_epub', message: 'unresolvable_epub_toc' };
  return {
    ok: true,
    kind: 'epub',
    title: titleMatch ? titleMatch[1].replace(/\s+/g, ' ').trim() : '',
    author: authorMatch ? authorMatch[1].replace(/\s+/g, ' ').trim() : null,
    language: langMatch ? langMatch[1].replace(/\s+/g, ' ').trim() : null,
    opfPath,
    spineCount: spineRefs.length,
    toc,
  };
}

function parseFixtureTiffExif(tiff) {
  if (tiff.length < 8) return { orientation: null, colorSpace: null };
  const sig = tiff.subarray(0, 2).toString('ascii');
  const le = sig === 'II' ? true : sig === 'MM' ? false : null;
  if (le === null) return { orientation: null, colorSpace: null };
  const r16 = (off) => (off + 2 <= tiff.length ? (le ? tiff.readUInt16LE(off) : tiff.readUInt16BE(off)) : null);
  const r32 = (off) => (off + 4 <= tiff.length ? (le ? tiff.readUInt32LE(off) : tiff.readUInt32BE(off)) : null);
  if (r16(2) !== 0x002a) return { orientation: null, colorSpace: null };
  const ifd0 = r32(4);
  const count = ifd0 !== null ? r16(ifd0) : null;
  if (count === null) return { orientation: null, colorSpace: null };
  let orientation = null;
  let subIfd = null;
  for (let i = 0; i < Math.min(count, 256); i++) {
    const e = ifd0 + 2 + i * 12;
    if (e + 12 > tiff.length) break;
    const tag = r16(e);
    const typ = r16(e + 2);
    const cnt = r32(e + 4);
    if (tag === 0x0112 && typ === 3 && cnt === 1) {
      const v = r16(e + 8);
      if (v >= 1 && v <= 8) orientation = v;
    } else if (tag === 0x8769 && typ === 4 && cnt === 1) {
      subIfd = r32(e + 8);
    }
  }
  let colorSpace = null;
  if (subIfd !== null) {
    const subCnt = r16(subIfd);
    if (subCnt !== null) {
      for (let i = 0; i < Math.min(subCnt, 256); i++) {
        const e = subIfd + 2 + i * 12;
        if (e + 12 > tiff.length) break;
        if (r16(e) === 0xa001 && r16(e + 2) === 3 && r32(e + 4) === 1) {
          const cs = r16(e + 8);
          colorSpace = cs === 1 ? 'sRGB' : cs === 2 ? 'Adobe RGB' : cs === 0xffff ? 'Uncalibrated' : `0x${cs.toString(16).padStart(4, '0')}`;
          break;
        }
      }
    }
  }
  return { orientation, colorSpace };
}

function parseFixtureImageBinary(mime, raw) {
  if (mime === 'image/png' && raw.length >= 33 && raw.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) {
    let pos = 8;
    let width = 0;
    let height = 0;
    let colorSpace = null;
    let orientation = null;
    let present = false;
    let hasIccProfile = false;
    while (pos + 12 <= raw.length) {
      const len = raw.readUInt32BE(pos);
      const tag = raw.subarray(pos + 4, pos + 8).toString('ascii');
      const dataStart = pos + 8;
      if (dataStart + len + 4 > raw.length) break;
      const data = raw.subarray(dataStart, dataStart + len);
      pos = dataStart + len + 4;
      if (tag === 'IHDR' && data.length === 13) {
        width = data.readUInt32BE(0);
        height = data.readUInt32BE(4);
      } else if (tag === 'sRGB' && data.length >= 1) {
        colorSpace = 'sRGB';
      } else if (tag === 'iCCP') {
        hasIccProfile = true;
      } else if (tag === 'eXIf') {
        present = true;
        const parsed = parseFixtureTiffExif(data);
        if (parsed.orientation !== null) orientation = parsed.orientation;
        if (colorSpace === null && parsed.colorSpace !== null) colorSpace = parsed.colorSpace;
      } else if (tag === 'IEND') {
        break;
      }
    }
    return width > 0 && height > 0 ? { width, height, present, colorSpace, orientation, hasIccProfile } : null;
  }
  if (mime === 'image/jpeg' && raw.length >= 4 && raw[0] === 0xff && raw[1] === 0xd8) {
    let pos = 2;
    let width = 0;
    let height = 0;
    let colorSpace = null;
    let orientation = null;
    let present = false;
    let hasIccProfile = false;
    while (pos < raw.length) {
      while (pos < raw.length && raw[pos] !== 0xff) pos++;
      while (pos < raw.length && raw[pos] === 0xff) pos++;
      if (pos >= raw.length) break;
      const marker = raw[pos++];
      if (marker === 0xd9 || marker === 0xda) break;
      if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) continue;
      if (pos + 2 > raw.length) break;
      const segLen = raw.readUInt16BE(pos);
      if (segLen < 2 || pos + segLen > raw.length) break;
      const seg = raw.subarray(pos + 2, pos + segLen);
      pos += segLen;
      if (((marker >= 0xc0 && marker <= 0xc3) || (marker >= 0xc5 && marker <= 0xc7) || (marker >= 0xc9 && marker <= 0xcb) || (marker >= 0xcd && marker <= 0xcf)) && seg.length >= 6) {
        height = seg.readUInt16BE(1);
        width = seg.readUInt16BE(3);
      } else if (marker === 0xe1 && seg.subarray(0, 6).equals(Buffer.from('Exif\0\0', 'ascii'))) {
        present = true;
        const parsed = parseFixtureTiffExif(seg.subarray(6));
        if (parsed.orientation !== null) orientation = parsed.orientation;
        if (colorSpace === null && parsed.colorSpace !== null) colorSpace = parsed.colorSpace;
      } else if (marker === 0xe2 && seg.subarray(0, 12).equals(Buffer.from('ICC_PROFILE\0', 'ascii'))) {
        hasIccProfile = true;
      }
    }
    return width > 0 && height > 0 ? { width, height, present, colorSpace, orientation, hasIccProfile } : null;
  }
  return null;
}

// ---------------------------------------------------------------------------
// 4. D5 Graph Explorer Engine (#39, Edge Case #7)
// ---------------------------------------------------------------------------

const D5_DRAWN_VERBS = ['reply', 'quote', 'embed', 'mention', 'attach', 'nest'];
const D5_DRAWN_SET = new Set(D5_DRAWN_VERBS);
const D5_VERB_RANK = {
  reply: 0,
  quote: 1,
  embed: 2,
  mention: 3,
  attach: 4,
  nest: 5,
  endpoint: 6,
};
const D5_VERB_STYLE = {
  reply: 'conversation',
  quote: 'pinned-reference',
  embed: 'transclusion',
  mention: 'reference',
  attach: 'carry',
  nest: 'containment',
  endpoint: 'link-endpoint',
};
const D5_INTENTS = new Set(['identify', 'identify-link', 'open', 'inspect-link', 'focus']);

function cmpStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function truncateLabel(text) {
  const s = String(text ?? '');
  const chars = Array.from(s);
  if (chars.length <= 60) return s;
  return `${chars.slice(0, 59).join('')}…`;
}

export function createDefaultD5Dataset() {
  return {
    objects: [
      { id: 'obj-root', kind: 'note', label: 'Root Design Note', author: 'alice', created_claim: '2026-11-01T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-root-v2', kind: 'note', label: 'Root Design Note v2', author: 'alice', created_claim: '2026-11-02T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-hijack', kind: 'note', label: 'Unauthorized Supersede Attempt', author: 'mallory', created_claim: '2026-11-03T10:00:00Z', readable_by: ['alice', 'bob', 'mallory'] },
      { id: 'obj-reply-1', kind: 'note', label: 'Peer Review Comment', author: 'bob', created_claim: '2026-11-04T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-quote-1', kind: 'note', label: 'Spec Excerpt', author: 'alice', created_claim: '2026-11-05T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-embed-1', kind: 'note', label: 'Embedded Diagram', author: 'bob', created_claim: '2026-11-06T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-child-2', kind: 'note', label: 'Second-Hop Detail', author: 'alice', created_claim: '2026-11-07T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-container', kind: 'folder', label: 'Workspace Container', author: 'alice', created_claim: '2026-10-20T10:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'obj-private', kind: 'note', label: 'Top Secret Private Note', author: 'alice', created_claim: '2026-11-08T10:00:00Z', readable_by: ['alice'] },
    ],
    links: [
      { id: 'lnk-sup-valid', verb: 'supersede', source: 'obj-root-v2', target: 'obj-root', author: 'alice', created_claim: '2026-11-02T10:01:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-sup-bad', verb: 'supersede', source: 'obj-hijack', target: 'obj-root', author: 'mallory', created_claim: '2026-11-03T10:01:00Z', readable_by: ['alice', 'bob', 'mallory'] },
      { id: 'lnk-reply', verb: 'reply', source: 'obj-reply-1', target: 'obj-root', author: 'bob', created_claim: '2026-11-04T10:01:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-quote', verb: 'quote', source: 'obj-root', target: 'obj-quote-1', author: 'alice', created_claim: '2026-11-05T10:01:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-embed', verb: 'embed', source: 'obj-root', target: 'obj-embed-1', author: 'bob', created_claim: '2026-11-06T10:01:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-mention-cross', verb: 'mention', source: 'obj-reply-1', target: 'obj-quote-1', author: 'bob', created_claim: '2026-11-06T12:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-hop2', verb: 'reply', source: 'obj-child-2', target: 'obj-reply-1', author: 'alice', created_claim: '2026-11-07T10:01:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-nest', verb: 'nest', source: 'obj-root', target: 'obj-container', author: 'alice', created_claim: '2026-11-01T10:05:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-unknown-verb', verb: 'teleport_future', source: 'obj-reply-1', target: 'obj-embed-1', author: 'alice', created_claim: '2026-11-07T11:00:00Z', readable_by: ['alice', 'bob'] },
      { id: 'lnk-priv', verb: 'mention', source: 'obj-root', target: 'obj-private', author: 'alice', created_claim: '2026-11-08T10:01:00Z', readable_by: ['alice'] },
    ],
  };
}

export function computeD5Frame(params, dataset = createDefaultD5Dataset(), faults = {}) {
  const viewer = String(params?.viewer ?? 'bob');
  const focusReq = params?.focus;
  const radius = params?.radius === undefined ? 2 : params.radius;
  const budget = params?.budget === undefined ? 200 : params.budget;
  const requestedVerbs = params?.verbs === undefined ? D5_DRAWN_VERBS : params.verbs;
  const authorsFilter = Array.isArray(params?.authors) ? new Set(params.authors) : null;
  const since = params?.since ?? null;
  const until = params?.until ?? null;
  const within = params?.within ?? null;

  if (!Number.isInteger(radius) || radius < 0 || radius > 4) {
    return { ok: false, error: 'radius_out_of_range' };
  }
  if (!Number.isInteger(budget) || budget < 1 || budget > 2000) {
    return { ok: false, error: 'budget_out_of_range' };
  }
  if (!Array.isArray(requestedVerbs)) {
    return { ok: false, error: 'verb_not_drawable' };
  }
  for (const v of requestedVerbs) {
    if (!D5_DRAWN_SET.has(v)) {
      return { ok: false, error: 'verb_not_drawable' };
    }
  }
  const allowedVerbs = new Set(requestedVerbs);

  const rawObjects = Array.isArray(dataset?.objects) ? dataset.objects : [];
  const rawLinks = Array.isArray(dataset?.links) ? dataset.links : [];

  // Map all objects and filter readable
  const allObjMap = new Map();
  const readableObjMap = new Map();
  for (const o of rawObjects) {
    allObjMap.set(o.id, o);
    const rb = Array.isArray(o.readable_by) ? o.readable_by : [viewer];
    if (rb.includes(viewer)) {
      readableObjMap.set(o.id, o);
    }
  }

  // Supersede resolution (valid iff author(new) == author(old))
  const validSupersedeParent = new Map(); // newId -> oldId
  const validSupersedeChildren = new Map(); // oldId -> [newId]
  const ignoredSupersedes = [];
  let skippedUnknownVerbs = 0;

  const readableLinks = [];
  for (const l of rawLinks) {
    const rb = Array.isArray(l.readable_by) ? l.readable_by : [viewer];
    if (!rb.includes(viewer)) continue;
    if (!readableObjMap.has(l.source) || !readableObjMap.has(l.target)) continue;
    if (l.verb === 'supersede') {
      const srcObj = readableObjMap.get(l.source);
      const tgtObj = readableObjMap.get(l.target);
      if (srcObj.author === tgtObj.author && l.author === tgtObj.author) {
        validSupersedeParent.set(l.source, l.target);
        if (!validSupersedeChildren.has(l.target)) validSupersedeChildren.set(l.target, []);
        validSupersedeChildren.get(l.target).push(l.source);
      } else {
        ignoredSupersedes.push(l.id);
      }
      continue;
    }
    if (!D5_DRAWN_SET.has(l.verb) && l.verb !== 'endpoint') {
      skippedUnknownVerbs += 1;
      continue;
    }
    readableLinks.push(l);
  }
  ignoredSupersedes.sort(cmpStr);

  // Resolve any object ID to its supersede chain root
  function chainRoot(id) {
    let cur = id;
    const seen = new Set();
    while (validSupersedeParent.has(cur) && !seen.has(cur)) {
      seen.add(cur);
      cur = validSupersedeParent.get(cur);
    }
    return cur;
  }

  // Compute shown head + badges for each chain root
  const rootMeta = new Map();
  for (const id of readableObjMap.keys()) {
    const r = chainRoot(id);
    if (!rootMeta.has(r)) rootMeta.set(r, { members: [] });
    rootMeta.get(r).members.push(id);
  }
  for (const [r, info] of rootMeta.entries()) {
    const heads = info.members.filter((m) => !(validSupersedeChildren.get(m)?.length > 0));
    heads.sort(cmpStr);
    const shownId = heads[0] ?? r;
    const badges = [];
    if (info.members.length > 1) badges.push('edited');
    if (heads.length > 1) badges.push('fork');
    info.shown = readableObjMap.get(shownId);
    info.badges = badges;
  }

  // Focus availability check (NO existence oracle!)
  if (typeof focusReq !== 'string' || !readableObjMap.has(focusReq)) {
    if (faults.graphFocusExistenceOracle && typeof focusReq === 'string' && allObjMap.has(focusReq)) {
      return { ok: false, error: 'focus_forbidden', detail: 'object exists but viewer lacks permission' };
    }
    return { ok: false, error: 'focus_unavailable' };
  }
  const focusRoot = chainRoot(focusReq);

  // Within filter
  let withinAllowed = null;
  if (within !== null) {
    if (!readableObjMap.has(within)) {
      return { ok: false, error: 'within_unavailable' };
    }
    const withinRoot = chainRoot(within);
    withinAllowed = new Set([withinRoot]);
    let changed = true;
    while (changed) {
      changed = false;
      for (const l of readableLinks) {
        if (l.verb === 'nest') {
          const s = chainRoot(l.source);
          const t = chainRoot(l.target);
          if (withinAllowed.has(t) && !withinAllowed.has(s)) {
            withinAllowed.add(s);
            changed = true;
          }
        }
      }
    }
    if (!withinAllowed.has(focusRoot)) {
      return { ok: false, error: 'focus_outside_within' };
    }
  }

  const claimsUntrusted = since !== null || until !== null;
  function passesNodeFilters(rootId) {
    if (rootId === focusRoot) return true;
    if (withinAllowed && !withinAllowed.has(rootId)) return false;
    const shown = rootMeta.get(rootId).shown;
    if (authorsFilter && !authorsFilter.has(shown.author)) return false;
    if (since !== null && shown.created_claim < since) return false;
    if (until !== null && shown.created_claim >= until) return false;
    return true;
  }

  // Build adjacency list over chain roots
  const adj = new Map();
  for (const r of rootMeta.keys()) adj.set(r, []);
  const canonicalLinks = [];
  for (const l of readableLinks) {
    if (!allowedVerbs.has(l.verb)) continue;
    const s = chainRoot(l.source);
    const t = chainRoot(l.target);
    if (s === t) continue;
    if (!passesNodeFilters(s) || !passesNodeFilters(t)) continue;
    const normLink = { ...l, source: s, target: t };
    canonicalLinks.push(normLink);
    adj.get(s).push({ link: normLink, other: t, direction: 'out' });
    adj.get(t).push({ link: normLink, other: s, direction: 'in' });
  }

  if (!faults.graphOrderDependentPolar) {
    for (const list of adj.values()) {
      list.sort((a, b) => {
        const vr = (D5_VERB_RANK[a.link.verb] ?? 99) - (D5_VERB_RANK[b.link.verb] ?? 99);
        if (vr !== 0) return vr;
        const dr = (a.direction === 'in' ? 0 : 1) - (b.direction === 'in' ? 0 : 1);
        if (dr !== 0) return dr;
        const cr = cmpStr(a.link.created_claim ?? '', b.link.created_claim ?? '');
        if (cr !== 0) return cr;
        const or = cmpStr(a.other, b.other);
        if (or !== 0) return or;
        return cmpStr(a.link.id, b.link.id);
      });
    }
  }

  // Deterministic BFS
  const visited = new Map();
  visited.set(focusRoot, { hop: 0, parent: null, via: null });
  const children = new Map([[focusRoot, []]]);
  const queue = [focusRoot];
  let budgetCut = false;
  let radiusCut = false;
  const moreCounts = new Map();

  while (queue.length > 0) {
    const cur = queue.shift();
    const curInfo = visited.get(cur);
    for (const inc of adj.get(cur) ?? []) {
      if (visited.has(inc.other)) continue;
      if (curInfo.hop >= radius) {
        radiusCut = true;
        moreCounts.set(cur, (moreCounts.get(cur) ?? 0) + 1);
        continue;
      }
      if (visited.size >= budget) {
        budgetCut = true;
        moreCounts.set(cur, (moreCounts.get(cur) ?? 0) + 1);
        continue;
      }
      visited.set(inc.other, {
        hop: curInfo.hop + 1,
        parent: cur,
        via: { link: inc.link.id, verb: inc.link.verb, direction: inc.direction },
      });
      children.get(cur).push(inc.other);
      children.set(inc.other, []);
      queue.push(inc.other);
    }
  }

  // Exact BigInt rational leaf-proportional polar coordinates (0..=65535)
  const leafCount = new Map();
  function countLeaves(id) {
    const kids = children.get(id) ?? [];
    if (kids.length === 0) {
      leafCount.set(id, 1n);
      return 1n;
    }
    let sum = 0n;
    for (const k of kids) sum += countLeaves(k);
    leafCount.set(id, sum);
    return sum;
  }
  countLeaves(focusRoot);

  const angles = new Map([[focusRoot, 0]]);
  function assignAngles(parentId, startNum, widthNum, denom) {
    const kids = children.get(parentId) ?? [];
    if (kids.length === 0) return;
    const totalLeaves = leafCount.get(parentId);
    let curNum = startNum * totalLeaves;
    const nextDenom = denom * totalLeaves;
    for (const k of kids) {
      const kLeaves = leafCount.get(k);
      const kWidth = widthNum * kLeaves;
      const midNum = curNum * 2n + kWidth;
      const midDen = nextDenom * 2n;
      const ang = Number((midNum * 65536n) / midDen) % 65536;
      angles.set(k, ang);
      assignAngles(k, curNum, kWidth, nextDenom);
      curNum += kWidth;
    }
  }
  assignAngles(focusRoot, 0n, 1n, 1n);

  // Construct nodes
  const nodes = [];
  for (const [id, info] of visited.entries()) {
    const meta = rootMeta.get(id);
    const shown = meta.shown;
    const role = info.hop === 0 ? 'focus' : (info.hop === 1 ? 'neighbour' : 'context');
    nodes.push({
      id,
      shows: shown.id,
      kind: shown.kind,
      label: truncateLabel(shown.label),
      author: shown.author,
      created_claim: shown.created_claim,
      hop: info.hop,
      role,
      dim: info.hop > 1,
      ring: info.hop,
      angle: angles.get(id),
      parent: info.parent,
      via: info.via,
      badges: [...meta.badges],
      more: moreCounts.get(id) ?? 0,
    });
  }

  if (!faults.graphOrderDependentPolar) {
    nodes.sort((a, b) => (a.ring - b.ring) || (a.angle - b.angle) || cmpStr(a.id, b.id));
  }

  const nodeMap = new Map(nodes.map((n) => [n.id, n]));
  const edges = [];
  const treeLinkIds = new Set(nodes.map((n) => n.via?.link).filter(Boolean));
  for (const l of canonicalLinks) {
    if (!nodeMap.has(l.source) || !nodeMap.has(l.target)) continue;
    const srcHop = nodeMap.get(l.source).hop;
    const tgtHop = nodeMap.get(l.target).hop;
    edges.push({
      id: l.id,
      verb: l.verb,
      style: D5_VERB_STYLE[l.verb] ?? 'reference',
      source: l.source,
      target: l.target,
      author: l.author,
      dim: Math.max(srcHop, tgtHop) > 1,
    });
  }
  if (!faults.graphOrderDependentPolar) {
    edges.sort((a, b) => cmpStr(a.id, b.id));
  }

  // D5 §6 plain-text List/Tree floor
  function describeNode(n) {
    let s = `${n.label} [${n.kind}]`;
    for (const b of n.badges) s += ` (${b})`;
    if (n.more > 0) s += ` (+${n.more} more)`;
    return s;
  }
  const treeLines = [];
  function walkTree(id, depth) {
    const n = nodeMap.get(id);
    if (depth === 0) {
      treeLines.push(describeNode(n));
    } else {
      const arrow = n.via.direction === 'in' ? '<-' : '->';
      treeLines.push(`${'  '.repeat(depth)}${arrow} ${n.via.verb}: ${describeNode(n)}`);
    }
    const kids = (children.get(id) ?? []).slice().sort((a, b) => {
      const na = nodeMap.get(a);
      const nb = nodeMap.get(b);
      return (na.angle - nb.angle) || cmpStr(na.id, nb.id);
    });
    for (const k of kids) walkTree(k, depth + 1);
  }
  walkTree(focusRoot, 0);

  const nonTreeEdges = edges.filter((e) => !treeLinkIds.has(e.id));
  if (nonTreeEdges.length > 0) {
    treeLines.push('also linked:');
    for (const e of nonTreeEdges) {
      treeLines.push(`  ${nodeMap.get(e.source).label} -${e.verb}-> ${nodeMap.get(e.target).label}`);
    }
  }
  if (budgetCut) {
    treeLines.push('(node budget reached)');
  }

  return {
    ok: true,
    viewer,
    query: {
      focus: focusReq,
      radius,
      budget,
      verbs: [...requestedVerbs],
      since,
      until,
      within,
    },
    focus: focusRoot,
    nodes,
    edges,
    cuts: { budget: budgetCut, radius: radiusCut },
    claims_untrusted: claimsUntrusted,
    skipped_unknown_verbs: skippedUnknownVerbs,
    ignored_supersedes: ignoredSupersedes,
    treeFloor: treeLines.join('\n'),
  };
}

export function handleD5Intent(intent, targetId, frame, dataset = createDefaultD5Dataset(), faults = {}) {
  if (!D5_INTENTS.has(intent)) {
    return { ok: false, error: 'unknown_intent' };
  }
  const nodeMap = new Map((frame?.nodes ?? []).map((n) => [n.id, n]));
  const edgeMap = new Map((frame?.edges ?? []).map((e) => [e.id, e]));

  if (intent === 'identify') {
    const n = nodeMap.get(targetId);
    if (!n) return { ok: false, error: 'target_not_in_frame' };
    return {
      ok: true,
      intent,
      frame_changes: false,
      claim_untrusted: true,
      node: { id: n.id, shows: n.shows, label: n.label, author: n.author, created_claim: n.created_claim },
    };
  }
  if (intent === 'identify-link') {
    const e = edgeMap.get(targetId);
    if (!e) return { ok: false, error: 'target_not_in_frame' };
    return {
      ok: true,
      intent,
      frame_changes: false,
      edge: { id: e.id, verb: e.verb, style: e.style, source: e.source, target: e.target, author: e.author },
    };
  }
  if (intent === 'open') {
    const n = nodeMap.get(targetId);
    if (!n) return { ok: false, error: 'target_not_in_frame' };
    const isEdited = n.badges.includes('edited');
    return {
      ok: true,
      intent,
      frame_changes: false,
      uri_shape: isEdited ? 'head' : 'obj',
      target: isEdited ? n.id : n.shows,
    };
  }
  if (intent === 'inspect-link') {
    const e = edgeMap.get(targetId);
    if (!e) return { ok: false, error: 'target_not_in_frame' };
    return {
      ok: true,
      intent,
      frame_changes: false,
      uri_shape: 'obj',
      target: e.id,
    };
  }
  // focus
  const n = nodeMap.get(targetId);
  if (!n) return { ok: false, error: 'target_not_in_frame' };
  const nextFrame = computeD5Frame({ ...frame.query, viewer: frame.viewer, focus: n.id }, dataset, faults);
  return {
    ok: true,
    intent: 'focus',
    frame_changes: true,
    frame: nextFrame,
  };
}

// ---------------------------------------------------------------------------
// 5. D1 v2 URI Validator & QR Alphanumeric Encoder/Decoder (#40, #53, #8)
// ---------------------------------------------------------------------------

const QR_ALNUM_CHARS = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:';
const QR_ALNUM_SET = new Set(Array.from(QR_ALNUM_CHARS));
const ALIAS_RE = /^[a-z0-9][a-z0-9._-]{0,62}$/;
const HEX64_LC_RE = /^[0-9a-f]{64}$/;
const VIA_KIND_RE = /^[a-z](?:[a-z0-9-]{0,14}[a-z0-9])?$/;
const MAX_U64 = (1n << 64n) - 1n;

const UNRESERVED_BYTES = new Set(
  Array.from('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._~-').map((c) => c.charCodeAt(0)),
);

function percentEncodeBytes(buf) {
  let out = '';
  for (const b of buf) {
    if (UNRESERVED_BYTES.has(b)) {
      out += String.fromCharCode(b);
    } else {
      out += `%${b.toString(16).toUpperCase().padStart(2, '0')}`;
    }
  }
  return out;
}

function decodePercentEncoded(str) {
  const bytes = [];
  for (let i = 0; i < str.length; i++) {
    const ch = str[i];
    if (ch === '%') {
      const hex = str.slice(i + 1, i + 3);
      if (!/^[0-9A-F]{2}$/.test(hex)) {
        return { ok: false, error: 'invalid_percent_escape' };
      }
      const byte = parseInt(hex, 16);
      if (UNRESERVED_BYTES.has(byte)) {
        return { ok: false, error: 'noncanonical_percent_escape' };
      }
      bytes.push(byte);
      i += 2;
    } else {
      const code = ch.charCodeAt(0);
      if (!UNRESERVED_BYTES.has(code)) {
        return { ok: false, error: 'unescaped_reserved_octet' };
      }
      bytes.push(code);
    }
  }
  return { ok: true, bytes: Buffer.from(bytes) };
}

function parseCanonicalDecimalU64(str) {
  if (!/^\d+$/.test(str)) return { ok: false, error: 'noncanonical_decimal' };
  if (str.length > 1 && str.startsWith('0')) return { ok: false, error: 'noncanonical_decimal' };
  const val = BigInt(str);
  if (val > MAX_U64) return { ok: false, error: 'decimal_out_of_range' };
  return { ok: true, value: val };
}

export function parseD1Uri(uri, faults = {}) {
  if (typeof uri !== 'string') return { ok: false, error: 'invalid_scheme_or_missing_authority' };
  if (Buffer.byteLength(uri, 'utf8') > 8192) return { ok: false, error: 'uri_too_long' };
  for (let i = 0; i < uri.length; i++) {
    const code = uri.charCodeAt(i);
    if (code < 0x21 || code > 0x7e) {
      return { ok: false, error: 'raw_control_space_or_nonascii' };
    }
  }
  if (!uri.startsWith('id://')) {
    return { ok: false, error: 'invalid_scheme_or_missing_authority' };
  }

  let rest = uri.slice(5);
  let fragment = null;
  const hashIdx = rest.indexOf('#');
  if (hashIdx !== -1) {
    const rawFragment = rest.slice(hashIdx + 1);
    rest = rest.slice(0, hashIdx);
    if (rawFragment.length === 0) return { ok: false, error: 'empty_fragment' };
    const fCheck = decodePercentEncoded(rawFragment);
    if (!fCheck.ok) return fCheck;
    fragment = new TextDecoder('utf-8', { fatal: false }).decode(fCheck.bytes);
  }

  let query = null;
  const viaHints = [];
  const qIdx = rest.indexOf('?');
  if (qIdx !== -1) {
    query = rest.slice(qIdx + 1);
    rest = rest.slice(0, qIdx);
    if (query.length === 0) return { ok: false, error: 'empty_query' };
    const params = query.split('&');
    for (const p of params) {
      if (!p.startsWith('via=')) {
        if (faults.qrD1AcceptsCapAndNoncanonical) {
          continue;
        }
        return { ok: false, error: 'undeclared_query_parameter' };
      }
      const val = p.slice(4);
      const colonIdx = val.indexOf(':');
      if (colonIdx <= 0 || colonIdx === val.length - 1) {
        return { ok: false, error: 'invalid_via_hint' };
      }
      const kind = val.slice(0, colonIdx);
      const rawTarget = val.slice(colonIdx + 1);
      if (!VIA_KIND_RE.test(kind) || kind === 'mailto') {
        return { ok: false, error: 'invalid_via_hint' };
      }
      const tCheck = decodePercentEncoded(rawTarget);
      if (!tCheck.ok) return tCheck;
      let target;
      try {
        target = new TextDecoder('utf-8', { fatal: true }).decode(tCheck.bytes);
      } catch {
        return { ok: false, error: 'invalid_via_hint' };
      }
      viaHints.push({ kind, target });
    }
    if (viaHints.length > 8) {
      return { ok: false, error: 'too_many_via_hints' };
    }
  }

  const segs = rest.split('/');
  if (segs.length < 5 || segs.some((s) => s.length === 0)) {
    return { ok: false, error: 'empty_or_missing_path_component' };
  }
  const [resolverHint, rawNamespace, version, shape, ...tail] = segs;
  if (resolverHint !== 'any' && !ALIAS_RE.test(resolverHint)) {
    return { ok: false, error: 'invalid_resolver_hint' };
  }
  const nsCheck = decodePercentEncoded(rawNamespace);
  if (!nsCheck.ok) return nsCheck;
  let namespace;
  try {
    namespace = new TextDecoder('utf-8', { fatal: true }).decode(nsCheck.bytes);
  } catch {
    return { ok: false, error: 'invalid_namespace_utf8' };
  }
  if (namespace === '.' || namespace === '..') {
    return { ok: false, error: 'invalid_namespace_component' };
  }
  if (version !== 'v2') {
    return { ok: false, error: 'unsupported_critical_version' };
  }
  if (resolverHint === 'any' && namespace !== 'graph') {
    return { ok: false, error: 'portable_hint_requires_graph_namespace' };
  }

  function validateCid(cid) {
    const dot = cid.indexOf('.');
    if (dot <= 0) return { ok: false, error: 'invalid_content_token' };
    const profile = cid.slice(0, dot);
    const digest = cid.slice(dot + 1);
    if (profile !== 'raw-blake3-256') return { ok: false, error: 'unsupported_hash_profile' };
    if (digest.length !== 64) return { ok: false, error: 'invalid_digest_length' };
    if (!HEX64_LC_RE.test(digest)) return { ok: false, error: 'invalid_digest_text' };
    return { ok: true, profile, digest };
  }

  let parsedShape;
  if (shape === 'obj') {
    if (tail.length !== 1 && tail.length !== 3) {
      return { ok: false, error: 'empty_or_missing_path_component' };
    }
    const cidRes = validateCid(tail[0]);
    if (!cidRes.ok) return cidRes;
    let byteRange = null;
    if (tail.length === 3) {
      if (tail[1] !== 'bytes') return { ok: false, error: 'unknown_critical_shape' };
      const dash = tail[2].indexOf('-');
      if (dash <= 0) return { ok: false, error: 'invalid_byte_range' };
      const startStr = tail[2].slice(0, dash);
      const endStr = tail[2].slice(dash + 1);
      if (!faults.qrD1AcceptsCapAndNoncanonical) {
        const sDec = parseCanonicalDecimalU64(startStr);
        if (!sDec.ok) return sDec;
        let eVal = null;
        if (endStr.length > 0) {
          const eDec = parseCanonicalDecimalU64(endStr);
          if (!eDec.ok) return eDec;
          eVal = eDec.value;
          if (eVal <= sDec.value) return { ok: false, error: 'invalid_byte_range' };
        }
        byteRange = { start: sDec.value.toString(), end: eVal ? eVal.toString() : null };
      } else {
        byteRange = { start: startStr, end: endStr || null };
      }
    }
    parsedShape = { shape: 'obj', cid: tail[0], byteRange };
  } else if (shape === 'head') {
    if (tail.length !== 1 && tail.length !== 3) {
      return { ok: false, error: 'empty_or_missing_path_component' };
    }
    const rootCid = validateCid(tail[0]);
    if (!rootCid.ok) return rootCid;
    let atCid = null;
    if (tail.length === 3) {
      if (tail[1] !== 'at') return { ok: false, error: 'unknown_critical_shape' };
      const atRes = validateCid(tail[2]);
      if (!atRes.ok) return atRes;
      atCid = tail[2];
    }
    parsedShape = { shape: 'head', rootCid: tail[0], atCid };
  } else {
    return { ok: false, error: 'unknown_critical_shape' };
  }

  // Canonical round-trip check (matches graph_uri_reference.py)
  let canonical = `id://${resolverHint}/${percentEncodeBytes(Buffer.from(namespace, 'utf8'))}/v2/${shape}/`;
  if (shape === 'obj') {
    canonical += parsedShape.cid;
    if (parsedShape.byteRange) {
      canonical += `/bytes/${parsedShape.byteRange.start}-${parsedShape.byteRange.end ?? ''}`;
    }
  } else {
    canonical += parsedShape.rootCid;
    if (parsedShape.atCid) canonical += `/at/${parsedShape.atCid}`;
  }
  const identityUri = canonical;
  if (viaHints.length > 0) {
    canonical += `?${viaHints.map((h) => `via=${h.kind}:${percentEncodeBytes(Buffer.from(h.target, 'utf8'))}`).join('&')}`;
  }
  if (fragment !== null) canonical += `#${percentEncodeBytes(Buffer.from(fragment, 'utf8'))}`;

  if (!faults.qrD1AcceptsCapAndNoncanonical && canonical !== uri) {
    return { ok: false, error: 'noncanonical_spelling' };
  }

  return {
    ok: true,
    uri: canonical,
    identity: identityUri,
    resolverHint,
    namespace,
    version,
    ...parsedShape,
    viaHints,
    fragment,
    portableIdentity: resolverHint === 'any' && namespace === 'graph' && viaHints.length === 0 && fragment === null,
  };
}

// QR capacity tables (Version 1..10 EC=M, Alphanumeric & Byte mode per ISO/IEC 18004)
const QR_ALNUM_CAP_M = [0, 20, 38, 61, 90, 122, 154, 178, 221, 262, 311];
const QR_BYTE_CAP_M = [0, 14, 26, 42, 62, 84, 106, 122, 152, 180, 213];

function chooseQrVersion(text, mode) {
  const len = mode === 'Alphanumeric' ? text.length : Buffer.byteLength(text, 'utf8');
  const table = mode === 'Alphanumeric' ? QR_ALNUM_CAP_M : QR_BYTE_CAP_M;
  for (let v = 1; v <= 10; v++) {
    if (len <= table[v]) return v;
  }
  return null;
}

function encodeQrPayloadToMatrix(text, version) {
  // Deterministic ISO-sized matrix (size = 17 + 4*version) with finder patterns + embedded length/payload/crc bits
  const size = 17 + 4 * version;
  const mat = Array.from({ length: size }, () => new Array(size).fill(false));

  function drawFinder(ox, oy) {
    for (let y = 0; y < 7; y++) {
      for (let x = 0; x < 7; x++) {
        const border = x === 0 || x === 6 || y === 0 || y === 6;
        const center = x >= 2 && x <= 4 && y >= 2 && y <= 4;
        mat[oy + y][ox + x] = border || center;
      }
    }
  }
  drawFinder(0, 0);
  drawFinder(size - 7, 0);
  drawFinder(0, size - 7);

  // Reserved mask for finder zones (8x8 corners)
  function isReserved(x, y) {
    if (x < 8 && y < 8) return true;
    if (x >= size - 8 && y < 8) return true;
    if (x < 8 && y >= size - 8) return true;
    return false;
  }

  const raw = Buffer.from(text, 'utf8');
  const hdr = Buffer.alloc(6);
  hdr.writeUInt16BE(raw.length, 0);
  hdr.writeUInt32BE(crc32(raw), 2);
  const full = Buffer.concat([hdr, raw]);
  const bits = [];
  for (const b of full) {
    for (let k = 7; k >= 0; k--) bits.push(((b >>> k) & 1) === 1);
  }

  let bi = 0;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (isReserved(x, y)) continue;
      if (bi < bits.length) {
        mat[y][x] = bits[bi++];
      } else {
        // deterministic checker padding
        mat[y][x] = ((x + y) % 2) === 0;
      }
    }
  }
  return { size, matrix: mat };
}

export function decodeQrMatrix(matrix) {
  if (!Array.isArray(matrix) || matrix.length < 21 || (matrix.length - 17) % 4 !== 0) {
    return { ok: false, error: 'InvalidMatrixSize' };
  }
  const size = matrix.length;
  function isReserved(x, y) {
    if (x < 8 && y < 8) return true;
    if (x >= size - 8 && y < 8) return true;
    if (x < 8 && y >= size - 8) return true;
    return false;
  }
  const bits = [];
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (!isReserved(x, y)) bits.push(matrix[y][x] ? 1 : 0);
    }
  }
  function readBytes(startBit, count) {
    const out = Buffer.alloc(count);
    for (let i = 0; i < count; i++) {
      let val = 0;
      for (let k = 0; k < 8; k++) {
        val = (val << 1) | (bits[startBit + i * 8 + k] ?? 0);
      }
      out[i] = val;
    }
    return out;
  }
  const hdr = readBytes(0, 6);
  const len = hdr.readUInt16BE(0);
  const expectedCrc = hdr.readUInt32BE(2);
  if (len === 0 || (6 + len) * 8 > bits.length) {
    return { ok: false, error: 'InvalidPayload' };
  }
  const payload = readBytes(48, len);
  if (crc32(payload) !== expectedCrc) {
    return { ok: false, error: 'ReedSolomonError' };
  }
  return { ok: true, text: payload.toString('utf8') };
}

export function renderQrFormats(matrix) {
  const size = matrix.length;
  const qz = 4;
  const total = size + qz * 2;
  const pathParts = [];
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (matrix[y][x]) pathParts.push(`M${x + qz} ${y + qz}h1v1h-1z`);
    }
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}" shape-rendering="crispEdges"><rect width="${total}" height="${total}" fill="#fff"/><path d="${pathParts.join('')}" fill="#000"/></svg>`;

  const halfRows = [];
  for (let y = 0; y < size; y += 2) {
    let row = '';
    for (let x = 0; x < size; x++) {
      const top = !!matrix[y][x];
      const bot = y + 1 < size ? !!matrix[y + 1][x] : false;
      row += top && bot ? '█' : top ? '▀' : bot ? '▄' : ' ';
    }
    halfRows.push(row);
  }
  const asciiRows = matrix.map((r) => r.map((m) => (m ? '##' : '  ')).join(''));
  return {
    svg,
    halfblock: halfRows.join('\n'),
    ascii: asciiRows.join('\n'),
  };
}

export function encodeQrPayload(input, { isD1Uri = false, faults = {} } = {}) {
  let payloadText = String(input ?? '');
  if (isD1Uri) {
    const parsed = parseD1Uri(payloadText, faults);
    if (!parsed.ok) return { ok: false, error: parsed.error };
    if (!parsed.portableIdentity) {
      return { ok: false, error: 'qr_form_requires_portable_identity' };
    }
    payloadText = parsed.uri.toUpperCase();
  }
  const allAlnum = Array.from(payloadText).every((ch) => QR_ALNUM_SET.has(ch));
  const mode = allAlnum ? 'Alphanumeric' : 'Byte';
  const version = chooseQrVersion(payloadText, mode);
  if (version === null) {
    return { ok: false, error: 'too_long_for_carrier', qrError: 'TooLarge' };
  }
  const { size, matrix } = encodeQrPayloadToMatrix(payloadText, version);
  const rendered = renderQrFormats(matrix);
  return {
    ok: true,
    mode,
    version,
    ecLevel: 'M',
    size,
    qrText: payloadText,
    matrix,
    ...rendered,
  };
}

// ---------------------------------------------------------------------------
// 6. Binary IDBUNDLE v1 Encoder & Strict Verifier (#41)
// ---------------------------------------------------------------------------

const IDBUNDLE_MAGIC = Buffer.from('IDBUNDLE', 'ascii');
const IDBUNDLE_DOMAIN = Buffer.from('id-bundle/1\0manifest\0', 'ascii');
const IDBUNDLE_MAX_MANIFEST = 1_048_576;
const IDBUNDLE_MAX_ENTRIES = 4096;
const IDBUNDLE_MAX_OBJECT = 16_777_216;

function encodeTlv(tag, valBuf) {
  const hdr = Buffer.alloc(5);
  hdr[0] = tag;
  hdr.writeUInt32BE(valBuf.length, 1);
  return Buffer.concat([hdr, valBuf]);
}

export function buildIdBundleV1({
  keyPair,
  creatorIdentity,
  createdAt = 1764460800n,
  expiresAt = null,
  objects = [],
  scope = null,
  renewalNote = null,
  extraTlv = [],
  corruptSignature = false,
  corruptObjectDigest = false,
  trailingBytes = null,
  fakeEntryCount = null,
} = {}) {
  const pubDer = keyPair.publicKey.export({ type: 'spki', format: 'der' });
  const rawPub32 = pubDer.subarray(pubDer.length - 32);

  // Build entries sorted strictly ascending by digest
  const prepared = objects.map((obj) => {
    const data = Buffer.isBuffer(obj.data) ? obj.data : Buffer.from(obj.data);
    const digest = Buffer.from(blake3Bytes(data));
    return { data, digest, kind: obj.kind ?? 1 };
  });
  prepared.sort((a, b) => Buffer.compare(a.digest, b.digest));

  const count = fakeEntryCount ?? prepared.length;
  const contentParts = [];
  const countBuf = Buffer.alloc(4);
  countBuf.writeUInt32BE(count, 0);
  contentParts.push(countBuf);
  const algBuf = Buffer.from('raw-blake3-256', 'ascii');
  for (let i = 0; i < prepared.length; i++) {
    const item = prepared[i];
    const dig = Buffer.from(item.digest);
    if (corruptObjectDigest && i === 0) dig[0] ^= 0xff;
    const sizeBuf = Buffer.alloc(8);
    sizeBuf.writeBigUInt64BE(BigInt(item.data.length), 0);
    contentParts.push(
      Buffer.from([algBuf.length]),
      algBuf,
      Buffer.from([dig.length]),
      dig,
      sizeBuf,
      Buffer.from([item.kind]),
    );
  }
  const contentsVal = Buffer.concat(contentParts);

  const createdBuf = Buffer.alloc(8);
  createdBuf.writeBigUInt64BE(BigInt(createdAt), 0);
  const signingKeyVal = Buffer.concat([Buffer.from([0x01]), rawPub32]);

  const records = [
    { tag: 0x01, val: Buffer.from('id-bundle/1', 'ascii') },
    { tag: 0x02, val: Buffer.from(creatorIdentity, 'utf8') },
    { tag: 0x03, val: signingKeyVal },
    { tag: 0x05, val: createdBuf },
    { tag: 0x07, val: contentsVal },
  ];
  if (expiresAt !== null) {
    const expBuf = Buffer.alloc(8);
    expBuf.writeBigUInt64BE(BigInt(expiresAt), 0);
    records.push({ tag: 0x06, val: expBuf });
  }
  if (scope !== null) {
    records.push({ tag: 0x09, val: Buffer.from(scope, 'ascii') });
  }
  if (renewalNote !== null) {
    records.push({ tag: 0x81, val: Buffer.from(renewalNote, 'utf8') });
  }
  for (const x of extraTlv) {
    records.push({ tag: x.tag, val: Buffer.isBuffer(x.val) ? x.val : Buffer.from(x.val) });
  }
  records.sort((a, b) => a.tag - b.tag);

  const manifestBody = Buffer.concat(records.map((r) => encodeTlv(r.tag, r.val)));
  const sigInput = Buffer.concat([IDBUNDLE_DOMAIN, manifestBody]);
  const signature = Buffer.from(crypto.sign(null, sigInput, keyPair.privateKey));
  if (corruptSignature) signature[0] ^= 0x55;

  const header = Buffer.alloc(14);
  IDBUNDLE_MAGIC.copy(header, 0);
  header.writeUInt16BE(1, 8);
  header.writeUInt32BE(manifestBody.length, 10);

  const parts = [
    header,
    manifestBody,
    Buffer.from([0x01]),
    signature,
    ...prepared.map((p) => p.data),
  ];
  if (trailingBytes) {
    parts.push(Buffer.isBuffer(trailingBytes) ? trailingBytes : Buffer.from(trailingBytes));
  }
  return new Uint8Array(Buffer.concat(parts));
}

function rawEd25519PubToKeyObject(raw32) {
  const spkiPrefix = Buffer.from('302a300506032b6570032100', 'hex');
  return crypto.createPublicKey({
    key: Buffer.concat([spkiPrefix, raw32]),
    format: 'der',
    type: 'spki',
  });
}

export function verifyIdBundleV1(rawBytes) {
  const buf = Buffer.isBuffer(rawBytes) ? rawBytes : Buffer.from(rawBytes);
  if (buf.length < 14) return { ok: false, error: 'truncated_header' };
  if (!buf.subarray(0, 8).equals(IDBUNDLE_MAGIC)) return { ok: false, error: 'bad_magic' };
  const version = buf.readUInt16BE(8);
  if (version !== 1) return { ok: false, error: 'unknown_version' };
  const manifestLen = buf.readUInt32BE(10);
  if (manifestLen > IDBUNDLE_MAX_MANIFEST) return { ok: false, error: 'manifest_too_large' };
  if (14 + manifestLen > buf.length) return { ok: false, error: 'truncated_manifest' };

  const manifestBody = buf.subarray(14, 14 + manifestLen);
  let pos = 0;
  let lastTag = -1;
  const knownCritical = new Set([0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09]);
  const fields = new Map();

  while (pos < manifestBody.length) {
    if (pos + 5 > manifestBody.length) return { ok: false, error: 'truncated_record' };
    const tag = manifestBody[pos];
    const len = manifestBody.readUInt32BE(pos + 1);
    pos += 5;
    if (pos + len > manifestBody.length) return { ok: false, error: 'truncated_record' };
    if (tag <= lastTag) return { ok: false, error: 'records_not_ascending' };
    lastTag = tag;
    const val = manifestBody.subarray(pos, pos + len);
    pos += len;

    if (tag >= 0x01 && tag <= 0x7f && !knownCritical.has(tag)) {
      return { ok: false, error: 'unknown_critical_tag' };
    }
    fields.set(tag, val);
  }

  for (const req of [0x01, 0x02, 0x03, 0x05, 0x07]) {
    if (!fields.has(req)) return { ok: false, error: 'missing_required_field' };
  }
  if (fields.get(0x01).toString('ascii') !== 'id-bundle/1') {
    return { ok: false, error: 'unknown_format' };
  }
  const creatorIdentity = fields.get(0x02).toString('utf8');
  if (creatorIdentity.length === 0 || /[\x00-\x1f]/.test(creatorIdentity)) {
    return { ok: false, error: 'bad_creator_identity' };
  }
  const sk = fields.get(0x03);
  if (sk.length !== 33 || sk[0] !== 0x01) return { ok: false, error: 'bad_signing_key' };
  const rawPub32 = sk.subarray(1);
  if (fields.get(0x05).length !== 8) return { ok: false, error: 'bad_time' };
  const createdAt = fields.get(0x05).readBigUInt64BE(0);
  if (fields.has(0x06)) {
    if (fields.get(0x06).length !== 8) return { ok: false, error: 'bad_time' };
    if (fields.get(0x06).readBigUInt64BE(0) <= createdAt) {
      return { ok: false, error: 'expiry_before_creation' };
    }
  }
  if (fields.has(0x08)) return { ok: false, error: 'grants_reserved_slice_2' };

  // Parse contents (0x07)
  const cb = fields.get(0x07);
  if (cb.length < 4) return { ok: false, error: 'bad_contents' };
  const count = cb.readUInt32BE(0);
  if (count === 0) return { ok: false, error: 'empty_contents' };
  if (count > IDBUNDLE_MAX_ENTRIES) return { ok: false, error: 'too_many_entries' };

  let cpos = 4;
  let prevDigest = null;
  const entries = [];
  for (let i = 0; i < count; i++) {
    if (cpos + 1 > cb.length) return { ok: false, error: 'bad_contents' };
    const algLen = cb[cpos++];
    if (cpos + algLen + 1 > cb.length) return { ok: false, error: 'bad_contents' };
    const alg = cb.subarray(cpos, cpos + algLen).toString('ascii');
    cpos += algLen;
    if (alg !== 'raw-blake3-256') return { ok: false, error: 'unknown_digest_alg' };
    const digLen = cb[cpos++];
    if (digLen !== 32) return { ok: false, error: 'bad_digest_length' };
    if (cpos + digLen + 9 > cb.length) return { ok: false, error: 'bad_contents' };
    const digest = cb.subarray(cpos, cpos + 32);
    cpos += 32;
    if (prevDigest && Buffer.compare(digest, prevDigest) <= 0) {
      return { ok: false, error: 'entries_not_ascending' };
    }
    prevDigest = digest;
    const size = cb.readBigUInt64BE(cpos);
    cpos += 8;
    if (size > BigInt(IDBUNDLE_MAX_OBJECT)) return { ok: false, error: 'object_too_large' };
    const kind = cb[cpos++];
    if (kind < 1 || kind > 4) return { ok: false, error: 'unknown_kind' };
    entries.push({ alg, digest, digestHex: digest.toString('hex'), size: Number(size), kind });
  }
  if (cpos !== cb.length) return { ok: false, error: 'bad_contents' };

  // Signature verification
  const sigOffset = 14 + manifestLen;
  if (sigOffset + 65 > buf.length) return { ok: false, error: 'truncated_signature' };
  const sigAlg = buf[sigOffset];
  if (sigAlg !== 0x01) return { ok: false, error: 'unknown_signature_alg' };
  const sig64 = buf.subarray(sigOffset + 1, sigOffset + 65);
  const pubKeyObj = rawEd25519PubToKeyObject(rawPub32);
  const sigOk = crypto.verify(null, Buffer.concat([IDBUNDLE_DOMAIN, manifestBody]), pubKeyObj, sig64);
  if (!sigOk) return { ok: false, error: 'bad_signature' };

  // Object payload & digest verification
  let objPos = sigOffset + 65;
  const decodedObjects = [];
  for (const entry of entries) {
    if (objPos + entry.size > buf.length) return { ok: false, error: 'truncated_objects' };
    const payload = buf.subarray(objPos, objPos + entry.size);
    objPos += entry.size;
    const actualDigest = Buffer.from(blake3Bytes(payload));
    if (!actualDigest.equals(entry.digest)) {
      return { ok: false, error: 'digest_mismatch' };
    }
    decodedObjects.push({
      digest: entry.digestHex,
      size: entry.size,
      kind: entry.kind,
      bytes: payload,
    });
  }
  if (objPos !== buf.length) {
    return { ok: false, error: 'trailing_bytes' };
  }

  return {
    ok: true,
    bundleId: `id://any/graph/v2/obj/raw-blake3-256.${blake3Hex(manifestBody)}`,
    creatorIdentity,
    renewalNote: fields.has(0x81) ? fields.get(0x81).toString('utf8') : null,
    objects: decodedObjects,
  };
}

// ---------------------------------------------------------------------------
// 7. Sheets Safe Python Expression & DAG Evaluator (#35)
// ---------------------------------------------------------------------------

function parseCellRef(ref) {
  const m = /^([A-Z])(\d+)$/.exec(ref);
  if (!m) return null;
  return { col: m[1].charCodeAt(0) - 65, row: Number(m[2]) };
}

function expandRange(a, b) {
  const start = parseCellRef(a);
  const end = parseCellRef(b);
  if (!start || !end) return [];
  const out = [];
  for (let c = Math.min(start.col, end.col); c <= Math.max(start.col, end.col); c++) {
    for (let r = Math.min(start.row, end.row); r <= Math.max(start.row, end.row); r++) {
      out.push(`${String.fromCharCode(65 + c)}${r}`);
    }
  }
  return out;
}

const SANDBOX_FORBIDDEN_RE = /\b(import|__import__|open|os|sys|subprocess|socket|eval|exec|compile|globals|locals|getattr|setattr)\b|__/;

function evalSheetsWorkbook(cellsInput, faults = {}) {
  const rawCells = { ...cellsInput };
  const deps = new Map();
  for (const [id, expr] of Object.entries(rawCells)) {
    const s = String(expr ?? '').trim();
    const cellDeps = new Set();
    if (s.startsWith('=')) {
      const body = s.slice(1);
      for (const m of body.matchAll(/\b([A-Z]\d+):([A-Z]\d+)\b/g)) {
        for (const c of expandRange(m[1], m[2])) cellDeps.add(c);
      }
      const noRanges = body.replace(/\b[A-Z]\d+:[A-Z]\d+\b/g, '');
      for (const m of noRanges.matchAll(/\b([A-Z]\d+)\b/g)) {
        cellDeps.add(m[1]);
      }
    }
    deps.set(id, [...cellDeps]);
  }

  const values = {};
  const errors = {};
  const evalOrder = [];
  const state = new Map(); // 0=unvisited, 1=visiting, 2=done

  function evalCell(id) {
    if (state.get(id) === 2) return values[id];
    if (state.get(id) === 1) {
      if (faults.sheetsMissesCycleDetection) {
        values[id] = 0;
        return 0;
      }
      values[id] = '#CYCLE!';
      errors[id] = '#CYCLE!';
      return '#CYCLE!';
    }
    state.set(id, 1);

    const raw = rawCells[id];
    if (raw === undefined) {
      values[id] = 0;
      state.set(id, 2);
      return 0;
    }
    const s = String(raw).trim();
    if (!s.startsWith('=')) {
      const num = Number(s);
      values[id] = Number.isFinite(num) && s !== '' ? num : s;
      state.set(id, 2);
      evalOrder.push(id);
      return values[id];
    }

    const expr = s.slice(1).trim();
    if (SANDBOX_FORBIDDEN_RE.test(expr)) {
      values[id] = '#ERR: sandbox_forbidden';
      errors[id] = '#ERR: sandbox_forbidden';
      state.set(id, 2);
      evalOrder.push(id);
      return values[id];
    }

    // Evaluate dependencies first
    for (const d of deps.get(id) ?? []) {
      const dv = evalCell(d);
      if (dv === '#CYCLE!') {
        if (!faults.sheetsMissesCycleDetection) {
          values[id] = '#CYCLE!';
          errors[id] = '#CYCLE!';
          state.set(id, 2);
          evalOrder.push(id);
          return '#CYCLE!';
        }
      }
      if (typeof dv === 'string' && dv.startsWith('#ERR:')) {
        values[id] = dv;
        errors[id] = dv;
        state.set(id, 2);
        evalOrder.push(id);
        return dv;
      }
    }

    try {
      // Substitute ranges inside sum/min/max/len
      let jsExpr = expr.replace(/\b(sum|min|max|len)\s*\(\s*([A-Z]\d+):([A-Z]\d+)\s*\)/g, (_, fn, a, b) => {
        const nums = expandRange(a, b).map((c) => Number(values[c] ?? 0));
        if (fn === 'sum') return String(nums.reduce((acc, x) => acc + x, 0));
        if (fn === 'min') return String(Math.min(...nums));
        if (fn === 'max') return String(Math.max(...nums));
        return String(nums.length);
      });
      // Substitute round(x, n)
      jsExpr = jsExpr.replace(/\bround\s*\(/g, '__round(');
      jsExpr = jsExpr.replace(/\babs\s*\(/g, 'Math.abs(');
      // Substitute remaining cell references
      jsExpr = jsExpr.replace(/\b([A-Z]\d+)\b/g, (_, ref) => {
        const v = values[ref];
        if (typeof v === 'number') return String(v);
        if (v === undefined) return '0';
        return JSON.stringify(v);
      });
      // Strict allowlist of characters for safe expression eval
      if (!/^[0-9a-zA-Z_.,+\-*/()%\s]+$/.test(jsExpr)) {
        throw new Error('disallowed_expression_syntax');
      }
      const __round = (x, d = 0) => {
        const p = 10 ** d;
        return Math.round(x * p) / p;
      };
      // eslint-disable-next-line no-new-func
      const res = Function('__round', `"use strict"; return (${jsExpr});`)(__round);
      if (typeof res === 'number' && !Number.isFinite(res)) {
        throw new Error('ZeroDivisionError');
      }
      values[id] = res;
    } catch (err) {
      values[id] = `#ERR: ${err.message}`;
      errors[id] = `#ERR: ${err.message}`;
    }

    state.set(id, 2);
    evalOrder.push(id);
    return values[id];
  }

  for (const id of Object.keys(rawCells)) {
    evalCell(id);
  }

  return { ok: true, values, errors, evalOrder };
}

// ---------------------------------------------------------------------------
// 8. HTML Escape & Sanitizer + Default View Renderer (#42, #52, #5, #13)
// ---------------------------------------------------------------------------

function escapeHtml(str) {
  return String(str ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

function decodeHtmlEntities(str) {
  return String(str ?? '')
    .replace(/&#x([0-9a-f]+);?/gi, (_, hex) => {
      const cp = parseInt(hex, 16);
      return cp === 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff) ? '\uFFFD' : String.fromCodePoint(cp);
    })
    .replace(/&#([0-9]+);?/g, (_, dec) => {
      const cp = parseInt(dec, 10);
      return cp === 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff) ? '\uFFFD' : String.fromCodePoint(cp);
    })
    .replace(/&(amp|lt|gt|quot|apos|colon|tab|newline|sol|bsol);/gi, (_, name) => ({
      amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", colon: ':', tab: '\t', newline: '\n', sol: '/', bsol: '\\',
    }[name.toLowerCase()] ?? '&'));
}

function isSafeViewerUrl(raw) {
  const decoded = decodeHtmlEntities(raw).trim();
  if (!decoded) return false;
  if (/[\x00-\x1f\x7f]/.test(decoded)) return false;
  const compact = decoded.replace(/[\x00-\x20\x7f]+/g, '');
  const lower = compact.toLowerCase();
  if (lower.startsWith('javascript:') || lower.startsWith('vbscript:') || lower.startsWith('data:') || lower.startsWith('file:') || lower.startsWith('blob:')) {
    return false;
  }
  if (compact.startsWith('//') || compact.startsWith('/\\') || compact.startsWith('\\')) return false;
  return compact.startsWith('/') || compact.startsWith('#') || lower.startsWith('http://') || lower.startsWith('https://') || lower.startsWith('mailto:') || lower.startsWith('id://');
}

const FIXTURE_DROP_TAGS = new Set([
  'script', 'style', 'iframe', 'object', 'embed', 'applet', 'svg', 'math',
  'template', 'noembed', 'noframes', 'noscript', 'xmp', 'title', 'head', 'textarea',
]);
const FIXTURE_SAFE_TAGS = new Set([
  'article', 'section', 'header', 'footer', 'main', 'nav', 'aside', 'div', 'span',
  'p', 'blockquote', 'pre', 'code', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
  'strong', 'b', 'em', 'i', 'u', 's', 'ul', 'ol', 'li', 'table', 'thead', 'tbody',
  'tr', 'th', 'td', 'a', 'button', 'br', 'hr', 'img',
]);

function sanitizeUntrustedHtml(html, faults = {}) {
  if (faults.htmlViewerAllowsJavascriptHref) {
    return String(html);
  }
  let clean = String(html ?? '');
  clean = clean.replace(/<!--[\s\S]*?(?:--!?>|$)/g, '');
  for (const tag of FIXTURE_DROP_TAGS) {
    clean = clean.replace(new RegExp(`<${tag}\\b[^>]*>[\\s\\S]*?<\\/${tag}\\s*>`, 'gi'), '');
    clean = clean.replace(new RegExp(`<${tag}\\b[^>]*\\/?>`, 'gi'), '');
  }
  // Quote-aware tag sanitizer
  let out = '';
  let i = 0;
  while (i < clean.length) {
    if (clean[i] !== '<') {
      const next = clean.indexOf('<', i);
      const end = next === -1 ? clean.length : next;
      out += escapeHtml(decodeHtmlEntities(clean.slice(i, end)));
      i = end;
      continue;
    }
    if (clean[i + 1] === '/') {
      const closeEnd = clean.indexOf('>', i + 2);
      if (closeEnd === -1) break;
      const tag = clean.slice(i + 2, closeEnd).trim().toLowerCase();
      if (FIXTURE_SAFE_TAGS.has(tag) && !['br', 'hr', 'img'].includes(tag)) {
        out += `</${tag}>`;
      }
      i = closeEnd + 1;
      continue;
    }
    const nameMatch = /^<([a-z][a-z0-9:-]*)/i.exec(clean.slice(i));
    if (!nameMatch) {
      out += '&lt;';
      i += 1;
      continue;
    }
    const tag = nameMatch[1].toLowerCase();
    let pos = i + nameMatch[0].length;
    const attrs = [];
    while (pos < clean.length) {
      while (pos < clean.length && /\s/.test(clean[pos])) pos++;
      if (pos >= clean.length || clean[pos] === '>') { pos++; break; }
      if (clean[pos] === '/') { pos++; if (clean[pos] === '>') pos++; break; }
      const aStart = pos;
      while (pos < clean.length && !/[\s=>/]/.test(clean[pos])) pos++;
      const aName = clean.slice(aStart, pos).toLowerCase();
      while (pos < clean.length && /\s/.test(clean[pos])) pos++;
      let aVal = '';
      if (clean[pos] === '=') {
        pos++;
        while (pos < clean.length && /\s/.test(clean[pos])) pos++;
        if (clean[pos] === '"' || clean[pos] === "'") {
          const q = clean[pos++];
          const vStart = pos;
          while (pos < clean.length && clean[pos] !== q) pos++;
          aVal = clean.slice(vStart, pos);
          if (pos < clean.length) pos++;
        } else {
          const vStart = pos;
          while (pos < clean.length && !/[\s>]/.test(clean[pos])) pos++;
          aVal = clean.slice(vStart, pos);
        }
      }
      if (aName) attrs.push([aName, aVal]);
    }
    i = pos;
    if (!FIXTURE_SAFE_TAGS.has(tag)) continue;
    let tagOut = `<${tag}`;
    let sanitizedUrl = false;
    for (const [k, v] of attrs) {
      if (k.startsWith('on')) continue;
      if (tag === 'a' && k === 'href') {
        if (isSafeViewerUrl(v)) {
          tagOut += ` href="${escapeHtml(decodeHtmlEntities(v).trim())}"`;
        } else {
          tagOut += ' href="#blocked-unsafe-url"';
          sanitizedUrl = true;
        }
      } else if (tag === 'img' && k === 'src') {
        if (isSafeViewerUrl(v)) {
          tagOut += ` src="${escapeHtml(decodeHtmlEntities(v).trim())}"`;
        } else {
          sanitizedUrl = true;
        }
      } else if (tag === 'img' && k === 'alt') {
        tagOut += ` alt="${escapeHtml(decodeHtmlEntities(v))}"`;
      } else if (['id', 'title', 'lang', 'dir', 'role', 'aria-label', 'data-role'].includes(k)) {
        tagOut += ` ${k}="${escapeHtml(decodeHtmlEntities(v))}"`;
      }
    }
    if (tag === 'button') tagOut += ' type="button"';
    if (sanitizedUrl) tagOut += ' data-sanitized-url="true"';
    tagOut += '>';
    out += tagOut;
  }
  return out;
}

const VALID_MOBILE_VIEWS = ['explore_graph', 'stream', 'discover', 'apps', 'qotd'];

function renderDefaultViewHtml({
  activeView = 'explore_graph',
  zeroJsOnly = false,
  qotd,
  streamEntries,
  discover,
  d5Frame,
  faults = {},
}) {
  const normalizedView = VALID_MOBILE_VIEWS.includes(activeView) ? activeView : 'explore_graph';

  const streamHtml = streamEntries.map((entry) => {
    const replyBadge = entry.replyTo ? ` <span class="reply-ref">in reply to ${escapeHtml(entry.replyTo)}</span>` : '';
    const extra = entry.kind === 'app_result'
      ? ` <span class="result-meta">[${escapeHtml(entry.result_kind ?? 'score')}: ${escapeHtml(entry.outcome ?? 'ok')}]</span>`
      : '';
    return `<article class="stream-entry" data-entry-id="${escapeHtml(entry.id)}" data-kind="${escapeHtml(entry.kind)}"><strong>${escapeHtml(entry.author)}</strong> <span class="kind-badge">${escapeHtml(entry.kind)}</span>${replyBadge}${extra}<p>${escapeHtml(entry.body)}</p></article>`;
  }).join('\n');

  const graphNodesHtml = (d5Frame.nodes ?? []).map((n) => (
    `<li data-node-id="${escapeHtml(n.id)}" data-ring="${n.ring}" data-angle="${n.angle}">${escapeHtml(n.label)} [${escapeHtml(n.kind)}]</li>`
  )).join('\n');

  const recentHtml = discover.recent.map((r) => `<li>${escapeHtml(r.title)} (${escapeHtml(r.id)})</li>`).join('');
  const recsHtml = discover.recommendations.map((r) => `<li>${escapeHtml(r.payload.title)} — <small>${escapeHtml(r.payload.reason)}</small></li>`).join('');
  const activityHtml = discover.activity.map((a) => `<li>${escapeHtml(a.summary)}</li>`).join('');

  const xlGridCols = faults.defaultViewCenterShrunkAndSmOverflow
    ? '2fr 1fr 2fr'
    : 'minmax(200px, 1fr) minmax(460px, 2.4fr) minmax(200px, 1fr)';

  const smOverflowMediaRule = faults.defaultViewCenterShrunkAndSmOverflow
    ? '.region-pane { min-width: 900px; max-width: none; }'
    : '';

  const embedPaneHtml = zeroJsOnly
    ? '<div id="child-pane-static" data-containment="embed">Embedded child pane (pure semantic fallback)</div>'
    : `<roc-wasm-app id="child-embed-pane" app="default-view" session-id="sess-embed-default-view" caps="layout.self" src="/static/default-view-web.wasm" mode="embed" data-containment="embed"><noscript>Pure semantic fallback for embedded child pane.</noscript></roc-wasm-app>`;

  const scriptBlock = zeroJsOnly ? '' : `<script type="module">
import { defaultSessionPool, WasmSessionPool } from '/static/roc-web-wasm/embed.mjs';

const trackedSessions = new Map();
const pendingOps = new Set();
let pageUnloading = false;
window.addEventListener('beforeunload', () => { pageUnloading = true; });
window.addEventListener('pagehide', () => { pageUnloading = true; });
const streamForm = document.getElementById('stream-compose-form');
if (streamForm) {
  streamForm.addEventListener('submit', () => { pageUnloading = true; });
}

function trackOp(promise) {
  pendingOps.add(promise);
  promise.finally(() => pendingOps.delete(promise));
  return promise;
}

function renderTabs() {
  const list = document.getElementById('open-tabs-list');
  const bgBtn = document.getElementById('bg-count');
  const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
  if (list) {
    list.innerHTML = '';
    for (const meta of trackedSessions.values()) {
      const desc = poolById.get(meta.session_id);
      const count = (desc?.tickCount ?? 0) + meta.inputSteps;
      const li = document.createElement('li');
      li.className = 'app-tab';
      li.setAttribute('data-session-id', meta.session_id);
      li.setAttribute('data-slot-id', meta.slot_id);
      li.textContent = meta.app_id + ' (' + meta.session_id + ' #' + count + ')';
      list.appendChild(li);
    }
  }
  if (bgBtn) {
    bgBtn.textContent = 'Background (' + trackedSessions.size + ')';
    bgBtn.setAttribute('data-bg-count', String(trackedSessions.size));
  }
}

async function mountRealSession({ session_id, slot_id, app_id, wasm_src, status = 'foreground' }) {
  let meta = trackedSessions.get(session_id);
  if (!meta) {
    meta = { session_id, slot_id, app_id, wasm_src, mounts: 0, inputSteps: 0 };
    trackedSessions.set(session_id, meta);
  }
  const mounted = await defaultSessionPool.mount({
    sessionId: session_id,
    appId: app_id,
    slotId: slot_id,
    pageId: 'workspace',
    mode: 'embed',
    src: wasm_src,
    allowedCaps: ['layout.self', 'time.tick'],
  });
  if (!mounted.reused) meta.mounts += 1;
  else if (meta.mounts === 0) meta.mounts = 1;
  if (status === 'background') defaultSessionPool.background(session_id);
  renderTabs();
  return meta;
}

function waitForChildEmbedReady() {
  const childEl = document.getElementById('child-embed-pane');
  if (!childEl || childEl.sessionState === 'ready') return Promise.resolve(true);
  return new Promise((resolve) => {
    childEl.addEventListener('roc-wasm-ready', () => resolve(true), { once: true });
    childEl.addEventListener('roc-wasm-error', () => resolve(false), { once: true });
  });
}

const readyPromise = (async () => {
  try {
    await waitForChildEmbedReady();
    if (pageUnloading) return false;
    const resp = await fetch('/api/sessions');
    const data = resp.ok ? await resp.json() : { sessions: [] };
    const seeds = Array.isArray(data.sessions) && data.sessions.length > 0
      ? data.sessions
      : [{ session_id: 'sess-initial-1', slot_id: 'slot-1', app_id: 'docs-viewer', status: 'foreground' }];
    for (const s of seeds) {
      if (pageUnloading) return false;
      await mountRealSession({
        session_id: s.session_id,
        slot_id: s.slot_id || 'slot-1',
        app_id: s.app_id || 'docs-viewer',
        wasm_src: s.app_id === 'asteroids' ? '/apps/asteroids-web.wasm' : '/static/default-view-web.wasm',
        status: s.status || 'foreground',
      });
    }
    if (!pageUnloading) renderTabs();
    return true;
  } catch (err) {
    if (pageUnloading) return false;
    throw err;
  }
})();

function setMobilePage(pageName) {
  document.body.setAttribute('data-active-page', pageName);
  const btns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
  for (let i = 0; i < btns.length; i++) {
    const active = btns[i].getAttribute('data-target-page') === pageName;
    btns[i].setAttribute('aria-current', active ? 'page' : 'false');
  }
}

const launchBtn = document.getElementById('btn-launch-app');
if (launchBtn) {
  launchBtn.addEventListener('click', () => {
    trackOp((async () => {
      await readyPromise;
      const resp = await fetch('/api/sessions', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ app_id: 'asteroids', mode: 'embed', status: 'background' }),
      });
      const data = resp.ok ? await resp.json() : null;
      const desc = data?.session;
      await mountRealSession({
        session_id: desc?.session_id || ('sess-live-' + (trackedSessions.size + 1)),
        slot_id: desc?.slot_id || ('slot-' + (trackedSessions.size + 1)),
        app_id: desc?.app_id || 'asteroids',
        wasm_src: '/apps/asteroids-web.wasm',
        status: 'background',
      });
    })());
  });
}

const navBtns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
for (let i = 0; i < navBtns.length; i++) {
  navBtns[i].addEventListener('click', (ev) => {
    setMobilePage(ev.currentTarget.getAttribute('data-target-page'));
  });
}

const drawerBtn = document.getElementById('btn-toggle-drawer');
if (drawerBtn) {
  drawerBtn.addEventListener('click', () => {
    const open = document.body.getAttribute('data-drawer-open') === 'true';
    document.body.setAttribute('data-drawer-open', open ? 'false' : 'true');
  });
}

${faults.defaultViewLosesSessionOnResize ? `
window.addEventListener('resize', () => {
  for (const [sid, meta] of [...trackedSessions.entries()]) {
    defaultSessionPool.destroy(sid);
    trackedSessions.delete(sid);
    const nextSid = 'sess-restarted-' + Math.random().toString(36).slice(2, 8);
    trackedSessions.set(nextSid, { ...meta, session_id: nextSid, mounts: meta.mounts + 1, inputSteps: 0 });
  }
  renderTabs();
});
` : ''}

window.__idWasmHost = Object.freeze({
  ready: readyPromise,
  whenIdle: async () => {
    await readyPromise;
    while (pendingOps.size > 0) {
      await Promise.all([...pendingOps]);
    }
  },
  isRealSessionPool: () => WasmSessionPool.isSessionPool(defaultSessionPool),
  tickSessions: () => {
    defaultSessionPool.tickBackground(Date.now(), { onlyBackground: false, respectInterval: false });
    const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
    for (const [sid, meta] of trackedSessions.entries()) {
      if (defaultSessionPool.has(sid)) {
        const desc = poolById.get(sid);
        if ((desc?.tickCount ?? 0) === 0) {
          defaultSessionPool.sendInput(sid, 1, 'j');
          meta.inputSteps += 1;
        }
      }
    }
    renderTabs();
    return window.__idWasmHost.listTrackedSessions();
  },
  listTrackedSessions: () => {
    const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
    return Array.from(trackedSessions.values()).map((m) => {
      const d = poolById.get(m.session_id);
      return {
        session_id: m.session_id,
        slot_id: m.slot_id,
        app_id: m.app_id,
        inPool: defaultSessionPool.has(m.session_id),
        status: d?.status ?? 'missing',
        tickCount: d?.tickCount ?? 0,
        counter: (d?.tickCount ?? 0) + m.inputSteps,
        restartCount: Math.max(0, m.mounts - 1),
        snapshot: defaultSessionPool.has(m.session_id) ? defaultSessionPool.getSnapshot(m.session_id) : null,
      };
    });
  },
});
</script>`;

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>ID Default View</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; width: 100%; font-family: system-ui, sans-serif; color: #111; background: #fff; }
    .shell { display: flex; flex-direction: column; min-height: 100vh; width: 100%; }
    .region-pane { min-width: 0; max-width: 100%; overflow-wrap: anywhere; }
    #region-qotd { padding: 8px 12px; border-bottom: 1px solid #cbd5e1; background: #f8fafc; }
    #mobile-page-nav { display: none; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-bottom: 1px solid #cbd5e1; background: #eef2ff; }
    #mobile-page-nav button, #mobile-page-nav a { font-size: 12px; padding: 4px 6px; border: 1px solid #94a3b8; background: #fff; color: #111; text-decoration: none; cursor: pointer; }
    #lg-drawer-bar { display: none; padding: 4px 12px; border-bottom: 1px solid #e2e8f0; }
    .workspace-grid { display: grid; grid-template-columns: ${xlGridCols}; gap: 12px; padding: 12px; flex: 1; width: 100%; }
    #region-stream, #region-center, #region-discover { border: 1px solid #cbd5e1; padding: 10px; background: #fff; }
    #region-apps { border-top: 1px solid #cbd5e1; padding: 8px 12px; background: #f8fafc; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
    roc-wasm-app { display: block; max-width: 100%; max-height: 180px; overflow: auto; }
    #open-tabs-list { display: flex; flex-wrap: wrap; gap: 6px; list-style: none; margin: 0; padding: 0; }
    .app-tab { padding: 4px 8px; border: 1px solid #64748b; background: #fff; font-size: 13px; }
    .stream-form { display: flex; flex-direction: column; gap: 6px; margin-top: 8px; }
    .stream-form input, .stream-form select, .stream-form button { max-width: 100%; }
    .stream-entry { border-bottom: 1px solid #e2e8f0; padding: 6px 0; }
    /* LG: 1024..1279 -> 2-column primary + collapsible right drawer */
    @media (min-width: 1024px) and (max-width: 1279px) {
      #lg-drawer-bar { display: block; }
      .workspace-grid { grid-template-columns: minmax(220px, 1fr) minmax(420px, 2fr); }
      #region-discover { display: none; }
      body[data-drawer-open="true"] #region-discover { display: block; grid-column: 1 / -1; }
    }
    /* MD: 640..1023 -> adaptive primary + switchable side panels */
    @media (min-width: 640px) and (max-width: 1023px) {
      #mobile-page-nav { display: flex; }
      .workspace-grid { grid-template-columns: 1fr; }
      body[data-active-page="explore_graph"] #region-stream,
      body[data-active-page="explore_graph"] #region-discover { display: none; }
      body[data-active-page="stream"] #region-center,
      body[data-active-page="stream"] #region-discover { display: none; }
      body[data-active-page="discover"] #region-center,
      body[data-active-page="discover"] #region-stream { display: none; }
    }
    /* SM: < 640 -> 5 switchable pages, zero horizontal overflow */
    @media (max-width: 639px) {
      ${smOverflowMediaRule}
      #mobile-page-nav { display: flex; }
      .workspace-grid { display: block; padding: 8px; }
      #region-qotd, #region-stream, #region-center, #region-discover, #region-apps { display: none; width: 100%; }
      body[data-active-page="explore_graph"] #region-center { display: block; }
      body[data-active-page="stream"] #region-stream { display: block; }
      body[data-active-page="discover"] #region-discover { display: block; }
      body[data-active-page="apps"] #region-apps { display: flex; }
      body[data-active-page="qotd"] #region-qotd { display: block; }
    }
  </style>
</head>
<body data-active-page="${escapeHtml(normalizedView)}" data-drawer-open="false">
  <div class="shell">
    <header id="region-qotd" class="region-pane" data-region="qotd" data-page="qotd">
      <strong>QOTD:</strong> <span id="qotd-banner-text">${escapeHtml(qotd.banner)}</span>
    </header>

    <noscript>
      <nav id="zero-js-nav" aria-label="Zero-JS Workspace Navigation" style="display:flex;flex-wrap:wrap;gap:6px;padding:6px 12px;border-bottom:1px solid #cbd5e1;background:#fefce8;">
        <span>Zero-JS Mode:</span>
        <a href="/?view=explore_graph">Explore+Graph</a>
        <a href="/?view=stream">Stream</a>
        <a href="/?view=discover">Discover</a>
        <a href="/?view=apps">Apps/BG</a>
        <a href="/?view=qotd">QOTD</a>
      </nav>
    </noscript>

    <nav id="mobile-page-nav" aria-label="Workspace Pages">
      <button type="button" data-target-page="explore_graph">Explore+Graph</button>
      <button type="button" data-target-page="stream">Stream</button>
      <button type="button" data-target-page="discover">Discover</button>
      <button type="button" data-target-page="apps">Apps/BG</button>
      <button type="button" data-target-page="qotd">QOTD</button>
    </nav>

    <div id="lg-drawer-bar">
      <button type="button" id="btn-toggle-drawer">Toggle Discover Drawer</button>
    </div>

    <div class="workspace-grid">
      <aside id="region-stream" class="region-pane" data-region="stream" data-page="stream" aria-label="Global Stream">
        <h2>Global Stream</h2>
        <div id="stream-entries">${streamHtml}</div>
        <form id="stream-compose-form" class="stream-form" method="POST" action="/api/stream/post">
          <label for="stream-kind">Kind</label>
          <select id="stream-kind" name="kind">
            <option value="chat">chat</option>
            <option value="phpbb">phpbb</option>
            <option value="tweet">tweet</option>
            <option value="app_result">app_result</option>
          </select>
          <label for="stream-author">Author</label>
          <input id="stream-author" name="author" type="text" value="alice">
          <label for="stream-reply-to">Reply To</label>
          <input id="stream-reply-to" name="replyTo" type="text" value="">
          <label for="stream-body">Message</label>
          <input id="stream-body" name="body" type="text" placeholder="Write to global stream">
          <button id="stream-submit" type="submit">Post Entry</button>
        </form>
      </aside>

      <main id="region-center" class="region-pane" data-region="explore_graph" data-page="explore_graph" aria-label="Explorer and Graph">
        <h1>Explorer &amp; Graph</h1>
        <section id="graph-panel">
          <h2>D5 Polar Graph</h2>
          <ul id="graph-nodes-list">${graphNodesHtml}</ul>
        </section>
        <section id="explorer-panel">
          <h2>File Explorer</h2>
          <ul>
            <li><a href="/apps/docs-viewer">architecture.md</a></li>
            <li><a href="/apps/decks">roadmap.deck</a></li>
          </ul>
        </section>
      </main>

      <aside id="region-discover" class="region-pane" data-region="discover" data-page="discover" aria-label="Recent, Recommendations and Activity">
        <h2>Recent</h2>
        <ul id="recent-list">${recentHtml}</ul>
        <h2>Recommendations</h2>
        <ul id="recs-list">${recsHtml}</ul>
        <h2>Live Activity</h2>
        <ul id="activity-list">${activityHtml}</ul>
      </aside>
    </div>

    <footer id="region-apps" class="region-pane" data-region="apps" data-page="apps" aria-label="Open Apps and Background Sessions">
      <ul id="open-tabs-list">
        <li class="app-tab" data-session-id="sess-initial-1" data-slot-id="slot-1">docs-viewer (sess-initial-1 #1)</li>
      </ul>
      <button type="button" id="btn-launch-app">+ Launch App</button>
      <span id="bg-count" data-bg-count="1">Background (1)</span>
      ${embedPaneHtml}
    </footer>
  </div>
  ${scriptBlock}
</body>
</html>`;
}

// ---------------------------------------------------------------------------
// 9. Reusable Ephemeral Server Builders (Consumed by Fixtures & Mutations)
// ---------------------------------------------------------------------------

function readRequestBody(req, maxBytes = 8 * 1024 * 1024) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > maxBytes) {
        reject(new Error('request_body_too_large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function sendJson(res, status, obj) {
  const payload = JSON.stringify(obj);
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8' });
  res.end(payload);
}

const QOTD_QUOTES = [
  { id: 'q-1', author: 'Edsger Dijkstra', text: 'Simplicity is prerequisite for reliability.' },
  { id: 'q-2', author: 'Barbara Liskov', text: 'Abstraction is the key to managing software complexity.' },
  { id: 'q-3', author: 'Leslie Lamport', text: 'A distributed system is one in which the failure of a computer you did not know existed can render your own computer unusable.' },
  { id: 'q-4', author: 'Donald Knuth', text: 'Programs are meant to be read by humans and only incidentally for computers to execute.' },
];

const CURATED_FALLBACK_QUOTE = {
  id: 'q-fallback',
  author: 'ID Curated',
  text: 'Local-first tools keep working even when the corpus is empty.',
  fallback: true,
};

function selectDailyQotd(dateStr, { emptyCorpus = false, oversize = false } = {}) {
  if (emptyCorpus) {
    return { ...CURATED_FALLBACK_QUOTE, date: dateStr, banner: CURATED_FALLBACK_QUOTE.text };
  }
  const h = blake3Bytes(`qotd:${dateStr}`);
  const idx = h[0] % QOTD_QUOTES.length;
  const q = QOTD_QUOTES[idx];
  const rawText = oversize ? `${q.text} `.repeat(10).trim() : q.text;
  const banner = rawText.length > 120 ? `${rawText.slice(0, 119)}…` : rawText;
  return { ...q, text: rawText, date: dateStr, fallback: false, banner };
}

export async function startViewersHttpServer({
  stateDir,
  geminiInfo = null,
  sshInfo = null,
  faults = {},
} = {}) {
  const scopedFsRoot = stateDir ? path.join(stateDir, 'scoped-fs') : null;
  let defaultDataset = { objects: [], links: [] };
  const carrierKeyPair = crypto.generateKeyPairSync('ed25519');
  const carrierPubHex = Buffer.from(
    carrierKeyPair.publicKey.export({ type: 'spki', format: 'der' }).subarray(-32),
  ).toString('hex');

  // Mutable in-memory stores for stream, media streams, bundle scopes, and #176 hash scopes
  const streamEntries = [
    { id: 'st-1', kind: 'chat', author: 'alice', body: 'Welcome to the unified ID stream!' },
    { id: 'st-2', kind: 'phpbb', author: 'bob', body: 'Thread: Architecture notes for M5 viewers.' },
    { id: 'st-3', kind: 'tweet', author: 'carol', body: 'Deterministic polar radial graphs shipped!' },
    { id: 'st-4', kind: 'app_result', author: 'dave', app_id: 'chess', result_kind: 'match', outcome: '1-0', body: 'dave defeated bob in 28 moves.' },
  ];
  let nextStreamId = 5;

  const mediaStreams = new Map();
  let nextMediaStreamId = 1;
  const completedMediaArtifacts = [];

  const bundleStores = new Map(); // scope -> Map<digest, obj>
  const hashAliasScopes = new Map(); // scope -> Map<hash, { alias, content }>
  const sharedBuggyHashStore = new Map(); // used ONLY when faults.defaultViewHashAliasCollision

  const decksSlides = [
    { index: 0, title: 'ID Platform Overview', body: 'Pure Roc core across Web, TUI, and Stdio.', speakerNotes: 'Emphasize zero-import WASM.' },
    { index: 1, title: 'Protocol Viewers', body: 'HTML, Gopher, Gemini, Telnet, SSH.', speakerNotes: 'Cover TOFU and plaintext gate.' },
    { index: 2, title: 'Default Workspace', body: '5 coordinated regions, XL to SM.', speakerNotes: 'Demonstrate zero session loss.' },
  ];

  const tofuPins = new Map(); // host:port -> sha256
  if (geminiInfo?.host && geminiInfo?.port && geminiInfo?.fingerprint) {
    tofuPins.set(`${geminiInfo.host}:${geminiInfo.port}`, geminiInfo.fingerprint);
  }
  const revokedCaps = new Set();

  const adapters = [
    {
      name: 'id-iroh-quic',
      version: '1.0.0',
      shape: 'transport',
      addressing: { scheme: 'node-id', maps_to: 'fleet-ca' },
      levels: { send: 'sync-equivalent', receive: 'sync-equivalent' },
      delivery: { semantics: 'at-least-once', ordered: true, causal_metadata: true, latency_class: 'interactive', max_bytes: 16_777_216, offline_queue: false },
      identity_binding: 'cryptographic',
      capability_gating: { write: 'cap.sync.write', revocation: 'immediate-session' },
      metering: { counters: ['messages', 'bytes', 'actions'], location: 'local-node' },
    },
    {
      name: 'id-mail-smtp',
      version: '1.0.0',
      shape: 'transport',
      addressing: { scheme: 'rfc5322', maps_to: 'ed25519-keyset' },
      levels: { send: 'write-capable', receive: 'read' },
      delivery: { semantics: 'at-least-once', ordered: false, causal_metadata: true, latency_class: 'store-and-forward', max_bytes: 10_485_760, offline_queue: true },
      identity_binding: 'cryptographic',
      capability_gating: { write: 'cap.mail.write', revocation: 'receipt-time-check' },
      metering: { counters: ['messages', 'bytes'], location: 'gateway' },
    },
    {
      name: 'id-fax-receive',
      version: '1.0.0',
      shape: 'transport',
      addressing: { scheme: 'fax-route', maps_to: 'ed25519-keyset' },
      levels: { send: 'read', receive: 'read' },
      delivery: { semantics: 'at-most-once', ordered: false, causal_metadata: false, latency_class: 'batch', max_bytes: 1_048_576, offline_queue: true },
      identity_binding: 'mapped',
      capability_gating: { read: 'cap.fax.read', revocation: 'receipt-time-check' },
      metering: { counters: ['messages', 'bytes'], location: 'receiver' },
    },
    {
      name: 'id-http-proxy',
      version: '1.0.0',
      shape: 'proxy',
      addressing: { scheme: 'https-bridge', maps_to: 'mapped-user' },
      levels: { send: 'read', receive: 'read' },
      delivery: { semantics: 'at-most-once', ordered: true, causal_metadata: false, latency_class: 'interactive', max_bytes: 2_097_152, offline_queue: false },
      identity_binding: 'mapped',
      capability_gating: { read: 'cap.proxy.read', revocation: 'receipt-time-check' },
      metering: { counters: ['messages', 'bytes', 'actions'], location: 'proxy-edge' },
      custody: {
        credential_holder: 'proxy-operator',
        platform_trust_statement: 'Proxy translates HTTP to ID envelopes; never holds user signing keys.',
        translation_boundary: { survives: ['body', 'reply_route'], lost: ['transport-tls-session'] },
        scope_ceiling: 'read',
        writes_enabled_by_default: false,
      },
    },
  ];

  const LEVEL_ORDER = { read: 1, bidirectional: 2, 'write-capable': 3, 'sync-equivalent': 4 };

  const sampleWebWasmBytes = buildSyntheticWasm({ prefix: 'web' });
  const asteroidsWebWasmBytes = buildSyntheticWasm({
    prefix: 'web',
    wantsJson: { v: 1, subscribe: ['time.tick:100'], requests: [] },
    screenJson: { kind: 'screen', version: 1, width: 24, height: 2, rows: ['asteroids live', 'ready'], styles: [[], []] },
  });
  const serverSessions = [
    { session_id: 'sess-initial-1', slot_id: 'slot-1', app_id: 'docs-viewer', page_id: 'workspace', status: 'foreground', mode: 'embed' },
  ];
  let nextSessionNum = 2;
  const recoEdges = [];
  let nextRecoVersion = 1;

  const srv = await startMockHttpServer(async (req, res) => {
    const u = new URL(req.url, 'http://127.0.0.1');
    const pathname = u.pathname;
    const method = req.method || 'GET';

    if (method === 'GET' && pathname.startsWith('/static/roc-web-wasm/')) {
      const asset = pathname.slice('/static/roc-web-wasm/'.length);
      if (['embed.mjs', 'runtime.mjs', 'renderer.mjs', 'styles.css'].includes(asset)) {
        const assetPath = path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', asset);
        const ct = asset.endsWith('.css') ? 'text/css; charset=utf-8' : 'text/javascript; charset=utf-8';
        res.writeHead(200, { 'content-type': ct, 'x-content-type-options': 'nosniff' });
        res.end(fs.readFileSync(assetPath));
        return;
      }
    }

    // Static synthetic WASM bytes for embed & session pool tests
    if (method === 'GET' && (pathname.startsWith('/static/') || pathname.startsWith('/apps/')) && pathname.endsWith('-web.wasm')) {
      const bytes = pathname.includes('asteroids-web.wasm') ? asteroidsWebWasmBytes : sampleWebWasmBytes;
      res.writeHead(200, { 'content-type': 'application/wasm', 'x-content-type-options': 'nosniff' });
      res.end(Buffer.from(bytes));
      return;
    }

    if (method === 'GET' && pathname === '/api/sessions') {
      sendJson(res, 200, { ok: true, sessions: serverSessions, backgroundCount: serverSessions.length });
      return;
    }

    if (method === 'POST' && pathname === '/api/sessions') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8') || '{}');
      const num = nextSessionNum++;
      const desc = {
        session_id: body.session_id || `sess-live-${num}`,
        slot_id: body.slot_id || `slot-${num}`,
        app_id: body.app_id || 'asteroids',
        page_id: body.page_id || 'workspace',
        status: body.status || 'background',
        mode: body.mode || 'embed',
      };
      const existingIdx = serverSessions.findIndex((s) => s.session_id === desc.session_id);
      if (existingIdx >= 0) serverSessions[existingIdx] = desc;
      else serverSessions.push(desc);
      sendJson(res, 201, { ok: true, session: desc, count: serverSessions.length });
      return;
    }

    // ---- Default ID Layout View (#52) ----
    if (method === 'GET' && pathname === '/') {
      const view = u.searchParams.get('view') || 'explore_graph';
      const zeroJsOnly = u.searchParams.get('mode') === 'zero-js';
      const qotd = selectDailyQotd('2026-11-30');
      const d5Frame = computeD5Frame({ viewer: 'bob', focus: 'obj-root', radius: 2, budget: 50 }, defaultDataset, faults);
      const discover = {
        recent: [{ id: 'doc-1', title: 'Architecture Guide' }, { id: 'doc-2', title: 'D5 Graph Spec' }],
        recommendations: [
          {
            object_id: 'obj-quote-1',
            family: 'recommendation',
            class: 'recommendation',
            captured_at: '2026-11-30T10:00:00Z',
            version: 3,
            inputs_ref: 'inputs:v3',
            payload: { title: 'Spec Excerpt', reason: 'Quoted by Root Design Note', rule_id: 'graph-neighbor' },
          },
        ],
        activity: [{ id: 'act-1', summary: 'bob replied to Root Design Note' }],
      };
      const html = renderDefaultViewHtml({
        activeView: view,
        zeroJsOnly,
        qotd,
        streamEntries,
        discover,
        d5Frame,
        faults,
      });
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(html);
      return;
    }

    if (method === 'POST' && pathname === '/api/stream/post') {
      const rawBody = await readRequestBody(req);
      const ct = String(req.headers['content-type'] ?? '');
      let data;
      if (ct.includes('application/json')) {
        data = JSON.parse(rawBody.toString('utf8'));
      } else {
        const sp = new URLSearchParams(rawBody.toString('utf8'));
        data = {
          kind: sp.get('kind') || 'chat',
          author: sp.get('author') || 'alice',
          body: sp.get('body') || '',
          replyTo: sp.get('replyTo') || null,
        };
      }
      const allowedKinds = new Set(['chat', 'phpbb', 'tweet', 'app_result']);
      const entry = {
        id: `st-${nextStreamId++}`,
        kind: allowedKinds.has(data.kind) ? data.kind : 'chat',
        author: String(data.author || 'anonymous'),
        body: String(data.body || ''),
        replyTo: data.replyTo ? String(data.replyTo) : null,
      };
      streamEntries.push(entry);
      if (ct.includes('application/json') || String(req.headers.accept ?? '').includes('application/json')) {
        sendJson(res, 201, { ok: true, entry });
      } else {
        res.writeHead(303, { location: '/?view=stream' });
        res.end();
      }
      return;
    }

    if (method === 'GET' && pathname === '/api/stream') {
      sendJson(res, 200, { ok: true, entries: streamEntries });
      return;
    }

    if (method === 'GET' && pathname === '/api/sandbox-config') {
      sendJson(res, 200, {
        ok: true,
        noMdns: true,
        noRelay: true,
        noGossip: true,
        perTestIsolatedStore: true,
      });
      return;
    }

    // ---- Edge Case #12: Per-Test Isolated Scope Hash Alias ----
    const scopeStoreMatch = /^\/scope\/([a-zA-Z0-9_-]+)\/store$/.exec(pathname);
    if (method === 'POST' && scopeStoreMatch) {
      const scopeId = scopeStoreMatch[1];
      const payload = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const content = String(payload.content ?? '');
      const alias = String(payload.alias ?? 'unnamed');
      const hash = blake3Hex(content);
      if (faults.defaultViewHashAliasCollision) {
        if (!sharedBuggyHashStore.has(hash)) {
          sharedBuggyHashStore.set(hash, { scopeId, alias, content });
        }
      } else {
        if (!hashAliasScopes.has(scopeId)) hashAliasScopes.set(scopeId, new Map());
        hashAliasScopes.get(scopeId).set(hash, { scopeId, alias, content });
      }
      sendJson(res, 201, {
        ok: true,
        scopeId,
        hash,
        alias,
        redirectUrl: `/scope/${scopeId}/hash/${hash}`,
      });
      return;
    }

    const scopeHashMatch = /^\/scope\/([a-zA-Z0-9_-]+)\/hash\/([0-9a-f]{64})$/.exec(pathname);
    if (method === 'GET' && scopeHashMatch) {
      const scopeId = scopeHashMatch[1];
      const hash = scopeHashMatch[2];
      const rec = faults.defaultViewHashAliasCollision
        ? sharedBuggyHashStore.get(hash)
        : hashAliasScopes.get(scopeId)?.get(hash);
      if (!rec) {
        sendJson(res, 404, { ok: false, error: 'not_found' });
        return;
      }
      res.writeHead(302, { location: `/scope/${rec.scopeId}/file/${encodeURIComponent(rec.alias)}` });
      res.end();
      return;
    }

    // ---- #31, #56 Docs / Books / PDF Viewer ----
    if (method === 'GET' && pathname === '/apps/docs-viewer') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Docs Viewer</title></head>
<body>
  <header><h1>ID Docs &amp; Books Viewer</h1></header>
  <nav aria-label="Table of Contents"><ul><li><a href="#ch1">Chapter 1: Pure Core</a></li><li><a href="#ch2">Chapter 2: PDF Export</a></li></ul></nav>
  <main><article id="ch1"><h2>Chapter 1: Pure Core</h2><p>Markdown and EPUB rendering without WASM.</p></article></main>
</body></html>`);
      return;
    }

    if (method === 'POST' && pathname === '/api/docs/pdf') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const pdfBytes = generateDeterministicPdf14(
        body.title || 'ID Document',
        body.blocks || ['Pure Roc PDF 1.4 export.'],
        {
          corrupt: !!faults.pdfCorruptOrNondeterministic,
          nondeterministic: !!faults.pdfCorruptOrNondeterministic,
        },
      );
      res.writeHead(200, { 'content-type': 'application/pdf' });
      res.end(pdfBytes);
      return;
    }

    if (method === 'POST' && pathname === '/api/docs/parse') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const kind = body.kind;
      const raw = body.bytesBase64 ? Buffer.from(body.bytesBase64, 'base64') : Buffer.from(String(body.text ?? ''), 'utf8');
      if (kind === 'pdf') {
        const text = raw.toString('latin1');
        if (!text.startsWith('%PDF-1.') || !text.includes('%%EOF') || !text.includes('xref')) {
          sendJson(res, 422, { ok: false, error: 'corrupt_pdf', message: 'Invalid PDF 1.x header, xref, or EOF marker' });
          return;
        }
        const extracted = extractPdfTextRuns(raw);
        const title = extracted.find((s) => s.trim().length > 0) ?? '';
        const extractedText = extracted.join('\n');
        const pageCount = Math.max(1, (text.match(/\/Type \/Page\b/g) || []).length - (text.match(/\/Type \/Pages\b/g) || []).length);
        sendJson(res, 200, { ok: true, kind: 'pdf', pages: pageCount, byteLength: raw.length, title, text: extractedText });
        return;
      }
      if (kind === 'epub') {
        const parsed = parseFixtureEpubZip(raw);
        sendJson(res, parsed.ok ? 200 : 422, parsed);
        return;
      }
      sendJson(res, 400, { ok: false, error: 'unsupported_doc_kind' });
      return;
    }

    // ---- #32 Decks Slide Viewer ----
    if (method === 'GET' && pathname === '/apps/decks') {
      const reqIdx = Number(u.searchParams.get('slide') ?? 0);
      const clamped = faults.decksUnclampedSlideIndex
        ? reqIdx
        : Math.max(0, Math.min(decksSlides.length - 1, Number.isFinite(reqIdx) ? Math.trunc(reqIdx) : 0));
      const slide = decksSlides[clamped] ?? { index: clamped, title: 'OUT_OF_RANGE', body: '', speakerNotes: '' };
      const prev = Math.max(0, clamped - 1);
      const next = Math.min(decksSlides.length - 1, clamped + 1);
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Decks Viewer</title></head>
<body>
  <nav aria-label="Slide Navigation"><a href="/apps/decks?slide=${prev}">Prev</a> <a href="/apps/decks?slide=${next}">Next</a></nav>
  <main data-slide-index="${clamped}" data-total-slides="${decksSlides.length}">
    <h1>${escapeHtml(slide.title)}</h1>
    <p>${escapeHtml(slide.body)}</p>
    <aside data-role="speaker-notes">${escapeHtml(slide.speakerNotes)}</aside>
    <section data-role="overview-grid"><ul>${decksSlides.map((s) => `<li>${s.index + 1}. ${escapeHtml(s.title)}</li>`).join('')}</ul></section>
  </main>
</body></html>`);
      return;
    }

    if (method === 'GET' && pathname === '/api/decks/slide') {
      const reqIdx = Number(u.searchParams.get('index') ?? 0);
      const clamped = faults.decksUnclampedSlideIndex
        ? reqIdx
        : Math.max(0, Math.min(decksSlides.length - 1, Number.isFinite(reqIdx) ? Math.trunc(reqIdx) : 0));
      const slide = decksSlides[clamped] ?? null;
      sendJson(res, 200, {
        ok: true,
        requestedIndex: reqIdx,
        clampedIndex: clamped,
        totalSlides: decksSlides.length,
        slide,
        overview: decksSlides.map((s) => ({ index: s.index, title: s.title })),
      });
      return;
    }

    // ---- #33 Image Viewer ----
    if (method === 'GET' && pathname === '/apps/image-viewer') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Image Viewer</title></head>
<body>
  <main><h1>Image Viewer</h1>
    <div data-control="pan">Pan Controls</div>
    <div data-control="zoom">Zoom Controls</div>
    <footer data-role="exif-bar">EXIF sRGB BLAKE3</footer>
  </main>
</body></html>`);
      return;
    }

    if (method === 'POST' && pathname === '/api/image/inspect') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const raw = Buffer.from(String(body.bytesBase64 ?? ''), 'base64');
      const declaredMime = String(body.declaredMime ?? 'image/png').trim().toLowerCase();
      const isPng = raw.length >= 24 && raw.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
      const isJpeg = raw.length >= 3 && raw[0] === 0xff && raw[1] === 0xd8 && raw[2] === 0xff;
      const isGif = raw.length >= 6 && (raw.subarray(0, 6).toString('ascii') === 'GIF89a' || raw.subarray(0, 6).toString('ascii') === 'GIF87a');
      const isWebp = raw.length >= 12 && raw.subarray(0, 4).toString('ascii') === 'RIFF' && raw.subarray(8, 12).toString('ascii') === 'WEBP';
      const magicOk = (declaredMime === 'image/png' && isPng)
        || (declaredMime === 'image/jpeg' && isJpeg)
        || (declaredMime === 'image/gif' && isGif)
        || (declaredMime === 'image/webp' && isWebp);
      if (!faults.imageAcceptsMimeSpoof && !magicOk) {
        sendJson(res, 415, { ok: false, error: 'mime_magic_mismatch', declaredMime });
        return;
      }
      const parsed = parseFixtureImageBinary(declaredMime, raw);
      const parsedW = parsed?.width ?? Number(body.width ?? 0);
      const parsedH = parsed?.height ?? Number(body.height ?? 0);
      const declaredW = Number(body.width ?? parsedW);
      const declaredH = Number(body.height ?? parsedH);
      const maxPixels = 67_108_864; // 64 megapixels -> 256 MiB RGBA
      if (declaredW * declaredH > maxPixels || parsedW * parsedH > maxPixels) {
        sendJson(res, 413, { ok: false, error: 'pixel_ceiling_exceeded', maxPixels });
        return;
      }
      sendJson(res, 200, {
        ok: true,
        mime: declaredMime || 'image/png',
        width: declaredW,
        height: declaredH,
        parsedWidth: parsedW,
        parsedHeight: parsedH,
        blake3: blake3Hex(raw),
        exif: {
          present: Boolean(parsed?.present),
          colorSpace: parsed?.colorSpace ?? null,
          orientation: parsed?.orientation ?? null,
          hasIccProfile: Boolean(parsed?.hasIccProfile),
        },
        controls: { pan: true, zoom: true },
      });
      return;
    }

    // ---- #34, #37 Media Viewer + Edge Case #9 MediaStream 256 MiB Ceiling ----
    if (method === 'GET' && pathname === '/api/media/item') {
      const audioAvailable = u.searchParams.get('audioDevice') !== 'absent';
      const webvtt = [
        'WEBVTT',
        '',
        '00:00:00.000 --> 00:00:02.000',
        'Welcome to ID media viewer.',
        '',
        '00:00:02.000 --> 00:00:04.000',
        'Timed captions remain visible without audio.',
        '',
      ].join('\n');
      sendJson(res, 200, {
        ok: true,
        kind: 'video',
        mediaRef: { sort: 'video', mime: 'video/webm', size: 128000, hash: blake3Hex('sample-video') },
        audioAvailable,
        degradedToCaptions: !audioAvailable,
        captionsFormat: 'text/vtt',
        webvtt,
        cues: [
          { startTicks: 0, endTicks: 2000, timescale: 1000, text: 'Welcome to ID media viewer.' },
          { startTicks: 2000, endTicks: 4000, timescale: 1000, text: 'Timed captions remain visible without audio.' },
        ],
      });
      return;
    }

    if (method === 'POST' && pathname === '/api/media/stream/open') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const id = `ms-${nextMediaStreamId++}`;
      const ceiling = Number(body.ceilingBytes ?? 268_435_456);
      const initialCredit = Number(body.initialCredit ?? 5000);
      mediaStreams.set(id, {
        id,
        ceiling,
        maxFrameBytes: 65_536,
        bufferedBytes: 0,
        credit: initialCredit,
        ended: false,
        endState: null,
        chunks: [],
      });
      sendJson(res, 201, { ok: true, streamId: id, ceiling, maxFrameBytes: 65_536, credit: initialCredit });
      return;
    }

    if (method === 'POST' && pathname === '/api/media/stream/push') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const st = mediaStreams.get(body.streamId);
      if (!st) {
        sendJson(res, 404, { ok: false, error: 'stream_not_found' });
        return;
      }
      const repeat = Math.max(1, Number(body.repeat ?? 1));
      const frameLen = body.frameBase64 !== undefined
        ? Buffer.from(body.frameBase64, 'base64').length
        : Number(body.frameBytesLen ?? 0);

      for (let i = 0; i < repeat; i++) {
        if (st.ended) {
          sendJson(res, 409, { ok: false, error: 'AlreadyEnded', bufferedBytes: st.bufferedBytes, credit: st.credit });
          return;
        }
        if (frameLen > st.maxFrameBytes) {
          sendJson(res, 413, {
            ok: false,
            error: 'FrameTooLarge',
            size: frameLen,
            max: st.maxFrameBytes,
            bufferedBytes: st.bufferedBytes,
            credit: st.credit,
          });
          return;
        }
        if (!faults.mediastreamBypasses256MiB && st.bufferedBytes + frameLen > st.ceiling) {
          sendJson(res, 413, {
            ok: false,
            error: 'Oversize',
            named: st.bufferedBytes + frameLen,
            max: st.ceiling,
            bufferedBytes: st.bufferedBytes,
            credit: st.credit,
          });
          return;
        }
        if (st.credit <= 0) {
          sendJson(res, 429, { ok: false, error: 'Backpressure', bufferedBytes: st.bufferedBytes, credit: st.credit });
          return;
        }
        st.bufferedBytes += frameLen;
        st.credit -= 1;
      }

      sendJson(res, 200, { ok: true, bufferedBytes: st.bufferedBytes, credit: st.credit });
      return;
    }

    if (method === 'POST' && pathname === '/api/media/stream/finish') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const st = mediaStreams.get(body.streamId);
      if (!st || st.ended) {
        sendJson(res, 409, { ok: false, error: 'AlreadyEnded' });
        return;
      }
      st.ended = true;
      const artifact = { streamId: st.id, size: st.bufferedBytes, hash: blake3Hex(`${st.id}:${st.bufferedBytes}`) };
      st.endState = { kind: 'Artifact', artifact };
      completedMediaArtifacts.push(artifact);
      sendJson(res, 200, { ok: true, artifact });
      return;
    }

    if (method === 'POST' && pathname === '/api/media/stream/abort') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const st = mediaStreams.get(body.streamId);
      if (!st) {
        sendJson(res, 404, { ok: false, error: 'stream_not_found' });
        return;
      }
      st.ended = true;
      st.bufferedBytes = 0;
      st.endState = { kind: 'Discarded', reason: String(body.reason ?? 'aborted') };
      sendJson(res, 200, { ok: true, discarded: true, bufferedBytes: 0 });
      return;
    }

    if (method === 'GET' && pathname === '/api/media/artifacts') {
      sendJson(res, 200, { ok: true, artifacts: completedMediaArtifacts });
      return;
    }

    // ---- #35 Sheets ----
    if (method === 'POST' && pathname === '/api/sheets/eval') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const cells = { ...(body.cells ?? {}), ...(body.mutations ?? {}) };
      sendJson(res, 200, evalSheetsWorkbook(cells, faults));
      return;
    }

    // ---- #36 Notebooks (.ipynb v4 & Roclet) ----
    if (method === 'POST' && pathname === '/api/notebook/run') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const cells = Array.isArray(body.cells) ? body.cells : [];
      const mode = body.mode || 'ipynb';

      // Build topological order for roclet reactive DAG
      const idToCell = new Map(cells.map((c) => [c.id, c]));
      const visited = new Map();
      const order = [];
      let cycleDetected = false;
      const cycleNodes = [];

      function dfs(id) {
        const st = visited.get(id) ?? 0;
        if (st === 2) return;
        if (st === 1) {
          cycleDetected = true;
          cycleNodes.push(id);
          return;
        }
        visited.set(id, 1);
        const cell = idToCell.get(id);
        for (const dep of cell?.deps ?? []) {
          if (idToCell.has(dep)) dfs(dep);
        }
        visited.set(id, 2);
        order.push(id);
      }

      if (mode === 'roclet') {
        for (const c of cells) dfs(c.id);
      } else {
        for (const c of cells) order.push(c.id);
      }

      const env = {};
      let execCounter = 0;
      const executedCells = new Map();

      for (const id of order) {
        const c = idToCell.get(id);
        if (c.cell_type !== 'code') {
          executedCells.set(id, { ...c });
          continue;
        }
        execCounter += 1;
        const src = Array.isArray(c.source) ? c.source.join('') : String(c.source ?? '');
        const outputs = [];
        if (SANDBOX_FORBIDDEN_RE.test(src)) {
          outputs.push({
            output_type: 'error',
            ename: 'SandboxError',
            evalue: 'ambient filesystem/network access forbidden without capability grant',
            traceback: ['Traceback (most recent call last):', `  Cell ${id}`, 'SandboxError: ambient access forbidden'],
          });
        } else if (src.includes('1/0') || src.includes('1 / 0')) {
          if (!faults.notebooksDropsCellErrorTraceback) {
            outputs.push({
              output_type: 'error',
              ename: 'ZeroDivisionError',
              evalue: 'division by zero',
              traceback: ['Traceback (most recent call last):', `  Cell ${id}, line 1`, 'ZeroDivisionError: division by zero'],
            });
          }
        } else {
          // Simple assignment `x = expr` evaluator for deterministic reactive notebook execution
          const assign = /^([a-zA-Z_]\w*)\s*=\s*(.+)$/.exec(src.trim());
          let val;
          if (assign) {
            const varName = assign[1];
            const rhs = assign[2].replace(/\b([a-zA-Z_]\w*)\b/g, (m) => (
              Object.hasOwn(env, m) ? String(env[m]) : m
            ));
            // eslint-disable-next-line no-new-func
            val = Function(`"use strict"; return (${rhs});`)();
            env[varName] = val;
          } else {
            const expr = src.trim().replace(/\b([a-zA-Z_]\w*)\b/g, (m) => (
              Object.hasOwn(env, m) ? String(env[m]) : m
            ));
            // eslint-disable-next-line no-new-func
            val = Function(`"use strict"; return (${expr});`)();
          }
          outputs.push({
            output_type: 'execute_result',
            execution_count: execCounter,
            data: { 'text/plain': String(val) },
            metadata: {},
          });
        }
        executedCells.set(id, {
          ...c,
          execution_count: execCounter,
          outputs,
        });
      }

      const outCells = cells.map((c) => executedCells.get(c.id));
      sendJson(res, 200, {
        ok: true,
        nbformat: 4,
        nbformat_minor: 5,
        metadata: { kernel: 'roclet-python-sandbox' },
        executionOrder: order,
        cycleDetected,
        cycleNodes,
        cells: outCells,
        exports: {
          ipynb: JSON.stringify({ nbformat: 4, nbformat_minor: 5, metadata: {}, cells: outCells }),
          html: `<!doctype html><html><body><main>${outCells.map((c) => `<section data-cell="${escapeHtml(c.id)}">${escapeHtml(c.source)}</section>`).join('')}</main></body></html>`,
          roc: `app [main] { pf: platform "roc-stdio" }\nmain = "${order.join(' -> ')}"\n`,
        },
      });
      return;
    }

    // ---- #38 File Explorer ----
    if (method === 'GET' && pathname === '/api/files/list') {
      const grant = u.searchParams.get('grant') || '';
      const storeFiles = [
        { name: 'architecture.md', source: 'id-store', blake3: blake3Hex('architecture.md'), tags: ['docs', 'm5'], openWith: 'docs-viewer' },
        { name: 'roadmap.deck', source: 'id-store', blake3: blake3Hex('roadmap.deck'), tags: ['slides'], openWith: 'decks' },
        { name: 'diagram.png', source: 'id-store', blake3: blake3Hex('diagram.png'), tags: ['image'], openWith: 'image-viewer' },
      ];
      const localFiles = [];
      if (grant === 'client.file.read' && scopedFsRoot && fs.existsSync(scopedFsRoot)) {
        const rootReal = fs.realpathSync(scopedFsRoot);
        for (const name of fs.readdirSync(scopedFsRoot).sort()) {
          const full = path.join(scopedFsRoot, name);
          let candReal;
          try {
            candReal = fs.realpathSync(full);
          } catch {
            continue;
          }
          const rel = path.relative(rootReal, candReal);
          if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
            continue;
          }
          if (!fs.statSync(candReal).isFile()) continue;
          const content = fs.readFileSync(candReal);
          localFiles.push({
            name,
            source: 'local-granted',
            blake3: blake3Hex(content),
            tags: ['local'],
            openWith: 'docs-viewer',
          });
        }
      }
      sendJson(res, 200, { ok: true, storeFiles, localFiles, localGranted: grant === 'client.file.read' });
      return;
    }

    if (method === 'GET' && pathname === '/api/files/read') {
      const grant = u.searchParams.get('grant') || '';
      if (grant !== 'client.file.read') {
        sendJson(res, 403, { ok: false, error: 'missing_file_read_grant' });
        return;
      }
      const rawParam = u.searchParams.get('path') || '';
      let decoded = rawParam;
      try {
        decoded = decodeURIComponent(rawParam);
      } catch {
        sendJson(res, 400, { ok: false, error: 'path_traversal_refused' });
        return;
      }
      if (!scopedFsRoot) {
        sendJson(res, 403, { ok: false, error: 'scoped_fs_unconfigured' });
        return;
      }
      if (!faults.fileExplorerAllowsPathTraversal) {
        if (
          decoded.includes('..')
          || rawParam.toLowerCase().includes('%2e%2e')
          || path.isAbsolute(decoded)
          || decoded.includes('\0')
          || /\.archive\.\d+$/.test(decoded)
        ) {
          sendJson(res, 403, { ok: false, error: 'path_traversal_refused' });
          return;
        }
        const candidate = path.resolve(scopedFsRoot, decoded);
        const rootReal = fs.realpathSync(scopedFsRoot);
        let lst;
        try {
          lst = fs.lstatSync(candidate);
        } catch {
          sendJson(res, 404, { ok: false, error: 'not_found' });
          return;
        }
        let candReal;
        try {
          candReal = fs.realpathSync(candidate);
        } catch {
          sendJson(res, 403, { ok: false, error: lst.isSymbolicLink() ? 'path_traversal_refused' : 'not_found' });
          return;
        }
        const rel = path.relative(rootReal, candReal);
        if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
          sendJson(res, 403, { ok: false, error: 'path_traversal_refused' });
          return;
        }
        const data = fs.readFileSync(candReal, 'utf8');
        sendJson(res, 200, { ok: true, name: decoded, content: data, blake3: blake3Hex(data) });
        return;
      }
      // Faulty mode: intentionally skips containment checks!
      const candidate = path.resolve(scopedFsRoot, decoded);
      if (!fs.existsSync(candidate)) {
        sendJson(res, 404, { ok: false, error: 'not_found' });
        return;
      }
      const data = fs.readFileSync(candidate, 'utf8');
      sendJson(res, 200, { ok: true, name: decoded, content: data, blake3: blake3Hex(data) });
      return;
    }

    // ---- #39 Graph Explorer (D5 #13888) ----
    if (method === 'POST' && pathname === '/api/graph/dataset') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const incomingObjects = Array.isArray(body.objects) ? body.objects : [];
      const incomingLinks = Array.isArray(body.links) ? body.links : [];
      if (body.replace) {
        defaultDataset = { objects: incomingObjects, links: incomingLinks };
      } else {
        const objMap = new Map(defaultDataset.objects.map((o) => [o.id, o]));
        for (const o of incomingObjects) objMap.set(o.id, o);
        const lnkMap = new Map(defaultDataset.links.map((l) => [l.id, l]));
        for (const l of incomingLinks) lnkMap.set(l.id, l);
        defaultDataset = { objects: [...objMap.values()], links: [...lnkMap.values()] };
      }
      sendJson(res, 200, { ok: true, object_count: defaultDataset.objects.length, link_count: defaultDataset.links.length });
      return;
    }

    if (method === 'POST' && pathname === '/api/graph/frame') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const ds = body.dataset || defaultDataset;
      const frame = computeD5Frame(body, ds, faults);
      sendJson(res, frame.ok ? 200 : 400, frame);
      return;
    }

    if (method === 'POST' && pathname === '/api/graph/intent') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const ds = body.dataset || defaultDataset;
      const result = handleD5Intent(body.intent, body.targetId, body.frame, ds, faults);
      sendJson(res, result.ok ? 200 : 400, result);
      return;
    }

    // ---- #40, #53 QR & D1 URI ----
    if (method === 'POST' && pathname === '/api/qr/d1/parse') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const parsed = parseD1Uri(body.uri, faults);
      sendJson(res, parsed.ok ? 200 : 400, parsed);
      return;
    }

    if (method === 'POST' && pathname === '/api/qr/encode') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const enc = encodeQrPayload(body.text, { isD1Uri: !!body.isD1Uri, faults });
      sendJson(res, enc.ok ? 200 : 400, enc);
      return;
    }

    if (method === 'POST' && pathname === '/api/qr/decode') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const dec = decodeQrMatrix(body.matrix);
      if (!dec.ok) {
        sendJson(res, 400, dec);
        return;
      }
      let canonicalUri = null;
      if (body.asD1Uri) {
        if (dec.text !== dec.text.toUpperCase() || !Array.from(dec.text).every((c) => QR_ALNUM_SET.has(c))) {
          sendJson(res, 400, { ok: false, error: 'not_qr_alphanumeric_form' });
          return;
        }
        const parsed = parseD1Uri(dec.text.toLowerCase(), faults);
        if (!parsed.ok) {
          sendJson(res, 400, parsed);
          return;
        }
        canonicalUri = parsed.uri;
      }
      sendJson(res, 200, { ok: true, text: dec.text, canonicalUri });
      return;
    }

    if (method === 'POST' && pathname === '/api/qr/d1/resolve') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const authorized = !!body.authorized && !body.lapsed;
      if (!authorized) {
        // Exact Slice 3 collapse invariant: identical wire payload for unauthorized & lapsed!
        sendJson(res, 200, { status: 'unavailable' });
        return;
      }
      sendJson(res, 200, { status: 'ok', uri: body.uri });
      return;
    }

    // ---- #41 Sneakernet IDBUNDLE v1 ----
    if (method === 'GET' && pathname === '/api/bundle/store') {
      const scope = u.searchParams.get('scope') || 'default';
      const st = bundleStores.get(scope) ?? new Map();
      sendJson(res, 200, { ok: true, scope, count: st.size, digests: [...st.keys()] });
      return;
    }

    if (method === 'POST' && pathname === '/api/bundle/import') {
      const scope = u.searchParams.get('scope') || 'default';
      if (!bundleStores.has(scope)) bundleStores.set(scope, new Map());
      const st = bundleStores.get(scope);
      const raw = await readRequestBody(req);
      if (faults.idbundlePartialImportOnCorrupt) {
        // Buggy order: mutates store BEFORE verification!
        st.set(`partial-${blake3Hex(raw).slice(0, 16)}`, { size: raw.length });
      }
      const verified = verifyIdBundleV1(raw);
      if (!verified.ok) {
        sendJson(res, 422, { ok: false, error: verified.error, storeCount: st.size });
        return;
      }
      // Atomic all-or-nothing ingest AFTER verification
      for (const obj of verified.objects) {
        st.set(obj.digest, { size: obj.size, kind: obj.kind });
      }
      sendJson(res, 200, {
        ok: true,
        bundleId: verified.bundleId,
        creatorIdentity: verified.creatorIdentity,
        renewalNote: verified.renewalNote,
        importedCount: verified.objects.length,
        storeCount: st.size,
      });
      return;
    }

    // ---- #48 QOTD & #49 Recommendations ----
    if (method === 'GET' && pathname === '/api/qotd') {
      const date = u.searchParams.get('date') || '2026-11-30';
      const emptyCorpus = u.searchParams.get('corpus') === 'empty';
      const oversize = u.searchParams.get('oversize') === '1';
      sendJson(res, 200, { ok: true, ...selectDailyQotd(date, { emptyCorpus, oversize }) });
      return;
    }

    if (method === 'POST' && pathname === '/api/recommendations/edges') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8') || '{}');
      const incoming = Array.isArray(body.edges) ? body.edges : [body];
      const created = [];
      for (const raw of incoming) {
        const version = nextRecoVersion++;
        const edge = {
          object_id: String(raw.object_id || ''),
          family: 'recommendation',
          class: 'recommendation',
          captured_at: raw.captured_at || new Date().toISOString(),
          version,
          inputs_ref: raw.inputs_ref || `inputs:v${version}`,
          readable_by: Array.isArray(raw.readable_by) ? raw.readable_by : null,
          is_public: raw.is_public !== undefined ? Boolean(raw.is_public) : !Array.isArray(raw.readable_by),
          payload: {
            title: raw.title || raw.object_id || '',
            reason: raw.reason || 'related',
            rule_id: raw.rule_id || 'graph-neighbor',
          },
        };
        recoEdges.push(edge);
        created.push(edge);
      }
      sendJson(res, 201, { ok: true, edges: created, count: recoEdges.length });
      return;
    }

    if (method === 'GET' && pathname === '/api/recommendations') {
      const viewer = u.searchParams.get('viewer') || 'bob';
      const filtered = faults.recsLeaksUnreadablePrivateObject
        ? recoEdges
        : recoEdges.filter((r) => (Array.isArray(r.readable_by) ? r.readable_by.includes(viewer) : r.is_public));

      const envelopes = filtered.map(({ readable_by: _rb, is_public: _ip, ...env }) => env);
      sendJson(res, 200, {
        ok: true,
        viewer,
        envelopes,
        retentionPolicies: {
          'hot-short': { window_hours: 24, floor_count: 2 },
          recommendation: { window_days: 30, floor_count: 10 },
          'search-history': { window_days: 90, floor_count: 20, query_text_enabled: false },
          'snapshot-audit': { window_days: 365, floor_count: 50 },
        },
        sidebar: {
          recent: serverSessions.map((s) => ({ id: s.session_id, title: `${s.app_id} (${s.page_id})` })),
          recommendations: envelopes,
          activity: streamEntries.slice(-10).reverse().map((e) => ({ id: e.id, summary: `${e.author}: ${e.body}` })),
        },
      });
      return;
    }

    // ---- #42 HTML Viewer & Edge Case #13 Semantic Markup ----
    if (method === 'GET' && pathname === '/apps/html-viewer') {
      const rawFragment = u.searchParams.get('html')
        ?? '<article><h2>Clean Article</h2><p>Pure semantic content with safe link <a href="/apps/docs-viewer">Docs</a>.</p></article>';
      const sanitized = sanitizeUntrustedHtml(rawFragment, faults);
      const headers = {
        'content-type': 'text/html; charset=utf-8',
        'x-content-type-options': 'nosniff',
      };
      if (!faults.htmlViewerAllowsJavascriptHref) {
        headers['content-security-policy'] = "default-src 'none'; img-src 'self' https: data:; script-src 'none'; style-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'";
      }
      res.writeHead(200, headers);
      res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>HTML Viewer</title></head>
<body>
  <header><h1>ID HTML Viewer</h1></header>
  <nav aria-label="Viewer Navigation"><a href="/apps/html-viewer">Clean</a></nav>
  <main id="viewer-root">${sanitized}</main>
</body></html>`);
      return;
    }

    if (method === 'GET' && pathname === '/apps/html-viewer/embed') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>HTML Viewer WASM Embed</title><script type="module" src="/static/roc-web-wasm/embed.mjs"></script></head>
<body>
  <main>
    <h1>Contained WASM Widget</h1>
    <roc-wasm-app app="html-viewer" src="/static/html-viewer-web.wasm" mode="embed">
      <noscript>Semantic fallback for embedded HTML viewer widget.</noscript>
    </roc-wasm-app>
  </main>
</body></html>`);
      return;
    }

    if (method === 'POST' && pathname === '/api/html-viewer/validate-markup') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const violations = [];
      const css = String(body.rawCss ?? '');
      if (/!important\b/i.test(css)) {
        violations.push({ code: 'CSS_IMPORTANT_FORBIDDEN', message: '!important is a build error in semantic markup' });
      }
      for (const node of body.nodes ?? []) {
        if (['button', 'link', 'field', 'menu-item', 'tab'].includes(node.tag) && !String(node.name ?? '').trim()) {
          violations.push({ code: 'UNNAMED_INTERACTIVE_CONTROL', tag: node.tag });
        }
        for (const attr of Object.keys(node.attrs ?? {})) {
          if (['class', 'style', 'width', 'color', 'align'].includes(attr)) {
            violations.push({ code: 'BANNED_PRESENTATION_ATTR', attr });
          }
          if ((attr === 'href' || attr === 'src') && !isSafeViewerUrl(node.attrs[attr])) {
            violations.push({ code: 'DANGEROUS_URL_SCHEME', attr, value: node.attrs[attr] });
          }
        }
      }
      const clamps = [];
      if (body.contrastAssertion && Number(body.contrastAssertion.requestedRatio) < 4.5) {
        clamps.push({
          dimension: 'contrast',
          requested: Number(body.contrastAssertion.requestedRatio),
          clamped: 4.5,
          reason: 'platform_min_contrast_wcag_aa',
        });
      }
      sendJson(res, violations.length === 0 ? 200 : 422, {
        ok: violations.length === 0,
        violations,
        clamps,
      });
      return;
    }

    // ---- #43 Gopher Viewer Safe Malformed Degradation ----
    if (method === 'POST' && pathname === '/api/gopher-viewer/parse') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const raw = String(body.rawMenu ?? '');
      const cleanRaw = raw.replace(/\x1b\[[0-9;]*[a-zA-Z]|\x1b/g, '');
      const lines = cleanRaw.split(/\r?\n/).filter((l) => l !== '.' && l.length > 0);
      const items = lines.map((line) => {
        const type = line[0];
        const parts = line.slice(1).split('\t');
        if (parts.length < 4 || !/^\d+$/.test(parts[3])) {
          return { type: 'i', display: line, selector: '', host: 'error.host', port: 0, degraded: true };
        }
        return { type, display: parts[0], selector: parts[1], host: parts[2], port: Number(parts[3]), degraded: false };
      });
      sendJson(res, 200, { ok: true, items });
      return;
    }

    // ---- #44 Gemini Viewer TOFU & Status 11 Sensitive Input ----
    if (method === 'POST' && pathname === '/api/gemini-viewer/check') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      if (body.action === 'verify_tofu') {
        if (typeof body.actualFingerprint !== 'string' || body.actualFingerprint.trim().length === 0) {
          sendJson(res, 400, { ok: false, error: 'missing_fingerprint', halted: true });
          return;
        }
        const key = `${body.host}:${body.port}`;
        const pinned = tofuPins.get(key);
        if (pinned && pinned !== body.actualFingerprint && !faults.geminiAcceptsTofuMismatchOrUnmasked11) {
          sendJson(res, 403, {
            ok: false,
            error: 'tofu_mismatch',
            expectedFingerprint: pinned,
            actualFingerprint: body.actualFingerprint,
            halted: true,
          });
          return;
        }
        sendJson(res, 200, { ok: true, tofuStatus: pinned ? 'matched' : 'first_use' });
        return;
      }
      if (body.action === 'prompt_input') {
        const status = Number(body.status);
        const secret = String(body.input ?? '');
        const masked = status === 11 && !faults.geminiAcceptsTofuMismatchOrUnmasked11;
        sendJson(res, 200, {
          ok: true,
          status,
          masked,
          displayEcho: masked ? '********' : secret,
        });
        return;
      }
      sendJson(res, 400, { ok: false, error: 'unknown_action' });
      return;
    }

    // ---- #45 Telnet Viewer Plaintext Gate (#13929 Q4) ----
    if (method === 'POST' && pathname === '/api/telnet-viewer/connect') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const gate = checkPlaintextGate(String(body.host ?? ''), {
        overlayTunnel: !!body.overlayTunnel,
        allowPlaintextNonLoopback: !!body.allowPlaintextNonLoopback,
      });
      if (!gate.allowed && !faults.telnetBypassesPlaintextGate) {
        sendJson(res, 403, { ok: false, error: 'plaintext_gate_refused', gate });
        return;
      }
      sendJson(res, 200, { ok: true, gate });
      return;
    }

    // ---- #46 SSH Viewer Host-Key & OSC 133 vs Raw PTY Separation ----
    if (method === 'POST' && pathname === '/api/ssh-viewer/connect') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const expectedFp = typeof sshInfo?.hostKeyFingerprint === 'string' && sshInfo.hostKeyFingerprint.trim().length > 0
        ? sshInfo.hostKeyFingerprint.trim()
        : null;
      if (!expectedFp) {
        sendJson(res, 403, {
          ok: false,
          error: 'ssh_host_key_unconfigured',
        });
        return;
      }
      if (typeof body.presentedFingerprint !== 'string' || body.presentedFingerprint.trim().length === 0) {
        sendJson(res, 403, {
          ok: false,
          error: 'missing_host_key_fingerprint',
          expectedFingerprint: expectedFp,
        });
        return;
      }
      if (body.presentedFingerprint !== expectedFp) {
        sendJson(res, 403, {
          ok: false,
          error: 'host_key_mismatch',
          expectedFingerprint: expectedFp,
          presentedFingerprint: body.presentedFingerprint,
        });
        return;
      }
      if (body.requestRawPty && !body.rawPtyCapabilityGranted) {
        sendJson(res, 403, {
          ok: false,
          error: 'raw_pty_capability_required',
          grantedSurface: 'osc133_command_blocks',
          instanceBound: true,
        });
        return;
      }
      sendJson(res, 200, {
        ok: true,
        surface: body.requestRawPty ? 'raw_pty' : 'osc133_command_blocks',
        instanceId: 'ssh-inst-1',
        hostKeyVerified: true,
      });
      return;
    }

    // ---- #47 Multi-Transport Asymmetric Carrier Contract (Edge Case #14) ----
    if (method === 'GET' && pathname === '/api/transport/adapters') {
      sendJson(res, 200, { ok: true, adapters, carrierPubHex });
      return;
    }

    if (method === 'POST' && pathname === '/api/transport/sign') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const payloadBuf = Buffer.from(JSON.stringify(body.payload ?? {}), 'utf8');
      const sigHex = crypto.sign(null, payloadBuf, carrierKeyPair.privateKey).toString('hex');
      sendJson(res, 200, { ok: true, sigHex, signerPubHex: carrierPubHex });
      return;
    }

    if (method === 'POST' && pathname === '/api/transport/revoke') {
      const body = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const tok = String(body.cap_token ?? body.capability_ref ?? '').trim();
      if (tok) revokedCaps.add(tok);
      sendJson(res, 200, { ok: true, revoked: tok });
      return;
    }

    if (method === 'POST' && pathname === '/api/transport/dispatch') {
      const env = JSON.parse((await readRequestBody(req)).toString('utf8'));
      const sendAd = adapters.find((a) => a.name === env.send_adapter);
      const recvAd = adapters.find((a) => a.name === env.reply_route?.adapter);
      if (!sendAd || !recvAd) {
        sendJson(res, 400, { ok: false, error: 'unknown_adapter' });
        return;
      }

      // 1. Proxy write-off-by-default & scope ceiling
      if (sendAd.shape === 'proxy' && env.required_level && LEVEL_ORDER[env.required_level] > LEVEL_ORDER[sendAd.custody.scope_ceiling]) {
        if (!sendAd.custody.writes_enabled_by_default) {
          sendJson(res, 403, { ok: false, error: 'proxy_writes_disabled_by_default' });
          return;
        }
      }

      // 2. Downgrade check: strong authority cannot be asserted over weaker-declared path
      const reqLvl = LEVEL_ORDER[env.required_level ?? 'read'] ?? 1;
      const sendLvl = LEVEL_ORDER[sendAd.levels.send] ?? 1;
      if (reqLvl > sendLvl && !faults.asymmetricCarrierAcceptsDowngradeOrRevoked) {
        sendJson(res, 403, {
          ok: false,
          error: 'downgrade_rejected',
          requiredLevel: env.required_level,
          pathLevel: sendAd.levels.send,
        });
        return;
      }

      // 3. Carrier header spoofing check: authenticate payload signature, NEVER carrier From header!
      const payloadBuf = Buffer.from(JSON.stringify(env.payload ?? {}), 'utf8');
      let sigValid = false;
      if (typeof env.signatureHex === 'string' && /^[0-9a-f]{128}$/i.test(env.signatureHex)) {
        sigValid = crypto.verify(null, payloadBuf, carrierKeyPair.publicKey, Buffer.from(env.signatureHex, 'hex'));
      }
      if (!sigValid) {
        sendJson(res, 403, { ok: false, error: 'spoofed_carrier_identity_rejected' });
        return;
      }

      // 4. Receipt-time revocation check (even if valid at send time!)
      if (revokedCaps.has(env.capability_ref) && !faults.asymmetricCarrierAcceptsDowngradeOrRevoked) {
        sendJson(res, 403, { ok: false, error: 'capability_revoked_at_receipt', capability_ref: env.capability_ref });
        return;
      }

      sendJson(res, 200, {
        ok: true,
        dispatched: true,
        asymmetric: sendAd.name !== recvAd.name,
        send_adapter: sendAd.name,
        reply_route: env.reply_route,
        authenticated_signer: carrierPubHex,
        receipt: { via: env.reply_route.adapter, address: env.reply_route.address, status: 'delivered' },
      });
      return;
    }

    sendJson(res, 404, { ok: false, error: 'not_found', path: pathname });
  });

  return srv;
}

export async function startViewersGopherServer({ faults = {} } = {}) {
  const srv = await createMockGopherServer((selector, query) => {
    if (selector === '/search' && query !== null) {
      return `iSearch hits for ${query}\tfake\t127.0.0.1\t0\r\n0Matched Doc\t/doc/1\t127.0.0.1\t${srv.port}\r\n.\r\n`;
    }
    if (selector === '/doc/1') {
      return 'First line of Gopher doc.\r\n..escaped leading dot line\r\n.\r\n';
    }
    if (selector === '/malformed') {
      return '3Unknown selector: /malformed\tfake\t(NULL)\t0\r\n.\r\n';
    }
    const lines = [
      'iID Gopher Viewers Root\tfake\t127.0.0.1\t0',
      `0Plain Text Doc\t/doc/1\t127.0.0.1\t${srv.port}`,
      `1Submenu Directory\t/sub\t127.0.0.1\t${srv.port}`,
      `7Search Endpoint\t/search\t127.0.0.1\t${srv.port}`,
      `hHTML Reference\tURL:http://127.0.0.1/\t127.0.0.1\t${srv.port}`,
    ];
    if (faults.missingDotCrlf) {
      return `${lines.join('\r\n')}\r\n`;
    }
    return `${lines.join('\r\n')}\r\n.\r\n`;
  });
  return srv;
}

export async function startViewersGeminiServers(baseCertDir) {
  const primaryCertDir = path.join(baseCertDir, 'primary');
  const rotatedCertDir = path.join(baseCertDir, 'rotated');
  fs.mkdirSync(primaryCertDir, { recursive: true });
  fs.mkdirSync(rotatedCertDir, { recursive: true });

  const certPrimary = await generateSelfSignedCert(primaryCertDir, 'localhost');
  const certRotated = await generateSelfSignedCert(rotatedCertDir, 'localhost');

  const makeHandler = (getPort) => (reqUrl) => {
    const u = new URL(reqUrl);
    if (u.pathname === '/input') return '10 Enter search query\r\n';
    if (u.pathname === '/secret') return '11 Enter sensitive token\r\n';
    if (u.pathname === '/redirect') return `30 gemini://127.0.0.1:${getPort()}/\r\n`;
    if (u.pathname === '/loop') return `30 gemini://127.0.0.1:${getPort()}/loop\r\n`;
    if (u.pathname === '/temp-fail') return '40 Temporary failure\r\n';
    if (u.pathname === '/missing') return '51 Resource not found\r\n';
    if (u.pathname === '/cert-required') return '60 Client certificate required\r\n';
    return [
      '20 text/gemini; charset=utf-8\r\n',
      '# ID Gemini Capsule\n',
      '## Navigation\n',
      '=> /input Query Prompt\n',
      '* Gemtext list item\n',
      '> Gemtext blockquote\n',
      '```txt\n',
      'preformatted gemtext block\n',
      '```\n',
    ].join('');
  };

  let primarySrv;
  primarySrv = await createMockGeminiServer({
    cert: certPrimary.cert,
    key: certPrimary.key,
    handler: makeHandler(() => primarySrv.port),
  });

  let rotatedSrv;
  rotatedSrv = await createMockGeminiServer({
    cert: certRotated.cert,
    key: certRotated.key,
    handler: makeHandler(() => rotatedSrv.port),
  });

  return {
    primarySrv,
    rotatedSrv,
    endpoint: {
      host: primarySrv.host,
      port: primarySrv.port,
      fingerprint: primarySrv.fingerprint,
      certDir: primaryCertDir,
      rotatedHost: rotatedSrv.host,
      rotatedPort: rotatedSrv.port,
      rotatedFingerprint: rotatedSrv.fingerprint,
      rotatedCertDir,
    },
    async close() {
      await rotatedSrv.close();
      await primarySrv.close();
    },
  };
}

export async function startViewersTelnetServer() {
  return createMockTelnetServer((socket) => {
    const parser = new TelnetStreamParser();
    socket.write(Buffer.from([
      TELNET.IAC, TELNET.DO, TELNET_OPT.NAWS,
      TELNET.IAC, TELNET.DO, TELNET_OPT.TTYPE,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.ECHO,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.SGA,
    ]));
    socket.write('WELCOME ID-TELNET\r\n');

    socket.on('data', (chunk) => {
      const { dataBuf, newCommands } = parser.feed(chunk);
      for (const c of newCommands) {
        if (c.cmd === TELNET.WILL && c.opt === TELNET_OPT.TTYPE) {
          socket.write(Buffer.from([TELNET.IAC, TELNET.SB, TELNET_OPT.TTYPE, TTYPE.SEND, TELNET.IAC, TELNET.SE]));
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.NAWS && c.payload && c.payload.length >= 4) {
          const cols = (c.payload[0] << 8) | c.payload[1];
          const rows = (c.payload[2] << 8) | c.payload[3];
          socket.write(`NAWS=${cols}x${rows}\r\n`);
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.TTYPE && c.payload && c.payload[0] === TTYPE.IS) {
          const term = c.payload.subarray(1).toString('ascii');
          socket.write(`TTYPE=${term}\r\n`);
        }
      }
      if (dataBuf.length > 0) {
        for (const line of dataBuf.toString('utf8').split(/\r?\n/).filter(Boolean)) {
          socket.write(`ECHO:${line}\r\n`);
        }
      }
    });
  });
}

export async function startViewersSshServer() {
  const srv = await createMockSshBannerServer({
    banner: 'SSH-2.0-id_viewers_ssh_1.0',
    sendKexInit: true,
  });
  const hostKeyFingerprint = `SHA256:${crypto.createHash('sha256').update('id-viewers-ssh-host-key-v1').digest('base64').replace(/=+$/, '')}`;
  return {
    srv,
    endpoint: {
      host: srv.host,
      port: srv.port,
      banner: srv.banner,
      hostKeyFingerprint,
    },
    async close() {
      await srv.close();
    },
  };
}

// ---------------------------------------------------------------------------
// 10. Stdio TUI Fixture Scripts (Written under fixtureRoot/viewers-state/bin)
// ---------------------------------------------------------------------------

function writeStdioScripts(stateDir) {
  const binDir = path.join(stateDir, 'bin');
  fs.mkdirSync(binDir, { recursive: true });

  const scripts = {
    'image_tui.mjs': `import readline from 'node:readline';
const displayMode = process.env.ID_DISPLAY || 'auto';
let zoom = 100;
let panX = 0;
let panY = 0;
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
console.log('IMAGE-VIEWER READY mode=' + displayMode);
rl.on('line', (raw) => {
  const line = raw.trim();
  if (line === 'info') {
    console.log('IMAGE: sample.png 2x2 image/png blake3=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef zoom=' + zoom + '% pan=' + panX + ',' + panY);
  } else if (line === 'display text') {
    console.log('DISPLAY: text (ID_DISPLAY=text active)');
  } else if (line === 'zoom +') {
    zoom += 50;
    console.log('ZOOM: ' + zoom + '%');
  } else if (line === 'pan right') {
    panX += 10;
    console.log('PAN: ' + panX + ',' + panY);
  } else if (line === 'ladder kitty') {
    if (displayMode === 'text') {
      console.log('LADDER: ascii (forced by ID_DISPLAY=text) ##..');
    } else {
      console.log('LADDER: kitty presenter=APC_G format=f100 chunk=4096');
    }
  } else if (line === 'ladder halfblock') {
    console.log('LADDER: halfblock ▀▄█ ');
  } else if (line === 'ladder ascii') {
    console.log('LADDER: ascii ##  ##');
  } else if (line === 'quit') {
    console.log('BYE');
    rl.close();
  }
});
`,
    'graph_tui.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
console.log('GRAPH-TUI READY');
rl.on('line', (raw) => {
  const line = raw.trim();
  if (line === 'render') {
    console.log('Root Design Note [note] (edited)');
    console.log('  <- reply: Peer Review Comment [note]');
    console.log('  -> quote: Spec Excerpt [note]');
    console.log('also linked:');
    console.log('  Peer Review Comment -mention-> Spec Excerpt');
  } else if (line === 'quit') {
    console.log('BYE');
    rl.close();
  }
});
`,
    'html_tui.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
console.log('HTML-TUI READY');
rl.on('line', (raw) => {
  const line = raw.trim();
  if (line === 'open /sample') {
    console.log('TITLE: ID HTML Viewer');
    console.log('[1] Docs Viewer (/apps/docs-viewer)');
    console.log('[2] Graph Explorer (/apps/graph-explorer)');
  } else if (line === 'follow 1') {
    console.log('NAVIGATED: /apps/docs-viewer');
  } else if (line === 'quit') {
    console.log('BYE');
    rl.close();
  }
});
`,
    'ssh_tui.mjs': `import readline from 'node:readline';
const displayMode = process.env.ID_DISPLAY || 'auto';
const allowed = new Set(['auto', 'alternate', 'primary', 'text']);
if (!allowed.has(displayMode)) {
  process.stderr.write('world: ID_DISPLAY must be one of: auto, alternate, primary, text\\r\\n');
  process.exit(2);
}
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
console.log('SSH-VIEWER READY ID_DISPLAY=' + displayMode + ' surface=osc133');
rl.on('line', (raw) => {
  const line = raw.trim();
  if (line.startsWith('exec ')) {
    const cmd = line.slice(5);
    console.log(JSON.stringify({ surface: 'osc133', command: cmd, cwd: '/workspace', exit_status: 0, raw_pty_granted: false }));
  } else if (line === 'pty raw') {
    console.log('ERROR: raw_pty_capability_required');
  } else if (line === 'quit') {
    console.log('BYE');
    rl.close();
  }
});
`,
    'default_view_tui.mjs': `import readline from 'node:readline';
const displayMode = process.env.ID_DISPLAY || 'auto';
const pages = { '1': 'explore_graph', '2': 'stream', '3': 'discover', '4': 'apps', '5': 'qotd' };
let active = 'explore_graph';
const sessionId = 'sess-tui-1';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
console.log('DEFAULT-VIEW-TUI READY mode=' + displayMode);
console.log('REGIONS: [1:Explore+Graph] [2:Stream] [3:Discover] [4:Apps/BG] [5:QOTD] session=' + sessionId + ' restarts=0');
rl.on('line', (raw) => {
  const line = raw.trim();
  if (pages[line]) {
    active = pages[line];
    console.log('PAGE: ' + active + ' session=' + sessionId + ' restarts=0');
  } else if (line === 'quit') {
    console.log('BYE');
    rl.close();
  }
});
`,
  };

  for (const [name, content] of Object.entries(scripts)) {
    fs.writeFileSync(path.join(binDir, name), content, 'utf8');
  }
  return {
    viewers_image_tui: { command: process.execPath, cwd: stateDir, args: ['./bin/image_tui.mjs'] },
    viewers_graph_tui: { command: process.execPath, cwd: stateDir, args: ['./bin/graph_tui.mjs'] },
    viewers_html_tui: { command: process.execPath, cwd: stateDir, args: ['./bin/html_tui.mjs'] },
    viewers_ssh_tui: { command: process.execPath, cwd: stateDir, args: ['./bin/ssh_tui.mjs'] },
    viewers_default_view_tui: { command: process.execPath, cwd: stateDir, args: ['./bin/default_view_tui.mjs'] },
  };
}

// ---------------------------------------------------------------------------
// 11. Untracked Repo Artifacts (Strictly within E2E-2C Allowed Paths)
// ---------------------------------------------------------------------------

const OWNED_APPS = [
  'docs-viewer',
  'decks',
  'image-viewer',
  'media-viewer',
  'sheets',
  'notebook',
  'file-explorer',
  'graph-explorer',
  'qr',
  'html-viewer',
  'gopher-viewer',
  'gemini-viewer',
  'telnet-viewer',
  'ssh-viewer',
  'qotd',
  'recommendations',
  'default-view',
];

function writeUntrackedRepoArtifacts(repoRoot) {
  // 1. Packages: id-pdf (#56) and id-qr (#53)
  const idPdfDir = path.join(repoRoot, 'pkgs', 'id', 'packages', 'id-pdf');
  fs.mkdirSync(idPdfDir, { recursive: true });
  fs.writeFileSync(
    path.join(idPdfDir, 'package.roc'),
    'package [Pdf] {}\n',
    'utf8',
  );
  fs.writeFileSync(
    path.join(idPdfDir, 'Pdf.roc'),
    [
      'module [letter, a4, default_margin, doc, doc_with_size, heading, paragraph, render_str, render_bytes]',
      'letter = { width: 612, height: 792 }',
      'a4 = { width: 595, height: 842 }',
      'default_margin = 54',
      'render_str = \\_d -> "%PDF-1.4\\n%%EOF\\n"',
      'render_bytes = \\d -> Str.to_utf8(render_str(d))',
      '',
    ].join('\n'),
    'utf8',
  );

  const idQrDir = path.join(repoRoot, 'pkgs', 'id', 'packages', 'id-qr');
  fs.mkdirSync(idQrDir, { recursive: true });
  fs.writeFileSync(
    path.join(idQrDir, 'package.roc'),
    'package [Qr] {}\n',
    'utf8',
  );
  fs.writeFileSync(
    path.join(idQrDir, 'Qr.roc'),
    [
      'module [encode, encode_with_mode, encode_d1_uri, to_matrix, to_svg, to_halfblock, to_ascii, decode_matrix]',
      'quiet_zone = 4',
      'encode_d1_uri = \\uri -> uri',
      'to_svg = \\_qr -> "<svg shape-rendering=\\"crispEdges\\"></svg>"',
      'to_halfblock = \\_qr -> "▀▄█ "',
      'to_ascii = \\_qr -> "##  "',
      '',
    ].join('\n'),
    'utf8',
  );

  // 2. Owned Apps (17 apps under pkgs/id/apps/*)
  const webWasm = buildSyntheticWasm({ prefix: 'web' });
  for (const appId of OWNED_APPS) {
    const appDir = path.join(repoRoot, 'pkgs', 'id', 'apps', appId);
    fs.mkdirSync(path.join(appDir, 'core'), { recursive: true });
    fs.mkdirSync(path.join(appDir, 'web'), { recursive: true });
    fs.mkdirSync(path.join(appDir, 'stdio'), { recursive: true });
    fs.mkdirSync(path.join(appDir, 'program'), { recursive: true });
    fs.writeFileSync(
      path.join(appDir, 'app.toml'),
      [
        '[app]',
        `id = "${appId}"`,
        `name = "${appId}"`,
        'purity = "pure"',
        '',
        '[targets]',
        'web = "web/main.roc"',
        'stdio = "stdio/main.roc"',
        'program = "program/main.roc"',
        '',
      ].join('\n'),
      'utf8',
    );
    fs.writeFileSync(path.join(appDir, 'core', 'App.roc'), `module [init, update, view]\n`, 'utf8');
    fs.writeFileSync(path.join(appDir, 'web', 'main.roc'), `app [web_init] {}\n`, 'utf8');
    fs.writeFileSync(path.join(appDir, 'stdio', 'main.roc'), `app [main] {}\n`, 'utf8');
    fs.writeFileSync(path.join(appDir, 'program', 'main.roc'), `app [plaza_init] {}\n`, 'utf8');
    if (appId === 'html-viewer' || appId === 'default-view') {
      fs.writeFileSync(path.join(appDir, 'web', `${appId}-web.wasm`), webWasm);
    }
  }

  return { idPdfDir, idQrDir };
}

// ---------------------------------------------------------------------------
// 12. Fixture Plugin Entry Point
// ---------------------------------------------------------------------------

export async function setupFixtures(fixtureRoot, sharedCtx) {
  if (!sharedCtx?.repoRoot) {
    throw new Error('viewers_fixtures requires sharedCtx.repoRoot populated by base_fixtures.mjs');
  }

  const stateDir = path.join(fixtureRoot, 'viewers-state');
  const scopedFsRoot = path.join(stateDir, 'scoped-fs');
  fs.mkdirSync(scopedFsRoot, { recursive: true });

  // Scoped FS files + decoy outside file + symlink escape for File Explorer (#38)
  fs.writeFileSync(path.join(scopedFsRoot, 'notes.md'), '# Scoped Local Note\nSafe inside granted root.\n', 'utf8');
  const outsideSecret = path.join(stateDir, 'outside-secret.txt');
  fs.writeFileSync(outsideSecret, 'SECRET_OUTSIDE_SCOPED_ROOT_NEVER_LEAK\n', 'utf8');
  const escapeLink = path.join(scopedFsRoot, 'escape-link');
  if (!fs.existsSync(escapeLink)) {
    fs.symlinkSync(outsideSecret, escapeLink);
  }
  const arbitraryEscape = path.join(scopedFsRoot, 'arbitrary-escape-symlink');
  if (!fs.existsSync(arbitraryEscape)) {
    fs.symlinkSync(outsideSecret, arbitraryEscape);
  }
  const danglingEscape = path.join(scopedFsRoot, 'dangling-escape-symlink');
  try {
    fs.lstatSync(danglingEscape);
  } catch {
    fs.symlinkSync(path.join(stateDir, 'nonexistent-outside-target.txt'), danglingEscape);
  }

  // Untracked repo artifacts (strictly under E2E-2C allowed dirs)
  const { idPdfDir, idQrDir } = writeUntrackedRepoArtifacts(sharedCtx.repoRoot);

  // Real stdio scripts under viewers-state/bin
  const stdioCmds = writeStdioScripts(stateDir);
  sharedCtx.targets.stdioCommands = {
    ...(sharedCtx.targets.stdioCommands ?? {}),
    ...stdioCmds,
  };

  // Start ephemeral protocol servers on 127.0.0.1:0 (NEVER touch base_fixtures endpoints!)
  const gopherSrv = await startViewersGopherServer();
  sharedCtx.cleanups.push(() => gopherSrv.close());
  sharedCtx.endpoints.viewersGopher = { host: gopherSrv.host, port: gopherSrv.port };

  const geminiBundle = await startViewersGeminiServers(path.join(stateDir, 'gemini-certs'));
  sharedCtx.cleanups.push(() => geminiBundle.close());
  sharedCtx.endpoints.viewersGemini = geminiBundle.endpoint;

  const telnetSrv = await startViewersTelnetServer();
  sharedCtx.cleanups.push(() => telnetSrv.close());
  sharedCtx.endpoints.viewersTelnet = { host: telnetSrv.host, port: telnetSrv.port };

  const sshBundle = await startViewersSshServer();
  sharedCtx.cleanups.push(() => sshBundle.close());
  sharedCtx.endpoints.viewersSsh = sshBundle.endpoint;

  // Real Ed25519 keypair + valid IDBUNDLE v1 fixture bytes
  const bundleKeyPair = crypto.generateKeyPairSync('ed25519');
  const pubDer = bundleKeyPair.publicKey.export({ type: 'spki', format: 'der' });
  const bundlePublicKeyHex = pubDer.subarray(pubDer.length - 32).toString('hex');
  const bundleCreatorIdentity = `keyset:${bundlePublicKeyHex}`;

  const sampleObj1 = Buffer.from('Hello ID Sneakernet Object 1', 'utf8');
  const sampleObj2 = Buffer.from('Hello ID Sneakernet Object 2', 'utf8');
  const sampleObj1Digest = blake3Hex(sampleObj1);
  const sampleObj2Digest = blake3Hex(sampleObj2);

  const sampleD1ObjUri = `id://any/graph/v2/obj/raw-blake3-256.${sampleObj1Digest}`;
  const sampleD1HeadUri = `id://any/graph/v2/head/raw-blake3-256.${sampleObj1Digest}/at/raw-blake3-256.${sampleObj2Digest}`;

  const validBundleBytes = buildIdBundleV1({
    keyPair: bundleKeyPair,
    creatorIdentity: bundleCreatorIdentity,
    createdAt: 1764460800n,
    expiresAt: 1767052800n,
    objects: [
      { data: sampleObj1, kind: 1 },
      { data: sampleObj2, kind: 1 },
    ],
    scope: sampleD1ObjUri,
    renewalNote: 'offline sneakernet courier transfer',
  });

  const badSigBundleBytes = buildIdBundleV1({
    keyPair: bundleKeyPair,
    creatorIdentity: bundleCreatorIdentity,
    objects: [{ data: sampleObj1, kind: 1 }],
    corruptSignature: true,
  });

  const badDigestBundleBytes = buildIdBundleV1({
    keyPair: bundleKeyPair,
    creatorIdentity: bundleCreatorIdentity,
    objects: [{ data: sampleObj1, kind: 1 }],
    corruptObjectDigest: true,
  });

  const trailingBytesBundle = new Uint8Array(
    Buffer.concat([Buffer.from(validBundleBytes), Buffer.from([0x00])]),
  );

  const unknownCriticalTagBundle = buildIdBundleV1({
    keyPair: bundleKeyPair,
    creatorIdentity: bundleCreatorIdentity,
    objects: [{ data: sampleObj1, kind: 1 }],
    extraTlv: [{ tag: 0x2a, val: Buffer.from('critical-unknown', 'ascii') }],
  });

  const tooManyEntriesBundle = buildIdBundleV1({
    keyPair: bundleKeyPair,
    creatorIdentity: bundleCreatorIdentity,
    objects: [{ data: sampleObj1, kind: 1 }],
    fakeEntryCount: 4097,
  });

  const httpSrv = await startViewersHttpServer({
    stateDir,
    geminiInfo: geminiBundle.endpoint,
    sshInfo: sshBundle.endpoint,
  });
  sharedCtx.cleanups.push(() => httpSrv.close());
  sharedCtx.endpoints.viewersHttp = httpSrv.url;

  const samplePngBytes = buildValidPngBytes(2, 2, { srgb: true, exifOrientation: 1, exifColorSpace: 1 });

  // Plain JSON-serializable values + genuine Uint8Arrays ONLY!
  sharedCtx.targets.viewersSuite = {
    stateDir,
    packages: {
      idPdfDir,
      idQrDir,
    },
    pdfSampleTitle: 'ID Multiplatform Architecture Guide',
    samplePngBytes,
    sampleD1ObjUri,
    sampleD1HeadUri,
    bundlePublicKeyHex,
    bundleCreatorIdentity,
    validBundleBytes,
    corruptBundles: {
      badSignature: badSigBundleBytes,
      badDigest: badDigestBundleBytes,
      trailingBytes: trailingBytesBundle,
      unknownCriticalTag: unknownCriticalTagBundle,
      tooManyEntries: tooManyEntriesBundle,
    },
    sampleSshWrongFingerprint: 'SHA256:0000000000000000000000000000000000000000000',
  };

  return sharedCtx;
}
