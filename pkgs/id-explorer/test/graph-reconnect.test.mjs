import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { deserialize, serialize } from "node:v8";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { digest } from "../graph/pack.mjs";
import { partialStore } from "../graph/partial.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { drainReconnect, queueReconnect, receiveUpload, reconnectCheckpoints,
  serveReconnectBatch } from "../graph/reconnect.mjs";
import { progressInternal, serveProgress } from "../src/progress.mjs";
import { newRunSpan } from "../player/run-trace.mjs";
import { runMeterStore } from "../src/run-meter-store.mjs";
import { catalogDb } from "./catalog-db.mjs";

const owner = "u-" + "a".repeat(64);
const common = { owner, account: () => owner, policy: "private", job: "device-a-1",
  maxObjectBytes: 1 << 20, authorize: () => true, report: assert.fail };
const utf8 = new TextEncoder();
const interrupted = () => { throw Object.assign(new Error("Disconnected"), { code: "interrupted" }); };
async function stage(store, bytes) {
  const { id, file } = await storeChunkedObject([bytes], partialStore(store), { maxBytes: common.maxObjectBytes });
  return { object: id, file, base: null };
}

// Fresh connections and fresh hosts after every drop. Only the checkpoint and
// the two private stores survive. No JS object retains the transfer cursor.
function disk(t) {
  const dir = mkdtempSync(join(tmpdir(), "id-reconnect-"));
  let db;
  t.after(() => { db?.close(); rmSync(dir, { recursive: true, force: true }); });
  return () => {
    db?.close();
    db = new DatabaseSync(join(dir, "private.db"));
    db.exec("CREATE TABLE IF NOT EXISTS parts (side TEXT, key TEXT, value BLOB, PRIMARY KEY(side, key))");
    const store = side => ({
      get(key) {
        const row = db.prepare("SELECT value FROM parts WHERE side=? AND key=?").get(side, key);
        if (row) return deserialize(row.value);
      },
      set(key, value) {
        db.prepare("INSERT OR REPLACE INTO parts VALUES (?, ?, ?)").run(side, key, serialize(value));
      },
      snapshot() {
        return db.prepare("SELECT key,value FROM parts WHERE side=? ORDER BY key").all(side)
          .map(({ key, value }) => [key, deserialize(value)]);
      },
    });
    const checkpoints = reconnectCheckpoints({
      exec(sql, ...args) {
        const rows = db.prepare(sql).all(...args);
        return { toArray: () => rows };
      },
    });
    return { checkpoints, local: store("client"), upstream: store("server") };
  };
}

// Use the same authenticated SQLite service and replay shape as progress.test.
function progress(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const state = { storage, id: "player-progress-v1-" + owner };
  return async command => {
    const request = new Request("https://progress.internal" + progressInternal, {
      method: "POST", headers: { "x-progress-owner": owner },
      body: JSON.stringify({ owner, app: "asteroids", version: "0.1.0", ...command }),
    });
    const response = await serveProgress(state, { idFromName: name => name }, request, () => true);
    return { ok: response.ok, ...await response.json() };
  };
}

async function scenario(t, drops, reconnectTrace, networkMeter) {
  const actual = { push: 0, pull: 0 };
  async function count(direction, result) {
    const frame = await result;
    actual[direction] += frame.bytes.length;
    return frame;
  }
  const open = disk(t), save = progress(t);
  const initial = open();
  const payload = JSON.stringify({ state: "move|north|🍀" + "A".repeat(260000) + "B".repeat(160000),
    seed: "0123456789012345", order: [3, 1, 2, 0] });
  const write = await stage(initial.local, utf8.encode(payload));
  const first = await stage(initial.upstream, utf8.encode("first missing checkpoint"));
  const large = new Uint8Array(384 << 10).fill(83).fill(105, 256 << 10);
  const last = await stage(initial.upstream, large);
  const files = new Map([first, last].map(row => [row.object, row.file]));
  const incoming = [...files.keys()];
  const intent = { outgoing: [write], incoming };
  const queue = { ...common, store: initial.local, checkpoints: initial.checkpoints };
  await queueReconnect(queue, intent);
  await assert.rejects(queueReconnect(queue, intent), { code: "conflict" });
  const batches = [], commits = [], chunks = [], uploads = [];
  let failure;
  function fragment(direction, query) {
    if (query.kind !== "chunk") return;
    if (failure === direction && query.index === 1) interrupted();
    chunks.push([direction, query.object, query.index, query.offset, query.count]);
  }
  function restart() {
    const { local, upstream, checkpoints } = open();
    const server = {
      ...common, store: upstream, describe: id => files.get(id),
      async commit({ id, bytes, base }) {
        commits.push(id);
        assert.equal(digest(bytes), write.file.hash);
        return save({ op: "write", base, payload: new TextDecoder().decode(bytes) });
      },
    };
    const source = createPullSource({ authorize: id => files.has(id), maxObjectBytes: common.maxObjectBytes,
      lookup: id => ({ file: files.get(id), store: partialStore(upstream) }) });
    return {
      ...common, store: local, checkpoints, reconnectTrace, networkMeter,
      async upload(request, pull) {
        uploads.push(request.object);
        const ack = await receiveUpload(server, request, query => {
          fragment("upload", query);
          return count("push", pull(query));
        });
        if (failure === "ack") interrupted();
        return ack;
      },
      send(body) {
        batches.push(body.items.map(item => item.args.ref));
        return serveReconnectBatch(server, body);
      },
      pull(query) {
        fragment("download", query);
        return count("pull", source(query));
      },
    };
  }
  for (failure of drops) {
    await assert.rejects(drainReconnect(restart()), { code: "interrupted" });
    if (failure === "upload") assert.equal((await save({ op: "list" })).head, null);
    if (failure === "ack") assert.equal(batches.length, 0);
  }
  failure = null;
  const result = await drainReconnect(restart());
  assert.equal(result.received, 2);
  assert.equal(uploads.length, drops.length ? 3 : 1);
  assert.equal(commits.length, drops.length ? 2 : 1);
  assert.equal(new Set(commits).size, 1);
  assert.deepEqual(batches, drops.length ? [incoming, [last.object]] : [incoming]);
  assert.deepEqual(await drainReconnect({ ...restart(), upload: assert.fail, send: assert.fail, pull: assert.fail }), result);
  const history = await save({ op: "list" });
  assert.equal(history.history.length, 1);
  assert.deepEqual(result.heads, [history.head]);
  assert.equal((await save({ op: "read", id: history.head })).payload, payload);
  const { local, upstream } = open();
  assert.deepEqual(local.get(last.file.hash), large);
  assert.deepEqual(upstream.get(write.file.hash), utf8.encode(payload));
  return { result, history, chunks, local: local.snapshot(), upstream: upstream.snapshot(), actual };
}

test("reopening after partial upload, lost ack and partial catch-up yields identical state and fragment traffic", async t => {
  // Independent progress databases. Fix the two nondeterministic fields in
  // the real checkpoint graph so we can compare even revision IDs exactly.
  t.mock.method(Date, "now", () => 1700000000000);
  t.mock.method(crypto, "randomUUID", () => "00000000-0000-4000-8000-000000000001");
  const continuous = await scenario(t, []);
  const resumed = await scenario(t, ["upload", "ack", "download"]);
  assert.deepEqual(resumed, continuous);
});

async function small(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const host = { ...common, store: new Map(), checkpoints: reconnectCheckpoints(storage.sql) };
  const row = await stage(host.store, utf8.encode('{"state":"offline"}'));
  await queueReconnect(host, { outgoing: [row] });
  return { host, row };
}

test("switches, opt-out, foreign scopes and stale acknowledgements preserve the pending upload", async t => {
  const { host, row } = await small(t);
  host.upload = assert.fail;
  await assert.rejects(drainReconnect({ ...host, account: () => "someone-else" }), { code: "forbidden" });
  await assert.rejects(drainReconnect({ ...host, authorize: ({ direction }) => direction !== "upload" }),
    { code: "forbidden" });
  await assert.rejects(drainReconnect({ ...host, policy: "public" }), { code: "scope" });
  const server = { ...common, store: new Map(), commit: () => ({
    ok: false, head: row.object, history: [{ id: row.object }],
  }) };
  let retained;
  const query = { kind: "manifest", object: row.object, index: 0, offset: 0, count: 1 };
  host.upload = async (request, pull) => {
    retained = pull;
    await assert.rejects(receiveUpload(server, { ...request, owner: "else" }, pull), { code: "scope" });
    await assert.rejects(pull({ ...query, object: row.file.hash }), { code: "forbidden" });
    return receiveUpload(server, request, pull);
  };
  await assert.rejects(drainReconnect(host), { code: "acknowledgement" });
  await assert.rejects(retained(query), { code: "forbidden" });
  host.upload = () => ({ ok: true, id: row.file.hash, head: row.object });
  await assert.rejects(drainReconnect(host), { code: "acknowledgement" });
  server.commit = () => ({ ok: true, head: row.object, history: [{ id: row.object }] });
  host.upload = (request, pull) => receiveUpload(server, request, pull);
  assert.deepEqual(await drainReconnect(host), { heads: [row.object], received: 0 });
});

test("a mid-transfer account switch stops the next read and a corrupt upload quarantines the job", async t => {
  const { host } = await small(t);
  const reports = [];
  const server = { ...common, store: new Map(), report: row => reports.push(row), commit: assert.fail };
  let current = owner;
  host.account = () => current;
  host.upload = (request, pull) => receiveUpload(server, request, async query => {
    const frame = await pull(query);
    current = "another-account";
    return frame;
  });
  await assert.rejects(drainReconnect(host), { code: "forbidden" });
  current = owner;
  host.upload = (request, pull) => receiveUpload(server, request, async query => {
    const frame = await pull(query);
    if (query.kind === "chunk") frame.bytes[0] ^= 1;
    return frame;
  });
  await assert.rejects(drainReconnect(host), { code: "discrepancy" });
  assert.equal(reports.length, 1);
  assert.equal(reports[0].reason, "chunk");
  await assert.rejects(drainReconnect({ ...host, upload: assert.fail }), { code: "discrepancy" });
});

test("catch-up rechecks authority before exposing descriptors or pulling private data", async t => {
  const db = catalogDb();
  t.after(() => db.close());
  const { object, file } = await stage(new Map(), utf8.encode("a potentially private object"));
  let lookups = 0;
  const server = { ...common, describe() { lookups++; return file; }, authorize: () => false };
  const host = { ...common, store: new Map(), checkpoints: reconnectCheckpoints(db.sql), pull: assert.fail,
    send: body => serveReconnectBatch(server, body) };
  await queueReconnect(host, { incoming: [object] });
  await assert.rejects(drainReconnect(host), { code: "catchup" });
  assert.equal(lookups, 0);
  assert.equal(host.store.size, 0);
  let current = owner;
  host.account = () => current;
  server.authorize = () => true;
  server.describe = () => { current = "signed-out"; return file; };
  await assert.rejects(drainReconnect(host), { code: "catchup" });
  assert.equal(host.store.size, 0);
});

test("reconnect traces count delivered fragments, cache reuse and retries through a private meter", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const site = { component: "host", deployment: "a".repeat(64), instance: "b".repeat(64) };
  const parent = newRunSpan();
  const tags = { appId: "fixture", buildSha256: "c".repeat(64), variantHash: "d".repeat(64),
    cache: "cold", source: "reconnect-test" };
  let read = true;
  const options = { storage, tags, scope: "e".repeat(64),
    allowed: (action, _scope, _tags, origin) => action === "receipts" ? read :
      action !== "span" || origin.instance === site.instance };
  const writer = runMeterStore(options).writer(site);
  const requests = [];
  const result = await scenario(t, ["upload", "ack", "download"], { parent, observe: writer },
    { observe: row => requests.push(row) });
  assert.equal(requests.length, 2);
  assert.ok(requests.every(row => row.latencyMs >= 0));
  assert.doesNotMatch(JSON.stringify(requests), /raw-blake3|object|owner|scope|policy/);
  const reopened = runMeterStore(options);
  const { spans } = reopened.spans();
  assert.equal(spans.length, 8);
  assert.equal(new Set(spans.map(row => row.spanId)).size, spans.length);
  for (const row of spans) {
    assert.equal(row.stage, "sync");
    assert.equal(row.traceId, parent.traceId);
    assert.equal(row.parentSpanId, parent.spanId);
    assert.doesNotMatch(JSON.stringify(row), /private|device-a|move|content\/raw|account|progress|checkpoint/);
  }
  const [push, pull, batch] = ["push", "pull", "batch"].map(query =>
    reopened.stages(900000, { query }).series[0]);
  assert.equal(push.failed, 2);
  assert.equal(pull.failed, 1);
  assert.equal(batch.failed, 0);
  assert.equal(batch.totals.requests, 2);
  assert.ok(batch.totals.transferredBytes > 0);
  assert.equal(push.totals.transferredBytes, result.actual.push);
  assert.equal(pull.totals.transferredBytes, result.actual.pull);
  assert.ok(pull.totals.cacheHits > 0 && pull.totals.cacheBytes > 0);
  const finalPush = spans.filter(row => row.query === "push").at(-1);
  assert.equal(finalPush.transferredBytes, 0, "a retried acknowledgement reuses the complete upstream object");
  read = false;
  assert.throws(() => reopened.spans());
  assert.equal(reopened.stages(900000, { query: "pull" }).n, 3);
  t.diagnostic(JSON.stringify({ push: push.totals, pull: pull.totals, batch: batch.totals }));
});

test("observer failure and a malformed trace do not change checkpoint or fragment traffic", async t => {
  t.mock.method(Date, "now", () => 1700000000000);
  t.mock.method(crypto, "randomUUID", () => "00000000-0000-4000-8000-000000000001");
  const baseline = await scenario(t, []);
  for (const trace of [{ observe() { throw Error("sink down"); } },
    { observe: async () => { throw Error("sink down"); } },
    { parent: { traceId: "incorrect" }, observe: assert.fail }]) {
    assert.deepEqual(await scenario(t, [], trace), baseline);
  }
});
