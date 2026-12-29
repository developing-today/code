import { readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { isDeepStrictEqual } from "node:util";

import { classes, generate } from "./generate.mjs";
import { integratedClasses, generateIntegrated, simulateIntegrated } from "./integrated.mjs";
import { simulateLedger } from "./ledger-adapter.mjs";
import { identity, readCorpus } from "./promote.mjs";
import { measuredCase } from "./signed-cases.mjs";
import { simulate } from "./simulate.mjs";

export { identity, readCorpus };
export const budgets = JSON.parse(readFileSync(new URL("budgets.json", import.meta.url), "utf8"));
const adapters = {
  model: { classes, generate, execute: simulate },
  ledger: { classes, generate, execute: simulateLedger },
  integrated: { classes: integratedClasses, generate: generateIntegrated, execute: simulateIntegrated },
};
export const backends = Object.freeze(Object.keys(adapters));

export function distribution(values) {
  if (!values.length) throw Error("missing samples");
  const sorted = [...values].sort((a, b) => a - b);
  const rank = n => sorted[Math.ceil(n * sorted.length / 100) - 1];
  return { count: sorted.length, best: sorted[0], q1: rank(25), median: rank(50), q3: rank(75),
    p90: rank(90), p95: rank(95), p99: rank(99), worst: sorted.at(-1) };
}

// The original shared fixtures predate backend IDs. Saved observations
// always belong to exactly one implementation, including after a fix.
function applicable(corpus, backend) {
  return corpus.filter(row => {
    const target = row.backend;
    if (target === undefined && row.status === "fixture" && classes.includes(row.kind))
      return backend !== "integrated";
    if (!backends.includes(target) || !adapters[target].classes.includes(row.kind))
      throw Error("invalid payment corpus backend");
    return target === backend;
  });
}

const errors = new Set(["Error", "TypeError", "RangeError", "SyntaxError", "ReferenceError", "LedgerError"]);
function observedException(error) {
  // Never send an exception message, stack or worker path to a corpus PR.
  return { threw: errors.has(error?.name) ? error.name : "Error" };
}

// The ordinary model and fault-injection probes stay synchronous. The
// measured runner must also service signed rows on corpus replay.
export function run(options = {}) {
  const result = experiment(options, false).next();
  if (!result.done) throw Error("signed host required for payment replay");
  return result.value;
}

export async function runSigned(options, host) {
  if (options.backend !== "integrated" || typeof host !== "function") throw Error("missing signed host");
  const work = experiment(options, true);
  let result = work.next();
  while (!result.done) {
    let observed;
    try { observed = await host(result.value); }
    catch (error) { observed = observedException(error); }
    result = work.next(observed ?? { missing: true });
  }
  return result.value;
}

function* experiment({
  execute, backend = "model", corpus, seed = 32587, count = 4096,
  limits = budgets, now = () => performance.now(),
}, signed) {
  if (!backends.includes(backend)) throw Error("unknown payment fuzzer backend");
  const adapter = adapters[backend];
  execute ??= adapter.execute;
  if (typeof execute !== "function") throw Error("missing payment executor");
  if (!Number.isSafeInteger(count) || count <= 0) throw Error("count must be a positive integer");
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw Error("seed must be uint32");
  for (const budget of [limits.generatedMsPer4096, limits.corpusMs, ...adapter.classes.map(k => limits.p99Us?.[k])]) {
    if (!Number.isFinite(budget) || budget <= 0) throw Error("missing or invalid timing budget");
  }

  const startCpu = process.cpuUsage();
  const start = now();
  const saved = applicable(corpus ?? readCorpus(), backend);
  const known = new Set(saved.filter(row => row.status === "unresolved").map(identity));
  const candidates = [], samples = new Map(), violations = [], occurrences = [];
  let failures = 0, example;
  const signedSamples = new Map();
  function* check(row) {
    if (!adapter.classes.includes(row.kind)) throw Error("unbudgeted payment class");
    const input = structuredClone(row.input);
    const sample = input.signed;
    if (sample) delete input.signed;
    const start = now();
    let actual;
    try {
      actual = execute(input);
    } catch (error) {
      actual = observedException(error);
    }
    if (sample) {
      const scenario = sample.scenario;
      const before = now();
      const observed = yield sample;
      const duration = (now() - before) * 1000;
      if (!Number.isFinite(duration) || duration < 0) throw Error("invalid signed measurement");
      if (!signedSamples.has(scenario)) signedSamples.set(scenario, []);
      signedSamples.get(scenario).push(duration);
      if (actual && !actual.threw) actual = { ...actual, signed: observed };
    }
    const elapsed = (now() - start) * 1000;
    if (!Number.isFinite(elapsed) || elapsed < 0) throw Error("invalid measurement");
    if (!samples.has(row.kind)) samples.set(row.kind, []);
    samples.get(row.kind).push(elapsed);
    if (isDeepStrictEqual(actual, row.expected)) return;
    failures++;
    // A fixed case that regresses needs its own commit and PR history.
    const failure = { version: row.version, backend, kind: row.kind, seed: row.seed, input: row.input,
      expected: row.expected, status: "unresolved", observed: actual ?? { missing: true }, fixes: [] };
    example ??= failure;
    const key = identity(failure);
    if (!known.has(key)) {
      known.add(key);
      candidates.push(failure);
    }
  }

  for (const row of saved) yield* check(row);
  const afterCorpus = now();
  const corpusCpuUs = process.cpuUsage(startCpu);
  const corpusFailures = failures;
  const generateRow = signed ? measuredCase : adapter.generate;
  for (let i = 0; i < count; ++i) yield* check(generateRow((seed + i) >>> 0));
  const generatedMs = now() - afterCorpus, corpusMs = afterCorpus - start;
  const cpuUs = process.cpuUsage(startCpu);
  const generatedCpuUs = { user: cpuUs.user - corpusCpuUs.user, system: cpuUs.system - corpusCpuUs.system };
  if (![generatedMs, corpusMs].every(ms => Number.isFinite(ms) && ms >= 0)) throw Error("invalid measurement");

  const generatedLimitMs = limits.generatedMsPer4096 * Math.max(1, count / 4096);
  function over(metric, actual, limit, unit) {
    if (actual <= limit) return false;
    violations.push(metric);
    occurrences.push({ metric, actual, limit, unit });
    return true;
  }
  const budgetBreaches = {
    corpus: over("corpus", corpusMs, limits.corpusMs, "ms"),
    generated: over("generated", generatedMs, generatedLimitMs, "ms"),
    classes: [],
  };
  const timingsUs = {};
  for (const [kind, values] of samples) {
    timingsUs[kind] = distribution(values);
    if (over(kind, timingsUs[kind].p99, limits.p99Us[kind], "p99-us")) budgetBreaches.classes.push(kind);
  }

  // A growing archive of passing cases must not mask a systemic failure
  // in newly generated schedules (or the reverse).
  const flood = (n, broken) => n >= 20 && broken >= n * 0.9;
  const systemic = flood(saved.length + count, failures) || flood(saved.length, corpusFailures) ||
    flood(count, failures - corpusFailures);
  if (failures) occurrences.push({ metric: "correctness", actual: failures, limit: 0, unit: "cases" });
  const assessmentRequired = occurrences.length > 0;
  const report = {
    version: 1, backend, seed, count, saved: saved.length, failures, corpusFailures, systemic,
    candidateCount: systemic ? 0 : candidates.length,
    violations, timingsUs, corpusMs, generatedMs, generatedLimitMs, limits, budgetBreaches,
    ...(signed && { signedTimingsUs: Object.fromEntries([...signedSamples].map(([kind, values]) =>
      [kind, distribution(values)])) }),
    // This is a signal for investigation, never an automatic diagnosis.
    corpusGrowthSuspected: budgetBreaches.corpus && !budgetBreaches.generated && !budgetBreaches.classes.length,
    worker: { cores: availableParallelism(), node: process.versions.node,
      wallMs: corpusMs + generatedMs, cpuUs, corpusCpuUs, generatedCpuUs },
    assessmentRequired, assessment: { status: assessmentRequired ? "pending" : "clear", occurrences },
  };
  return { report, example, candidates: systemic ? [] : candidates };
}

const sha = value => typeof value === "string" && /^[0-9a-f]{40}$/.test(value);
function runCommit(env) {
  const dispatched = env.GITHUB_EVENT_NAME === "workflow_dispatch" && env.GITHUB_REF === "refs/heads/main";
  const pinned = dispatched ? env.PAYMENT_FUZZ_SIGNIFICANT_WIP : undefined;
  const commit = env.PAYMENT_FUZZ_COMMIT ?? (pinned || env.GITHUB_SHA);
  return sha(commit) ? commit : null;
}

function file(env, name, backend, extension) {
  if (!backends.includes(backend)) throw Error("unknown payment fuzzer backend");
  return join(env.RUNNER_TEMP, "payment-" + name + "-" + process.pid + "-" + backend + extension);
}

// Store measurements for green runs too. Include the occurrence coordinates
// even for several commits tested within one push or separate CI attempts.
export function saveReport(report, env = process.env) {
  if (!env.RUNNER_TEMP) return;
  const path = file(env, "report", report.backend, ".json");
  const data = { ...report, commit: runCommit(env), runId: env.GITHUB_RUN_ID ?? null,
    runAttempt: env.GITHUB_RUN_ATTEMPT ?? null };
  writeFileSync(path, JSON.stringify(data) + "\n", { flag: "wx" });
  return path;
}

// No checkout mutation, credentials or network. Only a trusted dispatch
// on main may opt in a significant WIP by its exact immutable commit.
export function saveCandidates(candidates, env = process.env) {
  if (!candidates.length || env.GITHUB_REPOSITORY !== "developing-today/code" ||
      env.GITHUB_REF !== "refs/heads/main" || !env.RUNNER_TEMP) return;
  const commit = runCommit(env);
  const wip = env.PAYMENT_FUZZ_SIGNIFICANT_WIP;
  const allowed = (env.GITHUB_EVENT_NAME === "push" && !wip) ||
    (env.GITHUB_EVENT_NAME === "workflow_dispatch" && commit === (wip || env.GITHUB_SHA));
  if (!allowed || !commit) return;
  const backend = candidates[0].backend;
  if (!candidates.every(row => row.backend === backend)) throw Error("mixed payment failure backends");
  const path = file(env, "failures", backend, ".jsonl");
  const lines = candidates.map(row => JSON.stringify({ ...row, commit }));
  writeFileSync(path, lines.join("\n") + "\n", { flag: "wx" });
  return path;
}
