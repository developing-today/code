import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import test from "node:test";

import { classes, generate } from "./payment-fuzz/generate.mjs";
import { generateIntegrated, integratedClasses, simulateIntegrated } from "./payment-fuzz/integrated.mjs";
import { simulateLedger } from "./payment-fuzz/ledger-adapter.mjs";
import { failureId } from "./payment-fuzz/promote.mjs";
import { signedHost } from "./payment-fuzz/signed-host.mjs";
import { backends, budgets, distribution, readCorpus, run, runSigned, saveCandidates, saveReport } from "./payment-fuzz/run.mjs";
import { simulate } from "./payment-fuzz/simulate.mjs";

const selected = process.env.PAYMENT_FUZZ_BACKEND;
for (const backend of selected === undefined ? backends : [selected]) {
  assert.ok(backends.includes(backend), "unknown payment fuzzer backend");
  test("payments oracle: saved and generated cases within budgets on " + backend, async t => {
    const options = {
      backend,
      seed: Number(process.env.PAYMENT_FUZZ_SEED ?? 32587),
      count: Number(process.env.PAYMENT_FUZZ_COUNT ?? 4096),
    };
    const { report, example, candidates } = backend === "integrated" ?
      await runSigned(options, input => signedHost(t, input)) : run(options);
    t.diagnostic(JSON.stringify(report));
    saveReport(report);
    if (example) t.diagnostic(JSON.stringify(example));
    const path = saveCandidates(candidates);
    if (path) t.diagnostic("New payment cases in " + path);
    if (backend === "integrated" && report.count >= 4096) {
      for (const path of ["resume", "join", "deny", "return", "convert"])
        assert.ok(report.signedTimingsUs[path]?.count >= Math.floor(report.count / 4096), "missing host " + path);
    }
    assert.deepEqual({ failures: report.failures, violations: report.violations }, { failures: 0, violations: [] });
  });

  if (backend === "integrated") continue;
  test("payments oracle: failed atomic orders roll back freezes and obligations on " + backend, () => {
    const execute = backend === "ledger" ? simulateLedger : simulate;
    const undo = { kind: "reversal", from: "y", to: "x", unit: "base", amount: "3", reversal_of: "sale" };
    const input = {
      balances: { "base:x": "3", "base:y": "0", "base:revoked": "0" },
      orders: {
        sale: { executors: ["x"], stages: [{ record: "sale", legs: [
          { kind: "transfer", unit: "base", from: "x", to: "y", amount: "3" },
        ] }] },
        abort: { mode: "all-atomic", executors: ["operator"], stages: [
          { record: "block", legs: [{ kind: "freeze", unit: "base", from: "y" }] },
          { legs: [undo] },
          { legs: [{ kind: "revocation", unit: "base", from: "x", to: "revoked", amount: "1" }] },
        ] },
        compensate: { executors: ["operator"], stages: [{ legs: [undo] }] },
      },
      events: ["sale", "abort", "compensate"].map((id, at) =>
        ({ id, order: id, by: at === 0 ? "x" : "operator", at, rank: 0, intent: true })),
    };
    const before = structuredClone(input);
    const outcome = execute(input);
    assert.deepEqual(input, before);
    assert.deepEqual(outcome.balances, input.balances);
    assert.deepEqual(outcome.journal, [["sale", "settled"], ["abort", "leg@2"], ["compensate", "settled"]]);
    assert.deepEqual(outcome.reversed, { "base:sale": "compensate" });
    assert.equal(outcome.frozen, undefined);
    assert.equal(outcome.obligations, undefined);
  });
}

test("oracle: seed replay is stable, counter inputs are immutable and balances conserve by currency", () => {
  function totals(balances) {
    const sums = {};
    for (const [wallet, value] of Object.entries(balances)) {
      const [unit] = wallet.split(":");
      assert.ok(BigInt(value) >= 0n);
      sums[unit] = (sums[unit] ?? 0n) + BigInt(value);
    }
    return sums;
  }
  for (let seed = 0; seed < classes.length * 32; seed++) {
    const row = generate(seed), before = structuredClone(row.input);
    const actual = simulate(row.input);
    assert.deepEqual(row.input, before);
    assert.deepEqual(row, generate(seed));
    assert.deepEqual(actual, row.expected);
    assert.deepEqual(totals(actual.balances), totals(before.balances));
  }
});

test("oracle: nearest-rank quantiles, strict ceilings and independent corpus versus class alarms", () => {
  assert.deepEqual(distribution([4, 1, 3, 2]), {
    count: 4, best: 1, q1: 1, median: 2, q3: 3, p90: 4, p95: 4, p99: 4, worst: 4,
  });
  const measured = limits => {
    let clock = 0;
    return run({ corpus: [readCorpus()[0]], count: 1, seed: 0, now: () => clock++, limits }).report;
  };
  const alarms = limits => measured(limits).violations;
  assert.deepEqual(alarms(budgets), []);
  assert.deepEqual(alarms({ ...budgets, corpusMs: 2 }), ["corpus"]);
  assert.deepEqual(alarms({ ...budgets, generatedMsPer4096: 2 }), ["generated"]);
  assert.deepEqual(alarms({ ...budgets, p99Us: { ...budgets.p99Us, "all-atomic": 999 } }), ["all-atomic"]);
  assert.throws(() => alarms({ ...budgets, p99Us: {} }), /budget/);
  const growth = measured({ ...budgets, corpusMs: 2 });
  assert.equal(growth.corpusGrowthSuspected, true);
  assert.deepEqual(growth.budgetBreaches, { corpus: true, generated: false, classes: [] });
  assert.deepEqual(growth.assessment, { status: "pending",
    occurrences: [{ metric: "corpus", actual: 3, limit: 2, unit: "ms" }] });
  const slow = measured({ ...budgets, corpusMs: 2, p99Us: { ...budgets.p99Us, "all-atomic": 999 } });
  assert.equal(slow.corpusGrowthSuspected, false);
  assert.deepEqual(slow.budgetBreaches.classes, ["all-atomic"]);
  assert.equal(slow.assessment.occurrences.length, 2);
  assert.throws(() => run({ backend: "unknown" }), /backend/);
  assert.throws(() => run({ backend: "integrated", limits: { ...budgets, p99Us: { "all-atomic": 1 } } }), /budget/);
});

function savedFailure(record) {
  const row = { ...record, commit: "a".repeat(40) };
  return { ...row, id: failureId(row) };
}

test("oracle: exact unresolved failures deduplicate, fixed cases replay, systemic floods stay red", () => {
  const execute = () => undefined;
  const options = { corpus: [], seed: 3, count: 1, execute };
  const { candidates } = run(options);
  assert.equal(candidates.length, 1);
  assert.equal(saveCandidates(candidates, { GITHUB_REF: "refs/heads/wip" }), undefined);
  const corpus = readCorpus(JSON.stringify(savedFailure(candidates[0])));
  const again = run({ ...options, corpus });
  assert.equal(again.report.failures, 2);
  assert.equal(again.candidates.length, 0);
  const distinct = run({ ...options, corpus, execute() { throw Error("injected"); } });
  assert.equal(distinct.candidates.length, 1);
  assert.deepEqual(distinct.candidates[0].observed, { threw: "Error" });
  const resolved = { ...corpus[0], status: "fixed" };
  assert.throws(() => readCorpus(JSON.stringify(resolved)));
  const fixed = run({ ...options, corpus: readCorpus(JSON.stringify({ ...resolved, fixes: [1] })) });
  assert.equal(fixed.report.failures, 2);
  assert.equal(fixed.candidates.length, 1);
  assert.deepEqual(fixed.candidates[0], candidates[0]);
  const broken = run({ ...options, count: 20, execute() { throw Error("injected"); } });
  assert.equal(broken.report.systemic, true);
  assert.equal(broken.report.failures, 20);
  assert.equal(broken.candidates.length, 0);
  assert.equal(broken.report.assessmentRequired, true);
  assert.equal(broken.report.assessment.occurrences.some(entry => entry.metric === "correctness"), true);
  const saved = Array.from({ length: 20 }, (_, seed) => ({ ...generate(seed), status: "fixture" }));
  let calls = 0;
  const flooded = run({ count: 20, corpus: saved,
    execute: input => ++calls <= saved.length ? simulate(input) : undefined });
  assert.equal(calls, 40);
  assert.equal(flooded.report.corpusFailures, 0);
  assert.equal(flooded.report.systemic, true);
  assert.equal(flooded.candidates.length, 0);
});

test("oracle: every integrated class is reproducible, including uint32 rollover and backend-specific replay", () => {
  assert.deepEqual(backends, ["model", "ledger", "integrated"]);
  assert.deepEqual(Object.keys(budgets.p99Us).sort(), [...classes, ...integratedClasses].sort());
  for (let seed = 0; seed < integratedClasses.length * 4; ++seed) {
    const row = generateIntegrated(seed), before = structuredClone(row.input);
    assert.deepEqual(simulateIntegrated(row.input), row.expected);
    assert.deepEqual(row.input, before);
    assert.deepEqual(row, generateIntegrated(seed));
  }
  const rows = backends.map(backend => {
    const row = backend === "integrated" ? generateIntegrated(0) : generate(0);
    return savedFailure({ ...row, backend, observed: { missing: true }, status: "unresolved", fixes: [] });
  });
  const corpus = readCorpus([readCorpus()[0], ...rows].map(row => JSON.stringify(row)).join("\n"));
  for (const backend of backends) {
    const { report } = run({ backend, corpus, count: 1 });
    assert.equal(report.saved, backend === "integrated" ? 1 : 2);
    assert.equal(report.failures, 0);
    assert.equal(Object.values(report.timingsUs).reduce((sum, timing) => sum + timing.count, 0), report.saved + 1);
  }
  const seen = [];
  const result = run({ backend: "integrated", corpus: [], seed: 0xffffffff, count: 2,
    execute(input) { seen.push(structuredClone(input)); return simulateIntegrated(input); } });
  assert.deepEqual(seen, [generateIntegrated(0xffffffff).input, generateIntegrated(0).input]);
  assert.equal(result.report.failures, 0);
  const sample = step => {
    let time = 0;
    return run({ backend: "integrated", seed: 0, count: 1, corpus: [], now: () => time += step }).report;
  };
  assert.deepEqual(sample(3).violations, []);
  assert.deepEqual(sample(4).violations, ["integrated-cycle"]);
});

test("oracle: persist per-occurrence measurements and gate promotion on the source ref, event and pinned commit", t => {
  const temp = mkdtempSync(join(tmpdir(), "payment-fuzz-"));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const commit = "a".repeat(40), tip = "b".repeat(40);
  const main = { RUNNER_TEMP: temp, GITHUB_REPOSITORY: "developing-today/code", GITHUB_REF: "refs/heads/main",
    GITHUB_EVENT_NAME: "push", GITHUB_SHA: tip, PAYMENT_FUZZ_COMMIT: commit,
    GITHUB_RUN_ID: "123", GITHUB_RUN_ATTEMPT: "2" };
  const wip = { ...main, GITHUB_EVENT_NAME: "workflow_dispatch", PAYMENT_FUZZ_SIGNIFICANT_WIP: commit };
  const failing = backend => run({ backend, corpus: [], count: 1, execute() { throw TypeError("private"); } });
  const { report, candidates } = failing("integrated");
  for (const env of [
    { ...main, GITHUB_EVENT_NAME: "workflow_dispatch" },
    { ...main, GITHUB_EVENT_NAME: "pull_request" }, { ...main, GITHUB_REPOSITORY: "fork/code" },
    { ...main, GITHUB_REF: "refs/heads/wip" }, { ...main, PAYMENT_FUZZ_COMMIT: "malformed" },
    { ...wip, GITHUB_REF: "refs/heads/wip" }, { ...wip, PAYMENT_FUZZ_SIGNIFICANT_WIP: "true" },
    { ...wip, PAYMENT_FUZZ_SIGNIFICANT_WIP: tip }, { ...wip, GITHUB_EVENT_NAME: "pull_request_target" },
  ]) assert.equal(saveCandidates(candidates, env), undefined);
  for (const backend of backends) {
    const manual = { ...main, GITHUB_EVENT_NAME: "workflow_dispatch", GITHUB_SHA: commit };
    const file = saveCandidates(failing(backend).candidates, backend === "ledger" ? wip :
      backend === "integrated" ? manual : main);
    assert.equal(basename(file), "payment-failures-" + process.pid + "-" + backend + ".jsonl");
    const row = JSON.parse(readFileSync(file, "utf8"));
    assert.equal(row.commit, commit);
    assert.equal(row.backend, backend);
    assert.deepEqual(row.observed, { threw: "TypeError" });
    assert.equal(JSON.stringify(row).includes("private"), false);
  }
  const path = saveReport(report, main);
  assert.equal(basename(path), "payment-report-" + process.pid + "-integrated.json");
  assert.deepEqual(JSON.parse(readFileSync(path, "utf8")), { ...report, commit, runId: "123", runAttempt: "2" });
  assert.ok(report.worker.cores > 0 && report.worker.wallMs >= 0 && report.worker.cpuUs.user >= 0);
  assert.equal(report.assessment.status, "pending");
  assert.throws(() => saveReport(report, main), { code: "EEXIST" });
  const green = run({ count: 1, corpus: [], now: () => 0 }).report;
  assert.equal(JSON.parse(readFileSync(saveReport(green, main), "utf8")).assessment.status, "clear");
});
