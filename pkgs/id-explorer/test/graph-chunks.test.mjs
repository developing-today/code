// Oracles: original bytes and their pre-ingest BLAKE3 ID, one-shot vs
// partitioned streams, and a model counting complete verified chunks.
import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import {
  CDC, GROUP_SIZE, MANIFEST, chunkAccumulator, contentChunks, readChunkedObject,
  readChunkGroup, readChunkManifest, storeChunkedObject,
} from "../graph/chunks.mjs";

function memory() {
  const nodes = new Map(), chunks = new Map();
  return {
    nodes, chunks,
    putNode(id, file, bytes) {
      assert.equal(descriptor(file), id);
      assert.equal(digest(bytes), file.hash);
      nodes.set(id, bytes.slice());
    },
    getNode(id) { return nodes.get(id); },
    putChunk(hash, bytes) { chunks.set(hash, bytes.slice()); },
    getChunk(hash) { return chunks.get(hash); },
  };
}

function fixture(n) {
  const bytes = new Uint8Array(n);
  let state = 123456789;
  for (let i = 0; i < n; i++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    bytes[i] = state >>> 24;
  }
  return bytes;
}

async function collect(parts) {
  const all = [];
  for await (const part of parts) all.push(part);
  return all;
}

test("CDC partitions depend on content alone, including when inputs straddle boundaries", async () => {
  const source = fixture(3 * CDC.max + 17);
  for (const n of [0, 1, CDC.min - 1, CDC.min, CDC.min + 1, CDC.avg, CDC.max, source.length]) {
    const bytes = source.subarray(0, n);
    const expected = await collect(contentChunks([bytes], n));
    assert.deepEqual(new Uint8Array(Buffer.concat(expected)), bytes);
    assert.ok(expected.every((c, i) => c.length <= CDC.max && (c.length >= CDC.min || i === expected.length - 1)));
    for (const stride of [137, 44 * 1024, CDC.avg + 43]) {
      const parts = [];
      for (let off = 0; off < n; off += stride) parts.push(bytes.subarray(off, off + stride));
      assert.deepEqual(await collect(contentChunks(parts, n)), expected);
    }
  }
  await assert.rejects(collect(contentChunks([source], source.length - 1)), /budget/);
});

test("two-level CDC tree round-trips opaque bytes and reuses chunks across an insertion", async t => {
  const bytes = fixture(16 << 20), maxBytes = bytes.length;
  const store = memory();
  const { id, file, manifest, count } = await storeChunkedObject([bytes], store, { maxBytes });
  assert.equal(file.hash, digest(bytes));
  assert.equal(file.sources[0], "id:chunks/v1/" + manifest);
  const root = await readChunkManifest(store, id, file, maxBytes);
  assert.equal(root.schema, MANIFEST);
  assert.deepEqual(root.chunker, CDC);
  assert.ok(count > GROUP_SIZE && root.groups.length > 1);
  const result = await collect(readChunkedObject(store, id, file, { maxBytes }));
  assert.equal(result.length, count);
  assert.deepEqual(new Uint8Array(Buffer.concat(result)), bytes);
  const first = await readChunkGroup(store, root, 0);
  assert.equal(first.length, GROUP_SIZE);
  assert.deepEqual(first.map(([hash, size]) => [hash, size]),
    result.slice(0, GROUP_SIZE).map(chunk => [digest(chunk), chunk.length]));

  let received = 0;
  const ranged = { ...store, getChunk(hash, size) { received += size; return store.getChunk(hash); } };
  const start = root.groups[0][1] - 7, end = start + 17;
  const range = await collect(readChunkedObject(ranged, id, file, { maxBytes, start, end }));
  assert.equal(range.length, 2);
  assert.deepEqual(new Uint8Array(Buffer.concat(range)), bytes.slice(start, end));
  assert.equal(received, result[GROUP_SIZE - 1].length + result[GROUP_SIZE].length);
  t.diagnostic("verified range " + JSON.stringify({ returned: end - start, received, whole: maxBytes }));

  const edited = memory();
  const insertion = fixture(97);
  const next = await storeChunkedObject([bytes.subarray(0, 99999), insertion, bytes.subarray(99999)], edited,
    { maxBytes: maxBytes + insertion.length });
  const shared = [...edited.chunks.keys()].filter(hash => store.chunks.has(hash)).length;
  t.diagnostic("CDC reuse " + JSON.stringify({ input: maxBytes, inserted: insertion.length, count, edited: next.count, shared }));
  assert.notEqual(file.hash, next.file.hash);
  assert.ok(shared / Math.max(count, next.count) > 0.9);
});

test("only a complete reassembled chunk can yield bytes, and interruption loses the partial", () => {
  const bytes = fixture(CDC.max), hash = digest(bytes), length = bytes.length;
  const frame = offset => ({ index: 3, hash, length, offset, bytes: bytes.slice(offset, offset + 44 * 1024) });
  const start = () => chunkAccumulator(3, hash, length);
  const interrupted = start();
  assert.equal(interrupted(frame(0)), null);
  assert.throws(() => start()(frame(44 * 1024)), /fragment/);
  for (const bad of [{ offset: 1 }, { index: 4 }, { length: 1 }, { hash: digest(bytes.slice(1)) }, { bytes }]) {
    const accept = start();
    assert.throws(() => accept({ ...frame(0), ...bad }), /fragment/);
    assert.throws(() => accept(frame(0)), /fragment/);
  }
  const valid = start(), corrupt = start();
  for (let off = 0; off < length; off += 44 * 1024) {
    const part = frame(off);
    if (off + part.bytes.length < length) {
      assert.equal(valid(part), null);
      assert.equal(corrupt(part), null);
    } else {
      assert.deepEqual(valid(part), bytes);
      part.bytes[0] ^= 1;
      assert.throws(() => corrupt(part), /digest/);
    }
  }
  assert.throws(() => valid(frame(0)), /fragment/);
});

test("a verified tree still requires the whole-content commitment and every chunk", async () => {
  const store = memory(), bytes = fixture(CDC.max), maxBytes = bytes.length;
  const { id, file, manifest } = await storeChunkedObject([bytes], store, { maxBytes });
  const root = await readChunkManifest(store, id, file, maxBytes);
  const read = (ref = id, object = file) => collect(readChunkedObject(store, ref, object, { maxBytes }));
  // Construct a self-consistent descriptor and manifest over a false whole hash.
  const hash = digest(bytes.slice(1));
  const data = new TextEncoder().encode(JSON.stringify({ ...root, hash }));
  const node = { kind: "file", format: "json", label: MANIFEST, size: data.length, hash: digest(data), sources: [] };
  store.putNode(descriptor(node), node, data);
  const fake = { ...file, hash, sources: ["id:chunks/v1/" + descriptor(node)] };
  await assert.rejects(read(id, fake), /descriptor/);
  await assert.rejects(read(descriptor(fake), fake), /whole hash/);
  for (const key of [manifest, root.groups[0][0]]) {
    store.nodes.get(key)[1] ^= 1;
    await assert.rejects(read(), /manifest digest/);
    store.nodes.get(key)[1] ^= 1;
  }
  const [first] = store.chunks.values();
  first[first.length - 1] ^= 1;
  await assert.rejects(collect(readChunkedObject(store, id, file, { maxBytes, start: 0, end: 1 })), /chunk digest/);
  await assert.rejects(storeChunkedObject([bytes], store, { maxBytes, expectedHash: hash }), /expected whole/);
});

test("range oracle isolates the requested bytes even through the backing buffer and honors cancellation", async () => {
  const store = memory(), bytes = fixture(CDC.min), maxBytes = bytes.length;
  const { id, file } = await storeChunkedObject([bytes], store, { maxBytes });
  const hash = digest(bytes);
  const read = options => collect(readChunkedObject(store, id, file, { maxBytes, start: 7, end: 8, ...options }));
  const [single] = await read();
  assert.deepEqual(new Uint8Array(single.buffer), bytes.slice(7, 8));
  single[0] ^= 1;
  assert.deepEqual(store.chunks.get(hash), bytes);
  const controller = new AbortController();
  let pulls = 0;
  store.getChunk = key => {
    pulls++;
    controller.abort();
    return store.chunks.get(key);
  };
  assert.deepEqual(await read({ end: 7 }), []);
  assert.equal(pulls, 0);
  await assert.rejects(read({ signal: controller.signal }), { name: "AbortError" });
  assert.equal(pulls, 1);
});

test("a fully rehashed manifest cannot substitute non-CDC boundaries", async () => {
  // Oracle: identical bytes, different cut from the pinned chunker.
  const source = fixture(CDC.max + 2);
  const [first] = await collect(contentChunks([source], source.length));
  const split = first.length === CDC.min ? first.length + 1 : first.length - 1;
  const bytes = source.slice(0, first.length + 2);
  const hash = digest(bytes), size = bytes.length, store = memory();
  const chunks = [bytes.slice(0, split), bytes.slice(split)].map(part => {
    store.putChunk(digest(part), part);
    return [digest(part), part.length];
  });
  function put(node) {
    const data = new TextEncoder().encode(JSON.stringify(node));
    const file = { kind: "file", format: "json", label: node.schema, size: data.length, hash: digest(data), sources: [] };
    const id = descriptor(file);
    store.putNode(id, file, data);
    return id;
  }
  const group = put({ schema: "id.chunk-group/v1", chunks });
  const root = put({ schema: MANIFEST, chunker: CDC, hash, size, count: 2, groups: [[group, size, 2]] });
  const file = { kind: "file", format: "bytes", label: "id.chunked/v1", hash, size, sources: ["id:chunks/v1/" + root] };
  await assert.rejects(collect(readChunkedObject(store, descriptor(file), file, { maxBytes: size })), /CDC boundary/);
});
