// The production QueueStore (#12589, follow-on to PR #12904): the
// same broker-protocol verb engine as the fixture, over the existing
// fleet-queue Turso database (#6741) — no second queue, no schema
// fork. The DDL below is the queue-table subset of the native
// backend's schema (pkgs/fleet/crates/fleet-queue/src/turso_queue/
// core.rs SCHEMA: tasks, leases, lanes, workers, checkpoints,
// repo_task_lane_ledger, events plus their indexes); CREATE TABLE IF
// NOT EXISTS is idempotent against the live fleet-queue DB, where
// every table already exists with these names and shapes. Tables
// owned by other doors (the github-ci mirror, placement_sessions,
// actions_exec_*, merge_intents) are NOT created here — the mirror in particular is a read model maintained by its
// own Worker (pkgs/github-ci/worker/mirror.sql); mirrorLabels reads
// it and throws when the read itself fails, exactly the "never gates
// work" contract the verb engine relies on (it warns and proceeds).
//
// The store is synchronous by the interface's design (see
// queue-store.ts): one embedded libSQL/SQLite connection whose
// conditional UPDATE is the claim atomicity primitive — the losing
// door's UPDATE matches zero rows and the verb engine re-picks,
// exactly as against the native door. The constructor takes the open
// connection (house pattern: SqlStorageLike, cf. pkgs/id/
// hosted-worker); tests inject node:sqlite, local runs a file-backed
// libSQL DB of the same schema. A remote Turso DB is served by
// HranaQueueStore (libsql-hrana-queue-store.ts, #14592) over the
// same schema and codecs — not a second schema.
//
// Value encoding mirrors the native arg_str/arg_json convention:
// scalars as stored, JSON columns (payload, progress, result,
// ready_condition, blocked_deps, ledger platform fields, event
// detail, checkpoint value) as canonical compact JSON text, parsed
// back on read. Guard comparison for object guards canonicalizes
// both sides through json(), so a row the native broker wrote
// (sorted keys) still matches a guard built from the row this store
// read back.

import type { Json } from "./queue-validate.ts";
import type {
  EventCountFilter,
  EventListFilter,
  EventRow,
  HealthSnapshot,
  LaneRow,
  LaneShareRow,
  LeasePressureRow,
  NeedsUserFilter,
  NeedsUserRow,
  StalenessFilter,
  StalenessRow,
  LedgerRow,
  LeaseRow,
  OutboxCircuitRow,
  OutboxListFilter,
  OutboxRow,
  OutboxSnapshot,
  LinkRow,
  NoteRow,
  ResolutionBackfillResult,
  StackRow,
  ReprioritizeSyncRow,
  QueueStore,
  TaskPageFilter,
  TaskRow,
} from "./queue-store.ts";

/** The synchronous embedded-SQL surface this store needs: the house
 *  SqlStorageLike shape (pkgs/id/hosted-worker/src/bridge-store.ts).
 *  One connection serves the statement and the `SELECT changes()`
 *  that follows it — true for embedded libSQL/SQLite connections. */
export interface SyncSqlDb {
  exec(
    query: string,
    ...params: (string | number | bigint | boolean | null | ArrayBuffer | Uint8Array)[]
  ): { toArray(): Record<string, unknown>[] };
}

export type SqlParam = string | number | bigint | boolean | null;

/** Queue tables of the native fleet-queue schema (core.rs SCHEMA),
 *  verbatim names and shapes. IF NOT EXISTS: safe to run against the
 *  live fleet-queue DB, where these already exist. */
export const LIBSQL_QUEUE_SCHEMA: string[] = [
  `CREATE TABLE IF NOT EXISTS tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    queue TEXT NOT NULL, manual_only INTEGER NOT NULL DEFAULT 0, title TEXT, body TEXT,
    payload TEXT NOT NULL DEFAULT '{}', metadata TEXT NOT NULL DEFAULT '{}', dedupe_key TEXT,
    priority INTEGER, status TEXT NOT NULL DEFAULT 'queued',
    not_before TEXT, worker_id TEXT, claimed_at TEXT, lease_until TEXT,
    lane_id TEXT, platform TEXT, attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 1000,
    claim_provider TEXT, claim_model TEXT, claim_variant TEXT, claim_session_id TEXT,
    resume_session_id TEXT,
    progress TEXT NOT NULL DEFAULT '{}', result TEXT NOT NULL DEFAULT '{}',
    last_error TEXT, park_kind TEXT, wait_kind TEXT, ready_condition TEXT,
    required_budget_minutes INTEGER,
    last_checked_at TEXT, check_outcome TEXT,
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    completed_at TEXT,
    blocked_deps TEXT, dep_next_recheck_at TEXT, dep_blocked_until TEXT,
    dep_recheck_seconds INTEGER,
    resolution TEXT, resolution_category TEXT, resolution_substatus TEXT,
    resolution_reason TEXT, resolution_ref TEXT, resolved_by TEXT, resolved_at TEXT)`,
  `CREATE INDEX IF NOT EXISTS tasks_queue_dedupe
    ON tasks(queue, dedupe_key) WHERE dedupe_key IS NOT NULL`,
  `CREATE INDEX IF NOT EXISTS tasks_claim_scan
    ON tasks(queue, status, priority, created_at)`,
  `CREATE INDEX IF NOT EXISTS tasks_status_lease
    ON tasks(status, lease_until)`,
  `CREATE TABLE IF NOT EXISTS leases (
    task_id INTEGER PRIMARY KEY, worker_id TEXT NOT NULL,
    lease_until TEXT NOT NULL, heartbeat_at TEXT NOT NULL)`,
  `CREATE TRIGGER IF NOT EXISTS claim_lease_mirror
    AFTER UPDATE OF status, worker_id, claimed_at, lease_until ON tasks
    WHEN NEW.status = 'claimed' AND NEW.worker_id IS NOT NULL
      AND NEW.lease_until IS NOT NULL
      AND (OLD.status <> 'claimed'
        OR NEW.worker_id IS NOT OLD.worker_id
        OR NEW.claimed_at IS NOT OLD.claimed_at)
    BEGIN
      INSERT INTO leases (task_id, worker_id, lease_until, heartbeat_at)
      VALUES (NEW.id, NEW.worker_id, NEW.lease_until, NEW.updated_at)
      ON CONFLICT(task_id) DO UPDATE SET worker_id = excluded.worker_id,
        lease_until = excluded.lease_until, heartbeat_at = excluded.heartbeat_at;
    END`,
  `CREATE TABLE IF NOT EXISTS lanes (
    lane_id TEXT PRIMARY KEY, worker_id TEXT NOT NULL,
    queue TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1)`,
  `CREATE TABLE IF NOT EXISTS workers (
    worker_id TEXT PRIMARY KEY, role TEXT NOT NULL DEFAULT '',
    display_name TEXT, status TEXT NOT NULL DEFAULT 'idle',
    last_heartbeat_at TEXT, created_at TEXT)`,
  `CREATE TABLE IF NOT EXISTS checkpoints (
    worker_id TEXT NOT NULL, key TEXT NOT NULL,
    value TEXT NOT NULL DEFAULT '{}', updated_at TEXT NOT NULL,
    PRIMARY KEY (worker_id, key))`,
  `CREATE TABLE IF NOT EXISTS repo_task_lane_ledger (
    id INTEGER PRIMARY KEY AUTOINCREMENT, queue TEXT NOT NULL,
    task_id INTEGER NOT NULL UNIQUE, assigned_lane TEXT, executed_lane TEXT, executed_lane_id TEXT,
    exclusion_reason TEXT, opencode_reason TEXT, platform_limit TEXT,
    platform_limit_reason TEXT, assigned_by TEXT, session_id TEXT,
    fallback_reason TEXT, assigned_at TEXT, executed_at TEXT,
    updated_at TEXT NOT NULL)`,
  `CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY AUTOINCREMENT, worker_id TEXT, task_id INTEGER,
    kind TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS events_task ON events(task_id, id)`,
  `CREATE INDEX IF NOT EXISTS events_kind_ts ON events(kind, created_at)`,
  `CREATE INDEX IF NOT EXISTS events_created ON events(created_at)`,
  // The creation outbox (#18257): native core.rs SCHEMA verbatim,
  // so a door-created database holds the outbox with its native
  // name and shape, and against the live fleet-queue DB these are
  // IF-NOT-EXISTS no-ops over the broker's own tables — the door
  // reads the one outbox, never a copy.
  `CREATE TABLE IF NOT EXISTS creation_outbox (
    id TEXT PRIMARY KEY, repo TEXT NOT NULL, kind TEXT NOT NULL,
    payload TEXT NOT NULL DEFAULT '{}', dedup_key TEXT NOT NULL,
    payload_hash TEXT NOT NULL, producer TEXT,
    state TEXT NOT NULL DEFAULT 'pending',
    created_at TEXT NOT NULL, available_at TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 8,
    last_error_class TEXT, lease_owner TEXT, lease_until TEXT,
    github_number INTEGER, github_url TEXT, completed_at TEXT)`,
  `CREATE UNIQUE INDEX IF NOT EXISTS creation_outbox_dedupe
    ON creation_outbox(repo, dedup_key)`,
  `CREATE INDEX IF NOT EXISTS creation_outbox_due
    ON creation_outbox(state, available_at, created_at)`,
  `CREATE TABLE IF NOT EXISTS creation_outbox_circuit (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    consecutive_rate_limits INTEGER NOT NULL DEFAULT 0,
    open_until TEXT, last_error_class TEXT, updated_at TEXT NOT NULL)`,
  // #18256: the native notes + links tables (core.rs SCHEMA,
  // turso_queue::notes / ::links), verbatim names and shapes — the
  // door's store extension for the annotation verbs. IF NOT EXISTS:
  // on the live fleet-queue DB these already exist.
  `CREATE TABLE IF NOT EXISTS task_notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, task_id INTEGER NOT NULL,
    author TEXT NOT NULL, author_kind TEXT NOT NULL DEFAULT 'agent',
    session_id TEXT, model_provider TEXT, model_id TEXT, model_variant TEXT,
    body TEXT NOT NULL, created_at TEXT NOT NULL,
    edited_at TEXT, deleted_at TEXT)`,
  `CREATE INDEX IF NOT EXISTS task_notes_task ON task_notes(task_id, id)`,
  `CREATE TABLE IF NOT EXISTS queue_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT, task_id INTEGER NOT NULL,
    other_kind TEXT NOT NULL, other_repo TEXT, other_number INTEGER,
    other_task_id INTEGER, link_kind TEXT NOT NULL, link_key TEXT NOT NULL,
    created_by TEXT NOT NULL, created_at TEXT NOT NULL,
    removed_at TEXT, removed_by TEXT)`,
  `CREATE INDEX IF NOT EXISTS queue_links_task ON queue_links(task_id, id)`,
  `CREATE INDEX IF NOT EXISTS queue_links_target
    ON queue_links(other_kind, other_repo, other_number, other_task_id)`,
  `CREATE UNIQUE INDEX IF NOT EXISTS queue_links_active_key
    ON queue_links(task_id, link_kind, link_key) WHERE removed_at IS NULL`,
  // #18276: the native merge-intent table (merge_intent.rs
  // MERGE_INTENT_DDL, the DDL of record), verbatim name and
  // shape — the door's store extension for the stack verbs.
  // IF NOT EXISTS: on the live fleet-queue DB it already exists.
  `CREATE TABLE IF NOT EXISTS merge_intents (
    id INTEGER PRIMARY KEY,
    stack_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    repo TEXT NOT NULL,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    head_sha TEXT,
    base_head_sha TEXT,
    issue_number INTEGER,
    pr_number INTEGER,
    owner_lane TEXT NOT NULL,
    owner_worker TEXT NOT NULL,
    owner_session TEXT,
    state TEXT NOT NULL DEFAULT 'intended',
    conflict_detail TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (stack_id, position),
    UNIQUE (repo, branch))`,
  // #18274: the native reprioritize label-sync outbox (core.rs
  // SCHEMA, verbatim names and shapes) — the door records the
  // intent on a reprioritize; the broker's sync worker fulfills
  // it. IF NOT EXISTS: on the live fleet-queue DB it already exists.
  `CREATE TABLE IF NOT EXISTS reprioritize_sync_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT, task_id INTEGER NOT NULL,
    repo TEXT NOT NULL, issue INTEGER NOT NULL, category TEXT NOT NULL,
    label TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0, available_at TEXT NOT NULL,
    last_error_class TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS reprioritize_sync_due
    ON reprioritize_sync_outbox(state, available_at)`,
];

// core.rs TASK_COLS / LEDGER_COLS order: the SELECT column order the
// row readers below rely on.
export const TASK_COLS =
  "id, queue, manual_only, title, body, payload, metadata, dedupe_key, priority, status, " +
  "not_before, worker_id, claimed_at, lease_until, lane_id, platform, attempts, max_attempts, " +
  "claim_provider, claim_model, claim_variant, claim_session_id, resume_session_id, " +
  "progress, result, last_error, park_kind, wait_kind, ready_condition, " +
  "required_budget_minutes, " +
  "last_checked_at, check_outcome, created_at, updated_at, completed_at, " +
  "blocked_deps, dep_next_recheck_at, dep_blocked_until, dep_recheck_seconds, " +
  "resolution, resolution_category, resolution_substatus, resolution_reason, resolution_ref, " +
  "resolved_by, resolved_at";

/** The tasks columns the #18274 store extension adds (the native
 *  resume_session_id + the resolution family): the schema-generation
 *  migration ALTERs each in when a live-generation table predates
 *  it, in every SQL store. All are plain nullable TEXT, exactly as
 *  the native SCHEMA declares them. */
export const TASK_EXTENSION_TEXT_COLS = [
  "resume_session_id",
  "resolution",
  "resolution_category",
  "resolution_substatus",
  "resolution_reason",
  "resolution_ref",
  "resolved_by",
  "resolved_at",
] as const;

/** The native verb_resolution_backfill updates verbatim
 *  (turso_queue/admin.rs, #14170 Q2), in the native order: only
 *  terminal resolutions the stored record proves are inferred;
 *  every ambiguous legacy row stays NULL. */
export const RESOLUTION_BACKFILL_UPDATES = [
  `UPDATE tasks SET resolution = 'done', resolution_category = 'success',
     resolution_substatus = 'verified', resolved_by = COALESCE(worker_id, 'resolution-backfill'),
     resolved_at = COALESCE(completed_at, updated_at, created_at)
   WHERE status = 'done' AND resolution IS NULL
     AND json_extract(result, '$.disposition.verdict') IN ('closed_verified','merged_verified')`,
  `UPDATE tasks SET resolution = 'already_solved', resolution_category = 'success',
     resolution_substatus = 'premise_already_met', resolved_by = COALESCE(worker_id, 'resolution-backfill'),
     resolved_at = COALESCE(completed_at, updated_at, created_at)
   WHERE status = 'done' AND resolution IS NULL
     AND json_extract(result, '$.triage_outcome') = 'already_solved'`,
  `UPDATE tasks SET resolution = 'duplicate', resolution_category = 'redirection',
     resolution_ref = 'task:' || (SELECT twin.id FROM tasks AS twin
         WHERE twin.queue = tasks.queue AND twin.dedupe_key = tasks.dedupe_key
           AND twin.id <> tasks.id AND twin.status IN ('queued','claimed','parked','blocked','done')
         LIMIT 1),
     resolution_reason = 'Uniquely identified as a duplicate of the surviving task during Q2 backfill',
     resolved_by = COALESCE(worker_id, 'resolution-backfill'),
     resolved_at = COALESCE(completed_at, updated_at, created_at)
   WHERE status = 'cancelled' AND resolution IS NULL AND dedupe_key IS NOT NULL
     AND (lower(COALESCE(json_extract(result, '$.cancel_reason'), '')) LIKE '%dedupe%'
          OR lower(COALESCE(json_extract(result, '$.cancel_reason'), '')) LIKE '%duplicate%')
     AND (SELECT count(*) FROM tasks AS twin
         WHERE twin.queue = tasks.queue AND twin.dedupe_key = tasks.dedupe_key
           AND twin.id <> tasks.id AND twin.status IN ('queued','claimed','parked','blocked','done')) = 1`,
] as const;

export const RESOLUTION_CENSUS_SQL = "SELECT count(*) AS n FROM tasks WHERE status IN ('done','cancelled','failed')";
export const RESOLUTION_RESOLVED_SQL =
  "SELECT count(*) AS n FROM tasks WHERE status IN ('done','cancelled','failed') AND resolution IS NOT NULL";
// Project only the latest matching task and its last bind event. A full
// queue read exceeds the D1 response limit even for a single session.
export const SESSION_TASK_SQL = `WITH picked AS (
  SELECT id, claimed_at, not_before FROM tasks
  WHERE CASE WHEN json_valid(progress) THEN json_extract(progress, '$.session_id') END = ?
  ORDER BY COALESCE(claimed_at, '') DESC, id DESC LIMIT 1
)
SELECT picked.*, (
  SELECT created_at FROM events WHERE task_id = picked.id AND kind = 'session_bound'
    AND CASE WHEN json_valid(detail) THEN json_extract(detail, '$.session_id') END = ?
  ORDER BY id DESC LIMIT 1
) AS started_at FROM picked`;

export function readSessionTask(row: Record<string, unknown> | undefined) {
  if (!row) return null;
  const id = intOrNull(row["id"], "id");
  if (id === null) failWhere("missing session task id");
  return {
    id,
    claimedAt: textOrNull(row["claimed_at"], "claimed_at"),
    notBefore: textOrNull(row["not_before"], "not_before"),
    startedAt: textOrNull(row["started_at"], "started_at"),
  };
}

export function recheckSql(kind: "quarantine" | "time"): string {
  const predicate =
    kind === "quarantine"
      ? "instr(last_error, 'quarantined by claim path') = 1"
      : "CASE WHEN json_valid(ready_condition) THEN json_extract(ready_condition, '$.kind') END = 'time'";
  return `SELECT ${TASK_COLS} FROM tasks WHERE status = 'blocked' AND ${predicate} ORDER BY updated_at, id LIMIT ?`;
}

// Evaluate lease and event ownership inside the UPDATE, even if a competing
// writer left the task fields or second-resolution timestamp unchanged.
export function guardRecheck(conds: string[], args: SqlParam[], recheck: { quarantineEventId?: number }): void {
  conds.push("NOT EXISTS (SELECT 1 FROM leases WHERE task_id = tasks.id)");
  if (recheck.quarantineEventId !== undefined) {
    conds.push("(SELECT MAX(id) FROM events WHERE task_id = tasks.id) = ?");
    args.push(recheck.quarantineEventId);
  }
}

export const TASK_INSERT_COLS = TASK_COLS.split(", ").filter((c) => c !== "id");

export const LEDGER_COLS =
  "id, queue, task_id, assigned_lane, executed_lane, executed_lane_id, " +
  "exclusion_reason, opencode_reason, platform_limit, platform_limit_reason, " +
  "assigned_by, session_id, fallback_reason, " +
  "assigned_at, executed_at, updated_at";
export const LEDGER_INSERT_COLS = LEDGER_COLS.split(", ").filter((c) => c !== "id");

const TASK_JSON_COLS = new Set(["payload", "metadata", "progress", "result", "ready_condition", "blocked_deps"]);
const TASK_INT_COLS = new Set([
  "id",
  "priority",
  "attempts",
  "max_attempts",
  "required_budget_minutes",
  "dep_recheck_seconds",
  "manual_only",
]);

export function failWhere(what: string): never {
  throw new Error(`libsql-queue-store: ${what}`);
}

export function textOrNull(v: unknown, col: string): string | null {
  if (v === null || v === undefined) return null;
  if (typeof v === "string") return v;
  failWhere(`text column ${col} holds ${typeof v}`);
}

export function intOrNull(v: unknown, col: string): number | null {
  if (v === null || v === undefined) return null;
  if (typeof v === "number" && Number.isFinite(v)) return Math.trunc(v);
  if (typeof v === "bigint") return Number(v);
  failWhere(`integer column ${col} holds ${typeof v}`);
}

export function jsonValue(v: unknown, col: string): Json {
  if (v === null || v === undefined) return null;
  if (typeof v !== "string") failWhere(`JSON column ${col} holds ${typeof v}`);
  return JSON.parse(v) as Json;
}

/** Canonical compact JSON for storage (native arg_json: Value::to_string). */
export function toStoredJson(v: Json): string | null {
  if (v === null || v === undefined) return null;
  return JSON.stringify(v);
}

export function encodeTaskValue(col: string, v: unknown): SqlParam {
  if (TASK_JSON_COLS.has(col)) return toStoredJson(v as Json);
  if (col === "manual_only") return v === true ? 1 : 0;
  if (TASK_INT_COLS.has(col)) return intOrNull(v, col);
  return textOrNull(v, col);
}

export function readTask(r: Record<string, unknown>): TaskRow {
  const need = (col: string): unknown => {
    if (!(col in r)) failWhere(`task row lacks column ${col}`);
    return r[col];
  };
  return {
    id: intOrNull(need("id"), "id") ?? failWhere("task row has null id"),
    queue: textOrNull(need("queue"), "queue") ?? "",
    manual_only: intOrNull(need("manual_only"), "manual_only") === 1,
    title: textOrNull(need("title"), "title"),
    body: textOrNull(need("body"), "body"),
    payload: jsonValue(need("payload"), "payload"),
    metadata: jsonValue(need("metadata"), "metadata"),
    dedupe_key: textOrNull(need("dedupe_key"), "dedupe_key"),
    priority: intOrNull(need("priority"), "priority"),
    status: textOrNull(need("status"), "status") ?? "",
    not_before: textOrNull(need("not_before"), "not_before"),
    worker_id: textOrNull(need("worker_id"), "worker_id"),
    claimed_at: textOrNull(need("claimed_at"), "claimed_at"),
    lease_until: textOrNull(need("lease_until"), "lease_until"),
    lane_id: textOrNull(need("lane_id"), "lane_id"),
    platform: textOrNull(need("platform"), "platform"),
    attempts: intOrNull(need("attempts"), "attempts") ?? 0,
    max_attempts: intOrNull(need("max_attempts"), "max_attempts") ?? 1000,
    claim_provider: textOrNull(need("claim_provider"), "claim_provider"),
    claim_model: textOrNull(need("claim_model"), "claim_model"),
    claim_variant: textOrNull(need("claim_variant"), "claim_variant"),
    claim_session_id: textOrNull(need("claim_session_id"), "claim_session_id"),
    resume_session_id: textOrNull(need("resume_session_id"), "resume_session_id"),
    progress: jsonValue(need("progress"), "progress"),
    result: jsonValue(need("result"), "result"),
    last_error: textOrNull(need("last_error"), "last_error"),
    park_kind: textOrNull(need("park_kind"), "park_kind"),
    wait_kind: textOrNull(need("wait_kind"), "wait_kind"),
    ready_condition: jsonValue(need("ready_condition"), "ready_condition"),
    required_budget_minutes: intOrNull(need("required_budget_minutes"), "required_budget_minutes"),
    last_checked_at: textOrNull(need("last_checked_at"), "last_checked_at"),
    check_outcome: textOrNull(need("check_outcome"), "check_outcome"),
    created_at: textOrNull(need("created_at"), "created_at") ?? "",
    updated_at: textOrNull(need("updated_at"), "updated_at") ?? "",
    completed_at: textOrNull(need("completed_at"), "completed_at"),
    blocked_deps: jsonValue(need("blocked_deps"), "blocked_deps"),
    dep_next_recheck_at: textOrNull(need("dep_next_recheck_at"), "dep_next_recheck_at"),
    dep_blocked_until: textOrNull(need("dep_blocked_until"), "dep_blocked_until"),
    dep_recheck_seconds: intOrNull(need("dep_recheck_seconds"), "dep_recheck_seconds"),
    resolution: textOrNull(need("resolution"), "resolution"),
    resolution_category: textOrNull(need("resolution_category"), "resolution_category"),
    resolution_substatus: textOrNull(need("resolution_substatus"), "resolution_substatus"),
    resolution_reason: textOrNull(need("resolution_reason"), "resolution_reason"),
    resolution_ref: textOrNull(need("resolution_ref"), "resolution_ref"),
    resolved_by: textOrNull(need("resolved_by"), "resolved_by"),
    resolved_at: textOrNull(need("resolved_at"), "resolved_at"),
  };
}

export function readLedger(r: Record<string, unknown>): LedgerRow {
  const text = (col: string): string | null => textOrNull(r[col], col);
  return {
    id: intOrNull(r["id"], "id") ?? failWhere("ledger row has null id"),
    queue: text("queue") ?? "",
    task_id: intOrNull(r["task_id"], "task_id") ?? failWhere("ledger row has null task_id"),
    assigned_lane: text("assigned_lane"),
    executed_lane: text("executed_lane"),
    executed_lane_id: text("executed_lane_id"),
    exclusion_reason: text("exclusion_reason"),
    opencode_reason: text("opencode_reason"),
    platform_limit: text("platform_limit"),
    platform_limit_reason: text("platform_limit_reason"),
    assigned_by: text("assigned_by"),
    session_id: text("session_id"),
    fallback_reason: text("fallback_reason"),
    assigned_at: text("assigned_at"),
    executed_at: text("executed_at"),
    updated_at: text("updated_at"),
  };
}

export function readEvent(r: Record<string, unknown>): EventRow {
  return {
    id: intOrNull(r["id"], "id") ?? failWhere("event row has null id"),
    worker_id: textOrNull(r["worker_id"], "worker_id"),
    task_id: intOrNull(r["task_id"], "task_id"),
    kind: textOrNull(r["kind"], "kind") ?? "",
    detail: jsonValue(r["detail"], "detail"),
    created_at: textOrNull(r["created_at"], "created_at") ?? "",
  };
}

export const NOTE_COLS =
  "id, task_id, author, author_kind, session_id, model_provider, model_id, model_variant, " +
  "body, created_at, edited_at, deleted_at";
export const NOTE_INSERT_COLS = NOTE_COLS.split(", ").filter((c) => c !== "id");

export const LINK_COLS =
  "id, task_id, other_kind, other_repo, other_number, other_task_id, link_kind, link_key, " +
  "created_by, created_at, removed_at, removed_by";
export const LINK_INSERT_COLS = LINK_COLS.split(", ").filter((c) => c !== "id");

export function readNote(r: Record<string, unknown>): NoteRow {
  const need = (col: string): unknown => {
    if (!(col in r)) failWhere(`note row lacks column ${col}`);
    return r[col];
  };
  return {
    id: intOrNull(need("id"), "id") ?? failWhere("note row has null id"),
    task_id: intOrNull(need("task_id"), "task_id") ?? failWhere("note row has null task_id"),
    author: textOrNull(need("author"), "author") ?? "",
    author_kind: textOrNull(need("author_kind"), "author_kind") ?? "agent",
    session_id: textOrNull(need("session_id"), "session_id"),
    model_provider: textOrNull(need("model_provider"), "model_provider"),
    model_id: textOrNull(need("model_id"), "model_id"),
    model_variant: textOrNull(need("model_variant"), "model_variant"),
    body: textOrNull(need("body"), "body") ?? "",
    created_at: textOrNull(need("created_at"), "created_at") ?? "",
    edited_at: textOrNull(need("edited_at"), "edited_at"),
    deleted_at: textOrNull(need("deleted_at"), "deleted_at"),
  };
}

export function readLink(r: Record<string, unknown>): LinkRow {
  const need = (col: string): unknown => {
    if (!(col in r)) failWhere(`link row lacks column ${col}`);
    return r[col];
  };
  return {
    id: intOrNull(need("id"), "id") ?? failWhere("link row has null id"),
    task_id: intOrNull(need("task_id"), "task_id") ?? failWhere("link row has null task_id"),
    other_kind: textOrNull(need("other_kind"), "other_kind") ?? "",
    other_repo: textOrNull(need("other_repo"), "other_repo"),
    other_number: intOrNull(need("other_number"), "other_number"),
    other_task_id: intOrNull(need("other_task_id"), "other_task_id"),
    link_kind: textOrNull(need("link_kind"), "link_kind") ?? "",
    link_key: textOrNull(need("link_key"), "link_key") ?? "",
    created_by: textOrNull(need("created_by"), "created_by") ?? "",
    created_at: textOrNull(need("created_at"), "created_at") ?? "",
    removed_at: textOrNull(need("removed_at"), "removed_at"),
    removed_by: textOrNull(need("removed_by"), "removed_by"),
  };
}

/** Encode one note/link column value for storage: ids/counts as
 *  integers, everything else as text-or-null (the native shapes). */
export function encodeNoteLinkValue(col: string, v: unknown): SqlParam {
  if (col === "id" || col === "task_id" || col === "other_number" || col === "other_task_id") {
    return intOrNull(v, col);
  }
  return textOrNull(v, col);
}

export const REPRIORITIZE_SYNC_COLS =
  "id, task_id, repo, issue, category, label, state, attempts, available_at, " +
  "last_error_class, created_at, updated_at";
export const REPRIORITIZE_SYNC_INSERT_COLS = REPRIORITIZE_SYNC_COLS.split(", ").filter((c) => c !== "id");

export function readReprioritizeSync(r: Record<string, unknown>): ReprioritizeSyncRow {
  const need = (col: string): unknown => {
    if (!(col in r)) failWhere(`reprioritize sync row lacks column ${col}`);
    return r[col];
  };
  return {
    id: intOrNull(need("id"), "id") ?? failWhere("reprioritize sync row has null id"),
    task_id: intOrNull(need("task_id"), "task_id") ?? failWhere("reprioritize sync row has null task_id"),
    repo: textOrNull(need("repo"), "repo") ?? "",
    issue: intOrNull(need("issue"), "issue") ?? failWhere("reprioritize sync row has null issue"),
    category: textOrNull(need("category"), "category") ?? "",
    label: textOrNull(need("label"), "label") ?? "",
    state: textOrNull(need("state"), "state") ?? "",
    attempts: intOrNull(need("attempts"), "attempts") ?? 0,
    available_at: textOrNull(need("available_at"), "available_at") ?? "",
    last_error_class: textOrNull(need("last_error_class"), "last_error_class"),
    created_at: textOrNull(need("created_at"), "created_at") ?? "",
    updated_at: textOrNull(need("updated_at"), "updated_at") ?? "",
  };
}

/** Encode one reprioritize-sync column value for storage:
 *  ids/counts as integers, everything else as text-or-null. */
export function encodeReprioritizeSyncValue(col: string, v: unknown): SqlParam {
  if (col === "id" || col === "task_id" || col === "issue" || col === "attempts") {
    return intOrNull(v, col);
  }
  return textOrNull(v, col);
}

// Native MERGE_INTENT_COLS order (merge_intent.rs /
// turso_queue::stacks_outbox): the SELECT column order
// readStack relies on.
export const STACK_COLS =
  "id, stack_id, position, repo, branch, base_branch, head_sha, base_head_sha, issue_number, pr_number, " +
  "owner_lane, owner_worker, owner_session, state, conflict_detail, created_at, updated_at";
export const STACK_INSERT_COLS = STACK_COLS.split(", ").filter((c) => c !== "id");

export function readStack(r: Record<string, unknown>): StackRow {
  const need = (col: string): unknown => {
    if (!(col in r)) failWhere(`stack row lacks column ${col}`);
    return r[col];
  };
  return {
    id: intOrNull(need("id"), "id") ?? failWhere("stack row has null id"),
    stack_id: textOrNull(need("stack_id"), "stack_id") ?? "",
    position: intOrNull(need("position"), "position") ?? failWhere("stack row has null position"),
    repo: textOrNull(need("repo"), "repo") ?? "",
    branch: textOrNull(need("branch"), "branch") ?? "",
    base_branch: textOrNull(need("base_branch"), "base_branch") ?? "",
    head_sha: textOrNull(need("head_sha"), "head_sha"),
    base_head_sha: textOrNull(need("base_head_sha"), "base_head_sha"),
    issue_number: intOrNull(need("issue_number"), "issue_number"),
    pr_number: intOrNull(need("pr_number"), "pr_number"),
    owner_lane: textOrNull(need("owner_lane"), "owner_lane") ?? "",
    owner_worker: textOrNull(need("owner_worker"), "owner_worker") ?? "",
    owner_session: textOrNull(need("owner_session"), "owner_session"),
    state: textOrNull(need("state"), "state") ?? "",
    conflict_detail: textOrNull(need("conflict_detail"), "conflict_detail"),
    created_at: textOrNull(need("created_at"), "created_at") ?? "",
    updated_at: textOrNull(need("updated_at"), "updated_at") ?? "",
  };
}

/** Encode one merge-intent column value for storage: position
 *  and the issue/PR numbers as integers, everything else as
 *  text-or-null (the native shapes). */
export function encodeStackValue(col: string, v: unknown): SqlParam {
  if (col === "id" || col === "position" || col === "issue_number" || col === "pr_number") {
    return intOrNull(v, col);
  }
  return textOrNull(v, col);
}

export interface LibSQLQueueStoreOpts {
  /** Clock for checkpoint updated_at (never read back through the
   *  interface; injected for deterministic tests). */
  nowIso?: () => string;
  /** What health reports: the Turso project source and netloc the
   *  connection serves (native health names project_netloc /
   *  project_source the same way). */
  projectSource?: string;
  netloc?: string | null;
}

/** WHERE clause + args for the bounded task page (#17168), shared
 *  by every SQL store so the parity suites pin one predicate set.
 *  Mirrors the fixture store's in-memory predicates field for
 *  field; the ORDER BY mirrors the verbs' in-memory sorts (list:
 *  priority NULLs last, priority, created_at, id — dep_recheck:
 *  dep_next_recheck_at NULLs first via the '' coalesce, then id). */
export function taskPageSql(filter: TaskPageFilter): { where: string; args: SqlParam[]; orderBy: string } {
  const conds: string[] = [];
  const args: SqlParam[] = [];
  if (filter.queue !== undefined) {
    conds.push("queue = ?");
    args.push(filter.queue);
  }
  if (filter.status !== undefined) {
    conds.push("status = ?");
    args.push(filter.status);
  }
  if (filter.laneId !== undefined) {
    conds.push("lane_id = ?");
    args.push(filter.laneId);
  }
  if (filter.workerId !== undefined) {
    conds.push("worker_id = ?");
    args.push(filter.workerId);
  }
  if (filter.notBeforeLte !== undefined) {
    conds.push("(not_before IS NULL OR not_before <= ?)");
    args.push(filter.notBeforeLte);
  }
  if (filter.taskId !== undefined) {
    conds.push("id = ?");
    args.push(filter.taskId);
  }
  if (filter.dedupeKey !== undefined) {
    conds.push("dedupe_key = ?");
    args.push(filter.dedupeKey);
  }
  if (filter.depDueBefore !== undefined) {
    conds.push(
      "status = 'blocked' AND blocked_deps IS NOT NULL AND (dep_next_recheck_at IS NULL OR dep_next_recheck_at <= ?)",
    );
    args.push(filter.depDueBefore);
  }
  const orderBy =
    filter.order === "list"
      ? "(priority IS NULL) ASC, priority ASC, created_at ASC, id ASC"
      : "COALESCE(dep_next_recheck_at, '') ASC, id ASC";
  return { where: conds.length > 0 ? ` WHERE ${conds.join(" AND ")}` : "", args, orderBy };
}

/** WHERE clause + args for the bounded event count (#17168):
 *  kind exact, created_at strictly after since. */
export function eventCountSql(filter: EventCountFilter): { where: string; args: SqlParam[] } {
  const conds: string[] = [];
  const args: SqlParam[] = [];
  if (filter.kind !== undefined) {
    conds.push("kind = ?");
    args.push(filter.kind);
  }
  if (filter.since !== undefined) {
    conds.push("created_at > ?");
    args.push(filter.since);
  }
  return { where: conds.length > 0 ? ` WHERE ${conds.join(" AND ")}` : "", args };
}

/** WHERE clause + args for the bounded event page (#17168):
 *  task_id / kind exact, created_at at or after since. */
export function eventListSql(filter: EventListFilter): { where: string; args: SqlParam[] } {
  const conds: string[] = [];
  const args: SqlParam[] = [];
  if (filter.taskId !== undefined) {
    conds.push("task_id = ?");
    args.push(filter.taskId);
  }
  if (filter.kind !== undefined) {
    conds.push("kind = ?");
    args.push(filter.kind);
  }
  if (filter.since !== undefined) {
    conds.push("created_at >= ?");
    args.push(filter.since);
  }
  return { where: conds.length > 0 ? ` WHERE ${conds.join(" AND ")}` : "", args };
}

// Native OUTBOX_COLS order (turso_queue/stacks_outbox.rs): the
// SELECT column order readOutbox relies on.
export const OUTBOX_COLS =
  "id, repo, kind, payload, dedup_key, payload_hash, producer, state, created_at, available_at, " +
  "attempt_count, max_attempts, last_error_class, lease_owner, lease_until, " +
  "github_number, github_url, completed_at";
export const OUTBOX_INSERT_COLS = OUTBOX_COLS.split(", ");

export function readOutbox(r: Record<string, unknown>): OutboxRow {
  return {
    id: textOrNull(r["id"], "id") ?? "",
    repo: textOrNull(r["repo"], "repo") ?? "",
    kind: textOrNull(r["kind"], "kind") ?? "",
    payload: jsonValue(r["payload"], "payload"),
    dedup_key: textOrNull(r["dedup_key"], "dedup_key") ?? "",
    payload_hash: textOrNull(r["payload_hash"], "payload_hash") ?? "",
    producer: textOrNull(r["producer"], "producer"),
    state: textOrNull(r["state"], "state") ?? "",
    created_at: textOrNull(r["created_at"], "created_at") ?? "",
    available_at: textOrNull(r["available_at"], "available_at") ?? "",
    attempt_count: intOrNull(r["attempt_count"], "attempt_count") ?? 0,
    max_attempts: intOrNull(r["max_attempts"], "max_attempts") ?? 0,
    last_error_class: textOrNull(r["last_error_class"], "last_error_class"),
    lease_owner: textOrNull(r["lease_owner"], "lease_owner"),
    lease_until: textOrNull(r["lease_until"], "lease_until"),
    github_number: intOrNull(r["github_number"], "github_number"),
    github_url: textOrNull(r["github_url"], "github_url"),
    completed_at: textOrNull(r["completed_at"], "completed_at"),
  };
}

/** Encode one outbox value for storage: payload as canonical JSON
 *  text, counts as integers, everything else as stored text. */
export function encodeOutboxValue(col: string, v: unknown): SqlParam {
  if (col === "payload") return toStoredJson(v as Json);
  if (col === "attempt_count" || col === "max_attempts" || col === "github_number") return intOrNull(v, col);
  return textOrNull(v, col);
}

/** WHERE clause + args for the bounded outbox page (#18257):
 *  repo / state exact, the native verb_outbox_list predicates. */
export function outboxListSql(filter: OutboxListFilter): { where: string; args: SqlParam[] } {
  const conds: string[] = [];
  const args: SqlParam[] = [];
  if (filter.repo !== undefined) {
    conds.push("repo = ?");
    args.push(filter.repo);
  }
  if (filter.state !== undefined) {
    conds.push("state = ?");
    args.push(filter.state);
  }
  return { where: conds.length > 0 ? ` WHERE ${conds.join(" AND ")}` : "", args };
}

/** SQL + args for the bounded query-bundle reads (#18255), shared
 *  by every SQL store so the three implementations cannot drift.
 *  The predicates are the native turso_queue verbs' own, ported
 *  verbatim except where the door's schema differs (events stand
 *  in for task_history; no resolved_at column). */
export function stalenessRowsSql(filter: StalenessFilter): { sql: string; args: SqlParam[] } {
  const args: SqlParam[] = [filter.staleCutoffIso];
  let sql =
    "SELECT t.id, t.queue, t.status, t.title, t.worker_id, t.priority, " +
    "e.id AS last_history_id, e.kind AS last_kind, NULL AS last_to_status, e.worker_id AS last_actor, " +
    "COALESCE(e.created_at, t.updated_at) AS last_transition_at " +
    "FROM tasks t " +
    "LEFT JOIN events e ON e.id = (SELECT MAX(e2.id) FROM events e2 WHERE e2.task_id = t.id) " +
    "WHERE t.status IN ('queued', 'claimed', 'parked', 'blocked', 'handed_off') " +
    "AND COALESCE(e.created_at, t.updated_at) < ?";
  if (filter.queue !== null) {
    sql += " AND t.queue = ?";
    args.push(filter.queue);
  }
  sql += " ORDER BY last_transition_at ASC LIMIT ?";
  args.push(filter.limit);
  return { sql, args };
}

export function leaseRowsSql(filter: StalenessFilter): { sql: string; args: SqlParam[] } {
  const args: SqlParam[] = [filter.leaseCutoffIso];
  let sql =
    "SELECT id, queue, status, title, worker_id, priority, claimed_at, lease_until " +
    "FROM tasks WHERE status = 'claimed' AND lease_until IS NOT NULL AND lease_until <= ?";
  if (filter.queue !== null) {
    sql += " AND queue = ?";
    args.push(filter.queue);
  }
  sql += " ORDER BY lease_until ASC LIMIT ?";
  args.push(filter.limit);
  return { sql, args };
}

export function needsUserRowsSql(filter: NeedsUserFilter): { sql: string; args: SqlParam[] } {
  const args: SqlParam[] = [];
  let sql =
    "SELECT t.id, t.queue, t.status, t.title, t.worker_id, t.priority, " +
    "json_extract(t.metadata, '$.question') AS question, " +
    "(SELECT MAX(e.created_at) FROM events e WHERE e.task_id = t.id) AS last_transition_at, " +
    "CASE WHEN t.blocked_deps LIKE '[%' THEN json_array_length(t.blocked_deps) ELSE 0 END AS blocked_by_count_cache " +
    "FROM tasks t " +
    "WHERE t.status IN ('blocked', 'parked') " +
    "AND json_extract(t.metadata, '$.question') IS NOT NULL";
  if (filter.queue !== null) {
    sql += " AND t.queue = ?";
    args.push(filter.queue);
  }
  if (filter.state !== null) {
    sql += " AND json_extract(t.metadata, '$.question.state') = ?";
    args.push(filter.state);
  }
  sql += " ORDER BY COALESCE(last_transition_at, t.updated_at) ASC LIMIT ?";
  args.push(filter.limit);
  return { sql, args };
}

export const LANE_SHARE_ROWS_SQL =
  "SELECT t.id AS task_id, t.queue, t.status, " +
  "substr(COALESCE(NULLIF(t.completed_at, ''), t.updated_at), 1, 10) AS completed_on, " +
  "CASE WHEN t.status = 'done' THEN l.executed_lane ELSE NULL END AS executed_lane, " +
  "CASE WHEN t.status IN ('cancelled', 'failed') THEN 'terminal-' || t.status " +
  "WHEN l.task_id IS NULL THEN 'unrecorded' " +
  "WHEN l.exclusion_reason IS NOT NULL THEN l.exclusion_reason " +
  "WHEN l.executed_lane IS NULL THEN 'unrecorded' " +
  "WHEN l.executed_lane NOT IN ('opencode', 'direct') THEN 'unknown-lane:' || l.executed_lane " +
  "ELSE NULL END AS exclusion_reason, " +
  "l.fallback_reason " +
  "FROM tasks t LEFT JOIN repo_task_lane_ledger l ON l.task_id = t.id " +
  "WHERE t.status IN ('done', 'cancelled', 'failed') " +
  "AND substr(COALESCE(NULLIF(t.completed_at, ''), t.updated_at), 1, 10) >= ? " +
  "AND substr(COALESCE(NULLIF(t.completed_at, ''), t.updated_at), 1, 10) <= ? " +
  "ORDER BY completed_on, t.queue, t.id";

const numOrNull = (v: unknown): number | null => (typeof v === "number" ? v : typeof v === "bigint" ? Number(v) : null);
const strOrNull = (v: unknown): string | null => (typeof v === "string" ? v : null);

export function readStalenessRow(r: Record<string, unknown>): StalenessRow {
  return {
    id: Number(r.id),
    queue: String(r.queue),
    status: String(r.status),
    title: strOrNull(r.title),
    worker_id: strOrNull(r.worker_id),
    priority: numOrNull(r.priority),
    last_history_id: numOrNull(r.last_history_id),
    last_kind: strOrNull(r.last_kind),
    last_to_status: strOrNull(r.last_to_status),
    last_actor: strOrNull(r.last_actor),
    last_transition_at: String(r.last_transition_at),
  };
}

export function readLeasePressureRow(r: Record<string, unknown>): LeasePressureRow {
  return {
    id: Number(r.id),
    queue: String(r.queue),
    status: String(r.status),
    title: strOrNull(r.title),
    worker_id: strOrNull(r.worker_id),
    priority: numOrNull(r.priority),
    claimed_at: strOrNull(r.claimed_at),
    lease_until: strOrNull(r.lease_until),
  };
}

export function readNeedsUserRow(r: Record<string, unknown>): NeedsUserRow {
  let question: Json = null;
  if (typeof r.question === "string") {
    try {
      question = JSON.parse(r.question) as Json;
    } catch {
      question = r.question;
    }
  } else if (r.question !== undefined && r.question !== null) {
    question = r.question as Json;
  }
  return {
    id: Number(r.id),
    queue: String(r.queue),
    status: String(r.status),
    title: strOrNull(r.title),
    worker_id: strOrNull(r.worker_id),
    priority: numOrNull(r.priority),
    question,
    last_transition_at: strOrNull(r.last_transition_at),
    blocked_by_count_cache: Number(r.blocked_by_count_cache ?? 0),
  };
}

export function readLaneShareRow(r: Record<string, unknown>): LaneShareRow {
  return {
    task_id: Number(r.task_id),
    queue: String(r.queue),
    status: String(r.status),
    completed_on: String(r.completed_on),
    executed_lane: strOrNull(r.executed_lane),
    exclusion_reason: strOrNull(r.exclusion_reason),
    fallback_reason: strOrNull(r.fallback_reason),
  };
}

/** The production QueueStore over an open embedded libSQL/SQLite
 *  connection holding the fleet-queue schema (file-backed local
 *  libSQL for tests/local dev; the same tables as the fleet-queue
 *  Turso DB, never a second queue). Every mutation that must be
 *  atomic is one conditional UPDATE — the single-writer serialization
 *  is the connection's own, exactly the guarantee the native door
 *  gets from libSQL. */
export class LibSQLQueueStore implements QueueStore {
  private readonly nowIso: () => string;
  private readonly projectSource: string;
  private readonly netloc: string | null;

  constructor(
    private readonly db: SyncSqlDb,
    opts: LibSQLQueueStoreOpts = {},
  ) {
    this.nowIso = opts.nowIso ?? (() => new Date().toISOString());
    this.projectSource = opts.projectSource ?? "fleet-queue";
    this.netloc = opts.netloc ?? null;
    for (const stmt of LIBSQL_QUEUE_SCHEMA) {
      db.exec(stmt);
    }
    // The tasks schema-generation migration (#14985): CREATE TABLE
    // IF NOT EXISTS never alters an existing table, and databases
    // carrying the live generation (an export of the live plane)
    // predate manual_only and metadata — ALTER them in additively,
    // idempotently, here at open. The same migration runs in
    // D1QueueStore.ready() and HranaQueueStore.ready(); the native
    // broker's ensure_schema does it for its full column set. The
    // live-generation fixture and the determinations (max_attempts
    // default, native-only columns) are recorded in
    // test/queue-live-generation-fixture.ts and pinned by
    // test/live-generation-queue-parity.test.ts.
    const cols = db.exec("SELECT name FROM pragma_table_info('tasks')").toArray();
    if (!cols.some((col) => col["name"] === "manual_only")) {
      db.exec("ALTER TABLE tasks ADD COLUMN manual_only INTEGER NOT NULL DEFAULT 0");
    }
    if (!cols.some((col) => col["name"] === "metadata")) {
      db.exec("ALTER TABLE tasks ADD COLUMN metadata TEXT NOT NULL DEFAULT '{}' ");
    }
    // The #18274 store extension: a live-generation table also
    // predates resume_session_id and the resolution family (the
    // native broker models both; the door now does too).
    for (const col of TASK_EXTENSION_TEXT_COLS) {
      if (!cols.some((c) => c["name"] === col)) {
        db.exec(`ALTER TABLE tasks ADD COLUMN ${col} TEXT`);
      }
    }
  }

  /** Rows the last statement changed (same-connection SELECT
   *  changes(), the embedded equivalent of the native affected). */
  private changes(): number {
    const rows = this.db.exec("SELECT changes() AS n").toArray();
    const n = rows[0]?.["n"];
    return typeof n === "number" ? n : typeof n === "bigint" ? Number(n) : 0;
  }

  async insertTask(row: Omit<TaskRow, "id">): Promise<TaskRow> {
    const rec = row as unknown as Record<string, unknown>;
    const cols = TASK_INSERT_COLS;
    const placeholders = cols.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO tasks (${cols.join(", ")}) VALUES (${placeholders})`,
      ...cols.map((c) => encodeTaskValue(c, rec[c]) as string | number | bigint | boolean | null),
    );
    const got = this.db.exec(`SELECT ${TASK_COLS} FROM tasks WHERE id = last_insert_rowid()`).toArray();
    if (got.length === 0) failWhere("insertTask lost the inserted row");
    return readTask(got[0] as Record<string, unknown>);
  }

  async getTask(id: number): Promise<TaskRow | null> {
    const rows = this.db.exec(`SELECT ${TASK_COLS} FROM tasks WHERE id = ?`, id).toArray();
    if (rows.length === 0) return null;
    return readTask(rows[0] as Record<string, unknown>);
  }

  async tasksByDedupe(queue: string, dedupeKey: string): Promise<TaskRow[]> {
    return this.db
      .exec(`SELECT ${TASK_COLS} FROM tasks WHERE queue = ? AND dedupe_key = ? ORDER BY id ASC`, queue, dedupeKey)
      .toArray()
      .map((r) => readTask(r as Record<string, unknown>));
  }

  async allTasks(): Promise<TaskRow[]> {
    return this.db
      .exec(`SELECT ${TASK_COLS} FROM tasks ORDER BY id ASC`)
      .toArray()
      .map((r) => readTask(r as Record<string, unknown>));
  }

  async latestSessionTask(sessionId: string) {
    const rows = this.db.exec(SESSION_TASK_SQL, sessionId, sessionId).toArray();
    return readSessionTask(rows[0]);
  }

  async recheckCandidates(kind: "quarantine" | "time", limit: number): Promise<TaskRow[]> {
    const rows = this.db.exec(recheckSql(kind), Math.max(0, limit)).toArray();
    return rows.map((r) => readTask(r as Record<string, unknown>));
  }

  async liveIdentityCandidates(kind: string, statuses: string[]): Promise<TaskRow[]> {
    if (statuses.length === 0) return [];
    const placeholders = statuses.map(() => "?").join(", ");
    return this.db
      .exec(
        `SELECT ${TASK_COLS} FROM tasks WHERE status IN (${placeholders}) AND json_extract(payload, '$.kind') = ? ORDER BY id ASC`,
        ...statuses,
        kind,
      )
      .toArray()
      .map((r) => readTask(r as Record<string, unknown>));
  }

  async claimedExpired(nowIso: string): Promise<TaskRow[]> {
    return this.db
      .exec(
        `SELECT ${TASK_COLS} FROM tasks WHERE status = 'claimed' AND lease_until IS NOT NULL AND lease_until < ? ORDER BY id ASC`,
        nowIso,
      )
      .toArray()
      .map((r) => readTask(r as Record<string, unknown>));
  }

  async missingPayloadTaskIds(queue: string | null): Promise<number[]> {
    const qf = queue !== null ? " AND queue = ?" : "";
    const args: SqlParam[] = queue !== null ? [queue] : [];
    return this.db
      .exec(
        `SELECT id FROM tasks WHERE status IN ('queued', 'parked', 'handed_off') AND (payload IS NULL OR TRIM(payload) IN ('', 'null', '{}'))${qf} ORDER BY id ASC`,
        ...args,
      )
      .toArray()
      .map((r) => Number((r as Record<string, unknown>).id));
  }

  async healthSnapshot(queueFilter: string | null, since24Iso: string, since7Iso: string): Promise<HealthSnapshot> {
    const qf = queueFilter !== null ? " AND queue = ?" : "";
    const qArgs = queueFilter !== null ? [queueFilter] : [];
    const counts = this.db
      .exec(`SELECT queue, status, COUNT(*) AS n FROM tasks WHERE 1 = 1${qf} GROUP BY queue, status`, ...qArgs)
      .toArray();
    const atCap = this.db
      .exec(
        `SELECT queue, COUNT(*) AS n FROM tasks WHERE status = 'queued' AND attempts >= max_attempts${qf} GROUP BY queue`,
        ...qArgs,
      )
      .toArray();
    const oldest = this.db
      .exec(`SELECT queue, MIN(created_at) AS oldest FROM tasks WHERE status = 'queued'${qf} GROUP BY queue`, ...qArgs)
      .toArray();
    const dep = this.db
      .exec(
        `SELECT queue, COUNT(*) AS n FROM tasks WHERE status = 'blocked' AND blocked_deps IS NOT NULL${qf} GROUP BY queue`,
        ...qArgs,
      )
      .toArray();
    const parked = this.db
      .exec(`SELECT queue, not_before FROM tasks WHERE status = 'parked' AND not_before IS NOT NULL${qf}`, ...qArgs)
      .toArray();
    const termArgs = queueFilter !== null ? [since7Iso, queueFilter] : [since7Iso];
    const t7 = this.db
      .exec(
        `SELECT t.queue AS queue, COUNT(*) AS n FROM events e JOIN tasks t ON t.id = e.task_id WHERE e.kind IN ('completed', 'failed') AND e.created_at > ?${queueFilter !== null ? " AND t.queue = ?" : ""} GROUP BY t.queue`,
        ...termArgs,
      )
      .toArray();
    const term24Args = queueFilter !== null ? [since24Iso, queueFilter] : [since24Iso];
    const t24 = this.db
      .exec(
        `SELECT t.queue AS queue, COUNT(*) AS n FROM events e JOIN tasks t ON t.id = e.task_id WHERE e.kind IN ('completed', 'failed') AND e.created_at > ?${queueFilter !== null ? " AND t.queue = ?" : ""} GROUP BY t.queue`,
        ...term24Args,
      )
      .toArray();
    const num = (v: unknown): number => (typeof v === "number" ? v : typeof v === "bigint" ? Number(v) : 0);
    const str = (v: unknown): string => (typeof v === "string" ? v : "");
    return {
      statusCounts: counts.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        status: str((r as Record<string, unknown>)["status"]),
        count: num((r as Record<string, unknown>)["n"]),
      })),
      atCapQueued: atCap.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        count: num((r as Record<string, unknown>)["n"]),
      })),
      oldestQueuedAt: oldest.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        oldest:
          typeof (r as Record<string, unknown>)["oldest"] === "string"
            ? ((r as Record<string, unknown>)["oldest"] as string)
            : null,
      })),
      depBlocked: dep.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        count: num((r as Record<string, unknown>)["n"]),
      })),
      parkedNotBefore: parked.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        not_before: str((r as Record<string, unknown>)["not_before"]),
      })),
      terminal7: t7.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        count: num((r as Record<string, unknown>)["n"]),
      })),
      terminal24: t24.map((r) => ({
        queue: str((r as Record<string, unknown>)["queue"]),
        count: num((r as Record<string, unknown>)["n"]),
      })),
    };
  }

  async listTasksPage(filter: TaskPageFilter): Promise<{ rows: TaskRow[]; total: number }> {
    const { where, args, orderBy } = taskPageSql(filter);
    const total = Number(
      (this.db.exec(`SELECT COUNT(*) AS n FROM tasks${where}`, ...args).toArray()[0] as Record<string, unknown>).n,
    );
    const rows = this.db
      .exec(
        `SELECT ${TASK_COLS} FROM tasks${where} ORDER BY ${orderBy} LIMIT ? OFFSET ?`,
        ...args,
        filter.limit,
        filter.offset,
      )
      .toArray()
      .map((r) => readTask(r as Record<string, unknown>));
    return { rows, total };
  }

  async countEvents(filter: EventCountFilter): Promise<number> {
    const { where, args } = eventCountSql(filter);
    return Number(
      (this.db.exec(`SELECT COUNT(*) AS n FROM events${where}`, ...args).toArray()[0] as Record<string, unknown>).n,
    );
  }

  async listEvents(filter: EventListFilter, limit: number): Promise<EventRow[]> {
    const { where, args } = eventListSql(filter);
    return this.db
      .exec(
        `SELECT id, worker_id, task_id, kind, detail, created_at FROM events${where} ORDER BY id ASC LIMIT ?`,
        ...args,
        limit,
      )
      .toArray()
      .map((r) => readEvent(r as Record<string, unknown>));
  }

  async listOutbox(filter: OutboxListFilter, limit: number): Promise<OutboxRow[]> {
    const { where, args } = outboxListSql(filter);
    return this.db
      .exec(`SELECT ${OUTBOX_COLS} FROM creation_outbox${where} ORDER BY created_at ASC LIMIT ?`, ...args, limit)
      .toArray()
      .map((r) => readOutbox(r as Record<string, unknown>));
  }

  async outboxSnapshot(): Promise<OutboxSnapshot> {
    const counts = this.db.exec("SELECT state, COUNT(*) AS n FROM creation_outbox GROUP BY state").toArray() as Array<
      Record<string, unknown>
    >;
    const agg = this.db
      .exec("SELECT MIN(created_at) AS oldest FROM creation_outbox WHERE state IN ('pending', 'uncertain')")
      .toArray()[0] as Record<string, unknown>;
    const total = this.db
      .exec("SELECT COALESCE(SUM(attempt_count), 0) AS attempts FROM creation_outbox")
      .toArray()[0] as Record<string, unknown>;
    const lastErr = this.db
      .exec(
        "SELECT last_error_class FROM creation_outbox WHERE last_error_class IS NOT NULL ORDER BY created_at DESC LIMIT 1",
      )
      .toArray()[0] as Record<string, unknown> | undefined;
    const circuit = this.db
      .exec("SELECT open_until, last_error_class FROM creation_outbox_circuit WHERE id = 1")
      .toArray()[0] as Record<string, unknown> | undefined;
    return {
      stateCounts: counts.map((r) => ({
        state: textOrNull(r["state"], "state") ?? "",
        count: intOrNull(r["n"], "n") ?? 0,
      })),
      oldestPendingAt: textOrNull(agg["oldest"], "oldest"),
      totalAttempts: intOrNull(total["attempts"], "attempts") ?? 0,
      lastErrorClass: lastErr ? textOrNull(lastErr["last_error_class"], "last_error_class") : null,
      circuitOpenUntil: circuit ? textOrNull(circuit["open_until"], "open_until") : null,
      circuitLastErrorClass: circuit ? textOrNull(circuit["last_error_class"], "last_error_class") : null,
    };
  }

  async insertOutbox(row: OutboxRow): Promise<void> {
    const rec = row as unknown as Record<string, unknown>;
    const placeholders = OUTBOX_INSERT_COLS.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO creation_outbox (${OUTBOX_INSERT_COLS.join(", ")}) VALUES (${placeholders})`,
      ...OUTBOX_INSERT_COLS.map((c) => encodeOutboxValue(c, rec[c])),
    );
  }

  async upsertOutboxCircuit(row: OutboxCircuitRow): Promise<void> {
    this.db.exec(
      "INSERT INTO creation_outbox_circuit (id, consecutive_rate_limits, open_until, last_error_class, updated_at) " +
        "VALUES (1, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET consecutive_rate_limits = excluded.consecutive_rate_limits, " +
        "open_until = excluded.open_until, last_error_class = excluded.last_error_class, updated_at = excluded.updated_at",
      row.consecutive_rate_limits,
      row.open_until,
      row.last_error_class,
      row.updated_at,
    );
  }

  async signalCount(queue: string): Promise<{ queued_count: number; oldest_queued_at: string | null }> {
    const row = this.db
      .exec("SELECT COUNT(*) AS n, MIN(created_at) AS oldest FROM tasks WHERE queue = ? AND status = 'queued'", queue)
      .toArray()[0] as Record<string, unknown>;
    return { queued_count: Number(row.n ?? 0), oldest_queued_at: typeof row.oldest === "string" ? row.oldest : null };
  }

  async stalenessPage(filter: StalenessFilter): Promise<{ rows: StalenessRow[]; claims: LeasePressureRow[] }> {
    const stale = stalenessRowsSql(filter);
    const lease = leaseRowsSql(filter);
    return {
      rows: this.db
        .exec(stale.sql, ...stale.args)
        .toArray()
        .map(readStalenessRow),
      claims: this.db
        .exec(lease.sql, ...lease.args)
        .toArray()
        .map(readLeasePressureRow),
    };
  }

  async needsUserPage(filter: NeedsUserFilter): Promise<NeedsUserRow[]> {
    const q = needsUserRowsSql(filter);
    return this.db
      .exec(q.sql, ...q.args)
      .toArray()
      .map(readNeedsUserRow);
  }

  async laneShareRows(from: string, through: string): Promise<LaneShareRow[]> {
    return this.db.exec(LANE_SHARE_ROWS_SQL, from, through).toArray().map(readLaneShareRow);
  }

  async conditionalUpdateTask(
    id: number,
    guard: Partial<TaskRow>,
    set: Partial<TaskRow>,
    recheck?: { leaseFree: true; quarantineEventId?: number },
  ): Promise<boolean> {
    const grec = guard as Record<string, unknown>;
    const srec = set as Record<string, unknown>;
    const setCols = Object.keys(srec);
    if (setCols.length === 0) return this.getTask(id) !== null;
    const setSql = setCols.map((c) => `${c} = ?`).join(", ");
    const setArgs = setCols.map((c) => encodeTaskValue(c, srec[c]));
    const guardCols = Object.keys(grec);
    const conds: string[] = ["id = ?"];
    const condArgs: SqlParam[] = [id];
    if (recheck) guardRecheck(conds, condArgs, recheck);
    for (const c of guardCols) {
      const v = grec[c] ?? null;
      if (v === null) {
        conds.push(`${c} IS NULL`);
      } else if (typeof v === "number" || typeof v === "bigint" || typeof v === "string") {
        conds.push(`${c} = ?`);
        condArgs.push(v as string | number | bigint);
      } else {
        // Object/array/boolean guard (JSON columns): canonicalize
        // both sides through json() so key order and spacing never
        // decide a claim race.
        conds.push(`json(${c}) = json(?)`);
        condArgs.push(JSON.stringify(v));
      }
    }
    this.db.exec(`UPDATE tasks SET ${setSql} WHERE ${conds.join(" AND ")}`, ...setArgs, ...condArgs);
    return this.changes() > 0;
  }

  async updateTask(id: number, set: Partial<TaskRow>): Promise<void> {
    const rec = set as Record<string, unknown>;
    const cols = Object.keys(rec);
    if (cols.length === 0) return;
    const setSql = cols.map((c) => `${c} = ?`).join(", ");
    this.db.exec(`UPDATE tasks SET ${setSql} WHERE id = ?`, ...cols.map((c) => encodeTaskValue(c, rec[c])), id);
  }

  async getLedger(taskId: number): Promise<LedgerRow | null> {
    const rows = this.db.exec(`SELECT ${LEDGER_COLS} FROM repo_task_lane_ledger WHERE task_id = ?`, taskId).toArray();
    if (rows.length === 0) return null;
    return readLedger(rows[0] as Record<string, unknown>);
  }

  async insertLedger(row: Omit<LedgerRow, "id">): Promise<LedgerRow> {
    const rec = row as unknown as Record<string, unknown>;
    const placeholders = LEDGER_INSERT_COLS.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO repo_task_lane_ledger (${LEDGER_INSERT_COLS.join(", ")}) VALUES (${placeholders})`,
      ...LEDGER_INSERT_COLS.map((c) => (c === "task_id" ? intOrNull(rec[c], c) : textOrNull(rec[c], c))),
    );
    const got = this.db
      .exec(`SELECT ${LEDGER_COLS} FROM repo_task_lane_ledger WHERE id = last_insert_rowid()`)
      .toArray();
    if (got.length === 0) failWhere("insertLedger lost the inserted row");
    return readLedger(got[0] as Record<string, unknown>);
  }

  async updateLedger(taskId: number, set: Partial<LedgerRow>): Promise<void> {
    const rec = set as Record<string, unknown>;
    const cols = Object.keys(rec);
    if (cols.length === 0) return;
    const setSql = cols.map((c) => `${c} = ?`).join(", ");
    this.db.exec(
      `UPDATE repo_task_lane_ledger SET ${setSql} WHERE task_id = ?`,
      ...cols.map((c) => (c === "task_id" ? intOrNull(rec[c], c) : textOrNull(rec[c], c))),
      taskId,
    );
  }

  async upsertLease(row: LeaseRow, opts: { keepWorker: boolean }): Promise<void> {
    if (opts.keepWorker) {
      // The heartbeat path (lifecycle.rs): the holder keeps its
      // worker; only the lease times move.
      this.db.exec(
        `INSERT INTO leases (task_id, worker_id, lease_until, heartbeat_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT(task_id) DO UPDATE SET lease_until = excluded.lease_until,
           heartbeat_at = excluded.heartbeat_at`,
        row.task_id,
        row.worker_id,
        row.lease_until,
        row.heartbeat_at,
      );
    } else {
      this.db.exec(
        `INSERT INTO leases (task_id, worker_id, lease_until, heartbeat_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT(task_id) DO UPDATE SET worker_id = excluded.worker_id,
           lease_until = excluded.lease_until, heartbeat_at = excluded.heartbeat_at`,
        row.task_id,
        row.worker_id,
        row.lease_until,
        row.heartbeat_at,
      );
    }
  }

  async deleteLease(taskId: number): Promise<void> {
    this.db.exec("DELETE FROM leases WHERE task_id = ?", taskId);
  }

  async deleteExpiredLeases(nowIso: string): Promise<void> {
    this.db.exec("DELETE FROM leases WHERE lease_until < ?", nowIso);
  }

  async getLane(laneId: string): Promise<LaneRow | null> {
    const rows = this.db
      .exec("SELECT lane_id, worker_id, queue, enabled FROM lanes WHERE lane_id = ?", laneId)
      .toArray();
    if (rows.length === 0) return null;
    const r = rows[0] as Record<string, unknown>;
    return {
      lane_id: textOrNull(r["lane_id"], "lane_id") ?? "",
      worker_id: textOrNull(r["worker_id"], "worker_id"),
      queue: textOrNull(r["queue"], "queue"),
      enabled: intOrNull(r["enabled"], "enabled") ?? 0,
    };
  }

  async insertLane(row: LaneRow): Promise<void> {
    this.db.exec(
      "INSERT INTO lanes (lane_id, worker_id, queue, enabled) VALUES (?, ?, ?, ?)",
      row.lane_id,
      row.worker_id,
      row.queue,
      row.enabled,
    );
  }

  async touchWorker(workerId: string, working: boolean, nowIso: string): Promise<void> {
    // work_identity.rs touch_worker: unknown workers enter with an
    // empty role; the touch moves only status and heartbeat, never
    // role, display_name or created_at.
    this.db.exec(
      `INSERT INTO workers (worker_id, role, status, last_heartbeat_at, created_at)
       VALUES (?, '', ?, ?, ?)
       ON CONFLICT(worker_id) DO UPDATE SET
         last_heartbeat_at = excluded.last_heartbeat_at,
         status = excluded.status`,
      workerId,
      working ? "working" : "idle",
      nowIso,
      nowIso,
    );
  }

  async upsertCheckpoint(workerId: string, key: string, value: Json): Promise<void> {
    this.db.exec(
      `INSERT INTO checkpoints (worker_id, key, value, updated_at)
       VALUES (?, ?, ?, ?)
       ON CONFLICT(worker_id, key) DO UPDATE SET
         value = excluded.value, updated_at = excluded.updated_at`,
      workerId,
      key,
      toStoredJson(value) ?? "{}",
      this.nowIso(),
    );
  }

  async appendEvent(
    workerId: string | null,
    taskId: number | null,
    kind: string,
    detail: Json,
    createdAt: string,
  ): Promise<EventRow> {
    this.db.exec(
      "INSERT INTO events (worker_id, task_id, kind, detail, created_at) VALUES (?, ?, ?, ?, ?)",
      workerId,
      taskId,
      kind,
      toStoredJson(detail) ?? "{}",
      createdAt,
    );
    const got = this.db
      .exec("SELECT id, worker_id, task_id, kind, detail, created_at FROM events WHERE id = last_insert_rowid()")
      .toArray();
    if (got.length === 0) failWhere("appendEvent lost the inserted row");
    return readEvent(got[0] as Record<string, unknown>);
  }

  async allEvents(): Promise<EventRow[]> {
    return this.db
      .exec("SELECT id, worker_id, task_id, kind, detail, created_at FROM events ORDER BY id ASC")
      .toArray()
      .map((r) => readEvent(r as Record<string, unknown>));
  }

  async eventsForTask(taskId: number): Promise<EventRow[]> {
    return this.db
      .exec(
        "SELECT id, worker_id, task_id, kind, detail, created_at FROM events WHERE task_id = ? ORDER BY id ASC",
        taskId,
      )
      .toArray()
      .map((r) => readEvent(r as Record<string, unknown>));
  }

  async deleteEventsBefore(cutoffIso: string): Promise<number> {
    this.db.exec("DELETE FROM events WHERE created_at < ?", cutoffIso);
    return this.changes();
  }

  async mirrorLabels(repo: string, issueNumber: number): Promise<string[] | null> {
    // github_mirror_issues is the github-ci Worker's read model, not
    // this store's table: no row → null; a failing read (no table, no
    // database) throws so the caller warns and proceeds unenriched.
    const rows = this.db
      .exec("SELECT labels FROM github_mirror_issues WHERE repo = ? AND number = ?", repo, issueNumber)
      .toArray();
    if (rows.length === 0) return null;
    const parsed = jsonValue(rows[0]["labels"], "labels");
    return Array.isArray(parsed) ? parsed.filter((l): l is string => typeof l === "string") : [];
  }

  async insertNote(row: Omit<NoteRow, "id">): Promise<NoteRow> {
    const rec = row as unknown as Record<string, unknown>;
    const cols = NOTE_INSERT_COLS;
    const placeholders = cols.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO task_notes (${cols.join(", ")}) VALUES (${placeholders})`,
      ...cols.map((c) => encodeNoteLinkValue(c, rec[c]) as string | number | bigint | boolean | null),
    );
    const got = this.db.exec(`SELECT ${NOTE_COLS} FROM task_notes WHERE id = last_insert_rowid()`).toArray();
    if (got.length === 0) failWhere("insertNote lost the inserted row");
    return readNote(got[0] as Record<string, unknown>);
  }

  async getNote(id: number): Promise<NoteRow | null> {
    const rows = this.db.exec(`SELECT ${NOTE_COLS} FROM task_notes WHERE id = ?`, id).toArray();
    return rows.length === 0 ? null : readNote(rows[0] as Record<string, unknown>);
  }

  async listNotes(taskId: number, includeRemoved: boolean): Promise<NoteRow[]> {
    const removed = includeRemoved ? "" : " AND deleted_at IS NULL";
    return this.db
      .exec(`SELECT ${NOTE_COLS} FROM task_notes WHERE task_id = ?${removed} ORDER BY id ASC`, taskId)
      .toArray()
      .map((r) => readNote(r as Record<string, unknown>));
  }

  async editNote(id: number, author: string, body: string, editedAt: string): Promise<boolean> {
    this.db.exec(
      "UPDATE task_notes SET body = ?, edited_at = ? WHERE id = ? AND author = ? AND deleted_at IS NULL",
      body,
      editedAt,
      id,
      author,
    );
    return this.changes() === 1;
  }

  async removeNote(id: number, author: string, deletedAt: string): Promise<boolean> {
    this.db.exec(
      "UPDATE task_notes SET deleted_at = ? WHERE id = ? AND author = ? AND deleted_at IS NULL",
      deletedAt,
      id,
      author,
    );
    return this.changes() === 1;
  }

  async insertLink(row: Omit<LinkRow, "id">): Promise<LinkRow> {
    const rec = row as unknown as Record<string, unknown>;
    const cols = LINK_INSERT_COLS;
    const placeholders = cols.map(() => "?").join(", ");
    this.db.exec(
      `INSERT OR IGNORE INTO queue_links (${cols.join(", ")}) VALUES (${placeholders})`,
      ...cols.map((c) => encodeNoteLinkValue(c, rec[c]) as string | number | bigint | boolean | null),
    );
    const got = await this.getLink(row.task_id, row.link_kind, row.link_key, true);
    if (!got) failWhere("insertLink lost the inserted row");
    return got;
  }

  async getLink(taskId: number, linkKind: string, linkKey: string, includeRemoved: boolean): Promise<LinkRow | null> {
    const removed = includeRemoved ? "" : " AND removed_at IS NULL";
    const rows = this.db
      .exec(
        `SELECT ${LINK_COLS} FROM queue_links WHERE task_id = ? AND link_kind = ? AND link_key = ?${removed} ORDER BY id DESC LIMIT 1`,
        taskId,
        linkKind,
        linkKey,
      )
      .toArray();
    return rows.length === 0 ? null : readLink(rows[0] as Record<string, unknown>);
  }

  async listLinks(taskId: number, includeRemoved: boolean): Promise<LinkRow[]> {
    const removed = includeRemoved ? "" : " AND removed_at IS NULL";
    return this.db
      .exec(`SELECT ${LINK_COLS} FROM queue_links WHERE task_id = ?${removed} ORDER BY id ASC`, taskId)
      .toArray()
      .map((r) => readLink(r as Record<string, unknown>));
  }

  async removeLink(id: number, removedAt: string, removedBy: string): Promise<boolean> {
    this.db.exec(
      "UPDATE queue_links SET removed_at = ?, removed_by = ? WHERE id = ? AND removed_at IS NULL",
      removedAt,
      removedBy,
      id,
    );
    return this.changes() === 1;
  }

  async insertReprioritizeSync(row: Omit<ReprioritizeSyncRow, "id">): Promise<ReprioritizeSyncRow> {
    const rec = row as unknown as Record<string, unknown>;
    const cols = REPRIORITIZE_SYNC_INSERT_COLS;
    const placeholders = cols.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO reprioritize_sync_outbox (${cols.join(", ")}) VALUES (${placeholders})`,
      ...cols.map((c) => encodeReprioritizeSyncValue(c, rec[c]) as string | number | bigint | boolean | null),
    );
    const got = this.db
      .exec(`SELECT ${REPRIORITIZE_SYNC_COLS} FROM reprioritize_sync_outbox WHERE id = last_insert_rowid()`)
      .toArray();
    if (got.length === 0) failWhere("insertReprioritizeSync lost the inserted row");
    return readReprioritizeSync(got[0] as Record<string, unknown>);
  }

  async resolutionBackfill(): Promise<ResolutionBackfillResult> {
    const count = (sql: string): number => {
      const rows = this.db.exec(sql).toArray();
      const n = rows[0]?.["n"];
      return typeof n === "number" ? n : typeof n === "bigint" ? Number(n) : 0;
    };
    const census = count(RESOLUTION_CENSUS_SQL);
    const [verified, alreadySolved, duplicates] = RESOLUTION_BACKFILL_UPDATES.map((sql) => {
      this.db.exec(sql);
      return this.changes();
    }) as [number, number, number];
    const resolved = count(RESOLUTION_RESOLVED_SQL);
    return {
      census,
      proved: verified + alreadySolved + duplicates,
      verified,
      already_solved: alreadySolved,
      duplicates,
      unresolved: census - resolved,
    };
  }

  async stackIntents(stackId: string): Promise<StackRow[]> {
    return this.db
      .exec(`SELECT ${STACK_COLS} FROM merge_intents WHERE stack_id = ? ORDER BY position ASC`, stackId)
      .toArray()
      .map((r) => readStack(r as Record<string, unknown>));
  }

  async insertStackIntent(row: Omit<StackRow, "id">): Promise<StackRow> {
    const rec = row as unknown as Record<string, unknown>;
    const cols = STACK_INSERT_COLS;
    const placeholders = cols.map(() => "?").join(", ");
    this.db.exec(
      `INSERT INTO merge_intents (${cols.join(", ")}) VALUES (${placeholders})`,
      ...cols.map((c) => encodeStackValue(c, rec[c]) as string | number | bigint | boolean | null),
    );
    const got = this.db.exec(`SELECT ${STACK_COLS} FROM merge_intents WHERE id = last_insert_rowid()`).toArray();
    if (got.length === 0) failWhere("insertStackIntent lost the inserted row");
    return readStack(got[0] as Record<string, unknown>);
  }

  async transitionStackIntent(
    stackId: string,
    position: number,
    expectedState: string,
    set: { state: string; pr_number: number | null; conflict_detail: string | null; updated_at: string },
  ): Promise<boolean> {
    this.db.exec(
      "UPDATE merge_intents SET state = ?, pr_number = ?, conflict_detail = ?, updated_at = ? " +
        "WHERE stack_id = ? AND position = ? AND state = ?",
      set.state,
      set.pr_number,
      set.conflict_detail,
      set.updated_at,
      stackId,
      position,
      expectedState,
    );
    return this.changes() === 1;
  }

  async restackStackIntent(
    stackId: string,
    position: number,
    expectedBase: string,
    expectedState: string,
    set: { base_branch: string; head_sha: string | null; base_head_sha: string | null; updated_at: string },
  ): Promise<boolean> {
    this.db.exec(
      "UPDATE merge_intents SET base_branch = ?, head_sha = ?, base_head_sha = ?, updated_at = ? " +
        "WHERE stack_id = ? AND position = ? AND base_branch = ? AND state = ?",
      set.base_branch,
      set.head_sha,
      set.base_head_sha,
      set.updated_at,
      stackId,
      position,
      expectedBase,
      expectedState,
    );
    return this.changes() === 1;
  }

  async describe(): Promise<{ backend: string; projectSource: string; netloc: string | null }> {
    return { backend: "libsql", projectSource: this.projectSource, netloc: this.netloc };
  }
}
