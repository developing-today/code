import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  CONTRACT_VERSION,
  DEFAULT_LADDER_THRESHOLDS,
  admit,
  admitTwoPlane,
  budgetHeadroom,
  checkContractVersion,
  checkReadAtWatermark,
  checkSnapshotDelta,
  ladderStep,
  missingCapabilities,
  opAllowed,
  parseWatermark,
  twoPlaneStep,
  worstStep,
} from "../src/storage-contract.ts";

describe("storage-contract: capabilities, versions, watermarks, and snapshot+delta", () => {
  it("reports missing placement capabilities and enforces contract versions", () => {
    assert.deepEqual(missingCapabilities("do_sqlite", { workers_native: true }), []);
    assert.deepEqual(missingCapabilities("do_sqlite", { embedded_replica: true }), ["embedded_replica"]);
    assert.deepEqual(missingCapabilities("turso", { workers_native: true }), ["workers_native"]);

    assert.equal(checkContractVersion(CONTRACT_VERSION), null);
    const newer = checkContractVersion(CONTRACT_VERSION + 1);
    assert.ok(newer !== null && newer.kind === "version" && newer.direction === "newer");
    const malformed = checkContractVersion(0);
    assert.ok(malformed !== null && malformed.kind === "verification" && malformed.reason === "malformed");
  });

  it("parses watermarks strictly and enforces read-at-watermark without serving stale data", () => {
    assert.deepEqual(parseWatermark(null), { ok: true, value: null });
    assert.deepEqual(parseWatermark("42"), { ok: true, value: 42 });
    const bad = parseWatermark("-1");
    assert.equal(bad.ok, false);

    const head = { seq: 10, timestamp: "2026-12-25T08:00:00Z", watermark: 10 };
    assert.deepEqual(checkReadAtWatermark(8, head), { ok: true, value: 10 });
    const behind = checkReadAtWatermark(11, head);
    assert.equal(behind.ok, false);
    if (!behind.ok) {
      assert.equal(behind.refusal.kind, "unavailable");
      if (behind.refusal.kind === "unavailable") {
        assert.equal(behind.refusal.reason, "behind_watermark");
        assert.equal(behind.refusal.watermark, 10);
        assert.equal(behind.refusal.requested, 11);
      }
    }
  });

  it("verifies contiguous snapshot+delta replay and refuses gaps or short deltas", () => {
    const snap = { contract_version: CONTRACT_VERSION, at_seq: 5 };
    assert.deepEqual(checkSnapshotDelta(snap, [6, 7, 8, 9], 8), { ok: true, value: 8 });

    const gap = checkSnapshotDelta(snap, [6, 8], 8);
    assert.equal(gap.ok, false);
    if (!gap.ok && gap.refusal.kind === "verification") {
      assert.equal(gap.refusal.reason, "sequence_gap");
    }

    const short = checkSnapshotDelta(snap, [6, 7], 9);
    assert.equal(short.ok, false);
    if (!short.ok && short.refusal.kind === "unavailable") {
      assert.equal(short.refusal.reason, "behind_watermark");
      assert.equal(short.refusal.watermark, 7);
    }
  });
});

describe("storage-contract: budget ladder hysteresis, headroom, and two-plane admission", () => {
  it("applies 50/75/90% thresholds with 10-point hysteresis and computes headroom", () => {
    assert.equal(ladderStep(49, 100, "normal"), "normal");
    assert.equal(ladderStep(50, 100, "normal"), "warning");
    assert.equal(ladderStep(75, 100, "warning"), "degraded");
    assert.equal(ladderStep(90, 100, "degraded"), "refused");
    // Hysteresis holds refused at 80% and clears below 80%.
    assert.equal(ladderStep(80, 100, "refused"), "refused");
    assert.equal(ladderStep(79, 100, "refused"), "degraded");
    assert.equal(ladderStep(50, null, "refused"), "normal");
    assert.equal(worstStep(["normal", "warning", "degraded"]), "degraded");

    const headroom = budgetHeadroom(600, 1000, DEFAULT_LADDER_THRESHOLDS);
    assert.equal(headroom.remainingBytes, 400);
    assert.equal(headroom.ratio, 0.6);
    assert.equal(headroom.journalReserveBytes, 100);
  });

  it("reserves 90-100% band for journal_append and sheds cross-plane non-journal work", () => {
    assert.equal(opAllowed("refused", "journal_append"), true);
    assert.equal(opAllowed("refused", "write"), false);
    assert.equal(opAllowed("degraded", "advisory_read"), false);
    assert.equal(opAllowed("degraded", "write"), true);

    const allowedAppend = admit({
      op: "journal_append",
      delta: 5,
      used: 95,
      ceiling: 100,
      store: "do-main",
      backend: "do_sqlite",
    });
    assert.equal(allowedAppend.ok, true);

    const overCapAppend = admit({
      op: "journal_append",
      delta: 6,
      used: 95,
      ceiling: 100,
      store: "do-main",
      backend: "do_sqlite",
    });
    assert.equal(overCapAppend.ok, false);

    const planes = {
      do: { used: 10, ceiling: 100, store: "do-main", backend: "do_sqlite" as const },
      d1: { used: 92, ceiling: 100, store: "d1-main", backend: "d1" as const },
    };
    const tp = twoPlaneStep(planes);
    assert.equal(tp.step, "refused");

    // Writing to DO is still shed because D1 is at refused step.
    const shedWrite = admitTwoPlane({ op: "write", delta: 1, target: "do", planes });
    assert.equal(shedWrite.ok, false);
    if (!shedWrite.ok && shedWrite.refusal.kind === "limit") {
      assert.equal(shedWrite.refusal.store, "d1-main");
    }

    // Journal append to DO succeeds because DO has headroom and appends are never shed by the ladder.
    const keepAppend = admitTwoPlane({ op: "journal_append", delta: 1, target: "do", planes });
    assert.equal(keepAppend.ok, true);
  });
});
