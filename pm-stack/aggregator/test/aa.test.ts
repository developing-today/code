// AA cost explorer: the collector's pure pieces (Test_Runs mapping,
// opencode-config coverage inputs, name matching, payload assembly,
// feed-section shape), the page manifest entry, and the fixture
// render + HTTP routes. Follows test/slice3.test.ts / program.test.ts.
import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { spawn, type Subprocess } from "bun";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  AA_GO_CAPS,
  aaAbsent,
  aaCaiPoints,
  aaCatalogFromConfig,
  aaPoints,
  caiFamily,
  num,
  aaApplyPriceOverlay,
  aaSectionFromPayload,
  computeAaCoverage,
  effortRank,
  isAaSection,
  normalizeModelName,
  parseOpencodeCoverageInputs,
  stripJsonComments,
  summarizeAa,
  testRunsFromSheetRows,
  type AaRawPayload,
} from "../src/aa.ts";
import { toggleCompareSelection } from "../src/assets/aa-explorer-computations.js";
import { PAGES } from "../src/pages.ts";
import { renderAa } from "../src/render.ts";
import { FIXTURE_AA, fixtureSource } from "../src/sources/fixtures.ts";
import { aaCollectionOutcome, aaLastGoodFallback } from "../scripts/collect-fleet-feed.ts";
import type { AaCaiRow, AaPrice, AaRanking, AaSection, AaTestRun, Provenance, ProvenanceDetail } from "../src/model.ts";

describe("AA collector stale outcome (#24722)", () => {
  test("keeps last-good payload, marks stale, and sanitizes the failed refresh reason", () => {
    const fallback = aaLastGoodFallback(FIXTURE_AA, "Turso refresh failed token=secret-value", "2026-12-12T12:00:00Z");
    expect(fallback).toEqual({
      ...FIXTURE_AA,
      stale: true,
      staleReason: "Turso refresh failed token=[redacted]",
    });
    expect(aaCollectionOutcome(fallback)).toEqual({ status: "error", error: "Turso refresh failed token=[redacted]" });
  });

  test("fresh and absent sections keep their collection outcomes", () => {
    expect(aaCollectionOutcome(FIXTURE_AA)).toEqual({ status: "ok" });
    expect(aaCollectionOutcome(aaLastGoodFallback(null, "refresh failed", "2026-12-12T12:00:00Z"))).toEqual({
      status: "error",
      error: "refresh failed",
    });
  });
});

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

function aaProvenanceDetail(ageMs?: number, state: ProvenanceDetail["aa"]["state"] = "live"): ProvenanceDetail {
  const fixtures = { text: "fixtures", state: "fixtures" as const };
  return {
    board: fixtures,
    roadmap: fixtures,
    items: fixtures,
    comments: fixtures,
    quota: fixtures,
    usage: fixtures,
    attention: fixtures,
    orchestration: fixtures,
    dns: fixtures,
    registry: fixtures,
    aa: { text: "live (fleet feed)", state, ...(ageMs === undefined ? {} : { ageMs }) },
  };
}

describe("stripJsonComments", () => {
  test("removes // and /* */ comments but keeps URLs inside strings", () => {
    const out = stripJsonComments(`{ "npm": "@ai-sdk/openai-compatible", // provider pkg
      "options": { "baseURL": "https://api.example.com/v1" }, /* block */
      "note": "a // b" }`);
    const parsed = JSON.parse(out) as { options: { baseURL: string }; note: string };
    expect(parsed.options.baseURL).toBe("https://api.example.com/v1");
    expect(parsed.note).toBe("a // b");
  });
});

// A snippet shaped like the repo config: JSONC comments, a nested
// route (scout wraps speed), an object target with a variant remap,
// and an instanceOf alias provider with no inline models.
const CONFIG_SNIPPET = `{
  // comment about the config
  "provider": {
    "openai": { "models": { "gpt-6-luna": {}, "gpt-6.1-sol": {} } },
    "commandcode": { "models": { "reflection/beam:free": {}, "deepseek/deepseek-v4-pro": {} } },
    "opencode-go.drewrypope": { "instanceOf": "opencode-go" },
  },
  "experimental": {
    "model_routes": {
      "speed": { "targets": ["openai/gpt-6-luna#max"] },
      "scout": { "targets": ["opencode-route/speed", { "model": "deepseek/deepseek-v4-flash#low", "variants": { "xhigh": "max" } }] },
    },
  },
}`;

describe("opencode coverage inputs", () => {
  test("catalog = model ids (sans instanceOf aliases); pooled expands nested routes and strips #pins", () => {
    const inputs = parseOpencodeCoverageInputs(CONFIG_SNIPPET);
    expect(inputs).not.toBeNull();
    expect(inputs!.catalog).toContain("openai/gpt-6-luna");
    expect(inputs!.catalog).toContain("commandcode/reflection/beam:free");
    expect(inputs!.catalog.some((id) => id.startsWith("opencode-go.drewrypope"))).toBe(false);
    expect(inputs!.pooled).toContain("openai/gpt-6-luna");
    expect(inputs!.pooled).toContain("deepseek/deepseek-v4-flash");
    expect(inputs!.pooled.some((id) => id.includes("#"))).toBe(false);
  });

  test("null on unparseable config", () => {
    expect(parseOpencodeCoverageInputs("{ not json")).toBeNull();
  });
});

describe("Test_Runs mapping", () => {
  // Header order deliberately shuffled vs the real sheet: mapping
  // must key off the header row, not positions.
  const rows = [
    {
      rowIndex: 1,
      cells: [
        "time_per_task_seconds",
        "test_run_key",
        "raw_score",
        "ttft_seconds",
        "snapshot_date",
        "model_variant_key",
        "cost_per_task_usd",
        "first_answer_seconds",
        "e2e_500_seconds",
        "output_speed_tps",
      ],
    },
    {
      rowIndex: 2,
      cells: [
        "407.3",
        "openai|luna|k",
        38,
        "93.76",
        "2026-09-28",
        "openai|gpt-6-luna|max",
        "0.07",
        "93.76",
        "97.71",
        "145",
      ],
    },
    {
      rowIndex: 3,
      cells: ["", "deepseek|flash|k", "", "", "2026-09-28", "deepseek|v4.1-flash|max", "0.49", "", "", "231.2"],
    },
    { rowIndex: 4, cells: ["123", "", "", "", "", "", "", "", "", ""] }, // no key -> dropped
  ];
  test("maps by header; empty cells become null (never invented)", () => {
    const runs = testRunsFromSheetRows(rows);
    expect(runs.length).toBe(2);
    const luna = runs.find((r) => r.testRunKey === "openai|luna|k")!;
    const flash = runs.find((r) => r.testRunKey === "deepseek|flash|k")!;
    expect(luna.ttftSeconds).toBe(93.76);
    expect(luna.e2e500Seconds).toBe(97.71);
    expect(luna.timePerTaskSeconds).toBe(407.3);
    expect(luna.intelligence).toBe(38);
    expect(flash.ttftSeconds).toBeNull();
    expect(flash.timePerTaskSeconds).toBeNull();
    expect(flash.costPerTaskUsd).toBe(0.49);
  });
});

describe("coverage name matching", () => {
  test("OpenCode Go cap keys are normalized fixed points", () => {
    for (const key of Object.keys(AA_GO_CAPS)) {
      expect(normalizeModelName(key)).toBe(key);
    }
  });

  test("normalization keeps point versions distinct (GPT-6 vs GPT-6.1)", () => {
    expect(normalizeModelName("GPT-6 Sol")).toBe("gpt 6 sol");
    expect(normalizeModelName("gpt-6.1-sol")).toBe("gpt 6 1 sol");
    expect(normalizeModelName("GPT-6 Sol")).not.toBe(normalizeModelName("gpt-6.1-sol"));
  });

  test("Beam: catalogued, unmeasured, unpooled — lands in the unmeasured list, not the measured one", () => {
    const cov = computeAaCoverage(["GPT-6 Luna", "Kimi K3", "DeepSeek V4 Pro 0813"], {
      catalog: ["openai/gpt-6-luna", "commandcode/reflection/beam:free", "commandcode/deepseek/deepseek-v4-pro"],
      pooled: ["openai/gpt-6-luna"],
    });
    expect(cov.measuredNotPooled).toContain("Kimi K3");
    expect(cov.measuredNotPooled).toContain("DeepSeek V4 Pro 0813"); // via the 0813 alias
    expect(cov.measuredNotPooled).not.toContain("GPT-6 Luna"); // pooled
    expect(cov.catalogNotPooledMeasured).toContain("DeepSeek V4 Pro 0813");
    expect(cov.catalogNotPooledMeasured).not.toContain("Kimi K3");
    expect(cov.measuredNotInCatalog).toContain("Kimi K3");
    expect(cov.catalogNotPooledUnmeasured).toContain("commandcode/reflection/beam:free");
  });
});

function rawPayload(): AaRawPayload {
  return {
    batch: "8152e746-4805-4a11-9664-317b44ca9f1b",
    sources: [
      {
        name: "model_value_data.csv",
        kind: "drive-csv",
        importedAt: "2026-10-26T13:16:45Z",
        driveModifiedAt: "2026-10-19T06:55:29Z",
      },
    ],
    rankings: [
      {
        rowIndex: "3",
        testRunKey: "openai|luna|k",
        modelVariantKey: "openai|gpt-6-luna|max",
        family: "GPT-6 Luna",
        creator: "OpenAI",
        effort: "max",
        benchmarkVersionKey: "aa-v4.3.2",
        rawScore: "38",
        adjustedScore: "38",
        costTask: "0.07",
        timeTaskSec: "407.3",
        speedTps: "145",
        qualStatus: "Contender",
        availability: "yes",
        eligible: true,
        intelEffPerUsd: "28.57",
        usdPerUsableUnit: "0.035",
        pointsPerDollar: "542.9",
        pointsPerSecond: "0.093",
        balancedValue: "0.41",
        smartValue: "0.44",
        speedValue: "0.31",
        rankBalanced: "24",
        rankSmart: "22",
        rankSpeed: "31",
        rankIntelligence: "30",
        rankLowCost: "4",
      },
    ],
    thresholds: [
      {
        testRunKey: "openai|luna|k",
        target: "30",
        usable: true,
        levelledScore: "38",
        costTask: "0.07",
        timeMin: "6.79",
        usdPerUsablePoint: "0.009",
      },
      {
        testRunKey: "openai|luna|k",
        target: "40",
        usable: false,
        levelledScore: "38",
        costTask: "0.07",
        timeMin: "6.79",
        usdPerUsablePoint: null,
      },
    ],
    configs: [
      {
        modelName: "GPT-6 Luna",
        benchmark: "AA Intelligence Index",
        effort: "Reasoning, Max Effort",
        intelligence: "38",
        costPerTaskUsd: "0.07",
        speedTps: "145.2",
      },
    ],
    testRunRows: [
      { rowIndex: 1, cells: ["test_run_key", "ttft_seconds"] },
      { rowIndex: 2, cells: ["openai|luna|k", "93.76"] },
    ],
  };
}

describe("payload assembly + section shape", () => {
  test("string numerics from the Management API are coerced; coverage computed when config parses", () => {
    const section = aaSectionFromPayload(rawPayload(), CONFIG_SNIPPET, "2026-10-26T18:05:00Z");
    expect(section).not.toBeNull();
    expect(section!.status).toBe("ok");
    expect(section!.rankings[0].costTask).toBe(0.07);
    expect(section!.rankings[0].rankBalanced).toBe(24);
    expect(section!.testRuns[0].ttftSeconds).toBe(93.76);
    expect(section!.coverage?.catalogNotPooledUnmeasured).toContain("commandcode/reflection/beam:free");
    expect(section!.coverage?.measuredNotPooled).toEqual([]); // Luna is pooled in the snippet
    expect(isAaSection(section)).toBe(true);
  });

  test("the same config read also builds the Model Explorer catalog", () => {
    const section = aaSectionFromPayload(rawPayload(), CONFIG_SNIPPET, "2026-10-26T18:05:00Z");
    const catalog = section!.catalog;
    expect(catalog).toBeDefined();
    const luna = catalog!.find((e) => e.id === "openai/gpt-6-luna")!;
    expect(luna.routes).toEqual(["scout", "speed"]); // nested route expanded, #pin stripped
    expect(luna.aaScore).toBe(38); // matched to the payload's config row
    expect(luna.aaCostPerTask).toBe(0.07);
    const beam = catalog!.find((e) => e.id === "commandcode/reflection/beam:free")!;
    expect(beam.routes).toEqual([]);
    expect(beam.aaScore).toBeNull();
    expect(beam.plan).toBe("Command Code GOAT");
    expect(beam.multiplier).toBe(7);
  });

  test("unparseable config omits the catalog with the coverage", () => {
    const section = aaSectionFromPayload(rawPayload(), "{ nope", "2026-10-26T18:05:00Z");
    expect(section?.catalog).toBeUndefined();
  });

  test("unparseable config omits coverage but keeps the section", () => {
    const section = aaSectionFromPayload(rawPayload(), "{ nope", "2026-10-26T18:05:00Z");
    expect(section?.status).toBe("ok");
    expect(section?.coverage).toBeUndefined();
    expect(isAaSection(section)).toBe(true);
  });

  test("isAaSection accepts the absent form, rejects junk", () => {
    expect(isAaSection(aaAbsent("Turso unreachable", "2026-10-26T18:05:00Z"))).toBe(true);
    expect(isAaSection(null)).toBe(false);
    expect(isAaSection({ status: "ok" })).toBe(false);
    expect(isAaSection({ status: "absent", reason: 42 })).toBe(false);
    expect(isAaSection({ generatedAt: "x", batch: "y", rankings: [] })).toBe(false);
  });

  test("isAaSection rejects the absent form with impossible generatedAt dates (#3441)", () => {
    expect(isAaSection(aaAbsent("Turso unreachable", "2026-10-26T18:05:00Z"))).toBe(true);
    for (const generatedAt of ["2026-02-30T00:00:00Z", "2026-02-29T00:00:00Z", "2026-04-31T00:00:00Z"]) {
      expect(isAaSection(aaAbsent("Turso unreachable", generatedAt))).toBe(false);
    }
  });

  test("summarizeAa: usable-up-to + snapshot vintage", () => {
    const summary = summarizeAa(FIXTURE_AA);
    const lunaKey = FIXTURE_AA.testRuns[0].testRunKey;
    expect(summary.usableUpTo.get(lunaKey)).toBe(30);
    expect(summary.snapshotVintage).toEqual({ min: "2026-09-28", max: "2026-09-28" });
  });
});

describe("explorer points (charts + perspectives)", () => {
  // A dominates B on score+cost+time; C is cheapest but slow — on the
  // cost frontier, off the time frontier, beaten by nobody on all
  // three axes at once (A costs more). The reference design's exact
  // semantics, in data form.
  type FixtureRow = { family: string; score: number | null; cost: number | null; time: number | null };

  function sectionWith(rows: FixtureRow[]): AaSection {
    const rankings: AaRanking[] = rows.map((r, i) => ({
      rowIndex: i,
      testRunKey: `k${i}`,
      modelVariantKey: `k${i}`,
      family: r.family,
      creator: "Test",
      effort: "max",
      benchmarkVersionKey: "aa-v4.3.2",
      rawScore: r.score,
      adjustedScore: r.score,
      costTask: r.cost,
      timeTaskSec: r.time,
      speedTps: 100,
      qualStatus: null,
      availability: "yes",
      eligible: true,
      intelEffPerUsd: null,
      usdPerUsableUnit: null,
      pointsPerDollar: null,
      pointsPerSecond: null,
      balancedValue: null,
      smartValue: null,
      speedValue: null,
      rankBalanced: null,
      rankSmart: null,
      rankSpeed: null,
      rankIntelligence: null,
      rankLowCost: null,
    }));
    return {
      status: "ok" as const,
      generatedAt: "2026-10-26T18:05:00Z",
      batch: "b",
      sources: [],
      rankings,
      thresholds: [],
      configs: [],
      testRuns: rows.map(
        (r, i): AaTestRun => ({
          testRunKey: `k${i}`,
          modelVariantKey: `k${i}`,
          snapshotDate: "2026-09-28",
          intelligence: r.score,
          costPerTaskUsd: r.cost,
          outputSpeedTps: 100,
          ttftSeconds: 5,
          firstAnswerSeconds: null,
          e2e500Seconds: null,
          timePerTaskSeconds: r.time,
        }),
      ),
    };
  }

  test("join carries TTFT from Test_Runs and derives per-dollar / per-second", () => {
    const pts = aaPoints(
      sectionWith([
        { family: "A", score: 50, cost: 1, time: 100 },
        { family: "B", score: 40, cost: 2, time: 200 },
        { family: "C", score: 40, cost: 0.5, time: 300 },
      ]),
    );
    const [a, b, c] = pts;
    expect(a.ttft).toBe(5);
    expect(a.scorePerDollar).toBe(50);
    expect(a.scorePerSecond).toBe(0.5);
    expect(b.beatenBy).toEqual(["A max"]); // dominated on all three axes
    expect(a.beatenBy).toEqual([]);
    expect(c.beatenBy).toEqual([]); // A is smarter+faster but costs more
    expect(a.frontierCost && a.frontierTime && a.frontierCostTime).toBe(true);
    expect(b.frontierCost || b.frontierTime || b.frontierCostTime).toBe(false);
    expect(c.frontierCost).toBe(true); // cheapest at its score
    expect(c.frontierTime).toBe(false); // A is faster AND smarter
    expect(c.frontierCostTime).toBe(true); // nothing is cheaper AND faster
  });

  test("a point without a measured time is on no frontier and beaten by nobody", () => {
    const s = sectionWith([{ family: "A", score: 50, cost: 1, time: 100 }]);
    s.rankings.push({
      ...s.rankings[0],
      rowIndex: 9,
      testRunKey: "k9",
      modelVariantKey: "k9",
      family: "Ghost",
      timeTaskSec: null,
    });
    s.testRuns.push({ ...s.testRuns[0], testRunKey: "k9", modelVariantKey: "k9", timePerTaskSeconds: null });
    const ghost = aaPoints(s).find((p) => p.family === "Ghost")!;
    expect(ghost.time).toBeNull();
    expect(ghost.frontierCost).toBe(true); // cost×score needs no time
    expect(ghost.frontierTime).toBe(false);
    expect(ghost.frontierCostTime).toBe(false);
    expect(ghost.beatenBy).toEqual([]);
  });

  test("Pareto sweep preserves equal-coordinate duplicates and same-axis domination", () => {
    const pts = aaPoints(
      sectionWith([
        { family: "higher-y", score: 50, cost: 1, time: 5 },
        { family: "same-x-min", score: 50, cost: 1, time: 3 },
        { family: "duplicate", score: 50, cost: 1, time: 3 },
        { family: "same-y-later-x", score: 50, cost: 2, time: 3 },
        { family: "dominated", score: 50, cost: 2, time: 4 },
        { family: "lower-y", score: 50, cost: 3, time: 2 },
      ]),
    );
    expect(pts.filter((p) => p.frontierCostTime).map((p) => p.family)).toEqual(["same-x-min", "duplicate", "lower-y"]);
  });

  test("AA and CAI Pareto flags match the all-pairs dominance oracle under generated inputs", () => {
    // Independent model: a point is dominated iff another point is no
    // worse on either axis and strictly better on at least one axis.
    type Pair = readonly [number | null, number | null];
    const nonDominated = (pairs: Pair[], i: number): boolean => {
      const [x, y] = pairs[i];
      if (x === null || y === null) return false;
      return !pairs.some(([a, b]) => a !== null && b !== null && a <= x && b <= y && (a < x || b < y));
    };

    let state = 0x50415245; // fixed seed; a failure names its generated case
    const draw = (limit: number): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return Math.floor((state / 2 ** 32) * limit);
    };
    // A small domain makes ties common. Non-finite numbers exercise the
    // pure projection APIs directly (feed decoding normalizes them to null).
    const values = [null, -0, 0, 1, 2, 3, 5, 8, NaN, -Infinity, Infinity];
    const value = () => values[draw(values.length)];
    const negated = (n: number | null) => (n === null ? null : -n);

    for (let sample = 0; sample < 2_048; sample++) {
      const rows: FixtureRow[] = Array.from({ length: draw(24) }, (_, i) => ({
        family: `row-${i}`,
        score: value(),
        cost: value(),
        time: value(),
      }));
      for (let i = rows.length - 1; i > 0; i--) {
        const j = draw(i + 1);
        [rows[i], rows[j]] = [rows[j], rows[i]];
      }

      const costScore = rows.map((r): Pair => [r.cost, negated(r.score)]);
      const timeScore = rows.map((r): Pair => [r.time, negated(r.score)]);
      const costTime = rows.map((r): Pair => [r.cost, r.time]);
      const expected = rows.map((r, i) => ({
        family: r.family,
        frontierCost: nonDominated(costScore, i),
        frontierTime: nonDominated(timeScore, i),
        frontierCostTime: nonDominated(costTime, i),
      }));

      const aa = sectionWith(rows);
      // Exercise AA's joined cost/time fallback as well as direct metrics.
      for (let i = 0; i < rows.length; i++) {
        if (i % 2 === 0) aa.rankings[i].costTask = null;
        if (i % 3 === 0) aa.rankings[i].timeTaskSec = null;
      }

      const cai = rows.map(
        (r): AaCaiRow => ({
          modelName: r.family,
          family: r.family,
          creator: "Test",
          effort: null,
          version: "v1.5",
          score: r.score,
          cost: r.cost,
          wallSec: r.time,
          tokensPerTask: null,
          harness: null,
          deepSwe: null,
          terminalBench: null,
          sweAtlas: null,
          snapshotDate: null,
          sourceUrl: null,
        }),
      );

      for (const [source, points] of [
        ["AA", aaPoints(aa)],
        ["CAI", aaCaiPoints(cai)],
      ] as const) {
        const flags = points.map(({ family, frontierCost, frontierTime, frontierCostTime }) => ({
          family,
          frontierCost,
          frontierTime,
          frontierCostTime,
        }));
        expect(flags, `${source} generated case ${sample}`).toEqual(expected);
      }
    }
  });
});

describe("fleet catalog (Model Explorer)", () => {
  const CATALOG_SNIPPET = `{
    "disabled_providers": ["claude-code"],
    "provider": {
      "openai": { "name": "OpenAI", "models": {
        "gpt-6-luna": { "name": "GPT-6 Luna", "limit": { "context": 1050000, "output": 128000 },
          "variants": { "max": {}, "low": {}, "high": {} } },
      } },
      "claude-code": { "name": "Claude Code (CLI proxy)", "models": {
        "claude-haiku-5-5": { "name": "Haiku 5.5 (Claude Code)" },
      } },
      "opencode-go.drewrypope": { "instanceOf": "opencode-go" },
      "opencode-go.popesdrew": { "name": "OpenCode Go — popesdrew", "models": {
        "deepseek-v4.1-flash": { "name": "DeepSeek V4.1 Flash" },
        "muse-spark-1.3-contributor": { "name": "Muse Spark 1.3 Contributor" },
        "gemini-4-argon-contributor": { "name": "Gemini 4 Argon Contributor" },
      } },
    },
    "experimental": { "model_routes": {
      "inner": { "targets": ["openai/gpt-6-luna#max"] },
      "outer": { "targets": ["opencode-route/inner", { "model": "claude-code/claude-haiku-5-5", "variants": {} }] },
    } },
  }`;

  test("entries carry seats (nested routes expanded), limits, ladder-ordered variants, disabled flag, plan facts", () => {
    const catalog = aaCatalogFromConfig(CATALOG_SNIPPET, {
      configs: [
        {
          modelName: "GPT-6 Luna",
          benchmark: "AA Intelligence Index",
          effort: "Reasoning",
          intelligence: 38,
          costPerTaskUsd: 0.07,
          speedTps: 145,
        },
      ],
      rankings: [],
    });
    expect(catalog).not.toBeNull();
    expect(catalog!.length).toBe(5); // the instanceOf alias contributes none
    const luna = catalog!.find((e) => e.id === "openai/gpt-6-luna")!;
    expect(luna.routes).toEqual(["inner", "outer"]);
    expect(luna.contextLimit).toBe(1050000);
    expect(luna.variants).toEqual(["low", "high", "max"]);
    expect(luna.disabled).toBe(false);
    expect(luna.plan).toBe("ChatGPT plan");
    expect(luna.aaScore).toBe(38);
    expect(luna.aaCostPerTask).toBe(0.07);
    expect(luna.goCapUsd).toBeNull(); // a cap is a Go-door fact, not a model fact
    const haiku = catalog!.find((e) => e.id === "claude-code/claude-haiku-5-5")!;
    expect(haiku.disabled).toBe(true);
    expect(haiku.routes).toEqual(["outer"]);
    expect(haiku.aaScore).toBeNull();
    const dsFlash = catalog!.find((e) => e.id === "opencode-go.popesdrew/deepseek-v4.1-flash")!;
    expect(dsFlash.goCapUsd).toBe(80); // published Go cap (docs reading)
    expect(dsFlash.plan).toBe("OpenCode Go — popesdrew");
    const muse = catalog!.find((e) => e.id === "opencode-go.popesdrew/muse-spark-1.3-contributor")!;
    expect(muse.goCapUsd).toBe(12);
    const gemini = catalog!.find((e) => e.id === "opencode-go.popesdrew/gemini-4-argon-contributor")!;
    expect(gemini.goCapUsd).toBe(12);
  });

  test("aaCatalogFromConfig includes ranking-only Carbon as measured/estimated non-routable rows", () => {
    const carbonRows: [string, string, number][] = [
      ["low", "google|gemini-4-carbon|low|reasoning|fallback-na|aa-v5|snapshot-2026-11-12", 54.2],
      ["medium", "google|gemini-4-carbon|medium|reasoning|fallback-na|aa-v5|snapshot-2026-11-12", 58.3],
      ["high", "google|gemini-4-carbon|high|reasoning|fallback-na|aa-v5|snapshot-2026-10-31", 60],
      ["xhigh", "google|gemini-4-carbon|xhigh|reasoning|fallback-na|aa-v5|snapshot-2026-11-12|estimated", 61],
    ];
    const rankings: AaRanking[] = carbonRows.map(([effort, testRunKey, score], rowIndex) => ({
      rowIndex,
      testRunKey,
      modelVariantKey: `google|gemini-4-carbon|${effort}|reasoning|fallback-na`,
      family: "Gemini 4 Carbon",
      creator: "Google",
      effort,
      benchmarkVersionKey: "AA|v5",
      rawScore: score,
      adjustedScore: score,
      costTask: 7.19,
      timeTaskSec: null,
      speedTps: null,
      qualStatus: "Contender",
      availability: "yes",
      eligible: true,
      intelEffPerUsd: null,
      usdPerUsableUnit: null,
      pointsPerDollar: null,
      pointsPerSecond: null,
      balancedValue: null,
      smartValue: null,
      speedValue: null,
      rankBalanced: null,
      rankSmart: null,
      rankSpeed: null,
      rankIntelligence: null,
      rankLowCost: null,
    }));
    const catalog = aaCatalogFromConfig('{"provider":{}}', { configs: [], rankings });
    expect(catalog).not.toBeNull();
    const carbon = catalog!.filter((entry) => entry.model === "Gemini 4 Carbon");
    expect(carbon.map((entry) => entry.effort)).toEqual(["high", "low", "medium", "xhigh"]);
    expect(carbon.every((entry) => entry.configured === false && entry.routes.length === 0)).toBe(true);
    expect(carbon.map((entry) => entry.estimated)).toEqual([false, false, false, true]);
    expect(carbon.map((entry) => entry.aaScore)).toEqual([60, 54.2, 58.3, 61]);
  });

  test("null on unparseable config", () => {
    expect(aaCatalogFromConfig("{ nope", { configs: [], rankings: [] })).toBeNull();
  });
});

describe("Coding Agent Index points (Coding agents perspective)", () => {
  const row = (over: Partial<AaCaiRow>): AaCaiRow => ({
    modelName: "GPT-6.1 Sol (xhigh)",
    family: "GPT-6.1 Sol",
    creator: "OpenAI",
    effort: "xhigh",
    version: "v1.5",
    score: 63,
    cost: 1.04,
    wallSec: 931.2,
    tokensPerTask: 3212528,
    harness: "Codex",
    deepSwe: null,
    terminalBench: null,
    sweAtlas: null,
    snapshotDate: "2026-10-17",
    sourceUrl: null,
    ...over,
  });

  test("caiFamily strips only the row's own effort suffix", () => {
    expect(caiFamily("GPT-6.1 Sol (xhigh)", "xhigh")).toBe("GPT-6.1 Sol");
    expect(caiFamily("Beam 1.0", "not stated")).toBe("Beam 1.0");
    expect(caiFamily("Model (Special Edition)", "low")).toBe("Model (Special Edition)");
    expect(caiFamily("No Suffix", null)).toBe("No Suffix");
  });

  test("points keep the CAI measures and compute frontiers inside the CAI population only", () => {
    const pts = aaCaiPoints([
      row({}),
      row({
        modelName: "Muse Wonder Full (max)",
        family: "Muse Wonder Full",
        creator: "Meta",
        effort: "max",
        score: 68,
        cost: null,
        wallSec: 1725.6,
        harness: "Muse Code",
        tokensPerTask: null,
      }),
      row({
        modelName: "DeepSeek V4 Flash 0731 (max)",
        family: "DeepSeek V4 Flash 0731",
        creator: "DeepSeek",
        effort: "max",
        score: 39,
        cost: 0.0851,
        wallSec: 1096.8,
        harness: "Codex",
      }),
    ]);
    expect(pts.length).toBe(3);
    const sol = pts[0];
    expect(sol.score).toBe(63);
    expect(sol.time).toBe(931.2); // agent wall time rides the time slot
    expect(sol.tps).toBeNull(); // CAI publishes no decode speed — never invented
    expect(sol.harness).toBe("Codex");
    expect(sol.benchmark).toBe("Coding Agent Index v1.5");
    // Sol is beaten on all three axes by nobody here (Wonder has no cost).
    expect(sol.frontierCost).toBe(true);
    expect(sol.beatenBy).toEqual([]);
    const wonder = pts[1];
    expect(wonder.frontierCost).toBe(false); // no published cost -> no cost frontier
    const flash = pts[2];
    expect(flash.frontierCostTime).toBe(true); // cheapest, and nothing is cheaper+faster
  });

  test("catalog prices carry their rate window (peak/off-peak stay separate bands)", () => {
    const prices: AaPrice[] = [
      {
        modelName: "openai/gpt-6-luna",
        inputPer1M: 1.4,
        outputPer1M: 8,
        cacheReadPer1M: 0.14,
        cacheWritePer1M: null,
        contextMinTokens: null,
        contextMaxTokens: null,
        windowKind: "peak",
      },
      {
        modelName: "openai/gpt-6-luna",
        inputPer1M: 0.7,
        outputPer1M: 4,
        cacheReadPer1M: 0.07,
        cacheWritePer1M: null,
        contextMinTokens: null,
        contextMaxTokens: null,
        windowKind: "offpeak",
      },
    ];
    const catalog = aaCatalogFromConfig(CONFIG_SNIPPET, { configs: [], rankings: [] }, prices);
    const luna = catalog!.find((e) => e.id === "openai/gpt-6-luna")!;
    expect(luna.rate?.windowed).toBe(true);
    expect(luna.rate?.bands.map((b) => b.window).sort()).toEqual(["offpeak", "peak"]);
    expect(luna.rate?.bands.find((b) => b.window === "offpeak")?.input).toBe(0.7);
  });

  test("catalog price matching never borrows a rate from another provider or checkpoint", () => {
    const prices: AaPrice[] = [
      {
        modelName: "unrelated-provider/gpt-6-luna",
        inputPer1M: 0.01,
        outputPer1M: 0.02,
        cacheReadPer1M: null,
        cacheWritePer1M: null,
        contextMinTokens: null,
        contextMaxTokens: null,
        windowKind: "flat",
      },
      {
        modelName: "openai/gpt-6-luna-high",
        inputPer1M: 0.03,
        outputPer1M: 0.04,
        cacheReadPer1M: null,
        cacheWritePer1M: null,
        contextMinTokens: null,
        contextMaxTokens: null,
        windowKind: "flat",
      },
    ];
    const catalog = aaCatalogFromConfig(CONFIG_SNIPPET, { configs: [], rankings: [] }, prices)!;
    const luna = catalog.find((entry) => entry.id === "openai/gpt-6-luna")!;

    // Oracle: a matching normalized model part is insufficient; provider and checkpoint identity must match.
    expect(luna.rate).toBeNull();
  });
});

describe("price overlay re-derivation (#8211)", () => {
  const price = (input: number, output: number): AaPrice[] => [
    {
      modelName: "openai/gpt-6-luna",
      inputPer1M: input,
      outputPer1M: output,
      cacheReadPer1M: null,
      cacheWritePer1M: null,
      contextMinTokens: null,
      contextMaxTokens: null,
      windowKind: "flat",
    },
  ];
  const sectionWith = (batch: string, prices: AaPrice[]) => {
    const raw = rawPayload();
    raw.batch = batch;
    raw.prices = prices;
    return aaSectionFromPayload(raw, CONFIG_SNIPPET, "2026-10-26T18:05:00Z")!;
  };

  test("two cached batches with differing prices both report the refreshed overlay's rates", () => {
    const oldPrices = price(1.0, 4.0);
    const midPrices = price(2.0, 8.0);
    const newPrices = price(3.5, 14.0);
    const latest = sectionWith("8152e746-4805-4a11-9664-317b44ca9f1b", midPrices);
    const historical = sectionWith("8152e746-4805-4a11-9664-317b44ca9f1c", oldPrices);
    // Sanity: before the refresh, each section serves its own frozen rates.
    expect(historical.prices).toEqual(oldPrices);
    expect(historical.catalog?.find((e) => e.id === "openai/gpt-6-luna")?.rate?.bands[0].input).toBe(1.0);

    const refreshedLatest = aaApplyPriceOverlay(latest, newPrices);
    const refreshedHistorical = aaApplyPriceOverlay(historical, newPrices);
    for (const served of [refreshedLatest, refreshedHistorical]) {
      expect(served.prices).toEqual(newPrices);
      const luna = served.catalog?.find((e) => e.id === "openai/gpt-6-luna");
      expect(luna?.rate?.bands).toHaveLength(1);
      expect(luna?.rate?.bands[0].input).toBe(3.5);
      expect(luna?.rate?.bands[0].output).toBe(14.0);
    }
    // Batch-bound data is untouched and the inputs are not mutated.
    expect(refreshedHistorical.batch).toBe(historical.batch);
    expect(refreshedHistorical.rankings).toEqual(historical.rankings);
    expect(refreshedHistorical.configs).toEqual(historical.configs);
    expect(historical.prices).toEqual(oldPrices);
    expect(historical.catalog?.find((e) => e.id === "openai/gpt-6-luna")?.rate?.bands[0].input).toBe(1.0);
    expect(isAaSection(refreshedHistorical)).toBe(true);
  });

  test("an empty overlay clears prices and nulls catalog rates, like a fresh build", () => {
    const section = sectionWith("8152e746-4805-4a11-9664-317b44ca9f1b", price(1.0, 4.0));
    const cleared = aaApplyPriceOverlay(section, []);
    expect(cleared.prices).toBeUndefined();
    expect(cleared.catalog?.find((e) => e.id === "openai/gpt-6-luna")?.rate).toBeNull();
  });
});

describe("aa-explorer manifest + render", () => {
  test("PAGES carries the aa-explorer page with unique routes", () => {
    const page = PAGES.find((p) => p.id === "aa-explorer");
    expect(page?.title).toBe("Cost Explorer");
    expect(page?.route).toBe("/aa");
    expect(page?.api).toBe("/api/aa.json");
    const routes = PAGES.map((p) => p.route);
    expect(new Set(routes).size).toBe(routes.length);
  });

  test("fixtures render: Cost Explorer shell — both tabs, charts, filters, perspectives, explorer data", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    expect(html).toContain("Cost Explorer");
    expect(html).toContain("AA Explorer");
    expect(html).toContain("Model Explorer");
    expect(html).toContain('data-xtab="models"');
    expect(html).toContain('id="xf-q"');
    expect(html).toContain('data-xp="plan"');
    expect(html).toContain('data-xp="api"');
    expect(html).toContain('data-xp="pertask"');
    expect(html).toContain('id="xpl-c1"');
    expect(html).toContain('id="xpl-c2"');
    expect(html).toContain('id="xpl-c3"');
    expect(html).toContain('id="xpl-c4"'); // tasks completed vs duration
    expect(html).toContain('id="xpl-c5"'); // multiples of the baseline
    expect(html).toContain('id="xpl-c6"'); // scores-only bars
    expect(html).toContain('id="xpl-unpriced"'); // #1400: unpriced-variant detail buttons mount under the charts
    expect(html).toContain("Scored configurations without a published cost");
    expect(html).toContain("unpricedScoredPoints"); // the explorer script wires the button list from the computations module
    expect(html).toContain('data-sizeby="xpl-c1"');
    expect(html).toContain('data-labelby="xpl-c1"'); // #1400: per-chart key/all/none label modes, key by default
    expect(html).toContain('data-labelby="xpl-c2"');
    expect(html).toContain('data-labelby="xpl-c3"');
    expect(html).toContain('<option value="key" selected>Key</option>');
    expect(html).toContain("resolveLabelMode"); // the draw gate normalizes S.labelBy through the computations module
    expect(html).toContain("shouldLabelPoint");
    expect(html).toContain('data-dl="xpl-c2"');
    expect(html).toContain('data-tmode="tot"');
    expect(html).toContain('id="xf-baseline"');
    expect(html).toContain('id="xpl-tray"');
    expect(html).toContain('id="xpl-mtrows"');
    expect(html).toContain("goCapUsd"); // published Go caps ride the catalog JSON
    expect(html).toContain('id="xpl-data"');
    expect(html).toContain("frontierCost"); // enriched points ride the embedded JSON
    expect(html).toContain("GPT-6 Sol");
    expect(html).toContain("1m 34s"); // Luna max's 93.76s TTFT, formatted
    expect(html).toContain("26.7s"); // Haiku high's TTFT
    expect(html).toContain("not measured"); // the fixture's unmeasured flash row
    expect(html).toContain("commandcode/reflection/beam:free");
    expect(html).toContain("claude-code/claude-haiku-5-5"); // catalog entry, disabled door
    expect(html).toContain('data-persp="cai"'); // Coding agents perspective
    expect(html).toContain("caiPoints"); // the CAI point set rides the embedded JSON
    expect(html).toContain("GPT-6.1 Sol"); // a CAI family, in the observations table
    expect(html).toContain("Coding Agent Index observations");
    expect(html).toContain('id="xpl-pf-score"'); // Pareto frontier tables
    expect(html).toContain('id="xpl-pf-price"');
    expect(html).toContain('id="xf-pfcut"');
    expect(html).toContain('id="xpl-recs"'); // recommendations engine
    expect(html).toContain('data-rec="speedPriority"');
    expect(html).toContain('data-recpreset="fast"');
    expect(html).toContain("function tuneBlock(band)"); // per-band tuning (#1400)
    expect(html).toContain("S.recBand");
    expect(html).toContain("data-band-split");
    expect(html).toContain("data-band-merge");
    expect(html).toContain("Use even widths");
    expect(html).toContain("xpl-band-topology-status");
    expect(html).toContain("bandFractions: S.bandFractions"); // custom boundaries round-trip in saved setups
    expect(html).toContain("st.bandFractions === undefined ? null"); // older setups restore uniform bands
    expect(html).toContain('id="xpl-bandgroups"'); // band comparisons
    expect(html).toContain('id="xf-bandscale"');
    expect(html).toContain('bandGroup("Fastest within each score band"');
    expect(html).toContain('g3, "time", "Time / task (lower is faster)"');
    expect(html).toContain('bandGroup("Smartest within each speed band"');
    expect(html).toContain('g4, "score", scoreWord()');
    expect(html).toContain('bandGroup("Fastest within each task-cost band"');
    expect(html).toContain('g5, "time", "Time / task (lower is faster)"');
    expect(html).toContain("g6Lanes.push"); // group 6 charts reuse the table's same qualifying choices
    expect(html).toContain('data-pj="inputTokens"'); // task-assumptions projection
    expect(html).toContain('data-pj="throughputFactor" min="0.5" max="2" step="0.1" value="1"');
    expect(html).toContain('data-pj="latencyFactor" min="0.5" max="2" step="0.1" value="1"');
    expect(html).toContain('id="pj-throughput-factor-val">1×</span>');
    expect(html).toContain('id="pj-latency-factor-val">1×</span>');
    expect(html).toContain("measured throughput × throughput factor");
    expect(html).toContain('data-pjpreset="repo"');
    expect(html).toContain("refreshSelectedCatalogDetail();"); // assumption and preset handlers redraw the selected detail card
    expect(html).toContain('S.xp === "plan"'); // browser recommendation path ignores prices in Plan perspective
    expect(html).toContain("fastestPercentileThreshold(timedAll, q)"); // fastest targets use faster-is-better thresholds
    expect(html).toContain("Proj. $/task");
    expect(html).toContain('id="xf-ineq-mode"'); // inequality filters with Pareto gaps
    expect(html).toContain('id="xf-ineq-conds"');
    expect(html).toContain('id="xf-setup-list"'); // saved setups
    expect(html).toContain('id="xf-dl-json"'); // joined-data download
    expect(html).toContain('id="xf-dl-csv"');
    expect(html).toContain("8152e746"); // batch provenance
    expect(html).toContain("/api/aa.json");
  });

  test("Site 2 renders an empty six-model comparison tray and catalog controls", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    expect(html).toContain('id="xpl-compare-tray"');
    expect(html).toContain("Compare up to six catalog models side by side");
    expect(html).toContain("data-compare-model");
    expect(html).toContain("data-compare-remove");
    expect(html).toContain("aria-pressed=");
    expect(html).toContain("The tray is full; remove a model to add another");
    expect(html).toContain("Add to compare");
    expect(html).toContain("Side-by-side model comparison, in selected order");
  });

  test("null and absent sections render honest banners, no tables", () => {
    const missing = renderAa(null, PROV);
    expect(missing).toContain("has not reached the dashboard yet");
    const absent = renderAa(aaAbsent("Turso store query failed (HTTP 500)", "2026-10-26T18:05:00Z"), PROV);
    expect(absent).toContain("Turso store query failed (HTTP 500)");
    expect(absent).not.toContain("Rankings");
  });

  test("freshness chips and both tab ages use labelled fleet-feed provenance", () => {
    const html = renderAa(FIXTURE_AA, PROV, aaProvenanceDetail(2 * 60_000));

    expect(html).toContain('class="fchip live" title="live (fleet feed)"');
    expect(html).toContain("aa · live · 2m old");
    expect(html).toContain("AA data age: 2m old (fleet-feed age)");
    expect(html).toContain(
      "Model catalog age: 2m old (fleet-feed age; catalog and AA are read in the same collector run; no separate catalog timestamp is carried)",
    );
  });

  test("an AA facet older than one collector cycle is stale, as is a retained stale section", () => {
    const oldFeed = renderAa(FIXTURE_AA, PROV, aaProvenanceDetail(6 * 60_000));
    expect(oldFeed).toContain('class="fchip stale" title="live (fleet feed)"');
    expect(oldFeed).toContain("aa · stale · 6m old");

    const retained = renderAa({ ...FIXTURE_AA, stale: true }, PROV, aaProvenanceDetail(2 * 60_000));
    expect(retained).toContain('class="fchip stale" title="live (fleet feed)"');
  });

  test("legacy callers without provenance detail keep rendering without chips or tab-age claims", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    expect(html).not.toContain('class="fchip');
    expect(html).not.toContain("AA data age:");
    expect(html).not.toContain("Model catalog age:");
  });

  test("fixtureSource().aa() returns the fixture section", async () => {
    const section = await fixtureSource().aa();
    expect(section?.status).toBe("ok");
  });
});

describe("Site 2 compare-tray selection model", () => {
  test("generated toggle traces match an ordered reference model and never exceed six distinct catalog keys", () => {
    const referenceToggle = (selected: string[], id: string, limit: number): string[] => {
      const index = selected.indexOf(id);
      if (index >= 0) return selected.filter((candidate) => candidate !== id);
      return selected.length < limit ? [...selected, id] : selected;
    };
    let seed = 0x53495432;
    const draw = (limit: number) => {
      seed = (Math.imul(seed, 1_664_525) + 1_013_904_223) >>> 0;
      return Math.floor((seed / 2 ** 32) * limit);
    };
    const ids = Array.from({ length: 9 }, (_, index) => `provider/model-${index}`);
    let observed: string[] = [];
    let expected: string[] = [];

    for (let step = 0; step < 1_000; step++) {
      const id = ids[draw(ids.length)];
      observed = toggleCompareSelection(observed, id, 6);
      expected = referenceToggle(expected, id, 6);
      expect(observed).toEqual(expected);
      expect(observed.length).toBeLessThanOrEqual(6);
      expect(new Set(observed).size).toBe(observed.length);
    }

    expect(toggleCompareSelection(["a", "a", "b", "c", "d", "e", "f", "g"], "h", 6)).toEqual([
      "a",
      "b",
      "c",
      "d",
      "e",
      "f",
    ]);
  });
});

let proc: Subprocess<"ignore", "pipe", "inherit"> | null = null;
let port = 0;
const tmp = mkdtempSync(join(tmpdir(), "agg-aa-"));

// #10467: starting the aggregator subprocess can take longer than bun's
// default 5 s hook budget on a loaded machine; give the hook room to
// reach its own readiness deadline and fail with that message instead.
beforeAll(async () => {
  port = 6100 + Math.floor(Math.random() * 700);
  const commentsFile = join(tmp, "comments.json");
  writeFileSync(commentsFile, JSON.stringify({ version: 1, comments: [] }));
  proc = spawn({
    cmd: ["bun", "run", "src/server.ts"],
    cwd: import.meta.dir + "/..",
    env: {
      ...Bun.env,
      PM_AGG_PORT: String(port),
      PM_AGG_FRESHNESS_PORT: String(port + 1000),
      PM_AGG_SOURCE: "fixtures",
      PM_AGG_COMMENTS_FILE: commentsFile,
      PM_AGG_REGISTRY_FILE: join(tmp, "registry.json"),
    },
    stdout: "pipe",
    stderr: "inherit",
  });
  const deadline = Date.now() + 8000;
  let ready = false;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/api/health`);
      if (res.ok) {
        ready = true;
        break;
      }
    } catch {
      /* not up yet */
    }
    await Bun.sleep(120);
  }
  expect(ready).toBe(true);
}, 60_000);

afterAll(() => {
  proc?.kill();
});

describe("aa routes (HTTP, fixtures)", () => {
  test("/aa serves the explorer and /api/aa.json the section", async () => {
    const page = await (await fetch(`http://127.0.0.1:${port}/aa`)).text();
    expect(page).toContain("Cost Explorer");
    expect(page).toContain("Model Explorer");
    expect(page).toContain("GPT-6 Sol");
    const section = (await (await fetch(`http://127.0.0.1:${port}/api/aa.json`)).json()) as {
      status: string;
      rankings: { family: string }[];
      coverage?: { catalogNotPooledUnmeasured: string[] };
      catalog?: { id: string; disabled: boolean }[];
    };
    expect(section.status).toBe("ok");
    expect(section.rankings.some((r) => r.family === "GPT-6 Sol")).toBe(true);
    expect(section.coverage?.catalogNotPooledUnmeasured).toContain("commandcode/reflection/beam:free");
    expect(section.catalog?.some((e) => e.id === "commandcode/reflection/beam:free")).toBe(true);
    expect(section.catalog?.find((e) => e.id === "claude-code/claude-haiku-5-5")?.disabled).toBe(true);
  });

  test("/aa loads the same browser computation module imported by Bun tests", async () => {
    const page = await (await fetch(`http://127.0.0.1:${port}/aa`)).text();
    expect(page).toContain('<script type="module">');
    expect(page).toContain('from "/assets/aa-explorer-computations.js"');
    const response = await fetch(`http://127.0.0.1:${port}/assets/aa-explorer-computations.js`);
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/javascript");
    const asset = await response.text();
    expect(asset).toContain("export function computeRecommendations");
    expect(asset).toContain("export function projectTask");
  });

  test("/aa page script does not redefine the computations it imports (#7562)", async () => {
    // Oracle: the emitted page must execute the tested module copies.
    // Any inline "function <name>(" for an imported name shadows the
    // module implementation inside the page script (#3737 regression).
    const page = await (await fetch("http://127.0.0.1:" + port + "/aa")).text();
    const importMatch = page.match(/import \{([^}]+)\} from "\/assets\/aa-explorer-computations\.js";/);
    expect(importMatch).not.toBeNull();
    const imported = (importMatch as RegExpMatchArray)[1]
      .split(",")
      .map((part) => part.trim())
      .filter(Boolean);
    expect(imported).toContain("logEdges");
    expect(imported).toContain("scoreEdges");
    expect(imported).toContain("bandIndex");
    for (const name of imported) {
      expect(page).not.toMatch(new RegExp("function " + name + "\\s*\\("));
    }
  });
});

describe("aa chart expand + zoom/pan (#3298)", () => {
  test("every server-rendered explorer chart carries the full tool set", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    for (const id of ["xpl-c1", "xpl-c2", "xpl-c3", "xpl-c4", "xpl-c5", "xpl-c6"]) {
      expect(html).toContain(`data-tools="${id}"`);
      for (const act of ["expand", "in", "out", "reset"]) {
        expect(html).toContain(`data-zact="${act}" data-zfor="${id}"`);
      }
    }
  });

  test("the explorer script ships the uniform enhancer for dynamic charts too", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    // band scatters are built client-side; the enhancer must target
    // their containers and re-run after renders.
    expect(html).toContain("function enhanceCharts()");
    expect(html).toContain("#xpl-recs svg, #xpl-bandgroups svg");
    expect(html).toContain("chart-expanded");
    // Codex fixes on PR #4154: deferred pointer capture (plain point
    // clicks still select), a dedicated wrapper per band chart, and
    // re-enhancement after recommendation-only redraws.
    expect(html).toContain("chart-mini");
    expect(html).toContain("setPointerCapture(drag.id)");
    expect(html).toContain("Recommendation inputs redraw #xpl-recs directly");
    expect(html).toContain("data-zbound");
    // Phase C (#6153): page CSS is the external /assets/app.css build; the
    // expanded-chart rule lives in its source (src/ui.css), not in page HTML
    // (same pattern as render.test.ts / epic-graph.test.ts).
    expect(html).toContain('href="/assets/app.css"');
    expect(readFileSync(join(import.meta.dir, "..", "src", "ui.css"), "utf8")).toContain(
      ".chart-expanded { position: fixed",
    );
    // the emitted script still parses (same check as #1215)
    const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]);
    expect(scripts.length).toBeGreaterThan(0);
    for (const script of scripts) expect(() => new Function(script)).not.toThrow();
  });

  test("band-scale redraws re-run the chart enhancer (#14479)", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    // renderBandComparisons() rebuilds #xpl-bandgroups via innerHTML,
    // destroying the injected Expand / Zoom controls — so the band-scale
    // handler must re-run enhanceCharts(), like the band-count handler.
    const scaleHandler = html.match(
      /getElementById\("xf-bandscale"\)[\s\S]*?renderBandComparisons\(\); enhanceCharts\(\);/,
    );
    expect(scaleHandler).not.toBeNull();
    const countHandler = html.match(
      /getElementById\("xf-bands"\)[\s\S]*?renderBandComparisons\(\); enhanceCharts\(\);/,
    );
    expect(countHandler).not.toBeNull();
  });

  test("the enhancer delegates its viewBox math to the tested computations module (#9581)", () => {
    const html = renderAa(FIXTURE_AA, PROV);
    const importMatch = html.match(/import \{([^}]+)\} from "\/assets\/aa-explorer-computations\.js";/);
    expect(importMatch).not.toBeNull();
    const imported = (importMatch as RegExpMatchArray)[1]
      .split(",")
      .map((part) => part.trim())
      .filter(Boolean);
    // the zoom/pan behavior the executable tests in
    // aa-explorer-computations.test.ts drive is the module's — the
    // page must import it, not carry an inline copy that could drift
    for (const name of [
      "parseChartViewBox",
      "effectiveChartView",
      "zoomChartView",
      "panChartView",
      "resetChartView",
      "chartClickSuppressed",
    ]) {
      expect(imported).toContain(name);
      expect(html).not.toMatch(new RegExp("function " + name + "\\s*\\("));
    }
  });
});

describe("AA_GO_CAPS keys are reachable (#2645)", () => {
  test("every key is a fixed point of normalizeModelName", () => {
    // The lookup is AA_GO_CAPS[normalizeModelName(id)] and the table's
    // keys are documented as normalizeModelName output. A key that is
    // not a fixed point can never be hit — the two contributor keys
    // were dead because normalizeModelName strips the "contributor"
    // noise token.
    for (const key of Object.keys(AA_GO_CAPS)) {
      expect(normalizeModelName(key)).toBe(key);
    }
  });

  test("catalog publishes goCapUsd 12 for both contributor ids", () => {
    const snippet = `{
      "provider": {
        "opencode-go": { "name": "OpenCode Go", "models": {
          "muse-spark-1.3-contributor": { "name": "Muse Spark 1.3" },
          "gemini-4-argon-contributor": { "name": "Gemini 4 Argon" },
          "deepseek-v4.1-flash": { "name": "DeepSeek V4.1 Flash" }
        } }
      }
    }`;
    const catalog = aaCatalogFromConfig(snippet, { configs: [], rankings: [] });
    expect(catalog).not.toBeNull();
    expect(catalog!.find((e) => e.id === "opencode-go/muse-spark-1.3-contributor")!.goCapUsd).toBe(12);
    expect(catalog!.find((e) => e.id === "opencode-go/gemini-4-argon-contributor")!.goCapUsd).toBe(12);
    expect(catalog!.find((e) => e.id === "opencode-go/deepseek-v4.1-flash")!.goCapUsd).toBe(80);
  });
});

describe("prototype-key lookups in aa maps (#3056)", () => {
  test("effortRank: prototype names take the unknown fallback, known ranks unchanged", () => {
    expect(effortRank("constructor")).toBe(50);
    expect(effortRank("__proto__")).toBe(50);
    expect(effortRank("toString")).toBe(50);
    expect(effortRank("high")).toBe(3);
    expect(effortRank("max")).toBe(5);
    expect(effortRank("something-else")).toBe(50);
    expect(effortRank(null)).toBe(99);
  });

  test("catalog: prototype-named provider gets no plan facts; prototype-named Go model gets no cap", () => {
    const cfg = `{ "provider": {
      "constructor": { "name": "Constructor Provider", "models": { "some-model": { "name": "Some Model" } } },
      "opencode-go.popesdrew": { "name": "OpenCode Go \u2014 Lab", "models": {
        "constructor": { "name": "Constructor" },
        "deepseek-v4.1-flash": { "name": "DeepSeek V4.1 Flash" },
      } },
    } }`;
    const catalog = aaCatalogFromConfig(cfg, { configs: [], rankings: [] });
    expect(catalog).not.toBeNull();
    const proto = catalog!.find((e) => e.id === "constructor/some-model")!;
    expect(proto.plan).toBeNull();
    expect(proto.multiplier).toBeNull();
    expect(proto.planNote).toBeNull();
    const ctor = catalog!.find((e) => e.id === "opencode-go.popesdrew/constructor")!;
    expect(ctor.goCapUsd).toBeNull();
    const ds = catalog!.find((e) => e.id === "opencode-go.popesdrew/deepseek-v4.1-flash")!;
    expect(ds.goCapUsd).toBe(80); // known Go cap unchanged
  });

  test("CAI creator: prototype slugs fall back to the slug; known creators still map", () => {
    const caiRow = (creatorSlug: string) => ({
      modelName: "Model X",
      creatorSlug,
      effort: "max",
      version: "v1",
      score: "10",
      cost: "1",
      wallSec: "60",
    });
    const section = aaSectionFromPayload(
      { ...rawPayload(), cai: [caiRow("constructor"), caiRow("__proto__"), caiRow("deepseek"), caiRow("acme")] },
      null,
      "2026-10-26T18:05:00Z",
    );
    expect(section).not.toBeNull();
    expect(section!.cai!.map((r) => r.creator)).toEqual(["constructor", "__proto__", "DeepSeek", "acme"]);
  });
});

describe("num() strict decimal contract (#2985)", () => {
  test("plain decimal spellings parse", () => {
    expect(num("12")).toBe(12);
    expect(num("12.5")).toBe(12.5);
    expect(num("-3")).toBe(-3);
    expect(num("+3")).toBe(3);
    expect(num(".5")).toBe(0.5);
    expect(num("5.")).toBe(5);
    expect(num("0")).toBe(0);
  });

  test("radix-prefixed spellings return null (any case)", () => {
    for (const s of ["0x10", "0X10", "0b101", "0B101", "0o17", "0O17"]) {
      expect(num(s)).toBeNull();
    }
  });

  test("scientific spellings return null (PIN 1: no AA source emits e-notation)", () => {
    for (const s of ["1e2", "1E2", "1e-3", "1E+2"]) {
      expect(num(s)).toBeNull();
    }
  });

  test("whitespace-padded spellings return null (PIN 2: padding is drift, no trim)", () => {
    for (const s of ["  12  ", " 12", "12 ", "\t12\n"]) {
      expect(num(s)).toBeNull();
    }
  });

  test("other unparseable strings return null", () => {
    for (const s of ["", "abc", "12abc", "Infinity", "1,200", "1_000", "-", ".", "+"]) {
      expect(num(s)).toBeNull();
    }
  });

  test("finite numbers pass through; non-finite and non-numeric inputs return null", () => {
    expect(num(42)).toBe(42);
    expect(num(12.5)).toBe(12.5);
    expect(num(NaN)).toBeNull();
    expect(num(Infinity)).toBeNull();
    expect(num(null)).toBeNull();
    expect(num(undefined)).toBeNull();
    expect(num(true)).toBeNull();
  });
});
