// Fail-closed validation and total helper tests for usage-meter (#29613).
import { test } from "node:test";
import assert from "node:assert/strict";
import { isValidUsageMeter, readUsageMeter, totalMeterBytes } from "../src/usage-meter.ts";

function fakeSql(rows: Record<string, unknown>[]) {
  return {
    exec() {
      return { toArray: () => rows };
    },
  };
}

test("readUsageMeter returns totals for valid rows and fails closed on negative or NaN values", () => {
  const valid = readUsageMeter(
    fakeSql([
      { plane: "kv", n: 4, bytes: 120 },
      { plane: "blobs", n: 2, bytes: 4096 },
      { plane: "bridge", n: 0, bytes: 512 },
    ]),
  );
  assert.ok(valid);
  assert.equal(isValidUsageMeter(valid), true);
  assert.equal(totalMeterBytes(valid), 4728);

  const negative = readUsageMeter(
    fakeSql([
      { plane: "kv", n: 4, bytes: -1 },
      { plane: "blobs", n: 2, bytes: 4096 },
      { plane: "bridge", n: 0, bytes: 512 },
    ]),
  );
  assert.equal(negative, null);

  const nanRow = readUsageMeter(
    fakeSql([
      { plane: "kv", n: 4, bytes: "corrupt" },
      { plane: "blobs", n: 2, bytes: 4096 },
      { plane: "bridge", n: 0, bytes: 512 },
    ]),
  );
  assert.equal(nanRow, null);

  const missingPlane = readUsageMeter(
    fakeSql([
      { plane: "kv", n: 1, bytes: 10 },
      { plane: "blobs", n: 0, bytes: 0 },
    ]),
  );
  assert.equal(missingPlane, null);
});
