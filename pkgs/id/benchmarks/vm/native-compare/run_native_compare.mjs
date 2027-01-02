#!/usr/bin/env node
/**
 * Wasmtime (Cranelift AOT and Pulley) vs Wasmi (interpreter) comparison driver for #31893.
 *
 * Runs the pinned `wasm4-micro-wasm` guest + pinned input stream from
 * ../workloads.mjs through the Rust `vm-native-compare` binary for all three engines
 * (identical guest bytes, seed, inputs, state window, fuel budget per frame),
 * verifies every engine's final state digest equals the pinned digest that the
 * Node/V8 tier also produces, then emits a vm-bench-suite/v1 document that the
 * existing schema/regression gate (../check_regression.py) validates.
 *
 * Operator script argument contract (#3352): all options declared here and
 * parsed strictly BEFORE any file I/O or subprocess. Unknown flags, stray
 * positionals, duplicates, `--opt=value`, valueless options, bad integers
 * exit 2 naming the offending argument.
 *
 * Usage:
 *   node run_native_compare.mjs --bin <path> --workdir <dir> --out <path>
 *        [--frames <int>] [--reps <int>] [--fuel-per-frame <int>]
 *        [--comparison-out <path>] [--help]
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { collectEnvironment, sanitizePrivacy, PHYSICAL_PENDING_TARGETS, UsageError } from "../run_vm_bench.mjs";
import { cpuWallRatio, summarizeHostSensors } from "../resources.mjs";
import {
  BUDGET_PROFILES,
  DEFAULT_SEED_WASM4,
  MAX_FUEL_PER_FRAME,
  buildWasm4MicroModule,
  generateInputStream,
  getBuiltinWorkloads,
  sha256Hex,
  summarizeIterations,
} from "../workloads.mjs";

const VALUE_OPTIONS = new Set([
  "--bin", "--workdir", "--out", "--frames", "--reps", "--fuel-per-frame", "--comparison-out",
]);
const ENGINES = Object.freeze([
  { engine: "wasmtime-aot", tier: "wasmtime-aot", runtimeName: "wasmtime" },
  { engine: "wasmtime-interp", tier: "wasmtime-interp", runtimeName: "wasmtime" },
  { engine: "wasmi", tier: "wasmi", runtimeName: "wasmi" },
]);

function posInt(raw, flag) {
  if (!/^[1-9]\d*$/.test(raw) || !Number.isSafeInteger(Number(raw))) {
    throw new UsageError(`${flag} requires a positive integer, got ${JSON.stringify(raw)}`);
  }
  return Number(raw);
}

export function parseArgs(argv) {
  const seen = new Set();
  const o = { help: false, bin: null, workdir: null, out: null, frames: 120, reps: 3, fuel: MAX_FUEL_PER_FRAME, comparisonOut: null };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--help") { o.help = true; continue; }
    if (a.startsWith("--") && a.includes("=")) throw new UsageError(`--opt=value form not accepted: ${a}`);
    if (!a.startsWith("--")) throw new UsageError(`unexpected positional argument: ${a}`);
    if (!VALUE_OPTIONS.has(a)) throw new UsageError(`unknown option: ${a}`);
    if (seen.has(a)) throw new UsageError(`duplicate option: ${a}`);
    seen.add(a);
    const v = argv[i + 1];
    if (v === undefined || v.startsWith("--")) throw new UsageError(`option ${a} requires a value`);
    i += 1;
    if (a === "--bin") o.bin = v;
    else if (a === "--workdir") o.workdir = v;
    else if (a === "--out") o.out = v;
    else if (a === "--frames") o.frames = posInt(v, a);
    else if (a === "--reps") o.reps = posInt(v, a);
    else if (a === "--fuel-per-frame") o.fuel = posInt(v, a);
    else o.comparisonOut = v;
  }
  if (!o.help) {
    for (const [k, f] of [["bin", "--bin"], ["workdir", "--workdir"], ["out", "--out"]]) {
      if (o[k] === null) throw new UsageError(`missing required option ${f}`);
    }
  }
  return o;
}

const USAGE = "usage: run_native_compare.mjs --bin <path> --workdir <dir> --out <path> [--frames <int>] [--reps <int>] [--fuel-per-frame <int>] [--comparison-out <path>] [--help]";

function toIteration(r, inputsLen) {
  return {
    validateMs: r.validateMs,
    compileMs: r.compileMs,
    coldLaunchMs: r.coldLaunchMs,
    frameTimes: r.frameMs,
    guestTimes: r.guestMs,
    guestMsAvg: r.guestMs.reduce((a, b) => a + b, 0) / inputsLen,
    abiMsAvg: r.abiTotalMs / inputsLen,
    renderMsAvg: r.renderTotalMs / inputsLen,
    snapshotMs: r.snapshotMs,
    restoreMs: r.restoreMs,
    inputToVisibleMsAvg: r.frameMs.reduce((a, b) => a + b, 0) / inputsLen,
    finalDigest: r.finalDigest,
    ticksExecuted: r.ticksExecuted,
    ticksSkipped: r.ticksSkipped,
    peakMemoryBytes: r.peakMemoryBytes,
    fuelUsedMaxPerFrame: r.fuelMaxPerFrame,
    artifactBytes: r.artifactBytes,
    allFramesAreTypedArray: true,
    lastFrameIsTypedArray: true,
    audioUnderruns: 0,
  };
}

export function checkEngineIdentity(engine, result) {
  const suffix = { "wasmtime-aot": "-cranelift-aot", "wasmtime-interp": "-pulley", wasmi: "-interpreter" };
  if (!Object.hasOwn(suffix, engine) || result?.engine !== engine ||
      !result?.runtimeVersion?.endsWith(suffix[engine])) {
    throw new Error("unexpected native implementation for " + engine);
  }
}

export async function main(argv) {
  const o = parseArgs(argv);
  if (o.help) { process.stdout.write(`${USAGE}\n`); return 0; }
  const guest = buildWasm4MicroModule();
  const guestHash = sha256Hex(guest);
  const inputs = generateInputStream(DEFAULT_SEED_WASM4, o.frames);
  const inputHash = sha256Hex(inputs);
  const wasm4 = getBuiltinWorkloads().find((w) => w.id === "wasm4-micro-wasm");
  const pinned = wasm4.pinnedExpectedDigests?.[o.frames] ?? null;
  // Oracle: the Node/V8 tier executing the very same guest/inputs.
  const v8 = await wasm4.runIteration(DEFAULT_SEED_WASM4, inputs);
  const expected = pinned ?? v8.finalDigest;
  if (v8.finalDigest !== expected) throw new Error(`V8 digest ${v8.finalDigest} != pinned ${expected}`);

  fs.mkdirSync(o.workdir, { recursive: true });
  const wasmPath = path.join(o.workdir, "wasm4-micro.wasm");
  const inPath = path.join(o.workdir, "inputs.bin");
  fs.writeFileSync(wasmPath, guest);
  fs.writeFileSync(inPath, inputs);

  const environment = collectEnvironment();
  const profile = BUDGET_PROFILES["60hz"];
  const results = [];
  const comparison = { guestHash, inputStreamHash: inputHash, expectedFinalDigest: expected, frames: o.frames, reps: o.reps, fuelPerFrame: o.fuel, engines: {} };
  for (const e of ENGINES) {
    const iterations = [];
    const cpuSamples = [];
    let version = "unknown";
    let note = "";
    for (let r = 0; r < o.reps; r += 1) {
      const out = execFileSync(o.bin, [
        "--engine", e.engine, "--wasm", wasmPath, "--inputs", inPath,
        "--seed", String(DEFAULT_SEED_WASM4), "--fuel-per-frame", String(o.fuel),
      ], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
      const parsed = JSON.parse(out);
      checkEngineIdentity(e.engine, parsed);
      if (parsed.finalDigest !== expected) {
        throw new Error(`${e.engine} digest ${parsed.finalDigest} != pinned ${expected}`);
      }
      if (parsed.ticksSkipped !== 0 || parsed.ticksExecuted !== o.frames) {
        throw new Error(`${e.engine} skipped ticks`);
      }
      version = parsed.runtimeVersion;
      note = parsed.note;
      if (
        typeof parsed.processCpuMs === "number" &&
        Number.isFinite(parsed.processCpuMs) &&
        parsed.processCpuMs >= 0 &&
        typeof parsed.wallMs === "number" &&
        Number.isFinite(parsed.wallMs) &&
        parsed.wallMs > 0
      ) {
        cpuSamples.push({ processCpuUs: parsed.processCpuMs * 1000, elapsedUs: parsed.wallMs * 1000 });
      }
      iterations.push(toIteration(parsed, o.frames));
    }
    const summary = summarizeIterations(iterations, profile, o.fuel, { requiresTypedFramebuffer: true });
    summary.timings.cpuWallRatio = cpuSamples.length === o.reps ? cpuWallRatio(cpuSamples) : null;
    if (!summary.allDigestsMatch) throw new Error(`${e.engine} non-deterministic across reps`);
    const raw = {
      schema: "id.vm-bench-result/v1",
      schemaVersion: 1,
      workload: {
        id: "wasm4-micro-wasm", systemId: "wasm4", profileId: "default",
        fixtureDigest: guestHash, seed: DEFAULT_SEED_WASM4, inputStreamHash: inputHash,
        expectedFinalDigest: expected, actualFinalDigest: summary.actualFinalDigest,
        frameCount: o.frames, ticksExecuted: summary.ticksExecuted, ticksSkipped: summary.ticksSkipped,
      },
      target: {
        tier: e.tier, isolation: "isolated", locality: "native",
        runtimeName: e.runtimeName, runtimeVersion: version,
        buildId: "native-compare-release-opt3", guestHash,
        supportedMode: "full", degradedReason: null,
      },
      environment,
      timings: summary.timings,
      remotePhases: { state: "unknown", workerMs: null, doMs: null, d1Ms: null, queueMs: null, networkMs: null, wallEqualsCpuClaimed: false },
      budget: summary.budget,
      repetitions: o.reps,
      p95SamplesMs: summary.p95SamplesMs,
      privacy: { sanitized: true, strippedFieldCount: 0 },
      hostSensors: summarizeHostSensors(),
      status: summary.budget.passed ? "ok" : "budget-exceeded",
    };
    const { clean, strippedFieldCount } = sanitizePrivacy(raw);
    clean.privacy = { sanitized: true, strippedFieldCount };
    results.push(clean);
    comparison.engines[e.engine] = { runtimeVersion: version, note, timings: summary.timings, p95SamplesMs: summary.p95SamplesMs };
  }
  const t = comparison.engines;
  comparison.v8Reference = { runtimeVersion: process.version, finalDigest: v8.finalDigest };
  comparison.ratios = {
    warmFrameP50PulleyOverWasmtime: t["wasmtime-interp"].timings.warmFrameP50Ms / t["wasmtime-aot"].timings.warmFrameP50Ms,
    warmFrameP50WasmiOverWasmtime: t.wasmi.timings.warmFrameP50Ms / t["wasmtime-aot"].timings.warmFrameP50Ms,
    guestMsWasmiOverWasmtime: t.wasmi.timings.guestMs / t["wasmtime-aot"].timings.guestMs,
    compileMsWasmtimeOverWasmi: t["wasmtime-aot"].timings.compileMs / t.wasmi.timings.compileMs,
  };
  const suite = { schema: "id.vm-bench-suite/v1", schemaVersion: 1, generatedAtUtc: environment.startTimeUtc, results, physicalPending: PHYSICAL_PENDING_TARGETS };
  fs.mkdirSync(path.dirname(path.resolve(o.out)), { recursive: true });
  fs.writeFileSync(o.out, `${JSON.stringify(suite, null, 2)}\n`, "utf8");
  if (o.comparisonOut !== null) {
    fs.mkdirSync(path.dirname(path.resolve(o.comparisonOut)), { recursive: true });
    fs.writeFileSync(o.comparisonOut, `${JSON.stringify(comparison, null, 2)}\n`, "utf8");
  }
  return results.some((r) => r.status !== "ok") ? 1 : 0;
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url))) {
  main(process.argv.slice(2)).then((c) => { process.exitCode = c; }, (err) => {
    if (err instanceof UsageError) { process.stderr.write(`usage error: ${err.message}\n${USAGE}\n`); process.exitCode = 2; }
    else { process.stderr.write(`native-compare error: ${err.message}\n`); process.exitCode = 1; }
  });
}
