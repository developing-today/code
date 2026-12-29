import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_GRACE_MS,
  GC_SCHEMA_STATEMENTS,
  GcSweeper,
  isTerminalCandidateState,
  summarizeSweepResult,
  type GcObjectPlane,
} from "../src/gc-sweep.ts";
import { FailClosed } from "../src/routing.ts";
import type { Partition } from "../src/references.ts";
import type { ReferenceIndex } from "../src/reference-index.ts";

const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };
const EU_PRIVATE: Partition = { jurisdiction: "eu", tier: "tenant-private" };
const US_STAGING: Partition = { jurisdiction: "us", tier: "staging" };

function fakeSql() {
  return {
    exec() {
      return { toArray: () => [] };
    },
  };
}

function fakeIndex(partition: Partition): ReferenceIndex {
  return { partition } as unknown as ReferenceIndex;
}

function fakeAdapter(partition: Partition): GcObjectPlane {
  return {
    partition,
    async deleteReplica() {
      return { deleted: true };
    },
  };
}

test("DEFAULT_GRACE_MS, schema statements, and candidate state helpers match GC policy", () => {
  const DAY_MS = 24 * 60 * 60 * 1000;
  assert.equal(DEFAULT_GRACE_MS.public, DAY_MS);
  assert.equal(DEFAULT_GRACE_MS["tenant-private"], 7 * DAY_MS);
  assert.equal(DEFAULT_GRACE_MS["tenant-restricted"], 7 * DAY_MS);
  assert.ok(GC_SCHEMA_STATEMENTS.length >= 6);

  assert.equal(isTerminalCandidateState("candidate"), false);
  assert.equal(isTerminalCandidateState("live"), false);
  assert.equal(isTerminalCandidateState("fenced"), true);
  assert.equal(isTerminalCandidateState("deleted"), true);
});

test("summarizeSweepResult computes exact totals and deletionRate across edge cases", () => {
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

  assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: ["d1", "d2"], waiting: [] }), {
    total: 2,
    rescued: 0,
    deleted: 2,
    waiting: 0,
    deletionRate: 1,
  });
});

test("GcSweeper constructor fails closed on staging tier, partition mismatch, bad grace, or empty locator", () => {
  assert.throws(
    () =>
      new GcSweeper(fakeSql(), {
        partition: US_STAGING,
        index: fakeIndex(US_STAGING),
        adapter: fakeAdapter(US_STAGING),
        locator: "r2/us/staging",
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "gc_staging_partition",
  );

  assert.throws(
    () =>
      new GcSweeper(fakeSql(), {
        partition: US_PRIVATE,
        index: fakeIndex(EU_PRIVATE),
        adapter: fakeAdapter(US_PRIVATE),
        locator: "r2/us/private",
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "gc_index_partition_mismatch",
  );

  assert.throws(
    () =>
      new GcSweeper(fakeSql(), {
        partition: US_PRIVATE,
        index: fakeIndex(US_PRIVATE),
        adapter: fakeAdapter(EU_PRIVATE),
        locator: "r2/us/private",
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "gc_adapter_partition_mismatch",
  );

  assert.throws(
    () =>
      new GcSweeper(fakeSql(), {
        partition: US_PRIVATE,
        index: fakeIndex(US_PRIVATE),
        adapter: fakeAdapter(US_PRIVATE),
        locator: "r2/us/private",
        policy: { graceMs: -1 },
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "gc_invalid_grace",
  );

  assert.throws(
    () =>
      new GcSweeper(fakeSql(), {
        partition: US_PRIVATE,
        index: fakeIndex(US_PRIVATE),
        adapter: fakeAdapter(US_PRIVATE),
        locator: "   ",
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "gc_invalid_locator",
  );
});
