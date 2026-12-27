import { readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { isDeepStrictEqual } from "node:util";

import { classes, generate } from "./generate.mjs";
import { simulate } from "./simulate.mjs";

export const budgets = JSON.parse(readFileSync(new URL("budgets.json", import.meta.url), "utf8"));

export function readCorpus(text = readFileSync(new URL("corpus.jsonl", import.meta.url), "utf8")) {
  return text.trim().split("\n").map((line, index) => {
    const row = JSON.parse(line);
    const failure = ["unresolved", "fixed"].includes(row.status) && row.observed != null &&
      Array.isArray(row.fixes) && row.fixes.every(n => Number.isSafeInteger(n) && n > 0) &&
      (row.status === "unresolved" || row.fixes.length > 0);
    if (row.version !== 1 || !classes.includes(row.kind) || !row.expected || !row.input?.events?.length ||
        !(failure || row.status === "fixture")) throw Error("invalid payment corpus row " + (index + 1));
    return row;
  });
}

export function distribution(values) {
  if (!values.length) throw Error("missing samples");
  const sorted = [...values].sort((a, b) => a - b);
  const rank = n => sorted[Math.ceil(n * sorted.length / 100) - 1];
  return { count: sorted.length, best: sorted[0], q1: rank(25), median: rank(50), q3: rank(75),
    p90: rank(90), p95: rank(95), p99: rank(99), worst: sorted.at(-1) };
}

// Keep the original failure forever. Only exact matches of an unresolved
// case, expected result and observed result can be suppressed.
function identity({ version, backend, kind, input, expected, observed }) {
  return JSON.stringify([version, backend, kind, input, expected, observed]);
}

export function run({
  execute = simulate, backend = "model", corpus = readCorpus(), seed = 32587, count = 4096,
  limits = budgets, now = () => performance.now(),
} = {}) {
  if (!Number.isSafeInteger(count) || count <= 0) throw Error("count must be a positive integer");
  if (!Number.isInteger(seed) || seed < 0 || seed > 0xffffffff) throw Error("seed must be uint32");
  for (const budget of [limits.generatedMsPer4096, limits.corpusMs, ...classes.map(k => limits.p99Us[k])]) {
    if (!Number.isFinite(budget) || budget <= 0) throw Error("missing or invalid timing budget");
  }

  const known = new Set(corpus.filter(row => row.status === "unresolved").map(identity));
  const candidates = [], samples = new Map(), violations = [];
  let failures = 0, example;
  function check(row) {
    const input = structuredClone(row.input);
    const start = now();
    let actual;
    try {
      actual = execute(input);
    } catch (error) {
      actual = { threw: String(error) };
    }
    const elapsed = (now() - start) * 1000;
    if (!samples.has(row.kind)) samples.set(row.kind, []);
    samples.get(row.kind).push(elapsed);
    if (isDeepStrictEqual(actual, row.expected)) return;
    failures++;
    const failure = { ...row, backend, status: "unresolved", observed: actual ?? { missing: true }, fixes: [] };
    example ??= failure;
    const key = identity(failure);
    if (!known.has(key)) {
      known.add(key);
      candidates.push(failure);
    }
  }

  const startCpu = process.cpuUsage();
  const start = now();
  for (const row of corpus) check(row);
  const afterCorpus = now();
  for (let i = 0; i < count; ++i) check(generate((seed + i) >>> 0));
  const generatedMs = now() - afterCorpus, corpusMs = afterCorpus - start;
  const cpu = process.cpuUsage(startCpu);
  const generatedLimitMs = limits.generatedMsPer4096 * Math.max(1, count / 4096);
  if (corpusMs > limits.corpusMs) violations.push("corpus");
  if (generatedMs > generatedLimitMs) violations.push("generated");
  const timings = {};
  for (const [kind, values] of samples) {
    timings[kind] = distribution(values);
    if (timings[kind].p99 > limits.p99Us[kind]) violations.push(kind);
  }

  const total = corpus.length + count;
  const systemic = total >= 20 && failures >= total * 0.9;
  const report = {
    backend, seed, count, saved: corpus.length, failures, systemic, violations, timingsUs: timings,
    corpusMs, generatedMs, generatedLimitMs, limits, worker: { cores: availableParallelism(), cpuUs: cpu },
    assessmentRequired: Boolean(failures || violations.length),
  };
  return { report, example, candidates: systemic ? [] : candidates };
}

// Never modify Git state or post data. A trusted, separate PR workflow can
// consume the synthetic JSON Lines file on main. Avoid untrusted PR inputs.
export function saveCandidates(candidates, env = process.env) {
  if (!candidates.length || env.GITHUB_REPOSITORY !== "developing-today/code" ||
      env.GITHUB_REF !== "refs/heads/main" || env.GITHUB_EVENT_NAME !== "push" || !env.RUNNER_TEMP) return;
  const backend = candidates[0].backend === "ledger" ? "ledger" : "model";
  const path = join(env.RUNNER_TEMP, "payment-failures-" + process.pid + "-" + backend + ".jsonl");
  const lines = candidates.map(row => JSON.stringify({ ...row, commit: env.GITHUB_SHA }));
  writeFileSync(path, lines.join("\n") + "\n", { flag: "wx" });
  return path;
}
