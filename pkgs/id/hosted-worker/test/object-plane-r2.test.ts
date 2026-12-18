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
  R2ObjectPlaneAdapter,
  R2_MAX_PART_BYTES,
  R2_MAX_PARTS,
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
  assert.deepEqual(matrix.multipart, { supported: true, maxPartBytes: R2_MAX_PART_BYTES, maxParts: R2_MAX_PARTS });
  assert.equal(matrix.cdnEligible, false);
  assert.equal(matrix.readAfterWrite, true);
  assert.ok(matrix.stagingTtlSeconds > 0);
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
  } finally { reader.releaseLock(); }
  const out = new Uint8Array(chunks.reduce((s, c) => s + c.length, 0));
  let off = 0;
  for (const c of chunks) { out.set(c, off); off += c.length; }
  return out;
}

class RichMemoryR2 {
  backend = new MapBackend();
  uploads = new Map<string, { key: string; uploadId: string; aborted: boolean; completed: boolean; parts: Map<number, { etag: string; bytes: Uint8Array }> }>();
  getCalls: Array<{ key: string; range?: R2RangeLike; bytesServed: number }> = [];
  totalBytesServed = 0;
  multipartCreates = 0; multipartAborts = 0; multipartCompletes = 0;
  private seq = 0;
  private failAt?: number; private omitRange: boolean; private omitMp: boolean;
  constructor(opts: { failUploadPartAt?: number; omitServerRange?: boolean; omitMultipart?: boolean } = {}) {
    this.failAt = opts.failUploadPartAt; this.omitRange = opts.omitServerRange ?? false; this.omitMp = opts.omitMultipart ?? false;
  }
  activeUploadCount() { return [...this.uploads.values()].filter((u) => !u.aborted && !u.completed).length; }
  asBucket(): R2ListableBucket {
    const self = this;
    const handle = (s: { key: string; uploadId: string; aborted: boolean; completed: boolean; parts: Map<number, { etag: string; bytes: Uint8Array }> }): R2MultipartUploadLike => ({
      key: s.key, uploadId: s.uploadId,
      uploadPart: async (partNumber, value) => {
        if (s.aborted || s.completed) throw new Error("closed");
        if (self.failAt === partNumber) throw new Error(`injected uploadPart failure at part ${partNumber}`);
        const bytes = value instanceof ReadableStream ? await readStreamAll(value as ReadableStream<Uint8Array>)
          : value instanceof Uint8Array ? value.slice() : new Uint8Array(value as ArrayBuffer);
        const etag = `p${partNumber}-${bytes.length}`;
        s.parts.set(partNumber, { etag, bytes });
        return { partNumber, etag };
      },
      abort: async () => { if (!s.aborted && !s.completed) { s.aborted = true; s.parts.clear(); self.multipartAborts++; } },
      complete: async (uploaded: R2UploadedPartLike[]) => {
        if (s.aborted || s.completed) throw new Error("closed");
        const chunks = [...uploaded].sort((a, b) => a.partNumber - b.partNumber).map((p) => {
          const st = s.parts.get(p.partNumber);
          if (!st || st.etag !== p.etag) throw new Error(`bad part ${p.partNumber}`);
          return st.bytes;
        });
        const out = new Uint8Array(chunks.reduce((acc, c) => acc + c.length, 0));
        let off = 0; for (const c of chunks) { out.set(c, off); off += c.length; }
        await self.backend.put(s.key, out);
        s.completed = true; s.parts.clear(); self.multipartCompletes++;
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
          const length = options.range.length === undefined ? Math.max(0, found.bytes.length - offset) : Math.max(0, Math.min(options.range.length, Math.max(0, found.bytes.length - offset)));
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
      list: async ({ prefix }) => ({ objects: (await self.backend.list(prefix)).map((key) => ({ key })), truncated: false }),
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
    for (let off = 0; off < len;) {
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
  const plane = new R2ObjectPlaneAdapter({ bucket: r2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 1024 });
  const payload = Uint8Array.from({ length: 3500 }, (_, i) => (i * 29 + 3) & 0xff);
  const sha = await sha256Hex(payload);
  const rec = await plane.putStaged(payload, { now: NOW });
  assert.equal(rec.contentId, sha);
  assert.equal(r2.multipartCreates, 1);
  assert.equal((await plane.verify(rec.stagingId, { sizeBytes: payload.length, sha256: sha })).sha256, sha);
  assert.equal((await plane.publish(rec.stagingId, rec.contentId, { now: NOW })).sizeBytes, payload.length);
  assert.equal(r2.multipartCreates, 2);
  assert.equal(r2.activeUploadCount(), 0);

  r2.getCalls = []; r2.totalBytesServed = 0;
  const cap = await plane.mintCapability({ contentId: rec.contentId, expiresAt: FUTURE, rangeStart: 900, rangeEnd: 1150 });
  assert.deepEqual((await plane.read(rec.contentId, cap, { now: NOW })).bytes, payload.subarray(900, 1150));
  assert.equal(r2.totalBytesServed, 250);
  assert.deepEqual(r2.getCalls[0]?.range, { offset: 900, length: 250 });

  r2.totalBytesServed = 0;
  assert.deepEqual(await readStreamAll((await plane.readStream(rec.contentId, cap, { now: NOW })).body), payload.subarray(900, 1150));
  assert.equal(r2.totalBytesServed, 250);

  const oob = await plane.mintCapability({ contentId: rec.contentId, expiresAt: FUTURE, rangeStart: 3000, rangeEnd: 4000 });
  await assert.rejects(plane.read(rec.contentId, oob, { now: NOW }), (e: unknown) => e instanceof FailClosed && e.status === 416);
});

test("putStagedStream streams unknown-hash ReadableStream and known-hash AsyncIterable", async () => {
  // Oracle: unknown-hash ReadableStream (tmp_->stg_) and known-hash AsyncIterable converge on crypto.subtle SHA-256 and exact bytes.
  const r2 = new RichMemoryR2();
  const plane = new R2ObjectPlaneAdapter({ bucket: r2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 512, newId: () => "fixed01" });
  const payload = Uint8Array.from({ length: 2300 }, (_, i) => (i * 17 + 11) & 0xff);
  const sha = await sha256Hex(payload);

  const unk = await plane.putStagedStream(streamOf(payload, 137), { now: NOW });
  assert.equal(unk.stagingId, `stg_${sha}`);
  assert.deepEqual([...r2.backend.objects.keys()].filter((k) => k.includes("/tmp_")), []);

  async function* asyncChunks() {
    for (let off = 0; off < payload.length; off += 300) yield payload.subarray(off, Math.min(off + 300, payload.length));
  }
  const createsBefore = r2.multipartCreates;
  const known = await plane.putStagedStream(asyncChunks(), { now: NOW, expectedSha256: sha, expectedSizeBytes: payload.length });
  assert.equal(known.stagingId, `stg_${sha}`);
  assert.equal(r2.multipartCreates - createsBefore, 1);
  await plane.publish(known.stagingId, known.contentId, { now: NOW });
  const full = await plane.readStream(sha, await plane.mintCapability({ contentId: sha, expiresAt: FUTURE }), { now: NOW });
  assert.deepEqual(await readStreamAll(full.body), payload);
});

test("multipart abort-on-failure, maxParts 413, resumeMultipartUpload, legacy fallback, and tmp_* reaping", async () => {
  // Oracle: upload failures and tampered bytes abort multipart before complete() (0 leaked uploads, null head); 413/403/legacy fallback hold.
  const payload = Uint8Array.from({ length: 2048 }, (_, i) => (i * 7 + 1) & 0xff);
  const sha = await sha256Hex(payload);

  const r2Fail = new RichMemoryR2({ failUploadPartAt: 2 });
  const pFail = new R2ObjectPlaneAdapter({ bucket: r2Fail.asBucket(), partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 512 });
  await assert.rejects(pFail.putStagedStream(streamOf(payload, 256), { now: NOW }), /injected uploadPart failure at part 2/);
  assert.equal(r2Fail.activeUploadCount(), 0);
  assert.ok(r2Fail.multipartAborts >= 1);
  assert.equal(r2Fail.backend.objects.size, 0);

  const r2Tampered = new RichMemoryR2();
  const pTampered = new R2ObjectPlaneAdapter({ bucket: r2Tampered.asBucket(), partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 512 });
  const rec = await pTampered.putStaged(payload, { now: NOW });
  const sKey = `staging/us/tenant-private/${rec.stagingId}`;
  const bad = r2Tampered.backend.objects.get(sKey)!.slice(); bad[1500] ^= 0xff;
  r2Tampered.backend.objects.set(sKey, bad);
  const abortsBefore = r2Tampered.multipartAborts, completesBefore = r2Tampered.multipartCompletes;
  await assert.rejects(pTampered.publish(rec.stagingId, sha, { now: NOW }), (e: unknown) => e instanceof FailClosed && e.code === "publish_unverified");
  assert.equal(r2Tampered.multipartAborts, abortsBefore + 1);
  assert.equal(r2Tampered.multipartCompletes, completesBefore);
  assert.equal(await pTampered.head(sha), null);

  const r2Cap = new RichMemoryR2();
  const pCap = new R2ObjectPlaneAdapter({ bucket: r2Cap.asBucket(), partition: US_PRIVATE, capabilityKey: KEY, partSizeBytes: 128, maxParts: 4 });
  await assert.rejects(pCap.putStaged(new Uint8Array(600), { now: NOW }), (e: unknown) => e instanceof FailClosed && e.status === 413);
  await assert.rejects(pCap.putStagedStream(streamOf(new Uint8Array(600), 64), { now: NOW }), (e: unknown) => e instanceof FailClosed && e.status === 413);

  const b = r2Cap.asBucket();
  const up = await b.createMultipartUpload!("staging/us/tenant-private/tmp_resume");
  const p1 = await up.uploadPart(1, new Uint8Array([1, 2, 3]));
  const res = pCap.resumeMultipartUpload("staging/us/tenant-private/tmp_resume", up.uploadId);
  const p2 = await res.uploadPart(2, new Uint8Array([4, 5]));
  await res.complete([p1, p2]);
  assert.deepEqual((await r2Cap.backend.get("staging/us/tenant-private/tmp_resume"))?.bytes, new Uint8Array([1, 2, 3, 4, 5]));
  assert.throws(() => pCap.resumeMultipartUpload("staging/eu/tenant-private/tmp_foreign", up.uploadId), (e: unknown) => e instanceof FailClosed && e.status === 403);
  await r2Cap.backend.put("staging/us/tenant-private/tmp_crashed_upload", new Uint8Array([9, 8, 7]));
  assert.equal((await pCap.reapStaging(FUTURE)).reaped, 2);

  const legacyR2 = new RichMemoryR2({ omitServerRange: true, omitMultipart: true });
  const legacyPlane = new R2ObjectPlaneAdapter({ bucket: legacyR2.asBucket(), partition: US_PRIVATE, capabilityKey: KEY });
  const lPayload = Uint8Array.from({ length: 1000 }, (_, i) => i & 0xff);
  const lRec = await legacyPlane.putStaged(lPayload, { now: NOW });
  await legacyPlane.publish(lRec.stagingId, lRec.contentId, { now: NOW });
  const lCap = await legacyPlane.mintCapability({ contentId: lRec.contentId, expiresAt: FUTURE, rangeStart: 100, rangeEnd: 250 });
  assert.deepEqual((await legacyPlane.read(lRec.contentId, lCap, { now: NOW })).bytes, lPayload.subarray(100, 250));
  assert.deepEqual(await readStreamAll((await legacyPlane.readStream(lRec.contentId, lCap, { now: NOW })).body), lPayload.subarray(100, 250));
});
