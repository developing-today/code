import assert from "node:assert/strict";
import test from "node:test";
import {
  FENCE_RETRY_AFTER_SECONDS,
  fenceRefusalHeaders,
  isFenced,
  isMigrationId,
  isMutationBlocked,
  isSealed,
  parseFenceRequest,
  planFreeze,
  planSeal,
  planUnfreeze,
  readEpochFloor,
  readFence,
} from "../src/migration-fence.ts";
import { FailClosed } from "../src/routing.ts";

test("isMigrationId, parseFenceRequest, readFence, and readEpochFloor fail closed on invalid records", () => {
  assert.equal(isMigrationId("mig-2026:01_a.b"), true);
  assert.equal(isMigrationId(""), false);
  assert.equal(isMigrationId("bad id"), false);
  assert.equal(isMigrationId("x".repeat(129)), false);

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

  assert.equal(readFence(null), null);
  assert.equal(readEpochFloor(null), 0);
  assert.equal(readEpochFloor("42"), 42);

  for (const corrupt of [
    "{not-json",
    "[]",
    JSON.stringify({ v: 2 }),
    JSON.stringify({ v: 1, migration_id: "m", routing_epoch: 0, state: "frozen", frozen_at_ms: 1, watermark: 0 }),
  ]) {
    assert.throws(
      () => readFence(corrupt),
      (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
    );
  }
  for (const badFloor of ["", "-1", "01", "1.5", "999999999999999999999"]) {
    assert.throws(
      () => readEpochFloor(badFloor),
      (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
    );
  }
});

test("planFreeze, planUnfreeze, and planSeal enforce epoch monotonicity, idempotency, and seal permanence", () => {
  const req1 = { migrationId: "mig-a", routingEpoch: 10 };
  const frozen = planFreeze(null, 0, req1, 250, 1_700_000_000_000);
  assert.equal(frozen.changed, true);
  assert.equal(frozen.fence.state, "frozen");
  assert.equal(isFenced(frozen.fence), true);
  assert.equal(isMutationBlocked(frozen.fence), true);
  assert.equal(isSealed(frozen.fence), false);
  assert.deepEqual(fenceRefusalHeaders(frozen.fence), {
    "retry-after": String(FENCE_RETRY_AFTER_SECONDS),
    "x-hosted-fence-state": "frozen",
  });

  // Idempotent retry at same migration + epoch
  const retry = planFreeze(frozen.fence, 10, req1, 999, 1_700_000_005_000);
  assert.equal(retry.changed, false);
  assert.equal(retry.fence.watermark, 250);

  // Competing migration is refused
  assert.throws(
    () => planFreeze(frozen.fence, 10, { migrationId: "mig-b", routingEpoch: 11 }, 0, 1),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_held",
  );

  // Unfreeze requires strictly newer epoch
  assert.throws(
    () => planUnfreeze(frozen.fence, { migrationId: "mig-a", routingEpoch: 10 }, 10),
    (err: unknown) => err instanceof FailClosed && err.code === "stale_epoch",
  );
  const newFloor = planUnfreeze(frozen.fence, { migrationId: "mig-a", routingEpoch: 11 }, 10);
  assert.equal(newFloor, 11);

  // Re-freezing at an epoch <= floor fails closed
  assert.throws(
    () => planFreeze(null, newFloor, { migrationId: "mig-a", routingEpoch: 11 }, 0, 1),
    (err: unknown) => err instanceof FailClosed && err.code === "stale_epoch",
  );

  // Seal transitions to permanent sealed state without retry-after header
  const sealed = planSeal(frozen.fence, { migrationId: "mig-a", routingEpoch: 12 });
  assert.equal(sealed.changed, true);
  assert.equal(isSealed(sealed.fence), true);
  assert.deepEqual(fenceRefusalHeaders(sealed.fence), { "x-hosted-fence-state": "sealed" });
  assert.equal(planSeal(sealed.fence, { migrationId: "mig-a", routingEpoch: 12 }).changed, false);

  assert.throws(
    () => planUnfreeze(sealed.fence, { migrationId: "mig-a", routingEpoch: 99 }, 12),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_sealed",
  );
});
