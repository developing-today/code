import assert from "node:assert/strict";
import test from "node:test";
import {
  DRAIN_RETENTION_MS,
  assessDrainReadiness,
  drainDueAt,
  drainRemainingMs,
  isDrainDue,
  isEmptyDrainReport,
  summarizeDrainFleet,
  summarizeDrainReadiness,
  summarizeDrainReport,
  totalDrainedRecords,
  verifyDrainTargetCoverage,
} from "../src/d1-drain.ts";
import type { EventLogResidencyRecord } from "../src/tenancy-registry.ts";

test("drainDueAt and drainRemainingMs handle invalid timestamps, negative retentions, and exact boundaries", () => {
  assert.equal(drainDueAt(null), null);
  assert.equal(drainDueAt("not-a-date"), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00Z", -1), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00Z", Number.NaN), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00Z", Number.POSITIVE_INFINITY), null);

  const flipIso = "2026-12-01T00:00:00.000Z";
  const flipMs = Date.parse(flipIso);
  const due = drainDueAt(flipIso);
  assert.equal(due, flipMs + DRAIN_RETENTION_MS);

  const d1Rec: EventLogResidencyRecord = { eventLog: "d1", rehomedAt: flipIso };
  const doRec: EventLogResidencyRecord = { eventLog: "do", rehomedAt: null };

  assert.equal(drainRemainingMs(null, flipMs), null);
  assert.equal(drainRemainingMs(doRec, flipMs), null);
  assert.equal(drainRemainingMs(d1Rec, Number.NaN), null);
  assert.equal(drainRemainingMs(d1Rec, flipMs), DRAIN_RETENTION_MS);
  assert.equal(drainRemainingMs(d1Rec, due! - 1), 1);
  assert.equal(drainRemainingMs(d1Rec, due!), 0);
  assert.equal(drainRemainingMs(d1Rec, due! + 5_000), 0);

  assert.equal(isDrainDue(d1Rec, due! - 1), false);
  assert.equal(isDrainDue(d1Rec, due!), true);
  assert.equal(isDrainDue(doRec, due! + 5_000), false);
});

test("assessDrainReadiness and report helpers classify edge cases cleanly", () => {
  const flipIso = "2026-12-10T12:00:00.000Z";
  const flipMs = Date.parse(flipIso);
  const retentionMs = 10_000;

  assert.deepEqual(assessDrainReadiness(null, flipMs, retentionMs), {
    ready: false,
    reason: "drain_not_rehomed",
    dueAt: null,
    remainingMs: null,
  });
  assert.deepEqual(assessDrainReadiness({ eventLog: "d1", rehomedAt: "bad" }, flipMs, retentionMs), {
    ready: false,
    reason: "drain_not_rehomed",
    dueAt: null,
    remainingMs: null,
  });
  assert.deepEqual(assessDrainReadiness({ eventLog: "d1", rehomedAt: flipIso }, flipMs + 2_500, retentionMs), {
    ready: false,
    reason: "drain_too_early",
    dueAt: flipMs + retentionMs,
    remainingMs: 7_500,
  });
  assert.deepEqual(assessDrainReadiness({ eventLog: "d1", rehomedAt: flipIso }, flipMs + retentionMs, retentionMs), {
    ready: true,
    reason: null,
    dueAt: flipMs + retentionMs,
    remainingMs: 0,
  });

  assert.equal(totalDrainedRecords({ events: 0, proofHeaders: 0, waiting: 0 }), 0);
  assert.equal(isEmptyDrainReport({ events: 0, proofHeaders: 0, waiting: 0 }), true);
  assert.deepEqual(summarizeDrainReport({ events: 120, proofHeaders: 4, waiting: 6 }), {
    totalDropped: 130,
    isEmpty: false,
  });
});

test("verifyDrainTargetCoverage scales across 10,000 events and caps sampleMissingIds", () => {
  const count = 10_000;
  const source: { id: string }[] = [];
  const target: { id: string }[] = [];
  for (let i = 0; i < count; i++) {
    const id = `evt-${i}`;
    source.push({ id });
    if (i < count - 25) target.push({ id });
  }

  const partial = verifyDrainTargetCoverage(source, target, 5);
  assert.equal(partial.covered, false);
  assert.equal(partial.sourceCount, count);
  assert.equal(partial.targetCount, count - 25);
  assert.equal(partial.missingCount, 25);
  assert.deepEqual(partial.sampleMissingIds, [
    "evt-9975",
    "evt-9976",
    "evt-9977",
    "evt-9978",
    "evt-9979",
  ]);

  const zeroSamples = verifyDrainTargetCoverage(source, target, 0);
  assert.equal(zeroSamples.missingCount, 25);
  assert.deepEqual(zeroSamples.sampleMissingIds, []);

  const emptySource = verifyDrainTargetCoverage([], target);
  assert.equal(emptySource.covered, true);
  assert.equal(emptySource.missingCount, 0);
});

test("summarizeDrainReadiness and summarizeDrainFleet aggregate 9,000 mixed fleet records in one pass", () => {
  const nowMs = Date.parse("2026-12-25T18:00:00.000Z");
  const retentionMs = 60_000;
  const fleet: (EventLogResidencyRecord | null)[] = [];

  for (let i = 0; i < 3_000; i++) {
    fleet.push({ eventLog: "d1", rehomedAt: new Date(nowMs - retentionMs - i).toISOString() });
  }
  for (let i = 1; i <= 3_000; i++) {
    fleet.push({ eventLog: "d1", rehomedAt: new Date(nowMs - retentionMs + i * 10).toISOString() });
  }
  for (let i = 0; i < 1_500; i++) {
    fleet.push({ eventLog: "do", rehomedAt: null });
    fleet.push(null);
  }

  const batch = summarizeDrainReadiness(fleet, nowMs, retentionMs);
  assert.equal(batch.total, 9_000);
  assert.equal(batch.ready, 3_000);
  assert.equal(batch.tooEarly, 3_000);
  assert.equal(batch.notRehomed, 3_000);
  assert.equal(batch.nextDueAt, nowMs + 10);

  const fleetSummary = summarizeDrainFleet(fleet, nowMs, retentionMs);
  assert.deepEqual(fleetSummary, {
    total: 9_000,
    ready: 3_000,
    tooEarly: 3_000,
    notRehomed: 3_000,
    nextDueAt: nowMs + 10,
    minRemainingMs: 10,
  });
});
