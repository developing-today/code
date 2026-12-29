// Fleet-scale readiness, coverage verification, and refusal tests for d1-drain (#15538).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  assessDrainReadiness,
  DRAIN_RETENTION_MS,
  drainDueAt,
  DrainError,
  drainRehomedEventLog,
  drainRemainingMs,
  isDrainDue,
  isEmptyDrainReport,
  summarizeDrainFleet,
  summarizeDrainReadiness,
  summarizeDrainReport,
  totalDrainedRecords,
  verifyDrainTargetCoverage,
} from "../src/d1-drain.ts";
import type { BridgeStore } from "../src/bridge-store.ts";
import type { D1BridgeStore } from "../src/d1-bridge-store.ts";
import type { EventLogResidencyRecord } from "../src/tenancy-registry.ts";

test("summarizeDrainFleet and summarizeDrainReadiness classify 5,000 mixed tenants in one pass", () => {
  const nowMs = Date.parse("2026-12-25T12:00:00.000Z");
  const retentionMs = 7 * 24 * 60 * 60 * 1000;
  const residencies: (EventLogResidencyRecord | null)[] = [];

  let expectedReady = 0;
  let expectedTooEarly = 0;
  let expectedNotRehomed = 0;
  let expectedMinDueAt: number | null = null;

  for (let i = 0; i < 5_000; i++) {
    const bucket = i % 5;
    if (bucket === 0) {
      // Ready: rehomed past retention window.
      residencies.push({ eventLog: "d1", rehomedAt: new Date(nowMs - retentionMs - i * 1_000).toISOString() });
      expectedReady++;
    } else if (bucket === 1) {
      // Too early: rehomed within retention window.
      const offsetMs = (i + 1) * 1_000;
      const rehomedMs = nowMs - retentionMs + offsetMs;
      const dueAt = rehomedMs + retentionMs;
      if (expectedMinDueAt === null || dueAt < expectedMinDueAt) expectedMinDueAt = dueAt;
      residencies.push({ eventLog: "d1", rehomedAt: new Date(rehomedMs).toISOString() });
      expectedTooEarly++;
    } else if (bucket === 2) {
      // Still DO-resident.
      residencies.push({ eventLog: "do", rehomedAt: null });
      expectedNotRehomed++;
    } else if (bucket === 3) {
      // Missing registry row.
      residencies.push(null);
      expectedNotRehomed++;
    } else {
      // D1-resident but corrupted/unparseable timestamp.
      residencies.push({ eventLog: "d1", rehomedAt: "not-a-timestamp" });
      expectedNotRehomed++;
    }
  }

  const fleet = summarizeDrainFleet(residencies, nowMs, retentionMs);
  assert.equal(fleet.total, 5_000);
  assert.equal(fleet.ready, expectedReady);
  assert.equal(fleet.tooEarly, expectedTooEarly);
  assert.equal(fleet.notRehomed, expectedNotRehomed);
  assert.equal(fleet.nextDueAt, expectedMinDueAt);
  assert.equal(fleet.minRemainingMs, expectedMinDueAt !== null ? expectedMinDueAt - nowMs : null);

  const batch = summarizeDrainReadiness(residencies, nowMs, retentionMs);
  assert.deepEqual(batch, {
    total: 5_000,
    ready: expectedReady,
    notRehomed: expectedNotRehomed,
    tooEarly: expectedTooEarly,
    nextDueAt: expectedMinDueAt,
  });
});

test("verifyDrainTargetCoverage verifies 10,000 events and caps sampleMissingIds accurately", () => {
  const sourceEntries = Array.from({ length: 10_000 }, (_, i) => ({ id: `evt-${i}` }));
  const fullTarget = [...sourceEntries, { id: "evt-extra-1" }];

  const covered = verifyDrainTargetCoverage(sourceEntries, fullTarget);
  assert.equal(covered.covered, true);
  assert.equal(covered.sourceCount, 10_000);
  assert.equal(covered.targetCount, 10_001);
  assert.equal(covered.missingCount, 0);
  assert.deepEqual(covered.sampleMissingIds, []);

  // Drop 42 events from target and verify exact missing count + bounded sample size.
  const partialTarget = sourceEntries.slice(42);
  const partialDefault = verifyDrainTargetCoverage(sourceEntries, partialTarget);
  assert.equal(partialDefault.covered, false);
  assert.equal(partialDefault.missingCount, 42);
  assert.deepEqual(partialDefault.sampleMissingIds, ["evt-0", "evt-1", "evt-2", "evt-3", "evt-4"]);

  const partialZero = verifyDrainTargetCoverage(sourceEntries, partialTarget, 0);
  assert.equal(partialZero.missingCount, 42);
  assert.deepEqual(partialZero.sampleMissingIds, []);

  const emptySource = verifyDrainTargetCoverage([], partialTarget);
  assert.equal(emptySource.covered, true);
  assert.equal(emptySource.sourceCount, 0);
});

test("drainDueAt, drainRemainingMs, isDrainDue, and assessDrainReadiness handle boundary timestamps", () => {
  const flipIso = "2026-12-01T00:00:00.000Z";
  const flipMs = Date.parse(flipIso);
  assert.equal(drainDueAt(flipIso), flipMs + DRAIN_RETENTION_MS);
  assert.equal(drainDueAt(null), null);
  assert.equal(drainDueAt(flipIso, -1), null);
  assert.equal(drainDueAt(flipIso, Number.NaN), null);
  assert.equal(drainDueAt(flipIso, 9_000_000_000_000_000), null);

  const rec: EventLogResidencyRecord = { eventLog: "d1", rehomedAt: flipIso };
  assert.equal(drainRemainingMs(rec, flipMs + DRAIN_RETENTION_MS - 1), 1);
  assert.equal(isDrainDue(rec, flipMs + DRAIN_RETENTION_MS - 1), false);
  assert.equal(drainRemainingMs(rec, flipMs + DRAIN_RETENTION_MS), 0);
  assert.equal(isDrainDue(rec, flipMs + DRAIN_RETENTION_MS), true);
  assert.equal(drainRemainingMs(rec, Number.NaN), null);

  const nonFiniteNow = assessDrainReadiness(rec, Number.POSITIVE_INFINITY);
  assert.equal(nonFiniteNow.ready, false);
  assert.equal(nonFiniteNow.reason, "drain_too_early");
  assert.equal(nonFiniteNow.remainingMs, null);
});

test("drainRehomedEventLog refuses unsafe drains without touching source and summarizes reports", async () => {
  let drainedCalls = 0;
  const fakeSource = {
    syncEntries: () => [{ id: "e-1" }, { id: "e-2" }, { id: "e-3" }],
    drainEventLog: () => {
      drainedCalls++;
      return { events: 3, proofHeaders: 1, waiting: 0 };
    },
  } as unknown as BridgeStore;

  const incompleteTarget = {
    syncEntries: async () => [{ id: "e-1" }],
  } as unknown as D1BridgeStore;

  const completeTarget = {
    syncEntries: async () => [{ id: "e-1" }, { id: "e-2" }, { id: "e-3" }],
  } as unknown as D1BridgeStore;

  const flipIso = "2026-12-01T00:00:00.000Z";
  const readyNow = Date.parse(flipIso) + DRAIN_RETENTION_MS;

  await assert.rejects(
    () => drainRehomedEventLog(fakeSource, completeTarget, { eventLog: "do", rehomedAt: null }, readyNow),
    (err: unknown) => err instanceof DrainError && err.code === "drain_not_rehomed",
  );
  await assert.rejects(
    () => drainRehomedEventLog(fakeSource, completeTarget, { eventLog: "d1", rehomedAt: flipIso }, readyNow - 1),
    (err: unknown) => err instanceof DrainError && err.code === "drain_too_early",
  );
  await assert.rejects(
    () => drainRehomedEventLog(fakeSource, incompleteTarget, { eventLog: "d1", rehomedAt: flipIso }, readyNow),
    (err: unknown) =>
      err instanceof DrainError && err.code === "drain_target_missing" && err.sampleMissingIds?.length === 2,
  );
  assert.equal(drainedCalls, 0);

  const report = await drainRehomedEventLog(
    fakeSource,
    completeTarget,
    { eventLog: "d1", rehomedAt: flipIso },
    readyNow,
  );
  assert.equal(drainedCalls, 1);
  assert.equal(totalDrainedRecords(report), 4);
  assert.equal(isEmptyDrainReport(report), false);
  assert.deepEqual(summarizeDrainReport(report), { totalDropped: 4, isEmpty: false });
  assert.deepEqual(summarizeDrainReport({ events: 0, proofHeaders: 0, waiting: 0 }), {
    totalDropped: 0,
    isEmpty: true,
  });
});
