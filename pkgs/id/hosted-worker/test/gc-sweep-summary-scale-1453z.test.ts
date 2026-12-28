import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  DEFAULT_GRACE_MS,
  GC_SCHEMA_STATEMENTS,
  GcSweeper,
  isTerminalCandidateState,
  summarizeSweepResult,
} from "../src/gc-sweep.ts";
import { FailClosed } from "../src/routing.ts";
import type { Partition } from "../src/references.ts";
import type { ReferenceIndex } from "../src/reference-index.ts";
import type { ObjectPlaneAdapter } from "../src/object-plane.ts";

const US_PRIVATE: Partition = { jurisdiction: "US", tier: "tenant-private" };
const EU_PRIVATE: Partition = { jurisdiction: "EU", tier: "tenant-private" };
const US_STAGING: Partition = { jurisdiction: "US", tier: "staging" };

const NOOP_SQL = {
  exec() {
    return { toArray: () => [] };
  },
};

function stubIndex(partition: Partition): ReferenceIndex {
  return { partition } as unknown as ReferenceIndex;
}

function stubAdapter(partition: Partition): ObjectPlaneAdapter {
  return { partition } as unknown as ObjectPlaneAdapter;
}

describe("gc-sweep summary scale and partition-isolation constructor guards (1453z)", () => {
  it("exposes expected grace defaults, schema statements, and terminal candidate predicates", () => {
    const DAY = 24 * 60 * 60 * 1000;
    assert.equal(DEFAULT_GRACE_MS.public, DAY);
    assert.equal(DEFAULT_GRACE_MS["tenant-private"], 7 * DAY);
    assert.equal(DEFAULT_GRACE_MS["tenant-restricted"], 7 * DAY);
    assert.ok(GC_SCHEMA_STATEMENTS.length >= 4);

    assert.equal(isTerminalCandidateState("candidate"), false);
    assert.equal(isTerminalCandidateState("live"), false);
    assert.equal(isTerminalCandidateState("fenced"), true);
    assert.equal(isTerminalCandidateState("deleted"), true);
  });

  it("summarizes empty, waiting-only, and 10,000-candidate mixed sweep batches accurately", () => {
    assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: [], waiting: [] }), {
      total: 0,
      rescued: 0,
      deleted: 0,
      waiting: 0,
      deletionRate: 0,
    });

    assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: [], waiting: ["a", "b"] }), {
      total: 2,
      rescued: 0,
      deleted: 0,
      waiting: 2,
      deletionRate: 0,
    });

    const rescued = Array.from({ length: 2_000 }, (_, i) => `r-${i}`);
    const deleted = Array.from({ length: 6_000 }, (_, i) => `d-${i}`);
    const waiting = Array.from({ length: 2_000 }, (_, i) => `w-${i}`);
    const summary = summarizeSweepResult({ rescued, deleted, waiting });
    assert.deepEqual(summary, {
      total: 10_000,
      rescued: 2_000,
      deleted: 6_000,
      waiting: 2_000,
      deletionRate: 0.75,
    });
  });

  it("fails closed on staging partition, cross-partition index/adapter, bad grace, or blank locator", () => {
    assert.throws(
      () =>
        new GcSweeper(NOOP_SQL, {
          partition: US_STAGING,
          index: stubIndex(US_STAGING),
          adapter: stubAdapter(US_STAGING),
          locator: "gc-us-staging",
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_staging_partition",
    );

    assert.throws(
      () =>
        new GcSweeper(NOOP_SQL, {
          partition: US_PRIVATE,
          index: stubIndex(EU_PRIVATE),
          adapter: stubAdapter(US_PRIVATE),
          locator: "gc-us-private",
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_index_partition_mismatch",
    );

    assert.throws(
      () =>
        new GcSweeper(NOOP_SQL, {
          partition: US_PRIVATE,
          index: stubIndex(US_PRIVATE),
          adapter: stubAdapter(EU_PRIVATE),
          locator: "gc-us-private",
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_adapter_partition_mismatch",
    );

    assert.throws(
      () =>
        new GcSweeper(NOOP_SQL, {
          partition: US_PRIVATE,
          index: stubIndex(US_PRIVATE),
          adapter: stubAdapter(US_PRIVATE),
          locator: "gc-us-private",
          policy: { graceMs: -1, soleReferencerErasure: false },
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_invalid_grace",
    );

    assert.throws(
      () =>
        new GcSweeper(NOOP_SQL, {
          partition: US_PRIVATE,
          index: stubIndex(US_PRIVATE),
          adapter: stubAdapter(US_PRIVATE),
          locator: "   ",
        }),
      (err: unknown) => err instanceof FailClosed && err.code === "gc_invalid_locator",
    );

    const sweeper = new GcSweeper(NOOP_SQL, {
      partition: US_PRIVATE,
      index: stubIndex(US_PRIVATE),
      adapter: stubAdapter(US_PRIVATE),
      locator: "gc-us-private-1",
    });
    assert.equal(sweeper.policy.graceMs, DEFAULT_GRACE_MS["tenant-private"]);
    assert.equal(sweeper.policy.soleReferencerErasure, false);
  });
});
