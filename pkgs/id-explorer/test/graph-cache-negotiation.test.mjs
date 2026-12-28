// Joint #32485 / #32486 proof with the actual manifest and delta transport.
import assert from "node:assert/strict";
import test from "node:test";
import { loadBatch, serveBatch } from "../graph/batch.mjs";
import { createCacheSummary, cacheMembership } from "../graph/cache-summary.mjs";
import { descriptor, digest } from "../graph/pack.mjs";

const authority = {
  scope: { upstream: "edge", tier: "public", session: "test-session" },
  entitled: s => s.upstream === "edge" && s.tier === "public", classify: () => "public",
};
const policy = "viewer", authorize = () => true;
function resource(label) {
  const bytes = new TextEncoder().encode(label);
  const file = { kind: "file", format: "bytes", label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { file, object: descriptor(file), bytes };
}

async function negotiate(resources, store, summary, auth, transferMeter, networkMeter) {
  const requests = [], uploads = [];
  const items = resources.map(({ object }, i) => ({ id: "item" + i, args: { ref: object }, priority: "boot" }));
  async function send(body, signal) {
    requests.push(body);
    return serveBatch(body, {
      policy, signal, authorize, held: body.summary ? await cacheMembership(body.summary, auth) : undefined,
      resolve({ ref }) {
        const { object, file } = resources.find(row => row.object === ref);
        return { object, file, status: "ok" };
      },
      source({ object }) {
        uploads.push(object);
        return resources.find(row => row.object === object).bytes;
      },
    });
  }
  let boots = 0;
  function check(rows) {
    assert.equal(rows.length, items.length);
    for (const row of rows) {
      const item = items.find(item => item.id === row.id);
      const expected = resources.find(resource => resource.object === item.args.ref);
      assert.equal(row.status, "ok");
      assert.equal(row.object, expected.object);
      assert.deepEqual(row.bytes, expected.bytes);
      assert.equal(digest(row.bytes), expected.file.hash);
    }
  }
  const result = await loadBatch({ items, summary, send, store, authorize, policy, transferMeter, networkMeter,
    onBoot(rows) { ++boots; check(rows); },
  });
  assert.equal(boots, 1);
  check(result.items);
  assert.equal(result.metering.requests, requests.length);
  return { result, uploads, requests };
}

test("oracle: actual Bloom misses, an eviction and a corrupt cache entry share exactly one pinned delta", async t => {
  const inventory = Array.from({ length: 512 }, (_, i) => resource("held-" + i));
  const store = new Map(inventory.map(row => [row.file.hash, row.bytes]));
  const summary = await createCacheSummary({ ...authority, held: [...store.keys()], measureBloom: true });
  const has = await cacheMembership(summary, authority);
  // Find real nonmembers which the unmodified wire filter reports present.
  const positives = [];
  let cold;
  for (let i = 0; i < 10_000 && (!cold || positives.length < 2); i++) {
    const row = resource("missing-" + i);
    assert.equal(store.has(row.file.hash), false);
    if (!has(row.file.hash)) cold ??= row;
    else if (positives.length < 2) positives.push(row);
  }
  assert.equal(positives.length, 2);
  assert.ok(cold);
  const [retained, evicted, corrupt] = inventory;
  store.delete(evicted.file.hash);
  store.set(corrupt.file.hash, new Uint8Array(corrupt.bytes.length));
  const delta = [...positives, evicted, corrupt];
  const resources = [retained, ...delta, cold, positives[0]];
  const samples = [], requestsMeasured = [];
  const { result, uploads, requests } = await negotiate(resources, store, summary, authority,
    { observe: row => samples.push(row) }, { observe: row => requestsMeasured.push(row) });
  assert.equal(requestsMeasured.length, 2);
  assert.ok(requestsMeasured.every(row => row.latencyMs >= 0));
  assert.deepEqual(samples, [{ probes: 3, falseHits: 2 }]);
  assert.equal(requests.length, 2);
  assert.equal(requests[0].delta, false);
  assert.equal(requests[1].delta, true);
  assert.equal(requests[1].summary, undefined);
  assert.equal(result.metering.summaryBytes, summary.length);
  assert.equal(result.metering.deltaItems, delta.length);
  assert.deepEqual(requests[1].items.map(item => item.args.ref).sort(), delta.map(r => r.object).sort());
  assert.deepEqual(uploads.sort(), [cold, ...delta].map(r => r.object).sort());
  assert.equal(result.metering.dataBytes, [cold, ...delta].reduce((n, row) => n + row.bytes.length, 0));
  for (const row of resources) assert.deepEqual(store.get(row.file.hash), row.bytes);
  t.diagnostic(JSON.stringify({ realFalsePositives: positives.length, requests: requests.length,
    deltaItems: delta.length, transferred: result.metering.dataBytes }));
});

test("oracle: one verified release declaration serves the whole boot closure with no payload transfer", async () => {
  const resources = ["entry", "module", "asset"].map(resource);
  const store = new Map(resources.map(row => [row.file.hash, row.bytes]));
  const release = { kind: "release", id: digest(new TextEncoder().encode(JSON.stringify([...store.keys()]))) };
  let lookups = 0;
  const auth = { ...authority, resolveSet(set) {
    ++lookups;
    assert.deepEqual(set, release);
    return [...store.keys()];
  } };
  const summary = await createCacheSummary({ ...auth, held: [...store.keys()], sets: [release] });
  const { result, uploads, requests } = await negotiate(resources, store, summary, auth);
  assert.equal(lookups, 2, "independent local and upstream resolution");
  assert.equal(requests.length, 1);
  assert.deepEqual(uploads, []);
  assert.equal(result.metering.dataBytes, 0);
});

test("only the live local tier witness measures Bloom, once and without changing verified delivery", async () => {
  const rows = [resource("fresh"), resource("different-tier")];
  const held = Array.from({ length: 257 }, (_, i) => resource("inventory-" + i).file.hash);
  let current = true;
  const local = { ...authority, held, measureBloom: true, entitled: () => current,
    classify: hash => hash === rows[1].file.hash ? "account" : "public" };
  const summary = await createCacheSummary(local);
  assert.deepEqual(summary, await createCacheSummary({ ...authority, held }));
  const has = await cacheMembership(summary, authority);
  const records = [];
  const write = { observe: row => records.push(row) };
  const run = (wire, meter = write) => negotiate(rows, new Map(), wire, authority, meter);
  await run(summary.slice());
  await run(await createCacheSummary({ ...local, held: held.slice(0, 10) }));
  await run(await createCacheSummary({ ...local, held: [], fullSync: true }));
  assert.equal(records.length, 0);
  await run(summary);
  assert.deepEqual(records, [{ probes: 1, falseHits: Number(has(rows[0].file.hash)) }]);
  await run(summary);
  const revoked = await createCacheSummary(local);
  current = false;
  await run(revoked);
  assert.equal(records.length, 1);
  current = true;
  const replaced = await createCacheSummary(local);
  const other = await createCacheSummary({ ...authority, held: held.map(hash => digest(new TextEncoder().encode(hash))) });
  replaced.set(other);
  await run(replaced);
  assert.equal(records.length, 1);
  let writes = 0;
  const fail = { observe() { ++writes; throw Error("collector offline"); } };
  const { result } = await run(await createCacheSummary(local), fail);
  assert.equal(writes, 1);
  assert.equal(result.items.length, 2);
  assert.doesNotMatch(JSON.stringify(result.journal), /falseHits|probes|test-session/);
});
