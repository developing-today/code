import assert from "node:assert/strict";
import { test } from "node:test";
import { measuredCase } from "./payment-fuzz/signed-cases.mjs";
import { signedHost } from "./payment-fuzz/signed-host.mjs";
import { failureId, readCorpus } from "./payment-fuzz/promote.mjs";
import { budgets, run, runSigned } from "./payment-fuzz/run.mjs";

for (const seed of [1025, 1026, 1027, 2050, 2051, 5122]) {
  const { input, expected } = measuredCase(seed);
  test("oracle: independent balances, counts and signed " + input.signed.scenario +
    " history after restart, seed " + seed, async t => {
    const now = Date.now;
    assert.deepEqual(await signedHost(t, structuredClone(input.signed)), expected.signed);
    assert.equal(Date.now, now);
  });
}

test("oracle: each generation window adds all five signed paths without replacing the fast cases", async () => {
  const options = { backend: "integrated", corpus: [], count: 4096, seed: 0xfffff880, now: () => 1 };
  const samples = new Map();
  for (let i = 0; i < options.count; i++) {
    const row = measuredCase((options.seed + i) >>> 0);
    if (row.input.signed) samples.set(row.input.signed.scenario, row);
  }
  const observed = [];
  const { report } = await runSigned(options, async input => {
    observed.push(input.scenario);
    const row = samples.get(input.scenario);
    assert.deepEqual(input, row.input.signed);
    return structuredClone(row.expected.signed);
  });
  assert.equal(report.failures, 0);
  assert.equal(report.count, 4096);
  assert.deepEqual(observed.sort(), ["convert", "deny", "join", "resume", "return"]);
  assert.deepEqual(Object.keys(report.signedTimingsUs).sort(), observed);
  for (const stats of Object.values(report.timingsUs)) assert.equal(stats.count, 1024);
});

test("oracle: measured host work remains charged and a redacted failure replays on its original host", async () => {
  let now = 0;
  const seed = 1025, sample = measuredCase(seed);
  const options = { backend: "integrated", count: 1, seed, corpus: [], now: () => now };
  const result = await runSigned(options, async () => {
    now += budgets.generatedMsPer4096 + 1;
    throw new TypeError("private exception");
  });
  assert.deepEqual(result.report.assessment.occurrences.map(o => o.metric),
    ["generated", "integrated-resume", "correctness"]);
  assert.equal(result.report.signedTimingsUs.resume.p99, (budgets.generatedMsPer4096 + 1) * 1000);
  assert.equal(result.candidates.length, 1);
  const row = { ...result.example, commit: "3".repeat(40) };
  assert.deepEqual(row.observed.signed, { threw: "TypeError" });
  assert.equal(JSON.stringify(row).includes("private exception"), false);
  const corpus = readCorpus(JSON.stringify({ ...row, id: failureId(row) }));
  const replay = { ...options, seed: 0, corpus };
  assert.throws(() => run(replay), /signed host required/);
  const again = await runSigned(replay, async () => { throw new TypeError(); });
  assert.equal(again.report.corpusFailures, 1);
  assert.equal(again.candidates.length, 0);
  const fixed = await runSigned(replay, async input => {
    assert.deepEqual(input, sample.input.signed);
    return sample.expected.signed;
  });
  assert.equal(fixed.report.saved, 1);
  assert.equal(fixed.report.failures, 0);
});
