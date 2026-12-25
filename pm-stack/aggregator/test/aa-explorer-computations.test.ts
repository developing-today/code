import { describe, expect, test } from "bun:test";
import {
  applyInequalityFilters,
  bandIndex,
  bandSettings,
  chartClickSuppressed,
  clampChartView,
  computeRecommendations,
  effectiveChartView,
  gapMetrics,
  logEdges,
  mergeScoreBands,
  normalizeBandFractions,
  panChartView,
  paretoSet,
  parseChartViewBox,
  pctRank,
  projectTask,
  resetChartView,
  scoreEdges,
  splitScoreBand,
  uniformBandFractions,
  zoomChartView,
  applyDominanceFilters,
  baselineRatios,
  costScoreEnvelope,
  costScoreOls,
  costScoreTail,
  resolveLabelMode,
  shouldLabelPoint,
  resolveLimitMode,
  passesChartLimit,
  applyChartLimit,
  capPointsPerBand,
  resolveMagnify,
  magnifyWidth,
  sortRows,
  unpricedScoredPoints,
  providerFacets,
  filterByProviders,
  fastestPercentileThreshold,
} from "../src/assets/aa-explorer-computations.js";

function referenceBandIndex(value: number, edges: number[]): number {
  for (let index = 0; index < edges.length - 1; index++) {
    const inLastBand = index === edges.length - 2;
    if (value >= edges[index] && (inLastBand ? value <= edges[index + 1] : value < edges[index + 1])) return index;
  }
  return -1;
}

describe("Cost Explorer browser computations", () => {
  test("percentile ranks split ties and respect the better direction", () => {
    expect(pctRank([10, 20, 20, 30, null], 20, true)).toBe(50);
    expect(pctRank([10, 20, 30], 30, true)).toBe(100);
    expect(pctRank([10, 20, 30], 30, false)).toBe(0);
    expect(pctRank([20], 20, true)).toBeNull();
  });

  test("fastest percentile thresholds use faster-is-better ordering", () => {
    const times = [30, 10, 20, 40, null];
    expect([50, 75, 90, 100].map((percentile) => fastestPercentileThreshold(times, percentile))).toEqual([
      20, 10, 10, 10,
    ]);
    expect(fastestPercentileThreshold([], 100)).toBeNull();
    // Oracle: at 100%, only rows tied for the minimum time meet the target.
    const threshold = fastestPercentileThreshold(times, 100);
    if (threshold === null) throw new Error("Expected a threshold for nonempty times");
    expect(times.filter((time) => time != null && time <= threshold)).toEqual([10]);
  });

  test("Pareto membership handles high/low dimensions, ties and missing measures", () => {
    const rows = [
      { key: "balanced", score: 10, cost: 1 },
      { key: "dominated", score: 9, cost: 2 },
      { key: "cheap", score: 8, cost: 0.5 },
      { key: "missing", score: 12, cost: null },
      { key: "same", score: 10, cost: 1 },
    ];
    const frontier = paretoSet(rows, [
      { get: (p) => p.score, better: "high" },
      { get: (p) => p.cost, better: "low" },
    ]);
    expect(frontier.map((p) => p.key)).toEqual(["balanced", "cheap", "same"]);
  });

  test("gap metrics drive AND/OR and keep-only-rejected filters", () => {
    const rows = [
      { key: "cheap", score: 80, cost: 0.5, time: 130 },
      { key: "leader", score: 95, cost: 1, time: 100 },
      { key: "luna", score: 90, cost: 1.25, time: 150 },
      { key: "unknown", score: 70, cost: null, time: null },
    ];
    expect(gapMetrics(rows).luna).toMatchObject({ gapScore: 5, gapCost: 1.25, gapSpeed: 5 });
    const conditions = [
      { metric: "gapScore", op: "<=", value: "5" },
      { metric: "gapCost", op: "<=", value: "1.25" },
    ];
    expect(applyInequalityFilters(rows, "include", "and", conditions).map((p) => p.key)).toEqual([
      "cheap",
      "leader",
      "luna",
    ]);
    expect(applyInequalityFilters(rows, "include", "or", [conditions[0]]).map((p) => p.key)).toEqual([
      "cheap",
      "leader",
      "luna",
    ]);
    expect(applyInequalityFilters(rows, "reject", "and", conditions).map((p) => p.key)).toEqual(["unknown"]);
  });

  test("band edges keep exact boundaries in one deterministic band", () => {
    const rows = [{ score: 10 }, { score: 20 }, { score: 30 }];
    const linear = scoreEdges(rows, 2);
    const logarithmic = logEdges([1, 100], 2);
    expect(linear).toEqual([10, 20, 30]);
    expect(logarithmic[0]).toBeCloseTo(1);
    expect(logarithmic[1]).toBeCloseTo(10);
    expect(logarithmic[2]).toBeCloseTo(100);
    expect(bandIndex(20, linear)).toBe(1);
    expect(bandIndex(30, linear)).toBe(1);
    expect(bandIndex(31, linear)).toBe(-1);
  });

  test("normalized score boundaries match the reference partitioner", () => {
    // Oracle: each visible score belongs to exactly one left-inclusive,
    // right-exclusive interval; the final interval includes its upper edge.
    const scores = [0, 10, 20, 40, 70, 100];
    const rows = scores.map((score) => ({ score }));
    const fractions = [0, 0.2, 0.65, 1];
    const edges = scoreEdges(rows, 3, fractions);
    const reference = edges
      .slice(0, -1)
      .map((_, index) => rows.filter((row) => referenceBandIndex(row.score, edges) === index).map((row) => row.score));

    expect(edges).toEqual([0, 20, 65, 100]);
    expect(reference).toEqual([
      [0, 10],
      [20, 40],
      [70, 100],
    ]);
    expect(reference.flat().sort((a, b) => a - b)).toEqual(scores);
  });

  test("recommendations use custom normalized score boundaries", () => {
    // Oracle: reference partition membership from the normalized intervals;
    // recommendation tuning must consume the same bands.
    const points = [0, 10, 20, 40, 70, 100].map((score) => ({
      key: String(score),
      score,
      cost: score + 1,
      time: score + 10,
      creator: "Lab",
    }));
    const result = computeRecommendations(
      points,
      {
        allow: 5,
        speedPriority: 50,
        priceAllow: 500,
        slowAllow: 2,
        altWindow: 2,
        diversity: "none",
        dominance: "none",
        perBand: 5,
        maxCost: "",
        maxSec: "",
      },
      3,
      "Score",
      {},
      [0, 0.2, 0.65, 1],
    );

    expect(result.bands.map((band) => band.members.map((point) => point.score))).toEqual([
      [0, 10],
      [20, 40],
      [70, 100],
    ]);
  });

  test("custom recommendation topology retains empty bands for merging", () => {
    const points = [
      { key: "low", score: 0, cost: 1, time: 10, creator: "Lab" },
      { key: "high", score: 100, cost: 2, time: 20, creator: "Lab" },
    ];
    const result = computeRecommendations(
      points,
      {
        allow: 5,
        speedPriority: 50,
        priceAllow: 500,
        slowAllow: 2,
        altWindow: 2,
        diversity: "none",
        dominance: "none",
        perBand: 5,
        maxCost: "",
        maxSec: "",
      },
      3,
      "Score",
      {},
      [0, 0.25, 0.75, 1],
    );

    expect(result.bands.map((band) => band.tier)).toEqual([0, 1, 2]);
    expect(result.bands.map((band) => band.members.map((point) => point.key))).toEqual([["low"], [], ["high"]]);
  });

  test("score-band split and merge preserve the reference partition", () => {
    const cases = [
      { scores: [0, 10, 20, 40, 70, 100], fractions: [0, 0.5, 1], index: 0 },
      { scores: [0, 20, 20, 50, 70, 90, 100], fractions: [0, 0.4, 1], index: 1 },
    ];
    const referencePartition = (rows: Array<{ key: string; score: number }>, edges: number[]) =>
      edges
        .slice(0, -1)
        .map((_, index) => rows.filter((row) => referenceBandIndex(row.score, edges) === index).map((row) => row.key));

    for (const example of cases) {
      const rows = example.scores.map((score, index) => ({ key: `row-${index}`, score }));
      const originalEdges = scoreEdges(rows, example.fractions.length - 1, example.fractions);
      const original = referencePartition(rows, originalEdges);
      const split = splitScoreBand(rows, example.fractions, example.index);
      expect(split.ok).toBe(true);
      if (!split.ok) continue;

      const splitEdges = scoreEdges(rows, split.fractions.length - 1, split.fractions);
      const partition = referencePartition(rows, splitEdges);
      expect(partition.length).toBe(original.length + 1);
      expect(partition.every((band) => band.length > 0)).toBe(true);
      expect(partition.slice(0, example.index)).toEqual(original.slice(0, example.index));
      expect(partition.slice(example.index + 2)).toEqual(original.slice(example.index + 1));
      expect(partition.flat().sort()).toEqual(rows.map((row) => row.key).sort());
      expect(mergeScoreBands(split.fractions, example.index + 1)).toEqual(example.fractions);
      expect(
        referencePartition(
          rows,
          scoreEdges(rows, example.fractions.length - 1, mergeScoreBands(split.fractions, example.index + 1)!),
        ),
      ).toEqual(original);
    }
  });

  test("invalid split boundaries are refused and old setups keep uniform bands", () => {
    const rows = [{ score: 10 }, { score: 10 }, { score: 90 }, { score: 100 }];
    const fractions = uniformBandFractions(2);
    expect(splitScoreBand(rows, fractions, 0)).toMatchObject({ ok: false });
    expect(mergeScoreBands(fractions, 1)).toBeNull();
    const saved = JSON.parse(JSON.stringify({ bandFractions: [0, 0.25, 0.65, 1] }));
    expect(normalizeBandFractions(saved.bandFractions)).toEqual([0, 0.25, 0.65, 1]);
    expect(normalizeBandFractions(undefined)).toBeNull();
    expect(normalizeBandFractions([0, 0.6, 0.5, 1])).toBeNull();
    expect(uniformBandFractions(3)).toEqual([0, 1 / 3, 2 / 3, 1]);
  });

  test("Plan recommendations ignore costs for eligibility, dominance, and ranking", () => {
    const points = [
      { key: "efficient-unpriced", score: 98, cost: null, time: 10, creator: "A" },
      { key: "high-score-expensive", score: 100, cost: 100, time: 100, creator: "B" },
      { key: "middle-priced", score: 99, cost: 2, time: 20, creator: "C" },
    ];
    const result = computeRecommendations(
      points,
      {
        allow: 5,
        speedPriority: 0,
        priceAllow: 0,
        slowAllow: 100,
        altWindow: 100,
        diversity: "none",
        dominance: "all",
        perBand: 3,
        maxCost: "0",
      },
      2,
      "Intelligence",
      undefined,
      [0, 1],
      true,
    );

    // Oracle: with dollar measures ignored, every timed near-top model survives;
    // ranking is score/second and a zero-dollar cap does not filter any row.
    const band = result.bands[0];
    expect(band.picks.map((pick) => pick.p.key)).toEqual([
      "efficient-unpriced",
      "middle-priced",
      "high-score-expensive",
    ]);
    expect(band.decision).toEqual({
      "efficient-unpriced": "Recommended",
      "high-score-expensive": "Recommended",
      "middle-priced": "Recommended",
    });
    expect(band.priceCeil).toBeNull();
  });

  test("recommendation ranking keeps the hand-checked Luna task example", () => {
    const points = [
      { key: "low", score: 70, cost: 0.5, time: 500, creator: "Other lab" },
      { key: "luna", score: 95, cost: 0.106, time: 353, creator: "OpenAI" },
      { key: "fast", score: 100, cost: 0.2, time: 280, creator: "Other lab" },
    ];
    const recommendations = computeRecommendations(
      points,
      {
        allow: 5,
        speedPriority: 85,
        priceAllow: 500,
        slowAllow: 2,
        altWindow: 2,
        diversity: "none",
        dominance: "none",
        perBand: 3,
        maxCost: "",
        maxSec: "",
      },
      2,
      "Intelligence",
    );
    const lunaBand = recommendations.bands.find((band) => band.members.some((point) => point.key === "luna"));
    expect(recommendations.empty).toBeNull();
    expect(lunaBand?.picks.some((pick) => pick.p.key === "luna")).toBe(true);
    expect(lunaBand?.picks.map((pick) => pick.p.key)).toEqual(["fast", "luna"]);
    expect(points[1]).toMatchObject({ cost: 0.106, time: 353 });
  });

  test("task projection matches the recorded Luna-rate example and missing prices stay unknown", () => {
    const settings = {
      turns: 3,
      inputTokens: 20_000,
      answerTokens: 2_000,
      thinkingTokens: 4_000,
      cacheReadPct: 50,
      writesPct: 0,
      overheadSec: 10,
      window: "peak",
    };
    const luna = {
      name: "GPT-6 Luna",
      rate: { bands: [{ window: "peak", input: 0.75, cacheRead: 0.075, output: 4.5 }] },
    };
    const point = { family: "GPT-6 Luna", tps: 145, ttft: 93.76 };
    const result = projectTask(luna, settings, [point], []);
    expect(result.cost).toBeCloseTo(0.10575, 8);
    expect(result.time).toBeCloseTo(352.66, 1);
    expect(result.band).toBe(luna.rate.bands[0]);

    const missingCacheRate = { name: "GPT-6 Luna", rate: { bands: [{ window: "peak", input: 0.75, output: 4.5 }] } };
    expect(projectTask(missingCacheRate, settings, [point], []).cost).toBeNull();

    const boundedRates = {
      name: "GPT-6 Luna",
      rate: { bands: [{ minTokens: 0, maxTokens: 10_000, window: "peak", input: 0.75, output: 4.5 }] },
    };
    // Oracle: input above every recorded context interval has no rate; the last band is not extrapolated.
    expect(projectTask(boundedRates, settings, [point], [])).toMatchObject({ cost: null, band: null });
  });

  test("throughput and latency factors scale only their named measured-time terms", () => {
    const settings = {
      turns: 3,
      inputTokens: 20_000,
      answerTokens: 2_000,
      thinkingTokens: 4_000,
      cacheReadPct: 50,
      writesPct: 0,
      overheadSec: 10,
      window: "peak",
      throughputFactor: 1,
      latencyFactor: 1,
    };
    const luna = {
      name: "GPT-6 Luna",
      rate: { bands: [{ window: "peak", input: 0.75, cacheRead: 0.075, output: 4.5 }] },
    };
    const point = { family: "GPT-6 Luna", tps: 145, ttft: 93.76 };
    const baseline = projectTask(luna, settings, [point], []);
    const fasterThroughput = projectTask(luna, { ...settings, throughputFactor: 2 }, [point], []);
    const higherLatency = projectTask(luna, { ...settings, latencyFactor: 2 }, [point], []);

    // Oracle: time = turns × (TTFT × latency factor + answer / (TPS × throughput factor) + overhead).
    expect(baseline.time).toBeCloseTo(352.66, 1);
    expect(fasterThroughput.time).toBeCloseTo(331.97, 1);
    expect(higherLatency.time).toBeCloseTo(633.94, 1);
    expect(fasterThroughput.cost).toBe(baseline.cost);
    expect(higherLatency.cost).toBe(baseline.cost);
  });
});

// Oracle: the viewBox arithmetic of PR #4154 as specified on issue
// #9581 — focal anchoring keeps the focal data point fixed, zoom is
// floored at 1/16 of the base width, zooming back out to the base
// width clears the zoom state, pan is clamped to the base viewBox,
// reset restores the base, and a click within 400 ms of a moved
// drag's pointerup stamp is swallowed while other clicks are not.
// These drive the same module functions the browser enhancer calls.
describe("aa chart zoom/pan viewBox behavior (#9581)", () => {
  const base = [0, 0, 1600, 900];
  const state = () => ({ base: base.slice(), cur: null as number[] | null });

  test("parseChartViewBox parses a viewBox and rejects malformed values", () => {
    expect(parseChartViewBox("0 0 1600 900")).toEqual([0, 0, 1600, 900]);
    expect(parseChartViewBox("10 20 30")).toBeNull();
    expect(parseChartViewBox("a b c d")).toBeNull();
    expect(parseChartViewBox("")).toBeNull();
    expect(parseChartViewBox(null)).toBeNull();
  });

  test("zoom anchors on the focal point and preserves aspect", () => {
    const st = state();
    zoomChartView(st, 0.5, 0.25, 0.5);
    // focal data point (400, 450) sits at the same fraction after zoom
    expect(st.cur).toEqual([200, 225, 800, 450]);
    expect(effectiveChartView(st)).toEqual([200, 225, 800, 450]);
    const centred = state();
    zoomChartView(centred, 0.5, null, null);
    expect(centred.cur).toEqual([400, 225, 800, 450]);
  });

  test("zoom is floored at 16x (base width / 16)", () => {
    const st = state();
    zoomChartView(st, 0.01, null, null);
    expect(st.cur).toEqual([750, 421.875, 100, 56.25]);
    zoomChartView(st, 0.01, null, null);
    expect(st.cur).toEqual([750, 421.875, 100, 56.25]);
  });

  test("zooming back out to the base width clears the zoom state", () => {
    const st = state();
    zoomChartView(st, 0.5, null, null);
    expect(st.cur).not.toBeNull();
    zoomChartView(st, 2, null, null);
    expect(st.cur).toBeNull();
    expect(effectiveChartView(st)).toEqual(base);
    const fresh = state();
    zoomChartView(fresh, 1.25, null, null);
    expect(fresh.cur).toBeNull();
  });

  test("pan scales pixels to viewBox units and clamps at the base edges", () => {
    const st = state();
    zoomChartView(st, 0.5, null, null); // cur [400, 225, 800, 450]
    expect(panChartView(st, 80, 45, 800, 450)).toBe(true);
    expect(st.cur).toEqual([320, 180, 800, 450]);
    // huge drags clamp to the base corners, never past them
    expect(panChartView(st, 100000, 100000, 800, 450)).toBe(true);
    expect(st.cur).toEqual([0, 0, 800, 450]);
    expect(panChartView(st, -100000, -100000, 800, 450)).toBe(true);
    expect(st.cur).toEqual([800, 450, 800, 450]);
  });

  test("pan is a no-op when not zoomed or the element has no size", () => {
    const st = state();
    expect(panChartView(st, 10, 10, 800, 450)).toBe(false);
    expect(st.cur).toBeNull();
    zoomChartView(st, 0.5, null, null);
    const before = (st.cur as number[]).slice();
    expect(panChartView(st, 10, 10, 0, 450)).toBe(false);
    expect(st.cur).toEqual(before);
  });

  test("clamp honours a non-zero base origin", () => {
    const st = { base: [100, 50, 1600, 900], cur: [0, 0, 800, 450] };
    clampChartView(st);
    expect(st.cur).toEqual([100, 50, 800, 450]);
    st.cur = [5000, 5000, 800, 450];
    clampChartView(st);
    expect(st.cur).toEqual([900, 500, 800, 450]);
  });

  test("reset restores the base viewBox after zoom + pan", () => {
    const st = state();
    zoomChartView(st, 0.5, 0.25, 0.5);
    panChartView(st, 40, 20, 800, 450);
    expect(effectiveChartView(st)).not.toEqual(base);
    resetChartView(st);
    expect(st.cur).toBeNull();
    expect(effectiveChartView(st)).toEqual(base);
  });

  test("click suppression: post-drag click swallowed, ordinary click passes", () => {
    const now = 1_700_000_000_000;
    // a moved drag stamps pointerup time; the click that follows it
    // inside the 400 ms window is the drag's tail — swallowed
    expect(chartClickSuppressed(String(now - 399), now)).toBe(true);
    expect(chartClickSuppressed(String(now), now)).toBe(true);
    // at/after the window the same stamp no longer suppresses
    expect(chartClickSuppressed(String(now - 400), now)).toBe(false);
    expect(chartClickSuppressed(String(now - 60_000), now)).toBe(false);
    // an ordinary click has no drag, hence no stamp — never swallowed
    expect(chartClickSuppressed(null, now)).toBe(false);
    expect(chartClickSuppressed("0", now)).toBe(false);
    expect(chartClickSuppressed("", now)).toBe(false);
  });
});

describe("plan views: baselines, sorting, dominance (#9852)", () => {
  const rows = [
    { key: "base", score: 80, cost: 2, time: 100 },
    { key: "ace", score: 90, cost: 3, time: 90 },
    { key: "dom", score: 70, cost: 4, time: 120 },
    { key: "cheap", score: 60, cost: 1, time: 200 },
    { key: "gap", score: null, cost: 1, time: 50 },
  ];

  test("baseline ratios divide by the baseline's own ratios, null-safe", () => {
    const r = baselineRatios(rows, ["base"]);
    expect(r.base.scorePerCost).toBeCloseTo(40);
    expect(r.base.scorePerSpeed).toBeCloseTo(0.8);
    expect(r.base.vs.base.scorePerCost).toBeCloseTo(1);
    expect(r.ace.vs.base.scorePerCost).toBeCloseTo(30 / 40);
    expect(r.ace.vs.base.scorePerSpeed).toBeCloseTo(1 / 0.8);
    expect(r.gap.scorePerCost).toBeNull();
    expect(r.gap.vs.base.scorePerCost).toBeNull();
    expect(baselineRatios(rows, ["missing-key"]).ace.vs).toEqual({});
    const multi = baselineRatios(rows, ["base", "cheap"]);
    expect(multi.ace.vs.cheap.scorePerCost).toBeCloseTo(30 / 60);
  });

  test("sortRows is null-safe both directions with deterministic ties", () => {
    expect(sortRows(rows, "cost", "asc").map((p) => p.key)).toEqual(["cheap", "gap", "base", "ace", "dom"]);
    expect(sortRows(rows, "score", "desc").map((p) => p.key)).toEqual(["ace", "base", "dom", "cheap", "gap"]);
    expect(sortRows(rows, "score", "asc").map((p) => p.key)).toEqual(["cheap", "dom", "base", "ace", "gap"]);
    const tied = [
      { key: "b", score: 5 },
      { key: "a", score: 5 },
    ];
    expect(sortRows(tied, "score", "desc").map((p) => p.key)).toEqual(["a", "b"]);
    expect(sortRows(rows, (p) => p.time, "asc")[0].key).toBe("gap");
    expect(sortRows(rows, null, "asc").map((p) => p.key)).toEqual(rows.map((p) => p.key));
  });

  test("dominance: frontier keeps non-dominated and incomplete rows", () => {
    expect(applyDominanceFilters(rows, { dominated: true }).map((p) => p.key)).toEqual(["base", "ace", "cheap", "gap"]);
    expect(applyDominanceFilters(rows, {}).map((p) => p.key)).toEqual(rows.map((p) => p.key));
  });

  test("dominance: single-dimension toggles hide only rows beaten on that dimension", () => {
    // dom (70/4/120) is beaten by base (80/2/100) on every dimension.
    expect(applyDominanceFilters(rows, { slower: true }).map((p) => p.key)).not.toContain("dom");
    expect(applyDominanceFilters(rows, { dumber: true }).map((p) => p.key)).not.toContain("dom");
    expect(applyDominanceFilters(rows, { pricier: true }).map((p) => p.key)).not.toContain("dom");
    // cheap is the cheapest: no toggle may hide it; gap is incomplete: never hidden.
    for (const opts of [{ slower: true }, { dumber: true }, { pricier: true }]) {
      const kept = applyDominanceFilters(rows, opts).map((p) => p.key);
      expect(kept).toContain("cheap");
      expect(kept).toContain("gap");
      expect(kept).toContain("ace");
    }
  });
});

describe("unpricedScoredPoints (#1400 remainder)", () => {
  const rows = [
    { key: "priced", family: "Beta", effort: "high", score: 50, cost: 1.2 },
    { key: "unpriced-low", family: "Alpha", effort: "low", score: 30, cost: null },
    { key: "unpriced-high", family: "Alpha", effort: "high", score: 70, cost: null },
    { key: "unscored", family: "Gamma", effort: "low", score: null, cost: null },
    { key: "unpriced-mid", family: "Beta", effort: "med", score: 50, cost: undefined },
  ];
  test("selects scored-but-unpriced only, ordered by score desc", () => {
    expect(unpricedScoredPoints(rows).map((r) => r.key)).toEqual(["unpriced-high", "unpriced-mid", "unpriced-low"]);
  });
  test("empty state: no unpriced scored rows yields an empty list", () => {
    expect(unpricedScoredPoints([rows[0], rows[3]])).toEqual([]);
    expect(unpricedScoredPoints([])).toEqual([]);
  });
  test("does not mutate the input rows or their order", () => {
    const before = rows.map((r) => r.key);
    unpricedScoredPoints(rows);
    expect(rows.map((r) => r.key)).toEqual(before);
  });
});

describe("cost x score overlays (#1400 remainder)", () => {
  // Five cost points spanning 0.1..10 with an exactly linear score
  // relationship in log10(cost) space: slope 20, intercept 70.
  const linear: Array<{ key: string; cost: number | null; score: number | null }> = [
    { key: "a", cost: 0.1, score: 50 },
    { key: "b", cost: 1, score: 70 },
    { key: "c", cost: 10, score: 90 },
    { key: "d", cost: 2, score: 76.02059991327962 },
    { key: "e", cost: 4, score: 82.04119982655925 },
  ];

  test("OLS fit recovers the slope and intercept in log-cost space", () => {
    const fit = costScoreOls(linear);
    expect(fit).not.toBeNull();
    expect(fit!.n).toBe(5);
    expect(fit!.slope).toBeCloseTo(20, 6);
    expect(fit!.intercept).toBeCloseTo(70, 6);
    expect(fit!.costMin).toBe(0.1);
    expect(fit!.costMax).toBe(10);
  });

  test("OLS declines a fit it cannot estimate (single point, flat cost, or unpriced rows)", () => {
    expect(costScoreOls([{ cost: 1, score: 10 }])).toBeNull();
    expect(
      costScoreOls([
        { cost: null, score: 10 },
        { cost: 2, score: 20 },
      ]),
    ).toBeNull();
    expect(
      costScoreOls([
        { cost: 2, score: 10 },
        { cost: 2, score: 20 },
      ]),
    ).toBeNull();
    expect(costScoreOls([])).toBeNull();
  });

  test("OLS ignores unpriced and unscored rows without changing the fit", () => {
    const mixed: Array<{ key: string; cost: number | null; score: number | null }> = linear.concat([
      { key: "unpriced", cost: null, score: 99 },
      { key: "unscored", cost: 3, score: null },
    ]);
    const fit = costScoreOls(mixed);
    expect(fit!.n).toBe(5);
    expect(fit!.slope).toBeCloseTo(20, 6);
  });

  test("envelope is the cost-low / score-high frontier, cost ascending", () => {
    const rows = [
      { key: "cheap", cost: 0.5, score: 40 },
      { key: "dominated", cost: 1, score: 40 },
      { key: "mid", cost: 2, score: 55 },
      { key: "top", cost: 5, score: 70 },
    ];
    const env = costScoreEnvelope(rows);
    expect(env.length).toBeGreaterThanOrEqual(3);
    expect(env[0].cost).toBe(0.5);
    expect(env[env.length - 1].cost).toBe(5);
    for (let i = 1; i < env.length; i++) expect(env[i].cost).toBeGreaterThanOrEqual(env[i - 1].cost);
    // endpoints pinned to real scores by the smoothing rule
    expect(env[0].score).toBe(40);
    expect(env[env.length - 1].score).toBe(70);
  });

  test("envelope keeps one point per cost (deepest score wins) and refuses <2 usable rows", () => {
    const env = costScoreEnvelope([
      { cost: 1, score: 40 },
      { cost: 1, score: 60 },
      { cost: 2, score: 55 },
      { cost: 3, score: 50 },
    ]);
    expect(new Set(env.map((p) => p.cost)).size).toBe(env.length);
    expect(costScoreEnvelope([{ cost: 1, score: 40 }])).toEqual([]);
    expect(
      costScoreEnvelope([
        { cost: null, score: 40 },
        { cost: 2, score: null },
      ]),
    ).toEqual([]);
  });

  test("tail is the per-bin expectation of the upper half, never the bin max", () => {
    // One bin over 1..10 (single bin count 1 would collapse), use 2 bins.
    const rows = [
      { cost: 1, score: 10 },
      { cost: 1.2, score: 20 },
      { cost: 1.5, score: 30 },
      { cost: 2, score: 40 },
      { cost: 5, score: 50 },
      { cost: 7, score: 60 },
      { cost: 9, score: 70 },
      { cost: 10, score: 80 },
    ];
    const tail = costScoreTail(rows, 2);
    expect(tail.length).toBe(2);
    // first bin: scores 10,20,30,40 -> top half 30,40 -> 35
    expect(tail[0].score).toBeCloseTo(35, 6);
    // second bin: 50,60,70,80 -> top half 70,80 -> 75
    expect(tail[1].score).toBeCloseTo(75, 6);
    for (let i = 0; i < tail.length; i++) expect(tail[i].cost).toBeGreaterThan(0);
  });

  test("tail skips bins without two scored points and refuses too little data", () => {
    expect(costScoreTail([{ cost: 1, score: 10 }])).toEqual([]);
    // two bins, the upper one holds a single point, so only the lower bin reports
    const tail = costScoreTail(
      [
        { cost: 1, score: 10 },
        { cost: 1.1, score: 20 },
        { cost: 1.2, score: 30 },
        { cost: 100, score: 95 },
      ],
      2,
    );
    expect(tail.length).toBe(1);
  });
});

describe("chart point-label modes (#1400 remainder)", () => {
  test("unknown and missing modes fall back to key, the historical default", () => {
    expect(resolveLabelMode(undefined)).toBe("key");
    expect(resolveLabelMode(null)).toBe("key");
    expect(resolveLabelMode("")).toBe("key");
    expect(resolveLabelMode("bogus")).toBe("key");
    expect(resolveLabelMode("key")).toBe("key");
    expect(resolveLabelMode("all")).toBe("all");
    expect(resolveLabelMode("none")).toBe("none");
  });

  test("key labels only frontier and selected points, like the charts always did", () => {
    expect(shouldLabelPoint("key", true, false)).toBe(true);
    expect(shouldLabelPoint("key", false, true)).toBe(true);
    expect(shouldLabelPoint("key", true, true)).toBe(true);
    expect(shouldLabelPoint("key", false, false)).toBe(false);
    // garbage mode resolves to key
    expect(shouldLabelPoint("bogus", false, false)).toBe(false);
    expect(shouldLabelPoint("bogus", true, false)).toBe(true);
  });

  test("all labels every point and none labels nothing", () => {
    expect(shouldLabelPoint("all", false, false)).toBe(true);
    expect(shouldLabelPoint("all", true, true)).toBe(true);
    expect(shouldLabelPoint("none", false, false)).toBe(false);
    expect(shouldLabelPoint("none", true, true)).toBe(false);
  });
});

describe("per-chart third-metric limits + magnification (#1400 remainder)", () => {
  const rows = [
    { key: "cheap", score: 80, cost: 0.5, time: 130 },
    { key: "leader", score: 95, cost: 1, time: 100 },
    { key: "luna", score: 90, cost: 1.25, time: 150 },
    { key: "unknown", score: 70, cost: null, time: null },
  ];

  test("resolveLimitMode keeps the three modes, defaults to unset", () => {
    expect(resolveLimitMode("atmost")).toBe("atmost");
    expect(resolveLimitMode("atleast")).toBe("atleast");
    expect(resolveLimitMode("unset")).toBe("unset");
    expect(resolveLimitMode("bogus")).toBe("unset");
    expect(resolveLimitMode(undefined)).toBe("unset");
  });

  test("passesChartLimit gates one value against a numeric threshold", () => {
    expect(passesChartLimit(0.5, "atmost", "1")).toBe(true);
    expect(passesChartLimit(1.25, "atmost", "1")).toBe(false);
    expect(passesChartLimit(1, "atmost", "1")).toBe(true);
    expect(passesChartLimit(150, "atleast", "100")).toBe(true);
    expect(passesChartLimit(90, "atleast", "100")).toBe(false);
    expect(passesChartLimit(999, "unset", "1")).toBe(true);
    expect(passesChartLimit(999, "atmost", "")).toBe(true);
    expect(passesChartLimit(999, "atmost", "abc")).toBe(true);
    expect(passesChartLimit(null, "atmost", "1")).toBe(false);
  });

  test("applyChartLimit filters rows on the chart's third metric", () => {
    const byCost = (p: (typeof rows)[number]) => p.cost;
    expect(applyChartLimit(rows, byCost, { mode: "atmost", value: "1" }).map((p) => p.key)).toEqual([
      "cheap",
      "leader",
    ]);
    expect(applyChartLimit(rows, byCost, { mode: "atleast", value: "1" }).map((p) => p.key)).toEqual([
      "leader",
      "luna",
    ]);
    expect(applyChartLimit(rows, byCost, { mode: "unset", value: "1" }).map((p) => p.key)).toEqual([
      "cheap",
      "leader",
      "luna",
      "unknown",
    ]);
    expect(applyChartLimit(rows, byCost, {}).map((p) => p.key)).toEqual(["cheap", "leader", "luna", "unknown"]);
  });

  test("capPointsPerBand keeps input order with at most N per band", () => {
    const bandOf = (p: (typeof rows)[number]) => (p.score >= 90 ? 1 : 0);
    expect(capPointsPerBand(rows, 1, bandOf).map((p) => p.key)).toEqual(["cheap", "leader"]);
    expect(capPointsPerBand(rows, 2, bandOf).map((p) => p.key)).toEqual(["cheap", "leader", "luna", "unknown"]);
    expect(capPointsPerBand(rows, "", bandOf).map((p) => p.key)).toEqual(["cheap", "leader", "luna", "unknown"]);
    expect(capPointsPerBand(rows, 0, bandOf).map((p) => p.key)).toEqual(["cheap", "leader", "luna", "unknown"]);
  });

  test("resolveMagnify + magnifyWidth: fit is the default, steps are 150/200", () => {
    expect(resolveMagnify("150")).toBe("150");
    expect(resolveMagnify("200")).toBe("200");
    expect(resolveMagnify("fit")).toBe("fit");
    expect(resolveMagnify("250")).toBe("fit");
    expect(resolveMagnify(undefined)).toBe("fit");
    expect(magnifyWidth("fit")).toBe("");
    expect(magnifyWidth("150")).toBe("150%");
    expect(magnifyWidth("200")).toBe("200%");
    expect(magnifyWidth("bogus")).toBe("");
  });
});

describe("provider-level selection/filtering (#9853 item 4)", () => {
  const rows = [
    { key: "a1", provider: "anthropic", providerName: "Anthropic" },
    { key: "o1", provider: "openai", providerName: "OpenAI" },
    { key: "a2", provider: "anthropic", providerName: "Anthropic" },
    { key: "x1", provider: "xai", providerName: null },
    { key: "np", provider: null, providerName: null },
  ];

  test("providerFacets dedupes, counts, falls back to the id, and sorts by display name", () => {
    expect(providerFacets(rows)).toEqual([
      { provider: "anthropic", providerName: "Anthropic", count: 2 },
      { provider: "openai", providerName: "OpenAI", count: 1 },
      { provider: "xai", providerName: "xai", count: 1 },
    ]);
    expect(providerFacets([])).toEqual([]);
  });

  test("filterByProviders: empty selection keeps every row (providerAny=false semantics)", () => {
    const all = ["a1", "o1", "a2", "x1", "np"];
    expect(filterByProviders(rows, []).map((p) => p.key)).toEqual(all);
    expect(filterByProviders(rows, null).map((p) => p.key)).toEqual(all);
    expect(filterByProviders(rows, {}).map((p) => p.key)).toEqual(all);
  });

  test("filterByProviders: array, Set, and S.providers map selections agree; provider-less rows hide while active", () => {
    const want = ["a1", "a2"];
    expect(filterByProviders(rows, ["anthropic"]).map((p) => p.key)).toEqual(want);
    expect(filterByProviders(rows, new Set(["anthropic"])).map((p) => p.key)).toEqual(want);
    expect(filterByProviders(rows, { anthropic: true, openai: false }).map((p) => p.key)).toEqual(want);
    expect(filterByProviders(rows, ["anthropic", "openai"]).map((p) => p.key)).toEqual(["a1", "o1", "a2"]);
  });
});

describe("per-band recommendation overrides (#1400 Tune this band)", () => {
  const R = {
    allow: 5,
    speedPriority: 85,
    priceAllow: 500,
    slowAllow: 2,
    altWindow: 2,
    diversity: "none",
    dominance: "none",
    perBand: 3,
    maxCost: "",
    maxSec: "",
  };
  // Two tiers over 70..100: tier 0 is [70, 85), tier 1 is [85, 100].
  const points = [
    { key: "low-cheap", score: 70, cost: 0.1, time: 400, creator: "A" },
    { key: "low-fast", score: 72, cost: 0.3, time: 100, creator: "B" },
    { key: "top", score: 100, cost: 0.2, time: 280, creator: "C" },
    { key: "near", score: 96, cost: 0.15, time: 300, creator: "D" },
  ];

  test("an empty or absent override inherits every global setting", () => {
    const base = computeRecommendations(points, R, 2, "Intelligence");
    const same = computeRecommendations(points, R, 2, "Intelligence", { "0": { allow: "", maxCost: null } });
    expect(same.bands.map((b) => b.picks.map((r) => r.p.key))).toEqual(
      base.bands.map((b) => b.picks.map((r) => r.p.key)),
    );
    expect(same.bands.every((b) => b.overridden.length === 0)).toBe(true);
    expect(same.bands.map((b) => b.tier)).toEqual([0, 1]);
  });

  test("an override changes only its own tier", () => {
    const tuned = computeRecommendations(points, R, 2, "Intelligence", { "1": { allow: 1 } });
    const top = tuned.bands.find((b) => b.tier === 1);
    const low = tuned.bands.find((b) => b.tier === 0);
    // allow 1 drops "near" (96 < 100 - 1) from the top tier only.
    expect(top?.decision.near).toBe("Below near-top score floor");
    expect(top?.floor).toBe(99);
    expect(top?.overridden).toEqual(["allow"]);
    expect(low?.overridden).toEqual([]);
    expect(low?.picks.map((r) => r.p.key)).toEqual(["low-fast"]);
    expect(low?.decision["low-cheap"]).toBe("Slower than relative speed limit");
  });

  test("a band-local absolute limit applies, and none lifts the global one in that band only", () => {
    const capped = computeRecommendations(points, R, 2, "Intelligence", { "0": { maxCost: "0.2" } });
    expect(capped.bands.find((b) => b.tier === 0)?.decision["low-fast"]).toBe("Above the absolute price limit");
    expect(capped.bands.find((b) => b.tier === 1)?.decision.top).toBe("Recommended");

    const globalCap = { ...R, maxCost: 0.18 };
    const lifted = computeRecommendations(points, globalCap, 2, "Intelligence", { "1": { maxCost: "none" } });
    expect(lifted.bands.find((b) => b.tier === 1)?.decision.top).toBe("Recommended");
    expect(lifted.bands.find((b) => b.tier === 0)?.decision["low-fast"]).toBe("Above the absolute price limit");
  });

  test("per-band cap and unreadable values", () => {
    const one = computeRecommendations(points, R, 2, "Intelligence", { "1": { perBand: "1" } });
    expect(one.bands.find((b) => b.tier === 1)?.picks.map((r) => r.p.key)).toEqual(["top"]);
    expect(one.bands.find((b) => b.tier === 1)?.decision.near).toBe("Not selected — band cap reached");
    const twoTop = computeRecommendations(points, R, 2, "Intelligence");
    expect(twoTop.bands.find((b) => b.tier === 1)?.picks).toHaveLength(2);
    const bad = bandSettings(
      R,
      { "0": { allow: "lots", priceAllow: -5, speedPriority: "none", diversity: "lab", bogus: 1 } },
      0,
    );
    expect(bad.overridden).toEqual(["diversity"]);
    expect(bad.settings.allow).toBe(5);
    expect(bad.settings.priceAllow).toBe(500);
    expect(bad.settings.speedPriority).toBe(85);
    expect(bad.settings).not.toHaveProperty("bogus");
    // The global settings object is never mutated.
    expect(R.diversity).toBe("none");
  });

  test("inherited keys from the prototype are not overrides", () => {
    const proto = Object.create({ "0": { allow: 0 } });
    expect(bandSettings(R, proto, 0).overridden).toEqual([]);
  });
});
