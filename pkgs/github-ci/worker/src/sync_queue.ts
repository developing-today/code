/**
 * Per-repo coalescing sync queue, bounded exponential backoff retry,
 * dead-letter handling, and periodic repair helpers for Epic #32234 (F6).
 */
import { Turso, iArg, tArg, type TursoArg } from "./turso";
import { queueNow, type SinkEnv } from "./sink";
import { FLEET_REPOS } from "./policy";

export type SyncQueueStatus = "pending" | "running" | "retry" | "dead_letter" | "synced";

export const DEFAULT_MAX_ATTEMPTS = 5;
export const DEFAULT_BASE_BACKOFF_SECONDS = 30;
export const DEFAULT_MAX_BACKOFF_SECONDS = 3600;
export const DEFAULT_MAX_DIRTY_REFS = 200;

export interface Stmt {
  sql: string;
  args?: TursoArg[];
}

export const SYNC_QUEUE_DDL: string[] = [
  `CREATE TABLE IF NOT EXISTS github_rehost_sync_queue (
     repo TEXT PRIMARY KEY,
     generation_seq INTEGER NOT NULL DEFAULT 1,
     dirty_refs_json TEXT NOT NULL DEFAULT '[]',
     status TEXT NOT NULL DEFAULT 'pending',
     attempts INTEGER NOT NULL DEFAULT 0,
     max_attempts INTEGER NOT NULL DEFAULT 5,
     next_retry_at TEXT,
     last_error TEXT,
     last_dispatched_at TEXT,
     last_synced_at TEXT,
     source_provenance TEXT,
     updated_at TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS github_rehost_sync_queue_status
     ON github_rehost_sync_queue(status, next_retry_at)`,
];

/**
 * Bounded exponential backoff in seconds for retry attempts (1-indexed).
 * attempt <= 1 -> baseSeconds; grows as baseSeconds * 2^(attempt-1),
 * clamped at maxSeconds.
 */
export function computeBackoffSeconds(
  attempt: number,
  baseSeconds: number = DEFAULT_BASE_BACKOFF_SECONDS,
  maxSeconds: number = DEFAULT_MAX_BACKOFF_SECONDS,
): number {
  const safeBase = Number.isFinite(baseSeconds) && baseSeconds > 0 ? baseSeconds : DEFAULT_BASE_BACKOFF_SECONDS;
  const safeMax =
    Number.isFinite(maxSeconds) && maxSeconds > 0 ? maxSeconds : Math.max(safeBase, DEFAULT_MAX_BACKOFF_SECONDS);
  const effectiveBase = Math.min(safeBase, safeMax);
  // Fail safe to the upper bound for Infinity / NaN / non-finite attempts.
  if (!Number.isFinite(attempt)) return safeMax;
  const exp = Math.max(0, Math.floor(attempt) - 1);
  // Avoid Infinity on huge attempt values.
  if (exp >= 31) return safeMax;
  return Math.min(safeMax, effectiveBase * 2 ** exp);
}

/**
 * Merge, deduplicate, sort, and bound the set of dirty refs for a repo.
 * If either existing or merged set exceeds `maxRefs`, collapses to `["*"]`
 * (meaning a full repo sync is needed).
 */
export function mergeDirtyRefs(
  existingJson: string | null | undefined,
  incomingRefs: string[],
  maxRefs: number = DEFAULT_MAX_DIRTY_REFS,
): string[] {
  const set = new Set<string>();
  if (typeof existingJson === "string" && existingJson.trim()) {
    try {
      const parsed = JSON.parse(existingJson);
      if (Array.isArray(parsed)) {
        for (const r of parsed) {
          if (typeof r === "string" && r.trim()) set.add(r.trim());
        }
      }
    } catch {
      // Corrupt existing JSON collapses safely to wildcard full sync.
      return ["*"];
    }
  }
  for (const r of incomingRefs) {
    if (typeof r === "string" && r.trim()) set.add(r.trim());
  }
  if (set.has("*")) return ["*"];
  const sorted = [...set].sort();
  if (sorted.length > maxRefs) return ["*"];
  return sorted;
}

export interface RetryTransition {
  status: "retry" | "dead_letter";
  attempts: number;
  nextRetryAt: string | null;
  lastError: string;
}

/**
 * Pure transition helper for a failed sync dispatch attempt.
 * Moves to `dead_letter` once `attempts >= maxAttempts`, otherwise
 * schedules `retry` with bounded exponential backoff.
 */
export function nextSyncStateOnFailure(
  current: { attempts: number; maxAttempts?: number },
  errorMessage: string,
  nowIso: string,
  baseSeconds: number = DEFAULT_BASE_BACKOFF_SECONDS,
  maxSeconds: number = DEFAULT_MAX_BACKOFF_SECONDS,
): RetryTransition {
  const maxAttempts =
    typeof current.maxAttempts === "number" && current.maxAttempts > 0
      ? Math.floor(current.maxAttempts)
      : DEFAULT_MAX_ATTEMPTS;
  const attempts = Math.max(0, Math.floor(Number.isFinite(current.attempts) ? current.attempts : 0)) + 1;
  const lastError = errorMessage.slice(0, 1000);
  if (attempts >= maxAttempts) {
    return {
      status: "dead_letter",
      attempts,
      nextRetryAt: null,
      lastError,
    };
  }
  const baseMs = Date.parse(nowIso);
  const nowMs = Number.isFinite(baseMs) ? baseMs : Date.now();
  const waitSec = computeBackoffSeconds(attempts, baseSeconds, maxSeconds);
  return {
    status: "retry",
    attempts,
    nextRetryAt: queueNow(new Date(nowMs + waitSec * 1000)),
    lastError,
  };
}

export interface EnqueueSyncInput {
  repo: string;
  dirtyRefs?: string[];
  sourceProvenance: string;
  nowIso?: string;
  maxAttempts?: number;
  /** When true (explicit admin repair), reset retry/dead_letter state to pending. */
  resetDeadLetter?: boolean;
}

/**
 * Build a coalescing UPSERT statement for `github_rehost_sync_queue`.
 * Reads existing `dirty_refs_json` when caller provides `mergedDirtyRefs`
 * or merges conservatively via `json_group_array` in SQLite so concurrent
 * webhooks coalesce without losing dirty refs.
 */
export function enqueueRehostSyncStmt(input: EnqueueSyncInput): Stmt {
  const now = input.nowIso ?? queueNow();
  const maxAttempts = input.maxAttempts ?? DEFAULT_MAX_ATTEMPTS;
  const incoming = mergeDirtyRefs(null, input.dirtyRefs ?? []);
  const incomingJson = JSON.stringify(incoming);
  const reset = input.resetDeadLetter === true;

  // SQLite json_each union keeps dirty refs deduplicated and sorted atomically
  // in D1/SQLite without a read-then-write race. If '*' is present in either set,
  // collapse to '["*"]'.
  const mergedDirtyExpr = `CASE
    WHEN NOT json_valid(github_rehost_sync_queue.dirty_refs_json)
      OR json_type(github_rehost_sync_queue.dirty_refs_json) != 'array'
      THEN '["*"]'
    WHEN EXISTS (
      SELECT 1 FROM json_each(github_rehost_sync_queue.dirty_refs_json)
      WHERE type != 'text'
    )
      THEN '["*"]'
    WHEN github_rehost_sync_queue.dirty_refs_json LIKE '%"*"%' OR excluded.dirty_refs_json LIKE '%"*"%' THEN '["*"]'
    ELSE (
      SELECT CASE
        WHEN COUNT(*) > ${DEFAULT_MAX_DIRTY_REFS} THEN '["*"]'
        ELSE COALESCE(json_group_array(ref), '[]')
      END
      FROM (
        SELECT value AS ref FROM json_each(github_rehost_sync_queue.dirty_refs_json)
        UNION
        SELECT value AS ref FROM json_each(excluded.dirty_refs_json)
        ORDER BY ref
      )
    )
  END`;

  return {
    sql: `INSERT INTO github_rehost_sync_queue
            (repo, generation_seq, dirty_refs_json, status, attempts, max_attempts,
             next_retry_at, last_error, source_provenance, updated_at)
          VALUES (?, 1, ?, 'pending', 0, ?, NULL, NULL, ?, ?)
          ON CONFLICT(repo) DO UPDATE SET
            generation_seq = github_rehost_sync_queue.generation_seq + 1,
            dirty_refs_json = ${mergedDirtyExpr},
            status = CASE
              WHEN ? = 1 THEN 'pending'
              WHEN github_rehost_sync_queue.status = 'running' THEN 'running'
              WHEN github_rehost_sync_queue.status IN ('retry', 'dead_letter') THEN github_rehost_sync_queue.status
              ELSE 'pending'
            END,
            attempts = CASE
              WHEN ? = 1 OR github_rehost_sync_queue.status = 'synced' THEN 0
              ELSE github_rehost_sync_queue.attempts
            END,
            next_retry_at = CASE
              WHEN ? = 1 OR github_rehost_sync_queue.status = 'synced' THEN NULL
              ELSE github_rehost_sync_queue.next_retry_at
            END,
            last_error = CASE
              WHEN ? = 1 OR github_rehost_sync_queue.status = 'synced' THEN NULL
              ELSE github_rehost_sync_queue.last_error
            END,
            source_provenance = excluded.source_provenance,
            updated_at = excluded.updated_at`,
    args: [
      tArg(input.repo),
      tArg(incomingJson),
      iArg(maxAttempts),
      tArg(input.sourceProvenance),
      tArg(now),
      iArg(reset ? 1 : 0),
      iArg(reset ? 1 : 0),
      iArg(reset ? 1 : 0),
      iArg(reset ? 1 : 0),
    ],
  };
}

/**
 * Mark a row dispatched (#32397): status -> running and stamp
 * last_dispatched_at. The dispatcher pairs this with a dispatch
 * record (src/dispatch.ts) carrying the generation it dispatched,
 * so completion reconciles against that exact generation.
 */
export function markSyncRunningStmt(repo: string, nowIso: string = queueNow()): Stmt {
  return {
    sql: `UPDATE github_rehost_sync_queue
          SET status = 'running', last_dispatched_at = ?, updated_at = ?
          WHERE repo = ?`,
    args: [tArg(nowIso), tArg(nowIso), tArg(repo)],
  };
}

export function markSyncFailureStmt(repo: string, transition: RetryTransition, nowIso: string = queueNow()): Stmt {
  return {
    sql: `UPDATE github_rehost_sync_queue
          SET status = ?, attempts = ?, next_retry_at = ?, last_error = ?, updated_at = ?
          WHERE repo = ?`,
    args: [
      tArg(transition.status),
      iArg(transition.attempts),
      tArg(transition.nextRetryAt),
      tArg(transition.lastError),
      tArg(nowIso),
      tArg(repo),
    ],
  };
}

export function markSyncSuccessStmt(repo: string, syncedGeneration: number, nowIso: string = queueNow()): Stmt {
  return {
    sql: `UPDATE github_rehost_sync_queue
          SET status = CASE
                WHEN generation_seq > ? THEN 'pending'
                ELSE 'synced'
              END,
              dirty_refs_json = CASE
                WHEN generation_seq > ? THEN dirty_refs_json
                ELSE '[]'
              END,
              attempts = 0,
              next_retry_at = NULL,
              last_error = NULL,
              last_synced_at = ?,
              updated_at = ?
          WHERE repo = ?`,
    args: [iArg(syncedGeneration), iArg(syncedGeneration), tArg(nowIso), tArg(nowIso), tArg(repo)],
  };
}

export interface SyncQueueRow {
  repo: string;
  generation_seq: number;
  dirty_refs: string[];
  status: SyncQueueStatus;
  attempts: number;
  max_attempts: number;
  next_retry_at: string | null;
  last_error: string | null;
  last_dispatched_at: string | null;
  last_synced_at: string | null;
  source_provenance: string | null;
  updated_at: string;
}

function cellText(row: TursoArg[], idx: number): string | null {
  const cell = row[idx];
  return !cell || cell.type === "null" ? null : "value" in cell ? String(cell.value) : null;
}

export async function listSyncQueue(env: SinkEnv): Promise<SyncQueueRow[]> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.execute(SYNC_QUEUE_DDL[0]);
  const res = await q.execute(
    `SELECT repo, generation_seq, dirty_refs_json, status, attempts, max_attempts,
            next_retry_at, last_error, last_dispatched_at, last_synced_at,
            source_provenance, updated_at
     FROM github_rehost_sync_queue
     ORDER BY repo`,
  );
  const rows = res.response?.result?.rows ?? [];
  return rows.map((r) => {
    const rawRefs = cellText(r, 2) ?? "[]";
    let dirtyRefs: string[] = [];
    try {
      const parsed = JSON.parse(rawRefs);
      if (Array.isArray(parsed)) dirtyRefs = parsed.filter((v): v is string => typeof v === "string");
    } catch {
      dirtyRefs = ["*"];
    }
    return {
      repo: cellText(r, 0) ?? "",
      generation_seq: Number(cellText(r, 1) ?? 0) || 0,
      dirty_refs: dirtyRefs,
      status: (cellText(r, 3) ?? "pending") as SyncQueueStatus,
      attempts: Number(cellText(r, 4) ?? 0) || 0,
      max_attempts: Number(cellText(r, 5) ?? DEFAULT_MAX_ATTEMPTS) || DEFAULT_MAX_ATTEMPTS,
      next_retry_at: cellText(r, 6),
      last_error: cellText(r, 7),
      last_dispatched_at: cellText(r, 8),
      last_synced_at: cellText(r, 9),
      source_provenance: cellText(r, 10),
      updated_at: cellText(r, 11) ?? "",
    };
  });
}

/**
 * Enqueue coalesced repair entries for the specified repos (default: all FLEET_REPOS).
 */
export async function enqueueRepairSweep(
  env: SinkEnv,
  repos: string[] = [...FLEET_REPOS],
  opts: { resetDeadLetter?: boolean; nowIso?: string; sourceProvenance?: string } = {},
): Promise<string[]> {
  const validRepos = repos.filter((r) => FLEET_REPOS.has(r));
  if (validRepos.length === 0) return [];
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const nowIso = opts.nowIso ?? queueNow();
  const stmts: Stmt[] = [
    ...SYNC_QUEUE_DDL.map((sql) => ({ sql })),
    ...validRepos.map((repo) =>
      enqueueRehostSyncStmt({
        repo,
        dirtyRefs: ["*"],
        sourceProvenance: opts.sourceProvenance ?? "repair:manual",
        nowIso,
        resetDeadLetter: opts.resetDeadLetter ?? true,
      }),
    ),
  ];
  await q.batch(stmts);
  return validRepos;
}
