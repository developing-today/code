// Issue #12804 (component F slice 2 of #9084): the R2 object-plane
// adapter against the real contract, proven by running the shared
// adapter conformance suite (object-plane-conformance.ts -- the same
// runner the RustFS adapter of component I, #9087, will use) over an
// in-memory R2BucketLike, plus R2-specific assertions on the
// capability matrix, partition key isolation, audit emission, and
// publish retry-safety.
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EU_PRIVATE,
  objectPlaneConformanceCases,
  US_PRIVATE,
  type AdapterFactory,
  type TestObjectBackend,
} from "../src/object-plane-conformance.ts";
import { mintReadCapability, sha256Hex } from "../src/object-plane.ts";
import {
  createIncrementalSha256,
  R2ObjectPlaneAdapter,
  R2_MAX_PART_BYTES,
  R2_MAX_PARTS,
  R2_OUTBOARD_CHUNK_BYTES,
  R2_OUTBOARD_HEADER_BYTES,
  Sha256,
  type R2GetOptionsLike,
  type R2ListableBucket,
  type R2MultipartUploadLike,
  type R2RangeLike,
  type R2UploadedPartLike,
} from "../src/object-plane-r2.ts";
import type { Partition } from "../src/references.ts";
import { FailClosed } from "../src/routing.ts";

const KEY = Uint8Array.from({ length: 32 }, (_, i) => (i * 13 + 5) & 0xff);
const NOW = "2026-11-24T12:00:00.000Z";
const FUTURE = "2030-01-01T00:00:00.000Z";
const PAYLOAD = new TextEncoder().encode("r2 adapter case payload");

function streamOf(bytes: Uint8Array, chunkSize = bytes.length || 1): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (let off = 0; off < bytes.length; off += chunkSize) {
        controller.enqueue(bytes.subarray(off, Math.min(off + chunkSize, bytes.length)));
      }
      controller.close();
    },
  });
}

/** An R2BucketLike over a conformance backend. The adapter under
 *  test only ever sees this binding surface. */
function asR2Bucket(backend: TestObjectBackend): R2ListableBucket {
  return {
    head: async (key: string) => {
      const found = await backend.head(key);
      return found === null ? null : { size: found.size };
    },
    get: async (key: string) => {
      const found = await backend.get(key);
      return found === null ? null : { body: streamOf(found.bytes), size: found.size };
    },
    put: async (key: string, value: ArrayBuffer | Uint8Array) => {
      await backend.put(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    delete: (key: string) => backend.delete(key),
    list: async ({ prefix }) => ({
      objects: (await backend.list(prefix)).map((key) => ({ key })),
      truncated: false,
    }),
  };
}

class MapBackend implements TestObjectBackend {
  objects = new Map<string, Uint8Array>();

  async head(key: string) {
    const found = this.objects.get(key);
    return found === undefined ? null : { size: found.length };
  }

  async get(key: string) {
    const found = this.objects.get(key);
    return found === undefined ? null : { bytes: found.slice(), size: found.length };
  }

  async put(key: string, bytes: Uint8Array) {
    this.objects.set(key, bytes.slice());
  }

  async delete(key: string) {
    this.objects.delete(key);
  }

  async list(prefix: string) {
    return [...this.objects.keys()].filter((k) => k.startsWith(prefix)).sort();
  }
}

const factory: AdapterFactory = (key, primary, replicas, partition) =>
  new R2ObjectPlaneAdapter({
    bucket: asR2Bucket(primary),
    replicas: (replicas ?? []).map((backend) => ({ bucket: asR2Bucket(backend) })),
    partition: partition ?? US_PRIVATE,
    capabilityKey: key,
  });

for (const c of objectPlaneConformanceCases(factory)) {
  test(`conformance: ${c.name}`, () => c.run());
}

function makeAdapter(partition: Partition = US_PRIVATE, audit?: (e: { epoch: string }) => void) {
  const backend = new MapBackend();
  const adapter = new R2ObjectPlaneAdapter({
    bucket: asR2Bucket(backend),
    partition,
    capabilityKey: KEY,
    audit: audit as never,
  });
  return { adapter, backend };
}

test("R2 capability matrix records the binding's honest limits", () => {
  const { adapter } = makeAdapter();
  const matrix = adapter.capabilities();
  assert.equal(matrix.provider, "r2");
  assert.equal(matrix.conditionalWrite, "none");
  assert.equal(matrix.rangeReads, "server");
  assert.deepEqual(matrix.multipart, { supported: false });
  assert.equal(matrix.cdnEligible, false);
  assert.equal(matrix.readAfterWrite, true);
  assert.ok(matrix.stagingTtlSeconds > 0);
  assert.ok(matrix.notes.some((n) => n.includes("range metadata and exact byte length only")));

  const mpR2 = new RichMemoryR2();
  const mpAdapter = new R2ObjectPlaneAdapter({ bucket: mpR2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  assert.deepEqual(mpAdapter.capabilities().multipart, {
    supported: true,
    maxPartBytes: R2_MAX_PART_BYTES,
    maxParts: R2_MAX_PARTS,
  });
});

test("R2 keys carry the partition prefix and partitions are isolated in one bucket", async () => {
  const backend = new MapBackend();
  const usAdapter = new R2ObjectPlaneAdapter({
    bucket: asR2Bucket(backend),
    partition: US_PRIVATE,
    capabilityKey: KEY,
  });
  const euAdapter = new R2ObjectPlaneAdapter({
    bucket: asR2Bucket(backend),
    partition: EU_PRIVATE,
    capabilityKey: KEY,
  });
  const receipt = await usAdapter.putStaged(PAYLOAD, { now: NOW });
  await usAdapter.publish(receipt.stagingId, receipt.contentId);
  assert.ok(
    [...backend.objects.keys()].every((k) => k.includes("/us/tenant-private/")),
    "us keys stay in the us partition",
  );
  assert.equal(await euAdapter.head(receipt.contentId), null, "eu partition sees none of it");
  // A capability minted for the eu partition is well-formed there --
  // the object simply does not exist in that partition's namespace.
  const foreignCap = await mintReadCapability(KEY, {
    contentId: receipt.contentId,
    partition: EU_PRIVATE,
    expiresAt: FUTURE,
  });
  await assert.rejects(() => euAdapter.read(receipt.contentId, foreignCap, { now: NOW }), /no verified replica/);
  // And a us-minted capability presented to the eu adapter is refused
  // as cross-partition before any backend read.
  const usCap = await mintReadCapability(KEY, {
    contentId: receipt.contentId,
    partition: US_PRIVATE,
    expiresAt: FUTURE,
  });
  await assert.rejects(() => euAdapter.read(receipt.contentId, usCap, { now: NOW }), /different partition/);
});

test("R2 publish is retry-safe after the staged copy is dropped", async () => {
  const { adapter } = makeAdapter();
  const receipt = await adapter.putStaged(PAYLOAD, { now: NOW });
  const first = await adapter.publish(receipt.stagingId, receipt.contentId);
  assert.equal(first.sizeBytes, PAYLOAD.length);
  // The success response was "lost": retrying converges on the
  // published object instead of failing on the missing stage.
  const second = await adapter.publish(receipt.stagingId, receipt.contentId);
  assert.equal(second.contentId, receipt.contentId);
  assert.equal(second.sizeBytes, PAYLOAD.length);
});

test("R2 fenced deletes emit audit events with the epoch", async () => {
  const events: { contentId: string; epoch: string; existed: boolean }[] = [];
  const { adapter } = makeAdapter(US_PRIVATE, (e) =>
    events.push(e as { contentId: string; epoch: string; existed: boolean }),
  );
  const receipt = await adapter.putStaged(PAYLOAD, { now: NOW });
  await adapter.publish(receipt.stagingId, receipt.contentId);
  await adapter.deleteReplica(receipt.contentId, { epoch: "epoch-7", reverifiedAt: NOW }, { now: NOW });
  assert.equal(events.length, 1);
  assert.equal(events[0].contentId, receipt.contentId);
  assert.equal(events[0].epoch, "epoch-7");
  assert.equal(events[0].existed, true);
});

test("R2 adapter refuses an empty capability key at construction", () => {
  assert.throws(
    () =>
      new R2ObjectPlaneAdapter({
        bucket: asR2Bucket(new MapBackend()),
        partition: US_PRIVATE,
        capabilityKey: new Uint8Array(0),
      }),
    /capability key must not be empty/,
  );
});

test("staging cleanup follows native R2 cursors across a short page and stays in its partition", async () => {
  // Oracle: only the old, in-partition staging pair disappears.
  const backend = new MapBackend();
  const bucket = asR2Bucket(backend);
  const plane = new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: KEY });
  const staged = await plane.putStaged(PAYLOAD, { now: NOW });
  const foreign = `staging/eu/tenant-private/${staged.stagingId}`;
  await backend.put(foreign, PAYLOAD);
  const cursors: (string | undefined)[] = [];
  bucket.list = async ({ prefix, cursor }) => {
    assert.equal(prefix, "staging/us/tenant-private/");
    cursors.push(cursor);
    if (cursor === undefined) return { objects: [{ key: foreign }], truncated: true, cursor: "second" };
    return { objects: (await backend.list(prefix)).map((key) => ({ key })), truncated: false };
  };
  assert.deepEqual(await plane.reapStaging(FUTURE), { reaped: 1 });
  assert.deepEqual(cursors, [undefined, "second"]);
  assert.deepEqual([...backend.objects.keys()], [foreign]);
  bucket.list = async () => ({ objects: [], truncated: true, cursor: "loop" });
  await assert.rejects(plane.reapStaging(FUTURE), { code: "r2_list_cursor_invalid" });
});

async function readStreamAll(stream: ReadableStream<Uint8Array>): Promise<Uint8Array> {
  const chunks: Uint8Array[] = [];
  const reader = stream.getReader();
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const out = new Uint8Array(chunks.reduce((s, c) => s + c.length, 0));
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

class RichMemoryR2 {
  backend = new MapBackend();
  uploads = new Map<
    string,
    {
      key: string;
      uploadId: string;
      aborted: boolean;
      completed: boolean;
      parts: Map<number, { etag: string; bytes: Uint8Array }>;
    }
  >();
  getCalls: Array<{ key: string; range?: R2RangeLike; bytesServed: number }> = [];
  totalBytesServed = 0;
  multipartCreates = 0;
  multipartAborts = 0;
  multipartCompletes = 0;
  private seq = 0;
  private failAt?: number;
  private omitRange: boolean;
  private omitMp: boolean;
  constructor(opts: { failUploadPartAt?: number; omitServerRange?: boolean; omitMultipart?: boolean } = {}) {
    this.failAt = opts.failUploadPartAt;
    this.omitRange = opts.omitServerRange ?? false;
    this.omitMp = opts.omitMultipart ?? false;
  }
  activeUploadCount() {
    return [...this.uploads.values()].filter((u) => !u.aborted && !u.completed).length;
  }
  asBucket(): R2ListableBucket {
    const self = this;
    const handle = (s: {
      key: string;
      uploadId: string;
      aborted: boolean;
      completed: boolean;
      parts: Map<number, { etag: string; bytes: Uint8Array }>;
    }): R2MultipartUploadLike => ({
      key: s.key,
      uploadId: s.uploadId,
      uploadPart: async (partNumber, value) => {
        if (s.aborted || s.completed) throw new Error("closed");
        if (self.failAt === partNumber) throw new Error(`injected uploadPart failure at part ${partNumber}`);
        const bytes =
          value instanceof ReadableStream
            ? await readStreamAll(value as ReadableStream<Uint8Array>)
            : value instanceof Uint8Array
              ? value.slice()
              : new Uint8Array(value as ArrayBuffer);
        const etag = `p${partNumber}-${bytes.length}`;
        s.parts.set(partNumber, { etag, bytes });
        return { partNumber, etag };
      },
      abort: async () => {
        if (!s.aborted && !s.completed) {
          s.aborted = true;
          s.parts.clear();
          self.multipartAborts++;
        }
      },
      complete: async (uploaded: R2UploadedPartLike[]) => {
        if (s.aborted || s.completed) throw new Error("closed");
        const chunks = [...uploaded]
          .sort((a, b) => a.partNumber - b.partNumber)
          .map((p) => {
            const st = s.parts.get(p.partNumber);
            if (!st || st.etag !== p.etag) throw new Error(`bad part ${p.partNumber}`);
            return st.bytes;
          });
        const out = new Uint8Array(chunks.reduce((acc, c) => acc + c.length, 0));
        let off = 0;
        for (const c of chunks) {
          out.set(c, off);
          off += c.length;
        }
        await self.backend.put(s.key, out);
        s.completed = true;
        s.parts.clear();
        self.multipartCompletes++;
        return { key: s.key, size: out.length };
      },
    });
    const bucket: R2ListableBucket = {
      head: (k) => self.backend.head(k),
      get: async (key: string, options?: R2GetOptionsLike) => {
        const found = await self.backend.get(key);
        if (!found) return null;
        if (!self.omitRange && options?.range && !("suffix" in options.range)) {
          const offset = Math.max(0, options.range.offset ?? 0);
          const length =
            options.range.length === undefined
              ? Math.max(0, found.bytes.length - offset)
              : Math.max(0, Math.min(options.range.length, Math.max(0, found.bytes.length - offset)));
          const sliced = found.bytes.slice(offset, offset + length);
          self.getCalls.push({ key, range: options.range, bytesServed: sliced.length });
          self.totalBytesServed += sliced.length;
          return { body: streamOf(sliced, 256), size: found.size, range: { offset, length } };
        }
        self.getCalls.push({ key, range: options?.range, bytesServed: found.bytes.length });
        self.totalBytesServed += found.bytes.length;
        return { body: streamOf(found.bytes, 256), size: found.size };
      },
      put: async (k, v) => self.backend.put(k, v instanceof Uint8Array ? v : new Uint8Array(v)),
      delete: (k) => self.backend.delete(k),
      list: async ({ prefix }) => ({
        objects: (await self.backend.list(prefix)).map((key) => ({ key })),
        truncated: false,
      }),
    };
    if (!self.omitMp) {
      bucket.createMultipartUpload = async (key) => {
        const uploadId = `u_${++self.seq}`;
        const s = { key, uploadId, parts: new Map(), aborted: false, completed: false };
        self.uploads.set(`${key}::${uploadId}`, s);
        self.multipartCreates++;
        return handle(s);
      };
      bucket.resumeMultipartUpload = (key, uploadId) => {
        const s = self.uploads.get(`${key}::${uploadId}`);
        if (!s) throw new Error(`unknown ${uploadId}`);
        return handle(s);
      };
    }
    return bucket;
  }
}

test("oracle: pure-TS incremental Sha256 matches WebCrypto crypto.subtle across random chunkings", async () => {
  let state = 0x9e3779b9;
  const nextU32 = () => ((state ^= state << 13), (state ^= state >>> 17), (state ^= state << 5), state >>> 0);
  for (const len of [0, 1, 55, 56, 63, 64, 65, 128, 4097, 131_073]) {
    const data = Uint8Array.from({ length: len }, () => nextU32() & 0xff);
    const hasher = new Sha256();
    for (let off = 0; off < len; ) {
      const end = Math.min(len, off + 1 + (nextU32() % 97));
      hasher.update(data.subarray(off, end));
      off = end;
    }
    assert.equal(hasher.digestHex(), await sha256Hex(data), `length ${len}`);
  }
});

test("multipart putStaged, verify, multipart publish, server range reads, and 416", async () => {
  // Oracle: multipart staging+publish preserves exact SHA-256; server range read transfers O(rangeLen) bytes vs payload.length.
  const r2 = new RichMemoryR2();
  const plane = new R2ObjectPlaneAdapter({
    bucket: r2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 1024,
  });
  const payload = Uint8Array.from({ length: 3500 }, (_, i) => (i * 29 + 3) & 0xff);
  const sha = await sha256Hex(payload);
  const rec = await plane.putStaged(payload, { now: NOW });
  assert.equal(rec.contentId, sha);
  assert.equal(r2.multipartCreates, 1);
  assert.equal((await plane.verify(rec.stagingId, { sizeBytes: payload.length, sha256: sha })).sha256, sha);
  assert.equal((await plane.publish(rec.stagingId, rec.contentId, { now: NOW })).sizeBytes, payload.length);
  assert.equal(r2.multipartCreates, 2);
  assert.equal(r2.activeUploadCount(), 0);

  r2.getCalls = [];
  r2.totalBytesServed = 0;
  const cap = await plane.mintCapability({
    contentId: rec.contentId,
    expiresAt: FUTURE,
    rangeStart: 900,
    rangeEnd: 1150,
  });
  assert.deepEqual((await plane.read(rec.contentId, cap, { now: NOW })).bytes, payload.subarray(900, 1150));
  assert.equal(r2.totalBytesServed, 250);
  assert.deepEqual(r2.getCalls[0]?.range, { offset: 900, length: 250 });

  r2.totalBytesServed = 0;
  assert.deepEqual(
    await readStreamAll((await plane.readStream(rec.contentId, cap, { now: NOW })).body),
    payload.subarray(900, 1150),
  );
  assert.equal(r2.totalBytesServed, 250);

  const oob = await plane.mintCapability({
    contentId: rec.contentId,
    expiresAt: FUTURE,
    rangeStart: 3000,
    rangeEnd: 4000,
  });
  await assert.rejects(
    plane.read(rec.contentId, oob, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 416,
  );
});

test("putStagedStream streams unknown-hash ReadableStream and known-hash AsyncIterable", async () => {
  // Oracle: unknown-hash ReadableStream (tmp_->stg_) and known-hash AsyncIterable converge on crypto.subtle SHA-256 and exact bytes.
  const r2 = new RichMemoryR2();
  const plane = new R2ObjectPlaneAdapter({
    bucket: r2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
    newId: () => "fixed01",
  });
  const payload = Uint8Array.from({ length: 2300 }, (_, i) => (i * 17 + 11) & 0xff);
  const sha = await sha256Hex(payload);

  const unk = await plane.putStagedStream(streamOf(payload, 137), { now: NOW });
  assert.equal(unk.stagingId, `stg_${sha}`);
  assert.deepEqual(
    [...r2.backend.objects.keys()].filter((k) => k.includes("/tmp_")),
    [],
  );

  async function* asyncChunks() {
    for (let off = 0; off < payload.length; off += 300)
      yield payload.subarray(off, Math.min(off + 300, payload.length));
  }
  const createsBefore = r2.multipartCreates;
  const known = await plane.putStagedStream(asyncChunks(), {
    now: NOW,
    expectedSha256: sha,
    expectedSizeBytes: payload.length,
  });
  assert.equal(known.stagingId, `stg_${sha}`);
  assert.equal(r2.multipartCreates - createsBefore, 1);
  await plane.publish(known.stagingId, known.contentId, { now: NOW });
  const full = await plane.readStream(sha, await plane.mintCapability({ contentId: sha, expiresAt: FUTURE }), {
    now: NOW,
  });
  assert.deepEqual(await readStreamAll(full.body), payload);
});

test("multipart abort-on-failure, maxParts 413, resumeMultipartUpload, legacy fallback, and tmp_* reaping", async () => {
  // Oracle: upload failures and tampered bytes abort multipart before complete() (0 leaked uploads, null head); 413/403/legacy fallback hold.
  const payload = Uint8Array.from({ length: 2048 }, (_, i) => (i * 7 + 1) & 0xff);
  const sha = await sha256Hex(payload);

  const r2Fail = new RichMemoryR2({ failUploadPartAt: 2 });
  const pFail = new R2ObjectPlaneAdapter({
    bucket: r2Fail.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
  });
  await assert.rejects(
    pFail.putStagedStream(streamOf(payload, 256), { now: NOW }),
    /injected uploadPart failure at part 2/,
  );
  assert.equal(r2Fail.activeUploadCount(), 0);
  assert.ok(r2Fail.multipartAborts >= 1);
  assert.equal(r2Fail.backend.objects.size, 0);

  const r2Tampered = new RichMemoryR2();
  const pTampered = new R2ObjectPlaneAdapter({
    bucket: r2Tampered.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
  });
  const rec = await pTampered.putStaged(payload, { now: NOW });
  const sKey = `staging/us/tenant-private/${rec.stagingId}`;
  const bad = r2Tampered.backend.objects.get(sKey)!.slice();
  bad[1500] ^= 0xff;
  r2Tampered.backend.objects.set(sKey, bad);
  const abortsBefore = r2Tampered.multipartAborts,
    completesBefore = r2Tampered.multipartCompletes;
  await assert.rejects(
    pTampered.publish(rec.stagingId, sha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.code === "publish_unverified",
  );
  assert.equal(r2Tampered.multipartAborts, abortsBefore + 1);
  assert.equal(r2Tampered.multipartCompletes, completesBefore);
  assert.equal(await pTampered.head(sha), null);

  const r2Cap = new RichMemoryR2();
  const pCap = new R2ObjectPlaneAdapter({
    bucket: r2Cap.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    maxParts: 4,
  });
  await assert.rejects(
    pCap.putStaged(new Uint8Array(600), { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 413,
  );
  await assert.rejects(
    pCap.putStagedStream(streamOf(new Uint8Array(600), 64), { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 413,
  );

  const b = r2Cap.asBucket();
  const up = await b.createMultipartUpload!("staging/us/tenant-private/tmp_resume");
  const p1 = await up.uploadPart(1, new Uint8Array([1, 2, 3]));
  const res = pCap.resumeMultipartUpload("staging/us/tenant-private/tmp_resume", up.uploadId);
  const p2 = await res.uploadPart(2, new Uint8Array([4, 5]));
  await res.complete([p1, p2]);
  assert.deepEqual(
    (await r2Cap.backend.get("staging/us/tenant-private/tmp_resume"))?.bytes,
    new Uint8Array([1, 2, 3, 4, 5]),
  );
  assert.throws(
    () => pCap.resumeMultipartUpload("staging/eu/tenant-private/tmp_foreign", up.uploadId),
    (e: unknown) => e instanceof FailClosed && e.status === 403,
  );
  await r2Cap.backend.put("staging/us/tenant-private/tmp_crashed_upload", new Uint8Array([9, 8, 7]));
  assert.equal((await pCap.reapStaging(FUTURE)).reaped, 2);

  const legacyR2 = new RichMemoryR2({ omitServerRange: true, omitMultipart: true });
  const legacyPlane = new R2ObjectPlaneAdapter({
    bucket: legacyR2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
  });
  const lPayload = Uint8Array.from({ length: 1000 }, (_, i) => i & 0xff);
  const lRec = await legacyPlane.putStaged(lPayload, { now: NOW });
  await legacyPlane.publish(lRec.stagingId, lRec.contentId, { now: NOW });
  const lCap = await legacyPlane.mintCapability({
    contentId: lRec.contentId,
    expiresAt: FUTURE,
    rangeStart: 100,
    rangeEnd: 250,
  });
  assert.deepEqual((await legacyPlane.read(lRec.contentId, lCap, { now: NOW })).bytes, lPayload.subarray(100, 250));
  assert.deepEqual(
    await readStreamAll((await legacyPlane.readStream(lRec.contentId, lCap, { now: NOW })).body),
    lPayload.subarray(100, 250),
  );
});

test("regression: H1 tmpReceipt cleanup, H2 promote bounds, H3 tiny alloc, M1 traversal, M3 pre-check, M4 publish cap, M5 lock release, L1 cancelBody", async () => {
  // Oracle: adversarial edge cases fail closed without orphaned receipts, corruption, 8 MiB eager allocs, locked streams, or masked errors.
  const payload = Uint8Array.from({ length: 300 }, (_, i) => (i * 11 + 5) & 0xff);
  const sha = await sha256Hex(payload);

  // H1: createMultipartUpload failure leaves zero tmp_*.receipt.json orphans, and reapStaging cleans orphaned expired tmp receipts.
  const r2H1 = new RichMemoryR2();
  const bH1 = r2H1.asBucket();
  bH1.createMultipartUpload = async () => {
    throw new Error("create_multipart_fail");
  };
  const pH1 = new R2ObjectPlaneAdapter({
    bucket: bH1,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    newId: () => "leak01",
  });
  await assert.rejects(pH1.putStagedStream(streamOf(payload, 64), { now: NOW }), /create_multipart_fail/);
  assert.deepEqual([...r2H1.backend.objects.keys()], []);
  await r2H1.backend.put(
    "staging/us/tenant-private/tmp_orphan.receipt.json",
    new TextEncoder().encode(JSON.stringify({ stagedAt: NOW })),
  );
  assert.deepEqual(await pH1.reapStaging(FUTURE), { reaped: 1 });
  assert.deepEqual([...r2H1.backend.objects.keys()], []);

  // H2a: promoteTempStagedToCanonical rejects mismatched firstObj.range instead of silently publishing truncated data.
  const r2H2a = new RichMemoryR2();
  const bH2a = r2H2a.asBucket();
  const origGetH2a = bH2a.get.bind(bH2a);
  let cancelledH2a = 0;
  bH2a.get = async (key, options) => {
    if (key.includes("/tmp_")) {
      const s = new ReadableStream<Uint8Array>({
        start(c) {
          c.enqueue(payload.subarray(0, 10));
          c.close();
        },
        cancel() {
          cancelledH2a++;
        },
      });
      return { body: s, size: payload.length, range: { offset: 0, length: 10 } };
    }
    return origGetH2a(key, options);
  };
  const pH2a = new R2ObjectPlaneAdapter({
    bucket: bH2a,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    newId: () => "h2a",
  });
  await assert.rejects(
    pH2a.putStagedStream(streamOf(payload, 64), { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 502 && e.code === "staged_copy_failed",
  );
  assert.equal(cancelledH2a, 1);
  assert.equal(r2H2a.activeUploadCount(), 0);
  assert.equal(await r2H2a.backend.head(`staging/us/tenant-private/stg_${sha}`), null);

  // H2b: promoteTempStagedToCanonical no-range fallback enforces totalBytes and aborts before exceeding maxParts.
  const r2H2b = new RichMemoryR2({ omitServerRange: true });
  const bH2b = r2H2b.asBucket();
  let h2bUploadedParts = 0;
  const origGetH2b = bH2b.get.bind(bH2b);
  const origCreateH2b = bH2b.createMultipartUpload!.bind(bH2b);
  bH2b.createMultipartUpload = async (k, o) => {
    const mp = await origCreateH2b(k, o);
    if (k.includes("/stg_")) {
      const origUp = mp.uploadPart.bind(mp);
      mp.uploadPart = async (n, v) => {
        h2bUploadedParts++;
        return origUp(n, v);
      };
    }
    return mp;
  };
  bH2b.get = async (key, options) => {
    if (key.includes("/tmp_")) {
      return { body: streamOf(new Uint8Array(600), 128), size: 600 };
    }
    return origGetH2b(key, options);
  };
  const pH2b = new R2ObjectPlaneAdapter({
    bucket: bH2b,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    maxParts: 3,
    newId: () => "h2b",
  });
  await assert.rejects(
    pH2b.putStagedStream(streamOf(payload, 64), { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 502 && e.code === "staged_copy_failed",
  );
  assert.ok(h2bUploadedParts <= 2, `promotion uploaded too many parts: ${h2bUploadedParts}`);
  assert.equal(r2H2b.activeUploadCount(), 0);

  // H3: tiny 10-byte upload with default 8 MiB partSizeBytes does not eagerly allocate an 8 MiB ArrayBuffer.
  const r2H3 = new RichMemoryR2();
  const pH3 = new R2ObjectPlaneAdapter({ bucket: r2H3.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  const tiny = new TextEncoder().encode("0123456789");
  await pH3.putStagedStream(streamOf(tiny, 5), { now: NOW });
  const beforeMem = process.memoryUsage().arrayBuffers;
  await pH3.putStagedStream(streamOf(tiny, 5), { now: NOW });
  const afterMem = process.memoryUsage().arrayBuffers;
  assert.ok(afterMem - beforeMem < 1024 * 1024, `unexpected arrayBuffers growth: ${afterMem - beforeMem}`);

  // M1: resumeMultipartUpload rejects traversal, backslashes, control chars, .receipt.json, empty suffix, and wrong prefixes.
  for (const badKey of [
    "staging/us/tenant-private/../eu/other/tmp_x",
    "staging/us/tenant-private/tmp_x.receipt.json",
    "staging/us/tenant-private/",
    "staging/us/tenant-private/tmp_a\\b",
    "staging/us/tenant-private/tmp_a\nb",
    "staging/us/tenant-private//tmp_x",
    "staging/us/tenant-private/sub/tmp_x",
    "objects/us/tenant-private/not-a-hex-id",
  ]) {
    assert.throws(
      () => pH1.resumeMultipartUpload(badKey, "u_1"),
      (e: unknown) => e instanceof FailClosed && e.status === 403,
      badKey,
    );
  }

  // M3: expectedSizeBytes and maxParts=1 reject before createMultipartUpload or uploadPart(1).
  const r2M3 = new RichMemoryR2();
  let uploadPartCalls = 0;
  const bM3 = r2M3.asBucket();
  const origCreateM3 = bM3.createMultipartUpload!.bind(bM3);
  bM3.createMultipartUpload = async (k, o) => {
    const mp = await origCreateM3(k, o);
    const origUp = mp.uploadPart.bind(mp);
    mp.uploadPart = async (n, v) => {
      uploadPartCalls++;
      return origUp(n, v);
    };
    return mp;
  };
  const pM3 = new R2ObjectPlaneAdapter({ bucket: bM3, partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 512 });
  await assert.rejects(
    pM3.putStagedStream(streamOf(new Uint8Array(600), 64), { now: NOW, expectedSizeBytes: 512 }),
    (e: unknown) => e instanceof FailClosed && e.status === 409,
  );
  assert.equal(r2M3.multipartCreates, 0);
  assert.equal(uploadPartCalls, 0);

  const pM3Max1 = new R2ObjectPlaneAdapter({
    bucket: bM3,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    maxParts: 1,
  });
  await assert.rejects(
    pM3Max1.putStagedStream(streamOf(new Uint8Array(129), 64), { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 413,
  );
  assert.equal(r2M3.multipartCreates, 0);
  assert.equal(uploadPartCalls, 0);

  // M4: publish() caps single-part reads at staged.size and fails closed (501) when size > partSizeBytes without multipart.
  const r2M4 = new RichMemoryR2({ omitMultipart: true });
  let pulledM4 = 0;
  const bM4 = r2M4.asBucket();
  const lyingBytes = new Uint8Array(10);
  const lyingSha = await sha256Hex(lyingBytes);
  bM4.get = async () => ({
    size: 10,
    body: new ReadableStream<Uint8Array>({
      pull(c) {
        if (pulledM4 >= 5000) {
          c.close();
          return;
        }
        const chunk = new Uint8Array(100);
        pulledM4 += chunk.length;
        c.enqueue(chunk);
      },
    }),
  });
  const pM4 = new R2ObjectPlaneAdapter({ bucket: bM4, partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 128 });
  await assert.rejects(
    pM4.publish(`stg_${lyingSha}`, lyingSha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 409,
  );
  assert.ok(pulledM4 <= 200, `publish pulled unbounded bytes: ${pulledM4}`);

  bM4.get = async () => ({ size: 500, body: streamOf(new Uint8Array(500), 100) });
  await assert.rejects(
    pM4.publish(`stg_${lyingSha}`, lyingSha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 501,
  );

  // M5: createBoundedSliceStream and createVerifiedStream release source lock when reader.read() rejects.
  for (const omitRange of [false, true]) {
    const r2M5 = new RichMemoryR2({ omitServerRange: omitRange });
    const bM5 = r2M5.asBucket();
    let errStream!: ReadableStream<Uint8Array>;
    bM5.get = async (key) => {
      if (key.endsWith(".outboard")) return null;
      errStream = new ReadableStream<Uint8Array>({
        pull() {
          return Promise.reject(new Error("boom_read"));
        },
      });
      return omitRange
        ? { body: errStream, size: payload.length }
        : { body: errStream, size: payload.length, range: { offset: 0, length: 10 } };
    };
    const pM5 = new R2ObjectPlaneAdapter({ bucket: bM5, partition: US_PRIVATE, capabilityKey: KEY });
    const capM5 = await pM5.mintCapability({ contentId: sha, expiresAt: FUTURE, rangeStart: 0, rangeEnd: 10 });
    const rs = await pM5.readStream(sha, capM5, { now: NOW });
    await assert.rejects(readStreamAll(rs.body), /boom_read/);
    assert.equal(errStream.locked, false, `source stream remained locked (omitRange=${omitRange})`);
  }

  // L1: readBounded does not let a throwing body.cancel() mask FailClosed(413, "object_too_large").
  const r2L1 = new RichMemoryR2();
  const bL1 = r2L1.asBucket();
  bL1.get = async () => ({
    size: 500,
    body: new ReadableStream<Uint8Array>({
      start() {},
      cancel() {
        throw new Error("cancel_boom");
      },
    }),
  });
  const pL1 = new R2ObjectPlaneAdapter({ bucket: bL1, partition: US_PRIVATE, capabilityKey: KEY });
  const capL1 = await pL1.mintCapability({ contentId: sha, expiresAt: FUTURE });
  await assert.rejects(
    pL1.readBounded(sha, capL1, 50),
    (e: unknown) => e instanceof FailClosed && e.status === 413 && e.code === "object_too_large",
  );
});

test("regression R2: reapStaging lex-order/NaN/orphan-stg/undefined-head, publish invalid size/createMultipartUpload cancel, upfront maxParts, readCappedBody cancel", async () => {
  // Oracle: paired and orphan staging entries reap exactly once regardless of list order or corrupt stagedAt;
  // publish fails closed (409) and cancels streams on invalid size or throwing createMultipartUpload;
  // putStagedStream rejects expectedSizeBytes > partSizeBytes * maxParts upfront; readCappedBody cancels bad chunks.
  const payload = Uint8Array.from({ length: 300 }, (_, i) => (i * 19 + 3) & 0xff);
  const sha = await sha256Hex(payload);

  // BUG-1: paired tmp_pair + tmp_pair.receipt.json in lex order and reverse order -> { reaped: 1 }, receipt deleted once.
  for (const reverse of [false, true]) {
    const r2 = new RichMemoryR2();
    const b = r2.asBucket();
    const deletes: string[] = [];
    const origDel = b.delete.bind(b);
    b.delete = async (k) => {
      deletes.push(k);
      await origDel(k);
    };
    const origList = b.list.bind(b);
    b.list = async (opts) => {
      const page = await origList(opts);
      return reverse ? { ...page, objects: [...page.objects].reverse() } : page;
    };
    const dataKey = "staging/us/tenant-private/tmp_pair";
    const rcptKey = `${dataKey}.receipt.json`;
    await r2.backend.put(dataKey, new Uint8Array([1, 2, 3]));
    await r2.backend.put(rcptKey, new TextEncoder().encode(JSON.stringify({ stagedAt: NOW })));
    const plane = new R2ObjectPlaneAdapter({ bucket: b, partition: US_PRIVATE, capabilityKey: KEY });
    assert.deepEqual(await plane.reapStaging(FUTURE), { reaped: 1 }, `reverse=${reverse}`);
    assert.deepEqual([...r2.backend.objects.keys()], [], `reverse=${reverse}`);
    assert.equal(
      deletes.filter((k) => k === rcptKey).length,
      1,
      `receipt double-deleted (reverse=${reverse}): ${deletes}`,
    );
  }

  // BUG-2: unparseable stagedAt ("not-a-date") reaped for both orphan tmp_ and paired stg_.
  const r2Bug2 = new RichMemoryR2();
  const stgKey = `staging/us/tenant-private/stg_${sha}`;
  await r2Bug2.backend.put(
    "staging/us/tenant-private/tmp_baddate.receipt.json",
    new TextEncoder().encode(JSON.stringify({ stagedAt: "not-a-date" })),
  );
  await r2Bug2.backend.put(stgKey, payload);
  await r2Bug2.backend.put(
    `${stgKey}.receipt.json`,
    new TextEncoder().encode(JSON.stringify({ stagedAt: "not-a-date" })),
  );
  const pBug2 = new R2ObjectPlaneAdapter({ bucket: r2Bug2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  assert.deepEqual(await pBug2.reapStaging(NOW), { reaped: 2 });
  assert.deepEqual([...r2Bug2.backend.objects.keys()], []);

  // BUG-3: orphan stg_<64hex>.receipt.json and head() returning undefined.
  const r2Bug3 = new RichMemoryR2();
  const bBug3 = r2Bug3.asBucket();
  const origHead3 = bBug3.head.bind(bBug3);
  bBug3.head = async (k) => {
    const res = await origHead3(k);
    return res === null ? (undefined as never) : res;
  };
  await r2Bug3.backend.put(`${stgKey}.receipt.json`, new TextEncoder().encode(JSON.stringify({ stagedAt: NOW })));
  await r2Bug3.backend.put(
    "staging/us/tenant-private/tmp_undef.receipt.json",
    new TextEncoder().encode(JSON.stringify({ stagedAt: NOW })),
  );
  const pBug3 = new R2ObjectPlaneAdapter({ bucket: bBug3, partition: US_PRIVATE, capabilityKey: KEY });
  assert.deepEqual(await pBug3.reapStaging(FUTURE), { reaped: 2 });
  assert.deepEqual([...r2Bug3.backend.objects.keys()], []);

  // BUG-4 + reviewer_r2_1 #2: invalid staged.size (-1, NaN) -> 409 publish_unverified + cancelBody; throwing createMultipartUpload -> cancelBody.
  for (const badSize of [-1, Number.NaN]) {
    const r2Bad = new RichMemoryR2();
    const bBad = r2Bad.asBucket();
    let cancels = 0;
    bBad.get = async () => ({
      size: badSize,
      body: new ReadableStream<Uint8Array>({
        start() {},
        cancel() {
          cancels++;
        },
      }),
    });
    const pBad = new R2ObjectPlaneAdapter({
      bucket: bBad,
      partition: US_PRIVATE,
      capabilityKey: KEY,
      partSizeBytes: 128,
    });
    await assert.rejects(
      pBad.publish(`stg_${sha}`, sha, { now: NOW }),
      (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "publish_unverified",
      `badSize=${badSize}`,
    );
    assert.equal(cancels, 1, `badSize=${badSize} did not cancel body`);
  }

  const r2CreateThrow = new RichMemoryR2();
  const bCreateThrow = r2CreateThrow.asBucket();
  let createCancels = 0;
  bCreateThrow.get = async () => ({
    size: 500,
    body: new ReadableStream<Uint8Array>({
      start() {},
      cancel() {
        createCancels++;
      },
    }),
  });
  bCreateThrow.createMultipartUpload = async () => {
    throw new Error("mp_create_boom");
  };
  const pCreateThrow = new R2ObjectPlaneAdapter({
    bucket: bCreateThrow,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
  });
  await assert.rejects(pCreateThrow.publish(`stg_${sha}`, sha, { now: NOW }), /mp_create_boom/);
  assert.equal(createCancels, 1);

  // Bonus 1: upfront expectedSizeBytes > partSizeBytes * maxParts check before createMultipartUpload/uploadPart(1).
  const r2Upfront = new RichMemoryR2();
  const bUpfront = r2Upfront.asBucket();
  let upfrontParts = 0;
  const origCreateUp = bUpfront.createMultipartUpload!.bind(bUpfront);
  bUpfront.createMultipartUpload = async (k, o) => {
    const mp = await origCreateUp(k, o);
    const origUp = mp.uploadPart.bind(mp);
    mp.uploadPart = async (n, v) => {
      upfrontParts++;
      return origUp(n, v);
    };
    return mp;
  };
  const pUpfront = new R2ObjectPlaneAdapter({
    bucket: bUpfront,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
    maxParts: 2,
  });
  await assert.rejects(
    pUpfront.putStagedStream(streamOf(new Uint8Array(1000), 64), { now: NOW, expectedSizeBytes: 1000 }),
    (e: unknown) => e instanceof FailClosed && e.status === 413 && e.code === "object_too_large",
  );
  assert.equal(r2Upfront.multipartCreates, 0);
  assert.equal(upfrontParts, 0);

  // Bonus 2: readCappedBody cancels the stream if toUint8Array throws on a bad chunk.
  const r2BadChunk = new RichMemoryR2();
  const bBadChunk = r2BadChunk.asBucket();
  let badChunkCancels = 0;
  let badChunkStream!: ReadableStream<Uint8Array>;
  bBadChunk.get = async () => {
    badChunkStream = new ReadableStream<Uint8Array>({
      start(c) {
        c.enqueue("not-bytes" as unknown as Uint8Array);
      },
      cancel() {
        badChunkCancels++;
      },
    });
    return { size: 10, body: badChunkStream };
  };
  const pBadChunk = new R2ObjectPlaneAdapter({
    bucket: bBadChunk,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 128,
  });
  await assert.rejects(
    pBadChunk.publish(`stg_${sha}`, sha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 400 && e.code === "invalid_stream_chunk",
  );
  assert.equal(badChunkCancels, 1);
  assert.equal(badChunkStream.locked, false);
});

test("createIncrementalSha256: DigestStream, node-builtin, and pure-ts backends match crypto.subtle and abort cleanly (#27932)", async () => {
  const payload = Uint8Array.from({ length: 131_073 }, (_, i) => (i * 37 + (i >> 7)) & 0xff);
  const expected = await sha256Hex(payload);

  // 1. Default auto-select uses native node-builtin in Node 22 (zero static node:* imports).
  const autoHasher = createIncrementalSha256();
  assert.equal(autoHasher.backend, "node-builtin");
  for (let off = 0; off < payload.length; off += 4093) {
    await autoHasher.update(payload.subarray(off, Math.min(payload.length, off + 4093)));
  }
  assert.equal(await autoHasher.digestHex(), expected);

  // 2. Explicit pure-ts fallback matches crypto.subtle identically.
  const tsHasher = createIncrementalSha256({ backend: "pure-ts" });
  assert.equal(tsHasher.backend, "pure-ts");
  for (let off = 0; off < payload.length; off += 1021) {
    await tsHasher.update(payload.subarray(off, Math.min(payload.length, off + 1021)));
  }
  assert.equal(await tsHasher.digestHex(), expected);

  // 3. Cloudflare Workers crypto.DigestStream feature-detection takes top priority and handles abort without unhandled rejections.
  let digestStreamAborts = 0;
  class FakeDigestStream extends WritableStream<BufferSource> {
    readonly digest: Promise<ArrayBuffer>;
    constructor(algorithm: string) {
      assert.equal(algorithm, "SHA-256");
      const inner = new Sha256();
      let resolveDigest!: (buf: ArrayBuffer) => void;
      let rejectDigest!: (err: unknown) => void;
      const p = new Promise<ArrayBuffer>((res, rej) => {
        resolveDigest = res;
        rejectDigest = rej;
      });
      super({
        write(chunk) {
          const bytes =
            chunk instanceof Uint8Array
              ? chunk
              : chunk instanceof ArrayBuffer
                ? new Uint8Array(chunk)
                : new Uint8Array(chunk.buffer, chunk.byteOffset, chunk.byteLength);
          inner.update(bytes);
        },
        close() {
          const out = inner.digest();
          resolveDigest(out.buffer.slice(out.byteOffset, out.byteOffset + out.byteLength));
        },
        abort(reason) {
          digestStreamAborts++;
          rejectDigest(reason ?? new Error("aborted"));
        },
      });
      this.digest = p;
    }
  }

  const cryptoTarget = globalThis.crypto as unknown as { DigestStream?: unknown };
  const prevDescriptor = Object.getOwnPropertyDescriptor(cryptoTarget, "DigestStream");
  Object.defineProperty(cryptoTarget, "DigestStream", { value: FakeDigestStream, configurable: true, writable: true });
  try {
    const dsHasher = createIncrementalSha256();
    assert.equal(dsHasher.backend, "digest-stream");
    for (let off = 0; off < payload.length; off += 8192) {
      await dsHasher.update(payload.subarray(off, Math.min(payload.length, off + 8192)));
    }
    assert.equal(await dsHasher.digestHex(), expected);

    // Abort mid-stream must clean up DigestStream without throwing or leaking an unhandled rejection.
    const aborted = createIncrementalSha256();
    await aborted.update(payload.subarray(0, 64));
    await aborted.abort(new Error("client_disconnected"));
    assert.equal(digestStreamAborts, 1);
  } finally {
    if (prevDescriptor) Object.defineProperty(cryptoTarget, "DigestStream", prevDescriptor);
    else delete cryptoTarget.DigestStream;
  }
});

test("putPublishedStream: single-pass verified direct publish eliminates staging amplification and fails closed on mismatch (#27932)", async () => {
  const r2 = new RichMemoryR2();
  const plane = new R2ObjectPlaneAdapter({
    bucket: r2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
  });

  // Multi-part single-pass verified publish: 1 multipart create, 0 get reads, 0 staging keys.
  const payload = Uint8Array.from({ length: 2300 }, (_, i) => (i * 23 + 9) & 0xff);
  const sha = await sha256Hex(payload);
  const head = await plane.putPublishedStream(streamOf(payload, 193), {
    expectedSha256: sha,
    expectedSizeBytes: payload.length,
    now: NOW,
  });
  assert.equal(head.contentId, sha);
  assert.equal(head.sizeBytes, payload.length);
  assert.equal(r2.multipartCreates, 1);
  assert.equal(r2.multipartCompletes, 1);
  assert.equal(r2.getCalls.length, 0);
  assert.deepEqual([...r2.backend.objects.keys()], [`objects/us/tenant-private/${sha}`]);
  const cap = await plane.mintCapability({ contentId: sha, expiresAt: FUTURE });
  assert.deepEqual((await plane.read(sha, cap, { now: NOW })).bytes, payload);

  // Single-part (<= partSizeBytes) publishes via put() with 0 extra multipart creates.
  const small = new TextEncoder().encode("single-pass-small");
  const smallSha = await sha256Hex(small);
  const smallHead = await plane.putPublishedStream(streamOf(small, 5), { expectedSha256: smallSha, now: NOW });
  assert.equal(smallHead.sizeBytes, small.length);
  assert.equal(r2.multipartCreates, 1);

  // Mismatched hash aborts multipart BEFORE complete() and publishes nothing.
  const wrongSha = "a".repeat(64);
  const abortsBefore = r2.multipartAborts;
  const completesBefore = r2.multipartCompletes;
  await assert.rejects(
    plane.putPublishedStream(streamOf(payload, 256), { expectedSha256: wrongSha, now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "publish_unverified",
  );
  assert.equal(r2.multipartAborts, abortsBefore + 1);
  assert.equal(r2.multipartCompletes, completesBefore);
  assert.equal(r2.activeUploadCount(), 0);
  assert.equal(await plane.head(wrongSha), null);

  // Size overrun fails closed before uploading excess parts.
  const wrongSizeSha = "b".repeat(64);
  await assert.rejects(
    plane.putPublishedStream(streamOf(payload, 256), {
      expectedSha256: wrongSizeSha,
      expectedSizeBytes: 600,
      now: NOW,
    }),
    (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "publish_unverified",
  );
  assert.equal(r2.activeUploadCount(), 0);
  assert.equal(await plane.head(wrongSizeSha), null);
});

test("server-side copyObject/copyPart and HMAC-bound ifMatch publish eliminate R2 read/write amplification while failing closed on tamper (#27932)", async () => {
  const payload = Uint8Array.from({ length: 2200 }, (_, i) => (i * 41 + 7) & 0xff);
  const sha = await sha256Hex(payload);

  // 1. Bucket with copyObject + etag tracking: unknown-hash putStagedStream + publish does 0 data GETs!
  const r2Copy = new RichMemoryR2();
  const etags = new Map<string, string>();
  let etagSeq = 0;
  let copyObjectCalls = 0;
  const baseBucket = r2Copy.asBucket();
  const origPut = baseBucket.put.bind(baseBucket);
  const origCreate = baseBucket.createMultipartUpload!.bind(baseBucket);
  const copyBucket: R2ListableBucket = {
    ...baseBucket,
    put: async (k, v) => {
      await origPut(k, v);
      const etag = `etag-${++etagSeq}`;
      etags.set(k, etag);
      return { key: k, size: v instanceof Uint8Array ? v.length : v.byteLength, etag };
    },
    createMultipartUpload: async (k, o) => {
      const mp = await origCreate(k, o);
      const origComplete = mp.complete.bind(mp);
      return {
        ...mp,
        complete: async (parts) => {
          const res = (await origComplete(parts)) as { key: string; size: number };
          const etag = `etag-${++etagSeq}`;
          etags.set(k, etag);
          return { ...res, etag };
        },
      };
    },
    copyObject: async (src, dst, opts) => {
      copyObjectCalls++;
      const found = await r2Copy.backend.get(src);
      if (!found) return null;
      if (opts?.ifMatch !== undefined && etags.get(src) !== opts.ifMatch) return null;
      await r2Copy.backend.put(dst, found.bytes);
      const etag = `etag-${++etagSeq}`;
      etags.set(dst, etag);
      return { etag, size: found.size };
    },
  };

  const planeCopy = new R2ObjectPlaneAdapter({
    bucket: copyBucket,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
    newId: () => "copy01",
  });
  const staged = await planeCopy.putStagedStream(streamOf(payload, 200), { now: NOW });
  assert.equal(staged.stagingId, `stg_${sha}`);
  assert.equal(copyObjectCalls, 1, "unknown-hash promotion should use server-side copyObject");
  assert.equal(
    r2Copy.getCalls.filter((c) => !c.key.endsWith(".receipt.json")).length,
    0,
    "0 data GETs during promotion",
  );

  const published = await planeCopy.publish(staged.stagingId, staged.contentId, { now: NOW });
  assert.equal(published.sizeBytes, payload.length);
  assert.equal(copyObjectCalls, 2, "publish should use conditional ifMatch copyObject");
  assert.equal(
    r2Copy.getCalls.filter((c) => !c.key.endsWith(".receipt.json")).length,
    0,
    "0 data GETs during conditional publish",
  );

  const cap = await planeCopy.mintCapability({ contentId: sha, expiresAt: FUTURE });
  assert.deepEqual((await planeCopy.read(sha, cap, { now: NOW })).bytes, payload);

  // Tamper test: mutating staged bytes rotates R2 etag -> ifMatch fails -> falls back to full SHA-256 -> rejects 409!
  const staged2 = await planeCopy.putStaged(payload, { now: NOW });
  const sKey = `staging/us/tenant-private/${staged2.stagingId}`;
  const tampered = r2Copy.backend.objects.get(sKey)!.slice();
  tampered[500] ^= 0xff;
  await copyBucket.put(sKey, tampered);
  // Delete published object first so publish cannot retry-converge on the old published copy.
  await r2Copy.backend.delete(`objects/us/tenant-private/${sha}`);
  await assert.rejects(
    planeCopy.publish(staged2.stagingId, sha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "publish_unverified",
  );
  assert.equal(await planeCopy.head(sha), null);

  // Forged receipt MAC test: forging the new etag in receipt without capabilityKey fails HMAC -> rejects tampered bytes 409!
  const forgedReceipt = JSON.stringify({
    stagedAt: NOW,
    sizeBytes: tampered.length,
    sha256: sha,
    etag: etags.get(sKey),
    mac: "0".repeat(64),
  });
  await copyBucket.put(`${sKey}.receipt.json`, new TextEncoder().encode(forgedReceipt));
  await assert.rejects(
    planeCopy.publish(staged2.stagingId, sha, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "publish_unverified",
  );
  assert.equal(await planeCopy.head(sha), null);

  // 2. Bucket with multipart copyPart (without copyObject): unknown-hash promotion does 0 data GETs!
  const r2CopyPart = new RichMemoryR2();
  let copyPartCalls = 0;
  const cpBase = r2CopyPart.asBucket();
  const cpOrigCreate = cpBase.createMultipartUpload!.bind(cpBase);
  const cpBucket: R2ListableBucket = {
    ...cpBase,
    createMultipartUpload: async (k, o) => {
      const mp = await cpOrigCreate(k, o);
      return {
        ...mp,
        copyPart: async (partNumber, sourceKey, range) => {
          copyPartCalls++;
          const src = await r2CopyPart.backend.get(sourceKey);
          if (!src) throw new Error(`missing source ${sourceKey}`);
          const slice = range ? src.bytes.subarray(range.offset, range.offset + range.length) : src.bytes;
          return mp.uploadPart(partNumber, slice);
        },
      };
    },
  };
  const planeCp = new R2ObjectPlaneAdapter({
    bucket: cpBucket,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 512,
    newId: () => "cp01",
  });
  const cpStaged = await planeCp.putStagedStream(streamOf(payload, 200), { now: NOW });
  assert.equal(cpStaged.stagingId, `stg_${sha}`);
  assert.equal(copyPartCalls, Math.ceil(payload.length / 512));
  assert.equal(r2CopyPart.getCalls.length, 0, "0 data GETs during server-side copyPart promotion");
  await planeCp.publish(cpStaged.stagingId, cpStaged.contentId, { now: NOW });
  const cpCap = await planeCp.mintCapability({ contentId: sha, expiresAt: FUTURE });
  assert.deepEqual((await planeCp.read(sha, cpCap, { now: NOW })).bytes, payload);
});

test("workerd WebIDL R2Range prototype (suffix: undefined) passes matchesExactRange for ranged read and readStream", async () => {
  const r2 = new RichMemoryR2();
  const base = r2.asBucket();
  const webIdlRangeProto = Object.defineProperty({}, "suffix", {
    get() {
      return undefined;
    },
    enumerable: false,
    configurable: true,
  });
  const bucket: R2ListableBucket = {
    ...base,
    get: async (key, options) => {
      const res = await base.get(key, options);
      if (!res || !res.range || "suffix" in res.range) return res;
      const wrapped = Object.assign(Object.create(webIdlRangeProto), res.range) as R2RangeLike;
      assert.equal("suffix" in wrapped, true);
      return { ...res, range: wrapped };
    },
  };
  const plane = new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 512 });
  const payload = Uint8Array.from({ length: 1500 }, (_, i) => (i * 17 + 1) & 0xff);
  const sha = await sha256Hex(payload);
  await plane.putPublishedStream(streamOf(payload, 256), { expectedSha256: sha, now: NOW });
  const cap = await plane.mintCapability({ contentId: sha, expiresAt: FUTURE, rangeStart: 500, rangeEnd: 532 });
  assert.deepEqual((await plane.read(sha, cap, { now: NOW })).bytes, payload.subarray(500, 532));
  assert.deepEqual(
    await readStreamAll((await plane.readStream(sha, cap, { now: NOW })).body),
    payload.subarray(500, 532),
  );
});

test("outboard sidecars: >16 KiB creation across publish paths (<0.4% overhead at 1 MiB), <=16 KiB skipped, and resumeMultipartUpload rejects .outboard (#27932)", async () => {
  // Exact 16 KiB threshold produces NO .outboard sidecar.
  const exact16k = Uint8Array.from({ length: R2_OUTBOARD_CHUNK_BYTES }, (_, i) => (i * 31 + 11) & 0xff);
  const sha16k = await sha256Hex(exact16k);
  const r2Small = new RichMemoryR2();
  const planeSmall = new R2ObjectPlaneAdapter({
    bucket: r2Small.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
  });
  await planeSmall.putPublishedStream(streamOf(exact16k, 4096), { expectedSha256: sha16k, now: NOW });
  assert.deepEqual([...r2Small.backend.objects.keys()], [`objects/us/tenant-private/${sha16k}`]);

  // 1 MiB object via putPublishedStream produces .outboard with <0.4% storage overhead.
  const oneMiB = Uint8Array.from({ length: 1024 * 1024 }, (_, i) => (i * 29 + (i >> 8)) & 0xff);
  const sha1m = await sha256Hex(oneMiB);
  const r2Pub = new RichMemoryR2();
  const planePub = new R2ObjectPlaneAdapter({
    bucket: r2Pub.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 256 * 1024,
  });
  await planePub.putPublishedStream(streamOf(oneMiB, 64 * 1024), {
    expectedSha256: sha1m,
    expectedSizeBytes: oneMiB.length,
    now: NOW,
  });
  const pubObKey = `objects/us/tenant-private/${sha1m}.outboard`;
  const obBytes = r2Pub.backend.objects.get(pubObKey);
  assert.ok(obBytes, "expected .outboard sidecar for >16 KiB object");
  assert.ok(
    obBytes.length < oneMiB.length * 0.004,
    `expected <0.4% overhead, got ${obBytes.length} / ${oneMiB.length}`,
  );

  // >16 KiB via putStaged + publish (streaming path) creates and cleans up staging .outboard.
  const payload = Uint8Array.from({ length: 100 * 1024 + 137 }, (_, i) => (i * 43 + (i >> 7)) & 0xff);
  const sha = await sha256Hex(payload);
  const r2Stg = new RichMemoryR2();
  const planeStg = new R2ObjectPlaneAdapter({
    bucket: r2Stg.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 32 * 1024,
  });
  const staged = await planeStg.putStaged(payload, { now: NOW });
  assert.ok(r2Stg.backend.objects.has(`staging/us/tenant-private/${staged.stagingId}.outboard`));
  await planeStg.publish(staged.stagingId, staged.contentId, { now: NOW });
  assert.ok(r2Stg.backend.objects.has(`objects/us/tenant-private/${sha}.outboard`));
  assert.equal(r2Stg.backend.objects.has(`staging/us/tenant-private/${staged.stagingId}.outboard`), false);

  // >16 KiB via putStagedStream + copyObject fast-path promotes .outboard with zero data GETs.
  const r2Copy = new RichMemoryR2();
  const etags = new Map<string, string>();
  let etagSeq = 0;
  let copyCalls = 0;
  const baseBucket = r2Copy.asBucket();
  const origPut = baseBucket.put.bind(baseBucket);
  const origCreate = baseBucket.createMultipartUpload!.bind(baseBucket);
  const copyBucket: R2ListableBucket = {
    ...baseBucket,
    put: async (k, v) => {
      await origPut(k, v);
      const etag = `etag-${++etagSeq}`;
      etags.set(k, etag);
      return { key: k, size: v instanceof Uint8Array ? v.length : v.byteLength, etag };
    },
    createMultipartUpload: async (k, o) => {
      const mp = await origCreate(k, o);
      const origComplete = mp.complete.bind(mp);
      return {
        ...mp,
        complete: async (parts) => {
          const res = (await origComplete(parts)) as { key: string; size: number };
          const etag = `etag-${++etagSeq}`;
          etags.set(k, etag);
          return { ...res, etag };
        },
      };
    },
    copyObject: async (src, dst, opts) => {
      copyCalls++;
      const found = await r2Copy.backend.get(src);
      if (!found) return null;
      if (opts?.ifMatch !== undefined && etags.get(src) !== opts.ifMatch) return null;
      await r2Copy.backend.put(dst, found.bytes);
      const etag = `etag-${++etagSeq}`;
      etags.set(dst, etag);
      return { etag, size: found.size };
    },
  };
  const planeCopy = new R2ObjectPlaneAdapter({
    bucket: copyBucket,
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 32 * 1024,
    newId: () => "obcp1",
  });
  const cpStaged = await planeCopy.putStagedStream(streamOf(payload, 10_000), { now: NOW });
  assert.ok(r2Copy.backend.objects.has(`staging/us/tenant-private/${cpStaged.stagingId}.outboard`));
  await planeCopy.publish(cpStaged.stagingId, cpStaged.contentId, { now: NOW });
  assert.ok(copyCalls >= 2);
  assert.equal(r2Copy.getCalls.filter((c) => !c.key.endsWith(".receipt.json")).length, 0);
  assert.ok(r2Copy.backend.objects.has(`objects/us/tenant-private/${sha}.outboard`));
  assert.equal(r2Copy.backend.objects.has(`staging/us/tenant-private/${cpStaged.stagingId}.outboard`), false);

  // resumeMultipartUpload rejects .outboard keys with 403.
  for (const badKey of [
    `objects/us/tenant-private/${sha}.outboard`,
    `staging/us/tenant-private/stg_${sha}.outboard`,
    `staging/us/tenant-private/tmp_abc.outboard`,
  ]) {
    assert.throws(
      () => planeCopy.resumeMultipartUpload(badKey, "u_1"),
      (e: unknown) => e instanceof FailClosed && e.status === 403,
      badKey,
    );
  }
});

test("outboard verified byte-range reads: exact slices, minimal R2 I/O, tamper/swap rejection, replica fallback, delete, reap, and legacy fallback (#27932)", async () => {
  const payload = Uint8Array.from({ length: 100 * 1024 + 523 }, (_, i) => (i * 53 + (i >> 6)) & 0xff);
  const sha = await sha256Hex(payload);
  const pubKey = `objects/us/tenant-private/${sha}`;
  const pubObKey = `${pubKey}.outboard`;

  const primary = new RichMemoryR2();
  const replica = new RichMemoryR2();
  const plane = new R2ObjectPlaneAdapter({
    bucket: primary.asBucket(),
    replicas: [{ bucket: replica.asBucket() }],
    partition: US_PRIVATE,
    capabilityKey: KEY,
    partSizeBytes: 32 * 1024,
  });
  await plane.putPublishedStream(streamOf(payload, 12 * 1024), { expectedSha256: sha, now: NOW });
  // Seed healthy replica with both object and .outboard.
  replica.backend.objects.set(pubKey, primary.backend.objects.get(pubKey)!.slice());
  replica.backend.objects.set(pubObKey, primary.backend.objects.get(pubObKey)!.slice());

  // Verify start, exact boundary, cross-boundary, 40-byte middle, and tail ranges via read(), readBounded(), and readStream().
  const ranges: [number, number][] = [
    [0, 40],
    [0, R2_OUTBOARD_CHUNK_BYTES],
    [R2_OUTBOARD_CHUNK_BYTES - 17, R2_OUTBOARD_CHUNK_BYTES + 29],
    [40_000, 40_040],
    [payload.length - 200, payload.length],
  ];
  for (const [start, end] of ranges) {
    primary.getCalls.length = 0;
    const cap = await plane.mintCapability({ contentId: sha, expiresAt: FUTURE, rangeStart: start, rangeEnd: end });
    const expected = payload.subarray(start, end);
    const r = await plane.read(sha, cap, { now: NOW });
    assert.deepEqual(r.bytes, expected, `read [${start}, ${end})`);
    assert.equal(r.head.servedFromReplica, 0);
    // Confirm data GET was aligned to 16 KiB chunks, NOT the full 100 KiB object.
    const dataGets = primary.getCalls.filter((c) => c.key === pubKey);
    assert.equal(dataGets.length, 1);
    const gRange = dataGets[0].range as { offset: number; length: number };
    assert.ok(gRange && gRange.length <= 2 * R2_OUTBOARD_CHUNK_BYTES && gRange.length < payload.length);

    const rb = await plane.readBounded(sha, cap, end - start);
    assert.deepEqual(rb.bytes, expected, `readBounded [${start}, ${end})`);

    const rs = await plane.readStream(sha, cap, { now: NOW });
    assert.deepEqual(await readStreamAll(rs.body), expected, `readStream [${start}, ${end})`);
  }

  // Data bit-flip tamper on primary: read() skips corrupt primary and falls back to healthy replica.
  const midCap = await plane.mintCapability({
    contentId: sha,
    expiresAt: FUTURE,
    rangeStart: 40_000,
    rangeEnd: 40_040,
  });
  const origPrimaryBytes = primary.backend.objects.get(pubKey)!.slice();
  const corruptPrimaryBytes = origPrimaryBytes.slice();
  corruptPrimaryBytes[40_010] ^= 0x01;
  primary.backend.objects.set(pubKey, corruptPrimaryBytes);
  const fallbackRead = await plane.read(sha, midCap, { now: NOW });
  assert.deepEqual(fallbackRead.bytes, payload.subarray(40_000, 40_040));
  assert.equal(fallbackRead.head.servedFromReplica, 1);

  // readStream() without healthy replica fails closed with 502 corrupt_object_stream and emits ZERO bytes.
  const soloPlane = new R2ObjectPlaneAdapter({ bucket: primary.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  await assert.rejects(
    soloPlane.read(sha, midCap, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 404,
  );
  const corruptRs = await soloPlane.readStream(sha, midCap, { now: NOW });
  const reader = corruptRs.body.getReader();
  const emitted: Uint8Array[] = [];
  await assert.rejects(
    async () => {
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        emitted.push(value);
      }
    },
    (e: unknown) => e instanceof FailClosed && e.status === 502 && e.code === "corrupt_object_stream",
  );
  assert.equal(
    emitted.reduce((s, c) => s + c.length, 0),
    0,
    "zero corrupt bytes may be emitted",
  );
  primary.backend.objects.set(pubKey, origPrimaryBytes);

  // Outboard tamper: magic, reserved bytes, merkleRoot, headerMac, leaf hash, and internal sibling node.
  const origOb = primary.backend.objects.get(pubObKey)!.slice();
  const tamperPositions = [
    0, // magic
    24, // reserved zero byte
    32, // merkleRoot
    64, // headerMac
    R2_OUTBOARD_HEADER_BYTES + 2 * 32, // covered leaf hash (leaf 2 covers byte 40_000)
    R2_OUTBOARD_HEADER_BYTES + 3 * 32, // sibling leaf hash (leaf 3 pairs with leaf 2)
  ];
  for (const pos of tamperPositions) {
    const badOb = origOb.slice();
    badOb[pos] ^= 0x80;
    primary.backend.objects.set(pubObKey, badOb);
    await assert.rejects(
      soloPlane.read(sha, midCap, { now: NOW }),
      (e: unknown) => e instanceof FailClosed && e.status === 404,
      `outboard tamper at offset ${pos} must reject`,
    );
    const rFallback = await plane.read(sha, midCap, { now: NOW });
    assert.equal(rFallback.head.servedFromReplica, 1, `outboard tamper at offset ${pos} must skip primary`);
  }
  primary.backend.objects.set(pubObKey, origOb);

  // Cross-object & cross-partition .outboard swap attacks rejected by headerMac.
  const otherPayload = Uint8Array.from({ length: 100 * 1024 + 523 }, (_, i) => (i * 59 + 3) & 0xff);
  const otherSha = await sha256Hex(otherPayload);
  const otherR2 = new RichMemoryR2();
  const otherPlane = new R2ObjectPlaneAdapter({
    bucket: otherR2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
  });
  await otherPlane.putPublishedStream(streamOf(otherPayload, 16 * 1024), { expectedSha256: otherSha, now: NOW });
  primary.backend.objects.set(pubObKey, otherR2.backend.objects.get(`objects/us/tenant-private/${otherSha}.outboard`)!);
  await assert.rejects(
    soloPlane.read(sha, midCap, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 404,
  );

  const euR2 = new RichMemoryR2();
  const euPlane = new R2ObjectPlaneAdapter({ bucket: euR2.asBucket(), partition: EU_PRIVATE, capabilityKey: KEY });
  await euPlane.putPublishedStream(streamOf(payload, 16 * 1024), { expectedSha256: sha, now: NOW });
  primary.backend.objects.set(pubObKey, euR2.backend.objects.get(`objects/eu/tenant-private/${sha}.outboard`)!);
  await assert.rejects(
    soloPlane.read(sha, midCap, { now: NOW }),
    (e: unknown) => e instanceof FailClosed && e.status === 404,
  );
  primary.backend.objects.set(pubObKey, origOb);

  // deleteReplica removes both object and .outboard across primary & replica.
  const del = await plane.deleteReplica(sha, { epoch: "ep-ob-1", reverifiedAt: NOW }, { now: NOW });
  assert.equal(del.deleted, true);
  assert.equal(primary.backend.objects.has(pubKey), false);
  assert.equal(primary.backend.objects.has(pubObKey), false);
  assert.equal(replica.backend.objects.has(pubKey), false);
  assert.equal(replica.backend.objects.has(pubObKey), false);

  // reapStaging deletes expired staging .outboard alongside data without double-counting.
  const reapR2 = new RichMemoryR2();
  const reapPlane = new R2ObjectPlaneAdapter({ bucket: reapR2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  const expStaged = await reapPlane.putStaged(payload, { now: NOW });
  assert.ok(reapR2.backend.objects.has(`staging/us/tenant-private/${expStaged.stagingId}.outboard`));
  assert.deepEqual(await reapPlane.reapStaging(FUTURE), { reaped: 1 });
  assert.deepEqual([...reapR2.backend.objects.keys()], []);

  // Legacy pre-seeded >16 KiB object WITHOUT .outboard still serves ranged reads.
  const legacyR2 = new RichMemoryR2();
  legacyR2.backend.objects.set(pubKey, payload.slice());
  const legacyPlane = new R2ObjectPlaneAdapter({
    bucket: legacyR2.asBucket(),
    partition: US_PRIVATE,
    capabilityKey: KEY,
  });
  const legacyCap = await legacyPlane.mintCapability({
    contentId: sha,
    expiresAt: FUTURE,
    rangeStart: 1000,
    rangeEnd: 1040,
  });
  assert.deepEqual((await legacyPlane.read(sha, legacyCap, { now: NOW })).bytes, payload.subarray(1000, 1040));
  assert.deepEqual(
    await readStreamAll((await legacyPlane.readStream(sha, legacyCap, { now: NOW })).body),
    payload.subarray(1000, 1040),
  );
});

test("R2 adapter isolates capabilityKey mutations and cleans up staged + receipt keys concurrently on publish", async () => {
  const keyCopy = KEY.slice();
  const r2 = new RichMemoryR2();
  const base = r2.asBucket();
  let inFlightDeletes = 0;
  let maxConcurrentDeletes = 0;
  const bucket: R2ListableBucket = {
    ...base,
    delete: async (k) => {
      inFlightDeletes++;
      if (inFlightDeletes > maxConcurrentDeletes) maxConcurrentDeletes = inFlightDeletes;
      await new Promise((resolve) => setTimeout(resolve, 10));
      try {
        await base.delete(k);
      } finally {
        inFlightDeletes--;
      }
    },
  };
  const plane = new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: keyCopy });
  // Mutating caller's buffer after construction must not alter the adapter's key.
  keyCopy.fill(0);
  const rec = await plane.putStaged(PAYLOAD, { now: NOW });
  await plane.publish(rec.stagingId, rec.contentId, { now: NOW });
  assert.equal(maxConcurrentDeletes, 2, "publish deletes staged data and receipt sidecar in parallel");
  const cap = await plane.mintCapability({ contentId: rec.contentId, expiresAt: FUTURE });
  assert.deepEqual((await plane.read(rec.contentId, cap, { now: NOW })).bytes, PAYLOAD);
});
