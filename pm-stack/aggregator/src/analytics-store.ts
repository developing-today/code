// Data layer for the /quota "Analytics & projection" section
// (Drew's order, 2026-11-13). Everything here is a READ of a store
// that already exists — nothing is estimated into existence:
//
//   - Burn, models, efforts, legs: the route proxy's route_attempt
//     ledger — one row per model call with provider, model, variant
//     (effort), token columns (input / output / reasoning / cache read
//     / cache write), recorded cost, and outcome — read through the
//     OpenCode server's rollup API (GET /api/route/attempts/rollup,
//     #2795), never by opening opencode.db.
//   - Sessions, sub-sessions, turns, tool calls, skill use, and the
//     in-session mcpx subset: session_v2 + session_message, read
//     through the OpenCode server's session-activity API
//     (GET /api/experimental/session/activity, opencode#2967) — the
//     aggregator no longer opens opencode.db for these either
//     (#17163). Direct daemon calls come from mcpx's separate,
//     payload-free rotated call ledger (PM_AGG_MCPX_CALL_LEDGER_DIR).
//   - Fleet binary use per subcommand: RECORDED from the fleet CLI's
//     own append-only invocation ledger (fleet-invocation/v1 JSONL,
//     #9373) when it is readable. Without it, the counts fall back to
//     scanning shell tool-call inputs for `fleet <subcommand>`, and
//     the UI labels them "inferred".
//   - Pool percent history (for projections + week-over-week):
//     the aggregator's own usage-snapshot store, via UsageView
//     .history — dated quota reads, never a model.
//
// Any failure (server down, missing file, locked, schema
// drift) degrades the section to an explicit unavailable state — the
// page never breaks over analytics.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import type { QuotaPool, QuotaView, SnapshotRecord, UsageView } from "./model.ts";
import { credentialKey, fetchRollup, type RollupRow } from "./route-rollup.ts";
import { fetchSessionActivity, type SessionActivity } from "./session-activity.ts";
import type { OpenCodeTarget } from "./sources/opencode.ts";
import {
  projectWindow,
  tokenRatios,
  unlockPicture,
  usFederalHoliday,
  wowDelta,
  type PctPoint,
  type TokenTotals,
  type UnlockPicture,
  type WindowProjection,
  type WowDelta,
} from "./quota-analytics.ts";
import { requireHome } from "./home.ts";

/** The OpenCode database under HOME; HomeUnresolvedError when HOME is unset or empty (#8220).
 * Analytics no longer opens this database (#17163 — the session-activity counts ride the
 * server's read API); the export remains the canonical path default its home-resolution
 * contract pins. */
export const opencodeDbDefault = (): string =>
  join(requireHome("the OpenCode database path"), ".local", "share", "opencode", "opencode.db");

const HOUR_MS = 3_600_000;
const DAY_MS = 24 * HOUR_MS;

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

export interface BurnBucket extends TokenTotals {
  calls: number;
  success: number;
  /** Recorded cost (route proxy's list-price equivalent), summed
   * over the rows that carry one; costRows says how many did. */
  costUsd: number;
  costRows: number;
}

export const emptyBurn = (): BurnBucket => ({
  calls: 0,
  success: 0,
  input: 0,
  output: 0,
  reasoning: 0,
  cacheRead: 0,
  cacheWrite: 0,
  costUsd: 0,
  costRows: 0,
});

export interface BurnGroup extends BurnBucket {
  key: string;
  label: string;
}

export interface PoolWindowAnalytics {
  name: string;
  percent: number;
  resetsAt: string | null;
  /** ms from now until the reset; null when no reset is recorded. */
  durationUntilResetMs: number | null;
  projection: WindowProjection;
  /** Duration-until-wall now vs the projection computed as of 7
   * days ago from the same series; null when either side has no
   * measured duration. */
  wowDurationUntilWall: WowDelta | null;
}

export interface PoolAnalytics {
  poolId: string;
  provider: string;
  plan: string;
  state: string;
  windows: PoolWindowAnalytics[];
  /** The window that gates the pool: walled first, then earliest
   * projected wall, then fullest. Null when the pool has none. */
  bindingWindow: string | null;
  unlock: UnlockPicture | null;
  /** Burn attributed to this pool's legs (see POOL_LEG_BASIS);
   * null when no leg maps to the pool. */
  burnToday: BurnBucket | null;
  burn7d: BurnBucket | null;
  burnWowTokens: WowDelta | null;
  /** How the burn attribution was made — shown in the UI. */
  legBasis: "credential" | "provider-id" | "shared-credential" | null;
  legLabel: string | null;
}

export interface ActivityCounts {
  /** Window the counts cover. */
  rangeLabel: string;
  sessions: number;
  rootSessions: number;
  subSessions: number;
  turns: number;
  toolCallsTotal: number;
  topTools: { name: string; count: number }[];
  skillTotal: number;
  topSkills: { name: string; count: number }[];
  /** Direct mcpx tool calls (mcpx_discover / mcpx_exec / mcpx_project). */
  mcpx: { name: string; count: number }[];
  /** Calls observed by the mcpx daemon's payload-free execution ledger. */
  mcpxDaemon: { calls: number; errors: number; topTools: { name: string; count: number }[] };
  /** The `execute` code-gateway tool (mcpx-style namespace calls go
   * through it; counted separately, not folded into mcpx). */
  executeGateway: number;
  /** INFERRED fleet binary use from shell tool-call inputs. */
  fleetInferred: { subcommand: string; count: number }[];
  fleetInferredTotal: number;
  /** Source selected for fleet CLI counts. */
  fleetSource: "recorded" | "inferred";
  fleetRecorded: { subcommand: string; count: number }[];
  fleetRecordedTotal: number;
}

export interface QuotaAnalytics {
  generatedAt: string;
  now: number;
  dbAvailable: boolean;
  /** route_attempt coverage, ISO instants; null when unavailable. */
  attemptsFrom: string | null;
  attemptsTo: string | null;
  /** Percent of route_attempt rows in the last 7d that carry a
   * credential id (the pool-attribution coverage). */
  credentialCoveragePct: number | null;
  pools: PoolAnalytics[];
  totals: { lastHour: BurnBucket; today: BurnBucket; last7d: BurnBucket; prev7d: BurnBucket };
  totalsWowTokens: WowDelta;
  byModel7d: BurnGroup[];
  byEffort7d: BurnGroup[];
  byLeg7d: BurnGroup[];
  hourly7d: { hour: number; calls: number; tokens: number }[];
  dowHistory: { dow: number; calls: number; tokens: number }[];
  daily21d: { day: string; calls: number; tokens: number; holiday: string | null }[];
  /** Null while the first (slow) transcript scan is still running —
   * the section says so instead of blocking the page. */
  activity7d: ActivityCounts | null;
}

interface DayLegRow {
  day: string;
  provider_id: string;
  credential_id: string | null;
  calls: number;
  success: number;
  input: number;
  output: number;
  reasoning: number;
  cache_read: number;
  cache_write: number;
  cost: number;
  cost_rows: number;
}

interface DayModelRow {
  day: string;
  model_id: string;
  variant: string | null;
  calls: number;
  success: number;
  input: number;
  output: number;
  reasoning: number;
  cache_read: number;
  cache_write: number;
  cost: number;
  cost_rows: number;
}

/** Every route_attempt-derived input the builder needs, computed in
 * one pass over the ledger. */
interface AttemptAggregates {
  legRows: DayLegRow[];
  modelRows: DayModelRow[];
  coverage: { f: number; t: number };
  hourRows: DayModelRow[];
  credentialCoveragePct: number | null;
  hourly7d: { hour: number; calls: number; tokens: number }[];
  dowHistory: { dow: number; calls: number; tokens: number }[];
  daily21d: { day: string; calls: number; tokens: number }[];
}

/** API row -> the leg/model row shapes the builder sums. Leg rows carry
 * the server's credentialKey where they used to carry credential_id. */
function legRowOf(r: RollupRow): DayLegRow {
  return {
    day: String(r.bucket),
    provider_id: r.providerID ?? "",
    credential_id: r.credentialKey ?? null,
    ...countsOf(r),
  };
}

function modelRowOf(r: RollupRow): DayModelRow {
  return {
    day: r.bucket === null ? "" : String(r.bucket),
    model_id: r.modelID ?? "",
    variant: r.variant ?? null,
    ...countsOf(r),
  };
}

function countsOf(r: RollupRow) {
  return {
    calls: r.attempts,
    success: r.successes,
    input: r.tokensInput,
    output: r.tokensOutput,
    reasoning: r.tokensReasoning,
    cache_read: r.tokensCacheRead,
    cache_write: r.tokensCacheWrite,
    cost: r.costUsd,
    cost_rows: r.costRows,
  };
}

/** [start, end) slice bounds covering [from, to): the first slice ends
 * at the next local midnight after `from`, the rest are whole local
 * days, the last is clipped at `to`. Day-aligned slices keep every
 * day-grouped query exact under plain concatenation. */
function daySliceBounds(from: number, to: number): Array<[number, number]> {
  const out: Array<[number, number]> = [];
  let start = from;
  while (start < to) {
    const d = new Date(start);
    d.setHours(24, 0, 0, 0);
    const end = Math.min(d.getTime(), to);
    out.push([start, end]);
    start = end;
  }
  return out;
}

/** [start, end) bounds covering [from, to) in fixed-width chunks. */
function chunkBounds(from: number, to: number, widthMs: number): Array<[number, number]> {
  const out: Array<[number, number]> = [];
  for (let start = from; start < to; start += widthMs) out.push([start, Math.min(start + widthMs, to)]);
  return out;
}

// #5082: ALL route_attempt aggregates ride ONE stale-while-revalidate
// cache. The ledger scans cost seconds over the 21 GB ledger (measured
// 2026-11-13), and the aggregates are slow-moving (hour/day buckets
// over 7-21 day windows), so a minutes-old copy is honest.
//
// #2795 (2026-11-25): the scans now run in the OpenCode server, behind
// GET /api/route/attempts/rollup, instead of in this process over
// opencode.db. The refresh still asks for one local day (or a 2-day
// chunk for the day-of-week history) per request, so no single request
// holds the server's own loop for long, and day-grouped rows stay
// disjoint across slices while hour/day-of-week buckets merge by
// summation. Requests are async, so the aggregator's loop is never
// blocked by them. There is no synchronous cold build any more: until
// the first refresh lands, the section reports itself unavailable.
const AGGREGATES_TTL_MS = 300_000;
let aggregatesCache: { key: string; at: number; data: AttemptAggregates } | null = null;
let aggregatesRefreshing = false;

async function computeAttemptAggregates(target: OpenCodeTarget, now: number): Promise<AttemptAggregates> {
  const until = now + 1;
  const legRows: DayLegRow[] = [];
  const modelRows: DayModelRow[] = [];
  for (const [from, to] of daySliceBounds(now - 15 * DAY_MS, until)) {
    const legs = await fetchRollup(target, {
      since: from,
      until: to,
      bucket: "day",
      group: ["provider", "credential"],
    });
    legRows.push(...legs.map(legRowOf));
    const models = await fetchRollup(target, { since: from, until: to, bucket: "day", group: ["model", "variant"] });
    modelRows.push(...models.map(modelRowOf));
  }
  const hourRows = (await fetchRollup(target, { since: now - HOUR_MS, group: ["model", "variant"] })).map(modelRowOf);

  const cred = { n: 0, c: 0 };
  const hourlyByHour = new Map<number, { hour: number; calls: number; tokens: number }>();
  for (const [from, to] of daySliceBounds(now - 7 * DAY_MS, until)) {
    for (const r of await fetchRollup(target, { since: from, until: to })) {
      cred.n += r.attempts;
      cred.c += r.credentialRows;
    }
    for (const r of await fetchRollup(target, { since: from, until: to, bucket: "hourOfDay" })) {
      const hour = Number(r.bucket);
      const acc = hourlyByHour.get(hour) ?? { hour, calls: 0, tokens: 0 };
      acc.calls += r.attempts;
      acc.tokens += r.tokensCombined;
      hourlyByHour.set(hour, acc);
    }
  }

  const daily21d: { day: string; calls: number; tokens: number }[] = [];
  for (const [from, to] of daySliceBounds(now - 21 * DAY_MS, until)) {
    for (const r of await fetchRollup(target, { since: from, until: to, bucket: "day" }))
      daily21d.push({ day: String(r.bucket), calls: r.attempts, tokens: r.tokensCombined });
  }

  // Coverage: the whole ledger's first and last attempt. Its start also
  // sets where the unbounded day-of-week history begins; that span is
  // read in 2-day chunks merged by summation (2-day chunks measured
  // ~0.3 s each on 2026-11-13; 30-day chunks were the whole scan in one).
  const whole = (await fetchRollup(target, { since: 0, until }))[0];
  const coverage = { f: whole?.first ?? 0, t: whole?.last ?? 0 };
  const dowByDow = new Map<number, { dow: number; calls: number; tokens: number }>();
  for (const [cf, ct] of chunkBounds(whole?.first ?? until, until, 2 * DAY_MS)) {
    for (const r of await fetchRollup(target, { since: cf, until: ct, bucket: "dayOfWeek" })) {
      const dow = Number(r.bucket);
      const acc = dowByDow.get(dow) ?? { dow, calls: 0, tokens: 0 };
      acc.calls += r.attempts;
      acc.tokens += r.tokensCombined;
      dowByDow.set(dow, acc);
    }
  }

  return {
    legRows,
    modelRows,
    coverage,
    hourRows,
    credentialCoveragePct: cred.n > 0 ? (cred.c / cred.n) * 100 : null,
    hourly7d: [...hourlyByHour.values()].sort((a, b) => a.hour - b.hour),
    dowHistory: [...dowByDow.values()].sort((a, b) => a.dow - b.dow),
    daily21d,
  };
}

function refreshAttemptAggregates(target: OpenCodeTarget, onSettled?: () => void): void {
  if (aggregatesRefreshing) return;
  aggregatesRefreshing = true;
  computeAttemptAggregates(target, Date.now())
    .then((data) => {
      aggregatesCache = { key: target.baseUrl, at: Date.now(), data };
    })
    .catch(() => {
      // fail-soft: keep serving the stale copy; a later stale read retries
    })
    .finally(() => {
      aggregatesRefreshing = false;
      onSettled?.();
    });
}

/** The cached aggregates for this server, refreshing in the background
 * when stale or missing. Null until the first refresh lands. */
function loadAttemptAggregates(target: OpenCodeTarget, now: number): AttemptAggregates | null {
  const cached = aggregatesCache && aggregatesCache.key === target.baseUrl ? aggregatesCache : null;
  if (!cached || now - cached.at >= AGGREGATES_TTL_MS) refreshAttemptAggregates(target);
  return cached?.data ?? null;
}

/**
 * Boot prime (#5082): fill the aggregates cache in the background so
 * the first /quota or /program request after a restart is served from
 * it. Returns true when a prime was started. When there is nothing to
 * do (cache already populated for this server, a refresh already in
 * flight, or no server to ask) it returns false and `onSettled` fires
 * immediately, so an awaiting caller never hangs; when a prime is
 * started, `onSettled` fires once it lands or fails soft.
 */
export function primeAttemptAggregates(target: OpenCodeTarget | null, onSettled?: () => void): boolean {
  if (!target || (aggregatesCache && aggregatesCache.key === target.baseUrl)) {
    onSettled?.();
    return false;
  }
  if (aggregatesRefreshing) return false;
  refreshAttemptAggregates(target, onSettled);
  return true;
}

function addInto(
  into: BurnBucket,
  r: {
    calls: number;
    success: number;
    input: number;
    output: number;
    reasoning: number;
    cache_read: number;
    cache_write: number;
    cost: number;
    cost_rows: number;
  },
): void {
  into.calls += r.calls;
  into.success += r.success;
  into.input += r.input;
  into.output += r.output;
  into.reasoning += r.reasoning;
  into.cacheRead += r.cache_read;
  into.cacheWrite += r.cache_write;
  into.costUsd += r.cost;
  into.costRows += r.cost_rows;
}

/** Local (America/Chicago on the laptop) ISO day for an instant. */
function localDay(ms: number): string {
  const d = new Date(ms);
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const dd = String(d.getDate()).padStart(2, "0");
  return `${d.getFullYear()}-${mm}-${dd}`;
}

function dayRange(now: number, daysBack: number): Set<string> {
  const out = new Set<string>();
  for (let i = 0; i < daysBack; i++) out.add(localDay(now - i * DAY_MS));
  return out;
}

// ---------------------------------------------------------------------------
// Activity counts (tool calls / skills / mcpx / fleet) — read through
// the OpenCode server's session-activity API (#17163, opencode#2967)
// on a stale-while-revalidate cache: the first caller gets null + a
// background fetch; later callers get the last computed value.
//
// History: these counts used to be computed here, over a read-only
// open of opencode.db. The #5082 follow-up (2026-11-13) measured
// 15.5 s of json_each scans for the 7d window and chunked the work
// into 12-hour slices, one query per macrotask, so the aggregator's
// event loop never stalled behind it. The scans now run in the
// server, behind GET /api/experimental/session/activity, whose
// queries mirror the old SQL verbatim — the totals are exactly the
// whole-window counts the slices summed to. Only the two local file
// ledgers (mcpx call ledger, fleet invocation ledger) and the fleet
// subcommand extraction from the served shell commands are still
// computed here.
// ---------------------------------------------------------------------------

const ACTIVITY_TTL_MS = 600_000;
let activityCache: { at: number; ledgerDir: string; data: ActivityCounts } | null = null;
let activityComputing = false;
export function readMcpxCallLedger(dir: string, now: number): ActivityCounts["mcpxDaemon"] {
  const cutoff = now - 7 * DAY_MS;
  const counts = new Map<string, number>();
  let calls = 0;
  let errors = 0;
  let budget = 32 * 1024 * 1024;
  let names: string[];
  try {
    names = readdirSync(dir)
      .filter((name) => /^mcpx-\d{4}-\d{2}-\d{2}(?:-.*)?\.jsonl$/.test(name))
      .sort()
      .slice(-32);
  } catch {
    return { calls, errors, topTools: [] };
  }
  for (const name of names) {
    const path = join(dir, name);
    try {
      const size = statSync(path).size;
      if (size > budget) continue;
      budget -= size;
      for (const line of readFileSync(path, "utf8").split("\n")) {
        if (!line) continue;
        try {
          const row = JSON.parse(line) as { ts?: unknown; server?: unknown; tool?: unknown; outcome?: unknown };
          const at = typeof row.ts === "string" ? Date.parse(row.ts) : NaN;
          if (!Number.isFinite(at) || at < cutoff || at > now + 60_000) continue;
          if (typeof row.server !== "string" || typeof row.tool !== "string") continue;
          calls++;
          if (row.outcome === "error") errors++;
          const label = `${row.server}.${row.tool}`;
          counts.set(label, (counts.get(label) ?? 0) + 1);
        } catch {
          // A torn final append or an older record is simply absent.
        }
      }
    } catch {
      // Rotation or permission changes during the scan are fail-soft.
    }
  }
  return {
    calls,
    errors,
    topTools: [...counts.entries()]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 12)
      .map(([name, count]) => ({ name, count })),
  };
}

export function readFleetInvocationLedger(
  file: string,
  now: number,
): {
  readable: boolean;
  total: number;
  byCommand: { subcommand: string; count: number }[];
} {
  const texts: string[] = [];
  for (const candidate of [file, ...[1, 2, 3, 4].map((index) => `${file}.${index}`)]) {
    try {
      texts.push(readFileSync(candidate, "utf8"));
    } catch {
      // Rotated segments are optional; one readable segment is enough to
      // establish that the ledger is available rather than inferred.
    }
  }
  if (texts.length === 0) return { readable: false, total: 0, byCommand: [] };
  const cutoff = now - 7 * DAY_MS;
  const counts = new Map<string, number>();
  let total = 0;
  for (const line of texts.join("\n").split("\n")) {
    if (!line) continue;
    try {
      const row = JSON.parse(line) as {
        schema?: unknown;
        at_unix_ms?: unknown;
        command?: unknown;
        subcommand?: unknown;
        sub_subcommand?: unknown;
        exit_code?: unknown;
      };
      if (
        row.schema !== "fleet-invocation/v1" ||
        typeof row.at_unix_ms !== "number" ||
        row.at_unix_ms < cutoff ||
        row.at_unix_ms > now + 60_000 ||
        typeof row.exit_code !== "number"
      )
        continue;
      const command =
        [row.command, row.subcommand, row.sub_subcommand]
          .filter((part): part is string => typeof part === "string" && part.length > 0)
          .join(" ") || "(root)";
      total++;
      counts.set(command, (counts.get(command) ?? 0) + 1);
    } catch {
      // Ignore torn or malformed JSONL lines.
    }
  }
  return {
    readable: true,
    total,
    byCommand: [...counts.entries()]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 12)
      .map(([subcommand, count]) => ({ subcommand, count })),
  };
}

/** Fold one session-activity API response plus the two local file
 * ledgers into ActivityCounts. The fleet subcommand extraction is the
 * aggregator's own regex over the served shell commands — the same
 * match the direct-read era ran over the shell rows it selected. */
function assembleActivity(
  activity: SessionActivity,
  now: number,
  ledgerDir: string,
  fleetLedgerFile: string,
): ActivityCounts {
  const toolCounts = new Map(activity.tools.map((r) => [r.name, r.count]));
  const skillCounts = new Map(activity.skills.map((r) => [r.name, r.count]));
  const fleet = new Map<string, number>();
  let fleetTotal = 0;
  // INFERRED fleet use: shell inputs mentioning the fleet binary.
  for (const command of activity.fleetShellCommands) {
    for (const m of command.matchAll(/(?:^|[\s;|&\/])fleet\s+([a-z][a-z0-9-]*)/g)) {
      fleet.set(m[1], (fleet.get(m[1]) ?? 0) + 1);
      fleetTotal++;
    }
  }
  const sessionRow = activity.sessions;
  const turnCount = activity.userTurns;
  const mcpxDaemon = readMcpxCallLedger(ledgerDir, now);
  const fleetLedger = readFleetInvocationLedger(fleetLedgerFile, now);
  {
    const byName = toolCounts;
    const total = [...byName.values()].reduce((s, c) => s + c, 0);
    const topTools = [...byName.entries()]
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count)
      .slice(0, 12);
    const topSkills = [...skillCounts.entries()]
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => b.count - a.count)
      .slice(0, 10);
    return {
      rangeLabel: "last 7 days",
      sessions: sessionRow.total,
      rootSessions: sessionRow.roots,
      subSessions: sessionRow.subs,
      turns: turnCount,
      toolCallsTotal: total,
      topTools,
      skillTotal: byName.get("skill") ?? 0,
      topSkills,
      mcpx: ["mcpx_discover", "mcpx_exec", "mcpx_project"]
        .filter((n) => byName.has(n))
        .map((n) => ({ name: n, count: byName.get(n) as number })),
      mcpxDaemon,
      executeGateway: byName.get("execute") ?? 0,
      fleetInferred: [...fleet.entries()]
        .sort((a, b) => b[1] - a[1])
        .slice(0, 12)
        .map(([subcommand, count]) => ({ subcommand, count })),
      fleetInferredTotal: fleetTotal,
      fleetSource: fleetLedger.readable ? "recorded" : "inferred",
      fleetRecorded: fleetLedger.byCommand,
      fleetRecordedTotal: fleetLedger.total,
    };
  }
}

const activityCacheKey = (target: OpenCodeTarget, ledgerDir: string, fleetLedgerFile: string): string =>
  `${target.baseUrl}|${ledgerDir}|${fleetLedgerFile}`;

/** Start a background session-activity fetch if none is in flight and
 * the cache does not already hold this target+ledgers value (the
 * primeAttemptAggregates shape, for the activity cache). Returns true
 * when this call started the fetch; `onSettled` fires either way once
 * any in-flight fetch lands. */
export function primeActivityCounts(
  target: OpenCodeTarget,
  ledgerDir: string,
  fleetLedgerFile: string,
  onSettled?: () => void,
): boolean {
  const cacheKey = activityCacheKey(target, ledgerDir, fleetLedgerFile);
  if (activityCache && activityCache.ledgerDir === cacheKey && Date.now() - activityCache.at < ACTIVITY_TTL_MS) {
    onSettled?.();
    return false;
  }
  if (activityComputing) return false;
  activityComputing = true;
  const now = Date.now();
  void (async () => {
    try {
      const activity = await fetchSessionActivity(target, { since: now - 7 * DAY_MS, until: now + 1 });
      activityCache = {
        at: Date.now(),
        ledgerDir: cacheKey,
        data: assembleActivity(activity, now, ledgerDir, fleetLedgerFile),
      };
    } catch {
      // fail-soft: leave the cache as-is; a later call retries
    } finally {
      activityComputing = false;
      onSettled?.();
    }
  })();
  return true;
}

function loadActivity(
  target: OpenCodeTarget | null,
  now: number,
  ledgerDir: string,
  fleetLedgerFile: string,
): ActivityCounts | null {
  if (!target) return null;
  const cacheKey = activityCacheKey(target, ledgerDir, fleetLedgerFile);
  if (activityCache && activityCache.ledgerDir === cacheKey && now - activityCache.at < ACTIVITY_TTL_MS)
    return activityCache.data;
  primeActivityCounts(target, ledgerDir, fleetLedgerFile);
  return activityCache?.ledgerDir === cacheKey ? activityCache.data : null;
}

// ---------------------------------------------------------------------------
// Pool leg attribution
// ---------------------------------------------------------------------------

/** How each quota pool's burn is attributed from route_attempt.
 * "credential": the gatherer's credential id for the pool's service
 * (read live from quota-current.json) — the exact join.
 * "provider-id": no credential join exists for the pool; the route
 * legs are matched by provider_id (the label says so in the UI).
 * "shared-credential": both Antigravity pools ride ONE credential —
 * both cards show the same burn, labelled shared. */
const POOL_LEG_BASIS: Record<
  string,
  { basis: NonNullable<PoolAnalytics["legBasis"]>; gathererProviders?: string[]; providerIds?: string[] }
> = {
  "_openai.main": { basis: "credential", gathererProviders: ["_openai.main"] },
  "_openai.alt": { basis: "credential", gathererProviders: ["_openai.alt"] },
  "opencode-go.drewrypope": { basis: "credential", gathererProviders: ["opencode-go.drewrypope"] },
  "opencode-go.popesdrew": { basis: "credential", gathererProviders: ["opencode-go.popesdrew"] },
  "opencode-go.developing-today-0": { basis: "credential", gathererProviders: ["opencode-go.developing-today-0"] },
  "cline-pass": { basis: "credential", gathererProviders: ["cline-pass"] },
  _commandcode: { basis: "credential", gathererProviders: ["_commandcode"] },
  mistral: { basis: "credential", gathererProviders: ["mistral"] },
  // Antigravity attempts carry NO credential id (verified live:
  // 21.8k rows, all NULL) — the credential join can never match, so
  // both pools attribute by provider id over the same leg set (the
  // two pools share those legs; each card says so via its label).
  "_antigravity.gemini": {
    basis: "provider-id",
    providerIds: ["antigravity-direct", "_antigravity", "antigravity-ls", "antigravity-agy"],
  },
  "_antigravity.claude-gpt": {
    basis: "provider-id",
    providerIds: ["antigravity-direct", "_antigravity", "antigravity-ls", "antigravity-agy"],
  },
  opendesign: { basis: "provider-id", providerIds: ["opendesign"] },
  "anthropic:claude-pro": { basis: "provider-id", providerIds: ["_claude", "claude-code"] },
  meta: { basis: "provider-id", providerIds: ["_muse", "muse-direct"] },
  deepseek: { basis: "provider-id", providerIds: ["deepseek"] },
};

function readCredentialMap(quotaCurrentPath: string): Map<string, string> {
  const out = new Map<string, string>();
  try {
    const doc = JSON.parse(readFileSync(quotaCurrentPath, "utf8")) as {
      providers?: { providerId?: string; credentialId?: string }[];
    };
    for (const p of doc.providers ?? []) {
      if (p.providerId && p.credentialId && !out.has(p.providerId)) out.set(p.providerId, p.credentialId);
    }
  } catch {
    // fail-soft: credential pools simply get no attribution
  }
  return out;
}

// ---------------------------------------------------------------------------
// Percent series for projections, from the snapshot store
// ---------------------------------------------------------------------------

const WINDOW_METRIC_ALIASES: Record<string, string[]> = {
  "5-hour": ["5h", "5-hour"],
  "7d": ["7d", "weekly"],
  weekly: ["weekly", "7d"],
  monthly: ["monthly"],
  api: ["api"],
  vibe: ["vibe"],
};

function seriesForWindow(history: UsageView["history"], pool: QuotaPool, windowName: string): PctPoint[] {
  // Snapshot service ids drifted across writer generations: the same
  // pool appears as `_openai.main`, `openai.main`, `cline-pass:
  // cline-pass`, `antigravity:gemini` (for pool `_antigravity
  // .gemini`)... Normalize both sides (strip a leading underscore,
  // treat ':' as '.') and accept the pool's own id plus sub-ids
  // under it (`cline-pass.cline-pass` for pool `cline-pass`).
  const normSvc = (s: string) => s.replace(/^_/, "").replace(/:/g, ".");
  const poolSvc = normSvc(pool.id);
  const metrics = new Set<string>(WINDOW_METRIC_ALIASES[windowName] ?? [windowName]);
  const points: PctPoint[] = [];
  const seen = new Set<string>();
  for (const [serviceId, records] of Object.entries(history)) {
    const ns = normSvc(serviceId);
    if (ns !== poolSvc && !ns.startsWith(`${poolSvc}.`)) continue;
    for (const r of records as SnapshotRecord[]) {
      if (typeof r.value !== "number" || r.unit !== "pct") continue;
      if (
        !metrics.has(r.metricId) &&
        !r.metricId.endsWith(`:${windowName}`) &&
        !r.metricId.endsWith(`:${WINDOW_METRIC_ALIASES[windowName]?.[0] ?? windowName}`)
      )
        continue;
      const ts = Date.parse(r.ts);
      if (!Number.isFinite(ts)) continue;
      const key = `${ts}|${r.value}`;
      if (seen.has(key)) continue;
      seen.add(key);
      points.push({ ts, pct: r.value, resetsAt: r.resetsAt ?? null });
    }
  }
  return points.sort((a, b) => a.ts - b.ts);
}

function percentOf(w: QuotaPool["windows"][number]): number {
  if (typeof w.percent === "number") return w.percent;
  return w.limit ? (w.used / w.limit) * 100 : 0;
}

// ---------------------------------------------------------------------------
// Builder
// ---------------------------------------------------------------------------

export function buildQuotaAnalytics(args: {
  quota: QuotaView;
  usage: UsageView;
  quotaCurrentPath: string;
  /** The OpenCode server whose route-attempt rollup feeds burn, models,
   * efforts, legs and coverage (#2795) and whose session-activity API
   * feeds the activity counts (#17163). Null or absent: unavailable. */
  routeApi?: OpenCodeTarget | null;
  mcpxCallLedgerDir?: string;
  fleetInvocationLedgerFile?: string;
  now?: number;
}): QuotaAnalytics {
  const now = args.now ?? Date.now();
  const aggregates = args.routeApi ? loadAttemptAggregates(args.routeApi, now) : null;
  const base: QuotaAnalytics = {
    generatedAt: new Date(now).toISOString(),
    now,
    dbAvailable: aggregates !== null,
    attemptsFrom: null,
    attemptsTo: null,
    credentialCoveragePct: null,
    pools: [],
    totals: { lastHour: emptyBurn(), today: emptyBurn(), last7d: emptyBurn(), prev7d: emptyBurn() },
    totalsWowTokens: wowDelta(0, 0),
    byModel7d: [],
    byEffort7d: [],
    byLeg7d: [],
    hourly7d: [],
    dowHistory: [],
    daily21d: [],
    activity7d: null,
  };
  if (!aggregates) return base;
  try {
    const { legRows, modelRows } = aggregates;
    base.attemptsFrom = aggregates.coverage.f ? new Date(aggregates.coverage.f).toISOString() : null;
    base.attemptsTo = aggregates.coverage.t ? new Date(aggregates.coverage.t).toISOString() : null;

    const today = localDay(now);
    const last7 = dayRange(now, 7);
    const prev7 = new Set([...dayRange(now - 7 * DAY_MS, 7)]);
    const sumWhere = (rows: DayLegRow[] | DayModelRow[], pred: (day: string) => boolean): BurnBucket => {
      const b = emptyBurn();
      for (const r of rows) if (pred(r.day)) addInto(b, r);
      return b;
    };
    base.totals.today = sumWhere(modelRows, (d) => d === today);
    base.totals.last7d = sumWhere(modelRows, (d) => last7.has(d));
    base.totals.prev7d = sumWhere(modelRows, (d) => prev7.has(d));
    base.totalsWowTokens = wowDelta(
      base.totals.last7d.input +
        base.totals.last7d.output +
        base.totals.last7d.cacheRead +
        base.totals.last7d.cacheWrite +
        base.totals.last7d.reasoning,
      base.totals.prev7d.input +
        base.totals.prev7d.output +
        base.totals.prev7d.cacheRead +
        base.totals.prev7d.cacheWrite +
        base.totals.prev7d.reasoning,
    );
    base.totals.lastHour = sumWhere(aggregates.hourRows, () => true);

    const group = (rows: DayModelRow[], keyOf: (r: DayModelRow) => { key: string; label: string }): BurnGroup[] => {
      const map = new Map<string, BurnGroup>();
      for (const r of rows) {
        if (!last7.has(r.day)) continue;
        const { key, label } = keyOf(r);
        const g = map.get(key) ?? { key, label, ...emptyBurn() };
        addInto(g, r);
        map.set(key, g);
      }
      return [...map.values()].sort((a, b) => b.calls - a.calls);
    };
    base.byModel7d = group(modelRows, (r) => ({ key: r.model_id, label: r.model_id }));
    base.byEffort7d = group(modelRows, (r) => {
      const v = r.variant && r.variant !== "default" ? r.variant : "(default)";
      return { key: v, label: v };
    });
    const legGroups = new Map<string, BurnGroup>();
    for (const r of legRows) {
      if (!last7.has(r.day)) continue;
      const g = legGroups.get(r.provider_id) ?? { key: r.provider_id, label: r.provider_id, ...emptyBurn() };
      addInto(g, r);
      legGroups.set(r.provider_id, g);
    }
    base.byLeg7d = [...legGroups.values()].sort((a, b) => b.calls - a.calls);

    base.credentialCoveragePct = aggregates.credentialCoveragePct;

    base.hourly7d = aggregates.hourly7d;
    base.dowHistory = aggregates.dowHistory;
    base.daily21d = aggregates.daily21d.map((d) => ({ ...d, holiday: usFederalHoliday(d.day) }));

    // ---- pools -------------------------------------------------------------
    const credMap = readCredentialMap(args.quotaCurrentPath);
    const legBurn = (
      poolId: string,
      pred: (day: string) => boolean,
    ): { burn: BurnBucket | null; basis: PoolAnalytics["legBasis"]; label: string | null } => {
      const spec = POOL_LEG_BASIS[poolId];
      if (!spec) return { burn: null, basis: null, label: null };
      // The server serves credentialKey, never the id: hash ours to match (#2795).
      const credIds = new Set(
        ((spec.gathererProviders ?? []).map((p) => credMap.get(p)).filter(Boolean) as string[]).map(credentialKey),
      );
      const provIds = new Set(spec.providerIds ?? []);
      if (spec.basis !== "provider-id" && credIds.size === 0) return { burn: null, basis: spec.basis, label: null };
      const b = emptyBurn();
      let any = false;
      for (const r of legRows) {
        if (!pred(r.day)) continue;
        const match =
          spec.basis === "provider-id"
            ? provIds.has(r.provider_id)
            : r.credential_id != null && credIds.has(r.credential_id);
        if (match) {
          addInto(b, r);
          any = true;
        }
      }
      const label =
        spec.basis === "provider-id"
          ? [...provIds].join(", ")
          : [...(spec.gathererProviders ?? [])].join(", ") +
            (spec.basis === "shared-credential" ? " (one credential, both Antigravity pools)" : "");
      return { burn: any ? b : null, basis: spec.basis, label };
    };

    base.pools = args.quota.pools.map((pool) => {
      const windows: PoolWindowAnalytics[] = pool.windows.map((w) => {
        const percent = percentOf(w);
        const series = seriesForWindow(args.usage.history, pool, w.name);
        const projection = projectWindow({ points: series, pctNow: percent, resetsAt: w.resetsAt, now });
        let wow: WowDelta | null = null;
        // Duration-until-wall WoW is only meaningful when BOTH the
        // current and the as-of-last-week projections are real
        // projections — a walled window has duration 0 by fiat and a
        // nearly-flat past slope manufactures absurd durations.
        if (projection.state === "projected" && projection.durationUntilWallMs != null) {
          const then = now - 7 * DAY_MS;
          const past = series.filter((p) => p.ts <= then);
          if (past.length) {
            const last = past[past.length - 1];
            const pastProjection = projectWindow({
              points: past,
              pctNow: last.pct,
              resetsAt: last.resetsAt,
              now: then,
            });
            if (pastProjection.state === "projected" && pastProjection.durationUntilWallMs != null) {
              wow = wowDelta(projection.durationUntilWallMs / HOUR_MS, pastProjection.durationUntilWallMs / HOUR_MS);
            }
          }
        }
        return {
          name: w.name,
          percent,
          resetsAt: w.resetsAt,
          durationUntilResetMs: w.resetsAt ? Date.parse(w.resetsAt) - now : null,
          projection,
          wowDurationUntilWall: wow,
        };
      });
      const binding =
        windows.find((w) => w.projection.state === "walled") ??
        windows
          .filter((w) => w.projection.projectedWallAt != null)
          .sort((a, b) => (a.projection.projectedWallAt as number) - (b.projection.projectedWallAt as number))[0] ??
        windows.slice().sort((a, b) => b.percent - a.percent)[0] ??
        null;
      const unlock = binding
        ? unlockPicture(
            pool.windows.map((w) => ({ name: w.name, percent: percentOf(w), resetsAt: w.resetsAt })),
            { name: binding.name, percent: binding.percent, resetsAt: binding.resetsAt },
          )
        : null;
      const today7 = legBurn(pool.id, (d) => d === today);
      const week = legBurn(pool.id, (d) => last7.has(d));
      const prev = legBurn(pool.id, (d) => prev7.has(d));
      const tok = (b: BurnBucket | null) => (b ? b.input + b.output + b.reasoning + b.cacheRead + b.cacheWrite : 0);
      return {
        poolId: pool.id,
        provider: pool.provider,
        plan: pool.plan,
        state: pool.state,
        windows,
        bindingWindow: binding?.name ?? null,
        unlock,
        burnToday: today7.burn,
        burn7d: week.burn,
        burnWowTokens: week.burn && prev.burn ? wowDelta(tok(week.burn), tok(prev.burn)) : null,
        legBasis: week.basis,
        legLabel: week.label,
      } satisfies PoolAnalytics;
    });

    base.activity7d = loadActivity(
      args.routeApi ?? null,
      now,
      args.mcpxCallLedgerDir ??
        join(requireHome("PM_AGG_MCPX_CALL_LEDGER_DIR"), ".local", "state", "mcpx", "call-ledger"),
      args.fleetInvocationLedgerFile ??
        join(requireHome("PM_AGG_FLEET_INVOCATION_LEDGER_FILE"), ".local", "state", "fleet", "invocations.jsonl"),
    );
    return base;
  } catch {
    // A malformed response or schema drift must never break /quota:
    // the section renders its unavailable state from the base model.
    return { ...base, dbAvailable: false };
  }
}

export { tokenRatios };
