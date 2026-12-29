// Requires the staged, catalog-pinned Checklist module on Fleet.
import assert from "node:assert/strict";
import test from "node:test";
import { loadBatch, serveBatch } from "../graph/batch.mjs";
import { cacheMembership, createCacheSummary } from "../graph/cache-summary.mjs";
import { digest } from "../graph/pack.mjs";
import { budget, decode, encode, firstFrame, launch, owned, payload } from "./owned-checklist-fixture.mjs";

const policy = "owned-checklist";
const authorize = () => true;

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
        assert.notEqual(row, fixture.wasm, "the chunked module must use verified pulls");
        if (row === fixture.check && beforePrefetch) await beforePrefetch();
        reads.push(row.file.hash);
        return row.bytes;
      },
    });
  }
  return { sends, reads, send, get moduleBytes() { return moduleBytes; } };
}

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
