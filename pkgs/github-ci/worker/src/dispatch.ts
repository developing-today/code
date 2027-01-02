/**
 * Sync-queue dispatcher (#32397, Epic #32234 rollout step 6): the
 * missing consumer for github_rehost_sync_queue. Until this module
 * landed, rows sat `pending` forever and every rehost sync was
 * hand-dispatched through the workflow_dispatch repair path (pilot
 * runs 51920568592 / 51921905130 on #32234).
 *
 * Runs on the existing 5-minute cron beside the C2 age sweep:
 *
 *   1. Due rows (status `pending`, `retry` whose next_retry_at
 *      has passed, or `dead_letter` whose recovery cooldown since
 *      `last_dispatched_at` — falling back to `updated_at` when null —
 *      has elapsed) for the rehost allowlist are dispatched to
 *      .github/workflows/github-backup-rehost-sync.yml in
 *      developing-today/code (ref main) with `incremental: "true"`
 *      (M3 conjunctive delta selection with bounded full-pack fallback
 *      is live on git.security.cab; manual `incremental: false` remains
 *      available for explicit full-pack rollback). The row is marked
 *      `running` and a dispatch record (github_rehost_sync_dispatch)
 *      pins the generation that was dispatched.
 *   2. `running` rows are reconciled against the Actions runs API:
 *      the run created for the dispatch is found (and its id pinned
 *      on the record), a completed+success run marks the row synced
 *      for exactly the dispatched generation (a generation that
 *      advanced mid-run falls back to `pending` for the next tick),
 *      and a failed/cancelled run, a run that never appears within
 *      the discovery grace, or a run still incomplete past the
 *      timeout fails the row through the queue's bounded-backoff
 *      transition (retry, then dead_letter at max_attempts, stamping
 *      `last_dispatched_at` so dead-letter cooldown is immune to
 *      incoming push webhooks bumping `updated_at`).
 *
 * Auth is the fleet GitHub App (5612056) installation-token route,
 * configured by the same secret names fleet-hosted uses
 * (GITHUB_APP_ID / GITHUB_APP_PRIVATE_KEY_PKCS8 /
 * GITHUB_APP_INSTALLATION_IDS) so endpoint/app wiring stays
 * single-point config (#32388 posture). Absent any of the three,
 * the dispatcher no-ops (fail closed, log only): an unconfigured
 * deploy must never half-dispatch. The dispatch call itself is
 * made with the token of the installation that owns
 * developing-today/code; reconciliation reads use the same token.
 */
import { Turso, iArg, tArg, type TursoArg } from "./turso";
import { queueNow, type SinkEnv } from "./sink";
import {
  SYNC_QUEUE_DDL,
  listSyncQueue,
  markSyncFailureStmt,
  markSyncRunningStmt,
  markSyncSuccessStmt,
  nextSyncStateOnFailure,
  type Stmt,
  type SyncQueueRow,
} from "./sync_queue";

/** The repos the rehost-sync workflow accepts (its `repo` choice
 * input + FLEET_REHOST allowlist). Queue rows for other fleet repos
 * are outside the rehost programme and are never dispatched. */
export const REHOST_SYNC_REPOS = new Set([
  "developing-today/code",
  "developing-today/fleet",
  "developing-today-forks/openchamber",
  "developing-today-forks/opencode",
]);

export const REHOST_SYNC_WORKFLOW_REPO = "developing-today/code";
export const REHOST_SYNC_WORKFLOW_FILE = "github-backup-rehost-sync.yml";
export const REHOST_SYNC_WORKFLOW_REF = "main";

/** A dispatched run not findable this long after dispatch is a
 * failed dispatch (GitHub accepted the call but no run exists). */
export const RUN_DISCOVERY_GRACE_MS = 15 * 60_000;
/** The workflow's own timeout is 60 minutes; a run still incomplete
 * this long after dispatch is treated as timed out. */
export const RUN_TIMEOUT_MS = 75 * 60_000;
/** Bounded auto-recovery cooldown for `dead_letter` rows (6 hours).
 * Measured against `last_dispatched_at` (not `updated_at`, which is
 * bumped on every incoming push webhook and would starve busy repos). */
export const DEAD_LETTER_RECOVERY_COOLDOWN_MS = 6 * 3600_000;

export interface SyncDispatchEnv extends SinkEnv {
  GITHUB_APP_ID?: string;
  /** Base64url (or base64) DER PKCS#8 App private key, by secret. */
  GITHUB_APP_PRIVATE_KEY_PKCS8?: string;
  /** Comma-separated installation ids the dispatcher may use. */
  GITHUB_APP_INSTALLATION_IDS?: string;
}

export const SYNC_DISPATCH_DDL = `CREATE TABLE IF NOT EXISTS github_rehost_sync_dispatch (
     repo TEXT PRIMARY KEY,
     generation_seq INTEGER NOT NULL,
     dispatched_at TEXT NOT NULL,
     run_id INTEGER,
     updated_at TEXT NOT NULL)`;

export interface DispatchRecord {
  repo: string;
  generation_seq: number;
  dispatched_at: string;
  run_id: number | null;
}

export interface DispatchSummary {
  configured: boolean;
  dispatched: number;
  revivedDeadLetter: number;
  reconciledSynced: number;
  failed: number;
  waiting: number;
  skipped: number;
}

export interface GitHubAppConfig {
  appId: string;
  privateKeyPkcs8: Uint8Array;
  installationIds: number[];
}

export type FetchFn = (url: string, init?: RequestInit) => Promise<Response>;

/** Wrap fetch to always include a GitHub-required User-Agent header. */
export function wrapGitHubFetch(rawFetch: FetchFn = fetch): FetchFn {
  return (url, init) => {
    const headers = new Headers(init?.headers);
    if (!headers.has("user-agent")) headers.set("user-agent", GITHUB_USER_AGENT);
    return rawFetch(url, { ...init, headers });
  };
}

/** GitHub 403s any request without a User-Agent ("Request forbidden
 * by administrative rules"), and the Workers runtime's fetch sends
 * none — proven live on the #32398 fleet-hosted surface, whose App
 * token exchanges all failed 403 until the header was set. Every
 * GitHub call below goes through the wrapped fetchFn that sets it. */
export const GITHUB_USER_AGENT = "github-ci-dispatcher";

/** Parse the App configuration from env; null when any piece is
 * absent or malformed (the dispatcher then no-ops). Mirrors the
 * fleet-hosted parseGitHubAppConfig contract. */
export function parseGitHubAppConfig(env: SyncDispatchEnv): GitHubAppConfig | null {
  const appId = (env.GITHUB_APP_ID ?? "").trim();
  const keyB64 = (env.GITHUB_APP_PRIVATE_KEY_PKCS8 ?? "").replace(/\s+/g, "");
  const idsRaw = (env.GITHUB_APP_INSTALLATION_IDS ?? "").trim();
  if (!appId || !keyB64 || !idsRaw) return null;
  let keyBytes: Uint8Array;
  try {
    const normalized = keyB64.replace(/-/g, "+").replace(/_/g, "/");
    const padded = normalized + "=".repeat((4 - (normalized.length % 4)) % 4);
    const bin = atob(padded);
    keyBytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) keyBytes[i] = bin.charCodeAt(i);
  } catch {
    return null;
  }
  // A real PKCS#8 DER RSA key is ~1.2 KB; anything tiny is not one.
  if (keyBytes.length < 256) return null;
  const installationIds = idsRaw
    .split(",")
    .map((s) => Number(s.trim()))
    .filter((n) => Number.isInteger(n) && n > 0);
  if (installationIds.length === 0) return null;
  return { appId, privateKeyPkcs8: keyBytes, installationIds };
}

function b64url(data: string | ArrayBuffer | Uint8Array): string {
  let bin: string;
  if (typeof data === "string") {
    bin = data;
  } else {
    const bytes = data instanceof Uint8Array ? data : new Uint8Array(data);
    bin = "";
    for (const b of bytes) bin += String.fromCharCode(b);
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

interface CachedToken {
  token: string;
  expiresAtMs: number;
}
const jwtCache = new Map<string, CachedToken>();
const installationTokenCache = new Map<number, CachedToken>();

async function appJwt(config: GitHubAppConfig, nowMs: number): Promise<string> {
  const cacheKey = `app:${config.appId}`;
  const hit = jwtCache.get(cacheKey);
  if (hit && hit.expiresAtMs - nowMs > 30_000) return hit.token;
  const key = await crypto.subtle.importKey(
    "pkcs8",
    config.privateKeyPkcs8 as BufferSource,
    { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const nowSec = Math.floor(nowMs / 1000);
  const header = b64url(JSON.stringify({ alg: "RS256", typ: "JWT" }));
  const payload = b64url(JSON.stringify({ iss: config.appId, iat: nowSec - 60, exp: nowSec + 540 }));
  const signingInput = `${header}.${payload}`;
  const sig = await crypto.subtle.sign("RSASSA-PKCS1-v1_5", key, new TextEncoder().encode(signingInput));
  const jwt = `${signingInput}.${b64url(sig)}`;
  jwtCache.set(cacheKey, { token: jwt, expiresAtMs: (nowSec + 540) * 1000 });
  return jwt;
}

export async function installationToken(
  config: GitHubAppConfig,
  installationId: number,
  fetchFn: FetchFn,
  nowMs: number,
): Promise<string> {
  const hit = installationTokenCache.get(installationId);
  if (hit && hit.expiresAtMs - nowMs > 300_000) return hit.token;
  const jwt = await appJwt(config, nowMs);
  const res = await fetchFn(`https://api.github.com/app/installations/${installationId}/access_tokens`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${jwt}`,
      accept: "application/vnd.github+json",
      "x-github-api-version": "2022-11-28",
    },
  });
  if (res.status !== 201) {
    throw new Error(`installation token exchange failed for ${installationId}: HTTP ${res.status}`);
  }
  const body = (await res.json()) as { token?: unknown; expires_at?: unknown };
  if (typeof body.token !== "string" || !body.token) {
    throw new Error(`installation token exchange for ${installationId} returned no token`);
  }
  const expiresAtMs = typeof body.expires_at === "string" ? Date.parse(body.expires_at) : nowMs + 3600_000;
  installationTokenCache.set(installationId, {
    token: body.token,
    expiresAtMs: Number.isFinite(expiresAtMs) ? expiresAtMs : nowMs + 3600_000,
  });
  return body.token;
}

/** Resolve which configured installation owns `owner` (the account
 * login of the installation), so a repo is dispatched/read with a
 * token that can actually see it. */
export async function installationForOwner(
  config: GitHubAppConfig,
  owner: string,
  fetchFn: FetchFn,
  nowMs: number,
): Promise<number | null> {
  const jwt = await appJwt(config, nowMs);
  for (const id of config.installationIds) {
    const res = await fetchFn(`https://api.github.com/app/installations/${id}`, {
      headers: {
        authorization: `Bearer ${jwt}`,
        accept: "application/vnd.github+json",
        "x-github-api-version": "2022-11-28",
      },
    });
    if (res.status !== 200) continue;
    const body = (await res.json()) as { account?: { login?: unknown } };
    if (body.account?.login === owner) return id;
  }
  return null;
}

/** Resolve the installation owning `owner` and return its cached access token, or null. */
export async function getInstallationTokenForOwner(
  config: GitHubAppConfig,
  owner: string,
  fetchFn: FetchFn,
  nowMs: number,
): Promise<string | null> {
  const id = await installationForOwner(config, owner, fetchFn, nowMs);
  if (id === null) return null;
  return installationToken(config, id, fetchFn, nowMs);
}

interface WorkflowRun {
  id: number;
  status: string | null;
  conclusion: string | null;
  created_at: string;
}

export async function ghJson(
  token: string,
  url: string,
  fetchFn: FetchFn,
  init: RequestInit = {},
): Promise<{ status: number; body: unknown }> {
  const res = await fetchFn(url, {
    ...init,
    headers: {
      authorization: `Bearer ${token}`,
      accept: "application/vnd.github+json",
      "x-github-api-version": "2022-11-28",
      ...(init.body ? { "content-type": "application/json" } : {}),
    },
  });
  const text = await res.text().catch(() => "");
  let body: unknown = null;
  if (text) {
    try {
      body = JSON.parse(text);
    } catch {
      body = null;
    }
  }
  return { status: res.status, body };
}

function cellText(row: TursoArg[], idx: number): string | null {
  const cell = row[idx];
  return !cell || cell.type === "null" ? null : "value" in cell ? String(cell.value) : null;
}

async function listDispatchRecords(env: SyncDispatchEnv): Promise<Map<string, DispatchRecord>> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const res = await q.execute(
    `SELECT repo, generation_seq, dispatched_at, run_id FROM github_rehost_sync_dispatch ORDER BY repo`,
  );
  const out = new Map<string, DispatchRecord>();
  for (const r of res.response?.result?.rows ?? []) {
    const repo = cellText(r, 0);
    if (!repo) continue;
    const runIdRaw = cellText(r, 3);
    out.set(repo, {
      repo,
      generation_seq: Number(cellText(r, 1) ?? 0) || 0,
      dispatched_at: cellText(r, 2) ?? "",
      run_id: runIdRaw === null ? null : Number(runIdRaw) || null,
    });
  }
  return out;
}

function upsertDispatchRecordStmt(record: DispatchRecord, nowIso: string): Stmt {
  return {
    sql: `INSERT INTO github_rehost_sync_dispatch (repo, generation_seq, dispatched_at, run_id, updated_at)
          VALUES (?, ?, ?, ?, ?)
          ON CONFLICT(repo) DO UPDATE SET
            generation_seq = excluded.generation_seq,
            dispatched_at = excluded.dispatched_at,
            run_id = excluded.run_id,
            updated_at = excluded.updated_at`,
    args: [
      tArg(record.repo),
      iArg(record.generation_seq),
      tArg(record.dispatched_at),
      iArg(record.run_id),
      tArg(nowIso),
    ],
  };
}

function setDispatchRunIdStmt(repo: string, runId: number, nowIso: string): Stmt {
  return {
    sql: `UPDATE github_rehost_sync_dispatch SET run_id = ?, updated_at = ? WHERE repo = ?`,
    args: [iArg(runId), tArg(nowIso), tArg(repo)],
  };
}

function deleteDispatchRecordStmt(repo: string): Stmt {
  return { sql: `DELETE FROM github_rehost_sync_dispatch WHERE repo = ?`, args: [tArg(repo)] };
}

function stampLastDispatchedAtStmt(repo: string, nowIso: string): Stmt {
  return {
    sql: `UPDATE github_rehost_sync_queue SET last_dispatched_at = ? WHERE repo = ?`,
    args: [tArg(nowIso), tArg(repo)],
  };
}

/**
 * Return true when a `dead_letter` row is eligible for a bounded
 * auto-recovery probe. Anchored on `last_dispatched_at` (falling back
 * to `updated_at` only if `last_dispatched_at` is null/empty) so
 * frequent push webhooks bumping `updated_at` cannot starve recovery.
 * Fails safe (returns false) on missing, malformed, or future timestamps.
 */
export function isDeadLetterRecoveryDue(row: SyncQueueRow, nowMs: number): boolean {
  if (row.status !== "dead_letter") return false;
  const anchorRaw =
    typeof row.last_dispatched_at === "string" && row.last_dispatched_at.trim() !== ""
      ? row.last_dispatched_at
      : row.updated_at;
  const anchorMs = Date.parse(anchorRaw);
  if (!Number.isFinite(anchorMs)) return false;
  return nowMs - anchorMs >= DEAD_LETTER_RECOVERY_COOLDOWN_MS;
}

/** Fail a queue row through the bounded-backoff transition and drop
 * its dispatch record, as one batch. When transitioning into (or
 * remaining in) `dead_letter`, also stamp `last_dispatched_at` so a
 * dispatch-time failure refreshes the recovery cooldown immediately. */
async function failRow(env: SyncDispatchEnv, row: SyncQueueRow, message: string, nowIso: string): Promise<void> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const transition = nextSyncStateOnFailure({ attempts: row.attempts, maxAttempts: row.max_attempts }, message, nowIso);
  const stmts: Stmt[] = [markSyncFailureStmt(row.repo, transition, nowIso), deleteDispatchRecordStmt(row.repo)];
  if (transition.status === "dead_letter") {
    stmts.push(stampLastDispatchedAtStmt(row.repo, nowIso));
  }
  await q.batch(stmts);
}

/**
 * One dispatcher pass. Never throws for per-repo problems (each repo
 * is isolated and its failure is recorded on its own row); throws
 * only when the queue store itself is unreachable, which the cron
 * caller logs.
 */
export async function runSyncDispatch(
  env: SyncDispatchEnv,
  opts: { now?: Date; fetchFn?: FetchFn } = {},
): Promise<DispatchSummary> {
  const summary: DispatchSummary = {
    configured: false,
    dispatched: 0,
    revivedDeadLetter: 0,
    reconciledSynced: 0,
    failed: 0,
    waiting: 0,
    skipped: 0,
  };
  const config = parseGitHubAppConfig(env);
  if (!config) {
    console.log("github-ci sync dispatcher: GitHub App not configured (GITHUB_APP_*); skipping pass");
    return summary;
  }
  summary.configured = true;
  const rawFetch = opts.fetchFn ?? fetch;
  const fetchFn: FetchFn = (url, init) => {
    const headers = new Headers(init?.headers);
    if (!headers.has("user-agent")) headers.set("user-agent", GITHUB_USER_AGENT);
    return rawFetch(url, { ...init, headers });
  };
  const now = opts.now ?? new Date();
  const nowMs = now.getTime();
  const nowIso = queueNow(now);

  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.batch([...SYNC_QUEUE_DDL.map((sql) => ({ sql })), { sql: SYNC_DISPATCH_DDL }]);
  const rows = await listSyncQueue(env);
  const records = await listDispatchRecords(env);

  // The workflow lives in REHOST_SYNC_WORKFLOW_REPO; its dispatch +
  // runs calls use that repo owner's installation token throughout.
  const workflowOwner = REHOST_SYNC_WORKFLOW_REPO.split("/")[0] ?? "";
  const workflowInstallation = await installationForOwner(config, workflowOwner, fetchFn, nowMs);
  if (workflowInstallation === null) {
    console.error(`github-ci sync dispatcher: no configured installation owns ${workflowOwner}; skipping pass`);
    return summary;
  }
  const workflowToken = await installationToken(config, workflowInstallation, fetchFn, nowMs);
  const runsUrl =
    `https://api.github.com/repos/${REHOST_SYNC_WORKFLOW_REPO}` +
    `/actions/workflows/${REHOST_SYNC_WORKFLOW_FILE}/runs?event=workflow_dispatch&per_page=20`;

  const claimedRunIds = new Set<number>();
  for (const rec of records.values()) {
    if (rec.run_id !== null) claimedRunIds.add(rec.run_id);
  }
  let runsCache: WorkflowRun[] | null = null;
  const listRuns = async (): Promise<WorkflowRun[]> => {
    if (runsCache) return runsCache;
    const { status, body } = await ghJson(workflowToken, runsUrl, fetchFn);
    if (status !== 200) throw new Error(`workflow runs list failed: HTTP ${status}`);
    const list = (body as { workflow_runs?: unknown })?.workflow_runs;
    runsCache = Array.isArray(list)
      ? list
          .filter((r): r is Record<string, unknown> => typeof r === "object" && r !== null && typeof r.id === "number")
          .map((r) => ({
            id: r.id as number,
            status: typeof r.status === "string" ? r.status : null,
            conclusion: typeof r.conclusion === "string" ? r.conclusion : null,
            created_at: typeof r.created_at === "string" ? r.created_at : "",
          }))
      : [];
    return runsCache;
  };
  const getRun = async (runId: number): Promise<WorkflowRun | null> => {
    const { status, body } = await ghJson(
      workflowToken,
      `https://api.github.com/repos/${REHOST_SYNC_WORKFLOW_REPO}/actions/runs/${runId}`,
      fetchFn,
    );
    if (status === 404) return null;
    if (status !== 200) throw new Error(`workflow run ${runId} read failed: HTTP ${status}`);
    const r = body as Record<string, unknown>;
    return {
      id: runId,
      status: typeof r.status === "string" ? r.status : null,
      conclusion: typeof r.conclusion === "string" ? r.conclusion : null,
      created_at: typeof r.created_at === "string" ? r.created_at : "",
    };
  };

  for (const row of rows) {
    if (!REHOST_SYNC_REPOS.has(row.repo)) {
      summary.skipped++;
      continue;
    }
    try {
      if (row.status === "running") {
        const record = records.get(row.repo);
        const dispatchedAtMs = record
          ? Date.parse(record.dispatched_at)
          : Date.parse(row.last_dispatched_at ?? row.updated_at);
        if (!record || !Number.isFinite(dispatchedAtMs)) {
          await failRow(env, row, "dispatcher: running row has no dispatch record to reconcile", nowIso);
          summary.failed++;
          continue;
        }
        let run: WorkflowRun | null = null;
        if (record.run_id !== null) {
          run = await getRun(record.run_id);
          if (!run) {
            await failRow(env, row, `dispatcher: dispatched run ${record.run_id} no longer readable`, nowIso);
            summary.failed++;
            continue;
          }
        } else {
          const candidates = (await listRuns())
            .filter((r) => !claimedRunIds.has(r.id))
            .filter((r) => {
              const created = Date.parse(r.created_at);
              return Number.isFinite(created) && created >= dispatchedAtMs - 60_000;
            })
            .sort((a, b) => Date.parse(a.created_at) - Date.parse(b.created_at));
          run = candidates[0] ?? null;
          if (run) {
            claimedRunIds.add(run.id);
            const qq = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
            await qq.batch([setDispatchRunIdStmt(row.repo, run.id, nowIso)]);
            record.run_id = run.id;
          }
        }
        if (!run) {
          if (nowMs - dispatchedAtMs > RUN_DISCOVERY_GRACE_MS) {
            await failRow(env, row, "dispatcher: no workflow run appeared within the discovery grace", nowIso);
            summary.failed++;
          } else {
            summary.waiting++;
          }
          continue;
        }
        if (run.status === "completed") {
          if (run.conclusion === "success") {
            const qq = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
            await qq.batch([
              markSyncSuccessStmt(row.repo, record.generation_seq, nowIso),
              deleteDispatchRecordStmt(row.repo),
            ]);
            summary.reconciledSynced++;
          } else {
            await failRow(
              env,
              row,
              `dispatcher: sync run ${run.id} completed with conclusion ${run.conclusion ?? "unknown"}`,
              nowIso,
            );
            summary.failed++;
          }
          continue;
        }
        if (nowMs - dispatchedAtMs > RUN_TIMEOUT_MS) {
          await failRow(env, row, `dispatcher: sync run ${run.id} exceeded the dispatch timeout`, nowIso);
          summary.failed++;
        } else {
          summary.waiting++;
        }
        continue;
      }

      const isDeadLetterRecovery = isDeadLetterRecoveryDue(row, nowMs);
      const due =
        row.status === "pending" ||
        (row.status === "retry" && (!row.next_retry_at || Date.parse(row.next_retry_at) <= nowMs)) ||
        isDeadLetterRecovery;
      if (!due) {
        summary.skipped++;
        continue;
      }

      const reason = isDeadLetterRecovery
        ? `dispatcher:dead-letter-recovery:gen-${row.generation_seq}`
        : `dispatcher:gen-${row.generation_seq}`;
      const { status } = await ghJson(
        workflowToken,
        `https://api.github.com/repos/${REHOST_SYNC_WORKFLOW_REPO}/actions/workflows/${REHOST_SYNC_WORKFLOW_FILE}/dispatches`,
        fetchFn,
        {
          method: "POST",
          body: JSON.stringify({
            ref: REHOST_SYNC_WORKFLOW_REF,
            inputs: {
              repo: row.repo,
              incremental: "true",
              include_pull_refs: "true",
              reason,
            },
          }),
        },
      );
      if (status === 204) {
        const qq = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
        await qq.batch([
          markSyncRunningStmt(row.repo, nowIso),
          upsertDispatchRecordStmt(
            { repo: row.repo, generation_seq: row.generation_seq, dispatched_at: nowIso, run_id: null },
            nowIso,
          ),
        ]);
        summary.dispatched++;
        if (isDeadLetterRecovery) summary.revivedDeadLetter++;
      } else {
        await failRow(env, row, `dispatcher: workflow_dispatch refused: HTTP ${status}`, nowIso);
        summary.failed++;
      }
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      console.error(`github-ci sync dispatcher: ${row.repo}: ${msg}`);
      if (row.status === "running") {
        // Reconciliation is read-mostly: a transient GitHub/store
        // error must not burn the row's attempts. The discovery
        // grace and run timeout still bound a stuck row.
        summary.waiting++;
        continue;
      }
      try {
        await failRow(env, row, `dispatcher: ${msg}`, nowIso);
        summary.failed++;
      } catch (e2) {
        console.error(
          `github-ci sync dispatcher: ${row.repo}: failure transition also failed: ${e2 instanceof Error ? e2.message : String(e2)}`,
        );
      }
    }
  }
  return summary;
}
