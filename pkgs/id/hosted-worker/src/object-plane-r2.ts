// R2 implementation of the object-plane adapter contract
// (object-plane.ts; component F slice 2, issue #12804; streaming
// multipart and server byte-range extensions).
//
// Key layout (partition isolation: a bucket is a partition
// container, never a mixing point -- #9136 alignment):
//   staging/<jurisdiction>/<tier>/<stagingId>          staged bytes
//   staging/<jurisdiction>/<tier>/<stagingId>.receipt.json
//                                                     staging receipt sidecar
//   objects/<jurisdiction>/<tier>/<contentId>         published bytes
// The adapter is bound to ONE partition at construction; every key
// it touches carries that partition's prefix, and capabilities for
// any other partition are refused before any backend call.
//
// Binding notes: the package carries no workers-types dependency,
// so this adapter uses structural Cloudflare R2 types layered over
// routing.ts R2BucketLike (optional createMultipartUpload,
// resumeMultipartUpload, and get(..., { range })). Multipart uploads
// NEVER publish by blind completion: publish() hashes every streamed
// part and aborts the multipart upload before complete() on any size
// or SHA-256 mismatch. Range reads honor server-side R2 slicing when
// the bucket returns `range` (verifying range metadata and exact byte
// length only, pending Bao outboard sidecars #22901/#23062), and fall
// back to SHA-256-verified full-object slicing for legacy mocks.

import { FailClosed, type R2BucketLike } from "./routing.ts";
import { parseContentId } from "./references.ts";
import {
  mintReadCapability,
  sha256Hex,
  verifyReadCapability,
  type AdapterCapabilityMatrix,
  type DeleteAuditSink,
  type DeleteFence,
  type ObjectHead,
  type ObjectPlaneAdapter,
  type ObjectReadCapability,
  type Partition,
  type ReadResult,
  type StagingReceipt,
  type VerifyExpectation,
} from "./object-plane.ts";

export const R2_MIN_PART_BYTES = 5 * 1024 * 1024;
export const R2_MAX_PART_BYTES = 5 * 1024 * 1024 * 1024;
export const R2_DEFAULT_PART_BYTES = 8 * 1024 * 1024;
export const R2_MAX_PARTS = 10_000;
export const R2_STAGING_TTL_SECONDS = 24 * 60 * 60;

export type R2RangeLike = { offset?: number; length?: number } | { suffix: number };
export interface R2GetOptionsLike { range?: R2RangeLike }
export interface R2ObjectBodyLike { body: ReadableStream; size: number; range?: R2RangeLike; etag?: string }
export interface R2UploadedPartLike { partNumber: number; etag: string }
export interface R2CopyObjectOptionsLike { ifMatch?: string; customMetadata?: Record<string, string> }
export interface R2CopyObjectResultLike { etag?: string; size?: number }
export interface R2MultipartUploadLike {
  readonly key: string;
  readonly uploadId: string;
  uploadPart(partNumber: number, value: ReadableStream | ArrayBuffer | ArrayBufferView | string | Blob): Promise<R2UploadedPartLike>;
  copyPart?(partNumber: number, sourceKey: string, range?: { offset: number; length: number }): Promise<R2UploadedPartLike>;
  abort(): Promise<void>;
  complete(uploadedParts: R2UploadedPartLike[]): Promise<unknown>;
}
export interface R2MultipartOptionsLike { customMetadata?: Record<string, string> }
export interface R2ListableBucket extends R2BucketLike {
  list(options: { prefix: string; cursor?: string }): Promise<{ objects: { key: string }[]; truncated: boolean; cursor?: string }>;
  get(key: string, options?: R2GetOptionsLike): Promise<R2ObjectBodyLike | null>;
  createMultipartUpload?(key: string, options?: R2MultipartOptionsLike): Promise<R2MultipartUploadLike>;
  resumeMultipartUpload?(key: string, uploadId: string): R2MultipartUploadLike;
  copyObject?(sourceKey: string, destinationKey: string, options?: R2CopyObjectOptionsLike): Promise<R2CopyObjectResultLike | null>;
}

export interface R2AdapterReplica {
  bucket: R2BucketLike;
}

export interface ReadStreamResult {
  body: ReadableStream<Uint8Array>;
  head: ObjectHead;
}

export interface R2ObjectPlaneAdapterOpts {
  /** Primary bucket: staging and publication live here. */
  bucket: R2ListableBucket;
  /** Read/fallback replicas (placement movement targets). Reads
   *  try the primary first, then these in order; deletes fan out
   *  to every store. */
  replicas?: R2AdapterReplica[];
  partition: Partition;
  /** HMAC key binding read capabilities (see mintReadCapability).
   *  Must be non-empty; the adapter refuses to construct without
   *  one because capability verification would be vacuous. */
  capabilityKey: Uint8Array;
  /** Abandoned-staging horizon in seconds. Recorded in the matrix;
   *  enforced by reapStaging callers (GC/lifecycle), not by reads. */
  stagingTtlSeconds?: number;
  /** Where delete audit events go (slice #12806 owns durable audit
   *  storage; default is a no-op). */
  audit?: DeleteAuditSink;
  newId?: () => string;
  partSizeBytes?: number;
  maxParts?: number;
}

export const R2_CAPABILITY_MATRIX: AdapterCapabilityMatrix = {
  provider: "r2",
  conditionalWrite: "none",
  rangeReads: "server",
  multipart: { supported: true, maxPartBytes: R2_MAX_PART_BYTES, maxParts: R2_MAX_PARTS },
  replicaClasses: ["standard"],
  cdnEligible: false,
  readAfterWrite: true,
  stagingTtlSeconds: R2_STAGING_TTL_SECONDS,
  notes: [
    "Multipart uploads stream fixed-size parts in bounded memory using native crypto.DigestStream('SHA-256') when available (falling back to native runtime crypto or optimized pure-TS Sha256); publish() and putPublishedStream() verify SHA-256 and size across all streamed parts and call abort() before complete() on any mismatch.",
    "Staging receipts live in .receipt.json sidecars (with optional HMAC+etag binding for single-pass conditional copyObject promotion when supported by the binding); unknown-hash streaming uploads stage to tmp_<id> and promote via server-side copyObject/copyPart or bounded-memory range copy once finalized.",
    "Server-side byte-range reads forward R2GetOptions { range: { offset, length } } and verify returned range metadata and exact byte length only (cannot verify full-object SHA-256 without reading the whole object, pending Bao outboard sidecars #22901/#23062); full-object reads and legacy non-range fallback reads verify SHA-256 against the content ID.",
    "Head sizes are advisory; full-object reads and legacy non-range fallback reads verify bytes against the content ID on every serve.",
  ],
};

const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder();
const STAGING_ID_RE = /^stg_[0-9a-f]{64}$/;
const TMP_STAGING_ID_RE = /^tmp_[0-9a-zA-Z_-]+$/;
const HEX64_RE = /^[0-9a-f]{64}$/;
const STAGING_RECEIPT_MAC_VERSION = "stgrcpt/v1";
const SHA256_K = new Int32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
]);

function bytesToHex(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i++) out += bytes[i].toString(16).padStart(2, "0");
  return out;
}

/** Zero-dependency pure-TS incremental SHA-256 fallback (Web typed arrays only; zero node:* imports). */
export class Sha256 {
  private state = new Int32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19]);
  private block = new Uint8Array(64);
  private blockLen = 0;
  private totalBytes = 0;
  private w = new Int32Array(64);
  private finalized = false;

  update(chunk: Uint8Array): this {
    if (this.finalized) throw new Error("Sha256 instance already finalized");
    const len = chunk.length;
    if (len === 0) return this;
    this.totalBytes += len;
    let off = 0;
    if (this.blockLen > 0) {
      const need = 64 - this.blockLen;
      if (len < need) { this.block.set(chunk, this.blockLen); this.blockLen += len; return this; }
      this.block.set(chunk.subarray(0, need), this.blockLen);
      this.compress(this.block, 0);
      this.blockLen = 0;
      off = need;
    }
    while (off + 64 <= len) {
      this.compress(chunk, off);
      off += 64;
    }
    if (off < len) {
      this.block.set(chunk.subarray(off), 0);
      this.blockLen = len - off;
    }
    return this;
  }

  digest(): Uint8Array {
    if (this.finalized) throw new Error("Sha256 instance already finalized");
    this.finalized = true;
    const pad = new Uint8Array(this.blockLen < 56 ? 64 : 128);
    pad.set(this.block.subarray(0, this.blockLen), 0);
    pad[this.blockLen] = 0x80;
    const view = new DataView(pad.buffer);
    view.setUint32(pad.length - 8, Math.floor(this.totalBytes / 0x20000000), false);
    view.setUint32(pad.length - 4, (this.totalBytes * 8) >>> 0, false);
    this.compress(pad, 0);
    if (pad.length === 128) this.compress(pad, 64);
    const out = new Uint8Array(32);
    const outView = new DataView(out.buffer);
    for (let i = 0; i < 8; i++) outView.setUint32(i * 4, this.state[i] >>> 0, false);
    return out;
  }

  digestHex(): string {
    return bytesToHex(this.digest());
  }

  private compress(data: Uint8Array, offset: number): void {
    const w = this.w;
    const k = SHA256_K;
    for (let i = 0; i < 16; i++) {
      const j = offset + (i << 2);
      w[i] = (data[j] << 24) | (data[j + 1] << 16) | (data[j + 2] << 8) | data[j + 3];
    }
    for (let i = 16; i < 64; i++) {
      const w15 = w[i - 15];
      const w2 = w[i - 2];
      const g0 = ((w15 >>> 7) | (w15 << 25)) ^ ((w15 >>> 18) | (w15 << 14)) ^ (w15 >>> 3);
      const g1 = ((w2 >>> 17) | (w2 << 15)) ^ ((w2 >>> 19) | (w2 << 13)) ^ (w2 >>> 10);
      w[i] = (w[i - 16] + g0 + w[i - 7] + g1) | 0;
    }
    const st = this.state;
    let a = st[0], b = st[1], c = st[2], d = st[3], e = st[4], f = st[5], g = st[6], h = st[7];
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + k[i] + w[i]) | 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) | 0;
      h = g; g = f; f = e; e = (d + temp1) | 0; d = c; c = b; b = a; a = (temp1 + temp2) | 0;
    }
    st[0] = (st[0] + a) | 0; st[1] = (st[1] + b) | 0; st[2] = (st[2] + c) | 0; st[3] = (st[3] + d) | 0;
    st[4] = (st[4] + e) | 0; st[5] = (st[5] + f) | 0; st[6] = (st[6] + g) | 0; st[7] = (st[7] + h) | 0;
  }
}

export type Sha256BackendKind = "digest-stream" | "node-builtin" | "pure-ts";

export interface IncrementalSha256 {
  readonly backend: Sha256BackendKind;
  update(chunk: Uint8Array): void | Promise<void>;
  digestHex(): Promise<string>;
  abort(reason?: unknown): Promise<void>;
}

interface DigestStreamLike extends WritableStream<BufferSource> {
  readonly digest: Promise<ArrayBuffer>;
}

type DigestStreamCtor = new (algorithm: string) => DigestStreamLike;

interface NodeCryptoHashLike {
  update(chunk: Uint8Array): unknown;
  digest(encoding: "hex"): string;
}

function getDigestStreamCtor(): DigestStreamCtor | null {
  const ctor = (globalThis.crypto as unknown as { DigestStream?: unknown } | undefined)?.DigestStream;
  return typeof ctor === "function" ? (ctor as DigestStreamCtor) : null;
}

let cachedNodeCreateHash: ((alg: string) => NodeCryptoHashLike) | null | undefined;
function getNodeCreateHash(): ((alg: string) => NodeCryptoHashLike) | null {
  if (cachedNodeCreateHash !== undefined) return cachedNodeCreateHash;
  try {
    const proc = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
    const mod = typeof proc?.getBuiltinModule === "function" ? proc.getBuiltinModule("node:crypto") : null;
    const fn = (mod as { createHash?: unknown } | null)?.createHash;
    cachedNodeCreateHash = typeof fn === "function" ? (fn as (alg: string) => NodeCryptoHashLike) : null;
  } catch {
    cachedNodeCreateHash = null;
  }
  return cachedNodeCreateHash;
}

/** Create a streaming SHA-256 hasher preferring native Cloudflare Workers
 *  `crypto.DigestStream("SHA-256")`, then runtime-builtin native crypto
 *  (zero static `node:*` imports), and finally the optimized pure-TS fallback. */
export function createIncrementalSha256(
  opts?: { backend?: "auto" | Sha256BackendKind },
): IncrementalSha256 {
  const mode = opts?.backend ?? "auto";
  if (mode === "auto" || mode === "digest-stream") {
    const DigestStreamCtor = getDigestStreamCtor();
    if (DigestStreamCtor) {
      const ds = new DigestStreamCtor("SHA-256");
      // Attach a noop handler so aborting before close() never triggers an unhandled rejection.
      ds.digest.catch(() => {});
      const writer = ds.getWriter();
      let closed = false;
      return {
        backend: "digest-stream",
        update(chunk: Uint8Array) {
          if (closed) throw new Error("Sha256 instance already finalized");
          if (chunk.length === 0) return;
          return writer.write(chunk as BufferSource);
        },
        async digestHex(): Promise<string> {
          if (closed) throw new Error("Sha256 instance already finalized");
          closed = true;
          try {
            await writer.close();
            return bytesToHex(new Uint8Array(await ds.digest));
          } finally {
            writer.releaseLock();
          }
        },
        async abort(reason?: unknown): Promise<void> {
          if (closed) return;
          closed = true;
          try {
            await writer.abort(reason).catch(() => {});
          } finally {
            writer.releaseLock();
          }
        },
      };
    }
    if (mode === "digest-stream") {
      throw new FailClosed(501, "digest_stream_unsupported", "crypto.DigestStream is not available in this runtime");
    }
  }
  if (mode === "auto" || mode === "node-builtin") {
    const createHash = getNodeCreateHash();
    if (createHash) {
      const hash = createHash("sha256");
      let closed = false;
      return {
        backend: "node-builtin",
        update(chunk: Uint8Array) {
          if (closed) throw new Error("Sha256 instance already finalized");
          if (chunk.length > 0) hash.update(chunk);
        },
        async digestHex(): Promise<string> {
          if (closed) throw new Error("Sha256 instance already finalized");
          closed = true;
          return hash.digest("hex");
        },
        async abort(): Promise<void> {
          closed = true;
        },
      };
    }
    if (mode === "node-builtin") {
      throw new FailClosed(501, "node_crypto_unsupported", "native node:crypto builtin is not available in this runtime");
    }
  }
  const fallback = new Sha256();
  let closed = false;
  return {
    backend: "pure-ts",
    update(chunk: Uint8Array) {
      if (closed) throw new Error("Sha256 instance already finalized");
      fallback.update(chunk);
    },
    async digestHex(): Promise<string> {
      if (closed) throw new Error("Sha256 instance already finalized");
      closed = true;
      return fallback.digestHex();
    },
    async abort(): Promise<void> {
      closed = true;
    },
  };
}

function extractEtag(res: unknown): string | undefined {
  const etag = (res as { etag?: unknown } | null | undefined)?.etag;
  return typeof etag === "string" && etag.length > 0 ? etag : undefined;
}

function stagingReceiptBinding(
  partition: Partition,
  stagingId: string,
  sha256: string,
  sizeBytes: number,
  etag: string,
): string {
  return [
    STAGING_RECEIPT_MAC_VERSION,
    partition.jurisdiction,
    partition.tier,
    stagingId,
    sha256,
    String(sizeBytes),
    etag,
  ].join("|");
}

function importHmacKey(key: Uint8Array): Promise<CryptoKey> {
  return crypto.subtle.importKey(
    "raw",
    key as BufferSource,
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
}

async function hmacSha256HexWithKey(cryptoKey: CryptoKey, message: string): Promise<string> {
  const sig = await crypto.subtle.sign("HMAC", cryptoKey, TEXT_ENCODER.encode(message) as BufferSource);
  return bytesToHex(new Uint8Array(sig));
}

function timingSafeEqualStr(a: string, b: string): boolean {
  if (a.length !== b.length || a.length === 0) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

function stagingKey(partition: Partition, stagingId: string): string {
  return `staging/${partition.jurisdiction}/${partition.tier}/${stagingId}`;
}

function receiptKey(partition: Partition, stagingId: string): string {
  return `${stagingKey(partition, stagingId)}.receipt.json`;
}

function publishedKey(partition: Partition, contentId: string): string {
  return `objects/${partition.jurisdiction}/${partition.tier}/${contentId}`;
}

function toUint8Array(chunk: unknown): Uint8Array {
  if (chunk instanceof Uint8Array) return chunk;
  if (chunk instanceof ArrayBuffer) return new Uint8Array(chunk);
  if (ArrayBuffer.isView(chunk)) return new Uint8Array(chunk.buffer, chunk.byteOffset, chunk.byteLength);
  throw new FailClosed(400, "invalid_stream_chunk", "stream chunk must be a Uint8Array or ArrayBufferView");
}

async function cancelBody(body: ReadableStream): Promise<void> {
  await body.cancel().catch(() => {});
}

async function* iterateByteChunks(source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>): AsyncGenerator<Uint8Array> {
  if (typeof (source as ReadableStream<Uint8Array>).getReader === "function") {
    const reader = (source as ReadableStream<Uint8Array>).getReader();
    let doneFlag = false;
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) { doneFlag = true; return; }
        const bytes = toUint8Array(value);
        if (bytes.length > 0) yield bytes;
      }
    } finally {
      if (!doneFlag) await reader.cancel().catch(() => {});
      reader.releaseLock();
    }
  }
  for await (const raw of source as AsyncIterable<Uint8Array>) {
    const bytes = toUint8Array(raw);
    if (bytes.length > 0) yield bytes;
  }
}

function concatChunks(chunks: Uint8Array[], totalLength: number): Uint8Array {
  if (chunks.length === 1 && chunks[0].length === totalLength) return chunks[0];
  const out = new Uint8Array(totalLength);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

async function* chunkStreamIntoParts(source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>, partSizeBytes: number): AsyncGenerator<Uint8Array> {
  let pending: Uint8Array[] = [];
  let filled = 0;
  for await (const chunk of iterateByteChunks(source)) {
    let off = 0;
    while (off < chunk.length) {
      const avail = chunk.length - off;
      if (filled === 0 && avail >= partSizeBytes) {
        yield chunk.subarray(off, off + partSizeBytes);
        off += partSizeBytes;
        continue;
      }
      const n = Math.min(partSizeBytes - filled, avail);
      // Copy slice so deferred buffers remain valid even if a producer reuses its scratch array.
      pending.push(chunk.slice(off, off + n));
      filled += n;
      off += n;
      if (filled === partSizeBytes) {
        yield concatChunks(pending, partSizeBytes);
        pending = [];
        filled = 0;
      }
    }
  }
  if (filled > 0) yield concatChunks(pending, filled);
}

async function readAllBytes(body: ReadableStream): Promise<Uint8Array> {
  const buf = await new Response(body).arrayBuffer();
  return new Uint8Array(buf);
}

// An export cannot trust a HEAD size, nor buffer a maliciously long
// stream before applying its limit. Copy into one capped GET-sized
// buffer, discarding a replica whose actual length disagrees.
async function readCappedBody(body: ReadableStream<Uint8Array>, size: number): Promise<Uint8Array | null> {
  const bytes = new Uint8Array(size);
  const reader = body.getReader();
  let offset = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return offset === size ? bytes : null;
      let chunk: Uint8Array;
      try {
        chunk = toUint8Array(value);
      } catch (err) {
        await reader.cancel().catch(() => {});
        throw err;
      }
      if (chunk.length > size - offset) {
        await reader.cancel().catch(() => {});
        return null;
      }
      bytes.set(chunk, offset);
      offset += chunk.length;
    }
  } finally {
    reader.releaseLock();
  }
}

async function readJson(bucket: R2BucketLike, key: string): Promise<Record<string, unknown> | null> {
  const found = await bucket.get(key);
  if (!found) return null;
  try {
    return JSON.parse(TEXT_DECODER.decode(await readAllBytes(found.body)));
  } catch {
    return null;
  }
}

// Cloudflare workerd exposes `R2Range` via a WebIDL-style prototype where
// `"suffix" in r` is true with `r.suffix === undefined`, so check value equality.
const matchesExactRange = (r: R2RangeLike, offset: number, length: number) =>
  (r as { suffix?: unknown }).suffix === undefined &&
  (r as { offset?: unknown }).offset === offset &&
  (r as { length?: unknown }).length === length;

export class R2ObjectPlaneAdapter implements ObjectPlaneAdapter {
  readonly partition: Partition;
  private primary: R2ListableBucket;
  private replicaBuckets: R2BucketLike[];
  private capabilityKey: Uint8Array;
  private cachedHmacKey?: Promise<CryptoKey>;
  private stagingTtlSeconds: number;
  private audit: DeleteAuditSink;
  private newId: () => string;
  private partSizeBytes: number;
  private maxParts: number;

  constructor(opts: R2ObjectPlaneAdapterOpts) {
    if (opts.capabilityKey.length === 0) {
      throw new FailClosed(500, "object_plane_misconfigured", "capability key must not be empty");
    }
    // Values below R2_MIN_PART_BYTES (5 MiB) are permitted for unit tests; real R2 rejects non-final parts < 5 MiB.
    const partSizeBytes = opts.partSizeBytes ?? R2_DEFAULT_PART_BYTES;
    if (!Number.isSafeInteger(partSizeBytes) || partSizeBytes <= 0 || partSizeBytes > R2_MAX_PART_BYTES) {
      throw new FailClosed(500, "object_plane_misconfigured", "partSizeBytes must be a positive integer <= R2_MAX_PART_BYTES");
    }
    const maxParts = opts.maxParts ?? R2_MAX_PARTS;
    if (!Number.isSafeInteger(maxParts) || maxParts <= 0 || maxParts > R2_MAX_PARTS) {
      throw new FailClosed(500, "object_plane_misconfigured", "maxParts must be a positive integer <= R2_MAX_PARTS");
    }
    const stagingTtlSeconds = opts.stagingTtlSeconds ?? R2_STAGING_TTL_SECONDS;
    if (!Number.isSafeInteger(stagingTtlSeconds) || stagingTtlSeconds <= 0) {
      throw new FailClosed(500, "object_plane_misconfigured", "stagingTtlSeconds must be a positive safe integer");
    }
    this.partition = opts.partition;
    this.primary = opts.bucket;
    this.replicaBuckets = (opts.replicas ?? []).map((r) => r.bucket);
    this.capabilityKey = opts.capabilityKey.slice();
    this.stagingTtlSeconds = stagingTtlSeconds;
    this.audit = opts.audit ?? (() => undefined);
    this.newId = opts.newId ?? (() => crypto.randomUUID().replaceAll("-", ""));
    this.partSizeBytes = partSizeBytes;
    this.maxParts = maxParts;
  }

  capabilities(): AdapterCapabilityMatrix {
    const hasMultipart = typeof this.primary.createMultipartUpload === "function";
    return {
      ...R2_CAPABILITY_MATRIX,
      multipart: hasMultipart
        ? { supported: true, maxPartBytes: R2_MAX_PART_BYTES, maxParts: this.maxParts }
        : { supported: false },
      stagingTtlSeconds: this.stagingTtlSeconds,
      notes: [...R2_CAPABILITY_MATRIX.notes],
    };
  }

  /** Mint a read capability for content in this adapter's partition
   *  (test and tooling helper; production minting moves to slice
   *  #12807 but must produce exactly this shape). */
  mintCapability(input: {
    contentId: string;
    expiresAt: string;
    rangeStart?: number;
    rangeEnd?: number;
  }): Promise<ObjectReadCapability> {
    return mintReadCapability(this.capabilityKey, { ...input, partition: this.partition });
  }

  resumeMultipartUpload(key: string, uploadId: string): R2MultipartUploadLike {
    const stagingPrefix = `staging/${this.partition.jurisdiction}/${this.partition.tier}/`;
    const objectPrefix = `objects/${this.partition.jurisdiction}/${this.partition.tier}/`;
    const hasUnsafeChars = /[\u0000-\u001f\u007f\\]/.test(key) || key.includes("..") || key.includes("//") || key.endsWith(".receipt.json");
    let ok = false;
    if (!hasUnsafeChars && key.startsWith(stagingPrefix)) {
      const suffix = key.slice(stagingPrefix.length);
      ok = suffix.length > 0 && !suffix.includes("/") && (STAGING_ID_RE.test(suffix) || TMP_STAGING_ID_RE.test(suffix));
    } else if (!hasUnsafeChars && key.startsWith(objectPrefix)) {
      const suffix = key.slice(objectPrefix.length);
      ok = HEX64_RE.test(suffix);
    }
    if (!ok) throw new FailClosed(403, "capability_wrong_partition", "multipart key is outside adapter partition");
    if (typeof this.primary.resumeMultipartUpload !== "function") {
      throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support resumeMultipartUpload");
    }
    return this.primary.resumeMultipartUpload(key, uploadId);
  }

  private hmacKey(): Promise<CryptoKey> {
    if (!this.cachedHmacKey) {
      this.cachedHmacKey = importHmacKey(this.capabilityKey);
    }
    return this.cachedHmacKey;
  }

  private async writeReceiptSidecar(
    stagingId: string,
    stagedAt: string,
    sha256: string,
    sizeBytes: number,
    etag?: string,
  ): Promise<void> {
    const payload: Record<string, unknown> = { stagedAt };
    if (etag) {
      payload.sizeBytes = sizeBytes;
      payload.sha256 = sha256;
      payload.etag = etag;
      payload.mac = await hmacSha256HexWithKey(
        await this.hmacKey(),
        stagingReceiptBinding(this.partition, stagingId, sha256, sizeBytes, etag),
      );
    }
    await this.primary.put(
      receiptKey(this.partition, stagingId),
      TEXT_ENCODER.encode(JSON.stringify(payload)),
    );
  }

  async putStaged(bytes: Uint8Array, opts?: { now?: string }): Promise<StagingReceipt> {
    const sha = await sha256Hex(bytes);
    const stagingId = `stg_${sha}`;
    const receipt: StagingReceipt = {
      stagingId,
      contentId: sha,
      sizeBytes: bytes.length,
      sha256: sha,
      stagedAt: opts?.now ?? new Date().toISOString(),
    };
    const sKey = stagingKey(this.partition, stagingId);
    let etag: string | undefined;
    if (bytes.length > this.partSizeBytes && typeof this.primary.createMultipartUpload === "function") {
      const partCount = Math.ceil(bytes.length / this.partSizeBytes);
      if (partCount > this.maxParts) throw new FailClosed(413, "object_too_large", `object requires ${partCount} parts, exceeding max ${this.maxParts}`);
      const upload = await this.primary.createMultipartUpload(sKey, { customMetadata: { stagedAt: receipt.stagedAt } });
      const parts: R2UploadedPartLike[] = [];
      try {
        for (let n = 1; n <= partCount; n++) {
          const start = (n - 1) * this.partSizeBytes;
          parts.push(await upload.uploadPart(n, bytes.subarray(start, Math.min(start + this.partSizeBytes, bytes.length))));
        }
        etag = extractEtag(await upload.complete(parts));
      } catch (err) { await upload.abort().catch(() => {}); throw err; }
    } else {
      etag = extractEtag(await this.primary.put(sKey, bytes));
    }
    await this.writeReceiptSidecar(stagingId, receipt.stagedAt, sha, bytes.length, etag);
    return receipt;
  }

  async putStagedStream(
    source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>,
    opts?: { now?: string; expectedSha256?: string; expectedSizeBytes?: number },
  ): Promise<StagingReceipt> {
    if (opts?.expectedSha256 !== undefined && !HEX64_RE.test(opts.expectedSha256)) {
      throw new FailClosed(400, "invalid_expected_sha256", "expectedSha256 must be 64 lowercase hex characters");
    }
    if (opts?.expectedSizeBytes !== undefined && (!Number.isSafeInteger(opts.expectedSizeBytes) || opts.expectedSizeBytes < 0)) {
      throw new FailClosed(400, "invalid_expected_size", "expectedSizeBytes must be a non-negative safe integer");
    }
    if (opts?.expectedSizeBytes !== undefined && opts.expectedSizeBytes > this.partSizeBytes * this.maxParts) {
      const expectedParts = Math.ceil(opts.expectedSizeBytes / this.partSizeBytes);
      throw new FailClosed(413, "object_too_large", `object requires ${expectedParts} parts, exceeding max ${this.maxParts}`);
    }
    const stagedAt = opts?.now ?? new Date().toISOString();
    const expectedSizeBytes = opts?.expectedSizeBytes;
    const directTarget = opts?.expectedSha256 !== undefined;
    const hasher = createIncrementalSha256();
    let totalBytes = 0;
    let pending: Uint8Array[] = [];
    let pendingLen = 0;
    let upload: R2MultipartUploadLike | undefined;
    let uploadKey = "";
    let tmpReceipt = "";
    let wroteTmpReceipt = false;
    let completedUpload = false;
    const uploadedParts: R2UploadedPartLike[] = [];
    let nextPartNumber = 1;

    const assertWithinExpected = (nextLen: number) => {
      if (expectedSizeBytes !== undefined && nextLen > expectedSizeBytes) {
        throw new FailClosed(409, "staged_checksum_mismatch", "stream exceeded expectedSizeBytes");
      }
    };
    const ensureMultipart = async () => {
      if (upload) return upload;
      if (this.maxParts < 2) {
        throw new FailClosed(413, "object_too_large", `stream exceeded maximum multipart count (${this.maxParts})`);
      }
      if (typeof this.primary.createMultipartUpload !== "function") {
        throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support createMultipartUpload for multi-part streaming");
      }
      const targetId = directTarget ? `stg_${opts!.expectedSha256 as string}` : `tmp_${this.newId()}`;
      uploadKey = stagingKey(this.partition, targetId);
      tmpReceipt = receiptKey(this.partition, targetId);
      upload = await this.primary.createMultipartUpload(uploadKey, { customMetadata: { stagedAt } });
      if (!directTarget) {
        await this.primary.put(tmpReceipt, TEXT_ENCODER.encode(JSON.stringify({ stagedAt })));
        wroteTmpReceipt = true;
      }
      return upload;
    };
    const flushFullPart = async (part: Uint8Array) => {
      const mp = await ensureMultipart();
      if (nextPartNumber > this.maxParts) {
        throw new FailClosed(413, "object_too_large", `stream exceeded maximum multipart count (${this.maxParts})`);
      }
      uploadedParts.push(await mp.uploadPart(nextPartNumber++, part));
    };

    try {
      for await (const chunk of iterateByteChunks(source)) {
        assertWithinExpected(totalBytes + chunk.length);
        let off = 0;
        while (off < chunk.length) {
          // Only flush the full pending part once more bytes are confirmed to follow,
          // keeping tiny/<=partSizeBytes uploads single-part and peak RAM <= 1 part + 1 chunk.
          if (pendingLen === this.partSizeBytes) {
            const part = concatChunks(pending, this.partSizeBytes);
            pending = [];
            pendingLen = 0;
            await flushFullPart(part);
          }
          const avail = chunk.length - off;
          if (pendingLen === 0 && avail > this.partSizeBytes) {
            const part = chunk.subarray(off, off + this.partSizeBytes);
            await hasher.update(part);
            totalBytes += part.length;
            off += part.length;
            await flushFullPart(part);
            continue;
          }
          const take = Math.min(this.partSizeBytes - pendingLen, avail);
          const slice = chunk.slice(off, off + take);
          await hasher.update(slice);
          totalBytes += slice.length;
          pending.push(slice);
          pendingLen += slice.length;
          off += take;
        }
      }

      const sha = await hasher.digestHex();
      this.assertExpectedDigest(sha, totalBytes, opts?.expectedSha256, expectedSizeBytes);

      if (!upload) {
        const single = pendingLen === 0 ? new Uint8Array(0) : concatChunks(pending, pendingLen);
        return await this.writeSinglePartStaging(sha, single, stagedAt);
      }

      if (pendingLen > 0) {
        await flushFullPart(concatChunks(pending, pendingLen));
        pending = [];
        pendingLen = 0;
      }

      let finalEtag = extractEtag(await upload.complete(uploadedParts));
      completedUpload = true;
      const finalId = `stg_${sha}`;
      if (!directTarget) {
        try { finalEtag = await this.promoteTempStagedToCanonical(uploadKey, finalId, totalBytes, stagedAt); }
        finally {
          await this.primary.delete(uploadKey).catch(() => {});
          await this.primary.delete(tmpReceipt).catch(() => {});
        }
      }
      await this.writeReceiptSidecar(finalId, stagedAt, sha, totalBytes, finalEtag);
      return { stagingId: finalId, contentId: sha, sizeBytes: totalBytes, sha256: sha, stagedAt };
    } catch (err) {
      await hasher.abort(err);
      if (upload && !completedUpload) await upload.abort().catch(() => {});
      if (!directTarget && uploadKey) await this.primary.delete(uploadKey).catch(() => {});
      if (!directTarget && wroteTmpReceipt) await this.primary.delete(tmpReceipt).catch(() => {});
      throw err;
    }
  }

  /** Single-pass verified publish for streams with a caller-supplied content ID:
   *  hashes every byte via native streaming SHA-256 while uploading directly to
   *  `objects/<partition>/<contentId>` and aborts before `complete()` on any
   *  size or SHA-256 mismatch (1x R2 write, 0x R2 read, 1x hash pass). */
  async putPublishedStream(
    source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>,
    opts: { expectedSha256: string; expectedSizeBytes?: number; now?: string },
  ): Promise<ObjectHead> {
    const id = parseContentId(opts.expectedSha256);
    const expectedSizeBytes = opts.expectedSizeBytes;
    if (expectedSizeBytes !== undefined && (!Number.isSafeInteger(expectedSizeBytes) || expectedSizeBytes < 0)) {
      throw new FailClosed(400, "invalid_expected_size", "expectedSizeBytes must be a non-negative safe integer");
    }
    if (expectedSizeBytes !== undefined && expectedSizeBytes > this.partSizeBytes * this.maxParts) {
      const expectedParts = Math.ceil(expectedSizeBytes / this.partSizeBytes);
      throw new FailClosed(413, "object_too_large", `object requires ${expectedParts} parts, exceeding max ${this.maxParts}`);
    }
    const pubKey = publishedKey(this.partition, id);
    const hasher = createIncrementalSha256();
    let totalBytes = 0;
    let pending: Uint8Array[] = [];
    let pendingLen = 0;
    let upload: R2MultipartUploadLike | undefined;
    let completed = false;
    const uploadedParts: R2UploadedPartLike[] = [];
    let nextPartNumber = 1;

    const assertWithinExpected = (nextLen: number) => {
      if (expectedSizeBytes !== undefined && nextLen > expectedSizeBytes) {
        throw new FailClosed(409, "publish_unverified", "stream exceeded expectedSizeBytes; nothing was published");
      }
    };
    const ensureMultipart = async () => {
      if (upload) return upload;
      if (this.maxParts < 2) {
        throw new FailClosed(413, "object_too_large", `stream exceeded maximum multipart count (${this.maxParts})`);
      }
      if (typeof this.primary.createMultipartUpload !== "function") {
        throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support createMultipartUpload for multi-part publish");
      }
      upload = await this.primary.createMultipartUpload(pubKey);
      return upload;
    };
    const flushFullPart = async (part: Uint8Array) => {
      const mp = await ensureMultipart();
      if (nextPartNumber > this.maxParts) {
        throw new FailClosed(413, "object_too_large", `stream exceeded maximum multipart count (${this.maxParts})`);
      }
      uploadedParts.push(await mp.uploadPart(nextPartNumber++, part));
    };

    try {
      for await (const chunk of iterateByteChunks(source)) {
        assertWithinExpected(totalBytes + chunk.length);
        let off = 0;
        while (off < chunk.length) {
          if (pendingLen === this.partSizeBytes) {
            const part = concatChunks(pending, this.partSizeBytes);
            pending = [];
            pendingLen = 0;
            await flushFullPart(part);
          }
          const avail = chunk.length - off;
          if (pendingLen === 0 && avail > this.partSizeBytes) {
            const part = chunk.subarray(off, off + this.partSizeBytes);
            await hasher.update(part);
            totalBytes += part.length;
            off += part.length;
            await flushFullPart(part);
            continue;
          }
          const take = Math.min(this.partSizeBytes - pendingLen, avail);
          const slice = chunk.slice(off, off + take);
          await hasher.update(slice);
          totalBytes += slice.length;
          pending.push(slice);
          pendingLen += slice.length;
          off += take;
        }
      }

      const sha = await hasher.digestHex();
      if (sha !== id || (expectedSizeBytes !== undefined && totalBytes !== expectedSizeBytes)) {
        throw new FailClosed(409, "publish_unverified", "streamed bytes fail checksum/size verification; nothing was published");
      }

      if (!upload) {
        const single = pendingLen === 0 ? new Uint8Array(0) : concatChunks(pending, pendingLen);
        await this.primary.put(pubKey, single);
        void (opts.now ?? new Date().toISOString());
        return { contentId: id, sizeBytes: totalBytes, servedFromReplica: 0 };
      }

      if (pendingLen > 0) {
        await flushFullPart(concatChunks(pending, pendingLen));
        pending = [];
        pendingLen = 0;
      }

      await upload.complete(uploadedParts);
      completed = true;
      void (opts.now ?? new Date().toISOString());
      return { contentId: id, sizeBytes: totalBytes, servedFromReplica: 0 };
    } catch (err) {
      await hasher.abort(err);
      if (upload && !completed) await upload.abort().catch(() => {});
      throw err;
    }
  }

  private async writeSinglePartStaging(sha: string, bytes: Uint8Array, stagedAt: string): Promise<StagingReceipt> {
    const stagingId = `stg_${sha}`;
    const etag = extractEtag(await this.primary.put(stagingKey(this.partition, stagingId), bytes));
    await this.writeReceiptSidecar(stagingId, stagedAt, sha, bytes.length, etag);
    return { stagingId, contentId: sha, sizeBytes: bytes.length, sha256: sha, stagedAt };
  }

  private assertExpectedDigest(actualSha: string, actualBytes: number, expectedSha?: string, expectedSizeBytes?: number): void {
    if (expectedSha !== undefined && actualSha !== expectedSha) {
      throw new FailClosed(409, "staged_checksum_mismatch", `staged sha256 ${actualSha} does not match expected ${expectedSha}`);
    }
    if (expectedSizeBytes !== undefined && actualBytes !== expectedSizeBytes) {
      throw new FailClosed(409, "staged_checksum_mismatch", `staged size ${actualBytes} does not match expected ${expectedSizeBytes}`);
    }
  }

  private async promoteTempStagedToCanonical(
    tmpKey: string,
    finalStagingId: string,
    totalBytes: number,
    stagedAt: string,
  ): Promise<string | undefined> {
    const finalKey = stagingKey(this.partition, finalStagingId);
    if (typeof this.primary.copyObject === "function") {
      const copied = await this.primary.copyObject(tmpKey, finalKey, { customMetadata: { stagedAt } });
      if (!copied || (copied.size !== undefined && copied.size !== totalBytes)) {
        throw new FailClosed(502, "staged_copy_failed", "server-side copyObject failed while promoting temporary staging object");
      }
      return extractEtag(copied);
    }
    const createUpload = this.primary.createMultipartUpload;
    if (typeof createUpload !== "function") throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support createMultipartUpload");
    const partCount = Math.ceil(totalBytes / this.partSizeBytes);
    if (partCount > this.maxParts) throw new FailClosed(413, "object_too_large", `object requires ${partCount} parts, exceeding max ${this.maxParts}`);
    const upload = await createUpload.call(this.primary, finalKey, { customMetadata: { stagedAt } });
    const parts: R2UploadedPartLike[] = [];
    try {
      if (typeof upload.copyPart === "function") {
        let partNumber = 1;
        for (let offset = 0; offset < totalBytes;) {
          const length = Math.min(this.partSizeBytes, totalBytes - offset);
          parts.push(await upload.copyPart(partNumber++, tmpKey, { offset, length }));
          offset += length;
        }
        return extractEtag(await upload.complete(parts));
      }
      let partNumber = 1;
      const firstLen = Math.min(this.partSizeBytes, totalBytes);
      const firstObj = await this.primary.get(tmpKey, { range: { offset: 0, length: firstLen } });
      if (!firstObj) throw new FailClosed(404, "staged_not_found", "temporary staged object disappeared before promotion");
      if (firstObj.range !== undefined) {
        if (!matchesExactRange(firstObj.range, 0, firstLen)) {
          await cancelBody(firstObj.body);
          throw new FailClosed(502, "staged_copy_failed", "range read mismatch while promoting temporary staging object");
        }
        const firstBytes = await readCappedBody(firstObj.body, firstLen);
        if (firstBytes === null) throw new FailClosed(502, "staged_copy_failed", "truncated range while promoting staged object");
        parts.push(await upload.uploadPart(partNumber++, firstBytes));
        for (let offset = firstLen; offset < totalBytes;) {
          const len = Math.min(this.partSizeBytes, totalBytes - offset);
          const sliceObj = await this.primary.get(tmpKey, { range: { offset, length: len } });
          if (!sliceObj || !sliceObj.range || !matchesExactRange(sliceObj.range, offset, len)) {
            if (sliceObj) await cancelBody(sliceObj.body);
            throw new FailClosed(502, "staged_copy_failed", "range read failed while promoting temporary staging object");
          }
          const sliceBytes = await readCappedBody(sliceObj.body, len);
          if (sliceBytes === null) throw new FailClosed(502, "staged_copy_failed", "truncated slice while promoting temporary staging object");
          parts.push(await upload.uploadPart(partNumber++, sliceBytes));
          offset += len;
        }
      } else {
        let copiedBytes = 0;
        for await (const part of chunkStreamIntoParts(firstObj.body, this.partSizeBytes)) {
          if (partNumber > this.maxParts) {
            throw new FailClosed(413, "object_too_large", `staged object exceeded maximum multipart count (${this.maxParts})`);
          }
          copiedBytes += part.length;
          if (copiedBytes > totalBytes) {
            throw new FailClosed(502, "staged_copy_failed", "temporary staged object exceeded expected size during promotion");
          }
          parts.push(await upload.uploadPart(partNumber++, part));
        }
        if (copiedBytes !== totalBytes) {
          throw new FailClosed(502, "staged_copy_failed", `temporary staged object size ${copiedBytes} disagreed with expected ${totalBytes}`);
        }
      }
      return extractEtag(await upload.complete(parts));
    } catch (err) { await upload.abort().catch(() => {}); throw err; }
  }

  async verify(stagingId: string, expected: VerifyExpectation): Promise<StagingReceipt> {
    const receipt = await this.verifyStagedStreaming(stagingId);
    if (receipt.sizeBytes !== expected.sizeBytes || receipt.sha256 !== expected.sha256) {
      throw new FailClosed(
        409,
        "staged_checksum_mismatch",
        `staged bytes do not match the expectation (size ${receipt.sizeBytes} vs ${expected.sizeBytes})`,
      );
    }
    return receipt;
  }

  async publish(stagingId: string, contentId: string, opts?: { now?: string }): Promise<ObjectHead> {
    const id = parseContentId(contentId);
    if (stagingId !== `stg_${id}`) {
      throw new FailClosed(409, "publish_staging_mismatch", "staging id does not name the content being published");
    }
    const sKey = stagingKey(this.partition, stagingId);
    const rKey = receiptKey(this.partition, stagingId);
    const pubKey = publishedKey(this.partition, id);

    // Fast path: when the bucket supports atomic conditional server-side copyObject
    // AND the receipt carries a valid HMAC-SHA256 binding (partition, stagingId, sha256,
    // sizeBytes, etag), promote without re-reading or re-hashing staged bytes. Any
    // missing/invalid MAC or ifMatch mismatch falls through to full streaming SHA-256.
    if (typeof this.primary.copyObject === "function") {
      const sidecar = await readJson(this.primary, rKey);
      if (
        sidecar &&
        sidecar.sha256 === id &&
        typeof sidecar.sizeBytes === "number" &&
        Number.isSafeInteger(sidecar.sizeBytes) &&
        sidecar.sizeBytes >= 0 &&
        typeof sidecar.etag === "string" &&
        sidecar.etag.length > 0 &&
        typeof sidecar.mac === "string"
      ) {
        const expectedMac = await hmacSha256HexWithKey(
          await this.hmacKey(),
          stagingReceiptBinding(this.partition, stagingId, id, sidecar.sizeBytes, sidecar.etag),
        );
        if (timingSafeEqualStr(sidecar.mac, expectedMac)) {
          const copied = await this.primary.copyObject(sKey, pubKey, { ifMatch: sidecar.etag });
          if (copied && (copied.size === undefined || copied.size === sidecar.sizeBytes)) {
            await this.primary.delete(sKey);
            await this.primary.delete(rKey);
            void (opts?.now ?? new Date().toISOString());
            return { contentId: id, sizeBytes: sidecar.sizeBytes, servedFromReplica: 0 };
          }
        }
      }
    }

    const staged = await this.primary.get(sKey);
    if (!staged) {
      // Retry-safety: the staged copy is dropped by a successful
      // publish, so a retried publish after a lost success response
      // converges here when the published object already exists and
      // verifies by address. Anything else is a genuine miss.
      const existing = await this.head(id);
      if (existing) return existing;
      throw new FailClosed(404, "staged_not_found", "no staged bytes for this staging id");
    }
    if (!Number.isSafeInteger(staged.size) || staged.size < 0) {
      await cancelBody(staged.body);
      throw new FailClosed(409, "publish_unverified", "staged bytes fail checksum/size verification; nothing was published");
    }
    let publishedSize = 0;
    if (staged.size > this.partSizeBytes) {
      if (typeof this.primary.createMultipartUpload !== "function") {
        await cancelBody(staged.body);
        throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support createMultipartUpload for multi-part publish");
      }
      const expectedParts = Math.ceil(staged.size / this.partSizeBytes);
      if (expectedParts > this.maxParts) {
        await cancelBody(staged.body);
        throw new FailClosed(413, "object_too_large", `staged object requires ${expectedParts} parts, exceeding max ${this.maxParts}`);
      }
      let upload: R2MultipartUploadLike;
      try {
        upload = await this.primary.createMultipartUpload(pubKey);
      } catch (err) {
        await cancelBody(staged.body);
        throw err;
      }
      const parts: R2UploadedPartLike[] = [];
      const hasher = createIncrementalSha256();
      let completed = false;
      try {
        let partNumber = 1;
        for await (const part of chunkStreamIntoParts(staged.body, this.partSizeBytes)) {
          if (partNumber > this.maxParts) throw new FailClosed(413, "object_too_large", `multipart upload exceeded max ${this.maxParts} parts`);
          publishedSize += part.length;
          if (publishedSize > staged.size) {
            throw new FailClosed(409, "publish_unverified", "staged bytes fail checksum/size verification; nothing was published");
          }
          await hasher.update(part);
          parts.push(await upload.uploadPart(partNumber++, part));
        }
        if ((await hasher.digestHex()) !== id || publishedSize !== staged.size) {
          throw new FailClosed(409, "publish_unverified", "staged bytes fail checksum/size verification; nothing was published");
        }
        await upload.complete(parts);
        completed = true;
      } catch (err) {
        await hasher.abort(err);
        if (!completed) await upload.abort().catch(() => {});
        throw err;
      }
    } else {
      const bytes = await readCappedBody(staged.body, staged.size);
      if (bytes === null) {
        throw new FailClosed(
          409,
          "publish_unverified",
          "staged bytes fail checksum/size verification; nothing was published",
        );
      }
      const sha = await sha256Hex(bytes);
      if (sha !== id || bytes.length !== staged.size) {
        throw new FailClosed(
          409,
          "publish_unverified",
          "staged bytes fail checksum/size verification; nothing was published",
        );
      }
      publishedSize = bytes.length;
      await this.primary.put(pubKey, bytes);
    }
    await this.primary.delete(sKey);
    await this.primary.delete(rKey);
    void (opts?.now ?? new Date().toISOString());
    return { contentId: id, sizeBytes: publishedSize, servedFromReplica: 0 };
  }

  async head(contentId: string): Promise<ObjectHead | null> {
    const id = parseContentId(contentId);
    const key = publishedKey(this.partition, id);
    const stores: R2BucketLike[] = [this.primary, ...this.replicaBuckets];
    for (let i = 0; i < stores.length; i++) {
      const meta = await stores[i].head(key);
      if (meta !== null && meta !== undefined) {
        return { contentId: id, sizeBytes: meta.size, servedFromReplica: i };
      }
    }
    return null;
  }

  async read(contentId: string, capability: ObjectReadCapability, opts?: { now?: string }): Promise<ReadResult> {
    return this.readVerified(contentId, capability, opts?.now ?? new Date().toISOString());
  }

  // Separate from read(): callers can require a reader that enforces
  // the byte ceiling during I/O. A plain adapter may ignore extra opts.
  async readBounded(contentId: string, capability: ObjectReadCapability, maxBytes: number): Promise<ReadResult> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new FailClosed(400, "invalid_read_limit", "expected a non-negative byte limit");
    }
    return this.readVerified(contentId, capability, new Date().toISOString(), maxBytes);
  }

  async readStream(contentId: string, capability: ObjectReadCapability, opts?: { now?: string; maxBytes?: number }): Promise<ReadStreamResult> {
    const opened = await this.openVerifiedReplica(contentId, capability, opts?.now ?? new Date().toISOString(), opts?.maxBytes);
    const body = opened.serverSliced
      ? this.createBoundedSliceStream(opened.body, opened.rangeLength)
      : this.createVerifiedStream(opened.body, opened.id, opened.size, opened.isRanged ? opened.rangeStart : undefined, opened.isRanged ? opened.rangeEnd : undefined, opts?.maxBytes);
    return { body, head: { contentId: opened.id, sizeBytes: opened.size, servedFromReplica: opened.servedFromReplica } };
  }

  private async openVerifiedReplica(
    contentId: string, capability: ObjectReadCapability, now: string, maxBytes?: number,
  ): Promise<{ id: string; size: number; servedFromReplica: number; body: ReadableStream<Uint8Array>; isRanged: boolean; rangeStart: number; rangeEnd: number; rangeLength: number; serverSliced: boolean }> {
    const id = parseContentId(contentId);
    await verifyReadCapability(this.capabilityKey, id, this.partition, capability, now);
    if (maxBytes !== undefined && (!Number.isSafeInteger(maxBytes) || maxBytes < 0)) {
      throw new FailClosed(400, "invalid_read_limit", "expected a non-negative byte limit");
    }
    const key = publishedKey(this.partition, id);
    const isRanged = capability.rangeStart !== undefined;
    const rangeStart = capability.rangeStart ?? 0;
    const rangeEnd = capability.rangeEnd ?? 0;
    const rangeLength = rangeEnd - rangeStart;
    let overLimit = false;
    const stores: R2BucketLike[] = [this.primary, ...this.replicaBuckets];
    for (let i = 0; i < stores.length; i++) {
      const store = stores[i] as R2ListableBucket;
      const found = isRanged ? await store.get(key, { range: { offset: rangeStart, length: rangeLength } }) : await store.get(key);
      if (!found) continue;
      if (!Number.isSafeInteger(found.size) || found.size < 0) { await cancelBody(found.body); continue; }
      if (isRanged) {
        if (rangeStart >= found.size || rangeEnd > found.size) { await cancelBody(found.body); throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object"); }
        if (maxBytes !== undefined && rangeLength > maxBytes) { await cancelBody(found.body); overLimit = true; continue; }
        if (found.range !== undefined) {
          if (!matchesExactRange(found.range, rangeStart, rangeLength)) { await cancelBody(found.body); continue; }
          return { id, size: found.size, servedFromReplica: i, body: found.body, isRanged, rangeStart, rangeEnd, rangeLength, serverSliced: true };
        }
        if (maxBytes !== undefined && found.size > maxBytes) { await cancelBody(found.body); overLimit = true; continue; }
        return { id, size: found.size, servedFromReplica: i, body: found.body, isRanged, rangeStart, rangeEnd, rangeLength, serverSliced: false };
      }
      if (maxBytes !== undefined && found.size > maxBytes) { await cancelBody(found.body); overLimit = true; continue; }
      return { id, size: found.size, servedFromReplica: i, body: found.body, isRanged: false, rangeStart: 0, rangeEnd: 0, rangeLength: 0, serverSliced: false };
    }
    if (overLimit) throw new FailClosed(413, "object_too_large", "object exceeds the remaining byte limit");
    throw new FailClosed(404, "object_not_found", "no verified replica holds this content");
  }

  private createBoundedSliceStream(source: ReadableStream<Uint8Array>, expectedLength: number): ReadableStream<Uint8Array> {
    const reader = source.getReader();
    let seen = 0;
    let released = false;
    const release = () => { if (!released) { released = true; reader.releaseLock(); } };
    return new ReadableStream<Uint8Array>({
      async pull(controller) {
        let readResult: ReadableStreamReadResult<Uint8Array>;
        try {
          readResult = await reader.read();
        } catch (err) {
          release();
          controller.error(err);
          return;
        }
        const { value, done } = readResult;
        if (done) {
          release();
          if (seen !== expectedLength) controller.error(new FailClosed(502, "truncated_range_read", `range read ended at ${seen} of ${expectedLength} bytes`));
          else controller.close();
          return;
        }
        let chunk: Uint8Array;
        try {
          chunk = toUint8Array(value);
        } catch (err) {
          await reader.cancel().catch(() => {});
          release();
          controller.error(err);
          return;
        }
        seen += chunk.length;
        if (seen > expectedLength) {
          await reader.cancel().catch(() => {});
          release();
          controller.error(new FailClosed(502, "overlong_range_read", `range read exceeded expected ${expectedLength} bytes`));
          return;
        }
        if (chunk.length > 0) controller.enqueue(chunk);
      },
      async cancel() {
        await reader.cancel().catch(() => {});
        release();
      },
    });
  }

  private createVerifiedStream(
    source: ReadableStream<Uint8Array>, expectedId: string, expectedSize: number, rangeStart?: number, rangeEnd?: number, maxBytes?: number,
  ): ReadableStream<Uint8Array> {
    const reader = source.getReader();
    const hasher = createIncrementalSha256();
    let pos = 0;
    let released = false;
    const release = () => { if (!released) { released = true; reader.releaseLock(); } };
    return new ReadableStream<Uint8Array>({
      async pull(controller) {
        for (;;) {
          let readResult: ReadableStreamReadResult<Uint8Array>;
          try {
            readResult = await reader.read();
          } catch (err) {
            await hasher.abort(err);
            release();
            controller.error(err);
            return;
          }
          const { value, done } = readResult;
          if (done) {
            release();
            let actualHex: string;
            try {
              actualHex = await hasher.digestHex();
            } catch (err) {
              controller.error(err);
              return;
            }
            if (pos !== expectedSize || actualHex !== expectedId) {
              controller.error(new FailClosed(502, "corrupt_object_stream", "streamed object failed SHA-256 verification"));
              return;
            }
            controller.close();
            return;
          }
          let chunk: Uint8Array;
          try {
            chunk = toUint8Array(value);
          } catch (err) {
            await hasher.abort(err);
            await reader.cancel().catch(() => {});
            release();
            controller.error(err);
            return;
          }
          if (chunk.length === 0) continue;
          const chunkStart = pos;
          const chunkEnd = pos + chunk.length;
          pos = chunkEnd;
          if (maxBytes !== undefined && pos > maxBytes) {
            await hasher.abort();
            await reader.cancel().catch(() => {});
            release();
            controller.error(new FailClosed(413, "object_too_large", "object exceeds the remaining byte limit"));
            return;
          }
          try {
            await hasher.update(chunk);
          } catch (err) {
            await hasher.abort(err);
            await reader.cancel().catch(() => {});
            release();
            controller.error(err);
            return;
          }
          if (rangeStart === undefined) { controller.enqueue(chunk); return; }
          if (chunkEnd > rangeStart && chunkStart < (rangeEnd as number)) {
            controller.enqueue(chunk.subarray(Math.max(0, rangeStart - chunkStart), Math.min(chunk.length, (rangeEnd as number) - chunkStart)));
            return;
          }
        }
      },
      async cancel(reason) {
        await hasher.abort(reason);
        await reader.cancel().catch(() => {});
        release();
      },
    });
  }

  private async readVerified(
    contentId: string, capability: ObjectReadCapability, now: string, maxBytes?: number,
  ): Promise<ReadResult> {
    const id = parseContentId(contentId);
    await verifyReadCapability(
      this.capabilityKey,
      id,
      this.partition,
      capability,
      now,
    );
    const key = publishedKey(this.partition, id);
    const isRanged = capability.rangeStart !== undefined;
    const rangeStart = capability.rangeStart ?? 0;
    const rangeEnd = capability.rangeEnd ?? 0;
    const rangeLength = rangeEnd - rangeStart;
    let overLimit = false;
    const stores: R2BucketLike[] = [this.primary, ...this.replicaBuckets];
    for (let i = 0; i < stores.length; i++) {
      const store = stores[i] as R2ListableBucket;
      const found = isRanged ? await store.get(key, { range: { offset: rangeStart, length: rangeLength } }) : await store.get(key);
      if (!found) continue;
      if (isRanged) {
        if (!Number.isSafeInteger(found.size) || found.size < 0) { await cancelBody(found.body); continue; }
        if (rangeStart >= found.size || rangeEnd > found.size) {
          await cancelBody(found.body);
          throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
        }
        if (found.range !== undefined) {
          if (!matchesExactRange(found.range, rangeStart, rangeLength)) { await cancelBody(found.body); continue; }
          if (maxBytes !== undefined && rangeLength > maxBytes) { await cancelBody(found.body); overLimit = true; continue; }
          const slice = await readCappedBody(found.body, rangeLength);
          if (slice === null) continue;
          return { bytes: slice, head: { contentId: id, sizeBytes: found.size, servedFromReplica: i } };
        }
      }
      if (maxBytes !== undefined && (!Number.isSafeInteger(found.size) || found.size < 0 || found.size > maxBytes)) {
        await cancelBody(found.body);
        overLimit ||= found.size > maxBytes;
        continue;
      }
      const bytes = maxBytes === undefined ? await readAllBytes(found.body) : await readCappedBody(found.body, found.size);
      if (bytes === null) continue;
      // Verified-replica fallback: serve only bytes whose hash
      // matches the address; a corrupt or stale replica is skipped,
      // never served.
      if ((await sha256Hex(bytes)) !== id) continue;
      const sliced = this.applyRange(bytes, capability);
      return { bytes: sliced, head: { contentId: id, sizeBytes: bytes.length, servedFromReplica: i } };
    }
    if (overLimit) throw new FailClosed(413, "object_too_large", "object exceeds the remaining byte limit");
    throw new FailClosed(404, "object_not_found", "no verified replica holds this content");
  }

  async deleteReplica(contentId: string, fence: DeleteFence, opts?: { now?: string }): Promise<{ deleted: boolean }> {
    const id = parseContentId(contentId);
    if (!fence.epoch) {
      throw new FailClosed(400, "delete_fence_invalid", "replica delete requires the GC epoch fence");
    }
    const reverifiedMs = Date.parse(fence.reverifiedAt);
    if (Number.isNaN(reverifiedMs)) {
      throw new FailClosed(400, "delete_fence_invalid", "fence reverifiedAt is not a parseable timestamp");
    }
    const now = opts?.now ?? new Date().toISOString();
    const nowMs = Date.parse(now);
    if (Number.isNaN(nowMs)) {
      throw new FailClosed(400, "delete_fence_invalid", "current time is not a parseable timestamp");
    }
    if (reverifiedMs > nowMs) {
      throw new FailClosed(400, "delete_fence_invalid", "fence reverifiedAt is in the future");
    }
    const key = publishedKey(this.partition, id);
    let existed = false;
    for (const store of [this.primary, ...this.replicaBuckets]) {
      const meta = await store.head(key);
      if (meta !== null && meta !== undefined) {
        existed = true;
        await store.delete(key);
      }
    }
    this.audit({
      contentId: id,
      partition: this.partition,
      epoch: fence.epoch,
      reverifiedAt: fence.reverifiedAt,
      deletedAt: now,
      existed,
    });
    return { deleted: existed };
  }

  private async *stagingKeys(prefix: string): AsyncGenerator<string> {
    let cursor: string | undefined;
    const seen = new Set<string>();
    for (;;) {
      const page = await this.primary.list({ prefix, cursor });
      if (page.truncated) {
        if (!page.cursor || seen.has(page.cursor)) {
          throw new FailClosed(503, "r2_list_cursor_invalid", "R2 did not advance the staging cursor");
        }
        seen.add(page.cursor);
      }
      for (const object of page.objects) yield object.key;
      if (!page.truncated) return;
      cursor = page.cursor;
    }
  }

  async reapStaging(olderThan: string): Promise<{ reaped: number }> {
    const cutoffMs = Date.parse(olderThan);
    if (Number.isNaN(cutoffMs)) {
      throw new FailClosed(400, "reap_cutoff_invalid", "reap cutoff is not a parseable timestamp");
    }
    const prefix = `staging/${this.partition.jurisdiction}/${this.partition.tier}/`;
    const reapedReceipts = new Set<string>();
    let reaped = 0;
    for await (const key of this.stagingKeys(prefix)) {
      if (!key.startsWith(prefix)) continue;
      if (key.endsWith(".receipt.json")) {
        if (reapedReceipts.has(key)) continue;
        const stagingId = key.slice(prefix.length, -".receipt.json".length);
        if (!STAGING_ID_RE.test(stagingId) && !TMP_STAGING_ID_RE.test(stagingId)) continue;
        const dataKey = stagingKey(this.partition, stagingId);
        const existing = await this.primary.head(dataKey);
        if (existing !== null && existing !== undefined) continue;
        const receiptMeta = await this.primary.head(key);
        if (receiptMeta === null || receiptMeta === undefined) continue;
        const sidecar = await readJson(this.primary, key);
        const stagedAt = typeof sidecar?.stagedAt === "string" ? sidecar.stagedAt : null;
        const stagedAtMs = stagedAt === null ? Number.NaN : Date.parse(stagedAt);
        if (Number.isNaN(stagedAtMs) || stagedAtMs < cutoffMs) {
          await this.primary.delete(key);
          reapedReceipts.add(key);
          reaped++;
        }
        continue;
      }
      const stagingId = key.slice(prefix.length);
      if (!STAGING_ID_RE.test(stagingId) && !TMP_STAGING_ID_RE.test(stagingId)) continue;
      const rKey = receiptKey(this.partition, stagingId);
      const sidecar = await readJson(this.primary, rKey);
      const stagedAt = typeof sidecar?.stagedAt === "string" ? sidecar.stagedAt : null;
      const stagedAtMs = stagedAt === null ? Number.NaN : Date.parse(stagedAt);
      // A staged copy with no receipt sidecar or unparseable stagedAt is
      // incomplete/corrupt staging (verify() rejects missing receipts with
      // staging_receipt_missing), so reaping it is safe.
      if (Number.isNaN(stagedAtMs) || stagedAtMs < cutoffMs) {
        await this.primary.delete(key);
        await this.primary.delete(rKey);
        reapedReceipts.add(rKey);
        reaped++;
      }
    }
    return { reaped };
  }

  private applyRange(bytes: Uint8Array, capability: ObjectReadCapability): Uint8Array {
    if (capability.rangeStart === undefined) return bytes;
    const end = capability.rangeEnd as number;
    if (capability.rangeStart >= bytes.length || end > bytes.length) {
      throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
    }
    return bytes.slice(capability.rangeStart, end);
  }

  private async verifyStagedStreaming(stagingId: string): Promise<StagingReceipt> {
    if (!STAGING_ID_RE.test(stagingId)) {
      throw new FailClosed(400, "invalid_staging_id", "staging id must be stg_<64 lowercase hex>");
    }
    const sKey = stagingKey(this.partition, stagingId);
    const staged = await this.primary.get(sKey);
    if (!staged) {
      throw new FailClosed(404, "staged_not_found", "no staged bytes for this staging id");
    }
    const sidecar = await readJson(this.primary, receiptKey(this.partition, stagingId));
    if (typeof sidecar?.stagedAt !== "string") {
      await cancelBody(staged.body);
      throw new FailClosed(
        409,
        "staging_receipt_missing",
        "staged bytes lack their receipt sidecar; refusing to verify",
      );
    }
    const hasher = createIncrementalSha256();
    let sizeBytes = 0;
    try {
      for await (const chunk of iterateByteChunks(staged.body)) {
        await hasher.update(chunk);
        sizeBytes += chunk.length;
      }
      if (sizeBytes !== staged.size) {
        throw new FailClosed(409, "staged_checksum_mismatch", `staged stream size ${sizeBytes} disagrees with metadata size ${staged.size}`);
      }
      const sha = await hasher.digestHex();
      return { stagingId, contentId: sha, sizeBytes, sha256: sha, stagedAt: sidecar.stagedAt };
    } catch (err) {
      await hasher.abort(err);
      throw err;
    }
  }
}
