import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_GRACE_MS,
  GC_SCHEMA_STATEMENTS,
  isTerminalCandidateState,
  summarizeSweepResult,
} from "../src/gc-sweep.ts";

describe("gc-sweep grace defaults, terminal states, and sweep summary metrics", () => {
  it("exposes expected policy grace defaults across sensitivity tiers", () => {
    const DAY_MS = 24 * 60 * 60 * 1000;
    assert.equal(DEFAULT_GRACE_MS.public, DAY_MS);
    assert.equal(DEFAULT_GRACE_MS["tenant-private"], 7 * DAY_MS);
    assert.equal(DEFAULT_GRACE_MS["tenant-restricted"], 7 * DAY_MS);
  });

  it("classifies terminal vs rescuable candidate states accurately", () => {
    assert.equal(isTerminalCandidateState("candidate"), false);
    assert.equal(isTerminalCandidateState("live"), false);
    assert.equal(isTerminalCandidateState("fenced"), true);
    assert.equal(isTerminalCandidateState("deleted"), true);
  });

  it("summarizes sweep totals and deletionRate across empty, waiting, rescued, and deleted batches", () => {
    assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: [], waiting: [] }), {
      total: 0,
      rescued: 0,
      deleted: 0,
      waiting: 0,
      deletionRate: 0,
    });

    assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: [], waiting: ["c1", "c2"] }), {
      total: 2,
      rescued: 0,
      deleted: 0,
      waiting: 2,
      deletionRate: 0,
    });

    assert.deepEqual(
      summarizeSweepResult({
        rescued: ["c1"],
        deleted: ["c2", "c3", "c4"],
        waiting: ["c5", "c6"],
      }),
      {
        total: 6,
        rescued: 1,
        deleted: 3,
        waiting: 2,
        deletionRate: 0.75,
      },
    );

    assert.deepEqual(summarizeSweepResult({ rescued: [], deleted: ["c1", "c2"], waiting: [] }), {
      total: 2,
      rescued: 0,
      deleted: 2,
      waiting: 0,
      deletionRate: 1,
    });
  });

  it("declares all required GC schema tables and fence uniqueness indexes", () => {
    const joined = GC_SCHEMA_STATEMENTS.join("\n");
    assert.ok(joined.includes("CREATE TABLE IF NOT EXISTS gc_epoch"));
    assert.ok(joined.includes("CREATE TABLE IF NOT EXISTS gc_candidate"));
    assert.ok(joined.includes("CREATE TABLE IF NOT EXISTS gc_sequence"));
    assert.ok(joined.includes("CREATE TABLE IF NOT EXISTS gc_audit"));
    assert.ok(joined.includes("CREATE UNIQUE INDEX IF NOT EXISTS gc_audit_fence_seq"));
    assert.ok(joined.includes("CREATE TABLE IF NOT EXISTS gc_erasure_note"));
  });
});
