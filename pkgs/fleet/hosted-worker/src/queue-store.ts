// The queue door's store (#12589): the second front door's view of
// the one fleet queue (design §6). The native broker's atomicity
// never lived in the broker — it is the conditional UPDATE in the
// queue backend under single-writer serialization; the doors are
// stateless peers over that backend. This interface is that backend
// contract for the hosted door: every mutation that must be atomic
// is a single conditional operation here (conditionalUpdateTask),
// so two doors claiming concurrently for one item cannot both win
// — the losing update matches zero rows and the claim re-picks,
// exactly as the native door's conditional UPDATE does.
//
// FixtureQueueStore is the in-memory implementation for tests and
// local development; the production implementation is a libSQL
// store over the existing fleet-queue Turso DB (#6741) behind this
// same interface — no second queue, no schema fork. The boundary
// is asynchronous (#14592): a remote Turso DB answers over Hrana,
// which no synchronous interface can serve, and the hosted runtime
// cannot block on I/O. Atomicity never came from synchronicity —
// it is the one conditional UPDATE, atomic at the DB under async
// execution exactly as it was under sync execution.
//
// Row shapes are the native wire rows (turso_queue TASK_COLS /
// LEDGER_COLS / events): JSON columns (payload, progress, result,
// ready_condition, blocked_deps, ledger platform fields stay text)
// travel as parsed values, everything else as stored scalars.

import { isObj, type Json, type JsonObject } from "./queue-validate.ts";

export type SessionTask = { id: number; claimedAt: string | null; notBefore: string | null; startedAt: string | null };

export interface TaskRow {
  id: number;
  queue: string;
  manual_only: boolean;
  title: string | null;
  body: string | null;
  payload: Json;
  metadata: Json;
  dedupe_key: string | null;
  priority: number | null;
  status: string;
  not_before: string | null;
  worker_id: string | null;
  claimed_at: string | null;
  lease_until: string | null;
  lane_id: string | null;
  platform: string | null;
  attempts: number;
  max_attempts: number;
  claim_provider: string | null;
  claim_model: string | null;
  claim_variant: string | null;
  claim_session_id: string | null;
  /** The resume hint (#18274 store extension): the native
   *  resume_session_id column, ported so the door can serve
   *  resume-update. */
  resume_session_id: string | null;
  progress: Json;
  result: Json;
  last_error: string | null;
  park_kind: string | null;
  wait_kind: string | null;
  ready_condition: Json;
  required_budget_minutes: number | null;
  last_checked_at: string | null;
  check_outcome: string | null;
  created_at: string;
  updated_at: string;
  completed_at: string | null;
  blocked_deps: Json;
  dep_next_recheck_at: string | null;
  dep_blocked_until: string | null;
  dep_recheck_seconds: number | null;
  /** The terminal-resolution columns (#18274 store extension):
   *  the native resolution family, ported so the door can serve
   *  resolution-backfill. */
  resolution: string | null;
  resolution_category: string | null;
  resolution_substatus: string | null;
  resolution_reason: string | null;
  resolution_ref: string | null;
  resolved_by: string | null;
  resolved_at: string | null;
}

/** The resolution-backfill census (#18274): the native
 *  verb_resolution_backfill result row — terminal rows counted,
 *  the three proved classes filled, the rest left unresolved. */
export interface ResolutionBackfillResult {
  census: number;
  proved: number;
  verified: number;
  already_solved: number;
  duplicates: number;
  unresolved: number;
}

export interface LedgerRow {
  id: number;
  queue: string;
  task_id: number;
  assigned_lane: string | null;
  executed_lane: string | null;
  executed_lane_id: string | null;
  exclusion_reason: string | null;
  opencode_reason: string | null;
  platform_limit: string | null;
  platform_limit_reason: string | null;
  assigned_by: string | null;
  session_id: string | null;
  fallback_reason: string | null;
  assigned_at: string | null;
  executed_at: string | null;
  updated_at: string | null;
}

export interface EventRow {
  id: number;
  worker_id: string | null;
  task_id: number | null;
  kind: string;
  detail: Json;
  created_at: string;
}

/** One task_notes row (#18256): the native NOTE_COLS shape. */
export interface NoteRow {
  id: number;
  task_id: number;
  author: string;
  author_kind: string;
  session_id: string | null;
  model_provider: string | null;
  model_id: string | null;
  model_variant: string | null;
  body: string;
  created_at: string;
  edited_at: string | null;
  deleted_at: string | null;
}

/** One queue_links row (#18256): the native queue_links shape. */
export interface LinkRow {
  id: number;
  task_id: number;
  other_kind: string;
  other_repo: string | null;
  other_number: number | null;
  other_task_id: number | null;
  link_kind: string;
  link_key: string;
  created_by: string;
  created_at: string;
  removed_at: string | null;
  removed_by: string | null;
}

/** One reprioritize_sync_outbox row (#18274): the native
 *  reprioritize_sync_outbox shape (core.rs SCHEMA) — the GitHub
 *  label-sync intent a reprioritize records for the broker's sync
 *  worker to fulfill. */
export interface ReprioritizeSyncRow {
  id: number;
  task_id: number;
  repo: string;
  issue: number;
  category: string;
  label: string;
  state: string;
  attempts: number;
  available_at: string;
  last_error_class: string | null;
  created_at: string;
  updated_at: string;
}

export interface LaneRow {
  lane_id: string;
  worker_id: string | null;
  queue: string | null;
  enabled: number;
}

export interface LeaseRow {
  task_id: number;
  worker_id: string;
  lease_until: string;
  heartbeat_at: string;
}

/** A dep observation (dep-recheck): the native DepObs. */
export type DepObs =
  | { tag: "open"; evidence: string }
  | { tag: "cleared"; evidence: string }
  | { tag: "broken"; evidence: string }
  | { tag: "failed"; evidence: string };

/**
 * The GitHub dep probe the dep-recheck machinery consults for
 * pr/issue/ci deps (task deps resolve from the store itself). The
 * native broker runs with no probe configured in exactly the same
 * way: every GitHub dep then reports Failed("no github probe
 * configured on this broker") and stays blocked until its TTL.
 */
export interface QueueDepProbe {
  probeIssue(repo: string, number: number): DepObs;
  probePr(repo: string, number: number): DepObs;
  probeCi(repo: string, runId: number): DepObs;
}

export const NO_DEP_PROBE: QueueDepProbe = {
  probeIssue: () => ({ tag: "failed", evidence: "no github probe configured on this broker" }),
  probePr: () => ({ tag: "failed", evidence: "no github probe configured on this broker" }),
  probeCi: () => ({ tag: "failed", evidence: "no github probe configured on this broker" }),
};

export interface HealthSnapshot {
  /** Per (queue, status) task counts — the GROUP BY core of verbHealth. */
  statusCounts: Array<{ queue: string; status: string; count: number }>;
  /** Queued rows at the attempt cap, per queue. */
  atCapQueued: Array<{ queue: string; count: number }>;
  /** Oldest queued created_at per queue (null when none). */
  oldestQueuedAt: Array<{ queue: string; oldest: string | null }>;
  /** Blocked rows carrying a dep payload, per queue. */
  depBlocked: Array<{ queue: string; count: number }>;
  /** Parked rows with a not_before set — the caller validates
   *  malformed entries (bounded: parked subset only). */
  parkedNotBefore: Array<{ queue: string; not_before: string }>;
  /** Terminal events in the 7d window, per task queue (join). */
  terminal7: Array<{ queue: string; count: number }>;
  /** Terminal events in the 24h window, per task queue (join). */
  terminal24: Array<{ queue: string; count: number }>;
}

/** One staleness row (#18255): the native /staleness row shape.
 *  The native broker reads task_history; the door has no history
 *  table — its transition log is the events table, so the last
 *  event for the task stands in for the last history row
 *  (last_history_id = last event id, last_actor = its worker_id)
 *  and last_to_status, which only history records, is null. */
export interface StalenessRow {
  id: number;
  queue: string;
  status: string;
  title: string | null;
  worker_id: string | null;
  priority: number | null;
  last_history_id: number | null;
  last_kind: string | null;
  last_to_status: string | null;
  last_actor: string | null;
  last_transition_at: string;
}

/** One lease-pressure row (#18255): the native /staleness
 *  claims_near_lease_cap row shape — plain task fields. */
export interface LeasePressureRow {
  id: number;
  queue: string;
  status: string;
  title: string | null;
  worker_id: string | null;
  priority: number | null;
  claimed_at: string | null;
  lease_until: string | null;
}

/** One needs-user row (#18255): the native /needs-user row shape,
 *  with the question object lifted out of the task metadata and
 *  last_transition_at from the task's latest event (the door's
 *  transition log; null when the task has no events). */
export interface NeedsUserRow {
  id: number;
  queue: string;
  status: string;
  title: string | null;
  worker_id: string | null;
  priority: number | null;
  question: Json;
  last_transition_at: string | null;
  blocked_by_count_cache: number;
}

/** One lane-share row (#18255): the native /lane-share-rows row
 *  shape. The door's tasks table carries no resolved_at, so
 *  completed_on falls back completed_at -> updated_at (the native
 *  chain is completed_at -> resolved_at -> updated_at). */
export interface LaneShareRow {
  task_id: number;
  queue: string;
  status: string;
  completed_on: string;
  executed_lane: string | null;
  exclusion_reason: string | null;
  fallback_reason: string | null;
}

/** Filters for the bounded staleness page (#18255): the stale set
 *  (last transition strictly before staleCutoffIso) and the lease
 *  set (claimed, lease_until at or before leaseCutoffIso) computed
 *  in the store, never an allTasks() load. */
export interface StalenessFilter {
  queue: string | null;
  staleCutoffIso: string;
  leaseCutoffIso: string;
  limit: number;
}

/** Filters for the bounded needs-user page (#18255). */
export interface NeedsUserFilter {
  queue: string | null;
  state: string | null;
  limit: number;
}

/** Filters for the bounded task page (#17168). Every present field
 *  is an exact-match predicate ANDed with the rest, except
 *  notBeforeLte (the list verb's due predicate: not_before IS NULL
 *  OR not_before <= value) and depDueBefore (the dep-recheck due
 *  predicate: status 'blocked', blocked_deps present, and
 *  dep_next_recheck_at IS NULL OR <= value). Order "list" is the
 *  list verb's sort (priority NULLs last, priority, created_at,
 *  id); order "dep_recheck" is the recheck scan's sort
 *  (dep_next_recheck_at with NULLs first, then id). */
export interface TaskPageFilter {
  queue?: string;
  status?: string;
  laneId?: string;
  workerId?: string;
  notBeforeLte?: string;
  taskId?: number;
  dedupeKey?: string;
  depDueBefore?: string;
  order: "list" | "dep_recheck";
  limit: number;
  offset: number;
}

/** Filters for the bounded event count (#17168): kind exact;
 *  since is exclusive (created_at > since), the events-count
 *  verb's predicate. */
export interface EventCountFilter {
  kind?: string;
  since?: string;
}

/** Filters for the bounded event page (#17168): taskId and kind
 *  exact; since is inclusive (created_at >= since), the
 *  timeline verb's predicate. */
export interface EventListFilter {
  taskId?: number;
  kind?: string;
  since?: string;
}

/** One creation-outbox row (#18257): the native creation_outbox
 *  columns (turso_queue OUTBOX_COLS) verbatim — the broker's
 *  GitHub-sync backlog the door now models so its read-only pair
 *  (outbox-list / outbox-metrics) can serve the same shapes the
 *  native verbs serve. payload travels parsed, like every other
 *  JSON column here; timestamps stay ISO text, as stored. */
export interface OutboxRow {
  id: string;
  repo: string;
  kind: string;
  payload: Json;
  dedup_key: string;
  payload_hash: string;
  producer: string | null;
  state: string;
  created_at: string;
  available_at: string;
  attempt_count: number;
  max_attempts: number;
  last_error_class: string | null;
  lease_owner: string | null;
  lease_until: string | null;
  github_number: number | null;
  github_url: string | null;
  completed_at: string | null;
}

/** The persisted outbox circuit-breaker row (native
 *  creation_outbox_circuit, id = 1): every drainer — and now the
 *  door's metrics read — sees the same circuit. */
export interface OutboxCircuitRow {
  consecutive_rate_limits: number;
  open_until: string | null;
  last_error_class: string | null;
  updated_at: string;
}

/** Filters for the outbox page (#18257): repo and state exact,
 *  the native verb_outbox_list predicates. */
export interface OutboxListFilter {
  repo?: string;
  state?: string;
}

/** Aggregates for the outbox-metrics verb (#18257), computed in
 *  the store like HealthSnapshot — never a full outbox load in
 *  the verb. lastErrorClass is the newest-created row's non-null
 *  class (the native metrics_of takes the last non-null class in
 *  table order; rows arrive in created order in practice), and
 *  the circuit fields ride along so the verb can apply the
 *  native fallback (row class, else circuit class) and the
 *  circuit-open check against its own clock. */
export interface OutboxSnapshot {
  stateCounts: Array<{ state: string; count: number }>;
  /** Oldest created_at among pending/uncertain rows (null when none). */
  oldestPendingAt: string | null;
  totalAttempts: number;
  lastErrorClass: string | null;
  circuitOpenUntil: string | null;
  circuitLastErrorClass: string | null;
}

/** One merge-intent stack row (#18276): the native merge_intents
 *  columns (merge_intent.rs MERGE_INTENT_COLS) verbatim — a
 *  recorded PR-stack entry the door now models so the stack
 *  family (stack-record / stack-list / stack-transition /
 *  stack-restack) can serve the same shapes the native verbs
 *  serve. state stays the stored text; the pure core
 *  (merge-intent.ts) parses it. */
export interface StackRow {
  id: number;
  stack_id: string;
  position: number;
  repo: string;
  branch: string;
  base_branch: string;
  head_sha: string | null;
  base_head_sha: string | null;
  issue_number: number | null;
  pr_number: number | null;
  owner_lane: string;
  owner_worker: string;
  owner_session: string | null;
  state: string;
  conflict_detail: string | null;
  created_at: string;
  updated_at: string;
}

export interface QueueStore {
  /** Insert a task row; returns the stored row (id assigned). */
  insertTask(row: Omit<TaskRow, "id">): Promise<TaskRow>;
  getTask(id: number): Promise<TaskRow | null>;
  /** Rows in one queue with this dedupe key, id ASC (enqueue dedupe). */
  tasksByDedupe(queue: string, dedupeKey: string): Promise<TaskRow[]>;
  /** Every task row, id ASC (claim scans, list verbs). Prefer a
   *  bounded reader below on large D1 tables: full loads exceed the
   *  50 MB D1 response cap on production-shaped data (#14987). */
  allTasks(): Promise<TaskRow[]>;
  latestSessionTask(sessionId: string): Promise<SessionTask | null>;
  /** Oldest matching blocked tasks only. Never read the entire production queue. */
  recheckCandidates(kind: "quarantine" | "time", limit: number): Promise<TaskRow[]>;
  /** Bounded enqueue-dedupe scan (#14987 CF-2b): live-status rows
   *  whose payload kind matches, id ASC — the same rows
   *  liveIdentityHolder examined via allTasks, without the full
   *  table load. */
  liveIdentityCandidates(kind: string, statuses: string[]): Promise<TaskRow[]>;
  /** Bounded lease-expiry scan (#14987 CF-2b): claimed rows whose
   *  lease lapsed before nowIso, id ASC. */
  claimedExpired(nowIso: string): Promise<TaskRow[]>;
  /** Bounded quarantine scan (#17074): ids of queued/parked/
   *  handed_off rows whose payload is missing or an empty object —
   *  the claim path's #5444 sweep set, computed in SQL so a claim
   *  never loads the full table (D1 50 MB cap, #14987). */
  missingPayloadTaskIds(queue: string | null): Promise<number[]>;
  /** Bounded health aggregates (#14987 CF-2b): GROUP BY counts and
   *  joins only — never full task/event loads, never per-task
   *  getTask. queueFilter null means all queues. */
  healthSnapshot(queueFilter: string | null, since24Iso: string, since7Iso: string): Promise<HealthSnapshot>;
  /** Bounded task page (#17168): the list verb's filters pushed
   *  into the store query (WHERE + ORDER BY + LIMIT/OFFSET) with
   *  the full filtered count, instead of an allTasks() load that
   *  blows the D1 50 MB response cap before any filter applies.
   *  Also serves the dep-recheck due scan (order "dep_recheck",
   *  depDueBefore set). Absent filter fields match every row. */
  listTasksPage(filter: TaskPageFilter): Promise<{ rows: TaskRow[]; total: number }>;
  /** Bounded event count (#17168): COUNT(*) with the events-count
   *  verb's predicates (kind exact, created_at strictly after
   *  since) computed in the store, never an allEvents() load. */
  countEvents(filter: EventCountFilter): Promise<number>;
  /** Bounded event page (#17168): the timeline verb's
   *  predicates (task_id / kind exact, created_at at or after
   *  since) with id ASC order and the verb's limit applied in the
   *  store, never an allEvents() load. */
  listEvents(filter: EventListFilter, limit: number): Promise<EventRow[]>;
  /** Bounded signal count (#18255): queued rows in one queue plus
   *  the oldest queued created_at — the native /signal-count read,
   *  computed in the store. */
  signalCount(queue: string): Promise<{ queued_count: number; oldest_queued_at: string | null }>;
  /** Bounded staleness read (#18255): the native /staleness pair
   *  (stale actionable rows + claims near their lease cap). */
  stalenessPage(filter: StalenessFilter): Promise<{ rows: StalenessRow[]; claims: LeasePressureRow[] }>;
  /** Bounded needs-user read (#18255): blocked/parked rows whose
   *  metadata carries a question entry, oldest transition first. */
  needsUserPage(filter: NeedsUserFilter): Promise<NeedsUserRow[]>;
  /** Bounded lane-share read (#18255): terminal rows in the
   *  inclusive YYYY-MM-DD range with their lane-ledger join,
   *  ordered completed_on, queue, id — the native
   *  /lane-share-rows read. */
  laneShareRows(from: string, through: string): Promise<LaneShareRow[]>;
  /**
   * THE conditional update: apply `set` to task `id` only if every
   * `guard` field still equals its expected value; returns whether
   * a row was updated. This is the claim atomicity primitive.
   */
  conditionalUpdateTask(
    id: number,
    guard: Partial<TaskRow>,
    set: Partial<TaskRow>,
    recheck?: { leaseFree: true; quarantineEventId?: number },
  ): Promise<boolean>;
  /** Unconditional field update (post-claim fixups, lifecycle verbs). */
  updateTask(id: number, set: Partial<TaskRow>): Promise<void>;

  getLedger(taskId: number): Promise<LedgerRow | null>;
  insertLedger(row: Omit<LedgerRow, "id">): Promise<LedgerRow>;
  updateLedger(taskId: number, set: Partial<LedgerRow>): Promise<void>;

  upsertLease(row: LeaseRow, opts: { keepWorker: boolean }): Promise<void>;
  deleteLease(taskId: number): Promise<void>;
  deleteExpiredLeases(nowIso: string): Promise<void>;

  getLane(laneId: string): Promise<LaneRow | null>;
  insertLane(row: LaneRow): Promise<void>;

  /** workers upsert (touch_worker): status working/idle + heartbeat. */
  touchWorker(workerId: string, working: boolean, nowIso: string): Promise<void>;
  /** checkpoints upsert keyed (worker_id, key). */
  upsertCheckpoint(workerId: string, key: string, value: Json): Promise<void>;

  appendEvent(
    workerId: string | null,
    taskId: number | null,
    kind: string,
    detail: Json,
    createdAt: string,
  ): Promise<EventRow>;
  allEvents(): Promise<EventRow[]>;
  eventsForTask(taskId: number): Promise<EventRow[]>;
  deleteEventsBefore(cutoffIso: string): Promise<number>;

  /**
   * The GitHub mirror's labels for an issue (#12744 enrichment):
   * the stored label names, or null when the mirror has no row.
   * Throws on lookup failure — the caller turns that into a
   * warning, never a gate.
   */
  mirrorLabels(repo: string, issueNumber: number): Promise<string[] | null>;

  /** Bounded outbox page (#18257): repo/state exact predicates
   *  with created_at ASC order and the limit applied in the
   *  store, the native verb_outbox_list shape. */
  listOutbox(filter: OutboxListFilter, limit: number): Promise<OutboxRow[]>;
  /** Outbox aggregates for the metrics verb (#18257), computed
   *  in the store — see OutboxSnapshot. */
  outboxSnapshot(): Promise<OutboxSnapshot>;
  /** Insert one outbox row (#18257): the store seam the outbox
   *  writer (broker drainer today, a future door replication leg)
   *  populates through. NOT a door verb — no outbox write verb is
   *  door-served by this slice; the door stays a reader. */
  insertOutbox(row: OutboxRow): Promise<void>;
  /** Upsert the singleton circuit row (#18257), same seam as
   *  insertOutbox: writer-side only, never a door verb. */
  upsertOutboxCircuit(row: OutboxCircuitRow): Promise<void>;
  // --- notes + links (#18256, the native task_notes / queue_links
  // tables ported to the door; same rows, same shapes) ---

  insertNote(row: Omit<NoteRow, "id">): Promise<NoteRow>;
  getNote(id: number): Promise<NoteRow | null>;
  /** A task's notes, id ASC; removed rows only when asked. */
  listNotes(taskId: number, includeRemoved: boolean): Promise<NoteRow[]>;
  /** Author-only conditional body replace; false when the row is
   *  missing, removed, or another author's. */
  editNote(id: number, author: string, body: string, editedAt: string): Promise<boolean>;
  /** Author-only conditional soft delete; same false contract. */
  removeNote(id: number, author: string, deletedAt: string): Promise<boolean>;

  insertLink(row: Omit<LinkRow, "id">): Promise<LinkRow>;
  /** The newest row for (task, kind, key); removed rows only when asked. */
  getLink(taskId: number, linkKind: string, linkKey: string, includeRemoved: boolean): Promise<LinkRow | null>;
  /** A task's links, id ASC; removed rows only when asked. */
  listLinks(taskId: number, includeRemoved: boolean): Promise<LinkRow[]>;
  /** Conditional soft remove by row id; false when already removed. */
  removeLink(id: number, removedAt: string, removedBy: string): Promise<boolean>;
  // --- merge-intent stacks (#18276, the native merge_intents
  // table ported to the door; same rows, same shapes) ---

  /** One stack's intent rows, position ASC (merge order). */
  stackIntents(stackId: string): Promise<StackRow[]>;
  /** Insert one intent row; returns the stored row (id assigned).
   *  Throws the store's UNIQUE-constraint error on a duplicate
   *  (stack_id, position) or (repo, branch) — the record verb's
   *  retry loop keys on the message, exactly like the native
   *  broker's INSERT. */
  insertStackIntent(row: Omit<StackRow, "id">): Promise<StackRow>;
  /** Conditional lifecycle move: apply the set only while the
   *  row's state still equals expectedState (the transition
   *  verb's CAS); false when a concurrent write moved it. */
  transitionStackIntent(
    stackId: string,
    position: number,
    expectedState: string,
    set: { state: string; pr_number: number | null; conflict_detail: string | null; updated_at: string },
  ): Promise<boolean>;
  /** Conditional base refresh: apply the set only while the
   *  row's base_branch and state still equal the validated pair
   *  (the restack verb's CAS); false on a concurrent change. */
  restackStackIntent(
    stackId: string,
    position: number,
    expectedBase: string,
    expectedState: string,
    set: { base_branch: string; head_sha: string | null; base_head_sha: string | null; updated_at: string },
  ): Promise<boolean>;

  /** Record one reprioritize label-sync intent (#18274); the
   *  broker's sync worker fulfills it, the door never writes GitHub. */
  insertReprioritizeSync(row: Omit<ReprioritizeSyncRow, "id">): Promise<ReprioritizeSyncRow>;

  /** The resolution backfill (#18274): infer only the terminal
   *  resolutions the stored record proves (the native
   *  verb_resolution_backfill updates, in its order — verified,
   *  already-solved, duplicates), idempotently, and return the
   *  census. Ambiguous legacy rows stay NULL. */
  resolutionBackfill(): Promise<ResolutionBackfillResult>;

  /** What the health verb reports about this backend. */
  describe(): Promise<{ backend: string; projectSource: string; netloc: string | null }>;
}

function clone<T>(v: T): T {
  return v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T);
}

export class FixtureQueueStore implements QueueStore {
  private tasks = new Map<number, TaskRow>();
  private ledgers = new Map<number, LedgerRow>();
  private leases = new Map<number, LeaseRow>();
  private lanes = new Map<string, LaneRow>();
  private workers = new Map<string, JsonObject>();
  private checkpoints = new Map<string, Json>();
  private events: EventRow[] = [];
  private outbox: OutboxRow[] = [];
  private outboxCircuit: OutboxCircuitRow | null = null;
  private notes = new Map<number, NoteRow>();
  private links = new Map<number, LinkRow>();
  private stackRows: StackRow[] = [];
  private nextStackId = 1;
  private nextNoteId = 1;
  private nextLinkId = 1;
  private reprioritizeSync: ReprioritizeSyncRow[] = [];
  private nextReprioritizeSyncId = 1;
  private mirror = new Map<string, string[]>();
  private nextTaskId = 1;
  private nextLedgerId = 1;
  private nextEventId = 1;

  // --- test seeding helpers (not part of the door contract) ---

  seedMirrorLabels(repo: string, issueNumber: number, labels: string[]): void {
    this.mirror.set(`${repo}#${issueNumber}`, [...labels]);
  }

  seedLane(row: LaneRow): void {
    this.lanes.set(row.lane_id, clone(row));
  }

  workerRow(workerId: string): JsonObject | null {
    const w = this.workers.get(workerId);
    return w ? clone(w) : null;
  }

  checkpointValue(workerId: string, key: string): Json | undefined {
    const v = this.checkpoints.get(`${workerId} ${key}`);
    return v === undefined ? undefined : clone(v);
  }

  leaseRow(taskId: number): LeaseRow | null {
    const l = this.leases.get(taskId);
    return l ? clone(l) : null;
  }

  reprioritizeSyncRows(): ReprioritizeSyncRow[] {
    return this.reprioritizeSync.map((r) => clone(r));
  }

  // --- QueueStore ---

  async insertTask(row: Omit<TaskRow, "id">): Promise<TaskRow> {
    const stored: TaskRow = { ...clone(row), id: this.nextTaskId++ };
    this.tasks.set(stored.id, stored);
    return clone(stored);
  }

  async getTask(id: number): Promise<TaskRow | null> {
    const t = this.tasks.get(id);
    return t ? clone(t) : null;
  }

  async tasksByDedupe(queue: string, dedupeKey: string): Promise<TaskRow[]> {
    return (await this.allTasks()).filter((t) => t.queue === queue && t.dedupe_key === dedupeKey);
  }

  async allTasks(): Promise<TaskRow[]> {
    return [...this.tasks.values()].sort((a, b) => a.id - b.id).map((t) => clone(t));
  }

  async latestSessionTask(sessionId: string): Promise<SessionTask | null> {
    let best: TaskRow | undefined;
    for (const task of await this.allTasks()) {
      if (!isObj(task.progress) || task.progress["session_id"] !== sessionId) continue;
      const claimed = task.claimed_at ?? "";
      if (!best || claimed > (best.claimed_at ?? "") || (claimed === (best.claimed_at ?? "") && task.id > best.id))
        best = task;
    }
    if (!best) return null;
    let startedAt: string | null = null;
    for (const ev of await this.eventsForTask(best.id)) {
      if (ev.kind === "session_bound" && isObj(ev.detail) && ev.detail["session_id"] === sessionId) {
        startedAt = ev.created_at;
      }
    }
    return { id: best.id, claimedAt: best.claimed_at, notBefore: best.not_before, startedAt };
  }

  async recheckCandidates(kind: "quarantine" | "time", limit: number): Promise<TaskRow[]> {
    return (await this.allTasks())
      .filter(
        (r) =>
          r.status === "blocked" &&
          (kind === "quarantine"
            ? (r.last_error ?? "").startsWith("quarantined by claim path")
            : isObj(r.ready_condition) && r.ready_condition["kind"] === "time"),
      )
      .sort((a, b) => (a.updated_at < b.updated_at ? -1 : a.updated_at > b.updated_at ? 1 : a.id - b.id))
      .slice(0, Math.max(0, limit));
  }

  async liveIdentityCandidates(kind: string, statuses: string[]): Promise<TaskRow[]> {
    const live = new Set(statuses);
    // Go through allTasks() like tasksByDedupe: subclasses that stage a
    // snapshot by overriding allTasks() (the edge door's EnqueueStore,
    // #16506) must have their staged rows seen here too — reading the
    // private map directly made cross-queue identity holders invisible
    // and the enqueue verb inserted a duplicate task.
    return (await this.allTasks())
      .filter((t) => live.has(t.status))
      .filter((t) => isObj(t.payload) && (t.payload as Record<string, unknown>)["kind"] === kind);
  }

  async claimedExpired(nowIso: string): Promise<TaskRow[]> {
    return [...this.tasks.values()]
      .filter((t) => t.status === "claimed" && t.lease_until !== null && t.lease_until < nowIso)
      .sort((a, b) => a.id - b.id)
      .map((t) => clone(t));
  }

  async missingPayloadTaskIds(queue: string | null): Promise<number[]> {
    // Via allTasks() like liveIdentityCandidates: subclasses that
    // stage a snapshot by overriding allTasks() must be seen here.
    return (await this.allTasks())
      .filter((t) => queue === null || t.queue === queue)
      .filter((t) => ["queued", "parked", "handed_off"].includes(t.status))
      .filter(
        (t) =>
          t.payload === null ||
          t.payload === undefined ||
          (isObj(t.payload) && Object.keys(t.payload as Record<string, unknown>).length === 0),
      )
      .map((t) => t.id);
  }

  async healthSnapshot(queueFilter: string | null, since24Iso: string, since7Iso: string): Promise<HealthSnapshot> {
    const tasks = [...this.tasks.values()].filter((t) => queueFilter === null || t.queue === queueFilter);
    const statusKey = (t: TaskRow) => `${t.queue}\0${t.status}`;
    const statusMap = new Map<string, { queue: string; status: string; count: number }>();
    for (const t of tasks) {
      const k = statusKey(t);
      const e = statusMap.get(k) ?? { queue: t.queue, status: t.status, count: 0 };
      e.count += 1;
      statusMap.set(k, e);
    }
    const atCap = new Map<string, number>();
    const oldest = new Map<string, string>();
    const dep = new Map<string, number>();
    const parkedNotBefore: Array<{ queue: string; not_before: string }> = [];
    for (const t of tasks) {
      if (t.status === "queued") {
        if (t.attempts >= t.max_attempts) atCap.set(t.queue, (atCap.get(t.queue) ?? 0) + 1);
        const o = oldest.get(t.queue);
        if (o === undefined || t.created_at < o) oldest.set(t.queue, t.created_at);
      }
      if (t.status === "blocked" && t.blocked_deps !== null) dep.set(t.queue, (dep.get(t.queue) ?? 0) + 1);
      if (t.status === "parked" && t.not_before !== null) {
        parkedNotBefore.push({ queue: t.queue, not_before: t.not_before });
      }
    }
    const taskQueue = new Map<number, string>();
    for (const t of tasks) taskQueue.set(t.id, t.queue);
    const t7 = new Map<string, number>();
    const t24 = new Map<string, number>();
    for (const e of this.events) {
      if ((e.kind !== "completed" && e.kind !== "failed") || e.task_id === null) continue;
      if (!(e.created_at > since7Iso)) continue;
      const q = taskQueue.get(e.task_id);
      if (q === undefined) continue;
      t7.set(q, (t7.get(q) ?? 0) + 1);
      if (e.created_at > since24Iso) t24.set(q, (t24.get(q) ?? 0) + 1);
    }
    const byQueue = (m: Map<string, number>) => [...m.entries()].map(([queue, count]) => ({ queue, count }));
    return {
      statusCounts: [...statusMap.values()],
      atCapQueued: byQueue(atCap),
      oldestQueuedAt: [...oldest.entries()].map(([queue, oldestTs]) => ({ queue, oldest: oldestTs })),
      depBlocked: byQueue(dep),
      parkedNotBefore,
      terminal7: byQueue(t7),
      terminal24: byQueue(t24),
    };
  }

  async listTasksPage(filter: TaskPageFilter): Promise<{ rows: TaskRow[]; total: number }> {
    // Same predicates and sorts as the SQL stores' WHERE / ORDER
    // BY, evaluated in memory (the fixture is the parity oracle).
    let rows = [...this.tasks.values()].filter(
      (t) =>
        (filter.queue === undefined || t.queue === filter.queue) &&
        (filter.status === undefined || t.status === filter.status) &&
        (filter.laneId === undefined || t.lane_id === filter.laneId) &&
        (filter.workerId === undefined || t.worker_id === filter.workerId) &&
        (filter.notBeforeLte === undefined || t.not_before === null || t.not_before <= filter.notBeforeLte) &&
        (filter.taskId === undefined || t.id === filter.taskId) &&
        (filter.dedupeKey === undefined || t.dedupe_key === filter.dedupeKey) &&
        (filter.depDueBefore === undefined ||
          (t.status === "blocked" &&
            t.blocked_deps !== null &&
            (t.dep_next_recheck_at === null || t.dep_next_recheck_at <= filter.depDueBefore))),
    );
    if (filter.order === "list") {
      rows.sort(
        (a, b) =>
          (a.priority === null ? 1 : 0) - (b.priority === null ? 1 : 0) ||
          (a.priority ?? 0) - (b.priority ?? 0) ||
          (a.created_at < b.created_at ? -1 : a.created_at > b.created_at ? 1 : 0) ||
          a.id - b.id,
      );
    } else {
      rows.sort((a, b) => {
        const ka = a.dep_next_recheck_at ?? "";
        const kb = b.dep_next_recheck_at ?? "";
        return (ka < kb ? -1 : ka > kb ? 1 : 0) || a.id - b.id;
      });
    }
    const total = rows.length;
    return {
      rows: rows.slice(filter.offset, filter.offset + filter.limit).map((t) => clone(t)),
      total,
    };
  }

  async countEvents(filter: EventCountFilter): Promise<number> {
    return this.events.filter(
      (e) =>
        (filter.kind === undefined || e.kind === filter.kind) &&
        (filter.since === undefined || e.created_at > filter.since),
    ).length;
  }

  async listEvents(filter: EventListFilter, limit: number): Promise<EventRow[]> {
    return this.events
      .filter(
        (e) =>
          (filter.taskId === undefined || e.task_id === filter.taskId) &&
          (filter.kind === undefined || e.kind === filter.kind) &&
          (filter.since === undefined || e.created_at >= filter.since),
      )
      .slice(0, limit)
      .map((e) => clone(e));
  }

  async signalCount(queue: string): Promise<{ queued_count: number; oldest_queued_at: string | null }> {
    const queued = [...this.tasks.values()].filter((t) => t.queue === queue && t.status === "queued");
    let oldest: string | null = null;
    for (const t of queued) if (oldest === null || t.created_at < oldest) oldest = t.created_at;
    return { queued_count: queued.length, oldest_queued_at: oldest };
  }

  async stalenessPage(filter: StalenessFilter): Promise<{ rows: StalenessRow[]; claims: LeasePressureRow[] }> {
    const lastEvent = new Map<number, EventRow>();
    for (const e of this.events) {
      if (e.task_id === null) continue;
      const prev = lastEvent.get(e.task_id);
      if (!prev || e.id > prev.id) lastEvent.set(e.task_id, e);
    }
    const actionable = new Set(["queued", "claimed", "parked", "blocked", "handed_off"]);
    const rows: StalenessRow[] = [];
    const claims: LeasePressureRow[] = [];
    for (const t of this.tasks.values()) {
      if (filter.queue !== null && t.queue !== filter.queue) continue;
      const last = lastEvent.get(t.id);
      const lastTransitionAt = last?.created_at ?? t.updated_at;
      if (actionable.has(t.status) && lastTransitionAt < filter.staleCutoffIso) {
        rows.push({
          id: t.id,
          queue: t.queue,
          status: t.status,
          title: t.title,
          worker_id: t.worker_id,
          priority: t.priority,
          last_history_id: last?.id ?? null,
          last_kind: last?.kind ?? null,
          last_to_status: null,
          last_actor: last?.worker_id ?? null,
          last_transition_at: lastTransitionAt,
        });
      }
      if (t.status === "claimed" && t.lease_until !== null && t.lease_until <= filter.leaseCutoffIso) {
        claims.push({
          id: t.id,
          queue: t.queue,
          status: t.status,
          title: t.title,
          worker_id: t.worker_id,
          priority: t.priority,
          claimed_at: t.claimed_at,
          lease_until: t.lease_until,
        });
      }
    }
    rows.sort((a, b) =>
      a.last_transition_at < b.last_transition_at ? -1 : a.last_transition_at > b.last_transition_at ? 1 : 0,
    );
    claims.sort((a, b) =>
      (a.lease_until ?? "") < (b.lease_until ?? "") ? -1 : (a.lease_until ?? "") > (b.lease_until ?? "") ? 1 : 0,
    );
    return { rows: rows.slice(0, filter.limit), claims: claims.slice(0, filter.limit) };
  }

  async needsUserPage(filter: NeedsUserFilter): Promise<NeedsUserRow[]> {
    const lastEventAt = new Map<number, string>();
    for (const e of this.events) {
      if (e.task_id === null) continue;
      const prev = lastEventAt.get(e.task_id);
      if (prev === undefined || e.created_at > prev) lastEventAt.set(e.task_id, e.created_at);
    }
    const rows: NeedsUserRow[] = [];
    for (const t of this.tasks.values()) {
      if (filter.queue !== null && t.queue !== filter.queue) continue;
      if (t.status !== "blocked" && t.status !== "parked") continue;
      if (!isObj(t.metadata)) continue;
      const question = (t.metadata as JsonObject)["question"];
      if (question === undefined || question === null) continue;
      if (filter.state !== null && (!isObj(question) || (question as JsonObject)["state"] !== filter.state)) continue;
      rows.push({
        id: t.id,
        queue: t.queue,
        status: t.status,
        title: t.title,
        worker_id: t.worker_id,
        priority: t.priority,
        question: clone(question) as Json,
        last_transition_at: lastEventAt.get(t.id) ?? null,
        blocked_by_count_cache: Array.isArray(t.blocked_deps) ? t.blocked_deps.length : 0,
      });
    }
    const sortKey = new Map(rows.map((r) => [r.id, r.last_transition_at ?? this.tasks.get(r.id)?.updated_at ?? ""]));
    rows.sort((a, b) => {
      const ka = sortKey.get(a.id) ?? "";
      const kb = sortKey.get(b.id) ?? "";
      return (ka < kb ? -1 : ka > kb ? 1 : 0) || a.id - b.id;
    });
    return rows.slice(0, filter.limit);
  }

  async laneShareRows(from: string, through: string): Promise<LaneShareRow[]> {
    const rows: LaneShareRow[] = [];
    for (const t of this.tasks.values()) {
      if (t.status !== "done" && t.status !== "cancelled" && t.status !== "failed") continue;
      const completedOn = (t.completed_at !== null && t.completed_at !== "" ? t.completed_at : t.updated_at).slice(
        0,
        10,
      );
      if (completedOn < from || completedOn > through) continue;
      const l = this.ledgers.get(t.id) ?? null;
      let exclusion: string | null;
      if (t.status === "cancelled" || t.status === "failed") exclusion = `terminal-${t.status}`;
      else if (l === null) exclusion = "unrecorded";
      else if (l.exclusion_reason !== null) exclusion = l.exclusion_reason;
      else if (l.executed_lane === null) exclusion = "unrecorded";
      else if (l.executed_lane !== "opencode" && l.executed_lane !== "direct")
        exclusion = `unknown-lane:${l.executed_lane}`;
      else exclusion = null;
      rows.push({
        task_id: t.id,
        queue: t.queue,
        status: t.status,
        completed_on: completedOn,
        executed_lane: t.status === "done" ? (l?.executed_lane ?? null) : null,
        exclusion_reason: exclusion,
        fallback_reason: l?.fallback_reason ?? null,
      });
    }
    rows.sort(
      (a, b) =>
        (a.completed_on < b.completed_on ? -1 : a.completed_on > b.completed_on ? 1 : 0) ||
        (a.queue < b.queue ? -1 : a.queue > b.queue ? 1 : 0) ||
        a.task_id - b.task_id,
    );
    return rows;
  }

  async conditionalUpdateTask(
    id: number,
    guard: Partial<TaskRow>,
    set: Partial<TaskRow>,
    recheck?: { leaseFree: true; quarantineEventId?: number },
  ): Promise<boolean> {
    const t = this.tasks.get(id);
    if (!t) return false;
    if (recheck) {
      if (this.leases.has(id)) return false;
      if (recheck.quarantineEventId !== undefined) {
        const last = this.events.filter((e) => e.task_id === id).pop();
        if (last?.id !== recheck.quarantineEventId) return false;
      }
    }
    for (const [k, v] of Object.entries(guard)) {
      if (JSON.stringify(t[k as keyof TaskRow] ?? null) !== JSON.stringify(v ?? null)) {
        return false;
      }
    }
    Object.assign(t, clone(set));
    return true;
  }

  async updateTask(id: number, set: Partial<TaskRow>): Promise<void> {
    const t = this.tasks.get(id);
    if (t) Object.assign(t, clone(set));
  }

  /** The native verb_resolution_backfill updates, in JS over the
   *  fixture rows (the SQL stores run the native UPDATEs verbatim):
   *  same predicates, same field values, same order. */
  async resolutionBackfill(): Promise<ResolutionBackfillResult> {
    const terminal = (t: TaskRow) => t.status === "done" || t.status === "cancelled" || t.status === "failed";
    const census = [...this.tasks.values()].filter(terminal).length;
    const resultObj = (t: TaskRow): JsonObject => (isObj(t.result) ? (t.result as JsonObject) : {});
    const stamp = (t: TaskRow) => {
      t.resolved_by = t.worker_id ?? "resolution-backfill";
      t.resolved_at = t.completed_at ?? t.updated_at ?? t.created_at;
    };
    let verified = 0;
    for (const t of this.tasks.values()) {
      const verdict = resultObj(t)["disposition"];
      if (
        t.status === "done" &&
        t.resolution === null &&
        isObj(verdict) &&
        ((verdict as JsonObject)["verdict"] === "closed_verified" ||
          (verdict as JsonObject)["verdict"] === "merged_verified")
      ) {
        t.resolution = "done";
        t.resolution_category = "success";
        t.resolution_substatus = "verified";
        stamp(t);
        verified++;
      }
    }
    let alreadySolved = 0;
    for (const t of this.tasks.values()) {
      if (t.status === "done" && t.resolution === null && resultObj(t)["triage_outcome"] === "already_solved") {
        t.resolution = "already_solved";
        t.resolution_category = "success";
        t.resolution_substatus = "premise_already_met";
        stamp(t);
        alreadySolved++;
      }
    }
    let duplicates = 0;
    const live = new Set(["queued", "claimed", "parked", "blocked", "done"]);
    for (const t of this.tasks.values()) {
      if (t.status !== "cancelled" || t.resolution !== null || t.dedupe_key === null) continue;
      const cancelReason = resultObj(t)["cancel_reason"];
      const lower = typeof cancelReason === "string" ? cancelReason.toLowerCase() : "";
      if (!lower.includes("dedupe") && !lower.includes("duplicate")) continue;
      const twins = [...this.tasks.values()].filter(
        (o) => o.queue === t.queue && o.dedupe_key === t.dedupe_key && o.id !== t.id && live.has(o.status),
      );
      if (twins.length !== 1) continue;
      t.resolution = "duplicate";
      t.resolution_category = "redirection";
      t.resolution_ref = `task:${(twins[0] as TaskRow).id}`;
      t.resolution_reason = "Uniquely identified as a duplicate of the surviving task during Q2 backfill";
      stamp(t);
      duplicates++;
    }
    const resolved = [...this.tasks.values()].filter((t) => terminal(t) && t.resolution !== null).length;
    return {
      census,
      proved: verified + alreadySolved + duplicates,
      verified,
      already_solved: alreadySolved,
      duplicates,
      unresolved: census - resolved,
    };
  }

  async getLedger(taskId: number): Promise<LedgerRow | null> {
    const l = this.ledgers.get(taskId);
    return l ? clone(l) : null;
  }

  async insertLedger(row: Omit<LedgerRow, "id">): Promise<LedgerRow> {
    const stored: LedgerRow = { ...clone(row), id: this.nextLedgerId++ };
    this.ledgers.set(stored.task_id, stored);
    return clone(stored);
  }

  async updateLedger(taskId: number, set: Partial<LedgerRow>): Promise<void> {
    const l = this.ledgers.get(taskId);
    if (l) Object.assign(l, clone(set));
  }

  async upsertLease(row: LeaseRow, opts: { keepWorker: boolean }): Promise<void> {
    const existing = this.leases.get(row.task_id);
    if (existing && opts.keepWorker) {
      existing.lease_until = row.lease_until;
      existing.heartbeat_at = row.heartbeat_at;
      return;
    }
    this.leases.set(row.task_id, clone(row));
  }

  async deleteLease(taskId: number): Promise<void> {
    this.leases.delete(taskId);
  }

  async deleteExpiredLeases(nowIso: string): Promise<void> {
    for (const [id, l] of this.leases) {
      if (l.lease_until < nowIso) this.leases.delete(id);
    }
  }

  async getLane(laneId: string): Promise<LaneRow | null> {
    const l = this.lanes.get(laneId);
    return l ? clone(l) : null;
  }

  async insertLane(row: LaneRow): Promise<void> {
    this.lanes.set(row.lane_id, clone(row));
  }

  async touchWorker(workerId: string, working: boolean, nowIso: string): Promise<void> {
    const existing = this.workers.get(workerId);
    this.workers.set(workerId, {
      worker_id: workerId,
      role: existing?.["role"] ?? null,
      display_name: existing?.["display_name"] ?? null,
      status: working ? "working" : "idle",
      last_heartbeat_at: nowIso,
      created_at: existing?.["created_at"] ?? nowIso,
    });
  }

  async upsertCheckpoint(workerId: string, key: string, value: Json): Promise<void> {
    this.checkpoints.set(`${workerId} ${key}`, clone(value));
  }

  async appendEvent(
    workerId: string | null,
    taskId: number | null,
    kind: string,
    detail: Json,
    createdAt: string,
  ): Promise<EventRow> {
    const row: EventRow = {
      id: this.nextEventId++,
      worker_id: workerId,
      task_id: taskId,
      kind,
      detail: clone(detail),
      created_at: createdAt,
    };
    this.events.push(row);
    return clone(row);
  }

  async allEvents(): Promise<EventRow[]> {
    return this.events.map((e) => clone(e));
  }

  async eventsForTask(taskId: number): Promise<EventRow[]> {
    return this.events.filter((e) => e.task_id === taskId).map((e) => clone(e));
  }

  async deleteEventsBefore(cutoffIso: string): Promise<number> {
    const before = this.events.length;
    this.events = this.events.filter((e) => !(e.created_at < cutoffIso));
    return before - this.events.length;
  }

  async listOutbox(filter: OutboxListFilter, limit: number): Promise<OutboxRow[]> {
    return this.outbox
      .filter(
        (r) =>
          (filter.repo === undefined || r.repo === filter.repo) &&
          (filter.state === undefined || r.state === filter.state),
      )
      .sort((a, b) => (a.created_at < b.created_at ? -1 : a.created_at > b.created_at ? 1 : 0))
      .slice(0, limit)
      .map((r) => clone(r));
  }

  async outboxSnapshot(): Promise<OutboxSnapshot> {
    const counts = new Map<string, number>();
    let oldestPendingAt: string | null = null;
    let totalAttempts = 0;
    let lastErrorClass: string | null = null;
    let lastErrorAt = "";
    for (const r of this.outbox) {
      counts.set(r.state, (counts.get(r.state) ?? 0) + 1);
      if (r.state === "pending" || r.state === "uncertain") {
        if (oldestPendingAt === null || r.created_at < oldestPendingAt) oldestPendingAt = r.created_at;
      }
      totalAttempts += r.attempt_count;
      if (r.last_error_class !== null && r.created_at >= lastErrorAt) {
        lastErrorClass = r.last_error_class;
        lastErrorAt = r.created_at;
      }
    }
    return {
      stateCounts: [...counts.entries()].map(([state, count]) => ({ state, count })),
      oldestPendingAt,
      totalAttempts,
      lastErrorClass,
      circuitOpenUntil: this.outboxCircuit?.open_until ?? null,
      circuitLastErrorClass: this.outboxCircuit?.last_error_class ?? null,
    };
  }

  async insertOutbox(row: OutboxRow): Promise<void> {
    this.outbox.push(clone(row));
  }

  async upsertOutboxCircuit(row: OutboxCircuitRow): Promise<void> {
    this.outboxCircuit = clone(row);
  }

  async mirrorLabels(repo: string, issueNumber: number): Promise<string[] | null> {
    const labels = this.mirror.get(`${repo}#${issueNumber}`);
    return labels ? [...labels] : null;
  }

  async insertNote(row: Omit<NoteRow, "id">): Promise<NoteRow> {
    const stored: NoteRow = { ...clone(row), id: this.nextNoteId++ };
    this.notes.set(stored.id, stored);
    return clone(stored);
  }

  async getNote(id: number): Promise<NoteRow | null> {
    const n = this.notes.get(id);
    return n ? clone(n) : null;
  }

  async listNotes(taskId: number, includeRemoved: boolean): Promise<NoteRow[]> {
    return [...this.notes.values()]
      .filter((n) => n.task_id === taskId && (includeRemoved || n.deleted_at === null))
      .sort((a, b) => a.id - b.id)
      .map((n) => clone(n));
  }

  async editNote(id: number, author: string, body: string, editedAt: string): Promise<boolean> {
    const n = this.notes.get(id);
    if (!n || n.author !== author || n.deleted_at !== null) return false;
    n.body = body;
    n.edited_at = editedAt;
    return true;
  }

  async removeNote(id: number, author: string, deletedAt: string): Promise<boolean> {
    const n = this.notes.get(id);
    if (!n || n.author !== author || n.deleted_at !== null) return false;
    n.deleted_at = deletedAt;
    return true;
  }

  async insertLink(row: Omit<LinkRow, "id">): Promise<LinkRow> {
    const stored: LinkRow = { ...clone(row), id: this.nextLinkId++ };
    this.links.set(stored.id, stored);
    return clone(stored);
  }

  async getLink(taskId: number, linkKind: string, linkKey: string, includeRemoved: boolean): Promise<LinkRow | null> {
    const rows = [...this.links.values()]
      .filter(
        (l) =>
          l.task_id === taskId &&
          l.link_kind === linkKind &&
          l.link_key === linkKey &&
          (includeRemoved || l.removed_at === null),
      )
      .sort((a, b) => b.id - a.id);
    return rows.length > 0 ? clone(rows[0] as LinkRow) : null;
  }

  async listLinks(taskId: number, includeRemoved: boolean): Promise<LinkRow[]> {
    return [...this.links.values()]
      .filter((l) => l.task_id === taskId && (includeRemoved || l.removed_at === null))
      .sort((a, b) => a.id - b.id)
      .map((l) => clone(l));
  }

  async removeLink(id: number, removedAt: string, removedBy: string): Promise<boolean> {
    const l = this.links.get(id);
    if (!l || l.removed_at !== null) return false;
    l.removed_at = removedAt;
    l.removed_by = removedBy;
    return true;
  }

  async insertReprioritizeSync(row: Omit<ReprioritizeSyncRow, "id">): Promise<ReprioritizeSyncRow> {
    const stored: ReprioritizeSyncRow = { ...clone(row), id: this.nextReprioritizeSyncId++ };
    this.reprioritizeSync.push(stored);
    return clone(stored);
  }

  async stackIntents(stackId: string): Promise<StackRow[]> {
    return this.stackRows
      .filter((r) => r.stack_id === stackId)
      .sort((a, b) => a.position - b.position)
      .map((r) => clone(r));
  }

  async insertStackIntent(row: Omit<StackRow, "id">): Promise<StackRow> {
    // The fixture spells the native table's UNIQUE constraints
    // as thrown errors with SQLite's message shape, so the
    // record verb's retry loop behaves identically here.
    if (this.stackRows.some((r) => r.stack_id === row.stack_id && r.position === row.position)) {
      throw new Error("UNIQUE constraint failed: merge_intents.stack_id, merge_intents.position");
    }
    if (this.stackRows.some((r) => r.repo === row.repo && r.branch === row.branch)) {
      throw new Error("UNIQUE constraint failed: merge_intents.repo, merge_intents.branch");
    }
    const stored: StackRow = { ...clone(row), id: this.nextStackId++ };
    this.stackRows.push(stored);
    return clone(stored);
  }

  async transitionStackIntent(
    stackId: string,
    position: number,
    expectedState: string,
    set: { state: string; pr_number: number | null; conflict_detail: string | null; updated_at: string },
  ): Promise<boolean> {
    const r = this.stackRows.find((x) => x.stack_id === stackId && x.position === position);
    if (!r || r.state !== expectedState) return false;
    r.state = set.state;
    r.pr_number = set.pr_number;
    r.conflict_detail = set.conflict_detail;
    r.updated_at = set.updated_at;
    return true;
  }

  async restackStackIntent(
    stackId: string,
    position: number,
    expectedBase: string,
    expectedState: string,
    set: { base_branch: string; head_sha: string | null; base_head_sha: string | null; updated_at: string },
  ): Promise<boolean> {
    const r = this.stackRows.find((x) => x.stack_id === stackId && x.position === position);
    if (!r || r.base_branch !== expectedBase || r.state !== expectedState) return false;
    r.base_branch = set.base_branch;
    r.head_sha = set.head_sha;
    r.base_head_sha = set.base_head_sha;
    r.updated_at = set.updated_at;
    return true;
  }

  async describe(): Promise<{ backend: string; projectSource: string; netloc: string | null }> {
    return { backend: "hosted-fixture", projectSource: "hosted-fixture", netloc: null };
  }
}
