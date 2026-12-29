import { test } from "node:test";
import assert from "node:assert/strict";
import {
  EMPTY_USAGE_METER,
  USAGE_METER_SCHEMA,
  diffUsageMeters,
  dominantUsagePlane,
  evaluateUsageBudget,
  isValidUsageMeter,
  readUsageMeter,
  totalMeterBytes,
  type UsageMeter,
} from "../src/usage-meter.ts";

test("isValidUsageMeter, totalMeterBytes, and diffUsageMeters handle snapshots and signed deltas", () => {
  assert.ok(USAGE_METER_SCHEMA.length >= 10);
  assert.equal(Object.isFrozen(EMPTY_USAGE_METER), true);
  assert.equal(isValidUsageMeter(EMPTY_USAGE_METER), true);
  assert.equal(totalMeterBytes(EMPTY_USAGE_METER), 0);

  const negative: UsageMeter = { ...EMPTY_USAGE_METER, kvBytes: -1 };
  const fractional: UsageMeter = { ...EMPTY_USAGE_METER, blobCount: 1.5 };
  assert.equal(isValidUsageMeter(negative), false);
  assert.equal(isValidUsageMeter(fractional), false);

  const before: UsageMeter = { kvCount: 4, kvBytes: 400, blobCount: 2, blobBytes: 1_000, bridgeBytes: 250 };
  const after: UsageMeter = { kvCount: 3, kvBytes: 300, blobCount: 5, blobBytes: 2_500, bridgeBytes: 100 };
  assert.equal(totalMeterBytes(before), 1_650);
  assert.deepEqual(diffUsageMeters(before, after), {
    kvCountDelta: -1,
    kvBytesDelta: -100,
    blobCountDelta: 3,
    blobBytesDelta: 1_500,
    bridgeBytesDelta: -150,
    totalBytesDelta: 1_250,
  });
});

test("evaluateUsageBudget and dominantUsagePlane cover zero limits, overages, and tie-breaking", () => {
  assert.throws(() => evaluateUsageBudget(EMPTY_USAGE_METER, -1), RangeError);
  assert.throws(() => evaluateUsageBudget(EMPTY_USAGE_METER, Number.NaN), RangeError);

  assert.deepEqual(evaluateUsageBudget(EMPTY_USAGE_METER, 0), {
    totalBytes: 0,
    limitBytes: 0,
    remainingBytes: 0,
    overBudgetBytes: 0,
    utilizationRatio: 0,
    withinBudget: true,
  });

  const nonEmpty: UsageMeter = { kvCount: 1, kvBytes: 500, blobCount: 0, blobBytes: 0, bridgeBytes: 0 };
  const zeroLimitOver = evaluateUsageBudget(nonEmpty, 0);
  assert.equal(zeroLimitOver.withinBudget, false);
  assert.equal(zeroLimitOver.overBudgetBytes, 500);
  assert.equal(zeroLimitOver.utilizationRatio, Number.POSITIVE_INFINITY);

  const over = evaluateUsageBudget({ kvCount: 1, kvBytes: 600, blobCount: 1, blobBytes: 600, bridgeBytes: 300 }, 1_000);
  assert.deepEqual(over, {
    totalBytes: 1_500,
    limitBytes: 1_000,
    remainingBytes: 0,
    overBudgetBytes: 500,
    utilizationRatio: 1.5,
    withinBudget: false,
  });

  // Tie-break order: blobs > kv > bridge; zero total -> "none".
  assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 1, blobBytes: 100, bridgeBytes: 100 }),
    "blobs",
  );
  assert.equal(dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 0, blobBytes: 0, bridgeBytes: 100 }), "kv");
  assert.equal(dominantUsagePlane({ kvCount: 0, kvBytes: 0, blobCount: 0, blobBytes: 0, bridgeBytes: 50 }), "bridge");
});

test("readUsageMeter returns null on missing planes or invalid counts and parses valid rows", () => {
  const missingPlaneSql = {
    exec: () => ({
      toArray: () => [
        { plane: "kv", n: 2, bytes: 128 },
        { plane: "blobs", n: 1, bytes: 512 },
      ],
    }),
  };
  assert.equal(readUsageMeter(missingPlaneSql), null);

  const corruptSql = {
    exec: () => ({
      toArray: () => [
        { plane: "kv", n: -1, bytes: 128 },
        { plane: "blobs", n: 1, bytes: 512 },
        { plane: "bridge", n: 0, bytes: 64 },
      ],
    }),
  };
  assert.equal(readUsageMeter(corruptSql), null);

  const validSql = {
    exec: () => ({
      toArray: () => [
        { plane: "kv", n: 2, bytes: 128 },
        { plane: "blobs", n: 1, bytes: 512 },
        { plane: "bridge", n: 0, bytes: 64 },
      ],
    }),
  };
  assert.deepEqual(readUsageMeter(validSql), {
    kvCount: 2,
    kvBytes: 128,
    blobCount: 1,
    blobBytes: 512,
    bridgeBytes: 64,
  });
});
