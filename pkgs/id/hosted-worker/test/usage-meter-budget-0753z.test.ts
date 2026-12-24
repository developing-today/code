import assert from "node:assert/strict";
import test from "node:test";
import {
  EMPTY_USAGE_METER,
  diffUsageMeters,
  dominantUsagePlane,
  evaluateUsageBudget,
  type UsageMeter,
} from "../src/usage-meter.ts";

test("diffUsageMeters computes signed per-plane and total deltas", () => {
  const before: UsageMeter = { kvCount: 2, kvBytes: 100, blobCount: 1, blobBytes: 500, bridgeBytes: 50 };
  const after: UsageMeter = { kvCount: 5, kvBytes: 250, blobCount: 0, blobBytes: 0, bridgeBytes: 90 };
  const delta = diffUsageMeters(before, after);
  assert.deepEqual(delta, {
    kvCountDelta: 3,
    kvBytesDelta: 150,
    blobCountDelta: -1,
    blobBytesDelta: -500,
    bridgeBytesDelta: 40,
    totalBytesDelta: -310,
  });
});

test("evaluateUsageBudget computes headroom, overage, and rejects invalid limits", () => {
  const meter: UsageMeter = { kvCount: 1, kvBytes: 200, blobCount: 2, blobBytes: 600, bridgeBytes: 200 };
  const under = evaluateUsageBudget(meter, 2000);
  assert.equal(under.totalBytes, 1000);
  assert.equal(under.remainingBytes, 1000);
  assert.equal(under.overBudgetBytes, 0);
  assert.equal(under.utilizationRatio, 0.5);
  assert.equal(under.withinBudget, true);

  const over = evaluateUsageBudget(meter, 750);
  assert.equal(over.remainingBytes, 0);
  assert.equal(over.overBudgetBytes, 250);
  assert.equal(over.withinBudget, false);

  const zeroEmpty = evaluateUsageBudget(EMPTY_USAGE_METER, 0);
  assert.equal(zeroEmpty.withinBudget, true);
  assert.equal(zeroEmpty.utilizationRatio, 0);

  assert.throws(() => evaluateUsageBudget(meter, -1), RangeError);
  assert.throws(() => evaluateUsageBudget(meter, Number.NaN), RangeError);
});

test("dominantUsagePlane breaks ties deterministically and handles empty meters", () => {
  assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 1, blobBytes: 100, bridgeBytes: 100 }),
    "blobs",
  );
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 200, blobCount: 1, blobBytes: 50, bridgeBytes: 200 }),
    "kv",
  );
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 10, blobCount: 1, blobBytes: 20, bridgeBytes: 300 }),
    "bridge",
  );
});
