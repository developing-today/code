import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DRAIN_RETENTION_MS,
  DrainError,
  assessDrainReadiness,
  drainDueAt,
  drainRehomedEventLog,
} from "../src/d1-drain.ts";

test("drainDueAt rejects null, malformed dates, negative/infinite retention, and Date overflow", () => {
  assert.equal(drainDueAt(null), null);
  assert.equal(drainDueAt("not-a-timestamp"), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00.000Z", -1), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00.000Z", Number.POSITIVE_INFINITY), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00.000Z", Number.NaN), null);
  assert.equal(drainDueAt("2026-12-01T00:00:00.000Z", 8_640_000_000_000_001), null);

  const iso = "2026-12-01T00:00:00.000Z";
  assert.equal(drainDueAt(iso, 0), Date.parse(iso));
  assert.equal(drainDueAt(iso), Date.parse(iso) + DRAIN_RETENTION_MS);
});

test("assessDrainReadiness handles non-d1 residency, unreadable timestamps, and non-finite nowMs", () => {
  assert.deepEqual(
    assessDrainReadiness({ eventLog: "do" as never, rehomedAt: "2026-12-01T00:00:00.000Z" }, Date.now()),
    { ready: false, reason: "drain_not_rehomed", dueAt: null, remainingMs: null },
  );

  assert.deepEqual(assessDrainReadiness({ eventLog: "d1", rehomedAt: "bad-date" }, Date.now(), 1_000), {
    ready: false,
    reason: "drain_not_rehomed",
    dueAt: null,
    remainingMs: null,
  });

  const iso = "2026-12-01T00:00:00.000Z";
  const dueAt = Date.parse(iso) + 1_000;
  assert.deepEqual(assessDrainReadiness({ eventLog: "d1", rehomedAt: iso }, Number.NaN, 1_000), {
    ready: false,
    reason: "drain_too_early",
    dueAt,
    remainingMs: null,
  });
});

test("drainRehomedEventLog skips target scan when DO is empty and succeeds when D1 holds superset", async () => {
  const rehomedAt = "2026-12-01T00:00:00.000Z";
  const readyNow = Date.parse(rehomedAt) + 2_000;
  let targetReads = 0;

  const emptySource = {
    syncEntries: () => [],
    drainEventLog: () => ({ events: 0, proofHeaders: 1, waiting: 0 }),
  };
  const countingTarget = {
    syncEntries: async () => {
      targetReads++;
      return [];
    },
  };

  const emptyReport = await drainRehomedEventLog(
    emptySource as never,
    countingTarget as never,
    { eventLog: "d1", rehomedAt },
    readyNow,
    1_000,
  );
  assert.equal(targetReads, 0);
  assert.deepEqual(emptyReport, { events: 0, proofHeaders: 1, waiting: 0 });

  const fullSource = {
    syncEntries: () => [{ id: "e1" }, { id: "e2" }],
    drainEventLog: () => ({ events: 2, proofHeaders: 0, waiting: 1 }),
  };
  const supersetTarget = {
    syncEntries: async () => [{ id: "e1" }, { id: "e2" }, { id: "e3" }],
  };

  const fullReport = await drainRehomedEventLog(
    fullSource as never,
    supersetTarget as never,
    { eventLog: "d1", rehomedAt },
    readyNow,
    1_000,
  );
  assert.deepEqual(fullReport, { events: 2, proofHeaders: 0, waiting: 1 });

  await assert.rejects(
    () =>
      drainRehomedEventLog(
        fullSource as never,
        supersetTarget as never,
        { eventLog: "d1", rehomedAt },
        Date.parse(rehomedAt) + 500,
        1_000,
      ),
    (err: unknown) => err instanceof DrainError && err.code === "drain_too_early",
  );
});
