// Turso-backed implementations of the remote store interfaces
// added in #6815, plus the comments interface added in #1744
// (Move 1, step 2). They speak the shared SqlClient contract
// (src/sql-client.ts), served by the Turso store client
// (src/turso-stores.ts), and write only the tables from
// shared-schema/migrations/20261116_0001_aggregator_remote_stores.up.sql
// plus the pre-existing agg_actions contract (20261105_0001). The SQL
// below is written once and translated to SQLite by storeStatement().
//
// The caller selects these only when PM_AGG_STORE_BACKEND=turso. A
// missing client is an error here: silently writing a local canonical
// copy would recreate exactly the laptop-only state #6815 removes.
import { ACTION_STATES, type ActionsRemote, type DashAction } from "./actions.ts";
import type { ActivityRemote, ActivitySourceStatus, GapRecord, IngestionFile, SourceCheckpoint } from "./activity.ts";
import type { AppendOnlyDocumentRemote, DocumentRemote } from "./aa-last-good.ts";
import type { SnapshotsRemote } from "./snapshots.ts";
import type { DashComment, SnapshotRecord } from "./model.ts";
import type { CommentsRemote } from "./comments.ts";
import type { RoadmapAnnotation, RoadmapAnnotationsRemote } from "./roadmap-annotations.ts";
import type {
  QuotaCurrentEntryRow,
  QuotaCurrentRemote,
  QuotaCurrentSnapshot,
  QuotaCurrentWindowRow,
} from "./quota-current-backfill.ts";
import type { CoverageRemote, CoverageRepoRow, CoverageReportRow, CoverageSnapshot } from "./coverage-backfill.ts";
import type { FeedRemote, FeedSnapshotRow } from "./feed-backfill.ts";
import type { IdentityRegistryRemote, IdentitySessionRow } from "./identity-registry-backfill.ts";
import type { SavedViewRow, ViewsRemote } from "./views-backfill.ts";
import type { SavedView, ViewsRuntimeRemote } from "./views.ts";
import type {
  AlertIncidentEventRow,
  AlertIncidentRow,
  AlertNotificationSendRow,
  AlertsExport,
  AlertsRemote,
} from "./alerts-backfill.ts";
import { snapshotKey } from "./snapshots.ts";
import { storeWriterIdentity } from "./store-backend.ts";
import { sqlJson, sqlStr, type SqlClient } from "./sql-client.ts";
import { getTursoStoreClient } from "./turso-stores.ts";

export interface StoreRemotes {
  actions: ActionsRemote;
  activity: ActivityRemote;
  usage: SnapshotsRemote;
  aaLastGood: DocumentRemote & AppendOnlyDocumentRemote;
  comments: CommentsRemote;
  roadmapAnnotations: RoadmapAnnotationsRemote;
  views: ViewsRemote & ViewsRuntimeRemote;
}

type GetClient = () => Promise<SqlClient | null>;

const WRITE_CHUNK = 200;

// Use a single set of mutable columns for assignment and comparison. The
// null-safe check runs against the actual conflicting row inside the UPSERT,
// not against a cache that could be stale after another write or lost response.
function updateChanged(table: string, columns: readonly string[], touchUpdatedAt = false): string {
  const assignments = columns.map((column) => `${column} = excluded.${column}`);
  if (touchUpdatedAt) assignments.push("updated_at = now()");
  const changed = columns.map((column) => `${table}.${column} is not excluded.${column}`);
  return `do update set ${assignments.join(", ")} where ${changed.join(" or ")}`;
}

function chunks<T>(rows: readonly T[], size = WRITE_CHUNK): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < rows.length; i += size) out.push(rows.slice(i, i + size));
  return out;
}

async function requireClient(getClient: GetClient): Promise<SqlClient> {
  const db = await getClient();
  if (!db) {
    throw new Error(
      "PM_AGG_STORE_BACKEND=turso but the Turso store client is unavailable " +
        "(store token missing); refusing to fall back to a local canonical copy",
    );
  }
  return db;
}

function optStr(v: string | null | undefined): string {
  return v === null || v === undefined || v === "" ? "null" : sqlStr(v);
}

function optTs(v: string | null | undefined): string {
  return v === null || v === undefined || v === "" ? "null" : `${sqlStr(v)}::timestamptz`;
}

function sqlNum(v: number | null | undefined): string {
  if (v === null || v === undefined) return "null";
  if (!Number.isFinite(v)) throw new Error(`not a finite number: ${v}`);
  return String(v);
}

function isoOrUndefined(v: unknown): string | undefined {
  if (typeof v !== "string") return undefined;
  const t = Date.parse(v);
  return Number.isFinite(t) ? new Date(t).toISOString() : undefined;
}

function isoRequired(v: unknown, what: string): string {
  const out = isoOrUndefined(v);
  if (!out) throw new Error(`agg store row has an invalid ${what}: ${JSON.stringify(v)}`);
  return out;
}

function textArray(values: readonly string[]): string {
  return values.length === 0 ? "'{}'::text[]" : `array[${values.map(sqlStr).join(", ")}]::text[]`;
}

// ---------------------------------------------------------------------
// actions.json -> public.agg_actions
// ---------------------------------------------------------------------

const ACTION_COLUMNS =
  "id, client_token, kind, verb, object_ref, target_ref, session_id, session_source, payload, author, " +
  "created_at, state, applied_at, applied_by_run, result_note, supersedes_action_id, duplicate_of_action_id";

export function actionRowValues(a: DashAction): string {
  return `(${[
    sqlStr(a.id),
    optStr(a.clientToken),
    sqlStr(a.kind),
    sqlStr(a.verb),
    sqlStr(a.objectRef),
    optStr(a.targetRef),
    optStr(a.sessionId),
    optStr(a.sessionSource),
    sqlJson(a.payload),
    sqlJson(a.author),
    `${sqlStr(a.createdAt)}::timestamptz`,
    sqlStr(a.state),
    optTs(a.appliedAt),
    optStr(a.appliedByRun),
    optStr(a.resultNote),
    optStr(a.supersedes),
    optStr(a.duplicateOf),
  ].join(", ")})`;
}

export function actionFromRow(row: Record<string, unknown>): DashAction {
  const state = row.state;
  if (typeof state !== "string" || !ACTION_STATES.has(state)) {
    throw new Error(`agg_actions row ${String(row.id)} has an invalid state: ${JSON.stringify(state)}`);
  }
  const action = {
    id: String(row.id),
    kind: String(row.kind),
    verb: String(row.verb),
    objectRef: String(row.object_ref),
    payload: (row.payload ?? {}) as DashAction["payload"],
    author: row.author as DashAction["author"],
    createdAt: isoRequired(row.created_at, "created_at"),
    state: state as DashAction["state"],
  } as DashAction;
  // Pre-token audit rows are readable with no clientToken (#6103 contract).
  if (typeof row.client_token === "string") action.clientToken = row.client_token;
  if (typeof row.target_ref === "string") action.targetRef = row.target_ref;
  if (typeof row.session_id === "string") action.sessionId = row.session_id;
  if (typeof row.session_source === "string") action.sessionSource = row.session_source as DashAction["sessionSource"];
  const appliedAt = isoOrUndefined(row.applied_at);
  if (appliedAt) action.appliedAt = appliedAt;
  if (typeof row.applied_by_run === "string") action.appliedByRun = row.applied_by_run;
  if (typeof row.result_note === "string") action.resultNote = row.result_note;
  if (typeof row.supersedes_action_id === "string") action.supersedes = row.supersedes_action_id;
  if (typeof row.duplicate_of_action_id === "string") action.duplicateOf = row.duplicate_of_action_id;
  return action;
}

// The actions store persists its FULL record set on every mutation
// (saveAll is the store's only write path), and this remote used to
// upsert every row every time — the whole agg_actions table shipped
// per dashboard action, the same whole-table rewrite the activity
// remote below was fixed for (#14865, after #14836). The remote now
// remembers the row content it last wrote (or loaded) per id and
// sends only rows whose content changed; the upsert's change guard
// stays as a backstop.
export function createTursoActionsRemote(getClient: GetClient = getTursoStoreClient): ActionsRemote {
  const written = new Map<string, string>();
  return {
    async loadAll(): Promise<DashAction[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${ACTION_COLUMNS} from public.agg_actions order by created_at asc`,
      );
      const actions = rows.map(actionFromRow);
      written.clear();
      for (const action of actions) written.set(action.id, actionRowValues(action));
      return actions;
    },

    async saveAll(actions: readonly DashAction[]): Promise<void> {
      if (actions.length === 0) return;
      const db = await requireClient(getClient);
      // Insertion order matters: supersedes/duplicate_of are self-FKs, so
      // parents must land before children. The store keeps insertion order;
      // createdAt ascending preserves it — including among just the
      // changed rows, since a child is never older than its parent.
      const ordered = [...actions].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
      const changed = ordered
        .map((action) => ({ id: action.id, row: actionRowValues(action) }))
        .filter(({ id, row }) => written.get(id) !== row);
      for (const chunk of chunks(changed)) {
        const values = chunk.map(({ row }) => row).join(",\n");
        await db.query(
          `insert into public.agg_actions (${ACTION_COLUMNS}) values\n${values}\n` +
            `on conflict (id) ${updateChanged("agg_actions", [
              "state",
              "applied_at",
              "applied_by_run",
              "result_note",
              "supersedes_action_id",
              "duplicate_of_action_id",
            ])}`,
          { operation: "actions", candidates: chunk.length },
        );
        for (const { id, row } of chunk) written.set(id, row);
      }
    },
  };
}

// ---------------------------------------------------------------------
// activity-ingestion.json -> public.agg_activity_ingestion + gaps
// ---------------------------------------------------------------------

// The activity store persists the WHOLE ingestion file on every event, and
// the file holds every gap ever recorded (thousands of rows). Sending all of
// them each time made the aggregator the largest Turso writer (#turso-writes,
// Nov 25: ~1.2M rows/hour, every gap row rewritten on every event). The
// remote now remembers what it last wrote (or loaded) per row and sends only
// rows whose content changed; the upsert's change guard stays as a backstop.
function ingestionRowKey(data: IngestionFile, source: string): string {
  const checkpoint = data.checkpoints[source];
  const status = data.sourceStatus?.[source];
  return (
    `(${sqlStr(source)}, ${checkpoint ? sqlJson(checkpoint) : "null"}, ` +
    `${textArray(data.seen[source] ?? [])}, ${status ? sqlJson(status) : "null"}`
  );
}

function gapRowKey(gap: GapRecord): string {
  return (
    `(${sqlStr(gap.id)}, ${sqlStr(gap.source)}, ${sqlStr(gap.from)}::timestamptz, ` +
    `${sqlStr(gap.to)}::timestamptz, ${sqlStr(gap.status)}, ${sqlStr(gap.detectedAt)}::timestamptz, ` +
    `${optTs(gap.resolvedAt)}`
  );
}

function ingestionSources(data: IngestionFile): string[] {
  return [
    ...new Set<string>([
      ...Object.keys(data.checkpoints),
      ...Object.keys(data.seen),
      ...Object.keys(data.sourceStatus ?? {}),
    ]),
  ];
}

export function createTursoActivityRemote(getClient: GetClient = getTursoStoreClient): ActivityRemote {
  // Last content known to be in Turso, keyed by source / gap id.
  const writtenSources = new Map<string, string>();
  const writtenGaps = new Map<string, string>();
  return {
    async load(): Promise<IngestionFile | null> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select source, checkpoint, seen_ids, source_status from public.agg_activity_ingestion`,
      );
      const gapRows = await db.query<Record<string, unknown>>(
        `select id, source, gap_from, gap_to, status, detected_at, resolved_at from public.agg_activity_gaps`,
      );
      if (rows.length === 0 && gapRows.length === 0) return null;
      const data: IngestionFile = { version: 1, checkpoints: {}, seen: {}, gaps: [], sourceStatus: {} };
      for (const row of rows) {
        const source = String(row.source);
        if (row.checkpoint && typeof row.checkpoint === "object") {
          data.checkpoints[source] = row.checkpoint as SourceCheckpoint;
        }
        if (Array.isArray(row.seen_ids)) data.seen[source] = row.seen_ids.map(String);
        if (row.source_status && typeof row.source_status === "object") {
          data.sourceStatus![source] = row.source_status as ActivitySourceStatus;
        }
      }
      for (const row of gapRows) {
        const status = String(row.status);
        if (status !== "open" && status !== "backfilled" && status !== "unrecoverable") {
          throw new Error(`agg_activity_gaps row ${String(row.id)} has an invalid status: ${status}`);
        }
        const gap: GapRecord = {
          id: String(row.id),
          source: String(row.source),
          from: isoRequired(row.gap_from, "gap_from"),
          to: isoRequired(row.gap_to, "gap_to"),
          status,
          detectedAt: isoRequired(row.detected_at, "detected_at"),
        };
        const resolvedAt = isoOrUndefined(row.resolved_at);
        if (resolvedAt) gap.resolvedAt = resolvedAt;
        data.gaps.push(gap);
      }
      writtenSources.clear();
      writtenGaps.clear();
      for (const source of ingestionSources(data)) writtenSources.set(source, ingestionRowKey(data, source));
      for (const gap of data.gaps) writtenGaps.set(gap.id, gapRowKey(gap));
      return data;
    },

    async save(data: IngestionFile): Promise<void> {
      const db = await requireClient(getClient);
      const changedSources = ingestionSources(data)
        .map((source) => ({ key: source, row: ingestionRowKey(data, source) }))
        .filter(({ key, row }) => writtenSources.get(key) !== row);
      for (const chunk of chunks(changedSources)) {
        await db.query(
          `insert into public.agg_activity_ingestion (source, checkpoint, seen_ids, source_status, updated_at) values\n` +
            `${chunk.map(({ row }) => `${row}, now())`).join(",\n")}\n` +
            `on conflict (source) ${updateChanged(
              "agg_activity_ingestion",
              ["checkpoint", "seen_ids", "source_status"],
              true,
            )}`,
          { operation: "activity.ingestion", candidates: chunk.length },
        );
        for (const { key, row } of chunk) writtenSources.set(key, row);
      }
      const changedGaps = data.gaps
        .map((gap) => ({ key: gap.id, row: gapRowKey(gap) }))
        .filter(({ key, row }) => writtenGaps.get(key) !== row);
      for (const chunk of chunks(changedGaps)) {
        await db.query(
          `insert into public.agg_activity_gaps (id, source, gap_from, gap_to, status, detected_at, resolved_at, updated_at) values\n` +
            `${chunk.map(({ row }) => `${row}, now())`).join(",\n")}\n` +
            `on conflict (id) ${updateChanged("agg_activity_gaps", ["status", "gap_to", "resolved_at"], true)}`,
          { operation: "activity.gaps", candidates: chunk.length },
        );
        for (const { key, row } of chunk) writtenGaps.set(key, row);
      }
    },
  };
}

// ---------------------------------------------------------------------
// usage-YYYY-MM.jsonl -> public.agg_usage_snapshots
// ---------------------------------------------------------------------

export function snapshotFromRow(row: Record<string, unknown>): SnapshotRecord {
  const value = row.value;
  if (typeof value !== "number" && (typeof value !== "object" || value === null)) {
    throw new Error(`agg_usage_snapshots row ${String(row.snapshot_key)} has an invalid value`);
  }
  const record: SnapshotRecord = {
    ts: isoRequired(row.ts, "ts"),
    serviceId: String(row.service_id),
    metricId: String(row.metric_id),
    value: value as SnapshotRecord["value"],
    unit: String(row.unit) as SnapshotRecord["unit"],
    source: String(row.source) as SnapshotRecord["source"],
    observedBy: String(row.observed_by),
  };
  if (row.limit_value !== null && row.limit_value !== undefined) record.limit = Number(row.limit_value);
  const resetsAt = isoOrUndefined(row.resets_at);
  if (resetsAt) record.resetsAt = resetsAt;
  return record;
}

export function snapshotRowValues(r: SnapshotRecord): string {
  return (
    `(${sqlStr(snapshotKey(r))}, ${sqlStr(r.ts)}::timestamptz, ${sqlStr(r.serviceId)}, ${sqlStr(r.metricId)}, ` +
    `${sqlStr(r.unit)}, ${sqlStr(r.source)}, ${sqlJson(r.value)}, ${sqlNum(r.limit)}, ${optTs(r.resetsAt)}, ` +
    `${sqlStr(r.observedBy)})`
  );
}

export function createTursoSnapshotsRemote(getClient: GetClient = getTursoStoreClient): SnapshotsRemote {
  // Scope dashboard caching to the actual connection (never share across
  // stores/tenants), with no stale-on-error or cache on explicit history reads.
  // The table is append-only, so a dashboard refresh after the first load
  // re-reads only a trailing overlap window behind the newest ts already
  // held and merges by snapshot key (#37270: the full scan was ~21k D1
  // rows read per refresh, 221M rows/day). The 48h overlap absorbs
  // late-arriving observations stamped before the watermark; anything
  // older still lands via readAll / a process restart's first load.
  const OVERLAP_MS = 48 * 60 * 60 * 1000;
  interface DashboardEntry {
    expires: number;
    read: Promise<SnapshotRecord[]>;
    held: SnapshotRecord[] | null;
  }
  const dashboards = new WeakMap<SqlClient, DashboardEntry>();
  const fetchAll = async (db: SqlClient): Promise<SnapshotRecord[]> => {
    const rows = await db.query<Record<string, unknown>>(
      `select snapshot_key, ts, service_id, metric_id, unit, source, value, limit_value, resets_at, observed_by ` +
        `from public.agg_usage_snapshots order by ts asc`,
    );
    return rows.map(snapshotFromRow);
  };
  const fetchDashboard = async (db: SqlClient, held: SnapshotRecord[] | null): Promise<SnapshotRecord[]> => {
    if (!held || held.length === 0) return fetchAll(db);
    const newest = held.reduce((max, r) => (r.ts > max ? r.ts : max), held[0].ts);
    const cutoff = new Date(Date.parse(newest) - OVERLAP_MS).toISOString();
    const rows = await db.query<Record<string, unknown>>(
      `select snapshot_key, ts, service_id, metric_id, unit, source, value, limit_value, resets_at, observed_by ` +
        `from public.agg_usage_snapshots where ts >= ${sqlStr(cutoff)}::timestamptz order by ts asc`,
    );
    const merged = new Map(held.map((r) => [snapshotKey(r), r]));
    for (const r of rows.map(snapshotFromRow)) merged.set(snapshotKey(r), r);
    return [...merged.values()].sort((a, b) => a.ts.localeCompare(b.ts));
  };
  return {
    async readAll(): Promise<SnapshotRecord[]> {
      return fetchAll(await requireClient(getClient));
    },

    async readDashboard(): Promise<SnapshotRecord[]> {
      const db = await requireClient(getClient);
      const hit = dashboards.get(db);
      if (hit && hit.expires > performance.now()) return structuredClone(await hit.read);
      const entry: DashboardEntry = {
        expires: Number.POSITIVE_INFINITY,
        held: hit?.held ?? null,
        read: Promise.resolve([]),
      };
      entry.read = fetchDashboard(db, entry.held);
      dashboards.set(db, entry);
      try {
        const rows = await entry.read;
        entry.held = rows;
        entry.expires = performance.now() + 20_000;
        return structuredClone(rows);
      } catch (error) {
        if (dashboards.get(db) === entry) dashboards.delete(db);
        throw error;
      }
    },

    async append(records: readonly SnapshotRecord[]): Promise<number> {
      if (records.length === 0) return 0;
      const db = await requireClient(getClient);
      let inserted = 0;
      try {
        for (const chunk of chunks(records)) {
          const rows = await db.query<Record<string, unknown>>(
            `insert into public.agg_usage_snapshots ` +
              `(snapshot_key, ts, service_id, metric_id, unit, source, value, limit_value, resets_at, observed_by) values\n` +
              `${chunk.map(snapshotRowValues).join(",\n")}\n` +
              `on conflict (snapshot_key) do nothing returning snapshot_key`,
          );
          inserted += rows.length;
        }
      } finally {
        // A later chunk can fail after an earlier one committed. Expire
        // the dashboard cache but keep the held records: the next
        // refresh merges the trailing window instead of rescanning.
        const entry = dashboards.get(db);
        if (entry) entry.expires = 0;
      }
      return inserted;
    },
  };
}

// ---------------------------------------------------------------------
// namespaced PM documents -> public.agg_store_documents
// ---------------------------------------------------------------------

export function createTursoDocumentRemote(
  getClient: GetClient = getTursoStoreClient,
  writer: string = storeWriterIdentity(),
): DocumentRemote & AppendOnlyDocumentRemote {
  return {
    async load(store: string): Promise<{ version: number; document: unknown } | null> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select version, document from public.agg_store_documents where store = ${sqlStr(store)}`,
      );
      const row = rows[0];
      if (!row) return null;
      return { version: Number(row.version), document: row.document };
    },

    async save(store: string, version: number, document: unknown): Promise<void> {
      const db = await requireClient(getClient);
      await db.query(
        `insert into public.agg_store_documents (store, version, document, writer, updated_at) ` +
          `values (${sqlStr(store)}, ${version}, ${sqlJson(document)}, ${sqlStr(writer)}, now()) ` +
          `on conflict (store) do update set version = excluded.version, document = excluded.document, ` +
          `writer = excluded.writer, updated_at = now()`,
      );
    },

    async insertIfAbsent(store: string, version: number, document: unknown): Promise<boolean> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `insert into public.agg_store_documents (store, version, document, writer, updated_at) ` +
          `values (${sqlStr(store)}, ${version}, ${sqlJson(document)}, ${sqlStr(writer)}, now()) ` +
          `on conflict (store) do nothing returning store`,
      );
      return rows.length > 0;
    },

    async listPrefix(prefix: string): Promise<Array<{ store: string; version: number; document: unknown }>> {
      const db = await requireClient(getClient);
      return db.query<{ store: string; version: number; document: unknown }>(
        `select store, version, document from public.agg_store_documents ` +
          `where substr(store, 1, length(${sqlStr(prefix)})) = ${sqlStr(prefix)} ` +
          `order by store asc`,
      );
    },
  };
}

// ---------------------------------------------------------------------
// comments.json -> public.shared_comments (#1744 Move 1, step 2)
// ---------------------------------------------------------------------

const COMMENT_COLUMNS =
  "id, object_ref, kind, author, author_verified, provenance, linked_identity, body, " +
  "created_at, triage_state, github_ref, github_state, github_url, github_error, github_failed_at";

export function commentRowValues(c: DashComment): string {
  return `(${[
    sqlStr(c.id),
    sqlStr(c.objectRef),
    sqlStr(c.kind),
    sqlJson(c.author),
    c.authorVerified === true ? "true" : "false",
    // The file store persists the #9607 provenance default on load;
    // the remote writes the same effective value so a row never
    // round-trips to a different record than the file would hold.
    sqlStr(c.provenance ?? "asserted-legacy"),
    c.linkedIdentity ? sqlJson(c.linkedIdentity) : "null",
    sqlStr(c.body),
    `${sqlStr(c.createdAt)}::timestamptz`,
    optStr(c.triageState),
    optStr(c.githubRef),
    optStr(c.githubState),
    optStr(c.githubUrl),
    optStr(c.githubError),
    optTs(c.githubFailedAt),
  ].join(", ")})`;
}

export function commentFromRow(row: Record<string, unknown>): DashComment {
  const comment = {
    id: String(row.id),
    objectRef: String(row.object_ref),
    kind: String(row.kind),
    author: row.author as DashComment["author"],
    // SQLite (the Turso dialect) returns the boolean as 1/0.
    authorVerified: row.author_verified === true || row.author_verified === 1,
    body: String(row.body),
    createdAt: isoRequired(row.created_at, "created_at"),
  } as DashComment;
  if (typeof row.provenance === "string") comment.provenance = row.provenance as DashComment["provenance"];
  if (row.linked_identity && typeof row.linked_identity === "object") {
    comment.linkedIdentity = row.linked_identity as DashComment["linkedIdentity"];
  }
  if (typeof row.triage_state === "string") comment.triageState = row.triage_state as DashComment["triageState"];
  if (typeof row.github_ref === "string") comment.githubRef = row.github_ref as DashComment["githubRef"];
  if (typeof row.github_state === "string") comment.githubState = row.github_state as DashComment["githubState"];
  if (typeof row.github_url === "string") comment.githubUrl = row.github_url;
  if (typeof row.github_error === "string") comment.githubError = row.github_error;
  const failedAt = isoOrUndefined(row.github_failed_at);
  if (failedAt) comment.githubFailedAt = failedAt;
  return comment;
}

// Same whole-table rewrite as actions, fixed the same way (#14865):
// the comments store persists its full record set on every mutation,
// so one added or triaged comment used to upsert every row of
// public.shared_comments. Only rows whose content changed are sent.
export function createTursoCommentsRemote(getClient: GetClient = getTursoStoreClient): CommentsRemote {
  const written = new Map<string, string>();
  return {
    async loadAll(): Promise<DashComment[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${COMMENT_COLUMNS} from public.shared_comments order by created_at asc`,
      );
      const comments = rows.map(commentFromRow);
      written.clear();
      for (const comment of comments) written.set(comment.id, commentRowValues(comment));
      return comments;
    },

    async saveAll(comments: readonly DashComment[]): Promise<void> {
      if (comments.length === 0) return;
      const db = await requireClient(getClient);
      const ordered = [...comments].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
      const changed = ordered
        .map((comment) => ({ id: comment.id, row: commentRowValues(comment) }))
        .filter(({ id, row }) => written.get(id) !== row);
      for (const chunk of chunks(changed)) {
        const values = chunk.map(({ row }) => row).join(",\n");
        await db.query(
          `insert into public.shared_comments (${COMMENT_COLUMNS}) values\n${values}\n` +
            // Only the state fields the store mutates after creation
            // ride the update: triage transitions and github posting
            // results. Identity, author and body are write-once.
            `on conflict (id) ${updateChanged("shared_comments", [
              "triage_state",
              "github_state",
              "github_url",
              "github_error",
              "github_failed_at",
            ])}`,
          { operation: "comments", candidates: chunk.length },
        );
        for (const { id, row } of chunk) written.set(id, row);
      }
    },
  };
}

// roadmap-annotations.json -> the append-only shared Move 1 tables.
// Backfill and the later live writer share this narrow remote contract.
const ROADMAP_ANNOTATION_COLUMNS = "id, stable_ref, kind, annotation_date, author, body, created_at";

export function createTursoRoadmapAnnotationsRemote(
  getClient: GetClient = getTursoStoreClient,
): RoadmapAnnotationsRemote {
  return {
    async loadAll(): Promise<RoadmapAnnotation[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${ROADMAP_ANNOTATION_COLUMNS} from public.agg_roadmap_annotations order by created_at asc`,
      );
      return rows.map((row) => ({
        id: String(row.id),
        stableRef: String(row.stable_ref),
        kind: String(row.kind) as RoadmapAnnotation["kind"],
        date: String(row.annotation_date).slice(0, 10),
        author: row.author as RoadmapAnnotation["author"],
        body: String(row.body),
        createdAt: isoRequired(row.created_at, "created_at"),
      }));
    },

    async loadAliases(): Promise<Record<string, string>> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        "select alias_ref, stable_ref from public.agg_roadmap_annotation_aliases",
      );
      return Object.fromEntries(rows.map((row) => [String(row.alias_ref), String(row.stable_ref)]));
    },

    async insertAnnotations(annotations: readonly RoadmapAnnotation[]): Promise<void> {
      if (annotations.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(annotations)) {
        const values = chunk
          .map(
            (annotation) =>
              `(${[
                sqlStr(annotation.id),
                sqlStr(annotation.stableRef),
                sqlStr(annotation.kind),
                sqlStr(annotation.date),
                sqlJson(annotation.author),
                sqlStr(annotation.body),
                `${sqlStr(annotation.createdAt)}::timestamptz`,
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_roadmap_annotations (${ROADMAP_ANNOTATION_COLUMNS}) values\n${values}\non conflict (id) do nothing`,
        );
      }
    },

    async insertAliases(aliases: readonly { aliasRef: string; stableRef: string }[]): Promise<void> {
      if (aliases.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(aliases)) {
        const values = chunk
          .map(({ aliasRef, stableRef }) => `(${sqlStr(aliasRef)}, ${sqlStr(stableRef)})`)
          .join(",\n");
        await db.query(
          `insert into public.agg_roadmap_annotation_aliases (alias_ref, stable_ref) values\n${values}\non conflict (alias_ref) do nothing`,
        );
      }
    },
  };
}

// ---------------------------------------------------------------------
// quota-current.json -> public.agg_quota_current_entries + windows
// ---------------------------------------------------------------------

// The quota gatherer's latest-state cache (migration 20261129_0005).
// Backfill and the later live writer share this narrow remote contract.
const QUOTA_CURRENT_ENTRY_COLUMNS =
  "service_id, provider_id, provider_name, state, measured_at, source, credential_watch, error, " +
  "credential_expires_at, credential_source, generated_at";

const QUOTA_CURRENT_WINDOW_COLUMNS =
  "service_id, provider_id, name, value, pct_of_limit, value_label, window_seconds, resets_at, " +
  "measured_at, source, state";

const QUOTA_CURRENT_ENTRY_STATES: ReadonlySet<string> = new Set(["ok", "error", "lapsed", "unconfigured"]);
const QUOTA_CURRENT_WINDOW_STATES: ReadonlySet<string> = new Set(["ok", "error", "lapsed"]);

function nullableStr(v: string | null): string {
  return v === null ? "null" : sqlStr(v);
}

function numOrNull(v: unknown): number | null {
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}

export function quotaCurrentEntryFromRow(row: Record<string, unknown>): QuotaCurrentEntryRow {
  const state = row.state;
  if (typeof state !== "string" || !QUOTA_CURRENT_ENTRY_STATES.has(state)) {
    throw new Error(
      `agg_quota_current_entries row ${String(row.service_id)}/${String(row.provider_id)} has an invalid state: ${JSON.stringify(state)}`,
    );
  }
  return {
    serviceId: String(row.service_id),
    providerId: String(row.provider_id),
    providerName: String(row.provider_name),
    state: state as QuotaCurrentEntryRow["state"],
    measuredAt: isoRequired(row.measured_at, "measured_at"),
    source: String(row.source),
    credentialWatch: row.credential_watch === true || row.credential_watch === 1,
    error: typeof row.error === "string" ? row.error : null,
    credentialExpiresAt: isoOrUndefined(row.credential_expires_at) ?? null,
    credentialSource:
      typeof row.credential_source === "string"
        ? (row.credential_source as NonNullable<QuotaCurrentEntryRow["credentialSource"]>)
        : null,
    generatedAt: isoRequired(row.generated_at, "generated_at"),
  };
}

export function quotaCurrentWindowFromRow(row: Record<string, unknown>): QuotaCurrentWindowRow {
  const state = row.state;
  if (typeof state !== "string" || !QUOTA_CURRENT_WINDOW_STATES.has(state)) {
    throw new Error(
      `agg_quota_current_windows row ${String(row.service_id)}/${String(row.provider_id)}/${String(row.name)} has an invalid state: ${JSON.stringify(state)}`,
    );
  }
  return {
    serviceId: String(row.service_id),
    providerId: String(row.provider_id),
    name: String(row.name),
    value: numOrNull(row.value),
    pctOfLimit: numOrNull(row.pct_of_limit),
    valueLabel: typeof row.value_label === "string" ? row.value_label : null,
    windowSeconds: numOrNull(row.window_seconds),
    resetsAt: isoOrUndefined(row.resets_at) ?? null,
    measuredAt: isoRequired(row.measured_at, "measured_at"),
    source: String(row.source),
    state: state as QuotaCurrentWindowRow["state"],
  };
}

export function createTursoQuotaCurrentRemote(getClient: GetClient = getTursoStoreClient): QuotaCurrentRemote {
  return {
    async loadAll(): Promise<QuotaCurrentSnapshot> {
      const db = await requireClient(getClient);
      const entryRows = await db.query<Record<string, unknown>>(
        `select ${QUOTA_CURRENT_ENTRY_COLUMNS} from public.agg_quota_current_entries order by service_id asc, provider_id asc`,
      );
      const windowRows = await db.query<Record<string, unknown>>(
        `select ${QUOTA_CURRENT_WINDOW_COLUMNS} from public.agg_quota_current_windows order by service_id asc, provider_id asc, name asc`,
      );
      const entries = entryRows.map(quotaCurrentEntryFromRow);
      return {
        generatedAt: entries.length > 0 ? entries[0]!.generatedAt : "",
        entries,
        windows: windowRows.map(quotaCurrentWindowFromRow),
      };
    },

    async insertEntries(entries: readonly QuotaCurrentEntryRow[]): Promise<void> {
      if (entries.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(entries)) {
        const values = chunk
          .map(
            (entry) =>
              `(${[
                sqlStr(entry.serviceId),
                sqlStr(entry.providerId),
                sqlStr(entry.providerName),
                sqlStr(entry.state),
                `${sqlStr(entry.measuredAt)}::timestamptz`,
                sqlStr(entry.source),
                entry.credentialWatch ? "true" : "false",
                nullableStr(entry.error),
                optTs(entry.credentialExpiresAt ?? undefined),
                nullableStr(entry.credentialSource),
                `${sqlStr(entry.generatedAt)}::timestamptz`,
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_quota_current_entries (${QUOTA_CURRENT_ENTRY_COLUMNS}) values\n${values}\non conflict (service_id, provider_id) do nothing`,
        );
      }
    },

    async insertWindows(windows: readonly QuotaCurrentWindowRow[]): Promise<void> {
      if (windows.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(windows)) {
        const values = chunk
          .map(
            (window) =>
              `(${[
                sqlStr(window.serviceId),
                sqlStr(window.providerId),
                sqlStr(window.name),
                window.value === null ? "null" : sqlNum(window.value),
                window.pctOfLimit === null ? "null" : sqlNum(window.pctOfLimit),
                nullableStr(window.valueLabel),
                window.windowSeconds === null ? "null" : sqlNum(window.windowSeconds),
                optTs(window.resetsAt ?? undefined),
                `${sqlStr(window.measuredAt)}::timestamptz`,
                sqlStr(window.source),
                sqlStr(window.state),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_quota_current_windows (${QUOTA_CURRENT_WINDOW_COLUMNS}) values\n${values}\non conflict (service_id, provider_id, name) do nothing`,
        );
      }
    },
  };
}

// ---------------------------------------------------------------------
// coverage-snapshot.json -> public.agg_coverage_reports + repos
// ---------------------------------------------------------------------

// The coverage snapshot cache (migration 20261129_0006). Backfill
// and the later live writer share this narrow remote contract.
const COVERAGE_REPORT_COLUMNS = "slot, generated_at, anchor_at";
const COVERAGE_REPO_COLUMNS =
  "slot, repo, open_issues, gate_now, gate_next, stale_open_issues, stale_issues_collected_at, " +
  "stale_issues_error, pool_items, pool_unset_status, pool_unset_area";

const COVERAGE_SLOTS: ReadonlySet<string> = new Set(["baseline", "current", "weekly"]);

function intOrNull(v: unknown): number | null {
  return typeof v === "number" && Number.isInteger(v) ? v : null;
}

function sqlInt(v: number | null): string {
  return v === null ? "null" : String(v);
}

export function coverageReportFromRow(row: Record<string, unknown>): CoverageReportRow {
  const slot = row.slot;
  if (typeof slot !== "string" || !COVERAGE_SLOTS.has(slot)) {
    throw new Error(`agg_coverage_reports row has an invalid slot: ${JSON.stringify(slot)}`);
  }
  return {
    slot: slot as CoverageReportRow["slot"],
    generatedAt: isoRequired(row.generated_at, "generated_at"),
    anchorAt: isoOrUndefined(row.anchor_at) ?? null,
  };
}

export function coverageRepoFromRow(row: Record<string, unknown>): CoverageRepoRow {
  const slot = row.slot;
  if (typeof slot !== "string" || !COVERAGE_SLOTS.has(slot)) {
    throw new Error(`agg_coverage_repos row has an invalid slot: ${JSON.stringify(slot)}`);
  }
  return {
    slot: slot as CoverageRepoRow["slot"],
    repo: String(row.repo),
    openIssues: intOrNull(row.open_issues),
    gateNow: intOrNull(row.gate_now),
    gateNext: intOrNull(row.gate_next),
    staleOpenIssues: intOrNull(row.stale_open_issues),
    staleIssuesCollectedAt: isoOrUndefined(row.stale_issues_collected_at) ?? null,
    staleIssuesError: typeof row.stale_issues_error === "string" ? row.stale_issues_error : null,
    poolItems: intOrNull(row.pool_items),
    poolUnsetStatus: intOrNull(row.pool_unset_status),
    poolUnsetArea: intOrNull(row.pool_unset_area),
  };
}

export function createTursoCoverageRemote(getClient: GetClient = getTursoStoreClient): CoverageRemote {
  return {
    async loadAll(): Promise<CoverageSnapshot> {
      const db = await requireClient(getClient);
      const reportRows = await db.query<Record<string, unknown>>(
        `select ${COVERAGE_REPORT_COLUMNS} from public.agg_coverage_reports order by slot asc`,
      );
      const repoRows = await db.query<Record<string, unknown>>(
        `select ${COVERAGE_REPO_COLUMNS} from public.agg_coverage_repos order by slot asc, repo asc`,
      );
      return {
        reports: reportRows.map(coverageReportFromRow),
        repos: repoRows.map(coverageRepoFromRow),
      };
    },

    async insertReports(reports: readonly CoverageReportRow[]): Promise<void> {
      if (reports.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(reports)) {
        const values = chunk
          .map(
            (report) =>
              `(${[
                sqlStr(report.slot),
                `${sqlStr(report.generatedAt)}::timestamptz`,
                optTs(report.anchorAt ?? undefined),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_coverage_reports (${COVERAGE_REPORT_COLUMNS}) values\n${values}\non conflict (slot) do nothing`,
        );
      }
    },

    async insertRepos(repos: readonly CoverageRepoRow[]): Promise<void> {
      if (repos.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(repos)) {
        const values = chunk
          .map(
            (repo) =>
              `(${[
                sqlStr(repo.slot),
                sqlStr(repo.repo),
                sqlInt(repo.openIssues),
                sqlInt(repo.gateNow),
                sqlInt(repo.gateNext),
                sqlInt(repo.staleOpenIssues),
                optTs(repo.staleIssuesCollectedAt ?? undefined),
                nullableStr(repo.staleIssuesError),
                sqlInt(repo.poolItems),
                sqlInt(repo.poolUnsetStatus),
                sqlInt(repo.poolUnsetArea),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_coverage_repos (${COVERAGE_REPO_COLUMNS}) values\n${values}\non conflict (slot, repo) do nothing`,
        );
      }
    },
  };
}

// ---------------------------------------------------------------------
// fleet-feed.json -> public.agg_feed_snapshots
// ---------------------------------------------------------------------

// The fleet-feed snapshot table (migration 20261129_0007). Backfill
// and the later live writer share this narrow remote contract. A
// published snapshot is immutable (its hash covers its bytes), so
// inserts are insert-only: no update path exists on this remote.
const FEED_SNAPSHOT_COLUMNS = "generated_at, version, hash, payload";

const FEED_HASH_SHAPE = /^[0-9a-f]{64}$/;

export function feedSnapshotFromRow(row: Record<string, unknown>): FeedSnapshotRow {
  if (Number(row.version) !== 1) {
    throw new Error(
      `agg_feed_snapshots row ${String(row.generated_at)} has an invalid version: ${JSON.stringify(row.version)}`,
    );
  }
  if (typeof row.hash !== "string" || !FEED_HASH_SHAPE.test(row.hash)) {
    throw new Error(`agg_feed_snapshots row ${String(row.generated_at)} has an invalid hash`);
  }
  let payload: unknown = row.payload;
  if (typeof payload === "string") {
    try {
      payload = JSON.parse(payload);
    } catch {
      throw new Error(`agg_feed_snapshots row ${String(row.generated_at)} has an unparseable payload`);
    }
  }
  if (typeof payload !== "object" || payload === null || Array.isArray(payload)) {
    throw new Error(`agg_feed_snapshots row ${String(row.generated_at)} has a non-object payload`);
  }
  return {
    generatedAt: isoRequired(row.generated_at, "generated_at"),
    version: 1,
    hash: row.hash,
    payload: payload as Record<string, unknown>,
  };
}

export function createTursoFeedRemote(getClient: GetClient = getTursoStoreClient): FeedRemote {
  return {
    async loadAll(): Promise<FeedSnapshotRow[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${FEED_SNAPSHOT_COLUMNS} from public.agg_feed_snapshots order by generated_at asc`,
      );
      return rows.map(feedSnapshotFromRow);
    },

    async insertSnapshots(snapshots: readonly FeedSnapshotRow[]): Promise<void> {
      if (snapshots.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(snapshots)) {
        const values = chunk
          .map(
            (snapshot) =>
              `(${[
                `${sqlStr(snapshot.generatedAt)}::timestamptz`,
                "1",
                sqlStr(snapshot.hash),
                sqlJson(snapshot.payload),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_feed_snapshots (${FEED_SNAPSHOT_COLUMNS}) values\n${values}\non conflict (generated_at) do nothing`,
        );
      }
    },
  };
}

// ---------------------------------------------------------------------
// registry.json -> public.agg_identity_sessions
// ---------------------------------------------------------------------

// The session identity registry (migration 20261129_0008). Backfill
// and the later live writer share this narrow remote contract.
// Records merge in place under their (source, id) key in the live
// store and are never deleted, so this remote is insert-only for the
// backfill: a key already present is never rewritten here.
const IDENTITY_SESSION_COLUMNS =
  "source, id, label, agent_id, agent_label, provenance, parent_id, started_at, last_seen_at, " +
  "status, model, title, directory, tokens_total, task_refs";

const IDENTITY_SOURCES: ReadonlySet<string> = new Set([
  "opencode-sandbox",
  "opencode-laptop",
  "jules",
  "claude-code",
  "cron",
]);

export function identitySessionFromRow(row: Record<string, unknown>): IdentitySessionRow {
  const source = row.source;
  if (typeof source !== "string" || !IDENTITY_SOURCES.has(source)) {
    throw new Error(`agg_identity_sessions row has an invalid source: ${JSON.stringify(source)}`);
  }
  const provenance = row.provenance;
  if (
    provenance !== null &&
    provenance !== undefined &&
    provenance !== "verified" &&
    provenance !== "asserted-legacy"
  ) {
    throw new Error(
      `agg_identity_sessions row ${source}/${String(row.id)} has an invalid provenance: ${JSON.stringify(provenance)}`,
    );
  }
  let taskRefs: unknown = row.task_refs;
  if (typeof taskRefs === "string") {
    try {
      taskRefs = JSON.parse(taskRefs);
    } catch {
      throw new Error(`agg_identity_sessions row ${source}/${String(row.id)} has an unparseable task_refs`);
    }
  }
  if (!Array.isArray(taskRefs) || !taskRefs.every((ref) => typeof ref === "string")) {
    throw new Error(`agg_identity_sessions row ${source}/${String(row.id)} has an invalid task_refs`);
  }
  return {
    source,
    id: String(row.id),
    label: String(row.label),
    agentId: String(row.agent_id),
    agentLabel: String(row.agent_label),
    // A stored NULL is a pre-migration record: its effective
    // provenance is the load filter's asserted-legacy default.
    provenance: provenance === "verified" ? "verified" : "asserted-legacy",
    parentId: typeof row.parent_id === "string" ? row.parent_id : null,
    startedAt: isoOrUndefined(row.started_at) ?? null,
    lastSeenAt: isoOrUndefined(row.last_seen_at) ?? null,
    status: String(row.status),
    model: typeof row.model === "string" ? row.model : null,
    title: typeof row.title === "string" ? row.title : null,
    directory: typeof row.directory === "string" ? row.directory : null,
    tokensTotal: numOrNull(row.tokens_total),
    taskRefs: taskRefs as string[],
  };
}

export function createTursoIdentityRegistryRemote(getClient: GetClient = getTursoStoreClient): IdentityRegistryRemote {
  return {
    async loadAll(): Promise<IdentitySessionRow[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${IDENTITY_SESSION_COLUMNS} from public.agg_identity_sessions order by source asc, id asc`,
      );
      return rows.map(identitySessionFromRow);
    },

    async insertSessions(sessions: readonly IdentitySessionRow[]): Promise<void> {
      if (sessions.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(sessions)) {
        const values = chunk
          .map(
            (session) =>
              `(${[
                sqlStr(session.source),
                sqlStr(session.id),
                sqlStr(session.label),
                sqlStr(session.agentId),
                sqlStr(session.agentLabel),
                sqlStr(session.provenance),
                nullableStr(session.parentId),
                optTs(session.startedAt ?? undefined),
                optTs(session.lastSeenAt ?? undefined),
                sqlStr(session.status),
                nullableStr(session.model),
                nullableStr(session.title),
                nullableStr(session.directory),
                session.tokensTotal === null ? "null" : sqlNum(session.tokensTotal),
                textArray(session.taskRefs),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into public.agg_identity_sessions (${IDENTITY_SESSION_COLUMNS}) values\n${values}\non conflict (source, id) do nothing`,
        );
      }
    },
  };
}

// ---------------------------------------------------------------------
// views.json -> public.agg_views
// ---------------------------------------------------------------------

// The saved dashboard views table (migration 20261129_0002). Backfill
// and the later live writer share this narrow remote contract. Views
// mutate in place in the live store (rename, set-default) and are
// deleted, so this remote is insert-only for the backfill: a row
// already present under its id is never rewritten here.
const VIEW_COLUMNS = "id, name, owner, filters, is_default, created_at, updated_at";

export function viewFromRow(row: Record<string, unknown>): SavedViewRow {
  let filters: unknown = row.filters;
  if (typeof filters === "string") {
    try {
      filters = JSON.parse(filters);
    } catch {
      throw new Error(`agg_views row ${String(row.id)} has an unparseable filters`);
    }
  }
  if (typeof filters !== "object" || filters === null || Array.isArray(filters)) {
    throw new Error(`agg_views row ${String(row.id)} has a non-object filters`);
  }
  return {
    id: String(row.id),
    name: String(row.name),
    owner: String(row.owner),
    filters: filters as SavedViewRow["filters"],
    isDefault: row.is_default === true || row.is_default === 1,
    createdAt: isoRequired(row.created_at, "created_at"),
    updatedAt: isoRequired(row.updated_at, "updated_at"),
  };
}

export function createTursoViewsRemote(getClient: GetClient = getTursoStoreClient): ViewsRemote & ViewsRuntimeRemote {
  return {
    async loadAll(): Promise<SavedViewRow[]> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `select ${VIEW_COLUMNS} from public.agg_views order by id asc`,
      );
      return rows.map(viewFromRow);
    },

    async insertView(view: SavedView): Promise<void> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `insert into public.agg_views (${VIEW_COLUMNS}) values (${[
          sqlStr(view.id),
          sqlStr(view.name),
          sqlStr(view.owner),
          sqlJson(view.filters),
          view.isDefault ? "true" : "false",
          `${sqlStr(view.createdAt)}::timestamptz`,
          `${sqlStr(view.updatedAt)}::timestamptz`,
        ].join(", ")}) returning ${VIEW_COLUMNS}`,
      );
      if (rows.length !== 1) throw new Error("agg_views insert did not return the saved view");
    },

    async renameView(id: string, owner: string, name: string, updatedAt: string): Promise<SavedView | null> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `update public.agg_views set name = ${sqlStr(name)}, updated_at = ${sqlStr(updatedAt)}::timestamptz ` +
          `where id = ${sqlStr(id)} and owner = ${sqlStr(owner)} returning ${VIEW_COLUMNS}`,
      );
      return rows[0] ? viewFromRow(rows[0]) : null;
    },

    async removeView(id: string, owner: string): Promise<boolean> {
      const db = await requireClient(getClient);
      const rows = await db.query<Record<string, unknown>>(
        `delete from public.agg_views where id = ${sqlStr(id)} and owner = ${sqlStr(owner)} returning id`,
      );
      return rows.length > 0;
    },

    async setDefaultView(
      id: string | null,
      owner: string,
      updatedAt: string,
    ): Promise<{ changed: boolean; view: SavedView | null }> {
      const db = await requireClient(getClient);
      if (id === null) {
        await db.query(
          `update public.agg_views set is_default = false, updated_at = ${sqlStr(updatedAt)}::timestamptz ` +
            `where owner = ${sqlStr(owner)} and is_default = true`,
        );
        return { changed: true, view: null };
      }

      const existing = await db.query<Record<string, unknown>>(
        `select ${VIEW_COLUMNS} from public.agg_views where id = ${sqlStr(id)} and owner = ${sqlStr(owner)}`,
      );
      if (!existing[0]) return { changed: false, view: null };
      if (viewFromRow(existing[0]).isDefault) return { changed: true, view: viewFromRow(existing[0]) };
      if (!db.batch) throw new Error("Turso store client does not support atomic saved-view default changes");

      // The partial unique index allows one default per owner. Clearing
      // the old row and setting the target must share one transaction;
      // an UPDATE CASE can hit the unique index row-by-row depending on
      // row order. The rollback guard runs if any write or COMMIT fails.
      await db.batch([
        { sql: "begin" },
        {
          condition: { type: "ok", step: 0 },
          sql:
            `update public.agg_views set is_default = false, updated_at = ${sqlStr(updatedAt)}::timestamptz ` +
            `where owner = ${sqlStr(owner)} and is_default = true`,
        },
        {
          condition: { type: "ok", step: 1 },
          sql:
            `update public.agg_views set is_default = true, updated_at = ${sqlStr(updatedAt)}::timestamptz ` +
            `where id = ${sqlStr(id)} and owner = ${sqlStr(owner)}`,
        },
        { condition: { type: "ok", step: 2 }, sql: "commit" },
        { condition: { type: "not", cond: { type: "ok", step: 3 } }, sql: "rollback" },
      ]);
      const rows = await db.query<Record<string, unknown>>(
        `select ${VIEW_COLUMNS} from public.agg_views where id = ${sqlStr(id)} and owner = ${sqlStr(owner)}`,
      );
      if (!rows[0]) throw new Error("agg_views default target disappeared during update");
      return { changed: true, view: viewFromRow(rows[0]) };
    },

    async insertViews(views: readonly SavedViewRow[]): Promise<void> {
      if (views.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(views)) {
        const values = chunk
          .map(
            (view) =>
              `(${[
                sqlStr(view.id),
                sqlStr(view.name),
                sqlStr(view.owner),
                sqlJson(view.filters),
                view.isDefault ? "true" : "false",
                `${sqlStr(view.createdAt)}::timestamptz`,
                `${sqlStr(view.updatedAt)}::timestamptz`,
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(`insert into public.agg_views (${VIEW_COLUMNS}) values\n${values}\non conflict (id) do nothing`);
      }
    },
  };
}

// ---------------------------------------------------------------------
// alerts export -> public.agg_alerts_* (#1744 slice 5)
// ---------------------------------------------------------------------

// The alerts incident ledger (migration 20261129_0003). Backfill and
// the later live writer share this narrow remote contract. Incidents
// mutate in place in the live store and the events and sends are
// append-only, so this remote is insert-only for the backfill: a key
// already present is never rewritten here. Inserts land incidents
// before their events and sends, which the agg tables' foreign keys
// require.
const ALERTS_INCIDENT_COLUMNS =
  "id, source, incident_key, severity, title, body, status, first_seen_at, last_seen_at, " +
  "delivered_at, escalated_at, acked_at, closed_at, occurrences";
const ALERTS_INCIDENT_EVENT_COLUMNS = "id, incident_id, at, kind, detail";
const ALERTS_NOTIFICATION_SEND_COLUMNS =
  "id, class, object_ref, incident_id, outcome, sent_at, created_at, acted_on_at";

const ALERTS_SEVERITIES: ReadonlySet<string> = new Set(["critical", "warning", "info"]);
const ALERTS_INCIDENT_STATUSES: ReadonlySet<string> = new Set(["open", "acked", "closed"]);
const ALERTS_EVENT_KINDS: ReadonlySet<string> = new Set([
  "opened",
  "duplicate_suppressed",
  "delivered",
  "escalated",
  "acked",
  "closed",
  "reopened",
]);

function isoOrNull(v: unknown): string | null {
  return isoOrUndefined(v) ?? null;
}

function isoOrThrow(v: unknown, what: string): string {
  const resolved = isoOrUndefined(v);
  if (resolved === undefined) throw new Error(`agg_alerts row has an invalid ${what}: ${JSON.stringify(v)}`);
  return resolved;
}

function intOrThrow(v: unknown, what: string): number {
  if (typeof v !== "number" || !Number.isInteger(v)) {
    throw new Error(`agg_alerts row has an invalid ${what}: ${JSON.stringify(v)}`);
  }
  return v;
}

export function alertIncidentFromRow(row: Record<string, unknown>): AlertIncidentRow {
  const severity = row.severity;
  if (typeof severity !== "string" || !ALERTS_SEVERITIES.has(severity)) {
    throw new Error(`agg_alerts_incidents row ${String(row.id)} has an invalid severity: ${JSON.stringify(severity)}`);
  }
  const status = row.status;
  if (typeof status !== "string" || !ALERTS_INCIDENT_STATUSES.has(status)) {
    throw new Error(`agg_alerts_incidents row ${String(row.id)} has an invalid status: ${JSON.stringify(status)}`);
  }
  return {
    id: String(row.id),
    source: String(row.source),
    incident_key: String(row.incident_key),
    severity: severity as AlertIncidentRow["severity"],
    title: String(row.title),
    body: typeof row.body === "string" ? row.body : null,
    status: status as AlertIncidentRow["status"],
    first_seen_at: isoOrThrow(row.first_seen_at, "first_seen_at"),
    last_seen_at: isoOrThrow(row.last_seen_at, "last_seen_at"),
    delivered_at: isoOrNull(row.delivered_at),
    escalated_at: isoOrNull(row.escalated_at),
    acked_at: isoOrNull(row.acked_at),
    closed_at: isoOrNull(row.closed_at),
    occurrences: intOrThrow(row.occurrences, "occurrences"),
  };
}

export function alertIncidentEventFromRow(row: Record<string, unknown>): AlertIncidentEventRow {
  const kind = row.kind;
  if (typeof kind !== "string" || !ALERTS_EVENT_KINDS.has(kind)) {
    throw new Error(`agg_alerts_incident_events row ${String(row.id)} has an invalid kind: ${JSON.stringify(kind)}`);
  }
  let detail: unknown = row.detail;
  if (typeof detail === "string") {
    try {
      detail = JSON.parse(detail);
    } catch {
      throw new Error(`agg_alerts_incident_events row ${String(row.id)} has an unparseable detail`);
    }
  }
  if (detail !== null && detail !== undefined && (typeof detail !== "object" || Array.isArray(detail))) {
    throw new Error(`agg_alerts_incident_events row ${String(row.id)} has an invalid detail`);
  }
  return {
    id: intOrThrow(row.id, "id"),
    incident_id: String(row.incident_id),
    at: isoOrThrow(row.at, "at"),
    kind: kind as AlertIncidentEventRow["kind"],
    detail: (detail as Record<string, unknown> | null | undefined) ?? null,
  };
}

export function alertNotificationSendFromRow(row: Record<string, unknown>): AlertNotificationSendRow {
  return {
    id: intOrThrow(row.id, "id"),
    class: String(row.class),
    object_ref: String(row.object_ref),
    incident_id: typeof row.incident_id === "string" ? row.incident_id : null,
    outcome: String(row.outcome),
    sent_at: isoOrNull(row.sent_at),
    created_at: isoOrThrow(row.created_at, "created_at"),
    acted_on_at: isoOrNull(row.acted_on_at),
  };
}

interface AlertsRemoteTables {
  incidents: string;
  incidentEvents: string;
  notificationSends: string;
}

const SHARED_ALERTS_TABLES: AlertsRemoteTables = {
  incidents: "public.agg_alerts_incidents",
  incidentEvents: "public.agg_alerts_incident_events",
  notificationSends: "public.agg_alerts_notification_sends",
};

const LEGACY_ALERTS_TABLES: AlertsRemoteTables = {
  incidents: "alerts.incidents",
  incidentEvents: "alerts.incident_events",
  notificationSends: "alerts.notification_sends",
};

function createAlertsRemoteForTables(getClient: GetClient, tables: AlertsRemoteTables): AlertsRemote {
  return {
    async loadAll(): Promise<AlertsExport> {
      const db = await requireClient(getClient);
      const incidents = await db.query<Record<string, unknown>>(
        `select ${ALERTS_INCIDENT_COLUMNS} from ${tables.incidents} order by id asc`,
      );
      const incident_events = await db.query<Record<string, unknown>>(
        `select ${ALERTS_INCIDENT_EVENT_COLUMNS} from ${tables.incidentEvents} order by id asc`,
      );
      const notification_sends = await db.query<Record<string, unknown>>(
        `select ${ALERTS_NOTIFICATION_SEND_COLUMNS} from ${tables.notificationSends} order by id asc`,
      );
      return {
        incidents: incidents.map(alertIncidentFromRow),
        incident_events: incident_events.map(alertIncidentEventFromRow),
        notification_sends: notification_sends.map(alertNotificationSendFromRow),
      };
    },

    async insertIncidents(rows: readonly AlertIncidentRow[]): Promise<void> {
      if (rows.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(rows)) {
        const values = chunk
          .map(
            (row) =>
              `(${[
                sqlStr(row.id),
                sqlStr(row.source),
                sqlStr(row.incident_key),
                sqlStr(row.severity),
                sqlStr(row.title),
                nullableStr(row.body),
                sqlStr(row.status),
                optTs(row.first_seen_at),
                optTs(row.last_seen_at),
                optTs(row.delivered_at),
                optTs(row.escalated_at),
                optTs(row.acked_at),
                optTs(row.closed_at),
                sqlNum(row.occurrences),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into ${tables.incidents} (${ALERTS_INCIDENT_COLUMNS}) values\n${values}\non conflict (id) do nothing`,
        );
      }
    },

    async insertIncidentEvents(rows: readonly AlertIncidentEventRow[]): Promise<void> {
      if (rows.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(rows)) {
        const values = chunk
          .map(
            (row) =>
              `(${[
                sqlNum(row.id),
                sqlStr(row.incident_id),
                optTs(row.at),
                sqlStr(row.kind),
                row.detail ? sqlJson(row.detail) : "null",
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into ${tables.incidentEvents} (${ALERTS_INCIDENT_EVENT_COLUMNS}) values\n${values}\non conflict (id) do nothing`,
        );
      }
    },

    async insertNotificationSends(rows: readonly AlertNotificationSendRow[]): Promise<void> {
      if (rows.length === 0) return;
      const db = await requireClient(getClient);
      for (const chunk of chunks(rows)) {
        const values = chunk
          .map(
            (row) =>
              `(${[
                sqlNum(row.id),
                sqlStr(row.class),
                sqlStr(row.object_ref),
                nullableStr(row.incident_id),
                sqlStr(row.outcome),
                optTs(row.sent_at),
                optTs(row.created_at),
                optTs(row.acted_on_at),
              ].join(", ")})`,
          )
          .join(",\n");
        await db.query(
          `insert into ${tables.notificationSends} (${ALERTS_NOTIFICATION_SEND_COLUMNS}) values\n${values}\non conflict (id) do nothing`,
        );
      }
    },
  };
}

export function createTursoAlertsRemote(getClient: GetClient = getTursoStoreClient): AlertsRemote {
  return createAlertsRemoteForTables(getClient, SHARED_ALERTS_TABLES);
}

/** Restore target for a rollback while the aggregator is paused. */
export function createLegacyAlertsRemote(
  getClient: GetClient = getTursoStoreClient,
): AlertsRemote & { clearAll(): Promise<void> } {
  const remote = createAlertsRemoteForTables(getClient, LEGACY_ALERTS_TABLES);
  return {
    ...remote,
    async clearAll(): Promise<void> {
      const db = await requireClient(getClient);
      // Child ledgers have foreign keys to incidents, so clear them first.
      await db.query(`delete from ${LEGACY_ALERTS_TABLES.notificationSends}`);
      await db.query(`delete from ${LEGACY_ALERTS_TABLES.incidentEvents}`);
      await db.query(`delete from ${LEGACY_ALERTS_TABLES.incidents}`);
    },
  };
}

export function createTursoRemotes(
  getClient: GetClient = getTursoStoreClient,
  writer: string = storeWriterIdentity(),
): StoreRemotes {
  return {
    actions: createTursoActionsRemote(getClient),
    activity: createTursoActivityRemote(getClient),
    usage: createTursoSnapshotsRemote(getClient),
    aaLastGood: createTursoDocumentRemote(getClient, writer),
    comments: createTursoCommentsRemote(getClient),
    roadmapAnnotations: createTursoRoadmapAnnotationsRemote(getClient),
    views: createTursoViewsRemote(getClient),
  };
}
