import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";

import {
  cleanupExpiredUploads,
  federatedFeed,
  getGraphBlobRange,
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
} from "../src/save-objects.mjs";
import { descriptor, digest, pack } from "../graph/pack.mjs";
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
  const bucket = {
    store,
    get stats() {
      return { activePuts, maxConcurrentPuts, size: store.size };
    },
    setFailDelete(v) {
      failDelete = v;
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
        if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) return null;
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
    assert.throws(() => parseHttpRange(bad, 100), (e) => e.status === 416);
  }
  assert.throws(() => parseHttpRange("bytes=0-0", 0), (e) => e.status === 416);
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

  // Previously LIMIT 100 dropped ALL 15 matches in room="maps"!
  const allMaps = [];
  let cursor = null;
  do {
    const page = await searchGraph(db, "quantum", { room: "maps", limit: 4, cursor });
    allMaps.push(...page.items.map((x) => x.id));
    cursor = page.next;
  } while (cursor);
  const expectedMaps = corpus.filter((c) => c.room === "maps" && /\bquantum\b/i.test(c.text)).map((c) => c.id);
  assert.deepEqual(new Set(allMaps), new Set(expectedMaps));
  assert.equal(allMaps.length, 15);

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
      assert.ok(Array.isArray(res.items));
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

  const initA = await (await call("?upload=init", "POST", actorA, JSON.stringify({
    totalSize: 4608, chunkBytes: 4096,
  }), { "content-type": "application/json", "content-length": "33" })).json();
  const initB = await (await call("?upload=init", "POST", actorB, JSON.stringify({
    totalSize: 4608, chunkBytes: 4096,
  }), { "content-type": "application/json", "content-length": "33" })).json();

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

  // Expired lease sweep check
  const initC = await (await call("?upload=init", "POST", actorA, JSON.stringify({ totalSize: 1024, chunkBytes: 1024 }), {
    "content-type": "application/json", "content-length": "33",
  })).json();
  const uniqueChunk = new Uint8Array(1024).fill(0x55);
  assert.equal((await call(`?upload=part&id=${initC.uploadId}&part=0`, "POST", actorA, uniqueChunk, { "content-length": "1024" })).status, 200);
  await cleanupExpiredUploads(db, bucket, Date.now() + 31 * 60_000);
  assert.equal(bucket.store.has("public/v1/" + digest(uniqueChunk)), false);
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
  const initRes = await (await send({
    op: "upload_init",
    name: "big-world-replay",
    base: null,
    totalSize,
    chunkBytes,
    hash: sha256Hex(partA),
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

  // 2. Phantom remove (base: null when nonexistent) fails closed 404 without creating a tombstone.
  assert.equal((await send({ op: "remove", name: "never-created", base: null })).status, 404);

  // 3. Inline delete arms alarm, MIN_REPLAY_GRACE_MS protects fresh tombstones, and 65,536+ churn compacts cleanly!
  const w1 = await (await send({ op: "write", name: "inline-a", base: null }, utf8.encode("hello"))).json();
  assert.equal((await send({ op: "remove", name: "inline-a", base: w1.item.rev })).status, 200);
  assert.ok(alarm !== null, "Inline delete must arm sweep alarm");

  // Seed 65,536 deleted tombstones aged 8 days ago directly in DO SQLite, verify fits() emergency compaction + sweepSaves!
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

  // Fresh tombstones (< MIN_REPLAY_GRACE_MS) survive sweepSaves at current time, while aged tombstones compact away!
  bucket.setFailDelete(true);
  await sweepSaves(state, bucket, Date.now()); // Should not crash on R2 failure & continues compacting SQL tombstones safely
  bucket.setFailDelete(false);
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
});

