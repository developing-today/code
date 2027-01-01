import assert from "node:assert/strict";
import { test } from "node:test";
import { outputPath, verify } from "./roc-presenter.mjs";
import { workloads } from "./roc-traces.mjs";

test("presenter requires one output path before startup (oracle: #3352)", () => {
  assert.equal(outputPath(["./report.json"]), "./report.json");
  for (const args of [[], [""], ["  "], ["--out"], ["--out=report"], ["report", "extra"]]) {
    assert.throws(() => outputPath(args), (error) => error.message.includes(JSON.stringify(args)));
  }
});

test("complete traces cover both screen games and real checklist operations", () => {
  assert.deepEqual(workloads.map((w) => w.id), ["checklist", "tic-tac-toe", "space-invaders", "checkers", "chess"]);
  assert.equal(workloads[0].events.length, workloads[0].expected.ops);
  assert.equal(workloads[2].events.filter((e) => e.cap === "time.tick").length, workloads[2].expected.ticks);
});

test("every trace requires matching module, input and final state with complete timing samples", () => {
  const pin = { guestSha256: "a", inputsSha256: "b", stateSha256: "c", ticks: 2 };
  const sample = { updateViewMs: 1, domLayoutMs: 2, synchronousMs: 3, throughNextCallbackMs: 17 };
  const trace = { stateSha256: "c", initMs: 1, snapshotMs: 2, linearMemoryBytes: 65536,
    samples: [sample, { ...sample, domLayoutMs: 19, synchronousMs: 20, throughNextCallbackMs: 33 }] };
  const result = { guestSha256: "a", inputsSha256: "b", compileMs: 9, traces: [trace] };
  const summary = verify(pin, result, 1);
  assert.equal(summary.frames, 2);
  assert.equal(summary.over60HzBudget, 1);
  assert.equal(summary.synchronousMs.p95, 20);
  for (const key of ["guestSha256", "inputsSha256", "stateSha256"]) {
    assert.throws(() => verify({ ...pin, [key]: "changed" }, result, 1));
  }
  assert.throws(() => verify(pin, result, 2));
  for (const change of [{ samples: [] }, { linearMemoryBytes: 0 }, { snapshotMs: Infinity },
    { samples: [sample, { ...sample, updateViewMs: NaN }] }]) {
    assert.throws(() => verify(pin, { ...result, traces: [{ ...trace, ...change }] }, 1));
  }
});
