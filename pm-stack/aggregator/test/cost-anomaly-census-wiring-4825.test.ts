// #4825 census wiring: spend ingestion records a root-session and a
// source-population census per rollup window, and the production
// cost-anomaly loader's busiest-root and source-total seams read them.
// The closure census rides the same store, and the loader's
// closedChildren seam reads it the same way. Oracles: a whole-window
// census is never replaced by a narrower one; the store is bounded; a
// suppressed tick records nothing; and the loader, fed through the
// real ingestion pipeline and rollup store, now certifies the busiest
// root and source totals it used to leave null — a window with no
// census still stays null, which suppresses.
import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { costAnomalyCensusSeams } from "../src/cost-anomaly-activation.ts";
import { CostAnomalyCensusStore, coversWindow } from "../src/cost-anomaly-census-store.ts";
import type { CensusWindow } from "../src/cost-anomaly-census-producers.ts";
import { loadCostAnomalyEvidence } from "../src/cost-anomaly-producer.ts";
import type { ClosureCensusEntry, RootSessionCensusEntry } from "../src/cost-anomaly-rollup-sources.ts";
import { ingestSpendRollupsOnce, type SpendIngestionConfig } from "../src/spend-ingestion.ts";
import { SpendRollupStore, type SpendRollup } from "../src/spend-rollups.ts";

const NOW = Date.parse("2026-12-08T03:00:00Z");
const EPIC = "developing-today/code#1184";

const cfg: SpendIngestionConfig = {
  enabled: true,
  usageExportPath: "/exports/usage.json",
  bindingsExportPath: "/exports/bindings.json",
  poolExportPath: "/exports/pool.json",
  maxExportAgeMs: 2 * 60 * 60 * 1000,
};

const session = (id: string, parentId: string | null, input: number, at: string) => ({
  id,
  parentId,
  directory: "/home/user/git/code",
  model: { id: "workhorse", providerID: "meta" },
  tokens: { input, output: 0, reasoning: 0, cacheRead: 0, cacheWrite: 0 },
  timeCreated: at,
  timeUpdated: at,
});

const coverageBlock = { windowStart: "2026-11-29T00:00:00Z", windowEnd: "2026-12-08T03:00:00Z", ok: true };

const docs = {
  usage: {
    service: "opencode",
    source: "file-export/opencode-usage-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:45:00Z",
    windowHours: 200,
    sessions: [
      session("ses_big", null, 300, "2026-12-03T12:00:00Z"),
      session("ses_big_child", "ses_big", 50, "2026-12-03T12:30:00Z"),
      session("ses_small", null, 100, "2026-12-04T09:00:00Z"),
      session("ses_loose", null, 40, "2026-12-04T10:00:00Z"),
    ],
  },
  bindings: {
    kind: "queue-bindings-export/v1",
    version: 1,
    service: "fleet-queue",
    source: "file-export/queue-bindings-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:50:00Z",
    coverage: coverageBlock,
    bindings: [
      { sessionId: "ses_big", taskId: "task-1", issueRef: "developing-today/code#18127" },
      { sessionId: "ses_small", taskId: "task-2", issueRef: "developing-today/code#18127" },
    ],
  },
  pool: {
    kind: "queue-pool-export/v1",
    version: 1,
    service: "fleet-queue",
    source: "file-export/queue-bindings-laptop",
    status: "ok",
    measuredAt: "2026-12-08T02:50:00Z",
    coverage: coverageBlock,
    items: [
      {
        id: "PVTI_epic",
        ref: EPIC,
        repo: "developing-today/code",
        number: 1184,
        contentKind: "issue",
        kind: "Epic",
        status: null,
        area: null,
        horizon: null,
      },
      {
        id: "PVTI_issue",
        ref: "developing-today/code#18127",
        repo: "developing-today/code",
        number: 18127,
        contentKind: "issue",
        kind: "Task",
        status: null,
        area: null,
        horizon: null,
        parentRef: EPIC,
        epicRef: EPIC,
      },
    ],
  },
};

function reader(d: Record<string, unknown>): (path: string) => Promise<string> {
  return async (path) => {
    const doc = path === "/exports/usage.json" ? d.usage : path === "/exports/bindings.json" ? d.bindings : d.pool;
    if (doc === undefined) {
      const e = new Error(`ENOENT: ${path}`) as NodeJS.ErrnoException;
      e.code = "ENOENT";
      throw e;
    }
    return JSON.stringify(doc);
  };
}

const week: CensusWindow = {
  windowKind: "week",
  windowStart: "2026-11-30T00:00:00.000Z",
  windowEnd: "2026-12-07T00:00:00.000Z",
};

const root = (tokens: number): RootSessionCensusEntry => ({
  scopeId: EPIC,
  ...week,
  pool: "meta",
  rootSessionId: "ses_big",
  tokens,
  coverage: [],
});

describe("census store (#4825)", () => {
  const whole = [{ from: "2026-11-29T00:00:00Z", to: "2026-12-08T00:00:00Z", status: "ok" as const }];
  const narrow = [{ from: "2026-12-02T00:00:00Z", to: "2026-12-08T00:00:00Z", status: "ok" as const }];

  test("coverage is whole only when an ok span covers the window", () => {
    expect(coversWindow(week, whole)).toBe(true);
    expect(coversWindow(week, narrow)).toBe(false);
    expect(coversWindow(week, [{ ...whole[0]!, status: "failed" }])).toBe(false);
  });

  test("a whole-window census is never replaced by a narrower one", () => {
    const store = new CostAnomalyCensusStore();
    expect(store.record(week, whole, [root(350)], [])).toBe(true);
    expect(store.record(week, narrow, [root(10)], [])).toBe(false);
    expect(store.rootEntries().map((e) => e.tokens)).toEqual([350]);
  });

  test("a partial census is replaced by a later one", () => {
    const store = new CostAnomalyCensusStore();
    store.record(week, narrow, [root(10)], []);
    store.record(week, whole, [root(350)], []);
    expect(store.rootEntries().map((e) => e.tokens)).toEqual([350]);
    expect(store.size).toBe(1);
  });

  test("the store is bounded and drops the oldest windows first", () => {
    const store = new CostAnomalyCensusStore(2);
    const at = (start: string, end: string): CensusWindow => ({
      windowKind: "week",
      windowStart: start,
      windowEnd: end,
    });
    store.record(at("2026-11-16T00:00:00.000Z", "2026-11-23T00:00:00.000Z"), whole, [], []);
    store.record(at("2026-11-30T00:00:00.000Z", "2026-12-07T00:00:00.000Z"), whole, [], []);
    store.record(at("2026-11-23T00:00:00.000Z", "2026-11-30T00:00:00.000Z"), whole, [], []);
    expect(store.size).toBe(2);
  });
});

describe("closure census wiring (#4825)", () => {
  const whole = [{ from: "2026-11-29T00:00:00Z", to: "2026-12-08T00:00:00Z", status: "ok" as const }];
  const narrow = [{ from: "2026-12-02T00:00:00Z", to: "2026-12-08T00:00:00Z", status: "ok" as const }];

  const closure = (closedChildren: number, coverage: typeof whole): ClosureCensusEntry => ({
    scopeKind: "epic",
    scopeId: EPIC,
    ...week,
    closedChildren,
    coverage,
  });

  const epicSpend = {
    scopeKind: "epic",
    scopeId: EPIC,
    ...week,
    attributionVersion: 1,
  } as unknown as SpendRollup;

  test("closure entries are recorded and read back per window", () => {
    const store = new CostAnomalyCensusStore();
    expect(store.record(week, whole, [], [], [closure(3, whole)])).toBe(true);
    expect(store.closureEntries().map((e) => e.closedChildren)).toEqual([3]);
  });

  test("a whole-window closure census is never replaced by a narrower one", () => {
    const store = new CostAnomalyCensusStore();
    store.record(week, whole, [], [], [closure(3, whole)]);
    expect(store.record(week, narrow, [], [], [closure(0, narrow)])).toBe(false);
    expect(store.closureEntries().map((e) => e.closedChildren)).toEqual([3]);
  });

  test("the closedChildren seam certifies from the recorded closure census", () => {
    const store = new CostAnomalyCensusStore();
    store.record(week, whole, [], [], [closure(3, whole)]);
    const seams = costAnomalyCensusSeams(store);
    const record = seams.closedChildren!(epicSpend);
    expect(record).not.toBeNull();
    expect(record!.count).toBe(3);
    expect(record!.coverage).toBe("complete");
    expect(record!.scopeId).toBe(EPIC);
  });

  test("a window with no closure census stays null, which suppresses", () => {
    const seams = costAnomalyCensusSeams(new CostAnomalyCensusStore());
    expect(seams.closedChildren!(epicSpend)).toBeNull();
  });

  test("conflicting closure entries certify nothing", () => {
    const store = new CostAnomalyCensusStore();
    store.record(week, whole, [], [], [closure(3, whole), closure(4, whole)]);
    const seams = costAnomalyCensusSeams(store);
    expect(seams.closedChildren!(epicSpend)).toBeNull();
  });
});

describe("ingestion records the censuses (#4825)", () => {
  test("a suppressed tick records no census", async () => {
    const store = new CostAnomalyCensusStore();
    const result = await ingestSpendRollupsOnce(cfg, {
      readTextFile: reader({ bindings: docs.bindings, pool: docs.pool }),
      appendRollups: async () => ({ appended: 0, skippedIdentical: 0 }),
      census: store,
      now: () => NOW,
    });
    expect(result.status).toBe("missing");
    expect(store.size).toBe(0);
  });

  test("the loader certifies busiest root and source totals from ingested censuses", async () => {
    const dir = await mkdtemp(join(tmpdir(), "census-4825-"));
    try {
      const rollups = new SpendRollupStore(dir);
      const census = new CostAnomalyCensusStore();
      const result = await ingestSpendRollupsOnce(cfg, {
        readTextFile: reader(docs),
        appendRollups: (records) => rollups.append(records),
        census,
        now: () => NOW,
      });
      expect(result.status).toBe("ok");
      expect(census.size).toBeGreaterThan(0);

      // The census agrees with the facts: one root folds its child
      // (300 + 50), the other root is 100; the population counts
      // every session, attributed or not.
      const weekRoots = census
        .rootEntries()
        .filter((e) => e.windowKind === "week" && e.scopeId === EPIC)
        .map((e) => [e.rootSessionId, e.tokens]);
      expect(weekRoots).toEqual(
        expect.arrayContaining([
          ["ses_big", 350],
          ["ses_small", 100],
        ]),
      );
      const weekPopulation = census.populationEntries().filter((e) => e.windowKind === "week");
      expect(weekPopulation.reduce((n, e) => n + e.value, 0)).toBe(490);

      const all = await rollups.readAll();
      const before = await loadCostAnomalyEvidence({ readRollups: async () => all });
      const after = await loadCostAnomalyEvidence({ readRollups: async () => all, ...costAnomalyCensusSeams(census) });

      const dominance = (ev: typeof after) => ev.flatMap((e) => (e.kind === "single-session-dominance" ? [e] : []));
      expect(dominance(before).length).toBeGreaterThan(0);
      expect(dominance(before).every((e) => e.busiestRoot === null)).toBe(true);
      for (const e of dominance(after)) {
        expect(e.busiestRoot).not.toBeNull();
        expect(e.busiestRoot!.tokens).toBe(350);
        expect(e.busiestRoot!.scopeId).toBe(e.spend.scopeId);
        // Coverage is certified from the census's own spans: the
        // rollup and its busiest-root record agree on completeness.
        expect(e.busiestRoot!.coverage).toBe(e.spend.coverage);
      }

      // A window the census never saw stays uncertified.
      const empty = costAnomalyCensusSeams(new CostAnomalyCensusStore());
      const anyEpic = dominance(after)[0]!.spend;
      expect(empty.busiestRoot!(anyEpic)).toBeNull();
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
  });
});
