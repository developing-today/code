// Fleet integration proof. This test requires the staged owned player and
// deliberately has no synthetic module fallback or public network route.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { loadBatch, serveBatch } from "../graph/batch.mjs";
import { cacheMembership, createCacheSummary } from "../graph/cache-summary.mjs";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";

const encode = s => new TextEncoder().encode(s);
const decode = bytes => new TextDecoder("utf-8", { fatal: true }).decode(bytes);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const policy = "owned-checklist";
const authorize = () => true;
const budget = { maxObjectBytes: 24 << 20, bandwidthBytes: 32 << 20,
  outputBytes: 32 << 20, inFlightBytes: 32 << 20, effects: 128 };

function catalogPin(bytes) {
  const rows = JSON.parse(decode(bytes)).filter(row => row.id === "checklist");
  assert.equal(rows.length, 1);
  return rows[0].wasmSha256;
}

function resource(label, bytes, format = "bytes") {
  const file = { kind: "file", format, label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { file, object: descriptor(file), bytes };
}

async function moduleResource(bytes) {
  const nodes = new Map(), chunks = new Map();
  const store = {
    putNode(id, file, data) { nodes.set(id, data); },
    getNode: id => nodes.get(id),
    putChunk(hash, data) { chunks.set(hash, data); },
    getChunk: hash => chunks.get(hash),
    getFragment: (hash, offset, n) => chunks.get(hash).slice(offset, offset + n),
  };
  const { id: object, file, count } = await storeChunkedObject([bytes], store, { maxBytes: budget.maxObjectBytes });
  const pull = createPullSource({ authorize: id => id === object, lookup: () => ({ file, store }),
    maxObjectBytes: budget.maxObjectBytes });
  return { object, file, count, pull };
}

async function owned() {
  const root = process.env.ID_OWNED_PLAYER;
  assert.ok(root, "ID_OWNED_PLAYER must point to the staged player containing catalog.json and apps/");
  const catalog = resource("catalog.json", new Uint8Array(await readFile(join(root, "catalog.json"))), "json");
  const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
  const buildSha256 = catalogPin(catalog.bytes);
  assert.equal(sha(bytes), buildSha256, "refuse to sign a module outside the owned catalog");
  const wasm = await moduleResource(bytes);
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: "checklist", publisher: "id-ci",
    route: "first-party", buildSha256, approval: buildSha256, expires: Date.now() + 180_000,
    abi: "id.roc-web-wasm/v1", libraries: [],
    priv: { askedFor: [], canAskFor: [], noAdditional: true },
  });
  const signed = await crypto.subtle.sign("Ed25519", keys.privateKey, encode(record));
  const admission = resource("admission.json", encode(JSON.stringify({
    record, signature: Buffer.from(signed).toString("hex"),
  })), "json");
  const add = resource("first input", encode("add m1 Milk"), "text");
  const check = resource("next input", encode("check m1"), "text");
  const boot = [catalog, admission, wasm];
  const resources = [...boot, add, check];
  const item = (id, ref, priority) => ({ id, args: { ref }, priority });
  const bootItems = [...boot.map(({ object }, i) => item(["catalog", "admission", "wasm"][i], object, "boot")),
    item("duplicate", wasm.object, "boot")];
  const denied = digest(encode("out of scope"));
  // A low-priority row comes first on purpose. A FIFO implementation
  // cannot pass the first-frame barrier below.
  const items = [item("check", check.object, "prefetch"), item("restricted", denied, "soon"),
    item("add", add.object, "soon"), item("absent", digest(encode("not held")), "prefetch"), ...bootItems];
  const release = { kind: "release", id: digest(encode(JSON.stringify(boot.map(row => row.object)))) };
  const members = boot.map(row => row.file.hash);
  const scope = { session: "fixture", tier: "public", upstream: "edge" };
  const authority = {
    scope, entitled: peer => peer.tier === "public" && peer.upstream === "edge",
    classify: () => "public",
    resolveSet(set) { assert.deepEqual(set, release); return members; },
  };
  return { resources, items, bootItems, denied, check, wasm, release, members, authority,
    key: keys.publicKey, buildSha256 };
}

function transport(fixture, beforePrefetch) {
  const sends = [], reads = [];
  let moduleBytes = 0;
  async function send(body, signal) {
    sends.push(body);
    const held = body.summary ? await cacheMembership(body.summary, fixture.authority) : undefined;
    return serveBatch(body, {
      budget, signal, policy, authorize: item => item.args.ref !== fixture.denied, held,
      resolve({ ref }) {
        const row = fixture.resources.find(r => r.object === ref);
        return row ? { status: "ok", object: row.object, file: row.file, count: row.count } : { status: "not-held" };
      },
      async pull(query, signal) {
        const fragment = await fixture.wasm.pull(query, signal);
        if (query.kind === "manifest" && query.offset === 0) reads.push(fixture.wasm.file.hash);
        if (query.kind === "chunk") moduleBytes += fragment.bytes.length;
        return fragment;
      },
      async source({ object }) {
        const row = fixture.resources.find(r => r.object === object);
        assert.ok(row, "never read a denied or missing body");
        if (row === fixture.check && beforePrefetch) await beforePrefetch();
        reads.push(row.file.hash);
        return row.bytes;
      },
    });
  }
  return { sends, reads, send, get moduleBytes() { return moduleBytes; } };
}

function createWorker() {
  const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
  const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
  thread.on("message", data => adapter.onmessage({ data }));
  thread.on("error", error => adapter.onerror(error));
  return adapter;
}

function payload(rows, id) {
  const row = rows.find(x => x.id === id);
  assert.equal(row.status, "ok");
  assert.equal(descriptor(row.file), row.object);
  assert.equal(row.file.hash, digest(row.bytes));
  assert.equal(row.file.size, row.bytes.length);
  return row.bytes;
}

// Never substitute the source module, record or catalog at launch. Only
// delivered rows and the trusted out-of-band issuer key can open a worker.
async function launch(rows, authority, actions, replay) {
  const bytes = payload(rows, "wasm");
  assert.equal(catalogPin(payload(rows, "catalog")), sha(bytes));
  const { record, signature } = JSON.parse(decode(payload(rows, "admission")));
  const outcome = await runIsolated({ bytes, record, signature: new Uint8Array(Buffer.from(signature, "hex")),
    seed: 13n, actions, replay }, {
    authority, status: () => "active", createWorker,
    budget: { source: "owned-batch-proof", timeMs: 15_000 },
  });
  assert.equal(outcome.ok, true, outcome.reason);
  assert.ok(outcome.metering.fuel > 0 && outcome.metering.memoryBytes > 0);
  assert.equal(outcome.metering.bandwidthBytes, 0);
  return outcome;
}

const firstFrame = [{ op: "view" }, { op: "records" }, { op: "snapshot" }];
const load = options => loadBatch({ policy, authorize, budget, ...options });

test("oracle: catalog-pinned Checklist renders from one batch before prefetch and replays offline", async t => {
  const fixture = await owned();
  const { key, items, resources } = fixture;
  const store = new Map(), delivered = [];
  let start, unblock;
  const barrier = new Promise(resolve => { unblock = resolve; });
  const timer = setTimeout(() => unblock(), 30_000);
  const wire = transport(fixture, async () => {
    await barrier;
    assert.ok(start, "prefetch completed before Checklist produced a frame");
  });
  let batch;
  try {
    batch = await load({
      items, send: wire.send, store,
      onItem(row) { delivered.push(row.id); },
      async onBoot(rows) {
        assert.equal(start, undefined);
        assert.deepEqual(delivered.slice().sort(), ["admission", "catalog", "duplicate", "wasm"]);
        assert.ok(!store.has(fixture.check.file.hash));
        start = await launch(rows, key, firstFrame);
        assert.ok(start.results[0].length > 0 && start.results[2].length > 0);
        assert.ok(Array.isArray(JSON.parse(start.results[1]).tasks));
        unblock();
      },
    });
  } finally {
    clearTimeout(timer);
    unblock();
  }
  assert.ok(start);
  assert.equal(wire.sends.length, 1);
  assert.equal(batch.metering.requests, 1);
  assert.deepEqual(delivered.slice(4, 6).sort(), ["add", "restricted"]);
  assert.deepEqual(delivered.slice(6).sort(), ["absent", "check"]);
  assert.deepEqual(wire.reads.slice().sort(), resources.map(r => r.file.hash).sort());
  assert.equal(wire.moduleBytes, fixture.wasm.file.size);
  assert.equal(batch.metering.dataBytes, resources.reduce((n, r) => n + r.file.size, 0));
  assert.equal(batch.journal.length, items.length);
  for (const { id, args } of items) {
    const event = batch.journal.find(x => x.id === id);
    assert.deepEqual(event.args, args);
    const expected = id === "absent" ? "not-held" : id === "restricted" ? "denied-by-classification" : "ok";
    assert.equal(event.status, expected);
    assert.equal(event.policy, policy);
    assert.equal(batch.items.find(x => x.id === id).status, expected);
    if (expected === "ok") {
      assert.equal(event.object, args.ref);
      assert.equal(event.hash, digest(payload(batch.items, id)));
      assert.equal(event.determinism, "deterministic");
      assert.equal(event.binding, null);
      if (id === "wasm" || id === "duplicate") assert.equal(event.count, fixture.wasm.count);
    } else {
      assert.equal(Object.hasOwn(event, "hash"), false);
      assert.equal(Object.hasOwn(event, "file"), false);
    }
  }

  // The inputs carried in both lower-priority rows must be usable by
  // the real app. Restore the first-frame snapshot in a fresh worker.
  const actions = [{ op: "restore", text: start.results[2] },
    { op: "input", participant: 1, text: decode(payload(batch.items, "add")) }, { op: "records" },
    { op: "touch", participant: 1, text: decode(payload(batch.items, "check")) }, { op: "records" }];
  const run = await launch(batch.items, key, actions);
  for (const [index, done] of [false, true].entries()) {
    assert.ok(JSON.parse(run.results[index]).tasks.some(task =>
      task.id === "m1" && task.text === "Milk" && task.done === done));
  }

  let calls = 0;
  const replay = await load({ items, replay: batch.journal, store, send() { ++calls; throw Error("offline"); } });
  assert.equal(calls, 0);
  assert.deepEqual(replay.journal, batch.journal);
  assert.deepEqual((await launch(replay.items, key, firstFrame, start.events)).results, start.results);
  assert.deepEqual((await launch(replay.items, key, actions, run.events)).results, run.results);
  t.diagnostic(JSON.stringify({ buildSha256: fixture.buildSha256, items: batch.items.length,
    transfers: wire.reads.length, requests: wire.sends.length, bytes: batch.metering.dataBytes,
    frameFuel: start.metering.fuel, moduleBytes: wire.moduleBytes, chunks: fixture.wasm.count,
    offlineCalls: calls, delivered }));
});

// Keep actual verified client bytes for every inserted hash. Vary the
// disjoint inventory deterministically until the unmodified Bloom reader
// reports the real module as present. No false declarations or fake hits.
async function collision({ wasm, authority, members }) {
  for (let attempt = 0; attempt < 2048; ++attempt) {
    const store = new Map();
    for (let i = 0; i < 65; ++i) {
      const bytes = encode("held-" + attempt + "-" + i);
      store.set(digest(bytes), bytes);
    }
    const summary = await createCacheSummary({ ...authority, held: [...store.keys()] });
    const held = await cacheMembership(summary, authority);
    if (!held(wasm.file.hash) || members.some(hash => hash !== wasm.file.hash && held(hash))) continue;
    assert.ok(!store.has(wasm.file.hash));
    return { store, summary };
  }
  assert.fail("no Bloom collision found for the owned module within the fixed search bound");
}

test("oracle: one Bloom delta restores the exact approved module, then one release declaration omits all boot bytes", async t => {
  const fixture = await owned();
  const { key, bootItems: items, authority, release, members, wasm } = fixture;
  const { store, summary } = await collision(fixture);
  const wire = transport(fixture);
  let cold;
  const repaired = await load({ items, store, summary, send: wire.send,
    async onBoot(rows) {
      assert.equal(wire.sends.length, 2, "a false hit must never reach launch");
      assert.equal(cold, undefined);
      cold = await launch(rows, key, firstFrame);
    },
  });
  assert.ok(cold);
  assert.equal(repaired.metering.requests, 2);
  assert.equal(wire.sends.length, 2);
  assert.equal(repaired.metering.deltaItems, 1);
  assert.equal(wire.sends[1].delta, true);
  assert.deepEqual(wire.sends[1].items.map(x => x.args.ref), [wasm.object]);
  assert.deepEqual(wire.reads.slice().sort(), members.slice().sort());
  assert.equal(wire.moduleBytes, wasm.file.size);
  for (const hash of members) assert.equal(digest(store.get(hash)), hash);

  let resolutions = 0;
  const warm = transport({ ...fixture, authority: { ...authority, resolveSet(set) {
    ++resolutions;
    return authority.resolveSet(set);
  } } });
  const declaration = await createCacheSummary({ ...authority, held: members, sets: [release] });
  let restored;
  const cached = await load({ items, store, summary: declaration, send: warm.send,
    async onBoot(rows) { restored = await launch(rows, key, firstFrame); },
  });
  assert.equal(resolutions, 1);
  assert.equal(warm.sends.length, 1);
  assert.deepEqual(warm.reads, []);
  assert.equal(cached.metering.cacheHits, members.length);
  assert.equal(cached.metering.dataBytes, 0);
  assert.deepEqual(restored.results, cold.results);
  assert.deepEqual(cached.journal, repaired.journal);
  t.diagnostic(JSON.stringify({ moduleBytes: wasm.file.size, falseHitRequests: repaired.metering.requests,
    deltaItems: wire.sends[1].items.length, releaseSummaryBytes: declaration.length,
    warmRequests: warm.sends.length, warmPayloadBytes: cached.metering.dataBytes }));
});
