#!/usr/bin/env node
/**
 * Deterministic VM benchmark runner for #31724 (Contract #5).
 *
 * Operator script argument contract (#3352):
 *   Every argument is declared below and parsed strictly BEFORE any file I/O,
 *   subprocess, network call, or benchmark execution. Unknown flags, stray
 *   positionals, duplicate flags, `--opt=value` forms, valueless options,
 *   invalid enums, and out-of-range integers exit 2 naming the offending arg.
 *
 * Usage:
 *   node run_vm_bench.mjs [options]
 *
 * Options:
 *   --workload <id|all>        Builtin workload ("chip8-micro-js", "wasm4-micro-wasm", or "all");
 *                              or a host-bridge workload backed by the real Game.roc VM
 *                              ("chip8-roc-host", "superchip-roc-host", "xochip-roc-host";
 *                              needs the chip8-stdio binary, see host-bridge.mjs)
 *   --adapter <path>           External Contract #3 adapter module exporting createAdapter(options)
 *   --frames <int>             Warm frames per repetition (default: 120, integer >= 1)
 *   --reps <int>               Repetitions per workload (default: 3, integer >= 1)
 *   --tier <tier>              browser-wasm for Node, native for stdio
 *   --isolation <mode>         isolated|emulated (physical requires a device presenter)
 *   --locality <mode>          local|offline for Node, native for stdio (default: local)
 *   --out <path>               Write JSON suite report to PATH (default: stdout)
 *   --resources-out <path>     Write per-repetition Node CPU and available OS sensor readings
 *   --help                     Show this help message and exit 0
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import { cpuWallRatio, observedIteration, summarizeHostSensors } from "./resources.mjs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  BUDGET_PROFILES,
  DEFAULT_FRAMES,
  generateInputStream,
  getBuiltinWorkloads,
  loadAdapterWorkload,
  sha256Hex,
  summarizeIterations,
} from "./workloads.mjs";
import {
  HOST_BRIDGE_WORKLOAD_IDS,
  HostBridgeUnavailableError,
  getHostBridgeWorkloads,
} from "./host-bridge.mjs";

export const VALID_TIERS = new Set([
  "browser-wasm",
  "wasmtime-aot",
  "wasmtime-interp",
  "wasmi",
  "native",
  "tui",
  "android-webview",
]);

export const VALID_ISOLATIONS = new Set(["isolated", "emulated", "physical"]);
export const VALID_LOCALITIES = new Set(["local", "remote-hosted", "offline", "native"]);

export const FORBIDDEN_PRIVACY_KEYS = new Set([
  "rombytes",
  "romcontents",
  "inputtranscript",
  "savepayload",
  "privatesave",
  "apikey",
  "accesstoken",
  "token",
  "secret",
  "password",
  "username",
  "userid",
  "email",
  "replaydata",
  "privatekey",
  "sessiontoken",
  "authheader",
  "__proto__",
  "constructor",
  "prototype",
]);

export const PHYSICAL_PENDING_TARGETS = Object.freeze([
  Object.freeze({
    targetId: "android-webview-midrange",
    tier: "android-webview",
    isolation: "physical",
    status: "physical-pending",
    reason: "Physical midrange Android WebView device not attached in devbox CI; never extrapolated from emulator.",
    measured: null,
  }),
  Object.freeze({
    targetId: "android-webview-lowend",
    tier: "android-webview",
    isolation: "physical",
    status: "physical-pending",
    reason: "Physical low-end Android WebView device not attached in devbox CI; never extrapolated from emulator.",
    measured: null,
  }),
  Object.freeze({
    targetId: "desktop-arm64",
    tier: "native",
    isolation: "physical",
    status: "physical-pending",
    reason: "Physical arm64 desktop runner not available in x86_64 devbox; awaiting arm64 runner evidence.",
    measured: null,
  }),
]);

export class UsageError extends Error {
  constructor(message) {
    super(message);
    this.name = "UsageError";
  }
}

const VALUE_OPTIONS = new Set([
  "--workload",
  "--adapter",
  "--frames",
  "--reps",
  "--tier",
  "--isolation",
  "--locality",
  "--out",
  "--resources-out",
]);

function parsePositiveInt(raw, flagName) {
  if (!/^[1-9]\d*$/.test(raw)) {
    throw new UsageError(`${flagName} requires a positive integer, got ${JSON.stringify(raw)}`);
  }
  const n = Number(raw);
  if (!Number.isSafeInteger(n) || n < 1) {
    throw new UsageError(`${flagName} must be >= 1, got ${JSON.stringify(raw)}`);
  }
  return n;
}

export function parseArgs(argv) {
  const seen = new Set();
  const opts = {
    help: false,
    workload: null,
    adapter: null,
    frames: DEFAULT_FRAMES,
    reps: 3,
    tier: "browser-wasm",
    isolation: "isolated",
    locality: "local",
    out: null,
    resourcesOut: null,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help") {
      if (seen.has("--help")) {
        throw new UsageError(`duplicate flag: ${arg}`);
      }
      seen.add("--help");
      opts.help = true;
      continue;
    }

    if (arg.startsWith("--") && arg.includes("=")) {
      throw new UsageError(`--opt=value syntax is refused; use separate arguments: ${arg}`);
    }

    if (!VALUE_OPTIONS.has(arg)) {
      if (arg.startsWith("-")) {
        throw new UsageError(`unknown flag: ${arg}`);
      }
      throw new UsageError(`unexpected positional argument: ${arg}`);
    }

    if (seen.has(arg)) {
      throw new UsageError(`duplicate option: ${arg}`);
    }
    seen.add(arg);

    if (i + 1 >= argv.length) {
      throw new UsageError(`option requires a value: ${arg}`);
    }
    const val = argv[i + 1];
    i += 1;
    if (val === "" || val.startsWith("--")) {
      throw new UsageError(`option requires a non-empty value (got ${JSON.stringify(val)}): ${arg}`);
    }

    switch (arg) {
      case "--workload":
        opts.workload = val;
        break;
      case "--adapter":
        opts.adapter = val;
        break;
      case "--frames":
        opts.frames = parsePositiveInt(val, arg);
        break;
      case "--reps":
        opts.reps = parsePositiveInt(val, arg);
        break;
      case "--tier":
        if (!VALID_TIERS.has(val)) {
          throw new UsageError(`invalid --tier value: ${JSON.stringify(val)}`);
        }
        opts.tier = val;
        break;
      case "--isolation":
        if (!VALID_ISOLATIONS.has(val)) {
          throw new UsageError(`invalid --isolation value: ${JSON.stringify(val)}`);
        }
        opts.isolation = val;
        break;
      case "--locality":
        if (!VALID_LOCALITIES.has(val)) {
          throw new UsageError(`invalid --locality value: ${JSON.stringify(val)}`);
        }
        opts.locality = val;
        break;
      case "--resources-out":
        opts.resourcesOut = val;
        break;
      case "--out":
        opts.out = val;
        break;
      default:
        throw new UsageError(`unhandled option: ${arg}`);
    }
  }

  if (opts.help) return opts;

  if (HOST_BRIDGE_WORKLOAD_IDS.includes(opts.workload)) {
    if (!seen.has("--tier")) opts.tier = "native";
    if (!seen.has("--locality")) opts.locality = "native";
  }
  verifyRunner(opts);
  if (opts.out && opts.resourcesOut && path.resolve(opts.out) === path.resolve(opts.resourcesOut)) {
    throw new UsageError("--out and --resources-out must name different files");
  }
  if (opts.workload !== null && opts.adapter !== null) {
    throw new UsageError("cannot combine --workload and --adapter");
  }
  if (opts.workload === null && opts.adapter === null) {
    opts.workload = "all";
  }
  return opts;
}

function verifyRunner(opts) {
  if (opts.tier === "android-webview") {
    throw new UsageError("WebView measurements require a real WebView presenter, not the Node runner");
  }
  if (opts.isolation === "physical") {
    throw new UsageError("physical measurements require a device presenter and hardware evidence");
  }
  const bridge = !opts.adapter && HOST_BRIDGE_WORKLOAD_IDS.includes(opts.workload);
  if (opts.isolation !== "isolated" && opts.isolation !== "emulated") {
    throw new UsageError("invalid benchmark isolation");
  }
  if (bridge) {
    if (opts.tier !== "native" || opts.locality !== "native") {
      throw new UsageError("stdio requires --tier native and --locality native");
    }
  } else if (opts.tier !== "browser-wasm" || !["local", "offline"].includes(opts.locality)) {
    throw new UsageError("Node workloads use --tier browser-wasm and --locality local or offline");
  }
}

function normalizePrivacyKey(key) {
  return String(key).replaceAll(/[^a-zA-Z0-9]/g, "").toLowerCase();
}

function isForbiddenPrivacyKey(key) {
  if (key === "__proto__" || key === "constructor" || key === "prototype") {
    return true;
  }
  return FORBIDDEN_PRIVACY_KEYS.has(normalizePrivacyKey(key));
}

export function sanitizePrivacy(value) {
  let strippedFieldCount = 0;
  const ancestors = new WeakSet();

  function walk(node) {
    if (node === null || typeof node !== "object") {
      return node;
    }
    if (ancestors.has(node)) {
      return "[circular]";
    }
    ancestors.add(node);
    try {
      if (Array.isArray(node)) {
        return node.map((item) => walk(item));
      }
      const out = {};
      for (const key of Object.getOwnPropertyNames(node)) {
        if (isForbiddenPrivacyKey(key)) {
          strippedFieldCount += 1;
          continue;
        }
        out[key] = walk(node[key]);
      }
      return out;
    } finally {
      ancestors.delete(node);
    }
  }

  const clean = walk(value);
  return { clean, strippedFieldCount };
}

function detectGitRevision() {
  try {
    return execFileSync("git", ["rev-parse", "--short", "HEAD"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim() || "unknown";
  } catch {
    return "unknown";
  }
}

// /proc/cpuinfo also contains identifiers. Only retain numeric ARM
// implementer + part codes, never the raw text, node name or serial.
export function cpuModel(model, arch, readInfo = () => fs.readFileSync("/proc/cpuinfo", "utf8")) {
  const known = model?.trim();
  if (known && !/unknown/i.test(known)) return known;
  if (arch === "arm64") {
    try {
      const cores = readInfo().trim().split(/\r?\n\s*\r?\n/);
      const codes = new Set();
      for (const core of cores) {
        const vendor = /^CPU implementer[ \t]*:[ \t]*(0x[0-9a-f]{1,2})[ \t]*$/im.exec(core)?.[1];
        const part = /^CPU part[ \t]*:[ \t]*(0x[0-9a-f]{1,3})[ \t]*$/im.exec(core)?.[1];
        if (!vendor || !part) return arch + " unknown";
        codes.add(vendor.toLowerCase() + "/" + part.toLowerCase());
      }
      return "arm64 " + [...codes].sort().join(",");
    } catch {
      // Missing model is not evidence of an equal CPU on another host.
    }
  }
  return arch + " unknown";
}

export function collectEnvironment() {
  const cpus = os.cpus();
  const hardwareModel = cpuModel(cpus[0]?.model, os.arch());
  const cpuCount = Math.max(1, cpus.length);
  const memoryBytes = Math.max(1, os.totalmem());
  const osKernel = `${os.type()} ${os.release()} ${os.arch()}`;
  return {
    hardwareModel,
    cpuCount,
    memoryBytes,
    osKernel,
    runnerVersion: `node ${process.version}`,
    gitRevision: detectGitRevision(),
    startTimeUtc: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  };
}

export function buildUsageText() {
  return [
    "usage: run_vm_bench.mjs [--workload <id|all> | --adapter <path>] [--frames <int>] [--reps <int>]",
    "                        [--tier <tier>] [--isolation <isolated|emulated>]",
    "                        [--locality <local|offline|native>] [--out <path>] [--resources-out <path>] [--help]",
  ].join("\n");
}

export async function runBenchmarkSuite(opts, resources = []) {
  verifyRunner(opts);
  let workloads = [];
  if (opts.adapter !== null) {
    workloads = [await loadAdapterWorkload(opts.adapter, opts.adapterDescriptor)];
  } else {
    const builtins = getBuiltinWorkloads();
    if (opts.workload === "all") {
      workloads = builtins;
    } else {
      let match = builtins.find((w) => w.id === opts.workload);
      if (!match && HOST_BRIDGE_WORKLOAD_IDS.includes(opts.workload)) {
        try {
          match = (await getHostBridgeWorkloads()).find((w) => w.id === opts.workload);
        } catch (err) {
          if (err instanceof HostBridgeUnavailableError) throw new UsageError(err.message);
          throw err;
        }
      }
      if (!match) {
        throw new UsageError(
          `unknown --workload ${JSON.stringify(opts.workload)} (available: ${[...builtins.map((w) => w.id), ...HOST_BRIDGE_WORKLOAD_IDS].join(", ")}, all)`,
        );
      }
      workloads = [match];
    }
  }

  const environment = collectEnvironment();
  const results = [];

  for (const workload of workloads) {
    const inputs = generateInputStream(workload.seed, opts.frames);
    const inputStreamHash = sha256Hex(inputs);
    const iterations = [];
    const samples = [];

    for (let r = 0; r < opts.reps; r += 1) {
      iterations.push(await observedIteration(
        () => workload.runIteration(workload.seed, inputs),
        samples,
        Boolean(opts.resourcesOut),
      ));
    }

    const budgetProfile = BUDGET_PROFILES[workload.budgetClass] ?? BUDGET_PROFILES["60hz"];
    const summary = summarizeIterations(iterations, budgetProfile, workload.fuelLimit, {
      requiresTypedFramebuffer: Boolean(workload.requiresTypedFramebuffer),
    });

    // process.cpuUsage excludes a native stdio child. For host-bridge workloads,
    // use genuine child-process CPU samples read from /proc/<pid> when available;
    // never substitute Node's own process.cpuUsage for the child process.
    if (HOST_BRIDGE_WORKLOAD_IDS.includes(workload.id)) {
      const childSamples = iterations
        .filter(
          (it) =>
            typeof it.childProcessCpuUs === "number" &&
            Number.isFinite(it.childProcessCpuUs) &&
            it.childProcessCpuUs >= 0 &&
            typeof it.childWallUs === "number" &&
            Number.isFinite(it.childWallUs) &&
            it.childWallUs > 0,
        )
        .map((it) => ({ processCpuUs: it.childProcessCpuUs, elapsedUs: it.childWallUs }));
      summary.timings.cpuWallRatio =
        childSamples.length === iterations.length ? cpuWallRatio(childSamples) : null;
    } else {
      summary.timings.cpuWallRatio = cpuWallRatio(samples);
    }
    if (opts.resourcesOut) resources.push({ index: results.length, samples });
    const hostSensors = summarizeHostSensors(samples);

    const pinnedDigest = workload.pinnedExpectedDigests?.[opts.frames] ?? null;
    const expectedFinalDigest = pinnedDigest ?? summary.expectedFinalDigest;
    const actualFinalDigest = summary.actualFinalDigest;

    if (!summary.allDigestsMatch) {
      throw new Error(`non-deterministic digest across repetitions for ${workload.id}`);
    }
    if (actualFinalDigest !== expectedFinalDigest) {
      throw new Error(
        `determinism digest mismatch for ${workload.id}: expected ${expectedFinalDigest}, got ${actualFinalDigest}`,
      );
    }

    const rawRecord = {
      schema: "id.vm-bench-result/v1",
      schemaVersion: 1,
      workload: {
        id: workload.id,
        systemId: workload.systemId,
        profileId: workload.profileId,
        fixtureDigest: workload.fixtureDigest,
        seed: workload.seed,
        inputStreamHash,
        expectedFinalDigest,
        actualFinalDigest,
        frameCount: opts.frames,
        ticksExecuted: summary.ticksExecuted,
        ticksSkipped: summary.ticksSkipped,
      },
      target: {
        tier: opts.tier,
        isolation: opts.isolation,
        locality: opts.locality,
        runtimeName: workload.runtimeName,
        runtimeVersion: workload.runtimeVersion,
        buildId: workload.buildId,
        guestHash: workload.guestHash,
        supportedMode: opts.tier === "tui" ? "degraded" : "full",
        degradedReason: opts.tier === "tui" ? "line-mode terminal fallback" : null,
      },
      environment,
      timings: summary.timings,
      remotePhases: {
        state: "unknown",
        workerMs: null,
        doMs: null,
        d1Ms: null,
        queueMs: null,
        networkMs: null,
        wallEqualsCpuClaimed: false,
      },
      budget: summary.budget,
      repetitions: opts.reps,
      p95SamplesMs: summary.p95SamplesMs,
      privacy: {
        sanitized: true,
        strippedFieldCount: 0,
      },
      hostSensors,
      status: summary.budget.passed ? "ok" : "budget-exceeded",
    };

    const { clean, strippedFieldCount } = sanitizePrivacy(rawRecord);
    clean.privacy = { sanitized: true, strippedFieldCount };
    results.push(clean);
  }

  return {
    schema: "id.vm-bench-suite/v1",
    schemaVersion: 1,
    generatedAtUtc: environment.startTimeUtc,
    results,
    physicalPending: PHYSICAL_PENDING_TARGETS,
  };
}

async function main() {
  let opts;
  try {
    opts = parseArgs(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`usage error: ${err.message}\n${buildUsageText()}\n`);
    return 2;
  }

  if (opts.help) {
    process.stdout.write(`${buildUsageText()}\n`);
    return 0;
  }

  try {
    const resources = [];
    const suite = await runBenchmarkSuite(opts, resources);
    if (opts.resourcesOut) {
      const filename = path.resolve(opts.resourcesOut);
      const report = {
        schema: "id.vm-node-resources/v1",
        generatedAtUtc: suite.generatedAtUtc,
        cpuScope: "node-process-only",
        sensorScope: "whole-device",
        results: resources,
      };
      fs.mkdirSync(path.dirname(filename), { recursive: true });
      fs.writeFileSync(filename, JSON.stringify(report, null, 2) + "\n", "utf8");
    }
    const json = `${JSON.stringify(suite, null, 2)}\n`;
    if (opts.out !== null) {
      const target = path.resolve(opts.out);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, json, "utf8");
    } else {
      process.stdout.write(json);
    }
    const hasFailure = suite.results.some(
      (r) => r.status !== "ok" && r.status !== "physical-pending",
    );
    return hasFailure ? 1 : 0;
  } catch (err) {
    if (err instanceof UsageError) {
      process.stderr.write(`usage error: ${err.message}\n${buildUsageText()}\n`);
      return 2;
    }
    process.stderr.write(`benchmark error: ${err.message}\n`);
    return 1;
  }
}

function canonicalPath(p) {
  try {
    return fs.realpathSync(p);
  } catch {
    return path.resolve(p);
  }
}

const isMain =
  Boolean(process.argv[1]) &&
  canonicalPath(process.argv[1]) === canonicalPath(fileURLToPath(import.meta.url));
if (isMain) {
  main().then((code) => {
    process.exitCode = code;
  });
}
