// Floor monotonicity, refusal header, and observability tests for migration-fence
// (Refs #3404, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import {
  FENCE_RETRY_AFTER_SECONDS,
  describeFenceStatus,
  fenceRefusalHeaders,
  isMutationBlocked,
  planFreeze,
  planSeal,
  planUnfreeze,
  type SourceFence,
} from "../src/migration-fence.ts";

test("planUnfreeze never regresses an existing epoch floor when unfenced or fenced", () => {
  // Unfenced late unfreeze with older epoch preserves the higher floor.
  assert.equal(planUnfreeze(null, { migrationId: "mig-1", routingEpoch: 3 }, 10), 10);
  assert.equal(planUnfreeze(null, { migrationId: "mig-1", routingEpoch: 12 }, 10), 12);

  // Corrupt floor fails closed.
  assert.throws(
    () => planUnfreeze(null, { migrationId: "mig-1", routingEpoch: 2 }, -1),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
  );

  // Fenced store rejects unfreeze at or below floor even if higher than fence epoch.
  const frozen: SourceFence = {
    v: 1,
    migration_id: "mig-2",
    routing_epoch: 5,
    state: "frozen",
    frozen_at_ms: 1_000,
    watermark: 42,
  };
  assert.throws(
    () => planUnfreeze(frozen, { migrationId: "mig-2", routingEpoch: 7 }, 8),
    (err: unknown) => err instanceof FailClosed && err.code === "stale_epoch",
  );
  assert.equal(planUnfreeze(frozen, { migrationId: "mig-2", routingEpoch: 9 }, 8), 9);
});

test("isMutationBlocked and fenceRefusalHeaders distinguish open, frozen, and sealed", () => {
  assert.equal(isMutationBlocked(null), false);

  const frozen: SourceFence = {
    v: 1,
    migration_id: "mig-a",
    routing_epoch: 2,
    state: "frozen",
    frozen_at_ms: 10_000,
    watermark: 7,
  };
  assert.equal(isMutationBlocked(frozen), true);
  assert.deepEqual(fenceRefusalHeaders(frozen), {
    "retry-after": String(FENCE_RETRY_AFTER_SECONDS),
    "x-hosted-fence-state": "frozen",
  });

  const sealed = planSeal(frozen, { migrationId: "mig-a", routingEpoch: 3 }).fence;
  assert.equal(isMutationBlocked(sealed), true);
  assert.deepEqual(fenceRefusalHeaders(sealed), { "x-hosted-fence-state": "sealed" });
});

test("describeFenceStatus reports open, frozen, sealed, and clamps negative clock skew", () => {
  assert.deepEqual(describeFenceStatus(null, 4, 50_000), {
    state: "open",
    epochFloor: 4,
    migrationId: null,
    routingEpoch: null,
    watermark: null,
    frozenAgeMs: null,
  });

  const frozen: SourceFence = {
    v: 1,
    migration_id: "mig-b",
    routing_epoch: 6,
    state: "frozen",
    frozen_at_ms: 50_000,
    watermark: 99,
  };
  assert.deepEqual(describeFenceStatus(frozen, 4, 52_500), {
    state: "frozen",
    epochFloor: 6,
    migrationId: "mig-b",
    routingEpoch: 6,
    watermark: 99,
    frozenAgeMs: 2_500,
  });

  // Clock skew (nowMs < frozen_at_ms) clamps frozenAgeMs to 0.
  assert.equal(describeFenceStatus(frozen, 6, 49_000).frozenAgeMs, 0);

  // Invalid nowMs fails closed.
  assert.throws(
    () => describeFenceStatus(null, 0, Number.NaN),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_timestamp",
  );
});

test("500-epoch freeze/unfreeze stress loop maintains strict floor monotonicity", () => {
  let floor = 0;
  let fence: SourceFence | null = null;
  for (let i = 1; i <= 500; i++) {
    const freezeEpoch = floor + 1;
    const migrationId = `mig-stress-${i}`;
    const res = planFreeze(fence, floor, { migrationId, routingEpoch: freezeEpoch }, i * 10, 100_000 + i);
    assert.equal(res.changed, true);
    fence = res.fence;
    floor = Math.max(floor, freezeEpoch);

    // Retry is idempotent.
    const retry = planFreeze(fence, floor, { migrationId, routingEpoch: freezeEpoch }, i * 10, 100_000 + i);
    assert.equal(retry.changed, false);

    // Unfreeze advances floor strictly.
    const nextFloor = planUnfreeze(fence, { migrationId, routingEpoch: freezeEpoch + 1 }, floor);
    assert.ok(nextFloor > floor);
    floor = nextFloor;
    fence = null;
  }
  assert.equal(floor, 1000);
});
