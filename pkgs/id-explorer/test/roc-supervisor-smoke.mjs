// Explicit Fleet integration target. Requires the pinned static Linux compiler
// and the trusted, prebuilt wasm32 platform host. Never scans an upload.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";
import { Worker } from "node:worker_threads";
import { descriptor, digest } from "../graph/pack.mjs";
import { captureDemo, demoMeterScope, verifyDemo } from "../player/isolation/release-demo.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import { createRunMeter } from "../player/run-metering.mjs";
import { compileAuthorized } from "../scripts/roc-builder.mjs";
import { admitRocBuild } from "../src/roc-build.mjs";

const compiler = process.argv[2];
assert.ok(compiler && process.argv.length === 3, "supply the pinned static Roc executable");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const builder = await pair(), admission = await pair();
const base = new URL("../../id/", import.meta.url);
const inputs = new Map(), worldModules = new Map();
const expires = Date.now() + 180_000;
async function add(path, dependencies = []) {
  const bytes = new Uint8Array(await readFile(new URL(path, base)));
  const file = { kind: "file", label: path, format: path.endsWith(".roc") ? "text" : "bytes",
    hash: digest(bytes), size: bytes.length, sources: [] };
  const id = descriptor(file);
  inputs.set(id, { file, bytes, dependencies, expires, library: null, allowed: true, evidence: digest(bytes) });
  if (path.startsWith("examples/roc-world/")) worldModules.set(path, id);
  return id;
}
async function modules(dir, entry, deps = []) {
  const paths = (await readdir(new URL(dir + "/", base))).filter(name =>
    /^[A-Z][a-zA-Z0-9_]*\.roc$/.test(name)).sort();
  const files = await Promise.all(paths.map(name => add(dir + "/" + name)));
  return add(dir + "/" + entry, [...deps, ...files]);
}
const platform = await add("examples/roc-web-wasm/platform.roc");
const host = await add("examples/roc-web-wasm/targets/wasm32/host.wasm");
const core = await modules("apps/checklist/core", "main.roc", [
  await modules("examples/roc-world", "package.roc"),
  await modules("packages/id-calendar-recurrence", "package.roc"),
  await modules("packages/id-sync", "package.roc"),
]);
const source = await add("apps/checklist/web/main.roc", [core, platform]);
const cache = new Map();
const service = {
  app: "checklist", publisher: "fleet", scope: digest(new TextEncoder().encode("owned-checklist")),
  host, platform, worldModules, admissionKey: admission.privateKey,
  compiler: sha(await readFile(compiler)),
  builder: Buffer.from(await crypto.subtle.exportKey("raw", builder.publicKey)).toString("hex"),
  isolate: sha(await readFile(new URL("../scripts/roc-supervisor.py", import.meta.url))),
  budget: { timeMs: 60000, memoryBytes: 8 * 2 ** 30, work: 50000, outputBytes: 8 << 20 },
  authorizedFile: ({ id }) => inputs.get(id), status: () => "active",
  archive: {
    get(key) {
      const bytes = cache.get(key);
      return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer };
    },
    put(key, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!cache.has(key)) cache.set(key, bytes.slice());
    },
  },
};
const runner = { compiler, signingKey: builder.privateKey };
console.log("Owned build inputs", inputs.size, service.compiler, service.isolate);
const proof = await compileAuthorized(source, service, runner);
console.log("Isolated compiler", JSON.parse(proof.record).used, "sha256", sha(proof.bytes));
const built = await admitRocBuild(source, service, proof);
const hit = await admitRocBuild(source, service);
assert.equal(hit.build, built.build);
assert.deepEqual(hit.bytes, proof.bytes);
const harness = {
  authority: admission.publicKey, status: () => "active",
  budget: { source: "owned-compiled", timeMs: 15000 },
  createWorker() {
    const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
    const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
    thread.on("message", data => adapter.onmessage({ data }));
    thread.on("error", err => adapter.onerror(err));
    return adapter;
  },
};
const result = await runIsolated({ ...hit, seed: 13n, actions: [
  { op: "input", text: "add checked Milk", participant: 1 }, { op: "records" }, { op: "snapshot" },
] }, harness);
assert.ok(result.ok, result.reason);
assert.ok(JSON.parse(result.results[0]).tasks.some(task => task.id === "checked" && task.text === "Milk"));
assert.ok(result.results[1].length > 0);
console.log("Verified archived build", built.build, built.artifact, result.metering);

const meter = createRunMeter({ ...demoMeterScope(built.record), source: harness.budget.source, cache: "unknown" });
const measured = { ...harness, observe: meter.observe };
const demo = await captureDemo(built, measured, { seed: "13", actions: [
  { op: "input", text: "add checked Milk", participant: 1 },
  { op: "touch", text: "check checked", participant: 1 },
] });
const checked = await verifyDemo(hit, measured, demo.object.id, demo.object.bytes);
assert.deepEqual(checked.summary, demo.summary);
assert.equal(checked.summary.touchCommands, 1);
assert.ok(checked.metering.every(sample => sample.bandwidthBytes === 0 && sample.outcome === "complete"));
console.log("Verified exact release demo", checked.summary);
const report = meter.report();
assert.equal(report.n, 6);
for (const pass of ["run", "reload", "replay"]) {
  const { metrics } = report.demo[pass];
  assert.equal(metrics.firstViewMs.n, pass === "reload" ? 0 : 2);
  const stages = ["verificationMs", "instantiateMs", "initMs", "firstViewMs", "actionsMs"];
  for (const key of stages) if (key !== "firstViewMs") assert.equal(metrics[key].n, 2);
  console.log("Checklist worker stages", report.tags, pass,
    Object.fromEntries(stages.map(key => [key, metrics[key]])));
}
