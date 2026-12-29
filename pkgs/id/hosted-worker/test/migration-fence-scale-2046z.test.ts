import { test } from "node:test";
import assert from "node:assert/strict";
import {
  FENCE_RETRY_AFTER_SECONDS,
  HDR_MIGRATION,
  describeFenceStatus,
  fenceAgeMs,
  fenceRefusalHeaders,
  isMigrationId,
  isMutationBlocked,
  nextEpochFloor,
  parseFenceRequest,
  planFreeze,
  planSeal,
  planUnfreeze,
  readEpochFloor,
  readFence,
  serializeFence,
} from "../src/migration-fence.ts";
import { FailClosed } from "../src/routing.ts";

test("isMigrationId, parseFenceRequest, and readEpochFloor reject malformed inputs fail-closed", () => {
  assert.equal(HDR_MIGRATION, "x-hosted-migration-principal");
  assert.equal(isMigrationId("mig:us-to-eu.2026_01"), true);
  assert.equal(isMigrationId(""), false);
  assert.equal(isMigrationId("bad space"), false);
  assert.equal(isMigrationId("m".repeat(129)), false);

  const req = parseFenceRequest({ migration_id: "mig-1", routing_epoch: 5 });
  assert.deepEqual(req, { migrationId: "mig-1", routingEpoch: 5 });

  assert.throws(
    () => parseFenceRequest({ migration_id: "mig-1", routing_epoch: 0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_routing_epoch",
  );
  assert.throws(
    () => parseFenceRequest({ migration_id: "bad/id", routing_epoch: 2 }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_migration_id",
  );

  assert.equal(readEpochFloor(null), 0);
  assert.equal(readEpochFloor("0"), 0);
  assert.equal(readEpochFloor("42"), 42);
  for (const bad of ["", "01", "-1", "1.5", "9007199254740992"]) {
    assert.throws(
      () => readEpochFloor(bad),
      (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
    );
  }
});

test("planFreeze, planUnfreeze, and planSeal enforce monotonic epochs and permanent sealing", () => {
  const req5 = { migrationId: "mig-1", routingEpoch: 5 };
  const first = planFreeze(null, 4, req5, 100, 1_000);
  assert.equal(first.changed, true);
  assert.equal(first.fence.state, "frozen");
  assert.equal(isMutationBlocked(first.fence), true);
  assert.equal(isMutationBlocked(null), false);

  // Idempotent retry at same migration and epoch.
  const retry = planFreeze(first.fence, 4, req5, 100, 2_000);
  assert.equal(retry.changed, false);
  assert.equal(retry.fence.frozen_at_ms, 1_000);

  // Different migration refused with fence_held.
  assert.throws(
    () => planFreeze(first.fence, 4, { migrationId: "mig-2", routingEpoch: 6 }, 100, 2_000),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_held",
  );

  // Unfreeze requires strictly newer epoch.
  assert.throws(
    () => planUnfreeze(first.fence, req5, 4),
    (err: unknown) => err instanceof FailClosed && err.code === "stale_epoch",
  );
  const newFloor = planUnfreeze(first.fence, { migrationId: "mig-1", routingEpoch: 6 }, 4);
  assert.equal(newFloor, 6);
  assert.equal(planUnfreeze(null, { migrationId: "mig-1", routingEpoch: 3 }, 6), 6);

  // Seal transitions frozen -> sealed and is idempotent at the same epoch.
  const sealed = planSeal(first.fence, { migrationId: "mig-1", routingEpoch: 6 });
  assert.equal(sealed.changed, true);
  assert.equal(sealed.fence.state, "sealed");
  assert.equal(planSeal(sealed.fence, { migrationId: "mig-1", routingEpoch: 6 }).changed, false);

  // Sealed fence never unfreezes or re-freezes.
  assert.throws(
    () => planUnfreeze(sealed.fence, { migrationId: "mig-1", routingEpoch: 9 }, 6),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_sealed",
  );
  assert.throws(
    () => planFreeze(sealed.fence, 6, { migrationId: "mig-1", routingEpoch: 9 }, 100, 3_000),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_sealed",
  );
});

test("serializeFence, readFence, fenceRefusalHeaders, describeFenceStatus, nextEpochFloor, and fenceAgeMs", () => {
  const { fence: frozen } = planFreeze(null, 0, { migrationId: "mig-9", routingEpoch: 3 }, 77, 5_000);
  const raw = serializeFence(frozen);
  assert.deepEqual(readFence(raw), frozen);
  assert.equal(readFence(null), null);
  assert.throws(
    () => readFence("{corrupt"),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
  );

  assert.deepEqual(fenceRefusalHeaders(frozen), {
    "retry-after": String(FENCE_RETRY_AFTER_SECONDS),
    "x-hosted-fence-state": "frozen",
  });
  const { fence: sealed } = planSeal(frozen, { migrationId: "mig-9", routingEpoch: 4 });
  assert.deepEqual(fenceRefusalHeaders(sealed), { "x-hosted-fence-state": "sealed" });

  assert.deepEqual(describeFenceStatus(null, 2, 10_000), {
    state: "open",
    epochFloor: 2,
    migrationId: null,
    routingEpoch: null,
    watermark: null,
    frozenAgeMs: null,
  });
  assert.deepEqual(describeFenceStatus(frozen, 1, 9_500), {
    state: "frozen",
    epochFloor: 3,
    migrationId: "mig-9",
    routingEpoch: 3,
    watermark: 77,
    frozenAgeMs: 4_500,
  });

  assert.equal(nextEpochFloor(5, 3), 5);
  assert.equal(nextEpochFloor(5, 8), 8);
  assert.equal(fenceAgeMs(frozen, 4_000), 0);
  assert.equal(fenceAgeMs(frozen, Number.NaN), 0);
  assert.equal(fenceAgeMs(frozen, 7_500), 2_500);
});
