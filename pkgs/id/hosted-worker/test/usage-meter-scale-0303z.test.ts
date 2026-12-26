import assert from "node:assert/strict";
import test from "node:test";

import {
  EMPTY_USAGE_METER,
  USAGE_METER_SCHEMA,
  addUsageMeters,
  aggregateUsageMeters,
  canFitWrite,
  diffUsageMeters,
  dominantUsagePlane,
  evaluateUsageBudget,
  isValidUsageMeter,
  planeByteShares,
  readUsageMeter,
  reconcileUsageMeter,
  totalMeterBytes,
  totalUsageBytes,
  usagePlaneShares,
  type UsageMeter,
} from "../src/usage-meter.ts";

test("usage-meter validation, totals, deltas, and dominant plane tie-breakers", () => {
  assert.ok(USAGE_METER_SCHEMA.length >= 10);
  assert.equal(isValidUsageMeter(EMPTY_USAGE_METER), true);
  assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
  assert.deepEqual(usagePlaneShares(EMPTY_USAGE_METER), { kv: 0, blobs: 0, bridge: 0 });
  assert.deepEqual(planeByteShares(EMPTY_USAGE_METER), { kv: 0, blobs: 0, bridge: 0 });

  assert.equal(
    isValidUsageMeter({ kvCount: -1, kvBytes: 0, blobCount: 0, blobBytes: 0, bridgeBytes: 0 }),
    false,
  );
  assert.equal(
    isValidUsageMeter({ kvCount: 1, kvBytes: 1.5, blobCount: 0, blobBytes: 0, bridgeBytes: 0 }),
    false,
  );

  // Tie-break order: blobs > kv > bridge.
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 1, blobBytes: 100, bridgeBytes: 100 }),
    "blobs",
  );
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 0, blobBytes: 50, bridgeBytes: 100 }),
    "kv",
  );
  assert.equal(
    dominantUsagePlane({ kvCount: 1, kvBytes: 10, blobCount: 0, blobBytes: 20, bridgeBytes: 30 }),
    "bridge",
  );

  const before: UsageMeter = { kvCount: 2, kvBytes: 100, blobCount: 1, blobBytes: 500, bridgeBytes: 400 };
  const after: UsageMeter = { kvCount: 5, kvBytes: 350, blobCount: 1, blobBytes: 400, bridgeBytes: 450 };
  assert.equal(totalUsageBytes(before), 1_000);
  assert.equal(totalMeterBytes(before), 1_000);
  assert.deepEqual(diffUsageMeters(before, after), {
    kvCountDelta: 3,
    kvBytesDelta: 250,
    blobCountDelta: 0,
    blobBytesDelta: -100,
    bridgeBytesDelta: 50,
    totalBytesDelta: 200,
  });
  assert.deepEqual(usagePlaneShares(before), { kv: 0.1, blobs: 0.5, bridge: 0.4 });
});

test("evaluateUsageBudget and canFitWrite enforce storage-ladder limits", () => {
  const meter: UsageMeter = { kvCount: 10, kvBytes: 2_000, blobCount: 2, blobBytes: 5_000, bridgeBytes: 3_000 };

  const under = evaluateUsageBudget(meter, 12_000);
  assert.equal(under.withinBudget, true);
  assert.equal(under.remainingBytes, 2_000);
  assert.equal(under.overBudgetBytes, 0);
  assert.equal(canFitWrite(meter, 12_000, 2_000), true);
  assert.equal(canFitWrite(meter, 12_000, 2_001), false);

  const over = evaluateUsageBudget(meter, 8_000);
  assert.equal(over.withinBudget, false);
  assert.equal(over.remainingBytes, 0);
  assert.equal(over.overBudgetBytes, 2_000);
  assert.equal(over.utilizationRatio, 1.25);

  const zeroEmpty = evaluateUsageBudget(EMPTY_USAGE_METER, 0);
  assert.equal(zeroEmpty.withinBudget, true);
  assert.equal(zeroEmpty.utilizationRatio, 0);

  const zeroNonEmpty = evaluateUsageBudget(meter, 0);
  assert.equal(zeroNonEmpty.withinBudget, false);
  assert.equal(zeroNonEmpty.utilizationRatio, Number.POSITIVE_INFINITY);

  assert.throws(() => evaluateUsageBudget(meter, -1), RangeError);
  assert.throws(() => evaluateUsageBudget(meter, Number.NaN), RangeError);
  assert.throws(() => canFitWrite(meter, 12_000, -1), RangeError);
});

test("aggregateUsageMeters scales across 200 tenants and rejects overflow or invalid snapshots", () => {
  const fleet: UsageMeter[] = [];
  for (let i = 0; i < 200; i++) {
    fleet.push({ kvCount: 3, kvBytes: 1_000, blobCount: 2, blobBytes: 4_000, bridgeBytes: 500 });
  }
  const rollup = aggregateUsageMeters(fleet);
  assert.deepEqual(rollup, {
    kvCount: 600,
    kvBytes: 200_000,
    blobCount: 400,
    blobBytes: 800_000,
    bridgeBytes: 100_000,
  });
  assert.deepEqual(
    addUsageMeters(fleet[0], fleet[1]),
    { kvCount: 6, kvBytes: 2_000, blobCount: 4, blobBytes: 8_000, bridgeBytes: 1_000 },
  );

  assert.throws(
    () =>
      aggregateUsageMeters([
        { kvCount: 1, kvBytes: Number.MAX_SAFE_INTEGER, blobCount: 0, blobBytes: 0, bridgeBytes: 0 },
        { kvCount: 1, kvBytes: 1, blobCount: 0, blobBytes: 0, bridgeBytes: 0 },
      ]),
    RangeError,
  );
  assert.throws(
    () =>
      aggregateUsageMeters([
        { kvCount: 1, kvBytes: -10, blobCount: 0, blobBytes: 0, bridgeBytes: 0 },
      ]),
    RangeError,
  );
});

test("readUsageMeter and reconcileUsageMeter detect exact match, drift, and missing planes", () => {
  function mockSql(meterRows: Record<string, unknown>[], actual: UsageMeter) {
    return {
      exec(query: string) {
        if (query.includes("FROM usage_meter")) {
          return { toArray: () => meterRows };
        }
        if (query.includes("FROM kv")) {
          return { toArray: () => [{ n: actual.kvCount, bytes: actual.kvBytes }] };
        }
        if (query.includes("FROM blobs")) {
          return { toArray: () => [{ n: actual.blobCount, bytes: actual.blobBytes }] };
        }
        return { toArray: () => [{ bytes: actual.bridgeBytes }] };
      },
    };
  }

  const actual: UsageMeter = { kvCount: 4, kvBytes: 256, blobCount: 2, blobBytes: 4096, bridgeBytes: 512 };
  const exactSql = mockSql(
    [
      { plane: "kv", n: 4, bytes: 256 },
      { plane: "blobs", n: 2, bytes: 4096 },
      { plane: "bridge", n: 0, bytes: 512 },
    ],
    actual,
  );
  assert.deepEqual(readUsageMeter(exactSql), actual);
  const exactRec = reconcileUsageMeter(exactSql);
  assert.equal(exactRec.ok, true);
  assert.equal(exactRec.driftBytes, 0);

  const driftedSql = mockSql(
    [
      { plane: "kv", n: 4, bytes: 300 },
      { plane: "blobs", n: 2, bytes: 4096 },
      { plane: "bridge", n: 0, bytes: 512 },
    ],
    actual,
  );
  const driftRec = reconcileUsageMeter(driftedSql);
  assert.equal(driftRec.ok, false);
  assert.equal(driftRec.driftBytes, 44);

  const missingPlaneSql = mockSql(
    [
      { plane: "kv", n: 4, bytes: 256 },
      { plane: "blobs", n: 2, bytes: 4096 },
    ],
    actual,
  );
  assert.equal(readUsageMeter(missingPlaneSql), null);
  const missingRec = reconcileUsageMeter(missingPlaneSql);
  assert.equal(missingRec.ok, false);
  assert.equal(missingRec.metered, null);
  assert.equal(missingRec.driftBytes, -totalUsageBytes(actual));
});
