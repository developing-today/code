import assert from "node:assert/strict";
import test from "node:test";
import { isTerminalCandidateState, summarizeSweepResult } from "../src/gc-sweep.ts";

test("isTerminalCandidateState distinguishes terminal fenced/deleted from active states", () => {
  assert.equal(isTerminalCandidateState("candidate"), false);
  assert.equal(isTerminalCandidateState("live"), false);
  assert.equal(isTerminalCandidateState("fenced"), true);
  assert.equal(isTerminalCandidateState("deleted"), true);
});

test("summarizeSweepResult computes totals and eligible deletion rate", () => {
  assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: [], waiting: ["a", "b"] }), {
    total: 2,
    rescued: 0,
    deleted: 0,
    waiting: 2,
    deletionRate: 0,
  });

  assert.deepEqual(summarizeSweepResult({ rescued: ["r1"], deleted: ["d1", "d2", "d3"], waiting: ["w1"] }), {
    total: 5,
    rescued: 1,
    deleted: 3,
    waiting: 1,
    deletionRate: 0.75,
  });
});
