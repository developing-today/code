import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_GRACE_MS,
  GC_SCHEMA_STATEMENTS,
  isTerminalCandidateState,
  summarizeSweepResult,
  type SweepResult,
} from "../src/gc-sweep.ts";

test("DEFAULT_GRACE_MS enforces 24h public grace and 7d tenant grace defaults", () => {
  const dayMs = 24 * 60 * 60 * 1000;
  assert.equal(DEFAULT_GRACE_MS.public, dayMs);
  assert.equal(DEFAULT_GRACE_MS["tenant-private"], 7 * dayMs);
  assert.equal(DEFAULT_GRACE_MS["tenant-restricted"], 7 * dayMs);
});

test("isTerminalCandidateState classifies fenced and deleted as terminal only", () => {
  assert.equal(isTerminalCandidateState("candidate"), false);
  assert.equal(isTerminalCandidateState("live"), false);
  assert.equal(isTerminalCandidateState("fenced"), true);
  assert.equal(isTerminalCandidateState("deleted"), true);
});

test("summarizeSweepResult handles empty, waiting-only, partial, and 10k-item batches", () => {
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

  const partial = summarizeSweepResult({
    rescued: ["r1"],
    deleted: ["d1", "d2", "d3"],
    waiting: ["w1", "w2"],
  });
  assert.equal(partial.total, 6);
  assert.equal(partial.rescued, 1);
  assert.equal(partial.deleted, 3);
  assert.equal(partial.waiting, 2);
  assert.equal(partial.deletionRate, 0.75);

  const large: SweepResult = {
    rescued: Array.from({ length: 2500 }, (_, i) => `r-${i}`),
    deleted: Array.from({ length: 5000 }, (_, i) => `d-${i}`),
    waiting: Array.from({ length: 2500 }, (_, i) => `w-${i}`),
  };
  const largeSummary = summarizeSweepResult(large);
  assert.equal(largeSummary.total, 10_000);
  assert.ok(Math.abs(largeSummary.deletionRate - 2 / 3) < 1e-12);
});

test("GC_SCHEMA_STATEMENTS defines required tables and fence/grace indexes", () => {
  const joined = GC_SCHEMA_STATEMENTS.join("\n");
  assert.match(joined, /CREATE TABLE IF NOT EXISTS gc_epoch/);
  assert.match(joined, /CREATE TABLE IF NOT EXISTS gc_candidate/);
  assert.match(joined, /idx_gc_candidate_state_grace/);
  assert.match(joined, /CREATE TABLE IF NOT EXISTS gc_sequence/);
  assert.match(joined, /CREATE TABLE IF NOT EXISTS gc_audit/);
  assert.match(joined, /gc_audit_fence_seq/);
  assert.match(joined, /CREATE TABLE IF NOT EXISTS gc_erasure_note/);
});
