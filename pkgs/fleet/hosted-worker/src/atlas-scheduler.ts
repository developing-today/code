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
//   - a completed run whose conclusion is `failure` or `cancelled`
//     is due again after a short backoff measured from its
//     `updated_at` (falling back to `created_at`), bypassing both
//     the fresh-run guard and the recorded-recent-dispatch guard:
//     the dispatched run failing minutes later is exactly the case
//     the interval guard would otherwise strand. Retries are bounded
//     by the consecutive failure streak at the head of the run list
//     (initial + two retries for ordinary loops). The neuron-capped
//     Workers-AI loops (summaries/tagging/enrichment) get one retry
//     only, and only when the failed run provably never started its
//     batch step (Jobs API step named `Run ... batch` with a
//     `started_at`), so a retry cannot double-spend the neuron slice;
//     missing jobs data fails closed. Other conclusions (success,
//     skipped, neutral, timed_out, ...) get no early retry.
//
// Watchdog read-back: after dispatching, the run is matched back
// from the Actions API (dispatchWorkflow's bounded poll); the
// per-loop outcome — checked/due/skipped/dispatched, run id and
// URL, latest run event — is written to FEED_KV under
// `atlas-scheduler:v1:<loop>` plus an aggregate
// `atlas-scheduler:v1:status`, and logged counts-only. A loop is
// only "scheduled" once that read-back names a run this trigger
// fired. One loop's failure never blocks the others; failures are
// recorded in state, failed runs get the bounded short-backoff retry
// above, and everything else waits for the normal interval, never
// thrown into the feed builder sharing the tick.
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
  /** Optional Jobs API read used by the neuron-capped loops to prove
   * a failed run never started its batch step before an early retry.
   * Absent/erroring => fail closed (no early retry). */
  listWorkflowRunJobs?(repo: string, runId: number): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
}

export interface AtlasLoop {
  /** Registry/loop name, e.g. "atlas-ingestion". */
  name: string;
  /** Workflow filename dispatched on the default branch. */
  workflowId: string;
  /** Minimum minutes between run creations for this loop. */
  intervalMinutes: number;
  /** Workers-AI neuron reservation per run, where the loop spends
   * neurons. Present => cap-aware failure retry (one retry, and only
   * when the failed run never reached its batch step). */
  neuronCapPerRun?: number;
}

export const ATLAS_REPO = "developing-today/code";
export const ATLAS_REF = "main";

/** Compile-time loop table (#37326/#37340). Adding a loop here is
 * the adoption act: it gets the first-tick proof dispatch and the
 * watchdog read-back automatically. */
export const ATLAS_LOOPS: readonly AtlasLoop[] = [
  { name: "atlas-ingestion", workflowId: "atlas-ingestion.yml", intervalMinutes: 30 },
  { name: "atlas-enrichment", workflowId: "atlas-enrichment.yml", intervalMinutes: 60, neuronCapPerRun: 41 },
  { name: "atlas-embeddings", workflowId: "atlas-embeddings.yml", intervalMinutes: 60 },
  { name: "atlas-summaries", workflowId: "atlas-summaries.yml", intervalMinutes: 360, neuronCapPerRun: 625 },
  { name: "atlas-tagging", workflowId: "atlas-tagging.yml", intervalMinutes: 360, neuronCapPerRun: 375 },
  { name: "atlas-entity-linking", workflowId: "atlas-entity-linking.yml", intervalMinutes: 360 },
  { name: "atlas-dedup", workflowId: "atlas-dedup.yml", intervalMinutes: 360 },
] as const;

/** First-tick adoption dispatch is suppressed when a run was created
 * this recently: the loop is demonstrably alive and the cadence
 * guard takes over from that run. Also bounds KV-state loss to at
 * most one extra dispatch per loop. */
export const BOOTSTRAP_MIN_AGE_MINUTES = 20;

/** After a failed tick (e.g. dispatch refused), wait this long
 * before retrying the loop instead of hammering every 5 min. Also the
 * cap for the failure-run retry backoff below. */
export const ERROR_BACKOFF_MINUTES = 30;

/** Ordinary loops retry a failed/cancelled completed run after the
 * backoff while its consecutive-failure streak is below this bound
 * (initial run + two retries). */
export const FAILURE_RETRY_MAX_CONSECUTIVE_FAILURES = 3;

/** Neuron-capped Workers-AI loops allow only one retry (initial run +
 * one), and only when the failed run never started its batch step. */
export const NEURON_FAILURE_RETRY_MAX_CONSECUTIVE_FAILURES = 2;

/** Job-step name that proves a neuron-capped run reached its batch
 * step (e.g. "Run summaries batch", "Run tagging batch (...)"). */
export const NEURON_BATCH_STEP_RE = /^Run .* batch/;

const ACTIVE_STATUSES = new Set(["queued", "in_progress", "waiting", "requested", "pending"]);
const FAILURE_CONCLUSIONS = new Set(["failure", "cancelled"]);
const STATE_PREFIX = "atlas-scheduler:v1:";
export const ATLAS_SCHEDULER_STATUS_KEY = `${STATE_PREFIX}status`;

export type AtlasLoopOutcome =
  | "dispatched"
  | "dispatched-pending-readback"
  | "skipped-active"
  | "skipped-fresh"
  | "skipped-recent-dispatch"
  | "skipped-error-backoff"
  | "skipped-failure-backoff"
  | "skipped-failure-retry-exhausted"
  | "skipped-neuron-cap"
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
  /** Conclusion of the latest run (`failure`, `cancelled`, ...);
   * null while the latest run is still open or unknown. */
  latestRunConclusion: string | null;
  /** updated_at (or created_at fallback) of the latest run. */
  latestRunUpdatedAt: string | null;
  /** Completed failure/cancelled runs at the head of the run list. */
  consecutiveFailures: number;
  /** Why an early failure retry was or was not issued. */
  failureRetryReason: string | null;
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
  /** Aggregate failure outlook: latest-run conclusion/timestamp are
   * the newest across loops; consecutiveFailures is the total open
   * failure streak; failureRetryReason joins the per-loop reasons. */
  latestRunConclusion: string | null;
  latestRunUpdatedAt: string | null;
  consecutiveFailures: number;
  failureRetryReason: string | null;
}

interface RunSummary {
  id: number | null;
  status: string | null;
  conclusion: string | null;
  event: string | null;
  createdAtMs: number | null;
  createdAt: string | null;
  updatedAtMs: number | null;
  updatedAt: string | null;
}

function parseTimestamp(value: unknown): { iso: string | null; ms: number | null } {
  if (typeof value !== "string") return { iso: null, ms: null };
  const ms = Date.parse(value);
  return Number.isFinite(ms) ? { iso: value, ms } : { iso: null, ms: null };
}

function summarizeRun(raw: Record<string, unknown>): RunSummary {
  const created = parseTimestamp(raw["created_at"]);
  const updated = parseTimestamp(raw["updated_at"]);
  return {
    id: typeof raw["id"] === "number" ? raw["id"] : null,
    status: typeof raw["status"] === "string" ? raw["status"] : null,
    conclusion: typeof raw["conclusion"] === "string" ? raw["conclusion"] : null,
    event: typeof raw["event"] === "string" ? raw["event"] : null,
    createdAtMs: created.ms,
    createdAt: created.iso,
    updatedAtMs: updated.ms,
    updatedAt: updated.iso,
  };
}

function isFailureConclusion(conclusion: string | null): boolean {
  return conclusion !== null && FAILURE_CONCLUSIONS.has(conclusion);
}

/** Completed failure/cancelled runs at the head of the run list. */
function countConsecutiveFailures(summaries: readonly RunSummary[]): number {
  let count = 0;
  for (const run of summaries) {
    if (run.status === "completed" && isFailureConclusion(run.conclusion)) count += 1;
    else break;
  }
  return count;
}

/** Short retry backoff: capped at ERROR_BACKOFF_MINUTES and never
 * more than half the loop interval. */
export function failureRetryBackoffMs(loop: AtlasLoop): number {
  return Math.min(ERROR_BACKOFF_MINUTES, loop.intervalMinutes / 2) * 60_000;
}

function normalizeLoopState(raw: Partial<AtlasLoopState>): AtlasLoopState | null {
  if (typeof raw.checkedAt !== "string") return null;
  return {
    ...raw,
    latestRunConclusion: raw.latestRunConclusion ?? null,
    latestRunUpdatedAt: raw.latestRunUpdatedAt ?? null,
    consecutiveFailures: typeof raw.consecutiveFailures === "number" ? raw.consecutiveFailures : 0,
    failureRetryReason: raw.failureRetryReason ?? null,
  } as AtlasLoopState;
}

async function readState(kv: FeedKvNamespaceLike, loop: AtlasLoop): Promise<AtlasLoopState | null> {
  try {
    const raw = await kv.get(`${STATE_PREFIX}${loop.name}`);
    if (!raw) return null;
    return normalizeLoopState(JSON.parse(raw) as Partial<AtlasLoopState>);
  } catch {
    return null;
  }
}

interface NeuronBatchCheck {
  outcome: "started" | "not-started" | "unavailable";
  stepName: string | null;
  reason: string | null;
}

/** Inspect the failed run's jobs for a batch step that actually
 * started. Any missing surface/error/absent step data is
 * `unavailable` (fail closed: no early retry for a neuron loop). */
async function inspectNeuronBatch(
  github: AtlasSchedulerGitHub,
  repo: string,
  runId: number | null,
): Promise<NeuronBatchCheck> {
  if (runId === null) {
    return { outcome: "unavailable", stepName: null, reason: "failed run has no id" };
  }
  if (!github.listWorkflowRunJobs) {
    return { outcome: "unavailable", stepName: null, reason: "jobs surface unavailable" };
  }
  let jobs: GitHubPaginatedResult<Record<string, unknown>>;
  try {
    jobs = await github.listWorkflowRunJobs(repo, runId);
  } catch (err) {
    return {
      outcome: "unavailable",
      stepName: null,
      reason: `jobs fetch failed: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
  let sawSteps = false;
  let startedStep: string | null = null;
  for (const job of Array.isArray(jobs.items) ? jobs.items : []) {
    const steps = job["steps"];
    if (!Array.isArray(steps)) continue;
    for (const rawStep of steps) {
      if (typeof rawStep !== "object" || rawStep === null) continue;
      const step = rawStep as Record<string, unknown>;
      sawSteps = true;
      const name = typeof step["name"] === "string" ? step["name"] : null;
      if (
        name !== null &&
        NEURON_BATCH_STEP_RE.test(name) &&
        step["started_at"] !== null &&
        step["started_at"] !== undefined
      ) {
        startedStep = name;
      }
    }
  }
  if (!sawSteps) {
    return { outcome: "unavailable", stepName: null, reason: "jobs returned no step data" };
  }
  return startedStep !== null
    ? { outcome: "started", stepName: startedStep, reason: null }
    : { outcome: "not-started", stepName: null, reason: null };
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
    latestRunConclusion: null,
    latestRunUpdatedAt: null,
    consecutiveFailures: 0,
    failureRetryReason: null,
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
    // duplicate dispatch would be issued. perPage 10 so a failure
    // streak can be measured at the head of the list.
    const runs = await github.listWorkflowRuns(repo, {
      workflowId: loop.workflowId,
      perPage: 10,
      bypassCache: true,
    });
    const summaries = runs.items.map(summarizeRun);
    const latest = summaries[0] ?? null;
    if (latest) {
      state.latestRunId = latest.id;
      state.latestRunEvent = latest.event;
      state.latestRunStatus = latest.status;
      state.latestRunCreatedAt = latest.createdAt;
      state.latestRunConclusion = latest.conclusion;
      state.latestRunUpdatedAt = latest.updatedAt;
    }
    state.consecutiveFailures = countConsecutiveFailures(summaries);
    const active = summaries.some((r) => r.status !== null && ACTIVE_STATUSES.has(r.status));
    if (active) {
      state.outcome = "skipped-active";
      return state;
    }

    // Failure-retry due-ness. A completed failure/cancelled run on a
    // streak below the bound is due after the short backoff, bypassing
    // both the fresh-run and recorded-dispatch guards. At/above the
    // bound (or a neuron run that may have spent its batch), no early
    // retry: fall through so the normal interval due-ness still
    // applies, with the skip outcome chosen if it is not due.
    const failedRun = latest !== null && latest.status === "completed" && isFailureConclusion(latest.conclusion);
    let earlyRetry = false;
    let pendingSkip: AtlasLoopOutcome | null = null;
    if (failedRun) {
      const retryCap =
        loop.neuronCapPerRun !== undefined
          ? NEURON_FAILURE_RETRY_MAX_CONSECUTIVE_FAILURES
          : FAILURE_RETRY_MAX_CONSECUTIVE_FAILURES;
      if (state.consecutiveFailures >= retryCap) {
        pendingSkip = "skipped-failure-retry-exhausted";
        state.failureRetryReason = `${state.consecutiveFailures} consecutive ${latest.conclusion} runs reached retry cap ${retryCap}`;
      } else {
        let neuronSafe = true;
        if (loop.neuronCapPerRun !== undefined) {
          const batch = await inspectNeuronBatch(github, repo, latest.id);
          if (batch.outcome === "unavailable") {
            neuronSafe = false;
            pendingSkip = "skipped-neuron-cap";
            state.failureRetryReason = `neuron batch-step state unavailable (${batch.reason}); no early retry`;
          } else if (batch.outcome === "started") {
            neuronSafe = false;
            pendingSkip = "skipped-neuron-cap";
            state.failureRetryReason = `neuron batch step already started (${batch.stepName}); no early retry`;
          }
        }
        if (neuronSafe) {
          const retryFromMs = latest.updatedAtMs ?? latest.createdAtMs;
          if (retryFromMs === null) {
            pendingSkip = "skipped-failure-backoff";
            state.failureRetryReason = "failed run has no usable timestamp; not eligible for early retry";
          } else if (nowMs - retryFromMs >= failureRetryBackoffMs(loop)) {
            earlyRetry = true;
            state.failureRetryReason = "failed run due for bounded retry after backoff";
          } else {
            state.outcome = "skipped-failure-backoff";
            state.failureRetryReason = "failed-run retry backoff has not elapsed";
            return state;
          }
        }
      }
    }

    if (!earlyRetry) {
      const lastDispatchMs = state.lastDispatchAt ? Date.parse(state.lastDispatchAt) : Number.NaN;
      if (Number.isFinite(lastDispatchMs) && nowMs - lastDispatchMs < intervalMs) {
        state.outcome = pendingSkip ?? "skipped-recent-dispatch";
        return state;
      }
      const latestAgeMs = latest?.createdAtMs != null ? nowMs - latest.createdAtMs : null;
      const due = latestAgeMs === null || latestAgeMs >= intervalMs;
      const bootstrapDue =
        pendingSkip === null &&
        state.bootstrap &&
        (latestAgeMs === null || latestAgeMs >= BOOTSTRAP_MIN_AGE_MINUTES * 60_000);
      if (!due && !bootstrapDue) {
        state.outcome = pendingSkip ?? "skipped-fresh";
        return state;
      }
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
    state.outcome =
      result.matchStatus === "matched" && result.runId !== null ? "dispatched" : "dispatched-pending-readback";
    // The latest-run record now describes the NEW run, not the failed
    // run that triggered this dispatch: conclusion unknown (null)
    // until the watchdog reads it back.
    state.latestRunId = result.runId;
    state.latestRunEvent = "workflow_dispatch";
    state.latestRunStatus = null;
    state.latestRunCreatedAt = now.toISOString();
    state.latestRunConclusion = null;
    state.latestRunUpdatedAt = null;
    state.consecutiveFailures = 0;
    if (!earlyRetry) state.failureRetryReason = null;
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

/** Aggregate failure outlook across loop states: newest run for the
 * conclusion/timestamp, total open failure streak, joined reasons. */
function aggregateFailureFields(
  states: readonly AtlasLoopState[],
): Pick<
  AtlasSchedulerReport,
  "latestRunConclusion" | "latestRunUpdatedAt" | "consecutiveFailures" | "failureRetryReason"
> {
  let newest: AtlasLoopState | null = null;
  let newestMs = Number.NEGATIVE_INFINITY;
  let consecutiveFailures = 0;
  const reasons: string[] = [];
  for (const state of states) {
    consecutiveFailures += state.consecutiveFailures;
    const stampMs = parseTimestamp(state.latestRunUpdatedAt ?? state.latestRunCreatedAt).ms;
    if (stampMs !== null && stampMs > newestMs) {
      newestMs = stampMs;
      newest = state;
    }
    if (state.failureRetryReason) reasons.push(`${state.loop}: ${state.failureRetryReason}`);
  }
  return {
    latestRunConclusion: newest?.latestRunConclusion ?? null,
    latestRunUpdatedAt: newest?.latestRunUpdatedAt ?? null,
    consecutiveFailures,
    failureRetryReason: reasons.length > 0 ? reasons.join("; ") : null,
  };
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
    ...aggregateFailureFields(states),
  };
  try {
    await kv.put(ATLAS_SCHEDULER_STATUS_KEY, JSON.stringify(report));
  } catch {
    // aggregate record is best-effort; per-loop state already written
  }
  return report;
}

/** Read the aggregate watchdog record for the public status route.
 * Counts, outcomes, run ids and failure outlook — the same record the
 * tick writes; null when no tick has recorded yet. Older records
 * missing the failure fields are defaulted for compatibility. */
export async function readAtlasSchedulerStatus(kv: FeedKvNamespaceLike): Promise<AtlasSchedulerReport | null> {
  try {
    const raw = await kv.get(ATLAS_SCHEDULER_STATUS_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<AtlasSchedulerReport>;
    if (!Array.isArray(parsed.loops) || typeof parsed.checkedAt !== "string") return null;
    const loops = parsed.loops
      .map((loop) => normalizeLoopState(loop))
      .filter((loop): loop is AtlasLoopState => loop !== null);
    return {
      ...(parsed as AtlasSchedulerReport),
      loops,
      latestRunConclusion: parsed.latestRunConclusion ?? null,
      latestRunUpdatedAt: parsed.latestRunUpdatedAt ?? null,
      consecutiveFailures: typeof parsed.consecutiveFailures === "number" ? parsed.consecutiveFailures : 0,
      failureRetryReason: parsed.failureRetryReason ?? null,
    };
  } catch {
    return null;
  }
}
