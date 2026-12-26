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

function makeMockSql(
  meterRows: Record<string, unknown>[],
  actual: { kvN: number; kvBytes: number; blobN: number; blobBytes: number; bridgeBytes: number },
) {
  return {
    exec(query: string) {
      if (query.includes("FROM usage_meter")) {
        return { toArray: () => meterRows };
      }
      if (query.includes("FROM kv")) {
        return { toArray: () => [{ n: actual.kvN, bytes: actual.kvBytes }] };
      }
      if (query.includes("FROM blobs")) {
        return { toArray: () => [{ n: actual.blobN, bytes: actual.blobBytes }] };
      }
      if (query.includes("bridge_events")) {
        return { toArray: () => [{ bytes: actual.bridgeBytes }] };
      }
      throw new Error(`unexpected SQL query: ${query}`);
    },
  };
}

test("USAGE_METER_SCHEMA defines table, 13 triggers, and 3 idempotent seed statements", () => {
  assert.equal(USAGE_METER_SCHEMA.length, 17);
  assert.match(USAGE_METER_SCHEMA[0], /CREATE TABLE IF NOT EXISTS usage_meter/);
  const triggers = USAGE_METER_SCHEMA.filter((s) => s.includes("CREATE TRIGGER IF NOT EXISTS"));
  assert.equal(triggers.length, 13);
  const seeds = USAGE_METER_SCHEMA.filter((s) => s.includes("INSERT OR IGNORE INTO usage_meter"));
  assert.equal(seeds.length, 3);
  assert.equal(Object.isFrozen(EMPTY_USAGE_METER), true);
  assert.equal(totalUsageBytes(EMPTY_USAGE_METER), 0);
  assert.equal(totalMeterBytes(EMPTY_USAGE_METER), 0);
});

test("aggregateUsageMeters scales across 5,000 tenant snapshots and rejects invalid or overflowing inputs", () => {
  const count = 5_000;
  const batch: UsageMeter[] = Array.from({ length: count }, (_, i) => ({
    kvCount: (i % 7) + 1,
    kvBytes: 128 * ((i % 5) + 1),
    blobCount: i % 3,
    blobBytes: 1024 * (i % 4),
    bridgeBytes: 64 * ((i % 6) + 1),
  }));

  const aggregated = aggregateUsageMeters(batch);
  assert.equal(isValidUsageMeter(aggregated), true);

  let expectedKvCount = 0;
  let expectedKvBytes = 0;
  let expectedBlobCount = 0;
  let expectedBlobBytes = 0;
  let expectedBridgeBytes = 0;
  for (const m of batch) {
    expectedKvCount += m.kvCount;
    expectedKvBytes += m.kvBytes;
    expectedBlobCount += m.blobCount;
    expectedBlobBytes += m.blobBytes;
    expectedBridgeBytes += m.bridgeBytes;
  }

  assert.deepEqual(aggregated, {
    kvCount: expectedKvCount,
    kvBytes: expectedKvBytes,
    blobCount: expectedBlobCount,
    blobBytes: expectedBlobBytes,
    bridgeBytes: expectedBridgeBytes,
  });
  assert.equal(
    totalUsageBytes(aggregated),
    expectedKvBytes + expectedBlobBytes + expectedBridgeBytes,
  );

  assert.throws(
    () => aggregateUsageMeters([{ ...EMPTY_USAGE_METER, kvBytes: -1 }]),
    RangeError,
  );
  assert.throws(
    () => aggregateUsageMeters([{ ...EMPTY_USAGE_METER, blobCount: 1.5 }]),
    RangeError,
  );
  assert.throws(
    () =>
      aggregateUsageMeters([
        { ...EMPTY_USAGE_METER, blobBytes: Number.MAX_SAFE_INTEGER },
        { ...EMPTY_USAGE_METER, blobBytes: 1 },
      ]),
    RangeError,
  );
});

test("evaluateUsageBudget and canFitWrite enforce exact ceilings and zero-limit semantics", () => {
  const meter: UsageMeter = {
    kvCount: 12,
    kvBytes: 4_000,
    blobCount: 4,
    blobBytes: 10_000,
    bridgeBytes: 2_000,
  };
  assert.equal(totalMeterBytes(meter), 16_000);

  const exact = evaluateUsageBudget(meter, 16_000);
  assert.equal(exact.withinBudget, true);
  assert.equal(exact.remainingBytes, 0);
  assert.equal(exact.overBudgetBytes, 0);
  assert.equal(exact.utilizationRatio, 1);

  const over = evaluateUsageBudget(meter, 10_000);
  assert.equal(over.withinBudget, false);
  assert.equal(over.remainingBytes, 0);
  assert.equal(over.overBudgetBytes, 6_000);
  assert.equal(over.utilizationRatio, 1.6);

  const zeroEmpty = evaluateUsageBudget(EMPTY_USAGE_METER, 0);
  assert.equal(zeroEmpty.withinBudget, true);
  assert.equal(zeroEmpty.utilizationRatio, 0);

  const zeroNonEmpty = evaluateUsageBudget(meter, 0);
  assert.equal(zeroNonEmpty.withinBudget, false);
  assert.equal(zeroNonEmpty.utilizationRatio, Number.POSITIVE_INFINITY);

  assert.equal(canFitWrite(meter, 20_000, 4_000), true);
  assert.equal(canFitWrite(meter, 20_000, 4_001), false);
  assert.throws(() => evaluateUsageBudget(meter, -1), RangeError);
  assert.throws(() => canFitWrite(meter, 20_000, -1), RangeError);
  assert.throws(() => canFitWrite(meter, Number.NaN, 10), RangeError);
});

test("diffUsageMeters, addUsageMeters, dominantUsagePlane, and share helpers stay consistent", () => {
  const before: UsageMeter = { kvCount: 2, kvBytes: 500, blobCount: 1, blobBytes: 500, bridgeBytes: 500 };
  const after: UsageMeter = { kvCount: 5, kvBytes: 1_500, blobCount: 1, blobBytes: 1_000, bridgeBytes: 1_500 };

  assert.equal(dominantUsagePlane(EMPTY_USAGE_METER), "none");
  // Tie-break order: blobs > kv > bridge
  assert.equal(dominantUsagePlane(before), "blobs");
  assert.equal(dominantUsagePlane(after), "kv");
  assert.equal(dominantUsagePlane({ ...EMPTY_USAGE_METER, bridgeBytes: 10 }), "bridge");

  const delta = diffUsageMeters(before, after);
  assert.deepEqual(delta, {
    kvCountDelta: 3,
    kvBytesDelta: 1_000,
    blobCountDelta: 0,
    blobBytesDelta: 500,
    bridgeBytesDelta: 1_000,
    totalBytesDelta: 2_500,
  });

  const combined = addUsageMeters(before, after);
  assert.equal(totalMeterBytes(combined), totalMeterBytes(before) + totalMeterBytes(after));

  const sharesA = usagePlaneShares(after);
  const sharesB = planeByteShares(after);
  assert.deepEqual(sharesA, sharesB);
  assert.ok(Math.abs(sharesA.kv + sharesA.blobs + sharesA.bridge - 1) < 1e-12);
  assert.deepEqual(usagePlaneShares(EMPTY_USAGE_METER), { kv: 0, blobs: 0, bridge: 0 });
});

test("readUsageMeter and reconcileUsageMeter report clean match, drift, and corrupt/missing planes", () => {
  const cleanSql = makeMockSql(
    [
      { plane: "kv", n: 10, bytes: 2_048 },
      { plane: "blobs", n: 3, bytes: 8_192 },
      { plane: "bridge", n: 0, bytes: 1_024 },
    ],
    { kvN: 10, kvBytes: 2_048, blobN: 3, blobBytes: 8_192, bridgeBytes: 1_024 },
  );
  const clean = reconcileUsageMeter(cleanSql);
  assert.equal(clean.ok, true);
  assert.equal(clean.driftBytes, 0);
  assert.deepEqual(clean.metered, clean.actual);

  const driftedSql = makeMockSql(
    [
      { plane: "kv", n: 10, bytes: 2_548 },
      { plane: "blobs", n: 3, bytes: 8_192 },
      { plane: "bridge", n: 0, bytes: 1_024 },
    ],
    { kvN: 10, kvBytes: 2_048, blobN: 3, blobBytes: 8_192, bridgeBytes: 1_024 },
  );
  const drifted = reconcileUsageMeter(driftedSql);
  assert.equal(drifted.ok, false);
  assert.equal(drifted.driftBytes, 500);

  const missingPlaneSql = makeMockSql(
    [
      { plane: "kv", n: 1, bytes: 100 },
      { plane: "blobs", n: 1, bytes: 200 },
    ],
    { kvN: 1, kvBytes: 100, blobN: 1, blobBytes: 200, bridgeBytes: 50 },
  );
  assert.equal(readUsageMeter(missingPlaneSql), null);
  const missingRec = reconcileUsageMeter(missingPlaneSql);
  assert.equal(missingRec.ok, false);
  assert.equal(missingRec.metered, null);
  assert.equal(missingRec.driftBytes, -350);

  const negativeCounterSql = makeMockSql(
    [
      { plane: "kv", n: -1, bytes: 100 },
      { plane: "blobs", n: 1, bytes: 200 },
      { plane: "bridge", n: 0, bytes: 50 },
    ],
    { kvN: 1, kvBytes: 100, blobN: 1, blobBytes: 200, bridgeBytes: 50 },
  );
  assert.equal(readUsageMeter(negativeCounterSql), null);
});
