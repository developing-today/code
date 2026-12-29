import { sqliteMeter } from "./run-meter-fixture.mjs";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { matchRunParent, measureRunStage, newRunSpan, runTraceParent } from "../player/run-trace.mjs";
import { createRunMeter, runOutcomeLabels } from "../player/run-metering.mjs";
import { graphPageSnapshot } from "../player/graph-pages.mjs";
import { digest } from "../graph/pack.mjs";
import { captureDemo, demoMeterScope, verifyDemo } from "../player/isolation/release-demo.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const source = "metering-test";
const tags = { appId: "fixture", buildSha256: sha("build"), variantHash: sha("variant"), cache: "cold", source };
const complete = { source, elapsedMs: 3.5, partial: false, outcome: "complete", fuel: 5 };

function createWorker(workerData = {}) {
  const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData });
  const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
  thread.on("message", data => adapter.onmessage({ data }));
  thread.on("error", error => adapter.onerror(error));
  return adapter;
}

test("oracle: exact ranks stay missing until the sample covers the upper tail", () => {
  const meter = createRunMeter(tags, { now: () => 1000 });
  assert.deepEqual(meter.report().metrics.fuel, { n: 0, p50: null, p90: null, p99: null });
  assert.equal(meter.report().fps, null);
  for (let n = 1; n <= 100; n++) {
    // Descending inputs ensure the receipt order is independent of rank.
    assert.ok(meter.observe({ ...complete, fuel: 101 - n }));
    const { metrics } = meter.report();
    assert.deepEqual(metrics.fuel, {
      n, p50: n < 2 ? null : 100 - Math.floor(n / 2),
      p90: n < 10 ? null : 100 - Math.floor(n / 10), p99: n < 100 ? null : 99,
    });
    assert.equal(metrics.fetchMs.n, 0);
  }
  assert.equal(meter.read().receipts[0].fuel, 100);
});

test("oracle: retained observations match a sliding log under bursts, wraparound and expiry", () => {
  let at = 100, seed = 37;
  const next = bound => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed % bound;
  };
  const meter = createRunMeter(tags, { now: () => at, capacity: 13, retentionMs: 80, frameCapacity: 7 });
  const log = [], frames = [];
  for (let i = 1; i <= 2000; i++) {
    at += next(8);
    if (next(7) < 5) {
      assert.ok(meter.observe({ ...complete, fuel: i }));
      log.push({ at, fuel: i });
    } else {
      assert.ok(meter.frame(i));
      frames.push({ at, frameMs: i });
    }
    const ms = 1 + next(80);
    const recent = rows => rows.filter(row => row.at > at - ms);
    const window = meter.read(ms);
    assert.deepEqual(window.receipts.map(({ at, fuel }) => ({ at, fuel })), recent(log).slice(-13));
    assert.deepEqual(window.frames, recent(frames).slice(-7));
    assert.deepEqual(window.truncated, { runs: recent(log).length > 13, frames: recent(frames).length > 7 });
    assert.deepEqual([window.since, window.through], [at - ms, at]);
  }
  at += 80;
  assert.equal(meter.report().n, 0);
  assert.deepEqual(meter.read().frames, []);
  assert.throws(() => meter.report(81));
  assert.throws(() => meter.read(0));
});

test("oracle: partial worker counters are lower bounds, parent durations and wire totals remain observed", () => {
  const meter = createRunMeter(tags);
  const startup = {
    start: 100, firstInteractive: 130, fetch: { begin: 100, end: 112.25 },
    verification: { begin: 110, end: 115 }, init: { begin: 115, end: 120 },
  };
  assert.ok(meter.observe(complete, { startup, requests: 3, transferredBytes: 305,
    bootPackReads: 1, bootPackBytes: 55, cacheHits: 0, dependencyBytes: 200, syncs: 0 }));
  assert.ok(meter.observe({ ...complete, partial: true, outcome: "time", fuel: 8000 },
    { requests: 1, transferredBytes: 0, cacheHits: 1, cacheBytes: 123 }));
  assert.ok(meter.observe({ source, partial: false, outcome: "admission", elapsedMs: 1.25 }));
  assert.ok(meter.frame(10) && meter.frame(30));
  const { outcomes, metrics, totals, n, partial, fps } = meter.report();
  assert.deepEqual([n, partial, fps], [3, 1, 50]);
  assert.deepEqual(outcomes, { complete: 1, time: 1, admission: 1 });
  assert.equal(metrics.elapsedMs.n, 3);
  assert.equal(metrics.fuel.n, 1);
  assert.equal(metrics.transferredBytes.p50, 0);
  assert.equal(metrics.frameMs.p50, 10);
  assert.equal(metrics.cacheHits.n, 2);
  assert.equal(metrics.syncBytes.n, 0);
  assert.deepEqual([totals.requests, totals.transferredBytes, totals.cacheHits], [4, 305, 1]);
  assert.deepEqual([totals.syncs, totals.syncBytes], [0, null]);
  const [first, second] = meter.read().receipts;
  assert.deepEqual([first.fetchMs, first.verificationMs, first.initMs, first.firstInteractiveMs], [12.25, 5, 5, 30]);
  assert.equal(second.fuel, 8000);
  assert.equal(second.partial, true);
});

test("oracle: fixed host scopes isolate variants and principals and omit untrusted data", () => {
  const secret = "private/file?token=secret";
  const trace = { traceId: "a".repeat(32), spanId: "b".repeat(16), parentSpanId: "c".repeat(16), baggage: secret };
  const scopes = [tags, { ...tags, variantHash: sha("different") }, { ...tags, cache: "warm" },
    { ...tags, appId: "different" }, { ...tags, buildSha256: sha("other-build") }, tags];
  const meters = scopes.map(t => createRunMeter({ ...t, account: secret }));
  for (const [i, meter] of meters.entries()) {
    const write = meter.observe;
    assert.ok(write({ ...complete, replay: secret, input: secret, ref: secret, appId: secret },
      { requests: i, trace, query: secret, startup: { start: 0, path: secret } }));
  }
  for (const [i, meter] of meters.entries()) {
    const snapshot = meter.read();
    assert.deepEqual(snapshot.tags, scopes[i]);
    assert.deepEqual(snapshot.receipts.map(row => row.requests), [i]);
    assert.equal(snapshot.receipts[0].traceId, trace.traceId);
    assert.equal(JSON.stringify(snapshot).includes(secret), false);
    assert.equal(JSON.stringify(meter.report()).includes(trace.traceId), false);
    assert.throws(() => { snapshot.receipts[0].fuel = 123; });
    snapshot.receipts.pop();
    assert.equal(meter.report().n, 1);
  }
});

test("oracle: reject malformed data without widening cardinality or inventing measurements", () => {
  for (const change of [{ appId: "/private" }, { buildSha256: "latest" }, { variantHash: "" }, { cache: "guess" }])
    assert.throws(() => createRunMeter({ ...tags, ...change }));
  for (const setting of [{ capacity: Infinity }, { retentionMs: 0 }, { frameCapacity: 1e9 }])
    assert.throws(() => createRunMeter(tags, setting));
  const meter = createRunMeter(tags);
  for (const change of [{ outcome: "secret" }, { source: "elsewhere" }, { fuel: -1 },
    { elapsedMs: NaN }, { partial: true }, { outcome: "time" }])
    assert.equal(meter.observe({ ...complete, ...change }), false);
  for (const context of [{ requests: 0.5 }, { transferredBytes: Infinity }, { trace: { traceId: "private" } },
    { startup: { start: 1, firstInteractive: 0 } }, { startup: { start: 0, fetch: { begin: 8, end: 2 } } }])
    assert.equal(meter.observe(complete, context), false);
  assert.equal(meter.frame(0), false);
  assert.equal(meter.report().n, 0);
  assert.deepEqual(meter.report().lifetimeLoss,
    { droppedRuns: 11, droppedFrames: 1, overwrittenRuns: 0, overwrittenFrames: 0 });
});

test("oracle: receipts match the isolation worker, and a dropped receipt cannot authorize a run", async t => {
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  const buildSha256 = sha(bytes);
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: tags.appId, publisher: "probe", buildSha256,
    expires: Date.now() + 60_000, abi: "id.roc-web-wasm/v1", route: "first-party", approval: buildSha256,
    libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record)));
  const meter = createRunMeter({ ...tags, buildSha256 });
  function run(outputBytes, observe) {
    return runIsolated({ bytes, record, signature }, {
      authority: keys.publicKey, status: () => "active", budget: { source, outputBytes }, observe, createWorker,
    });
  }
  const success = await run(2, meter.observe), refusal = await run(1, meter.observe);
  assert.equal(success.ok, true);
  assert.equal(refusal.reason, "outputBytes");
  const { receipts } = meter.read();
  assert.deepEqual(receipts.map(({ at, ...receipt }) => ({ ...receipt, source })),
    [success.metering, refusal.metering]);
  // The first wants read exhausts the second worker's output limit.
  const { metrics } = meter.report();
  assert.equal(metrics.verificationMs.n, 2);
  assert.equal(metrics.instantiateMs.n, 2);
  assert.equal(metrics.initMs.n, 1);
  assert.equal(metrics.actionsMs.n, 0);
  assert.equal(metrics.firstViewMs.n, 0);
  const lost = await run(1, receipt => meter.observe(receipt, { requests: -1 }));
  assert.equal(lost.reason, refusal.reason);
  assert.equal(meter.report().lifetimeLoss.droppedRuns, 1);
  assert.equal(meter.report().n, 2);

  // A real isolated worker terminates before its async telemetry write.
  // Hold only the observer's completion, never the enforcement decision.
  const call = await sqliteMeter(t, tags);
  const pinned = { ...tags, buildSha256 };
  const writes = [];
  const store = roles => receipt => {
    writes.push(call("observe", [receipt], { tags: pinned, roles }));
  };
  const accepted = await run(2, store(["write"]));
  assert.equal(accepted.ok, true);
  await Promise.all(writes);
  const denied = await run(1, store(["write"]));
  assert.equal(denied.reason, "outputBytes");
  const missing = await run(1, store([]));
  assert.equal(missing.reason, denied.reason);
  assert.deepEqual(await Promise.all(writes), [true, true, false]);
  const stored = await call("read", [], { tags: pinned, roles: ["receipts"] });
  assert.deepEqual(stored.receipts.map(({ at, ...receipt }) => ({ ...receipt, source })),
    [accepted.metering, denied.metering]);
});

test("oracle: signed demo runs and retries aggregate only under the exact build, pins and settings", async () => {
  const bytes = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const release = async expires => {
    const record = JSON.stringify({
      schema: "id.roc.admission/v1", app: tags.appId, publisher: "probe", buildSha256: sha(bytes),
      expires, abi: "id.roc-web-wasm/v1", route: "first-party", approval: sha("owned"),
      libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true },
    });
    const signed = await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record));
    return { bytes, record, signature: new Uint8Array(signed) };
  };
  const first = await release(Date.now() + 120_000), renewed = await release(Date.now() + 240_000);
  const settingsHash = sha("settings"), different = sha("changed");
  const scope = demoMeterScope(first.record, settingsHash);
  assert.deepEqual(demoMeterScope(renewed.record, settingsHash), scope);
  const moved = JSON.stringify({ ...JSON.parse(first.record), libraries: [{ id: "lib", sha256: different }] });
  assert.notEqual(demoMeterScope(moved, settingsHash).variantHash, scope.variantHash);
  const other = demoMeterScope(first.record, different);
  assert.notEqual(other.variantHash, scope.variantHash);
  const meter = createRunMeter({ ...scope, cache: "unknown", source });
  const second = createRunMeter({ ...other, cache: "unknown", source });
  const host = { authority: keys.publicKey, status: () => "active", budget: { source },
    createWorker, settingsHash, observe: meter.observe };
  const secret = "private argument <do not export>";
  const demo = await captureDemo(first, host, {
    seed: "13", actions: [{ op: "touch", participant: 1, text: secret }],
  });
  const replay = policy => verifyDemo(renewed, policy, demo.object.id, demo.object.bytes);
  const checked = await replay(host);
  assert.deepEqual(checked.summary, demo.summary);
  const expected = [...demo.metering, ...checked.metering];
  const { receipts } = meter.read();
  const passes = ["run", "reload", "replay"];
  assert.deepEqual(receipts.map(row => row.demoPass), [...passes, ...passes]);
  assert.deepEqual(receipts.map(({ at, demoPass, ...receipt }) => ({ ...receipt, source })), expected);
  for (const row of receipts) {
    for (const key of ["verificationMs", "instantiateMs", "initMs", "actionsMs"])
      assert.ok(Number.isFinite(row[key]) && row[key] >= 0, key);
    const startup = row.verificationMs + row.instantiateMs + row.initMs;
    assert.ok(startup + row.actionsMs <= row.elapsedMs);
    if (row.demoPass === "reload") assert.equal(row.firstViewMs, undefined);
    else assert.ok(row.firstViewMs >= startup && row.firstViewMs <= row.elapsedMs);
  }
  const report = meter.report();
  assert.equal(report.n, 6);
  for (const [index, pass] of passes.entries()) {
    const { metrics, n } = report.demo[pass];
    assert.equal(n, 2);
    for (const key of ["verificationMs", "instantiateMs", "initMs", "actionsMs"])
      assert.deepEqual(metrics[key], { n: 2, p50: Math.min(expected[index][key], expected[index + 3][key]),
        p90: null, p99: null });
    assert.equal(metrics.firstViewMs.n, pass === "reload" ? 0 : 2);
  }
  for (const key of ["fetchMs", "firstInteractiveMs", "frameMs", "transferredBytes"])
    assert.equal(report.metrics[key].n, 0);
  assert.equal(report.fps, null);
  for (const value of [secret, settingsHash, demo.object.id, first.signature.toString()])
    assert.equal(JSON.stringify([meter.read(), report]).includes(value), false);

  // A caller routing the wrong variant to this meter loses telemetry only.
  const variant = { ...host, settingsHash: different };
  assert.deepEqual((await replay(variant)).summary, demo.summary);
  assert.equal(meter.report().n, 6);
  assert.equal(meter.report().lifetimeLoss.droppedRuns, 3);
  await replay({ ...variant, observe: second.observe });
  assert.equal(second.report().n, 3);
  assert.deepEqual(second.report().tags.variantHash, other.variantHash);
  await assert.rejects(verifyDemo({ ...renewed, signature: new Uint8Array(64) },
    host, demo.object.id, demo.object.bytes), /admission/);
  const after = meter.report();
  assert.deepEqual(after.demo.run.outcomes, { complete: 2, admission: 1 });
  assert.equal(after.demo.run.metrics.verificationMs.n, 2);
  assert.equal(after.demo.reload.n, 2);
  assert.equal(after.demo.replay.n, 2);
});

test("oracle: malformed worker stages, unknown demo passes and mismatched releases are dropped", () => {
  const meter = createRunMeter(tags);
  for (const change of [{ verificationMs: -1 }, { initMs: NaN }, { firstViewMs: Infinity },
    { instantiateMs: "private" }, { actionsMs: null }])
    assert.equal(meter.observe({ ...complete, ...change }), false);
  for (const change of [{ demoPass: "unbounded" }, { appId: "other" }, { buildSha256: sha("changed") },
    { variantHash: sha("moved") }])
    assert.equal(meter.observe(complete, { ...tags, demoPass: "run", ...change }), false);
  assert.equal(meter.report().n, 0);
  assert.equal(meter.report().lifetimeLoss.droppedRuns, 9);
});

test("the SQLite host meter preserves scoped full-resolution data across handles and separates raw access", async t => {
  const call = await sqliteMeter(t, tags);
  const secret = "a private graph path or replay";
  const trace = { traceId: "a".repeat(32), spanId: "b".repeat(16), parentSpanId: "c".repeat(16), baggage: secret };
  assert.equal(await call("report", [], { roles: ["aggregate"] }), "refused");
  const memory = createRunMeter(tags, { now: () => 4000, retentionMs: 2000, capacity: 3, frameCapacity: 4 });
  for (const elapsedMs of [0.125, 1.5, 7, 11.75]) {
    const values = [{ ...complete, elapsedMs, replay: secret }, { requests: 2, transferredBytes: 108, trace,
      startup: { start: 1, firstInteractive: 12.2, path: secret }, ...tags, demoPass: "run" }];
    assert.equal(await call("observe", values), true);
    memory.observe(...values);
  }
  const frames = [3.01, 4.25, 4.125, 17.2, 15.0, 16.5];
  assert.equal(await call("frames", [frames]), true);
  for (const ms of frames) memory.frame(ms);
  const raw = await call("read", [], { roles: ["receipts"] });
  assert.deepEqual(raw, memory.read());
  assert.equal(JSON.stringify(raw).includes(secret), false);
  const report = await call("report", [], { roles: ["aggregate"] });
  assert.deepEqual(report, memory.report());
  assert.equal(JSON.stringify(report).includes(trace.traceId), false);
  assert.equal(await call("read", [], { roles: ["aggregate"] }), "refused");
  assert.equal(await call("report", [], { roles: ["write"] }), "refused");
  assert.equal(await call("observe", [complete], { roles: [] }), false);
  assert.equal(await call("read", [], { scope: sha("someone else") }), "refused");
  for (const change of [{ variantHash: sha("alt") }, { cache: "warm" }, { source: "other" }])
    assert.equal(await call("read", [], { tags: { ...tags, ...change } }), "refused");
  assert.equal(await call("read", [], { at: 3999 }), "refused");
  assert.equal(await call("prune", []), 6000);
  assert.equal(await call("prune", [], { at: 6000, roles: ["write"] }), "refused");
  assert.equal(await call("prune", [], { at: 6000 }), null);
  assert.equal((await call("read", [], { at: 6000 })).receipts.length, 0);
});

test("SQLite collection rejects malformed batches atomically and keeps interrupted worker counters out of percentiles", async t => {
  const call = await sqliteMeter(t, tags);
  assert.equal(await call("observe", [{ ...complete, fuel: -1 }]), false);
  assert.equal(await call("frames", [[1, 2, -1]]), false);
  assert.equal(await call("frames", [Array(257).fill(1)]), false);
  const window = await call("read", []);
  assert.deepEqual(window.frames, []);
  assert.deepEqual(window.receipts, []);
  assert.equal(window.lifetimeLoss.droppedFrames, 260);
  assert.equal(window.lifetimeLoss.droppedRuns, 1);
  assert.equal(await call("observe", [{ ...complete, outcome: "time", partial: true }]), true);
  const report = await call("report", []);
  assert.equal(report.partial, 1);
  assert.equal(report.metrics.fuel.n, 0);
  assert.equal(report.outcomes.time, 1);
});

test("a measured failure, broken telemetry and untrusted trace headers cannot change execution", async () => {
  const seen = [];
  const a = newRunSpan(), b = newRunSpan(a);
  assert.equal(a.traceId, b.traceId);
  assert.equal(b.parentSpanId, a.spanId);
  const header = runTraceParent(a);
  assert.deepEqual(matchRunParent(header, a), a);
  for (const invalid of [header.toUpperCase(), header + " baggage", runTraceParent(b), null])
    assert.throws(() => matchRunParent(invalid, a));
  const expected = new Error("private path");
  await assert.rejects(measureRunStage({ stage: "demo", observe: row => seen.push(row), parent: b },
    () => { throw expected; }), err => err === expected);
  assert.equal(seen[0].outcome, "failed");
  assert.equal(JSON.stringify(seen).includes(expected.message), false);
  const value = {};
  for (const broken of [{ observe() { throw expected; } }, { observe: async () => { throw expected; } },
    { parent: {} }, { now() { throw expected; } }, { counters() { throw expected; } }]) {
    let called = 0;
    assert.equal(await measureRunStage({ ...broken, stage: "fetch" }, () => { ++called; return value; }), value);
    assert.equal(called, 1);
  }
});

test("workerd joins a browser trace to a server query, preserves access boundaries and reports stage costs", async t => {
  const call = await sqliteMeter(t, tags);
  const secret = "private graph query argument";
  const deployment = sha("release"), instance = sha("instance");
  const origin = component => ({ component, deployment, instance, name: secret });
  const pending = [];
  const receive = component => input => {
    pending.push(call("span", [origin(component), { ...input, component: "peer", raw: secret }],
      { roles: ["write", "span"] }));
  };
  const cold = await measureRunStage({ stage: "startup", observe: receive("browser") }, async root => {
    const parent = matchRunParent(runTraceParent(root), root);
    return measureRunStage({ parent, stage: "fetch", observe: receive("server"),
      counters: result => ({ requests: 1, transferredBytes: result.byteLength }) }, async remote =>
      measureRunStage({ parent: remote, stage: "query", query: "get", observe: receive("graph") },
        () => new TextEncoder().encode(secret)));
  });
  assert.equal(cold.length, secret.length);
  assert.deepEqual(await Promise.all(pending), [true, true, true]);
  const { spans } = await call("spans", [], { roles: ["receipts"] });
  const [graph, server, browser] = spans;
  assert.deepEqual(spans.map(s => s.component), ["graph", "server", "browser"]);
  assert.equal(new Set(spans.map(r => r.traceId)).size, 1);
  assert.equal(server.parentSpanId, browser.spanId);
  assert.equal(graph.parentSpanId, server.spanId);
  assert.equal(server.transferredBytes, cold.length);
  assert.equal(JSON.stringify(spans).includes(secret), false);
  const summary = await call("stages", [1500, { deployment, instance }], { roles: ["aggregate"] });
  assert.equal(summary.n, 3);
  assert.equal(summary.series[1].totals.transferredBytes, cold.length);
  assert.equal(JSON.stringify(summary).includes(graph.traceId), false);
  assert.equal(JSON.stringify(summary).includes(instance), false);
  assert.equal((await call("stages", [1500, { instance: sha("other") }])).n, 0);
  assert.equal((await call("stages", [1500, { query: "get" }])).n, 1);
  assert.equal(await call("stages", [1500, { query: secret }]), "refused");
  assert.equal(await call("spans", [], { roles: ["aggregate"] }), "refused");
  assert.equal(await call("stages", [], { roles: ["receipts"] }), "refused");
  const event = { trace: newRunSpan(), stage: "sync", outcome: "complete", elapsedMs: 0.125 };
  assert.equal(await call("span", [origin("peer"), event], { roles: ["write"] }), false);
  for (const change of [{ query: secret }, { stage: "secret" }, { elapsedMs: -1 }, { trace: {} }])
    assert.equal(await call("span", [origin("peer"), { ...event, ...change }], { roles: ["write", "span"] }), false);
  assert.equal((await call("stages", [])).lifetimeLoss.droppedSpans, 4);
  assert.equal((await call("report", [])).n, 0);
  assert.equal((await call("stages", [], { at: 6000 })).n, 0);
});

test("the private actor prunes raw samples when idle without a read or another write", async t => {
  const call = await sqliteMeter(t, tags);
  const opts = { durable: true, at: null, options: { retentionMs: 1200 } };
  const { accepted, readings } = await call("timed", [complete], opts);
  assert.equal(accepted, true);
  const first = await call("inspect", [], opts);
  assert.equal(first.rows, 1);
  // An asynchronous alarm reservation precedes the ingest transaction.
  // Its timestamp can be earlier. Each deadline is still exact.
  assert.equal(readings.length, 2);
  assert.equal(first.deadline, readings[0] + 1200);
  assert.equal(first.oldest, readings[1]);
  assert.ok(first.deadline <= first.oldest + 1200);
  const deadline = Date.now() + 12_000;
  // This probe is a direct count of rows on disk. It never opens a meter
  // or executes expiry logic. Only workerd can invoke the alarm here.
  let after;
  do {
    await new Promise(resolve => setTimeout(resolve, 100));
    after = await call("inspect", [], opts);
    if (!after.rows) break;
  } while (Date.now() < deadline);
  assert.deepEqual(after, { rows: 0, deadline: null, oldest: null });
});

test("idle maintenance follows the persisted deadline through bursts, access changes and partial expiry", async t => {
  const call = await sqliteMeter(t, tags);
  const base = Date.now() + 120_000;
  const mode = { durable: true, at: base };
  const inspect = () => call("inspect", [], mode);
  const maintenance = at => call("wake", [], { ...mode, at, roles: [] });
  const site = { component: "server", deployment: sha("deploy"), instance: sha("partition") };
  const span = { stage: "fetch", trace: newRunSpan(), outcome: "complete", elapsedMs: 2.25 };
  assert.equal(await call("frames", [[1, 2, 3]], { ...mode, failSchedule: true }), false);
  assert.deepEqual(await inspect(), { rows: 0, deadline: null, oldest: null });
  assert.equal(await call("frame", [2], { ...mode, roles: [] }), false);
  assert.equal((await inspect()).deadline, null);
  assert.equal(await call("observe", [complete], mode), true);
  const second = { ...mode, at: base + 800 };
  assert.equal(await call("frames", [[5, 6]], second), true);
  assert.equal(await call("span", [site, span], second), false);
  assert.equal(await call("span", [site, span], { ...second, roles: ["write", "span"] }), true);
  assert.deepEqual(await inspect(), { rows: 4, deadline: base + 2000, oldest: base });
  assert.equal(await call("observe", [complete], { ...second, scope: sha("another") }), "refused");
  assert.equal(await call("observe", [complete], { ...second, options: { retentionMs: 99 } }), "refused");
  await maintenance(base - 500);
  assert.equal((await inspect()).deadline, base + 2000);
  await maintenance(base + 2000);
  assert.deepEqual(await inspect(), { rows: 3, deadline: base + 2800, oldest: base + 800 });
  await maintenance(base + 2800);
  assert.deepEqual(await inspect(), { rows: 0, deadline: null, oldest: null });
  const empty = await call("read", [], { ...mode, at: base + 2800, roles: ["receipts"] });
  assert.equal(empty.lifetimeLoss.droppedFrames, 3);
  assert.equal(await call("frame", [12], { ...mode, at: base + 3000 }), true);
  assert.equal((await inspect()).deadline, base + 5000);
});

test("workerd builds redacted deployment, instance and query views from one authorized window", async t => {
  const call = await sqliteMeter(t, tags);
  const site = (deployment, instance) => ({ deployment: sha(deployment), instance: sha(instance) });
  const sites = [site("one", "a"), site("one", "b"), site("two", "a"), site("retired", "c")];
  const trace = newRunSpan();
  const add = (i, query, elapsedMs, outcome = "complete") =>
    call("span", [{ component: "peer", ...sites[i] }, { query, elapsedMs, stage: "sync",
      outcome, trace: newRunSpan(trace), ...(outcome === "complete" && { requests: 1, transferredBytes: elapsedMs }) }],
    { roles: ["write", "span"] });
  for (const event of [[0, "pull", 11], [0, "push", 1], [2, "pull", 5, "failed"], [1, "pull", 3]])
    assert.equal(await add(...event), true);
  const args = [1000, sites], reader = { roles: ["aggregate"], at: 4100 };
  for (const roles of [[], ["receipts"], ["write", "span"]])
    assert.equal(await call("views", args, { roles }), "refused");
  for (const bad of [[sites[0], sites[0]], [{ ...sites[1], deployment: "private" }], Array(17).fill(sites[0])])
    assert.equal(await call("views", [1000, bad], reader), "refused");
  assert.equal(await call("views", args, { ...reader, tags: { ...tags, cache: "warm" } }), "refused");
  assert.equal(await call("views", args, { ...reader, scope: sha("other") }), "refused");
  const result = await call("views", args, reader);
  assert.deepEqual([result.tags, result.since, result.through], [tags, 3100, 4100]);
  for (const secret of [trace.traceId, "spanId", "traceId", "private", ...sites.flatMap(Object.values)])
    assert.equal(JSON.stringify(result).includes(secret), false);
  const [app, first, a, b, second, otherA, retired, c, pull, push] = result.views;
  assert.deepEqual(result.views.map(view => view.n), [4, 3, 2, 1, 1, 1, 0, 0, 3, 1]);
  assert.deepEqual([app.level, first.level, a.level, b.instanceNumber, second.deploymentNumber,
    otherA.instanceNumber, retired.level, c.level, pull.query, push.query],
  ["app", "deployment", "instance", 2, 2, 3, "deployment", "instance", "pull", "push"]);
  assert.deepEqual(app.series[0].metrics.elapsedMs, { n: 4, p50: 3, p90: null, p99: null });
  assert.equal(pull.series[0].failed, 1);
  assert.equal(pull.series[0].totals.transferredBytes, 14);
  assert.equal(otherA.series[0].totals.transferredBytes, null);
  assert.equal(a.series[0].totals.transferredBytes, 12);
  assert.equal((await call("views", args, { ...reader, at: 5000 })).views.every(view => view.n === 0), true);
});

test("workerd limits current totals to admitted pairs and keeps app and query history", async t => {
  const call = await sqliteMeter(t, tags);
  const site = (a, b) => ({ deployment: sha(a), instance: sha(b) });
  const first = site("one", "a"), retired = site("one", "b"), second = site("two", "a");
  const write = (origin, at, elapsedMs) => call("span", [{ component: "graph", ...origin },
    { stage: "query", query: "get", trace: newRunSpan(), outcome: "complete", elapsedMs, transferredBytes: elapsedMs }],
  { at, roles: ["write", "span"] });
  for (const sample of [[first, 4000, 100], [retired, 4100, 200], [first, 4200, 11], [second, 4300, 13]])
    assert.equal(await write(...sample), true);
  const sites = [{ ...retired, admittedAt: 0, expiresAt: 4400 },
    { ...first, admittedAt: 4200, expiresAt: 4500 }, second,
    { ...site("future", "d"), admittedAt: 4500, expiresAt: 4600 }];
  const read = (instances, args = [1000], roles = ["aggregate", "roster"], at = 4400) =>
    call("views", args, { at, roles, options: { retentionMs: 2000, capacity: 3, frameCapacity: 4, sites: instances } });
  for (const bad of [undefined, null, [...sites, retired], [{ ...first, admittedAt: 1 }],
    [{ ...first, expiresAt: 2 }], [{ ...first, admittedAt: 2, expiresAt: 2 }],
    [{ ...first, admittedAt: -1, expiresAt: 2 }], [{ ...first, admittedAt: 0, expiresAt: 3.5 }]])
    assert.equal(await read(bad), "refused");
  assert.equal(await read(sites, [1000, [retired]]), "refused");
  assert.equal(await read(sites, [1000], ["roster", "receipts"]), "refused");
  assert.equal(await read(sites, [1000], ["roster", "aggregate", "withdraw"]), "refused");
  const result = await read(sites);
  assert.deepEqual(result.views.map(v => v.n), [4, 1, 1, 1, 1, 4]);
  assert.deepEqual(result.views.map(v => v.series[0].totals.transferredBytes), [324, 11, 11, 13, 13, 324]);
  assert.deepEqual(result.views.filter(v => v.level === "instance").map(v => v.instanceNumber), [1, 2]);
  for (const hidden of ["admittedAt", "expiresAt", first.deployment, retired.instance, second.deployment])
    assert.equal(JSON.stringify(result).includes(hidden), false);
  assert.deepEqual((await read([])).views.map(v => v.n), [4, 4]);
  assert.deepEqual((await read(sites, [1000], ["aggregate", "roster"], 4500)).views.map(v => v.n),
    [4, 1, 1, 0, 0, 4]);
});

// Browser samples use a separate grant. The durable actor owns all tags,
// persistence, ingestion times and lifetime. This is a private fixture.
test("the durable listing collector validates signed boot stages independently of worker verification", async t => {
  const identity = { ...tags, cache: "partial" };
  const send = await sqliteMeter(t, identity);
  const mode = { at: null, durable: true, roles: ["write", "listing"],
    options: { retentionMs: 900_000, capacity: 12, frameCapacity: 8 } };
  const row = { elapsedMs: 40, partial: false, outcome: "complete", demoPass: "run",
    bootMs: 28, fetchMs: 12, packVerificationMs: 5, verificationMs: 3, bootPackBytes: 32, cacheHits: 1 };
  const write = item => send("listing", [identity, item], mode);
  for (const extra of [{ bootMs: 2 }, { packVerificationMs: -1 }, { packVerificationMs: 30 },
    { demoPass: "unknown" }, { variantHash: identity.variantHash }, { demo: "private" }])
    assert.equal(await write({ ...row, ...extra }), false);
  assert.equal(await write(row), true);
  const report = await send("report", [], { ...mode, roles: ["aggregate"] });
  assert.equal(report.demo.run.n, 1);
  assert.equal(report.demo.run.totals.bootPackBytes, 32);
  const { receipts } = await send("read", [], { ...mode, roles: ["receipts"] });
  const [{ at, ...observed }] = receipts;
  assert.deepEqual(observed, row);
});

test("listing actor accepts only the admitted epoch and measured fields across restarts", async t => {
  const send = await sqliteMeter(t, tags);
  const options = { retentionMs: 900_000, capacity: 12, frameCapacity: 8 };
  const mode = { at: null, durable: true, roles: ["write", "listing"], options };
  const row = { elapsedMs: 9.5, partial: false, outcome: "complete", fuel: 321, firstInteractiveMs: 10,
    fetchMs: 3, requests: 1, transferredBytes: 700, initMs: 2.5 };
  assert.equal(await send("listing", [tags, row], mode), true);
  for (const override of [{ appId: "other" }, { source: "other" }, { cache: "warm" },
    { buildSha256: sha("other") }, { variantHash: sha("other") }, { browser: "private" }]) {
    assert.equal(await send("listing", [{ ...tags, ...override }, row], mode), false);
  }
  for (const extra of [{ action: "private" }, { at: 42 }, { traceId: "a".repeat(32) },
    { elapsedMs: -1 }, { partial: true }, { requests: -1 }, { fetchMs: 99 }]) {
    assert.equal(await send("listing", [tags, { ...row, ...extra }], mode), false);
  }
  for (const roles of [["write"], ["listing"], []]) {
    assert.equal(await send("listing", [tags, row], { ...mode, roles }), false);
  }
  assert.equal(await send("report", [], mode), "refused");
  const report = await send("report", [], { ...mode, roles: ["aggregate"] });
  assert.equal(report.n, 1);
  assert.equal(report.metrics.firstInteractiveMs.n, 1);
  assert.equal(report.totals.transferredBytes, 700);
  assert.equal(report.outcomes.complete, 1);
  const stats = await send("inspect", [], mode);
  assert.equal(stats.rows, 1);
  assert.ok(stats.deadline >= stats.oldest);
});

test("listing frame batches preserve exact intervals under both grants and reject invalid inputs atomically", async t => {
  const send = await sqliteMeter(t, tags);
  const options = { retentionMs: 900_000, capacity: 12, frameCapacity: 512 };
  const mode = { at: null, durable: true, roles: ["write", "listing"], options };
  const frames = Array.from({ length: 256 }, (_, i) => 8 + i / 10);
  assert.equal(await send("listing-frames", [tags, frames], mode), true);
  for (const override of [{ appId: "other" }, { source: "other" }, { cache: "warm" },
    { buildSha256: sha("other") }, { variantHash: sha("other") }, { user: "private" }])
    assert.equal(await send("listing-frames", [{ ...tags, ...override }, [5]], mode), false);
  for (const invalid of [[], null, "text", [7, 0], [7, -1], [7, { at: 1 }], [7, "private"], [...frames, 1]])
    assert.equal(await send("listing-frames", [tags, invalid], mode), false);
  for (const roles of [["write"], ["listing"], []])
    assert.equal(await send("listing-frames", [tags, [5]], { ...mode, roles }), false);
  const read = await send("read", [], { ...mode, roles: ["receipts"] });
  assert.deepEqual(read.frames.map(row => row.frameMs), frames);
  assert.equal(read.receipts.length, 0);
  const report = await send("report", [], { ...mode, roles: ["aggregate"] });
  assert.deepEqual(report.metrics.frameMs,
    { n: 256, p50: frames[127], p90: frames[230], p99: frames[253] });
  assert.equal(report.n, 0);
  assert.equal(report.fps, 1000 * frames.length / frames.reduce((a, b) => a + b, 0));
  assert.equal((await send("inspect", [], mode)).rows, 256);
});

test("oracle: real graph and admission refusals survive the listing grant without exposing request data", async t => {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const encode = value => new TextEncoder().encode(value);
  const query = "search:private-query", item = digest(encode("private-item"));
  const snapshot = graphPageSnapshot(query, [item], 2), ref = snapshot.ref;
  const page = { ref, query, limit: 1, cursor: null };
  const scope = { op: "graph.get", ref };
  const graph = { policy: "test", resolve: () => ({ visibility: "public" }),
    pages: { maxPageSize: 2, visible: () => true, resolve: () => snapshot } };
  async function run(code, { args = page, budget, publicGraph = graph, askedFor = [scope] } = {}) {
    const wants = JSON.stringify({ requests: [{ cap: "graph.get", id: "private-request", args }] });
    const bytes = buildSyntheticRocWasmBytes({}, { wants });
    const record = JSON.stringify({ schema: "id.roc.admission/v1", app: tags.appId, publisher: "test",
      expires: Date.now() + 60_000, abi: "id.roc-web-wasm/v1", route: "first-party", libraries: [],
      buildSha256: sha(bytes), approval: sha(bytes), priv: { askedFor, canAskFor: [], noAdditional: true } });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, encode(record)));
    const identity = { ...demoMeterScope(record), source, cache: "unknown" };
    const meter = createRunMeter(identity);
    const outcome = await runIsolated({ record, signature, bytes, actions: [{ op: "effects" }] }, {
      authority: keys.publicKey, status: () => "active", grants: new Set([ref]), publicGraph,
      budget: { source, ...budget }, observe: meter.observe, createWorker: () => createWorker({ missing: true }),
    });
    assert.equal(outcome.reason, code);
    assert.equal(outcome.metering.outcome, code);
    if (budget?.source) {
      assert.equal(outcome.metering.source, undefined);
      assert.equal(meter.report().n, 0);
      return;
    }
    assert.equal(outcome.metering.source, source);
    assert.deepEqual(meter.report().outcomes, { [code]: 1 });
    assert.equal(meter.report().lifetimeLoss.droppedRuns, 0);
    const [{ at, ...row }] = meter.read().receipts;
    return { identity, row };
  }

  await run("budget", { budget: { pages: 0 } });
  await run("budget", { budget: { source: "private/budget" } });
  await run("duplicate-scope", { askedFor: [scope, scope] });
  await run("not_found", { args: { ref }, publicGraph: null });
  await run("cursor", { args: { ...page, cursor: { position: "1", context: ref } } });
  await run("bad_page", { publicGraph: { ...graph, pages: { ...graph.pages, resolve: () => null } } });
  const { identity, row } = await run("maxObjectBytes", { budget: { maxObjectBytes: 1 } });
  const call = await sqliteMeter(t, identity);
  const request = (action, args, roles) => call(action, args, { roles, durable: true, at: null,
    options: { retentionMs: 900000, capacity: 8, frameCapacity: 8 } });
  const publish = sample => request("listing", [identity, sample], ["write", "listing"]);
  assert.equal(await publish(row), true);
  for (const outcome of ["private/error", "__proto__", "constructor", ["cursor"]])
    assert.equal(await publish({ ...row, outcome }), false);
  assert.equal(await request("report", [], ["write", "listing"]), "refused");
  assert.equal(await request("read", [], ["aggregate"]), "refused");
  const report = await request("report", [], ["aggregate"]);
  assert.deepEqual(report.outcomes, { maxObjectBytes: 1 });
  assert.equal(report.metrics.elapsedMs.n, 1);
  assert.equal(report.metrics.effects.n, 1);
  assert.equal(report.lifetimeLoss.droppedRuns, 0);
  for (const secret of [query, ref, item, "private-request", "private/error"])
    assert.ok(!JSON.stringify(report).includes(secret));
});

test("oracle: each dashboard outcome is legal only with its assigned completion state", () => {
  const interrupted = new Set(["worker", "time", "cancelled", "revoked", "disconnected"]);
  const meter = createRunMeter(tags);
  for (const [outcome, label] of Object.entries(runOutcomeLabels)) {
    assert.ok(typeof label === "string" && label.length);
    const partial = interrupted.has(outcome);
    assert.equal(meter.observe({ ...complete, outcome, partial }), true, outcome);
    assert.equal(meter.observe({ ...complete, outcome, partial: !partial }), false, outcome);
  }
  assert.deepEqual(Object.keys(meter.report().outcomes).sort(), Object.keys(runOutcomeLabels).sort());
});
