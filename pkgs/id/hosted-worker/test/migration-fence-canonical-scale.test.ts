// Canonical serialization, epoch-floor monotonicity, and observability tests for migration-fence (#3404).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  fenceAgeMs,
  nextEpochFloor,
  planFreeze,
  planSeal,
  planUnfreeze,
  readFence,
  serializeFence,
  type SourceFence,
} from "../src/migration-fence.ts";
import { FailClosed } from "../src/routing.ts";

test("serializeFence round-trips valid fences and fails closed on corrupt fields", () => {
  const { fence } = planFreeze(null, 0, { migrationId: "mig-1", routingEpoch: 1 }, 42, 10_000);
  const raw = serializeFence(fence);
  assert.deepEqual(readFence(raw), fence);

  const bad: SourceFence = { ...fence, watermark: -1 };
  assert.throws(
    () => serializeFence(bad),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
  );
});

test("nextEpochFloor is strictly monotonic and rejects invalid integers", () => {
  assert.equal(nextEpochFloor(0, 5), 5);
  assert.equal(nextEpochFloor(5, 3), 5);
  assert.equal(nextEpochFloor(5, 5), 5);

  assert.throws(
    () => nextEpochFloor(-1, 2),
    (err: unknown) => err instanceof FailClosed && err.code === "fence_corrupt",
  );
  assert.throws(
    () => nextEpochFloor(2, -1),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_routing_epoch",
  );
});

test("fenceAgeMs handles normal elapsed time, clock skew, and high-volume freeze/unfreeze/seal", () => {
  let floor = 0;
  let current: SourceFence | null = null;
  for (let i = 1; i <= 50; i++) {
    const freezeEpoch = floor + 1;
    const frozen = planFreeze(current, floor, { migrationId: `mig-${i}`, routingEpoch: freezeEpoch }, i * 10, i * 1000);
    assert.equal(frozen.changed, true);
    floor = nextEpochFloor(floor, freezeEpoch);
    assert.equal(fenceAgeMs(frozen.fence, i * 1000 + 250), 250);
    assert.equal(fenceAgeMs(frozen.fence, i * 1000 - 500), 0);
    assert.equal(fenceAgeMs(frozen.fence, Number.NaN), 0);

    const unfreezeEpoch = floor + 1;
    floor = nextEpochFloor(floor, planUnfreeze(frozen.fence, { migrationId: `mig-${i}`, routingEpoch: unfreezeEpoch }));
    current = null;
  }

  const finalFreeze = planFreeze(null, floor, { migrationId: "mig-final", routingEpoch: floor + 1 }, 999, 90_000);
  const sealed = planSeal(finalFreeze.fence, { migrationId: "mig-final", routingEpoch: floor + 2 });
  assert.equal(sealed.changed, true);
  assert.equal(sealed.fence.state, "sealed");
});
