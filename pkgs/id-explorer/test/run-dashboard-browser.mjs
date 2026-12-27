// Browser oracles: real monitored workers, host transfer accounting,
// exact nearest ranks on a separate control variant, and withdrawal.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const dir = process.env.ID_OWNED_PLAYER;
const app = dir ? "checklist" : "abi-fixture";
const bytes = dir ? await readFile(join(dir, "apps/checklist-web.wasm")) :
  Buffer.from(buildSyntheticRocWasmBytes({}, { wants: "{}" }));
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
  'export { createRunMeter } from "./player/run-metering.mjs";',
  'export { showRunDashboard } from "./player/run-dashboard.mjs";',
  'export { runIsolated } from "./player/isolation/sandbox.mjs";',
  'export { captureDemo, verifyDemo, demoMeterScope } from "./player/isolation/release-demo.mjs";',
].join("\n") } });
const css = await readFile("player/run-dashboard.css");
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 1100, height: 850 } });
  const errors = [];
  let downloads = 0;
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://metrics.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" },
      body: '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">' +
        '<link rel="stylesheet" href="/run.css"><main></main>' });
    if (url.pathname === "/run.css") return route.fulfill({ contentType: "text/css", body: css });
    if (url.pathname === "/app.wasm") {
      ++downloads;
      return route.fulfill({ contentType: "application/wasm", body: bytes });
    }
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://metrics.test/");
  const proof = await page.evaluate(async ({ app, buildSha256 }) => {
    const { showRunDashboard, createRunMeter, runIsolated, demoMeterScope, captureDemo, verifyDemo } =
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
    const response = await fetch("/app.wasm", { cache: "no-store" });
    if (!response.ok || response.headers.has("content-encoding")) throw Error("unexpected transfer");
    const body = new Uint8Array(await response.arrayBuffer());
    const end = performance.now();
    const cache = new Map([[buildSha256, body]]);
    const release = { bytes: body, record, signature };
    const measured = (meter, transfer) => ({ ...base, observe(receipt, context) {
      return meter.observe(receipt, context.demoPass === "run" ? { ...context, ...transfer } : context);
    } });
    let previous, raf;
    function frame(at) {
      if (previous !== undefined && at > previous) cold.frame(at - previous);
      previous = at;
      raf = requestAnimationFrame(frame);
    }
    await new Promise(resolve => requestAnimationFrame(at => { frame(at); resolve(); }));
    const captured = await captureDemo(release, measured(cold, { requests: 1, transferredBytes: body.length,
      cacheHits: 0, startup: { start, fetch: { begin: start, end } } }), demo);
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
    const lease = new AbortController();
    const variants = [{ variantHash: scope.variantHash, cold: cold.report, warm: warm.report },
      { variantHash: control.variantHash, cold: known.report, unknown: short.report }];
    const show = (variants, signal) => showRunDashboard(region, {
      appId: app, buildSha256, source, variants, signal, windowMs: 600_000,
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
    return { scope, control, passes: captured.metering.length + checked.metering.length,
      cold: cold.report().n, warm: warm.report().n, frameCount: cold.report().metrics.frameMs.n };
  }, { app, buildSha256 });
  const region = page.locator("main");
  const status = region.getByRole("status");
  const select = name => region.getByRole("combobox", { name });
  const row = async (name, label) => region.getByRole("table", { name, exact: true })
    .getByRole("row").filter({ has: page.getByRole("rowheader", { name: label, exact: true }) })
    .getByRole("cell").allTextContents();
  const rank = label => row("Stage timings (ms)", label);
  const count = n => n.toLocaleString("en-US");
  assert.equal(downloads, 1);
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
  assert.equal(await region.getByRole("table").count(), 4);
  for (const key of ["appId", "buildSha256", "variantHash", "source", "cache", "failure"]) {
    await page.evaluate(key => window.invalid(key), key);
    assert.equal(await region.innerText(), "Run metrics unavailable");
  }
  await page.evaluate(() => { window.reopen(); window.withdraw(); window.reopen(); });
  assert.equal(await region.textContent(), "");
  assert.deepEqual(errors, []);
  console.log("PASS private run dashboard", JSON.stringify({ app, buildSha256, downloads, ...proof }));
} finally { await browser.close(); }
