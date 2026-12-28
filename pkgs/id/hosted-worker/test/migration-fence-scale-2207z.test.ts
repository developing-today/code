import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  FENCE_RETRY_AFTER_SECONDS,
  assertMutationAllowed,
  canResumeWithEpoch,
  describeFenceStatus,
  fenceAgeMs,
  fenceRefusalHeaders,
  fenceRetryAfterHeader,
  isFenceExpired,
  isFenced,
  isMigrationId,
  isMutationBlocked,
  isSealed,
  isStaleFence,
  nextEpochFloor,
  parseFenceRequest,
  planFreeze,
  planSeal,
  planUnfreeze,
  readEpochFloor,
  readFence,
  serializeFence,
  summarizeFenceFleet,
  type SourceFence,
} from "../src/migration-fence.ts";
import { FailClosed } from "../src/routing.ts";

describe("migration-fence scale & hardening (2207z)", () => {
  it("validates migration IDs, fence requests, epoch floors, and fails closed on corrupt JSON", () => {
    assert.equal(isMigrationId("mig-01.a_b:c"), true);
    assert.equal(isMigrationId(""), false);
    assert.equal(isMigrationId("a".repeat(129)), false);
    assert.equal(isMigrationId("bad/slash"), false);

    const parsed = parseFenceRequest({ migration_id: "mig-1", routing_epoch: 5 });
    assert.deepEqual(parsed, { migrationId: "mig-1", routingEpoch: 5 });
    assert.throws(
      () => parseFenceRequest({ migration_id: "mig-1", routing_epoch: 0 }),
      (e: unknown) => e instanceof FailClosed && e.status === 400 && e.code === "invalid_routing_epoch",
    );

    assert.equal(readEpochFloor(null), 0);
    assert.equal(readEpochFloor("0"), 0);
    assert.equal(readEpochFloor("42"), 42);
    assert.throws(
      () => readEpochFloor("01"),
      (e: unknown) => e instanceof FailClosed && e.status === 500 && e.code === "fence_corrupt",
    );
    assert.throws(
      () => readFence("{not-json"),
      (e: unknown) => e instanceof FailClosed && e.status === 500 && e.code === "fence_corrupt",
    );
  });

  it("enforces freeze, unfreeze, seal state machine and commit-point mutation guards", () => {
    const { fence: frozen, changed } = planFreeze(null, 2, { migrationId: "mig-1", routingEpoch: 3 }, 100, 1_000);
    assert.equal(changed, true);
    assert.equal(isFenced(frozen), true);
    assert.equal(isMutationBlocked(frozen), true);
    assert.equal(isSealed(frozen), false);
    assert.equal(fenceRetryAfterHeader(frozen), String(FENCE_RETRY_AFTER_SECONDS));
    assert.deepEqual(fenceRefusalHeaders(frozen), {
      "retry-after": String(FENCE_RETRY_AFTER_SECONDS),
      "x-hosted-fence-state": "frozen",
    });

    const roundTrip = readFence(serializeFence(frozen));
    assert.deepEqual(roundTrip, frozen);

    // Idempotent retry at same migration + epoch
    const retry = planFreeze(frozen, 2, { migrationId: "mig-1", routingEpoch: 3 }, 100, 2_000);
    assert.equal(retry.changed, false);

    // Commit-point guard: open passes, frozen throws 503, sealed throws 409
    assert.doesNotThrow(() => assertMutationAllowed(null));
    assert.throws(
      () => assertMutationAllowed(frozen),
      (e: unknown) => e instanceof FailClosed && e.status === 503 && e.code === "migration_fence_frozen",
    );

    // Unfreeze requires strictly newer epoch
    assert.throws(
      () => planUnfreeze(frozen, { migrationId: "mig-1", routingEpoch: 3 }, 2),
      (e: unknown) => e instanceof FailClosed && e.code === "stale_epoch",
    );
    assert.equal(planUnfreeze(frozen, { migrationId: "mig-1", routingEpoch: 4 }, 2), 4);
    assert.equal(canResumeWithEpoch(frozen, 2, 4), true);
    assert.equal(canResumeWithEpoch(frozen, 2, 3), false);

    // Seal is permanent and omits retry-after
    const { fence: sealed, changed: sealChanged } = planSeal(frozen, { migrationId: "mig-1", routingEpoch: 4 });
    assert.equal(sealChanged, true);
    assert.equal(isSealed(sealed), true);
    assert.equal(fenceRetryAfterHeader(sealed), null);
    assert.deepEqual(fenceRefusalHeaders(sealed), { "x-hosted-fence-state": "sealed" });
    assert.equal(canResumeWithEpoch(sealed, 4, 99), false);
    assert.throws(
      () => assertMutationAllowed(sealed),
      (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "migration_fence_sealed",
    );
    assert.throws(
      () => planUnfreeze(sealed, { migrationId: "mig-1", routingEpoch: 5 }, 4),
      (e: unknown) => e instanceof FailClosed && e.code === "fence_sealed",
    );
  });

  it("computes age, expiry, status snapshots, and 5,000-store fleet rollups in one pass", () => {
    assert.equal(nextEpochFloor(5, 3), 5);
    assert.equal(nextEpochFloor(5, 9), 9);

    const entries: Array<{ fence: SourceFence | null; floor: number }> = [];
    const nowMs = 100_000;
    for (let i = 0; i < 5000; i += 1) {
      const mod = i % 4;
      if (mod === 0) {
        entries.push({ fence: null, floor: i });
      } else if (mod === 1) {
        // Fresh frozen (age 5_000ms)
        entries.push({
          fence: {
            v: 1,
            migration_id: `m-${i}`,
            routing_epoch: i + 1,
            state: "frozen",
            frozen_at_ms: 95_000,
            watermark: i,
          },
          floor: i,
        });
      } else if (mod === 2) {
        // Stale frozen (age 60_000ms)
        entries.push({
          fence: {
            v: 1,
            migration_id: `m-${i}`,
            routing_epoch: i + 1,
            state: "frozen",
            frozen_at_ms: 40_000,
            watermark: i,
          },
          floor: i,
        });
      } else {
        entries.push({
          fence: {
            v: 1,
            migration_id: `m-${i}`,
            routing_epoch: i + 2,
            state: "sealed",
            frozen_at_ms: 10_000,
            watermark: i,
          },
          floor: i,
        });
      }
    }

    const sampleStale = entries[2].fence as SourceFence;
    assert.equal(fenceAgeMs(sampleStale, nowMs), 60_000);
    assert.equal(isFenceExpired(sampleStale, nowMs, 60_000), true);
    assert.equal(isStaleFence(sampleStale, nowMs, 60_000), true);
    assert.equal(isStaleFence(entries[3].fence, nowMs, 1), false);

    const status = describeFenceStatus(sampleStale, 1, nowMs);
    assert.equal(status.state, "frozen");
    assert.equal(status.frozenAgeMs, 60_000);

    const summary = summarizeFenceFleet(entries, nowMs, 30_000);
    assert.equal(summary.total, 5000);
    assert.equal(summary.open, 1250);
    assert.equal(summary.frozen, 2500);
    assert.equal(summary.sealed, 1250);
    assert.equal(summary.staleFrozen, 1250);
    assert.equal(summary.maxFrozenAgeMs, 60_000);
    assert.equal(summary.maxEpochFloor, 5001);
  });
});
