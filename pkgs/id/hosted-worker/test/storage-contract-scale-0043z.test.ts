// Lane C (0043z) scale and hardening tests for src/storage-contract.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_LADDER_THRESHOLDS,
  OP_CLASSES,
  admit,
  admitTwoPlane,
  advanceManifest,
  checkPlacementGeneration,
  checkReadAtWatermark,
  createManifest,
  ladderStep,
  missingCapabilities,
  opAllowed,
  parseWatermark,
  twoPlaneStep,
  worstStep,
  type LadderStep,
  type TwoPlaneUsage,
} from "../src/storage-contract.ts";

test("ladderStep enforces 10-point hysteresis across 10,000 ramp-up and ramp-down transitions", () => {
  const ceiling = 10_000;
  let prev: LadderStep = "normal";

  // Ramp up from 0 to 10,000
  for (let used = 0; used <= ceiling; used += 1) {
    const step = ladderStep(used, ceiling, prev, DEFAULT_LADDER_THRESHOLDS);
    if (used < 5_000) assert.equal(step, "normal");
    else if (used < 7_500) assert.equal(step, "warning");
    else if (used < 9_000) assert.equal(step, "degraded");
    else assert.equal(step, "refused");
    prev = step;
  }

  // Ramp down from 10,000 to 0: hysteresis holds each step 10 percentage points lower
  for (let used = ceiling; used >= 0; used -= 1) {
    const step = ladderStep(used, ceiling, prev, DEFAULT_LADDER_THRESHOLDS);
    if (used >= 8_000) assert.equal(step, "refused");
    else if (used >= 6_500) assert.equal(step, "degraded");
    else if (used >= 4_000) assert.equal(step, "warning");
    else assert.equal(step, "normal");
    prev = step;
  }

  // Fail-closed on zero or non-finite ceilings/usage
  assert.equal(ladderStep(0, 0, "normal"), "refused");
  assert.equal(ladderStep(100, Number.NaN, "normal"), "refused");
  assert.equal(ladderStep(Number.POSITIVE_INFINITY, 1_000, "normal"), "refused");
  assert.equal(ladderStep(500, null, "refused"), "normal");
});

test("admitTwoPlane sheds non-journal work on worst plane while reserving journal_append up to hard ceiling", () => {
  const planes: TwoPlaneUsage = {
    do: { used: 200, ceiling: 1_000, previous: "normal", store: "do-tenant-1", backend: "do_sqlite" },
    d1: { used: 920, ceiling: 1_000, previous: "normal", store: "d1-tenant-1", backend: "d1" },
  };
  const stepInfo = twoPlaneStep(planes);
  assert.equal(stepInfo.step, "refused");
  assert.equal(stepInfo.planes.do, "normal");
  assert.equal(stepInfo.planes.d1, "refused");
  assert.equal(worstStep(["normal", "warning", "degraded", "normal"]), "degraded");

  // Non-journal write targeting DO is still shed because D1 is at refused step
  const shedWrite = admitTwoPlane({ op: "write", delta: 10, target: "do", planes });
  assert.equal(shedWrite.ok, false);
  if (!shedWrite.ok) {
    assert.equal(shedWrite.refusal.kind, "limit");
    if (shedWrite.refusal.kind === "limit") {
      assert.equal(shedWrite.refusal.store, "d1-tenant-1");
      assert.equal(shedWrite.refusal.step, "refused");
    }
  }

  // Signed journal_append within remaining D1 reserve (920 + 80 <= 1000) is admitted
  const journalOk = admitTwoPlane({ op: "journal_append", delta: 80, target: "d1", planes });
  assert.equal(journalOk.ok, true);

  // Exceeding hard ceiling (920 + 81 > 1000) is refused even for journal_append
  const journalHard = admitTwoPlane({ op: "journal_append", delta: 81, target: "d1", planes });
  assert.equal(journalHard.ok, false);
  if (!journalHard.ok && journalHard.refusal.kind === "limit") {
    assert.equal(journalHard.refusal.threshold, 1);
  }

  // Verify reclaim, read, export, and journal_append remain allowed across every ladder step
  for (const op of OP_CLASSES) {
    if (op === "journal_append" || op === "reclaim" || op === "read" || op === "export") {
      assert.equal(opAllowed("refused", op), true);
    }
  }
  assert.equal(
    admit({ op: "reclaim", delta: 0, used: 999, ceiling: 1_000, store: "d1-tenant-1", backend: "d1" }).ok,
    true,
  );
});

test("parseWatermark and checkReadAtWatermark reject malformed or behind-watermark reads", () => {
  assert.deepEqual(parseWatermark(null), { ok: true, value: null });
  assert.deepEqual(parseWatermark(""), { ok: true, value: null });
  assert.deepEqual(parseWatermark("0"), { ok: true, value: 0 });
  assert.deepEqual(parseWatermark("9007199254740991"), { ok: true, value: 9007199254740991 });

  for (const bad of ["-1", "1.5", "abc", "9007199254740992", " 42", "42 "]) {
    const parsed = parseWatermark(bad);
    assert.equal(parsed.ok, false);
    if (!parsed.ok) assert.equal(parsed.refusal.kind, "verification");
  }

  const head = { seq: 500, timestamp: "2026-12-25T00:00:00.000Z", watermark: 450 };
  assert.deepEqual(checkReadAtWatermark(450, head), { ok: true, value: 450 });
  assert.deepEqual(checkReadAtWatermark(100, head), { ok: true, value: 450 });

  const behind = checkReadAtWatermark(451, head);
  assert.equal(behind.ok, false);
  if (!behind.ok && behind.refusal.kind === "unavailable") {
    assert.equal(behind.refusal.reason, "behind_watermark");
    assert.equal(behind.refusal.watermark, 450);
  }
});

test("advanceManifest scales monotonically across 500 cutovers and rejects stale generations or backward cutovers", () => {
  assert.deepEqual(missingCapabilities("d1", { workers_native: true }), []);
  assert.deepEqual(missingCapabilities("d1", { embedded_replica: true }), ["embedded_replica"]);

  let manifest = createManifest({
    unit: "tenant-scale-0043z",
    backend: "do_sqlite",
    recordedAt: "2026-12-25T00:00:00.000Z",
    cutoverSeq: 0,
  });

  for (let i = 1; i <= 500; i += 1) {
    const toD1 = i % 2 === 1;
    const next = advanceManifest(manifest, {
      backend: toD1 ? "d1" : "do_sqlite",
      databaseId: toD1 ? `d1-db-${i}` : undefined,
      cutoverSeq: i * 10,
      recordedAt: "2026-12-25T00:01:00.000Z",
    });
    assert.equal(next.ok, true);
    if (!next.ok) return;
    manifest = next.value;
    assert.equal(manifest.generation, i + 1);
    assert.equal(checkPlacementGeneration(manifest, manifest.generation), null);
    assert.equal(checkPlacementGeneration(manifest, null), null);

    const stale = checkPlacementGeneration(manifest, manifest.generation - 1);
    assert.notEqual(stale, null);
    if (stale && stale.kind === "unavailable") {
      assert.equal(stale.reason, "placement_stale");
    }
  }

  // Backward cutover sequence must fail closed
  const backward = advanceManifest(manifest, {
    backend: "d1",
    databaseId: "d1-db-back",
    cutoverSeq: manifest.cutover_seq - 1,
    recordedAt: "2026-12-25T00:02:00.000Z",
  });
  assert.equal(backward.ok, false);
  if (!backward.ok) assert.equal(backward.refusal.kind, "verification");
});
