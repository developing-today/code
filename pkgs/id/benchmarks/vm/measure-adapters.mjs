// Usage: node measure-adapters.mjs OUTPUT_DIR
// #3352: reject invalid arguments before running measurements or writing files.
// This measures adapter execution through getFrame in Node. The browser
// renderer and physical device presenters have their own measurements.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { BUILTIN_SYSTEMS } from "../../../id-explorer/platforms/system-registry.mjs";
import { runBenchmarkSuite } from "./run_vm_bench.mjs";

export function verifyRegistry(suite, descriptors = BUILTIN_SYSTEMS) {
  const expected = new Map(descriptors.map((d) => [d.systemId, d.profileId]));
  assert.equal(expected.size, 25);
  for (const { workload, repetitions, status, budget } of suite.results) {
    const { systemId, profileId, ticksExecuted, ticksSkipped } = workload;
    assert.ok(expected.has(systemId), "unknown or duplicate system " + systemId);
    assert.equal(profileId, expected.get(systemId), systemId);
    assert.equal(repetitions, 3);
    assert.equal(ticksExecuted, 120, systemId);
    assert.equal(ticksSkipped, 0, systemId);
    assert.equal(status, "ok", systemId + " " + JSON.stringify(budget.reasons));
    expected.delete(systemId);
  }
  assert.deepEqual([...expected.keys()], [], "missing registered system");
}

async function measure(outDir) {
  const root = fileURLToPath(new URL("../../../../", import.meta.url));
  const suite = { schema: "id.vm-bench-suite/v1", schemaVersion: 1,
    generatedAtUtc: new Date().toISOString(), results: [], physicalPending: [] };
  const resources = { schema: "id.vm-node-resources/v1", cpuScope: "node-process-only",
    sensorScope: "whole-device", generatedAtUtc: suite.generatedAtUtc, results: [] };
  const errors = [];
  for (const adapterDescriptor of BUILTIN_SYSTEMS) {
    const { systemId, adapterModule } = adapterDescriptor;
    try {
      assert.match(adapterModule, /^pkgs\/id-explorer\/platforms\/adapters\/[a-z0-9-]+\.mjs$/);
      const samples = [];
      const current = await runBenchmarkSuite({
        adapter: resolve(root, adapterModule), adapterDescriptor,
        frames: 120, reps: 3, tier: "browser-wasm", isolation: "isolated",
        locality: "local", resourcesOut: true,
      }, samples);
      assert.equal(current.results.length, 1);
      assert.equal(samples.length, 1);
      const [record] = current.results;
      const { workload, timings, status, budget } = record;
      assert.equal(workload.systemId, systemId);
      console.log("%s %s x3 ticks=%d skipped=%d p95=%dms %s %s", systemId, workload.profileId,
        workload.ticksExecuted, workload.ticksSkipped, timings.warmFrameP95Ms, status, JSON.stringify(budget.reasons));
      resources.results.push({ ...samples[0], index: suite.results.length });
      suite.results.push(record);
      suite.physicalPending = current.physicalPending;
    } catch (error) {
      console.error(systemId, error.message);
      errors.push(systemId);
    }
  }
  await mkdir(outDir, { recursive: true });
  await writeFile(resolve(outDir, "adapters.json"), JSON.stringify(suite, null, 2) + "\n");
  await writeFile(resolve(outDir, "resources.json"), JSON.stringify(resources, null, 2) + "\n");
  assert.deepEqual(errors, [], "adapter failures");
  verifyRegistry(suite);
  console.log("Measured every registered adapter profile (%d).", suite.results.length);
}

export function outputDirectory(args) {
  if (args.length !== 1 || !args[0].trim() || args[0].startsWith("-")) {
    throw Error("Usage: node measure-adapters.mjs OUTPUT_DIR; received " + JSON.stringify(args));
  }
  return args[0];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  let directory;
  try {
    directory = outputDirectory(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exit(2);
  }
  await measure(directory);
}
