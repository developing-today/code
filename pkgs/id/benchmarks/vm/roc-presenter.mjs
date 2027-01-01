// Usage: node roc-presenter.mjs OUTPUT.json, after building the five web
// guests and installing the locked pkgs/id/e2e Playwright package.
// #3352: validate the output path before loading Playwright or opening a browser.
// Synchronous presentation ends after DOM mutation and a layout read.
// Next animation frame is measured separately. Neither is a GPU timestamp.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
import { play, state, workloads } from "./roc-traces.mjs";

const digest = (data) => createHash("sha256").update(data).digest("hex");
const web = new URL("../../examples/roc-web-wasm/web/", import.meta.url);
const repeats = 5;

async function pin(trace, bytes) {
  // Establish a separate Node reference before any browser timings. A new
  // compiler build gets its own guest pin and cannot inherit another's run.
  const app = await WebWasmApp.instantiate(bytes, 0n);
  assert.equal(app.abiVersion(), 1);
  for (const event of trace.events) play(app, event);
  const records = app.records();
  for (const [key, expected] of Object.entries(trace.expected)) {
    assert.equal(records[key], expected, trace.id + " " + key);
  }
  if (trace.id === "checklist") {
    assert.ok(records.tasks.some((task) => task.id === "m1" && task.text === "Oat milk" && !task.done));
    assert.ok(records.tasks.some((task) => task.id === "e1" && task.done));
  }
  return { id: trace.id, seed: 0, ticks: trace.events.length, guestSha256: digest(bytes),
    inputsSha256: digest(JSON.stringify(trace.events)), stateSha256: digest(state(app)) };
}

// This function runs exclusively inside Chromium in an isolated page.
async function measure({ id, cycles }) {
  const { WebWasmApp, computeWasmSha256 } = await import("/runtime.mjs");
  const { renderSurface } = await import("/renderer.mjs");
  const { play, state, workloads } = await import("/roc-traces.mjs");
  const trace = workloads.find((item) => item.id === id);
  const hash = (s) => computeWasmSha256(new TextEncoder().encode(s));
  const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
  const bytes = await (await fetch("/guest.wasm")).arrayBuffer();
  const guestSha256 = await computeWasmSha256(bytes);
  const inputsSha256 = await hash(JSON.stringify(trace.events));
  const start = performance.now();
  const module = await WebAssembly.compile(bytes);
  const compileMs = performance.now() - start;
  const mount = document.getElementById("screen");
  const traces = [];
  for (let i = 0; i < cycles; i++) {
    mount.replaceChildren();
    const init = performance.now();
    const app = await WebWasmApp.fromModule(module, 0n);
    const initMs = performance.now() - init;
    renderSurface(mount, app.view());
    await frame();
    const samples = [];
    for (const event of trace.events) {
      const a = performance.now();
      play(app, event);
      const raw = app.view();
      const b = performance.now();
      renderSurface(mount, raw);
      const height = mount.offsetHeight;
      const c = performance.now();
      if (!mount.childElementCount && !mount.textContent) throw Error("empty presentation");
      if (!(height > 0)) throw Error("no layout box");
      await frame();
      samples.push({ updateViewMs: b - a, domLayoutMs: c - b, synchronousMs: c - a,
        throughNextCallbackMs: performance.now() - a });
    }
    const snapshotStart = performance.now();
    const saved = app.snapshot();
    const snapshotMs = performance.now() - snapshotStart;
    const restored = await WebWasmApp.fromModule(module, 0n);
    restored.restore(saved);
    const final = state(app);
    if (state(restored) !== final) throw Error(id + " restore changed final state");
    traces.push({ stateSha256: await hash(final), initMs, snapshotMs,
      linearMemoryBytes: app.ex.memory.buffer.byteLength, samples });
  }
  return { guestSha256, inputsSha256, compileMs, traces };
}

function summary(samples) {
  const sorted = samples.toSorted((a, b) => a - b);
  assert.ok(sorted.length && sorted.every((v) => Number.isFinite(v) && v >= 0));
  const percentile = (p) => sorted[Math.ceil(p * sorted.length) - 1];
  return { p50: percentile(0.5), p95: percentile(0.95), max: sorted.at(-1) };
}

export function verify(pin, result, cycles) {
  assert.equal(result.guestSha256, pin.guestSha256);
  assert.equal(result.inputsSha256, pin.inputsSha256);
  assert.equal(result.traces.length, cycles);
  assert.ok(Number.isFinite(result.compileMs) && result.compileMs >= 0);
  const samples = [];
  for (const run of result.traces) {
    assert.equal(run.stateSha256, pin.stateSha256);
    assert.equal(run.samples.length, pin.ticks);
    assert.ok(Number.isSafeInteger(run.linearMemoryBytes) && run.linearMemoryBytes > 0);
    samples.push(...run.samples);
  }
  const timings = {};
  for (const key of ["updateViewMs", "domLayoutMs", "synchronousMs", "throughNextCallbackMs"]) {
    timings[key] = summary(samples.map((sample) => sample[key]));
  }
  assert.ok(timings.synchronousMs.max > 0);
  assert.ok(timings.throughNextCallbackMs.max > 0);
  for (const key of ["initMs", "snapshotMs", "linearMemoryBytes"]) {
    timings[key] = summary(result.traces.map((t) => t[key]));
  }
  return { cycles, frames: samples.length, over60HzBudget: samples.filter((s) => s.synchronousMs > 1000 / 60).length,
    compileMs: result.compileMs, ...timings };
}

async function benchmark(output) {
  const { chromium } = createRequire(new URL("../../e2e/package.json", import.meta.url))("@playwright/test");
  const assets = new Map([
    ["/", ["text/html", '<!doctype html><link rel="stylesheet" href="/styles.css"><main class="screen-host" id="screen"></main>']],
    ["/roc-traces.mjs", ["text/javascript", await readFile(new URL("./roc-traces.mjs", import.meta.url))]],
    ["/styles.css", ["text/css", await readFile(new URL("styles.css", web))]],
  ]);
  for (const file of ["runtime.mjs", "renderer.mjs"]) {
    assets.set("/" + file, ["text/javascript", await readFile(new URL(file, web))]);
  }
  const browser = await chromium.launch();
  const results = [];
  try {
    for (const trace of workloads) {
      const bytes = await readFile(new URL("apps/" + trace.id + "-web.wasm", web));
      const reference = await pin(trace, bytes);
      assets.set("/guest.wasm", ["application/wasm", bytes]);
      const cycles = Math.ceil(24 / trace.events.length);
      const runs = [];
      for (let i = 0; i < repeats; i++) {
        const page = await browser.newPage({ viewport: { width: 1280, height: 720 }, serviceWorkers: "block" });
        try {
          const origin = "https://roc.invalid";
          await page.route("**/*", (route) => {
            const url = new URL(route.request().url());
            const asset = url.origin === origin && assets.get(url.pathname);
            if (!asset) return route.abort();
            const [contentType, body] = asset;
            return route.fulfill({ contentType, body, headers: {
              "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp",
            } });
          });
          await page.goto(origin);
          runs.push(verify(reference, await page.evaluate(measure, { id: trace.id, cycles }), cycles));
        } finally {
          await page.close();
        }
      }
      const frames = runs.reduce((sum, r) => sum + r.frames, 0);
      assert.ok(frames >= 120);
      const p95 = runs.map((r) => Number(r.synchronousMs.p95.toFixed(3)));
      console.log(JSON.stringify({ ...reference, frames, synchronousP95Ms: p95 }));
      results.push({ ...reference, frames, runs });
    }
    const report = { schema: "id.roc-presenter/v1", revision: process.env.GITHUB_SHA,
      arch: process.arch, browser: "Chromium " + browser.version(), mode: "headless", viewport: [1280, 720],
      repetitions: repeats, results };
    await writeFile(output, JSON.stringify(report, null, 2) + "\n");
  } finally {
    await browser.close();
  }
}

export function outputPath(args) {
  if (args.length !== 1 || !args[0].trim() || args[0].startsWith("-")) {
    throw Error("Usage: node roc-presenter.mjs OUTPUT.json. Received " + JSON.stringify(args));
  }
  return args[0];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let output;
  try {
    output = outputPath(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exit(2);
  }
  await benchmark(output);
}
