import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  EMPTY_USAGE_METER,
  addUsageMeters,
  diffUsageMeters,
  dominantUsagePlane,
  evaluateUsageBudget,
  isValidUsageMeter,
  readUsageMeter,
  totalMeterBytes,
  totalUsageBytes,
  type UsageMeter,
} from "../src/usage-meter.ts";

describe("usage-meter validation, diffs, budgets, dominance, and SQL reads", () => {
  it("provides a frozen zero-initialized EMPTY_USAGE_METER and validates safe integer bounds", () => {
    assert.equal(Object.isFrozen(EMPTY_USAGE_METER), true);
    assert.equal(totalUsageBytes(EMPTY_USAGE_METER), 0);
    assert.equal(totalMeterBytes(EMPTY_USAGE_METER), 0);
    assert.equal(isValidUsageMeter(EMPTY_USAGE_METER), true);

    assert.equal(isValidUsageMeter({ ...EMPTY_USAGE_METER, kvBytes: -1 }), false);
    assert.equal(isValidUsageMeter({ ...EMPTY_USAGE_METER, blobCount: 1.5 }), false);
    assert.equal(isValidUsageMeter({ ...EMPTY_USAGE_METER, bridgeBytes: Number.NaN }), false);
    assert.equal(isValidUsageMeter({ ...EMPTY_USAGE_METER, kvCount: Number.POSITIVE_INFINITY }), false);
  });

  it("computes signed diffs and additive rollups accurately across planes", () => {
    const before: UsageMeter = {
      kvCount: 10,
      kvBytes: 1_000,
      blobCount: 2,
      blobBytes: 4_000,
      bridgeBytes: 500,
    };
    const after: UsageMeter = {
      kvCount: 12,
      kvBytes: 1_500,
      blobCount: 1,
      blobBytes: 2_000,
      bridgeBytes: 800,
    };

    assert.deepEqual(diffUsageMeters(before, after), {
      kvCountDelta: 2,
      kvBytesDelta: 500,
      blobCountDelta: -1,
      blobBytesDelta: -2_000,
      bridgeBytesDelta: 300,
      totalBytesDelta: -1_200,
    });

    assert.deepEqual(addUsageMeters(before, after), {
      kvCount: 22,
      kvBytes: 2_500,
      blobCount: 3,
      blobBytes: 6_000,
      bridgeBytes: 1_300,
    });
  });

  it("evaluates storage budgets at under, exact, over, zero-limit, and invalid limits", () => {
    const sample: UsageMeter = {
      kvCount: 1,
      kvBytes: 200,
      blobCount: 1,
      blobBytes: 500,
      bridgeBytes: 300,
    };

    assert.deepEqual(evaluateUsageBudget(sample, 2_000), {
      totalBytes: 1_000,
      limitBytes: 2_000,
      remainingBytes: 1_000,
      overBudgetBytes: 0,
      utilizationRatio: 0.5,
      withinBudget: true,
    });

    assert.deepEqual(evaluateUsageBudget(sample, 1_000), {
      totalBytes: 1_000,
      limitBytes: 1_000,
      remainingBytes: 0,
      overBudgetBytes: 0,
      utilizationRatio: 1,
      withinBudget: true,
    });

    assert.deepEqual(evaluateUsageBudget(sample, 400), {
      totalBytes: 1_000,
      limitBytes: 400,
      remainingBytes: 0,
      overBudgetBytes: 600,
      utilizationRatio: 2.5,
      withinBudget: false,
    });

    assert.equal(evaluateUsageBudget(EMPTY_USAGE_METER, 0).utilizationRatio, 0);
    assert.equal(evaluateUsageBudget(sample, 0).utilizationRatio, Number.POSITIVE_INFINITY);

    assert.throws(() => evaluateUsageBudget(sample, -1), RangeError);
    assert.throws(() => evaluateUsageBudget(sample, Number.NaN), RangeError);
  });

  it("identifies dominant storage planes with deterministic blobs > kv > bridge tie-breaking", () => {
    assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
    assert.equal(
      dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 1, blobBytes: 100, bridgeBytes: 100 }),
      "blobs",
    );
    assert.equal(
      dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 0, blobBytes: 0, bridgeBytes: 100 }),
      "kv",
    );
    assert.equal(
      dominantUsagePlane({ kvCount: 0, kvBytes: 0, blobCount: 0, blobBytes: 0, bridgeBytes: 250 }),
      "bridge",
    );
  });

  it("reads valid three-plane SQL meter rows and returns null on missing or negative planes", () => {
    const okSql = {
      exec: () => ({
        toArray: () => [
          { plane: "kv", n: 4, bytes: 128 },
          { plane: "blobs", n: 2, bytes: 2048 },
          { plane: "bridge", n: 0, bytes: 64 },
        ],
      }),
    };
    assert.deepEqual(readUsageMeter(okSql), {
      kvCount: 4,
      kvBytes: 128,
      blobCount: 2,
      blobBytes: 2048,
      bridgeBytes: 64,
    });

    const missingPlaneSql = {
      exec: () => ({
        toArray: () => [
          { plane: "kv", n: 1, bytes: 10 },
          { plane: "blobs", n: 1, bytes: 20 },
        ],
      }),
    };
    assert.equal(readUsageMeter(missingPlaneSql), null);

    const negativeBytesSql = {
      exec: () => ({
        toArray: () => [
          { plane: "kv", n: 1, bytes: -5 },
          { plane: "blobs", n: 0, bytes: 0 },
          { plane: "bridge", n: 0, bytes: 0 },
        ],
      }),
    };
    assert.equal(readUsageMeter(negativeBytesSql), null);
  });
});
