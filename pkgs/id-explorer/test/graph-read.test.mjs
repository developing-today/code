// graph.get: exact bytes, checked and kept once, and nothing asked in a replay.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { createLocalRunStore, localGraphFields, localReplayBundle, resolveGraphRead } from "../player/replay-viewer.mjs";
import { canDeliverGraph, createGraphReader, httpUpstream, MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { canonicalRunJson, exportRunJson, reimportRunBundle, RunSession, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

const utf8 = new TextEncoder();
const bytes = utf8.encode("a small red hat"), ref = digest(bytes);
const file = { kind: "file", format: "text", label: "hat", hash: ref, size: bytes.length, sources: [] };
const objectId = descriptor(file);
const name = "u-" + "a".repeat(64) + "/art/hat";

function memory() {
  const map = new Map();
  return { map, get: async key => map.get(key), set: async (key, value) => void map.set(key, value), delete: async key => void map.delete(key) };
}
function upstream(overrides = {}) {
  const calls = [];
  const held = { [ref]: bytes, [objectId]: bytes };
  return {
    calls,
    object: async key => { calls.push("object"); return held[key] ?? null; },
    describe: async key => { calls.push("describe"); return key === objectId ? file : null; },
    name: async (key, version) => {
      calls.push("name");
      return key === name ? { target: objectId, version: version ?? "1.0", via: version ? "version" : "newest" } : null;
    },
    ...overrides,
  };
}
const reader = (upstreams, objects) => createGraphReader({ digest, descriptor, objects, upstreams });
const refused = code => error => error.code === code;

test("a hash, an object ID and a name all answer with the exact content hash", async () => {
  const read = reader([upstream()], memory());
  const plain = { ref, size: bytes.length, encoding: "utf8", data: "a small red hat" };
  assert.deepEqual(await read({ ref }), plain);
  assert.deepEqual(await read({ ref: objectId }), plain);
  assert.deepEqual(await read({ name }), { ...plain, name, version: "1.0", via: "newest" });
  assert.deepEqual(await read({ name, version: "1.0" }), { ...plain, name, version: "1.0", via: "version" });
});

test("a second read, by hash or object ID, is local even with every upstream gone", async () => {
  const objects = memory(), online = upstream();
  await reader([online], objects)({ ref: objectId });
  const offline = reader([], objects);
  assert.equal((await offline({ ref })).data, "a small red hat");
  assert.equal((await offline({ ref: objectId })).ref, ref);
  await assert.rejects(offline({ ref: digest(utf8.encode("other")) }), refused("not_found"));
});

test("wrong bytes are refused, never kept, and the next upstream is tried", async () => {
  const objects = memory(), forged = utf8.encode("a forged hat");
  const liar = upstream({ object: async () => forged });
  await assert.rejects(reader([liar], objects)({ ref }), refused("bad_content"));
  // A matching description of other bytes does not help a forger either.
  await assert.rejects(reader([liar], objects)({ ref: objectId }), refused("bad_content"));
  assert.equal(objects.map.size, 0);
  assert.equal((await reader([liar, upstream()], objects)({ ref })).data, "a small red hat");
});

test("offline, a name keeps its last known meaning and says so", async () => {
  const objects = memory();
  await reader([upstream()], objects)({ name });
  const gone = Object.assign(Error("offline"), { code: "unavailable" });
  const down = upstream({ name: async () => { throw gone; }, object: async () => { throw gone; } });
  for (const upstreams of [[], [down]]) {
    const value = await reader(upstreams, objects)({ name });
    assert.deepEqual([value.ref, value.version, value.via], [ref, "1.0", "kept"]);
  }
  await assert.rejects(reader([down], objects)({ name, version: "2" }), refused("unavailable"));
  // An online peer miss neither confirms absence nor retires the offline copy.
  await assert.rejects(reader([upstream({ name: async () => null })], objects)({ name }), refused("unavailable"));
  assert.equal((await reader([], objects)({ name })).via, "kept");
});

test("a damaged local copy is replaced", async () => {
  const objects = memory();
  objects.map.set(ref, utf8.encode("bit rot"));
  assert.equal((await reader([upstream()], objects)({ ref })).data, "a small red hat");
  assert.deepEqual(objects.map.get(ref), bytes);
});

test("simultaneous reads share one download, and a broken local store is survivable", async () => {
  const one = upstream(), broken = { get: async () => { throw Error("blocked"); }, set: async () => { throw Error("full"); }, delete: async () => {} };
  const read = reader([one], broken);
  await Promise.all([read({ ref }), read({ ref }), read({ ref })]);
  assert.deepEqual(one.calls, ["object"]);
});

test("the largest binary and text answers fit in one host event", async () => {
  for (const big of [new Uint8Array(MAX_ANSWER).fill(255), new Uint8Array(MAX_ANSWER).fill(1), new Uint8Array(MAX_ANSWER).fill(97)]) {
    const key = digest(big);
    const value = await reader([upstream({ object: async () => big, name: async () => ({ target: key, version: "1.0", via: "newest" }) })])({ name: "x".repeat(512) });
    assert.ok(utf8.encode(JSON.stringify({ cap: "result", id: "r".repeat(64), ok: true, value })).length <= 65536);
    const back = value.encoding === "utf8" ? utf8.encode(value.data) : Uint8Array.from(atob(value.data), c => c.charCodeAt(0));
    assert.deepEqual(back, big);
  }
  const over = new Uint8Array(MAX_ANSWER + 1);
  const http = httpUpstream("https://id.test/api", async () => new Response(over));
  await assert.rejects(reader([http])({ ref: digest(over) }), refused("result_too_large"));
});

test("only one exact reference or one name is a valid request", () => {
  for (const good of [{ ref }, { name }, { name, version: "2.1" }]) assert.equal(validGraphRequest(good), true);
  for (const bad of [null, [], {}, "x", { ref: "hat" }, { ref, name }, { ref, url: "https://x" }, { name: "" },
    { name, version: "latest" }, { name, version: 2 }, { name, via: "x" }]) assert.equal(validGraphRequest(bad), false);
});

// A guest that asks once and keeps the answer in its state.
function guest() {
  let state;
  const app = {
    reset() { state = { data: null }; },
    update() {},
    sendHostEvent(event) { if (event.cap === "result" && event.id === "hat") state = { data: event.ok ? event.value.data : event.value.error }; },
    wants: () => ({ requests: state.data === null ? [{ id: "hat", cap: "graph.get", args: { name } }] : [] }),
    snapshot: () => JSON.stringify(state),
    records: () => ({ ...state }),
  };
  app.reset();
  return app;
}

test("a recorded run replays the graph answer without asking the graph", async t => {
  const online = upstream(), app = guest();
  let now = 100;
  const run = new RunSession({ appId: "hats", guest: app, clock: () => now++, consent: { replicate: true } });
  run.start();
  const [call] = run.issueEffects(r => r.cap === "graph.get");
  assert.equal(call.waiting(), true);
  call.resolve(await reader([online])(call.request.args));
  assert.equal(call.waiting(), false);
  assert.equal(app.records().data, "a small red hat");
  run.end();
  const asked = online.calls.length;
  const { bundle } = reimportRunBundle(exportRunJson(run.exportBundle()));
  const answer = bundle.frames.find(f => f.payload.event?.cap === "result").payload.event.value;
  assert.equal(answer.ref, ref, "the run keeps the exact hash beside the name");
  t.mock.method(globalThis, "fetch", () => { throw Error("The replay used the network"); });
  const checked = await verifyRunTranscript(bundle, { createGuest: guest, requireEffects: true, yieldAsync: false, yieldStride: 1 });
  assert.equal(checked.ok, true, JSON.stringify(checked));
  assert.equal(online.calls.length, asked);
});

test("same bytes, version and name retain each delivered binding only in the owner's local run", async t => {
  const api = { canonicalRunJson, sha256HexSync };
  const objects = memory(), namespaceId = digest(utf8.encode("owner")), claimId = digest(utf8.encode("claim"));
  let owner = "local", now = 100;
  const store = createLocalRunStore({ idb: null, ownerId: () => owner });
  let current = { target: objectId, version: "1.0", seq: 3, created: 42, namespaceId, claimId };
  const online = reader([upstream({ name: async () => ({ ...current, unrelated: "ignore" }) })], objects);
  async function save(read, via) {
    const run = new RunSession({ appId: "hats", guest: guest(), clock: () => now++ });
    run.start();
    const [call] = run.issueEffects(r => r.cap === "graph.get");
    let binding;
    const answer = await read(call.request.args, row => { binding = row; });
    assert.deepEqual(answer, { ref, size: bytes.length, encoding: "utf8", data: "a small red hat", name, version: "1.0", via });
    assert.deepEqual(localGraphFields(run), {}, "reading alone must never journal a reply");
    assert.equal(canDeliverGraph([], call.request, [call.request], canonicalRunJson), false);
    resolveGraphRead(run, call, answer, binding, api);
    run.end();
    const bundle = run.exportBundle(), fields = localGraphFields(run);
    assert.equal(fields.graphBindings.length, 1);
    assert.deepEqual(fields.graphBindings[0].binding, { ...current, via });
    assert.doesNotMatch(exportRunJson(bundle), /graphBindings|claimId|namespaceId|unrelated/);
    assert.equal((await store.putRun({ runId: run.runId, ...bundle, ...fields })).stored, true);
    return run.runId;
  }
  const first = await save(online, "newest");
  current = { ...current, seq: 4 };
  await save(online, "newest");
  current = { ...current, target: ref, seq: 5 };
  await save(online, "newest");
  t.mock.method(globalThis, "fetch", () => assert.fail("network on replay"));
  await save(reader([], objects), "kept");
  const record = await store.getRun(first);
  assert.deepEqual([record.graphBindings[0].binding.seq, record.graphBindings[0].binding.target], [3, objectId]);
  const bundle = localReplayBundle(record, api);
  assert.deepEqual(Object.keys(bundle).sort(), ["format", "frames", "header", "summary"]);
  assert.deepEqual(bundle, localReplayBundle({ ...record, graphBindings: undefined }, api));
  assert.doesNotMatch(exportRunJson(bundle), /graphBindings|claimId|namespaceId|unrelated/);
  const replay = await verifyRunTranscript(bundle,
    { createGuest: guest, requireEffects: true, yieldAsync: false, yieldStride: 1 });
  assert.equal(replay.ok, true, JSON.stringify(replay));
  for (const alter of [
    r => r.graphBindings[0].binding.seq++, r => { r.graphBindings[0].binding.target = ref; },
    r => r.graphBindings.push(r.graphBindings[0]), r => r.graphBindings.pop(),
    r => { r.frames.find(f => f.payload.effect?.op === "issue").payload.effect.request.args.version = "1"; },
    r => { r.frames.find(f => f.payload.effect?.op === "resolve").payload.event.value.data = "changed"; },
  ]) {
    const corrupt = structuredClone(record);
    alter(corrupt);
    assert.throws(() => localReplayBundle(corrupt, api), /saved graph binding/);
  }
  owner = "other";
  assert.equal(await store.getRun(first), null);
});

test("only checked named results can supply private evidence, including a historical offline hit", async () => {
  const objects = memory(), seen = [], note = row => seen.push(row);
  const args = { name, version: "1" };
  for (const bad of [{ seq: -1 }, { version: "2" }, { claimId: "x" }, { created: "0" }]) {
    const peer = upstream({ name: async () => ({ target: objectId, version: "1.0", ...bad }) });
    await assert.rejects(reader([peer], objects)(args, note), refused("bad_content"));
    assert.equal(objects.map.size, 0);
  }
  const invalid = upstream({ object: async () => utf8.encode("other") });
  await assert.rejects(reader([invalid], objects)(args, note), refused("bad_content"));
  await reader([upstream()], objects)({ ref }, note);
  assert.deepEqual(seen, []);
  objects.map.set("name:" + name + "@1", { binding: { target: ref, version: "1.0" } });
  await reader([], objects)(args, note);
  assert.deepEqual(seen, [{ target: ref, version: "1.0", via: "kept" }]);
});

test("old and new name refusals replay exactly without a live lookup", async t => {
  t.mock.method(globalThis, "fetch", () => assert.fail("network on replay"));
  for (const code of ["not_found", "unavailable"]) {
    const app = guest();
    let now = 100;
    const run = new RunSession({ appId: "hats", guest: app, clock: () => now++, consent: { replicate: true } });
    run.start();
    const [call] = run.issueEffects(r => r.cap === "graph.get");
    if (code === "not_found") call.reject({ error: code }); // pre-existing recorded refusal
    else await reader([], memory())(call.request.args).then(() => assert.fail("cold offline hit"),
      error => call.reject({ error: error.code }));
    run.end();
    const { bundle } = reimportRunBundle(exportRunJson(run.exportBundle()));
    const event = bundle.frames.find(f => f.payload.event?.cap === "result").payload.event;
    assert.deepEqual(event, { cap: "result", id: "hat", ok: false, value: { error: code } });
    const replay = guest();
    const checked = await verifyRunTranscript(bundle, { createGuest: () => replay, requireEffects: true, yieldAsync: false });
    assert.equal(checked.ok, true, JSON.stringify(checked));
    assert.equal(replay.records().data, code);
  }
  assert.equal(fetch.mock.callCount(), 0);
});

test("a restart retires an unanswered call", () => {
  const run = new RunSession({ appId: "hats", guest: guest(), clock: () => 1 });
  run.start();
  const [call] = run.issueEffects(r => r.cap === "graph.get");
  run.restart({});
  assert.equal(call.waiting(), false);
});

test("the player answers graph.get only for apps that declare it", () => {
  const player = readFileSync(new URL("../player/player.mjs", import.meta.url), "utf8");
  assert.match(player, /permissions\?\.includes\("graph\.get"\)\) readGraph\(\)/);
});

test("the scalar bound applies to warm content, descriptors and offline names", async () => {
  const big = new Uint8Array(MAX_ANSWER + 1), hash = digest(big);
  const row = { ...file, size: big.length, hash }, target = descriptor(row);
  const held = memory();
  held.map.set(hash, big);
  held.map.set(target, { file: row });
  held.map.set("name:" + name + "@", { binding: { target, version: "2.0" } });
  const read = reader([], held);
  for (const args of [{ ref: hash }, { ref: target }, { name }])
    await assert.rejects(read(args), refused("result_too_large"));
});

test("a descriptor must agree with the byte count both online and offline", async () => {
  const held = memory();
  assert.throws(() => descriptor({ ...file, size: String(bytes.length) }), /Invalid content size/);
  for (const size of [0, bytes.length + 1]) {
    const row = { ...file, size }, target = descriptor(row);
    const remote = upstream({ object: async () => bytes, describe: async () => row });
    await assert.rejects(reader([remote], held)({ ref: target }), refused("bad_content"));
    assert.equal(held.map.has(target), false);
    held.map.set(ref, bytes);
    held.map.set(target, { file: row });
    await assert.rejects(reader([], held)({ ref: target }), refused("bad_content"));
    assert.equal((await reader([], held)({ ref })).size, bytes.length);
  }
});

test("queued graph answers require the same request and a current permission", () => {
  const request = { cap: "graph.get", id: "r", args: { ref } };
  const ready = (rows, grants = ["graph.get"]) => canDeliverGraph(grants, request, rows, canonicalRunJson);
  assert.equal(ready([{ id: "r", args: { ref }, cap: "graph.get" }]), true);
  assert.equal(ready([]), false);
  assert.equal(ready([request], []), false);
  assert.equal(ready([{ ...request, args: { ref: objectId } }]), false);
  assert.equal(ready([{ ...request, cap: "other" }]), false);
});

test("kept hash, descriptor and offline alias use the same scalar limit without evicting large files", async () => {
  const objects = memory(), online = upstream();
  const small = new Uint8Array(MAX_ANSWER).fill(127), large = new Uint8Array(MAX_ANSWER + 1).fill(128);
  const big = { ...file, hash: digest(large), size: large.length };
  const id = descriptor(big);
  objects.map.set(digest(small), small);
  objects.map.set(big.hash, large);
  objects.map.set(id, { file: big });
  objects.map.set("name:" + name + "@", { binding: { target: id, version: "1.0" } });
  const get = reader([online], objects);
  await assert.rejects(get({ ref: big.hash }), refused("result_too_large"));
  await assert.rejects(get({ ref: id }), refused("result_too_large"));
  await assert.rejects(reader([], objects)({ name }), refused("result_too_large"));
  const wrong = { ...big, size: 4 };
  objects.map.set(descriptor(wrong), { file: wrong });
  await assert.rejects(get({ ref: descriptor(wrong) }), refused("result_too_large"));
  assert.equal((await get({ ref: digest(small) })).size, MAX_ANSWER);
  assert.equal(objects.map.get(big.hash), large);
  assert.deepEqual(online.calls, []);
});

test("a descriptor with the right digest and incorrect length cannot become a scalar hit", async () => {
  const bad = { ...file, size: bytes.length - 1 };
  const key = descriptor(bad), objects = memory();
  objects.map.set(key, { file: bad });
  objects.map.set(ref, bytes);
  await assert.rejects(reader([], objects)({ ref: key }), refused("bad_content"));
  const peer = upstream({ object: () => bytes, describe: () => bad });
  await assert.rejects(reader([peer], objects)({ ref: key }), refused("bad_content"));
});

test("concurrent callers join a named lookup, isolate versions and survive sync storage errors", async () => {
  const broken = () => { throw Error("storage unavailable"); };
  const one = upstream();
  const read = reader([one], { get: broken, set: broken, delete: broken });
  const values = await Promise.all([read({ name }), read({ name }), read({ name, version: "2" })]);
  assert.deepEqual(values.map(row => row.version), ["1.0", "1.0", "2"]);
  assert.deepEqual(one.calls, ["name", "name", "object", "describe"]);
});

test("a non-authoritative peer cannot erase the last known name or block the home lookup", async () => {
  const objects = memory(), home = upstream();
  const peer = httpUpstream("https://peer.test/graph/api",
    async () => Response.json({ error: "Unknown graph name" }, { status: 404 }));
  const read = reader([peer, home], objects);
  assert.equal((await read({ name })).ref, ref);
  assert.equal((await reader([], objects)({ name })).via, "kept");
  await assert.rejects(reader([peer], objects)({ name }), refused("unavailable"));
  assert.equal((await reader([], objects)({ name })).ref, ref);
});

test("an ordinary peer's not_found cannot end the search, even for a pinned version", async () => {
  const peer = upstream({ name: async () => { throw Object.assign(Error("missing"), { code: "not_found" }); } });
  const args = { name, version: "2" };
  await assert.rejects(reader([peer])(args), refused("unavailable"));
  assert.equal((await reader([peer, upstream()])(args)).version, "2");
});

test("missing target bytes are unavailable by name even when joined to an exact request", async () => {
  const objects = memory();
  let downloads = 0;
  const peer = upstream({ object: async () => {
    downloads++;
    await new Promise(resolve => setImmediate(resolve));
    return null;
  } });
  const read = reader([peer], objects);
  await Promise.all([
    assert.rejects(read({ ref: objectId }), refused("not_found")),
    assert.rejects(read({ name }), refused("unavailable")),
  ]);
  assert.equal(downloads, 1);
  await assert.rejects(reader([], objects)({ name }), refused("unavailable"));
  await reader([upstream()], objects)({ ref: objectId });
  assert.equal((await reader([], objects)({ name })).via, "kept");
});

test("descriptor and alias metadata have bounded streamed bodies", async () => {
  const body = " ".repeat(65000);
  const huge = httpUpstream("https://peer.test/api", async () => new Response(body));
  await assert.rejects(huge.describe(objectId), refused("result_too_large"));
  await assert.rejects(huge.name(name), refused("result_too_large"));
});

test("oracle: a stalled HTTP body releases the joined read and the next peer supplies verified bytes",
  { timeout: 5000 }, async () => {
    const objects = memory(), home = upstream();
    let calls = 0, cancelled = 0;
    const slow = httpUpstream("https://slow.test/api", async (_, { signal }) => {
      calls++;
      return new Response(new ReadableStream({ start(controller) {
        controller.enqueue(bytes.subarray(0, 1));
        signal.addEventListener("abort", () => { cancelled++; controller.error(signal.reason); });
      } }));
    });
    const read = createGraphReader({ digest, descriptor, objects, upstreams: [slow, home], hopMs: 40 });
    const answers = await Promise.all([read({ ref }), read({ ref })]);
    assert.deepEqual(answers.map(a => a.data), ["a small red hat", "a small red hat"]);
    assert.deepEqual([calls, cancelled, home.calls], [1, 1, ["object"]]);
    assert.deepEqual(objects.map.get(ref), bytes);
  });

test("oracle: timeout is unavailable, never a negative or a late binding change", { timeout: 5000 }, async () => {
  const objects = memory();
  await reader([upstream()], objects)({ name });
  let finish, lease;
  const slow = upstream({ name: (_, __, signal) => {
    lease = signal;
    return new Promise(resolve => { finish = resolve; });
  } });
  const read = createGraphReader({ digest, descriptor, objects, upstreams: [slow], hopMs: 40 });
  assert.equal((await read({ name })).via, "kept");
  assert.equal(lease.aborted, true);
  finish({ target: ref, version: "9.9" });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal((await reader([], objects)({ name })).version, "1.0");
  await assert.rejects(read({ name, version: "2" }), refused("unavailable"));
});

test("oracle: a timed out lookup cannot start a late descriptor read or extend its peer budget",
  { timeout: 5000 }, async () => {
    const objects = memory(), next = upstream();
    let finish;
    const slow = upstream({ object: () => new Promise(resolve => { finish = resolve; }) });
    const read = createGraphReader({ digest, descriptor, objects, upstreams: [slow, next],
      hopMs: 1200, timeoutMs: 40 });
    await assert.rejects(read({ ref: objectId }), refused("unavailable"));
    finish(bytes);
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual([slow.calls, next.calls, objects.map.size], [[], [], 0]);
  });

test("oracle: only a bounded snapshot of the host's peers may be queried", async () => {
  const peers = [], later = upstream(), read = reader(peers);
  peers.push(later);
  await assert.rejects(read({ ref }), refused("not_found"));
  assert.deepEqual(later.calls, []);
  for (const options of [{ upstreams: Array(17).fill(later) }, { hopMs: -1 }, { timeoutMs: 30001 }])
    assert.throws(() => createGraphReader({ digest, descriptor, upstreams: [], ...options }), RangeError);
});
