import assert from "node:assert/strict";
import test from "node:test";

import { classes, generate } from "./payment-fuzz/generate.mjs";
import { budgets, distribution, readCorpus, run, saveCandidates } from "./payment-fuzz/run.mjs";
import { simulate } from "./payment-fuzz/simulate.mjs";

const selected = process.env.PAYMENT_FUZZ_BACKEND;
const backends = selected === undefined ? ["model", "ledger"] : [selected];
for (const backend of backends) {
  assert.ok(["model", "ledger"].includes(backend), "unknown payment fuzzer backend");
  test("payments oracle: saved and generated cases within budgets on " + backend, async t => {
    const execute = backend === "ledger" ? (await import("./payment-fuzz/ledger-adapter.mjs")).simulateLedger : simulate;
    const { report, example, candidates } = run({
      execute, backend,
      seed: Number(process.env.PAYMENT_FUZZ_SEED ?? 32587),
      count: Number(process.env.PAYMENT_FUZZ_COUNT ?? 4096),
    });
    t.diagnostic(JSON.stringify(report));
    if (example) t.diagnostic(JSON.stringify(example));
    const path = saveCandidates(candidates);
    if (path) t.diagnostic("New payment cases in " + path);
    assert.deepEqual({ failures: report.failures, violations: report.violations }, { failures: 0, violations: [] });
  });

  test("payments oracle: failed atomic orders roll back freezes and obligations on " + backend, async () => {
    const execute = backend === "ledger" ? (await import("./payment-fuzz/ledger-adapter.mjs")).simulateLedger : simulate;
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
  const alarms = limits => {
    let clock = 0;
    return run({ corpus: [readCorpus()[0]], count: 1, seed: 0, now: () => clock++, limits }).report.violations;
  };
  assert.deepEqual(alarms(budgets), []);
  assert.deepEqual(alarms({ ...budgets, corpusMs: 2 }), ["corpus"]);
  assert.deepEqual(alarms({ ...budgets, generatedMsPer4096: 2 }), ["generated"]);
  assert.deepEqual(alarms({ ...budgets, p99Us: { ...budgets.p99Us, "all-atomic": 999 } }), ["all-atomic"]);
  assert.throws(() => alarms({ ...budgets, p99Us: {} }), /budget/);
});

test("oracle: exact unresolved failures deduplicate, fixed cases replay, systemic floods stay red", () => {
  const execute = () => ({ unexpected: true });
  const options = { corpus: [], seed: 3, count: 1, execute };
  const { candidates } = run(options);
  assert.equal(candidates.length, 1);
  assert.equal(saveCandidates(candidates, { GITHUB_REF: "refs/heads/wip" }), undefined);
  const corpus = readCorpus(JSON.stringify(candidates[0]));
  const again = run({ ...options, corpus });
  assert.equal(again.report.failures, 2);
  assert.equal(again.candidates.length, 0);
  const distinct = run({ ...options, corpus, execute: () => ({ unexpected: false }) });
  assert.equal(distinct.candidates.length, 1);
  corpus[0].status = "fixed";
  assert.throws(() => readCorpus(JSON.stringify(corpus[0])), /invalid/);
  corpus[0].fixes = [1];
  const fixed = run({ ...options, corpus: readCorpus(JSON.stringify(corpus[0])) });
  assert.equal(fixed.report.failures, 2);
  assert.equal(fixed.candidates.length, 1);
  const broken = run({ ...options, count: 20, execute() { throw Error("injected"); } });
  assert.equal(broken.report.systemic, true);
  assert.equal(broken.report.failures, 20);
  assert.equal(broken.candidates.length, 0);
});
