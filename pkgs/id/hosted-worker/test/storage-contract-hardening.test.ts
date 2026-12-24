import { test } from "node:test";
import assert from "node:assert/strict";
import {
  checkReadAtWatermark,
  checkSnapshotDelta,
  CONTRACT_VERSION,
  ladderStep,
  twoPlaneStep,
  worstStep,
} from "../src/storage-contract.ts";

test("ladderStep fails closed on NaN/Infinity telemetry or ceiling and clamps negative usage", () => {
  assert.equal(ladderStep(Number.NaN, 100), "refused");
  assert.equal(ladderStep(Number.POSITIVE_INFINITY, 100), "refused");
  assert.equal(ladderStep(Number.NEGATIVE_INFINITY, 100), "refused");
  assert.equal(ladderStep(10, Number.NaN), "refused");
  assert.equal(ladderStep(10, Number.POSITIVE_INFINITY), "refused");
  assert.equal(ladderStep(-5, 100), "normal");
  assert.equal(ladderStep(10, null), "normal");
});

test("worstStep and twoPlaneStep pick the highest severity rank without allocation drift", () => {
  assert.equal(worstStep([]), "normal");
  assert.equal(worstStep(["normal", "warning", "degraded"]), "degraded");
  assert.equal(worstStep(["refused", "warning"]), "refused");
  const res = twoPlaneStep({
    do: { used: 80, ceiling: 100, store: "u", backend: "do_sqlite" },
    d1: { used: 10, ceiling: 100, store: "u", backend: "d1" },
  });
  assert.equal(res.step, "degraded");
  assert.deepEqual(res.planes, { do: "degraded", d1: "normal" });
});

test("checkReadAtWatermark and checkSnapshotDelta reject NaN, negative, and unsafe integer sequences", () => {
  const head = { seq: 5, timestamp: null, watermark: 5 };
  assert.equal(checkReadAtWatermark(Number.NaN, head).ok, false);
  assert.equal(checkReadAtWatermark(-1, head).ok, false);
  assert.equal(checkReadAtWatermark(1, { seq: 5, timestamp: null, watermark: Number.NaN }).ok, false);

  const unsafe = Number.MAX_SAFE_INTEGER + 2;
  assert.equal(checkSnapshotDelta({ contract_version: CONTRACT_VERSION, at_seq: unsafe }, [], unsafe).ok, false);
});
