// #4825 census data producers: build the census arrays the certified
// rollup-side sources (cost-anomaly-rollup-sources.ts) consume, over
// the completeness sources named in the #4825 design record (lane
// 2037-G, comment 7299197952):
//
// - Root-session census — derived from spend attribution output.
//   Attribution (spend-attribution.ts) already folds sub-sessions
//   into their root group, so one census entry per (epic, pool,
//   root session) is a regrouping of attribution facts, never a
//   re-walk of the session tree. Pool and the scalar token total
//   follow the ingestion convention (spend-ingestion.ts): pool is
//   `providerID ?? "unknown"`, tokens are the five-field total.
//   Completeness source: the usage export's coverage block, supplied
//   by the caller as coverage spans.
// - Source-population census — the per-pool session totals before
//   attribution, from the same session set. Completeness source:
//   the same export coverage block, supplied by the caller.
// - Closure census — per-scope counts of child-issue closures in
//   the window, from the caller's GitHub issue reads (the caller
//   supplies the closure timestamps it read). Completeness source:
//   the read's pagination-exhausted marker: coverage is `ok` only
//   when the caller asserts the read was complete.
//
// The #4825 core rule governs every producer: a producer never
// certifies beyond its source. When the source status is not `ok`,
// or any input record is invalid (non-finite or negative tokens, an
// unparseable closure timestamp), the emitted coverage spans are
// downgraded to non-`ok`, so the certified seams return `partial`
// or null and the detector suppresses — a corrupt or failed source
// never certifies a clean total. Pure and deterministic: no I/O,
// no clock reads. Wiring these producers into the production
// caller is a later slice; this module changes no activation
// behaviour (COST-ANOMALY.md).
import type {
  ClosureCensusEntry,
  RootSessionCensusEntry,
  SourcePopulationCensusEntry,
} from "./cost-anomaly-rollup-sources.ts";
import type { SpendAttributionFact, SpendSession, SpendTokens } from "./spend-attribution.ts";
import type { RollupScopeKind, RollupWindowKind, SourceCoverageSpan } from "./spend-rollups.ts";

/** The canonical calendar window a census answers for. */
export interface CensusWindow {
  windowKind: RollupWindowKind;
  /** Inclusive window start (UTC, ISO). */
  windowStart: string;
  /** Exclusive window end (UTC, ISO). */
  windowEnd: string;
}

/** A caller's source status plus the coverage spans its export or
 * read carried. `ok` is the source's own whole-window assertion;
 * anything else downgrades every emitted span. */
export interface CensusSource {
  status: "ok" | "missing" | "error";
  coverage: readonly SourceCoverageSpan[];
}

function effectiveCoverage(source: CensusSource, tainted: boolean): SourceCoverageSpan[] {
  if (source.status === "ok" && !tainted) return source.coverage.map((s) => ({ ...s }));
  return source.coverage.map((s) => ({ ...s, status: "failed" as const }));
}

function validTokens(t: SpendTokens): boolean {
  return [t.input, t.output, t.reasoning, t.cacheRead, t.cacheWrite].every(
    (v) => Number.isFinite(v) && v >= 0,
  );
}

/** The ingestion scalar convention (spend-ingestion.ts). */
function totalTokens(t: SpendTokens): number {
  return t.input + t.output + t.reasoning + t.cacheRead + t.cacheWrite;
}

/**
 * Root-session census from attribution facts. Only facts that carry
 * a root session, an epic, and tokens answer the census: facts with
 * no epic are not epic rollups' roots, and a tokenless fact certifies
 * no consumption. Facts for one root split by provider/model (the
 * attribution subgrouping) regroup here by pool: same root, same
 * pool sums; a different provider is a different pool's entry for
 * the same root, exactly as the rollups key token measures by pool.
 */
export function rootSessionCensus(
  facts: readonly SpendAttributionFact[],
  window: CensusWindow,
  source: CensusSource,
): RootSessionCensusEntry[] {
  let tainted = false;
  const byKey = new Map<string, RootSessionCensusEntry & { coverage: SourceCoverageSpan[] }>();
  for (const fact of facts) {
    if (fact.rootSessionId === null || fact.epicRef === null || fact.tokens === null) continue;
    if (!validTokens(fact.tokens)) {
      tainted = true;
      continue;
    }
    const pool = fact.providerID ?? "unknown";
    const key = [fact.epicRef, pool, fact.rootSessionId].join("|");
    const existing = byKey.get(key);
    if (existing) {
      existing.tokens += totalTokens(fact.tokens);
    } else {
      byKey.set(key, {
        scopeId: fact.epicRef,
        windowKind: window.windowKind,
        windowStart: window.windowStart,
        windowEnd: window.windowEnd,
        pool,
        rootSessionId: fact.rootSessionId,
        tokens: totalTokens(fact.tokens),
        coverage: [],
      });
    }
  }
  const coverage = effectiveCoverage(source, tainted);
  return [...byKey.values()]
    .sort(
      (a, b) =>
        a.scopeId.localeCompare(b.scopeId) ||
        a.pool.localeCompare(b.pool) ||
        a.rootSessionId.localeCompare(b.rootSessionId),
    )
    .map((e) => ({ ...e, coverage }));
}

/**
 * Source-population census from the session set, before attribution:
 * one entry per pool with the total tokens of every session in that
 * pool — never a sum of rollup rows (COST-ANOMALY.md). Every session
 * counts, attributed or not; that is what makes it the denominator.
 */
export function sourcePopulationCensus(
  sessions: readonly SpendSession[],
  window: CensusWindow,
  source: CensusSource,
): SourcePopulationCensusEntry[] {
  let tainted = false;
  const byPool = new Map<string, number>();
  for (const session of sessions) {
    if (!validTokens(session.tokens)) {
      tainted = true;
      continue;
    }
    const pool = session.providerID ?? "unknown";
    byPool.set(pool, (byPool.get(pool) ?? 0) + totalTokens(session.tokens));
  }
  const coverage = effectiveCoverage(source, tainted);
  return [...byPool.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([pool, value]) => ({
      windowKind: window.windowKind,
      windowStart: window.windowStart,
      windowEnd: window.windowEnd,
      unit: "tokens" as const,
      pool,
      value,
      coverage,
    }));
}

/** One scope's closure read: the child-closure timestamps the
 * caller read for that scope over the window. */
export interface ClosureObservation {
  scopeKind: RollupScopeKind;
  scopeId: string;
  closedAt: readonly string[];
}

/**
 * Closure census from caller-supplied closure reads. Only closures
 * inside [windowStart, windowEnd) count. Coverage is a single span
 * over the window, `ok` only when the caller asserts its reads were
 * complete (pagination exhausted for every scope) and no timestamp
 * was unparseable; a truncated read is `unknown`, never `ok` — a
 * filtered or partial view does not certify a zero (COST-ANOMALY.md).
 */
export function closureCensus(
  observations: readonly ClosureObservation[],
  window: CensusWindow,
  readComplete: boolean,
): ClosureCensusEntry[] {
  const start = Date.parse(window.windowStart);
  const end = Date.parse(window.windowEnd);
  let tainted = !Number.isFinite(start) || !Number.isFinite(end);
  const coverage: SourceCoverageSpan[] = [
    {
      from: window.windowStart,
      to: window.windowEnd,
      status: readComplete && !tainted ? "ok" : "unknown",
    },
  ];
  const entries: ClosureCensusEntry[] = observations.map((obs) => {
    let count = 0;
    for (const ts of obs.closedAt) {
      const t = Date.parse(ts);
      if (!Number.isFinite(t)) {
        tainted = true;
        continue;
      }
      if (t >= start && t < end) count += 1;
    }
    return {
      scopeKind: obs.scopeKind,
      scopeId: obs.scopeId,
      windowKind: window.windowKind,
      windowStart: window.windowStart,
      windowEnd: window.windowEnd,
      closedChildren: count,
      coverage,
    };
  });
  if (tainted) {
    for (const e of entries) e.coverage = [{ from: window.windowStart, to: window.windowEnd, status: "unknown" }];
  }
  return entries.sort(
    (a, b) => a.scopeKind.localeCompare(b.scopeKind) || a.scopeId.localeCompare(b.scopeId),
  );
}
