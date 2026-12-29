import assert from "node:assert/strict";
import test from "node:test";
import { assembleBundle, extractBundle } from "../graph/bundle.mjs";
import { createCacheSummary } from "../graph/cache-summary.mjs";
import { readChunkGroup, readChunkManifest, storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { PARTIAL_DISCREPANCY, partialStore } from "../graph/partial.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { deliverTransfer } from "../graph/transfer-delivery.mjs";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { replayTransfer } from "../graph/transfer-strategy.mjs";

const policy = resolveTransferPolicy();
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const identity = { actor: "fixture", role: "server" };
const signer = { ...identity, key: keys.privateKey, issued: 1 };
const trust = { ...identity, key: keys.publicKey };
const authorize = () => "public";
const cache = { scope: { upstream: "example", tier: "public", session: "private-session" },
  entitled: () => true, classify: () => "public" };
function item(n, size = 8192) {
  const bytes = new Uint8Array(size).fill(n);
  const file = { kind: "file", label: "private-note-" + n, format: "bytes",
    hash: digest(bytes), size, sources: [] };
  return { object: descriptor(file), file, bytes, ratio: 1, compressed: true };
}

async function candidate(items) {
  return { ...await assembleBundle({ items, signer, authorize }), trust, edgeHot: false };
}

function fixture(items) {
  const evidence = [], sent = [], charges = [];
  const host = {
    items, policy, expectedVersion: policy.version, authorize, cache, store: new Map(),
    inputs: { parallel: 4, overheadMs: 1, load: 0.3, bandwidth: 30000,
      latencyMs: 20, assemblyMs: 100, bundleRatio: 0.5, path: "private-note" },
    source({ object }) {
      sent.push(object);
      return items.find(row => row.object === object).bytes;
    },
    report: assert.fail,
    meter: { observe(row) { evidence.push(row); return true; } },
    onBytes: size => charges.push(size),
  };
  function observed(strategy, completed = true) {
    assert.equal(evidence.length, 1);
    const { decision } = evidence[0];
    assert.equal(decision.strategy, strategy);
    assert.equal(decision.completed, completed);
    assert.equal(decision.actualBytes, charges.reduce((sum, size) => sum + size, 0));
    assert.equal(replayTransfer({ policy, decision }).strategy, strategy);
    assert.doesNotMatch(JSON.stringify(evidence), /private-|raw-blake3|fixture|signature/);
    return decision;
  }
  return { host, evidence, sent, observed };
}

test("signed v1 and v2 release indices send exactly the two changed objects, then zero", async () => {
  const v1 = Array.from({ length: 10 }, (_, i) => item(i));
  const v2 = v1.slice();
  v2[3] = item(21);
  v2[8] = item(22);
  const first = await candidate(v1), next = await candidate(v2);
  const { host, sent, observed } = fixture(v2);
  await extractBundle({ ...first, authorize, store: host.store });
  const held = v1.map(row => row.file.hash);
  host.cache = { ...cache, resolveSet: () => held };
  host.summary = await createCacheSummary({ ...host.cache, held, sets: [{ kind: "bundle", id: first.hash }] });
  host.candidate = { ...next, load: assert.fail };
  const result = await deliverTransfer(host);
  assert.deepEqual(sent, [v2[3].object, v2[8].object]);
  const diff = observed("individual");
  assert.ok(result.observed);
  assert.equal(diff.inputs.wasteBytes, 8 * 8192);
  assert.equal(diff.estimatedBytes, 2 * 8192);
  assert.ok(diff.actualBytes > diff.estimatedBytes && diff.actualBytes < next.bytes.length);
  for (const row of v2) assert.deepEqual(host.store.get(row.file.hash), row.bytes);

  const warm = fixture(v2);
  warm.host.store = host.store;
  warm.host.summary = await createCacheSummary({ ...cache, held: v2.map(row => row.file.hash) });
  await deliverTransfer(warm.host);
  assert.deepEqual(warm.sent, []);
  assert.equal(warm.observed("none").actualBytes, 0);
});

test("a complete set claim cannot conceal eviction or damaged payloads", async () => {
  const rows = [item(1), item(2), item(3)];
  const { host, sent, observed } = fixture(rows);
  const held = rows.map(r => r.file.hash);
  host.cache = { ...cache, resolveSet: () => held };
  host.summary = await createCacheSummary({ ...host.cache, held, sets: [{ kind: "release", id: rows[0].object }] });
  host.store.set(held[0], rows[0].bytes);
  host.store.set(held[2], rows[1].bytes);
  await deliverTransfer(host);
  observed("individual");
  assert.deepEqual(sent, rows.slice(1).map(r => r.object));
  for (const row of rows) assert.deepEqual(host.store.get(row.file.hash), row.bytes);
});

test("a cold signed container covers authorized members and a residual batch carries the rest", async () => {
  const rows = [item(1), item(2, 512), item(3)];
  const full = fixture(rows);
  full.host.candidate = await candidate(rows);
  await deliverTransfer(full.host);
  assert.deepEqual(full.sent, []);
  assert.equal(full.observed("reusable").actualBytes, full.host.candidate.bytes.length);

  const denied = fixture(rows);
  denied.host.candidate = structuredClone(full.host.candidate);
  denied.host.candidate.receipt.signature = "0".repeat(128);
  await assert.rejects(deliverTransfer(denied.host), { code: "signature" });
  assert.equal(denied.observed("reusable", false).actualBytes, 0);
  assert.equal(denied.host.store.size, 0);

  const { host, evidence, sent, observed } = fixture(rows);
  host.candidate = await candidate([rows[0], rows[2]]);
  const container = new Uint8Array(host.candidate.bytes.length + 31).fill(255);
  container.set(host.candidate.bytes, 23);
  host.candidate.bytes = container.subarray(23, -8);
  await deliverTransfer(host);
  const decision = observed("reusable");
  assert.deepEqual(decision.inputs.covered, [0, 2]);
  assert.deepEqual(sent, [rows[1].object]);
  assert.equal(evidence[0].reusableBytes, host.candidate.bytes.length);
  assert.equal(evidence[0].wasteBytes, 0);
  assert.ok(decision.actualBytes > evidence[0].reusableBytes + rows[1].file.size);
  for (const row of rows) assert.deepEqual(host.store.get(row.file.hash), row.bytes);

  const short = fixture(rows);
  short.host.candidate = host.candidate;
  short.host.budget = { bandwidthBytes: host.candidate.bytes.length + 5 };
  await assert.rejects(deliverTransfer(short.host), { code: "bandwidthBytes" });
  const interrupted = short.observed("reusable", false);
  assert.ok(interrupted.actualBytes <= short.host.budget.bandwidthBytes);
  assert.ok(!short.host.store.has(rows[1].file.hash));
});

test("a slow link dispatches an actual scoped Brotli bundle and records its measured size", async () => {
  const rows = [item(4), item(5)];
  const { host, evidence, observed, sent } = fixture(rows.map(row => ({ ...row, compressed: false })));
  host.candidate = { ...await candidate(rows), load: assert.fail, edge: { cache: { match: assert.fail } } };
  host.bundle = { signer, trust, scope: "private-session", target: "web" };
  host.inputs.bandwidth = 1;
  await deliverTransfer(host);
  const decision = observed("custom");
  assert.deepEqual(sent, rows.map(r => r.object));
  assert.equal(evidence[0].assembledBytes, 2 * 8192);
  assert.ok(evidence[0].assemblyMs >= 0);
  assert.equal(evidence[0].compression[0].codec, "brotli");
  assert.ok(decision.actualBytes < decision.estimatedBytes);
  for (const row of rows) assert.deepEqual(host.store.get(row.file.hash), row.bytes);
});

test("the verified tree chooses #32491 for a damaged chunk and accounts for every partial frame", async () => {
  const bytes = new Uint8Array(384 << 10).fill(83).fill(105, 256 << 10);
  const upstream = new Map(), tree = partialStore(upstream);
  const { id: object, file, count } = await storeChunkedObject([bytes], tree, { maxBytes: bytes.length });
  const root = await readChunkManifest(tree, object, file, bytes.length);
  const [hash, size] = (await readChunkGroup(tree, root, 0))[1];
  const pull = createPullSource({ authorize: id => id === object, lookup: () => ({ file, store: tree }),
    maxObjectBytes: bytes.length });
  for (const stop of [true, false]) {
    const { host, evidence, observed, sent } = fixture([{ object, file, count, bytes, ratio: 1 }]);
    host.store = structuredClone(upstream);
    host.store.get(hash)[0] ^= 1;
    const group = host.store.get(root.groups[0][0]).file;
    host.store.delete(group.hash);
    host.tree = tree;
    host.summary = await createCacheSummary({ ...cache, held: [file.hash] });
    let measured = 0;
    host.pull = async query => {
      if (stop && query.kind === "chunk" && query.offset) throw new Error("connection lost");
      const frame = await pull(query);
      measured += frame.bytes.length;
      return frame;
    };
    if (stop) await assert.rejects(deliverTransfer(host), /connection lost/);
    else await deliverTransfer(host);
    const decision = observed("partial", !stop);
    assert.equal(decision.estimatedBytes, size);
    assert.equal(decision.actualBytes, measured);
    assert.equal(sent.length, 0);
    if (stop) assert.ok(measured > group.size && measured < group.size + size);
    else {
      assert.equal(evidence[0].diffBytes, size);
      assert.equal(measured, size + group.size);
      assert.deepEqual(host.store.get(file.hash), bytes);
    }
  }
});

test("a denied release or a dropped observation cannot bypass byte enforcement", async () => {
  const row = item(7);
  const { host, observed } = fixture([row]);
  let granted = true;
  host.authorize = () => granted && "scoped";
  host.source = () => { granted = false; return row.bytes; };
  await assert.rejects(deliverTransfer(host), { code: "delivery" });
  const refused = observed("individual", false);
  assert.ok(refused.actualBytes > 0 && refused.actualBytes < row.file.size);
  assert.equal(host.store.size, 0);

  const lost = fixture([row]);
  const failures = [];
  lost.host.meter.observe = () => { throw new Error("storage unavailable"); };
  lost.host.onMeasurementFailure = record => failures.push(record);
  lost.host.budget = { bandwidthBytes: row.file.size };
  await assert.rejects(deliverTransfer(lost.host), { code: "bandwidthBytes" });
  assert.equal(failures.length, 1);
  assert.ok(!failures[0].completed && failures[0].actualBytes <= row.file.size);
  assert.equal(lost.host.store.size, 0);
  delete lost.host.budget;
  const done = await deliverTransfer(lost.host);
  assert.equal(done.observed, false);
  assert.equal(failures.length, 2);
  assert.ok(failures[1].completed && failures[1].actualBytes > row.file.size);
  assert.deepEqual(lost.host.store.get(row.file.hash), row.bytes);
});

test("a frame without bytes costs zero and persists a discrepancy across a new delivery", async () => {
  const bytes = new Uint8Array(384 << 10).fill(83).fill(105, 256 << 10);
  const store = new Map(), tree = partialStore(store);
  const { id: object, file, count } = await storeChunkedObject([bytes], tree, { maxBytes: bytes.length });
  const root = await readChunkManifest(tree, object, file, bytes.length);
  const [hash] = (await readChunkGroup(tree, root, 0))[1];
  store.delete(hash);
  const items = [{ object, file, count, bytes, ratio: 1 }];
  const { host, observed } = fixture(items);
  const reports = [];
  host.store = store;
  host.report = record => reports.push(record);
  host.pull = ({ index, offset }) => ({ index, offset, length: 1 });
  await assert.rejects(deliverTransfer(host), { code: "discrepancy" });
  assert.equal(observed("partial", false).actualBytes, 0);
  assert.equal(reports.length, 1);
  assert.equal(reports[0].reason, "frame");
  assert.deepEqual(store.get(PARTIAL_DISCREPANCY + object + ":" + file.hash), reports[0]);
  const retry = fixture(items);
  let pulls = 0;
  retry.host.store = structuredClone(store);
  retry.host.pull = () => { pulls++; };
  retry.host.report = host.report;
  await assert.rejects(deliverTransfer(retry.host), { code: "discrepancy" });
  assert.equal(pulls, 0);
  assert.deepEqual(retry.sent, []);
  assert.equal(reports.length, 1);
});

test("oracle: withdrawn grants, invalid cache entries and interrupted transfers never mint public edge hits", async () => {
  const rows = [item(3), item(4), item(5)];
  const signed = await candidate(rows);
  const key = "https://cache.test/private-key";
  for (const mode of ["ineligible", "redacted", "no-cache", "truncated", "oversized", "corrupt",
    "withdrawn", "lost-hit", "aborted", "budget"]) {
    const { host, observed, evidence } = fixture(rows);
    let valid = true, loaded = 0, lookups = 0, cancelled = 0;
    if (mode === "budget") host.budget = { bandwidthBytes: signed.bytes.length - 1 };
    host.publicBundle = () => {
      if (mode === "redacted") throw Error("unavailable");
      return mode !== "ineligible";
    };
    host.authorize = () => valid && "public";
    const controller = new AbortController();
    host.signal = controller.signal;
    const cache = { async match(url) {
      lookups++;
      assert.equal(url, key);
      if (mode === "withdrawn") { valid = false; return; }
      if (mode === "lost-hit") {
        valid = false;
        return new Response(new ReadableStream({
          pull: assert.fail, cancel() { cancelled++; },
        }, { highWaterMark: 0 }));
      }
      if (mode === "aborted") { controller.abort(); return; }
      const bytes = signed.bytes.slice();
      if (mode === "truncated") return new Response(bytes.slice(1));
      if (mode === "oversized") return new Response(new Uint8Array(bytes.length + 1));
      if (mode === "corrupt") bytes[0] ^= 1;
      return new Response(bytes);
    } };
    host.candidate = { ...signed, load: () => { loaded++; return signed.bytes; },
      edge: mode === "no-cache" ? undefined : { cache, key } };
    const errors = { truncated: "content", oversized: "content", corrupt: "content",
      withdrawn: "forbidden", "lost-hit": "forbidden", budget: "budget" };
    const unavailable = mode === "aborted" || mode in errors;
    if (unavailable) {
      await assert.rejects(deliverTransfer(host), mode === "aborted" ? { name: "AbortError" } :
        { code: errors[mode] });
      assert.equal(host.store.size, 0);
    } else await deliverTransfer(host);
    assert.equal(observed("reusable", !unavailable).actualBytes, unavailable ? 0 : signed.bytes.length);
    assert.equal(lookups, ["no-cache", "budget"].includes(mode) ? 0 : 1);
    assert.equal(cancelled, mode === "lost-hit" ? 1 : 0);
    assert.equal(loaded, mode === "no-cache" ? 1 : 0);
    assert.equal(evidence[0].edgeHit, undefined);
    assert.equal(evidence[0].bundle, undefined);
  }
});
