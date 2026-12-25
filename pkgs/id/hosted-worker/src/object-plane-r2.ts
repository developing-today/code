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
export const R2_OUTBOARD_CHUNK_BYTES = 16 * 1024;
export const R2_OUTBOARD_HEADER_BYTES = 128;

export type R2RangeLike = { offset?: number; length?: number } | { suffix: number };
export interface R2GetOptionsLike {
  range?: R2RangeLike;
}
export interface R2ObjectBodyLike {
  body: ReadableStream;
  size: number;
  range?: R2RangeLike;
  etag?: string;
}
export interface R2UploadedPartLike {
  partNumber: number;
  etag: string;
}
export interface R2CopyObjectOptionsLike {
  ifMatch?: string;
  customMetadata?: Record<string, string>;
}
export interface R2CopyObjectResultLike {
  etag?: string;
  size?: number;
}
export interface R2MultipartUploadLike {
  readonly key: string;
  readonly uploadId: string;
  uploadPart(
    partNumber: number,
    value: ReadableStream | ArrayBuffer | ArrayBufferView | string | Blob,
  ): Promise<R2UploadedPartLike>;
  copyPart?(
    partNumber: number,
    sourceKey: string,
    range?: { offset: number; length: number },
  ): Promise<R2UploadedPartLike>;
  abort(): Promise<void>;
  complete(uploadedParts: R2UploadedPartLike[]): Promise<unknown>;
}
export interface R2MultipartOptionsLike {
  customMetadata?: Record<string, string>;
}
export interface R2ListableBucket extends R2BucketLike {
  list(options: {
    prefix: string;
    cursor?: string;
  }): Promise<{ objects: { key: string }[]; truncated: boolean; cursor?: string }>;
  get(key: string, options?: R2GetOptionsLike): Promise<R2ObjectBodyLike | null>;
  createMultipartUpload?(key: string, options?: R2MultipartOptionsLike): Promise<R2MultipartUploadLike>;
  resumeMultipartUpload?(key: string, uploadId: string): R2MultipartUploadLike;
  copyObject?(
    sourceKey: string,
    destinationKey: string,
    options?: R2CopyObjectOptionsLike,
  ): Promise<R2CopyObjectResultLike | null>;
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
    "Objects larger than 16 KiB publish an authenticated 16 KiB chunk-group Merkle .outboard sidecar (idob/v1, HMAC-SHA-256 bound to partition/contentId/size/root) so server-sliced R2 byte-range reads verify O(log N) inclusion proofs and per-chunk SHA-256 before emitting bytes; legacy objects without an .outboard sidecar fall back to verifying range metadata and exact byte length only, while full-object and non-range fallback reads verify SHA-256 against the content ID.",
    "Head sizes are advisory; full-object reads and legacy non-range fallback reads verify bytes against the content ID on every serve.",
  ],
};

const STAGING_ID_RE = /^stg_[0-9a-f]{64}$/;
const TMP_STAGING_ID_RE = /^tmp_[0-9a-zA-Z_-]+$/;
const HEX64_RE = /^[0-9a-f]{64}$/;
const STAGING_RECEIPT_MAC_VERSION = "stgrcpt/v1";
const SHA256_K = new Int32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
  0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
  0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
  0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
  0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
  0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
  0xc67178f2,
]);

const HEX_LUT = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, "0"));
const TEXT_ENCODER = new TextEncoder();
const TEXT_DECODER = new TextDecoder();

function bytesToHex(bytes: Uint8Array): string {
  let out = "";
  for (let i = 0; i < bytes.length; i++) out += HEX_LUT[bytes[i]];
  return out;
}

/** Zero-dependency pure-TS incremental SHA-256 fallback (Web typed arrays only; zero node:* imports). */
export class Sha256 {
  private state = new Int32Array([
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
  ]);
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
      if (len < need) {
        this.block.set(chunk, this.blockLen);
        this.blockLen += len;
        return this;
      }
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
    let a = st[0],
      b = st[1],
      c = st[2],
      d = st[3],
      e = st[4],
      f = st[5],
      g = st[6],
      h = st[7];
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const temp1 = (h + S1 + ch + k[i] + w[i]) | 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const temp2 = (S0 + maj) | 0;
      h = g;
      g = f;
      f = e;
      e = (d + temp1) | 0;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) | 0;
    }
    st[0] = (st[0] + a) | 0;
    st[1] = (st[1] + b) | 0;
    st[2] = (st[2] + c) | 0;
    st[3] = (st[3] + d) | 0;
    st[4] = (st[4] + e) | 0;
    st[5] = (st[5] + f) | 0;
    st[6] = (st[6] + g) | 0;
    st[7] = (st[7] + h) | 0;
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
export function createIncrementalSha256(opts?: { backend?: "auto" | Sha256BackendKind }): IncrementalSha256 {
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
      throw new FailClosed(
        501,
        "node_crypto_unsupported",
        "native node:crypto builtin is not available in this runtime",
      );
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

function stagingOutboardKey(partition: Partition, stagingId: string): string {
  return `${stagingKey(partition, stagingId)}.outboard`;
}

function outboardKey(partition: Partition, contentId: string): string {
  return `${publishedKey(partition, contentId)}.outboard`;
}

const OUTBOARD_MAGIC = new Uint8Array([0x69, 0x64, 0x6f, 0x62, 0x2f, 0x76, 0x31, 0x00]); // "idob/v1\0"
const OUTBOARD_MAC_VERSION = "idob/v1";
const OUTBOARD_LEAF_PREFIX = 0x00;
const OUTBOARD_NODE_PREFIX = 0x01;

function hexToBytes32(hex: string): Uint8Array {
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

function timingSafeEqualBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length || a.length === 0) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

async function hmacSha256Bytes(key: Uint8Array, message: string): Promise<Uint8Array> {
  const cryptoKey = await crypto.subtle.importKey(
    "raw",
    key as BufferSource,
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", cryptoKey, new TextEncoder().encode(message) as BufferSource);
  return new Uint8Array(sig);
}

function outboardMacMessage(
  partition: Partition,
  contentId: string,
  sizeBytes: number,
  chunkBytes: number,
  leafCount: number,
  merkleRootHex: string,
): string {
  return [
    OUTBOARD_MAC_VERSION,
    partition.jurisdiction,
    partition.tier,
    contentId,
    String(sizeBytes),
    String(chunkBytes),
    String(leafCount),
    merkleRootHex,
  ].join("\n");
}

async function sha256Leaf(chunk: Uint8Array): Promise<Uint8Array> {
  const prefixed = new Uint8Array(1 + chunk.length);
  prefixed[0] = OUTBOARD_LEAF_PREFIX;
  prefixed.set(chunk, 1);
  return new Uint8Array(await crypto.subtle.digest("SHA-256", prefixed as BufferSource));
}

async function sha256Parent(left: Uint8Array, right: Uint8Array): Promise<Uint8Array> {
  const combined = new Uint8Array(65);
  combined[0] = OUTBOARD_NODE_PREFIX;
  combined.set(left, 1);
  combined.set(right, 33);
  return new Uint8Array(await crypto.subtle.digest("SHA-256", combined as BufferSource));
}

interface MerkleLayout {
  levelOffsets: number[];
  levelCounts: number[];
  totalNodes: number;
  totalBytes: number;
}

function computeMerkleLayout(leafCount: number): MerkleLayout {
  const levelOffsets: number[] = [];
  const levelCounts: number[] = [];
  let offset = R2_OUTBOARD_HEADER_BYTES;
  let count = leafCount;
  let totalNodes = 0;
  for (;;) {
    levelOffsets.push(offset);
    levelCounts.push(count);
    offset += count * 32;
    totalNodes += count;
    if (count <= 1) break;
    count = Math.ceil(count / 2);
  }
  return { levelOffsets, levelCounts, totalNodes, totalBytes: offset };
}

interface RangeProofSibling {
  level: number;
  idx: number;
  offset: number;
  side: "left" | "right";
}

function computeRangeProofPositions(layout: MerkleLayout, firstLeaf: number, lastLeaf: number): RangeProofSibling[] {
  const siblings: RangeProofSibling[] = [];
  let lo = firstLeaf;
  let hi = lastLeaf;
  for (let level = 0; level < layout.levelCounts.length - 1; level++) {
    const levelOffset = layout.levelOffsets[level];
    const levelCount = layout.levelCounts[level];
    if ((lo & 1) === 1) {
      siblings.push({ level, idx: lo - 1, offset: levelOffset + (lo - 1) * 32, side: "left" });
    }
    if ((hi & 1) === 0 && hi + 1 < levelCount) {
      siblings.push({ level, idx: hi + 1, offset: levelOffset + (hi + 1) * 32, side: "right" });
    }
    lo = lo >>> 1;
    hi = hi >>> 1;
  }
  return siblings;
}

class OutboardBuilder {
  private pending = new Uint8Array(R2_OUTBOARD_CHUNK_BYTES);
  private pendingLen = 0;
  private leaves: Uint8Array[] = [];
  private totalBytes = 0;

  async update(chunk: Uint8Array): Promise<void> {
    let off = 0;
    while (off < chunk.length) {
      const avail = chunk.length - off;
      if (this.pendingLen === 0 && avail >= R2_OUTBOARD_CHUNK_BYTES) {
        this.leaves.push(await sha256Leaf(chunk.subarray(off, off + R2_OUTBOARD_CHUNK_BYTES)));
        this.totalBytes += R2_OUTBOARD_CHUNK_BYTES;
        off += R2_OUTBOARD_CHUNK_BYTES;
        continue;
      }
      const take = Math.min(R2_OUTBOARD_CHUNK_BYTES - this.pendingLen, avail);
      this.pending.set(chunk.subarray(off, off + take), this.pendingLen);
      this.pendingLen += take;
      this.totalBytes += take;
      off += take;
      if (this.pendingLen === R2_OUTBOARD_CHUNK_BYTES) {
        this.leaves.push(await sha256Leaf(this.pending));
        this.pendingLen = 0;
      }
    }
  }

  async build(capabilityKey: Uint8Array, partition: Partition, contentId: string): Promise<Uint8Array | null> {
    if (this.totalBytes <= R2_OUTBOARD_CHUNK_BYTES) return null;
    if (this.pendingLen > 0) {
      this.leaves.push(await sha256Leaf(this.pending.subarray(0, this.pendingLen)));
      this.pendingLen = 0;
    }
    const leafCount = this.leaves.length;
    const layout = computeMerkleLayout(leafCount);
    const out = new Uint8Array(layout.totalBytes);

    let levelNodes = this.leaves;
    for (let level = 0; level < layout.levelCounts.length; level++) {
      const baseOff = layout.levelOffsets[level];
      for (let j = 0; j < levelNodes.length; j++) out.set(levelNodes[j], baseOff + j * 32);
      if (levelNodes.length === 1) break;
      const next: Uint8Array[] = [];
      for (let j = 0; j < levelNodes.length; j += 2) {
        if (j + 1 < levelNodes.length) {
          next.push(await sha256Parent(levelNodes[j], levelNodes[j + 1]));
        } else {
          next.push(levelNodes[j]);
        }
      }
      levelNodes = next;
    }

    const merkleRoot = levelNodes[0];
    const headerMac = await hmacSha256Bytes(
      capabilityKey,
      outboardMacMessage(
        partition,
        contentId,
        this.totalBytes,
        R2_OUTBOARD_CHUNK_BYTES,
        leafCount,
        bytesToHex(merkleRoot),
      ),
    );
    const view = new DataView(out.buffer);
    out.set(OUTBOARD_MAGIC, 0);
    view.setUint32(8, Math.floor(this.totalBytes / 0x100000000), false);
    view.setUint32(12, this.totalBytes >>> 0, false);
    view.setUint32(16, R2_OUTBOARD_CHUNK_BYTES, false);
    view.setUint32(20, leafCount, false);
    // Bytes 24..32 stay zero (reserved).
    out.set(merkleRoot, 32);
    out.set(headerMac, 64);
    out.set(hexToBytes32(contentId), 96);
    return out;
  }
}

interface ParsedOutboardHeader {
  sizeBytes: number;
  chunkBytes: number;
  leafCount: number;
  merkleRoot: Uint8Array;
}

type OutboardHeaderLoadResult =
  | { status: "missing" }
  | { status: "corrupt" }
  | { status: "valid"; header: ParsedOutboardHeader; layout: MerkleLayout; fullBytes: Uint8Array | null };

async function readRangeSlice(
  store: R2ListableBucket,
  key: string,
  offset: number,
  length: number,
  expectedTotalSize: number,
): Promise<Uint8Array | null> {
  const found = await store.get(key, { range: { offset, length } });
  if (!found) return null;
  if (!Number.isSafeInteger(found.size) || found.size !== expectedTotalSize) {
    await cancelBody(found.body);
    return null;
  }
  if (found.range !== undefined) {
    if (!matchesExactRange(found.range, offset, length)) {
      await cancelBody(found.body);
      return null;
    }
    return readCappedBody(found.body, length);
  }
  const full = await readCappedBody(found.body, found.size);
  if (full === null || offset + length > full.length) return null;
  return full.slice(offset, offset + length);
}

async function loadAndVerifyOutboardHeader(
  store: R2ListableBucket,
  obKey: string,
  contentId: string,
  partition: Partition,
  capabilityKey: Uint8Array,
): Promise<OutboardHeaderLoadResult> {
  const found = await store.get(obKey, { range: { offset: 0, length: R2_OUTBOARD_HEADER_BYTES } });
  if (!found) return { status: "missing" };
  if (!Number.isSafeInteger(found.size) || found.size < R2_OUTBOARD_HEADER_BYTES + 64) {
    await cancelBody(found.body);
    return { status: "corrupt" };
  }
  let fullBytes: Uint8Array | null = null;
  let headerBytes: Uint8Array | null;
  if (found.range !== undefined) {
    if (!matchesExactRange(found.range, 0, R2_OUTBOARD_HEADER_BYTES)) {
      await cancelBody(found.body);
      return { status: "corrupt" };
    }
    headerBytes = await readCappedBody(found.body, R2_OUTBOARD_HEADER_BYTES);
  } else {
    fullBytes = await readCappedBody(found.body, found.size);
    headerBytes = fullBytes === null ? null : fullBytes.subarray(0, R2_OUTBOARD_HEADER_BYTES);
  }
  if (headerBytes === null || headerBytes.length !== R2_OUTBOARD_HEADER_BYTES) {
    return { status: "corrupt" };
  }
  for (let i = 0; i < OUTBOARD_MAGIC.length; i++) {
    if (headerBytes[i] !== OUTBOARD_MAGIC[i]) return { status: "corrupt" };
  }
  for (let i = 24; i < 32; i++) {
    if (headerBytes[i] !== 0) return { status: "corrupt" };
  }
  const view = new DataView(headerBytes.buffer, headerBytes.byteOffset, headerBytes.byteLength);
  const sizeHi = view.getUint32(8, false);
  const sizeLo = view.getUint32(12, false);
  const sizeBytes = sizeHi * 0x100000000 + sizeLo;
  const chunkBytes = view.getUint32(16, false);
  const leafCount = view.getUint32(20, false);
  if (
    !Number.isSafeInteger(sizeBytes) ||
    sizeBytes <= R2_OUTBOARD_CHUNK_BYTES ||
    chunkBytes !== R2_OUTBOARD_CHUNK_BYTES ||
    leafCount !== Math.ceil(sizeBytes / chunkBytes)
  ) {
    return { status: "corrupt" };
  }
  const layout = computeMerkleLayout(leafCount);
  if (found.size !== layout.totalBytes) return { status: "corrupt" };
  const storedId = headerBytes.subarray(96, 128);
  if (!timingSafeEqualBytes(storedId, hexToBytes32(contentId))) return { status: "corrupt" };
  const merkleRoot = headerBytes.slice(32, 64);
  const storedMac = headerBytes.subarray(64, 96);
  const expectedMac = await hmacSha256Bytes(
    capabilityKey,
    outboardMacMessage(partition, contentId, sizeBytes, chunkBytes, leafCount, bytesToHex(merkleRoot)),
  );
  if (!timingSafeEqualBytes(storedMac, expectedMac)) return { status: "corrupt" };
  return {
    status: "valid",
    header: { sizeBytes, chunkBytes, leafCount, merkleRoot },
    layout,
    fullBytes,
  };
}

async function fetchAndVerifyRangeLeaves(
  store: R2ListableBucket,
  obKey: string,
  header: ParsedOutboardHeader,
  layout: MerkleLayout,
  fullBytes: Uint8Array | null,
  firstLeaf: number,
  lastLeaf: number,
): Promise<Uint8Array | null> {
  const leafSpanOffset = layout.levelOffsets[0] + firstLeaf * 32;
  const leafSpanLen = (lastLeaf - firstLeaf + 1) * 32;
  const leafHashes =
    fullBytes !== null
      ? fullBytes.slice(leafSpanOffset, leafSpanOffset + leafSpanLen)
      : await readRangeSlice(store, obKey, leafSpanOffset, leafSpanLen, layout.totalBytes);
  if (leafHashes === null || leafHashes.length !== leafSpanLen) return null;

  const proofPositions = computeRangeProofPositions(layout, firstLeaf, lastLeaf);
  const siblingsByLevel = new Map<number, { left?: Uint8Array; right?: Uint8Array }>();
  for (const pos of proofPositions) {
    const hash =
      fullBytes !== null
        ? fullBytes.slice(pos.offset, pos.offset + 32)
        : await readRangeSlice(store, obKey, pos.offset, 32, layout.totalBytes);
    if (hash === null || hash.length !== 32) return null;
    const slot = siblingsByLevel.get(pos.level) ?? {};
    if (pos.side === "left") slot.left = hash;
    else slot.right = hash;
    siblingsByLevel.set(pos.level, slot);
  }

  let nodes: Uint8Array[] = [];
  for (let i = 0; i <= lastLeaf - firstLeaf; i++) {
    nodes.push(leafHashes.slice(i * 32, (i + 1) * 32));
  }
  for (let level = 0; level < layout.levelCounts.length - 1; level++) {
    const slot = siblingsByLevel.get(level);
    if (slot?.left) nodes.unshift(slot.left);
    if (slot?.right) nodes.push(slot.right);
    const next: Uint8Array[] = [];
    for (let j = 0; j < nodes.length; j += 2) {
      if (j + 1 < nodes.length) {
        next.push(await sha256Parent(nodes[j], nodes[j + 1]));
      } else {
        next.push(nodes[j]);
      }
    }
    nodes = next;
  }
  if (nodes.length !== 1 || !timingSafeEqualBytes(nodes[0], header.merkleRoot)) return null;
  return leafHashes;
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

async function* iterateByteChunks(
  source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>,
): AsyncGenerator<Uint8Array> {
  if (typeof (source as ReadableStream<Uint8Array>).getReader === "function") {
    const reader = (source as ReadableStream<Uint8Array>).getReader();
    let doneFlag = false;
    try {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) {
          doneFlag = true;
          return;
        }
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

async function* chunkStreamIntoParts(
  source: ReadableStream<Uint8Array> | AsyncIterable<Uint8Array>,
  partSizeBytes: number,
): AsyncGenerator<Uint8Array> {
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
  private hmacKeyPromise?: Promise<CryptoKey>;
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
      throw new FailClosed(
        500,
        "object_plane_misconfigured",
        "partSizeBytes must be a positive integer <= R2_MAX_PART_BYTES",
      );
    }
    const maxParts = opts.maxParts ?? R2_MAX_PARTS;
    if (!Number.isSafeInteger(maxParts) || maxParts <= 0 || maxParts > R2_MAX_PARTS) {
      throw new FailClosed(500, "object_plane_misconfigured", "maxParts must be a positive integer <= R2_MAX_PARTS");
    }
    this.partition = opts.partition;
    this.primary = opts.bucket;
    this.replicaBuckets = (opts.replicas ?? []).map((r) => r.bucket);
    this.capabilityKey = opts.capabilityKey.slice();
    this.stagingTtlSeconds = opts.stagingTtlSeconds ?? R2_STAGING_TTL_SECONDS;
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
    const hasUnsafeChars =
      /[\u0000-\u001f\u007f\\]/.test(key) ||
      key.includes("..") ||
      key.includes("//") ||
      key.endsWith(".receipt.json") ||
      key.endsWith(".outboard");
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

  private getHmacKey(): Promise<CryptoKey> {
    if (this.hmacKeyPromise === undefined) {
      this.hmacKeyPromise = importHmacKey(this.capabilityKey);
    }
    return this.hmacKeyPromise;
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
        await this.getHmacKey(),
        stagingReceiptBinding(this.partition, stagingId, sha256, sizeBytes, etag),
      );
    }
    await this.primary.put(receiptKey(this.partition, stagingId), TEXT_ENCODER.encode(JSON.stringify(payload)));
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
    const sObKey = stagingOutboardKey(this.partition, stagingId);
    let etag: string | undefined;
    if (bytes.length > this.partSizeBytes && typeof this.primary.createMultipartUpload === "function") {
      const partCount = Math.ceil(bytes.length / this.partSizeBytes);
      if (partCount > this.maxParts)
        throw new FailClosed(
          413,
          "object_too_large",
          `object requires ${partCount} parts, exceeding max ${this.maxParts}`,
        );
      const upload = await this.primary.createMultipartUpload(sKey, { customMetadata: { stagedAt: receipt.stagedAt } });
      const parts: R2UploadedPartLike[] = [];
      try {
        for (let n = 1; n <= partCount; n++) {
          const start = (n - 1) * this.partSizeBytes;
          parts.push(
            await upload.uploadPart(n, bytes.subarray(start, Math.min(start + this.partSizeBytes, bytes.length))),
          );
        }
        etag = extractEtag(await upload.complete(parts));
      } catch (err) {
        await upload.abort().catch(() => {});
        throw err;
      }
    } else {
      etag = extractEtag(await this.primary.put(sKey, bytes));
    }
    if (bytes.length > R2_OUTBOARD_CHUNK_BYTES) {
      const outboardBuilder = new OutboardBuilder();
      await outboardBuilder.update(bytes);
      const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, sha);
      if (outboard !== null) await this.primary.put(sObKey, outboard);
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
    if (
      opts?.expectedSizeBytes !== undefined &&
      (!Number.isSafeInteger(opts.expectedSizeBytes) || opts.expectedSizeBytes < 0)
    ) {
      throw new FailClosed(400, "invalid_expected_size", "expectedSizeBytes must be a non-negative safe integer");
    }
    if (opts?.expectedSizeBytes !== undefined && opts.expectedSizeBytes > this.partSizeBytes * this.maxParts) {
      const expectedParts = Math.ceil(opts.expectedSizeBytes / this.partSizeBytes);
      throw new FailClosed(
        413,
        "object_too_large",
        `object requires ${expectedParts} parts, exceeding max ${this.maxParts}`,
      );
    }
    const stagedAt = opts?.now ?? new Date().toISOString();
    const expectedSizeBytes = opts?.expectedSizeBytes;
    const directTarget = opts?.expectedSha256 !== undefined;
    const hasher = createIncrementalSha256();
    const outboardBuilder = new OutboardBuilder();
    let totalBytes = 0;
    let pending: Uint8Array[] = [];
    let pendingLen = 0;
    let upload: R2MultipartUploadLike | undefined;
    let uploadKey = "";
    let tmpReceipt = "";
    let wroteTmpReceipt = false;
    let wroteStagingOutboardKey = "";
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
        throw new FailClosed(
          501,
          "multipart_unsupported",
          "bucket binding does not support createMultipartUpload for multi-part streaming",
        );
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
            await outboardBuilder.update(part);
            totalBytes += part.length;
            off += part.length;
            await flushFullPart(part);
            continue;
          }
          const take = Math.min(this.partSizeBytes - pendingLen, avail);
          const slice = chunk.slice(off, off + take);
          await hasher.update(slice);
          await outboardBuilder.update(slice);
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
        const receipt = await this.writeSinglePartStaging(sha, single, stagedAt);
        if (totalBytes > R2_OUTBOARD_CHUNK_BYTES) {
          const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, sha);
          if (outboard !== null) {
            const sObKey = stagingOutboardKey(this.partition, receipt.stagingId);
            await this.primary.put(sObKey, outboard);
            wroteStagingOutboardKey = sObKey;
          }
        }
        return receipt;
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
        try {
          finalEtag = await this.promoteTempStagedToCanonical(uploadKey, finalId, totalBytes, stagedAt);
        } finally {
          await Promise.all([
            this.primary.delete(uploadKey).catch(() => {}),
            this.primary.delete(tmpReceipt).catch(() => {}),
          ]);
        }
      }
      if (totalBytes > R2_OUTBOARD_CHUNK_BYTES) {
        const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, sha);
        if (outboard !== null) {
          const sObKey = stagingOutboardKey(this.partition, finalId);
          await this.primary.put(sObKey, outboard);
          wroteStagingOutboardKey = sObKey;
        }
      }
      await this.writeReceiptSidecar(finalId, stagedAt, sha, totalBytes, finalEtag);
      return { stagingId: finalId, contentId: sha, sizeBytes: totalBytes, sha256: sha, stagedAt };
    } catch (err) {
      await hasher.abort(err);
      if (upload && !completedUpload) await upload.abort().catch(() => {});
      if (!directTarget && uploadKey) await this.primary.delete(uploadKey).catch(() => {});
      if (!directTarget && wroteTmpReceipt) await this.primary.delete(tmpReceipt).catch(() => {});
      if (wroteStagingOutboardKey) await this.primary.delete(wroteStagingOutboardKey).catch(() => {});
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
      throw new FailClosed(
        413,
        "object_too_large",
        `object requires ${expectedParts} parts, exceeding max ${this.maxParts}`,
      );
    }
    const pubKey = publishedKey(this.partition, id);
    const hasher = createIncrementalSha256();
    const outboardBuilder = new OutboardBuilder();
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
        throw new FailClosed(
          501,
          "multipart_unsupported",
          "bucket binding does not support createMultipartUpload for multi-part publish",
        );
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
            await outboardBuilder.update(part);
            totalBytes += part.length;
            off += part.length;
            await flushFullPart(part);
            continue;
          }
          const take = Math.min(this.partSizeBytes - pendingLen, avail);
          const slice = chunk.slice(off, off + take);
          await hasher.update(slice);
          await outboardBuilder.update(slice);
          totalBytes += slice.length;
          pending.push(slice);
          pendingLen += slice.length;
          off += take;
        }
      }

      const sha = await hasher.digestHex();
      if (sha !== id || (expectedSizeBytes !== undefined && totalBytes !== expectedSizeBytes)) {
        throw new FailClosed(
          409,
          "publish_unverified",
          "streamed bytes fail checksum/size verification; nothing was published",
        );
      }

      if (!upload) {
        const single = pendingLen === 0 ? new Uint8Array(0) : concatChunks(pending, pendingLen);
        await this.primary.put(pubKey, single);
        if (totalBytes > R2_OUTBOARD_CHUNK_BYTES) {
          const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, id);
          if (outboard !== null) await this.primary.put(outboardKey(this.partition, id), outboard);
        }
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
      if (totalBytes > R2_OUTBOARD_CHUNK_BYTES) {
        const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, id);
        if (outboard !== null) await this.primary.put(outboardKey(this.partition, id), outboard);
      }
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

  private assertExpectedDigest(
    actualSha: string,
    actualBytes: number,
    expectedSha?: string,
    expectedSizeBytes?: number,
  ): void {
    if (expectedSha !== undefined && actualSha !== expectedSha) {
      throw new FailClosed(
        409,
        "staged_checksum_mismatch",
        `staged sha256 ${actualSha} does not match expected ${expectedSha}`,
      );
    }
    if (expectedSizeBytes !== undefined && actualBytes !== expectedSizeBytes) {
      throw new FailClosed(
        409,
        "staged_checksum_mismatch",
        `staged size ${actualBytes} does not match expected ${expectedSizeBytes}`,
      );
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
        throw new FailClosed(
          502,
          "staged_copy_failed",
          "server-side copyObject failed while promoting temporary staging object",
        );
      }
      return extractEtag(copied);
    }
    const createUpload = this.primary.createMultipartUpload;
    if (typeof createUpload !== "function")
      throw new FailClosed(501, "multipart_unsupported", "bucket binding does not support createMultipartUpload");
    const partCount = Math.ceil(totalBytes / this.partSizeBytes);
    if (partCount > this.maxParts)
      throw new FailClosed(
        413,
        "object_too_large",
        `object requires ${partCount} parts, exceeding max ${this.maxParts}`,
      );
    const upload = await createUpload.call(this.primary, finalKey, { customMetadata: { stagedAt } });
    const parts: R2UploadedPartLike[] = [];
    try {
      if (typeof upload.copyPart === "function") {
        let partNumber = 1;
        for (let offset = 0; offset < totalBytes; ) {
          const length = Math.min(this.partSizeBytes, totalBytes - offset);
          parts.push(await upload.copyPart(partNumber++, tmpKey, { offset, length }));
          offset += length;
        }
        return extractEtag(await upload.complete(parts));
      }
      let partNumber = 1;
      const firstLen = Math.min(this.partSizeBytes, totalBytes);
      const firstObj = await this.primary.get(tmpKey, { range: { offset: 0, length: firstLen } });
      if (!firstObj)
        throw new FailClosed(404, "staged_not_found", "temporary staged object disappeared before promotion");
      if (firstObj.range !== undefined) {
        if (!matchesExactRange(firstObj.range, 0, firstLen)) {
          await cancelBody(firstObj.body);
          throw new FailClosed(
            502,
            "staged_copy_failed",
            "range read mismatch while promoting temporary staging object",
          );
        }
        const firstBytes = await readCappedBody(firstObj.body, firstLen);
        if (firstBytes === null)
          throw new FailClosed(502, "staged_copy_failed", "truncated range while promoting staged object");
        parts.push(await upload.uploadPart(partNumber++, firstBytes));
        for (let offset = firstLen; offset < totalBytes; ) {
          const len = Math.min(this.partSizeBytes, totalBytes - offset);
          const sliceObj = await this.primary.get(tmpKey, { range: { offset, length: len } });
          if (!sliceObj || !sliceObj.range || !matchesExactRange(sliceObj.range, offset, len)) {
            if (sliceObj) await cancelBody(sliceObj.body);
            throw new FailClosed(
              502,
              "staged_copy_failed",
              "range read failed while promoting temporary staging object",
            );
          }
          const sliceBytes = await readCappedBody(sliceObj.body, len);
          if (sliceBytes === null)
            throw new FailClosed(502, "staged_copy_failed", "truncated slice while promoting temporary staging object");
          parts.push(await upload.uploadPart(partNumber++, sliceBytes));
          offset += len;
        }
      } else {
        let copiedBytes = 0;
        for await (const part of chunkStreamIntoParts(firstObj.body, this.partSizeBytes)) {
          if (partNumber > this.maxParts) {
            throw new FailClosed(
              413,
              "object_too_large",
              `staged object exceeded maximum multipart count (${this.maxParts})`,
            );
          }
          copiedBytes += part.length;
          if (copiedBytes > totalBytes) {
            throw new FailClosed(
              502,
              "staged_copy_failed",
              "temporary staged object exceeded expected size during promotion",
            );
          }
          parts.push(await upload.uploadPart(partNumber++, part));
        }
        if (copiedBytes !== totalBytes) {
          throw new FailClosed(
            502,
            "staged_copy_failed",
            `temporary staged object size ${copiedBytes} disagreed with expected ${totalBytes}`,
          );
        }
      }
      return extractEtag(await upload.complete(parts));
    } catch (err) {
      await upload.abort().catch(() => {});
      throw err;
    }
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
    const sObKey = stagingOutboardKey(this.partition, stagingId);
    const pubKey = publishedKey(this.partition, id);
    const pubObKey = outboardKey(this.partition, id);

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
          await this.getHmacKey(),
          stagingReceiptBinding(this.partition, stagingId, id, sidecar.sizeBytes, sidecar.etag),
        );
        if (timingSafeEqualStr(sidecar.mac, expectedMac)) {
          const copied = await this.primary.copyObject(sKey, pubKey, { ifMatch: sidecar.etag });
          if (copied && (copied.size === undefined || copied.size === sidecar.sizeBytes)) {
            if (sidecar.sizeBytes > R2_OUTBOARD_CHUNK_BYTES) {
              const obCopied = await this.primary.copyObject(sObKey, pubObKey);
              if (!obCopied) {
                const sObObj = await this.primary.get(sObKey);
                if (sObObj) {
                  const sObBytes = await readAllBytes(sObObj.body);
                  await this.primary.put(pubObKey, sObBytes);
                }
              }
              await this.primary.delete(sObKey).catch(() => {});
            }
            await Promise.all([this.primary.delete(sKey), this.primary.delete(rKey)]);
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
      throw new FailClosed(
        409,
        "publish_unverified",
        "staged bytes fail checksum/size verification; nothing was published",
      );
    }
    let publishedSize = 0;
    const outboardBuilder = new OutboardBuilder();
    if (staged.size > this.partSizeBytes) {
      if (typeof this.primary.createMultipartUpload !== "function") {
        await cancelBody(staged.body);
        throw new FailClosed(
          501,
          "multipart_unsupported",
          "bucket binding does not support createMultipartUpload for multi-part publish",
        );
      }
      const expectedParts = Math.ceil(staged.size / this.partSizeBytes);
      if (expectedParts > this.maxParts) {
        await cancelBody(staged.body);
        throw new FailClosed(
          413,
          "object_too_large",
          `staged object requires ${expectedParts} parts, exceeding max ${this.maxParts}`,
        );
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
          if (partNumber > this.maxParts)
            throw new FailClosed(413, "object_too_large", `multipart upload exceeded max ${this.maxParts} parts`);
          publishedSize += part.length;
          if (publishedSize > staged.size) {
            throw new FailClosed(
              409,
              "publish_unverified",
              "staged bytes fail checksum/size verification; nothing was published",
            );
          }
          await hasher.update(part);
          await outboardBuilder.update(part);
          parts.push(await upload.uploadPart(partNumber++, part));
        }
        if ((await hasher.digestHex()) !== id || publishedSize !== staged.size) {
          throw new FailClosed(
            409,
            "publish_unverified",
            "staged bytes fail checksum/size verification; nothing was published",
          );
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
      if (publishedSize > R2_OUTBOARD_CHUNK_BYTES) await outboardBuilder.update(bytes);
      await this.primary.put(pubKey, bytes);
    }
    if (publishedSize > R2_OUTBOARD_CHUNK_BYTES) {
      const outboard = await outboardBuilder.build(this.capabilityKey, this.partition, id);
      if (outboard !== null) await this.primary.put(pubObKey, outboard);
    }
    await Promise.all([this.primary.delete(sKey), this.primary.delete(rKey)]);
    await this.primary.delete(sObKey).catch(() => {});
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

  async readStream(
    contentId: string,
    capability: ObjectReadCapability,
    opts?: { now?: string; maxBytes?: number },
  ): Promise<ReadStreamResult> {
    const opened = await this.openVerifiedReplica(
      contentId,
      capability,
      opts?.now ?? new Date().toISOString(),
      opts?.maxBytes,
    );
    const body = opened.outboard
      ? this.createOutboardVerifiedRangeStream(
          opened.body,
          opened.outboard.leafHashes,
          opened.outboard.alignedStart,
          opened.outboard.alignedLen,
          opened.rangeStart,
          opened.rangeEnd,
          opened.outboard.chunkBytes,
        )
      : opened.serverSliced
        ? this.createBoundedSliceStream(opened.body, opened.rangeLength)
        : this.createVerifiedStream(
            opened.body,
            opened.id,
            opened.size,
            opened.isRanged ? opened.rangeStart : undefined,
            opened.isRanged ? opened.rangeEnd : undefined,
            opts?.maxBytes,
          );
    return {
      body,
      head: { contentId: opened.id, sizeBytes: opened.size, servedFromReplica: opened.servedFromReplica },
    };
  }

  private async openVerifiedReplica(
    contentId: string,
    capability: ObjectReadCapability,
    now: string,
    maxBytes?: number,
  ): Promise<{
    id: string;
    size: number;
    servedFromReplica: number;
    body: ReadableStream<Uint8Array>;
    isRanged: boolean;
    rangeStart: number;
    rangeEnd: number;
    rangeLength: number;
    serverSliced: boolean;
    outboard?: { leafHashes: Uint8Array; alignedStart: number; alignedLen: number; chunkBytes: number };
  }> {
    const id = parseContentId(contentId);
    await verifyReadCapability(this.capabilityKey, id, this.partition, capability, now);
    if (maxBytes !== undefined && (!Number.isSafeInteger(maxBytes) || maxBytes < 0)) {
      throw new FailClosed(400, "invalid_read_limit", "expected a non-negative byte limit");
    }
    const key = publishedKey(this.partition, id);
    const obKey = outboardKey(this.partition, id);
    const isRanged = capability.rangeStart !== undefined;
    const rangeStart = capability.rangeStart ?? 0;
    const rangeEnd = capability.rangeEnd ?? 0;
    const rangeLength = rangeEnd - rangeStart;
    let overLimit = false;
    const stores: R2BucketLike[] = [this.primary, ...this.replicaBuckets];
    for (let i = 0; i < stores.length; i++) {
      const store = stores[i] as R2ListableBucket;
      if (isRanged) {
        const ob = await loadAndVerifyOutboardHeader(store, obKey, id, this.partition, this.capabilityKey);
        if (ob.status === "corrupt") continue;
        if (ob.status === "valid") {
          if (rangeStart >= ob.header.sizeBytes || rangeEnd > ob.header.sizeBytes) {
            throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
          }
          if (maxBytes !== undefined && rangeLength > maxBytes) {
            overLimit = true;
            continue;
          }
          const firstLeaf = Math.floor(rangeStart / ob.header.chunkBytes);
          const lastLeaf = Math.floor((rangeEnd - 1) / ob.header.chunkBytes);
          const alignedStart = firstLeaf * ob.header.chunkBytes;
          const alignedEnd = Math.min(ob.header.sizeBytes, (lastLeaf + 1) * ob.header.chunkBytes);
          const alignedLen = alignedEnd - alignedStart;
          const leafHashes = await fetchAndVerifyRangeLeaves(
            store,
            obKey,
            ob.header,
            ob.layout,
            ob.fullBytes,
            firstLeaf,
            lastLeaf,
          );
          if (leafHashes === null) continue;
          const found = await store.get(key, { range: { offset: alignedStart, length: alignedLen } });
          if (!found) continue;
          if (!Number.isSafeInteger(found.size) || found.size !== ob.header.sizeBytes) {
            await cancelBody(found.body);
            continue;
          }
          if (found.range !== undefined) {
            if (!matchesExactRange(found.range, alignedStart, alignedLen)) {
              await cancelBody(found.body);
              continue;
            }
            return {
              id,
              size: ob.header.sizeBytes,
              servedFromReplica: i,
              body: found.body,
              isRanged,
              rangeStart,
              rangeEnd,
              rangeLength,
              serverSliced: true,
              outboard: { leafHashes, alignedStart, alignedLen, chunkBytes: ob.header.chunkBytes },
            };
          }
          if (maxBytes !== undefined && found.size > maxBytes) {
            await cancelBody(found.body);
            overLimit = true;
            continue;
          }
          return {
            id,
            size: found.size,
            servedFromReplica: i,
            body: found.body,
            isRanged,
            rangeStart,
            rangeEnd,
            rangeLength,
            serverSliced: false,
          };
        }
      }
      const found = isRanged
        ? await store.get(key, { range: { offset: rangeStart, length: rangeLength } })
        : await store.get(key);
      if (!found) continue;
      if (!Number.isSafeInteger(found.size) || found.size < 0) {
        await cancelBody(found.body);
        continue;
      }
      if (isRanged) {
        if (rangeStart >= found.size || rangeEnd > found.size) {
          await cancelBody(found.body);
          throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
        }
        if (maxBytes !== undefined && rangeLength > maxBytes) {
          await cancelBody(found.body);
          overLimit = true;
          continue;
        }
        if (found.range !== undefined) {
          if (!matchesExactRange(found.range, rangeStart, rangeLength)) {
            await cancelBody(found.body);
            continue;
          }
          return {
            id,
            size: found.size,
            servedFromReplica: i,
            body: found.body,
            isRanged,
            rangeStart,
            rangeEnd,
            rangeLength,
            serverSliced: true,
          };
        }
        if (maxBytes !== undefined && found.size > maxBytes) {
          await cancelBody(found.body);
          overLimit = true;
          continue;
        }
        return {
          id,
          size: found.size,
          servedFromReplica: i,
          body: found.body,
          isRanged,
          rangeStart,
          rangeEnd,
          rangeLength,
          serverSliced: false,
        };
      }
      if (maxBytes !== undefined && found.size > maxBytes) {
        await cancelBody(found.body);
        overLimit = true;
        continue;
      }
      return {
        id,
        size: found.size,
        servedFromReplica: i,
        body: found.body,
        isRanged: false,
        rangeStart: 0,
        rangeEnd: 0,
        rangeLength: 0,
        serverSliced: false,
      };
    }
    if (overLimit) throw new FailClosed(413, "object_too_large", "object exceeds the remaining byte limit");
    throw new FailClosed(404, "object_not_found", "no verified replica holds this content");
  }

  private createOutboardVerifiedRangeStream(
    source: ReadableStream<Uint8Array>,
    leafHashes: Uint8Array,
    alignedStart: number,
    alignedLen: number,
    rangeStart: number,
    rangeEnd: number,
    chunkBytes: number,
  ): ReadableStream<Uint8Array> {
    const reader = source.getReader();
    const chunkBuf = new Uint8Array(chunkBytes);
    let bufLen = 0;
    let seen = 0;
    let chunkIdx = 0;
    let released = false;
    const release = () => {
      if (!released) {
        released = true;
        reader.releaseLock();
      }
    };
    const fail = async (controller: ReadableStreamDefaultController<Uint8Array>, err: unknown, cancelSource = true) => {
      if (cancelSource) await reader.cancel().catch(() => {});
      release();
      controller.error(err);
    };
    const verifyAndEmit = async (
      controller: ReadableStreamDefaultController<Uint8Array>,
      chunk: Uint8Array,
      chunkOffset: number,
    ): Promise<boolean> => {
      const expected = leafHashes.subarray(chunkIdx * 32, (chunkIdx + 1) * 32);
      const actual = await sha256Leaf(chunk);
      if (expected.length !== 32 || !timingSafeEqualBytes(actual, expected)) {
        await fail(
          controller,
          new FailClosed(502, "corrupt_object_stream", "range chunk failed outboard SHA-256 verification"),
        );
        return false;
      }
      chunkIdx++;
      const absStart = alignedStart + chunkOffset;
      const absEnd = absStart + chunk.length;
      if (absEnd > rangeStart && absStart < rangeEnd) {
        const s = Math.max(0, rangeStart - absStart);
        const e = Math.min(chunk.length, rangeEnd - absStart);
        controller.enqueue(chunk.slice(s, e));
      }
      return true;
    };
    return new ReadableStream<Uint8Array>({
      async pull(controller) {
        let emitted = false;
        while (!emitted) {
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
            if (seen !== alignedLen) {
              await fail(
                controller,
                new FailClosed(502, "truncated_range_read", `range read ended at ${seen} of ${alignedLen} bytes`),
                false,
              );
              return;
            }
            if (bufLen > 0) {
              const tailOffset = seen - bufLen;
              const ok = await verifyAndEmit(controller, chunkBuf.subarray(0, bufLen), tailOffset);
              bufLen = 0;
              if (!ok) return;
            }
            release();
            controller.close();
            return;
          }
          let data: Uint8Array;
          try {
            data = toUint8Array(value);
          } catch (err) {
            await fail(controller, err);
            return;
          }
          if (data.length === 0) continue;
          if (seen + data.length > alignedLen) {
            await fail(
              controller,
              new FailClosed(502, "overlong_range_read", `range read exceeded expected ${alignedLen} bytes`),
            );
            return;
          }
          let off = 0;
          while (off < data.length) {
            const avail = data.length - off;
            if (bufLen === 0 && avail >= chunkBytes) {
              const chunkOffset = seen;
              seen += chunkBytes;
              const slice = data.subarray(off, off + chunkBytes);
              off += chunkBytes;
              const ok = await verifyAndEmit(controller, slice, chunkOffset);
              if (!ok) return;
              emitted = true;
              continue;
            }
            const take = Math.min(chunkBytes - bufLen, avail);
            chunkBuf.set(data.subarray(off, off + take), bufLen);
            bufLen += take;
            seen += take;
            off += take;
            if (bufLen === chunkBytes) {
              const chunkOffset = seen - chunkBytes;
              bufLen = 0;
              const ok = await verifyAndEmit(controller, chunkBuf, chunkOffset);
              if (!ok) return;
              emitted = true;
            }
          }
        }
      },
      async cancel() {
        await reader.cancel().catch(() => {});
        release();
      },
    });
  }

  private createBoundedSliceStream(
    source: ReadableStream<Uint8Array>,
    expectedLength: number,
  ): ReadableStream<Uint8Array> {
    const reader = source.getReader();
    let seen = 0;
    let released = false;
    const release = () => {
      if (!released) {
        released = true;
        reader.releaseLock();
      }
    };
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
          if (seen !== expectedLength)
            controller.error(
              new FailClosed(502, "truncated_range_read", `range read ended at ${seen} of ${expectedLength} bytes`),
            );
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
          controller.error(
            new FailClosed(502, "overlong_range_read", `range read exceeded expected ${expectedLength} bytes`),
          );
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
    source: ReadableStream<Uint8Array>,
    expectedId: string,
    expectedSize: number,
    rangeStart?: number,
    rangeEnd?: number,
    maxBytes?: number,
  ): ReadableStream<Uint8Array> {
    const reader = source.getReader();
    const hasher = createIncrementalSha256();
    let pos = 0;
    let released = false;
    const release = () => {
      if (!released) {
        released = true;
        reader.releaseLock();
      }
    };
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
              controller.error(
                new FailClosed(502, "corrupt_object_stream", "streamed object failed SHA-256 verification"),
              );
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
          if (rangeStart === undefined) {
            controller.enqueue(chunk);
            return;
          }
          if (chunkEnd > rangeStart && chunkStart < (rangeEnd as number)) {
            controller.enqueue(
              chunk.subarray(
                Math.max(0, rangeStart - chunkStart),
                Math.min(chunk.length, (rangeEnd as number) - chunkStart),
              ),
            );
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
    contentId: string,
    capability: ObjectReadCapability,
    now: string,
    maxBytes?: number,
  ): Promise<ReadResult> {
    const id = parseContentId(contentId);
    await verifyReadCapability(this.capabilityKey, id, this.partition, capability, now);
    const key = publishedKey(this.partition, id);
    const obKey = outboardKey(this.partition, id);
    const isRanged = capability.rangeStart !== undefined;
    const rangeStart = capability.rangeStart ?? 0;
    const rangeEnd = capability.rangeEnd ?? 0;
    const rangeLength = rangeEnd - rangeStart;
    let overLimit = false;
    const stores: R2BucketLike[] = [this.primary, ...this.replicaBuckets];
    for (let i = 0; i < stores.length; i++) {
      const store = stores[i] as R2ListableBucket;
      if (isRanged) {
        const ob = await loadAndVerifyOutboardHeader(store, obKey, id, this.partition, this.capabilityKey);
        if (ob.status === "corrupt") continue;
        if (ob.status === "valid") {
          if (rangeStart >= ob.header.sizeBytes || rangeEnd > ob.header.sizeBytes) {
            throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
          }
          if (maxBytes !== undefined && rangeLength > maxBytes) {
            overLimit = true;
            continue;
          }
          const firstLeaf = Math.floor(rangeStart / ob.header.chunkBytes);
          const lastLeaf = Math.floor((rangeEnd - 1) / ob.header.chunkBytes);
          const alignedStart = firstLeaf * ob.header.chunkBytes;
          const alignedEnd = Math.min(ob.header.sizeBytes, (lastLeaf + 1) * ob.header.chunkBytes);
          const alignedLen = alignedEnd - alignedStart;
          const leafHashes = await fetchAndVerifyRangeLeaves(
            store,
            obKey,
            ob.header,
            ob.layout,
            ob.fullBytes,
            firstLeaf,
            lastLeaf,
          );
          if (leafHashes === null) continue;
          const found = await store.get(key, { range: { offset: alignedStart, length: alignedLen } });
          if (!found) continue;
          if (!Number.isSafeInteger(found.size) || found.size !== ob.header.sizeBytes) {
            await cancelBody(found.body);
            continue;
          }
          let aligned: Uint8Array | null;
          if (found.range !== undefined) {
            if (!matchesExactRange(found.range, alignedStart, alignedLen)) {
              await cancelBody(found.body);
              continue;
            }
            aligned = await readCappedBody(found.body, alignedLen);
          } else {
            const full = await readCappedBody(found.body, found.size);
            aligned = full === null ? null : full.slice(alignedStart, alignedEnd);
          }
          if (aligned === null || aligned.length !== alignedLen) continue;
          let chunksValid = true;
          for (let idx = 0; idx <= lastLeaf - firstLeaf; idx++) {
            const chunkOff = idx * ob.header.chunkBytes;
            const chunkSlice = aligned.subarray(chunkOff, Math.min(alignedLen, chunkOff + ob.header.chunkBytes));
            const actual = await sha256Leaf(chunkSlice);
            const expected = leafHashes.subarray(idx * 32, (idx + 1) * 32);
            if (!timingSafeEqualBytes(actual, expected)) {
              chunksValid = false;
              break;
            }
          }
          if (!chunksValid) continue;
          return {
            bytes: aligned.slice(rangeStart - alignedStart, rangeEnd - alignedStart),
            head: { contentId: id, sizeBytes: ob.header.sizeBytes, servedFromReplica: i },
          };
        }
      }
      const found = isRanged
        ? await store.get(key, { range: { offset: rangeStart, length: rangeLength } })
        : await store.get(key);
      if (!found) continue;
      if (isRanged) {
        if (!Number.isSafeInteger(found.size) || found.size < 0) {
          await cancelBody(found.body);
          continue;
        }
        if (rangeStart >= found.size || rangeEnd > found.size) {
          await cancelBody(found.body);
          throw new FailClosed(416, "range_not_satisfiable", "capability range lies outside the object");
        }
        if (found.range !== undefined) {
          if (!matchesExactRange(found.range, rangeStart, rangeLength)) {
            await cancelBody(found.body);
            continue;
          }
          if (maxBytes !== undefined && rangeLength > maxBytes) {
            await cancelBody(found.body);
            overLimit = true;
            continue;
          }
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
      const bytes =
        maxBytes === undefined ? await readAllBytes(found.body) : await readCappedBody(found.body, found.size);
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
    const obKey = outboardKey(this.partition, id);
    let existed = false;
    for (const store of [this.primary, ...this.replicaBuckets]) {
      const meta = await store.head(key);
      if (meta !== null && meta !== undefined) {
        existed = true;
        await store.delete(key);
      }
      const obMeta = await store.head(obKey);
      if (obMeta !== null && obMeta !== undefined) {
        await store.delete(obKey);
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
    const reapedOutboards = new Set<string>();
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
          const sObKey = stagingOutboardKey(this.partition, stagingId);
          await this.primary.delete(key);
          await this.primary.delete(sObKey).catch(() => {});
          reapedReceipts.add(key);
          reapedOutboards.add(sObKey);
          reaped++;
        }
        continue;
      }
      if (key.endsWith(".outboard")) {
        if (reapedOutboards.has(key)) continue;
        const stagingId = key.slice(prefix.length, -".outboard".length);
        if (!STAGING_ID_RE.test(stagingId) && !TMP_STAGING_ID_RE.test(stagingId)) continue;
        const dataKey = stagingKey(this.partition, stagingId);
        const rKey = receiptKey(this.partition, stagingId);
        const dataMeta = await this.primary.head(dataKey);
        if (dataMeta !== null && dataMeta !== undefined) continue;
        const receiptMeta = await this.primary.head(rKey);
        if (receiptMeta !== null && receiptMeta !== undefined) continue;
        await this.primary.delete(key);
        reapedOutboards.add(key);
        reaped++;
        continue;
      }
      const stagingId = key.slice(prefix.length);
      if (!STAGING_ID_RE.test(stagingId) && !TMP_STAGING_ID_RE.test(stagingId)) continue;
      const rKey = receiptKey(this.partition, stagingId);
      const sObKey = stagingOutboardKey(this.partition, stagingId);
      const sidecar = await readJson(this.primary, rKey);
      const stagedAt = typeof sidecar?.stagedAt === "string" ? sidecar.stagedAt : null;
      const stagedAtMs = stagedAt === null ? Number.NaN : Date.parse(stagedAt);
      // A staged copy with no receipt sidecar or unparseable stagedAt is
      // incomplete/corrupt staging (verify() rejects missing receipts with
      // staging_receipt_missing), so reaping it is safe.
      if (Number.isNaN(stagedAtMs) || stagedAtMs < cutoffMs) {
        await this.primary.delete(key);
        await this.primary.delete(rKey);
        await this.primary.delete(sObKey).catch(() => {});
        reapedReceipts.add(rKey);
        reapedOutboards.add(sObKey);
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
        throw new FailClosed(
          409,
          "staged_checksum_mismatch",
          `staged stream size ${sizeBytes} disagrees with metadata size ${staged.size}`,
        );
      }
      const sha = await hasher.digestHex();
      return { stagingId, contentId: sha, sizeBytes, sha256: sha, stagedAt: sidecar.stagedAt };
    } catch (err) {
      await hasher.abort(err);
      throw err;
    }
  }
}
