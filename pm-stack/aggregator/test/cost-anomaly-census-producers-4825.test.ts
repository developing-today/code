import { expect, test } from "bun:test";
import {
  closureCensus,
  rootSessionCensus,
  sourcePopulationCensus,
  type CensusSource,
  type CensusWindow,
} from "../src/cost-anomaly-census-producers.ts";
import {
  certifiedBusiestRoot,
  certifiedClosedChildren,
  certifiedSourceTotal,
} from "../src/cost-anomaly-rollup-sources.ts";
import type { SpendAttributionFact, SpendSession, SpendTokens } from "../src/spend-attribution.ts";
import type { SourceCoverageSpan, SpendRollup } from "../src/spend-rollups.ts";

// Oracle: the #4825 design record (comment 7299197952) — each census
// producer is an adapter over its named completeness source, and no
// producer certifies beyond that source: a non-ok source, a corrupt
// record, or a truncated closure read yields non-ok coverage, so the
// certified seams report `partial` and the detector stays silent.
const WEEK: CensusWindow = {
  windowKind: "week",
  windowStart: "2026-10-05T00:00:00.000Z",
  windowEnd: "2026-10-12T00:00:00.000Z",
};
const FULL_WEEK: SourceCoverageSpan[] = [
  { from: "2026-10-05T00:00:00Z", to: "2026-10-12T00:00:00Z", status: "ok" },
];
const OK: CensusSource = { status: "ok", coverage: FULL_WEEK };

const tokens = (input: number, over: Partial<SpendTokens> = {}): SpendTokens => ({
  input,
  output: 0,
  reasoning: 0,
  cacheRead: 0,
  cacheWrite: 0,
  ...over,
});

const fact = (over: Partial<SpendAttributionFact> = {}): SpendAttributionFact => ({
  attributionVersion: "v1",
  rootSessionId: "root-a",
  sessionIds: ["root-a"],
  providerID: "meta",
  modelID: "m1",
  tokens: tokens(100),
  method: "queue-binding",
  issueRef: "issue-1",
  epicRef: "epic-1",
  projectId: "proj-1",
  reason: null,
  ...over,
});

const session = (over: Partial<SpendSession> = {}): SpendSession => ({
  id: "s1",
  parentId: null,
  directory: null,
  providerID: "meta",
  modelID: "m1",
  tokens: tokens(10),
  ...over,
});

const spend = (over: Partial<SpendRollup> = {}): SpendRollup => ({
  kind: "spend-rollup/v1",
  windowKind: "week",
  windowStart: WEEK.windowStart,
  windowEnd: WEEK.windowEnd,
  scopeKind: "epic",
  scopeId: "epic-1",
  unit: "tokens",
  pool: "meta",
  value: 1000,
  coverage: "complete",
  coverageStart: "2026-01-01T00:00:00.000Z",
  attributionVersion: "v1",
  ...over,
});

test("root census regroups attribution facts by epic, pool, and root", () => {
  const census = rootSessionCensus(
    [
      fact({ tokens: tokens(100, { output: 20 }) }),
      // Same root, same pool, different model subgroup: sums.
      fact({ modelID: "m2", tokens: tokens(30) }),
      // Same root, different provider: a separate pool entry.
      fact({ providerID: "openai", tokens: tokens(7) }),
      fact({ rootSessionId: "root-b", sessionIds: ["root-b", "child-1"], tokens: tokens(200) }),
      // No epic and tokenless facts answer no census.
      fact({ rootSessionId: "root-c", epicRef: null, tokens: tokens(999) }),
      fact({ rootSessionId: "root-d", tokens: null }),
    ],
    WEEK,
    OK,
  );
  expect(census).toEqual([
    {
      scopeId: "epic-1",
      windowKind: "week",
      windowStart: WEEK.windowStart,
      windowEnd: WEEK.windowEnd,
      pool: "meta",
      rootSessionId: "root-a",
      tokens: 150,
      coverage: FULL_WEEK,
    },
    {
      scopeId: "epic-1",
      windowKind: "week",
      windowStart: WEEK.windowStart,
      windowEnd: WEEK.windowEnd,
      pool: "meta",
      rootSessionId: "root-b",
      tokens: 200,
      coverage: FULL_WEEK,
    },
    {
      scopeId: "epic-1",
      windowKind: "week",
      windowStart: WEEK.windowStart,
      windowEnd: WEEK.windowEnd,
      pool: "openai",
      rootSessionId: "root-a",
      tokens: 7,
      coverage: FULL_WEEK,
    },
  ]);
  // The certified seam over the produced census certifies complete.
  const busiest = certifiedBusiestRoot(census)(spend());
  expect(busiest?.tokens).toBe(200);
  expect(busiest?.coverage).toBe("complete");
});

test("root census from a non-ok source certifies nothing", () => {
  const census = rootSessionCensus([fact()], WEEK, { status: "error", coverage: FULL_WEEK });
  expect(census[0]?.coverage[0]?.status).toBe("failed");
  expect(certifiedBusiestRoot(census)(spend())?.coverage).toBe("partial");
});

test("root census with a corrupt fact downgrades coverage", () => {
  const census = rootSessionCensus(
    [fact(), fact({ rootSessionId: "root-b", tokens: tokens(-5) })],
    WEEK,
    OK,
  );
  expect(certifiedBusiestRoot(census)(spend())?.coverage).toBe("partial");
});

test("source-population census totals every session per pool, before attribution", () => {
  const census = sourcePopulationCensus(
    [
      session({ tokens: tokens(10, { cacheRead: 5 }) }),
      session({ id: "s2", parentId: "s1", tokens: tokens(20) }),
      session({ id: "s3", providerID: null, tokens: tokens(3) }),
    ],
    WEEK,
    OK,
  );
  expect(census).toEqual([
    {
      windowKind: "week",
      windowStart: WEEK.windowStart,
      windowEnd: WEEK.windowEnd,
      unit: "tokens",
      pool: "meta",
      value: 35,
      coverage: FULL_WEEK,
    },
    {
      windowKind: "week",
      windowStart: WEEK.windowStart,
      windowEnd: WEEK.windowEnd,
      unit: "tokens",
      pool: "unknown",
      value: 3,
      coverage: FULL_WEEK,
    },
  ]);
  const total = certifiedSourceTotal(census)(spend());
  expect(total?.value).toBe(35);
  expect(total?.coverage).toBe("complete");
});

test("source-population census from a missing source certifies nothing", () => {
  const census = sourcePopulationCensus([session()], WEEK, { status: "missing", coverage: FULL_WEEK });
  expect(certifiedSourceTotal(census)(spend())?.coverage).toBe("partial");
});

test("closure census counts only in-window closures and certifies a complete read", () => {
  const census = closureCensus(
    [
      {
        scopeKind: "epic",
        scopeId: "epic-1",
        closedAt: [
          "2026-10-05T00:00:00.000Z",
          "2026-10-11T23:59:59.000Z",
          "2026-10-12T00:00:00.000Z",
          "2026-10-04T12:00:00.000Z",
        ],
      },
    ],
    WEEK,
    true,
  );
  expect(census[0]?.closedChildren).toBe(2);
  const record = certifiedClosedChildren(census)(spend());
  expect(record?.count).toBe(2);
  expect(record?.coverage).toBe("complete");
});

test("closure census from a truncated read certifies nothing", () => {
  const census = closureCensus(
    [{ scopeKind: "epic", scopeId: "epic-1", closedAt: ["2026-10-06T00:00:00.000Z"] }],
    WEEK,
    false,
  );
  expect(census[0]?.coverage[0]?.status).toBe("unknown");
  expect(certifiedClosedChildren(census)(spend())?.coverage).toBe("partial");
});

test("closure census with an unparseable timestamp downgrades coverage", () => {
  const census = closureCensus(
    [{ scopeKind: "epic", scopeId: "epic-1", closedAt: ["not-a-date"] }],
    WEEK,
    true,
  );
  expect(certifiedClosedChildren(census)(spend())?.coverage).toBe("partial");
});
