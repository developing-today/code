// Oracles: Linux sysfs units, missing-data semantics and elapsed-time weighting.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { cpuWallRatio, sensors } from "./resources.mjs";
import { parseArgs, runBenchmarkSuite } from "./run_vm_bench.mjs";

test("CPU time may exceed wall time and is weighted by actual duration", () => {
  assert.equal(cpuWallRatio([]), null);
  assert.equal(cpuWallRatio([{ elapsedUs: 5, processCpuUs: 8 }, { elapsedUs: 1, processCpuUs: 1 }]), 1.5);
});

test("only valid CPU zones and complete discharging batteries contribute", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "vm-sensors-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (dir, attrs) => {
    fs.mkdirSync(path.join(root, dir), { recursive: true });
    for (const [k, v] of Object.entries(attrs)) fs.writeFileSync(path.join(root, dir, k), v);
  };
  assert.deepEqual(sensors(root), { cpuTempC: null, batteryDischargeW: null });
  write("thermal/thermal_zone0", { type: "cpu-thermal", temp: "51250\n" });
  write("thermal/thermal_zone1", { type: "ambient", temp: "90000" });
  write("thermal/thermal_zone2", { type: "soc", temp: "invalid" });
  write("power_supply/BAT0", { type: "Battery", status: "Discharging", power_now: "2450000" });
  assert.deepEqual(sensors(root), { cpuTempC: 51.25, batteryDischargeW: 2.45 });
  write("power_supply/BAT1", { type: "Battery", status: "Charging" });
  assert.equal(sensors(root).batteryDischargeW, null);
  write("power_supply/BAT1", { status: "Discharging", power_now: "550000" });
  assert.equal(sensors(root).batteryDischargeW, 3);
});

test("the Node runner cannot create physical WebView evidence by relabelling results", () => {
  assert.throws(() => parseArgs(["--tier", "android-webview"]), /WebView/);
  assert.throws(() => parseArgs(["--isolation", "physical"]), /physical/);
  assert.throws(() => parseArgs(["--out", "r", "--resources-out", "./r"]), /different/);
});

test("real Node samples reconstruct the declared ratio for each workload", async () => {
  const options = parseArgs(["--frames", "8", "--reps", "2", "--resources-out", "unused.json"]);
  const rows = [];
  const suite = await runBenchmarkSuite(options, rows);
  assert.equal(rows.length, suite.results.length);
  for (const [i, { samples }] of rows.entries()) {
    assert.equal(samples.length, 2);
    assert.ok(samples.every((s) => s.elapsedUs > 0 && s.processCpuUs >= 0));
    assert.equal(suite.results[i].timings.cpuWallRatio, cpuWallRatio(samples));
    assert.deepEqual(Object.keys(rows[i]).sort(), ["index", "samples"]);
  }
});

test("the exported API enforces the same presenter boundary as the CLI", async () => {
  const options = parseArgs([]);
  for (const mismatch of [
    { tier: "android-webview" }, { isolation: "physical" }, { locality: "remote-hosted" },
    { tier: "wasmtime-aot" }, { tier: "wasmi" }, { tier: "wasmtime-interp" }, { tier: "native" }, { tier: "tui" },
  ]) {
    await assert.rejects(() => runBenchmarkSuite({ ...options, ...mismatch }), /WebView|physical|Node workloads/);
  }
});

test("the CLI writes separate time-correlated suite and resource files", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vm-resources-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const report = path.join(dir, "suite.json");
  const sidecar = path.join(dir, "samples.json");
  execFileSync(process.execPath, [fileURLToPath(new URL("./run_vm_bench.mjs", import.meta.url)),
    "--frames", "8", "--reps", "2", "--out", report, "--resources-out", sidecar]);
  const suite = JSON.parse(fs.readFileSync(report, "utf8"));
  const resource = JSON.parse(fs.readFileSync(sidecar, "utf8"));
  assert.equal(resource.generatedAtUtc, suite.generatedAtUtc);
  assert.equal(resource.cpuScope, "node-process-only");
  assert.equal(resource.sensorScope, "whole-device");
  assert.equal(resource.results.length, suite.results.length);
  for (const { index, samples } of resource.results) {
    assert.equal(suite.results[index].timings.cpuWallRatio, cpuWallRatio(samples));
  }
});
