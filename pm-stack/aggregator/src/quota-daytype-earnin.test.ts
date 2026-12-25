import { describe, expect, test } from "bun:test";
import {
  EARNIN_MIN_PAIRED_TP,
  compareAdjustment,
  renderEarninReport,
  scoreShadowRecords,
  type EarninFact,
} from "./quota-daytype-earnin.ts";
import type { DayTypeShadowRecord } from "./quota-daytype-adjustment.ts";
import type { PctPoint } from "./quota-analytics.ts";

const HOUR = 3_600_000;
const T0 = Date.parse("2026-11-20T00:00:00.000Z");
const iso = (ms: number) => new Date(ms).toISOString();

function shadow(over: {
  id: string;
  issuedMs: number;
  unadjustedWall: number;
  dayTypeWall?: number | null;
  spikeWall?: number | null;
  window?: string;
  state?: "shadow" | "adjustment_unavailable";
}): DayTypeShadowRecord {
  return {
    record_version: 1,
    id: over.id,
    kind: "daytype_shadow",
    shadow: true,
    subject: { pool: "_claude", serviceId: "anthropic:claude-pro", window: over.window ?? "7d" },
    issued_at: iso(over.issuedMs),
    basis: { name: "since_last_reset", detail: "test" },
    inputs: {
      series: "anthropic:claude-pro",
      samples: 3,
      span: { from: null, to: iso(over.issuedMs) },
      adjustments: [],
    },
    methodology_version: "c4-meth:5",
    state: over.state ?? "shadow",
    state_reason: null,
    unadjusted: { ratePtsPerHour: 1, projectedWallAt: iso(over.unadjustedWall) },
    day_type:
      over.dayTypeWall === undefined
        ? null
        : {
            grain: "daypart",
            cell: "afternoon",
            samples: 9,
            ratio: 1.2,
            ratePtsPerHour: 1.2,
            wallAt: over.dayTypeWall === null ? null : iso(over.dayTypeWall),
          },
    spike_day:
      over.spikeWall === undefined
        ? null
        : {
            rateShortPtsPerHour: 1,
            rateLongPtsPerHour: 1.2,
            lightFraction: 0.15,
            paceMultiplier: 1.2,
            wallAt: over.spikeWall === null ? null : iso(over.spikeWall),
          },
    supersedes: null,
  } as DayTypeShadowRecord;
}

/** One weekly period resetting at reset, walling at wallMs (or never). */
function series(resetMs: number, wallMs: number | null): PctPoint[] {
  const resetsAt = iso(resetMs);
  const pts: PctPoint[] = [];
  for (let t = T0; t < resetMs; t += 6 * HOUR) {
    const walled = wallMs !== null && t >= wallMs;
    pts.push({ ts: t, pct: walled ? 100 : Math.min(99, (t - T0) / HOUR), resetsAt });
  }
  return pts;
}

describe("scoreShadowRecords", () => {
  test("scores each wall against the realized wall of its period", () => {
    const reset = T0 + 168 * HOUR;
    const wall = T0 + 96 * HOUR;
    const points = series(reset, wall);
    const realizedWall = points.find((p) => p.pct >= 100)?.ts as number;
    const report = scoreShadowRecords({
      records: [
        shadow({
          id: "a",
          issuedMs: T0 + 24 * HOUR,
          unadjustedWall: realizedWall + 60 * 60_000,
          dayTypeWall: realizedWall - 30 * 60_000,
        }),
      ],
      seriesFor: () => points,
      asOfMs: reset + HOUR,
    });
    expect(report.scored).toBe(1);
    const fact = report.facts[0] as EarninFact;
    expect(fact.realizedWallAt).toBe(iso(realizedWall));
    expect(fact.unadjusted).toEqual({ outcome: "tp", errorMin: 60 });
    expect(fact.day_type).toEqual({ outcome: "tp", errorMin: -30 });
    expect(fact.spike_day).toBeNull();
  });

  test("a wall after the reset is no prediction; an unwalled period makes a prediction a false positive", () => {
    const reset = T0 + 168 * HOUR;
    const points = series(reset, null);
    const report = scoreShadowRecords({
      records: [shadow({ id: "a", issuedMs: T0 + 24 * HOUR, unadjustedWall: reset + HOUR, spikeWall: reset - HOUR })],
      seriesFor: () => points,
      asOfMs: reset + HOUR,
    });
    const fact = report.facts[0] as EarninFact;
    expect(fact.unadjusted.outcome).toBe("tn");
    expect(fact.spike_day?.outcome).toBe("fp");
  });

  test("open, already-walled, unadjusted and future records are not scored", () => {
    const reset = T0 + 168 * HOUR;
    const wall = T0 + 48 * HOUR;
    const walledPoints = series(reset, wall);
    const openPoints = series(reset, null);
    const walledReport = scoreShadowRecords({
      records: [
        shadow({ id: "late", issuedMs: T0 + 72 * HOUR, unadjustedWall: reset - HOUR, dayTypeWall: reset - HOUR }),
      ],
      seriesFor: () => walledPoints,
      asOfMs: reset + HOUR,
    });
    expect(walledReport.skipped.walled_at_issue).toBe(1);
    const openReport = scoreShadowRecords({
      records: [
        shadow({ id: "open", issuedMs: T0 + 24 * HOUR, unadjustedWall: reset - HOUR, dayTypeWall: reset - HOUR }),
        shadow({
          id: "unavail",
          issuedMs: T0 + 24 * HOUR,
          unadjustedWall: reset - HOUR,
          state: "adjustment_unavailable",
        }),
        shadow({ id: "future", issuedMs: T0 + 100 * HOUR, unadjustedWall: reset - HOUR, dayTypeWall: reset - HOUR }),
      ],
      seriesFor: () => openPoints,
      asOfMs: T0 + 50 * HOUR,
    });
    expect(openReport.records).toBe(2);
    expect(openReport.skipped.open).toBe(1);
    expect(openReport.skipped.after_as_of).toBe(1);
    expect(openReport.scored).toBe(0);
  });

  test("the record's window is assembled under the S2 harness's canonical name", () => {
    const reset = T0 + 168 * HOUR;
    const seen: string[] = [];
    scoreShadowRecords({
      records: [
        shadow({
          id: "a",
          issuedMs: T0 + 24 * HOUR,
          unadjustedWall: reset - HOUR,
          dayTypeWall: reset - HOUR,
          window: "7d",
        }),
      ],
      seriesFor: (_id, window) => {
        seen.push(window);
        return series(reset, null);
      },
      asOfMs: reset + HOUR,
    });
    expect(seen).toEqual(["weekly"]);
  });
});

function fact(id: string, unadj: number | null, adj: number | null, outcomes?: [string, string]): EarninFact {
  const wall = (e: number | null, o: string) => ({ outcome: o as "tp", errorMin: o === "tp" ? e : null });
  const [uo, ao] = outcomes ?? ["tp", "tp"];
  return {
    id,
    pool: "_claude",
    serviceId: "anthropic:claude-pro",
    window: "weekly",
    issuedAt: iso(T0),
    resetsAt: iso(T0 + 168 * HOUR),
    realizedWallAt: iso(T0 + 96 * HOUR),
    unadjusted: wall(unadj, uo),
    day_type: wall(adj, ao),
    spike_day: null,
  };
}

describe("compareAdjustment", () => {
  test("too few paired true positives is insufficient, never a pass", () => {
    const facts = Array.from({ length: EARNIN_MIN_PAIRED_TP - 1 }, (_, i) => fact(`f${i}`, 60, 1));
    const c = compareAdjustment(facts, "day_type");
    expect(c.verdict).toBe("insufficient");
    expect(compareAdjustment(facts, "spike_day").pairedRecords).toBe(0);
  });

  test("beats only with lower median error and precision and recall not worse", () => {
    const better = Array.from({ length: EARNIN_MIN_PAIRED_TP }, (_, i) => fact(`f${i}`, 60, 10));
    expect(compareAdjustment(better, "day_type").verdict).toBe("beats");

    const worse = Array.from({ length: EARNIN_MIN_PAIRED_TP }, (_, i) => fact(`f${i}`, 10, 60));
    expect(compareAdjustment(worse, "day_type").verdict).toBe("does_not_beat");

    const recallLoss = [...better, fact("miss", null, null, ["tp", "fn"])];
    const c = compareAdjustment(recallLoss, "day_type");
    expect(c.verdict).toBe("does_not_beat");
    expect(c.reason).toContain("recall is worse");
  });

  test("the report renders one row per adjustment", () => {
    const report = scoreShadowRecords({ records: [], seriesFor: () => [], asOfMs: T0 });
    const md = renderEarninReport(report);
    expect(md).toContain("| day_type |");
    expect(md).toContain("| spike_day |");
  });
});
