/**
 * GitHub App check-run orchestrator with Blacksmith-first runner placement
 * and automatic GitHub-hosted fallback.
 *
 * Policy note: P0-7 / #37008 (2027-01-02) explicitly superseded the 2026-12-28
 * #34917/#34932 Blacksmith disable and #37192 regression per owner directive
 * (Requests #15 & #41). Do not revert to GitHub-only placement.
 *
 * Reuses the fleet GitHub App (5612056) installation-token helpers from
 * src/dispatch.ts so endpoint/app wiring stays single-point config.
 *
 * Flow:
 *   1. orchestrateCheckDispatch(): creates a queued Check Run via the
 *      target repo's installation token (fail-open with warning if the App
 *      does not yet hold checks:write), dispatches
 *      .github/workflows/fleet-check-orchestrator.yml on
 *      developing-today/code@main, and persists tracking state in
 *      fleet-queue (github_app_check_runs).
 *   2. reconcileCheckOnWorkflowRun(): on completed workflow_run webhooks,
 *      triggers automatic Blacksmith -> GitHub-hosted fallback on
 *      startup_failure (once), otherwise inspects run jobs and PATCHes the
 *      Check Run green/red with a concise failure summary.
 *   3. runCheckReconcilerSweep(): runs on the 5-minute cron to link missing
 *      workflow_run_ids, trigger automatic Blacksmith -> GitHub-hosted
 *      fallback when a Blacksmith run stays queued past
 *      CHECK_BLACKSMITH_FALLBACK_MS (default 5 min), and finish Check Runs
 *      if a completion webhook was missed.
 *   4. reportManualCheckRun(): lets manually dispatched
 *      fleet-check-orchestrator.yml runs register/complete a Check Run
 *      via the GitHub App through POST /admin/checks/report.
 */
import { Turso, iArg, tArg, type TursoArg } from "./turso";
import { queueNow } from "./sink";
import { FLEET_REPOS } from "./policy";
import {
  getInstallationTokenForOwner,
  ghJson,
  parseGitHubAppConfig,
  wrapGitHubFetch,
  type FetchFn,
  type SyncDispatchEnv,
} from "./dispatch";
import type { Stmt } from "./sync_queue";

export const CHECK_ORCHESTRATOR_WORKFLOW_REPO = "developing-today/code";
export const CHECK_ORCHESTRATOR_WORKFLOW_FILE = "fleet-check-orchestrator.yml";
export const CHECK_ORCHESTRATOR_WORKFLOW_REF = "main";
export const CHECK_ORCHESTRATOR_NAME_PREFIX = "fleet-check-orchestrator";
export const DEFAULT_BLACKSMITH_FALLBACK_MS = 5 * 60_000;

export type RunnerProvider = "blacksmith" | "github";

export interface CheckOrchestratorEnv extends SyncDispatchEnv {
  /** Set to "on" to automatically dispatch checks on enrolled push/PR webhooks. */
  CHECK_ORCHESTRATOR_ENABLED?: string;
  /** Optional comma-separated override for enrolled repos (defaults to FLEET_REPOS). */
  CHECK_ORCHESTRATOR_REPOS?: string;
  /** Queued-time threshold (ms) before a Blacksmith run falls back to ubuntu-24.04. */
  CHECK_BLACKSMITH_FALLBACK_MS?: string;
}

export const CHECK_RUNS_DDL = `CREATE TABLE IF NOT EXISTS github_app_check_runs (
  dispatch_id TEXT PRIMARY KEY,
  repo TEXT NOT NULL,
  head_sha TEXT NOT NULL,
  head_branch TEXT,
  pr_number INTEGER,
  profile TEXT NOT NULL,
  trigger_source TEXT NOT NULL,
  runner TEXT NOT NULL,
  fallback_used INTEGER NOT NULL DEFAULT 0,
  check_run_id INTEGER,
  workflow_run_id INTEGER,
  status TEXT NOT NULL,
  conclusion TEXT,
  dispatched_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
)`;

export interface CheckRunRecord {
  dispatch_id: string;
  repo: string;
  head_sha: string;
  head_branch: string | null;
  pr_number: number | null;
  profile: string;
  trigger_source: string;
  runner: RunnerProvider;
  fallback_used: number;
  check_run_id: number | null;
  workflow_run_id: number | null;
  status: string;
  conclusion: string | null;
  dispatched_at: string;
  updated_at: string;
}

export interface CheckDispatchInput {
  repo: string;
  headSha: string;
  headBranch?: string | null;
  /** PR source repository. Absent for missing or deleted forks. */
  headRepo?: string;
  prNumber?: number | null;
  profile?: string;
  triggerSource: string;
  requestedRunner?: string | null;
  command?: string | null;
}

export interface CheckDispatchResult {
  ok: boolean;
  configured: boolean;
  dispatchId: string | null;
  repo: string;
  headSha: string;
  profile: string;
  runner: RunnerProvider;
  checkRunId: number | null;
  dispatched: boolean;
  permissionWarning?: string;
  error?: string;
}

export interface ManualCheckReportInput {
  repo: string;
  sha: string;
  profile: string;
  status: "queued" | "in_progress" | "completed";
  conclusion?: string | null;
  runUrl?: string | null;
  summary?: string | null;
  failures?: string[];
  checkRunId?: number | null;
}

export interface ReconcileSweepSummary {
  configured: boolean;
  checked: number;
  linked: number;
  fallbacks: number;
  completed: number;
  waiting: number;
  errors: number;
}

export function getEnrolledCheckRepos(env: CheckOrchestratorEnv): Set<string> {
  const raw = (env.CHECK_ORCHESTRATOR_REPOS ?? "").trim();
  if (!raw) return new Set(FLEET_REPOS);
  return new Set(
    raw
      .split(",")
      .map((s) => s.trim())
      .filter((s) => s.length > 0),
  );
}

export function selectRunner(repo: string, requested?: string | null): RunnerProvider {
  // P0-7 / #37008 (2027-01-02) explicitly superseded the 2026-12-28
  // #34917/#34932 disable and #37192 regression per owner directive
  // (Requests #15 & #41): Blacksmith-first for developing-today/* and
  // developing-today-forks/* with automatic 5m/startup_failure fallback
  // to ubuntu-24.04; GitHub-hosted for dezren39/* and other owners.
  const norm = (requested ?? "").trim().toLowerCase();
  if (norm === "blacksmith" || norm === "github") return norm;
  if (repo.startsWith("developing-today/") || repo.startsWith("developing-today-forks/")) {
    return "blacksmith";
  }
  return "github";
}

function runnerLabel(runner: RunnerProvider): string {
  return runner === "blacksmith" ? "blacksmith-4vcpu-ubuntu-2404" : "ubuntu-24.04";
}

function fallbackThresholdMs(env: CheckOrchestratorEnv): number {
  const parsed = Number(env.CHECK_BLACKSMITH_FALLBACK_MS ?? "");
  return Number.isFinite(parsed) && parsed > 0 ? Math.floor(parsed) : DEFAULT_BLACKSMITH_FALLBACK_MS;
}

function generateDispatchId(headSha: string, nowMs: number): string {
  const shortSha = headSha.slice(0, 7) || "unknown";
  const rand = Math.random().toString(36).slice(2, 8);
  return `chk-${shortSha}-${nowMs}-${rand}`;
}

function cellText(row: TursoArg[], idx: number): string | null {
  const cell = row[idx];
  return !cell || cell.type === "null" ? null : "value" in cell ? String(cell.value) : null;
}

function cellInt(row: TursoArg[], idx: number): number | null {
  const t = cellText(row, idx);
  if (t === null) return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

function rowToRecord(r: TursoArg[]): CheckRunRecord | null {
  const dispatch_id = cellText(r, 0);
  const repo = cellText(r, 1);
  const head_sha = cellText(r, 2);
  if (!dispatch_id || !repo || !head_sha) return null;
  const runnerRaw = cellText(r, 7);
  return {
    dispatch_id,
    repo,
    head_sha,
    head_branch: cellText(r, 3),
    pr_number: cellInt(r, 4),
    profile: cellText(r, 5) ?? "auto",
    trigger_source: cellText(r, 6) ?? "unknown",
    runner: runnerRaw === "blacksmith" ? "blacksmith" : "github",
    fallback_used: cellInt(r, 8) ?? 0,
    check_run_id: cellInt(r, 9),
    workflow_run_id: cellInt(r, 10),
    status: cellText(r, 11) ?? "queued",
    conclusion: cellText(r, 12),
    dispatched_at: cellText(r, 13) ?? "",
    updated_at: cellText(r, 14) ?? "",
  };
}

const SELECT_CHECK_COLS = `dispatch_id, repo, head_sha, head_branch, pr_number, profile, trigger_source, runner, fallback_used, check_run_id, workflow_run_id, status, conclusion, dispatched_at, updated_at`;

function upsertCheckRunStmt(rec: CheckRunRecord): Stmt {
  return {
    sql: `INSERT INTO github_app_check_runs (${SELECT_CHECK_COLS})
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          ON CONFLICT(dispatch_id) DO UPDATE SET
            runner = excluded.runner,
            fallback_used = excluded.fallback_used,
            check_run_id = excluded.check_run_id,
            workflow_run_id = excluded.workflow_run_id,
            status = excluded.status,
            conclusion = excluded.conclusion,
            dispatched_at = excluded.dispatched_at,
            updated_at = excluded.updated_at`,
    args: [
      tArg(rec.dispatch_id),
      tArg(rec.repo),
      tArg(rec.head_sha),
      tArg(rec.head_branch),
      iArg(rec.pr_number),
      tArg(rec.profile),
      tArg(rec.trigger_source),
      tArg(rec.runner),
      iArg(rec.fallback_used),
      iArg(rec.check_run_id),
      iArg(rec.workflow_run_id),
      tArg(rec.status),
      tArg(rec.conclusion),
      tArg(rec.dispatched_at),
      tArg(rec.updated_at),
    ],
  };
}

async function ensureTable(env: CheckOrchestratorEnv): Promise<Turso> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.execute(CHECK_RUNS_DDL);
  return q;
}

async function dispatchWorkflow(
  workflowToken: string,
  fetchFn: FetchFn,
  args: {
    repo: string;
    ref: string;
    sha: string;
    profile: string;
    runner: RunnerProvider;
    dispatchId: string;
    checkRunId: number | null;
    command?: string | null;
  },
): Promise<{ ok: boolean; status: number }> {
  const { status } = await ghJson(
    workflowToken,
    `https://api.github.com/repos/${CHECK_ORCHESTRATOR_WORKFLOW_REPO}/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/dispatches`,
    fetchFn,
    {
      method: "POST",
      body: JSON.stringify({
        ref: CHECK_ORCHESTRATOR_WORKFLOW_REF,
        inputs: {
          repo: args.repo,
          ref: args.ref,
          sha: args.sha,
          profile: args.profile,
          runner: args.runner,
          dispatch_id: args.dispatchId,
          check_run_id: args.checkRunId === null ? "" : String(args.checkRunId),
          command: args.command ?? "",
        },
      }),
    },
  );
  return { ok: status === 204, status };
}

function automaticCheckBranch(input: CheckDispatchInput): string | null {
  if (input.command || !input.headBranch) return null;
  if (input.triggerSource === "webhook:push" && input.headBranch.startsWith("refs/heads/")) {
    return input.headBranch.slice("refs/heads/".length) || null;
  }
  if (
    input.repo === input.headRepo &&
    (input.triggerSource === "webhook:pull_request:opened" ||
      input.triggerSource === "webhook:pull_request:synchronize")
  ) {
    return input.headBranch;
  }
  return null;
}

// A push and a same-repo PR event can arrive in either order. Reserve the
// check in one SQLite statement before either GitHub side effect. Only the
// most recent automatic dispatch on this branch counts (A -> B -> A must run).
// The bound also allows a retry after an interrupted Worker invocation.
async function reserveAutomaticCheck(q: Turso, rec: CheckRunRecord, nowMs: number): Promise<boolean> {
  await q.execute(
    "CREATE INDEX IF NOT EXISTS github_app_check_branch ON github_app_check_runs(repo, head_branch, profile, runner, dispatched_at)",
  );
  const claimed = await q.queryText(
    `INSERT INTO github_app_check_runs (${SELECT_CHECK_COLS})
     SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
     WHERE NOT EXISTS (
       SELECT 1 FROM (
         SELECT head_sha, status FROM github_app_check_runs
         WHERE repo = ? AND head_branch = ? AND profile = ? AND runner = ? AND dispatched_at > ?
           AND trigger_source IN ('webhook:push', 'webhook:pull_request:opened', 'webhook:pull_request:synchronize')
         ORDER BY dispatched_at DESC, rowid DESC LIMIT 1
       ) WHERE head_sha = ? AND status IN ('dispatching', 'queued', 'in_progress')
     ) RETURNING dispatch_id`,
    [
      ...upsertCheckRunStmt(rec).args!,
      tArg(rec.repo),
      tArg(rec.head_branch),
      tArg(rec.profile),
      tArg(rec.runner),
      tArg(queueNow(new Date(nowMs - 120_000))),
      tArg(rec.head_sha),
    ],
  );
  return claimed === rec.dispatch_id;
}

export async function orchestrateCheckDispatch(
  env: CheckOrchestratorEnv,
  input: CheckDispatchInput,
  deps: { now?: Date; fetchFn?: FetchFn } = {},
): Promise<CheckDispatchResult> {
  const profile = (input.profile ?? "auto").trim() || "auto";
  const runner = selectRunner(input.repo, input.requestedRunner);
  const config = parseGitHubAppConfig(env);
  if (!config) {
    return {
      ok: false,
      configured: false,
      dispatchId: null,
      repo: input.repo,
      headSha: input.headSha,
      profile,
      runner,
      checkRunId: null,
      dispatched: false,
      error: "github_app_not_configured",
    };
  }
  const now = deps.now ?? new Date();
  const nowMs = now.getTime();
  const nowIso = queueNow(now);
  const fetchFn = wrapGitHubFetch(deps.fetchFn ?? fetch);
  const dispatchId = generateDispatchId(input.headSha, nowMs);

  const repoOwner = input.repo.split("/")[0] ?? "";
  const workflowOwner = CHECK_ORCHESTRATOR_WORKFLOW_REPO.split("/")[0] ?? "";
  const workflowToken = await getInstallationTokenForOwner(config, workflowOwner, fetchFn, nowMs);
  if (!workflowToken) {
    return {
      ok: false,
      configured: true,
      dispatchId,
      repo: input.repo,
      headSha: input.headSha,
      profile,
      runner,
      checkRunId: null,
      dispatched: false,
      error: `no_installation_for_${workflowOwner}`,
    };
  }

  let checkRunId: number | null = null;
  let permissionWarning: string | undefined;
  const repoToken =
    repoOwner === workflowOwner ? workflowToken : await getInstallationTokenForOwner(config, repoOwner, fetchFn, nowMs);
  const auto = profile === "auto" ? automaticCheckBranch(input) : null;
  const q = await ensureTable(env);
  const record: CheckRunRecord = {
    dispatch_id: dispatchId,
    repo: input.repo,
    head_sha: input.headSha,
    head_branch: auto ? "refs/heads/" + auto : (input.headBranch ?? null),
    pr_number: input.prNumber ?? null,
    profile,
    trigger_source: input.triggerSource,
    runner,
    fallback_used: 0,
    check_run_id: null,
    workflow_run_id: null,
    status: "dispatching",
    conclusion: null,
    dispatched_at: nowIso,
    updated_at: nowIso,
  };
  if (auto && !(await reserveAutomaticCheck(q, record, nowMs))) {
    return {
      ok: true,
      configured: true,
      dispatchId: null,
      repo: input.repo,
      headSha: input.headSha,
      profile,
      runner,
      checkRunId: null,
      dispatched: false,
    };
  }

  let dispatched: { ok: boolean; status: number } | undefined;
  try {
    if (repoToken) {
      const { status, body } = await ghJson(
        repoToken,
        `https://api.github.com/repos/${input.repo}/check-runs`,
        fetchFn,
        {
          method: "POST",
          body: JSON.stringify({
            name: `fleet-ci / ${profile}`,
            head_sha: input.headSha,
            external_id: dispatchId,
            status: "queued",
            started_at: nowIso,
            output: {
              title: `Queued on ${runnerLabel(runner)}`,
              summary: `Triggered by \`${input.triggerSource}\` for \`${input.repo}@${input.headSha.slice(0, 7)}\` (dispatch \`${dispatchId}\`).`,
            },
          }),
        },
      );
      if (status === 201 && body && typeof (body as { id?: unknown }).id === "number") {
        checkRunId = (body as { id: number }).id;
      } else if (status === 403) {
        permissionWarning = "checks_write_missing";
      }
    } else {
      permissionWarning = `no_installation_for_${repoOwner}`;
    }

    // The workflow_run delivery can beat the HTTP acknowledgement.
    // Reconciliation must already know which GitHub check it owns.
    if (auto && checkRunId !== null) {
      await q.execute("UPDATE github_app_check_runs SET check_run_id = ? WHERE dispatch_id = ?", [
        iArg(checkRunId),
        tArg(dispatchId),
      ]);
    }
    const ref = (record.head_branch ?? "").trim() || input.headSha;
    dispatched = await dispatchWorkflow(workflowToken, fetchFn, {
      repo: input.repo,
      ref,
      sha: input.headSha,
      profile,
      runner,
      dispatchId,
      checkRunId,
      command: input.command,
    });
  } finally {
    const failed = !dispatched?.ok;
    const result = {
      ...record,
      check_run_id: checkRunId,
      status: failed ? "completed" : "queued",
      conclusion: failed ? "failure" : null,
    };
    let ownsResult = true;
    if (auto) {
      // A workflow_run callback proves acceptance even if the HTTP response
      // was lost. Only the dispatcher that still owns this row may fail it.
      const changed = await q.queryText(
        `UPDATE github_app_check_runs SET check_run_id = ?, status = ?, conclusion = ?
         WHERE dispatch_id = ? AND status = 'dispatching' RETURNING dispatch_id`,
        [iArg(checkRunId), tArg(result.status), tArg(result.conclusion), tArg(dispatchId)],
      );
      ownsResult = changed === dispatchId;
    } else {
      await q.batch([upsertCheckRunStmt(result)]);
    }
    // Do not strand a queued check on a refused workflow dispatch. Release
    // the reservation even when GitHub fails before returning a response.
    if (ownsResult && failed && checkRunId !== null && repoToken) {
      await patchCheckRun(repoToken, fetchFn, input.repo, checkRunId, {
        status: "completed",
        conclusion: "failure",
        completed_at: nowIso,
        output: { title: "Workflow dispatch failed", summary: "GitHub did not acknowledge this workflow dispatch." },
      }).catch(() => false);
    }
  }

  return {
    ok: dispatched.ok,
    configured: true,
    dispatchId,
    repo: input.repo,
    headSha: input.headSha,
    profile,
    runner,
    checkRunId,
    dispatched: dispatched.ok,
    ...(permissionWarning ? { permissionWarning } : {}),
    ...(dispatched.ok ? {} : { error: `workflow_dispatch_http_${dispatched.status}` }),
  };
}

interface JobStep {
  name?: unknown;
  conclusion?: unknown;
}
interface RunJob {
  name?: unknown;
  conclusion?: unknown;
  steps?: unknown;
}

function summarizeFailures(jobs: RunJob[]): { failedCount: number; markdown: string } {
  const failures: string[] = [];
  for (const job of jobs) {
    const conc = typeof job.conclusion === "string" ? job.conclusion : "";
    if (conc === "failure" || conc === "timed_out" || conc === "cancelled" || conc === "startup_failure") {
      const jobName = typeof job.name === "string" ? job.name : "unnamed job";
      const failedSteps = Array.isArray(job.steps)
        ? (job.steps as JobStep[])
            .filter((s) => s.conclusion === "failure" || s.conclusion === "timed_out")
            .map((s) => (typeof s.name === "string" ? s.name : "step"))
        : [];
      const detail = failedSteps.length > 0 ? ` — failed steps: ${failedSteps.join(", ")}` : "";
      failures.push(`- **${jobName}** (\`${conc}\`)${detail}`);
    }
  }
  return {
    failedCount: failures.length,
    markdown: failures.length > 0 ? failures.join("\n") : "No individual job failures were reported.",
  };
}

function mapConclusion(raw: string | null): "success" | "failure" | "cancelled" | "timed_out" | "neutral" {
  switch (raw) {
    case "success":
      return "success";
    case "cancelled":
      return "cancelled";
    case "timed_out":
      return "timed_out";
    case "skipped":
    case "neutral":
      return "neutral";
    default:
      return "failure";
  }
}

async function patchCheckRun(
  repoToken: string,
  fetchFn: FetchFn,
  repo: string,
  checkRunId: number,
  payload: Record<string, unknown>,
): Promise<boolean> {
  const { status } = await ghJson(repoToken, `https://api.github.com/repos/${repo}/check-runs/${checkRunId}`, fetchFn, {
    method: "PATCH",
    body: JSON.stringify(payload),
  });
  return status >= 200 && status < 300;
}

async function triggerFallback(
  env: CheckOrchestratorEnv,
  rec: CheckRunRecord,
  reason: string,
  workflowToken: string,
  repoToken: string | null,
  fetchFn: FetchFn,
  nowIso: string,
): Promise<boolean> {
  if (rec.workflow_run_id !== null) {
    await ghJson(
      workflowToken,
      `https://api.github.com/repos/${CHECK_ORCHESTRATOR_WORKFLOW_REPO}/actions/runs/${rec.workflow_run_id}/cancel`,
      fetchFn,
      { method: "POST" },
    ).catch(() => {});
  }
  const ref = rec.head_branch || rec.head_sha;
  const dispatched = await dispatchWorkflow(workflowToken, fetchFn, {
    repo: rec.repo,
    ref,
    sha: rec.head_sha,
    profile: rec.profile,
    runner: "github",
    dispatchId: rec.dispatch_id,
    checkRunId: rec.check_run_id,
  });
  if (rec.check_run_id !== null && repoToken) {
    await patchCheckRun(repoToken, fetchFn, rec.repo, rec.check_run_id, {
      status: dispatched.ok ? "in_progress" : "completed",
      ...(dispatched.ok ? {} : { conclusion: "failure", completed_at: nowIso }),
      output: {
        title: dispatched.ok ? "Falling back from Blacksmith to ubuntu-24.04" : "Blacksmith fallback dispatch failed",
        summary: `${reason}\n\nRe-dispatched on \`ubuntu-24.04\` (dispatch \`${rec.dispatch_id}\`).`,
      },
    });
  }
  const q = await ensureTable(env);
  await q.batch([
    upsertCheckRunStmt({
      ...rec,
      runner: "github",
      fallback_used: 1,
      workflow_run_id: null,
      status: dispatched.ok ? "queued" : "completed",
      conclusion: dispatched.ok ? null : "failure",
      dispatched_at: nowIso,
      updated_at: nowIso,
    }),
  ]);
  return dispatched.ok;
}

async function completeRecordFromRun(
  env: CheckOrchestratorEnv,
  rec: CheckRunRecord,
  run: { id: number; conclusion: string | null; html_url?: string | null },
  workflowToken: string,
  repoToken: string | null,
  fetchFn: FetchFn,
  nowIso: string,
): Promise<void> {
  const mapped = mapConclusion(run.conclusion);
  let title =
    mapped === "success" ? `Passed on ${runnerLabel(rec.runner)}` : `Failed (${mapped}) on ${runnerLabel(rec.runner)}`;
  let summary =
    mapped === "success"
      ? `All checks in profile \`${rec.profile}\` passed on \`${runnerLabel(rec.runner)}\`${rec.fallback_used ? " (after automatic fallback)" : ""}.`
      : `Profile \`${rec.profile}\` ended with \`${run.conclusion ?? "unknown"}\` on \`${runnerLabel(rec.runner)}\`.`;

  if (mapped !== "success") {
    const { status, body } = await ghJson(
      workflowToken,
      `https://api.github.com/repos/${CHECK_ORCHESTRATOR_WORKFLOW_REPO}/actions/runs/${run.id}/jobs`,
      fetchFn,
    );
    if (status === 200) {
      const jobs = Array.isArray((body as { jobs?: unknown })?.jobs) ? (body as { jobs: RunJob[] }).jobs : [];
      const failInfo = summarizeFailures(jobs);
      title = `${failInfo.failedCount || 1} failure(s) on ${runnerLabel(rec.runner)}`;
      summary = `${summary}\n\n${failInfo.markdown}`;
    }
  }

  if (rec.check_run_id !== null && repoToken) {
    await patchCheckRun(repoToken, fetchFn, rec.repo, rec.check_run_id, {
      status: "completed",
      conclusion: mapped,
      completed_at: nowIso,
      ...(run.html_url ? { details_url: run.html_url } : {}),
      output: { title, summary },
    });
  }

  const q = await ensureTable(env);
  await q.batch([
    upsertCheckRunStmt({
      ...rec,
      workflow_run_id: run.id,
      status: "completed",
      conclusion: mapped,
      updated_at: nowIso,
    }),
  ]);
}

function extractDispatchId(text: string | null | undefined): string | null {
  if (!text) return null;
  const m = /(chk-[A-Za-z0-9_-]+)/.exec(text);
  return m ? m[1] : null;
}

async function findRecordForRun(
  env: CheckOrchestratorEnv,
  runId: number,
  displayTitle: string | null,
): Promise<CheckRunRecord | null> {
  const q = await ensureTable(env);
  const dispatchId = extractDispatchId(displayTitle);
  if (dispatchId) {
    const res = await q.execute(
      `SELECT ${SELECT_CHECK_COLS} FROM github_app_check_runs WHERE dispatch_id = ? LIMIT 1`,
      [tArg(dispatchId)],
    );
    const row = res.response?.result?.rows?.[0];
    if (row) return rowToRecord(row);
  }
  const byRun = await q.execute(
    `SELECT ${SELECT_CHECK_COLS} FROM github_app_check_runs WHERE workflow_run_id = ? LIMIT 1`,
    [iArg(runId)],
  );
  const row = byRun.response?.result?.rows?.[0];
  return row ? rowToRecord(row) : null;
}

export async function reconcileCheckOnWorkflowRun(
  env: CheckOrchestratorEnv,
  payload: Record<string, unknown>,
  deps: { now?: Date; fetchFn?: FetchFn } = {},
): Promise<{ handled: boolean; action?: string; dispatchId?: string }> {
  const run = (payload.workflow_run ?? {}) as Record<string, unknown>;
  const name = typeof run.name === "string" ? run.name : "";
  const displayTitle = typeof run.display_title === "string" ? run.display_title : name;
  const runId = Number(run.id ?? 0) || 0;
  if (!runId) return { handled: false };
  if (!name.startsWith(CHECK_ORCHESTRATOR_NAME_PREFIX) && !extractDispatchId(displayTitle)) {
    return { handled: false };
  }
  const config = parseGitHubAppConfig(env);
  if (!config) return { handled: false };

  const rec = await findRecordForRun(env, runId, displayTitle);
  if (!rec) return { handled: false };

  const now = deps.now ?? new Date();
  const nowMs = now.getTime();
  const nowIso = queueNow(now);
  const fetchFn = wrapGitHubFetch(deps.fetchFn ?? fetch);
  const workflowOwner = CHECK_ORCHESTRATOR_WORKFLOW_REPO.split("/")[0] ?? "";
  const repoOwner = rec.repo.split("/")[0] ?? "";
  const workflowToken = await getInstallationTokenForOwner(config, workflowOwner, fetchFn, nowMs);
  if (!workflowToken) return { handled: false };
  const repoToken =
    repoOwner === workflowOwner ? workflowToken : await getInstallationTokenForOwner(config, repoOwner, fetchFn, nowMs);

  const action = String(payload.action ?? "");
  const conclusion = typeof run.conclusion === "string" ? run.conclusion : null;
  const htmlUrl = typeof run.html_url === "string" ? run.html_url : null;

  if (action !== "completed") {
    const q = await ensureTable(env);
    await q.batch([
      upsertCheckRunStmt({
        ...rec,
        workflow_run_id: runId,
        status: typeof run.status === "string" ? run.status : rec.status,
        updated_at: nowIso,
      }),
    ]);
    return { handled: true, action: "linked", dispatchId: rec.dispatch_id };
  }

  if (conclusion === "startup_failure" && rec.runner === "blacksmith" && rec.fallback_used === 0) {
    await triggerFallback(
      env,
      { ...rec, workflow_run_id: runId },
      "Blacksmith run ended with `startup_failure`; retrying automatically on GitHub-hosted runner.",
      workflowToken,
      repoToken,
      fetchFn,
      nowIso,
    );
    return { handled: true, action: "fallback", dispatchId: rec.dispatch_id };
  }

  await completeRecordFromRun(
    env,
    rec,
    { id: runId, conclusion, html_url: htmlUrl },
    workflowToken,
    repoToken,
    fetchFn,
    nowIso,
  );
  return { handled: true, action: "completed", dispatchId: rec.dispatch_id };
}

export async function runCheckReconcilerSweep(
  env: CheckOrchestratorEnv,
  opts: { now?: Date; fetchFn?: FetchFn } = {},
): Promise<ReconcileSweepSummary> {
  const summary: ReconcileSweepSummary = {
    configured: false,
    checked: 0,
    linked: 0,
    fallbacks: 0,
    completed: 0,
    waiting: 0,
    errors: 0,
  };
  const config = parseGitHubAppConfig(env);
  if (!config) return summary;
  summary.configured = true;

  const now = opts.now ?? new Date();
  const nowMs = now.getTime();
  const nowIso = queueNow(now);
  const thresholdMs = fallbackThresholdMs(env);
  const fetchFn = wrapGitHubFetch(opts.fetchFn ?? fetch);

  const q = await ensureTable(env);
  const res = await q.execute(
    `SELECT ${SELECT_CHECK_COLS} FROM github_app_check_runs WHERE status IN ('queued', 'in_progress') ORDER BY dispatched_at`,
  );
  const active = (res.response?.result?.rows ?? []).map(rowToRecord).filter((r): r is CheckRunRecord => r !== null);
  if (active.length === 0) return summary;

  const workflowOwner = CHECK_ORCHESTRATOR_WORKFLOW_REPO.split("/")[0] ?? "";
  const workflowToken = await getInstallationTokenForOwner(config, workflowOwner, fetchFn, nowMs);
  if (!workflowToken) return summary;

  const { status: listStatus, body: listBody } = await ghJson(
    workflowToken,
    `https://api.github.com/repos/${CHECK_ORCHESTRATOR_WORKFLOW_REPO}/actions/workflows/${CHECK_ORCHESTRATOR_WORKFLOW_FILE}/runs?per_page=30`,
    fetchFn,
  );
  const recentRuns =
    listStatus === 200 && Array.isArray((listBody as { workflow_runs?: unknown })?.workflow_runs)
      ? (listBody as { workflow_runs: Record<string, unknown>[] }).workflow_runs
      : [];

  for (const rec of active) {
    summary.checked++;
    try {
      const repoOwner = rec.repo.split("/")[0] ?? "";
      const repoToken =
        repoOwner === workflowOwner
          ? workflowToken
          : await getInstallationTokenForOwner(config, repoOwner, fetchFn, nowMs);

      let matched =
        rec.workflow_run_id !== null
          ? (recentRuns.find((r) => r.id === rec.workflow_run_id) ?? null)
          : (recentRuns.find((r) => {
              const title =
                typeof r.display_title === "string" ? r.display_title : typeof r.name === "string" ? r.name : "";
              return title.includes(rec.dispatch_id);
            }) ?? null);

      if (matched && rec.workflow_run_id === null && typeof matched.id === "number") {
        rec.workflow_run_id = matched.id;
        await q.batch([upsertCheckRunStmt({ ...rec, updated_at: nowIso })]);
        summary.linked++;
      }

      if (matched && matched.status === "completed" && typeof matched.id === "number") {
        const conclusion = typeof matched.conclusion === "string" ? matched.conclusion : null;
        const htmlUrl = typeof matched.html_url === "string" ? matched.html_url : null;
        if (conclusion === "startup_failure" && rec.runner === "blacksmith" && rec.fallback_used === 0) {
          await triggerFallback(
            env,
            rec,
            "Blacksmith run ended with `startup_failure`; retrying automatically on GitHub-hosted runner.",
            workflowToken,
            repoToken,
            fetchFn,
            nowIso,
          );
          summary.fallbacks++;
        } else {
          await completeRecordFromRun(
            env,
            rec,
            { id: matched.id, conclusion, html_url: htmlUrl },
            workflowToken,
            repoToken,
            fetchFn,
            nowIso,
          );
          summary.completed++;
        }
        continue;
      }

      const dispatchedAtMs = Date.parse(rec.dispatched_at);
      const ageMs = Number.isFinite(dispatchedAtMs) ? nowMs - dispatchedAtMs : 0;
      const runStatus = matched && typeof matched.status === "string" ? matched.status : "queued";
      if (rec.runner === "blacksmith" && rec.fallback_used === 0 && ageMs >= thresholdMs) {
        let shouldFallback = runStatus === "queued";
        if (!shouldFallback && runStatus === "in_progress" && matched && typeof matched.id === "number") {
          try {
            const { status: jobsStatus, body: jobsBody } = await ghJson(
              workflowToken,
              `https://api.github.com/repos/${CHECK_ORCHESTRATOR_WORKFLOW_REPO}/actions/runs/${matched.id}/jobs?per_page=30`,
              fetchFn,
            );
            if (jobsStatus === 200 && Array.isArray((jobsBody as { jobs?: unknown })?.jobs)) {
              const jobs = (jobsBody as { jobs: Record<string, unknown>[] }).jobs;
              const downstream = jobs.filter((j) => {
                const name = typeof j.name === "string" ? j.name : "";
                return name !== "resolve" && !name.startsWith("resolve ");
              });
              const anyDownstreamStarted = downstream.some(
                (j) => j.status === "in_progress" || j.status === "completed",
              );
              if (
                !anyDownstreamStarted &&
                (downstream.length === 0 || downstream.some((j) => j.status === "queued" || j.status === "waiting"))
              ) {
                shouldFallback = true;
              }
            }
          } catch {
            // Fail safely if the jobs API fetch fails; leave the run waiting.
          }
        }
        if (shouldFallback) {
          await triggerFallback(
            env,
            rec,
            `Blacksmith run remained queued for ${Math.round(ageMs / 60_000)}m (threshold ${Math.round(thresholdMs / 60_000)}m); falling back automatically.`,
            workflowToken,
            repoToken,
            fetchFn,
            nowIso,
          );
          summary.fallbacks++;
          continue;
        }
      }
      summary.waiting++;
    } catch (e) {
      summary.errors++;
      console.error(`github-ci check reconciler: ${rec.dispatch_id}: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  return summary;
}

export async function reportManualCheckRun(
  env: CheckOrchestratorEnv,
  input: ManualCheckReportInput,
  deps: { now?: Date; fetchFn?: FetchFn } = {},
): Promise<{ ok: boolean; checkRunId: number | null; error?: string }> {
  const config = parseGitHubAppConfig(env);
  if (!config) return { ok: false, checkRunId: null, error: "github_app_not_configured" };
  const now = deps.now ?? new Date();
  const nowMs = now.getTime();
  const nowIso = queueNow(now);
  const fetchFn = wrapGitHubFetch(deps.fetchFn ?? fetch);
  const owner = input.repo.split("/")[0] ?? "";
  const token = await getInstallationTokenForOwner(config, owner, fetchFn, nowMs);
  if (!token) return { ok: false, checkRunId: null, error: `no_installation_for_${owner}` };

  const failuresMd =
    Array.isArray(input.failures) && input.failures.length > 0
      ? `\n\n${input.failures.map((f) => `- ${f}`).join("\n")}`
      : "";
  const payload: Record<string, unknown> = {
    name: `fleet-ci / ${input.profile}`,
    head_sha: input.sha,
    status: input.status,
    ...(input.status === "completed"
      ? { conclusion: mapConclusion(input.conclusion ?? "failure"), completed_at: nowIso }
      : { started_at: nowIso }),
    ...(input.runUrl ? { details_url: input.runUrl } : {}),
    output: {
      title:
        input.status === "completed"
          ? input.conclusion === "success"
            ? `Manual run passed (${input.profile})`
            : `Manual run ${input.conclusion ?? "failed"} (${input.profile})`
          : `Manual run ${input.status} (${input.profile})`,
      summary: `${input.summary ?? `Reported by manual dispatch for \`${input.repo}@${input.sha.slice(0, 7)}\`.`}${failuresMd}`,
    },
  };

  if (typeof input.checkRunId === "number" && input.checkRunId > 0) {
    const ok = await patchCheckRun(token, fetchFn, input.repo, input.checkRunId, payload);
    return ok
      ? { ok: true, checkRunId: input.checkRunId }
      : { ok: false, checkRunId: input.checkRunId, error: "patch_failed" };
  }
  const { status, body } = await ghJson(token, `https://api.github.com/repos/${input.repo}/check-runs`, fetchFn, {
    method: "POST",
    body: JSON.stringify(payload),
  });
  if (status === 201 && body && typeof (body as { id?: unknown }).id === "number") {
    return { ok: true, checkRunId: (body as { id: number }).id };
  }
  return { ok: false, checkRunId: null, error: `create_check_run_http_${status}` };
}
