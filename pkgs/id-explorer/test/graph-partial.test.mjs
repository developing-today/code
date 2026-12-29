import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { MANIFEST, readChunkGroup, readChunkManifest, storeChunkedObject } from "../graph/chunks.mjs";
import { PARTIAL_DISCREPANCY, partialStore, syncPartial } from "../graph/partial.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";
import { measurePeerSync } from "../player/run-peer-sync.mjs";
import { newRunSpan, runTraceParent } from "../player/run-trace.mjs";

const authorize = () => true;
const report = record => assert.fail(JSON.stringify(record));
const encode = value => new TextEncoder().encode(value);

function fixture(n) {
  const bytes = new Uint8Array(n);
  let state = 123456789;
  for (let i = 0; i < n; i++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    bytes[i] = state >>> 24;
  }
  return bytes;
}

async function build(bytes) {
  const cache = new Map(), tree = partialStore(cache);
  const { id: object, file, manifest } = await storeChunkedObject([bytes], tree, { maxBytes: bytes.length });
  const root = await readChunkManifest(tree, object, file, bytes.length);
  const chunks = [];
  for (let i = 0; i < root.groups.length; i++) chunks.push(...await readChunkGroup(tree, root, i));
  return { object, file, manifest, root, cache, tree, chunks };
}

function peer({ object, file, tree }) {
  const pulls = [];
  const get = createPullSource({
    authorize: id => id === object, lookup: () => ({ store: tree, file }), maxObjectBytes: file.size,
  });
  async function pull(request, signal) {
    pulls.push(request);
    return get(request, signal);
  }
  return { pulls, pull };
}

const sync = ({ object, file }, store, options) => syncPartial({ object, file, store, authorize, report, ...options });

test("a corrupt held leaf and missing group cost exactly that chunk and path, then replay needs no source", async t => {
  const bytes = fixture(1 << 20), target = await build(bytes);
  const { object, file, chunks, root, cache } = target;
  const store = structuredClone(cache);
  store.set(object, { file });
  store.set(file.hash, bytes);
  const [hash, length] = chunks[0], group = root.groups[0][0];
  store.get(hash)[0] ^= 1;
  const metadataBytes = store.get(group).file.size;
  store.delete(store.get(group).file.hash);
  const { pulls, pull } = peer(target);
  const { metering, bytes: actual } = await sync(target, store, { pull, bandwidthBytes: length + metadataBytes });
  assert.deepEqual(actual, bytes);
  assert.deepEqual([...new Set(pulls.map(p => p.kind))], ["group", "chunk"]);
  assert.ok(pulls.every(p => p.index === 0));
  assert.equal(metering.dataBytes, length);
  assert.equal(metering.metadataBytes, metadataBytes);
  assert.equal(metering.bandwidthBytes, length + metadataBytes);
  assert.equal(metering.transferredChunks, 1);
  assert.equal(metering.reusedChunks, chunks.length - 1);
  t.diagnostic(JSON.stringify({ objectBytes: bytes.length, repairedChunk: length, manifestPath: metadataBytes }));
  store.delete(file.hash);
  const replay = await sync(target, store, { bandwidthBytes: 0 });
  assert.equal(replay.metering.pulls, 0);
  assert.deepEqual(replay.bytes, bytes);
  replay.bytes.fill(0);
  assert.deepEqual(store.get(file.hash), bytes);
});

test("changed root descends only into changed groups even with a corrupt leaf in a matching group", async t => {
  const bytes = fixture(16 << 20);
  const held = await build(bytes);
  const store = held.cache;
  bytes[bytes.length - 1] ^= 1;
  const target = await build(bytes);
  const last = target.root.groups.length - 1;
  assert.ok(last > 0);
  assert.deepEqual(held.root.groups.slice(0, last), target.root.groups.slice(0, last));
  assert.notEqual(held.root.groups[last][0], target.root.groups[last][0]);
  const [firstHash, firstLength] = target.chunks[0];
  store.get(firstHash)[2] ^= 1;
  const { pulls, pull } = peer(target);
  const result = await sync(target, store, { pull });
  assert.deepEqual(result.bytes, bytes);
  assert.deepEqual(pulls.filter(r => r.kind === "group").map(r => r.index), [last]);
  assert.deepEqual([...new Set(pulls.filter(p => p.kind === "chunk").map(p => p.index))], [0, target.chunks.length - 1]);
  const metadataBytes = target.cache.get(target.manifest).file.size + target.cache.get(target.root.groups[last][0]).file.size;
  assert.equal(result.metering.metadataBytes, metadataBytes);
  assert.equal(result.metering.dataBytes, firstLength + target.chunks.at(-1)[1]);
  assert.equal(result.metering.reusedGroups, last);
  assert.equal(result.metering.transferredGroups, 1);
  t.diagnostic(JSON.stringify(result.metering));
});

test("a retained body without its tree seeds exact offline reads and damaged-body repair", async () => {
  const bytes = fixture(1 << 20), target = await build(bytes);
  const store = new Map([[target.file.hash, bytes]]);
  const local = await sync(target, store);
  assert.equal(local.metering.pulls, 0);
  assert.deepEqual(local.bytes, bytes);
  const damaged = bytes.slice();
  damaged[damaged.length - 1] ^= 1;
  const { pull, pulls } = peer(target);
  const repaired = await sync(target, new Map([[target.file.hash, damaged]]), { pull });
  assert.equal(repaired.metering.dataBytes, target.chunks.at(-1)[1]);
  assert.ok(pulls.filter(p => p.kind === "chunk").every(p => p.index === target.chunks.length - 1));
  assert.deepEqual(repaired.bytes, bytes);
});

test("reconnect resumes from durable whole chunks and discards an interrupted fragment", async () => {
  const bytes = fixture(2 << 20), target = await build(bytes);
  const cut = target.chunks.findIndex(([, size], i) => i > 0 && size > MAX_ANSWER);
  assert.ok(cut > 0);
  const store = new Map(), source = peer(target);
  let interruptions = 0;
  await assert.rejects(sync(target, store, {
    pull(request, signal) {
      if (request.kind === "chunk" && request.index === cut && request.offset) {
        interruptions++;
        throw Object.assign(new Error("offline"), { code: "interrupted" });
      }
      return source.pull(request, signal);
    },
  }), { code: "interrupted" });
  assert.equal(interruptions, 1);
  assert.ok(store.has(target.chunks[cut - 1][0]));
  assert.ok(!store.has(target.chunks[cut][0]) && !store.has(target.object));
  const restarted = structuredClone(store);
  const { pulls, pull } = peer(target);
  const resumed = await sync(target, restarted, { pull });
  assert.deepEqual(resumed.bytes, bytes);
  assert.equal(resumed.metering.reusedChunks, cut);
  assert.equal(resumed.metering.metadataBytes, 0);
  assert.ok(pulls.every(p => p.kind === "chunk" && p.index >= cut));
  assert.deepEqual([pulls[0].index, pulls[0].offset], [cut, 0]);
  const clean = new Map();
  await sync(target, clean, { pull });
  assert.deepEqual(restarted, clean);
});

test("a self-consistent tree over a false whole hash emits one durable provenance discrepancy and stops", async () => {
  const bytes = fixture(300_000);
  const target = await build(bytes);
  // Every graph node and chunk is individually authentic, but the root
  // and authoritative file descriptor agree on an incorrect whole hash.
  const hash = digest(bytes.subarray(1));
  const data = encode(JSON.stringify({ ...target.root, hash }));
  const node = { kind: "file", format: "json", label: MANIFEST, hash: digest(data), size: data.length, sources: [] };
  const manifest = descriptor(node);
  await target.tree.putNode(manifest, node, data);
  const file = { ...target.file, hash, sources: ["id:chunks/v1/" + manifest] };
  const pinned = { file, object: descriptor(file), tree: target.tree };
  const { pulls, pull } = peer(pinned);
  const store = new Map(), records = [];
  const options = { pull, report: async record => { records.push(structuredClone(record)); record.reason = "changed"; } };
  await assert.rejects(sync(pinned, store, options), error => {
    assert.equal(error.code, "discrepancy");
    assert.equal(error.record.reason, "whole-hash");
    assert.equal(error.record.expectedHash, hash);
    assert.equal(error.record.actualHash, digest(bytes));
    assert.equal(error.record.object, pinned.object);
    assert.equal(error.record.manifest, manifest);
    assert.equal(error.metering.dataBytes, bytes.length);
    return true;
  });
  assert.ok(!store.has(hash) && !store.has(pinned.object));
  const marker = [...store.keys()].find(key => key.startsWith(PARTIAL_DISCREPANCY));
  assert.deepEqual(store.get(marker), records[0]);
  const attempts = pulls.length;
  await assert.rejects(sync(pinned, structuredClone(store), options), { code: "discrepancy" });
  assert.equal(pulls.length, attempts);
  assert.equal(records.length, 1);
});

test("recorded content wins before transfer, concurrent readers share a single discrepancy record", async () => {
  const target = await build(encode("wrong release"));
  const { pulls, pull } = peer(target), store = new Map(), records = [];
  const expectedHash = digest(encode("pinned release"));
  const options = { expectedHash, pull, report: record => records.push(record) };
  await Promise.all([1, 2].map(() => assert.rejects(sync(target, store, options), { code: "discrepancy" })));
  assert.equal(pulls.length, 0);
  assert.equal(records.length, 1);
  assert.equal(records[0].actualHash, target.file.hash);
  assert.equal(records[0].expectedHash, expectedHash);
  assert.equal(store.size, 1);
});

test("forged fragments, transport refusal, loss of authority and budget exhaustion never publish", async () => {
  const target = await build(fixture(101_000));
  const store = new Map(), { pull } = peer(target);
  await assert.rejects(sync(target, store), { code: "not-held" });
  await assert.rejects(sync(target, store, { pull, bandwidthBytes: 0 }), { code: "bandwidthBytes" });
  await assert.rejects(sync(target, store, { pull, authorize: () => false }), { code: "forbidden" });
  let active = true;
  await assert.rejects(sync(target, store, {
    authorize: () => active,
    async pull(request, signal) {
      const frame = await pull(request, signal);
      active = false;
      return frame;
    },
  }), { code: "forbidden" });
  assert.equal(store.size, 0);
  const records = [];
  await assert.rejects(sync(target, store, {
    report: record => records.push(record),
    async pull(request, signal) {
      const frame = await pull(request, signal);
      if (request.kind === "chunk") frame.bytes[0] ^= 1;
      return frame;
    },
  }), { code: "discrepancy" });
  assert.equal(records.length, 1);
  assert.equal(records[0].reason, "chunk");
  assert.ok(!store.has(target.object));
  assert.ok(!store.has(target.chunks[0][0]));
});

test("peer sync traces verified bytes and reuse without changing authorization, budget or error delivery", async () => {
  const bytes = fixture(100003), target = await build(bytes), store = new Map();
  const { pull, pulls } = peer(target);
  const expected = newRunSpan(), header = runTraceParent(expected);
  const seen = [];
  const measure = (options = {}, context = {}) => measurePeerSync({
    object: target.object, file: target.file, store, pull, authorize, report, ...options,
  }, { header, expected, observe: row => seen.push(row), ...context });
  await assert.rejects(measure({ authorize: () => false }), { code: "forbidden" });
  await assert.rejects(measure({ bandwidthBytes: 0 }), { code: "bandwidthBytes" });
  assert.equal(pulls.length, 0);
  for (const failure of seen) {
    assert.equal(failure.outcome, "failed");
    assert.equal(Object.hasOwn(failure, "transferredBytes"), false);
  }
  const received = await measure();
  assert.deepEqual(received.bytes, bytes);
  const cold = seen.at(-1);
  assert.equal(cold.trace.traceId, expected.traceId);
  assert.equal(cold.trace.parentSpanId, expected.spanId);
  assert.equal(cold.requests, pulls.length);
  assert.equal(cold.transferredBytes, received.metering.metadataBytes + bytes.length);
  assert.deepEqual([cold.stage, cold.query, cold.cacheHits, cold.cacheBytes], ["sync", "pull", 0, 0]);
  const warm = await measure({ bandwidthBytes: 0 }, { header: runTraceParent(newRunSpan()) });
  assert.deepEqual(warm.bytes, bytes);
  const local = seen.at(-1);
  assert.notEqual(local.trace.traceId, expected.traceId);
  assert.equal(local.trace.parentSpanId, undefined);
  assert.deepEqual([local.requests, local.transferredBytes, local.cacheHits, local.cacheBytes],
    [0, 0, target.chunks.length, bytes.length]);
  assert.equal(JSON.stringify(seen).includes("raw-blake3"), false);
  const unavailable = { observe: async () => { throw Error("telemetry unavailable"); } };
  assert.deepEqual((await measure({}, unavailable)).bytes, bytes);
  await assert.rejects(measure({ authorize: () => false }, unavailable), { code: "forbidden" });
});
