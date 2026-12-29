// #32587. The trusted recorder only parses data. Do not import the tested
// revision, run a simulator, expose artifact text, or decide a cause here.
import { closeSync, lstatSync, openSync, readFileSync, readSync, readdirSync, realpathSync } from "node:fs";
import { join, resolve, sep } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { classes } from "./generate.mjs";
import { integratedClasses } from "./integrated-cases.mjs";

const requireValid = value => { if (!value) throw Error("invalid report"); };
const natural = value => Number.isSafeInteger(value) && value >= 0;
const duration = value => Number.isFinite(value) && value >= 0;
const flood = (n, broken) => n >= 20 && broken >= n * 0.9;
const backends = ["model", "ledger", "integrated"];
const { GITHUB_RUN_ID: run, GITHUB_RUN_ATTEMPT: attempt, RUNNER_TEMP: temp } = process.env;
const [directory, sha] = process.argv.slice(2);

function countRows(candidate) {
  requireValid(candidate.size > 0 && candidate.size <= 256 * 1024 * 1024);
  const fd = openSync(candidate.file, "r");
  const buffer = Buffer.alloc(65536);
  let lines = 0, last;
  try {
    for (;;) {
      const n = readSync(fd, buffer, 0, buffer.length, null);
      if (!n) break;
      for (let i = 0; i < n; ++i) if (buffer[i] === 10) ++lines;
      last = buffer[n - 1];
    }
  } finally { closeSync(fd); }
  requireValid(last === 10);
  return lines;
}

function inspect(report, backend) {
  const { count, saved, failures, corpusFailures, limits, timingsUs, assessment, systemic } = report;
  requireValid(report.version === 1 && report.commit === sha && report.backend === backend &&
    report.runId === run && report.runAttempt === attempt &&
    [count, saved, failures, corpusFailures].every(natural) && count > 0 && corpusFailures <= saved &&
    failures >= corpusFailures && failures - corpusFailures <= count);
  requireValid(systemic === (flood(saved + count, failures) || flood(saved, corpusFailures) ||
    flood(count, failures - corpusFailures)));
  // Reconstruct the breaches and compare to the submitted inventory. Only
  // fixed metric names and checked finite numeric measurements reach Markdown.
  const measured = new Map();
  function timing(metric, actual, limit, unit) {
    requireValid(duration(actual) && duration(limit) && limit > 0);
    if (actual > limit) measured.set(metric, { metric, actual, limit, unit });
  }
  timing("corpus", report.corpusMs, limits.corpusMs, "ms");
  timing("generated", report.generatedMs, limits.generatedMsPer4096 * Math.max(1, count / 4096), "ms");
  const allowed = backend === "integrated" ? integratedClasses : classes;
  let samples = 0;
  for (const [kind, distribution] of Object.entries(timingsUs)) {
    requireValid(allowed.includes(kind) && natural(distribution.count) && distribution.count > 0);
    samples += distribution.count;
    const values = ["best", "q1", "median", "q3", "p90", "p95", "p99", "worst"].map(k => distribution[k]);
    requireValid(values.every((n, i) => duration(n) && (!i || n >= values[i - 1])));
    timing(kind, distribution.p99, limits.p99Us[kind], "p99-us");
  }
  requireValid(duration(limits.generatedMsPer4096) && samples === count + saved && report.generatedLimitMs === limits.generatedMsPer4096 * Math.max(1, count / 4096));
  if (failures) measured.set("correctness", { metric: "correctness", actual: failures, limit: 0, unit: "cases" });
  requireValid(report.assessmentRequired === (measured.size > 0) &&
    assessment.status === (measured.size ? "pending" : "clear") &&
    Array.isArray(assessment.occurrences) && measured.size === assessment.occurrences.length);
  const lines = [];
  for (const observation of assessment.occurrences) {
    const expected = measured.get(observation.metric);
    requireValid(expected && isDeepStrictEqual(expected, observation));
    measured.delete(expected.metric);
    lines.push(expected.metric + " " + expected.actual + " " + expected.unit + " (limit " + expected.limit + ")");
  }
  if (systemic) lines[lines.length - 1] += " (systemic failure, individual cases withheld)";
  return lines;
}

function occurrence(backend, detail) {
  console.log("- " + run + "/" + attempt + "/" + sha + "/" + backend + "/" + detail);
}

function inventory() {
  const path = resolve(directory);
  requireValid(/^[0-9a-f]{40}$/.test(sha) && path === realpathSync(path) &&
    path.startsWith(realpathSync(temp) + sep));
  const byBackend = new Map(backends.map(name => [name, { report: [], failures: [] }]));
  let valid = true;
  for (const name of readdirSync(path)) {
    const file = join(path, name), info = lstatSync(file);
    const match = /^payment-(failures|report)-([0-9]+)-(model|ledger|integrated)\.(jsonl|json)$/.exec(name);
    if (!info.isFile() || info.nlink !== 1 || !match ||
        match[4] !== (match[1] === "report" ? "json" : "jsonl")) {
      valid = false;
      continue;
    }
    byBackend.get(match[3])[match[1]].push({ file, pid: match[2], size: info.size });
  }
  if (!valid) occurrence("runner", "missing unexpected artifact entry");
  for (const [backend, files] of byBackend) {
    try {
      requireValid(files.report.length === 1 && files.report[0].size <= 1024 * 1024);
      const raw = readFileSync(files.report[0].file, "utf8");
      const report = JSON.parse(raw);
      requireValid(JSON.stringify(report) + "\n" === raw);
      const lines = inspect(report, backend);
      for (const line of lines) occurrence(backend, line);
      requireValid(!files.failures.length || (files.failures.length === 1 &&
        files.failures[0].pid === files.report[0].pid && !report.systemic && report.failures > 0));
      // Earlier commits in a multi-SHA push can predate candidateCount.
      // Their matching unresolved rows still suppress duplicate artifacts.
      const found = files.failures.length ? countRows(files.failures[0]) : 0;
      requireValid(found <= report.failures && (report.candidateCount === undefined || found === report.candidateCount));
    } catch {
      occurrence(backend, files.report.length ? "missing invalid report or candidates" : "missing report");
      valid = false;
    }
  }
  return valid;
}

requireValid(/^[0-9a-f]{40}$/.test(sha) && /^[0-9]+$/.test(run) && /^[0-9]+$/.test(attempt));
try {
  if (!inventory()) process.exitCode = 1;
} catch {
  occurrence("runner", "missing unreadable revision artifact");
  process.exitCode = 1;
}
