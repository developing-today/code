// #18127 (follow-on of #4825): production rollup ingestion — the last
// unwired leg of the spend pipeline. Attribution
// (spend-attribution.ts), the rollup builder and store
// (spend-rollups.ts), the evidence producer and the opt-in
// cost-anomaly caller all exist, but nothing in production ever fed
// source data into the store, so the store stayed empty and every
// downstream consumer (spend cards, the anomaly detector) stayed
// honestly silent. This module is that feed, built exactly on the
// route the #4825 design/decision record names (lane 2037-G,
// 2026-12-01): file exports in, the already-written pure pipeline,
// one store append.
//
// Route:
// - Sessions come from the existing OpenCode usage export
//   (pm-stack/opencode-usage-export/, ~/atlas/opencode-usage-export/
//   latest.json): { status: "ok", measuredAt, windowHours, sessions }.
// - Bindings and pool come from the queue-side exporter
//   (pm-stack/queue-bindings-export/): versioned documents, each with
//   a coverage block { windowStart, windowEnd, ok } — the producer's
//   whole-window assertion, never the aggregator's guess.
//
// Rules (#4825's core rule, enforced here):
// - OFF by default. Ingestion runs only when PM_SPEND_INGESTION_ENABLED
//   is "1" or "true" — the same opt-in shape as PM_COST_ANOMALY_ENABLED
//   (cost-anomaly-activation.ts). Off, no export file is read and no
//   store write happens.
// - Missing, stale, or error exports map to sourceStatus "missing" /
//   "error" (spend-attribution's contract): the tick appends NOTHING.
//   Attribution on a failed source reconciles to null, so a partial
//   feed can never fabricate rollups — suppression, never invention.
// - A rollup window is labelled complete only when the INTERSECTION
//   of the three exports' ok coverage windows covers it whole: one
//   export's coverage never certifies another's data.
// - Rollup events carry source event time (each session's
//   timeUpdated), never processing time, and token measures are per
//   provider pool — the three unit families stay unmerged, exactly
//   as buildSpendRollups keeps them.
import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import type { ProjectPoolItem } from "./model.ts";
import {
  ATTRIBUTION_VERSION,
  projectSpendAttribution,
  type SpendAttributionFact,
  type SpendLaneBinding,
  type SpendSession,
  type SpendTokens,
} from "./spend-attribution.ts";
import {
  closureCensus,
  rootSessionCensus,
  sourcePopulationCensus,
  type CensusWindow,
} from "./cost-anomaly-census-producers.ts";
import type { ClosureRead, ClosureScope } from "./cost-anomaly-closure-read.ts";
import type { CostAnomalyCensusStore } from "./cost-anomaly-census-store.ts";
import {
  buildSpendRollups,
  type SourceCoverageSpan,
  type SpendRollup,
  type SpendRollupEvent,
} from "./spend-rollups.ts";

export const SPEND_INGESTION_ENABLED_ENV = "PM_SPEND_INGESTION_ENABLED";
export const SPEND_USAGE_EXPORT_PATH_ENV = "PM_SPEND_USAGE_EXPORT_PATH";
export const SPEND_BINDINGS_EXPORT_PATH_ENV = "PM_SPEND_BINDINGS_EXPORT_PATH";
export const SPEND_POOL_EXPORT_PATH_ENV = "PM_SPEND_POOL_EXPORT_PATH";
export const SPEND_EXPORT_MAX_AGE_MS_ENV = "PM_SPEND_EXPORT_MAX_AGE_MS";

/** Default staleness bound: the exporters tick every 15 minutes, so
 * two hours is eight missed ticks — an export older than that is a
 * dead producer, not data. Env-overridable. */
export const DEFAULT_SPEND_EXPORT_MAX_AGE_MS = 2 * 60 * 60 * 1000;

export const BINDINGS_EXPORT_KIND = "queue-bindings-export/v1";
export const POOL_EXPORT_KIND = "queue-pool-export/v1";

export interface SpendExportCoverage {
  windowStart: string;
  windowEnd: string;
  ok: boolean;
}

export interface SpendIngestionConfig {
  enabled: boolean;
  usageExportPath: string;
  bindingsExportPath: string;
  poolExportPath: string;
  maxExportAgeMs: number;
}

/** True only for an explicit operator opt-in ("1" / "true"). */
export function spendIngestionEnabled(env: NodeJS.ProcessEnv = process.env): boolean {
  const value = env[SPEND_INGESTION_ENABLED_ENV]?.trim().toLowerCase();
  return value === "1" || value === "true";
}

export function spendIngestionConfig(
  env: NodeJS.ProcessEnv = process.env,
  home: string = homedir(),
): SpendIngestionConfig {
  const parsedAge = Number(env[SPEND_EXPORT_MAX_AGE_MS_ENV]);
  return {
    enabled: spendIngestionEnabled(env),
    usageExportPath: env[SPEND_USAGE_EXPORT_PATH_ENV] ?? join(home, "atlas", "opencode-usage-export", "latest.json"),
    bindingsExportPath:
      env[SPEND_BINDINGS_EXPORT_PATH_ENV] ?? join(home, "atlas", "queue-bindings-export", "latest.json"),
    poolExportPath: env[SPEND_POOL_EXPORT_PATH_ENV] ?? join(home, "atlas", "queue-bindings-export", "pool-latest.json"),
    maxExportAgeMs: Number.isFinite(parsedAge) && parsedAge > 0 ? parsedAge : DEFAULT_SPEND_EXPORT_MAX_AGE_MS,
  };
}

export type SpendIngestionStatus = "disabled" | "ok" | "missing" | "error";

export interface SpendIngestionResult {
  status: SpendIngestionStatus;
  /** Why a non-ok tick appended nothing (never set on "ok"). */
  detail?: string;
  sessions: number;
  facts: number;
  events: number;
  built: number;
  appended: number;
  skippedIdentical: number;
}

const EMPTY: SpendIngestionResult = {
  status: "ok",
  sessions: 0,
  facts: 0,
  events: 0,
  built: 0,
  appended: 0,
  skippedIdentical: 0,
};

export interface SpendIngestionDeps {
  /** Export file reader; injectable so tests prove the disabled tick
   * performs no reads at all. Defaults to node:fs readFile. */
  readTextFile?: (path: string) => Promise<string>;
  /** The rollup store's append (SpendRollupStore.append in production). */
  appendRollups: (records: readonly SpendRollup[]) => Promise<{ appended: number; skippedIdentical: number }>;
  /** Clock override for staleness checks in tests. */
  now?: () => number;
  /** #4825: where each built window's root-session and
   * source-population censuses go, for the cost-anomaly loader's
   * certified seams. Absent = no census is produced. */
  census?: Pick<CostAnomalyCensusStore, "record">;
  /** #4825: the GitHub closure-census read recorded alongside each
   * window's other censuses. Absent = no closure entries are
   * recorded and burn-without-progress stays suppressed. */
  closureRead?: ClosureRead;
}

class ExportProblem extends Error {
  constructor(
    readonly status: "missing" | "error",
    detail: string,
  ) {
    super(detail);
  }
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function requireString(v: unknown, field: string): string {
  if (typeof v !== "string" || v.length === 0)
    throw new ExportProblem("error", `${field}: expected a non-empty string`);
  return v;
}

function parseInstant(v: unknown, field: string): number {
  const s = requireString(v, field);
  const ms = Date.parse(s);
  if (!Number.isFinite(ms)) throw new ExportProblem("error", `${field}: not an ISO timestamp: ${s}`);
  return ms;
}

async function readExportJson(read: (path: string) => Promise<string>, path: string, label: string): Promise<unknown> {
  let text: string;
  try {
    text = await read(path);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT")
      throw new ExportProblem("missing", `${label}: export file missing at ${path}`);
    throw new ExportProblem(
      "error",
      `${label}: export unreadable at ${path}: ${e instanceof Error ? e.message : String(e)}`,
    );
  }
  try {
    return JSON.parse(text);
  } catch {
    throw new ExportProblem("error", `${label}: export at ${path} is not valid JSON`);
  }
}

function assertFresh(measuredAtMs: number, nowMs: number, maxAgeMs: number, label: string): void {
  if (nowMs - measuredAtMs > maxAgeMs)
    throw new ExportProblem(
      "error",
      `${label}: export is stale (measuredAt ${new Date(measuredAtMs).toISOString()}, age bound ${maxAgeMs}ms)`,
    );
}

interface ParsedUsage {
  sessions: SpendSession[];
  /** Source event time per session id (timeUpdated ?? timeCreated). */
  sessionTimes: Map<string, string>;
  coverage: SpendExportCoverage;
  coverageStartMs: number;
}

const TOKEN_FIELDS = ["input", "output", "reasoning", "cacheRead", "cacheWrite"] as const;

function parseTokens(v: unknown, field: string): SpendTokens {
  if (!isRecord(v)) throw new ExportProblem("error", `${field}: expected a tokens object`);
  const out = {} as SpendTokens;
  for (const key of TOKEN_FIELDS) {
    const n = v[key];
    if (typeof n !== "number" || !Number.isFinite(n) || n < 0)
      throw new ExportProblem("error", `${field}.${key}: expected a finite non-negative number`);
    out[key] = n;
  }
  return out;
}

function parseUsageExport(doc: unknown, cfg: SpendIngestionConfig, nowMs: number): ParsedUsage {
  if (!isRecord(doc)) throw new ExportProblem("error", "usage export: not an object");
  // A failure document carries status != "ok" and NO sessions — it can
  // never be read as an empty-but-successful export.
  if (doc.status !== "ok")
    throw new ExportProblem("error", `usage export: status is ${JSON.stringify(doc.status ?? null)}, not "ok"`);
  const measuredAtMs = parseInstant(doc.measuredAt, "usage export.measuredAt");
  assertFresh(measuredAtMs, nowMs, cfg.maxExportAgeMs, "usage export");
  const windowHours = doc.windowHours;
  if (typeof windowHours !== "number" || !Number.isFinite(windowHours) || windowHours <= 0)
    throw new ExportProblem("error", "usage export.windowHours: expected a positive number");
  if (!Array.isArray(doc.sessions)) throw new ExportProblem("error", "usage export.sessions: expected an array");
  const sessions: SpendSession[] = [];
  const sessionTimes = new Map<string, string>();
  for (const [i, raw] of doc.sessions.entries()) {
    const field = `usage export.sessions[${i}]`;
    if (!isRecord(raw)) throw new ExportProblem("error", `${field}: not an object`);
    const id = requireString(raw.id, `${field}.id`);
    const model = isRecord(raw.model) ? raw.model : {};
    const ts = raw.timeUpdated ?? raw.timeCreated;
    parseInstant(ts, `${field}.timeUpdated`);
    sessionTimes.set(id, ts as string);
    sessions.push({
      id,
      parentId: typeof raw.parentId === "string" ? raw.parentId : null,
      directory: typeof raw.directory === "string" ? raw.directory : null,
      providerID: typeof model.providerID === "string" ? model.providerID : null,
      modelID: typeof model.id === "string" ? model.id : null,
      tokens: parseTokens(raw.tokens, `${field}.tokens`),
    });
  }
  const windowStartMs = measuredAtMs - windowHours * 3_600_000;
  return {
    sessions,
    sessionTimes,
    coverage: {
      windowStart: new Date(windowStartMs).toISOString(),
      windowEnd: new Date(measuredAtMs).toISOString(),
      ok: true,
    },
    coverageStartMs: windowStartMs,
  };
}

function parseCoverage(v: unknown, label: string): { coverage: SpendExportCoverage; startMs: number; endMs: number } {
  if (!isRecord(v)) throw new ExportProblem("error", `${label}.coverage: expected a coverage block`);
  const startMs = parseInstant(v.windowStart, `${label}.coverage.windowStart`);
  const endMs = parseInstant(v.windowEnd, `${label}.coverage.windowEnd`);
  if (typeof v.ok !== "boolean") throw new ExportProblem("error", `${label}.coverage.ok: expected a boolean`);
  if (endMs <= startMs) throw new ExportProblem("error", `${label}.coverage: windowEnd must be after windowStart`);
  return {
    coverage: { windowStart: new Date(startMs).toISOString(), windowEnd: new Date(endMs).toISOString(), ok: v.ok },
    startMs,
    endMs,
  };
}

interface ParsedBindings {
  bindings: SpendLaneBinding[];
  parsedCoverage: ReturnType<typeof parseCoverage>;
}

function parseBindingsExport(doc: unknown, cfg: SpendIngestionConfig, nowMs: number): ParsedBindings {
  const label = "bindings export";
  if (!isRecord(doc)) throw new ExportProblem("error", `${label}: not an object`);
  if (doc.kind !== BINDINGS_EXPORT_KIND)
    throw new ExportProblem(
      "error",
      `${label}: kind is ${JSON.stringify(doc.kind ?? null)}, not ${BINDINGS_EXPORT_KIND}`,
    );
  if (doc.status !== "ok")
    throw new ExportProblem("error", `${label}: status is ${JSON.stringify(doc.status ?? null)}, not "ok"`);
  assertFresh(parseInstant(doc.measuredAt, `${label}.measuredAt`), nowMs, cfg.maxExportAgeMs, label);
  const parsedCoverage = parseCoverage(doc.coverage, label);
  if (!Array.isArray(doc.bindings)) throw new ExportProblem("error", `${label}.bindings: expected an array`);
  const bindings = doc.bindings.map((raw, i) => {
    const field = `${label}.bindings[${i}]`;
    if (!isRecord(raw)) throw new ExportProblem("error", `${field}: not an object`);
    return {
      sessionId: requireString(raw.sessionId, `${field}.sessionId`),
      taskId: requireString(raw.taskId, `${field}.taskId`),
      issueRef: requireString(raw.issueRef, `${field}.issueRef`),
    } satisfies SpendLaneBinding;
  });
  return { bindings, parsedCoverage };
}

interface ParsedPool {
  pool: ProjectPoolItem[];
  parsedCoverage: ReturnType<typeof parseCoverage>;
}

function parsePoolExport(doc: unknown, cfg: SpendIngestionConfig, nowMs: number): ParsedPool {
  const label = "pool export";
  if (!isRecord(doc)) throw new ExportProblem("error", `${label}: not an object`);
  if (doc.kind !== POOL_EXPORT_KIND)
    throw new ExportProblem("error", `${label}: kind is ${JSON.stringify(doc.kind ?? null)}, not ${POOL_EXPORT_KIND}`);
  if (doc.status !== "ok")
    throw new ExportProblem("error", `${label}: status is ${JSON.stringify(doc.status ?? null)}, not "ok"`);
  assertFresh(parseInstant(doc.measuredAt, `${label}.measuredAt`), nowMs, cfg.maxExportAgeMs, label);
  const parsedCoverage = parseCoverage(doc.coverage, label);
  if (!Array.isArray(doc.items)) throw new ExportProblem("error", `${label}.items: expected an array`);
  for (const [i, raw] of doc.items.entries()) {
    const field = `${label}.items[${i}]`;
    if (!isRecord(raw)) throw new ExportProblem("error", `${field}: not an object`);
    requireString(raw.ref, `${field}.ref`);
    if (typeof raw.number !== "number" || !Number.isFinite(raw.number))
      throw new ExportProblem("error", `${field}.number: expected a finite number`);
    requireString(raw.contentKind, `${field}.contentKind`);
  }
  return { pool: doc.items as ProjectPoolItem[], parsedCoverage };
}

function totalTokens(t: SpendTokens): number {
  return t.input + t.output + t.reasoning + t.cacheRead + t.cacheWrite;
}

/**
 * One ingestion tick. Disabled → no reads, no append. Any export
 * problem → no append, with the sourceStatus the attribution contract
 * names ("missing" / "error"). Ok → attribution → rollup events →
 * buildSpendRollups → one store append; the store's own immutability
 * rules make a re-tick over the same exports a skipped-identical
 * no-op rather than a duplicate.
 */
export async function ingestSpendRollupsOnce(
  cfg: SpendIngestionConfig,
  deps: SpendIngestionDeps,
): Promise<SpendIngestionResult> {
  if (!cfg.enabled) return { ...EMPTY, status: "disabled" };
  const read = deps.readTextFile ?? ((path: string) => readFile(path, "utf8"));
  const nowMs = (deps.now ?? Date.now)();
  try {
    const usage = parseUsageExport(await readExportJson(read, cfg.usageExportPath, "usage export"), cfg, nowMs);
    const bindingsDoc = parseBindingsExport(
      await readExportJson(read, cfg.bindingsExportPath, "bindings export"),
      cfg,
      nowMs,
    );
    const poolDoc = parsePoolExport(await readExportJson(read, cfg.poolExportPath, "pool export"), cfg, nowMs);

    // The intersection rule: a window is certified only by the span
    // every producer covers ok. Any producer not asserting ok over
    // its window suppresses the whole tick — never a partial feed.
    const parts = [
      {
        label: "usage export",
        ok: usage.coverage.ok,
        startMs: Date.parse(usage.coverage.windowStart),
        endMs: Date.parse(usage.coverage.windowEnd),
      },
      {
        label: "bindings export",
        ok: bindingsDoc.parsedCoverage.coverage.ok,
        startMs: bindingsDoc.parsedCoverage.startMs,
        endMs: bindingsDoc.parsedCoverage.endMs,
      },
      {
        label: "pool export",
        ok: poolDoc.parsedCoverage.coverage.ok,
        startMs: poolDoc.parsedCoverage.startMs,
        endMs: poolDoc.parsedCoverage.endMs,
      },
    ];
    for (const part of parts) {
      if (!part.ok) throw new ExportProblem("error", `${part.label}: coverage block does not assert whole-window ok`);
    }
    const spanStartMs = Math.max(...parts.map((p) => p.startMs));
    const spanEndMs = Math.min(...parts.map((p) => p.endMs));
    if (spanEndMs <= spanStartMs) throw new ExportProblem("error", "exports: coverage windows do not overlap");
    const coverage: SourceCoverageSpan[] = [
      { from: new Date(spanStartMs).toISOString(), to: new Date(spanEndMs).toISOString(), status: "ok" },
    ];
    const coverageStart = new Date(Math.min(...parts.map((p) => p.startMs))).toISOString();

    const projection = projectSpendAttribution({
      sourceStatus: "ok",
      sessions: usage.sessions,
      bindings: bindingsDoc.bindings,
      pool: poolDoc.pool,
    });
    if (projection.reconciled !== true)
      throw new ExportProblem(
        "error",
        "attribution did not reconcile against the source totals; refusing to build rollups",
      );

    const events: SpendRollupEvent[] = [];
    const factTimes = new Map<(typeof projection.facts)[number], string>();
    for (const fact of projection.facts) {
      if (!fact.tokens) continue;
      let ts: string | null = null;
      for (const id of fact.sessionIds) {
        const t = usage.sessionTimes.get(id);
        if (t && (ts === null || t > ts)) ts = t;
      }
      if (ts === null)
        throw new ExportProblem(
          "error",
          `attribution fact for root ${fact.rootSessionId ?? "?"} has no source event time`,
        );
      factTimes.set(fact, ts);
      events.push({
        ts,
        projectId: fact.projectId,
        epicRef: fact.epicRef,
        tokensByPool: { [fact.providerID ?? "unknown"]: totalTokens(fact.tokens) },
      });
    }

    const built = buildSpendRollups(events, { attributionVersion: ATTRIBUTION_VERSION, coverageStart, coverage });
    const { appended, skippedIdentical } = await deps.appendRollups(built);
    if (deps.census)
      await recordCensus(deps.census, built, projection.facts, factTimes, usage, coverage, deps.closureRead);
    return {
      status: "ok",
      sessions: usage.sessions.length,
      facts: projection.facts.length,
      events: events.length,
      built: built.length,
      appended,
      skippedIdentical,
    };
  } catch (e) {
    if (e instanceof ExportProblem) return { ...EMPTY, status: e.status, detail: e.message };
    throw e;
  }
}

function inWindow(ts: string, window: CensusWindow): boolean {
  const t = Date.parse(ts);
  return t >= Date.parse(window.windowStart) && t < Date.parse(window.windowEnd);
}

/**
 * #4825: one root-session and one source-population census per rollup
 * window this tick built. Both place a session in the window its
 * attribution fact's event time falls in — the same time the rollup
 * builder used — so a census answers for exactly the rollup it pairs
 * with. A session in no token-bearing fact is placed by its own time.
 * Every session counts toward the population, attributed or not.
 */
async function recordCensus(
  census: Pick<CostAnomalyCensusStore, "record">,
  built: readonly SpendRollup[],
  facts: readonly SpendAttributionFact[],
  factTimes: ReadonlyMap<SpendAttributionFact, string>,
  usage: ParsedUsage,
  coverage: readonly SourceCoverageSpan[],
  closureRead?: ClosureRead,
): Promise<void> {
  const sessionTime = new Map(usage.sessionTimes);
  for (const [fact, ts] of factTimes) for (const id of fact.sessionIds) sessionTime.set(id, ts);
  const windows = new Map<string, CensusWindow>();
  for (const r of built) {
    windows.set([r.windowKind, r.windowStart, r.windowEnd].join("|"), {
      windowKind: r.windowKind,
      windowStart: r.windowStart,
      windowEnd: r.windowEnd,
    });
  }
  const source = { status: "ok" as const, coverage };
  for (const window of windows.values()) {
    const windowFacts = facts.filter((f) => {
      const ts = factTimes.get(f);
      return ts !== undefined && inWindow(ts, window);
    });
    const windowSessions = usage.sessions.filter((s) => {
      const ts = sessionTime.get(s.id);
      return ts !== undefined && inWindow(ts, window);
    });
    // #4825: closure entries for this window's scopes. A failed
    // read records uncertified entries (unknown coverage), never a
    // fabricated zero; no read configured records none at all.
    let closures: ReturnType<typeof closureCensus> = [];
    if (closureRead) {
      const scopes = new Map<string, ClosureScope>();
      for (const r of built) {
        if (r.windowKind !== window.windowKind || r.windowStart !== window.windowStart) continue;
        if (r.scopeKind === "unattributed") continue;
        scopes.set(`${r.scopeKind}|${r.scopeId}`, { scopeKind: r.scopeKind, scopeId: r.scopeId });
      }
      try {
        closures = await closureRead([...scopes.values()], window);
      } catch {
        closures = closureCensus(
          [...scopes.values()].map((s) => ({ ...s, closedAt: [] })),
          window,
          false,
        );
      }
    }
    census.record(
      window,
      coverage,
      rootSessionCensus(windowFacts, window, source),
      sourcePopulationCensus(windowSessions, window, source),
      closures,
    );
  }
}

/**
 * The production ingestion tick, or undefined when the operator has
 * not opted in — undefined is the dormant state: server wiring passes
 * it straight through and no timer is started.
 */
export function productionSpendIngestion(
  env: NodeJS.ProcessEnv,
  store: { append: SpendIngestionDeps["appendRollups"] },
  home: string = homedir(),
  census?: SpendIngestionDeps["census"],
  closureRead?: ClosureRead,
): (() => Promise<SpendIngestionResult>) | undefined {
  const cfg = spendIngestionConfig(env, home);
  if (!cfg.enabled) return undefined;
  return () =>
    ingestSpendRollupsOnce(cfg, { appendRollups: (records) => store.append(records), census, closureRead });
}

/**
 * Run the ingestion tick on the alert engine's cadence. Fail-soft by
 * design: a failed tick is logged and the next tick retries — the
 * store is append-only and idempotent per (key, version), so a retry
 * can never duplicate. Returns undefined when there is no tick to run.
 */
export function startSpendRollupIngestion(
  tick: (() => Promise<SpendIngestionResult>) | undefined,
  intervalMs: number,
): { stop: () => void } | undefined {
  if (!tick) return undefined;
  const run = async () => {
    try {
      const result = await tick();
      if (result.status !== "ok")
        console.error(`[spend-ingestion] tick suppressed: ${result.status} — ${result.detail ?? ""}`);
    } catch (e) {
      console.error(`[spend-ingestion] tick failed: ${e instanceof Error ? e.message : String(e)}`);
    }
  };
  void run();
  const timer = setInterval(() => void run(), intervalMs);
  timer.unref?.();
  return { stop: () => clearInterval(timer) };
}
