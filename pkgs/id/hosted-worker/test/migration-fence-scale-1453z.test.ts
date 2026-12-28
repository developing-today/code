import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  FENCE_RETRY_AFTER_SECONDS,
  assertMutationAllowed,
  canResumeWithEpoch,
  describeFenceStatus,
  fenceAgeMs,
  fenceRefusalHeaders,
  fenceRetryAfterHeader,
  isFenceExpired,
  isMigrationId,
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

describe("migration-fence lifecycle, serialization, and 6000-store fleet rollup (1453z)", () => {
  it("validates migration IDs, fence requests, epoch floors, and serialization round-trips", () => {
    assert.equal(isMigrationId("mig-2026.12:tenant_01"), true);
    assert.equal(isMigrationId(""), false);
    assert.equal(isMigrationId("has space"), false);

    const req = parseFenceRequest({ migration_id: "mig-42", routing_epoch: 5 });
    assert.deepEqual(req, { migrationId: "mig-42", routingEpoch: 5 });
    assert.throws(() => parseFenceRequest({ migration_id: "mig-42", routing_epoch: 0 }), FailClosed);

    assert.equal(readEpochFloor(null), 0);
    assert.equal(readEpochFloor("42"), 42);
    assert.throws(() => readEpochFloor("042"), FailClosed);
    assert.equal(nextEpochFloor(10, 8), 10);
    assert.equal(nextEpochFloor(10, 15), 15);

    const frozen = planFreeze(null, 2, req, 128, 1_000_000);
    assert.equal(frozen.changed, true);
    assert.equal(frozen.fence.state, "frozen");
    const raw = serializeFence(frozen.fence);
    assert.deepEqual(readFence(raw), frozen.fence);
    assert.throws(() => readFence("{corrupt"), FailClosed);
  });

  it("enforces freeze/seal/unfreeze transitions, headers, and commit-point mutation guards", () => {
    const req = { migrationId: "mig-99", routingEpoch: 7 };
    const { fence: frozen } = planFreeze(null, 3, req, 50, 10_000);

    // Retry with same migration & epoch is idempotent.
    const retry = planFreeze(frozen, 7, req, 50, 10_500);
    assert.equal(retry.changed, false);

    assert.doesNotThrow(() => assertMutationAllowed(null));
    assert.throws(
      () => assertMutationAllowed(frozen),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "migration_fence_frozen",
    );
    assert.deepEqual(fenceRefusalHeaders(frozen), {
      "retry-after": String(FENCE_RETRY_AFTER_SECONDS),
      "x-hosted-fence-state": "frozen",
    });
    assert.equal(fenceRetryAfterHeader(frozen), String(FENCE_RETRY_AFTER_SECONDS));
    assert.equal(fenceRetryAfterHeader(null), null);

    assert.equal(canResumeWithEpoch(frozen, 7, 7), false);
    assert.equal(canResumeWithEpoch(frozen, 7, 8), true);
    assert.equal(planUnfreeze(null, { migrationId: "mig-99", routingEpoch: 9 }, 7), 9);

    const { fence: sealed, changed } = planSeal(frozen, req);
    assert.equal(changed, true);
    assert.equal(sealed.state, "sealed");
    assert.equal(canResumeWithEpoch(sealed, 7, 100), false);
    assert.deepEqual(fenceRefusalHeaders(sealed), { "x-hosted-fence-state": "sealed" });
    assert.equal(fenceRetryAfterHeader(sealed), null);
    assert.throws(
      () => assertMutationAllowed(sealed),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "migration_fence_sealed",
    );
  });

  it("computes single-pass fleet observability summary across 6,000 mixed stores", () => {
    const nowMs = 5_000_000;
    const staleThresholdMs = 60_000;
    const entries: { fence: SourceFence | null; floor: number }[] = [];

    for (let i = 0; i < 6_000; i++) {
      const mod = i % 4;
      if (mod === 0) {
        entries.push({ fence: null, floor: i });
      } else if (mod === 1) {
        entries.push({
          fence: {
            v: 1,
            migration_id: `mig-fresh-${i}`,
            routing_epoch: i + 1,
            state: "frozen",
            frozen_at_ms: nowMs - 10_000,
            watermark: i,
          },
          floor: i,
        });
      } else if (mod === 2) {
        entries.push({
          fence: {
            v: 1,
            migration_id: `mig-stale-${i}`,
            routing_epoch: i + 2,
            state: "frozen",
            frozen_at_ms: nowMs - (staleThresholdMs + i),
            watermark: i,
          },
          floor: i,
        });
      } else {
        entries.push({
          fence: {
            v: 1,
            migration_id: `mig-sealed-${i}`,
            routing_epoch: i + 5,
            state: "sealed",
            frozen_at_ms: nowMs - 900_000,
            watermark: i,
          },
          floor: i,
        });
      }
    }

    const summary = summarizeFenceFleet(entries, nowMs, staleThresholdMs);
    assert.equal(summary.total, 6_000);
    assert.equal(summary.open, 1_500);
    assert.equal(summary.frozen, 3_000);
    assert.equal(summary.sealed, 1_500);
    assert.equal(summary.staleFrozen, 1_500);
    assert.equal(summary.maxEpochFloor, 5999 + 5);
    assert.equal(summary.maxFrozenAgeMs, staleThresholdMs + 5998);

    const staleSample = entries[2].fence!;
    assert.equal(fenceAgeMs(staleSample, nowMs), staleThresholdMs + 2);
    assert.equal(isFenceExpired(staleSample, nowMs, staleThresholdMs), true);
    assert.equal(isStaleFence(staleSample, nowMs, staleThresholdMs), true);
    assert.equal(isFenceExpired(entries[3].fence!, nowMs, staleThresholdMs), false);
    assert.equal(describeFenceStatus(staleSample, 2, nowMs).state, "frozen");
  });
});
