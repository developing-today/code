// Tests for the Stage-3 S2 forecast accuracy ledger + backtest
// (#12696). Every test names its oracle: the design's rename list
// (§2), projectWindow's own semantics (the model under score is the
// oracle — the harness fits nothing), or the textbook definitions
// of precision/recall and the error quantiles.
import { describe, expect, test } from "bun:test";
import {
  FORECAST_POOLS,
  SERVICE_ID_RENAME_ALIASES,
  buildForecastAccuracyLedger,
  deriveRealizedDowntimeWindows,
  deriveResetDurationOutcomes,
  downtimeRealizedFromSnapshots,
  errorDistribution,
  forecastAccuracySeriesKey,
  indexPercentRecords,
  pointsForWindow,
  renderBacktestReport,
  scoreDowntimePair,
  scoreDowntimeWindows,
  scoreResetDurationPredictions,
  segmentPeriods,
  summarizeDowntimeScoring,
  type ForecastAccuracyLedger,
} from "./quota-forecast-accuracy.ts";
import type { SnapshotRecord } from "./model.ts";

const H = 3_600_000;
const T0 = Date.parse("2026-11-20T00:00:00Z");
const iso = (ms: number) => new Date(ms).toISOString();

function rec(serviceId: string, metricId: string, tsMs: number, pct: number, resetsAt: string | null): SnapshotRecord {
  return {
    ts: iso(tsMs),
    serviceId,
    metricId,
    value: pct,
    unit: "pct",
    limit: 100,
    resetsAt,
    source: "api",
    observedBy: "test",
  };
}

function pool(ledger: ForecastAccuracyLedger, serviceId: string) {
  const p = ledger.pools.find((x) => x.pool === serviceId);
  if (!p) throw new Error(`pool ${serviceId} missing from ledger`);
  return p;
}

describe("rename join (oracle: design §2 rename list + quota-current pairs)", () => {
  test("the fold removes spelling, never structure — the S1 fold table", () => {
    expect(forecastAccuracySeriesKey("_antigravity")).toBe("antigravity");
    expect(forecastAccuracySeriesKey("command-code")).toBe("commandcode");
    expect(forecastAccuracySeriesKey("_commandcode")).toBe("commandcode");
    expect(forecastAccuracySeriesKey("meta:high-usage")).toBe("meta.highusage");
    expect(forecastAccuracySeriesKey("_openai.main")).toBe("openai.main");
    // Distinct pools stay distinct.
    expect(forecastAccuracySeriesKey("_openai.alt")).not.toBe(forecastAccuracySeriesKey("_openai.main"));
  });

  test("renamed spellings land in their pool's series", () => {
    const records: SnapshotRecord[] = [
      rec("command-code", "5h", T0, 10, iso(T0 + 5 * H)),
      rec("commandcode", "5h", T0 + H, 20, iso(T0 + 5 * H)),
      rec("_commandcode", "5h", T0 + 2 * H, 30, iso(T0 + 5 * H)),
      rec("openai.alternate", "5h", T0, 40, iso(T0 + 5 * H)),
      rec("meta:high-usage", "weekly", T0, 50, iso(T0 + 7 * 24 * H)),
      rec("antigravity:gemini", "5h", T0, 60, iso(T0 + 5 * H)),
      rec("opencode.drewrypope", "weekly", T0, 70, iso(T0 + 7 * 24 * H)),
    ];
    const { index, joinedIds } = indexPercentRecords(records);
    expect(pointsForWindow(index, "_commandcode", "5h")).toHaveLength(3);
    expect(pointsForWindow(index, "_openai.alt", "5h")).toHaveLength(1);
    expect(pointsForWindow(index, "meta", "weekly")).toHaveLength(1);
    expect(pointsForWindow(index, "_antigravity.gemini", "5h")).toHaveLength(1);
    expect(pointsForWindow(index, "opencode-go.drewrypope", "weekly")).toHaveLength(1);
    // Provenance: the joined ids are named, per pool.
    expect(joinedIds.get("commandcode")).toEqual(["_commandcode", "command-code", "commandcode"]);
    expect(SERVICE_ID_RENAME_ALIASES["openai.alternate"]).toBe("_openai.alt");
  });

  test("every register pool is a known aggregator pool shape", () => {
    // Oracle: FORECAST_POOLS mirrors POOL_SPECS + bare opencode-go.
    expect(FORECAST_POOLS.map((p) => p.serviceId)).toContain("_antigravity.claude-gpt");
    expect(FORECAST_POOLS.map((p) => p.serviceId)).toContain("opencode-go");
    expect(FORECAST_POOLS).toHaveLength(17);
  });
});

describe("period segmentation (oracle: PROJECTION_PERIOD_TOLERANCE_MS semantics)", () => {
  test("jittered resets stay one period; a real reset starts a new one; null joins the open period", () => {
    const pts = [
      { ts: T0, pct: 10, resetsAt: iso(T0 + 5 * H) },
      { ts: T0 + H, pct: 20, resetsAt: iso(T0 + 5 * H + 30_000) }, // 30s jitter
      { ts: T0 + 2 * H, pct: 30, resetsAt: null },
      { ts: T0 + 6 * H, pct: 5, resetsAt: iso(T0 + 10 * H) },
    ];
    const periods = segmentPeriods(pts);
    expect(periods).toHaveLength(2);
    expect(periods[0]?.points).toHaveLength(3);
    expect(periods[1]?.points).toHaveLength(1);
  });
});

describe("scoring (oracle: projectWindow on a hand-computed linear series)", () => {
  // Linear burn 10..100 by 10 every 30 min: least squares is exact,
  // so every measurable forecast projects the wall at the realized
  // instant (4:30) with error 0.
  function linearWallRecords(): SnapshotRecord[] {
    const reset = iso(T0 + 5 * H);
    const out: SnapshotRecord[] = [];
    for (let i = 0; i < 10; i++) out.push(rec("cline-pass", "5h", T0 + i * (H / 2), 10 * (i + 1), reset));
    return out;
  }

  test("a linear wall is called exactly: TPs with zero error, precision/recall 1", () => {
    const { ledger, facts } = buildForecastAccuracyLedger(linearWallRecords(), { asOfMs: T0 + 24 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.scoreable).toBe(true);
    expect(w.periodsScored).toBe(1);
    expect(w.periodsWalled).toBe(1);
    expect(w.detectionsWhileWalled).toBe(1); // the 100% reading itself
    expect(w.forecastsInsufficient).toBe(1); // the first reading: <2 points
    expect(w.tp).toBe(8);
    expect(w.fp).toBe(0);
    expect(w.fn).toBe(0);
    expect(w.precision).toBe(1);
    expect(w.recall).toBe(1);
    expect(w.wallErrorMin?.count).toBe(8);
    expect(w.wallErrorMin?.medianSignedMin).toBe(0);
    expect(w.firstCallLeadMin).toEqual({ count: 1, medianMin: 240 });
    expect(facts.every((f) => f.errorMin === 0)).toBe(true);
  });

  test("a flat series scores TN only: precision/recall undefined, never zero (oracle: the definitions)", () => {
    const reset = iso(T0 + 5 * H);
    const records: SnapshotRecord[] = [];
    for (let i = 0; i < 10; i++) records.push(rec("cline-pass", "5h", T0 + i * (H / 2), 40, reset));
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 24 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.scoreable).toBe(true);
    expect(w.tn).toBeGreaterThan(0);
    expect(w.tp + w.fp + w.fn).toBe(0);
    expect(w.precision).toBeNull();
    expect(w.recall).toBeNull();
    expect(w.unscoreableReasons.join(" ")).toContain("precision undefined");
    expect(w.unscoreableReasons.join(" ")).toContain("recall undefined");
  });

  test("a wall with no warning scores FN: recall 0 (oracle: the definition)", () => {
    const reset = iso(T0 + 5 * H);
    const records: SnapshotRecord[] = [];
    for (let i = 0; i < 7; i++) records.push(rec("cline-pass", "5h", T0 + i * (H / 2), 40, reset));
    records.push(rec("cline-pass", "5h", T0 + 3.5 * H, 100, reset));
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 24 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.periodsWalled).toBe(1);
    expect(w.fn).toBeGreaterThan(0);
    expect(w.tp).toBe(0);
    expect(w.recall).toBe(0);
    expect(w.precision).toBeNull();
  });

  test("a burn that stops short scores FP: precision 0 with a realized no-wall (oracle: the definition)", () => {
    const reset = iso(T0 + 5 * H);
    const records: SnapshotRecord[] = [
      rec("cline-pass", "5h", T0, 10, reset),
      rec("cline-pass", "5h", T0 + H / 2, 30, reset),
      rec("cline-pass", "5h", T0 + H, 50, reset),
      rec("cline-pass", "5h", T0 + 2 * H, 50, reset),
      rec("cline-pass", "5h", T0 + 3 * H, 50, reset),
      rec("cline-pass", "5h", T0 + 4 * H, 50, reset),
    ];
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 24 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.periodsWalled).toBe(0);
    expect(w.fp).toBeGreaterThan(0);
    expect(w.tp).toBe(0);
    expect(w.precision).toBe(0);
    expect(w.recall).toBeNull();
  });
});

describe("unscoreable honesty (oracle: an unmeasured window is never an accurate one)", () => {
  test("no resetsAt anywhere: unscoreable with the reason named", () => {
    const records: SnapshotRecord[] = [];
    for (let i = 0; i < 6; i++) records.push(rec("_commandcode", "monthly", T0 + i * 24 * H, 10 * i, null));
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 30 * 24 * H });
    const w = pool(ledger, "_commandcode").windows.find((x) => x.window === "monthly");
    if (!w) throw new Error("monthly baseline missing");
    expect(w.scoreable).toBe(false);
    expect(w.periodsNoReset).toBe(1);
    expect(w.precision).toBeNull();
    expect(w.recall).toBeNull();
    expect(w.unscoreableReasons.join(" ")).toContain("resetsAt");
  });

  test("a still-open period is excluded, not scored against an unknown outcome", () => {
    const reset = iso(T0 + 5 * H);
    const records: SnapshotRecord[] = [
      rec("cline-pass", "5h", T0, 10, reset),
      rec("cline-pass", "5h", T0 + H, 30, reset),
    ];
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 2 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.periodsOpen).toBe(1);
    expect(w.periodsScored).toBe(0);
    expect(w.scoreable).toBe(false);
    expect(w.forecastsScored).toBe(0);
  });

  test("a period that already walled is scored even with its reset still ahead (oracle: the outcome is realized)", () => {
    // The linear-wall fixture, but asOf is the wall reading itself —
    // before the reset. The wall is a realized outcome, so the
    // period scores exactly as in the completed case.
    const reset = iso(T0 + 5 * H);
    const records: SnapshotRecord[] = [];
    for (let i = 0; i < 10; i++) records.push(rec("cline-pass", "5h", T0 + i * (H / 2), 10 * (i + 1), reset));
    const { ledger } = buildForecastAccuracyLedger(records, { asOfMs: T0 + 4.5 * H });
    const w = pool(ledger, "cline-pass").windows.find((x) => x.window === "5h");
    if (!w) throw new Error("5h baseline missing");
    expect(w.periodsOpen).toBe(0);
    expect(w.periodsScored).toBe(1);
    expect(w.periodsWalled).toBe(1);
    expect(w.tp).toBe(8);
    expect(w.recall).toBe(1);
  });

  test("a pool with no percent readings is unscoreable at the rollup, not absent", () => {
    const { ledger } = buildForecastAccuracyLedger([], { asOfMs: T0 });
    const p = pool(ledger, "deepseek");
    expect(p.windows).toHaveLength(0);
    expect(p.rollup.scoreable).toBe(false);
    expect(p.rollup.unscoreableReasons.join(" ")).toContain("no percent windows");
  });
});

describe("error distribution (oracle: the quantile definitions)", () => {
  test("known array, known answer", () => {
    const d = errorDistribution([-30, 0, 30, 60]);
    expect(d?.count).toBe(4);
    expect(d?.meanSignedMin).toBe(15);
    expect(d?.medianSignedMin).toBe(15);
    expect(d?.medianAbsMin).toBe(30);
    expect(d?.p90AbsMin).toBe(51);
  });
  test("empty is null, not zero", () => {
    expect(errorDistribution([])).toBeNull();
  });
});

describe("downtime_window scoring (oracle: C4 design §3 over fixture prediction/realized pairs)", () => {
  const iso = (ms: number) => new Date(ms).toISOString();
  const pred = (id: string, earliestMs: number, latestMs: number, state = "predicted") => ({
    id,
    state,
    prediction: { earliest: iso(earliestMs), latest: iso(latestMs) },
  });
  const honesty = (id: string, state = "insufficient_history") => ({ id, state, prediction: null });

  test("hit: exact window scores zero start/end error and overlap 1", () => {
    const scoring = scoreDowntimeWindows({
      predictions: [pred("p1", T0 + 4 * H, T0 + 8 * H)],
      realized: [{ start: iso(T0 + 4 * H), end: iso(T0 + 8 * H) }],
    });
    expect(scoring.hits).toBe(1);
    expect(scoring.falseWindows).toBe(0);
    expect(scoring.misses).toBe(0);
    const fact = scoring.facts[0];
    expect(fact?.outcome).toBe("hit");
    expect(fact?.startErrorMin).toBe(0);
    expect(fact?.endErrorMin).toBe(0);
    expect(fact?.overlapIoU).toBe(1);
    const baseline = summarizeDowntimeScoring(scoring);
    expect(baseline.precision).toBe(1);
    expect(baseline.recall).toBe(1);
    expect(baseline.meanOverlapIoU).toBe(1);
  });

  test("partial overlap: signed start/end errors and intersection-over-union", () => {
    // Predicted [T0+2h, T0+6h], realized [T0+4h, T0+8h]:
    // start error −120m, end error −120m, intersection 2h over union 6h.
    const pair = scoreDowntimePair({
      predictedEarliest: iso(T0 + 2 * H),
      predictedLatest: iso(T0 + 6 * H),
      realizedStart: iso(T0 + 4 * H),
      realizedEnd: iso(T0 + 8 * H),
    });
    expect(pair.startErrorMin).toBe(-120);
    expect(pair.endErrorMin).toBe(-120);
    expect(pair.overlapIoU).toBeCloseTo(2 / 6, 3);
    const scoring = scoreDowntimeWindows({
      predictions: [pred("p1", T0 + 2 * H, T0 + 6 * H)],
      realized: [{ start: iso(T0 + 4 * H), end: iso(T0 + 8 * H) }],
    });
    expect(scoring.hits).toBe(1);
    expect(scoring.facts[0]?.overlapIoU).toBeCloseTo(2 / 6, 3);
  });

  test("false window: a predicted window that never occurs", () => {
    const scoring = scoreDowntimeWindows({
      predictions: [pred("p1", T0 + 4 * H, T0 + 8 * H)],
      realized: [],
    });
    expect(scoring.hits).toBe(0);
    expect(scoring.falseWindows).toBe(1);
    expect(scoring.misses).toBe(0);
    expect(scoring.facts[0]?.outcome).toBe("false_window");
    expect(scoring.facts[0]?.realizedStart).toBeNull();
    const baseline = summarizeDowntimeScoring(scoring);
    expect(baseline.precision).toBe(0);
    expect(baseline.recall).toBeNull();
  });

  test("miss: a realized complete-downtime with no prediction", () => {
    const scoring = scoreDowntimeWindows({
      predictions: [],
      realized: [{ start: iso(T0 + 4 * H), end: iso(T0 + 8 * H) }],
    });
    expect(scoring.hits).toBe(0);
    expect(scoring.falseWindows).toBe(0);
    expect(scoring.misses).toBe(1);
    expect(scoring.facts[0]?.outcome).toBe("miss");
    expect(scoring.facts[0]?.predictedEarliest).toBeNull();
    const baseline = summarizeDowntimeScoring(scoring);
    expect(baseline.precision).toBeNull();
    expect(baseline.recall).toBe(0);
  });

  test("honesty states are published, never scored (oracle: design §3 no_basis precedent)", () => {
    const scoring = scoreDowntimeWindows({
      predictions: [honesty("h1"), honesty("h2", "no_basis")],
      realized: [],
    });
    expect(scoring.predictionsScored).toBe(0);
    expect(scoring.predictionsUnscored).toBe(2);
    expect(scoring.facts).toHaveLength(0);
    const baseline = summarizeDowntimeScoring(scoring);
    expect(baseline.scoreable).toBe(false);
    expect(baseline.unscoreableReasons.join(" ")).toContain("honesty state");
  });

  test("realized join: maximal intervals where every provider is down (oracle: §7 intersection)", () => {
    // Provider A down [0h,10h]; provider B down [2h,4h] and [6h,8h]:
    // realized complete-downtime is [2h,4h] and [6h,8h].
    const windows = deriveRealizedDowntimeWindows([
      [{ start: T0, end: T0 + 10 * H }],
      [
        { start: T0 + 2 * H, end: T0 + 4 * H },
        { start: T0 + 6 * H, end: T0 + 8 * H },
      ],
    ]);
    expect(windows).toEqual([
      { start: T0 + 2 * H, end: T0 + 4 * H },
      { start: T0 + 6 * H, end: T0 + 8 * H },
    ]);
  });

  test("realized join: no common overlap, or any provider never down, yields no windows", () => {
    expect(
      deriveRealizedDowntimeWindows([[{ start: T0, end: T0 + 2 * H }], [{ start: T0 + 4 * H, end: T0 + 6 * H }]]),
    ).toEqual([]);
    expect(deriveRealizedDowntimeWindows([[{ start: T0, end: T0 + 2 * H }], []])).toEqual([]);
    expect(deriveRealizedDowntimeWindows([])).toEqual([]);
  });
});

describe("reset_duration scoring (oracle: C4 design §3 inclusive range coverage + width)", () => {
  const prediction = (id: string, pool: string, earliest: number, latest: number, state = "predicted") => ({
    id,
    subject: { pool, window: "5-hour" },
    issued_at: iso(T0),
    basis: { name: "reset_cadence" },
    methodology_version: "c4-meth:4",
    state,
    prediction: state === "predicted" ? { earliest: iso(earliest), latest: iso(latest) } : null,
  });
  test("inclusive hit, miss, width, per-pool grouping, and published ledger rows", () => {
    const predictions = [
      prediction("hit", "claude", T0 + H, T0 + 3 * H),
      prediction("miss-low", "claude", T0 + 4 * H, T0 + 5 * H),
      prediction("other-pool", "openai", T0 + H, T0 + 3 * H),
    ];
    const { ledger } = buildForecastAccuracyLedger([], {
      asOfMs: T0 + 8 * H,
      resetDurationPredictions: predictions,
      resetDurationOutcomes: [
        { pool: "claude", window: "5-hour", realizedAt: iso(T0 + H) },
        { pool: "openai", window: "5-hour", realizedAt: iso(T0 + 2 * H) },
      ],
    });
    expect(ledger.resetDuration?.facts.map((f) => [f.id, f.covered])).toEqual([
      ["hit", true],
      ["miss-low", false],
      ["other-pool", true],
    ]);
    expect(ledger.resetDuration?.baselines).toHaveLength(2);
    expect(ledger.resetDuration?.baselines[0]).toMatchObject({
      pool: "claude",
      predictionsScored: 2,
      covered: 1,
      coverage: 0.5,
      meanWidthMs: H * 1.5,
      targetBand: "~80%",
    });
    expect(renderBacktestReport(ledger)).toContain("Reset-duration range accuracy (C4.2)");
    expect(renderBacktestReport(ledger)).toContain("50.0%");
  });

  test("honesty states and predictions without a realized reopening remain unscored", () => {
    const { baselines, facts } = scoreResetDurationPredictions({
      predictions: [prediction("no-basis", "claude", T0, T0 + H, "no_basis"), prediction("open", "claude", T0, T0 + H)],
      outcomes: [],
      asOfMs: T0 + 10 * H,
    });
    expect(facts).toHaveLength(0);
    expect(baselines[0]).toMatchObject({
      predictionsScored: 0,
      predictionsUnscored: 2,
      coverage: null,
      meanWidthMs: null,
    });
  });

  test("snapshot reset transitions estimate reopening at the bracket midpoint", () => {
    const outcomes = deriveResetDurationOutcomes(
      new Map([
        [
          "claude:5-hour",
          [
            { ts: iso(T0), resetsAt: iso(T0 + 5 * H) },
            { ts: iso(T0 + 2 * H), resetsAt: iso(T0 + 5 * H) },
            { ts: iso(T0 + 6 * H), resetsAt: iso(T0 + 10 * H) },
          ],
        ],
      ]),
    );
    expect(outcomes).toEqual([{ pool: "claude", window: "5-hour", realizedAt: iso(T0 + 4 * H) }]);
  });
});

describe("downtime demonstration wiring (C4.6, #13262: store assembly + ledger section)", () => {
  // The canonical case from #13262: a Sunday-evening reopening set.
  // 2026-11-22 is a Sunday; both fixture providers wall that evening
  // and reopen at the Monday 07:00Z reset.
  const SUN = Date.parse("2026-11-22T00:00:00Z");
  const wallAt = SUN + 18 * H; // Sunday 18:00Z
  const resetAt = SUN + 31 * H; // Monday 07:00Z
  const episode = (serviceId: string): SnapshotRecord[] => [
    rec(serviceId, "weekly", SUN + 12 * H, 40, iso(resetAt)),
    rec(serviceId, "weekly", wallAt, 100, iso(resetAt)),
    rec(serviceId, "weekly", SUN + 20 * H, 100, iso(resetAt)),
  ];
  // Two single-pool providers from the register: meta (_muse) and
  // deepseek (deepseek). Every other pool has no series in the
  // store, so it is not in the realized register.
  const store = [...episode("meta"), ...episode("deepseek")];

  test("realized assembly: the Sunday-evening all-walled span is the one realized window", () => {
    expect(downtimeRealizedFromSnapshots(store)).toEqual([{ start: iso(wallAt), end: iso(resetAt) }]);
  });

  test("realized assembly: one provider never walled means no complete downtime", () => {
    const oneDown = [
      ...episode("meta"),
      rec("deepseek", "weekly", SUN + 12 * H, 40, iso(resetAt)),
      rec("deepseek", "weekly", wallAt, 85, iso(resetAt)),
    ];
    expect(downtimeRealizedFromSnapshots(oneDown)).toEqual([]);
  });

  test("ledger: a prediction issued for the episode scores a hit with signed errors", () => {
    const { ledger } = buildForecastAccuracyLedger(store, {
      downtimePredictions: [
        // Predicted one hour early on the start, exact on the end.
        { id: "demo-1", state: "predicted", prediction: { earliest: iso(wallAt - H), latest: iso(resetAt) } },
        { id: "demo-honesty", state: "insufficient_history", prediction: null },
      ],
    });
    const b = ledger.downtime?.baseline;
    expect(b?.predictionsScored).toBe(1);
    expect(b?.predictionsUnscored).toBe(1);
    expect(b?.hits).toBe(1);
    expect(b?.falseWindows).toBe(0);
    expect(b?.misses).toBe(0);
    expect(b?.precision).toBe(1);
    expect(b?.recall).toBe(1);
    expect(b?.startErrorMin?.medianSignedMin).toBe(-60);
    expect(b?.endErrorMin?.medianSignedMin).toBe(0);
    const report = renderBacktestReport(ledger);
    expect(report).toContain("Downtime-window accuracy (C4.6 demonstration, #13262)");
    expect(report).toContain("hits 1, false windows 0, misses 0");
  });

  test("ledger: no downtime predictions supplied leaves the section unmeasured", () => {
    const { ledger } = buildForecastAccuracyLedger(store, {});
    expect(ledger.downtime).toBeUndefined();
    expect(renderBacktestReport(ledger)).toContain("No downtime-window predictions supplied; unmeasured.");
  });
});
