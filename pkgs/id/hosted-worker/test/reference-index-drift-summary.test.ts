import assert from "node:assert/strict";
import test from "node:test";
import { ReferenceIndex } from "../src/reference-index.ts";

function makeIndex(handler: (query: string, params: unknown[]) => Record<string, unknown>[]) {
  const sql = {
    exec(query: string, ...params: unknown[]) {
      return { toArray: () => handler(query, params) };
    },
  };
  return new ReferenceIndex(sql, { partition: { jurisdiction: "us", tier: "standard" } });
}

test("driftHistory with limit queries latest N runs in chronological order", () => {
  const seen: { query: string; params: unknown[] }[] = [];
  const idx = makeIndex((query, params) => {
    seen.push({ query, params });
    return [
      {
        run_id: 9,
        reconciled_at: "2026-12-24T05:00:00Z",
        dbs_scanned: 4,
        authoritative: 100,
        indexed: 99,
        missing: 1,
        stale: 0,
        mismatched: 0,
        drift_ratio: 0.01,
        repaired: 1,
      },
    ];
  });

  const rows = idx.driftHistory({ limit: 5 });
  assert.equal(rows.length, 1);
  assert.equal(rows[0]!.runId, 9);
  assert.equal(rows[0]!.repaired, true);
  assert.deepEqual(seen[0]!.params, [5]);
  assert.match(seen[0]!.query, /ORDER BY run_id DESC LIMIT \?/);
});

test("driftHistory and driftSummary reject non-positive limits and windows", () => {
  const idx = makeIndex(() => []);
  assert.throws(() => idx.driftHistory({ limit: 0 }), /positive safe integer/);
  assert.throws(() => idx.driftHistory({ limit: -2 }), /positive safe integer/);
  assert.throws(() => idx.driftSummary({ window: 0 }), /positive safe integer/);
});

test("latestDrift and driftSummary aggregate metrics and handle empty history", () => {
  const emptyIdx = makeIndex(() => []);
  assert.equal(emptyIdx.latestDrift(), null);
  assert.deepEqual(emptyIdx.driftSummary(), {
    runs: 0,
    maxDriftRatio: 0,
    avgDriftRatio: 0,
    totalRepairedRuns: 0,
    latestDriftRatio: null,
  });

  const populatedIdx = makeIndex((query) => {
    if (query.includes("MAX(drift_ratio)")) {
      return [{ runs: 3, max_drift: 0.15, avg_drift: 0.05, repaired_runs: 2 }];
    }
    return [
      {
        run_id: 12,
        reconciled_at: "2026-12-24T06:00:00Z",
        dbs_scanned: 5,
        authoritative: 200,
        indexed: 200,
        missing: 0,
        stale: 0,
        mismatched: 0,
        drift_ratio: 0.02,
        repaired: 0,
      },
    ];
  });

  assert.deepEqual(populatedIdx.driftSummary({ window: 10 }), {
    runs: 3,
    maxDriftRatio: 0.15,
    avgDriftRatio: 0.05,
    totalRepairedRuns: 2,
    latestDriftRatio: 0.02,
  });
});
