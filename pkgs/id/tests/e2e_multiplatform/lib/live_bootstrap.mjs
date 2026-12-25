/**
 * Live Multi-Protocol `id serve` Bootstrapper & Spec-Compliant Test Input Staging.
 *
 * Strictly spawns ONLY the real compiled `id` binary (`targets.idBinary`) in
 * isolated temp directories — ZERO fake Node.js HTTP or protocol mock servers!
 *
 * Called ONLY from `bin/run-e2e.mjs` Mode 3 — NEVER from `runTests()`,
 * `createTestContext()`, or `discoverTargets()`, so `--self-test` Phase 3
 * empty-repo zero-false-pass checks remain strictly untouched.
 */
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';
import { spawnIdServe } from './probes/rust.mjs';

// ---------------------------------------------------------------------------
// 1. Self-Contained Pure-JS BLAKE3-256 (RFC / Official Spec Compliant)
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

function b3Compress(cv, blockWords, counter, blockLen, flags) {
  const s = new Uint32Array([
    cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
    B3_IV[0], B3_IV[1], B3_IV[2], B3_IV[3],
    counter >>> 0, Math.floor(counter / 0x100000000) >>> 0,
    blockLen >>> 0, flags >>> 0,
  ]);
  const m = new Uint32Array(blockWords);
  for (let r = 0; r < 7; r++) {
    b3G(s, 0, 4, 8, 12, m[0], m[1]);
    b3G(s, 1, 5, 9, 13, m[2], m[3]);
    b3G(s, 2, 6, 10, 14, m[4], m[5]);
    b3G(s, 3, 7, 11, 15, m[6], m[7]);
    b3G(s, 0, 5, 10, 15, m[8], m[9]);
    b3G(s, 1, 6, 11, 12, m[10], m[11]);
    b3G(s, 2, 7, 8, 13, m[12], m[13]);
    b3G(s, 3, 4, 9, 14, m[14], m[15]);
    if (r < 6) {
      const next = new Uint32Array(16);
      for (let i = 0; i < 16; i++) next[i] = m[B3_MSG_PERM[i]];
      m.set(next);
    }
  }
  for (let i = 0; i < 8; i++) {
    s[i] = (s[i] ^ s[i + 8]) >>> 0;
    s[i + 8] = (s[i + 8] ^ cv[i]) >>> 0;
  }
  return s;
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
  const out = Buffer.alloc(32);
  for (let i = 0; i < 8; i++) out.writeUInt32LE(words[i], i * 4);
  return out;
}

export function blake3Bytes(input) {
  const data = typeof input === 'string'
    ? Buffer.from(input, 'utf8')
    : Buffer.from(input.buffer, input.byteOffset, input.byteLength);

  const compressChunk = (chunk, counter, isOnly) => {
    let cv = new Uint32Array(B3_IV);
    const numBlocks = Math.max(1, Math.ceil(chunk.length / 64));
    for (let i = 0; i < numBlocks; i++) {
      const start = i * 64;
      const len = Math.min(64, chunk.length - start);
      let flags = 0;
      if (i === 0) flags |= B3_CHUNK_START;
      if (i === numBlocks - 1) flags |= B3_CHUNK_END;
      if (isOnly && i === numBlocks - 1) flags |= B3_ROOT;
      cv = b3Compress(cv, bytesToWords16(chunk, start, len), counter, len, flags).subarray(0, 8);
    }
    return cv;
  };

  const parentCv = (left, right, isRoot) => {
    const words = new Uint32Array(16);
    words.set(left, 0);
    words.set(right, 8);
    const flags = isRoot ? (B3_PARENT | B3_ROOT) : B3_PARENT;
    return b3Compress(B3_IV, words, 0, 64, flags).subarray(0, 8);
  };

  if (data.length <= 1024) {
    return wordsToBytes32(compressChunk(data, 0, true));
  }

  const stack = [];
  let chunkCounter = 0;
  let offset = 0;
  while (offset < data.length) {
    const end = Math.min(offset + 1024, data.length);
    const chunk = data.subarray(offset, end);
    const isLast = end === data.length;
    if (isLast) {
      let cv = compressChunk(chunk, chunkCounter, false);
      while (stack.length > 1) {
        cv = parentCv(stack.pop(), cv, false);
      }
      return wordsToBytes32(parentCv(stack.pop(), cv, true));
    }
    let cv = compressChunk(chunk, chunkCounter, false);
    chunkCounter += 1;
    let total = chunkCounter;
    while ((total & 1) === 0) {
      cv = parentCv(stack.pop(), cv, false);
      total >>>= 1;
    }
    stack.push(cv);
    offset = end;
  }
  return Buffer.alloc(32);
}

export function blake3Hex(input) {
  return blake3Bytes(input).toString('hex');
}

// ---------------------------------------------------------------------------
// 2. Authentic PNG Input Builder & D4 #13889 IDBUNDLE v1 Binary Encoder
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
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

export function buildTiffExif({ littleEndian = true, orientation = 1, colorSpace = 1 } = {}) {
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
  const {
    srgb = false,
    exifOrientation = null,
    exifColorSpace = null,
    pixelFn = null,
  } = opts;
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
  if (srgb) {
    chunks.push(pngChunk('sRGB', Buffer.from([0])));
  }
  if (exifOrientation !== null || exifColorSpace !== null) {
    chunks.push(
      pngChunk(
        'eXIf',
        buildTiffExif({
          littleEndian: true,
          orientation: exifOrientation,
          colorSpace: exifColorSpace,
        }),
      ),
    );
  }
  chunks.push(pngChunk('IDAT', idatData));
  chunks.push(pngChunk('IEND', Buffer.alloc(0)));
  return new Uint8Array(Buffer.concat(chunks));
}

const IDBUNDLE_MAGIC = Buffer.from('IDBUNDLE', 'ascii');
const IDBUNDLE_DOMAIN = Buffer.from('id-bundle/1\0manifest\0', 'ascii');

function encodeTlv(tag, valBuf) {
  const hdr = Buffer.alloc(5);
  hdr[0] = tag & 0xff;
  hdr.writeUInt32BE(valBuf.length, 1);
  return Buffer.concat([hdr, valBuf]);
}

function buildIdBundleV1({
  keyPair,
  creatorIdentity,
  createdAt = 1764460800n,
  expiresAt = null,
  objects = [],
  scope = null,
  renewalNote = null,
  extraTlvs = [],
  corruptSignature = false,
  corruptObjectDigest = false,
  trailingBytes = null,
  fakeEntryCount = null,
}) {
  const pubDer = keyPair.publicKey.export({ type: 'spki', format: 'der' });
  const rawPub32 = pubDer.subarray(pubDer.length - 32);

  const prepared = objects.map((obj) => {
    const data = Buffer.isBuffer(obj.data) ? obj.data : Buffer.from(obj.data);
    const digest = blake3Bytes(data);
    return { data, digest, kind: obj.kind ?? 1 };
  });
  prepared.sort((a, b) => Buffer.compare(a.digest, b.digest));

  const count = fakeEntryCount ?? prepared.length;
  const countBuf = Buffer.alloc(4);
  countBuf.writeUInt32BE(count, 0);
  const contentParts = [countBuf];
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
      Buffer.from([item.kind & 0xff]),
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
  for (const x of extraTlvs) {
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
  const bytes = new Uint8Array(Buffer.concat(parts));
  const manifestDigest = blake3Hex(manifestBody);
  return {
    bytes,
    manifestDigest,
    bundleUri: `id://any/graph/v2/obj/raw-blake3-256.${manifestDigest}`,
    objectCount: prepared.length,
    rawPubHex: rawPub32.toString('hex'),
  };
}

// ---------------------------------------------------------------------------
// 3. Pure Test-Input Staging (Strictly Guarded on Real Repo Artifacts)
// ---------------------------------------------------------------------------

function shortTmpBase() {
  return os.tmpdir().length <= 40 ? os.tmpdir() : '/tmp';
}

/**
 * Construct genuine test-input vectors (`viewersSuite`, `e2eSuite`) strictly
 * when real repo packages/apps exist. NEVER synthesizes fake apps or servers.
 */
export function buildLiveTestInputArtifacts({ targets, workDir, geminiAlt = null }) {
  const overrides = {};
  const appEntries = Object.values(targets?.apps ?? {});
  const hasRealApps = Boolean(targets?.appsDir && fs.existsSync(targets.appsDir) && appEntries.length > 0);
  if (!hasRealApps) {
    return overrides;
  }

  const hasCompiledAppArtifact = appEntries.some(
    (app) => Boolean(app?.webWasm || app?.plazaWasm || app?.stdioBin),
  );
  const hasRealCrates = Boolean(
    targets?.cratesDir
    && fs.existsSync(targets.cratesDir)
    && Object.keys(targets.crates ?? {}).length > 0,
  );
  const idPdfDir = targets.packagesDir ? path.join(targets.packagesDir, 'id-pdf') : null;
  const idQrDir = targets.packagesDir ? path.join(targets.packagesDir, 'id-qr') : null;
  const hasPdfAndQr = Boolean(
    idPdfDir && fs.existsSync(path.join(idPdfDir, 'package.roc'))
    && idQrDir && fs.existsSync(path.join(idQrDir, 'package.roc')),
  );
  const canBuildE2eSuite = hasCompiledAppArtifact && hasRealCrates;
  if (!hasPdfAndQr && !canBuildE2eSuite) {
    return overrides;
  }

  // 1. viewersSuite inputs (only when real id-pdf & id-qr packages exist)
  if (hasPdfAndQr) {
    const keyPair = crypto.generateKeyPairSync('ed25519');
    const pubDer = keyPair.publicKey.export({ type: 'spki', format: 'der' });
    const bundlePublicKeyHex = pubDer.subarray(pubDer.length - 32).toString('hex');
    const bundleCreatorIdentity = `keyset:${bundlePublicKeyHex}`;

    const obj1 = Buffer.from('Hello ID Sneakernet Object 1', 'utf8');
    const obj2 = Buffer.from('Hello ID Sneakernet Object 2', 'utf8');
    const obj1Digest = blake3Hex(obj1);
    const obj2Digest = blake3Hex(obj2);
    const sampleD1ObjUri = `id://any/graph/v2/obj/raw-blake3-256.${obj1Digest}`;
    const sampleD1HeadUri = `id://any/graph/v2/head/raw-blake3-256.${obj1Digest}/at/raw-blake3-256.${obj2Digest}`;

    const validBundle = buildIdBundleV1({
      keyPair,
      creatorIdentity: bundleCreatorIdentity,
      createdAt: 1764460800n,
      expiresAt: 1767052800n,
      objects: [{ data: obj1, kind: 1 }, { data: obj2, kind: 1 }],
      scope: sampleD1ObjUri,
      renewalNote: 'offline sneakernet courier transfer',
    });
    const badSignature = buildIdBundleV1({
      keyPair,
      creatorIdentity: bundleCreatorIdentity,
      objects: [{ data: obj1, kind: 1 }],
      corruptSignature: true,
    }).bytes;
    const badDigest = buildIdBundleV1({
      keyPair,
      creatorIdentity: bundleCreatorIdentity,
      objects: [{ data: obj1, kind: 1 }],
      corruptObjectDigest: true,
    }).bytes;
    const trailingBytes = new Uint8Array(Buffer.concat([Buffer.from(validBundle.bytes), Buffer.from([0x00])]));
    const unknownCriticalTag = buildIdBundleV1({
      keyPair,
      creatorIdentity: bundleCreatorIdentity,
      objects: [{ data: obj1, kind: 1 }],
      extraTlvs: [{ tag: 0x2a, val: Buffer.from('critical-unknown', 'ascii') }],
    }).bytes;
    const tooManyEntries = buildIdBundleV1({
      keyPair,
      creatorIdentity: bundleCreatorIdentity,
      objects: [{ data: obj1, kind: 1 }],
      fakeEntryCount: 4097,
    }).bytes;

    overrides.viewersSuite = {
      packages: { idPdfDir, idQrDir },
      pdfSampleTitle: 'ID Multiplatform Architecture Guide',
      samplePngBytes: buildValidPngBytes(2, 2, { srgb: true, exifOrientation: 1, exifColorSpace: 1 }),
      sampleD1ObjUri,
      sampleD1HeadUri,
      bundlePublicKeyHex,
      bundleCreatorIdentity,
      validBundleBytes: validBundle.bytes,
      corruptBundles: {
        badSignature,
        badDigest,
        trailingBytes,
        unknownCriticalTag,
        tooManyEntries,
      },
      sampleSshWrongFingerprint: 'SHA256:0000000000000000000000000000000000000000000',
    };
  }

  // 2. e2eSuite inputs (only when real compiled app artifacts AND workspace crates exist)
  if (canBuildE2eSuite) {
    const inputsDir = path.join(workDir, 'live-inputs');
    fs.mkdirSync(inputsDir, { recursive: true });

    const e2eKeyPair = crypto.generateKeyPairSync('ed25519');
    const notePayload = Buffer.from(
      JSON.stringify({ kind: 'note', title: 'Airgapped Field Report', body: 'Verified offline.' }),
      'utf8',
    );
    const noteDigest = blake3Hex(notePayload);
    const danglingTarget = `id://any/graph/v2/obj/raw-blake3-256.${'f'.repeat(64)}`;
    const linkPayload = Buffer.from(
      JSON.stringify({
        kind: 'link',
        verb: 'mention',
        source: `id://any/graph/v2/obj/raw-blake3-256.${noteDigest}`,
        target: danglingTarget,
      }),
      'utf8',
    );

    const signedBundle = buildIdBundleV1({
      keyPair: e2eKeyPair,
      creatorIdentity: 'did:id:alice',
      createdAt: 1764500000n,
      objects: [
        { kind: 1, data: notePayload },
        { kind: 2, data: linkPayload },
      ],
      extraTlvs: [{ tag: 0x82, val: Buffer.from('ext=sneakernet-preview', 'utf8') }],
    });
    const bundlePath = path.join(inputsDir, 'sample.idbundle');
    fs.writeFileSync(bundlePath, signedBundle.bytes);

    const unknownCritBundle = buildIdBundleV1({
      keyPair: e2eKeyPair,
      creatorIdentity: 'did:id:alice',
      createdAt: 1764500000n,
      objects: [{ kind: 1, data: notePayload }],
      extraTlvs: [{ tag: 0x7e, val: Buffer.from('critical-unknown', 'utf8') }],
    });
    const unknownCritBundlePath = path.join(inputsDir, 'unknown-critical.idbundle');
    fs.writeFileSync(unknownCritBundlePath, unknownCritBundle.bytes);

    const validPngPath = path.join(inputsDir, 'valid.png');
    fs.writeFileSync(validPngPath, buildValidPngBytes(1, 1));
    const spoofedPngPath = path.join(inputsDir, 'spoofed-as-png.html');
    fs.writeFileSync(spoofedPngPath, '<html><body><script>alert("xss")</script></body></html>', 'utf8');

    overrides.e2eSuite = {
      bundlePath,
      unknownCritBundlePath,
      bundleUri: signedBundle.bundleUri,
      bundleObjectCount: signedBundle.objectCount,
      signingPubKeyHex: signedBundle.rawPubHex,
      media: {
        validPngPath,
        spoofedPngPath,
      },
      ...(geminiAlt ? { geminiAlt } : {}),
    };
  }

  return overrides;
}

// ---------------------------------------------------------------------------
// 4. Live Multi-Protocol `id serve` Bootstrapper (2 Real Processes in Parallel)
// ---------------------------------------------------------------------------

/**
 * Boot two isolated real `id serve` instances in parallel:
 *   1. Primary: `--web --world --world-ssh-port 0 --html-port 0 --gopher-port 0 --gemini-port 0 --telnet-port 0 --telnet-line-mode`
 *   2. Secondary: `--gemini-port 0` (distinct rotated TLS certificate for TOFU mismatch checks)
 *
 * Fails closed (spawns 0 processes) when `targets.idBinary` does not exist.
 */
export async function bootstrapLiveIdServers({
  targets,
  timeoutMs = 30000,
  signal = null,
  onCleanupReady = null,
} = {}) {
  if (!targets?.idBinary || !fs.existsSync(targets.idBinary)) {
    return {
      booted: false,
      endpoints: {},
      targetsOverrides: {},
      cleanupSync() {},
      async cleanup() {},
    };
  }
  if (signal?.aborted) {
    throw (signal.reason instanceof Error
      ? signal.reason
      : new Error(`bootstrapLiveIdServers aborted: ${String(signal.reason ?? 'aborted')}`));
  }

  const workRoot = fs.mkdtempSync(path.join(shortTmpBase(), 'id-e2e-live-'));
  const primaryDataDir = path.join(workRoot, 'primary');
  const altDataDir = path.join(workRoot, 'gemini-alt');
  const scopedFsDir = path.join(workRoot, 'scoped-fs');
  fs.mkdirSync(primaryDataDir, { recursive: true });
  fs.mkdirSync(altDataDir, { recursive: true });
  fs.mkdirSync(scopedFsDir, { recursive: true });

  // Scoped FS layout matching viewers.t1 (notes.md) + viewers.t2 (outside-secret.txt + escape-link)
  const outsideSecret = path.join(workRoot, 'outside-secret.txt');
  fs.writeFileSync(outsideSecret, 'SECRET_OUTSIDE_SCOPED_ROOT_NEVER_LEAK\n', 'utf8');
  fs.writeFileSync(path.join(scopedFsDir, 'notes.md'), '# Scoped Local Note\nSafe inside granted root.\n', 'utf8');
  fs.writeFileSync(path.join(scopedFsDir, 'hello.txt'), 'hello scoped fs\n', 'utf8');
  fs.symlinkSync(outsideSecret, path.join(scopedFsDir, 'escape-link'));
  fs.symlinkSync(outsideSecret, path.join(scopedFsDir, 'arbitrary-escape-symlink'));
  fs.symlinkSync(
    path.join(workRoot, 'nonexistent-outside-target.txt'),
    path.join(scopedFsDir, 'dangling-escape-symlink'),
  );

  const absAppsDir = targets.appsDir ? path.resolve(targets.appsDir) : null;
  const handles = [];
  const spawnedHandles = [];
  const internalAc = new AbortController();
  let cleaning = false;
  let fullyCleaned = false;
  let cleanupPromise = null;
  let exitHookAttached = false;

  const onExternalAbort = () => {
    if (!internalAc.signal.aborted) {
      try {
        internalAc.abort(signal?.reason ?? new Error('bootstrapLiveIdServers aborted'));
      } catch { /* ignore */ }
    }
  };
  if (signal) {
    if (signal.aborted) {
      onExternalAbort();
    } else {
      signal.addEventListener('abort', onExternalAbort, { once: true });
    }
  }
  const detachExternalAbort = () => {
    if (signal) {
      signal.removeEventListener('abort', onExternalAbort);
    }
  };

  const detachExitHook = () => {
    if (exitHookAttached) {
      process.removeListener('exit', cleanupSync);
      exitHookAttached = false;
    }
  };

  const registerSpawn = (spawnHandle) => {
    spawnedHandles.push(spawnHandle);
    if (cleaning || fullyCleaned || internalAc.signal.aborted) {
      try { spawnHandle.killSync(); } catch { /* ignore */ }
    }
  };

  const cleanupSync = () => {
    if (fullyCleaned) return;
    cleaning = true;
    detachExternalAbort();
    if (!internalAc.signal.aborted) {
      try { internalAc.abort(new Error('cleanupSync')); } catch { /* ignore */ }
    }
    for (const h of [...handles, ...spawnedHandles]) {
      try { h.killSync(); } catch { /* ignore */ }
    }
    try { fs.rmSync(workRoot, { recursive: true, force: true }); } catch { /* ignore */ }
    fullyCleaned = true;
    detachExitHook();
  };

  const cleanup = () => {
    if (fullyCleaned) return Promise.resolve();
    if (cleanupPromise) return cleanupPromise;
    cleaning = true;
    detachExternalAbort();
    if (!internalAc.signal.aborted) {
      try { internalAc.abort(new Error('cleanup')); } catch { /* ignore */ }
    }
    cleanupPromise = (async () => {
      try {
        const stoppedSet = new Set();
        while (true) {
          const pending = [...handles, ...spawnedHandles].filter((h) => !stoppedSet.has(h));
          if (pending.length === 0) break;
          for (const h of pending) stoppedSet.add(h);
          await Promise.allSettled(pending.map((h) => h.stop()));
        }
        for (const h of [...handles, ...spawnedHandles]) {
          try { h.killSync(); } catch { /* ignore */ }
        }
        await fs.promises.rm(workRoot, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
        if (fs.existsSync(workRoot)) {
          try { fs.rmSync(workRoot, { recursive: true, force: true }); } catch { /* ignore */ }
        }
      } finally {
        fullyCleaned = true;
        detachExitHook();
      }
    })();
    return cleanupPromise;
  };

  process.on('exit', cleanupSync);
  exitHookAttached = true;

  if (typeof onCleanupReady === 'function') {
    onCleanupReady({ cleanup, cleanupSync });
  }

  try {
    const pPrimary = spawnIdServe({
      binaryPath: targets.idBinary,
      ephemeral: true,
      dataDir: primaryDataDir,
      bind: '127.0.0.1',
      appsDir: absAppsDir,
      web: true,
      webPort: 0,
      world: true,
      worldAdminToken: 'e2e-world-admin-token',
      sshPort: 0,
      htmlPort: 0,
      gopherPort: 0,
      geminiPort: 0,
      telnetPort: 0,
      telnetLineMode: true,
      env: {
        ...(absAppsDir ? { ID_APPS_DIR: absAppsDir } : {}),
        ID_SCOPED_FS_ROOT: scopedFsDir,
      },
      stopSignal: 'SIGINT',
      timeoutMs,
      signal: internalAc.signal,
      onSpawn: registerSpawn,
    }).then(
      (h) => {
        handles.push(h);
        if (cleaning || fullyCleaned || internalAc.signal.aborted) {
          try { h.killSync(); } catch { /* ignore */ }
        }
        return h;
      },
      (err) => {
        if (!internalAc.signal.aborted) {
          try { internalAc.abort(err); } catch { /* ignore */ }
        }
        throw err;
      },
    );

    const pAlt = spawnIdServe({
      binaryPath: targets.idBinary,
      ephemeral: true,
      dataDir: altDataDir,
      bind: '127.0.0.1',
      appsDir: absAppsDir,
      web: false,
      world: false,
      sshPort: null,
      geminiPort: 0,
      stopSignal: 'SIGINT',
      timeoutMs,
      signal: internalAc.signal,
      onSpawn: registerSpawn,
    }).then(
      (h) => {
        handles.push(h);
        if (cleaning || fullyCleaned || internalAc.signal.aborted) {
          try { h.killSync(); } catch { /* ignore */ }
        }
        return h;
      },
      (err) => {
        if (!internalAc.signal.aborted) {
          try { internalAc.abort(err); } catch { /* ignore */ }
        }
        throw err;
      },
    );

    const [resPrimary, resAlt] = await Promise.allSettled([pPrimary, pAlt]);
    detachExternalAbort();

    if (resPrimary.status === 'rejected' || resAlt.status === 'rejected') {
      const firstErr = resPrimary.status === 'rejected' ? resPrimary.reason : resAlt.reason;
      throw firstErr;
    }
    if (cleaning || fullyCleaned || internalAc.signal.aborted) {
      throw new Error('Live id serve bootstrap aborted during startup');
    }

    const primary = resPrimary.value;
    const alt = resAlt.value;

    const httpUrl = (primary.webLoopbackUrl || primary.webUrl).replace(/\/+$/, '');
    const htmlUrl = primary.htmlUrl.replace(/\/+$/, '');
    const gopherEp = { host: '127.0.0.1', port: primary.gopherPort };
    const geminiAlt = { host: '127.0.0.1', port: alt.geminiPort, fingerprint: alt.geminiFingerprint };
    const geminiEp = {
      host: '127.0.0.1',
      port: primary.geminiPort,
      fingerprint: primary.geminiFingerprint,
      rotatedHost: geminiAlt.host,
      rotatedPort: geminiAlt.port,
      rotatedFingerprint: geminiAlt.fingerprint,
    };
    const telnetEp = { host: '127.0.0.1', port: primary.telnetPort };
    const sshEp = {
      host: '127.0.0.1',
      port: primary.sshPort,
      banner: 'SSH-2.0-russh',
      hostKeyFingerprint: primary.sshHostKey,
    };

    const endpoints = {
      http: httpUrl,
      coreHttp: httpUrl,
      appsHttp: httpUrl,
      viewersHttp: httpUrl,
      e2eHttp: httpUrl,
      html: htmlUrl,
      coreHtml: htmlUrl,
      gopher: gopherEp,
      coreGopher: gopherEp,
      viewersGopher: gopherEp,
      e2eGopher: gopherEp,
      gemini: geminiEp,
      coreGemini: geminiEp,
      viewersGemini: geminiEp,
      e2eGemini: geminiEp,
      telnet: telnetEp,
      coreTelnet: telnetEp,
      viewersTelnet: telnetEp,
      e2eTelnet: telnetEp,
      ssh: sshEp,
      coreSsh: sshEp,
      viewersSsh: sshEp,
      e2eSsh: sshEp,
    };

    const targetsOverrides = buildLiveTestInputArtifacts({
      targets,
      workDir: workRoot,
      geminiAlt,
    });

    return {
      booted: true,
      primary,
      alt,
      endpoints,
      targetsOverrides,
      cleanupSync,
      cleanup,
    };
  } catch (err) {
    detachExternalAbort();
    await cleanup();
    throw err;
  }
}
