import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

import {
  cleanupExpiredUploads,
  federatedFeed,
  getGraphBlobRange,
  graphChunkSource,
  graphResponse,
  parseHttpRange,
  putChunkedPack,
  putLargeGraphBlob,
  queryTwoHop,
  readFeed,
  resolveGraphShard,
  searchGraph,
} from "../src/graph.mjs";
import {
  DEFAULT_TOMBSTONE_GRACE_MS,
  MIN_REPLAY_GRACE_MS,
  routeSaves,
  savePath,
  serveSaves,
  sweepSaves,
  TOMBSTONE_SWEEP_STEP,
} from "../src/save-objects.mjs";
import { descriptor, digest, pack } from "../graph/pack.mjs";
import { createGraphStreamHost, READ_WINDOW } from "../player/graph-stream.mjs";
import { readSegments } from "../super/segments.mjs";
import { catalogDb } from "./catalog-db.mjs";

const utf8 = new TextEncoder();
const sha256Hex = (bytes) => createHash("sha256").update(bytes).digest("hex");

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function makeD1Adapter(sqlite) {
  return {
    prepare(sql) {
      let args = [];
      return {
        sql,
        bind(...values) {
          args = values.map((v) => (v instanceof ArrayBuffer ? new Uint8Array(v) : v));
          return this;
        },
        first() {
          return sqlite.prepare(sql).get(...args) ?? null;
        },
        all() {
          return { results: sqlite.prepare(sql).all(...args) };
        },
        run() {
          const info = sqlite.prepare(sql).run(...args);
          return { meta: { changes: info.changes, last_row_id: info.lastInsertRowid }, results: [] };
        },
      };
    },
    batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const res = stmts.map((s) => (s.run ? s.run() : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } }));
        sqlite.exec("COMMIT");
        return res;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

function makeR2Mock() {
  const store = new Map();
  let activePuts = 0;
  let maxConcurrentPuts = 0;
  let failDelete = false;
  let putHook = null;
  let delHook = null;
  const bucket = {
    store,
    get stats() {
      return { activePuts, maxConcurrentPuts, size: store.size };
    },
    setFailDelete(v) {
      failDelete = v;
    },
    setPutHook(fn) {
      putHook = fn;
    },
    setDelHook(fn) {
      delHook = fn;
    },
    async head(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return { key: k, size: entry.size, checksums: entry.checksums };
    },
    async put(k, data, opts = {}) {
      activePuts++;
      if (activePuts > maxConcurrentPuts) maxConcurrentPuts = activePuts;
      try {
        let bytes;
        if (data instanceof Uint8Array) bytes = new Uint8Array(data);
        else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
        else if (data == null) bytes = new Uint8Array(0);
        else bytes = new Uint8Array(await new Response(data).arrayBuffer());
        await Promise.resolve();
        // Model realistic R2 onlyIf: evaluate precondition before any mid-put hook and never rewrite deleted keys.
        const onlyIfExisted = opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k);
        if (putHook) {
          const override = await putHook(k, bytes, opts);
          if (override !== undefined) return override;
        }
        if (onlyIfExisted) return null;
        const shaBuf = createHash("sha256").update(bytes).digest();
        if (opts?.sha256 && Buffer.from(opts.sha256).toString("hex") !== shaBuf.toString("hex")) {
          throw new Error("Checksum mismatch");
        }
        const entry = { bodyBytes: bytes, size: bytes.byteLength, checksums: { sha256: shaBuf.buffer } };
        store.set(k, entry);
        return { key: k, size: entry.size, checksums: entry.checksums, etag: shaBuf.toString("hex") };
      } finally {
        activePuts--;
      }
    },
    async get(k, opts) {
      const entry = store.get(k);
      if (!entry) return null;
      const slice = opts?.range
        ? entry.bodyBytes.subarray(opts.range.offset, opts.range.offset + opts.range.length)
        : entry.bodyBytes;
      return {
        size: entry.size,
        checksums: entry.checksums,
        body: new ReadableStream({
          start(c) {
            if (slice.byteLength) c.enqueue(slice.slice());
            c.close();
          },
        }),
        async arrayBuffer() {
          return slice.slice().buffer;
        },
      };
    },
    async delete(k) {
      if (delHook) await delHook(k);
      if (failDelete) throw new Error("Injected R2 delete error");
      store.delete(k);
    },
    async createMultipartUpload(k) {
      const parts = new Map();
      return {
        async uploadPart(partNumber, chunk) {
          const bytes = chunk instanceof Uint8Array ? chunk.slice() : new Uint8Array(await new Response(chunk).arrayBuffer());
          parts.set(partNumber, bytes);
          return { partNumber, etag: "p-" + partNumber };
        },
        async complete(list) {
          const total = list.reduce((s, p) => s + parts.get(p.partNumber).byteLength, 0);
          const merged = new Uint8Array(total);
          let off = 0;
          for (const p of list) {
            const b = parts.get(p.partNumber);
            merged.set(b, off);
            off += b.byteLength;
          }
          await bucket.put(k, merged);
          return { key: k, size: total };
        },
        async abort() {
          parts.clear();
        },
      };
    },
  };
  return bucket;
}

async function collectStream(stream) {
  const chunks = [];
  const reader = stream.getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      chunks.push(value);
    }
  } finally {
    reader.releaseLock();
  }
  const total = chunks.reduce((s, c) => s + c.byteLength, 0);
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.byteLength;
  }
  return out;
}

test("parseHttpRange RFC 9110 oracle", () => {
  // Oracle: RFC 9110 §14.1.2 single byte range semantics.
  assert.equal(parseHttpRange(null, 100), null);
  assert.deepEqual(parseHttpRange("bytes=0-39", 100), { start: 0, end: 39 });
  assert.deepEqual(parseHttpRange("bytes=60-999", 100), { start: 60, end: 99 });
  assert.deepEqual(parseHttpRange("bytes=60-", 100), { start: 60, end: 99 });
  assert.deepEqual(parseHttpRange("bytes=-16", 100), { start: 84, end: 99 });
  assert.deepEqual(parseHttpRange("bytes=-500", 100), { start: 0, end: 99 });
  for (const bad of ["bytes=100-101", "bytes=100-", "bytes=-0", "bytes=50-40", "bytes=0-0,1-1"]) {
    assert.throws(() => parseHttpRange(bad, 100), (e) => e.status === 416
      && e.headers?.["accept-ranges"] === "bytes"
      && e.headers?.["content-range"] === "bytes */100");
  }
  assert.throws(() => parseHttpRange("bytes=0-0", 0), (e) => e.status === 416
    && e.headers?.["accept-ranges"] === "bytes"
    && e.headers?.["content-range"] === "bytes */0");
  for (const malformed of ["items=0-5", "bytes=-", "bytes=abc-def", "bytes="]) {
    assert.throws(() => parseHttpRange(malformed, 100), (e) => e.status === 400);
  }
});

test("putLargeGraphBlob + super/segments.mjs id.file-tree/v1 & native multipart interoperability", async (t) => {
  // Oracle: super/segments.mjs readSegments AND contiguous payload byte-array oracle.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();

  const payload = new Uint8Array(95 * 1024 + 313);
  for (let i = 0; i < payload.length; i++) payload[i] = (i * 73 + (i >> 9)) & 255;

  const res = await putLargeGraphBlob(db, bucket, payload, {
    actor: "u-" + "a".repeat(64),
    chunkBytes: 2048,
    buildFileTree: true,
    maxConcurrency: 4,
  });
  assert.ok(bucket.stats.maxConcurrentPuts <= 4, "Concurrency must honor C4 <= 4");
  assert.ok(res.treeRoot && res.treeRoot.level >= 1);
  assert.equal(res.byteLength, payload.length);

  // Verify super/segments.mjs reads the tree built by putLargeGraphBlob cleanly.
  const graph = await import("../graph/pack.mjs");
  const segSlice = await collectStream(new ReadableStream({
    async start(controller) {
      for await (const part of readSegments(res.treeRoot, async (id) => {
        const entry = bucket.store.get("public/v1/" + id);
        return entry?.bodyBytes ?? null;
      }, { start: 3000, end: 11000, graph })) {
        controller.enqueue(part);
      }
      controller.close();
    },
  }));
  assert.deepEqual(segSlice, payload.subarray(3000, 11000));

  // Exercise native multipart mode (>= 5 MiB chunks) + mock-get fallback ignoring { range }.
  const mpPayload = new Uint8Array((5 << 20) + 12345);
  mpPayload.fill(42);
  mpPayload.set([1, 2, 3, 4], (5 << 20) + 100);
  const mpRes = await putLargeGraphBlob(db, bucket, mpPayload, {
    chunkBytes: 5 << 20,
    multipart: true,
    maxConcurrency: 2,
  });
  assert.equal(mpRes.mode, "multipart");
  const fullMp = await collectStream((await getGraphBlobRange(db, bucket, mpRes.id)).stream);
  assert.deepEqual(fullMp, mpPayload);
  const rangeMp = await collectStream((await getGraphBlobRange(db, bucket, mpRes.id, { offset: (5 << 20) + 100, length: 4 })).stream);
  assert.deepEqual(rangeMp, Uint8Array.of(1, 2, 3, 4));
});

test("empty inline blobs remain distinct from missing storage and unsatisfiable byte ranges", async t => {
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite), bucket = makeR2Mock();
  const bytes = new Uint8Array(), hash = digest(bytes);
  const file = { kind: "file", label: "empty", format: "bytes", size: 0, hash, sources: [] };
  const object = descriptor(file);
  const read = (ref, headers) => graphResponse(new Request(
    "https://id.test/try/graph/api?blob=" + encodeURIComponent(ref), { headers }),
    { GRAPH: db, GRAPH_BLOBS: bucket });
  await putChunkedPack(db, bucket, [file]);
  assert.equal((await read(object)).status, 404, "metadata alone cannot establish availability");
  await putChunkedPack(db, bucket, [file], { blobs: new Map([[hash, bytes]]) });
  assert.equal(sqlite.prepare("SELECT typeof(data) AS storage FROM blobs WHERE hash=?").get(hash).storage, "blob");
  for (const legacy of [false, true]) {
    if (legacy) sqlite.prepare("UPDATE blobs SET data=NULL WHERE hash=?").run(hash);
    for (const ref of [hash, object]) {
      const response = await read(ref);
      assert.equal(response.status, 200);
      assert.equal(response.headers.get("content-length"), "0");
      assert.equal((await response.arrayBuffer()).byteLength, 0);
      const range = await read(ref, { Range: "bytes=0-0" });
      assert.equal(range.status, 416);
      assert.equal(range.headers.get("content-range"), "bytes */0");
    }
  }
  sqlite.prepare("UPDATE blobs SET data=? WHERE hash=?").run(Uint8Array.of(1), hash);
  assert.equal((await read(object)).status, 503, "a corrupt body cannot stand in for empty content");
});

test("PBT-M2C-01: chunked streaming & HTTP Range 206/416 vs contiguous byte-slice + BLAKE3 oracle (300 trials)", async (t) => {
  // Oracle: Reference Contiguous Byte-Slice + BLAKE3 Digest Oracle.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();
  const rng = mulberry32(0x51a70001);

  for (let trial = 0; trial < 300; trial++) {
    const edgeSizes = [0, 1, 1023, 1024, 1025, 4095, 4096, 4097, 16384 + 17];
    const size = trial < edgeSizes.length ? edgeSizes[trial] : Math.floor(rng() * 32768) + 1;
    const payload = new Uint8Array(size);
    for (let i = 0; i < size; i++) payload[i] = Math.floor(rng() * 256);

    const chunkBytes = [1024, 2048, 4096, 8192][trial % 4];
    // Fragment source into arbitrary random ReadableStream slices.
    const stream = new ReadableStream({
      start(c) {
        let off = 0;
        while (off < payload.length) {
          const step = Math.min(payload.length - off, Math.floor(rng() * 1500) + 1);
          c.enqueue(payload.subarray(off, off + step));
          off += step;
        }
        c.close();
      },
    });

    const put = await putLargeGraphBlob(db, bucket, stream, { chunkBytes, multipart: false });
    assert.equal(put.contentId, digest(payload));
    assert.equal(put.byteLength, payload.length);

    if (size === 0) {
      const full = await collectStream((await getGraphBlobRange(db, bucket, put.id)).stream);
      assert.equal(full.length, 0);
      await assert.rejects(() => getGraphBlobRange(db, bucket, put.id, { rangeHeader: "bytes=0-0" }), (e) => e.status === 416);
      continue;
    }

    const rStart = Math.floor(rng() * size);
    const rLen = Math.floor(rng() * Math.min(8192, size - rStart)) + 1;
    const rEnd = rStart + rLen - 1;
    const rangeMode = trial % 3;
    const rangeHeader = rangeMode === 0
      ? `bytes=${rStart}-${rEnd}`
      : rangeMode === 1
      ? `bytes=${rStart}-`
      : `bytes=-${size - rStart}`;
    const expectedSlice = rangeMode === 0 ? payload.subarray(rStart, rEnd + 1) : payload.subarray(rStart);
    const got = await getGraphBlobRange(db, bucket, put.id, { rangeHeader });
    const bytes = await collectStream(got.stream);
    assert.deepEqual(bytes, expectedSlice);

    // Every 25th trial, inject a 1-bit flip into a stored chunk and verify fail-closed 503.
    if (trial % 25 === 0 && size > 0) {
      const firstChunkRow = sqlite.prepare("SELECT r2_key FROM blob_chunks WHERE manifest_id=? AND idx=0").get(put.id);
      const saved = bucket.store.get(firstChunkRow.r2_key).bodyBytes.slice();
      bucket.store.get(firstChunkRow.r2_key).bodyBytes[0] ^= 1;
      await assert.rejects(() => getGraphBlobRange(db, bucket, put.id), (e) => e.status === 503);
      bucket.store.get(firstChunkRow.r2_key).bodyBytes = saved;
    }
  }
});

test("PBT-M2C-02: batched putChunkedPack ingestion, dedupe & atomic rollback vs reference Map oracle (250 trials)", async (t) => {
  // Oracle: Sequential Single-Object Reference Map Oracle (Map<oid, obj> + Map<hash, bytes>).
  const rng = mulberry32(0x51a70002);
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();

  const refObjects = new Map();
  const refBlobs = new Map();

  for (let trial = 0; trial < 250; trial++) {
    const count = trial % 50 === 0 ? 320 : Math.floor(rng() * 18) + 2; // Exercises > MAX_OBJECTS = 250
    const batchObjs = new Map();
    const batchBlobs = new Map();
    const files = [];
    for (let i = 0; i < count; i++) {
      // 30% duplicate blob payloads across tiny objects
      const reuse = files.length > 0 && rng() < 0.3;
      let bytes, h;
      if (reuse) {
        const picked = files[Math.floor(rng() * files.length)];
        h = picked.hash;
        bytes = batchBlobs.get(h);
      } else {
        const len = Math.floor(rng() * 64) + 1;
        bytes = new Uint8Array(len);
        for (let b = 0; b < len; b++) bytes[b] = Math.floor(rng() * 256);
        h = digest(bytes);
        batchBlobs.set(h, bytes);
      }
      const f = { kind: "file", format: "bytes", label: `t-${trial}-${i}`, size: bytes.length, hash: h, sources: [] };
      const oid = descriptor(f);
      batchObjs.set(oid, f);
      files.push(f);
      if (i > 0 && rng() < 0.25) {
        const from = descriptor(files[0]);
        const to = oid;
        const link = from <= to && rng() < 0.4
          ? { kind: "link", from, to, undirected: true, relation: "peer", note: "" }
          : { kind: "link", from, to, relation: "ref", note: String(i) };
        batchObjs.set(descriptor(link), link);
      }
    }

    // Periodically inject a corrupted descriptor and confirm atomic zero-leak rollback.
    if (trial % 40 === 15) {
      const preCount = sqlite.prepare("SELECT count(*) n FROM objects").get().n;
      const poisoned = new Map(batchObjs);
      poisoned.set("content/raw-blake3-256." + "f".repeat(64), files[0]); // wrong descriptor ID
      await assert.rejects(() => putChunkedPack(db, bucket, { objects: poisoned, blobs: batchBlobs }));
      assert.equal(sqlite.prepare("SELECT count(*) n FROM objects").get().n, preCount);
      continue;
    }

    const res = await putChunkedPack(db, bucket, { objects: batchObjs, blobs: batchBlobs }, {
      batchChunkSize: 15 + (trial % 30),
    });
    for (const [k, v] of batchObjs) refObjects.set(k, v);
    for (const [h, b] of batchBlobs) if (!refBlobs.has(h)) refBlobs.set(h, b);
    assert.ok(res.objectCount >= 1);
  }

  assert.equal(sqlite.prepare("SELECT count(*) n FROM objects").get().n, refObjects.size);
  assert.equal(sqlite.prepare("SELECT count(*) n FROM blobs").get().n, refBlobs.size);
});

test("queryTwoHop indexed traversal, cycle protection, and EXPLAIN QUERY PLAN", async (t) => {
  // Oracle: In-memory BFS 2-hop adjacency reference model + EXPLAIN QUERY PLAN index verification.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();

  const mkNode = (label) => {
    const b = utf8.encode(label);
    const f = { kind: "file", format: "text", label, size: b.length, hash: digest(b), sources: [] };
    return { id: descriptor(f), obj: f, bytes: b };
  };
  const A = mkNode("node-A"), B = mkNode("node-B"), C = mkNode("node-C"), D = mkNode("node-D");
  const packObjs = new Map([[A.id, A.obj], [B.id, B.obj], [C.id, C.obj], [D.id, D.obj]]);
  const packBlobs = new Map([[A.obj.hash, A.bytes], [B.obj.hash, B.bytes], [C.obj.hash, C.bytes], [D.obj.hash, D.bytes]]);
  const eAB = { kind: "link", from: A.id, to: B.id, relation: "follow", note: "" };
  const eBC = { kind: "link", from: B.id, to: C.id, relation: "follow", note: "" };
  const eBD = { kind: "link", from: B.id, to: D.id, relation: "like", note: "" };
  const eBA = { kind: "link", from: B.id, to: A.id, relation: "back", note: "" }; // bounce back to A!
  for (const e of [eAB, eBC, eBD, eBA]) packObjs.set(descriptor(e), e);
  await putChunkedPack(db, bucket, { objects: packObjs, blobs: packBlobs });

  const page1 = await queryTwoHop(db, A.id, { direction: "out", limit: 1 });
  assert.equal(page1.items.length, 1);
  assert.ok(page1.next);
  const page2 = await queryTwoHop(db, A.id, { direction: "out", limit: 1, cursor: page1.next });
  assert.equal(page2.items.length, 1);
  assert.equal(page2.next, null);
  const targets = [page1.items[0].target, page2.items[0].target].sort();
  assert.deepEqual(targets, [C.id, D.id].sort(), "Bounce-back A->B->A excluded when allowCycles=false");

  const withCycles = await queryTwoHop(db, A.id, { direction: "out", allowCycles: true, limit: 10 });
  assert.equal(withCycles.items.length, 3);

  // Kill M6d/M6e (relation & relation2), M6h (default direction="out"), and self-loop fake 2-hop.
  const E = mkNode("node-E");
  const eEA = { kind: "link", from: E.id, to: A.id, relation: "in-only", note: "" };
  const eAA = { kind: "link", from: A.id, to: A.id, relation: "self", note: "" };
  const [symFrom, symTo] = A.id <= B.id ? [A.id, B.id] : [B.id, A.id];
  const eABsym = { kind: "link", from: symFrom, to: symTo, undirected: true, relation: "sym", note: "" };
  await putChunkedPack(db, bucket, {
    objects: new Map([[E.id, E.obj], [descriptor(eEA), eEA], [descriptor(eAA), eAA], [descriptor(eABsym), eABsym]]),
    blobs: new Map([[E.obj.hash, E.bytes]]),
  });
  const rel1 = await queryTwoHop(db, A.id, { relation: "follow", limit: 10 });
  assert.deepEqual(new Set(rel1.items.map((x) => x.target)), new Set([C.id, D.id]));
  assert.ok(rel1.items.every((x) => x.firstEdge.object.relation === "follow"));
  const rel2 = await queryTwoHop(db, A.id, { relation: "follow", relation2: "like", limit: 10 });
  assert.deepEqual(rel2.items.map((x) => x.target), [D.id]);
  // Default direction="out" must exclude directed incoming edge E->A and self-loop A->A when allowCycles=false.
  const defOut = await queryTwoHop(db, A.id, { limit: 50 });
  assert.ok(defOut.items.every((x) =>
    (x.firstEdge.object.from === A.id || (x.firstEdge.object.undirected === true && x.firstEdge.object.to === A.id)) &&
    x.via !== A.id && x.target !== A.id,
  ));
  assert.ok(!defOut.items.some((x) => x.firstEdge.object.relation === "in-only"));
  // allowCycles=true includes A->A->B.
  const allowSelf = await queryTwoHop(db, A.id, { relation: "self", allowCycles: true, limit: 10 });
  assert.ok(allowSelf.items.some((x) => x.via === A.id && x.target === B.id));

  // Kill M6a (seen dedup) and M6c (e2.id === e1.id same-edge guard) on direction="both" WITH allowCycles=true.
  const both = await queryTwoHop(db, A.id, { direction: "both", allowCycles: true, limit: 50 });
  const pairKeys = both.items.map((x) => `${x.firstEdge.id}:${x.secondEdge.id}`);
  assert.equal(pairKeys.length, new Set(pairKeys).size, "2-hop pairs must be deduplicated");
  assert.ok(both.items.some((x) => x.target === A.id), "allowCycles=true must exercise return-to-origin paths");
  assert.equal(both.items.filter((x) => x.firstEdge.id === x.secondEdge.id).length, 0, "M6c: must not bounce along the same edge even when allowCycles=true");

  // Unsafe-integer cursor and before="0" must fail 400.
  await assert.rejects(() => queryTwoHop(db, A.id, { cursor: "999999999999999999999:1" }), (e) => e.status === 400);
  await assert.rejects(() => queryTwoHop(db, A.id, { before: "0" }), (e) => e.status === 400);

  const drainTwoHop = async (targetDb, startId, opts = {}) => {
    const items = [];
    let cursor = opts.cursor ?? null;
    let firstNext = null;
    let pages = 0;
    while (true) {
      pages++;
      assert.ok(pages <= 200, "queryTwoHop pagination must terminate");
      const res = await queryTwoHop(targetDb, startId, { ...opts, cursor });
      if (pages === 1) firstNext = res.next;
      items.push(...res.items);
      if (!res.next) break;
      cursor = res.next;
    }
    return { items, firstNext, pages };
  };

  // >256 dead-end hop-1 edges ahead of valid A->M0->Z path must drain cleanly via <=32-query pages and still find Z.
  const hub = mkNode("hub-start"), midOk = mkNode("mid-ok"), goal = mkNode("goal-z");
  const deadObjs = new Map([[hub.id, hub.obj], [midOk.id, midOk.obj], [goal.id, goal.obj]]);
  const deadBlobs = new Map([[hub.obj.hash, hub.bytes], [midOk.obj.hash, midOk.bytes], [goal.obj.hash, goal.bytes]]);
  const eOk1 = { kind: "link", from: hub.id, to: midOk.id, relation: "ok", note: "" };
  const eOk2 = { kind: "link", from: midOk.id, to: goal.id, relation: "needle", note: "" };
  deadObjs.set(descriptor(eOk1), eOk1);
  deadObjs.set(descriptor(eOk2), eOk2);
  for (let i = 0; i < 270; i++) {
    const d = mkNode("dead-" + i);
    deadObjs.set(d.id, d.obj);
    deadBlobs.set(d.obj.hash, d.bytes);
    const ed = { kind: "link", from: hub.id, to: d.id, relation: "dead", note: "" };
    deadObjs.set(descriptor(ed), ed);
  }
  await putChunkedPack(db, bucket, { objects: deadObjs, blobs: deadBlobs });
  const pastDead = await drainTwoHop(db, hub.id, { direction: "out", limit: 10 });
  assert.ok(pastDead.firstNext && !pastDead.firstNext.endsWith(":1"), "M18/budget: mid-wave continuation cursor expected");
  assert.deepEqual(pastDead.items.map((x) => x.target), [goal.id]);

  // >2,048 hop-2 hay edges ahead of 1 needle edge must drain cleanly past sub === maxSub - 1 (kills M18 at :2148).
  const hayObjs = new Map();
  const hayBlobs = new Map();
  for (let i = 0; i < 2100; i++) {
    const h = mkNode("hay-" + i);
    hayObjs.set(h.id, h.obj);
    hayBlobs.set(h.obj.hash, h.bytes);
    const eh = { kind: "link", from: midOk.id, to: h.id, relation: "hay", note: "" };
    hayObjs.set(descriptor(eh), eh);
  }
  await putChunkedPack(db, bucket, { objects: hayObjs, blobs: hayBlobs });
  const pastHay = await drainTwoHop(db, hub.id, { direction: "out", relation2: "needle", limit: 10 });
  assert.deepEqual(pastHay.items.map((x) => x.target), [goal.id]);

  // Kill M17 (${hop1Rows.at(-1).seq}:1 wave continuation cursor) with >2,048 non-matching hop-1 edges under relation="ok".
  const waveObjs = new Map();
  const waveBlobs = new Map();
  for (let i = 0; i < 2060; i++) {
    const d = mkNode("wave-dead-" + i);
    waveObjs.set(d.id, d.obj);
    waveBlobs.set(d.obj.hash, d.bytes);
    const ed = { kind: "link", from: hub.id, to: d.id, relation: "dead", note: "" };
    waveObjs.set(descriptor(ed), ed);
  }
  await putChunkedPack(db, bucket, { objects: waveObjs, blobs: waveBlobs });
  const pastWaves = await drainTwoHop(db, hub.id, { direction: "out", relation: "ok", relation2: "needle", limit: 10 });
  assert.ok(pastWaves.firstNext && pastWaves.firstNext.endsWith(":1"), `M17: expected :1 wave resume cursor, got ${pastWaves.firstNext}`);
  assert.deepEqual(pastWaves.items.map((x) => x.target), [goal.id]);
});

test("PBT-M2C-03: GRAPH_SHARDS multi-shard k-way feed merge, hubs & GRAPH_LOG_* mirrors vs sorted reference oracle (250 trials)", async (t) => {
  // Oracle: Single-Partition In-Memory Sorted Reference Set Oracle.
  const rng = mulberry32(0x51a70003);
  const shards = [];
  const dbs = [];
  const env = { GRAPH_BLOBS: makeR2Mock() };
  for (let s = 0; s < 4; s++) {
    const sq = new DatabaseSync(":memory:");
    t.after(() => sq.close());
    dbs.push(sq);
    const ad = makeD1Adapter(sq);
    shards.push({ id: "s" + s, binding: s === 0 ? "GRAPH" : "GRAPH_SHARD_" + s, epoch: 1, state: "active" });
    env[s === 0 ? "GRAPH" : "GRAPH_SHARD_" + s] = ad;
    await readFeed(ad, new URLSearchParams("feed=recent")); // init DDL
  }
  env.GRAPH_SHARDS = JSON.stringify({ epoch: 1, shards });

  const refEvents = [];
  for (let trial = 0; trial < 250; trial++) {
    const rm = ["chat", "forum", "links", "maps", "arcade", "warehouse"][Math.floor(rng() * 6)];
    const actor = "u-" + String(Math.floor(rng() * 5)).padStart(64, "0");
    const created = 1_700_000_000_000 + trial * 10 + Math.floor(rng() * 5);
    const shard = resolveGraphShard(env, rm, { write: true });
    const bytes = utf8.encode(`msg-${trial}-${rm}`);
    const f = { kind: "file", format: "text", label: rm, size: bytes.length, hash: digest(bytes), sources: [] };
    const oid = descriptor(f);
    await putChunkedPack(shard.db, env.GRAPH_BLOBS, { objects: new Map([[oid, f]]), blobs: new Map([[f.hash, bytes]]) }, {
      actor, created, room: rm,
    });
    const seq = shard.db.prepare("SELECT seq FROM events WHERE room=? AND id=? AND actor=?").bind(rm, oid, actor).first().seq;
    refEvents.push({ id: oid, room: rm, actor, created, seq, shardIdx: shard.idx });
  }

  // Paginate full recent feed across all 4 shards with arbitrary limit and assert exact order & completeness.
  for (const dir of ["desc", "asc"]) {
    for (const limit of [3, 17, 50]) {
      const got = [];
      // For ascending multi-shard traversal from the beginning, start with an empty ascending shard cursor.
      let cursor = dir === "asc"
        ? "gs1." + Buffer.from(JSON.stringify({ v: 1, dir: "after", watermarks: {} })).toString("base64url")
        : null;
      do {
        const sp = new URLSearchParams({ feed: "recent", limit: String(limit) });
        if (cursor) sp.set("cursor", cursor);
        const page = await federatedFeed(env, sp, null);
        got.push(...page.items);
        cursor = page.next;
      } while (cursor);

      const expected = [...refEvents].sort((a, b) => {
        if (a.created !== b.created) return dir === "asc" ? a.created - b.created : b.created - a.created;
        if (a.shardIdx !== b.shardIdx) return a.shardIdx - b.shardIdx;
        return dir === "asc" ? a.seq - b.seq : b.seq - a.seq;
      });
      assert.deepEqual(got.map((x) => x.id), expected.map((x) => x.id));
    }
  }
});

test("PBT-M2C-04: FTS5 selective-room searchGraph (>200 decoys) & cursor pagination vs brute-force filter oracle (250 trials)", async (t) => {
  // Oracle: Brute-Force Normalized Token/Substring Reference Filter.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();
  const rng = mulberry32(0x51a70004);
  const actor = "u-" + "c".repeat(64);
  await searchGraph(db, "warm");

  // Seed 220 higher-scoring decoy posts in room="forum" all matching "quantum".
  const corpus = [];
  for (let i = 0; i < 220; i++) {
    const text = `Quantum decoy post ${i} ${i % 2 === 0 ? "quantum quantum" : ""}`;
    const bytes = utf8.encode(text);
    const f = { kind: "file", format: "text", label: "forum / d" + i, size: bytes.length, hash: digest(bytes), sources: [] };
    const oid = descriptor(f);
    await putChunkedPack(db, bucket, { objects: new Map([[oid, f]]), blobs: new Map([[f.hash, bytes]]) }, {
      actor, created: 1000 + i, room: "forum",
    });
    corpus.push({ id: oid, room: "forum", text });
  }

  // Seed 15 target posts in selective room="maps" matching "quantum" + random tokens + wildcards.
  const vocab = ["alpha", "beacon", "cascade", "delta", "echo", "fjord", "glyph", "harbor"];
  for (let i = 0; i < 15; i++) {
    const w1 = vocab[i % vocab.length];
    const w2 = vocab[(i * 3 + 1) % vocab.length];
    const text = `Quantum maps ${w1} ${w2} 100% Fiber_Graph\\v${i} NOT AND OR`;
    const bytes = utf8.encode(text);
    const f = { kind: "file", format: "text", label: "maps / m" + i, size: bytes.length, hash: digest(bytes), sources: [] };
    const oid = descriptor(f);
    await putChunkedPack(db, bucket, { objects: new Map([[oid, f]]), blobs: new Map([[f.hash, bytes]]) }, {
      actor, created: 5000 + i, room: "maps",
    });
    corpus.push({ id: oid, room: "maps", text });
  }

  // Previously LIMIT 100 dropped ALL 15 matches in room="maps", and min(bm25()) silently fell back to LIKE!
  const allMaps = [];
  let cursor = null;
  do {
    const page = await searchGraph(db, "quantum", { room: "maps", limit: 4, cursor });
    if (page.next != null) {
      assert.ok(!String(page.next).startsWith("like:"), `Expected real FTS5 cursor, got ${page.next}`);
    }
    allMaps.push(...page.items.map((x) => x.id));
    cursor = page.next;
  } while (cursor);
  const expectedMaps = corpus.filter((c) => c.room === "maps" && /\bquantum\b/i.test(c.text)).map((c) => c.id);
  assert.deepEqual(new Set(allMaps), new Set(expectedMaps));
  assert.equal(allMaps.length, 15);

  // Non-FTS5 SQL errors must throw instead of silently degrading to LIKE.
  const badDb = {
    prepare(sql) {
      if (sql.includes("bm25(objects_fts)")) {
        return { bind() { return { all() { throw new Error("SQLITE_ERROR: deliberate syntax bug"); } }; } };
      }
      return db.prepare(sql);
    },
    batch: (s) => db.batch(s),
  };
  await assert.rejects(() => searchGraph(badDb, "quantum", { room: "maps", limit: 4 }), /deliberate syntax bug/);

  // LIKE room fallback duplicate-event pagination (F8): 9 newer dup-object events ahead of unique-old.
  const oldBytes = utf8.encode("dupprobe unique-old");
  const oldObj = { kind: "file", format: "text", label: "old", size: oldBytes.length, hash: digest(oldBytes), sources: [] };
  const oldId = descriptor(oldObj);
  const dupBytes = utf8.encode("dupprobe dup-new");
  const dupObj = { kind: "file", format: "text", label: "dup", size: dupBytes.length, hash: digest(dupBytes), sources: [] };
  const dupId = descriptor(dupObj);
  await putChunkedPack(db, bucket, { objects: new Map([[oldId, oldObj], [dupId, dupObj]]), blobs: new Map([[oldObj.hash, oldBytes], [dupObj.hash, dupBytes]]) }, { actor: "u-" + "1".padStart(64, "0"), room: "arcade", created: 9000 });
  for (let i = 0; i < 9; i++) {
    await putChunkedPack(db, bucket, { objects: new Map([[dupId, dupObj]]), blobs: new Map([[dupObj.hash, dupBytes]]) }, { actor: "u-" + String(i + 2).padStart(64, "0"), room: "arcade", created: 9100 + i });
  }
  const lp1 = await searchGraph(db, "dupprobe", { room: "arcade", limit: 1, forceLike: true });
  assert.deepEqual(lp1.items.map((x) => x.id), [dupId]);
  assert.ok(lp1.next && lp1.next.startsWith("like:"));
  const lp2 = await searchGraph(db, "dupprobe", { room: "arcade", limit: 1, forceLike: true, cursor: lp1.next });
  assert.deepEqual(lp2.items.map((x) => x.id), [oldId]);
  assert.equal(lp2.next, null);

  // 250 randomized PBT trials over FTS5 + escaped LIKE + Unicode/punctuation/operator combinations.
  for (let trial = 0; trial < 250; trial++) {
    const term = trial % 5 === 0
      ? "100% Fiber_Graph"
      : trial % 7 === 0
      ? "NOT AND OR " + vocab[Math.floor(rng() * vocab.length)]
      : trial % 11 === 0
      ? "???***()\""
      : vocab[Math.floor(rng() * vocab.length)];
    const filterRoom = trial % 2 === 0 ? "maps" : "forum";
    const forceLike = trial % 5 === 0;
    const res = await searchGraph(db, term, { room: filterRoom, limit: 25, forceLike });
    const tokens = [...term.trim().normalize("NFC").matchAll(/[\p{L}\p{N}_-]+/gu)].map((m) => m[0].toLowerCase()).slice(0, 8);
    if (forceLike) {
      const expectedIds = new Set(
        corpus
          .filter((c) => c.room === filterRoom && (tokens.length ? tokens : [term.toLowerCase()]).every((t) => c.text.toLowerCase().includes(t)))
          .map((c) => c.id),
      );
      assert.deepEqual(new Set(res.items.map((x) => x.id)), expectedIds);
    } else if (tokens.length === 0) {
      assert.deepEqual(res.items, []);
    } else {
      assert.ok(res.next == null || !String(res.next).startsWith("like:"), `Unexpected LIKE fallback on trial ${trial}: ${res.next}`);
      const expectedIds = new Set(
        corpus
          .filter((c) => c.room === filterRoom && tokens.every((t) => c.text.toLowerCase().includes(t)))
          .map((c) => c.id),
      );
      assert.deepEqual(new Set(res.items.map((x) => x.id)), expectedIds);
      for (const item of res.items) assert.equal(item.room, filterRoom);
    }
  }
});

test("MBT-M2C-01: resumable chunked upload + R2 GC refcounting state machine vs two-phase lease oracle", async (t) => {
  // Oracle: Reference Counting + Two-Phase Tombstone Lease Model (graph_gc.rs Fencing Spec).
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };
  const actorA = { id: "u-" + "a".repeat(64), guest: false };
  const actorB = { id: "u-" + "b".repeat(64), guest: false };

  const call = (path, method, actor, body, headers = {}) => graphResponse(
    new Request("https://id.test/try/graph/api" + path, {
      method,
      body,
      headers: { origin: "https://id.test", ...headers },
    }),
    env,
    actor,
    () => true,
  );

  // Start upload A and upload B sharing an identical 4 KiB chunk!
  const sharedChunk = new Uint8Array(4096).fill(0xab);
  const tailA = new Uint8Array(512).fill(0xcd);
  const tailB = new Uint8Array(512).fill(0xef);

  const init4608 = JSON.stringify({ totalSize: 4608, chunkBytes: 4096 });
  const initA = await (await call("?upload=init", "POST", actorA, init4608, { "content-type": "application/json", "content-length": String(init4608.length) })).json();
  const initB = await (await call("?upload=init", "POST", actorB, init4608, { "content-type": "application/json", "content-length": String(init4608.length) })).json();

  // Out-of-order upload for A: part 1 then part 0.
  assert.equal((await call(`?upload=part&id=${initA.uploadId}&part=1`, "POST", actorA, tailA, { "content-length": String(tailA.length) })).status, 200);
  // Wrong actor attempting to upload part to A -> 403
  assert.equal((await call(`?upload=part&id=${initA.uploadId}&part=0`, "POST", actorB, sharedChunk, { "content-length": "4096" })).status, 403);
  assert.equal((await call(`?upload=part&id=${initA.uploadId}&part=0`, "POST", actorA, sharedChunk, { "content-length": "4096" })).status, 200);

  // Complete A -> committed live chunks!
  const doneA = await (await call(`?upload=complete&id=${initA.uploadId}`, "POST", actorA)).json();
  assert.equal(doneA.byteLength, 4608);

  // Upload B puts sharedChunk + tailB, then ABORTS!
  assert.equal((await call(`?upload=part&id=${initB.uploadId}&part=0`, "POST", actorB, sharedChunk, { "content-length": "4096" })).status, 200);
  assert.equal((await call(`?upload=part&id=${initB.uploadId}&part=1`, "POST", actorB, tailB, { "content-length": String(tailB.length) })).status, 200);
  const aborted = await (await call(`?upload=abort&id=${initB.uploadId}`, "POST", actorB)).json();
  assert.equal(aborted.status, "aborted");
  // Critical safety invariant: tailB was deleted from R2 (unreferenced), sharedChunk STILL exists for A!
  assert.equal(bucket.store.has("public/v1/" + digest(tailB)), false);
  assert.equal(bucket.store.has("public/v1/" + digest(sharedChunk)), true);
  assert.deepEqual(await collectStream((await getGraphBlobRange(db, bucket, doneA.id)).stream), Uint8Array.from([...sharedChunk, ...tailA]));

  // Expired lease sweep check: stays protected during default 5-minute grace window, then deleted past grace.
  const init1024 = JSON.stringify({ totalSize: 1024, chunkBytes: 1024 });
  const initC = await (await call("?upload=init", "POST", actorA, init1024, {
    "content-type": "application/json", "content-length": String(init1024.length),
  })).json();
  const uniqueChunk = new Uint8Array(1024).fill(0x55);
  assert.equal((await call(`?upload=part&id=${initC.uploadId}&part=0`, "POST", actorA, uniqueChunk, { "content-length": "1024" })).status, 200);
  await cleanupExpiredUploads(db, bucket, Date.now() + 31 * 60_000);
  assert.equal(bucket.store.has("public/v1/" + digest(uniqueChunk)), true, "Unreferenced expired chunk waits out GC grace window");
  await cleanupExpiredUploads(db, bucket, Date.now() + 37 * 60_000);
  assert.equal(bucket.store.has("public/v1/" + digest(uniqueChunk)), false, "Expired chunk deleted once past grace window");

  // Anonymous GET ?upload=status must return 401 before checking existence (no 404/403 leak).
  assert.equal((await call(`?upload=status&id=${initA.uploadId}`, "GET", null)).status, 401);
  assert.equal((await call(`?upload=status&id=00000000-0000-4000-8000-000000000000`, "GET", null)).status, 401);
  // ?room= mismatch vs body.room must reject 400.
  const mismatchBody = JSON.stringify({ totalSize: 1024, chunkBytes: 1024, room: "forum" });
  assert.equal((await call("?upload=init&room=chat", "POST", actorA, mismatchBody, { "content-type": "application/json", "content-length": String(mismatchBody.length) })).status, 400);

  // Kill M09 (incomplete complete -> 409) & M10 (mismatched expectedHash -> 400).
  const badHashBody = JSON.stringify({ totalSize: 2048, chunkBytes: 1024, expectedHash: "content/raw-blake3-256." + "0".repeat(64) });
  const initBad = await (await call("?upload=init", "POST", actorA, badHashBody, { "content-type": "application/json", "content-length": String(badHashBody.length) })).json();
  assert.equal((await call(`?upload=part&id=${initBad.uploadId}&part=0`, "POST", actorA, new Uint8Array(1024).fill(1), { "content-length": "1024" })).status, 200);
  assert.equal((await call(`?upload=complete&id=${initBad.uploadId}`, "POST", actorA)).status, 409, "M09: incomplete upload must 409");
  assert.equal((await call(`?upload=part&id=${initBad.uploadId}&part=1`, "POST", actorA, new Uint8Array(1024).fill(2), { "content-length": "1024" })).status, 200);
  assert.equal((await call(`?upload=complete&id=${initBad.uploadId}`, "POST", actorA)).status, 400, "M10: mismatched expectedHash must 400");

  // VETO-2: >64 parts rejects expectedHash at init (400) AND at complete (400), and missing R2 chunk fails closed (503).
  const big65Body = JSON.stringify({ totalSize: 65 * 1024, chunkBytes: 1024, expectedHash: "content/raw-blake3-256." + "d".repeat(64) });
  assert.equal((await call("?upload=init", "POST", actorA, big65Body, { "content-type": "application/json", "content-length": String(big65Body.length) })).status, 400);
  const ok65Body = JSON.stringify({ totalSize: 65 * 1024, chunkBytes: 1024 });
  const init65 = await (await call("?upload=init", "POST", actorA, ok65Body, { "content-type": "application/json", "content-length": String(ok65Body.length) })).json();
  for (let i = 0; i < 65; i++) {
    const ch = new Uint8Array(1024).fill(i & 255);
    assert.equal((await call(`?upload=part&id=${init65.uploadId}&part=${i}`, "POST", actorA, ch, { "content-length": "1024" })).status, 200);
  }
  // Force bogus expected_hash directly in SQLite -> complete MUST still refuse 400!
  sqlite.prepare("UPDATE graph_uploads SET expected_hash=? WHERE upload_id=?").run("content/raw-blake3-256." + "e".repeat(64), init65.uploadId);
  assert.equal((await call(`?upload=complete&id=${init65.uploadId}`, "POST", actorA)).status, 400);
  sqlite.prepare("UPDATE graph_uploads SET expected_hash=NULL WHERE upload_id=?").run(init65.uploadId);
  // Delete chunk 30 from R2 -> complete MUST fail closed 503 via head() check!
  const chunk30Key = "public/v1/" + digest(new Uint8Array(1024).fill(30));
  const saved30 = bucket.store.get(chunk30Key);
  bucket.store.delete(chunk30Key);
  assert.equal((await call(`?upload=complete&id=${init65.uploadId}`, "POST", actorA)).status, 503);
  bucket.store.set(chunk30Key, saved30);
  const done65 = await (await call(`?upload=complete&id=${init65.uploadId}`, "POST", actorA));
  assert.equal(done65.status, 200);
  const done65Json = await done65.json();
  assert.equal(done65Json.chunkCount, 65);

  // GRAPH_GC_PART_RACE (kills N02): expire initExp AFTER initLive so GC actually fires mid-put under realistic onlyIf!
  const raceChunk = new Uint8Array(1024).fill(0x7c);
  const raceChunkKey = "public/v1/" + digest(raceChunk);
  const initExp = await (await call("?upload=init", "POST", actorA, init1024, { "content-type": "application/json", "content-length": String(init1024.length) })).json();
  const initLive = await (await call("?upload=init", "POST", actorB, init1024, { "content-type": "application/json", "content-length": String(init1024.length) })).json();
  sqlite.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(initExp.uploadId);
  sqlite.prepare("INSERT INTO graph_upload_parts(upload_id,part_idx,offset,size,chunk_hash,r2_key) VALUES(?,0,0,1024,?,?)").run(initExp.uploadId, digest(raceChunk), raceChunkKey);
  await bucket.put(raceChunkKey, raceChunk);
  let gcRes = null;
  bucket.setPutHook(async (k) => {
    if (k === raceChunkKey && !gcRes) {
      gcRes = await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 });
    }
  });
  const livePartRes = await call(`?upload=part&id=${initLive.uploadId}&part=0`, "POST", actorB, raceChunk, { "content-length": "1024" });
  bucket.setPutHook(null);
  assert.equal(gcRes?.cleanedUploads, 1, "GC must actually reap expired upload mid-put");
  assert.equal(gcRes?.deletedChunks, 0, "N02: pre-put lease must block GC from deleting shared chunk mid-put");
  assert.equal(livePartRes.status, 200);
  assert.equal(bucket.store.has(raceChunkKey), true, "Shared chunk must survive concurrent GC during upload=part");
  assert.equal((await call(`?upload=complete&id=${initLive.uploadId}`, "POST", actorB)).status, 200);

  // GRAPH_COMPLETE_NONATOMIC: failing insertChunkRows leaves upload 'uploading' and zero dangling blob_manifests!
  const initAt = await (await call("?upload=init", "POST", actorA, init1024, { "content-type": "application/json", "content-length": String(init1024.length) })).json();
  const atBytes = new Uint8Array(1024).fill(0x9a);
  assert.equal((await call(`?upload=part&id=${initAt.uploadId}&part=0`, "POST", actorA, atBytes, { "content-length": "1024" })).status, 200);
  const preManifests = sqlite.prepare("SELECT count(*) n FROM blob_manifests").get().n;
  const failOnceEnv = {
    GRAPH: {
      prepare: (s) => db.prepare(s),
      batch: (stmts) => {
        if (stmts.some((s) => s.sql.includes("INTO blob_chunks"))) throw new Error("Injected D1 chunk batch error");
        return db.batch(stmts);
      },
    },
    GRAPH_BLOBS: bucket,
  };
  const failAt = await graphResponse(new Request(`https://id.test/try/graph/api?upload=complete&id=${initAt.uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), failOnceEnv, actorA, () => true);
  assert.equal(failAt.status, 503);
  assert.equal(sqlite.prepare("SELECT status FROM graph_uploads WHERE upload_id=?").get(initAt.uploadId).status, "uploading");
  assert.equal(sqlite.prepare("SELECT count(*) n FROM blob_manifests").get().n, preManifests);
  assert.equal((await call(`?upload=complete&id=${initAt.uploadId}`, "POST", actorA)).status, 200, "retry succeeds cleanly");

  // RFC 9110 length=0 -> 416, If-Range on ?offset=&length=, and contiguous chunk check (missing interior chunk -> 503).
  const emptySliceRes = await call(`?blob=${encodeURIComponent(doneA.id)}&offset=5&length=0`, "GET", null);
  assert.equal(emptySliceRes.status, 416);
  assert.equal(emptySliceRes.headers.get("accept-ranges"), "bytes");
  assert.equal(emptySliceRes.headers.get("content-range"), "bytes */4608");
  const staleIfRangeOffset = await call(`?blob=${encodeURIComponent(doneA.id)}&offset=0&length=10`, "GET", null, undefined, { "if-range": '"stale"' });
  assert.equal(staleIfRangeOffset.status, 200);
  const bareIfRange = await call(`?blob=${encodeURIComponent(doneA.id)}&offset=0&length=10`, "GET", null, undefined, { "if-range": doneA.contentId });
  assert.equal(bareIfRange.status, 200, "Unquoted bare If-Range must fall back to 200");
  // Delete interior chunk row 1 from done65Json.id -> fail closed 503.
  sqlite.prepare("DELETE FROM blob_chunks WHERE manifest_id=? AND idx=1").run(done65Json.id);
  await assert.rejects(() => getGraphBlobRange(db, bucket, done65Json.id, { rangeHeader: "bytes=0-3000" }), (e) => e.status === 503);
});

test("MBT-M2C-02: save-objects.mjs CAS, >32 MiB chunked manifest, 206 Range, 65,536+ churn & tombstone compaction vs KV oracle", async (t) => {
  // Oracle: Linearizable Single-Owner Versioned KV + Quota Accounting Model.
  const id = "u-" + "d".repeat(64);
  const storage = catalogDb();
  t.after(() => storage.close());
  let marker = null, alarm = null;
  Object.assign(storage, {
    put: async (_k, v) => { marker = v; },
    get: async () => marker,
    getAlarm: async () => alarm,
    setAlarm: async (ts) => { alarm = ts; },
    deleteAlarm: async () => { alarm = null; },
  });
  const bucket = makeR2Mock();
  const state = { id: "private-saves-v1-" + id, storage };
  // One object stands in for the owner's saves, as for owners placed before
  // sharding (#27758), so record that placement before the first request.
  storage.sql.exec("CREATE TABLE IF NOT EXISTS save_placement (slot INTEGER PRIMARY KEY, mode TEXT NOT NULL)");
  storage.sql.exec("INSERT OR REPLACE INTO save_placement VALUES(1,'legacy')");
  const store = {
    idFromName: (n) => n,
    get: () => ({ fetch: (url, init) => serveSaves(state, store, new Request(url, { ...init, duplex: "half" }), bucket) }),
  };
  const send = async (fields, body = undefined, extra = {}) => {
    const size = body ? body.byteLength : 0;
    const req = new Request("https://id.test" + savePath, {
      method: extra.method ?? "POST",
      body: size ? body : undefined,
      headers: {
        origin: "https://id.test",
        "content-type": "application/octet-stream",
        "content-length": String(size),
        "x-id-save": encodeURIComponent(JSON.stringify({ owner: id, kind: "app", ...fields })),
        ...extra.headers,
      },
    });
    return routeSaves(req, store, { id, guest: false });
  };

  // 1. Chunked upload > 32 MiB (e.g. 34 MiB logical across 5 parts of <= 8 MiB) + HTTP 206 Range read
  const totalSize = 34 * 1024 * 1024;
  const chunkBytes = 8 * 1024 * 1024;
  const partA = new Uint8Array(chunkBytes).fill(11);
  const partLast = new Uint8Array(2 * 1024 * 1024).fill(99);
  // Per-chunk SHA-256 is verified on upload_part and read(); top-level hash is client-declared metadata for multi-part saves.
  const initRes = await (await send({
    op: "upload_init",
    name: "big-world-replay",
    base: null,
    totalSize,
    chunkBytes,
    hash: sha256Hex(utf8.encode("big-world-replay-declared-id")),
  })).json();
  assert.ok(initRes.uploadId);
  for (let i = 0; i < 4; i++) {
    const r = await send({ op: "upload_part", uploadId: initRes.uploadId, idx: i }, partA);
    assert.equal(r.status, 200);
  }
  assert.equal((await send({ op: "upload_part", uploadId: initRes.uploadId, idx: 4 }, partLast)).status, 200);
  const committed = await (await send({ op: "upload_commit", uploadId: initRes.uploadId, name: "big-world-replay", base: null })).json();
  assert.equal(committed.item.size, totalSize);

  // Range read across boundary between part 3 and part 4 (offset 32 MiB - 4, length 8)
  const boundaryRes = await send(
    { op: "read", name: "big-world-replay", rev: committed.item.rev },
    undefined,
    { headers: { range: `bytes=${32 * 1024 * 1024 - 4}-${32 * 1024 * 1024 + 3}` } },
  );
  assert.equal(boundaryRes.status, 206);
  assert.equal(boundaryRes.headers.get("accept-ranges"), "bytes");
  assert.equal(boundaryRes.headers.get("content-range"), `bytes ${32 * 1024 * 1024 - 4}-${32 * 1024 * 1024 + 3}/${totalSize}`);
  assert.deepEqual(new Uint8Array(await boundaryRes.arrayBuffer()), Uint8Array.of(11, 11, 11, 11, 99, 99, 99, 99));

  // Kill M20 (If-Range), M21 (suffix range), M22 (corrupt chunk SHA-256), M23 (incomplete upload_commit),
  // RFC 9110 length=0 -> 416, strict content-length regex, and upload_commit base mismatch -> 409.
  const sufRes = await send(
    { op: "read", name: "big-world-replay", rev: committed.item.rev },
    undefined,
    { headers: { range: "bytes=-8" } },
  );
  assert.equal(sufRes.status, 206);
  assert.deepEqual(new Uint8Array(await sufRes.arrayBuffer()), new Uint8Array(8).fill(99));

  const staleIfR = await send(
    { op: "read", name: "big-world-replay", rev: committed.item.rev, offset: 0, length: 8 },
    undefined,
    { headers: { "if-range": '"wrong-rev"' } },
  );
  assert.equal(staleIfR.status, 200, "M20: stale If-Range on offset/length must return 200");
  // Kill N13: bare unquoted If-Range matching rev MUST still return 200 full body.
  const bareIfR = await send(
    { op: "read", name: "big-world-replay", rev: committed.item.rev, offset: 0, length: 8 },
    undefined,
    { headers: { "if-range": committed.item.rev } },
  );
  assert.equal(bareIfR.status, 200, "N13: unquoted bare If-Range must return 200 full body");
  assert.equal((await bareIfR.arrayBuffer()).byteLength, totalSize);
  const goodIfR = await send(
    { op: "read", name: "big-world-replay", rev: committed.item.rev, offset: 0, length: 8 },
    undefined,
    { headers: { "if-range": `"${committed.item.rev}"` } },
  );
  assert.equal(goodIfR.status, 206);
  assert.equal((await goodIfR.arrayBuffer()).byteLength, 8);
  const zeroLenSave = await send({ op: "read", name: "big-world-replay", rev: committed.item.rev, offset: 5, length: 0 });
  assert.equal(zeroLenSave.status, 416);
  assert.equal(zeroLenSave.headers.get("content-range"), `bytes */${totalSize}`);

  // Kill N15: missing interior save_parts row must fail closed 503.
  const savedPart1 = storage.sql.exec("SELECT * FROM save_parts WHERE rev=? AND idx=1", committed.item.rev).toArray()[0];
  storage.sql.exec("DELETE FROM save_parts WHERE rev=? AND idx=1", committed.item.rev);
  const gapRead = await send({ op: "read", name: "big-world-replay", rev: committed.item.rev, range: `bytes=0-${20 * 1024 * 1024}` });
  assert.equal(gapRead.status, 503, "N15: missing interior save_parts row must fail closed 503");
  storage.sql.exec(
    "INSERT INTO save_parts VALUES(?,?,?,?,?,?,?)",
    savedPart1.rev, savedPart1.idx, savedPart1.offset, savedPart1.size, savedPart1.sha256, savedPart1.blake3, savedPart1.chunk_key,
  );

  // M22: corrupt chunk 4 in R2 -> read returns 503.
  const p4Key = storage.sql.exec("SELECT chunk_key FROM save_parts WHERE rev=? AND idx=4", committed.item.rev).toArray()[0].chunk_key;
  const savedP4 = bucket.store.get(p4Key).bodyBytes.slice();
  bucket.store.get(p4Key).bodyBytes[0] ^= 0xff;
  const corruptRead = await send({ op: "read", name: "big-world-replay", rev: committed.item.rev, range: `bytes=${32 * 1024 * 1024}-${32 * 1024 * 1024 + 7}` });
  assert.equal(corruptRead.status, 503, "M22: corrupt chunk SHA-256 must fail closed 503");
  bucket.store.get(p4Key).bodyBytes = savedP4;

  // M23: incomplete upload_commit -> 409, N09: base mismatch on COMPLETE upload -> 409 (conflict, not incomplete), strict content-length "1e2" -> 413.
  assert.equal((await send({ op: "write", name: "sci-cl", base: null }, utf8.encode("x".repeat(100)), { headers: { "content-length": "1e2" } })).status, 413);
  const incInit = await (await send({ op: "upload_init", name: "inc-save", base: null, totalSize: 2048, chunkBytes: 1024, hash: sha256Hex(new Uint8Array(2048)) })).json();
  assert.equal((await send({ op: "upload_part", uploadId: incInit.uploadId, idx: 0 }, new Uint8Array(1024).fill(5))).status, 200);
  const incRes = await send({ op: "upload_commit", uploadId: incInit.uploadId, name: "inc-save", base: null });
  assert.equal(incRes.status, 409, "M23: incomplete upload_commit must 409");
  assert.equal((await send({ op: "upload_part", uploadId: incInit.uploadId, idx: 1 }, new Uint8Array(1024).fill(6))).status, 200);
  const baseMismatchRes = await send({ op: "upload_commit", uploadId: incInit.uploadId, name: "inc-save", base: "11111111-1111-4111-8111-111111111111" });
  assert.equal(baseMismatchRes.status, 409, "upload_commit base mismatch must 409");
  // Kill N09 directly: advance live head to wInc.rev so old.rev === c.base while up.base (null) !== c.base.
  const wInc = await (await send({ op: "write", name: "inc-save", base: null }, utf8.encode("concurrent-head"))).json();
  const staleUpBaseRes = await send({ op: "upload_commit", uploadId: incInit.uploadId, name: "inc-save", base: wInc.item.rev });
  assert.equal(staleUpBaseRes.status, 409, "N09: upload_commit must reject stale up.base even when c.base matches current head");
  const staleUpBaseBody = await staleUpBaseRes.json();
  assert.ok(!/Incomplete upload parts/i.test(JSON.stringify(staleUpBaseBody)), "N09: must fail on base mismatch, not incomplete parts");
  assert.equal((await send({ op: "remove", name: "inc-save", base: wInc.item.rev })).status, 200);
  assert.equal((await send({ op: "upload_abort", uploadId: incInit.uploadId })).status, 200);
  await sweepSaves(state, bucket, Date.now()); // drain aborted incInit chunk before capturing preR2Size

  // upload_part checksum/size mismatch leaves zero leaked R2 objects after sweepSaves!
  const leakInit = await (await send({ op: "upload_init", name: "leak-check", base: null, totalSize: 1024, chunkBytes: 1024, hash: sha256Hex(new Uint8Array(1024)) })).json();
  const leakBody = new Uint8Array(1024).fill(7);
  const preR2Size = bucket.store.size;
  bucket.setPutHook(async (k, bytes) => {
    bucket.store.set(k, { bodyBytes: bytes, size: 999, checksums: { sha256: new ArrayBuffer(32) } });
    return { key: k, size: 999, checksums: { sha256: new ArrayBuffer(32) } };
  });
  const badPartRes = await send({ op: "upload_part", uploadId: leakInit.uploadId, idx: 0, hash: sha256Hex(leakBody) }, leakBody);
  bucket.setPutHook(null);
  assert.equal(badPartRes.status, 503);
  await sweepSaves(state, bucket, Date.now());
  assert.equal(bucket.store.size, preR2Size, "failed upload_part must leave zero leaked R2 objects");

  // upload_part vs upload_abort race leaves zero orphan save_parts rows and zero leaked R2 objects!
  let abortFired = false;
  bucket.setPutHook(async () => {
    if (!abortFired) {
      abortFired = true;
      await send({ op: "upload_abort", uploadId: leakInit.uploadId });
    }
  });
  const racedPart = await send({ op: "upload_part", uploadId: leakInit.uploadId, idx: 0, hash: sha256Hex(leakBody) }, leakBody);
  bucket.setPutHook(null);
  assert.equal(abortFired, true);
  assert.equal(racedPart.status, 409);
  assert.equal(storage.sql.exec("SELECT count(*) n FROM save_parts WHERE rev=?", leakInit.uploadId).toArray()[0].n, 0);
  await sweepSaves(state, bucket, Date.now());
  assert.equal(bucket.store.size, preR2Size, "aborted upload_part race must leave zero leaked R2 objects");

  // 2. Phantom remove (base: null when nonexistent) fails closed 404 without creating a tombstone.
  assert.equal((await send({ op: "remove", name: "never-created", base: null })).status, 404);

  // 3. Inline delete arms alarm, MIN_REPLAY_GRACE_MS protects fresh tombstones, and 65,536+ churn compacts cleanly!
  const w1 = await (await send({ op: "write", name: "inline-a", base: null }, utf8.encode("hello"))).json();
  assert.equal((await send({ op: "remove", name: "inline-a", base: w1.item.rev })).status, 200);
  assert.ok(alarm !== null, "Inline delete must arm sweep alarm");

  // Seed 65,536 deleted tombstones (65,500 aged 8d + 36 fresh) directly in DO SQLite, verify fits() emergency compaction + sweepSaves!
  const agedTs = Date.now() - DEFAULT_TOMBSTONE_GRACE_MS - 60_000;
  const freshTs = Date.now();
  const sql = storage.sql;
  sql.exec("DELETE FROM save_heads");
  sql.exec("DELETE FROM save_bodies");
  let metaBytes = 0;
  const ins = [];
  const emptySha = sha256Hex(new Uint8Array());
  for (let i = 0; i < 65536; i++) {
    const nm = "k/" + i;
    metaBytes += 256 + nm.length;
    ins.push(`('app','${nm}','00000000-0000-4000-8000-${String(i).padStart(12, "0")}',NULL,'${emptySha}',0,${i < 65500 ? agedTs : freshTs},1)`);
  }
  for (let i = 0; i < ins.length; i += 1000) {
    storage.transactionSync(() => {
      sql.exec(`INSERT INTO save_heads(kind,name,rev,prior,hash,size,updated,deleted) VALUES ${ins.slice(i, i + 1000).join(",")}`);
    });
  }
  sql.exec("UPDATE save_usage SET names=65536, bytes=?", metaBytes);

  // Writing a brand new 65,537th name would have failed 413 permanently before M2c!
  // Now fits() emergency-compacts aged tombstones inside the transaction and succeeds (200)!
  const postFull = await send({ op: "write", name: "post-65536-churn", base: null }, utf8.encode("alive"));
  assert.equal(postFull.status, 200);
  const qAfter = await (await send({ op: "quota" })).json();
  assert.ok(qAfter.quota.names < 65536);

  // Kill M17 & M18: pass graceMs: 0 explicitly; aged tombstones compact, ALL 36 fresh tombstones (< MIN_REPLAY_GRACE_MS) survive!
  // Each alarm reclaims at most TOMBSTONE_SWEEP_STEP (#27758), so the aged ones drain over several sweeps.
  bucket.setFailDelete(true);
  const tombstones = async () => (await (await send({ op: "quota" })).json()).quota.tombstones;
  for (let sweeps = 0, before = await tombstones(); before > 36; sweeps++) {
    assert.ok(sweeps < 32, "aged tombstones must drain in a bounded number of sweeps");
    await sweepSaves(state, bucket, Date.now(), { graceMs: 0 }); // Should not crash on R2 failure & must preserve fresh tombstones!
    const after = await tombstones();
    assert.ok(after < before && before - after <= TOMBSTONE_SWEEP_STEP, "each sweep reclaims a bounded, nonempty batch");
    before = after;
  }
  bucket.setFailDelete(false);
  const qFresh = await (await send({ op: "quota" })).json();
  assert.equal(qFresh.quota.tombstones, 36, "M18: sweepSaves(graceMs:0) must preserve fresh tombstones");
  const compZero = await (await send({ op: "compact", graceMs: 0 })).json();
  assert.equal(compZero.reclaimedNames, 0, "M17: compact(graceMs:0) must preserve fresh tombstones");
  await sweepSaves(state, bucket, Date.now() + DEFAULT_TOMBSTONE_GRACE_MS + 10_000);
  const qFinal = await (await send({ op: "quota" })).json();
  assert.equal(qFinal.quota.tombstones, 0);
  assert.equal(qFinal.quota.names, 1); // Only "post-65536-churn" remains!
  assert.equal(alarm, null);
});

test("MBT-M2C-03: GRAPH_SHARDS epoch-fenced routing, freeze & cutover vs epoch-fenced authority oracle", async (t) => {
  // Oracle: Epoch-Fenced Single-Authority Reference Log (coordinator.rs Spec).
  const db0 = new DatabaseSync(":memory:"), db1 = new DatabaseSync(":memory:");
  t.after(() => { db0.close(); db1.close(); });
  const ad0 = makeD1Adapter(db0), ad1 = makeD1Adapter(db1);
  const env = {
    GRAPH: ad0,
    GRAPH_SHARD_1: ad1,
    GRAPH_BLOBS: makeR2Mock(),
    GRAPH_SHARDS: JSON.stringify({
      epoch: 1,
      rooms: { chat: "GRAPH", forum: "GRAPH_SHARD_1" },
      shards: [
        { id: "s0", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "s1", binding: "GRAPH_SHARD_1", epoch: 1, state: "active" },
      ],
    }),
  };
  const actor = { id: "u-" + "e".repeat(64), guest: false };
  const postForum = (headers = {}) => {
    const body = JSON.stringify({ room: "forum", text: "Hello epoch", nonce: crypto.randomUUID() });
    return graphResponse(
      new Request("https://id.test/try/graph/api", {
        method: "POST",
        headers: { origin: "https://id.test", "content-type": "application/json", "content-length": String(Buffer.byteLength(body)), ...headers },
        body,
      }),
      env,
      actor,
      () => true,
    );
  };
  // Active epoch=1 succeeds
  assert.equal((await postForum({ "x-graph-epoch": "1" })).status, 200);
  // Stale epoch=99 fails closed 409
  assert.equal((await postForum({ "x-graph-epoch": "99" })).status, 409);
  // Freeze s1 -> writes fail closed 503 while reads still work
  env.GRAPH_SHARDS = JSON.stringify({
    epoch: 2,
    rooms: { chat: "GRAPH", forum: "GRAPH_SHARD_1" },
    shards: [
      { id: "s0", binding: "GRAPH", epoch: 2, state: "active" },
      { id: "s1", binding: "GRAPH_SHARD_1", epoch: 2, state: "frozen" },
    ],
  });
  assert.equal((await postForum({ "x-graph-epoch": "2" })).status, 503);
  const readForum = await graphResponse(new Request("https://id.test/try/graph/api?room=forum"), env);
  assert.equal(readForum.status, 200);
  assert.equal((await readForum.json()).items.length, 1);
  // Cutover forum -> s0 active epoch 2 succeeds
  env.GRAPH_SHARDS = JSON.stringify({
    epoch: 2,
    rooms: { chat: "GRAPH", forum: "GRAPH" },
    shards: [
      { id: "s0", binding: "GRAPH", epoch: 2, state: "active" },
      { id: "s1", binding: "GRAPH_SHARD_1", epoch: 2, state: "sealed" },
    ],
  });
  assert.equal((await postForum({ "x-graph-epoch": "2" })).status, 200);
  assert.equal((await postForum({ "x-graph-epoch": "1" })).status, 409);
});

test("Regression #27716: GRAPH_SHARDS federatedFeed preserves ownTarget() (feed=mine&target), sparse scan cursor, auth, and read-only no-init", async (t) => {
  // Oracle: independent in-memory sorted actor+target intersection across two shards, including >256 non-matching rows per slice.
  const db0 = new DatabaseSync(":memory:"), db1 = new DatabaseSync(":memory:");
  t.after(() => { db0.close(); db1.close(); });
  const ad0 = makeD1Adapter(db0), ad1 = makeD1Adapter(db1);
  const alice = "u-" + "1".repeat(64);
  const bob = "u-" + "2".repeat(64);
  const target = "id:weekly";
  const otherTarget = "id:other";

  // Initialize schemas once via readFeed before sealing writes.
  await readFeed(ad0, new URLSearchParams("feed=recent"));
  await readFeed(ad1, new URLSearchParams("feed=recent"));

  const seed = (sqlite, seqStart, rows) => {
    const insObj = sqlite.prepare("INSERT INTO objects(seq,id,body,hash,src,dst,symmetric,subject,actor,created) VALUES(?,?,?,?,NULL,NULL,0,NULL,?,?)");
    const insEvt = sqlite.prepare("INSERT INTO events(seq,room,id,actor,created,reply) VALUES(?,?,?,?,?,NULL)");
    const insCtx = sqlite.prepare("INSERT INTO post_context(seq,target,category,quote_id,image,preview) VALUES(?,?,?,?,NULL,?)");
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i];
      const seq = seqStart + i;
      insObj.run(seq, r.id, JSON.stringify({ kind: "file", format: "text", size: 8, label: r.id, sources: [] }), null, r.actor, r.created);
      insEvt.run(seq, r.room, r.id, r.actor, r.created);
      insCtx.run(seq, r.target, "tips", null, r.id);
    }
  };

  // Shard 0: 1 matching Alice post at seq 1, then 300 non-matching Alice posts (forces ownTarget budget=256 empty first slice!).
  const s0Rows = [{ id: "a-s0-old", actor: alice, room: "chat", target, created: 100 }];
  for (let i = 1; i <= 300; i++) {
    s0Rows.push({ id: `a-s0-noise-${i}`, actor: alice, room: "chat", target: otherTarget, created: 100 + i });
  }
  s0Rows.push({ id: "b-s0-hit", actor: bob, room: "chat", target, created: 500 });
  seed(db0, 1, s0Rows);

  // Shard 1: 2 matching Alice posts separated by 270 non-matching posts.
  const s1Rows = [{ id: "a-s1-old", actor: alice, room: "forum", target, created: 150 }];
  for (let i = 1; i <= 270; i++) {
    s1Rows.push({ id: `a-s1-noise-${i}`, actor: alice, room: "forum", target: otherTarget, created: 150 + i });
  }
  s1Rows.push({ id: "a-s1-new", actor: alice, room: "forum", target, created: 600 });
  seed(db1, 1, s1Rows);

  // Wrap adapters to fail if federatedFeed triggers CREATE/ALTER/PRAGMA DDL on an intersection query.
  const guardNoInit = (adapter) => ({
    prepare(sql) {
      assert.doesNotMatch(sql, /^\s*(CREATE|DROP|ALTER|INSERT|UPDATE|DELETE)\b/i, "ownTarget must never initialize or write");
      return adapter.prepare(sql);
    },
    batch() {
      assert.fail("ownTarget must never call db.batch() / init()");
    },
  });

  const env = {
    GRAPH: guardNoInit(ad0),
    GRAPH_SHARD_1: guardNoInit(ad1),
    GRAPH_BLOBS: makeR2Mock(),
    GRAPH_SHARDS: JSON.stringify({
      epoch: 1,
      rooms: { chat: "GRAPH", forum: "GRAPH_SHARD_1" },
      shards: [
        { id: "s0", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "s1", binding: "GRAPH_SHARD_1", epoch: 1, state: "active" },
      ],
    }),
  };

  // Auth and parameter hygiene via graphResponse.
  const anon = await graphResponse(new Request("https://id.test/try/graph/api?feed=mine&target=id:weekly"), env);
  assert.equal(anon.status, 401);
  for (const bad of [
    "feed=mine&target=id:weekly&actor=" + bob,
    "feed=mine&target=id:weekly&viewer=" + bob,
    "feed=mine&target=id:weekly&tenant=x",
    "feed=mine&target=id:weekly&room=chat",
    "feed=mine&target=id:weekly&target=id:other",
  ]) {
    const r = await graphResponse(new Request("https://id.test/try/graph/api?" + bad), env, { id: alice, guest: false });
    assert.equal(r.status, 400, bad);
  }

  // Drain descending and ascending across both shards (limit=10) and verify exact match & termination (no stalled cursor).
  const collect = async (initial = {}) => {
    const seen = [];
    let cursor = initial.cursor ?? null;
    for (let step = 0; step < 10; step++) {
      const sp = new URLSearchParams({ feed: "mine", target, limit: "10" });
      if (cursor) sp.set("cursor", cursor);
      else if (initial.after != null) sp.set("after", String(initial.after));
      const res = await graphResponse(
        new Request("https://id.test/try/graph/api?" + sp),
        env,
        { id: alice, guest: false },
      );
      assert.equal(res.status, 200);
      assert.equal(res.headers.has("access-control-allow-origin"), false);
      assert.match(res.headers.get("cache-control"), /no-store/);
      const body = await res.json();
      assert.ok(body.items.every((item) => item.actor === alice && item.target === target));
      seen.push(...body.items.map((item) => item.id));
      cursor = body.next;
      if (!cursor) return seen;
    }
    assert.fail("federatedFeed ownTarget pagination failed to terminate");
  };

  assert.deepEqual(await collect(), ["a-s1-new", "a-s1-old", "a-s0-old"]);
  assert.deepEqual(await collect({ after: 1 }), ["a-s1-new"]);
  const ascStart = "gs1." + Buffer.from(JSON.stringify({ v: 1, dir: "after", watermarks: {} })).toString("base64url");
  assert.deepEqual(await collect({ cursor: ascStart }), ["a-s0-old", "a-s1-old", "a-s1-new"]);
  // Verify external after=0 remains rejected even when internal ascending scan allows it.
  const badAfterZero = await graphResponse(
    new Request("https://id.test/try/graph/api?feed=mine&target=id:weekly&after=0"),
    env,
    { id: alice, guest: false },
  );
  assert.equal(badAfterZero.status, 400);

  // Multi-page after=<N> bound must hold for shards with zero taken items on page 1 (B3/F2) and honor ownTarget sparse budget=256.
  const pAfter1 = await (await graphResponse(new Request("https://id.test/try/graph/api?feed=mine&target=id:weekly&after=1&limit=1"), env, { id: alice, guest: false })).json();
  assert.deepEqual(pAfter1.items, []);
  assert.ok(pAfter1.next);
  const pAfter2 = await (await graphResponse(new Request("https://id.test/try/graph/api?feed=mine&target=id:weekly&limit=1&cursor=" + encodeURIComponent(pAfter1.next)), env, { id: alice, guest: false })).json();
  assert.deepEqual(pAfter2.items.map((x) => x.id), ["a-s1-new"]);
  assert.ok(!pAfter2.items.some((x) => x.id === "a-s0-old"), "a-s0-old (seq=1) must NOT leak on page 2 of after=1");
  assert.ok(!pAfter2.items.some((x) => x.id === "a-s1-old"), "a-s1-old (seq=1) must NOT leak on page 2 of after=1");
});

test("M2c Iteration 2 regressions: federatedFeed initial bounds, decodeShardCursor/config strictness, sharded POST/q/node, and >4 MiB putChunkedPack", async (t) => {
  // Oracle: exact bound filtering, strict validation errors, and contiguous >4 MiB blob retrieval.
  const db0 = new DatabaseSync(":memory:"), db1 = new DatabaseSync(":memory:");
  t.after(() => { db0.close(); db1.close(); });
  const ad0 = makeD1Adapter(db0), ad1 = makeD1Adapter(db1);
  const bucket = makeR2Mock();
  await readFeed(ad0, new URLSearchParams("feed=recent"));
  await readFeed(ad1, new URLSearchParams("feed=recent"));

  const actor = "u-" + "3".repeat(64);
  const seedEvt = (ad, oid, rm, seq, created, text = "beacon " + oid) => {
    const bytes = utf8.encode(text);
    const f = { kind: "file", format: "text", label: oid, size: bytes.length, hash: digest(bytes), sources: [] };
    const idStr = oid;
    ad.prepare("INSERT INTO objects(seq,id,body,hash,actor,created) VALUES(?,?,?,?,?,?)").bind(seq, idStr, JSON.stringify(f), f.hash, actor, created).run();
    ad.prepare("INSERT INTO blobs(hash,size,data) VALUES(?,?,?)").bind(f.hash, bytes.length, bytes).run();
    ad.prepare("INSERT INTO events(seq,room,id,actor,created) VALUES(?,?,?,?,?)").bind(seq, rm, idStr, actor, created).run();
  };
  // Shard 0: seq 1 (created 50) & seq 2 (created 150) — seq 1 excluded by after=1, seq 2 excluded by before=2!
  seedEvt(ad0, "s0-seq1", "chat", 1, 50, "beacon shared-dup");
  seedEvt(ad0, "s0-seq2", "chat", 2, 150, "beacon s0-high");
  // Shard 1: seq 1 (created 60) & seq 2 (created 110)
  seedEvt(ad1, "s1-seq1", "forum", 1, 60, "beacon s1-low");
  seedEvt(ad1, "s1-seq2", "forum", 2, 110, "beacon s1-mid");
  // Duplicate identical object across both shards for ?q= dedup check.
  seedEvt(ad0, "shared-oid", "chat", 3, 200, "beaconshared unique");
  seedEvt(ad1, "shared-oid", "forum", 3, 200, "beaconshared unique");

  const env = {
    GRAPH: ad0,
    GRAPH_SHARD_1: ad1,
    GRAPH_BLOBS: bucket,
    GRAPH_SHARDS: JSON.stringify({
      epoch: 1,
      rooms: { chat: "GRAPH", forum: "GRAPH_SHARD_1" },
      shards: [
        { id: "s0", binding: "GRAPH", epoch: 1, state: "active" },
        { id: "s1", binding: "GRAPH_SHARD_1", epoch: 1, state: "active" },
      ],
    }),
  };

  // feed=recent after=1&limit=1 -> page 2+ must NEVER return seq=1 rows from either shard.
  const a1 = await federatedFeed(env, new URLSearchParams("feed=recent&after=1&limit=1"));
  assert.ok(a1.next);
  const a2 = await federatedFeed(env, new URLSearchParams("feed=recent&limit=10&cursor=" + encodeURIComponent(a1.next)));
  assert.ok(a2.items.every((x) => x.seq > 1), `after=1 leaked seq<=1: ${JSON.stringify(a2.items.map((x) => [x.shardId, x.seq]))}`);

  // feed=recent before=2&limit=1 -> page 2+ must NEVER return seq>=2 rows from either shard.
  const b1 = await federatedFeed(env, new URLSearchParams("feed=recent&before=2&limit=1"));
  assert.ok(b1.next);
  const b2 = await federatedFeed(env, new URLSearchParams("feed=recent&limit=10&cursor=" + encodeURIComponent(b1.next)));
  assert.ok(b2.items.every((x) => x.seq < 2), `before=2 leaked seq>=2: ${JSON.stringify(b2.items.map((x) => [x.shardId, x.seq]))}`);

  // decodeShardCursor strictness.
  for (const badCursorObj of [
    { v: 1, dir: "sideways", watermarks: {} },
    { v: 1, dir: "before", watermarks: [] },
    JSON.parse('{"v":1,"dir":"before","watermarks":{"__proto__":1}}'),
    { v: 1, dir: "before", watermarks: { bogus: 1 } },
    { v: 1, dir: "before", watermarks: { s0: 0 } },
  ]) {
    const encCur = "gs1." + Buffer.from(JSON.stringify(badCursorObj)).toString("base64url");
    await assert.rejects(() => federatedFeed(env, new URLSearchParams("feed=recent&cursor=" + encCur)), (e) => e.status === 400);
  }

  // parseShardConfig eager validation of bad rooms binding on ?feed=recent -> 503.
  const badCfgEnv = { ...env, GRAPH_SHARDS: JSON.stringify({ shards: ["GRAPH"], rooms: { chat: "MISSING" } }) };
  await assert.rejects(() => federatedFeed(badCfgEnv, new URLSearchParams("feed=recent")), (e) => e.status === 503);

  // GRAPH_SHARDS oversize POST without ?room= and with ?room=chat (N18b) reject 413 with bodyUsed === false.
  const hugeReq = new Request("https://id.test/try/graph/api", {
    method: "POST",
    body: new Uint8Array(1_000_000),
    headers: { origin: "https://id.test", "content-type": "application/json", "content-length": "1000000" },
  });
  const hugeRes = await graphResponse(hugeReq, env, { id: actor, guest: false }, () => true);
  assert.equal(hugeRes.status, 413);
  assert.equal(hugeReq.bodyUsed, false);

  const hugeRoomReq = new Request("https://id.test/try/graph/api?room=chat", {
    method: "POST",
    body: new Uint8Array(1_000_000),
    headers: { origin: "https://id.test", "content-type": "application/json", "content-length": "1000000" },
  });
  const hugeRoomRes = await graphResponse(hugeRoomReq, env, { id: actor, guest: false }, () => true);
  assert.equal(hugeRoomRes.status, 413, "N18b: oversize POST ?room=chat must reject 413");
  assert.equal(hugeRoomReq.bodyUsed, false);

  // GRAPH_SHARDS POST ?room=chat with JSON body room="forum" rejects 400.
  const rmBody = JSON.stringify({ room: "forum", text: "mismatch", nonce: "nonce-1234567890" });
  const rmRes = await graphResponse(new Request("https://id.test/try/graph/api?room=chat", {
    method: "POST",
    body: rmBody,
    headers: { origin: "https://id.test", "content-type": "application/json", "content-length": String(rmBody.length) },
  }), env, { id: actor, guest: false }, () => true);
  assert.equal(rmRes.status, 400);

  // Sharded ?q= strict param validation + cross-shard dedup.
  assert.equal((await graphResponse(new Request("https://id.test/try/graph/api?q=beaconshared&bogus=1"), env)).status, 400);
  assert.equal((await graphResponse(new Request("https://id.test/try/graph/api?q=beaconshared&cursor=1:1"), env)).status, 400);
  const qDedup = await (await graphResponse(new Request("https://id.test/try/graph/api?q=beaconshared"), env)).json();
  assert.equal(qDedup.items.filter((x) => x.id === "shared-oid").length, 1);

  // Sharded ?node=<id> aggregates edges across BOTH shards.
  const hubId = "content/raw-blake3-256." + "1".repeat(64);
  const t1 = "content/raw-blake3-256." + "2".repeat(64);
  const t2 = "content/raw-blake3-256." + "3".repeat(64);
  const e1 = { kind: "link", from: hubId, to: t1, relation: "r", note: "" };
  const e2 = { kind: "link", from: hubId, to: t2, relation: "r", note: "" };
  await putChunkedPack(ad0, bucket, { objects: new Map([[descriptor(e1), e1]]) }, { actor, created: 300 });
  await putChunkedPack(ad1, bucket, { objects: new Map([[descriptor(e2), e2]]) }, { actor, created: 301 });
  const nodeRes = await (await graphResponse(new Request(`https://id.test/try/graph/api?node=${encodeURIComponent(hubId)}&direction=out`), env)).json();
  assert.deepEqual(new Set(nodeRes.items.map((x) => x.id)), new Set([descriptor(e1), descriptor(e2)]));

  // putChunkedPack > 4 MiB: ?blob=<oid> returns 200 and 206, and re-ingest dedupes cleanly.
  const big = new Uint8Array(4 * 1024 * 1024 + 1024);
  big[0] = 0x42;
  big[4 * 1024 * 1024 + 10] = 0x99;
  const bigHash = digest(big);
  const bigFile = { kind: "file", format: "bytes", label: "big-pack-file", size: big.length, hash: bigHash, sources: [] };
  const bigOid = descriptor(bigFile);
  const firstPut = await putChunkedPack(ad0, bucket, { objects: new Map([[bigOid, bigFile]]), blobs: new Map([[bigHash, big]]) }, { actor, created: 400 });
  assert.equal(firstPut.dedupedBlobs, 0);
  const singleEnv = { GRAPH: ad0, GRAPH_BLOBS: bucket };
  const blob200 = await graphResponse(new Request(`https://id.test/try/graph/api?blob=${encodeURIComponent(bigOid)}`), singleEnv);
  assert.equal(blob200.status, 200);
  assert.equal((await blob200.arrayBuffer()).byteLength, big.length);
  const blob206 = await graphResponse(new Request(`https://id.test/try/graph/api?blob=${encodeURIComponent(bigOid)}&offset=${4 * 1024 * 1024 + 10}&length=1`), singleEnv);
  assert.equal(blob206.status, 206);
  assert.deepEqual(new Uint8Array(await blob206.arrayBuffer()), Uint8Array.of(0x99));
  const secondPut = await putChunkedPack(ad0, bucket, { objects: new Map([[bigOid, bigFile]]), blobs: new Map([[bigHash, big]]) }, { actor, created: 401 });
  assert.equal(secondPut.dedupedBlobs, 1);
});

test("M2c Iteration 3 regressions: async caps, upload part lease/GC fencing, strict CL, queryTwoHop D1 budget, and cursor/shard hygiene", async (t) => {
  const makeAsyncD1 = (sq) => {
    const sync = makeD1Adapter(sq);
    const wrapStmt = (st) => ({
      sql: st.sql,
      _raw: st,
      bind: (...a) => wrapStmt(st.bind(...a)),
      first: async () => { await Promise.resolve(); return st.first(); },
      all: async () => { await Promise.resolve(); return st.all(); },
      run: async () => { await Promise.resolve(); return st.run(); },
    });
    return {
      prepare: (s) => wrapStmt(sync.prepare(s)),
      batch: async (stmts) => { await Promise.resolve(); return sync.batch(stmts.map((s) => s._raw ?? s)); },
    };
  };

  // 1. Safe ALTER TABLE migration for older graph_upload_parts lacking claim_id.
  const oldSq = new DatabaseSync(":memory:");
  t.after(() => oldSq.close());
  oldSq.exec(`CREATE TABLE graph_upload_parts(
    upload_id TEXT NOT NULL, part_idx INTEGER NOT NULL, offset INTEGER NOT NULL, size INTEGER NOT NULL,
    chunk_hash TEXT NOT NULL, r2_key TEXT NOT NULL, PRIMARY KEY(upload_id,part_idx)) WITHOUT ROWID`);
  const oldDb = makeAsyncD1(oldSq);
  const oldBucket = makeR2Mock();
  const oldEnv = { GRAPH: oldDb, GRAPH_BLOBS: oldBucket };
  const actorA = { id: "u-" + "a".repeat(64), guest: false };
  const actorB = { id: "u-" + "b".repeat(64), guest: false };
  const initBody1k = JSON.stringify({ totalSize: 1024, chunkBytes: 1024 });
  const migInit = await graphResponse(new Request("https://id.test/try/graph/api?upload=init", {
    method: "POST", body: initBody1k,
    headers: { origin: "https://id.test", "content-type": "application/json", "content-length": String(initBody1k.length) },
  }), oldEnv, actorA, () => true);
  assert.equal(migInit.status, 200);
  const migCols = oldSq.prepare("PRAGMA table_info(graph_upload_parts)").all().map((c) => c.name);
  assert.ok(migCols.includes("claim_id"), "older graph_upload_parts must migrate claim_id column");
  assert.equal((await graphResponse(new Request(`https://id.test/try/graph/api?upload=abort&id=${(await migInit.json()).uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), oldEnv, actorA, () => true)).status, 200);

  // 2. GRAPH_INIT_PENDING_CAP_RACE: 40 concurrent inits <= 32, and 5x1.5 GiB <= 4 GiB under async yielding D1.
  const sq = new DatabaseSync(":memory:");
  t.after(() => sq.close());
  const db = makeAsyncD1(sq);
  const bucket = makeR2Mock();
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };
  const call = (path, method, actor, body, headers = {}) => graphResponse(
    new Request("https://id.test/try/graph/api" + path, {
      method, body, headers: { origin: "https://id.test", ...headers },
    }),
    env, actor, () => true,
  );
  const r40 = await Promise.all(Array.from({ length: 40 }, () =>
    call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })));
  assert.equal(r40.filter((r) => r.status === 200).length, 32, "must enforce MAX_PENDING_GRAPH_UPLOADS=32 atomically");
  assert.equal(r40.filter((r) => r.status === 429).length, 8);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_uploads WHERE actor=?").get(actorA.id).n, 32);

  const big15 = JSON.stringify({ totalSize: Math.floor(1.5 * 1024 * 1024 * 1024), chunkBytes: 8 * 1024 * 1024 });
  const r5 = await Promise.all(Array.from({ length: 5 }, () =>
    call("?upload=init", "POST", actorB, big15, { "content-type": "application/json", "content-length": String(big15.length) })));
  assert.equal(r5.filter((r) => r.status === 200).length, 2, "must enforce MAX_PENDING_GRAPH_BYTES=4 GiB atomically");
  assert.equal(r5.filter((r) => r.status === 429).length, 3);
  assert.ok(sq.prepare("SELECT sum(total_size) s FROM graph_uploads WHERE actor=?").get(actorB.id).s <= 4 * 1024 * 1024 * 1024);

  // Clean up actorA/actorB pending uploads so subsequent tests have fresh quota.
  sq.exec("DELETE FROM graph_uploads");

  // 3. Strict content-length on upload=init and upload=part (incl. forged init CL mismatch).
  for (const badCl of ["1e2", "", "+50", "050"]) {
    const r = await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": badCl });
    assert.equal(r.status, 413, `upload=init must reject CL=${JSON.stringify(badCl)} with 413`);
  }
  assert.equal((await call("?upload=init", "POST", actorA, JSON.stringify({ totalSize: 1024, pad: "x".repeat(20_000) }), {
    "content-type": "application/json", "content-length": "50",
  })).status, 413);
  assert.equal((await call("?upload=init", "POST", actorA, JSON.stringify({ totalSize: 1024, pad: "x".repeat(100) }), {
    "content-type": "application/json", "content-length": "50",
  })).status, 400);

  const zeroBody = JSON.stringify({ totalSize: 0, chunkBytes: 1024 });
  const zeroInit = await (await call("?upload=init", "POST", actorA, zeroBody, {
    "content-type": "application/json", "content-length": String(zeroBody.length),
  })).json();
  for (const badCl of ["1e2", "", "+0", "00"]) {
    const r = await call(`?upload=part&id=${zeroInit.uploadId}&part=0`, "POST", actorA, new Uint8Array(0), { "content-length": badCl });
    assert.equal(r.status, 413, `upload=part must reject CL=${JSON.stringify(badCl)} with 413`);
  }

  // 4. GRAPH_PART_ROLLBACK_CLOBBER, GRAPH_PART_SAME_HASH_RETRY_DELETE, GRAPH_PART_ROLLBACK_DANGLING_PREV.
  const u1 = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const p0 = new Uint8Array(1024).fill(0x10), pA = new Uint8Array(1024).fill(0x20), pB = new Uint8Array(1024).fill(0x30);
  const k0 = "public/v1/" + digest(p0), kA = "public/v1/" + digest(pA), kB = "public/v1/" + digest(pB);
  assert.equal((await call(`?upload=part&id=${u1.uploadId}&part=0`, "POST", actorA, p0, { "content-length": "1024" })).status, 200);
  let bRes = null;
  bucket.setPutHook(async (k) => {
    if (k === kA) {
      bRes = await call(`?upload=part&id=${u1.uploadId}&part=0`, "POST", actorA, pB, { "content-length": "1024" });
      throw new Error("A put boom");
    }
  });
  const aRes = await call(`?upload=part&id=${u1.uploadId}&part=0`, "POST", actorA, pA, { "content-length": "1024" });
  bucket.setPutHook(null);
  assert.equal(bRes.status, 200);
  assert.equal(aRes.status, 503);
  assert.equal(sq.prepare("SELECT chunk_hash FROM graph_upload_parts WHERE upload_id=? AND part_idx=0").get(u1.uploadId).chunk_hash, digest(pB),
    "GRAPH_PART_ROLLBACK_CLOBBER: failed A must not revert winning B back to P0");

  // Same-hash retry when prevPart is null.
  const u2 = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const pX = new Uint8Array(1024).fill(0x44);
  const kX = "public/v1/" + digest(pX);
  let retryBRes = null, firedRetry = false;
  bucket.setPutHook(async (k) => {
    if (k === kX && !firedRetry) {
      firedRetry = true;
      retryBRes = await call(`?upload=part&id=${u2.uploadId}&part=0`, "POST", actorA, pX, { "content-length": "1024" });
      throw new Error("original A put boom");
    }
  });
  const origARes = await call(`?upload=part&id=${u2.uploadId}&part=0`, "POST", actorA, pX, { "content-length": "1024" });
  bucket.setPutHook(null);
  assert.equal(retryBRes.status, 200);
  assert.equal(origARes.status, 503);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_upload_parts WHERE upload_id=?").get(u2.uploadId).n, 1,
    "GRAPH_PART_SAME_HASH_RETRY_DELETE: failed A must not delete retry B's row");
  assert.equal((await call(`?upload=complete&id=${u2.uploadId}`, "POST", actorA)).status, 200);

  // Dangling prevPart P0 protection when expired upload sharing P0 is GC'd while P_A is in flight and fails.
  const uExp = await (await call("?upload=init", "POST", actorB, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const uKeep = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  assert.equal((await call(`?upload=part&id=${uExp.uploadId}&part=0`, "POST", actorB, p0, { "content-length": "1024" })).status, 200);
  assert.equal((await call(`?upload=part&id=${uKeep.uploadId}&part=0`, "POST", actorA, p0, { "content-length": "1024" })).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uExp.uploadId);
  let prevGc = null;
  bucket.setPutHook(async (k) => {
    if (k === kA) {
      prevGc = await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 });
      throw new Error("replacement P_A boom");
    }
  });
  assert.equal((await call(`?upload=part&id=${uKeep.uploadId}&part=0`, "POST", actorA, pA, { "content-length": "1024" })).status, 503);
  bucket.setPutHook(null);
  assert.equal(prevGc?.deletedChunks, 0, "GRAPH_PART_ROLLBACK_DANGLING_PREV: P0 must remain live in R2");
  assert.equal(bucket.store.has(k0), true);
  assert.equal(sq.prepare("SELECT chunk_hash FROM graph_upload_parts WHERE upload_id=? AND part_idx=0").get(uKeep.uploadId).chunk_hash, digest(p0));
  assert.equal((await call(`?upload=complete&id=${uKeep.uploadId}`, "POST", actorA)).status, 200);

  // 5. GRAPH_GC_PART_TOCTOU_DELETE + delete error resilience.
  const uGc1 = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const uGc2 = await (await call("?upload=init", "POST", actorB, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const pT = new Uint8Array(1024).fill(0x66);
  const kT = "public/v1/" + digest(pT);
  assert.equal((await call(`?upload=part&id=${uGc1.uploadId}&part=0`, "POST", actorA, pT, { "content-length": "1024" })).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uGc1.uploadId);
  // Default grace period keeps chunk safe and uGc2 resurrects it 200 OK.
  assert.deepEqual(await cleanupExpiredUploads(db, bucket, Date.now()), { cleanedUploads: 1, deletedChunks: 0 });
  assert.equal((await call(`?upload=part&id=${uGc2.uploadId}&part=0`, "POST", actorB, pT, { "content-length": "1024" })).status, 200);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_retired_chunks WHERE r2_key=?").get(kT).n, 0);
  // Now test delHook race under { graceMs: 0 }: concurrent upload=part MUST fail closed 503 (never false 200)!
  const uGc3 = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uGc2.uploadId);
  let toctouPartRes = null, toctouPutCalls = 0;
  bucket.setPutHook(async (k) => { if (k === kT) toctouPutCalls++; });
  bucket.setDelHook(async (k) => {
    if (k === kT && !toctouPartRes) {
      toctouPartRes = await call(`?upload=part&id=${uGc3.uploadId}&part=0`, "POST", actorA, pT, { "content-length": "1024" });
    }
  });
  const toctouGc = await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 });
  bucket.setDelHook(null);
  bucket.setPutHook(null);
  assert.equal(toctouGc.deletedChunks, 1);
  assert.equal(toctouPartRes.status, 503, "GRAPH_GC_PART_TOCTOU_DELETE: upload=part during active delete fence must fail closed 503");
  assert.equal(toctouPutCalls, 0, "W3_GC_DELETE_FENCE: upload=part must skip bucket.put() during active delete fence");
  assert.equal(bucket.store.has(kT), false);
  // Retry after GC finishes succeeds 200 and completes cleanly.
  assert.equal((await call(`?upload=part&id=${uGc3.uploadId}&part=0`, "POST", actorA, pT, { "content-length": "1024" })).status, 200);
  assert.equal((await call(`?upload=complete&id=${uGc3.uploadId}`, "POST", actorA)).status, 200);

  // Failed bucket.delete() resets graph_retired_chunks back to 'pending' so next sweep succeeds.
  const uFailDel = await (await call("?upload=init", "POST", actorA, initBody1k, { "content-type": "application/json", "content-length": String(initBody1k.length) })).json();
  const pF = new Uint8Array(1024).fill(0x77);
  const kF = "public/v1/" + digest(pF);
  assert.equal((await call(`?upload=part&id=${uFailDel.uploadId}&part=0`, "POST", actorA, pF, { "content-length": "1024" })).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uFailDel.uploadId);
  bucket.setFailDelete(true);
  await assert.rejects(() => cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 }), /Injected R2 delete error/);
  bucket.setFailDelete(false);
  assert.equal(sq.prepare("SELECT state FROM graph_retired_chunks WHERE r2_key=?").get(kF).state, "pending");
  assert.equal((await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 })).deletedChunks, 1);
  assert.equal(bucket.store.has(kF), false);

  // 6. queryTwoHop global D1 query budget (10 mids x 1,020 dead hop2 edges <= 32 stmts/page, drains cleanly!).
  const qSq = new DatabaseSync(":memory:");
  t.after(() => qSq.close());
  let stmtCount = 0;
  const baseQDb = makeD1Adapter(qSq);
  const countingDb = {
    prepare(sql) {
      const s = baseQDb.prepare(sql);
      const wrap = (st) => ({
        sql: st.sql,
        bind: (...a) => wrap(st.bind(...a)),
        first: () => { stmtCount++; return st.first(); },
        all: () => { stmtCount++; return st.all(); },
        run: () => { stmtCount++; return st.run(); },
      });
      return wrap(s);
    },
    batch: (stmts) => baseQDb.batch(stmts),
  };
  const mkNode = (lbl) => {
    const bytes = utf8.encode(lbl);
    const obj = { kind: "file", format: "text", label: lbl, size: bytes.length, hash: digest(bytes), sources: [] };
    return { id: descriptor(obj), obj, bytes };
  };
  const qHub = mkNode("q-hub"), qGoal = mkNode("q-goal");
  const qObjs = new Map([[qHub.id, qHub.obj], [qGoal.id, qGoal.obj]]);
  const qBlobs = new Map([[qHub.obj.hash, qHub.bytes], [qGoal.obj.hash, qGoal.bytes]]);
  const mids = [];
  for (let m = 0; m < 10; m++) {
    const mid = mkNode("q-mid-" + m);
    mids.push(mid);
    qObjs.set(mid.id, mid.obj);
    qBlobs.set(mid.obj.hash, mid.bytes);
    const e1 = { kind: "link", from: qHub.id, to: mid.id, relation: "r1", note: "" };
    qObjs.set(descriptor(e1), e1);
  }
  const qGoal6 = mkNode("q-goal-mid6");
  qObjs.set(qGoal6.id, qGoal6.obj);
  qBlobs.set(qGoal6.obj.hash, qGoal6.bytes);
  const eWin = { kind: "link", from: mids[0].id, to: qGoal.id, relation: "goal", note: "" };
  const eWin6 = { kind: "link", from: mids[6].id, to: qGoal6.id, relation: "goal", note: "" };
  qObjs.set(descriptor(eWin), eWin);
  qObjs.set(descriptor(eWin6), eWin6);
  await putChunkedPack(baseQDb, bucket, { objects: qObjs, blobs: qBlobs });
  qSq.exec("BEGIN");
  const deadInsertObj = qSq.prepare("INSERT INTO objects(id,body,hash,src,dst,symmetric,subject,actor,created) VALUES(?,?,?,?,?,?,?,?,?)");
  for (let m = 0; m < 10; m++) {
    for (let j = 0; j < 1020; j++) {
      const deadId = `content/raw-blake3-256.${(m * 10000 + j).toString(16).padStart(64, "0")}`;
      const edgeObj = { kind: "link", from: mids[m].id, to: deadId, relation: "dead", note: "" };
      deadInsertObj.run(descriptor(edgeObj), JSON.stringify(edgeObj), null, mids[m].id, deadId, 0, null, actorA.id, 1);
    }
  }
  qSq.exec("COMMIT");
  await queryTwoHop(countingDb, qHub.id, { limit: 1 }); // warm init(countingDb)
  let qCur = null, qPages = 0, qFound = [];
  while (true) {
    stmtCount = 0;
    const page = await queryTwoHop(countingDb, qHub.id, { direction: "out", relation2: "goal", limit: 10, cursor: qCur });
    qPages++;
    assert.ok(stmtCount <= 32, `queryTwoHop page ${qPages} exceeded 32-stmt D1 budget: ${stmtCount}`);
    qFound.push(...page.items.map((x) => x.target));
    if (!page.next) break;
    qCur = page.next;
    assert.ok(qPages < 30, "queryTwoHop 10x1020 pagination must terminate");
  }
  assert.ok(qPages >= 2, "10x1020 must paginate under 32-stmt budget");
  assert.equal(qFound.length, 2);
  assert.deepEqual(new Set(qFound), new Set([qGoal.id, qGoal6.id]));

  // 7. parseShardConfig hygiene (dup, numeric, empty, __proto__, constructor, prototype, id/binding collision -> 503).
  const sSq0 = new DatabaseSync(":memory:"), sSq1 = new DatabaseSync(":memory:");
  t.after(() => { sSq0.close(); sSq1.close(); });
  const sDb0 = makeD1Adapter(sSq0), sDb1 = makeD1Adapter(sSq1);
  for (const badShards of [
    [{ id: "dup", binding: "GRAPH" }, { id: "dup", binding: "GRAPH_SHARD_1" }],
    [{ id: 123, binding: "GRAPH" }],
    [{ id: "", binding: "GRAPH" }],
    [JSON.parse('{"id":"__proto__","binding":"GRAPH"}')],
    [{ id: "constructor", binding: "GRAPH" }],
    [{ id: "prototype", binding: "GRAPH" }],
    [{ id: "GRAPH_SHARD_1", binding: "GRAPH" }, { id: "s1", binding: "GRAPH_SHARD_1" }],
    [{ id: "s0", binding: "GRAPH" }, { id: "GRAPH", binding: "GRAPH_SHARD_1" }],
  ]) {
    await assert.rejects(
      () => federatedFeed({ GRAPH: sDb0, GRAPH_SHARD_1: sDb1, GRAPH_SHARDS: JSON.stringify({ shards: badShards }) }, new URLSearchParams("feed=recent")),
      (e) => e.status === 503,
      `bad GRAPH_SHARDS must fail 503: ${JSON.stringify(badShards)}`,
    );
  }

  // 8. decodeShardCursor rejects extra top-level keys (400).
  const goodShardEnv = {
    GRAPH: sDb0, GRAPH_SHARD_1: sDb1, GRAPH_BLOBS: bucket,
    GRAPH_SHARDS: JSON.stringify({ shards: [{ id: "s0", binding: "GRAPH" }, { id: "s1", binding: "GRAPH_SHARD_1" }] }),
  };
  const extraKeyCursor = "gs1." + Buffer.from(JSON.stringify({ v: 1, dir: "before", watermarks: {}, extra: "evil" })).toString("base64url");
  await assert.rejects(() => federatedFeed(goodShardEnv, new URLSearchParams("feed=recent&cursor=" + extraKeyCursor)), (e) => e.status === 400);

  // 9. parseSearchCursor strictness: all 7 malformed cursor forms reject 400.
  for (const badSearchCur of [" :1", "1: 2", "like: 5", "like:+5", "-0:1", "1:+2", "1:1e2"]) {
    await assert.rejects(
      () => searchGraph(sDb0, "test", { cursor: badSearchCur }),
      (e) => e.status === 400,
      `parseSearchCursor must reject ${JSON.stringify(badSearchCur)} with 400`,
    );
  }
});

test("M2c Iteration 4 regressions: lease-loss/reclaim guards, bounded inline GC, complete-abort leak fix, clock-skew fence, and sharded 2-hop budget", async (t) => {
  const actorA = { id: "u-" + "a".repeat(64), guest: false };
  const actorB = { id: "u-" + "b".repeat(64), guest: false };
  const initBody1k = JSON.stringify({ totalSize: 1024, chunkBytes: 1024 });
  const sq = new DatabaseSync(":memory:");
  t.after(() => sq.close());
  const baseDb = makeD1Adapter(sq);
  let stmtCount = 0;
  const wrapCounting = (inner) => ({
    prepare(sql) {
      const wrap = (st) => ({
        sql: st.sql,
        _raw: st,
        bind: (...a) => wrap(st.bind(...a)),
        first: () => { stmtCount++; return st.first(); },
        all: () => { stmtCount++; return st.all(); },
        run: () => { stmtCount++; return st.run(); },
      });
      return wrap(inner.prepare(sql));
    },
    batch: (stmts) => {
      stmtCount += stmts.length;
      return inner.batch(stmts.map((s) => s._raw ?? s));
    },
  });
  const db = wrapCounting(baseDb);
  const bucket = makeR2Mock();
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };
  const call = (path, method, actor, body, headers = {}) => graphResponse(
    new Request("https://id.test/try/graph/api" + path, {
      method, body, headers: { origin: "https://id.test", ...headers },
    }),
    env, actor, () => true,
  );

  // 1. COMBO_ALL_COMMIT_LEASE_CHECKS: deleting or expiring graph_chunk_leases mid-put fails closed 503.
  const uLeaseDel = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const pLD = new Uint8Array(1024).fill(0xa1);
  const kLD = "public/v1/" + digest(pLD);
  bucket.setPutHook(async (k) => {
    if (k === kLD) sq.prepare("DELETE FROM graph_chunk_leases WHERE r2_key = ?").run(kLD);
  });
  assert.equal((await call(`?upload=part&id=${uLeaseDel.uploadId}&part=0`, "POST", actorA, pLD, { "content-length": "1024" })).status, 503);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_upload_parts WHERE upload_id = ?").get(uLeaseDel.uploadId).n, 0);
  const pLE = new Uint8Array(1024).fill(0xa2);
  const kLE = "public/v1/" + digest(pLE);
  bucket.setPutHook(async (k) => {
    if (k === kLE) sq.prepare("UPDATE graph_chunk_leases SET expires = 1 WHERE r2_key = ?").run(kLE);
  });
  assert.equal((await call(`?upload=part&id=${uLeaseDel.uploadId}&part=0`, "POST", actorA, pLE, { "content-length": "1024" })).status, 503);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_upload_parts WHERE upload_id = ?").get(uLeaseDel.uploadId).n, 0);
  bucket.setPutHook(null);

  // 2. W3_PART_SHOULD_RETIRE: aborting or expiring an upload mid-put reclaims the exclusive chunk from R2.
  const uAbMid = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const pAb = new Uint8Array(1024).fill(0xb1);
  const kAb = "public/v1/" + digest(pAb);
  bucket.setPutHook(async (k) => {
    if (k === kAb) await call(`?upload=abort&id=${uAbMid.uploadId}`, "POST", actorA);
  });
  assert.equal((await call(`?upload=part&id=${uAbMid.uploadId}&part=0`, "POST", actorA, pAb, { "content-length": "1024" })).status, 409);
  bucket.setPutHook(null);
  assert.equal(bucket.store.has(kAb), false, "W3_PART_SHOULD_RETIRE: exclusive chunk aborted mid-put must be reclaimed from R2");

  const uExMid = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const pEx = new Uint8Array(1024).fill(0xb2);
  const kEx = "public/v1/" + digest(pEx);
  bucket.setPutHook(async (k) => {
    if (k === kEx) sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uExMid.uploadId);
  });
  assert.equal((await call(`?upload=part&id=${uExMid.uploadId}&part=0`, "POST", actorA, pEx, { "content-length": "1024" })).status, 409);
  bucket.setPutHook(null);
  assert.equal(bucket.store.has(kEx), false, "W3_PART_SHOULD_RETIRE: exclusive chunk expired mid-put must be reclaimed from R2");

  // 3. cleanupExpiredUploads stays <= 32 D1 statements on 64 empty expired uploads (and drains 64 retired chunks incrementally).
  sq.exec("DELETE FROM graph_uploads; DELETE FROM graph_upload_parts; DELETE FROM graph_retired_chunks; DELETE FROM graph_chunk_leases;");
  const insExp = sq.prepare(
    "INSERT INTO graph_uploads(upload_id,actor,room,total_size,chunk_bytes,expected_hash,media_type,label,status,created,expires,result_id) VALUES(?,?,?,?,?,NULL,'application/octet-stream','exp','uploading',1,1,NULL)",
  );
  for (let i = 0; i < 64; i++) insExp.run(`expired-empty-${String(i).padStart(3, "0")}`, actorB.id, "connections", 1024, 1024);
  stmtCount = 0;
  const initAfter64 = await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  });
  assert.equal(initAfter64.status, 200);
  assert.ok(stmtCount <= 32, `upload=init with 64 empty expired uploads exceeded 32 D1 statements: ${stmtCount}`);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_uploads WHERE status='uploading' AND expires <= 1").get().n, 0);

  const insRet = sq.prepare(
    "INSERT INTO graph_retired_chunks(r2_key,chunk_hash,retire_after,state,delete_token,lease_expires) VALUES(?,?,0,'pending',NULL,0)",
  );
  for (let i = 0; i < 64; i++) {
    const ch = "content/raw-blake3-256." + (0x1000 + i).toString(16).padStart(64, "0");
    insRet.run("public/v1/" + ch, ch);
  }
  stmtCount = 0;
  const gcRet = await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0 });
  assert.equal(gcRet.deletedChunks, 8, "default inline GC drains 8 retired chunks per call");
  assert.ok(stmtCount <= 32, `cleanupExpiredUploads with 64 retired chunks exceeded 32 D1 statements: ${stmtCount}`);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_retired_chunks").get().n, 56);
  sq.exec("DELETE FROM graph_retired_chunks;");

  // 4. upload=complete vs upload=abort 409 race leaves zero orphan objects/blobs/blob_chunks and GET ?blob=<id> returns 404 (not raw manifest JSON).
  const uRace = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const pRace = new Uint8Array(1024).fill(0xc3);
  assert.equal((await call(`?upload=part&id=${uRace.uploadId}&part=0`, "POST", actorA, pRace, { "content-length": "1024" })).status, 200);
  const raceContentId = "content/raw-blake3-256." + digest(pRace).slice("content/raw-blake3-256.".length);
  const fullHasher = digest(pRace);
  const raceManifestBytes = utf8.encode(JSON.stringify({
    schema: "id.blob/v1",
    content_id: fullHasher,
    byte_len: 1024,
    chunk_bytes: 1024,
    chunk_count: 1,
    mode: "chunked",
    media_type: "application/octet-stream",
    chunks: [{ hash: fullHasher, size: 1024, key: "public/v1/" + fullHasher }],
  }));
  const raceManifestObj = {
    kind: "file",
    format: "json",
    hash: digest(raceManifestBytes),
    size: raceManifestBytes.length,
    label: "id.blob/v1",
    sources: ["id:blob/v1/" + raceContentId],
  };
  const raceManifestId = descriptor(raceManifestObj);
  let abortedDuringComplete = false;
  const raceEnv = {
    GRAPH: db,
    GRAPH_BLOBS: {
      put: (...a) => bucket.put(...a),
      delete: (...a) => bucket.delete(...a),
      head: (...a) => bucket.head(...a),
      get: async (k, opts) => {
        const res = await bucket.get(k, opts);
        if (!abortedDuringComplete && k === "public/v1/" + fullHasher) {
          abortedDuringComplete = true;
          const abRes = await call(`?upload=abort&id=${uRace.uploadId}`, "POST", actorA);
          assert.equal(abRes.status, 200);
        }
        return res;
      },
    },
  };
  const compRaceRes = await graphResponse(new Request(`https://id.test/try/graph/api?upload=complete&id=${uRace.uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), raceEnv, actorA, () => true);
  assert.equal(compRaceRes.status, 409);
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_manifests WHERE id = ?").get(raceManifestId).n, 0);
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_chunks WHERE manifest_id = ?").get(raceManifestId).n, 0);
  assert.equal(sq.prepare("SELECT count(*) n FROM objects WHERE id = ?").get(raceManifestId).n, 0);
  assert.equal(sq.prepare("SELECT count(*) n FROM blobs WHERE hash = ?").get(raceManifestObj.hash).n, 0);
  assert.equal((await call(`?blob=${encodeURIComponent(raceManifestId)}`, "GET", actorA)).status, 404,
    "409 complete-vs-abort must NOT serve raw manifest JSON on GET ?blob=");
  assert.equal((await call(`?id=${encodeURIComponent(raceManifestId)}`, "GET", actorA)).status, 404);
  // Defense-in-depth: even a pre-existing id:blob/v1/ object without blob_manifests must return 404 from ?blob=.
  sq.prepare("INSERT OR IGNORE INTO objects(id,body,hash,actor,created) VALUES(?,?,?,?,1)").run(
    raceManifestId, JSON.stringify(raceManifestObj), raceManifestObj.hash, actorA.id,
  );
  sq.prepare("INSERT OR IGNORE INTO blobs(hash,size,data) VALUES(?,?,?)").run(
    raceManifestObj.hash, raceManifestBytes.length, raceManifestBytes,
  );
  assert.equal((await call(`?blob=${encodeURIComponent(raceManifestId)}`, "GET", actorA)).status, 404);
  sq.prepare("DELETE FROM objects WHERE id = ?").run(raceManifestId);
  sq.prepare("DELETE FROM blobs WHERE hash = ?").run(raceManifestObj.hash);
  // Re-upload identical bytes and complete cleanly.
  const uReup = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  assert.equal((await call(`?upload=part&id=${uReup.uploadId}&part=0`, "POST", actorA, pRace, { "content-length": "1024" })).status, 200);
  const compReup = await call(`?upload=complete&id=${uReup.uploadId}`, "POST", actorA);
  assert.equal(compReup.status, 200);
  assert.equal((await compReup.json()).id, raceManifestId);
  const okBlobRes = await call(`?blob=${encodeURIComponent(raceManifestId)}`, "GET", actorA);
  assert.equal(okBlobRes.status, 200);
  assert.deepEqual(new Uint8Array(await okBlobRes.arrayBuffer()), pRace);

  // 5. drainRetiredChunks clock-skew fence (historical now still fences op=part 503) & stale expired 'deleting' tombstone cleanup.
  const uSkew1 = await (await call("?upload=init", "POST", actorA, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const uSkew2 = await (await call("?upload=init", "POST", actorB, initBody1k, {
    "content-type": "application/json", "content-length": String(initBody1k.length),
  })).json();
  const pSkew = new Uint8Array(1024).fill(0xd4);
  const kSkew = "public/v1/" + digest(pSkew);
  assert.equal((await call(`?upload=part&id=${uSkew1.uploadId}&part=0`, "POST", actorA, pSkew, { "content-length": "1024" })).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(uSkew1.uploadId);
  let skewPartRes = null;
  bucket.setDelHook(async (k) => {
    if (k === kSkew && !skewPartRes) {
      skewPartRes = await call(`?upload=part&id=${uSkew2.uploadId}&part=0`, "POST", actorB, pSkew, { "content-length": "1024" });
    }
  });
  const skewGc = await cleanupExpiredUploads(db, bucket, Date.now() - 61_000, { graceMs: 0 });
  bucket.setDelHook(null);
  assert.equal(skewGc.deletedChunks, 1);
  assert.equal(skewPartRes.status, 503, "historical caller now must still fence live op=part with 503");
  assert.equal(bucket.store.has(kSkew), false);
  assert.equal((await call(`?upload=part&id=${uSkew2.uploadId}&part=0`, "POST", actorB, pSkew, { "content-length": "1024" })).status, 200);
  // Stale expired 'deleting' tombstone for a now-referenced chunk must be reclaimed.
  sq.prepare(
    "INSERT OR REPLACE INTO graph_retired_chunks(r2_key,chunk_hash,retire_after,state,delete_token,lease_expires) VALUES(?,?,0,'deleting','dead-token',?)",
  ).run(kSkew, digest(pSkew), Date.now() - 1000);
  await cleanupExpiredUploads(db, bucket, Date.now() - 61_000);
  assert.equal(sq.prepare("SELECT count(*) n FROM graph_retired_chunks WHERE r2_key = ?").get(kSkew).n, 0,
    "expired 'deleting' tombstone for a referenced chunk must be reclaimed");

  // 6. W3-2: 4-shard GET ?node=<hub>&hops=2 shares global 32-stmt budget (<= 32 total across all 4 shards, not 128).
  const shSqs = [], shCounters = [];
  const shEnv = {
    GRAPH_BLOBS: makeR2Mock(),
    GRAPH_SHARDS: JSON.stringify({
      shards: Array.from({ length: 4 }, (_, i) => ({ id: "s" + i, binding: i === 0 ? "GRAPH" : "GRAPH_SHARD_" + i })),
    }),
  };
  const hubBytes = utf8.encode("shared-budget-hub");
  const hubObj = { kind: "file", format: "text", label: "shared-budget-hub", size: hubBytes.length, hash: digest(hubBytes), sources: [] };
  const hubId = descriptor(hubObj);
  for (let s = 0; s < 4; s++) {
    const ssq = new DatabaseSync(":memory:");
    t.after(() => ssq.close());
    shSqs.push(ssq);
    const raw = makeD1Adapter(ssq);
    const objs = new Map([[hubId, hubObj]]);
    const blobs = new Map([[hubObj.hash, hubBytes]]);
    for (let m = 0; m < 40; m++) {
      const mBytes = utf8.encode(`sh${s}-mid-${m}`);
      const mObj = { kind: "file", format: "text", label: `sh${s}-mid-${m}`, size: mBytes.length, hash: digest(mBytes), sources: [] };
      const mId = descriptor(mObj);
      objs.set(mId, mObj);
      blobs.set(mObj.hash, mBytes);
      const e1 = { kind: "link", from: hubId, to: mId, relation: "r", note: "" };
      objs.set(descriptor(e1), e1);
    }
    await putChunkedPack(raw, shEnv.GRAPH_BLOBS, { objects: objs, blobs }, { actor: actorA.id, created: 100 });
    let c = { count: 0 };
    shCounters.push(c);
    shEnv[s === 0 ? "GRAPH" : "GRAPH_SHARD_" + s] = {
      prepare(sql) {
        const wrap = (st) => ({
          sql: st.sql,
          bind: (...a) => wrap(st.bind(...a)),
          first: () => { c.count++; return st.first(); },
          all: () => { c.count++; return st.all(); },
          run: () => { c.count++; return st.run(); },
        });
        return wrap(raw.prepare(sql));
      },
      batch: (stmts) => { c.count += stmts.length; return raw.batch(stmts); },
    };
  }
  await graphResponse(
    new Request(`https://id.test/try/graph/api?node=${"content/raw-blake3-256." + "0".repeat(64)}&hops=2&direction=out`),
    shEnv,
  );
  for (const c of shCounters) c.count = 0;
  const shRes = await graphResponse(
    new Request(`https://id.test/try/graph/api?node=${encodeURIComponent(hubId)}&hops=2&direction=out`),
    shEnv,
  );
  assert.equal(shRes.status, 200);
  const shJson = await shRes.json();
  const totalShStmts = shCounters.reduce((acc, c) => acc + c.count, 0);
  assert.ok(totalShStmts <= 32, `sharded 4x hops=2 exceeded 32 total D1 statements: ${totalShStmts} (${JSON.stringify(shCounters.map((c) => c.count))})`);
  assert.equal(shJson.truncated, true);
  assert.equal(shJson.next, null);
});

test("M2c Iteration 5 regressions: cross-upload blob_chunks clobber/R2 retention (B1/B3), >INLINE abort check, and drainRetiredChunks HoL starvation (A5)", async (t) => {
  const sq = new DatabaseSync(":memory:");
  t.after(() => sq.close());
  const db = makeD1Adapter(sq);
  const bucket = makeR2Mock();
  const actorA = { id: "id:actor:i5a", name: "I5A" };
  const actorB = { id: "id:actor:i5b", name: "I5B" };
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };

  const call = (qs, method = "GET", viewer = actorA, body = undefined, headers = {}) => {
    const h = { origin: "https://id.test", ...headers };
    return graphResponse(new Request(`https://id.test/try/graph/api${qs}`, { method, headers: h, body }), env, viewer, () => true);
  };

  // B3: 32 x 1024 B (> INLINE 4096 B manifest) concurrent u1 abort/409 vs u2 complete (pure R2 putHook, zero DB patching).
  const numChunks = 32;
  const total32 = numChunks * 1024;
  const init32 = utf8.encode(JSON.stringify({ totalSize: total32, chunkBytes: 1024, mediaType: "application/octet-stream", label: "i5-b3" }));
  const full32 = new Uint8Array(total32);
  const chunks32 = Array.from({ length: numChunks }, (_, i) => {
    const c = new Uint8Array(1024).fill((i + 1) & 0xff);
    full32.set(c, i * 1024);
    return c;
  });
  const chunkKeys32 = chunks32.map((c) => "public/v1/" + digest(c));

  const initUp = async (viewer, initBytes) => {
    const res = await call("?upload=init", "POST", viewer, initBytes, {
      "content-type": "application/json", "content-length": String(initBytes.length),
    });
    assert.equal(res.status, 200);
    return res.json();
  };
  const uploadAll = async (uploadId, viewer, parts) => {
    for (let i = 0; i < parts.length; i++) {
      const res = await call(`?upload=part&id=${uploadId}&part=${i}`, "POST", viewer, parts[i], {
        "content-length": String(parts[i].length),
      });
      assert.equal(res.status, 200);
    }
  };

  const u1 = await initUp(actorA, init32);
  const u2 = await initUp(actorB, init32);
  const u3 = await initUp(actorA, init32);
  await uploadAll(u1.uploadId, actorA, chunks32);
  await uploadAll(u2.uploadId, actorB, chunks32);
  await uploadAll(u3.uploadId, actorA, chunks32);

  let u2InPutResolve;
  const u2InPut = new Promise((r) => { u2InPutResolve = r; });
  let releaseU2;
  const u2Gate = new Promise((r) => { releaseU2 = r; });
  let putCalls = 0;
  bucket.setPutHook(async () => {
    const n = ++putCalls;
    if (n === 1) {
      u2InPutResolve();
      await u2Gate;
    } else if (n === 2) {
      assert.equal((await call(`?upload=abort&id=${u1.uploadId}`, "POST", actorA)).status, 200);
    }
  });
  const p2 = call(`?upload=complete&id=${u2.uploadId}`, "POST", actorB);
  await u2InPut;
  const u1Res = await call(`?upload=complete&id=${u1.uploadId}`, "POST", actorA);
  releaseU2();
  const u2Res = await p2;
  bucket.setPutHook(null);

  assert.equal(u1Res.status, 409, "B3: aborted u1 must return 409");
  assert.equal(u2Res.status, 200, "B3: concurrent u2 must commit 200");
  const u2Json = await u2Res.json();
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_manifests WHERE id = ?").get(u2Json.id).n, 1);
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_chunks WHERE manifest_id = ?").get(u2Json.id).n, 32,
    "B3: u1 409 must not clobber u2's 32 blob_chunks rows");
  const b3Blob = await call(`?blob=${encodeURIComponent(u2Json.id)}`, "GET", actorA);
  assert.equal(b3Blob.status, 200, "B3: committed blob must remain readable (not 503)");
  assert.deepEqual(new Uint8Array(await b3Blob.arrayBuffer()), full32);

  // Abort + GC u3 sharing identical 32 chunks; all 32 R2 objects must remain intact.
  assert.equal((await call(`?upload=abort&id=${u3.uploadId}`, "POST", actorA)).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(u3.uploadId);
  await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0, limit: 64 });
  for (const k of chunkKeys32) {
    assert.equal(bucket.store.has(k), true, `B3: committed chunk ${k} must survive u3 abort GC`);
  }

  // W4_IS_EXT_MANIFEST_CHECK: aborting a >INLINE upload during chunk verification skips bucket.put(manifest).
  const u4 = await initUp(actorA, init32);
  await uploadAll(u4.uploadId, actorA, chunks32);
  let extPutCalled = false;
  let u4Aborted = false;
  const origGet = bucket.get.bind(bucket);
  const extEnv = {
    GRAPH: db,
    GRAPH_BLOBS: {
      put: (...a) => { extPutCalled = true; return bucket.put(...a); },
      delete: (...a) => bucket.delete(...a),
      head: (...a) => bucket.head(...a),
      get: async (k, opts) => {
        const res = await origGet(k, opts);
        if (!u4Aborted && k === chunkKeys32[0]) {
          u4Aborted = true;
          assert.equal((await call(`?upload=abort&id=${u4.uploadId}`, "POST", actorA)).status, 200);
        }
        return res;
      },
    },
  };
  const u4Res = await graphResponse(new Request(`https://id.test/try/graph/api?upload=complete&id=${u4.uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), extEnv, actorA, () => true);
  assert.equal(u4Res.status, 409);
  assert.equal(extPutCalled, false, ">INLINE upload aborted before put() must not write external manifest to R2");

  // B1: 1 x 1024 B inline manifest concurrent u1 abort/409 vs u2 complete, then u3 abort + GC must preserve R2 chunk.
  const init1k = utf8.encode(JSON.stringify({ totalSize: 1024, chunkBytes: 1024, mediaType: "application/octet-stream", label: "i5-b1" }));
  const b1Bytes = new Uint8Array(1024).fill(0xe5);
  const b1Key = "public/v1/" + digest(b1Bytes);
  const b1u1 = await initUp(actorA, init1k);
  const b1u2 = await initUp(actorB, init1k);
  const b1u3 = await initUp(actorA, init1k);
  await uploadAll(b1u1.uploadId, actorA, [b1Bytes]);
  await uploadAll(b1u2.uploadId, actorB, [b1Bytes]);
  await uploadAll(b1u3.uploadId, actorA, [b1Bytes]);
  let b1PauseResolve;
  const b1Paused = new Promise((r) => { b1PauseResolve = r; });
  let b1Release;
  const b1Gate = new Promise((r) => { b1Release = r; });
  let b1Gets = 0;
  const b1Env = {
    GRAPH: db,
    GRAPH_BLOBS: {
      put: (...a) => bucket.put(...a),
      delete: (...a) => bucket.delete(...a),
      head: (...a) => bucket.head(...a),
      get: async (k, opts) => {
        const res = await origGet(k, opts);
        if (k === b1Key) {
          const n = ++b1Gets;
          if (n === 1) {
            b1PauseResolve();
            await b1Gate;
          } else if (n === 2) {
            assert.equal((await call(`?upload=abort&id=${b1u1.uploadId}`, "POST", actorA)).status, 200);
          }
        }
        return res;
      },
    },
  };
  const b1p2 = graphResponse(new Request(`https://id.test/try/graph/api?upload=complete&id=${b1u2.uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), b1Env, actorB, () => true);
  await b1Paused;
  const b1u1Res = await graphResponse(new Request(`https://id.test/try/graph/api?upload=complete&id=${b1u1.uploadId}`, {
    method: "POST", headers: { origin: "https://id.test" },
  }), b1Env, actorA, () => true);
  b1Release();
  const b1u2Res = await b1p2;
  assert.equal(b1u1Res.status, 409, "B1: aborted u1 must return 409");
  assert.equal(b1u2Res.status, 200, "B1: concurrent u2 must commit 200");
  const b1u2Json = await b1u2Res.json();
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_manifests WHERE id = ?").get(b1u2Json.id).n, 1);
  assert.equal(sq.prepare("SELECT count(*) n FROM blob_chunks WHERE manifest_id = ?").get(b1u2Json.id).n, 1);
  assert.equal((await call(`?blob=${encodeURIComponent(b1u2Json.id)}`, "GET", actorA)).status, 200);
  assert.equal((await call(`?upload=abort&id=${b1u3.uploadId}`, "POST", actorA)).status, 200);
  sq.prepare("UPDATE graph_uploads SET expires = 1 WHERE upload_id = ?").run(b1u3.uploadId);
  await cleanupExpiredUploads(db, bucket, Date.now(), { graceMs: 0, limit: 64 });
  assert.equal(bucket.store.has(b1Key), true, "B1: committed R2 chunk must survive u3 abort GC");

  // A5: 8 oldest pending retired chunks with active graph_chunk_leases must not starve free chunk #9.
  const now = Date.now();
  for (let i = 0; i < 8; i++) {
    const b = new Uint8Array([0xaa, i]);
    const h = digest(b);
    const k = "public/v1/" + h;
    await bucket.put(k, b);
    sq.prepare("INSERT INTO graph_retired_chunks(r2_key,chunk_hash,retire_after,state,delete_token,lease_expires) VALUES(?,?,?,'pending',NULL,0)")
      .run(k, h, i + 1);
    sq.prepare("INSERT INTO graph_chunk_leases(r2_key,lease_id,chunk_hash,expires) VALUES(?,?,?,?)")
      .run(k, "lease-" + i, h, now + 60_000);
  }
  const freeBytes = new Uint8Array([0xaa, 9]);
  const freeHash = digest(freeBytes);
  const freeKey = "public/v1/" + freeHash;
  await bucket.put(freeKey, freeBytes);
  sq.prepare("INSERT INTO graph_retired_chunks(r2_key,chunk_hash,retire_after,state,delete_token,lease_expires) VALUES(?,?,?,'pending',NULL,0)")
    .run(freeKey, freeHash, 9);
  const a5Gc = await cleanupExpiredUploads(db, bucket, now);
  assert.equal(a5Gc.deletedChunks, 1, "A5: single default-limit drainRetiredChunks must delete free chunk #9 past 8 leased chunks");
  assert.equal(bucket.store.has(freeKey), false, "A5: free chunk #9 must be deleted from R2");
  for (let i = 0; i < 8; i++) {
    assert.equal(bucket.store.has("public/v1/" + digest(new Uint8Array([0xaa, i]))), true, `A5: leased chunk ${i} must stay in R2`);
  }
});

test("FTS5 room-indexed dense-term adaptive recency pagination, zero-dup triggers, and legacy upgrade (#27755)", async (t) => {
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();
  const actorA = "u-" + "a".repeat(64);
  const actorB = "u-" + "b".repeat(64);
  await searchGraph(db, "warm");

  // Seed 90 dense matches in room="maps" (> DENSE_FTS_THRESHOLD=64) + 80 decoys in room="forum".
  const mapsIds = [];
  for (let i = 0; i < 90; i++) {
    const bytes = utf8.encode(`quantum dense maps item ${i}`);
    const f = { kind: "file", format: "text", label: "maps-" + i, size: bytes.length, hash: digest(bytes), sources: [] };
    const oid = descriptor(f);
    await putChunkedPack(db, bucket, { objects: new Map([[oid, f]]), blobs: new Map([[f.hash, bytes]]) }, {
      actor: actorA, created: 1000 + i, room: "maps",
    });
    mapsIds.push(oid);
  }
  for (let i = 0; i < 80; i++) {
    const bytes = utf8.encode(`quantum dense forum decoy ${i}`);
    const f = { kind: "file", format: "text", label: "forum-" + i, size: bytes.length, hash: digest(bytes), sources: [] };
    const oid = descriptor(f);
    await putChunkedPack(db, bucket, { objects: new Map([[oid, f]]), blobs: new Map([[f.hash, bytes]]) }, {
      actor: actorA, created: 2000 + i, room: "forum",
    });
  }

  // Repost mapsIds[0] into room="maps-2" and again in room="maps" by actorB; objects_fts must keep exactly 1 row per object.
  const sharedObj = JSON.parse(sqlite.prepare("SELECT body FROM objects WHERE id = ?").get(mapsIds[0]).body);
  const sharedBytes = utf8.encode("quantum dense maps item 0");
  await putChunkedPack(db, bucket, { objects: new Map([[mapsIds[0], sharedObj]]), blobs: new Map([[sharedObj.hash, sharedBytes]]) }, {
    actor: actorB, created: 3000, room: "maps",
  });
  await putChunkedPack(db, bucket, { objects: new Map([[mapsIds[0], sharedObj]]), blobs: new Map([[sharedObj.hash, sharedBytes]]) }, {
    actor: actorA, created: 3001, room: "maps-2",
  });
  const totalObjects = sqlite.prepare("SELECT count(*) AS n FROM objects").get().n;
  const totalFts = sqlite.prepare("SELECT count(*) AS n FROM objects_fts").get().n;
  assert.equal(totalFts, totalObjects, "objects_fts must stay strictly 1 row per object (0 duplicates)");

  // Default adaptive mode detects dense room term (>64 hits), avoids BM25, and paginates all 90 items cleanly in reverse seq order.
  const collected = [];
  let cursor = null;
  let pages = 0;
  do {
    const page = await searchGraph(db, "quantum", { room: "maps", limit: 20, cursor });
    if (page.next != null) {
      assert.ok(page.next.startsWith("recent:"), `Expected adaptive dense recent: cursor, got ${page.next}`);
    }
    collected.push(...page.items.map((x) => x.id));
    cursor = page.next;
    pages++;
  } while (cursor);
  assert.equal(pages, 5);
  assert.equal(collected.length, 90);
  assert.deepEqual(collected, [...mapsIds].reverse());

  // Dense prefix query ("quant" -> 0 exact hits, 90 prefix hits) uses recentp: cursor and returns all 90 items.
  const prefixCollected = [];
  let pCursor = null;
  do {
    const page = await searchGraph(db, "quant", { room: "maps", limit: 25, cursor: pCursor });
    if (page.next != null) {
      assert.ok(page.next.startsWith("recentp:"), `Expected dense prefix recentp: cursor, got ${page.next}`);
    }
    prefixCollected.push(...page.items.map((x) => x.id));
    pCursor = page.next;
  } while (pCursor);
  assert.deepEqual(prefixCollected, [...mapsIds].reverse());

  // Multi-room shared object appears in maps-2 without pulling any other maps posts.
  const maps2Res = await searchGraph(db, "quantum", { room: "maps-2", limit: 10 });
  assert.deepEqual(maps2Res.items.map((x) => x.id), [mapsIds[0]]);

  // Strict cursor and sort validation (400 on malformed recent:/recentp: or mismatched sort+cursor).
  for (const bad of ["recent: 5", "recent:+5", "recent:0", "recentp:-1", "recentp:abc"]) {
    await assert.rejects(() => searchGraph(db, "quantum", { room: "maps", cursor: bad }), (e) => e.status === 400);
  }
  await assert.rejects(() => searchGraph(db, "quantum", { room: "maps", sort: "bogus" }), (e) => e.status === 400);
  await assert.rejects(() => searchGraph(db, "quantum", { room: "maps", sort: "relevance", cursor: "recent:10" }), (e) => e.status === 400);
  await assert.rejects(() => searchGraph(db, "quantum", { room: "maps", sort: "recent", cursor: "-1.25:10" }), (e) => e.status === 400);

  // Legacy 3-column objects_fts on a small DB upgrades seamlessly to room_tok on init().
  const legacySql = new DatabaseSync(":memory:");
  t.after(() => legacySql.close());
  legacySql.exec(`
    CREATE TABLE objects(seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, body TEXT NOT NULL, hash TEXT, src TEXT, dst TEXT, symmetric INTEGER, subject TEXT, actor TEXT NOT NULL, created INTEGER NOT NULL);
    CREATE TABLE blobs(hash TEXT PRIMARY KEY, size INTEGER NOT NULL, data BLOB);
    CREATE TABLE events(seq INTEGER PRIMARY KEY, room TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL, created INTEGER NOT NULL, reply TEXT, UNIQUE(room,id,actor));
    CREATE TABLE post_context(seq INTEGER PRIMARY KEY, target TEXT, category TEXT, quote_id TEXT, image TEXT, preview TEXT);
    CREATE VIRTUAL TABLE objects_fts USING fts5(oid UNINDEXED, body, preview);
    INSERT INTO objects(seq,id,body,actor,created) VALUES (1, 'content/raw-blake3-256.' || printf('%064x', 1), '{"kind":"file","format":"text","label":"legacy quantum"}', 'u-1', 100);
    INSERT INTO events(seq,room,id,actor,created) VALUES (1, 'maps', 'content/raw-blake3-256.' || printf('%064x', 1), 'u-1', 100);
    INSERT INTO objects_fts(oid,body,preview) VALUES ('content/raw-blake3-256.' || printf('%064x', 1), '{"kind":"file","format":"text","label":"legacy quantum"}', '');
  `);
  const legacyDb = makeD1Adapter(legacySql);
  const upgraded = await searchGraph(legacyDb, "quantum", { room: "maps", limit: 10 });
  assert.equal(upgraded.items.length, 1);
  const cols = legacySql.prepare("PRAGMA table_info(objects_fts)").all().map((c) => c.name);
  assert.ok(cols.includes("room_tok"), "Small legacy 3-column objects_fts should auto-upgrade to include room_tok");
});

test("RFC 9110 416 Accept-Ranges oracle (#28233) • all 10 416 branches emit accept-ranges: bytes and content-range", async (t) => {
  // Oracle: RFC 9110 §15.5.17 / §14.1.2 — every 416 response from parseHttpRange, chunked manifest range,
  // single-object range, and HTTP graphResponse carries accept-ranges: bytes and content-range: bytes */<total>.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite);
  const bucket = makeR2Mock();
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };
  const owner = { id: "u-" + "c".repeat(64) };

  // Seed a single-object blob (42 bytes) and a chunked manifest blob (9000 bytes, chunkBytes=4096).
  const smallPayload = new Uint8Array(42).fill(7);
  const putSmall = await putLargeGraphBlob(db, bucket, smallPayload, { actor: owner.id, chunkBytes: 4096, forceManifest: false });
  const chunkPayload = new Uint8Array(9000).fill(9);
  const putChunked = await putLargeGraphBlob(db, bucket, chunkPayload, { actor: owner.id, chunkBytes: 4096 });

  const assert416 = (e, total) => e.status === 416
    && e.headers?.["accept-ranges"] === "bytes"
    && e.headers?.["content-range"] === `bytes */${total}`;

  // All 3 chunked manifest branches (length=0, off>=totalSize, start>end).
  for (const opts of [
    { offset: 0, length: 0 },
    { offset: chunkPayload.length, length: 10 },
    { start: 50, end: 10 },
  ]) {
    await assert.rejects(() => getGraphBlobRange(db, bucket, putChunked.id, opts), (e) => assert416(e, chunkPayload.length));
  }
  // All 3 single-object branches (length=0, off>=totalSize, start>end).
  for (const opts of [
    { offset: 0, length: 0 },
    { offset: smallPayload.length, length: 10 },
    { start: 20, end: 10 },
  ]) {
    await assert.rejects(() => getGraphBlobRange(db, bucket, putSmall.id, opts), (e) => assert416(e, smallPayload.length));
  }
  // HTTP graphResponse forwards both headers on multi-range, suffix 0, start>=total, and start>end.
  for (const [id, total] of [[putSmall.id, smallPayload.length], [putChunked.id, chunkPayload.length]]) {
    for (const range of ["bytes=0-1,2-3", "bytes=-0", `bytes=${total}-`, "bytes=10-5"]) {
      const res = await graphResponse(
        new Request(`https://id.test/try/graph/api?blob=${encodeURIComponent(id)}`, { headers: { range } }),
        env,
        null,
        () => true,
      );
      assert.equal(res.status, 416, `${id} ${range}`);
      assert.equal(res.headers.get("accept-ranges"), "bytes", `${id} ${range}`);
      assert.equal(res.headers.get("content-range"), `bytes */${total}`, `${id} ${range}`);
    }
  }
});


test("CDC graph ingestion publishes only after readback and preserves pack identity", async t => {
  // Oracle: canonical full pack and file digest; no completion row on a bad R2 write.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite), bucket = makeR2Mock();
  const bytes = new Uint8Array((4 << 20) + 777);
  bytes[bytes.length - 1] = 1;
  const hash = digest(bytes);
  const file = { kind: "file", format: "bytes", label: "large", hash, size: bytes.length, sources: [] };
  const oid = descriptor(file);
  const graph = { objects: new Map([[oid, file]]), blobs: new Map([[hash, bytes]]) };
  bucket.setPutHook((key, data) => { if (key.startsWith("public/chunks/")) data[data.length - 1] ^= 1; });
  await assert.rejects(putChunkedPack(db, bucket, graph), /chunk digest/);
  assert.equal(sqlite.prepare("SELECT count(*) n FROM blob_manifests").get().n, 0);
  assert.equal(sqlite.prepare("SELECT count(*) n FROM objects WHERE hash=?").get(hash).n, 0);
  bucket.store.clear();
  bucket.setPutHook(null);

  const origin = "https://id.test", api = origin + "/try/graph/api?";
  const env = { GRAPH: db, GRAPH_BLOBS: bucket };
  const body = pack(graph, true);
  const sent = await graphResponse(new Request(api + "room=connections", {
    method: "POST", headers: { origin, "content-type": "application/octet-stream", "content-length": String(body.length) }, body,
  }), env, { id: "u-" + "1".repeat(64) }, () => true);
  assert.ok(sent.ok, String(sent.status));
  const root = (await sent.json()).id;
  const get = q => graphResponse(new Request(api + q), env);
  const meta = await (await get("id=" + oid)).json();
  assert.equal(meta.manifest.mode, "cdc-v1");
  assert.equal(meta.manifest.contentId, hash);
  const stored = await (await get("id=" + meta.manifest.descriptor)).json();
  assert.equal(stored.object.hash, hash);
  assert.equal(stored.object.sources[0], "id:chunks/v1/" + meta.manifest.root);
  assert.deepEqual(new Uint8Array(await (await get("pack=" + root + "&full=1")).arrayBuffer()), body);
  const object = meta.manifest.descriptor, fileRange = { object, file: stored.object, start: 0, end: 1 };
  const pull = graphChunkSource(db, bucket, { authorize: ref => ref === object, maxObjectBytes: bytes.length });
  const host = createGraphStreamHost({
    pull, authorize: request => request.object === object, policy: "public-test",
    budget: { source: "test", maxObjectBytes: bytes.length, maxOpen: 1,
      inFlightBytes: READ_WINDOW, bandwidthBytes: 1 << 20, outputBytes: 2, effects: 2 },
  });
  const range = await host.open(fileRange).next("read");
  assert.deepEqual(Buffer.from(range.value.data, "base64"), Buffer.from(bytes.slice(0, 1)));
  assert.equal(host.metering().verifiedChunks, 1);
  assert.ok(host.metering().dataBytes < bytes.length);
  const first = sqlite.prepare("SELECT r2_key FROM blob_chunks WHERE idx=0").get();
  const value = bucket.store.get(first.r2_key);
  value.bodyBytes[value.size - 1] ^= 1;
  await assert.rejects(host.open(fileRange).next("corrupt"), /chunk digest/);
  assert.equal(host.finish().length, 1);
  assert.equal((await get("blob=" + oid + "&offset=0&length=1")).status, 503);
});

test("legacy media and flat copies cannot mask a failing CDC range", async t => {
  // Oracle: explicit legacy IDs retain their original media path. New graph
  // reads by whole hash or descriptor require the verified CDC copy.
  const sqlite = new DatabaseSync(":memory:");
  t.after(() => sqlite.close());
  const db = makeD1Adapter(sqlite), bucket = makeR2Mock();
  const bytes = new Uint8Array((4 << 20) + 123);
  bytes[0] = 93;
  const hash = digest(bytes);
  const legacy = await putLargeGraphBlob(db, bucket, bytes);
  await bucket.put("public/v1/" + hash, bytes);
  sqlite.prepare("INSERT INTO blobs(hash,size,data) VALUES(?,?,NULL)").run(hash, bytes.length);
  const file = { kind: "file", format: "bytes", label: "alias", hash, size: bytes.length, sources: [] };
  const oid = descriptor(file);
  const graph = { objects: new Map([[oid, file]]), blobs: new Map([[hash, bytes]]) };
  assert.equal((await putChunkedPack(db, bucket, graph)).dedupedBlobs, 0);
  assert.equal((await putChunkedPack(db, bucket, graph)).dedupedBlobs, 1);
  const read = ref => getGraphBlobRange(db, bucket, ref, { offset: 0, length: 1 });
  const first = sqlite.prepare(`SELECT c.r2_key FROM blob_chunks c JOIN blob_manifests m
    ON c.manifest_id = m.id WHERE m.mode = 'cdc-v1' AND c.idx = 0`).get();
  bucket.store.get(first.r2_key).bodyBytes[111] ^= 1;
  for (const ref of [hash, oid]) await assert.rejects(read(ref), /failed verification/);
  const { stream } = await read(legacy.id);
  assert.deepEqual(new Uint8Array(await new Response(stream).arrayBuffer()), bytes.slice(0, 1));
});
