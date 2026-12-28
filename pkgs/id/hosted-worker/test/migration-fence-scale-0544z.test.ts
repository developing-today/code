// Scale, state-machine transition, epoch-floor, and fleet observability tests
// for migration-fence (Refs #3404, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  FENCE_RETRY_AFTER_SECONDS,
  HDR_MIGRATION,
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

function assertFailClosed(fn: () => unknown, status: number, code: string): void {
  assert.throws(fn, (err: unknown) => {
    assert.ok(err instanceof FailClosed, `expected FailClosed for ${code}`);
    assert.equal(err.status, status);
    assert.equal(err.code, code);
    return true;
  });
}

test("migration-fence parsers, serializers, and epoch floor reject malformed inputs fail-closed", () => {
  assert.equal(HDR_MIGRATION, "x-hosted-migration-principal");
  assert.equal(FENCE_RETRY_AFTER_SECONDS, 30);

  assert.equal(isMigrationId("mig-2026.12:0544z_1"), true);
  assert.equal(isMigrationId(""), false);
  assert.equal(isMigrationId("has space"), false);
  assert.equal(isMigrationId("a".repeat(129)), false);

  assert.deepEqual(parseFenceRequest({ migration_id: "mig-1", routing_epoch: 5 }), {
    migrationId: "mig-1",
    routingEpoch: 5,
  });
  assertFailClosed(() => parseFenceRequest({ migration_id: "", routing_epoch: 5 }), 400, "invalid_migration_id");
  assertFailClosed(() => parseFenceRequest({ migration_id: "mig-1", routing_epoch: 0 }), 400, "invalid_routing_epoch");

  assert.equal(readFence(null), null);
  assertFailClosed(() => readFence("{bad"), 500, "fence_corrupt");
  assertFailClosed(() => readFence(JSON.stringify({ v: 2 })), 500, "fence_corrupt");

  assert.equal(readEpochFloor(null), 0);
  assert.equal(readEpochFloor("0"), 0);
  assert.equal(readEpochFloor("42"), 42);
  for (const badFloor of ["", "01", "-1", "1.5", "abc"]) {
    assertFailClosed(() => readEpochFloor(badFloor), 500, "fence_corrupt");
  }

  assert.equal(nextEpochFloor(5, 3), 5);
  assert.equal(nextEpochFloor(5, 9), 9);
  assertFailClosed(() => nextEpochFloor(5, -1), 400, "invalid_routing_epoch");
});

test("migration-fence lifecycle enforces freeze, idempotence, unfreeze, seal, and permanent refusal", () => {
  // Freeze at epoch 3 when floor is 2.
  const f1 = planFreeze(null, 2, { migrationId: "mig-a", routingEpoch: 3 }, 100, 10_000);
  assert.equal(f1.changed, true);
  assert.equal(f1.fence.state, "frozen");
  assert.equal(f1.fence.watermark, 100);
  assert.deepEqual(readFence(serializeFence(f1.fence)), f1.fence);

  // Retried freeze at same id & epoch is idempotent no-op.
  const fRetry = planFreeze(f1.fence, 3, { migrationId: "mig-a", routingEpoch: 3 }, 100, 11_000);
  assert.equal(fRetry.changed, false);

  // Foreign migration -> 409 fence_held; different epoch -> 409 stale_epoch.
  assertFailClosed(
    () => planFreeze(f1.fence, 3, { migrationId: "mig-b", routingEpoch: 4 }, 100, 12_000),
    409,
    "fence_held",
  );
  assertFailClosed(
    () => planFreeze(f1.fence, 3, { migrationId: "mig-a", routingEpoch: 4 }, 100, 12_000),
    409,
    "stale_epoch",
  );

  // Unfreeze requires strictly newer epoch than fence & floor.
  assertFailClosed(() => planUnfreeze(f1.fence, { migrationId: "mig-a", routingEpoch: 3 }, 3), 409, "stale_epoch");
  const newFloor = planUnfreeze(f1.fence, { migrationId: "mig-a", routingEpoch: 4 }, 3);
  assert.equal(newFloor, 4);

  // Re-freeze at stale epoch 4 fails; epoch 5 succeeds, then seal at epoch 6.
  assertFailClosed(
    () => planFreeze(null, newFloor, { migrationId: "mig-c", routingEpoch: 4 }, 105, 15_000),
    409,
    "stale_epoch",
  );
  const f2 = planFreeze(null, newFloor, { migrationId: "mig-c", routingEpoch: 5 }, 105, 15_000);
  const sealed = planSeal(f2.fence, { migrationId: "mig-c", routingEpoch: 6 });
  assert.equal(sealed.changed, true);
  assert.equal(sealed.fence.state, "sealed");
  assert.equal(sealed.fence.routing_epoch, 6);

  // Idempotent seal at epoch 6; unfreeze or re-freeze after seal refuses permanently.
  assert.equal(planSeal(sealed.fence, { migrationId: "mig-c", routingEpoch: 6 }).changed, false);
  assertFailClosed(() => planUnfreeze(sealed.fence, { migrationId: "mig-c", routingEpoch: 7 }, 6), 409, "fence_sealed");
  assertFailClosed(
    () => planFreeze(sealed.fence, 6, { migrationId: "mig-c", routingEpoch: 6 }, 105, 20_000),
    409,
    "fence_sealed",
  );
});

test("migration-fence hot-path predicates, headers, and 1500-store fleet rollup scale cleanly", () => {
  const frozen: SourceFence = {
    v: 1,
    migration_id: "mig-hot",
    routing_epoch: 10,
    state: "frozen",
    frozen_at_ms: 1_000,
    watermark: 50,
  };
  const sealed: SourceFence = { ...frozen, state: "sealed", routing_epoch: 11 };

  assertMutationAllowed(null);
  assertFailClosed(() => assertMutationAllowed(frozen), 503, "migration_fence_frozen");
  assertFailClosed(() => assertMutationAllowed(sealed), 409, "migration_fence_sealed");

  assert.equal(isFenced(null), false);
  assert.equal(isMutationBlocked(frozen), true);
  assert.equal(isSealed(frozen), false);
  assert.equal(isSealed(sealed), true);

  assert.deepEqual(fenceRefusalHeaders(frozen), { "retry-after": "30", "x-hosted-fence-state": "frozen" });
  assert.deepEqual(fenceRefusalHeaders(sealed), { "x-hosted-fence-state": "sealed" });
  assert.equal(fenceRetryAfterHeader(null), null);
  assert.equal(fenceRetryAfterHeader(frozen), "30");
  assert.equal(fenceRetryAfterHeader(sealed), null);

  assert.equal(canResumeWithEpoch(frozen, 10, 11), true);
  assert.equal(canResumeWithEpoch(frozen, 10, 10), false);
  assert.equal(canResumeWithEpoch(sealed, 11, 99), false);

  assert.equal(fenceAgeMs(frozen, 6_000), 5_000);
  assert.equal(isFenceExpired(frozen, 6_000, 5_000), true);
  assert.equal(isFenceExpired(sealed, 6_000, 5_000), false);
  assert.equal(isStaleFence(frozen, 6_000, 5_000), true);
  assert.equal(isStaleFence(null, 6_000, 5_000), false);

  const status = describeFenceStatus(frozen, 8, 6_000);
  assert.equal(status.state, "frozen");
  assert.equal(status.epochFloor, 10);
  assert.equal(status.frozenAgeMs, 5_000);

  // 1500-store fleet summary: 500 open, 300 fresh frozen, 200 stale frozen, 500 sealed.
  const entries: Array<{ fence: SourceFence | null; floor: number }> = [];
  const now = 100_000;
  for (let i = 0; i < 1500; i += 1) {
    if (i < 500) {
      entries.push({ fence: null, floor: i });
    } else if (i < 800) {
      entries.push({ fence: { ...frozen, routing_epoch: i, frozen_at_ms: now - 5_000 }, floor: i });
    } else if (i < 1000) {
      entries.push({ fence: { ...frozen, routing_epoch: i, frozen_at_ms: now - 40_000 }, floor: i });
    } else {
      entries.push({ fence: { ...sealed, routing_epoch: i }, floor: i });
    }
  }
  const summary = summarizeFenceFleet(entries, now, 30_000);
  assert.equal(summary.total, 1500);
  assert.equal(summary.open, 500);
  assert.equal(summary.frozen, 500);
  assert.equal(summary.sealed, 500);
  assert.equal(summary.staleFrozen, 200);
  assert.equal(summary.maxEpochFloor, 1499);
  assert.equal(summary.maxFrozenAgeMs, 40_000);
});
