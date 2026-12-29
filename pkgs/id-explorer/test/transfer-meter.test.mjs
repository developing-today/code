import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { createCacheSummary } from "../graph/cache-summary.mjs";
import { readChunkGroup, readChunkManifest, storeChunkedObject } from "../graph/chunks.mjs";
import { partialStore } from "../graph/partial.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { admit } from "../player/isolation/sandbox.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { createServer } from "node:http";
import { once } from "node:events";
import { createRequire } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { loadBatch, serveBatch } from "../graph/batch.mjs";
import { deliverTransfer } from "../graph/transfer-delivery.mjs";
import { assembleBundle } from "../graph/bundle.mjs";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { decideTransfer, replayTransfer } from "../graph/transfer-strategy.mjs";
import { descriptor, digest } from "../graph/pack.mjs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions, Response: EdgeResponse } = createRequire(require.resolve("wrangler"))("miniflare");
const scope = "a".repeat(64), bundle = "b".repeat(64);
const policy = "c".repeat(64);
const inputs = { sizes: [3, 20], ratios: [1, 0.5], bandwidth: 10, latencyMs: 4, parallel: 2,
  load: 0.4, overheadMs: 0, coverage: 1, edgeHot: true, wasteBytes: 2, bundleBytes: 15,
  bundleRatio: 0.5, assemblyMs: 1, name: "private-note" };
const decision = { policy, inputs, strategy: "reusable", estimatedBytes: 15, actualBytes: 18, path: "private-note" };

// Only the fixture supplies a clock and permissions over HTTP. No production
// listener or route is installed. Recreate the reader on every invocation.
async function fixture(t, publicId = bundle) {
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { transferMeter } from "./src/transfer-meter.mjs";
      import { durableTransferMeter, transferMeterAlarm } from "./src/durable-transfer-meter.mjs";
      import { cacheMembership, createCacheSummary } from "./graph/cache-summary.mjs";
      import { deliverTransfer } from "./graph/transfer-delivery.mjs";
      import { resolveTransferPolicy } from "./graph/transfer-policy.mjs";
      import { descriptor, digest } from "./graph/pack.mjs";
      export class Meter {
        constructor(ctx) { this.ctx = ctx; this.storage = ctx.storage; }
        async alarm() { await transferMeterAlarm(this.ctx); }
        async fetch(request) {
          const { action, permissions, value, scope, tags, now, visible, durable, capacity = 3, retentionMs = 2000 } = await request.json();
          try {
            if (action === "inspect") {
              const { n } = this.storage.sql.exec("SELECT count(*) AS n FROM transfer_log").one();
              return Response.json({ n, deadline: await this.storage.getAlarm() });
            }
            if (action === "legacy") {
              const q = sql => this.storage.sql.exec(sql);
              q("CREATE TABLE transfer_scope(id INTEGER PRIMARY KEY, scope TEXT, dropped INTEGER, overwritten INTEGER)");
              q("CREATE TABLE transfer_log(seq INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, data TEXT NOT NULL)");
              this.storage.sql.exec("INSERT INTO transfer_scope VALUES(1,?,4,3)", scope);
              this.storage.sql.exec("INSERT INTO transfer_log(at,data) VALUES(?,?)", now, JSON.stringify(value));
              return Response.json(true);
            }
            const clock = now === null ? Date.now : () => now;
            if (action === "wake") {
              await transferMeterAlarm(this.ctx, clock);
              return Response.json(true);
            }
            const options = {
              storage: this.storage, scope, now: clock, capacity, retentionMs,
              ...(tags && { tagsFor: key => key === scope ? tags : null }),
              allowed: (role, partition) => partition === "${scope}" && permissions.includes(role),
              publicBundle: id => visible && id === "${publicId}",
            };
            const meter = durable ? await durableTransferMeter(this.ctx, options) : transferMeter(options);
            if (action === "prune") return Response.json(meter.prune());
            if (action === "overview") return Response.json(meter.overview(value));
            if (action === "bloom") {
              const policy = resolveTransferPolicy(), store = new Map();
              const inventory = Array.from({ length: 512 }, (_, i) => {
                const bytes = new TextEncoder().encode("private-inventory-" + i);
                const hash = digest(bytes);
                store.set(hash, bytes);
                return hash;
              });
              const cache = { scope: { upstream: "fixture", tier: "public", session: "private-session" },
                entitled: () => true, classify: () => "public" };
              const summary = await createCacheSummary({ ...cache, held: inventory, measureBloom: true });
              const has = await cacheMembership(summary, cache);
              const payloads = new Map(), items = [];
              function add(bytes, label) {
                const file = { kind: "file", format: "text", label, sources: [], size: bytes.length, hash: digest(bytes) };
                items.push({ object: descriptor(file), file, ratio: 1 });
                payloads.set(file.hash, bytes);
              }
              const encode = text => new TextEncoder().encode(text);
              for (let i = 0; i < 3; i++) add(store.get(inventory[i]), "private-item-" + i);
              store.delete(inventory[1]);
              store.set(inventory[2], encode("damaged"));
              let positive, negative;
              for (let i = 0; i < 10000 && (!positive || !negative); i++) {
                const bytes = encode("absent-" + i);
                if (has(digest(bytes))) positive = bytes;
                else negative = bytes;
              }
              add(positive, "private-positive");
              add(positive, "private-alias");
              add(negative, "private-negative");
              const result = await deliverTransfer({
                policy, expectedVersion: policy.version, cache, summary, items, meter, store, authorize: () => "public",
                inputs: { load: 0.3, parallel: 2, overheadMs: 0, latencyMs: 3,
                  bandwidth: 100, assemblyMs: 2, bundleRatio: 0.9 },
                source: ({ file }) => payloads.get(file.hash),
              });
              return Response.json({ observed: result.observed, verified: items.every(({ file }) =>
                digest(store.get(file.hash)) === file.hash), actualBytes: result.decision.actualBytes });
            }
            if (action === "deliver") {
              const policy = resolveTransferPolicy();
              const bytes = new TextEncoder().encode("private-note");
              const file = { kind: "file", format: "text", label: "private-note", sources: [],
                size: bytes.length, hash: digest(bytes) };
              const store = new Map();
              const result = await deliverTransfer({
                policy, expectedVersion: policy.version, meter, store, authorize: () => "public",
                items: [{ file, object: descriptor(file), ratio: 1 }], source: () => bytes,
                inputs: { load: 0.3, parallel: 2, overheadMs: 0, latencyMs: 3,
                  bandwidth: 100, assemblyMs: 2, bundleRatio: 0.9 },
              });
              return Response.json({ observed: result.observed, transferred: result.decision.actualBytes,
                valid: digest(store.get(file.hash)) === file.hash });
            }
            if (action === "write") return Response.json(await meter.observe(value));
            return Response.json(meter.report(value));
          } catch { return new Response(null, { status: 403 }); }
        }
      }
      export default { fetch: (request, env) => env.LOG.get(env.LOG.idFromName("release")).fetch(request) };
    ` }, bundle: true, write: false, format: "esm", external: ["node:zlib"],
  });
  const options = { cf: {}, workers: [{
    name: "transfer-test", modules: [{ type: "ESModule", path: "internal.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
    durableObjects: { LOG: { className: "Meter", useSQLite: true } },
  }] };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  const call = async (action, value, overrides = {}) => {
    const body = { scope, now: 5000, visible: true, permissions: ["write", "aggregate", "decisions"],
      action, value, ...overrides };
    const response = await mf.dispatchFetch("https://meter.test/", { method: "POST", body: JSON.stringify(body) });
    if (response.status === 403) return "refused";
    assert.equal(response.status, 200);
    return response.json();
  };
  call.edge = async () => (await mf.getCaches()).default;
  return call;
}

test("SQLite retains all seven observed series with redacted, separately authorized decisions", async t => {
  const call = await fixture(t);
  const bytes = new Uint8Array(32768).fill(42);
  const file = { kind: "file", format: "bytes", label: "private-note", hash: digest(bytes), size: bytes.length, sources: [] };
  const { privateKey } = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const before = performance.now();
  const custom = await assembleBundle({ items: [{ object: descriptor(file), file, bytes }], scope: "private-note",
    authorize: () => "scoped", signer: { actor: "test", role: "server", issued: 1, key: privateKey } });
  const assemblyMs = performance.now() - before;
  const { length: packed, codec } = custom.manifest.items[0];
  assert.ok(await call("write", { load: 0.4, assembledBytes: bytes.length, assemblyMs,
    compression: [{ type: "other", codec, packed, original: bytes.length, name: file.label }],
    bandwidth: 12, latencyMs: 3, authorization: "private-note" }));
  assert.ok(await call("write", { bundle, edgeHit: true, decision, wasteBytes: 2, reusableBytes: 16 }));
  assert.ok(await call("write", { bundle, edgeHit: false, probes: 100, falseHits: 1, diffBytes: 5, objectBytes: 50 }));
  const report = await call("read", { decisions: true });
  assert.equal(report.n, 3);
  assert.deepEqual(report.series, {
    assembly: [[0.4, bytes.length, assemblyMs]], edge: [{ bundle, hits: 1, n: 2, rate: 0.5 }],
    compression: [{ type: "other", codec, original: bytes.length, packed, ratio: packed / bytes.length }],
    network: [[12, 3]], waste: [[2, 16, 0.125]], bloom: [[1, 100, 0.01]], diff: [[5, 50, 0.1]],
  });
  assert.equal(report.decisions[0].inputs.total, 23);
  assert.equal(report.decisions[0].actualBytes, 18);
  assert.equal(report.decisions[0].estimatedBytes, 15);
  assert.equal(report.decisions[0].policy, policy);
  assert.doesNotMatch(JSON.stringify(report), /private-note|authorization/);
  const aggregate = await call("read", {}, { permissions: ["aggregate"], visible: false });
  assert.equal(aggregate.decisions, undefined);
  assert.deepEqual(aggregate.series.edge, []);
  assert.equal(await call("read", { decisions: true }, { permissions: ["aggregate"] }), "refused");
  assert.equal(await call("read", {}, { scope: "d".repeat(64) }), "refused");
  assert.equal(await call("read", {}, { permissions: ["write"] }), "refused");
});

test("invalid data drops without bypassing access, and expiry and pressure stay observable", async t => {
  const call = await fixture(t);
  assert.equal(await call("write", { bandwidth: 1 }, { permissions: [] }), false);
  for (const bad of [{}, { bundle, edgeHit: true }, { probes: 0, falseHits: 1 }, { diffBytes: 4 },
    { decision: { ...decision, policy: "private-note" } }, { load: 2 }, { compression: [null] }]) {
    assert.equal(await call("write", bad, { visible: false }), false);
  }
  for (let i = 0; i < 4; ++i) assert.equal(await call("write", { bandwidth: i }, { now: 5000 + i }), true);
  const start = await call("read", { limit: 2 }, { now: 6000 });
  assert.deepEqual(start.series.network, [[1, null], [2, null]]);
  assert.equal(start.dropped, 7);
  assert.equal(start.overwritten, 1);
  assert.equal(start.more, true);
  const last = await call("read", { after: start.after }, { now: 6000 });
  assert.equal(last.more, false);
  assert.deepEqual(last.series.network, [[3, null]]);
  assert.equal(await call("read", { limit: 65 }), "refused");
  assert.equal((await call("read", {}, { now: 7002 })).n, 1);
  assert.equal((await call("read", {}, { now: 7003 })).n, 0);
});

test("workerd delivers through a real batch and replays the stored decision under its original policy", async t => {
  const call = await fixture(t);
  const { observed, transferred, valid } = await call("deliver");
  assert.equal(observed, true);
  assert.equal(valid, true);
  assert.ok(transferred > 12, "the response includes manifest and frame bytes");
  const { decisions, dropped } = await call("read", { decisions: true });
  assert.equal(dropped, 0);
  assert.equal(decisions.length, 1);
  const [record] = decisions;
  assert.equal(record.strategy, "individual");
  assert.equal(record.completed, true);
  assert.equal(record.actualBytes, transferred);
  assert.doesNotMatch(JSON.stringify(decisions), /private-note/);
  const policy = resolveTransferPolicy();
  const replay = replayTransfer({ decision: record, policy });
  assert.equal(replay.strategy, "individual");
  assert.deepEqual(record.settings, policy.settings);
  assert.equal(record.reason, "small");
  assert.deepEqual(record.costsMs, replay.costsMs);
  assert.throws(() => replayTransfer({ policy, decision: {
    ...record, settings: { ...record.settings, smallBatch: 0 },
  } }));
  assert.throws(() => replayTransfer({ policy, decision: {
    ...record, costsMs: { ...record.costsMs, individual: 0 },
  } }));
  assert.doesNotMatch(JSON.stringify(await call("read", {}, { permissions: ["aggregate"] })),
    /smallBatch|settings|reason|costsMs/);
  const changed = resolveTransferPolicy({ user: { label: "test", settings: { smallBatch: 0 } } });
  assert.throws(() => replayTransfer({ decision: record, policy: changed }));
  const denied = await call("deliver", {}, { permissions: [] });
  assert.equal(denied.observed, false);
  assert.equal(denied.valid, true, "losing telemetry cannot weaken the delivery checks");
  assert.equal((await call("read")).n, 1);
});

test("a fully held batch, partial failure and a noncontiguous reusable candidate survive a SQLite round trip", async t => {
  const call = await fixture(t);
  const policy = resolveTransferPolicy();
  const common = { policy, expectedVersion: policy.version };
  const link = { load: 0.5, latencyMs: 10, bandwidth: 500, assemblyMs: 30, bundleRatio: 0.8, parallel: 2, overheadMs: 1 };
  const choices = [
    { ...link, sizes: [], ratios: [] },
    { ...link, sizes: [1000], ratios: [1], diffBytes: 12, objectBytes: 1000 },
    { ...link, sizes: [500, 10, 500], ratios: [1, 1, 1],
      candidate: { bundleBytes: 600, wasteBytes: 0, covered: [0, 2], edgeHot: true, edgeBandwidth: 1000 } },
  ];
  for (const [index, inputs] of choices.entries()) {
    const picked = decideTransfer({ ...common, inputs });
    const actualBytes = [0, 4, 620][index];
    assert.equal(await call("write", { decision: { ...picked, completed: index !== 1, actualBytes } }), true);
  }
  const { decisions } = await call("read", { decisions: true });
  assert.deepEqual(decisions.map(r => r.completed), [true, false, true]);
  assert.deepEqual(decisions.map(r => replayTransfer({ policy, decision: r }).strategy),
    ["none", "partial", "reusable"]);
  assert.deepEqual(decisions[2].inputs.covered, [0, 2]);
  const wrong = structuredClone(decisions[2]);
  wrong.inputs.covered = [0, 0];
  assert.equal(await call("write", { decision: wrong }), false);
});

test("decision pages retain approved thresholds and costs without leaking their private provenance", async t => {
  const call = await fixture(t);
  const evidence = "e".repeat(64);
  const authority = { acceptEvidence: entry => entry.evidence === evidence };
  const policy = resolveTransferPolicy({ host: { label: "private-label", evidence,
    settings: { loadVeto: 0.3, assemblyFloorBytes: 10, flatBytes: 512 } } }, authority);
  const picked = decideTransfer({ policy, authority, expectedVersion: policy.version,
    inputs: { sizes: [20], ratios: [1], parallel: 1, overheadMs: 0, latencyMs: 1,
      bandwidth: 1, assemblyMs: 2, bundleRatio: 0.5, load: 0.9 } });
  const record = { ...picked, completed: true, actualBytes: 40,
    settings: { ...picked.settings, provenance: policy.provenance },
    costsMs: { ...picked.costsMs, trace: "private-tag" } };
  assert.equal(await call("write", { decision: record }), true);
  for (const invalid of [{ reason: "private-reason" }, { reason: "empty" },
    { settings: { ...record.settings, loadVeto: 2 } }, { costsMs: { individual: -1 } }])
    assert.equal(await call("write", { decision: { ...record, ...invalid } }), false);
  const page = await call("read", { decisions: true });
  assert.equal(page.dropped, 4);
  assert.equal(page.decisions.length, 1);
  assert.doesNotMatch(JSON.stringify(page), /private-|provenance|e{64}/);
  const [saved] = page.decisions;
  assert.equal(saved.reason, "load-veto");
  assert.deepEqual(saved.settings, policy.settings);
  assert.deepEqual(saved.costsMs, picked.costsMs);
  assert.equal(replayTransfer({ policy, authority, decision: saved }).strategy, picked.strategy);
});

test("only a writer can pin limits and adopt a legacy log, preserving age and losses", async t => {
  const call = await fixture(t);
  const base = Date.now() + 60_000;
  const mode = { now: base, durable: true };
  assert.equal(await call("legacy", { bandwidth: 7 }, mode), true);
  assert.equal(await call("read", {}, { ...mode, permissions: ["aggregate"], retentionMs: 100 }), "refused");
  const report = await call("read", {}, mode);
  assert.deepEqual(report.series.network, [[7, null]]);
  assert.equal(report.dropped, 4);
  assert.equal(report.overwritten, 3);
  assert.equal(await call("prune", {}, mode), "refused");
  assert.equal(await call("read", {}, { ...mode, retentionMs: 100 }), "refused");
  assert.equal(await call("read", {}, { ...mode, capacity: 99 }), "refused");
  assert.equal(await call("read", {}, { ...mode, now: base - 1 }), "refused");
  assert.equal((await call("deliver", {}, { ...mode, now: base + 450 })).observed, true);
  assert.deepEqual(await call("inspect"), { n: 2, deadline: base + 2000 });
  await call("wake", {}, { now: base + 2000 });
  assert.deepEqual(await call("inspect"), { n: 1, deadline: base + 2450 });
  await call("wake", {}, { now: base + 2450 });
  assert.deepEqual(await call("inspect"), { n: 0, deadline: null });
  assert.equal((await call("read", {}, { ...mode, now: base + 3000 })).dropped, 4);
});

test("workerd deletes the last idle transfer decision without changing the batch", async t => {
  const call = await fixture(t);
  const mode = { now: null, durable: true, retentionMs: 1200 };
  const rogue = { ...mode, permissions: ["aggregate"], scope: "d".repeat(64) };
  assert.equal(await call("read", {}, rogue), "refused");
  const { valid, observed, transferred } = await call("deliver", {}, mode);
  assert.ok(valid && observed && transferred > 12);
  assert.equal((await call("inspect")).n, 1);
  let after;
  const end = Date.now() + 12_000;
  do {
    await new Promise(resolve => setTimeout(resolve, 100));
    after = await call("inspect");
    if (after.n === 0) break;
  } while (Date.now() < end);
  assert.deepEqual(after, { n: 0, deadline: null });
});

test("workerd stores real Bloom trials with the transfer decision and no inventory or identifiers", async t => {
  const call = await fixture(t);
  const options = { durable: true, now: Date.now() + 60_000 };
  const result = await call("bloom", {}, options);
  assert.equal(result.observed, true);
  assert.equal(result.verified, true);
  const report = await call("read", { decisions: true }, options);
  assert.equal(report.n, 1);
  assert.equal(report.decisions[0].completed, true);
  assert.equal(report.decisions[0].actualBytes, result.actualBytes);
  assert.deepEqual(report.series.bloom, [[1, 2, 0.5]]);
  assert.doesNotMatch(JSON.stringify(report), /raw-blake3|private-|absent-|fixture|damaged/);
  const denied = await call("bloom", {}, { ...options, permissions: [] });
  assert.equal(denied.observed, false);
  assert.equal(denied.verified, true);
  const after = await call("read", {}, { ...options, permissions: ["aggregate"] });
  assert.equal(after.n, 1);
  assert.equal(after.decisions, undefined);
  assert.deepEqual(after.series.bloom, report.series.bloom);
});

test("oracle: workerd edge lookups override both wrong predictions and persist only verified public counts", async t => {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const identity = { actor: "fixture", role: "server" };
  const authorize = () => "public", policy = resolveTransferPolicy();
  const items = [1, 2, 3].map(index => {
    const bytes = new Uint8Array(8192).fill(index);
    const file = { kind: "file", format: "bytes", label: "private-note-" + index,
      hash: digest(bytes), size: bytes.length, sources: [] };
    return { bytes, file, object: descriptor(file), ratio: 1, compressed: true };
  });
  const signed = await assembleBundle({ items, authorize, signer: { ...identity, issued: 1, key: keys.privateKey } });
  const id = signed.hash.slice(-64);
  const call = await fixture(t, id), cache = await call.edge();
  const mode = { durable: true, now: null, retentionMs: 60_000 };
  const key = "https://meter.test/private-fixture/" + id;
  let reads = 0;
  for (const edgeHot of [true, false]) {
    const store = new Map();
    const candidate = { ...signed, trust: { ...identity, key: keys.publicKey },
      edge: { cache, key }, edgeHot, edgeBandwidth: 99999, load(hash) {
        reads++;
        assert.equal(hash, signed.hash);
        return signed.bytes;
      } };
    const result = await deliverTransfer({ items, candidate, authorize, store, policy, expectedVersion: policy.version,
      inputs: { load: 0.3, parallel: 4, overheadMs: 1, bandwidth: 30000, latencyMs: 20,
        assemblyMs: 100, bundleRatio: 0.5 }, publicBundle: digest => digest === id,
      meter: { observe: row => call("write", row, mode) } });
    assert.ok(result.observed);
    assert.equal(result.decision.strategy, "reusable");
    assert.equal(result.decision.actualBytes, signed.bytes.length);
    assert.equal(reads, 1);
    const page = await call("read", { after: edgeHot ? 0 : 1, limit: 1 }, mode);
    const expected = edgeHot ? 0 : 1;
    assert.deepEqual(page.series.edge, [{ bundle: id, hits: expected, n: 1, rate: expected }]);
    for (const item of items) assert.deepEqual(store.get(item.file.hash), item.bytes);
    // This isolated test owns admission and population. Delivery only reads.
    if (edgeHot) await cache.put(key, new EdgeResponse(signed.bytes,
      { headers: { "cache-control": "public, max-age=60" } }));
  }
  const report = await call("read", { decisions: true }, mode);
  assert.equal(report.n, 2);
  assert.deepEqual(report.series.edge, [{ bundle: id, hits: 1, n: 2, rate: 0.5 }]);
  assert.deepEqual(report.decisions.map(row => row.inputs.edgeHot), [true, false]);
  t.diagnostic(JSON.stringify({ observedEdgeHits: report.series.edge[0].hits, attempts: report.series.edge[0].n,
    verifiedBundleBytes: signed.bytes.length, originLoads: reads }));
  assert.deepEqual(report.series.network, []);
  for (const decision of report.decisions) assert.equal(replayTransfer({ policy, decision }).strategy, "reusable");
  assert.doesNotMatch(JSON.stringify(report), /private-|fixture|meter.test|signature|raw-blake3/);
  const hidden = await call("read", {}, { ...mode, visible: false });
  assert.deepEqual(hidden.series.edge, []);
  assert.equal(hidden.n, 2);
  assert.ok(!JSON.stringify(hidden).includes(id));
});

test("oracle: a real loopback client measures a framed batch through SQLite with no request details", async t => {
  const call = await fixture(t), authorize = () => true;
  const mode = { durable: true, now: null, retentionMs: 60_000 };
  const bytes = new Uint8Array(32768).fill(109);
  const file = { kind: "file", format: "bytes", label: "private-note",
    hash: digest(bytes), size: bytes.length, sources: [] };
  const object = descriptor(file), items = [{ id: "private-ask", priority: "boot", args: { ref: object } }];
  const policy = "private-reader";
  const origin = await serveBatch({ items, policy, delta: false }, {
    authorize, policy, resolve: () => ({ object, file, status: "ok" }), source: () => bytes,
  });
  const wire = new Uint8Array(await origin.arrayBuffer());
  const server = createServer((_request, response) => {
    response.writeHead(200, { "content-type": "application/octet-stream" });
    response.write(wire.subarray(0, 4));
    setTimeout(() => response.end(wire.subarray(4)), 10);
  });
  server.listen(0, "127.0.0.1");
  t.after(() => server.close());
  await once(server, "listening");
  const store = new Map();
  const sent = [];
  const result = await loadBatch({ items, authorize, policy, store,
    send: () => fetch("http://127.0.0.1:" + server.address().port + "/private-batch"),
    networkMeter: { async observe(row) {
      sent.push(row);
      return call("write", row, mode);
    } },
  });
  assert.equal(result.metering.bandwidthBytes, wire.length);
  assert.deepEqual(store.get(file.hash), bytes);
  assert.equal(sent.length, 1);
  const [{ bandwidth, latencyMs }] = sent;
  assert.ok(Number.isFinite(bandwidth) && bandwidth > 0 && Number.isFinite(latencyMs) && latencyMs >= 0);
  const report = await call("read", {}, mode);
  assert.deepEqual(report.series.network, [[bandwidth, latencyMs]]);
  t.diagnostic(JSON.stringify({ wireBytes: wire.length, bytesPerMs: bandwidth, latencyMs }));
  assert.doesNotMatch(JSON.stringify([sent, report]), /private-|127\.0\.0\.1|raw-blake3/);
  assert.equal(await call("read", {}, { ...mode, permissions: [] }), "refused");
});

// Independent oracle: construct a signed release with known byte prefixes,
// then sum the encoder's signed lengths per class. All labels lie.
test("SQLite separates verified Wasm and media by actual codec on reusable and custom paths", async t => {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const identity = { actor: "fixture", role: "server" };
  const signer = { ...identity, issued: 1, key: keys.privateKey };
  const trust = { ...identity, key: keys.publicKey };
  const authorize = () => "public", policy = resolveTransferPolicy();
  const known = new Map(), rows = [];
  function add(type, bytes, compressed = false, format = "bytes") {
    const file = { kind: "file", format, label: "private-note-" + rows.length + ".wasm",
      sources: [], size: bytes.length, hash: digest(bytes) };
    const object = descriptor(file);
    known.set(object, type);
    rows.push({ object, file, bytes, compressed, ratio: 1 });
  }
  const prefix = text => Uint8Array.from(text, c => c.charCodeAt(0));
  const wasm = prefix("\0asm\x01\0\0\0");
  assert.ok(WebAssembly.validate(wasm));
  add("wasm", wasm);
  add("wasm", wasm);
  add("wasm", wasm, true);
  add("other", wasm.slice(0, -1));
  add("other", prefix("\0asm\x02\0\0\0"));
  add("other", prefix("RIFF"));
  add("other", prefix("not a binary header"));
  add("image", prefix("\x89PNG\r\n\x1a\n"), true);
  add("image", prefix("RIFF....WEBP"), true);
  add("video", prefix("RIFF....AVI "));
  add("audio", prefix("RIFF....WAVE"));
  add("text", prefix("RIFF....AVI "), false, "text");
  add("json", prefix("{}"), false, "json");
  const call = await fixture(t);
  const mode = { durable: true, now: null, retentionMs: 60_000 };
  const meter = { observe: sample => call("write", sample, mode) };
  const incoming = { policy, expectedVersion: policy.version, authorize, items: rows, meter,
    inputs: { parallel: 4, overheadMs: 1, load: 0.2, bandwidth: 30000, latencyMs: 20,
      assemblyMs: 100, bundleRatio: 0.5 } };
  for (const [index, target] of ["native", "web"].entries()) {
    const reusable = index === 0;
    const signed = await assembleBundle({ items: rows, authorize, signer, target });
    const store = new Map();
    const result = await deliverTransfer({ ...incoming, store, bundle: { signer, trust, target, scope: "private-session" },
      source: ({ object }) => rows.find(row => row.object === object).bytes,
      candidate: reusable ? { ...signed, trust, edgeHot: false } : undefined });
    assert.ok(result.observed);
    assert.equal(result.decision.strategy, reusable ? "reusable" : "custom");
    for (const { file, bytes } of rows) assert.deepEqual(store.get(file.hash), bytes);
    const groups = new Map();
    for (const { object, codec, length } of signed.manifest.items) {
      const type = known.get(object), id = type + "-" + codec;
      const stat = groups.get(id) ?? { type, codec, original: 0, packed: 0 };
      stat.original += rows.find(row => row.object === object).bytes.length;
      stat.packed += length;
      groups.set(id, stat);
    }
    const page = await call("read", { after: index }, { ...mode, permissions: ["aggregate"] });
    assert.equal(page.n, 1);
    assert.equal(page.decisions, undefined);
    assert.doesNotMatch(JSON.stringify(page), /private-|raw-blake3|fixture|signature|\.wasm|RIFF/);
    assert.deepEqual(page.series.compression,
      [...groups.values()].map(row => ({ ...row, ratio: row.packed / row.original })));
    assert.equal(new Set(page.series.compression.map(row => row.type)).size, 7);
    t.diagnostic(JSON.stringify({ strategy: result.decision.strategy, classes: 7,
      groups: page.series.compression.length, wasm: page.series.compression.filter(row => row.type === "wasm") }));
  }
});

// No hand-authored measurement rows. A signed test ABI release, a private
// bundle, an edge read, a local framed response and a chunk repair all use
// the same durable writer. The test host supplies the assignment, never
// the observation or the browser's report arguments.
test("seven measured series retain the admitted build and variant after rebuilding every handle", async t => {
  const sha = bytes => createHash("sha256").update(bytes).digest("hex");
  const module = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "reader", publisher: "test",
    buildSha256: sha(module), abi: "id.roc-web-wasm/v1", expires: Date.now() + 120000,
    route: "first-party", approval: sha("approval"), libraries: [],
    priv: { askedFor: [], canAskFor: [], noAdditional: true } });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record)));
  const admitted = await admit({ record, signature }, { authority: keys.publicKey,
    status: () => "active" }, new AbortController().signal);
  const tags = { ...demoMeterScope(record, sha("settings")), cache: "cold", source: "private-test" };
  assert.equal(tags.buildSha256, admitted.buildSha256);
  const identity = { actor: "test", role: "server" };
  const signer = { ...identity, issued: 1, key: keys.privateKey }, trust = { ...identity, key: keys.publicKey };
  const authorize = () => "public", policy = resolveTransferPolicy();
  const items = Array.from({ length: 10 }, (_, i) => {
    const bytes = i ? new Uint8Array(8192).fill(i) : new Uint8Array(module);
    const file = { kind: "file", format: "bytes", label: "private-part-" + i,
      size: bytes.length, hash: digest(bytes), sources: [] };
    return { bytes, file, object: descriptor(file), ratio: 1, compressed: true };
  });
  const signed = await assembleBundle({ items, authorize, signer });
  const id = signed.hash.slice(-64), call = await fixture(t, id);
  const mode = { durable: true, now: Date.now() + 60000, capacity: 8, tags };
  const meter = { observe: row => call("write", row, mode) };
  const cache = { scope: { upstream: "fixture", tier: "public", session: "private-session" },
    entitled: () => true, classify: authorize };
  const host = { items, policy, expectedVersion: policy.version, authorize, meter, cache,
    inputs: { load: 0.3, parallel: 4, overheadMs: 1, bandwidth: 30000, latencyMs: 20,
      assemblyMs: 100, bundleRatio: 0.5 } };
  const inventory = new Map(Array.from({ length: 512 }, (_, i) => {
    const bytes = new TextEncoder().encode("held-" + i);
    return [digest(bytes), bytes];
  }));
  const summary = await createCacheSummary({ ...cache, held: [...inventory.keys()], measureBloom: true });
  const custom = await deliverTransfer({ ...host, summary, store: inventory,
    source: ({ object }) => items.find(item => item.object === object).bytes,
    bundle: { signer, trust, target: "web", scope: "private-session" } });
  assert.ok(custom.observed && custom.decision.strategy === "custom");
  assert.equal(sha(inventory.get(items[0].file.hash)), admitted.buildSha256);
  const edge = await call.edge(), key = "https://meter.test/private-bundle/" + id;
  await edge.put(key, new EdgeResponse(signed.bytes, { headers: { "cache-control": "public, max-age=60" } }));
  const held = items[1], store = new Map([[held.file.hash, held.bytes]]);
  const reused = await deliverTransfer({ ...host, store, publicBundle: digest => digest === id,
    summary: await createCacheSummary({ ...cache, held: [held.file.hash] }),
    candidate: { ...signed, trust, edge: { cache: edge, key }, edgeHot: false } });
  assert.ok(reused.observed && reused.decision.strategy === "reusable");
  const bytes = new Uint8Array(384 << 10).fill(83).fill(105, 256 << 10);
  const upstream = new Map(), tree = partialStore(upstream);
  const { id: object, file, count } = await storeChunkedObject([bytes], tree, { maxBytes: bytes.length });
  const root = await readChunkManifest(tree, object, file, bytes.length);
  const [hash, size] = (await readChunkGroup(tree, root, 0))[1];
  const target = structuredClone(upstream);
  target.delete(hash);
  const repaired = await deliverTransfer({ ...host, items: [{ object, file, count, ratio: 1 }],
    store: target, tree, report: assert.fail,
    pull: createPullSource({ authorize: id => id === object, lookup: () => ({ file, store: tree }),
      maxObjectBytes: bytes.length }) });
  assert.ok(repaired.observed && repaired.decision.strategy === "partial");
  const app = items[0];
  const batch = await loadBatch({ items: [{ id: "app", priority: "boot", args: { ref: app.object } }],
    policy: "local", authorize: () => true, networkMeter: meter, store: new Map(),
    send: body => serveBatch(body, { policy: "local", authorize: () => true, source: () => app.bytes,
      resolve: () => ({ object: app.object, file: app.file, status: "ok" }) }) });
  assert.equal(sha(batch.items[0].bytes), admitted.buildSha256);
  const overview = await call("overview", 1000, mode);
  assert.deepEqual(overview.tags, tags);
  assert.equal(overview.metrics.assemblyMs.n, 1);
  assert.equal(overview.rates.edge.ratio, 1);
  assert.ok(overview.compression.some(row => row.type === "wasm" && row.n === 2));
  assert.equal(overview.metrics.latencyMs.n, 1);
  assert.equal(overview.rates.waste.numerator, held.file.size);
  assert.equal(overview.rates.bloom.denominator, items.length);
  assert.equal(overview.rates.diff.numerator, size);
  assert.doesNotMatch(JSON.stringify(overview), /private-part|private-session|raw-blake3|signature/);
  const moved = { ...mode, tags: { ...tags, ...demoMeterScope(record, sha("other")) } };
  assert.equal(await call("overview", 1000, moved), "refused");
  assert.equal(await call("read", { decisions: true }, moved), "refused");
  const declined = await call("deliver", {}, moved);
  assert.equal(declined.observed, false);
  assert.ok(declined.valid && declined.transferred > 12);
  assert.deepEqual(await call("overview", 1000, mode), overview);
  await call("wake", {}, { now: mode.now + 2000 });
  assert.deepEqual(await call("inspect"), { n: 0, deadline: null });
});
