import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  EMPTY_USAGE_METER,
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

describe("usage-meter fleet aggregation, budget ladder, and reconciliation (1453z)", () => {
  it("aggregates 5,000 tenant meters cleanly and rejects invalid or overflowing inputs", () => {
    const meters: UsageMeter[] = [];
    for (let i = 0; i < 5_000; i++) {
      meters.push({
        kvCount: 2,
        kvBytes: 100,
        blobCount: 1,
        blobBytes: 500,
        bridgeBytes: 50,
      });
    }
    const fleet = aggregateUsageMeters(meters);
    assert.equal(fleet.kvCount, 10_000);
    assert.equal(fleet.kvBytes, 500_000);
    assert.equal(fleet.blobCount, 5_000);
    assert.equal(fleet.blobBytes, 2_500_000);
    assert.equal(fleet.bridgeBytes, 250_000);
    assert.equal(totalUsageBytes(fleet), 3_250_000);
    assert.equal(totalMeterBytes(fleet), 3_250_000);

    assert.equal(isValidUsageMeter(EMPTY_USAGE_METER), true);
    assert.equal(isValidUsageMeter({ ...EMPTY_USAGE_METER, kvBytes: -1 }), false);
    assert.throws(() => aggregateUsageMeters([{ ...EMPTY_USAGE_METER, blobBytes: -5 }]), RangeError);
    assert.throws(
      () =>
        aggregateUsageMeters([
          { ...EMPTY_USAGE_METER, kvBytes: Number.MAX_SAFE_INTEGER },
          { ...EMPTY_USAGE_METER, kvBytes: 1 },
        ]),
      RangeError,
    );
  });

  it("evaluates deltas, budget headroom, pre-write fit, dominant plane, and normalized shares", () => {
    const before: UsageMeter = { kvCount: 2, kvBytes: 200, blobCount: 1, blobBytes: 500, bridgeBytes: 300 };
    const after: UsageMeter = { kvCount: 5, kvBytes: 600, blobCount: 1, blobBytes: 500, bridgeBytes: 100 };
    const delta = diffUsageMeters(before, after);
    assert.deepEqual(delta, {
      kvCountDelta: 3,
      kvBytesDelta: 400,
      blobCountDelta: 0,
      blobBytesDelta: 0,
      bridgeBytesDelta: -200,
      totalBytesDelta: 200,
    });

    const combined = addUsageMeters(before, after);
    assert.equal(totalMeterBytes(combined), 2_200);

    const okBudget = evaluateUsageBudget(before, 2_000);
    assert.equal(okBudget.withinBudget, true);
    assert.equal(okBudget.remainingBytes, 1_000);
    assert.equal(okBudget.overBudgetBytes, 0);
    assert.equal(okBudget.utilizationRatio, 0.5);

    const overBudget = evaluateUsageBudget(after, 1_000);
    assert.equal(overBudget.withinBudget, false);
    assert.equal(overBudget.remainingBytes, 0);
    assert.equal(overBudget.overBudgetBytes, 200);

    assert.equal(canFitWrite(before, 1_500, 500), true);
    assert.equal(canFitWrite(before, 1_500, 501), false);
    assert.throws(() => canFitWrite(before, -1, 10), RangeError);

    // Tie-break order: blobs > kv > bridge.
    assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
    assert.equal(
      dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 1, blobBytes: 100, bridgeBytes: 100 }),
      "blobs",
    );
    assert.equal(dominantUsagePlane({ kvCount: 1, kvBytes: 100, blobCount: 0, blobBytes: 0, bridgeBytes: 100 }), "kv");
    assert.equal(
      dominantUsagePlane({ kvCount: 0, kvBytes: 0, blobCount: 0, blobBytes: 0, bridgeBytes: 100 }),
      "bridge",
    );

    const shares = usagePlaneShares(before);
    assert.deepEqual(shares, { kv: 0.2, blobs: 0.5, bridge: 0.3 });
    assert.deepEqual(planeByteShares(EMPTY_USAGE_METER), { kv: 0, blobs: 0, bridge: 0 });
  });

  it("reads and reconciles trigger-maintained usage_meter rows against actual table sums", () => {
    function makeFakeSql(
      meterRows: Record<string, unknown>[],
      actualKv = { n: 3, bytes: 150 },
      actualBlobs = { n: 2, bytes: 800 },
      actualBridge = { bytes: 50 },
    ) {
      return {
        exec(query: string) {
          if (query.includes("FROM usage_meter")) return { toArray: () => meterRows };
          if (query.includes("FROM kv")) return { toArray: () => [actualKv] };
          if (query.includes("FROM blobs")) return { toArray: () => [actualBlobs] };
          return { toArray: () => [actualBridge] };
        },
      };
    }

    const syncedSql = makeFakeSql([
      { plane: "kv", n: 3, bytes: 150 },
      { plane: "blobs", n: 2, bytes: 800 },
      { plane: "bridge", n: 0, bytes: 50 },
    ]);
    assert.deepEqual(readUsageMeter(syncedSql), {
      kvCount: 3,
      kvBytes: 150,
      blobCount: 2,
      blobBytes: 800,
      bridgeBytes: 50,
    });
    const syncedRec = reconcileUsageMeter(syncedSql);
    assert.equal(syncedRec.ok, true);
    assert.equal(syncedRec.driftBytes, 0);

    const driftedSql = makeFakeSql([
      { plane: "kv", n: 3, bytes: 180 },
      { plane: "blobs", n: 2, bytes: 800 },
      { plane: "bridge", n: 0, bytes: 50 },
    ]);
    const driftedRec = reconcileUsageMeter(driftedSql);
    assert.equal(driftedRec.ok, false);
    assert.equal(driftedRec.driftBytes, 30);

    const missingPlaneSql = makeFakeSql([{ plane: "kv", n: 3, bytes: 150 }]);
    assert.equal(readUsageMeter(missingPlaneSql), null);
    const missingRec = reconcileUsageMeter(missingPlaneSql);
    assert.equal(missingRec.ok, false);
    assert.equal(missingRec.metered, null);
    assert.equal(missingRec.driftBytes, -1000);
  });
});
