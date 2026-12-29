// Browser oracles: real monitored workers, host transfer accounting,
// exact nearest ranks on a separate control variant, and withdrawal.
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

import { sqliteMeter } from "./run-meter-fixture.mjs";
import { transferOverview } from "../src/transfer-overview.mjs";
import { loadBatch, serveBatch } from "../graph/batch.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { matchRunParent, measureRunStage, newRunSpan, stageViews } from "../player/run-trace.mjs";

// The route is the private app host. Read the exact content-addressed
// module through a checked batch and return only the verified bytes.
async function loadModule(parent, observe, networkMeter) {
  const file = { kind: "file", format: "bytes", label: "module", hash: digest(bytes),
    size: bytes.length, sources: [] };
  const object = descriptor(file);
  const policy = "private-dashboard", authorize = () => true;
  const items = [{ id: "app", args: { ref: object }, priority: "boot" }];
  const budget = { maxObjectBytes: 24 << 20, bandwidthBytes: 32 << 20,
    outputBytes: 32 << 20, inFlightBytes: 32 << 20, effects: 128 };
  const batch = await measureRunStage({ parent, stage: "fetch", observe: observe("server"),
    counters: result => ({ requests: 1, transferredBytes: result.metering.dataBytes }) }, remote =>
    measureRunStage({ parent: remote, stage: "query", query: "batch", observe: observe("graph"),
      counters: result => ({ requests: result.metering.requests, transferredBytes: result.metering.bandwidthBytes }) },
    () => loadBatch({ policy, authorize, items, budget, networkMeter, store: new Map(),
      send: body => serveBatch(body, { policy, authorize, budget,
        resolve: ({ ref }) => ref === object ? { status: "ok", file, object } : { status: "not-held" },
        source: item => {
          assert.equal(item.object, object);
          return bytes;
        },
      }),
    })));
  assert.equal(batch.items[0].status, "ok");
  return Buffer.from(batch.items[0].bytes);
}

const dir = process.env.ID_OWNED_PLAYER;
const app = dir ? "checklist" : "abi-fixture";
const bytes = dir ? await readFile(join(dir, "apps/checklist-web.wasm")) :
  Buffer.from(buildSyntheticRocWasmBytes({}, { wants: "{}" }));
// The web app's own Roc files in this checkout. No shared framework,
// toolchain, private file names or source text crosses the browser bridge.
const sourceLengths = dir ? await Promise.all(["web/main.roc", "core/main.roc", "core/App.roc"]
  .map(async name => (await readFile(join("../id/apps/checklist", name))).byteLength)) : undefined;
const buildSha256 = createHash("sha256").update(bytes).digest("hex");
if (dir) {
  const catalog = JSON.parse(await readFile(join(dir, "catalog.json"), "utf8"));
  assert.equal(catalog.find(entry => entry.id === app)?.wasmSha256, buildSha256);
}
const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { measureRunStage, newRunSpan, runTraceParent } from "./player/run-trace.mjs";',
  'export { measurePeerSync } from "./player/run-peer-sync.mjs";',
  'export { createPullSource } from "./graph/read-pull.mjs";',
  'export { partialStore } from "./graph/partial.mjs";',
  'export { storeChunkedObject } from "./graph/chunks.mjs";',
  'export { digest } from "./graph/pack.mjs";',
  'export { createRunMeter } from "./player/run-metering.mjs";',
  'export { measureReleaseSizes } from "./player/release-sizes.mjs";',
  'export { showRunDashboard } from "./player/run-dashboard.mjs";',
  'export { runIsolated } from "./player/isolation/sandbox.mjs";',
  'export { captureDemo, verifyDemo, demoMeterScope } from "./player/isolation/release-demo.mjs";',
].join("\n") } });
const css = await readFile("player/run-dashboard.css");
let dispose;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 1100, height: 850 } });
  const page = await context.newPage();
  const errors = [];
  let downloads = 0;
  const root = newRunSpan(), server = [], transport = [];
  const observe = component => input => server.push({ component, input });
  page.on("pageerror", error => errors.push(String(error)));
  await context.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://metrics.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" },
      body: '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">' +
        '<link rel="stylesheet" href="/run.css"><main></main>' });
    if (url.pathname === "/run.css") return route.fulfill({ contentType: "text/css", body: css });
    if (url.pathname === "/app.wasm") {
      ++downloads;
      const parent = matchRunParent(route.request().headers().traceparent, root);
      const body = await loadModule(parent, observe, { observe: row => transport.push(row) });
      return route.fulfill({ contentType: "application/wasm", body });
    }
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://metrics.test/");
  const proof = await page.evaluate(async ({ app, buildSha256, root, sourceLengths }) => {
    const observations = [], receipts = [], frames = [];
    const { newRunSpan, measureRunStage, runTraceParent, showRunDashboard, createRunMeter, runIsolated, demoMeterScope, captureDemo, verifyDemo } =
      await import("./host.mjs");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const record = JSON.stringify({ app, publisher: "ci", schema: "id.roc.admission/v1", buildSha256,
      abi: "id.roc-web-wasm/v1", route: "first-party", approval: buildSha256, expires: Date.now() + 120_000,
      libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true } });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey,
      new TextEncoder().encode(record)));
    const source = "owned-dashboard", scope = demoMeterScope(record), control = demoMeterScope(record, "b".repeat(64));
    const cold = createRunMeter({ ...scope, source, cache: "cold" });
    const warm = createRunMeter({ ...scope, source, cache: "warm" });
    const base = { authority: keys.publicKey, status: () => "active", budget: { source, timeMs: 15_000 } };
    const demo = { seed: "13", actions: [{ op: "input", participant: 1, text: "add m1 <b>private</b>" },
      { op: "touch", participant: 1, text: "check m1" }] };
    const start = performance.now();
    const response = await fetch("/app.wasm", { cache: "no-store",
      headers: { traceparent: runTraceParent(root) } });
    if (!response.ok || response.headers.has("content-encoding")) throw Error("unexpected transfer");
    const body = new Uint8Array(await response.arrayBuffer());
    const end = performance.now();
    const cache = new Map([[buildSha256, body]]);
    const release = { bytes: body, record, signature };
    const measured = (meter, transfer, parent) => ({ ...base, observe(receipt, context) {
      const meta = context.demoPass === "run" ? { ...context, ...transfer } : { ...context };
      if (parent) {
        meta.trace = newRunSpan(parent);
        receipts.push([receipt, meta]);
      }
      return meter.observe(receipt, meta);
    } });
    let previous, raf;
    function frame(at) {
      if (previous !== undefined && at > previous) {
        cold.frame(at - previous);
        frames.push(at - previous);
      }
      previous = at;
      raf = requestAnimationFrame(frame);
    }
    await new Promise(resolve => requestAnimationFrame(at => { frame(at); resolve(); }));
    const captured = await measureRunStage({ parent: root, stage: "demo",
      observe: input => observations.push({ component: "host", input }) }, parent =>
      captureDemo(release, measured(cold, { requests: 1, transferredBytes: body.length,
        cacheHits: 0, startup: { start, fetch: { begin: start, end } } }, parent), demo));
    observations.push({ component: "browser", input: { trace: root, stage: "startup",
      outcome: "complete", elapsedMs: performance.now() - start, requests: 1, transferredBytes: body.length } });
    await new Promise(resolve => requestAnimationFrame(resolve));
    cancelAnimationFrame(raf);
    const cached = cache.get(buildSha256);
    const checked = await verifyDemo({ ...release, bytes: cached }, measured(warm,
      { requests: 0, transferredBytes: 0, cacheHits: 1, cacheBytes: cached.length }),
    captured.object.id, captured.object.bytes);
    const stopped = await runIsolated(release, { ...base, budget: { ...base.budget, outputBytes: 1 }, observe: warm.observe });
    if (stopped.reason !== "outputBytes") throw Error("missing output refusal");

    // Controlled samples are isolated from both measured demo groups.
    const known = createRunMeter({ ...control, source, cache: "cold" });
    const short = createRunMeter({ ...control, source, cache: "unknown" }, { capacity: 2 });
    const receipt = { source, outcome: "complete", partial: false, elapsedMs: 150, fuel: 4 };
    for (let i = 100; i > 0; --i) {
      known.observe({ ...receipt, input: "<img src=x>", replay: "private" }, {
        requests: i, transferredBytes: 2 * i, startup: { start: 1, firstInteractive: i + 1 },
        trace: { traceId: "a".repeat(32), spanId: "b".repeat(16), baggage: "private" },
      });
      known.frame(20);
    }
    short.observe(receipt);
    short.observe(receipt);
    short.observe({ ...receipt, outcome: "time", partial: true, fuel: 999 });
    short.observe({ ...receipt, outcome: "<img src=x>private" });
    short.frame(-9);
    const region = document.querySelector("main");
    const { measureReleaseSizes } = await import("./host.mjs");
    const sizes = await measureReleaseSizes({ appId: app, buildSha256, bytes: body, sourceLengths });
    const lease = new AbortController();
    const variants = [{ variantHash: scope.variantHash, cold: cold.report, warm: warm.report },
      { variantHash: control.variantHash, cold: known.report, unknown: short.report }];
    const show = (variants, signal) => showRunDashboard(region, {
      appId: app, buildSha256, sizes, source, variants, signal, windowMs: 600_000,
    });
    const clear = show(variants, lease.signal);
    window.addSample = () => known.observe(receipt, { requests: 0 });
    window.withdraw = () => lease.abort();
    window.replace = () => { show(variants, lease.signal); clear(); };
    window.invalid = key => {
      const failed = { ...scope, cold(ms) {
        if (key === "failure") throw Error("private path");
        const report = cold.report(ms);
        return { ...report, tags: { ...report.tags, [key]: "other" } };
      } };
      show([failed], lease.signal);
    };
    window.reopen = () => show(variants, lease.signal);
    window.refusalReport = () => {
      const stopped = createRunMeter({ ...control, source, cache: "unknown" });
      for (const outcome of ["cursor", "bad_page", "maxObjectBytes", "not_found", "duplicate-scope"])
        if (!stopped.observe({ ...receipt, outcome })) throw Error("missing refusal");
      if (stopped.observe({ ...receipt, outcome: "private/error" })) throw Error("unknown refusal");
      show([{ variantHash: control.variantHash, unknown: stopped.report }], lease.signal);
    };
    window.transferOnly = (tuning, views) => show([{ variantHash: control.variantHash,
      tuning: { unknown: () => tuning }, views: views && { unknown: () => views } }], lease.signal);
    window.fromStore = (report, views, tuning) => show([{ ...variants[0], cold: () => report,
      views: { cold: () => views }, tuning: tuning && { cold: () => tuning } }, variants[1]], lease.signal);
    // The private harness supplies the channel and the approved parent
    // independently of the header delivered over the connection.
    window.shareDemo = async channel => {
      const { createPullSource, partialStore, storeChunkedObject } = await import("./host.mjs");
      const store = partialStore(new Map()), maxObjectBytes = 256 << 10;
      const { id, file } = await storeChunkedObject([captured.object.bytes], store,
        { maxBytes: maxObjectBytes, expectedHash: captured.object.file.hash });
      const pull = createPullSource({ authorize: object => object === id, lookup: () => ({ file, store }), maxObjectBytes });
      const port = new BroadcastChannel(channel);
      const host = observations.find(row => row.component === "host").input.trace;
      let requests = 0, bytes = 0;
      port.onmessage = async ({ data }) => {
        if (data === "open") return port.postMessage(runTraceParent(host));
        const reply = await pull(data);
        requests++;
        bytes += reply.bytes.length;
        port.postMessage(reply);
      };
      window.stopSharing = () => {
        port.close();
        return { requests, bytes };
      };
      return { object: id, file };
    };
    return { observations, receipts, frames, scope, control, sizes, passes: captured.metering.length + checked.metering.length,
      cold: cold.report().n, warm: warm.report().n, frameCount: cold.report().metrics.frameMs.n };
  }, { app, buildSha256, root, sourceLengths });
  // A fresh peer downloads the real captured demo, including its manifest
  // and group. Only the independently pinned descriptor crosses Playwright.
  const peer = await context.newPage();
  peer.on("pageerror", error => errors.push(String(error)));
  await peer.goto("https://metrics.test/");
  const channel = randomUUID();
  const pin = await page.evaluate(channel => window.shareDemo(channel), channel);
  const expected = proof.observations.find(row => row.component === "host").input.trace;
  const sync = await peer.evaluate(async ({ channel, expected, pin }) => {
    const { measurePeerSync, digest } = await import("./host.mjs");
    const port = new BroadcastChannel(channel);
    const exchange = request => new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error("peer stopped")), 5000);
      port.onmessage = event => {
        clearTimeout(timer);
        resolve(event.data);
      };
      port.postMessage(request);
    });
    try {
      const header = await exchange("open"), rows = [];
      const { bytes, metering } = await measurePeerSync({ ...pin, store: new Map(), pull: exchange,
        authorize: id => id === pin.object, maxObjectBytes: 256 << 10, bandwidthBytes: 512 << 10,
        report: () => { throw Error("unexpected discrepancy"); } },
      { header, expected, observe: row => rows.push(row) });
      if (digest(bytes) !== pin.file.hash || rows.length !== 1) throw Error("unverified peer transfer");
      return { input: rows[0], payload: bytes.length, metadata: metering.metadataBytes };
    } finally { port.close(); }
  }, { channel, expected, pin });
  await peer.close();
  const sent = await page.evaluate(() => window.stopSharing());
  assert.equal(sync.payload, pin.file.size);
  assert.ok(sync.metadata > 0);
  assert.deepEqual(sent, { requests: 3, bytes: sync.payload + sync.metadata });
  assert.equal(sync.input.requests, sent.requests);
  assert.equal(sync.input.transferredBytes, sent.bytes);
  proof.observations.push({ component: "peer", input: sync.input });
  // Feed the same signed worker receipts and actual server reads into a
  // separate workerd actor and read them back from brand-new handles.
  const tags = { ...proof.scope, source: "owned-dashboard", cache: "cold" };
  const call = await sqliteMeter({ after: close => { dispose = close; } }, tags);
  const stored = (action, args, roles) => call(action, args, { tags, roles,
    options: { capacity: 8, frameCapacity: 4096, retentionMs: 900000 }, at: Date.now() });
  // The graph batch is local to the test host. Exercise the actual read
  // timing without treating a simulation as production link capacity.
  assert.equal(transport.length, 1);
  assert.deepEqual(await stored("append", transport, ["write", "assigned"]), [true]);
  const tuning = await stored("summary", [600000], ["aggregate", "assigned"]);
  assert.deepEqual(tuning.tags, tags);
  assert.equal(tuning.metrics.latencyMs.n, 1);
  const scopeHash = value => createHash("sha256").update(value).digest("hex");
  const site = component => ({ deployment: scopeHash(component === "peer" ? "peer-proof" : "fleet-proof"),
    instance: scopeHash(component) });
  for (const { component, input } of [...server, ...proof.observations]) {
    const origin = { component, ...site(component) };
    assert.equal(await stored("span", [origin, input], ["write", "span"]), true);
  }
  for (const pair of proof.receipts)
    assert.equal(await stored("observe", pair, ["write"]), true);
  for (let i = 0; i < proof.frames.length; i += 256)
    assert.equal(await stored("frames", [proof.frames.slice(i, i + 256)], ["write"]), true);
  const { spans } = await stored("spans", [], ["receipts"]);
  const { receipts } = await stored("read", [], ["receipts"]);
  const byComponent = Object.fromEntries(spans.map(row => [row.component, row]));
  assert.deepEqual(Object.keys(byComponent).sort(), ["browser", "graph", "host", "peer", "server"]);
  assert.equal(byComponent.peer.parentSpanId, byComponent.host.spanId);
  assert.equal(byComponent.server.parentSpanId, root.spanId);
  assert.equal(byComponent.graph.parentSpanId, byComponent.server.spanId);
  assert.equal(byComponent.host.parentSpanId, root.spanId);
  assert.equal(byComponent.browser.spanId, root.spanId);
  assert.equal(byComponent.server.transferredBytes, bytes.length);
  assert.equal(receipts.length, 3);
  assert.ok(receipts.every(row => row.parentSpanId === byComponent.host.spanId));
  assert.ok([...receipts, ...spans].every(row => row.traceId === root.traceId));
  assert.equal(new Set([...receipts, ...spans].map(row => row.spanId)).size, 8);
  assert.doesNotMatch(JSON.stringify({ receipts, spans }), /<b>|private|app\.wasm/);
  const persisted = await stored("report", [600000], ["aggregate"]);
  const stages = await stored("stages", [600000, { query: "batch" }], ["aggregate"]);
  assert.equal(stages.n, 1);
  assert.equal(stages.series[0].totals.requests, 1);
  assert.equal(persisted.metrics.frameMs.n, proof.frameCount);
  assert.equal(persisted.totals.transferredBytes, bytes.length);
  // All non-peer components share the deployment. Only graph is still
  // attached to it at the read cutoff. Its total must exclude server.
  const cutoff = Date.now();
  const views = await call("views", [600000], { tags, roles: ["aggregate", "roster"], at: cutoff,
    options: { capacity: 8, frameCapacity: 4096, retentionMs: 900000, sites: [
      { ...site("server"), admittedAt: 0, expiresAt: cutoff }, site("peer"), site("graph"),
    ] } });
  assert.equal(JSON.stringify([persisted, stages, views]).includes(root.traceId), false);
  assert.doesNotMatch(JSON.stringify(views), /<b>|private|app\.wasm|raw-blake3|spanId|traceId/);
  await page.evaluate(([report, stages]) => window.fromStore(report, stages), [persisted, views]);
  await page.evaluate(args => window.fromStore(...args), [persisted, views, tuning]);
  delete proof.observations;
  delete proof.receipts;
  delete proof.frames;
  proof.linked = { components: spans.length, receipts: receipts.length,
    graphWireBytes: stages.series[0].totals.transferredBytes, moduleBytes: bytes.length,
    peerPulls: sent.requests, peerBytes: sent.bytes, peerPayload: sync.payload, peerMetadata: sync.metadata };
  const region = page.locator("main");
  const status = region.getByRole("status");
  const select = name => region.getByRole("combobox", { name });
  const row = async (name, label) => region.getByRole("table", { name, exact: true })
    .getByRole("row").filter({ has: page.getByRole("rowheader", { name: label, exact: true }) })
    .getByRole("cell").allTextContents();
  assert.deepEqual(await row("Transfer measurements", "Client latency (ms)"),
    ["1", "Too few", "Too few", "Too few"]);
  assert.deepEqual(await row("Transfer ratios", "Edge hits / lookups"),
    ["0", "Missing", "Missing", "Missing"]);
  await select("Cache").selectOption("warm");
  assert.equal(await region.getByRole("table", { name: "Transfer measurements" }).count(), 0);
  await select("Cache").selectOption("cold");
  await page.evaluate(args => window.fromStore(...args), [persisted, views,
    { ...tuning, tags: { ...tags, variantHash: "2".repeat(64) } }]);
  assert.equal(await region.innerText(), "Run metrics unavailable");
  await page.evaluate(() => window.refusalReport());
  assert.deepEqual(await region.locator(".run-outcomes li").allTextContents(),
    ["Invalid page cursor", "Invalid page", "Object size limit", "Object missing", "Duplicate permission scope"]
      .map(label => label + " · 1"));
  assert.doesNotMatch(await region.textContent(), /private\/error/);
  // The control partition has transfer observations but no run handle.
  // Keep its synthetic load curve separate from the recorded transport.
  const curve = {
    tags: { ...proof.control, source: tags.source, cache: "unknown" },
    since: tuning.since, through: tuning.through, lifetimeLoss: { dropped: 0, overwritten: 0 },
    ...transferOverview([[0.3, 2, 14], [0.39, 3, 12], [1, 42, 1],
      ...Array.from({ length: 100 }, (_, i) => [0.01, 100 - i, 2 * (100 - i)])]
      .map(([load, assemblyMs, assembledBytes]) =>
        ({ data: JSON.stringify({ load, assemblyMs, assembledBytes }) })), () => false),
  };
  // Sparse observations are deliberate. Only requests cover all 100 spans.
  const controlViews = {
    tags: curve.tags, since: curve.since, through: curve.through, truncated: false,
    lifetimeLoss: { droppedSpans: 0, overwrittenSpans: 0 },
    views: stageViews(Array.from({ length: 100 }, (_, i) => ({
      ...site("server"), component: "server", stage: "fetch", elapsedMs: 1, outcome: "complete",
      requests: 100 - i, cacheHits: i < 10 ? i : undefined, transferredBytes: i < 2 ? i * 4 : undefined,
    }))),
  };
  await page.evaluate(args => window.transferOnly(...args), [curve, controlViews]);
  assert.equal(await select("Cache").inputValue(), "unknown");
  assert.match(await status.innerText(), /No run meter connected/);
  assert.deepEqual(await row("All runs by variant", "V1 · Unknown"), Array(5).fill("Missing"));
  const measure = key => select("Transfer measure").selectOption(key);
  const transfer = (counter, component) => row("Stage transfers · " + counter, component);
  assert.deepEqual(await transfer("Requests", "server · fetch"), ["5,050", "100", "50", "90", "99"]);
  await measure("transferredBytes");
  assert.deepEqual(await transfer("Transferred bytes", "server · fetch"), ["4", "2", "0", "Too few", "Too few"]);
  await measure("cacheHits");
  assert.deepEqual(await transfer("Cache hits", "server · fetch"), ["45", "10", "4", "8", "Too few"]);
  await measure("cacheBytes");
  assert.deepEqual(await transfer("Bytes from cache", "server · fetch"),
    ["Missing", "0", "Missing", "Missing", "Missing"]);
  assert.deepEqual(await row("Assembly by server load", "0% to under 10%"),
    ["100", "100", "180", "198", "50", "90", "99"]);
  assert.deepEqual(await row("Assembly by server load", "30% to under 40%"),
    ["2", "12", "Too few", "Too few", "2", "Too few", "Too few"]);
  assert.deepEqual(await row("Assembly by server load", "90% to 100%"), ["1", ...Array(6).fill("Too few")]);
  await select("Pass").selectOption("run");
  assert.equal(await region.getByRole("table", { name: "Assembly by server load" }).count(), 0);
  assert.equal(await select("Transfer measure").count(), 0);
  await select("Pass").selectOption("all");
  assert.equal(await region.getByRole("table", { name: "Assembly by server load" }).count(), 1);
  await page.evaluate(value => window.transferOnly(value), { ...curve, tags: { ...curve.tags, cache: "cold" } });
  assert.equal(await region.innerText(), "Run metrics unavailable");
  await page.evaluate(args => window.fromStore(...args), [persisted, views, tuning]);
  const rank = label => row("Stage timings (ms)", label);
  const count = n => n.toLocaleString("en-US");
  const stage = label => row("Stage costs", label);
  const choose = label => select("Stage view").selectOption({ label });
  const peerCost = ["1", "0", "Too few", "Too few", "Too few", "3", count(sent.bytes), "0", "0"];
  assert.deepEqual(await stage("peer · sync"), peerCost);
  assert.equal((await stage("server · fetch"))[6], count(bytes.length));
  await measure("transferredBytes");
  assert.deepEqual(await transfer("Transferred bytes", "server · fetch"),
    [count(bytes.length), "1", "Too few", "Too few", "Too few"]);
  await choose("Deployment 1 · Instance 1");
  assert.deepEqual(await transfer("Transferred bytes", "server · fetch"), []);
  assert.deepEqual(await transfer("Transferred bytes", "peer · sync"),
    [count(sent.bytes), "1", "Too few", "Too few", "Too few"]);
  assert.deepEqual(await stage("peer · sync"), peerCost);
  assert.deepEqual(await stage("graph · query"), []);
  await choose("Deployment 2");
  assert.deepEqual(await stage("server · fetch"), []);
  assert.deepEqual(await stage("browser · startup"), []);
  assert.deepEqual(await stage("peer · sync"), []);
  assert.equal((await stage("graph · query"))[6], count(proof.linked.graphWireBytes));
  await choose("Query · pull");
  assert.deepEqual(await stage("peer · sync"), peerCost);
  await choose("Query · batch");
  assert.deepEqual(await stage("peer · sync"), []);
  assert.equal((await stage("graph · query"))[5], "1");
  assert.deepEqual(await transfer("Transferred bytes", "peer · sync"), []);
  assert.deepEqual(await transfer("Transferred bytes", "graph · query"),
    [count(proof.linked.graphWireBytes), "1", "Too few", "Too few", "Too few"]);
  assert.equal((await region.textContent()).includes(scopeHash("graph")), false);
  assert.equal((await region.textContent()).includes(scopeHash("fleet-proof")), false);
  await page.evaluate(([report, stages]) => window.fromStore(report, stages),
    [persisted, { ...views, tags: { ...tags, cache: "warm" } }]);
  assert.equal(await region.innerText(), "Run metrics unavailable");
  await page.evaluate(([report, stages]) => window.fromStore(report, stages), [persisted, views]);
  assert.equal(downloads, 1);
  assert.deepEqual(await row("Release sizes", "Compiled Wasm"), [count(bytes.length)]);
  assert.ok(proof.sizes.gzipBytes > 0);
  assert.deepEqual(await row("Release sizes", "Gzip of Wasm"), [count(proof.sizes.gzipBytes)]);
  assert.deepEqual(await row("Release sizes", dir ? "App source (3 files)" : "App source"),
    [dir ? count(sourceLengths.reduce((a, b) => a + b, 0)) : "Missing"]);
  assert.deepEqual([proof.passes, proof.cold, proof.warm], [6, 3, 4]);
  assert.ok(proof.frameCount > 0);
  assert.deepEqual(await region.locator("code").allTextContents(), [buildSha256, proof.scope.variantHash]);
  assert.deepEqual((await row("All runs by variant", "V1 · Cold")).slice(0, 3), ["3", "1", count(bytes.length)]);
  assert.deepEqual((await row("All runs by variant", "V1 · Warm")).slice(0, 3), ["4", "0", "0"]);
  assert.deepEqual(await rank("Fetch"), ["1", "Too few", "Too few", "Too few"]);
  assert.deepEqual(await rank("First interactive"), ["0", "Missing", "Missing", "Missing"]);
  for (const stage of ["Verification", "Wasm instantiation", "Initialization", "Actions", "Elapsed"])
    assert.equal((await rank(stage))[0], "3", stage);
  assert.equal((await rank("First guest view"))[0], "2");
  assert.equal((await rank("Frame interval"))[0], count(proof.frameCount));
  assert.doesNotMatch(await region.textContent(), /private|a{32}|<img/);
  assert.equal(await region.locator("b,img,script").count(), 0);
  await select("Pass").selectOption("reload");
  assert.equal(await select("Stage view").count(), 0);
  assert.equal((await rank("First guest view"))[0], "0");
  await select("Pass").selectOption("all");
  await select("Cache").selectOption("warm");
  assert.match(await region.innerText(), /Output byte limit · 1/);
  assert.deepEqual((await row("Transfers", "Bytes from cache")).slice(0, 2), [count(bytes.length), "1"]);
  await select("Variant").selectOption("1");
  assert.match(await status.innerText(), /No meter connected/);
  await select("Cache").selectOption("cold");
  assert.deepEqual(await rank("First interactive"), ["100", "50", "90", "99"]);
  assert.deepEqual(await row("Transfers", "Requests"), ["5,050", "100", "50", "90", "99"]);
  assert.match(await region.innerText(), /50 FPS/);
  await page.evaluate(() => window.addSample());
  await region.getByRole("button", { name: "Refresh" }).focus();
  await page.keyboard.press("Enter");
  assert.match(await status.innerText(), /101 runs/);
  await select("Cache").selectOption("unknown");
  assert.match(await region.innerText(), /Incomplete window for runs/);
  assert.match(await region.innerText(), /Dropped runs 1 · Dropped frames 1 · Overwritten runs 1/);
  assert.match(await region.innerText(), /Time limit · 1/);
  assert.equal((await row("Worker counters", "Fuel"))[0], "1");
  await page.setViewportSize({ width: 360, height: 800 });
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await page.evaluate(() => window.replace());
  assert.deepEqual(await region.locator("table caption").allTextContents(), [
    "Release sizes", "All runs by variant", "Stage timings (ms)", "Transfers", "Worker counters",
  ]);
  for (const key of ["appId", "buildSha256", "variantHash", "source", "cache", "failure"]) {
    await page.evaluate(key => window.invalid(key), key);
    assert.equal(await region.innerText(), "Run metrics unavailable");
  }
  await page.evaluate(() => { window.reopen(); window.withdraw(); window.reopen(); });
  assert.equal(await region.textContent(), "");
  assert.deepEqual(errors, []);
  console.log("PASS private run dashboard", JSON.stringify({ app, buildSha256, downloads, ...proof }));
} finally { await browser.close(); await dispose?.(); }
