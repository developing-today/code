import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { serveBatch } from "../graph/batch.mjs";
import { orderedCache, orderedHttp, orderedReads } from "../graph/ordered-reads.mjs";

const bytes = new TextEncoder().encode("shared drawing");
const file = { kind: "file", format: "text", label: "kept", sources: [], hash: digest(bytes), size: bytes.length };
const object = descriptor(file), name = "u-" + "a".repeat(64) + "/drawing";
const request = { name, version: "2" }, ref = { ref: object };
const accepted = { status: "ok", object, file };
const binding = { version: "2.0", via: "version", target: object, seq: 7 };
const policy = "public";
const reply = (args, status) => status === "ok" ? { ...accepted, binding: args.name ? binding : null } : { status };
function endpoint(id, status, options = {}) {
  let calls = 0;
  return { id, calls: () => calls, async send(body, signal, path) {
    calls++;
    options.path?.(path);
    if (options.fail) throw Error("offline");
    return serveBatch(body, { policy, signal, authorize: () => true,
      resolve: args => reply(args, status), source: options.source ?? (() => bytes) });
  } };
}
function reader(upstreams, options = {}) {
  return orderedReads({ scope: "profile-1", node: "local", current: () => true, policy,
    cache: new Map(), upstreams, authorize: () => true, authority: () => "home",
    verify: (row, peer) => peer === "home" && (row.status !== "ok" || row.binding?.seq === 7),
    canForward: () => true, ...options });
}

test("a peer cannot promote its negative, retraction or unverified binding to authority", async () => {
  for (const status of ["authoritative-missing", "retracted", "not-held", "denied-by-classification", "ok"]) {
    const peer = endpoint("peer", status), home = endpoint("home", "ok");
    const run = reader([peer, home]);
    const [left, right] = await Promise.all([run(request), run(request)]);
    assert.equal(left.status, "ok");
    assert.equal(left.from, "home");
    assert.equal(left.value.data, "shared drawing");
    assert.equal(left.value.via, "version");
    assert.equal(left.evidence.binding.seq, 7);
    left.evidence.binding.seq = 99;
    assert.equal(right.evidence.binding.seq, 7);
    assert.deepEqual([peer.calls(), home.calls()], [1, 1]);
  }
  assert.equal((await reader([endpoint("home", "authoritative-missing")],
    { verify: () => false })(request)).status, "not-held");
});

test("offline bindings are labelled and live negative evidence displaces them", async () => {
  for (const status of ["retracted", "authoritative-missing"]) {
    const cache = new Map(), home = endpoint("home", "ok");
    assert.equal((await reader([home], { cache })(request)).status, "ok");
    assert.equal((await reader([], { cache })(request)).status, "not-held");
    const offline = reader([], { cache, allowStale: true });
    const last = await offline(request);
    assert.equal(last.stale, true);
    assert.equal(last.value.via, "kept");
    assert.equal(last.evidence.binding.via, "version");
    const other = reader([], { cache, scope: "profile-2", allowStale: true });
    assert.equal((await other(request)).status, "not-held");
    const lower = endpoint("peer", "ok");
    assert.equal((await reader([endpoint("home", status), lower], { cache, allowStale: true })(request)).status, status);
    assert.equal(lower.calls(), 0);
    assert.equal((await offline(request)).status, "not-held");
  }
});

test("a scoped pack and a repaired peer response share verified bytes without trusting a transport", async () => {
  const cache = new Map();
  const objects = orderedCache(cache, "profile-1", policy);
  objects.set(object, { file });
  objects.set(file.hash, bytes.slice());
  const bad = endpoint("bad", "ok", { source: () => new Uint8Array(file.size) });
  const good = endpoint("direct", "ok");
  const read = reader([bad, good], { cache });
  assert.equal((await read(ref)).from, "local");
  assert.equal(good.calls(), 0);
  objects.get(file.hash)[0] ^= 1;
  const [a, b] = await Promise.all([read(ref), read(ref)]);
  assert.deepEqual([a.from, b.from], ["direct", "direct"]);
  assert.deepEqual([bad.calls(), good.calls()], [1, 1]);
  assert.deepEqual(objects.get(file.hash), bytes);
  assert.equal((await read(ref)).from, "local");
  assert.equal((await reader([], { cache })({ ref: file.hash })).value.data, "shared drawing");
});

test("every hop spends one allowance, rejects cycles and honors the export boundary", async () => {
  const never = endpoint("private", "ok");
  const relay = { ...endpoint("relay", "not-held", {
    path: ({ visited, left }) => { assert.deepEqual(visited, ["prior", "local"]); assert.equal(left, 1); },
  }), forward: true };
  const extra = endpoint("extra", "ok");
  const read = reader([never, relay, extra], { maxHops: 2, canForward: id => id !== "private" });
  assert.equal((await read(ref, { visited: ["prior"] })).status, "not-held");
  assert.equal((await read(ref, { visited: ["local"] })).status, "not-held");
  assert.deepEqual([never.calls(), relay.calls(), extra.calls()], [0, 1, 0]);
  assert.equal((await reader([never], { maxHops: 0 })(ref)).status, "not-held");
  assert.equal(never.calls(), 0);
});

test("slow peers cannot block fallback and late classification withdrawal prevents reuse", async () => {
  let late, signal;
  const slow = { id: "slow", send: (body, s) => {
    signal = s;
    return new Promise(resolve => { late = resolve; });
  } };
  const home = endpoint("home", "ok");
  const cache = new Map();
  const answer = await reader([slow, home], { cache, hopMs: 80 })(ref);
  assert.equal(answer.from, "home");
  assert.ok(signal.aborted);
  late(null);
  assert.equal((await reader([endpoint("remote", null, { fail: true })])(ref)).status, "unavailable");
  let live = true;
  const cut = reader([home], { cache, current: () => live, verify: () => { live = false; return true; } });
  assert.equal((await cut(request)).status, "denied-by-classification");
  assert.equal((await cut(ref)).status, "denied-by-classification");
  assert.equal((await reader([home], { authorize: () => false })(request)).status, "denied-by-classification");
});

test("immutable hits stay within the account, eligibility epoch and classification", async () => {
  const cache = new Map(), home = endpoint("home", "ok");
  const run = reader([home], { cache });
  assert.equal((await run(request)).status, "ok");
  assert.equal(cache.has(file.hash), false);
  assert.equal(cache.has(object), false);
  for (const other of [{ scope: "another" }, { scope: "profile-1-next" }, { policy: "restricted" }]) {
    const get = reader([], { cache, ...other, allowStale: true });
    for (const args of [request, ref, { ref: file.hash }]) assert.equal((await get(args)).status, "not-held");
  }
  const reopen = reader([], { cache, allowStale: true });
  assert.equal((await reopen(ref)).status, "ok");
  const rejected = reader([endpoint("home", "denied-by-classification")], { cache, allowStale: true });
  assert.equal((await rejected(request)).status, "denied-by-classification");
  assert.equal((await reopen(request)).status, "not-held");
});

test("storage quota cannot corrupt a verified answer or silently install half a name", async () => {
  const cache = new Map();
  const limited = { get: k => cache.get(k), set(k, v) {
    if (cache.size) throw Error("quota");
    cache.set(k, v);
  } };
  const run = reader([endpoint("home", "ok")], { cache: limited });
  assert.equal((await run(request)).value.data, "shared drawing");
  assert.equal(cache.size, 1);
  assert.equal((await reader([], { cache: limited, allowStale: true })(request)).status, "not-held");
});

test("a direct peer can leave and rejoin without changing the held object or its binding", async t => {
  const { createServer } = await import("node:http");
  const { once } = await import("node:events");
  const observed = [];
  const server = createServer(async (req, res) => {
    try {
      const parts = [];
      for await (const part of req) parts.push(part);
      const { batch, path } = JSON.parse(Buffer.concat(parts));
      observed.push([req.method, req.url, req.headers.cookie, path]);
      const result = await serveBatch(batch, { policy, authorize: () => true,
        resolve: args => reply(args, "ok"), source: () => bytes });
      res.writeHead(result.status, { ...Object.fromEntries(result.headers), connection: "close" });
      res.end(Buffer.from(await result.arrayBuffer()));
    } catch {
      res.writeHead(400).end();
    }
  });
  const start = async port => {
    server.listen(port, "127.0.0.1");
    await once(server, "listening");
    return server.address().port;
  };
  const stop = () => new Promise(resolve => server.close(resolve));
  const port = await start(0);
  t.after(() => server.listening ? stop() : undefined);
  const peer = orderedHttp({ id: "home", endpoint: "http://127.0.0.1:" + port + "/batch" });
  const cache = new Map(), read = reader([peer], { cache, allowStale: true, hopMs: 4000, timeoutMs: 10000 });
  const [online, duplicate] = await Promise.all([read(request), read(request)]);
  assert.equal(online.status, "ok");
  assert.deepEqual(online, duplicate);
  assert.deepEqual(observed, [["POST", "/batch", undefined, { visited: ["local"], left: 0 }]]);
  await stop();
  const offline = await read(request);
  assert.equal(offline.stale, true);
  assert.equal(offline.value.via, "kept");
  assert.deepEqual(offline.evidence, online.evidence);
  assert.equal((await read(ref)).from, "local");
  assert.equal((await read({ ref: digest(Uint8Array.of(11)) })).status, "unavailable");
  await start(port);
  assert.deepEqual(await read(request), online);
  assert.equal(observed.length, 2);
  for (const endpoint of ["http://remote.invalid/batch", "https://alice@example.test/", "https://peer.test/q?a=b"]) {
    assert.throws(() => orderedHttp({ id: "other", endpoint }));
  }
});

test("a memory hit never reopens disk or grants a later scope access", async () => {
  let enabled = true, reads = 0;
  const peer = endpoint("peer", "ok");
  const cache = { get() { reads++; }, set() { throw Error("quota"); } };
  const read = reader([peer], { cache, authorize: row => enabled || !row.object });
  const first = await read(ref);
  assert.equal(first.from, "peer");
  first.value.data = "changed";
  first.evidence.file.label = "other";
  const before = reads;
  const warm = await read(ref);
  assert.equal(warm.from, "local");
  assert.equal(warm.value.data, "shared drawing");
  assert.equal(warm.evidence.file.label, "kept");
  assert.equal(reads, before);
  assert.equal(peer.calls(), 1);
  enabled = false;
  assert.equal((await read(ref)).status, "denied-by-classification");
  assert.equal((await reader([], { cache })(ref)).status, "not-held");
});

test("an oversized extracted pack member stays available for streaming without a scalar fetch", async () => {
  const { MAX_ANSWER } = await import("../player/graph-read.mjs");
  const cache = new Map(), shared = orderedCache(cache, "profile-1", policy);
  const content = new Uint8Array(MAX_ANSWER + 1);
  const large = { ...file, size: content.length, hash: digest(content) };
  const id = descriptor(large);
  await shared.set(large.hash, content);
  await shared.set(id, { file: large });
  const peer = endpoint("home", "ok");
  const read = reader([peer], { cache });
  for (const key of [large.hash, id]) assert.deepEqual(await read({ ref: key }), { status: "result_too_large" });
  assert.equal(peer.calls(), 0);
  assert.deepEqual(await shared.get(large.hash), content);
});
