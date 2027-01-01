// #3352: accept only the forms in usage below, before git, filesystem or browser work.
// All physical modes require an explicit device assertion.
// CI runs the identical page in isolated Chromium without the physical label.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { collectEnvironment } from "../run_vm_bench.mjs";
import { BUDGET_PROFILES, getBuiltinWorkloads, generateInputStream, percentile,
  sha256Hex, summarizeIterations } from "../workloads.mjs";
import { present } from "./presenter.mjs";

const base = dirname(fileURLToPath(import.meta.url));
const outPage = resolve(base, "../../../android/vm-probe/build/probe/index.html");
const workload = getBuiltinWorkloads().find(w => w.id === "wasm4-micro-wasm");
const { seed, systemId, profileId, fixtureDigest, fixtureBytes, guestHash } = workload;
const stream = generateInputStream(seed, 120);
const expected = workload.pinnedExpectedDigests[120];
const usage = [
  "node measure.mjs prepare",
  "node measure.mjs ci OUT_DIR",
  "node measure.mjs desktop-arm64 OUT_DIR --physical",
  "node measure.mjs android-webview-midrange|android-webview-lowend OUT_DIR --physical RAW_JSON",
].join("\n");
const args = process.argv.slice(2);
const [mode, directory, assertion, file] = args;
const android = ["android-webview-midrange", "android-webview-lowend"].includes(mode);
const desktop = mode === "desktop-arm64";
const ci = mode === "ci";
if (args.length === 1 && mode === "--help") {
  console.log(usage);
  process.exit(0);
}
if ((mode !== "prepare" && (!directory || directory.startsWith("-"))) ||
    (android && (!file || file.startsWith("-"))) || !(mode === "prepare" && args.length === 1 || ci && args.length === 2 ||
    assertion === "--physical" && (desktop && args.length === 3 || android && args.length === 4))) {
  console.error("Unexpected arguments " + JSON.stringify(args) + "\n" + usage);
  process.exit(2);
}
const revision = execFileSync("git", ["rev-parse", "HEAD"], { cwd: base, encoding: "utf8" }).trim();

function prepare() {
  const spec = JSON.stringify({ guest: [...fixtureBytes], inputs: [...stream], revision, seed, expected });
  const html = '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">' +
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' \'wasm-unsafe-eval\'">' +
    '<title>VM benchmark</title><canvas width="160" height="160"></canvas><p>Keep this page visible.</p>' +
    '<script>"use strict";(' + present.toString() + ')(' + spec + ')' +
    '.then(result=>{window.probeResult=result; document.querySelector("p").textContent="Finished. Wait two seconds before collecting.";})' +
    '.catch(error=>{window.probeResult={error:String(error)};document.querySelector("p").textContent=String(error);})</script>';
  mkdirSync(dirname(outPage), { recursive: true });
  writeFileSync(outPage, html);
  console.log("Prepared", outPage, revision, guestHash, sha256Hex(stream));
}
async function browserCapture() {
  if (desktop) {
    assert.equal(os.arch(), "arm64", "desktop-arm64 needs an ARM64 host and Node runtime");
    assert(!process.env.CI, "CI is not physical");
  }
  prepare();
  const require = createRequire(join(resolve(process.env.PROBE_DEPS || base), "package.json"));
  const { chromium } = require("playwright-core");
  assert(process.env.CHROME_BIN, "CHROME_BIN must point to Chromium or Chrome");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN, headless: ci });
  try {
    const page = await browser.newPage({ offline: true, viewport: { width: 400, height: 400 } });
    await page.goto(pathToFileURL(outPage).href);
    await page.waitForFunction(() => window.probeResult, null, { timeout: 120000 });
    const raw = await page.evaluate(() => window.probeResult);
    const env = collectEnvironment();
    return { ...raw, host: "browser-wasm", model: env.hardwareModel, build: env.osKernel,
      os: env.osKernel, runtime: browser.version(), cpuCount: env.cpuCount,
      memoryBytes: env.memoryBytes, samples: [] };
  } finally {
    await browser.close();
  }
}
function finite(x) {
  assert(Number.isFinite(x) && x >= 0);
  return x;
}
function distribution(values) {
  const sorted = values.slice().sort((a, b) => a - b);
  return { p50: percentile(sorted, 50), p95: percentile(sorted, 95), p99: percentile(sorted, 99),
    max: sorted.at(-1), over16_7ms: sorted.filter(n => n > 16.7).length };
}
function checkedSample(s) {
  const sample = {};
  for (const k of ["elapsedMs", "hostCpuMs", "hostPssKiB", "thermalStatus",
    "batteryCurrentMicroA", "batteryEnergyNWh"]) {
    if (s[k] === null && !k.startsWith("host") && k !== "elapsedMs") {
      sample[k] = null;
      continue;
    }
    assert(Number.isSafeInteger(s[k]));
    if (k !== "batteryCurrentMicroA") assert(s[k] >= 0);
    if (k === "thermalStatus") assert(s[k] <= 6);
    sample[k] = s[k];
  }
  return sample;
}
function convert(raw, capture = mode) {
  const isAndroid = capture.startsWith("android-webview-");
  assert(!raw.error, raw.error);
  assert.equal(raw.host, isAndroid ? "android-webview" : "browser-wasm");
  assert.equal(raw.revision, revision, "rebuild the probe for the checked-out revision");
  assert.equal(raw.guestHash, guestHash);
  assert.equal(raw.inputHash, sha256Hex(stream));
  assert.equal(raw.runs.length, 5);
  for (const k of ["model", "build", "os", "runtime"]) {
    assert(typeof raw[k] === "string" && raw[k].trim() && raw[k].length <= 256 && !/[\r\n]/.test(raw[k]));
  }
  for (const n of [raw.cpuCount, raw.memoryBytes]) assert(Number.isSafeInteger(n) && n > 0);
  const samples = raw.samples.map(checkedSample);
  if (isAndroid) {
    assert(samples.length >= 2);
    for (let i = 1; i < samples.length; i++) {
      assert(samples[i].elapsedMs > samples[i - 1].elapsedMs && samples[i].hostCpuMs >= samples[i - 1].hostCpuMs);
    }
  }
  const avg = a => a.reduce((s, n) => s + n, 0) / a.length;
  const latency = [];
  const it = raw.runs.map(r => {
    assert.equal(r.finalDigest, expected, "pinned state mismatch");
    assert.equal(r.frames.length, stream.length);
    assert.equal(r.memoryBytes >= 65536, true);
    for (const row of r.frames) {
      assert.equal(row.length, 4);
      row.forEach(finite);
      assert(row[3] > 0 && row[3] + 1e-6 >= row[0] + row[1] + row[2]);
      latency.push(row[3]);
    }
    assert(r.firstPlayableMs >= r.coldLaunchMs && r.coldLaunchMs + 1e-6 >= r.validateMs + r.compileMs);
    const guestTimes = r.frames.map(row => row[0]);
    return { validateMs: finite(r.validateMs), compileMs: finite(r.compileMs),
      coldLaunchMs: finite(r.coldLaunchMs), firstPlayableMs: finite(r.firstPlayableMs),
      snapshotMs: finite(r.snapshotMs), restoreMs: finite(r.restoreMs), finalDigest: r.finalDigest,
      frameTimes: r.frames.map(([guest, abi, draw]) => guest + abi + draw),
      guestTimes, guestMsAvg: avg(guestTimes), abiMsAvg: avg(r.frames.map(row => row[1])),
      renderMsAvg: avg(r.frames.map(row => row[2])), inputToVisibleMsAvg: avg(r.frames.map(row => row[3])),
      ticksExecuted: r.frames.length, ticksSkipped: 0, peakMemoryBytes: finite(r.memoryBytes),
      fuelUsedMaxPerFrame: 160, artifactBytes: fixtureBytes.length, audioUnderruns: 0 };
  });
  const { timings, budget, p95SamplesMs } = summarizeIterations(it, BUDGET_PROFILES["60hz"]);
  timings.firstPlayableMs = avg(it.map(r => r.firstPlayableMs));
  const target = { tier: raw.host, isolation: ci ? "isolated" : "physical", locality: "offline",
    runtimeName: isAndroid ? "Android System WebView" : "Chromium", runtimeVersion: raw.runtime,
    buildId: raw.build, guestHash, supportedMode: "full", degradedReason: null };
  const environment = { hardwareModel: raw.model, cpuCount: finite(raw.cpuCount),
    memoryBytes: finite(raw.memoryBytes), osKernel: raw.os, runnerVersion: "id-device-v1",
    gitRevision: revision, startTimeUtc: raw.startTimeUtc };
  const result = { schema: "id.vm-bench-result/v1", schemaVersion: 1,
    workload: { id: workload.id + "-canvas" + (isAndroid ? "-" + capture : ""), systemId, profileId, fixtureDigest, seed,
      inputStreamHash: raw.inputHash, expectedFinalDigest: expected, actualFinalDigest: it[0].finalDigest,
      frameCount: 120, ticksExecuted: it[0].ticksExecuted, ticksSkipped: 0 },
    target, environment, timings, budget, repetitions: it.length, p95SamplesMs,
    remotePhases: { state: "unknown", workerMs: null, doMs: null, d1Ms: null, queueMs: null,
      networkMs: null, wallEqualsCpuClaimed: false },
    privacy: { sanitized: true, strippedFieldCount: 0 }, status: budget.passed ? "ok" : "budget-exceeded" };
  return { result, detail: { schema: "id.device-trends/v1", target: mode, revision, samples,
    inputToNextAnimationFrameMs: distribution(latency),
    firstPlayableMs: it.map(r => r.firstPlayableMs), guestHash, inputHash: raw.inputHash, expected } };
}

if (mode === "prepare") {
  prepare();
} else {
  if (android) assert(!process.env.CI, "CI cannot submit a physical measurement");
  const raw = android ? JSON.parse(readFileSync(file, "utf8")) : await browserCapture();
  const { result, detail } = convert(raw);
  if (ci) {
    const reject = change => {
      const changed = structuredClone(raw);
      change(changed);
      assert.throws(() => convert(changed));
    };
    reject(r => r.host = "android-webview");
    reject(r => r.runs[0].firstPlayableMs = -1);
    reject(r => r.runs[0].coldLaunchMs = r.runs[0].firstPlayableMs + 1);
    reject(r => r.cpuCount = 0);
    reject(r => r.memoryBytes = -1);
    // Sensor format fixtures only. No sample enters an evidence record.
    const fixture = { elapsedMs: 42, hostCpuMs: 2, hostPssKiB: 1000, thermalStatus: null,
      batteryCurrentMicroA: -5, batteryEnergyNWh: null };
    assert.deepEqual(checkedSample(fixture), fixture);
    const checkFormat = (tier, samples) => convert({ ...raw, host: "android-webview", samples }, tier);
    const keys = ["android-webview-midrange", "android-webview-lowend"].map(tier => {
      assert.throws(() => checkFormat(tier, [fixture, fixture]));
      const checked = checkFormat(tier, [fixture, { ...fixture, elapsedMs: 500 }]);
      assert.equal(checked.result.target.isolation, "isolated");
      return checked.result.workload.id;
    });
    assert.notEqual(...keys);
    for (const k of ["elapsedMs", "hostCpuMs", "hostPssKiB", "thermalStatus", "batteryEnergyNWh"]) {
      assert.throws(() => checkedSample({ ...fixture, [k]: -1 }));
    }
    assert.throws(() => checkedSample({ ...fixture, thermalStatus: 7 }));
    reject(r => r.runs[2].frames.pop());
    reject(r => r.runs[1].finalDigest = "");
    reject(r => r.revision = "");
    reject(r => r.inputHash = "");
    reject(r => r.guestHash = "");
    reject(r => r.runs[0].frames[1][0] = -1);
  }
  mkdirSync(directory, { recursive: true });
  writeFileSync(join(directory, mode + ".json"), JSON.stringify(result, null, 2) + "\n");
  writeFileSync(join(directory, mode + "-trends.json"), JSON.stringify(detail, null, 2) + "\n");
  console.log(mode, result.workload, result.timings, detail.inputToNextAnimationFrameMs);
}
