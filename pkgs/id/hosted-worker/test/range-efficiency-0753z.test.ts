import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_RANGE_PARAMS,
  ENTRY_CHARGE,
  RangeParty,
  estimateEntryBudgetCharge,
  isFlightConverged,
  simulateExchange,
  summarizeSimResult,
  type SyncKey,
} from "../src/range.ts";

function makeKey(seq: number, tag: string): SyncKey {
  const hex = (n: number) => n.toString(16).padStart(64, "0");
  return {
    author: hex(1),
    seq,
    id: `${tag.padStart(8, "0")}${seq.toString(16).padStart(56, "0")}`,
  };
}

test("isFlightConverged rejects empty flights and accepts non-empty skip-only flights", () => {
  assert.equal(isFlightConverged([]), false);
  assert.equal(isFlightConverged([{ upper: null, mode: { t: "skip" } }]), true);
  assert.equal(
    isFlightConverged([
      { upper: new Uint8Array([1]), mode: { t: "skip" } },
      { upper: null, mode: { t: "ids", ids: [], reply: false } },
    ]),
    false,
  );
});

test("estimateEntryBudgetCharge scales monotonically with bound and mode payload", () => {
  const skipCharge = estimateEntryBudgetCharge({ upper: null, mode: { t: "skip" } });
  const fpCharge = estimateEntryBudgetCharge({
    upper: new Uint8Array(8),
    mode: { t: "fp", fp: new Uint8Array(16), count: 4 },
  });
  const idsCharge = estimateEntryBudgetCharge({
    upper: new Uint8Array(8),
    mode: { t: "ids", ids: ["a", "b", "c"], reply: true },
  });

  assert.equal(skipCharge, ENTRY_CHARGE + 1);
  assert.equal(fpCharge, ENTRY_CHARGE + 8 + 1 + 16 + 8);
  assert.equal(idsCharge, ENTRY_CHARGE + 8 + 1 + 1 + 3 * 32);
  assert.ok(idsCharge > fpCharge && fpCharge > skipCharge);
});

test("summarizeSimResult computes exact bandwidth efficiency on simulated exchange", () => {
  const shared = [makeKey(1, "aa"), makeKey(2, "aa")];
  const onlyA = [makeKey(3, "bb")];
  const onlyB = [makeKey(4, "cc"), makeKey(5, "cc")];

  const a = new RangeParty([...shared, ...onlyA]);
  const b = new RangeParty([...shared, ...onlyB]);
  const sim = simulateExchange(a, DEFAULT_RANGE_PARAMS, b, DEFAULT_RANGE_PARAMS);
  const summary = summarizeSimResult(sim);

  assert.equal(summary.learnedA, sim.learnedA.size);
  assert.equal(summary.learnedB, sim.learnedB.size);
  assert.equal(summary.totalLearned, sim.learnedA.size + sim.learnedB.size);
  assert.equal(summary.totalLearned, 6);
  assert.equal(summary.totalBytes, sim.bytesA + sim.bytesB);
  assert.equal(summary.bytesPerLearnedItem, summary.totalBytes / summary.totalLearned);
});
