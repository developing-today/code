import assert from "node:assert/strict";
import test from "node:test";
import { graphGetValue, loadBatch, recordGraphGet, serveBatch } from "../graph/batch.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createGraphReader } from "../player/graph-read.mjs";
import { RunSession, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";

const encode = value => new TextEncoder().encode(value);
const policy = "public-reader", authorize = () => true;
const name = "u-" + "a".repeat(64) + "/a/hat";
const item = (id, args, priority = "boot") => ({ id, args, priority });
const resource = (label, bytes = encode(label)) => {
  const file = { kind: "file", format: "bytes", label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { status: "ok", object: descriptor(file), file, bytes };
};
const hat = resource("hat"), alias = resource("red hat", hat.bytes);
const other = resource("portrait", Uint8Array.of(255, 1, 0)), last = resource("gloves");
const binding = { target: hat.object, version: "2.3", via: "newest", seq: 7 };
function resolve(args) {
  if (args.name === name) return { ...hat, binding };
  return [hat, alias, other, last].find(row => [row.file.hash, row.object].includes(args.ref))
    ?? { status: "not-held" };
}
const source = row => resolve({ ref: row.object }).bytes;
const server = { policy, authorize, resolve, source };
const send = body => serveBatch(body, server);
const load = (items, options = {}) => loadBatch({ policy, authorize, items, store: new Map(), send, ...options });

test("first-frame barrier, shared payload, distinct descriptors and immutable callback boundaries", async () => {
  const items = [item("last", { ref: last.object }, "prefetch"), item("soon", { ref: other.object }, "soon"),
    item("name", { name }), item("second", { name }), item("alias", { ref: alias.object }),
    item("hash", { ref: hat.file.hash })];
  const events = [], seen = [], store = new Map();
  const result = await load(items, {
    store,
    send: body => serveBatch(body, {
      ...server,
      resolve(args) { seen.push(args); return resolve(args); },
      source(row) { events.push(row.id); return source(row); },
    }),
    onItem(row) {
      assert.deepEqual(row.bytes, source(row));
      row.bytes.fill(0);
      row.file.label = "changed";
      if (row.binding) row.binding.target = last.object;
      row.args = {};
    },
    onBoot(rows) {
      events.push("started");
      rows[0].bytes.fill(0);
      rows[1].binding.seq = 9;
      assert.deepEqual(rows[1].bytes, hat.bytes);
    },
  });
  assert.deepEqual(events, ["name", "started", "soon", "last"]);
  assert.equal(result.metering.requests, 1);
  assert.equal(result.metering.dataBytes, hat.file.size + other.file.size + last.file.size);
  assert.equal(seen.filter(x => x.name === name).length, 1);
  assert.deepEqual(result.journal.map(r => r.id), items.map(r => r.id));
  assert.deepEqual(result.journal[3].binding, binding);
  assert.equal(result.journal[4].object, alias.object);
  assert.equal(result.journal[4].hash, hat.file.hash);
  assert.deepEqual(store.get(hat.file.hash), hat.bytes);
  assert.deepEqual(store.get(alias.object), { file: alias.file });
  assert.deepEqual(result.items[2].bytes, hat.bytes);
});

test("failed resolution, retraction, late denial and interrupted payloads stay per-item and opaque", async () => {
  const items = ["private", "missing", "retracted", "gone", "interrupted", "late", "ok"]
    .map(id => item(id, { name: id }));
  const seen = [];
  let revoked = false;
  const result = await load(items, {
    onBoot: () => assert.fail("failed boot set"),
    send: body => serveBatch(body, {
      ...server,
      authorize: row => row.id !== "private" && !(revoked && row.id === "late"),
      resolve({ name }) {
        seen.push(name);
        if (name === "gone") throw Error("private cause");
        if (name === "missing") return { ...hat, status: "authoritative-missing" };
        if (name === "retracted") return { ...hat, status: "retracted" };
        const row = resource(name);
        return { ...row, binding: { ...binding, target: row.object } };
      },
      async *source(row) {
        yield encode(row.id).slice(0, 2);
        if (row.id === "interrupted") throw Error("connection dropped");
        if (row.id === "late") revoked = true;
        if (row.id.length > 2) yield encode(row.id).slice(2);
      },
    }),
  });
  assert.ok(!seen.includes("private"));
  const statuses = ["denied-by-classification", "authoritative-missing", "retracted",
    "not-held", "not-held", "denied-by-classification", "ok"];
  assert.deepEqual(result.items.map(x => x.status), statuses);
  for (const [i, { id, args }] of items.slice(0, -1).entries()) {
    assert.deepEqual(result.items[i], { ...items[i], status: statuses[i] });
    assert.deepEqual(result.journal[i], { id, args, status: statuses[i], policy });
  }
  assert.deepEqual(result.items.at(-1).bytes, encode("ok"));
});

test("a moving name is never re-resolved during repair and no failed delta leaks its original binding", async () => {
  const items = [item("live", { name }), item("alias", { ref: alias.object })];
  const requests = [], lookups = [];
  const result = await load(items, {
    summary: Uint8Array.of(1),
    send(body) {
      requests.push(body);
      return serveBatch(body, {
        ...server, held(hash) { lookups.push(hash); return true; },
        authorize: () => !body.delta,
      });
    },
  });
  assert.deepEqual(lookups, [hat.file.hash]);
  assert.equal(requests.length, 2);
  assert.deepEqual(requests[1], { items: [item("live", { ref: hat.object })], policy, delta: true });
  assert.deepEqual(result.journal, items.map(({ id, args }) => ({
    id, args, status: "denied-by-classification", policy,
  })));
  await assert.rejects(serveBatch({ ...requests[1], policy: "other" }, server), { code: "policy" });
  await assert.rejects(serveBatch({ ...requests[1], items }, server), { code: "delta" });
});

test("corrupt bodies are isolated, manifest rewrites, budgets and unexpected omission fail closed", async () => {
  const items = [item("a", { ref: hat.object }), item("b", { ref: other.object })];
  const result = await load(items, {
    send: body => serveBatch(body, { ...server, source: row => row.id === "a" ? encode("bad") : source(row) }),
  });
  assert.equal(result.items[0].status, "not-held");
  assert.deepEqual(result.items[1].bytes, other.bytes);
  await assert.rejects(load(items, { budget: { effects: 1 } }), { code: "batch" });
  await assert.rejects(load(items, { budget: { outputBytes: 4 } }), { code: "outputBytes" });
  await assert.rejects(load(items, {
    send: body => serveBatch({ ...body, summary: Uint8Array.of(1) }, { ...server, held: () => true }),
  }), { code: "unexpected_omission" });
  await assert.rejects(load(items, {
    async send(body) {
      const raw = new Uint8Array(await (await send(body)).arrayBuffer());
      const length = new DataView(raw.buffer).getUint32(0);
      const text = new TextDecoder().decode(raw.subarray(4, length + 4));
      raw.set(encode(text.replace('"offset":0', '"offset":1')), 4);
      return new Response(raw);
    },
    onItem: () => assert.fail("untrusted manifest"),
  }), { code: "manifest" });
});

function guest(items) {
  let events = [];
  return {
    reset() { events = []; }, update() {},
    sendHostEvent(event) { if (event.cap === "result") events.push(event); },
    wants: () => ({ requests: items.slice(events.length).map(({ id, args }) => ({ id, args, cap: "graph.get" })) }),
    snapshot: () => JSON.stringify(events),
    records: () => ({ events: [...events] }),
  };
}

async function transcript(items, answers) {
  let now = 0;
  const run = new RunSession({ appId: "hats", guest: guest(items), clock: () => ++now, consent: { replicate: true } });
  run.start();
  const calls = run.issueEffects(request => request.cap === "graph.get");
  assert.equal(calls.length, items.length);
  for (const [i, value] of answers.entries()) {
    if (value) calls[i].resolve(value);
    else calls[i].reject({ error: "not_found" });
  }
  run.end();
  const bundle = run.exportBundle();
  const checked = await verifyRunTranscript(bundle, {
    createGuest: () => guest(items), requireEffects: true, yieldAsync: false, yieldStride: 1,
  });
  assert.equal(checked.ok, true, JSON.stringify(checked));
  return bundle.frames.filter(f => f.payload.event?.cap === "result").map(f => f.payload.event);
}

test("real individual graph.get calls and a batch have identical item journals and offline effect replay", async () => {
  const items = [item("binary", { ref: other.object }), item("named", { name }),
    item("unknown", { ref: digest(encode("absent")) })];
  const reader = createGraphReader({ digest, descriptor, objects: new Map(), upstreams: [{
    object: ref => resolve({ ref }).bytes, describe: ref => resolve({ ref }).file, name: () => binding,
  }] });
  const scalar = [], answers = [];
  for (const item of items) {
    let value;
    try { value = await reader(item.args); }
    catch (error) { assert.equal(error.code, "not_found"); }
    scalar.push(await recordGraphGet({ item, policy, result: resolve(item.args), value }));
    answers.push(value);
  }
  const store = new Map();
  const batch = await load(items, { store });
  assert.deepEqual(batch.journal, scalar);
  assert.equal(scalar[0].determinism, "deterministic");
  assert.equal(scalar[1].determinism, "live");
  assert.equal(scalar[2].status, "not-held");
  const offline = { store: { get: key => store.get(key) }, send: () => assert.fail("network on replay") };
  const expected = await transcript(items, answers);
  for (const replay of [scalar, batch.journal]) {
    const run = await load(items, { ...offline, replay });
    assert.equal(run.metering.requests, 0);
    const actual = await Promise.all(run.items.map(row => row.status === "ok" ? graphGetValue(row) : undefined));
    assert.deepEqual(await transcript(items, actual), expected);
  }
  await assert.rejects(load(items, { ...offline, replay: scalar, policy: "other" }), { code: "replay" });
  store.set(hat.file.hash, encode("bad"));
  await assert.rejects(load(items, { ...offline, replay: scalar,
    onItem: () => assert.fail("leaked a replay prefix") }), { code: "replay" });
});

test("oracle: only framed bytes and body read wait count towards throughput, never callback time", async t => {
  const items = [item("hat", { ref: hat.object })];
  const wire = new Uint8Array(await (await send({ items, policy, delta: false })).arrayBuffer());
  let clock = 100;
  t.mock.method(performance, "now", () => clock);
  const seen = [];
  function transport(delay) {
    return () => {
      let at = 0;
      clock += 7;
      return new Response(new ReadableStream({
        pull(controller) {
          if (at === wire.length) { clock += 130; return controller.close(); }
          const end = at ? wire.length : 4;
          clock += delay;
          controller.enqueue(wire.slice(at, end));
          at = end;
        },
      }, { highWaterMark: 0 }));
    };
  }
  const store = new Map();
  const observe = value => seen.push(value);
  const run = (delay, override = {}) => load(items, {
    send: transport(delay), networkMeter: { observe }, store, onItem() { clock += 1000; }, ...override,
  });
  const result = await run(2);
  assert.equal(result.metering.bandwidthBytes, wire.length);
  assert.deepEqual(seen, [{ latencyMs: 7, bandwidth: wire.length / 4 }]);
  assert.deepEqual((await run(0)).journal, result.journal);
  assert.deepEqual(seen[1], { latencyMs: 7 });
  assert.deepEqual((await run(1, { replay: result.journal, send: assert.fail })).journal, result.journal);
  assert.deepEqual((await run(1, { networkMeter: { observe() { throw Error("drop"); } } })).journal, result.journal);
  await assert.rejects(run(1, { budget: { bandwidthBytes: 4 } }), { code: "bandwidthBytes" });
  assert.equal((await run(1, { authorize: () => false })).items[0].status, "denied-by-classification");
  assert.equal(seen.length, 2);
});
