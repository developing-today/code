// Zero-dependency, register-unrolled, allocation-free BLAKE3 (hash mode, 32-byte output).
// Works identically in Cloudflare Workers (workerd), Node.js, and browsers.
//
// Reference: BLAKE3 specification (64-byte blocks, 1024-byte chunks, binary CV tree).
// Keeps all 16 state words and 16 message words in local 32-bit integer scalars across
// all 7 rounds to avoid typed-array indexing and heap allocations on the hot path.

const IV0 = 0x6a09e667 | 0;
const IV1 = 0xbb67ae85 | 0;
const IV2 = 0x3c6ef372 | 0;
const IV3 = 0xa54ff53a | 0;
const IV4 = 0x510e527f | 0;
const IV5 = 0x9b05688c | 0;
const IV6 = 0x1f83d9ab | 0;
const IV7 = 0x5be0cd19 | 0;

const CHUNK_START = 1;
const CHUNK_END = 2;
const PARENT = 4;
const ROOT = 8;

const BLOCK_LEN = 64;
const CHUNK_LEN = 1024;
const MAX_STACK_DEPTH = 54; // Exact for up to 2^54 * 1024 bytes (> JS MAX_SAFE_INTEGER)

const IS_LE = new Uint8Array(new Uint32Array([1]).buffer)[0] === 1;
const HEX = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, "0"));

// Reusable scratch buffers for synchronous calls (safe: no re-entrant callbacks).
const BLOCK_WORDS = new Int32Array(16);
const ONE_SHOT_STACK = new Int32Array(MAX_STACK_DEPTH * 8);
const ONE_SHOT_CV = new Int32Array(8);
const DIGEST_WORDS = new Int32Array(8);

function requireBytes(data) {
  if (!(data instanceof Uint8Array)) throw new Error("Expected binary content");
}

function loadPartialBlockWords(bytes, offset, len) {
  BLOCK_WORDS.fill(0);
  const fullWords = len >>> 2;
  let off = offset;
  for (let i = 0; i < fullWords; i++, off += 4) {
    BLOCK_WORDS[i] =
      bytes[off] |
      (bytes[off + 1] << 8) |
      (bytes[off + 2] << 16) |
      (bytes[off + 3] << 24);
  }
  const rem = len & 3;
  if (rem > 0) {
    let w = bytes[off];
    if (rem > 1) w |= bytes[off + 1] << 8;
    if (rem > 2) w |= bytes[off + 2] << 16;
    BLOCK_WORDS[fullWords] = w;
  }
  return BLOCK_WORDS;
}

function wordsToBytes32(words, out) {
  for (let i = 0; i < 8; i++) {
    const w = words[i];
    const j = i * 4;
    out[j] = w & 0xff;
    out[j + 1] = (w >>> 8) & 0xff;
    out[j + 2] = (w >>> 16) & 0xff;
    out[j + 3] = (w >>> 24) & 0xff;
  }
  return out;
}

function wordsToHex64(words) {
  let out = "";
  for (let i = 0; i < 8; i++) {
    const w = words[i];
    out +=
      HEX[w & 0xff] +
      HEX[(w >>> 8) & 0xff] +
      HEX[(w >>> 16) & 0xff] +
      HEX[(w >>> 24) & 0xff];
  }
  return out;
}

function compressBlock(
  cv0, cv1, cv2, cv3, cv4, cv5, cv6, cv7,
  m0, m1, m2, m3, m4, m5, m6, m7,
  m8, m9, m10, m11, m12, m13, m14, m15,
  cntLo, cntHi, blockLen, flags,
  out, outOff,
) {
  let s0 = cv0 | 0;
  let s1 = cv1 | 0;
  let s2 = cv2 | 0;
  let s3 = cv3 | 0;
  let s4 = cv4 | 0;
  let s5 = cv5 | 0;
  let s6 = cv6 | 0;
  let s7 = cv7 | 0;
  let s8 = IV0;
  let s9 = IV1;
  let s10 = IV2;
  let s11 = IV3;
  let s12 = cntLo | 0;
  let s13 = cntHi | 0;
  let s14 = blockLen | 0;
  let s15 = flags | 0;
  let t = 0;

  for (let r = 0; r < 7; r++) {
    // Column 0
    s0 = (s0 + s4 + m0) | 0; t = s12 ^ s0; s12 = (t >>> 16) | (t << 16); s8 = (s8 + s12) | 0; t = s4 ^ s8; s4 = (t >>> 12) | (t << 20);
    s0 = (s0 + s4 + m1) | 0; t = s12 ^ s0; s12 = (t >>> 8) | (t << 24); s8 = (s8 + s12) | 0; t = s4 ^ s8; s4 = (t >>> 7) | (t << 25);
    // Column 1
    s1 = (s1 + s5 + m2) | 0; t = s13 ^ s1; s13 = (t >>> 16) | (t << 16); s9 = (s9 + s13) | 0; t = s5 ^ s9; s5 = (t >>> 12) | (t << 20);
    s1 = (s1 + s5 + m3) | 0; t = s13 ^ s1; s13 = (t >>> 8) | (t << 24); s9 = (s9 + s13) | 0; t = s5 ^ s9; s5 = (t >>> 7) | (t << 25);
    // Column 2
    s2 = (s2 + s6 + m4) | 0; t = s14 ^ s2; s14 = (t >>> 16) | (t << 16); s10 = (s10 + s14) | 0; t = s6 ^ s10; s6 = (t >>> 12) | (t << 20);
    s2 = (s2 + s6 + m5) | 0; t = s14 ^ s2; s14 = (t >>> 8) | (t << 24); s10 = (s10 + s14) | 0; t = s6 ^ s10; s6 = (t >>> 7) | (t << 25);
    // Column 3
    s3 = (s3 + s7 + m6) | 0; t = s15 ^ s3; s15 = (t >>> 16) | (t << 16); s11 = (s11 + s15) | 0; t = s7 ^ s11; s7 = (t >>> 12) | (t << 20);
    s3 = (s3 + s7 + m7) | 0; t = s15 ^ s3; s15 = (t >>> 8) | (t << 24); s11 = (s11 + s15) | 0; t = s7 ^ s11; s7 = (t >>> 7) | (t << 25);
    // Diagonal 0
    s0 = (s0 + s5 + m8) | 0; t = s15 ^ s0; s15 = (t >>> 16) | (t << 16); s10 = (s10 + s15) | 0; t = s5 ^ s10; s5 = (t >>> 12) | (t << 20);
    s0 = (s0 + s5 + m9) | 0; t = s15 ^ s0; s15 = (t >>> 8) | (t << 24); s10 = (s10 + s15) | 0; t = s5 ^ s10; s5 = (t >>> 7) | (t << 25);
    // Diagonal 1
    s1 = (s1 + s6 + m10) | 0; t = s12 ^ s1; s12 = (t >>> 16) | (t << 16); s11 = (s11 + s12) | 0; t = s6 ^ s11; s6 = (t >>> 12) | (t << 20);
    s1 = (s1 + s6 + m11) | 0; t = s12 ^ s1; s12 = (t >>> 8) | (t << 24); s11 = (s11 + s12) | 0; t = s6 ^ s11; s6 = (t >>> 7) | (t << 25);
    // Diagonal 2
    s2 = (s2 + s7 + m12) | 0; t = s13 ^ s2; s13 = (t >>> 16) | (t << 16); s8 = (s8 + s13) | 0; t = s7 ^ s8; s7 = (t >>> 12) | (t << 20);
    s2 = (s2 + s7 + m13) | 0; t = s13 ^ s2; s13 = (t >>> 8) | (t << 24); s8 = (s8 + s13) | 0; t = s7 ^ s8; s7 = (t >>> 7) | (t << 25);
    // Diagonal 3
    s3 = (s3 + s4 + m14) | 0; t = s14 ^ s3; s14 = (t >>> 16) | (t << 16); s9 = (s9 + s14) | 0; t = s4 ^ s9; s4 = (t >>> 12) | (t << 20);
    s3 = (s3 + s4 + m15) | 0; t = s14 ^ s3; s14 = (t >>> 8) | (t << 24); s9 = (s9 + s14) | 0; t = s4 ^ s9; s4 = (t >>> 7) | (t << 25);

    if (r < 6) {
      const n0 = m2, n1 = m6, n2 = m3, n3 = m10;
      const n4 = m7, n5 = m0, n6 = m4, n7 = m13;
      const n8 = m1, n9 = m11, n10 = m12, n11 = m5;
      const n12 = m9, n13 = m14, n14 = m15, n15 = m8;
      m0 = n0; m1 = n1; m2 = n2; m3 = n3;
      m4 = n4; m5 = n5; m6 = n6; m7 = n7;
      m8 = n8; m9 = n9; m10 = n10; m11 = n11;
      m12 = n12; m13 = n13; m14 = n14; m15 = n15;
    }
  }

  out[outOff] = s0 ^ s8;
  out[outOff + 1] = s1 ^ s9;
  out[outOff + 2] = s2 ^ s10;
  out[outOff + 3] = s3 ^ s11;
  out[outOff + 4] = s4 ^ s12;
  out[outOff + 5] = s5 ^ s13;
  out[outOff + 6] = s6 ^ s14;
  out[outOff + 7] = s7 ^ s15;
}

function compressChunk(bytes, offset, len, counter, extraFlags, out, outOff) {
  let cv0 = IV0;
  let cv1 = IV1;
  let cv2 = IV2;
  let cv3 = IV3;
  let cv4 = IV4;
  let cv5 = IV5;
  let cv6 = IV6;
  let cv7 = IV7;
  const cntLo = counter | 0;
  const cntHi = Math.floor(counter / 0x100000000) | 0;

  if (len === 0) {
    compressBlock(
      cv0, cv1, cv2, cv3, cv4, cv5, cv6, cv7,
      0, 0, 0, 0, 0, 0, 0, 0,
      0, 0, 0, 0, 0, 0, 0, 0,
      cntLo, cntHi, 0, CHUNK_START | CHUNK_END | extraFlags,
      out, outOff,
    );
    return;
  }

  const end = offset + len;
  const canDirect = IS_LE && ((bytes.byteOffset + offset) & 3) === 0;
  const words = canDirect
    ? new Int32Array(bytes.buffer, bytes.byteOffset + offset, len >>> 2)
    : null;
  let pos = offset;
  let wOff = 0;
  let blockFlags = CHUNK_START;

  for (;;) {
    const remaining = end - pos;
    const isLast = remaining <= BLOCK_LEN;
    const blockLen = isLast ? remaining : BLOCK_LEN;
    const flags = isLast ? (blockFlags | CHUNK_END | extraFlags) : blockFlags;
    const dst = isLast ? out : DIGEST_WORDS;
    const dstOff = isLast ? outOff : 0;

    if (canDirect && blockLen === BLOCK_LEN) {
      compressBlock(
        cv0, cv1, cv2, cv3, cv4, cv5, cv6, cv7,
        words[wOff], words[wOff + 1], words[wOff + 2], words[wOff + 3],
        words[wOff + 4], words[wOff + 5], words[wOff + 6], words[wOff + 7],
        words[wOff + 8], words[wOff + 9], words[wOff + 10], words[wOff + 11],
        words[wOff + 12], words[wOff + 13], words[wOff + 14], words[wOff + 15],
        cntLo, cntHi, BLOCK_LEN, flags,
        dst, dstOff,
      );
      wOff += 16;
    } else {
      const m = loadPartialBlockWords(bytes, pos, blockLen);
      compressBlock(
        cv0, cv1, cv2, cv3, cv4, cv5, cv6, cv7,
        m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7],
        m[8], m[9], m[10], m[11], m[12], m[13], m[14], m[15],
        cntLo, cntHi, blockLen, flags,
        dst, dstOff,
      );
    }

    if (isLast) return;
    cv0 = DIGEST_WORDS[0];
    cv1 = DIGEST_WORDS[1];
    cv2 = DIGEST_WORDS[2];
    cv3 = DIGEST_WORDS[3];
    cv4 = DIGEST_WORDS[4];
    cv5 = DIGEST_WORDS[5];
    cv6 = DIGEST_WORDS[6];
    cv7 = DIGEST_WORDS[7];
    pos += BLOCK_LEN;
    blockFlags = 0;
  }
}

function compressParent(left, leftOff, right, rightOff, flags, out, outOff) {
  compressBlock(
    IV0, IV1, IV2, IV3, IV4, IV5, IV6, IV7,
    left[leftOff], left[leftOff + 1], left[leftOff + 2], left[leftOff + 3],
    left[leftOff + 4], left[leftOff + 5], left[leftOff + 6], left[leftOff + 7],
    right[rightOff], right[rightOff + 1], right[rightOff + 2], right[rightOff + 3],
    right[rightOff + 4], right[rightOff + 5], right[rightOff + 6], right[rightOff + 7],
    0, 0, BLOCK_LEN, PARENT | flags,
    out, outOff,
  );
}

function computeOneShotWords(bytes) {
  requireBytes(bytes);
  const len = bytes.length;
  if (len <= CHUNK_LEN) {
    compressChunk(bytes, 0, len, 0, ROOT, ONE_SHOT_CV, 0);
    return ONE_SHOT_CV;
  }

  const fullChunks = Math.floor((len - 1) / CHUNK_LEN);
  let stackDepth = 0;
  for (let i = 0; i < fullChunks; i++) {
    compressChunk(bytes, i * CHUNK_LEN, CHUNK_LEN, i, 0, ONE_SHOT_CV, 0);
    let total = i + 1;
    while ((total & 1) === 0) {
      stackDepth--;
      compressParent(ONE_SHOT_STACK, stackDepth * 8, ONE_SHOT_CV, 0, 0, ONE_SHOT_CV, 0);
      total = Math.floor(total / 2);
    }
    const dst = stackDepth * 8;
    for (let k = 0; k < 8; k++) ONE_SHOT_STACK[dst + k] = ONE_SHOT_CV[k];
    stackDepth++;
  }

  const lastOff = fullChunks * CHUNK_LEN;
  compressChunk(bytes, lastOff, len - lastOff, fullChunks, 0, ONE_SHOT_CV, 0);
  while (stackDepth > 0) {
    stackDepth--;
    const flags = stackDepth === 0 ? ROOT : 0;
    compressParent(ONE_SHOT_STACK, stackDepth * 8, ONE_SHOT_CV, 0, flags, ONE_SHOT_CV, 0);
  }
  return ONE_SHOT_CV;
}

/** One-shot BLAKE3-256 returning a fresh 32-byte Uint8Array. */
export function blake3(bytes) {
  return wordsToBytes32(computeOneShotWords(bytes), new Uint8Array(32));
}

/** One-shot BLAKE3-256 returning a 64-character lowercase hex string. */
export function blake3Hex(bytes) {
  return wordsToHex64(computeOneShotWords(bytes));
}

/** Streaming BLAKE3-256 hasher with non-destructive digest()/finalize()/digestHex(). */
export class Blake3Hasher {
  constructor() {
    this._cvStack = new Int32Array(MAX_STACK_DEPTH * 8);
    this._stackDepth = 0;
    this._chunkBuf = new Uint8Array(CHUNK_LEN);
    this._chunkLen = 0;
    this._chunkCounter = 0;
    this._total = 0;
    this._tmpCv = new Int32Array(8);
  }

  get length() {
    return this._total;
  }

  update(data) {
    requireBytes(data);
    const len = data.length;
    if (len === 0) return this;
    let offset = 0;

    // A full buffered chunk is only known to be non-final once more bytes arrive.
    if (this._chunkLen === CHUNK_LEN) {
      this._pushChunk(this._chunkBuf, 0);
      this._chunkLen = 0;
    }

    if (this._chunkLen > 0) {
      const take = Math.min(CHUNK_LEN - this._chunkLen, len);
      this._chunkBuf.set(data.subarray(0, take), this._chunkLen);
      this._chunkLen += take;
      offset = take;
      if (this._chunkLen === CHUNK_LEN && offset < len) {
        this._pushChunk(this._chunkBuf, 0);
        this._chunkLen = 0;
      }
    }

    // Strictly '>' ensures the final chunk (1..1024 bytes) stays buffered for CHUNK_END/ROOT.
    while (len - offset > CHUNK_LEN) {
      this._pushChunk(data, offset);
      offset += CHUNK_LEN;
    }

    if (offset < len) {
      const rem = len - offset;
      this._chunkBuf.set(data.subarray(offset), this._chunkLen);
      this._chunkLen += rem;
    }

    this._total += len;
    return this;
  }

  _pushChunk(bytes, offset) {
    const cv = this._tmpCv;
    const stack = this._cvStack;
    compressChunk(bytes, offset, CHUNK_LEN, this._chunkCounter, 0, cv, 0);
    this._chunkCounter += 1;
    let total = this._chunkCounter;
    while ((total & 1) === 0) {
      this._stackDepth--;
      compressParent(stack, this._stackDepth * 8, cv, 0, 0, cv, 0);
      total = Math.floor(total / 2);
    }
    const dst = this._stackDepth * 8;
    for (let k = 0; k < 8; k++) stack[dst + k] = cv[k];
    this._stackDepth++;
  }

  _computeFinalWords() {
    const cv = this._tmpCv;
    const depth = this._stackDepth;
    if (depth === 0) {
      compressChunk(this._chunkBuf, 0, this._chunkLen, this._chunkCounter, ROOT, cv, 0);
      return cv;
    }
    compressChunk(this._chunkBuf, 0, this._chunkLen, this._chunkCounter, 0, cv, 0);
    const stack = this._cvStack;
    for (let i = depth - 1; i >= 0; i--) {
      compressParent(stack, i * 8, cv, 0, i === 0 ? ROOT : 0, cv, 0);
    }
    return cv;
  }

  digest() {
    return wordsToBytes32(this._computeFinalWords(), new Uint8Array(32));
  }

  finalize() {
    return this.digest();
  }

  digestHex() {
    return wordsToHex64(this._computeFinalWords());
  }
}

export function createBlake3() {
  return new Blake3Hasher();
}
