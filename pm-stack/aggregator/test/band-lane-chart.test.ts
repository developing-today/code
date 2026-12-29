// Behavioural tests for the Cost Explorer band lane charts (#8600).
//
// aa.test.ts historically pinned the lane chart only by asserting the
// emitted page CONTAINS the renderer's source strings — the renderer
// never executed against data anywhere. Here the real emitted
// explorer script is taken from renderAa's page, the renderer's own
// function definitions are extracted from it verbatim (no copies),
// and bandLaneChart runs against known band data with assertions on
// the SVG it produces.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { renderAa } from "../src/render.ts";
import { FIXTURE_AA } from "../src/sources/fixtures.ts";
import type { Provenance } from "../src/model.ts";

const PROV: Provenance = {
  board: "x",
  roadmap: "x",
  items: "x",
  comments: "x",
  quota: "x",
  usage: "x",
  attention: "x",
  orchestration: "x",
  dns: "x",
  registry: "x",
  aa: "fixtures",
};

/** The emitted explorer script body that defines bandLaneChart. */
function explorerScript(): string {
  const html = renderAa(FIXTURE_AA, PROV);
  const scripts = [...html.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
  const body = scripts.find((b) => b.includes("function bandLaneChart"));
  if (!body) throw new Error("emitted page has no script defining bandLaneChart");
  return body;
}

/** Slice [startMarker, endMarker) out of the emitted script; both must exist. */
function sliceFn(script: string, startMarker: string, endMarker: string): string {
  const a = script.indexOf(startMarker);
  const b = script.indexOf(endMarker);
  if (a < 0 || b < 0 || b <= a) throw new Error(`cannot extract ${startMarker} .. ${endMarker}`);
  return script.slice(a, b);
}

type BandPoint = {
  key: string;
  family: string;
  effort?: string;
  cost?: number | null;
  score?: number | null;
  time?: number | null;
};
type Band = { label: string; ariaLabel?: string; members: BandPoint[]; choices: BandPoint[]; leader?: BandPoint };
type BandLaneChart = (
  title: string,
  metric: string,
  axisLabel: string,
  bands: Band[],
  preserveEmptyLanes?: boolean,
) => string;

function loadBandLaneChart(): BandLaneChart {
  const script = explorerScript();
  const helpers = sliceFn(script, "function esc(s)", "function fmtCtx(");
  const labels = sliceFn(script, "var ESHORT", "var goCapByName");
  const chart = sliceFn(script, "function bandLaneChart(", "function bandGroup(");
  // famColor is populated from the page's point data at runtime; the
  // chart falls back to a default fill for unmapped families, and the
  // assertions below pin geometry/styling roles, not palette values.
  const factory = new Function(
    `"use strict";\nvar famColor = {};\n${labels}\n${helpers}\n${chart}\nreturn bandLaneChart;`,
  );
  return factory() as BandLaneChart;
}

const bandLaneChart = loadBandLaneChart();

const pt = (key: string, cost: number | null): BandPoint => ({ key, family: "Fam" + key, effort: "low", cost });

function circles(svg: string): string[] {
  return [...svg.matchAll(/<circle class="xpt"[^>]*>/g)].map((m) => m[0]);
}

describe("bandLaneChart behavioural (#8600)", () => {
  test("axis range comes from members; plotted points come from choices", () => {
    const bands: Band[] = [
      {
        label: "Band A",
        // m3 is a member only: it must stretch the axis to $500 but
        // must NOT be plotted.
        members: [pt("m1", 0.5), pt("m2", 5), pt("m3", 500)],
        choices: [pt("cheap", 0.5), pt("mid", 5)],
      },
    ];
    const svg = bandLaneChart("T", "cost", "USD / task (lower is cheaper)", bands);
    expect(svg).toContain('class="xpl-band-lanes"');
    expect(svg).toContain("(log scale)");
    // Two choices plotted, not three members.
    expect(circles(svg)).toHaveLength(2);
    // The axis reaches the member-only maximum: the last tick is $500.
    expect(svg).toContain(">$500.00<");
    // Log geometry: values 0.5 / 5 / 500 are log-spaced 0 / 1/3 / 1 of
    // the 512-wide plot starting at x=232.
    expect(svg).toContain('cx="232.0"'); // cheap at lo
    expect(svg).toContain('cx="402.7"'); // mid at 232 + 512/3
    // Lane geometry (the pointY-vs-cy regression the old string
    // assertions guarded): lane 0 centre is cy=43, point jitter is
    // ((pi % 5) - 2) * 2.5, so the points land at 38.0 and 40.5.
    expect(svg).toContain('cy="38.0"');
    expect(svg).toContain('cy="40.5"');
  });

  test("the band leader is styled as leader; other choices as near-leaders", () => {
    const bands: Band[] = [
      { label: "Band A", members: [pt("cheap", 0.5), pt("mid", 5)], choices: [pt("cheap", 0.5), pt("mid", 5)] },
    ];
    const svg = bandLaneChart("T", "cost", "USD / task", bands);
    const [leader, other] = circles(svg);
    // No explicit band.leader: choices[0] leads.
    expect(leader).toContain('r="5"');
    expect(leader).toContain('stroke="#fff"');
    expect(leader).toContain('fill-opacity="0.95"');
    expect(other).toContain('r="3.8"');
    expect(other).toContain('fill-opacity="0.65"');
    expect(svg).toContain("— band leader");
    expect(svg).toContain("— near-leader");
    // An explicit leader by key wins over position.
    const flipped: Band[] = [
      {
        label: "Band A",
        members: [pt("cheap", 0.5), pt("mid", 5)],
        choices: [pt("cheap", 0.5), pt("mid", 5)],
        leader: pt("mid", 5),
      },
    ];
    const svg2 = bandLaneChart("T", "cost", "USD / task", flipped);
    const [first, second] = circles(svg2);
    expect(first).toContain('r="3.8"');
    expect(second).toContain('r="5"');
  });

  test("Group 6 keeps speed and tier identity when lanes are empty", () => {
    const fullFastLabel = "Fastest available (100th percentile) · Tier 1 · ≥ $0.01 · ≤ $0.10";
    const fullMidLabel = "At least 75th percentile · Tier 2 · > $0.10 · ≤ $1.00";
    const svg = bandLaneChart(
      "Lowest price",
      "cost",
      "USD / task",
      [
        {
          label: "Fastest (100th) · Tier 1",
          ariaLabel: fullFastLabel,
          members: [pt("fast-tier-1", 0.05)],
          choices: [pt("fast-tier-1", 0.05)],
        },
        {
          label: "Fastest (100th) · Tier 2",
          ariaLabel: "Fastest available (100th percentile) · Tier 2 · > $0.10 · ≤ $1.00",
          members: [],
          choices: [],
        },
        {
          label: "≥ 75th percentile · Tier 2",
          ariaLabel: fullMidLabel,
          members: [pt("mid-tier-2", 0.5)],
          choices: [pt("mid-tier-2", 0.5)],
        },
      ],
      true,
    );

    expect(svg.match(/class="xpl-band-lane-label"/g)).toHaveLength(3);
    expect(svg).toContain("Fastest (100th) · Tier 1");
    expect(svg).toContain("Fastest (100th) · Tier 2");
    expect(svg).toContain("≥ 75th percentile · Tier 2");
    expect(svg).toContain(`aria-label="${fullFastLabel}"`);
    expect(svg).toContain(`<title>${fullFastLabel}</title>`);
    expect(svg).toContain(`aria-label="Select ${fullFastLabel} — Famfast-tier-1 low — USD / task $0.050"`);
    expect(svg).toContain('<div class="xpl-band-lane-wrap chart">');
  });

  test("the rendered explorer supplies every Group 6 cell to the preserved-lane chart", () => {
    const script = explorerScript();
    expect(script).toContain('laneLabel: q === 100 ? "Fastest (100th)" : "≥ " + q + "th percentile"');
    expect(script).toContain('label: target.laneLabel + " · Tier " + (ci + 1)');
    expect(script).toContain('ariaLabel: target.label + " · " + cell.label');
    expect(script).toContain("g6Lanes, true");
  });

  test("lane card surface keeps its labels and white leader ring readable in both themes", () => {
    const svg = bandLaneChart("T", "cost", "USD / task", [
      { label: "Tier 1", members: [pt("leader", 1)], choices: [pt("leader", 1)] },
    ]);
    const css = readFileSync(new URL("../src/ui.css", import.meta.url), "utf8");

    expect(svg).toContain('<div class="xpl-band-lane-wrap chart">');
    expect(circles(svg)[0]).toContain('stroke="#fff"');
    expect(css).toMatch(/\.chart\s*\{[^}]*background:\s*#0d1117/s);
    expect(css).toMatch(/html\[data-theme="light"\]\s+\.chart\s*\{[^}]*background:\s*#0d1117/s);
  });

  test("lo === hi widens: a single cost value lands at the log centre", () => {
    const bands: Band[] = [{ label: "Solo", members: [pt("only", 10)], choices: [pt("only", 10)] }];
    const svg = bandLaneChart("T", "cost", "USD / task", bands);
    // Widened to [10/1.4, 10*1.4]; log-midpoint is 10 itself, which is
    // the plot centre: 232 + 512/2 = 488.
    expect(svg).toContain('cx="488.0"');
    expect(circles(svg)).toHaveLength(1);
  });

  test("lo === hi widens for score too, on the linear scale", () => {
    const p: BandPoint = { key: "s1", family: "Fams1", effort: "low", score: 80 };
    const svg = bandLaneChart("T", "score", "Score", [{ label: "Solo", members: [p], choices: [p] }]);
    expect(svg).toContain("(linear scale)");
    // Widened to [79, 81]; 80 is the centre.
    expect(svg).toContain('cx="488.0"');
  });

  test("no usable member values renders nothing", () => {
    const bands: Band[] = [{ label: "Empty", members: [pt("a", null)], choices: [pt("a", null)] }];
    expect(bandLaneChart("T", "cost", "USD / task", bands)).toBe("");
    // Bands without choices are dropped before the axis is computed.
    const noChoices: Band[] = [{ label: "Empty", members: [pt("a", 3)], choices: [] }];
    expect(bandLaneChart("T", "cost", "USD / task", noChoices)).toBe("");
  });
});

type Centre = { key: string; cx: number; cy: number };
type NearestBandPickKey = (centres: Centre[], clickX: number, clickY: number) => string | null;

function loadNearestBandPickKey(): NearestBandPickKey {
  const script = explorerScript();
  const helper = sliceFn(script, "function nearestBandPickKey(", "function bandLaneChart(");
  const factory = new Function(`"use strict";\n${helper}\nreturn nearestBandPickKey;`);
  return factory() as NearestBandPickKey;
}

const nearestBandPickKey = loadNearestBandPickKey();

/** Point centres from the chart's own emitted SVG, in paint order. */
function hitCentres(svg: string): Centre[] {
  const re =
    /data-pick="([^"]+)"[^>]*><circle class="xpt-hit" cx="([\d.]+)" cy="([\d.]+)" r="40"\/><circle class="xpt" cx="([\d.]+)" cy="([\d.]+)"/g;
  return [...svg.matchAll(re)].map((m) => ({ key: m[1], cx: Number(m[4]), cy: Number(m[5]) }));
}

describe("bandLaneChart click resolution (#18384)", () => {
  // Two choices in one lane ~20 units apart (their r=40 hit circles
  // cover each other's centres) and a third in the lane below at the
  // same x (30 units away — also inside the r=40 circle). Under the
  // old painted-on-top resolution, clicking nearA's dot could select
  // nearB or belowA; nearest-centre resolution must select the point
  // whose dot was clicked, every time.
  const bands: Band[] = [
    {
      label: "Lane 0",
      members: [pt("stretch-lo", 0.5), pt("nearA", 5), pt("nearB", 6.5), pt("stretch-hi", 500)],
      choices: [pt("nearA", 5), pt("nearB", 6.5)],
    },
    {
      label: "Lane 1",
      members: [pt("stretch-lo", 0.5), pt("belowA", 5), pt("stretch-hi", 500)],
      choices: [pt("belowA", 5)],
    },
  ];
  const svg = bandLaneChart("T", "cost", "USD / task", bands);
  const centres = hitCentres(svg);

  test("the fixture really has overlapping hit circles", () => {
    expect(centres.map((c) => c.key)).toEqual(["nearA", "nearB", "belowA"]);
    const [a, b, below] = centres;
    const dist = (p: Centre, q: Centre) => Math.hypot(p.cx - q.cx, p.cy - q.cy);
    // Each centre lies inside the other points' r=40 hit circles.
    expect(dist(a, b)).toBeLessThan(40);
    expect(dist(a, below)).toBeLessThan(40);
    // The large touch target is kept.
    expect(svg).toContain('r="40"');
  });

  test("clicking each point's visible dot selects that point", () => {
    for (const c of centres) {
      expect(nearestBandPickKey(centres, c.cx, c.cy)).toBe(c.key);
    }
  });

  test("clicks between two points resolve to the nearer centre", () => {
    const [a, b] = centres;
    expect(nearestBandPickKey(centres, a.cx + (b.cx - a.cx) * 0.25, a.cy)).toBe("nearA");
    expect(nearestBandPickKey(centres, a.cx + (b.cx - a.cx) * 0.75, a.cy)).toBe("nearB");
    expect(nearestBandPickKey([], 0, 0)).toBeNull();
  });

  test("the click handler in the emitted page uses nearest-centre resolution", () => {
    const script = explorerScript();
    expect(script).toContain("nearestBandPickKey(centres, loc.x, loc.y)");
    expect(script).toContain('svg.querySelectorAll("g.xpt-control")');
  });
});
