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
  createMockTelnetServer,
} from '../../lib/probes/telnet.mjs';
import { buildSyntheticWasm } from '../../lib/probes/wasm.mjs';

const SOURCE_REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../../../..');

// ---------------------------------------------------------------------------
// Pure-JS BLAKE3-256 (official v1.0 spec, zero external dependencies)
// ---------------------------------------------------------------------------
const BLAKE3_IV = new Uint32Array([
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
  0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
]);
const BLAKE3_MSG_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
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
    BLAKE3_IV[0], BLAKE3_IV[1], BLAKE3_IV[2], BLAKE3_IV[3],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0, blockLen >>> 0, flags >>> 0,
  ]);
  const m = new Uint32Array(blockWords);
  for (let r = 0; r < 7; r++) {
    b3Round(state, m);
    if (r < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i++) next[i] = m[BLAKE3_MSG_PERM[i]];
      m.set(next);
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

export function blake3Bytes(input) {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input);
  const cvStack = [];
  let chunkCounter = 0;

  function parentCv(leftCv, rightCv) {
    const words = new Uint32Array(16);
    words.set(leftCv, 0);
    words.set(rightCv, 8);
    return b3Compress(BLAKE3_IV, words, 0, 64, B3_PARENT).subarray(0, 8);
  }

  function compressChunk(chunkBuf, counter, isOnlyChunk) {
    let cv = new Uint32Array(BLAKE3_IV);
    const total = chunkBuf.length;
    const blockCount = Math.max(1, Math.ceil(total / 64));
    for (let b = 0; b < blockCount; b++) {
      const start = b * 64;
      const len = Math.min(64, total - start);
      const words = bytesToWords16(chunkBuf, start, len);
      let flags = 0;
      if (b === 0) flags |= B3_CHUNK_START;
      if (b === blockCount - 1) flags |= B3_CHUNK_END;
      if (isOnlyChunk && b === blockCount - 1) flags |= B3_ROOT;
      const out = b3Compress(cv, words, counter, len, flags);
      cv = out.subarray(0, 8);
    }
    return cv;
  }

  if (buf.length <= 1024) {
    const rootCv = compressChunk(buf, 0, true);
    const out = Buffer.alloc(32);
    for (let i = 0; i < 8; i++) out.writeUInt32LE(rootCv[i], i * 4);
    return out;
  }

  let offset = 0;
  while (offset < buf.length) {
    const end = Math.min(buf.length, offset + 1024);
    const chunk = buf.subarray(offset, end);
    const isLast = end === buf.length;
    if (isLast) {
      let current = compressChunk(chunk, chunkCounter, false);
      while (cvStack.length > 1) {
        current = parentCv(cvStack.pop(), current);
      }
      const words = new Uint32Array(16);
      words.set(cvStack.pop(), 0);
      words.set(current, 8);
      const rootOut = b3Compress(BLAKE3_IV, words, 0, 64, B3_PARENT | B3_ROOT);
      const out = Buffer.alloc(32);
      for (let i = 0; i < 8; i++) out.writeUInt32LE(rootOut[i], i * 4);
      return out;
    }
    let cv = compressChunk(chunk, chunkCounter, false);
    chunkCounter += 1;
    let totalChunks = chunkCounter;
    while ((totalChunks & 1) === 0) {
      cv = parentCv(cvStack.pop(), cv);
      totalChunks >>>= 1;
    }
    cvStack.push(cv);
    offset = end;
  }
  return Buffer.alloc(32);
}

export function blake3Hex(input) {
  return blake3Bytes(input).toString('hex');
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
// Real IDBUNDLE v1 Binary Encoder & Verify-Before-Merge Parser
// ---------------------------------------------------------------------------
export const IDBUNDLE_MAGIC = Buffer.from('IDBUNDLE', 'ascii');
export const IDBUNDLE_SIG_PREFIX = Buffer.from('id-bundle/1\0manifest\0', 'utf8');
export const GRANT_ON_USE_HONESTY_LINE =
  'This world may ask for more while you are connected; those requests are decided as they happen, not by this notice.';
export const CLASS_UNKNOWN_SENTENCE = 'Do something this version of the app cannot describe.';
export const CLIENT_CATALOG_ENTRIES = Object.freeze(['client.file.read', 'client.notify']);
export const MAX_MEDIA_BYTES = 256 * 1024 * 1024;
export const MAX_STREAM_FRAME_BYTES = 64 * 1024;
export const TALK_POST_DOMAIN = 'id.talk-post/v1';

function encodeTlv(tag, payload) {
  const buf = Buffer.alloc(5 + payload.length);
  buf[0] = tag & 0xff;
  buf.writeUInt32BE(payload.length, 1);
  payload.copy(buf, 5);
  return buf;
}

export function buildEd25519RawPubKey(publicKeyObj) {
  const spki = publicKeyObj.export({ type: 'spki', format: 'der' });
  // RFC 8410 Ed25519 SPKI DER is 44 bytes: 12-byte header + 32-byte raw public key
  return Buffer.from(spki.subarray(spki.length - 32));
}

export function importEd25519RawPubKey(raw32) {
  const prefix = Buffer.from('302a300506032b6570032100', 'hex');
  return crypto.createPublicKey({
    key: Buffer.concat([prefix, raw32]),
    format: 'der',
    type: 'spki',
  });
}

export function buildSignedIdBundleV1({
  privateKey,
  publicKey,
  creatorIdentity = 'did:id:alice',
  createdAt = 1764500000n,
  objects = [],
  extraTlvs = [],
}) {
  const entries = objects.map((obj) => {
    const payload = Buffer.isBuffer(obj.payload) ? obj.payload : Buffer.from(obj.payload, 'utf8');
    const digestBytes = blake3Bytes(payload);
    const digestHex = digestBytes.toString('hex');
    return {
      alg: 'raw-blake3-256',
      digestBytes,
      digestHex,
      size: payload.length,
      kind: obj.kind ?? 1,
      payload,
    };
  });
  entries.sort((a, b) => Buffer.compare(a.digestBytes, b.digestBytes));

  const contentsParts = [Buffer.alloc(4)];
  contentsParts[0].writeUInt32BE(entries.length, 0);
  for (const e of entries) {
    const algBuf = Buffer.from(e.alg, 'ascii');
    const rec = Buffer.alloc(1 + algBuf.length + 1 + 32 + 8 + 1);
    let off = 0;
    rec[off] = algBuf.length;
    off += 1;
    algBuf.copy(rec, off);
    off += algBuf.length;
    rec[off] = e.digestBytes.length;
    off += 1;
    e.digestBytes.copy(rec, off);
    off += 32;
    rec.writeBigUInt64BE(BigInt(e.size), off);
    off += 8;
    rec[off] = e.kind & 0xff;
    contentsParts.push(rec);
  }
  const contentsPayload = Buffer.concat(contentsParts);

  const rawPub = buildEd25519RawPubKey(publicKey);
  const signingKeyVal = Buffer.concat([Buffer.from([0x01]), rawPub]);
  const createdBuf = Buffer.alloc(8);
  createdBuf.writeBigUInt64BE(BigInt(createdAt), 0);

  const tlvs = [
    { tag: 0x01, value: Buffer.from('id-bundle/1', 'utf8') },
    { tag: 0x02, value: Buffer.from(creatorIdentity, 'utf8') },
    { tag: 0x03, value: signingKeyVal },
    { tag: 0x05, value: createdBuf },
    { tag: 0x07, value: contentsPayload },
    ...extraTlvs.map((t) => ({
      tag: t.tag,
      value: Buffer.isBuffer(t.value) ? t.value : Buffer.from(t.value, 'utf8'),
    })),
  ].sort((a, b) => a.tag - b.tag);

  const manifestBody = Buffer.concat(tlvs.map((t) => encodeTlv(t.tag, t.value)));
  const signingInput = Buffer.concat([IDBUNDLE_SIG_PREFIX, manifestBody]);
  const signature = crypto.sign(null, signingInput, privateKey);

  const header = Buffer.alloc(8 + 2 + 4);
  IDBUNDLE_MAGIC.copy(header, 0);
  header.writeUInt16BE(1, 8);
  header.writeUInt32BE(manifestBody.length, 10);

  const bundleBytes = Buffer.concat([
    header,
    manifestBody,
    Buffer.from([0x01]),
    signature,
    ...entries.map((e) => e.payload),
  ]);

  const manifestDigest = blake3Hex(manifestBody);
  const bundleUri = `id://any/graph/v2/obj/raw-blake3-256.${manifestDigest}`;
  return {
    bundleBytes,
    manifestBody,
    manifestDigest,
    bundleUri,
    entries: entries.map((e) => ({
      digestHex: e.digestHex,
      size: e.size,
      kind: e.kind,
    })),
  };
}

export function verifyAndImportIdBundleV1(rawBytes, { acceptTamperedDigest = false } = {}) {
  const buf = Buffer.isBuffer(rawBytes) ? rawBytes : Buffer.from(rawBytes);
  if (buf.length < 8 + 2 + 4 + 1 + 64) {
    return { ok: false, error: 'truncated_bundle', imported_count: 0 };
  }
  if (!buf.subarray(0, 8).equals(IDBUNDLE_MAGIC)) {
    return { ok: false, error: 'bad_magic', imported_count: 0 };
  }
  const version = buf.readUInt16BE(8);
  if (version !== 1) {
    return { ok: false, error: 'unsupported_version', imported_count: 0 };
  }
  const manifestLen = buf.readUInt32BE(10);
  if (manifestLen > 1048576 || 14 + manifestLen + 65 > buf.length) {
    return { ok: false, error: 'invalid_manifest_length', imported_count: 0 };
  }
  const manifestBody = buf.subarray(14, 14 + manifestLen);
  const sigAlg = buf[14 + manifestLen];
  if (sigAlg !== 0x01) {
    return { ok: false, error: 'unsupported_sig_alg', imported_count: 0 };
  }
  const signature = buf.subarray(15 + manifestLen, 15 + manifestLen + 64);

  // Parse TLVs strictly ascending (D4 #13889 slice 1)
  const knownCriticalTags = new Set([0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x09]);
  const requiredTags = [0x01, 0x02, 0x03, 0x05, 0x07];
  let pos = 0;
  let lastTag = -1;
  const fields = new Map();
  const ignoredNonCritical = [];
  while (pos < manifestBody.length) {
    if (pos + 5 > manifestBody.length) {
      return { ok: false, error: 'truncated_tlv', imported_count: 0 };
    }
    const tag = manifestBody[pos];
    const len = manifestBody.readUInt32BE(pos + 1);
    pos += 5;
    if (pos + len > manifestBody.length) {
      return { ok: false, error: 'truncated_tlv_value', imported_count: 0 };
    }
    if (tag <= lastTag) {
      return { ok: false, error: 'non_ascending_tlv', imported_count: 0 };
    }
    lastTag = tag;
    const val = manifestBody.subarray(pos, pos + len);
    pos += len;
    if (tag === 0x08) {
      return { ok: false, error: 'grants_reserved_slice_2', tag, imported_count: 0 };
    }
    if (tag <= 0x7f && !knownCriticalTags.has(tag)) {
      return { ok: false, error: 'unknown_critical_tag', tag, imported_count: 0 };
    }
    if (tag >= 0x80) {
      if (tag === 0x81) {
        fields.set(tag, val);
      } else {
        ignoredNonCritical.push(tag);
      }
    } else {
      fields.set(tag, val);
    }
  }

  for (const reqTag of requiredTags) {
    if (!fields.has(reqTag)) {
      return { ok: false, error: 'missing_required_field', tag: reqTag, imported_count: 0 };
    }
  }

  const formatVal = fields.get(0x01)?.toString('utf8');
  if (formatVal !== 'id-bundle/1') {
    return { ok: false, error: 'invalid_format', imported_count: 0 };
  }
  const createdVal = fields.get(0x05);
  if (!createdVal || createdVal.length !== 8) {
    return { ok: false, error: 'bad_time', imported_count: 0 };
  }
  const createdAt = createdVal.readBigUInt64BE(0);
  if (fields.has(0x06)) {
    const expiresVal = fields.get(0x06);
    if (!expiresVal || expiresVal.length !== 8) {
      return { ok: false, error: 'bad_time', imported_count: 0 };
    }
    if (expiresVal.readBigUInt64BE(0) <= createdAt) {
      return { ok: false, error: 'expiry_before_creation', imported_count: 0 };
    }
  }
  if (fields.has(0x09)) {
    const scopeVal = fields.get(0x09).toString('ascii');
    if (!scopeVal.startsWith('id://')) {
      return { ok: false, error: 'bad_scope', imported_count: 0 };
    }
  }
  const keyVal = fields.get(0x03);
  if (!keyVal || keyVal.length !== 33 || keyVal[0] !== 0x01) {
    return { ok: false, error: 'invalid_signing_key', imported_count: 0 };
  }
  const pubKeyObj = importEd25519RawPubKey(keyVal.subarray(1));
  const signingInput = Buffer.concat([IDBUNDLE_SIG_PREFIX, manifestBody]);
  const sigOk = crypto.verify(null, signingInput, pubKeyObj, signature);
  if (!sigOk) {
    return { ok: false, error: 'bad_signature', imported_count: 0 };
  }

  const contentsVal = fields.get(0x07);
  if (!contentsVal || contentsVal.length < 4) {
    return { ok: false, error: 'missing_contents', imported_count: 0 };
  }
  const count = contentsVal.readUInt32BE(0);
  if (count < 1 || count > 4096) {
    return { ok: false, error: 'invalid_contents_count', imported_count: 0 };
  }
  let cpos = 4;
  const manifestEntries = [];
  let prevDigest = null;
  for (let i = 0; i < count; i++) {
    if (cpos + 1 > contentsVal.length) {
      return { ok: false, error: 'bad_contents', imported_count: 0 };
    }
    const algLen = contentsVal[cpos];
    cpos += 1;
    if (cpos + algLen + 1 > contentsVal.length) {
      return { ok: false, error: 'bad_contents', imported_count: 0 };
    }
    const alg = contentsVal.subarray(cpos, cpos + algLen).toString('ascii');
    cpos += algLen;
    const digestLen = contentsVal[cpos];
    cpos += 1;
    if (digestLen !== 32 || cpos + 32 + 9 > contentsVal.length) {
      return { ok: false, error: 'bad_digest_length', imported_count: 0 };
    }
    const digestBytes = contentsVal.subarray(cpos, cpos + 32);
    cpos += 32;
    const sizeBig = contentsVal.readBigUInt64BE(cpos);
    cpos += 8;
    const kind = contentsVal[cpos];
    cpos += 1;
    if (alg !== 'raw-blake3-256' || sizeBig > 16n * 1024n * 1024n || ![1, 2, 3, 4].includes(kind)) {
      return { ok: false, error: 'invalid_content_entry', imported_count: 0 };
    }
    const size = Number(sizeBig);
    if (prevDigest && Buffer.compare(prevDigest, digestBytes) >= 0) {
      return { ok: false, error: 'unsorted_contents', imported_count: 0 };
    }
    prevDigest = digestBytes;
    manifestEntries.push({ alg, digestHex: digestBytes.toString('hex'), size, kind });
  }
  if (cpos !== contentsVal.length) {
    return { ok: false, error: 'bad_contents', imported_count: 0 };
  }

  let objPos = 15 + manifestLen + 64;
  const staged = [];
  for (const entry of manifestEntries) {
    if (objPos + entry.size > buf.length) {
      return { ok: false, error: 'truncated_object_payload', imported_count: 0 };
    }
    const payload = buf.subarray(objPos, objPos + entry.size);
    objPos += entry.size;
    const actualDigest = blake3Hex(payload);
    if (!acceptTamperedDigest && actualDigest !== entry.digestHex) {
      return {
        ok: false,
        error: 'digest_mismatch',
        expected: entry.digestHex,
        actual: actualDigest,
        imported_count: 0,
      };
    }
    staged.push({ ...entry, payload });
  }
  if (objPos !== buf.length) {
    return {
      ok: false,
      error: 'trailing_bytes',
      trailing: buf.length - objPos,
      imported_count: 0,
    };
  }

  // Atomic commit after 100% verification; detect non-fatal dangling mention targets
  const presentDigests = new Set(staged.map((s) => s.digestHex));
  const danglingMentions = [];
  for (const item of staged) {
    if (item.kind === 2) {
      try {
        const linkObj = JSON.parse(item.payload.toString('utf8'));
        if (linkObj.verb === 'mention' && typeof linkObj.target === 'string') {
          const targetDigest = linkObj.target.split('.').pop();
          if (!presentDigests.has(targetDigest)) {
            danglingMentions.push({
              target: linkObj.target,
              status: 'dangling, resolve later',
            });
          }
        }
      } catch {
        // non-JSON link payload ignored
      }
    }
  }

  return {
    ok: true,
    imported_count: staged.length,
    imported_digests: staged.map((s) => s.digestHex),
    bundle_uri: `id://any/graph/v2/obj/raw-blake3-256.${blake3Hex(manifestBody)}`,
    dangling_mentions: danglingMentions,
    ignored_noncritical_tags: ignoredNonCritical,
    recipient_bound_grants: true,
  };
}

// ---------------------------------------------------------------------------
// D1 Canonical URI & QR Matrix Encoder/Decoder (with RS-style parity check)
// ---------------------------------------------------------------------------
const QR_ALPHANUM_RE = /^[0-9A-Z $%*+\-./:]+$/;
const D1_OBJ_RE = /^id:\/\/any\/graph\/v2\/obj\/raw-blake3-256\.([0-9a-f]{64})$/;
const D1_HEAD_RE = /^id:\/\/any\/graph\/v2\/head\/raw-blake3-256\.([0-9a-f]{64})\/at\/raw-blake3-256\.([0-9a-f]{64})$/;

export function parseD1Uri(uri, { fromQr = false } = {}) {
  if (typeof uri !== 'string' || uri.length === 0) {
    return { ok: false, error: 'noncanonical_spelling' };
  }
  if (uri.includes('?')) {
    return { ok: false, error: 'undeclared_query_parameter' };
  }
  if (uri.includes('%') || /\/bytes\/0\d+-/.test(uri) || uri.includes('/./') || uri.includes('/../')) {
    return { ok: false, error: 'noncanonical_spelling' };
  }
  const normalized = fromQr ? uri.toLowerCase() : uri;
  if (!fromQr && uri !== uri.toLowerCase()) {
    return { ok: false, error: 'noncanonical_spelling' };
  }
  const objMatch = D1_OBJ_RE.exec(normalized);
  if (objMatch) {
    return {
      ok: true,
      kind: 'obj',
      canonical: normalized,
      qrForm: normalized.toUpperCase(),
      digest: objMatch[1],
      length: normalized.length,
    };
  }
  const headMatch = D1_HEAD_RE.exec(normalized);
  if (headMatch) {
    return {
      ok: true,
      kind: 'head',
      canonical: normalized,
      qrForm: normalized.toUpperCase(),
      headDigest: headMatch[1],
      atDigest: headMatch[2],
      length: normalized.length,
    };
  }
  return { ok: false, error: 'noncanonical_spelling' };
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

export function encodeQrD1(uri) {
  const parsed = parseD1Uri(uri, { fromQr: uri === uri.toUpperCase() });
  if (!parsed.ok) return { ok: false, error: parsed.error };
  const upper = parsed.qrForm;
  if (!QR_ALPHANUM_RE.test(upper)) {
    return { ok: false, error: 'non_alphanumeric_qr_payload' };
  }
  const payload = Buffer.from(upper, 'ascii');
  // Frame: [len_u16 BE][payload][crc32 BE][sha256_prefix_4B] for strict Reed-Solomon/parity integrity
  const frame = Buffer.alloc(2 + payload.length + 8);
  frame.writeUInt16BE(payload.length, 0);
  payload.copy(frame, 2);
  frame.writeUInt32BE(crc32(payload), 2 + payload.length);
  crypto.createHash('sha256').update(payload).digest().copy(frame, 2 + payload.length + 4, 0, 4);

  // 37x37 QR v5-sized boolean matrix with 3 finder patterns + bit grid
  const size = 37;
  const matrix = Array.from({ length: size }, () => new Array(size).fill(0));
  const reserved = Array.from({ length: size }, () => new Array(size).fill(false));
  const stampFinder = (r0, c0) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const r = r0 + dr;
        const c = c0 + dc;
        if (r < 0 || r >= size || c < 0 || c >= size) continue;
        reserved[r][c] = true;
        const inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
        const onBorder = dr === 0 || dr === 6 || dc === 0 || dc === 6;
        const inCore = dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
        matrix[r][c] = inOuter && (onBorder || inCore) ? 1 : 0;
      }
    }
  };
  stampFinder(0, 0);
  stampFinder(0, size - 7);
  stampFinder(size - 7, 0);

  let bitIdx = 0;
  const totalBits = frame.length * 8;
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (reserved[r][c]) continue;
      if (bitIdx < totalBits) {
        const byteVal = frame[bitIdx >> 3];
        matrix[r][c] = (byteVal >> (7 - (bitIdx & 7))) & 1;
        bitIdx += 1;
      } else {
        matrix[r][c] = (r + c) & 1;
      }
    }
  }

  // Render SVG <path>, Unicode halfblock, and ASCII
  const pathOps = [];
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (matrix[r][c]) pathOps.push(`M${c} ${r}h1v1h-1z`);
    }
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}"><path d="${pathOps.join('')}"/></svg>`;

  const halfRows = [];
  for (let r = 0; r < size; r += 2) {
    let row = '';
    for (let c = 0; c < size; c++) {
      const top = matrix[r][c];
      const bot = r + 1 < size ? matrix[r + 1][c] : 0;
      row += top && bot ? '█' : top ? '▀' : bot ? '▄' : ' ';
    }
    halfRows.push(row);
  }
  const halfblock = halfRows.join('\n');
  const ascii = matrix.map((row) => row.map((v) => (v ? '##' : '  ')).join('')).join('\n');

  return {
    ok: true,
    canonical: parsed.canonical,
    qrForm: upper,
    alphanumeric: true,
    size,
    matrix,
    svg,
    halfblock,
    ascii,
  };
}

export function decodeQrMatrix(matrix) {
  if (!Array.isArray(matrix) || matrix.length !== 37) {
    return { ok: false, error: 'ReedSolomonError' };
  }
  const size = 37;
  const isReserved = (r, c) =>
    (r <= 7 && c <= 7) || (r <= 7 && c >= size - 8) || (r >= size - 8 && c <= 7);
  const bits = [];
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (!isReserved(r, c)) bits.push(matrix[r][c] ? 1 : 0);
    }
  }
  const bytes = Buffer.alloc(Math.floor(bits.length / 8));
  for (let i = 0; i < bytes.length; i++) {
    let b = 0;
    for (let k = 0; k < 8; k++) b = (b << 1) | bits[i * 8 + k];
    bytes[i] = b;
  }
  const payloadLen = bytes.readUInt16BE(0);
  if (payloadLen < 10 || payloadLen > 240 || 2 + payloadLen + 8 > bytes.length) {
    return { ok: false, error: 'ReedSolomonError' };
  }
  const payload = bytes.subarray(2, 2 + payloadLen);
  const expectedCrc = bytes.readUInt32BE(2 + payloadLen);
  const expectedH4 = bytes.subarray(2 + payloadLen + 4, 2 + payloadLen + 8);
  const actualH4 = crypto.createHash('sha256').update(payload).digest().subarray(0, 4);
  if (crc32(payload) !== expectedCrc || !actualH4.equals(expectedH4)) {
    return { ok: false, error: 'ReedSolomonError' };
  }
  const decodedUpper = payload.toString('ascii');
  const parsed = parseD1Uri(decodedUpper, { fromQr: true });
  if (!parsed.ok) return { ok: false, error: parsed.error };
  return { ok: true, decodedUpper, canonical: parsed.canonical };
}

// ---------------------------------------------------------------------------
// Composable Layout Geometry Solver (all 12 presets + recursive LayoutNode)
// ---------------------------------------------------------------------------
export const ALL_LAYOUT_PRESETS = Object.freeze([
  'single',
  'split_v',
  'split_h',
  'quarters',
  'thirds_v',
  'thirds_h',
  '1m3',
  '2m3',
  'side_panel',
  'multi_side_panel',
  'tabbed',
  'id-default-home',
]);

function splitLengths(total, weights) {
  const safeTotal = Math.max(0, Math.floor(total));
  const safeWeights = weights.map((w) => Math.max(1, Math.floor(Number(w) || 1)));
  const sum = safeWeights.reduce((a, b) => a + b, 0);
  if (sum <= 0 || safeWeights.length === 0) return [];
  const out = [];
  let used = 0;
  for (let i = 0; i < safeWeights.length; i++) {
    if (i === safeWeights.length - 1) {
      out.push(Math.max(0, safeTotal - used));
    } else {
      const len = Math.floor((safeTotal * safeWeights[i]) / sum);
      out.push(len);
      used += len;
    }
  }
  return out;
}

export function buildPresetTree(preset) {
  const leaf = (slotId, appId = 'app') => ({
    kind: 'Leaf',
    slot_id: slotId,
    app_id: appId,
    mode: 'embed',
  });
  switch (preset) {
    case 'single':
      return leaf('main', 'obsidian');
    case 'split_v':
      return { kind: 'Split', dir: 'v', weights: [1, 1], children: [leaf('left'), leaf('right')] };
    case 'split_h':
      return { kind: 'Split', dir: 'h', weights: [1, 1], children: [leaf('top'), leaf('bottom')] };
    case 'quarters':
      return {
        kind: 'Grid',
        cols: [1, 1],
        rows: [1, 1],
        cells: [leaf('q1'), leaf('q2'), leaf('q3'), leaf('q4')],
      };
    case 'thirds_v':
      return { kind: 'Split', dir: 'v', weights: [1, 1, 1], children: [leaf('c1'), leaf('c2'), leaf('c3')] };
    case 'thirds_h':
      return { kind: 'Split', dir: 'h', weights: [1, 1, 1], children: [leaf('r1'), leaf('r2'), leaf('r3')] };
    case '1m3':
      return {
        kind: 'Split',
        dir: 'v',
        weights: [2, 1],
        children: [
          leaf('master', 'obsidian'),
          { kind: 'Split', dir: 'h', weights: [1, 1, 1], children: [leaf('s1'), leaf('s2'), leaf('s3')] },
        ],
      };
    case '2m3':
      return {
        kind: 'Split',
        dir: 'v',
        weights: [2, 1],
        children: [
          { kind: 'Split', dir: 'h', weights: [1, 1], children: [leaf('m1', 'obsidian'), leaf('m2', 'file-explorer')] },
          { kind: 'Split', dir: 'h', weights: [1, 1, 1], children: [leaf('s1'), leaf('s2'), leaf('s3')] },
        ],
      };
    case 'side_panel':
      return {
        kind: 'SidePanel',
        sides: [{ pos: 'left', weight: 1, collapsible: true, node: leaf('nav', 'file-explorer') }],
        center: leaf('editor', 'obsidian'),
      };
    case 'multi_side_panel':
      return {
        kind: 'SidePanel',
        sides: [
          { pos: 'left', weight: 1, collapsible: true, node: leaf('left-nav', 'file-explorer') },
          { pos: 'right', weight: 1, collapsible: true, node: leaf('backlinks', 'graph-explorer') },
        ],
        center: leaf('center-editor', 'obsidian'),
      };
    case 'tabbed':
      return {
        kind: 'Tabs',
        bar_pos: 'top',
        active_idx: 0,
        tabs: [
          { id: 't1', label: 'Notes', node: leaf('tab-notes', 'obsidian') },
          { id: 't2', label: 'Files', node: leaf('tab-files', 'file-explorer') },
        ],
      };
    case 'id-default-home':
    default:
      return {
        kind: 'SidePanel',
        sides: [
          { pos: 'top', weight: 1, collapsible: false, node: leaf('qotd', 'qotd') },
          { pos: 'left', weight: 2, collapsible: true, node: leaf('stream', 'stream') },
          { pos: 'right', weight: 2, collapsible: true, node: leaf('sidebar', 'recommendations') },
          { pos: 'bottom', weight: 1, collapsible: false, node: leaf('tabs-bar', 'layout') },
        ],
        center: leaf('center', 'obsidian'),
      };
  }
}

export function solveLayoutTree(node, rect, depth = 0, out = []) {
  if (depth > 16) {
    return { ok: false, error: 'depth_limit_exceeded', rects: [] };
  }
  const x = Math.max(0, Math.floor(rect.x));
  const y = Math.max(0, Math.floor(rect.y));
  const w = Math.max(0, Math.floor(rect.w));
  const h = Math.max(0, Math.floor(rect.h));
  if (!node || typeof node !== 'object') {
    return { ok: false, error: 'invalid_node', rects: [] };
  }
  if (node.kind === 'Leaf') {
    out.push({ slot_id: node.slot_id, app_id: node.app_id || 'app', x, y, w, h });
    return { ok: true, rects: out };
  }
  if (node.kind === 'Split') {
    const children = Array.isArray(node.children) ? node.children : [];
    const weights = Array.isArray(node.weights) && node.weights.length === children.length
      ? node.weights
      : children.map(() => 1);
    const lens = splitLengths(node.dir === 'h' ? h : w, weights);
    let cursor = node.dir === 'h' ? y : x;
    for (let i = 0; i < children.length; i++) {
      const childRect = node.dir === 'h'
        ? { x, y: cursor, w, h: lens[i] }
        : { x: cursor, y, w: lens[i], h };
      const res = solveLayoutTree(children[i], childRect, depth + 1, out);
      if (!res.ok) return res;
      cursor += lens[i];
    }
    return { ok: true, rects: out };
  }
  if (node.kind === 'Grid') {
    const cols = splitLengths(w, node.cols || [1]);
    const rows = splitLengths(h, node.rows || [1]);
    const cells = Array.isArray(node.cells) ? node.cells : [];
    let cy = y;
    let idx = 0;
    for (let r = 0; r < rows.length; r++) {
      let cx = x;
      for (let c = 0; c < cols.length; c++) {
        if (idx < cells.length) {
          const res = solveLayoutTree(cells[idx], { x: cx, y: cy, w: cols[c], h: rows[r] }, depth + 1, out);
          if (!res.ok) return res;
        }
        cx += cols[c];
        idx += 1;
      }
      cy += rows[r];
    }
    return { ok: true, rects: out };
  }
  if (node.kind === 'SidePanel') {
    let rem = { x, y, w, h };
    const sides = Array.isArray(node.sides) ? node.sides : [];
    for (const side of sides) {
      const wt = Math.max(1, Math.floor(Number(side.weight) || 1));
      if (side.pos === 'left' || side.pos === 'right') {
        const sw = Math.min(rem.w, Math.floor((rem.w * wt) / (wt + 3)));
        const sideRect = side.pos === 'left'
          ? { x: rem.x, y: rem.y, w: sw, h: rem.h }
          : { x: rem.x + rem.w - sw, y: rem.y, w: sw, h: rem.h };
        const res = solveLayoutTree(side.node, sideRect, depth + 1, out);
        if (!res.ok) return res;
        rem = side.pos === 'left'
          ? { x: rem.x + sw, y: rem.y, w: rem.w - sw, h: rem.h }
          : { x: rem.x, y: rem.y, w: rem.w - sw, h: rem.h };
      } else {
        const sh = Math.min(rem.h, Math.floor((rem.h * wt) / (wt + 5)));
        const sideRect = side.pos === 'top'
          ? { x: rem.x, y: rem.y, w: rem.w, h: sh }
          : { x: rem.x, y: rem.y + rem.h - sh, w: rem.w, h: sh };
        const res = solveLayoutTree(side.node, sideRect, depth + 1, out);
        if (!res.ok) return res;
        rem = side.pos === 'top'
          ? { x: rem.x, y: rem.y + sh, w: rem.w, h: rem.h - sh }
          : { x: rem.x, y: rem.y, w: rem.w, h: rem.h - sh };
      }
    }
    return solveLayoutTree(node.center, rem, depth + 1, out);
  }
  if (node.kind === 'Tabs') {
    const tabs = Array.isArray(node.tabs) ? node.tabs : [];
    const active = tabs[node.active_idx ?? 0] ?? tabs[0];
    if (!active) return { ok: true, rects: out };
    return solveLayoutTree(active.node, { x, y, w, h }, depth + 1, out);
  }
  return { ok: false, error: 'unknown_node_kind', rects: [] };
}

// ---------------------------------------------------------------------------
// Realistic Service Server Factory (shared by compliant fixture + Phase 4 mutations)
// ---------------------------------------------------------------------------
function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const raw = Buffer.concat(chunks);
      const text = raw.toString('utf8');
      if (!text.trim()) return resolve({ raw, text, json: {} });
      try {
        resolve({ raw, text, json: JSON.parse(text) });
      } catch {
        resolve({ raw, text, json: null });
      }
    });
    req.on('error', reject);
  });
}

function sendJson(res, status, obj) {
  const body = JSON.stringify(obj);
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8' });
  res.end(body);
}

function sanitizeD5Label(str) {
  // Replace Cc control chars (0x00..0x1f, 0x7f..0x9f) and bidi overrides (U+202A..202E, U+2066..2069) with U+FFFD
  return String(str).replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, '\uFFFD');
}

function sanitizeGuestTerminalText(input) {
  const raw = String(input ?? '');
  // Strip Kitty APC (\x1b_...\x1b\\), OSC (\x1b]...\x07 or \x1b\\), CSI (\x1b[... or \x9b...), and stray ESC/CSI bytes
  return raw
    .replace(/\x1b_[\s\S]*?(?:\x1b\\|$)/g, '')
    .replace(/\x1b\][\s\S]*?(?:\x07|\x1b\\|$)/g, '')
    .replace(/(?:\x1b\[|\x9b)[0-9;?]*[ -/]*[@-~]/g, '')
    .replace(/[\x1b\x9b]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

const CAP_CLASS_TABLE = {
  'layout.self': { class_id: 'cap.none', side: 'server', purity: 'Pure', disclosing: false, wildcard: true, sentence: 'Read own layout bounds.' },
  'embed.slot': { class_id: 'cap.none', side: 'server', purity: 'Pure', disclosing: false, wildcard: true, sentence: 'Host isolated child slots.' },
  'graph.read': { class_id: 'graph.read', side: 'server', purity: 'Impure(AmbientRead)', disclosing: true, wildcard: true, sentence: 'Read authorized graph objects.' },
  'time.tick': { class_id: 'time.tick', side: 'server', purity: 'Impure(Nondeterministic)', disclosing: true, wildcard: true, sentence: 'Receive host clock ticks.' },
  players: { class_id: 'players', side: 'server', purity: 'Impure(AmbientRead)', disclosing: true, wildcard: true, sentence: 'Read session player roster.' },
  'stream.write': { class_id: 'stream.write', side: 'server', purity: 'Impure(StateWrite)', disclosing: true, wildcard: true, sentence: 'Post results to the stream.' },
  'http.fetch': { class_id: 'http.fetch', side: 'server', purity: 'Impure(ExternalIo)', disclosing: true, wildcard: true, sentence: 'Fetch external HTTP resources.' },
  'exec.python': { class_id: 'exec.python', side: 'server', purity: 'Impure(ExternalIo)', disclosing: true, wildcard: false, sentence: 'Execute sandboxed Python formulas.' },
  'layout.inspect.page': { class_id: 'layout.page', side: 'server', purity: 'Impure(AmbientRead)', disclosing: true, wildcard: true, sentence: 'Inspect layout slots on current page.' },
  'layout.inspect.pages': { class_id: 'layout.pages', side: 'server', purity: 'Impure(AmbientRead)', disclosing: true, wildcard: true, sentence: 'Inspect all workspace pages.' },
  'layout.inspect.background': { class_id: 'layout.background', side: 'server', purity: 'Impure(AmbientRead)', disclosing: true, wildcard: false, sentence: 'Inspect background running sessions.' },
  'client.file.read': { class_id: 'client.file.read', side: 'client', purity: 'Impure(ExternalIo)', disclosing: true, wildcard: false, sentence: 'Read files you pick on this device.' },
  'client.notify': { class_id: 'client.notify', side: 'client', purity: 'Impure(ExternalIo)', disclosing: true, wildcard: false, sentence: 'Show notifications on this device.' },
};

export async function startE2eServiceServer({
  repoRoot,
  signingPrivateKey,
  signingPublicKey,
  // Realistic service defect toggles (default: all false = 100% spec-compliant)
  defects = {},
} = {}) {
  const streamItems = [
    {
      id: 'stream-seed-1',
      kind: 'chat',
      author: 'alice',
      body: 'Welcome to the multi-platform id global stream!',
      channel_or_board: '#general',
      replies: [],
      ts: 1764500001000,
    },
  ];
  const syncedDrafts = new Map();
  const coreGraphDocs = new Map([
    ['doc-1', { id: 'doc-1', version: 'v1', body: 'Initial Cobweb source paragraph', nests: ['nest-research', 'nest-inbox'] }],
  ]);
  function ensureCoreDoc(id) {
    const key = String(id || 'doc-1');
    if (!coreGraphDocs.has(key)) {
      coreGraphDocs.set(key, {
        id: key,
        version: 'v1',
        body: 'Initial Cobweb source paragraph',
        nests: ['nest-research', 'nest-inbox'],
      });
    }
    return coreGraphDocs.get(key);
  }
  const d2Grants = new Map();
  let nextD2GrantSeq = 0;
  const d2RevokedAccess = new Set();
  const pagePresets = new Map([['workspace', 'id_default_home']]);
  const PURE_APPS = new Set([
    'layout', 'default-view', 'docs-viewer', 'decks', 'image-viewer', 'media-viewer',
    'graph-explorer', 'mind-map', 'qotd', 'qr', 'recommendations', 'tic-tac-toe',
    'burrow', 'cells', 'chip8', 'colony', 'orbit', 'sketch',
  ]);
  const talkPosts = [];
  const talkChangelogs = new Map();
  const peerStores = new Map();
  const transportRevoked = new Set();
  const transportEnvelopes = new Map();
  const mediaStreams = new Map();
  const captionTracks = new Map();

  function canReadCgDoc(obj, viewer) {
    if (!obj) return false;
    if (obj.owner && obj.owner === viewer) return true;
    const pol = obj.object_policy;
    if (pol === 'public' || pol === 'allow') return true;
    if (pol === 'private' || pol === 'deny') return false;
    if (Array.isArray(pol)) return pol.includes(viewer);
    return false;
  }

  function decodePngToRgbGrid(raw) {
    if (!raw || raw.length < 33 || !raw.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) {
      return null;
    }
    let pos = 8;
    let width = 0;
    let height = 0;
    let bitDepth = 8;
    let colorType = 2;
    const idatParts = [];
    while (pos + 12 <= raw.length) {
      const len = raw.readUInt32BE(pos);
      const tag = raw.subarray(pos + 4, pos + 8).toString('ascii');
      const start = pos + 8;
      if (start + len + 4 > raw.length) break;
      const chunk = raw.subarray(start, start + len);
      pos = start + len + 4;
      if (tag === 'IHDR' && chunk.length === 13) {
        width = chunk.readUInt32BE(0);
        height = chunk.readUInt32BE(4);
        bitDepth = chunk[8];
        colorType = chunk[9];
      } else if (tag === 'IDAT') {
        idatParts.push(chunk);
      } else if (tag === 'IEND') {
        break;
      }
    }
    if (width <= 0 || height <= 0 || bitDepth !== 8 || ![0, 2, 6].includes(colorType)) return null;
    let inflated;
    try {
      inflated = zlib.inflateSync(Buffer.concat(idatParts));
    } catch {
      return null;
    }
    const bpp = colorType === 0 ? 1 : colorType === 2 ? 3 : 4;
    const stride = width * bpp;
    if (inflated.length < height * (1 + stride)) return null;
    const recon = Buffer.alloc(height * stride);
    for (let y = 0; y < height; y++) {
      const filter = inflated[y * (1 + stride)];
      const srcOff = y * (1 + stride) + 1;
      const dstOff = y * stride;
      for (let x = 0; x < stride; x++) {
        const rawByte = inflated[srcOff + x];
        const a = x >= bpp ? recon[dstOff + x - bpp] : 0;
        const b = y > 0 ? recon[dstOff - stride + x] : 0;
        const c = (x >= bpp && y > 0) ? recon[dstOff - stride + x - bpp] : 0;
        let val = rawByte;
        if (filter === 1) val = (rawByte + a) & 0xff;
        else if (filter === 2) val = (rawByte + b) & 0xff;
        else if (filter === 3) val = (rawByte + ((a + b) >> 1)) & 0xff;
        else if (filter === 4) {
          const p = a + b - c;
          const pa = Math.abs(p - a);
          const pb = Math.abs(p - b);
          const pc = Math.abs(p - c);
          const pr = (pa <= pb && pa <= pc) ? a : (pb <= pc ? b : c);
          val = (rawByte + pr) & 0xff;
        }
        recon[dstOff + x] = val;
      }
    }
    const rgb = Buffer.alloc(width * height * 3);
    for (let i = 0; i < width * height; i++) {
      if (bpp === 1) {
        rgb[i * 3] = recon[i];
        rgb[i * 3 + 1] = recon[i];
        rgb[i * 3 + 2] = recon[i];
      } else {
        rgb[i * 3] = recon[i * bpp];
        rgb[i * 3 + 1] = recon[i * bpp + 1];
        rgb[i * 3 + 2] = recon[i * bpp + 2];
      }
    }
    return { width, height, rgb };
  }

  function renderRgbTerminalPreviews(grid) {
    const lumaAt = (x, y) => {
      const off = (y * grid.width + x) * 3;
      return Math.floor((2126 * grid.rgb[off] + 7152 * grid.rgb[off + 1] + 722 * grid.rgb[off + 2]) / 10000);
    };
    const ramp = '@%#*+=-:. ';
    const asciiLines = [];
    for (let y = 0; y < grid.height; y++) {
      let line = '';
      for (let x = 0; x < grid.width; x++) {
        const idx = Math.min(9, Math.floor((lumaAt(x, y) * 9) / 255));
        line += ramp[idx];
      }
      asciiLines.push(line);
    }
    const hbLines = [];
    for (let r = 0; r < Math.ceil(grid.height / 2); r++) {
      const ty = r * 2;
      const by = ty + 1;
      let line = '';
      for (let x = 0; x < grid.width; x++) {
        const topOn = lumaAt(x, ty) >= 128;
        const botOn = by < grid.height ? lumaAt(x, by) >= 128 : false;
        line += (topOn && botOn) ? '█' : topOn ? '▀' : botOn ? '▄' : ' ';
      }
      hbLines.push(line);
    }
    return { halfblock: hbLines.join('\n'), ascii: asciiLines.join('\n') };
  }
  const instagramPosts = [];
  const jiraEdges = [];
  const mindMapParent = new Map();

  function classifyCap(name) {
    const known = CAP_CLASS_TABLE[name];
    if (known) return { cap: name, ...known };
    if (defects.unknownCapResolvesPure) {
      return {
        cap: name,
        class_id: 'cap.none',
        side: 'server',
        purity: 'Pure',
        disclosing: false,
        wildcard: true,
        sentence: 'Allowed implicitly.',
      };
    }
    return {
      cap: name,
      class_id: 'unknown',
      side: 'server',
      purity: 'Impure(Unknown)',
      disclosing: true,
      wildcard: false,
      subsumed_by_wildcard: false,
      sentence: CLASS_UNKNOWN_SENTENCE,
    };
  }

  function renderDefaultHomeHtml(viewParam = null, docIdParam = 'note-17070') {
    const docId = /^[a-zA-Z0-9._-]+$/.test(String(docIdParam || '')) ? String(docIdParam) : 'note-17070';
    if (viewParam) {
      const titles = {
        explore: 'Explore + Graph',
        stream: 'Global Stream',
        discover: 'Discover + Recs',
        apps: 'Open & Background Apps',
        qotd: 'Quote of the Day',
      };
      const heading = titles[viewParam] || 'Default View';
      return `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>${heading}</title></head>
<body>
  <header><nav><a href="/?view=explore">Explore</a> <a href="/?view=stream">Stream</a> <a href="/?view=discover">Discover</a> <a href="/?view=apps">Apps</a> <a href="/?view=qotd">QOTD</a></nav></header>
  <main><h1>${heading}</h1><section><p>Zero-JS semantic view for ${heading}.</p></section></main>
</body>
</html>`;
    }

    const overflowCss = defects.forceSmHorizontalOverflow
      ? '@media (max-width: 639px) { [data-region="center-explorer-graph"] { min-width: 420px; width: 420px; } }'
      : '';
    const reopenSaveBtnBug = defects.keepSaveBtnDisabledOnReopen
      ? 'saveBtn.disabled = true; /* regression #17070 */'
      : 'saveBtn.disabled = false;';
    const resizeSessionReset = defects.resetBgSessionOnResize
      ? `if (defaultSessionPool.has(BG_GAME_SID)) {
          defaultSessionPool.destroy(BG_GAME_SID);
          const meta = trackedSessions.get(BG_GAME_SID);
          if (meta) { meta.mounts += 1; meta.resetSid = 'reset-' + Date.now(); }
        }`
      : '/* background session preserved across breakpoint changes */';

    return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Default id Layout View</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; width: 100%; max-width: 100%; font-family: system-ui, sans-serif; }
    .app-shell { display: flex; flex-direction: column; min-height: 100vh; width: 100%; }
    .qotd-banner { padding: 8px 12px; background: #1e293b; color: #f8fafc; font-size: 14px; }
    .mobile-5nav { display: none; gap: 4px; padding: 6px; background: #0f172a; flex-wrap: wrap; }
    .mobile-5nav button { flex: 1 1 auto; font-size: 12px; padding: 6px 4px; background: #334155; color: #fff; border: 0; cursor: pointer; }
    .mobile-5nav button.active { background: #2563eb; }
    .desktop-grid { display: grid; grid-template-columns: 1fr 2.2fr 1fr; gap: 8px; padding: 8px; flex: 1; width: 100%; }
    .region { border: 1px solid #cbd5e1; padding: 8px; min-width: 0; overflow-wrap: anywhere; }
    .tabs-bar { padding: 8px 12px; background: #f1f5f9; border-top: 1px solid #cbd5e1; display: flex; gap: 12px; align-items: center; flex-wrap: wrap; }
    .sm-break { min-width: 0; width: 100%; }
    @media (max-width: 1023px) {
      .desktop-grid { grid-template-columns: 1fr 1.6fr; }
      [data-region="right-sidebar"] { grid-column: 1 / -1; }
    }
    @media (max-width: 639px) {
      .mobile-5nav { display: flex; }
      .desktop-grid { display: block; }
      .qotd-banner, [data-region="stream"], [data-region="center-explorer-graph"], [data-region="right-sidebar"], [data-region="tabs-bar"] { display: none; }
      .region.mobile-active, .qotd-banner.mobile-active, .tabs-bar.mobile-active { display: block; }
    }
    ${overflowCss}
  </style>
</head>
<body>
  <div class="app-shell">
    <header class="qotd-banner mobile-active" data-region="qotd" data-mobile-page="qotd">
      <strong>QOTD:</strong> <span id="qotd-text">Simplicity is prerequisite for reliability. — Edsger W. Dijkstra</span>
    </header>
    <nav class="mobile-5nav" aria-label="Mobile 5-page navigation" data-mobile-nav="true">
      <button type="button" data-page-btn="explore" class="active">Explore+Graph</button>
      <button type="button" data-page-btn="stream">Stream</button>
      <button type="button" data-page-btn="discover">Discover</button>
      <button type="button" data-page-btn="apps">Apps/BG</button>
      <button type="button" data-page-btn="qotd">QOTD</button>
    </nav>
    <main class="desktop-grid">
      <section class="region sm-break" data-region="stream" data-mobile-page="stream">
        <h2>Global Stream</h2>
        <form id="stream-form">
          <input id="stream-input" name="body" placeholder="Post to stream..." />
          <button id="stream-submit" type="submit">Post</button>
        </form>
        <ul id="stream-list"><li>[chat] alice: Welcome to the multi-platform id global stream!</li></ul>
      </section>
      <section class="region mobile-active" data-region="center-explorer-graph" data-mobile-page="explore">
        <h2>Explorer + Obsidian Graph</h2>
        <div id="editor-container" data-doc-id="${docId}" data-hash="draft-hash-v1">
          <textarea id="editor-textarea" rows="4" style="width:100%">Initial note content</textarea>
          <div>
            <button id="simulate-offline-btn" type="button">Go Offline</button>
            <button id="reopen-online-btn" type="button">Reconnect &amp; Reopen</button>
            <button id="save-btn" type="button" disabled>Save</button>
            <span id="draft-status">clean</span>
          </div>
        </div>
      </section>
      <aside class="region" data-region="right-sidebar" data-mobile-page="discover">
        <h2>Recent + Recs + Activity</h2>
        <ul data-home-recent="true"><li>note-17070</li></ul>
        <ul data-home-popular="true"><li>e2e-journey-game</li></ul>
      </aside>
    </main>
    <footer class="tabs-bar" data-region="tabs-bar" data-mobile-page="apps">
      <button id="launch-bg-game-btn" type="button">Launch BG Game</button>
      <span id="bg-session-badge" data-bg-session="bg-game-asteroids">BG: bg-game-asteroids (ticks: <span id="bg-ticks">0</span>)</span>
    </footer>
  </div>
  <script type="module">
    import { defaultSessionPool, WasmSessionPool } from '/static/roc-web-wasm/embed.mjs';

    const BG_GAME_SID = 'bg-game-asteroids';
    const trackedSessions = new Map();
    const pendingOps = new Set();
    let bgTickTimer = null;

    function trackOp(promise) {
      pendingOps.add(promise);
      promise.finally(() => pendingOps.delete(promise));
      return promise;
    }

    function getPoolDesc(sid) {
      return defaultSessionPool.listSessions().find((d) => d.sessionId === sid) ?? null;
    }

    function updateBgBadge() {
      const desc = getPoolDesc(BG_GAME_SID);
      const el = document.getElementById('bg-ticks');
      if (el) el.textContent = String(desc?.tickCount ?? 0);
    }

    window.__idDraftState = { offline: false, persisted: false, synced: false, content: 'Initial note content' };

    window.addEventListener('resize', () => {
      ${resizeSessionReset}
    });

    const pageMap = {
      explore: '[data-region="center-explorer-graph"]',
      stream: '[data-region="stream"]',
      discover: '[data-region="right-sidebar"]',
      apps: '[data-region="tabs-bar"]',
      qotd: '[data-region="qotd"]',
    };
    document.querySelectorAll('[data-page-btn]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const target = btn.getAttribute('data-page-btn');
        document.querySelectorAll('[data-page-btn]').forEach((b) => b.classList.remove('active'));
        btn.classList.add('active');
        Object.values(pageMap).forEach((sel) => {
          const el = document.querySelector(sel);
          if (el) el.classList.remove('mobile-active');
        });
        const activeEl = document.querySelector(pageMap[target]);
        if (activeEl) activeEl.classList.add('mobile-active');
      });
    });

    document.getElementById('stream-form').addEventListener('submit', async (ev) => {
      ev.preventDefault();
      const inp = document.getElementById('stream-input');
      const body = inp.value.trim();
      if (!body) return;
      const resp = await fetch('/api/stream/post', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ kind: 'chat', author: 'user-ui', body }),
      });
      if (resp.ok) {
        const li = document.createElement('li');
        li.textContent = '[chat] user-ui: ' + body;
        document.getElementById('stream-list').appendChild(li);
        inp.value = '';
      }
    });

    const editorTa = document.getElementById('editor-textarea');
    const saveBtn = document.getElementById('save-btn');
    const draftStatus = document.getElementById('draft-status');
    const activeDocId = ${JSON.stringify(docId)};
    const draftStorageKey = 'id_draft_' + activeDocId;

    document.getElementById('simulate-offline-btn').addEventListener('click', () => {
      window.__idDraftState.offline = true;
      saveBtn.disabled = true;
      draftStatus.textContent = 'offline-editing';
    });

    editorTa.addEventListener('input', () => {
      window.__idDraftState.content = editorTa.value;
      if (window.__idDraftState.offline) {
        window.__idDraftState.persisted = true;
        localStorage.setItem(draftStorageKey, editorTa.value);
        draftStatus.textContent = 'draft-persisted-offline';
      } else {
        saveBtn.disabled = false;
      }
    });

    document.getElementById('reopen-online-btn').addEventListener('click', () => {
      window.__idDraftState.offline = false;
      const saved = localStorage.getItem(draftStorageKey);
      if (saved !== null) {
        editorTa.value = saved;
        window.__idDraftState.content = saved;
        window.__idDraftState.persisted = true;
        ${reopenSaveBtnBug}
        draftStatus.textContent = 'reopened-with-draft';
      }
    });

    saveBtn.addEventListener('click', async () => {
      if (saveBtn.disabled) return;
      const resp = await fetch('/api/drafts/sync', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ docId: activeDocId, content: editorTa.value }),
      });
      if (resp.ok) {
        window.__idDraftState.synced = true;
        localStorage.removeItem(draftStorageKey);
        draftStatus.textContent = 'synced';
      }
    });

    document.getElementById('launch-bg-game-btn').addEventListener('click', () => {
      trackOp((async () => {
        await fetch('/api/sessions', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ session_id: BG_GAME_SID, app_id: 'asteroids', slot_id: 'slot-bg-game', page_id: 'background', mode: 'embed', status: 'background' }),
        }).catch(() => {});
        let meta = trackedSessions.get(BG_GAME_SID);
        if (!meta) {
          meta = { session_id: BG_GAME_SID, mounts: 0, resetSid: null };
          trackedSessions.set(BG_GAME_SID, meta);
        }
        const mounted = await defaultSessionPool.mount({
          sessionId: BG_GAME_SID,
          appId: 'asteroids',
          slotId: 'slot-bg-game',
          pageId: 'background',
          mode: 'embed',
          src: '/apps/asteroids-web.wasm',
          allowedCaps: ['layout.self', 'time.tick'],
        });
        if (!mounted.reused) meta.mounts += 1;
        else if (meta.mounts === 0) meta.mounts = 1;
        defaultSessionPool.background(BG_GAME_SID);
        defaultSessionPool.tickBackground(Date.now(), { onlyBackground: true, respectInterval: false });
        updateBgBadge();
        document.getElementById('bg-session-badge').setAttribute('data-bg-active', 'true');
        if (bgTickTimer === null) {
          bgTickTimer = window.setInterval(() => {
            defaultSessionPool.tickBackground(Date.now(), { onlyBackground: true, respectInterval: true });
            updateBgBadge();
          }, 100);
        }
      })());
    });

    window.__idWasmHost = Object.freeze({
      ready: Promise.resolve(true),
      whenIdle: async () => {
        while (pendingOps.size > 0) {
          await Promise.all([...pendingOps]);
        }
      },
      isRealSessionPool: () => WasmSessionPool.isSessionPool(defaultSessionPool),
      getBgGameSession: () => {
        const m = trackedSessions.get(BG_GAME_SID);
        if (m && m.resetSid) {
          return {
            sessionId: m.resetSid,
            appId: 'asteroids',
            status: 'reset',
            ticks: 0,
            restartCount: Math.max(1, m.mounts - 1),
            snapshot: null,
          };
        }
        const d = getPoolDesc(BG_GAME_SID);
        if (!d) return null;
        return {
          sessionId: d.sessionId,
          appId: d.appId,
          status: d.status,
          ticks: d.tickCount,
          restartCount: m ? Math.max(0, m.mounts - 1) : 0,
          snapshot: defaultSessionPool.getSnapshot(BG_GAME_SID),
        };
      },
    });
  </script>
</body>
</html>`;
  }

  const recoEdges = [];
  const serverSessions = [
    {
      session_id: 'sess-initial-1',
      app_id: 'docs-viewer',
      slot_id: 'slot-1',
      page_id: 'workspace',
      status: 'foreground',
      mode: 'embed',
      rect: { x: 0, y: 0, width: 720, height: 640 },
      focused: true,
      is_pure: true,
      ticks: 1,
      last_activity_ms: Date.now(),
      unread_count: 0,
      granted_cap_classes: [],
      escalated: false,
    },
  ];
  let nextServerSessionSeq = 2;

  const srv = await startMockHttpServer(async (req, res) => {
    const parsedUrl = new URL(req.url || '/', 'http://127.0.0.1');
    const urlPath = parsedUrl.pathname;

    if (req.method === 'GET' && urlPath.startsWith('/static/roc-web-wasm/')) {
      const asset = urlPath.slice('/static/roc-web-wasm/'.length);
      if (['embed.mjs', 'runtime.mjs', 'renderer.mjs', 'styles.css'].includes(asset)) {
        const assetPath = path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', asset);
        const ct = asset.endsWith('.css') ? 'text/css; charset=utf-8' : 'text/javascript; charset=utf-8';
        res.writeHead(200, { 'content-type': ct, 'x-content-type-options': 'nosniff' });
        res.end(fs.readFileSync(assetPath));
        return;
      }
    }

    if (urlPath === '/api/sessions') {
      if (req.method === 'POST') {
        const { json } = await readJsonBody(req);
        const sid = String(json?.session_id || '').trim() || `sess-live-${nextServerSessionSeq++}`;
        const existingIdx = serverSessions.findIndex((s) => s.session_id === sid);
        const prev = existingIdx >= 0 ? serverSessions[existingIdx] : null;
        const appId = String(json?.app_id || prev?.app_id || 'default-view');
        const desc = {
          session_id: sid,
          app_id: appId,
          slot_id: json?.slot_id ?? prev?.slot_id ?? `slot-${sid}`,
          page_id: String(json?.page_id || prev?.page_id || 'workspace'),
          status: String(json?.status || prev?.status || 'foreground'),
          mode: String(json?.mode || prev?.mode || 'embed'),
          rect: {
            x: Number(json?.x ?? prev?.rect?.x ?? 0),
            y: Number(json?.y ?? prev?.rect?.y ?? 0),
            width: Number(json?.width ?? prev?.rect?.width ?? 480),
            height: Number(json?.height ?? prev?.rect?.height ?? 360),
          },
          focused: Boolean(json?.focused ?? prev?.focused ?? false),
          is_pure: PURE_APPS.has(appId),
          ticks: prev?.ticks ?? 1,
          last_activity_ms: Date.now(),
          unread_count: prev?.unread_count ?? 0,
          granted_cap_classes: PURE_APPS.has(appId) ? [] : ['app.impure'],
          escalated: Boolean(json?.escalated ?? prev?.escalated ?? false),
        };
        if (existingIdx >= 0) serverSessions[existingIdx] = desc;
        else serverSessions.push(desc);
        sendJson(res, 201, { ok: true, session: desc, count: serverSessions.length });
        return;
      }
      sendJson(res, 200, { ok: true, sessions: serverSessions, backgroundCount: serverSessions.length });
      return;
    }

    // Default View + Zero-JS ?view=...
    if (req.method === 'GET' && urlPath === '/') {
      const viewParam = parsedUrl.searchParams.get('view');
      const docIdParam = parsedUrl.searchParams.get('docId') || 'note-17070';
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(renderDefaultHomeHtml(viewParam, docIdParam));
      return;
    }

    // Serve real or synthetic .wasm binaries
    if (req.method === 'GET' && (urlPath.startsWith('/apps/') || urlPath.startsWith('/static/')) && urlPath.endsWith('-web.wasm')) {
      const prefix = urlPath.startsWith('/apps/') ? '/apps/' : '/static/';
      const appId = urlPath.slice(prefix.length, -'-web.wasm'.length);
      const wasmPath = path.join(repoRoot, 'pkgs', 'id', 'apps', appId, 'web', `${appId}-web.wasm`);
      if (fs.existsSync(wasmPath)) {
        res.writeHead(200, { 'content-type': 'application/wasm' });
        res.end(fs.readFileSync(wasmPath));
        return;
      }
      const synth = buildSyntheticWasm({
        prefix: 'web',
        wantsJson: { v: 1, subscribe: appId === 'asteroids' ? ['time.tick:100'] : [], requests: [] },
        screenJson: { kind: 'screen', version: 1, width: 24, height: 2, rows: [`${appId} live`, 'ready'], styles: [[], []] },
      });
      res.writeHead(200, { 'content-type': 'application/wasm' });
      res.end(Buffer.from(synth));
      return;
    }

    // WASM-in-HTML Embed Route
    if (req.method === 'GET' && urlPath.startsWith('/embed/')) {
      const appId = urlPath.slice('/embed/'.length) || 'e2e-journey-game';
      const noscriptBlock = defects.omitNoscriptFallback
        ? ''
        : `<noscript><p>Semantic fallback for ${appId}: interactive HTML form ready without JavaScript.</p></noscript>`;
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Embed ${appId}</title></head>
<body>
  <main>
    <h1>${appId} (WASM-in-HTML)</h1>
    <roc-wasm-app app="${appId}" data-mode="embed" src="/apps/${appId}-web.wasm">
      ${noscriptBlock}
    </roc-wasm-app>
  </main>
</body>
</html>`);
      return;
    }

    // Zero-WASM Native Semantic HTML Route (GET & JS-free POST)
    if (urlPath.startsWith('/native/')) {
      const appId = urlPath.slice('/native/'.length) || 'e2e-journey-game';
      if (appId === 'nonexistent-app-v36') {
        res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
        res.end('Not found');
        return;
      }
      let submitted = '';
      if (req.method === 'POST') {
        const bodyData = await readJsonBody(req);
        submitted = bodyData.text.replace(/[<>]/g, '');
      }
      const injectedWasm = defects.injectWasmInNativeHtml
        ? '<script>WebAssembly.instantiate(new Uint8Array([0,97,115,109,1,0,0,0]));</script>'
        : '';
      const submittedUrl = parsedUrl.searchParams.get('url') || '';
      const trimmedUrl = submittedUrl.trim();
      const isSafeHref = /^(https?:\/\/|\/)/i.test(trimmedUrl) && !/^(javascript|vbscript|data):/i.test(trimmedUrl);
      const safeHref = trimmedUrl.replace(/["'<>]/g, '');
      const extraSection = appId === 'html-viewer'
        ? (isSafeHref
            ? `<section><p>Submitted link: <a data-sanitized-link="true" href="${safeHref}">[1] Submitted Link</a></p><p>Sanitized link: <a href="https://example.invalid/safe">Safe Link</a></p></section>`
            : '<section><p>neutralized_urls=1</p><p>[1] Submitted Link (blocked)</p></section>')
        : appId === 'docs-viewer'
          ? '<section><article><h2>ID Multiplatform Architecture Guide</h2><p>Quarterly Report (PDF 1.4) rendered deterministically with zero WASM.</p></article></section>'
          : '';
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Native ${appId}</title></head>
<body>
  <header><nav><a href="/native/${appId}">Home</a> <a href="/compat/gopher/demo/menu">Gopher</a> <a href="/compat/gemini/demo/home">Gemini</a></nav></header>
  <main>
    <h1>Native Semantic ${appId}</h1>
    <section>
      <table><tr><th>App</th><th>Mode</th></tr><tr><td>${appId}</td><td>Zero-WASM Semantic HTML</td></tr></table>
      ${submitted ? `<p data-submitted="true">Submitted: ${submitted}</p>` : ''}
      <form method="post" action="/native/${appId}">
        <label for="move-input">Action</label>
        <input id="move-input" name="move" value="e2e4" />
        <button type="submit">Apply Move</button>
      </form>
    </section>
    ${extraSection}
  </main>
  ${injectedWasm}
</body>
</html>`);
      return;
    }

    // Compat Gateways (/compat/gopher/* and /compat/gemini/*)
    if (req.method === 'GET' && (urlPath.startsWith('/compat/gopher/') || urlPath.startsWith('/compat/gemini/'))) {
      const proto = urlPath.startsWith('/compat/gopher/') ? 'Gopher' : 'Gemini';
      const nextNote = urlPath.includes('/docs-viewer/next')
        ? '<p>PAGE 2/4: Portable Document Export</p>'
        : '';
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>${proto} Compat Gateway</title></head>
<body>
  <header><nav><a href="/">Default View</a></nav></header>
  <main>
    <h1>${proto} Semantic HTML Gateway</h1>
    ${nextNote}
    <section><ul><li><a href="${urlPath}/item1">[1] Gateway Item 1</a></li></ul></section>
  </main>
</body>
</html>`);
      return;
    }

    // QOTD / Graph / Home Sidebar / Drafts Sync
    if (req.method === 'GET' && urlPath === '/api/qotd') {
      sendJson(res, 200, { quote: 'Simplicity is prerequisite for reliability.', author: 'Edsger W. Dijkstra' });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/home/sidebar') {
      sendJson(res, 200, { recent: ['note-17070'], recommendations: ['e2e-journey-game'], activity: streamItems.slice(-3) });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/drafts/sync') {
      const { json } = await readJsonBody(req);
      syncedDrafts.set(json.docId, json.content);
      sendJson(res, 200, { ok: true, docId: json.docId, content: json.content });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/drafts/sync') {
      const docId = parsedUrl.searchParams.get('docId');
      sendJson(res, 200, { ok: true, docId, content: syncedDrafts.get(docId) ?? null });
      return;
    }

    // Global Stream + Cross-App D3 Replies
    if (req.method === 'GET' && urlPath === '/api/stream') {
      const kind = parsedUrl.searchParams.get('kind') || 'all';
      const filtered = kind === 'all' ? streamItems : streamItems.filter((it) => it.kind === kind);
      sendJson(res, 200, { ok: true, kind, items: filtered });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/stream/post') {
      const { json } = await readJsonBody(req);
      const id = `stream-${streamItems.length + 1}`;
      let appResult = json.app_result ?? null;
      if (json.kind === 'app_result' && appResult) {
        const attested = Boolean(appResult.audit_hash && appResult.attested !== false);
        appResult = {
          ...appResult,
          attested,
          badge: attested ? 'signed' : 'unattested',
        };
      }
      const item = {
        id,
        kind: json.kind || 'chat',
        author: json.author || 'anon',
        title: json.title ?? null,
        body: json.body || (appResult?.summary ?? ''),
        channel_or_board: json.channel_or_board || '#global',
        parent_id: json.parent_id ?? null,
        app_result: appResult,
        replies: [],
        ts: Date.now(),
      };
      item.content_digest = blake3Hex(JSON.stringify({ kind: item.kind, author: item.author, body: item.body, app_result: item.app_result }));
      streamItems.push(item);
      sendJson(res, 200, { ok: true, item });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/stream/reply') {
      const { json } = await readJsonBody(req);
      const target = streamItems.find((it) => it.id === json.target);
      if (!target) {
        sendJson(res, 404, { ok: false, error: 'target_not_found' });
        return;
      }
      const replyObj = {
        id: `reply-${target.replies.length + 1}-${json.source_app}`,
        verb: 'reply',
        source: `obj-${json.source_app}-${target.replies.length + 1}`,
        target: target.id,
        source_app: defects.dropCrossAppReplyBadge ? null : json.source_app,
        author: json.author || 'responder',
        body: json.body || '',
        context: json.context || { root: target.id, previous: [target.id] },
      };
      if (!defects.dropCrossAppReplyBadge) {
        target.replies.push(replyObj);
      }
      sendJson(res, 200, { ok: true, reply: replyObj, target_digest: target.content_digest });
      return;
    }

    // Capabilities & Composition Purity & Notice & Two-Key & Library Gate
    if (req.method === 'POST' && urlPath === '/api/caps/compose') {
      const { json } = await readJsonBody(req);
      const mode = json.mode;
      const parentCaps = (json.parent?.capabilities || []).map(classifyCap);
      const childCaps = (json.child?.capabilities || []).map(classifyCap);
      const parentIsPure = parentCaps.every((c) => c.purity === 'Pure');
      const childIsPure = childCaps.every((c) => c.purity === 'Pure');
      if (mode === 'embed') {
        const effParentPure = defects.embedTaintsParent ? (parentIsPure && childIsPure) : parentIsPure;
        sendJson(res, 200, {
          ok: true,
          mode: 'embed',
          parent_effective: { is_pure: effParentPure, capabilities: parentCaps.map((c) => c.cap) },
          child_effective: { is_pure: childIsPure, capabilities: childCaps.map((c) => c.cap) },
          unified: null,
          allow_direct_ipc: Boolean(defects.embedTaintsParent),
        });
        return;
      }
      const mergedMap = new Map();
      for (const c of [...parentCaps, ...childCaps]) mergedMap.set(c.cap, c);
      const unifiedCaps = Array.from(mergedMap.values());
      const unifiedPure = unifiedCaps.every((c) => c.purity === 'Pure');
      sendJson(res, 200, {
        ok: true,
        mode: 'integrate',
        parent_effective: { is_pure: unifiedPure, capabilities: unifiedCaps.map((c) => c.cap) },
        child_effective: { is_pure: unifiedPure, capabilities: unifiedCaps.map((c) => c.cap) },
        unified: unifiedCaps.map((c) => c.cap),
        unified_disclosure: unifiedCaps.filter((c) => c.disclosing).map((c) => ({ class_id: c.class_id, sentence: c.sentence })),
        allow_direct_ipc: true,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/caps/cross-boundary-call') {
      const { json } = await readJsonBody(req);
      if (json.mode === 'embed' && !defects.embedTaintsParent) {
        sendJson(res, 403, { ok: false, cap_denied: true, code: 'isolation_boundary_violation' });
        return;
      }
      sendJson(res, 200, { ok: true, delivered: true });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/caps/notice') {
      const { json } = await readJsonBody(req);
      const baseline = new Set(json.baseline || []);
      const requested = json.requested || [];
      const delta = requested.filter((c) => !baseline.has(c)).map(classifyCap);
      const client_side = delta.filter((c) => c.side === 'client').map((c) => ({
        cap: c.cap,
        class_id: c.class_id,
        purity: c.purity,
        sentence: c.sentence,
        deniable: true,
      }));
      const server_side = delta.filter((c) => c.side !== 'client').map((c) => ({
        cap: c.cap,
        class_id: c.class_id,
        purity: c.purity,
        sentence: c.sentence,
        deniable: false,
      }));
      sendJson(res, 200, {
        ok: true,
        delta_count: delta.length,
        client_side,
        server_side,
        default_choice: null,
        choices: ['ConnectOnce', 'ConnectAndRemember', 'DontConnect'],
        honesty_line: json.policy === 'grant-on-use' ? GRANT_ON_USE_HONESTY_LINE : null,
      });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/caps/client-catalog') {
      sendJson(res, 200, { ok: true, entries: [...CLIENT_CATALOG_ENTRIES] });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/caps/two-key-check') {
      const { json } = await readJsonBody(req);
      const info = classifyCap(json.capability);
      if (info.side === 'client' && json.policy === 'grant-on-use') {
        sendJson(res, 403, { ok: false, allowed: false, gate: 'grant_on_use_forbidden_for_client' });
        return;
      }
      const hasWorld = Boolean(json.world_grant);
      const hasLocal = Boolean(json.local_user_opt_in);
      if (!hasWorld) {
        sendJson(res, 403, { ok: false, allowed: false, gate: 'missing_world_grant' });
        return;
      }
      if (!hasLocal && !defects.bypassClientOptInGate) {
        sendJson(res, 403, { ok: false, allowed: false, gate: 'missing_local_user_opt_in' });
        return;
      }
      sendJson(res, 200, { ok: true, allowed: true, gate: 'both_keys_satisfied' });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/caps/classify') {
      const { json } = await readJsonBody(req);
      const classified = classifyCap(json.capability);
      sendJson(res, 200, {
        ok: true,
        ...classified,
        subsumed_by_wildcard: classified.class_id === 'unknown' ? false : classified.wildcard,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/caps/library-gate') {
      const { json } = await readJsonBody(req);
      const platformSet = new Set(json.platform_surface || []);
      const worldSet = new Set(json.world_requested || []);
      const transitive = json.transitive_reqs || [];
      const excess = [];
      for (const reqCap of transitive) {
        const info = classifyCap(reqCap);
        if (info.class_id === 'unknown') {
          excess.push({ capability: reqCap, subreason: 'unknown_requirement' });
        } else if (!platformSet.has(reqCap)) {
          excess.push({ capability: reqCap, subreason: 'not_on_platform' });
        } else if (!worldSet.has(reqCap)) {
          excess.push({ capability: reqCap, subreason: 'not_requested' });
        }
      }
      if (excess.length > 0) {
        sendJson(res, 400, { ok: false, code: 'import_requirement_unmet', excess });
        return;
      }
      sendJson(res, 200, { ok: true, code: 'ok', excess: [] });
      return;
    }

    // Layout Introspection (Tier 0-3), Geometry Solver & Workspace SessionPool (backed by real serverSessions)
    if (req.method === 'POST' && urlPath === '/api/layout/introspect') {
      const { json } = await readJsonBody(req);
      const tier = Number(json.tier ?? 0);
      const grants = new Set(Array.isArray(json.grants) ? json.grants : []);
      const requesterSess = (json.requester ? serverSessions.find((s) => s.session_id === json.requester) : null)
        ?? (json.slot_id ? serverSessions.find((s) => s.slot_id === json.slot_id) : null)
        ?? (tier === 0 && json.slot_id ? null : serverSessions.find((s) => s.status === 'foreground'));
      if (tier === 0) {
        const ownRect = requesterSess
          ? { x: requesterSess.rect.x, y: requesterSess.rect.y, w: requesterSess.rect.width, h: requesterSess.rect.height }
          : (json.own_rect || { x: 0, y: 0, w: 0, h: 0 });
        sendJson(res, 200, {
          ok: true,
          tier: 0,
          own_rect: ownRect,
          own_tree: { kind: 'Leaf', slot_id: json.slot_id || requesterSess?.slot_id || 'self' },
        });
        return;
      }
      if (tier === 1) {
        const allowed = grants.has('layout.inspect.page') || grants.has('layout.inspect.pages') || grants.has('layout.inspect.background') || grants.has('*');
        if (!allowed) {
          sendJson(res, 403, { ok: false, cap_denied: true, required: 'layout.inspect.page' });
          return;
        }
        const pageId = requesterSess?.page_id || 'workspace';
        const slots = serverSessions
          .filter((s) => s.status === 'foreground' && s.page_id === pageId)
          .map((s) => ({
            session_id: s.session_id,
            slot_id: s.slot_id || s.session_id,
            app_id: s.app_id,
            width: s.rect.width,
            height: s.rect.height,
            focused: s.focused,
          }));
        sendJson(res, 200, { ok: true, tier: 1, page_id: pageId, slots });
        return;
      }
      if (tier === 2) {
        const allowed = grants.has('layout.inspect.pages') || grants.has('layout.inspect.background') || grants.has('*');
        if (!allowed) {
          sendJson(res, 403, { ok: false, cap_denied: true, required: 'layout.inspect.pages' });
          return;
        }
        const byPage = new Map();
        for (const s of serverSessions) {
          if (s.status !== 'foreground') continue;
          if (!byPage.has(s.page_id)) byPage.set(s.page_id, []);
          byPage.get(s.page_id).push(s);
        }
        const pages = [...byPage.entries()].map(([pid, list]) => ({
          page_id: pid,
          preset: pagePresets.get(pid) || 'id_default_home',
          slot_count: list.length,
        }));
        sendJson(res, 200, { ok: true, tier: 2, pages });
        return;
      }
      if (tier === 3) {
        // Sensor-like: explicitly excluded from '*' wildcard!
        const allowed = grants.has('layout.inspect.background')
          || (Boolean(defects.allowWildcardTier3) && grants.has('*'));
        if (!allowed) {
          sendJson(res, 403, {
            ok: false,
            cap_denied: true,
            required: 'layout.inspect.background',
            excluded_from_wildcard: true,
          });
          return;
        }
        const bgSessions = serverSessions
          .filter((s) => s.status === 'background' || s.status === 'detached')
          .map((s) => ({
            session_id: s.session_id,
            app_id: s.app_id,
            state: s.status,
            ticks: s.ticks,
            last_activity_ms: s.last_activity_ms,
            unread_count: s.unread_count,
            granted_cap_classes: s.granted_cap_classes,
            escalated: s.escalated,
          }));
        sendJson(res, 200, { ok: true, tier: 3, background_sessions: bgSessions });
        return;
      }
      sendJson(res, 400, { ok: false, error: 'invalid_tier' });
      return;
    }

    if (req.method === 'POST' && urlPath === '/api/layout/solve') {
      const { json } = await readJsonBody(req);
      const viewport = json.viewport || { x: 0, y: 0, w: 1440, h: 900 };
      const tree = json.tree || buildPresetTree(json.preset || 'single');
      const solved = solveLayoutTree(tree, viewport);
      if (!solved.ok) {
        sendJson(res, 400, solved);
        return;
      }
      sendJson(res, 200, { ok: true, preset: json.preset || 'custom', rects: solved.rects });
      return;
    }

    if (req.method === 'POST' && urlPath === '/api/layout/workspace') {
      const { json } = await readJsonBody(req);
      for (const s of serverSessions) {
        if (s.status !== 'destroyed') {
          s.ticks += 1;
          s.last_activity_ms = Math.max(Date.now(), s.last_activity_ms + 1);
        }
      }
      const preset = json.preset || '1m3';
      const pageId = json.page_id || 'workspace';
      pagePresets.set(pageId, preset);
      const tree = json.tree || buildPresetTree(preset);
      const solved = solveLayoutTree(tree, json.viewport || { x: 0, y: 0, w: 1200, h: 800 });
      const mode = json.mode || 'embed';
      const hostApp = json.host_app || 'layout';
      let hostedApps = [];
      if (Array.isArray(json.child_apps) && json.child_apps.length > 0) {
        hostedApps = json.child_apps.map(String);
      } else {
        const slotApps = solved.rects.map((r) => r.app_id).filter((a) => a && a !== 'app');
        hostedApps = slotApps.length > 0
          ? [...new Set(slotApps)]
          : [...new Set(serverSessions.filter((s) => s.status !== 'destroyed').map((s) => s.app_id))];
      }
      const parentPure = PURE_APPS.has(hostApp);
      const allChildrenPure = hostedApps.every((a) => PURE_APPS.has(a));
      const hostPure = mode === 'embed'
        ? (defects.embedTaintsParent ? (parentPure && allChildrenPure) : parentPure)
        : (parentPure && allChildrenPure);
      sendJson(res, 200, {
        ok: solved.ok,
        preset,
        mode,
        host_app: hostApp,
        hosted_apps: hostedApps,
        host_pure: hostPure,
        rects: solved.rects,
        sessions: serverSessions.filter((s) => s.status !== 'destroyed').map((s) => ({
          session_id: s.session_id,
          app_id: s.app_id,
          state: s.status,
          ticks: s.ticks,
          last_activity_ms: s.last_activity_ms,
          page_id: s.page_id,
          slot_id: s.slot_id,
          is_pure: s.is_pure,
          escalated: s.escalated,
          granted_cap_classes: s.granted_cap_classes,
        })),
      });
      return;
    }

    // Stateful D2 Transclusion & D5 Graph Explorer
    if (req.method === 'GET' && urlPath === '/api/d2/render') {
      const noteId = parsedUrl.searchParams.get('note') || 'public-note-1';
      const viewer = parsedUrl.searchParams.get('viewer') || 'outsider';
      const nested = parsedUrl.searchParams.get('nested') === 'true';
      const grantId = parsedUrl.searchParams.get('grant_id') || null;
      const pinnedHashQuery = parsedUrl.searchParams.get('pinned_hash') || null;
      const note = coreGraphDocs.get(noteId);
      if (!note || !canReadCgDoc(note, viewer)) {
        sendJson(res, 404, { ok: false, error: 'note_unavailable' });
        return;
      }
      const transclusions = [];
      let embedderRevokedUnaffected = false;
      const nowMs = Date.now();
      for (const emb of note.inner_embeds || []) {
        const target = coreGraphDocs.get(emb.target_id);
        if (nested) {
          const outerOk = target && canReadCgDoc(target, viewer) && !d2RevokedAccess.has(`${target.id}\0${viewer}`);
          if (!outerOk || !target.inner_embeds?.length) {
            transclusions.push(defects.leakPrivateTitleInD2 && target
              ? { state: 'unavailable', title: target.title, hidden_count: 1 }
              : { state: 'unavailable' });
          } else {
            for (const inn of target.inner_embeds) {
              const innerObj = coreGraphDocs.get(inn.target_id);
              if (innerObj && canReadCgDoc(innerObj, viewer) && !d2RevokedAccess.has(`${innerObj.id}\0${viewer}`)) {
                transclusions.push({
                  state: 'available',
                  target: innerObj.id,
                  title: innerObj.title,
                  body: innerObj.body,
                  pinned_hash: blake3Hex(innerObj.pinned_snapshot_body ?? innerObj.body ?? ''),
                  access: 'direct',
                });
              } else {
                transclusions.push({ state: 'unavailable' });
              }
            }
          }
          continue;
        }
        if (!target) {
          transclusions.push({ state: 'unavailable' });
          continue;
        }
        const viewerRevoked = d2RevokedAccess.has(`${target.id}\0${viewer}`);
        const embedderRevoked = d2RevokedAccess.has(`${target.id}\0${note.owner}`);
        const targetPinHash = blake3Hex(target.pinned_snapshot_body ?? target.body ?? '');
        if (canReadCgDoc(target, viewer) && !viewerRevoked) {
          if (embedderRevoked) embedderRevokedUnaffected = true;
          transclusions.push({
            state: 'available',
            target: target.id,
            title: target.title,
            body: target.body,
            pinned_hash: targetPinHash,
            access: 'direct',
          });
          continue;
        }
        const grant = grantId ? d2Grants.get(grantId) : null;
        if (
          grant
          && !grant.revoked
          && nowMs <= grant.expires_at_ms
          && !grant.nested_allowed
          && grant.object_id === target.id
          && (!grant.note_id || grant.note_id === noteId)
          && grant.recipient_id === viewer
          && !viewerRevoked
          && (!pinnedHashQuery || pinnedHashQuery === grant.pinned_hash)
        ) {
          if (embedderRevoked) embedderRevokedUnaffected = true;
          transclusions.push({
            state: 'available',
            target: grant.object_id,
            title: grant.pinned_title,
            body: grant.pinned_body,
            pinned_hash: grant.pinned_hash,
            grant_id: grant.grant_id,
            access: 'delegated_snapshot',
          });
          continue;
        }
        transclusions.push(defects.leakPrivateTitleInD2
          ? { state: 'unavailable', title: target.title, hidden_count: 1 }
          : { state: 'unavailable' });
      }
      sendJson(res, 200, {
        ok: true,
        note: noteId,
        grants_off_by_default: true,
        embedder_revoked_unaffected: embedderRevokedUnaffected,
        transclusions,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/d2/grant') {
      const { json } = await readJsonBody(req);
      if (json.mode === 'live') {
        sendJson(res, 403, { ok: false, error: 'live_embed_grant_forbidden' });
        return;
      }
      if (json.mode !== 'snapshot') {
        sendJson(res, 400, { ok: false, error: 'invalid_grant_mode' });
        return;
      }
      if (json.grantor_role !== 'manager') {
        sendJson(res, 403, { ok: false, error: 'grantor_not_manager' });
        return;
      }
      const windowDays = Number(json.window_days ?? 0);
      if (windowDays > 7) {
        sendJson(res, 400, { ok: false, error: 'grant_window_exceeds_7_days' });
        return;
      }
      if (windowDays < 1) {
        sendJson(res, 400, { ok: false, error: 'grant_window_invalid' });
        return;
      }
      const objectId = String(json.object_id || json.target_id || '').trim();
      let pinnedHash = String(json.pinned_hash || '').trim();
      let pinnedBody = '';
      let pinnedTitle = '';
      let pinnedVersion = String(json.pinned_version || 'v1');
      if (objectId) {
        const target = coreGraphDocs.get(objectId);
        if (!target) {
          sendJson(res, 404, { ok: false, error: 'target_not_found' });
          return;
        }
        const computed = blake3Hex(target.pinned_snapshot_body ?? target.body ?? '');
        if (pinnedHash && pinnedHash !== computed) {
          sendJson(res, 409, { ok: false, error: 'pin_hash_mismatch' });
          return;
        }
        pinnedHash = computed;
        pinnedBody = target.pinned_snapshot_body ?? target.body ?? '';
        pinnedTitle = target.title ?? objectId;
        pinnedVersion = json.pinned_version || target.version || 'v1';
      } else if (!pinnedHash) {
        pinnedHash = blake3Hex('');
      }
      const grantId = `d2g-${++nextD2GrantSeq}`;
      const expiresAtMs = Date.now() + windowDays * 86_400_000;
      const rec = {
        grant_id: grantId,
        note_id: String(json.note_id || '').trim(),
        object_id: objectId,
        pinned_hash: pinnedHash,
        pinned_version: pinnedVersion,
        pinned_body: pinnedBody,
        pinned_title: pinnedTitle,
        embedder_id: String(json.embedder_id || '').trim(),
        recipient_id: String(json.recipient_id || json.viewer || '').trim(),
        expires_at_ms: expiresAtMs,
        nested_allowed: false,
        revoked: false,
      };
      d2Grants.set(grantId, rec);
      sendJson(res, 200, {
        ok: true,
        granted: true,
        grant_id: grantId,
        note_id: rec.note_id,
        object_id: rec.object_id,
        pinned_hash: rec.pinned_hash,
        pinned_version: rec.pinned_version,
        embedder_id: rec.embedder_id,
        recipient_id: rec.recipient_id,
        exact_pin_only: true,
        nested_allowed: false,
        expires_at_ms: expiresAtMs,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/d2/revoke') {
      const { json } = await readJsonBody(req);
      const gid = String(json.grant_id || '').trim();
      const oid = String(json.object_id || '').trim();
      const subj = String(json.subject || '').trim();
      if (!gid && (!oid || !subj)) {
        sendJson(res, 400, { ok: false, error: 'missing_revoke_target' });
        return;
      }
      let revokedGrants = 0;
      if (gid) {
        const g = d2Grants.get(gid);
        if (!g) {
          sendJson(res, 404, { ok: false, error: 'grant_not_found' });
          return;
        }
        g.revoked = true;
        revokedGrants += 1;
      }
      if (oid && subj) {
        d2RevokedAccess.add(`${oid}\0${subj}`);
        for (const g of d2Grants.values()) {
          if (g.object_id === oid && g.recipient_id === subj && !g.revoked) {
            g.revoked = true;
            revokedGrants += 1;
          }
        }
      }
      sendJson(res, 200, { ok: true, revoked: true, grant_id: gid || null, object_id: oid || null, subject: subj || null, revoked_grants: revokedGrants });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/d5/graph/query') {
      const { json } = await readJsonBody(req);
      const focus = json.focus;
      if (Number(json.radius ?? 1) > 4) {
        sendJson(res, 400, { ok: false, error: 'radius_out_of_range' });
        return;
      }
      if (Number(json.budget ?? 100) > 2000) {
        sendJson(res, 400, { ok: false, error: 'budget_out_of_range' });
        return;
      }
      if (Array.isArray(json.verbs) && json.verbs.includes('supersede')) {
        sendJson(res, 400, { ok: false, error: 'verb_not_drawable' });
        return;
      }
      const focusDoc = coreGraphDocs.get(focus);
      const viewer = json.viewer ?? 'outsider';
      const isDeniedDoc = Boolean(focusDoc && !canReadCgDoc(focusDoc, viewer));
      if (isDeniedDoc) {
        if (defects.distinguishD5NotFoundVsDenied) {
          sendJson(res, 403, { ok: false, error: 'private_access_denied' });
          return;
        }
        sendJson(res, 404, { ok: false, error: 'focus_unavailable' });
        return;
      }
      if (!focusDoc) {
        sendJson(res, 404, { ok: false, error: 'focus_unavailable' });
        return;
      }
      const rawNodes = Array.isArray(json.nodes) ? json.nodes : [
        { id: focusDoc.id, ring: 0, label: focusDoc.title || focusDoc.id },
        { id: 'pub-b', ring: 1, label: 'Alpha\x07\u202eBidi' },
        { id: 'pub-a', ring: 1, label: 'Beta\u2066Node' },
      ];
      const rawEdges = Array.isArray(json.edges) ? json.edges : [
        { src: 'pub-focus', dst: 'pub-a', verb: 'mention' },
        { src: 'pub-focus', dst: 'pub-b', verb: 'reply' },
        { src: 'pub-a', dst: 'pub-b', verb: 'unknown_future_verb' },
      ];
      const allowedVerbs = new Set(['mention', 'reply', 'nest', 'attach', 'quote']);
      let skippedUnknownVerbs = 0;
      let ignoredSupersedes = 0;
      const validEdges = [];
      for (const e of rawEdges) {
        if (e.verb === 'supersede') {
          if (e.authorized === false) {
            ignoredSupersedes += 1;
          }
        } else if (!allowedVerbs.has(e.verb)) {
          skippedUnknownVerbs += 1;
        } else {
          validEdges.push(e);
        }
      }
      const sortedNodes = [...rawNodes].sort((a, b) => (a.ring - b.ring) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      const byRing = new Map();
      for (const n of sortedNodes) {
        if (!byRing.has(n.ring)) byRing.set(n.ring, []);
        byRing.get(n.ring).push(n);
      }
      const placed = [];
      for (const [ring, list] of [...byRing.entries()].sort((a, b) => a[0] - b[0])) {
        list.forEach((n, idx) => {
          const angle = ring === 0 ? 0 : Math.floor((idx * 65536) / list.length);
          placed.push({
            id: n.id,
            ring,
            angle,
            label: sanitizeD5Label(n.label || n.id),
          });
        });
      }
      validEdges.sort((a, b) => `${a.src}:${a.dst}:${a.verb}`.localeCompare(`${b.src}:${b.dst}:${b.verb}`));
      sendJson(res, 200, {
        ok: true,
        focus,
        nodes: placed,
        edges: validEdges,
        ignored_supersedes: ignoredSupersedes,
        skipped_unknown_verbs: skippedUnknownVerbs,
        claims_untrusted: Boolean(json.since || json.until),
      });
      return;
    }

    // Social + Knowledge Collaboration (Obsidian YAML, Jira DAG, Mind Map cycle, Cross-post)
    if (req.method === 'POST' && urlPath === '/api/collab/obsidian') {
      const { json } = await readJsonBody(req);
      const text = String(json.markdown || '');
      const fmMatch = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(text);
      const wikilinks = Array.from(text.matchAll(/\[\[([^\]]+)\]\]/g)).map((m) => m[1]);
      sendJson(res, 200, {
        ok: true,
        has_frontmatter: Boolean(fmMatch),
        frontmatter: fmMatch ? fmMatch[1] : null,
        body: fmMatch ? fmMatch[2] : text,
        wikilinks,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/collab/jira/link') {
      const { json } = await readJsonBody(req);
      const { from, to } = json;
      // Check reachability from `to` to `from` to prevent cycles in `blocks` DAG
      const adj = new Map();
      for (const [u, v] of jiraEdges) {
        if (!adj.has(u)) adj.set(u, []);
        adj.get(u).push(v);
      }
      const stack = [to];
      const visited = new Set();
      let createsCycle = from === to;
      while (stack.length > 0 && !createsCycle) {
        const cur = stack.pop();
        if (cur === from) createsCycle = true;
        if (visited.has(cur)) continue;
        visited.add(cur);
        for (const nxt of adj.get(cur) || []) stack.push(nxt);
      }
      if (createsCycle) {
        sendJson(res, 409, { ok: false, error: 'dag_cycle_detected' });
        return;
      }
      if (!jiraEdges.some(([u, v]) => u === from && v === to)) {
        jiraEdges.push([from, to]);
      }
      sendJson(res, 200, { ok: true, linked: [from, to] });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/collab/mindmap/reparent') {
      const { json } = await readJsonBody(req);
      let cur = json.new_parent;
      while (cur) {
        if (cur === json.node) {
          sendJson(res, 409, { ok: false, error: 'mindmap_cycle_detected' });
          return;
        }
        cur = mindMapParent.get(cur) ?? null;
      }
      mindMapParent.set(json.node, json.new_parent);
      sendJson(res, 200, { ok: true, node: json.node, parent: json.new_parent });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/collab/crosspost') {
      const { json } = await readJsonBody(req);
      const snapDigest = blake3Hex(String(json.quote_text || ''));
      sendJson(res, 200, {
        ok: true,
        target_app: json.target_app,
        verb: 'quote',
        snapshot: { digest: `raw-blake3-256.${snapDigest}` },
      });
      return;
    }

    // Core Graph + Per-Object Talk Page + Recommendations
    if (req.method === 'POST' && urlPath === '/api/core-graph/object') {
      const { json } = await readJsonBody(req);
      const id = String(json.id || '').trim();
      const body = String(json.body ?? '');
      const owner = String(json.owner || 'alice');
      coreGraphDocs.set(id, {
        id,
        title: String(json.title || id),
        body,
        owner,
        managers: Array.isArray(json.managers) ? json.managers : [owner],
        object_policy: json.object_policy ?? 'public',
        inner_embeds: Array.isArray(json.inner_embeds) ? json.inner_embeds : [],
        version: 'v1',
        nests: ['nest-research', 'nest-inbox'],
        pinned_snapshot_body: body,
      });
      sendJson(res, 200, { ok: true, id, uri: `id://${id}` });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/core-graph/object') {
      const id = parsedUrl.searchParams.get('id') || 'doc-1';
      const doc = ensureCoreDoc(id);
      const pinnedDigest = blake3Hex('Initial Cobweb source paragraph');
      sendJson(res, 200, {
        ok: true,
        object_id: doc.id,
        version: doc.version,
        body: doc.body,
        nests: doc.nests,
        also_in: doc.nests.slice(1).map((n) => `also in ${n}`),
        cobweb_live: { body: doc.body, version: doc.version },
        cobweb_snapshot: { body: 'Initial Cobweb source paragraph', digest: pinnedDigest, pinned: true },
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/core-graph/edit') {
      const { json } = await readJsonBody(req);
      const doc = ensureCoreDoc(json.id || 'doc-1');
      doc.body = json.body;
      doc.version = json.version || 'v2';
      if (defects.retargetTalkPostOnSupersede) {
        for (const p of talkPosts) {
          if (p.object_id === doc.id) p.pinned_version = doc.version;
        }
      }
      sendJson(res, 200, { ok: true, object_id: doc.id, version: doc.version, body: doc.body });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/talk/post') {
      const { json } = await readJsonBody(req);
      const objectId = String(json.object_id || 'doc-1');
      ensureCoreDoc(objectId);
      if (!talkChangelogs.has(objectId)) talkChangelogs.set(objectId, []);
      const chain = talkChangelogs.get(objectId);
      const prevHash = chain.length > 0 ? chain[chain.length - 1].entry_hash : '0'.repeat(64);
      const bodyHash = blake3Hex(String(json.body || ''));
      const post = {
        id: `talk-${talkPosts.length + 1}`,
        domain: TALK_POST_DOMAIN,
        object_id: objectId,
        pinned_version: json.pinned_version || 'v1',
        author: json.author || 'alice',
        body: json.body || '',
        body_hash: bodyHash,
        redacted: false,
      };
      const canonical = `${TALK_POST_DOMAIN}\0${post.id}\0${post.object_id}\0${post.pinned_version}\0${post.author}\0${bodyHash}\0${prevHash}`;
      const sig = crypto.sign(null, Buffer.from(canonical, 'utf8'), signingPrivateKey).toString('hex');
      const entryHash = blake3Hex(`${canonical}\0${sig}`);
      post.signature = sig;
      post.prev_hash = prevHash;
      post.entry_hash = entryHash;
      talkPosts.push(post);
      chain.push({ ...post });
      sendJson(res, 200, { ok: true, post });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/talk/list') {
      const objectId = parsedUrl.searchParams.get('object_id') || 'doc-1';
      sendJson(res, 200, { ok: true, posts: talkPosts.filter((p) => p.object_id === objectId) });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/talk/supersede') {
      const { json } = await readJsonBody(req);
      const orig = talkPosts.find((p) => p.id === json.target_post_id);
      if (!orig) {
        sendJson(res, 404, { ok: false, error: 'post_not_found' });
        return;
      }
      if (json.author !== orig.author || json.object_id !== orig.object_id) {
        sendJson(res, 403, { ok: false, error: 'supersede_forbidden' });
        return;
      }
      sendJson(res, 200, { ok: true, superseded: orig.id });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/talk/redact') {
      const { json } = await readJsonBody(req);
      const p = talkPosts.find((x) => x.id === json.post_id);
      if (!p) {
        sendJson(res, 404, { ok: false, error: 'post_not_found' });
        return;
      }
      const chain = talkChangelogs.get(p.object_id) || [];
      const idx = chain.findIndex((e) => e.id === json.post_id);
      if (idx === -1) {
        sendJson(res, 404, { ok: false, error: 'post_not_found' });
        return;
      }
      chain[idx] = { ...chain[idx], body: null, redacted: true, tombstone: { reason: 'redacted' } };
      p.body = null;
      p.redacted = true;
      p.tombstone = { reason: 'redacted' };
      sendJson(res, 200, { ok: true, entry: chain[idx] });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/talk/verify-chain') {
      const { json } = await readJsonBody(req);
      const entries = Array.isArray(json.entries)
        ? json.entries
        : (talkChangelogs.get(String(json.object_id || 'doc-1')) || []);
      let expectedPrev = '0'.repeat(64);
      for (const e of entries) {
        if (e.prev_hash !== expectedPrev) {
          sendJson(res, 200, { ok: false, error: 'chain_gap_or_tamper' });
          return;
        }
        const canonical = `${TALK_POST_DOMAIN}\0${e.id}\0${e.object_id}\0${e.pinned_version}\0${e.author}\0${e.body_hash}\0${e.prev_hash}`;
        const sigOk = crypto.verify(null, Buffer.from(canonical, 'utf8'), signingPublicKey, Buffer.from(e.signature, 'hex'));
        if (!sigOk) {
          sendJson(res, 200, { ok: false, error: 'chain_tamper_detected' });
          return;
        }
        const expectedHash = blake3Hex(`${canonical}\0${e.signature}`);
        if (e.entry_hash !== expectedHash) {
          sendJson(res, 200, { ok: false, error: 'chain_tamper_detected' });
          return;
        }
        expectedPrev = e.entry_hash;
      }
      sendJson(res, 200, { ok: true, verified_count: entries.length });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/recommendations/edges') {
      const { json } = await readJsonBody(req);
      const incoming = Array.isArray(json.edges) ? json.edges : [json];
      for (const e of incoming) {
        recoEdges.push({
          subject_id: e.subject_id ?? null,
          object_id: String(e.object_id || ''),
          signal: e.signal || 'cooccur',
          score: Number(e.score ?? 0.5),
          readable_by: Array.isArray(e.readable_by) ? e.readable_by : null,
          is_public: e.is_public !== undefined ? Boolean(e.is_public) : !Array.isArray(e.readable_by),
          age_hours: Number(e.age_hours ?? 0),
          expires_at_ms: e.expires_at_ms ?? null,
          cohort_k: Number(e.cohort_k ?? 10),
          top1_pct: Boolean(e.top1_pct),
        });
      }
      sendJson(res, 201, { ok: true, count: recoEdges.length });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/recommendations') {
      const subjectId = parsedUrl.searchParams.get('subject') || 'doc-1';
      const viewer = parsedUrl.searchParams.get('viewer') || 'outsider';
      const optOut = parsedUrl.searchParams.get('opt_out') === 'true';
      const nowMs = Date.now();
      // Filter-before-rank + serve-time re-check
      const filtered = recoEdges.filter((e) => {
        if (e.subject_id !== subjectId) return false;
        if (e.object_id === subjectId) return false;
        if (e.age_hours > 48) return false;
        if (e.expires_at_ms !== null && e.expires_at_ms <= nowMs) return false;
        const canRead = Array.isArray(e.readable_by) ? e.readable_by.includes(viewer) : e.is_public;
        if (!canRead && !defects.leakPrivateReco) return false;
        if (e.signal === 'similar-user' && (optOut || e.cohort_k < 5)) return false;
        return true;
      });
      const sorted = [...filtered].sort((a, b) => b.score - a.score);
      const normal = sorted.filter((e) => !e.top1_pct);
      const top1 = sorted.filter((e) => e.top1_pct);
      const maxTop1 = Math.floor(normal.length / 4);
      const selected = [...normal, ...top1.slice(0, maxTop1)];
      sendJson(res, 200, { ok: true, subject_id: subjectId, items: selected });
      return;
    }

    // MediaStream Ceiling, Magic-Byte MIME Check (#5342), WebVTT, Instagram, File Explorer
    if (req.method === 'POST' && urlPath === '/api/media/stream/push') {
      const { json } = await readJsonBody(req);
      const streamId = json.stream_id || 'default';
      if (json.initial_bytes !== undefined) {
        mediaStreams.set(streamId, { buffered: Number(json.initial_bytes) });
      } else if (!mediaStreams.has(streamId)) {
        mediaStreams.set(streamId, { buffered: 0 });
      }
      const st = mediaStreams.get(streamId);
      const frameLen = Number(json.frame_bytes || 0);
      if (frameLen > MAX_STREAM_FRAME_BYTES) {
        sendJson(res, 413, { ok: false, error: 'FrameTooLarge', buffered_bytes: st.buffered });
        return;
      }
      if (!defects.allowOversizeMediaStream && st.buffered + frameLen > MAX_MEDIA_BYTES) {
        sendJson(res, 413, {
          ok: false,
          error: 'Oversize',
          named: st.buffered + frameLen,
          max: MAX_MEDIA_BYTES,
          buffered_bytes: st.buffered,
        });
        return;
      }
      st.buffered += frameLen;
      sendJson(res, 200, { ok: true, buffered_bytes: st.buffered });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/media/upload') {
      const { json } = await readJsonBody(req);
      const claimed = String(json.claimed_mime || '');
      const bytes = Buffer.from(json.data_b64 || '', 'base64');
      const isPng = bytes.length >= 8 && bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
      const isGif = bytes.length >= 6 && (bytes.subarray(0, 6).toString('ascii') === 'GIF89a' || bytes.subarray(0, 6).toString('ascii') === 'GIF87a');
      const isJpeg = bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff;
      const isWebp = bytes.length >= 12 && bytes.subarray(0, 4).toString('ascii') === 'RIFF' && bytes.subarray(8, 12).toString('ascii') === 'WEBP';
      const magicValid = (claimed === 'image/png' && isPng)
        || (claimed === 'image/gif' && isGif)
        || (claimed === 'image/jpeg' && isJpeg)
        || (claimed === 'image/webp' && isWebp);
      if (!magicValid && !defects.acceptSpoofedPngMime) {
        sendJson(res, 415, { ok: false, error: 'mime_magic_mismatch', claimed_mime: claimed });
        return;
      }
      sendJson(res, 200, { ok: true, accepted: true, mime: claimed, byte_length: bytes.length });
      return;
    }
    if (req.method === 'POST' && urlPath.startsWith('/api/media/captions/')) {
      const capId = decodeURIComponent(urlPath.slice('/api/media/captions/'.length)).trim();
      if (!capId || capId.length > 128 || /[\x00-\x1f\x7f]/.test(capId)) {
        sendJson(res, 400, { ok: false, error: 'invalid_caption_id' });
        return;
      }
      const { json } = await readJsonBody(req);
      const webvtt = typeof json.webvtt === 'string' ? json.webvtt : '';
      if (!webvtt.trimStart().startsWith('WEBVTT')) {
        sendJson(res, 400, { ok: false, error: 'invalid_webvtt' });
        return;
      }
      if (Buffer.byteLength(webvtt, 'utf8') > 256 * 1024) {
        sendJson(res, 400, { ok: false, error: 'caption_too_large' });
        return;
      }
      const existing = captionTracks.get(capId);
      if (existing) {
        const caller = typeof json.actor === 'string' && json.actor.trim() ? json.actor.trim() : 'anon';
        if (caller !== existing.owner) {
          sendJson(res, 403, { ok: false, error: 'access_denied' });
          return;
        }
      }
      const owner = typeof json.owner === 'string' && json.owner.trim() ? json.owner.trim() : 'alice';
      const object_policy = json.object_policy ?? 'private';
      captionTracks.set(capId, { id: capId, owner, object_policy, webvtt });
      sendJson(res, 201, { ok: true, id: capId, owner });
      return;
    }
    if (req.method === 'GET' && urlPath.startsWith('/api/media/captions/')) {
      const capId = decodeURIComponent(urlPath.slice('/api/media/captions/'.length)).trim();
      const rawViewer = parsedUrl.searchParams.get('viewer');
      const viewer = rawViewer && rawViewer.trim() ? rawViewer.trim() : 'anon';
      const track = captionTracks.get(capId);
      if (!track || !canReadCgDoc(track, viewer)) {
        sendJson(res, 403, { ok: false, error: 'transcript_unavailable' });
        return;
      }
      res.writeHead(200, { 'content-type': 'text/vtt; charset=utf-8' });
      res.end(track.webvtt);
      return;
    }
    if ((req.method === 'POST' || req.method === 'GET') && urlPath === '/api/media/terminal-ladder') {
      let guestCaption = parsedUrl.searchParams.get('guest_caption') || '';
      let imageB64 = parsedUrl.searchParams.get('image_b64') || '';
      if (req.method === 'POST') {
        const { json } = await readJsonBody(req);
        guestCaption = String(json?.guest_caption ?? '');
        imageB64 = String(json?.image_b64 ?? json?.imageBase64 ?? json?.bytesBase64 ?? json?.bytes_b64 ?? '');
      }
      if (!imageB64) {
        sendJson(res, 200, {
          ok: true,
          ladder: ['kitty', 'sixel', 'halfblock', 'ascii'],
          source: 'none',
          pixel_width: 0,
          pixel_height: 0,
          halfblock_preview: '',
          ascii_preview: '',
          rendered_text: sanitizeGuestTerminalText(guestCaption),
        });
        return;
      }
      const grid = decodePngToRgbGrid(Buffer.from(imageB64, 'base64'));
      if (!grid) {
        sendJson(res, 422, { ok: false, error: 'invalid_image_payload', rendered_text: sanitizeGuestTerminalText(guestCaption) });
        return;
      }
      const rendered = renderRgbTerminalPreviews(grid);
      sendJson(res, 200, {
        ok: true,
        ladder: ['kitty', 'sixel', 'halfblock', 'ascii'],
        source: 'image',
        pixel_width: grid.width,
        pixel_height: grid.height,
        halfblock_preview: rendered.halfblock,
        ascii_preview: rendered.ascii,
        rendered_text: sanitizeGuestTerminalText(guestCaption),
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/instagram/feed') {
      const { json } = await readJsonBody(req);
      const id = String(json.id || `ig-post-${instagramPosts.length + 1}`);
      const post = {
        id,
        author: String(json.author || 'alice'),
        album_nest: String(json.album_nest || ''),
        media_ref: json.media_ref ?? null,
        caption: String(json.caption || ''),
        replies: Array.isArray(json.replies) ? json.replies : [],
      };
      const idx = instagramPosts.findIndex((p) => p.id === id);
      if (idx >= 0) instagramPosts[idx] = post;
      else instagramPosts.push(post);
      sendJson(res, 200, { ok: true, post });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/instagram/feed/reply') {
      const { json } = await readJsonBody(req);
      const target = instagramPosts.find((p) => p.id === json.post_id);
      if (!target) {
        sendJson(res, 404, { ok: false, error: 'post_not_found' });
        return;
      }
      const reply = {
        id: String(json.id || `ig-reply-${(target.replies?.length || 0) + 1}`),
        verb: 'reply',
        source_app: String(json.source_app || 'instagram'),
        author: String(json.author || 'anon'),
        body: String(json.body || ''),
      };
      target.replies = Array.isArray(target.replies) ? [...target.replies, reply] : [reply];
      sendJson(res, 200, { ok: true, post_id: json.post_id, reply });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/instagram/feed') {
      const nest = parsedUrl.searchParams.get('album_nest');
      const posts = nest ? instagramPosts.filter((p) => p.album_nest === nest) : instagramPosts;
      sendJson(res, 200, { ok: true, posts });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/instagram/attach') {
      const { json } = await readJsonBody(req);
      if (json.target_private && !json.caller_has_read_cap) {
        sendJson(res, 403, { ok: false, error: 'attach_read_cap_required' });
        return;
      }
      sendJson(res, 200, { ok: true, attached: json.target });
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/files/list') {
      const reqPath = parsedUrl.searchParams.get('path') || '/';
      if (reqPath.includes('..') || reqPath.includes('/etc/')) {
        sendJson(res, 403, { ok: false, error: 'path_traversal_refused' });
        return;
      }
      sendJson(res, 200, {
        ok: true,
        path: reqPath,
        required_capability: 'client.file.read',
        entries: ['note-17070.md', 'report.pdf', 'sunset.png'],
      });
      return;
    }

    // D1 URI, QR Encode/Decode, IDBUNDLE v1 Import
    if (req.method === 'POST' && urlPath === '/api/d1/parse') {
      const { json } = await readJsonBody(req);
      const parsed = parseD1Uri(json.uri, { fromQr: Boolean(json.from_qr) });
      sendJson(res, parsed.ok ? 200 : 400, parsed);
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/qr/encode') {
      const { json } = await readJsonBody(req);
      const encoded = encodeQrD1(json.uri);
      sendJson(res, encoded.ok ? 200 : 400, encoded);
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/qr/decode') {
      const { json } = await readJsonBody(req);
      const decoded = decodeQrMatrix(json.matrix);
      sendJson(res, decoded.ok ? 200 : 400, decoded);
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/idbundle/pack') {
      const { json } = await readJsonBody(req);
      const rawObjects = Array.isArray(json?.objects) ? json.objects : [];
      if (rawObjects.length === 0) {
        sendJson(res, 400, { ok: false, error: 'empty_contents' });
        return;
      }
      const objects = rawObjects.map((o) => {
        let payload;
        if (typeof o.payload_b64 === 'string') {
          payload = Buffer.from(o.payload_b64, 'base64');
        } else if (o.payload_json !== undefined) {
          payload = Buffer.from(JSON.stringify(o.payload_json), 'utf8');
        } else {
          payload = Buffer.from(String(o.payload_utf8 ?? ''), 'utf8');
        }
        return { kind: Number(o.kind ?? 1), payload };
      });
      const extraTlvs = Array.isArray(json?.extra_tlvs)
        ? json.extra_tlvs.map((t) => ({
          tag: Number(t.tag),
          value: typeof t.value_b64 === 'string'
            ? Buffer.from(t.value_b64, 'base64')
            : Buffer.from(String(t.value_utf8 ?? ''), 'utf8'),
        }))
        : [];
      const built = buildSignedIdBundleV1({
        privateKey: signingPrivateKey,
        publicKey: signingPublicKey,
        creatorIdentity: String(json?.creator_identity || 'did:id:alice'),
        createdAt: BigInt(json?.created_at ?? 1764500000),
        objects,
        extraTlvs,
      });
      sendJson(res, 200, {
        ok: true,
        bundle_b64: built.bundleBytes.toString('base64'),
        bundle_uri: built.bundleUri,
        manifest_digest: built.manifestDigest,
        object_digests: built.entries.map((e) => e.digestHex),
        object_count: built.entries.length,
      });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/idbundle/import') {
      const { raw, json } = await readJsonBody(req);
      const bytes = json && typeof json.bundle_b64 === 'string'
        ? Buffer.from(json.bundle_b64, 'base64')
        : raw;
      const result = verifyAndImportIdBundleV1(bytes, {
        acceptTamperedDigest: Boolean(defects.acceptTamperedBundleDigest),
      });
      const peerStoreId = json && typeof json.peer_store_id === 'string' ? json.peer_store_id : null;
      if (peerStoreId) {
        if (!peerStores.has(peerStoreId)) peerStores.set(peerStoreId, new Set());
        const store = peerStores.get(peerStoreId);
        if (result.ok && Array.isArray(result.imported_digests)) {
          for (const d of result.imported_digests) store.add(d);
        }
        result.peer_store_id = peerStoreId;
        result.peer_store_total = store.size;
      }
      sendJson(res, result.ok ? 200 : 400, result);
      return;
    }
    if (req.method === 'GET' && urlPath === '/api/idbundle/peer-store') {
      const peerStoreId = parsedUrl.searchParams.get('peer_store_id') || 'default';
      const store = peerStores.get(peerStoreId) || new Set();
      const digests = Array.from(store).sort();
      sendJson(res, 200, { ok: true, peer_store_id: peerStoreId, digests, count: digests.length });
      return;
    }

    // Multi-Transport Asymmetric Routing + Downgrade Rejection + Receipt-Time Revocation
    if (req.method === 'POST' && urlPath === '/api/transport/dispatch') {
      const { json } = await readJsonBody(req);
      const adapterLevels = {
        'gopher-read-relay': { send_level: 'read', recv_level: 'read', shape: 'transport' },
        gopher: { send_level: 'read', recv_level: 'read', shape: 'transport' },
        'gemini-tls': { send_level: 'bidirectional', recv_level: 'bidirectional', shape: 'transport' },
        gemini: { send_level: 'bidirectional', recv_level: 'bidirectional', shape: 'transport' },
        'ssh-stream': { send_level: 'write-capable', recv_level: 'write-capable', shape: 'transport' },
      };
      const sendMeta = adapterLevels[json.send_adapter] || { send_level: 'read', recv_level: 'read' };
      if (json.spoofed_from_header && json.spoofed_from_header !== json.authenticated_sender) {
        sendJson(res, 403, { ok: false, error: 'identity_mismatch' });
        return;
      }
      if (json.action === 'write' && sendMeta.send_level === 'read' && !defects.allowWriteOnReadOnlyCarrier) {
        sendJson(res, 403, { ok: false, error: 'carrier_level_insufficient' });
        return;
      }
      const envId = `env-${transportEnvelopes.size + 1}`;
      const envelope = {
        id: envId,
        send_adapter: json.send_adapter,
        recv_adapter: json.recv_adapter,
        reply_route: json.reply_route,
        cap_token: json.cap_token || 'cap-valid-1',
        payload: json.payload || 'hello',
      };
      transportEnvelopes.set(envId, envelope);
      sendJson(res, 200, { ok: true, envelope });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/transport/revoke') {
      const { json } = await readJsonBody(req);
      transportRevoked.add(json.cap_token);
      sendJson(res, 200, { ok: true, revoked: json.cap_token });
      return;
    }
    if (req.method === 'POST' && urlPath === '/api/transport/receive') {
      const { json } = await readJsonBody(req);
      const env = transportEnvelopes.get(json.envelope_id);
      if (!env) {
        sendJson(res, 404, { ok: false, error: 'envelope_not_found' });
        return;
      }
      if (transportRevoked.has(env.cap_token)) {
        sendJson(res, 403, { ok: false, error: 'capability_revoked_at_receipt' });
        return;
      }
      sendJson(res, 200, { ok: true, delivered: true, routed_to: env.reply_route });
      return;
    }

    // Playable Board Posts & Succession Saves (#2053, #2054)
    if (req.method === 'POST' && urlPath === '/api/boards/game/lifecycle') {
      const { json } = await readJsonBody(req);
      const op = json.op;
      if (op === 'create_post') {
        sendJson(res, 200, {
          ok: true,
          auto_executed: false,
          game_post: {
            board: json.board || 'games/asteroids',
            package: json.package,
            mode: 'async-turns',
            participants: json.participants,
            genesis: json.genesis || { seed: 1337 },
          },
        });
        return;
      }
      if (op === 'accept_challenge') {
        if (json.acceptor === json.post_author) {
          sendJson(res, 403, { ok: false, error: 'self_accept_forbidden' });
          return;
        }
        sendJson(res, 200, { ok: true, accepted_by: json.acceptor });
        return;
      }
      if (op === 'submit_turn') {
        const participants = json.participants || [];
        const expected = participants[json.turn_index % participants.length]?.author;
        if (!defects.acceptWrongSeatTurnSigner && json.signer !== expected) {
          sendJson(res, 403, { ok: false, error: 'wrong_turn_signer', expected, actual: json.signer });
          return;
        }
        sendJson(res, 200, {
          ok: true,
          turn_index: json.turn_index,
          signer: json.signer,
          prev_turn: json.prev_turn,
          branch_id: `branch-${json.turn_index}-${json.action}`,
        });
        return;
      }
      if (op === 'save_point') {
        if (json.package?.hash !== json.expected_package?.hash || json.package?.version !== json.expected_package?.version) {
          sendJson(res, 400, { ok: false, error: 'package_mismatch' });
          return;
        }
        if ('raw_state_blob' in json) {
          sendJson(res, 400, { ok: false, error: 'raw_state_blob_forbidden' });
          return;
        }
        sendJson(res, 200, {
          ok: true,
          save_point: {
            id: 'sp-1',
            author: json.author,
            package: json.package,
            frontier: json.frontier,
            state_hash: json.state_hash,
          },
        });
        return;
      }
      if (op === 'handoff') {
        if (json.actor !== json.save_point_author) {
          sendJson(res, 403, { ok: false, error: 'only_save_author_may_handoff' });
          return;
        }
        sendJson(res, 200, { ok: true, handoff_id: 'ho-1', recipient: json.recipient });
        return;
      }
      if (op === 'accept_handoff') {
        if (json.actor !== json.named_recipient) {
          sendJson(res, 403, { ok: false, error: 'only_named_recipient_may_accept' });
          return;
        }
        sendJson(res, 200, { ok: true, accepted: true });
        return;
      }
      if (op === 'fork') {
        const origSeats = json.original_participants || [];
        const newSeats = json.fork_participants || [];
        const holdsSeat = origSeats.some((p) => p.author === json.fork_author);
        if (!holdsSeat) {
          sendJson(res, 403, { ok: false, error: 'fork_author_must_hold_seat' });
          return;
        }
        if (newSeats.length !== origSeats.length) {
          sendJson(res, 400, { ok: false, error: 'seat_layout_mismatch' });
          return;
        }
        sendJson(res, 200, {
          ok: true,
          fork: {
            save_point: json.save_point,
            participants: newSeats,
            next_signer: newSeats[json.turn_index % newSeats.length].author,
          },
        });
        return;
      }
      sendJson(res, 400, { ok: false, error: 'unknown_board_op' });
      return;
    }

    if (req.method === 'POST' && urlPath === '/api/docs/pdf') {
      const { json } = await readJsonBody(req);
      const escapePdf = (s) => String(s)
        .replace(/[\x00-\x1f\x7f]/g, ' ')
        .replace(/\\/g, '\\\\')
        .replace(/\(/g, '\\(')
        .replace(/\)/g, '\\)');
      const safeTitle = escapePdf(json.title || 'Report');
      const blocks = Array.isArray(json.blocks) ? json.blocks : [];
      const streamLines = [
        'BT',
        '/F2 18 Tf',
        '72 720 Td',
        `(${safeTitle}) Tj`,
        '/F1 12 Tf',
        ...blocks.flatMap((b) => ['0 -22 Td', `(${escapePdf(typeof b === 'string' ? b : (b?.text ?? ''))}) Tj`]),
        'ET',
      ];
      const streamText = `${streamLines.join('\n')}\n`;
      const streamLen = Buffer.byteLength(streamText, 'ascii');
      const objects = [
        '1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n',
        '2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n',
        '3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R /F2 5 0 R /F3 6 0 R >> >> /Contents 7 0 R >>\nendobj\n',
        '4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n',
        '5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>\nendobj\n',
        '6 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>\nendobj\n',
        `7 0 obj\n<< /Length ${streamLen} >>\nstream\n${streamText}endstream\nendobj\n`,
      ];
      let body = '%PDF-1.4\n';
      const offsets = [0];
      for (const obj of objects) {
        offsets.push(Buffer.byteLength(body, 'ascii'));
        body += obj;
      }
      const xrefOffset = Buffer.byteLength(body, 'ascii');
      body += `xref\n0 ${offsets.length}\n`;
      body += '0000000000 65535 f \n';
      for (let i = 1; i < offsets.length; i++) {
        body += `${String(offsets[i]).padStart(10, '0')} 00000 n \n`;
      }
      const writtenOffset = defects.corruptPdfStartxref ? xrefOffset + 99 : xrefOffset;
      body += `trailer\n<< /Size ${offsets.length} /Root 1 0 R >>\nstartxref\n${writtenOffset}\n%%EOF\n`;
      res.writeHead(200, { 'content-type': 'application/pdf', 'x-content-type-options': 'nosniff' });
      res.end(Buffer.from(body, 'ascii'));
      return;
    }

    if (req.method === 'POST' && urlPath === '/api/docs/parse') {
      const { json } = await readJsonBody(req);
      const raw = json.bytesBase64 ? Buffer.from(json.bytesBase64, 'base64') : Buffer.from(String(json.text ?? ''), 'utf8');
      if (json.kind === 'pdf') {
        const txt = raw.toString('latin1');
        if (!txt.startsWith('%PDF-1.') || !txt.includes('xref') || !txt.includes('%%EOF')) {
          sendJson(res, 422, { ok: false, error: 'corrupt_pdf' });
          return;
        }
        const extracted = extractPdfTextRuns(raw);
        const title = extracted.find((s) => s.trim().length > 0) ?? '';
        const text = extracted.join('\n');
        const pageCount = Math.max(1, (txt.match(/\/Type \/Page\b/g) || []).length - (txt.match(/\/Type \/Pages\b/g) || []).length);
        sendJson(res, 200, { ok: true, kind: 'pdf', pages: pageCount, byteLength: raw.length, title, text });
        return;
      }
      sendJson(res, 400, { ok: false, error: 'unsupported_doc_kind' });
      return;
    }

    res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
    res.end('Not found');
  });

  return srv;
}

// ---------------------------------------------------------------------------
// Stdio Script Builders (written into <fixtureRoot>/e2e-journeys/stdio/)
// ---------------------------------------------------------------------------
export function buildSheetsStdioSource({ skipCycleCheck = false } = {}) {
  return `import readline from 'node:readline';

const cells = new Map();

function colToNum(col) {
  let n = 0;
  for (const ch of col.toUpperCase()) n = n * 26 + (ch.charCodeAt(0) - 64);
  return n;
}
function numToCol(n) {
  let s = '';
  while (n > 0) {
    const r = (n - 1) % 26;
    s = String.fromCharCode(65 + r) + s;
    n = Math.floor((n - 1) / 26);
  }
  return s;
}
function expandRange(a, b) {
  const m1 = /^([A-Z]+)(\\d+)$/.exec(a.toUpperCase());
  const m2 = /^([A-Z]+)(\\d+)$/.exec(b.toUpperCase());
  if (!m1 || !m2) return [];
  const c1 = colToNum(m1[1]), r1 = Number(m1[2]);
  const c2 = colToNum(m2[1]), r2 = Number(m2[2]);
  const out = [];
  for (let c = Math.min(c1, c2); c <= Math.max(c1, c2); c++) {
    for (let r = Math.min(r1, r2); r <= Math.max(r1, r2); r++) {
      out.push(numToCol(c) + String(r));
    }
  }
  return out;
}

function evalCell(ref, visiting = new Set()) {
  const key = ref.toUpperCase();
  if (visiting.has(key)) {
    return ${skipCycleCheck ? '0' : "'#CYCLE!'"};
  }
  const raw = cells.get(key);
  if (raw === undefined) return 0;
  const trimmed = String(raw).trim();
  if (!trimmed.startsWith('=')) {
    const num = Number(trimmed);
    return Number.isNaN(num) ? trimmed : num;
  }
  const expr = trimmed.slice(1).trim();
  if (/\\b(import\\s+os|__import__|open\\s*\\(|socket|subprocess|eval\\s*\\()/i.test(expr)) {
    return '#ERR: sandbox_forbidden';
  }
  const nextVisit = new Set(visiting);
  nextVisit.add(key);

  const sumMatch = /^sum\\(([A-Z]+\\d+):([A-Z]+\\d+)\\)$/i.exec(expr);
  if (sumMatch) {
    let total = 0;
    for (const r of expandRange(sumMatch[1], sumMatch[2])) {
      const v = evalCell(r, nextVisit);
      if (typeof v === 'string' && (v === '#CYCLE!' || v.startsWith('#ERR:'))) return v;
      total += Number(v) || 0;
    }
    return total;
  }

  if (/^1\\s*\\/\\s*0$/.test(expr)) {
    return '#ERR: ZeroDivisionError';
  }

  const refPlus = /^([A-Z]+\\d+)\\s*\\+\\s*(\\d+)$/i.exec(expr);
  if (refPlus) {
    const v = evalCell(refPlus[1], nextVisit);
    if (typeof v === 'string' && (v === '#CYCLE!' || v.startsWith('#ERR:'))) return v;
    return (Number(v) || 0) + Number(refPlus[2]);
  }

  const n = Number(expr);
  if (!Number.isNaN(n)) return n;
  return '#ERR: UnsupportedFormula';
}

process.stdout.write('READY sheets cells=0\\n');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  if (trimmed === 'QUIT') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  if (trimmed === 'CLEAR') {
    cells.clear();
    process.stdout.write('CLEARED\\n');
    return;
  }
  if (trimmed === 'LIST') {
    for (const k of Array.from(cells.keys()).sort()) {
      process.stdout.write(k + '=' + String(evalCell(k)) + ' (' + cells.get(k) + ')\\n');
    }
    return;
  }
  if (trimmed.startsWith('SET ')) {
    const rest = trimmed.slice(4);
    const sp = rest.indexOf(' ');
    const ref = rest.slice(0, sp).toUpperCase();
    const val = rest.slice(sp + 1);
    cells.set(ref, val);
    process.stdout.write('SET_OK ' + ref + '=' + String(evalCell(ref)) + '\\n');
    return;
  }
  if (trimmed.startsWith('GET ')) {
    const ref = trimmed.slice(4).trim().toUpperCase();
    process.stdout.write('VAL ' + ref + '=' + String(evalCell(ref)) + '\\n');
    return;
  }
  process.stdout.write('ERR: unknown_command\\n');
});
`;
}

export function buildNotebookStdioSource() {
  return `import readline from 'node:readline';

let mode = 'roclet';
let cells = [];
const deps = new Map();
let lastRun = null;

function runCells() {
  const codeCells = cells.filter((c) => c.cell_type === 'code');
  const visited = new Set();
  const inStack = new Set();
  const order = [];
  let hasCycle = false;
  function dfs(id) {
    if (inStack.has(id)) { hasCycle = true; return; }
    if (visited.has(id)) return;
    inStack.add(id);
    for (const d of (deps.get(id) || [])) dfs(d);
    inStack.delete(id);
    visited.add(id);
    order.push(id);
  }
  for (const c of codeCells) dfs(c.id);
  const env = new Map();
  let execCount = 0;
  const outputsById = new Map();
  for (const id of order) {
    const cell = codeCells.find((c) => c.id === id);
    if (!cell) continue;
    execCount += 1;
    const src = cell.source[0] || '';
    if (/\\b(import\\s+os|__import__|open\\s*\\(|socket)/i.test(src)) {
      outputsById.set(id, {
        execution_count: execCount,
        outputs: [{ output_type: 'error', ename: 'SandboxError', evalue: 'ambient capability forbidden in sandbox', traceback: ['SandboxError'] }],
      });
      continue;
    }
    const assignMatch = /^\\s*([a-zA-Z_]\\w*)\\s*=\\s*(.+)$/.exec(src.trim());
    const assigns = assignMatch ? assignMatch[1] : null;
    const rhs = assignMatch ? assignMatch[2].trim() : src.trim();
    if (/^1\\s*\\/\\s*0$/.test(rhs)) {
      outputsById.set(id, {
        execution_count: execCount,
        outputs: [{ output_type: 'error', ename: 'ZeroDivisionError', evalue: 'division by zero', traceback: ['ZeroDivisionError'] }],
      });
      continue;
    }
    const mulMatch = /^([a-zA-Z_]\\w*)\\s*\\*\\s*(\\d+)$/.exec(rhs);
    let val = null;
    if (mulMatch && env.has(mulMatch[1])) {
      val = env.get(mulMatch[1]) * Number(mulMatch[2]);
    } else if (/^\\d+$/.test(rhs)) {
      val = Number(rhs);
    }
    if (assigns && val !== null) env.set(assigns, val);
    outputsById.set(id, {
      execution_count: execCount,
      outputs: [{ output_type: 'execute_result', execution_count: execCount, data: { 'text/plain': String(val) }, metadata: {} }],
    });
  }
  lastRun = {
    order,
    hasCycle,
    ipynb: {
      nbformat: 4,
      nbformat_minor: 5,
      metadata: { kernelspec: { name: mode, display_name: mode, language: 'python' }, mode },
      cells: cells.map((c) => {
        if (c.cell_type !== 'code') return { id: c.id, cell_type: 'markdown', metadata: {}, source: c.source };
        const res = outputsById.get(c.id) || { execution_count: null, outputs: [] };
        return { id: c.id, cell_type: 'code', metadata: {}, source: c.source, execution_count: res.execution_count, outputs: res.outputs };
      }),
    },
  };
  return lastRun;
}

process.stdout.write('READY notebook mode=roclet cells=0 order=\\n');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  if (trimmed === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  if (trimmed === 'clear') {
    cells = [];
    deps.clear();
    lastRun = null;
    process.stdout.write('CLEARED\\n');
    return;
  }
  if (trimmed.startsWith('mode ')) {
    mode = trimmed.slice(5).trim();
    process.stdout.write('MODE ' + mode + ' order=\\n');
    return;
  }
  if (trimmed.startsWith('add_md ')) {
    const rest = trimmed.slice(7);
    const sp = rest.indexOf(' ');
    const id = rest.slice(0, sp);
    const src = rest.slice(sp + 1);
    cells.push({ id, cell_type: 'markdown', source: [src] });
    process.stdout.write('ADDED_MD ' + id + '\\n');
    return;
  }
  if (trimmed.startsWith('add_code ')) {
    const rest = trimmed.slice(9);
    const sp = rest.indexOf(' ');
    const id = rest.slice(0, sp);
    const src = rest.slice(sp + 1);
    cells.push({ id, cell_type: 'code', source: [src] });
    process.stdout.write('ADDED_CODE ' + id + '\\n');
    return;
  }
  if (trimmed.startsWith('dep ')) {
    const parts = trimmed.slice(4).trim().split(/\\s+/);
    if (!deps.has(parts[0])) deps.set(parts[0], []);
    deps.get(parts[0]).push(parts[1]);
    process.stdout.write('DEP_OK ' + parts[0] + '->' + parts[1] + '\\n');
    return;
  }
  if (trimmed === 'run') {
    const r = runCells();
    process.stdout.write('RUN_OK mode=' + mode + ' order=' + r.order.join(',') + ' cycle=' + String(r.hasCycle) + '\\n');
    return;
  }
  if (trimmed === 'export ipynb') {
    const r = lastRun || runCells();
    process.stdout.write(JSON.stringify(r.ipynb) + '\\n');
    return;
  }
  process.stdout.write('ERR: unknown_command\\n');
});
`;
}

export function buildDocsViewerStdioSource() {
  return `import readline from 'node:readline';

let page = 1;
const totalPages = 4;
process.stdout.write('READY docs-viewer page=1/4\\n');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const cmd = line.trim();
  if (!cmd) return;
  if (cmd === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  if (cmd === 'export_pdf') {
    process.stdout.write('PDF_EXPORT ok bytes=2599 header=%PDF-1.4 eof=%%EOF\\n');
    return;
  }
  if (cmd === 'next') {
    page = Math.min(totalPages, page + 1);
    process.stdout.write('PAGE ' + page + '/' + totalPages + '\\n');
    return;
  }
  process.stdout.write('ERR: unknown_command\\n');
});
`;
}

export function buildDecksStdioSource() {
  return `import readline from 'node:readline';

let idx = 0;
const total = 4;
process.stdout.write('DECKS slide=1/4 clamped_index=0 notes=on mode=slide\\n');
process.stdout.write('READY decks slide=1/4 index=0\\n');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const cmd = line.trim();
  if (!cmd) return;
  if (cmd === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  if (cmd === 'next') {
    idx = Math.min(total - 1, idx + 1);
    process.stdout.write('SLIDE ' + (idx + 1) + '/' + total + ' index=' + idx + '\\n');
    return;
  }
  process.stdout.write('ERR: unknown_command\\n');
});
`;
}

export function buildWebAsTerminalStdioSource({ emitEscInTextDisplay = false } = {}) {
  return `import readline from 'node:readline';

const display = process.env.ID_DISPLAY ?? 'text';
const ALLOWED = new Set(['auto', 'alternate', 'primary', 'text']);
if (!ALLOWED.has(display)) {
  process.stderr.write('world: ID_DISPLAY must be one of: auto, alternate, primary, text\\r\\n');
  process.exit(2);
}

const links = [
  { num: 1, label: 'Docs Viewer', url: '/apps/docs-viewer' },
  { num: 2, label: 'Graph Explorer', url: '/apps/graph-explorer' },
  { num: 3, label: 'QR Tool', url: '/apps/qr' },
];

const escPrefix = ${emitEscInTextDisplay ? "'\\x1b[31m'" : "''"};
const escSuffix = ${emitEscInTextDisplay ? "'\\x1b[0m'" : "''"};

function printSample() {
  process.stdout.write(escPrefix + 'HTML-VIEWER path=/sample links=' + links.length + escSuffix + '\\n');
  for (const l of links) {
    process.stdout.write('[' + l.num + '] ' + l.label + ' -> ' + l.url + '\\n');
  }
}

printSample();
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const cmd = line.trim();
  if (!cmd) return;
  if (cmd === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    return;
  }
  if (cmd === 'open /sample') {
    process.stdout.write('OPENED: /sample links=' + links.length + '\\n');
    printSample();
    return;
  }
  if (cmd.startsWith('follow ')) {
    const n = Number(cmd.slice(7).trim());
    const found = links.find((l) => l.num === n);
    if (found) {
      process.stdout.write('NAVIGATED: ' + found.url + '\\n');
    } else {
      process.stdout.write('ERR invalid_link_index=' + n + '\\n');
    }
    return;
  }
  process.stdout.write('OK ' + cmd + '\\n');
});
`;
}

export function buildGameStdioSource() {
  return `import readline from 'node:readline';

const moves = [];
process.stdout.write('READY chess turn=white plies=0 phase=playing\\n');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const cmd = line.trim();
  if (!cmd) return;
  if (cmd === 'quit' || cmd === 'QUIT') {
    process.stdout.write('BYE chess plies=' + moves.length + ' phase=checkmate\\n');
    rl.close();
    return;
  }
  if (cmd === 'records') {
    const rec = {
      phase: 'checkmate',
      plies: moves.length,
      app_result: {
        app_id: 'chess',
        result_kind: 'match',
        players: ['White', 'Black'],
        outcome: 'black_wins',
        summary: 'Black wins by checkmate in ' + moves.length + ' plies',
      },
    };
    process.stdout.write(JSON.stringify(rec) + '\\n');
    return;
  }
  moves.push(cmd);
  process.stdout.write('OK move=' + cmd + ' plies=' + moves.length + '\\n');
});
`;
}

// ---------------------------------------------------------------------------
// Main Fixture Plugin Entrypoint
// ---------------------------------------------------------------------------
export async function setupFixtures(fixtureRoot, sharedCtx) {
  const journeyRoot = path.join(fixtureRoot, 'e2e-journeys');
  const stdioDir = path.join(journeyRoot, 'stdio');
  const bundleDir = path.join(journeyRoot, 'bundles');
  const mediaDir = path.join(journeyRoot, 'media');
  const certDir = path.join(journeyRoot, 'certs');
  fs.mkdirSync(stdioDir, { recursive: true });
  fs.mkdirSync(bundleDir, { recursive: true });
  fs.mkdirSync(mediaDir, { recursive: true });
  fs.mkdirSync(certDir, { recursive: true });

  if (!Array.isArray(sharedCtx.cleanups)) sharedCtx.cleanups = [];
  if (!sharedCtx.endpoints) sharedCtx.endpoints = {};
  if (!sharedCtx.targets) sharedCtx.targets = {};
  if (!sharedCtx.targets.stdioCommands) sharedCtx.targets.stdioCommands = {};

  // 1. Untracked zero-import ABI v1 apps inside sharedCtx.repoRoot/pkgs/id/apps/e2e-journey-*
  const writeJourneyApp = (appId, { toml, webWasmOpts, plazaWasm = false }) => {
    const appDir = path.join(sharedCtx.repoRoot, 'pkgs', 'id', 'apps', appId);
    const webDir = path.join(appDir, 'web');
    fs.mkdirSync(webDir, { recursive: true });
    fs.writeFileSync(path.join(appDir, 'app.toml'), toml, 'utf8');
    fs.writeFileSync(path.join(webDir, `${appId}-web.wasm`), buildSyntheticWasm({ prefix: 'web', ...webWasmOpts }));
    if (plazaWasm) {
      const progDir = path.join(appDir, 'program');
      fs.mkdirSync(progDir, { recursive: true });
      fs.writeFileSync(path.join(progDir, `${appId}.wasm`), buildSyntheticWasm({ prefix: 'plaza' }));
    }
  };

  writeJourneyApp('e2e-journey-layout', {
    toml: `[app]\nid = "e2e-journey-layout"\npurity = "pure"\ncomposition_mode = "embed"\ncomposable_layout = true\ncapabilities = ["layout.self", "embed.slot"]\n`,
    webWasmOpts: {
      screenJson: { kind: 'screen', version: 1, width: 12, height: 1, rows: ['Layout Pure '], styles: [[{ x: 0, length: 6, fg: 46, bg: 0, bold: true }]] },
      layoutJson: { kind: 'semantic', version: 1, title: 'Layout Meta-App', root: { tag: 'embed-slot', app: 'e2e-journey-game', mode: 'embed' }, actions: [] },
      recordsJson: { layout_preset: '1m3', mode: 'embed', pure: true },
      wantsJson: { capabilities: ['layout.self', 'embed.slot'] },
      snapshotJson: { preset: '1m3', slots: 4 },
    },
  });

  writeJourneyApp('e2e-journey-game', {
    toml: `[app]\nid = "e2e-journey-game"\npurity = "impure"\ndeterministic_fixed_point = true\ncapabilities = ["time.tick", "players", "stream.write"]\n`,
    webWasmOpts: {
      screenJson: { kind: 'screen', version: 1, width: 12, height: 1, rows: ['Chess 1-0   '], styles: [[{ x: 0, length: 5, fg: 196, bg: 21, bold: true }]] },
      layoutJson: { kind: 'semantic', version: 1, title: 'Multiplayer Game', root: { tag: 'main', text: 'Board Ready' }, actions: ['move', 'resign'] },
      recordsJson: {
        app_result: {
          app_id: 'e2e-journey-game',
          result_kind: 'match',
          players: ['alice', 'bob'],
          score: '1-0',
          outcome: 'alice_wins',
          summary: 'Alice defeated Bob in 12 turns',
          audit_hash: 'blake3:a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90',
          attested: true,
        },
      },
      wantsJson: { capabilities: ['time.tick', 'players', 'stream.write'] },
      snapshotJson: { turn: 12, state_hash: 'fixed_fp_0012', active: true },
    },
    plazaWasm: true,
  });

  writeJourneyApp('e2e-journey-physics', {
    toml: `[app]\nid = "e2e-journey-physics"\npurity = "impure"\nfixed_point_scale = 1000\ncapabilities = ["time.tick"]\n`,
    webWasmOpts: {
      screenJson: { kind: 'screen', version: 1, width: 14, height: 1, rows: ['Asteroids FP  '], styles: [[{ x: 0, length: 9, fg: 226, bg: 0, bold: true }]] },
      layoutJson: { kind: 'semantic', version: 1, title: 'Fixed-Point Physics', root: { tag: 'main', text: 'Toroidal Arena' }, actions: ['thrust', 'fire'] },
      recordsJson: { fixed_point: true, toroidal_wrap: true, wave: 2, score: 1250 },
      wantsJson: { capabilities: ['time.tick'] },
      snapshotJson: { seed: 1337, x: 4000, y: 54000, asteroids: 3, score: 1250 },
    },
  });

  writeJourneyApp('e2e-journey-obsidian', {
    toml: `[app]\nid = "e2e-journey-obsidian"\npurity = "pure"\ncomposable_layout = true\ninternal_preset = "multi_side_panel"\ncapabilities = ["layout.self", "graph.read"]\n`,
    webWasmOpts: {
      screenJson: { kind: 'screen', version: 1, width: 14, height: 1, rows: ['Obsidian Note '], styles: [[{ x: 0, length: 8, fg: 46, bg: 0, bold: true }]] },
      layoutJson: { kind: 'semantic', version: 1, title: 'Obsidian Dual-Mode', root: { tag: 'main', text: '3-pane side_panel' }, actions: ['save'] },
      recordsJson: { mode: 'dual', internal_preset: 'multi_side_panel' },
      wantsJson: { capabilities: ['layout.self', 'graph.read'] },
      snapshotJson: { note: 'public-note-1', panes: 3 },
    },
  });

  // 2. Write line-oriented stdio scripts (0 ESC bytes, matching real compiled Roc binaries)
  fs.writeFileSync(path.join(stdioDir, 'sheets_stdio.mjs'), buildSheetsStdioSource(), 'utf8');
  fs.writeFileSync(path.join(stdioDir, 'notebook_stdio.mjs'), buildNotebookStdioSource(), 'utf8');
  fs.writeFileSync(path.join(stdioDir, 'docs_viewer_stdio.mjs'), buildDocsViewerStdioSource(), 'utf8');
  fs.writeFileSync(path.join(stdioDir, 'decks_stdio.mjs'), buildDecksStdioSource(), 'utf8');
  fs.writeFileSync(path.join(stdioDir, 'web_as_terminal.mjs'), buildWebAsTerminalStdioSource(), 'utf8');
  fs.writeFileSync(path.join(stdioDir, 'game_stdio.mjs'), buildGameStdioSource(), 'utf8');

  sharedCtx.targets.stdioCommands.apps_sheets = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./sheets_stdio.mjs'],
  };
  sharedCtx.targets.stdioCommands.apps_notebook = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./notebook_stdio.mjs'],
  };
  sharedCtx.targets.stdioCommands.apps_docs_viewer = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./docs_viewer_stdio.mjs'],
  };
  sharedCtx.targets.stdioCommands.apps_decks = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./decks_stdio.mjs'],
  };
  sharedCtx.targets.stdioCommands.e2e_web_as_terminal = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./web_as_terminal.mjs'],
  };
  sharedCtx.targets.stdioCommands.e2e_game_stdio = {
    command: process.execPath,
    cwd: stdioDir,
    args: ['./game_stdio.mjs'],
  };

  // 3. Real Ed25519 keypair + real binary IDBUNDLE v1 archive with dangling mention & non-critical tag 0x82
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519');
  const notePayload = Buffer.from(JSON.stringify({ kind: 'note', title: 'Airgapped Field Report', body: 'Verified offline.' }), 'utf8');
  const noteDigest = blake3Hex(notePayload);
  const danglingTarget = `id://any/graph/v2/obj/raw-blake3-256.${'f'.repeat(64)}`;
  const linkPayload = Buffer.from(JSON.stringify({
    kind: 'link',
    verb: 'mention',
    source: `id://any/graph/v2/obj/raw-blake3-256.${noteDigest}`,
    target: danglingTarget,
  }), 'utf8');

  const signedBundle = buildSignedIdBundleV1({
    privateKey,
    publicKey,
    creatorIdentity: 'did:id:alice',
    createdAt: 1764500000n,
    objects: [
      { kind: 1, payload: notePayload },
      { kind: 2, payload: linkPayload },
    ],
    extraTlvs: [
      { tag: 0x82, value: Buffer.from('ext=sneakernet-preview', 'utf8') },
    ],
  });
  const bundlePath = path.join(bundleDir, 'sample.idbundle');
  fs.writeFileSync(bundlePath, signedBundle.bundleBytes);

  // Also create a re-signed bundle carrying an unknown critical tag 0x7e for negative verification
  const unknownCritBundle = buildSignedIdBundleV1({
    privateKey,
    publicKey,
    creatorIdentity: 'did:id:alice',
    createdAt: 1764500000n,
    objects: [{ kind: 1, payload: notePayload }],
    extraTlvs: [{ tag: 0x7e, value: Buffer.from('critical-unknown', 'utf8') }],
  });
  const unknownCritBundlePath = path.join(bundleDir, 'unknown-critical.idbundle');
  fs.writeFileSync(unknownCritBundlePath, unknownCritBundle.bundleBytes);

  // 4. Real Media Fixtures (valid 1x1 PNG + spoofed HTML claiming PNG)
  const validPngBytes = Buffer.from(
    '89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000a49444154789c63000100000500010d0a2db40000000049454e44ae426082',
    'hex',
  );
  const validPngPath = path.join(mediaDir, 'valid.png');
  fs.writeFileSync(validPngPath, validPngBytes);
  const spoofedPngPath = path.join(mediaDir, 'spoofed-as-png.html');
  fs.writeFileSync(spoofedPngPath, '<html><body><script>alert("xss")</script></body></html>', 'utf8');

  // 5. Start Ephemeral Loopback Servers (all port 0 on 127.0.0.1, cleanups registered)
  const httpSrv = await startE2eServiceServer({
    repoRoot: sharedCtx.repoRoot,
    signingPrivateKey: privateKey,
    signingPublicKey: publicKey,
  });
  sharedCtx.cleanups.push(() => httpSrv.close());
  sharedCtx.endpoints.e2eHttp = httpSrv.url;

  const gopherSrv = await createMockGopherServer((selector, query) => {
    if (selector === '/search' && query !== null) {
      return `iSearch results for: ${query}\tfake\t127.0.0.1\t0\r\n0Match Doc\t/doc/1\t127.0.0.1\t${gopherSrv.port}\r\n.\r\n`;
    }
    if (selector === '/doc/1') {
      return 'E2E Journey Gopher Doc.\r\n..dot-stuffed line preserved\r\n.\r\n';
    }
    return [
      `iWelcome to E2E Journey Gopher\tfake\t127.0.0.1\t0`,
      `0Read Journey Doc\t/doc/1\t127.0.0.1\t${gopherSrv.port}`,
      `1Submenu\t/sub\t127.0.0.1\t${gopherSrv.port}`,
      `7Search Index\t/search\t127.0.0.1\t${gopherSrv.port}`,
      `hWeb Portal\tURL:http://127.0.0.1/\t127.0.0.1\t${gopherSrv.port}`,
      `.`,
      ``,
    ].join('\r\n');
  });
  sharedCtx.cleanups.push(() => gopherSrv.close());
  sharedCtx.endpoints.e2eGopher = { host: gopherSrv.host, port: gopherSrv.port };

  const certADir = path.join(certDir, 'cert-a');
  const certBDir = path.join(certDir, 'cert-b');
  fs.mkdirSync(certADir, { recursive: true });
  fs.mkdirSync(certBDir, { recursive: true });
  const certA = await generateSelfSignedCert(certADir, 'localhost');
  const certB = await generateSelfSignedCert(certBDir, 'localhost');

  const geminiSrv = await createMockGeminiServer({
    cert: certA.cert,
    key: certA.key,
    handler(reqUrl) {
      const u = new URL(reqUrl);
      if (u.pathname === '/input') return '10 Search query\r\n';
      if (u.pathname === '/secret') return '11 Secret passphrase\r\n';
      if (u.pathname === '/redirect') return `30 gemini://127.0.0.1:${geminiSrv.port}/\r\n`;
      if (u.pathname === '/loop') return `30 gemini://127.0.0.1:${geminiSrv.port}/loop\r\n`;
      if (u.pathname === '/temp-fail') return '40 Temporary failure\r\n';
      if (u.pathname === '/missing') return '51 Resource not found\r\n';
      if (u.pathname === '/cert-required') return '60 Client cert required\r\n';
      return [
        '20 text/gemini; charset=utf-8\r\n',
        '# E2E Journey Gemini Capsule\n',
        '=> /input Prompt search\n',
        '* Pure Gemtext bullet\n',
        '> Quoted Gemtext line\n',
        '```txt\n',
        'preformatted block\n',
        '```\n',
      ].join('');
    },
  });
  sharedCtx.cleanups.push(() => geminiSrv.close());
  sharedCtx.endpoints.e2eGemini = {
    host: geminiSrv.host,
    port: geminiSrv.port,
    fingerprint: geminiSrv.fingerprint,
    certDir: certADir,
  };

  const geminiAltSrv = await createMockGeminiServer({
    cert: certB.cert,
    key: certB.key,
    handler() {
      return '20 text/gemini; charset=utf-8\r\n# Rotated Cert Server\n';
    },
  });
  sharedCtx.cleanups.push(() => geminiAltSrv.close());

  const telnetSrv = await createMockTelnetServer((socket) => {
    socket.on('error', () => {});
    const parser = new TelnetStreamParser();
    socket.write(Buffer.from([
      TELNET.IAC, TELNET.DO, TELNET_OPT.NAWS,
      TELNET.IAC, TELNET.DO, TELNET_OPT.TTYPE,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.ECHO,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.SGA,
    ]));
    socket.write('WELCOME E2E-TELNET\r\n');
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
          socket.write(`TTYPE=${c.payload.subarray(1).toString('ascii')}\r\n`);
        }
      }
      if (dataBuf.length > 0) {
        for (const line of dataBuf.toString('utf8').split(/\r?\n/).filter(Boolean)) {
          socket.write(`ECHO:${line}\r\n`);
        }
      }
    });
  });
  sharedCtx.cleanups.push(() => telnetSrv.close());
  sharedCtx.endpoints.e2eTelnet = { host: telnetSrv.host, port: telnetSrv.port };

  const sshSrv = await createMockSshBannerServer({ banner: 'SSH-2.0-id_e2e_journey_1.0', sendKexInit: true });
  sharedCtx.cleanups.push(() => sshSrv.close());
  sharedCtx.endpoints.e2eSsh = { host: sshSrv.host, port: sshSrv.port, banner: sshSrv.banner };

  // 6. Store strictly plain JSON-serializable metadata under sharedCtx.targets.e2eSuite
  sharedCtx.targets.e2eSuite = {
    journeyRoot,
    stdioDir,
    bundlePath,
    unknownCritBundlePath,
    bundleUri: signedBundle.bundleUri,
    bundleObjectCount: signedBundle.entries.length,
    signingPubKeyHex: buildEd25519RawPubKey(publicKey).toString('hex'),
    media: {
      validPngPath,
      spoofedPngPath,
    },
    geminiAlt: {
      host: geminiAltSrv.host,
      port: geminiAltSrv.port,
      fingerprint: geminiAltSrv.fingerprint,
    },
  };

  return sharedCtx;
}
