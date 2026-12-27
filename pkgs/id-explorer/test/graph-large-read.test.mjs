import assert from "node:assert/strict";
import test from "node:test";
import { CDC, GROUP_SIZE, MANIFEST, storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createPullSource, pullResponse, webPull } from "../graph/read-pull.mjs";
import { createGraphStreamHost, READ_WINDOW } from "../player/graph-stream.mjs";
import { MAX_ANSWER } from "../player/graph-read.mjs";

const budget = { source: "graph-test", maxOpen: 2, inFlightBytes: 2 * READ_WINDOW,
  maxObjectBytes: 8 << 20, bandwidthBytes: 8 << 20, outputBytes: 8 << 20, effects: 256 };
const policy = "app-build-viewer-v1", endpoint = "https://id.test/private/pull";
const bad = code => err => err.code === code;
const encode = data => new TextEncoder().encode(JSON.stringify(data));

// The oracle is the original unchunked byte sequence and its independent
// one-shot hash. Instantiate the production CDC writer and staged verifier.
async function fixture() {
  const bytes = new Uint8Array((1 << 20) + 17);
  let state = 123456789;
  for (let i = 0; i < bytes.length; i++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    bytes[i] = state >>> 24;
  }
  const nodes = new Map(), chunks = new Map(), positions = [];
  const store = {
    putNode(id, file, data) { nodes.set(id, data.slice()); },
    getNode: id => nodes.get(id),
    putChunk(hash, data, index, offset) {
      positions.push({ hash, index, offset, length: data.length });
      chunks.set(hash, data.slice());
    },
    getChunk: hash => chunks.get(hash),
    getFragment: (hash, offset, count) => chunks.get(hash).slice(offset, offset + count),
  };
  const { id, file } = await storeChunkedObject([bytes], store, { maxBytes: bytes.length });
  assert.equal(file.hash, digest(bytes));
  const source = createPullSource({
    authorize: ref => ref === id, maxObjectBytes: bytes.length, lookup: () => ({ store, file }),
  });
  const wide = positions.find(chunk => chunk.index > 0 && chunk.length > MAX_ANSWER);
  assert.ok(wide);
  const host = (options = {}) => createGraphStreamHost({
    budget, policy, authorize: request => request.object === id, pull: source, ...options,
  });
  return { bytes, request: { object: id, file }, source, host, positions, wide };
}

async function consume(host, request) {
  const read = host.open(request), events = [], parts = [];
  let offset = request.start ?? 0;
  for (let i = 0; i < budget.effects; i++) {
    const id = "pull-" + i;
    const event = await read.next(id);
    events.push(event);
    const value = event.value;
    assert.deepEqual([event.cap, event.id, event.ok, value.offset, value.ref],
      ["result", id, true, offset, request.file.hash]);
    assert.ok(encode(event).length <= 65536);
    const bytes = Buffer.from(value.data, "base64");
    assert.equal(value.size, bytes.length);
    assert.ok(bytes.length <= MAX_ANSWER);
    offset += value.size;
    parts.push(bytes);
    if (value.done) {
      assert.equal(offset, request.end ?? request.file.size);
      return { bytes: new Uint8Array(Buffer.concat(parts)), events };
    }
  }
  assert.fail("read did not finish");
}

// Sparse range oracle. Repeat a genuine CDC chunk and a single group by
// reference. The opaque whole-file commitment is a stand-in, never used as
// proof of a full download. No multi-gigabyte allocation or hash is needed.
async function sparseTree() {
  const { bytes, wide } = await fixture();
  const chunk = bytes.slice(wide.offset, wide.offset + wide.length);
  const nodes = new Map();
  function node(record) {
    const data = encode(record);
    const id = descriptor({ kind: "file", format: "json", label: record.schema, hash: digest(data),
      size: data.length, sources: [] });
    nodes.set(id, data);
    return { id, length: data.length };
  }
  const group = node({ schema: "id.chunk-group/v1", chunks: Array(GROUP_SIZE).fill([wide.hash, chunk.length]) });
  const groups = Array(512).fill([group.id, GROUP_SIZE * chunk.length, GROUP_SIZE]);
  const count = groups.length * GROUP_SIZE, size = count * chunk.length;
  const hash = digest(encode(["sparse-range-fixture", size]));
  const root = node({ schema: MANIFEST, chunker: CDC, hash, size, count, groups });
  assert.ok(root.length > MAX_ANSWER && root.length < MAX_ANSWER * 2);
  const file = { kind: "file", format: "bytes", label: "id.chunked/v1", hash, size,
    sources: ["id:chunks/v1/" + root.id] };
  const object = descriptor(file);
  const store = {
    getNode: id => nodes.get(id),
    getFragment(id, offset, n) {
      assert.equal(id, wide.hash);
      return chunk.slice(offset, offset + n);
    },
  };
  const source = createPullSource({
    authorize: ref => ref === object, maxObjectBytes: size, lookup: () => ({ file, store }),
  });
  const host = (pull, limits = {}) => createGraphStreamHost({
    budget: { ...budget, maxObjectBytes: size, ...limits }, policy,
    authorize: binding => binding.object === object, pull,
  });
  const request = { object, file, start: size - 23, end: size };
  return { root, group, request, source, host, count, expected: chunk.slice(-23) };
}

test("multi-frame manifest restarts once and resolves only the final group of a sparse tree", async t => {
  const { root, group, request, source, host, count, expected } = await sparseTree();
  const native = host(source), offsets = [], groups = [], chunks = new Set();
  let lost = 0;
  const web = host(webPull(endpoint, (url, init) => {
    const params = new URL(url).searchParams, kind = params.get("kind");
    const offset = Number(params.get("offset")), index = Number(params.get("index"));
    assert.ok(Number(params.get("count")) <= MAX_ANSWER);
    if (kind === "manifest") {
      offsets.push(offset);
      if (offset > 0 && lost === 0) {
        lost = Number(params.get("count"));
        throw new TypeError("interrupted root");
      }
    } else if (kind === "group") groups.push(index);
    else chunks.add(index);
    return pullResponse(new Request(url, init), source);
  }));
  const answer = await consume(web, request);
  assert.deepEqual(answer.bytes, expected);
  assert.deepEqual(answer.events, (await consume(native, request)).events);
  assert.deepEqual(offsets, [0, MAX_ANSWER, 0, MAX_ANSWER]);
  assert.deepEqual(groups, [511]);
  assert.deepEqual([...chunks], [count - 1]);
  const m = web.metering();
  assert.equal(m.inFlightBytes, 0);
  assert.equal(m.retries, 1);
  assert.equal(m.metadataBytes, root.length + group.length + MAX_ANSWER);
  assert.equal(m.bandwidthBytes, m.metadataBytes + m.dataBytes + lost);
  assert.equal(m.verifiedChunks, 1);
  assert.deepEqual(web.finish(), native.finish());
  t.diagnostic("fragmented root " + JSON.stringify({ root: root.length, logicalBytes: request.file.size,
    requested: expected.length, receivedMetadata: m.metadataBytes, receivedData: m.dataBytes }));
});

test("root tampering, oversized responses and incomplete metadata cannot release a chunk", async () => {
  const { source, request, host } = await sparseTree();
  for (const mode of ["digest", "offset", "hash", "length", "oversize", "short", "interrupted"]) {
    let calls = 0;
    const client = host(async q => {
      assert.equal(q.kind, "manifest");
      calls++;
      const frame = await source(q);
      if (mode === "length") frame.length = Number.MAX_SAFE_INTEGER;
      if (mode === "oversize") frame.bytes = new Uint8Array(q.count + 1);
      if (q.offset) {
        if (mode === "digest") frame.bytes[0] ^= 1;
        if (mode === "offset") frame.offset--;
        if (mode === "hash") frame.hash = request.object;
        if (mode === "short") frame.bytes = frame.bytes.slice(1);
        if (mode === "interrupted") throw Object.assign(Error("lost"), { code: "interrupted" });
      }
      return frame;
    });
    const code = { oversize: "bad_frame", interrupted: "interrupted" }[mode] ?? "metadata";
    await assert.rejects(client.open(request).next("first"), mode === "digest" ? /manifest digest/ : bad(code));
    assert.equal(calls, mode === "interrupted" ? 4 : ["oversize", "length"].includes(mode) ? 1 : 2);
    assert.equal(client.metering().inFlightBytes, 0);
    assert.equal(client.metering().dataBytes, 0);
    assert.deepEqual(client.finish(), []);
  }
  for (const [metric, limit] of [["inFlightBytes", READ_WINDOW], ["bandwidthBytes", MAX_ANSWER]]) {
    const client = host(source, { [metric]: limit });
    await assert.rejects(client.open(request).next("first"), bad(metric));
    assert.equal(client.metering().pulls, 1);
    assert.equal(client.metering().inFlightBytes, 0);
    assert.deepEqual(client.finish(), []);
  }
});

test("native JS and web fetch produce identical, app-paced, verified host events", async t => {
  const { bytes, request, host, source, positions } = await fixture();
  const native = host(), calls = [];
  const web = host({ pull: webPull(endpoint, (url, init) => {
    assert.equal(init.credentials, "omit");
    assert.equal(init.redirect, "error");
    calls.push(url);
    return pullResponse(new Request(url, init), source);
  }) });
  const a = await consume(native, request);
  assert.equal(calls.length, 0);
  const b = await consume(web, request);
  assert.deepEqual(a.bytes, bytes);
  assert.deepEqual(a.events, b.events);
  assert.deepEqual(native.finish(), web.finish());
  assert.deepEqual(native.metering(), web.metering());
  assert.equal(web.metering().dataBytes, bytes.length);
  assert.equal(web.metering().verifiedChunks, positions.length);
  assert.equal(web.metering().open, 0);
  assert.equal(web.metering().inFlightBytes, 0);
  assert.ok(calls.length > positions.length);
  t.diagnostic("full read " + JSON.stringify(web.metering()));
});

test("disconnect after one complete fragment restarts only the unverified chunk", async t => {
  const { bytes, request, host, source, wide } = await fixture();
  const sent = [];
  let cut = false;
  const browser = host({ pull: webPull(endpoint, (url, init) => {
    const p = new URL(url).searchParams;
    if (p.get("kind") === "chunk") {
      const index = Number(p.get("index")), offset = Number(p.get("offset"));
      if (!cut && index === wide.index && offset === MAX_ANSWER) {
        cut = true;
        throw new TypeError("connection lost");
      }
      sent.push(index + ":" + offset);
    }
    return pullResponse(new Request(url, init), source);
  }) });
  const output = await consume(browser, request);
  assert.deepEqual(output.bytes, bytes);
  const m = browser.metering();
  assert.ok(cut);
  assert.equal(m.retries, 1);
  assert.deepEqual(sent.filter((key, i) => sent.indexOf(key) !== i), [wide.index + ":0"]);
  assert.equal(m.dataBytes - bytes.length, MAX_ANSWER);
  t.diagnostic("restart " + JSON.stringify({ retransmitted: m.dataBytes - bytes.length, chunk: wide.length }));
});

test("verified range fetches only covering chunks and replays from exact retained answers", async t => {
  const { request, bytes, host, wide, positions } = await fixture();
  const start = wide.offset - 8, end = wide.offset + 17;
  const range = { ...request, start, end };
  const live = host(), answer = await consume(live, range), replay = live.finish();
  assert.deepEqual(answer.bytes, bytes.slice(start, end));
  const m = live.metering();
  assert.equal(m.dataBytes, positions[wide.index - 1].length + wide.length);
  assert.ok(m.bandwidthBytes < bytes.length);
  assert.equal(m.outputBytes, end - start);
  assert.ok(replay.every(entry => entry.bytes.buffer.byteLength === entry.bytes.length));
  t.diagnostic("range " + JSON.stringify({ whole: bytes.length, returned: m.outputBytes,
    covering: m.dataBytes, metadata: m.metadataBytes, transferred: m.bandwidthBytes }));
  const offline = { pull: () => assert.fail("offline replay touched the network"), replay };
  const saved = host(offline);
  assert.deepEqual((await consume(saved, range)).events, answer.events);
  assert.equal(saved.metering().pulls, 0);
  assert.deepEqual(saved.finish(), replay);
  await assert.rejects(consume(host(offline), { ...range, start: start + 1 }), bad("replay"));
  await assert.rejects(consume(host({ ...offline, replay: [] }), range), bad("replay"));
  await assert.rejects(consume(host({ ...offline, policy: "other" }), range), bad("replay"));
  replay[0].bytes[0] ^= 1;
  await assert.rejects(consume(host(offline), range), bad("replay"));
});

test("partial, out-of-order, over-budget and revoked reads never deliver a frame", async () => {
  const { request, host, source, wide } = await fixture();
  const range = { ...request, start: wide.offset, end: wide.offset + 1 };
  for (const mode of ["digest", "offset", "count", "disconnect", "encoding"]) {
    const reader = host({ pull: async q => {
      const frame = await source(q);
      if (q.kind === "chunk" && q.offset > 0) {
        if (mode === "digest") frame.bytes[0] ^= 1;
        if (mode === "offset") frame.offset--;
        if (mode === "count") frame.bytes = frame.bytes.slice(1);
        if (mode === "disconnect") throw Object.assign(Error("lost"), { code: "interrupted" });
        if (mode === "encoding") frame.encoding = "gzip";
      }
      return frame;
    } });
    await assert.rejects(reader.open(range).next("first"));
    assert.equal(reader.metering().verifiedChunks, 0);
    assert.equal(reader.metering().retries, mode === "disconnect" ? 1 : 0);
    assert.deepEqual(reader.finish(), []);
  }
  let active = true;
  const denied = host({ authorize: () => active, pull: async q => {
    const frame = await source(q);
    if (q.kind === "chunk" && q.offset + q.count === frame.length) active = false;
    return frame;
  } });
  await assert.rejects(denied.open(range).next("first"), bad("forbidden"));
  assert.deepEqual(denied.finish(), []);
  for (const metric of ["bandwidthBytes", "outputBytes", "effects"]) {
    const reader = host({ budget: { ...budget, [metric]: 0 } });
    await assert.rejects(reader.open(range).next("first"), bad(metric));
    assert.deepEqual(reader.finish(), []);
  }
  const capped = host({ budget: { ...budget, maxOpen: 1 } });
  const one = capped.open(range);
  assert.throws(() => capped.open(range), bad("maxOpen"));
  assert.equal(capped.metering().pulls, 0);
  one.close();
  assert.equal(capped.metering().open, 0);
  assert.throws(() => host({ budget: { ...budget, inFlightBytes: READ_WINDOW - 1 } }).open(range), bad("inFlightBytes"));
});

test("backpressure blocks reads ahead and cancellation discards an in-flight fragment", async () => {
  const { request, host, source, wide } = await fixture();
  let wake, reached;
  const wait = new Promise(resolve => { wake = resolve; });
  const ready = new Promise(resolve => { reached = resolve; });
  const reader = host({ pull: async q => {
    if (q.kind === "chunk" && q.offset > 0) { reached(); await wait; }
    return source(q);
  } });
  const open = reader.open({ ...request, start: wide.offset });
  const pending = open.next("one");
  await ready;
  assert.equal(reader.metering().verifiedChunks, 0);
  await assert.rejects(open.next("two"), bad("bad_state"));
  open.close();
  wake();
  await assert.rejects(pending, { name: "AbortError" });
  assert.deepEqual(reader.finish(), []);
  assert.equal(reader.metering().inFlightBytes, 0);
});

test("page cursor and offline transcript bind ordered IDs, query, policy and snapshot", async () => {
  const ids = [1, 2, 3, 4].map(n => digest(Uint8Array.of(n)));
  const options = { authorize: () => true, budget, policy };
  const query = { query: "links-from-hero", snapshot: ids[3], limit: 2 };
  let calls = 0;
  const host = createGraphStreamHost({ ...options, pageSource({ position }) {
    calls++;
    return { bytes: encode(position === null ? { items: ids.slice(0, 2), next: "more" } :
      { items: [ids[2]], next: null }) };
  } });
  const first = await host.page("one", query);
  const next = { ...query, cursor: first.value.cursor };
  assert.deepEqual(first.value.items, ids.slice(0, 2));
  for (const wrong of [{ query: "different" }, { snapshot: ids[1] }, { limit: 3 },
    { cursor: { ...next.cursor, position: "wrong" } }]) {
    await assert.rejects(host.page("two", { ...next, ...wrong }), bad("cursor"));
  }
  await assert.rejects(createGraphStreamHost({ ...options, policy: "other" }).page("two", next), bad("cursor"));
  const last = await host.page("two", next);
  assert.deepEqual(last.value, { items: [ids[2]], cursor: null });
  assert.equal(calls, 2);
  const replay = host.finish();
  const offline = createGraphStreamHost({ ...options, replay, pageSource: () => assert.fail("unexpected query") });
  assert.deepEqual(await offline.page("one", query), first);
  assert.throws(() => offline.finish(), bad("incomplete"));
  assert.deepEqual(await offline.page("two", next), last);
  assert.deepEqual(offline.finish(), replay);
  assert.equal(offline.metering().bandwidthBytes, 0);
});

test("web transport rejects compressed or oversized responses before consuming data", async () => {
  const query = { kind: "manifest", object: digest(Uint8Array.of(1)), index: 0, offset: 0, count: 2 };
  for (const headers of [{ "content-length": "3" }, { "content-length": "1", "content-encoding": "gzip" }]) {
    let cancelled = false;
    const pull = webPull(endpoint, async () => new Response(
      new ReadableStream({ cancel() { cancelled = true; } }), { headers }));
    await assert.rejects(pull(query), bad("bad_frame"));
    assert.equal(cancelled, true);
  }
  let lookups = 0;
  const denied = createPullSource({ authorize: () => false, lookup: () => { lookups++; } });
  await assert.rejects(denied(query), bad("forbidden"));
  assert.equal(lookups, 0);
});
