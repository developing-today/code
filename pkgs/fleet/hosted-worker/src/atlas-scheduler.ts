// Atlas loop scheduler — the non-GitHub-schedule trigger (#37326,
// #37340).
//
// Verified 2027-01-02: every atlas loop workflow is `active` on main
// with an `on.schedule` cron, yet the Actions API shows ZERO
// schedule-event runs ever for any of them, and the shedding is
// repo-wide (a `*/15` workflow fired 3x in 13h). GitHub schedule
// triggers in this repo are therefore a declared fallback, never a
// freshness mechanism, and the registry must not call a loop
// "scheduled" on the strength of its cron declaration.
//
// The primary trigger is this module, driven by the fleet-hosted
// Worker's existing Cloudflare cron (`*/5 * * * *`, wrangler.toml):
// every tick, each loop is read back from the Actions API and a
// `workflow_dispatch` is issued only when the loop is due. The loops
// are idempotent with bounded batches and per-loop concurrency
// groups, so a duplicate dispatch costs one caught-up run; the
// guards below keep duplicates from being issued at all:
//
//   - a queued/running run for the loop stands the tick down;
//   - a run created within the loop's interval stands it down
//     (any event counts — a manual dispatch resets the cadence);
//   - a scheduler dispatch recorded in KV within the interval
//     stands it down even if the run list read is stale;
//   - until this trigger has fired a loop once (no recorded
//     dispatch), a tick issues one adoption proof dispatch as soon
//     as no run is active and the latest run is >=20 min old, so
//     the trigger proves itself per loop instead of being claimed.
//     Manual dispatches by other lanes therefore cannot starve the
//     proof by perpetually resetting the cadence clock; after the
//     proof dispatch the normal interval guard governs.
//
// Watchdog read-back: after dispatching, the run is matched back
// from the Actions API (dispatchWorkflow's bounded poll); the
// per-loop outcome — checked/due/skipped/dispatched, run id and
// URL, latest run event — is written to FEED_KV under
// `atlas-scheduler:v1:<loop>` plus an aggregate
// `atlas-scheduler:v1:status`, and logged counts-only. A loop is
// only "scheduled" once that read-back names a run this trigger
// fired. One loop's failure never blocks the others; failures are
// recorded in state and retried next interval, never thrown into
// the feed builder sharing the tick.
//
// Cadences mirror the workflows' declared crons and the neuron
// allocation in doc/fleet-schedule-registry.md: ingestion is
// twice-hourly (its densified 12,42 cron), enrichment and the
// Snowflake embeddings backfill hourly, the rest 6-hourly. The
// Workers-AI loops keep their per-run neuron caps, so this trigger
// cannot spend past the allocation by firing more often than the
// cadence the allocation was cut for.

import type { FeedKvNamespaceLike } from "./feed-door.ts";
import type {
  GitHubDispatchWorkflowInput,
  GitHubDispatchWorkflowResult,
  GitHubListOpts,
  GitHubPaginatedResult,
} from "./github.ts";

/** The narrow GitHub surface the scheduler needs: the App-rotation
 * writer in production (never the fixture — worker.ts only wires
 * this when real App configuration is present). */
export interface AtlasSchedulerGitHub {
  listWorkflowRuns?(
    repo: string,
    opts?: GitHubListOpts & { workflowId?: string; branch?: string; status?: string },
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  dispatchWorkflow(
    repo: string,
    input: GitHubDispatchWorkflowInput,
    opts?: { allowAnyWorkflow?: boolean },
  ): Promise<GitHubDispatchWorkflowResult>;
}

export interface AtlasLoop {
  /** Registry/loop name, e.g. "atlas-ingestion". */
  name: string;
  /** Workflow filename dispatched on the default branch. */
  workflowId: string;
  /** Minimum minutes between run creations for this loop. */
  intervalMinutes: number;
}

export const ATLAS_REPO = "developing-today/code";
export const ATLAS_REF = "main";

/** Compile-time loop table (#37326/#37340). Adding a loop here is
 * the adoption act: it gets the first-tick proof dispatch and the
 * watchdog read-back automatically. */
export const ATLAS_LOOPS: readonly AtlasLoop[] = [
  { name: "atlas-ingestion", workflowId: "atlas-ingestion.yml", intervalMinutes: 30 },
  { name: "atlas-enrichment", workflowId: "atlas-enrichment.yml", intervalMinutes: 60 },
  { name: "atlas-embeddings", workflowId: "atlas-embeddings.yml", intervalMinutes: 60 },
  { name: "atlas-summaries", workflowId: "atlas-summaries.yml", intervalMinutes: 360 },
  { name: "atlas-tagging", workflowId: "atlas-tagging.yml", intervalMinutes: 360 },
  { name: "atlas-entity-linking", workflowId: "atlas-entity-linking.yml", intervalMinutes: 360 },
  { name: "atlas-dedup", workflowId: "atlas-dedup.yml", intervalMinutes: 360 },
] as const;

/** First-tick adoption dispatch is suppressed when a run was created
 * this recently: the loop is demonstrably alive and the cadence
 * guard takes over from that run. Also bounds KV-state loss to at
 * most one extra dispatch per loop. */
export const BOOTSTRAP_MIN_AGE_MINUTES = 20;

/** After a failed tick (e.g. dispatch refused), wait this long
 * before retrying the loop instead of hammering every 5 min. */
export const ERROR_BACKOFF_MINUTES = 30;

const ACTIVE_STATUSES = new Set(["queued", "in_progress", "waiting", "requested", "pending"]);
const STATE_PREFIX = "atlas-scheduler:v1:";
export const ATLAS_SCHEDULER_STATUS_KEY = `${STATE_PREFIX}status`;

export type AtlasLoopOutcome =
  | "dispatched"
  | "dispatched-pending-readback"
  | "skipped-active"
  | "skipped-fresh"
  | "skipped-recent-dispatch"
  | "skipped-error-backoff"
  | "error";

export interface AtlasLoopState {
  loop: string;
  workflowId: string;
  intervalMinutes: number;
  checkedAt: string;
  outcome: AtlasLoopOutcome;
  /** True while this trigger has never fired the loop (adoption
   * proof still pending). */
  bootstrap: boolean;
  latestRunId: number | null;
  latestRunEvent: string | null;
  latestRunStatus: string | null;
  latestRunCreatedAt: string | null;
  /** Last dispatch this trigger issued (carried across ticks). */
  lastDispatchAt: string | null;
  lastDispatchRunId: number | null;
  lastDispatchRunUrl: string | null;
  error: string | null;
}

export interface AtlasSchedulerReport {
  checkedAt: string;
  repo: string;
  loops: AtlasLoopState[];
  dispatched: number;
  skipped: number;
  errors: number;
}

interface RunSummary {
  id: number | null;
  status: string | null;
  event: string | null;
  createdAtMs: number | null;
  createdAt: string | null;
}

function summarizeRun(raw: Record<string, unknown>): RunSummary {
  const createdAt = typeof raw["created_at"] === "string" ? raw["created_at"] : null;
  const createdAtMs = createdAt ? Date.parse(createdAt) : Number.NaN;
  return {
    id: typeof raw["id"] === "number" ? raw["id"] : null,
    status: typeof raw["status"] === "string" ? raw["status"] : null,
    event: typeof raw["event"] === "string" ? raw["event"] : null,
    createdAtMs: Number.isFinite(createdAtMs) ? createdAtMs : null,
    createdAt,
  };
}

async function readState(kv: FeedKvNamespaceLike, loop: AtlasLoop): Promise<AtlasLoopState | null> {
  try {
    const raw = await kv.get(`${STATE_PREFIX}${loop.name}`);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<AtlasLoopState>;
    return typeof parsed.checkedAt === "string" ? (parsed as AtlasLoopState) : null;
  } catch {
    return null;
  }
}

async function tickLoop(
  github: AtlasSchedulerGitHub,
  kv: FeedKvNamespaceLike,
  loop: AtlasLoop,
  repo: string,
  now: Date,
): Promise<AtlasLoopState> {
  const nowMs = now.getTime();
  const intervalMs = loop.intervalMinutes * 60_000;
  const prior = await readState(kv, loop);
  const state: AtlasLoopState = {
    loop: loop.name,
    workflowId: loop.workflowId,
    intervalMinutes: loop.intervalMinutes,
    checkedAt: now.toISOString(),
    outcome: "error",
    bootstrap: !prior?.lastDispatchAt,
    latestRunId: null,
    latestRunEvent: null,
    latestRunStatus: null,
    latestRunCreatedAt: null,
    lastDispatchAt: prior?.lastDispatchAt ?? null,
    lastDispatchRunId: prior?.lastDispatchRunId ?? null,
    lastDispatchRunUrl: prior?.lastDispatchRunUrl ?? null,
    error: null,
  };
  try {
    const priorCheckedMs = prior?.checkedAt ? Date.parse(prior.checkedAt) : Number.NaN;
    if (
      prior?.outcome === "error" &&
      Number.isFinite(priorCheckedMs) &&
      nowMs - priorCheckedMs < ERROR_BACKOFF_MINUTES * 60_000
    ) {
      state.outcome = "skipped-error-backoff";
      state.error = prior.error ?? null;
      // Keep the original error tick's timestamp so the backoff
      // window is measured from the failure, not extended by
      // each backoff tick rewriting state.
      state.checkedAt = prior.checkedAt;
      return state;
    }
    if (!github.listWorkflowRuns) {
      throw new Error("github surface has no listWorkflowRuns; refusing to dispatch blind");
    }
    // bypassCache: a stale ETag-cached run list is exactly how a
    // duplicate dispatch would be issued.
    const runs = await github.listWorkflowRuns(repo, {
      workflowId: loop.workflowId,
      perPage: 5,
      bypassCache: true,
    });
    const summaries = runs.items.map(summarizeRun);
    const latest = summaries[0] ?? null;
    if (latest) {
      state.latestRunId = latest.id;
      state.latestRunEvent = latest.event;
      state.latestRunStatus = latest.status;
      state.latestRunCreatedAt = latest.createdAt;
    }
    const active = summaries.some((r) => r.status !== null && ACTIVE_STATUSES.has(r.status));
    if (active) {
      state.outcome = "skipped-active";
      return state;
    }
    const lastDispatchMs = state.lastDispatchAt ? Date.parse(state.lastDispatchAt) : Number.NaN;
    if (Number.isFinite(lastDispatchMs) && nowMs - lastDispatchMs < intervalMs) {
      state.outcome = "skipped-recent-dispatch";
      return state;
    }
    const latestAgeMs = latest?.createdAtMs != null ? nowMs - latest.createdAtMs : null;
    const due = latestAgeMs === null || latestAgeMs >= intervalMs;
    const bootstrapDue =
      state.bootstrap && (latestAgeMs === null || latestAgeMs >= BOOTSTRAP_MIN_AGE_MINUTES * 60_000);
    if (!due && !bootstrapDue) {
      state.outcome = "skipped-fresh";
      return state;
    }
    // The workflow list is a compile-time constant above, so the
    // internal caller dispatches with allowAnyWorkflow rather than
    // widening the externally reachable MCP dispatch allowlist.
    const result = await github.dispatchWorkflow(
      repo,
      { workflowId: loop.workflowId, ref: ATLAS_REF, pollForRunMs: 20_000, pollIntervalMs: 1_000 },
      { allowAnyWorkflow: true },
    );
    state.lastDispatchAt = now.toISOString();
    state.lastDispatchRunId = result.runId;
    state.lastDispatchRunUrl = result.runUrl;
    state.outcome = result.matchStatus === "matched" && result.runId !== null
      ? "dispatched"
      : "dispatched-pending-readback";
    if (result.runId !== null) {
      state.latestRunId = result.runId;
      state.latestRunEvent = "workflow_dispatch";
    }
    return state;
  } catch (err) {
    state.outcome = "error";
    state.error = err instanceof Error ? err.message : String(err);
    return state;
  } finally {
    // Watchdog read-back record. A KV write failure must not mask
    // the tick outcome; the BOOTSTRAP_MIN_AGE guard bounds the
    // re-dispatch risk if state is lost.
    try {
      await kv.put(`${STATE_PREFIX}${loop.name}`, JSON.stringify(state));
    } catch {
      // logged by the caller's summary counts only
    }
  }
}

/** One scheduler tick over every atlas loop. Never throws: per-loop
 * failures land in the report and in KV state. */
export async function runAtlasScheduler(
  github: AtlasSchedulerGitHub,
  kv: FeedKvNamespaceLike,
  now: Date = new Date(),
  repo: string = ATLAS_REPO,
  loops: readonly AtlasLoop[] = ATLAS_LOOPS,
): Promise<AtlasSchedulerReport> {
  const states: AtlasLoopState[] = [];
  for (const loop of loops) {
    states.push(await tickLoop(github, kv, loop, repo, now));
  }
  const report: AtlasSchedulerReport = {
    checkedAt: now.toISOString(),
    repo,
    loops: states,
    dispatched: states.filter((s) => s.outcome.startsWith("dispatched")).length,
    skipped: states.filter((s) => s.outcome.startsWith("skipped")).length,
    errors: states.filter((s) => s.outcome === "error").length,
  };
  try {
    await kv.put(ATLAS_SCHEDULER_STATUS_KEY, JSON.stringify(report));
  } catch {
    // aggregate record is best-effort; per-loop state already written
  }
  return report;
}

/** Read the aggregate watchdog record for the public status route.
 * Counts, outcomes and run ids only — the same record the tick
 * writes; null when no tick has recorded yet. */
export async function readAtlasSchedulerStatus(
  kv: FeedKvNamespaceLike,
): Promise<AtlasSchedulerReport | null> {
  try {
    const raw = await kv.get(ATLAS_SCHEDULER_STATUS_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<AtlasSchedulerReport>;
    return Array.isArray(parsed.loops) && typeof parsed.checkedAt === "string"
      ? (parsed as AtlasSchedulerReport)
      : null;
  } catch {
    return null;
  }
}
