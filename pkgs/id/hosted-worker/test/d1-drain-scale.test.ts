import { test } from "node:test";
import assert from "node:assert/strict";
import { DrainError, assessDrainReadiness, drainRehomedEventLog } from "../src/d1-drain.ts";

test("assessDrainReadiness reports readiness and remaining window without mutating stores", () => {
  const rehomedAt = "2026-12-01T00:00:00.000Z";
  const baseMs = Date.parse(rehomedAt);
  const retentionMs = 10_000;

  assert.deepEqual(assessDrainReadiness(null, baseMs, retentionMs), {
    ready: false,
    reason: "drain_not_rehomed",
    dueAt: null,
    remainingMs: null,
  });

  const early = assessDrainReadiness({ eventLog: "d1", rehomedAt }, baseMs + 2_500, retentionMs);
  assert.equal(early.ready, false);
  assert.equal(early.reason, "drain_too_early");
  assert.equal(early.remainingMs, 7_500);

  const ready = assessDrainReadiness({ eventLog: "d1", rehomedAt }, baseMs + 10_000, retentionMs);
  assert.equal(ready.ready, true);
  assert.equal(ready.reason, null);
  assert.equal(ready.remainingMs, 0);
});

test("drainRehomedEventLog caps sampleMissingIds at 5 on large delta gaps", async () => {
  const rehomedAt = "2026-12-01T00:00:00.000Z";
  const sourceEntries = Array.from({ length: 12 }, (_, i) => ({ id: `ev-${i}` }));
  const source = {
    syncEntries: () => sourceEntries,
    drainEventLog: () => ({ events: 0, proofHeaders: 0, waiting: 0 }),
  };
  const target = {
    syncEntries: async () => [{ id: "ev-0" }, { id: "ev-1" }],
  };

  await assert.rejects(
    () =>
      drainRehomedEventLog(
        source as never,
        target as never,
        { eventLog: "d1", rehomedAt },
        Date.parse(rehomedAt) + 5_000,
        1_000,
      ),
    (err: unknown) => {
      assert.ok(err instanceof DrainError);
      assert.equal(err.code, "drain_target_missing");
      assert.deepEqual(err.sampleMissingIds, ["ev-2", "ev-3", "ev-4", "ev-5", "ev-6"]);
      return true;
    },
  );
});
