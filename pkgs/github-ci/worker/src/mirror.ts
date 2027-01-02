/**
 * GitHub mirror (#8580, fleet unification slice 2): the read model of
 * GitHub issue / PR state inside the fleet-queue database.
 *
 * The mirror is a READ MODEL, rebuildable from GitHub at any time (the
 * backfill/repair sweep reconciles it; webhooks only keep it warm). It
 * is never a second truth: no write path reads it to decide anything,
 * and staleness never gates work (#8575 ruling) — github_mirror_meta
 * exists so readers can SEE the staleness (last_webhook_at stamped
 * here, last_backfill_at stamped by the sweep), not act on it.
 *
 * Writes reuse the typed-args Turso pipeline client and the
 * fleet-queue credentials the Worker already holds for snapshots and
 * watermarks — no new secrets. Schema is ensured idempotently in the
 * same batch as each upsert (CREATE TABLE IF NOT EXISTS; the DDL also
 * ships as mirror.sql) so a fresh or rebuilt database self-heals from
 * any single webhook delivery.
 *
 * Webhook delivery order can differ from event order, so the issue/PR
 * upserts refuse a snapshot whose gh_updated_at is older than the
 * stored row's (an equal timestamp re-applies, keeping redelivery
 * idempotent; a NULL stored timestamp — a comment-seeded row — always
 * accepts the first full snapshot).
 *
 * The agent-note pointer follows the same discipline by comment id
 * (GitHub comment ids are issued in creation order): an older or
 * redelivered note never replaces a newer stored pointer. An issues
 * "deleted" delivery removes the mirror row outright: a deleted
 * issue must leave the read model, not be re-upserted by its own
 * deletion event (projector precedent, #4210). The deletion also
 * leaves a tombstone (github_mirror_tombstones, keyed by repo +
 * number, carrying the deleted issue's updated_at): a delayed
 * pre-deletion snapshot or comment arriving after the deletion is
 * absorbed by the marker instead of resurrecting the row, in both
 * insertion paths — the snapshot upsert and the comment seed — as
 * the projector's deletionBlocks does (Codex P2, PR #8604). A
 * snapshot strictly newer than the marker (the issue genuinely
 * recreated or restored afterwards) is not blocked.
 *
 * The agent-note pointer keeps the same per-comment discipline for
 * deletions: clearing the pointer on a note's "deleted" delivery is
 * not enough, because the clear erases the only ordering state and a
 * delayed created/edited redelivery of that same comment would be
 * accepted through the empty-pointer branch and resurrect it. A
 * deleted delivery therefore also records the comment id in
 * github_mirror_deleted_notes, and the pointer CASE refuses any id
 * with a marker — statement-local, like the tombstone guard, so the
 * check is atomic with the update it guards (Codex P2, PR #8604).
 * (A genuinely recreated note always carries a new, higher comment
 * id, so the marker can never suppress a live note.)
 *
 * Comment counts carry their own version, stored separately from the
 * snapshot version (comments_gh_updated_at, NOT gh_updated_at): an
 * issue_comment delivery sets the count only when the carrying
 * object's updated_at is at least the stored count version, and
 * advances only that column. A comment event therefore never moves
 * the snapshot version, so a delayed older full snapshot (e.g. a
 * close) is never refused because a newer comment landed first, and
 * a comment-seeded row still accepts its first full snapshot. The
 * snapshot upserts move the count (and its version) under the same
 * count-version guard, so neither writer can regress the other's
 * count. (Same-second deliveries share a timestamp and stay
 * arrival-ordered; the backfill sweep is the repair path for that
 * residual, as for every mirror field.)
 *
 * GitHub-side history (#14170 Q7, design §8): the upserts above
 * overwrite body_hash, the comments count, and (for issues) the
 * sub-issue parent projection in place, so the projector also
 * records what changed in github_issue_history — body_edited
 * (hashes only), comment_added / comment_removed /
 * comment_count_changed (counts only; the direction kinds only
 * when the delivery itself is an issue_comment action), and
 * parent_changed. The diff is computed in TS from a pre-upsert
 * read, applying the same acceptance rules the upsert SQL encodes
 * (deletionBlocks + the version guards, spelled in TS beside their
 * SQL twins). Capture is FAIL-OPEN: history rows are written in
 * their own batch AFTER the mirror batch lands, inside a catch —
 * a killed history write never fails the mirror upsert, and the
 * backfill sweep writes its own diff rows for changes whose
 * webhook was missed, so history degrades to "as observed", never
 * to fiction. First sights write no rows: a row's first observed
 * state is a defined start, not a change.
 *
 * Label history (#14170 Q5, design §7.2): the upserts also
 * overwrite the label set in place, so the projector records each
 * observed change in github_label_history — added / removed names
 * (diffed stored → incoming under the same acceptance rules) plus
 * the full set after the change, the webhook action, and the
 * sender. Unlike Q7, labels get a defined START row: the first
 * time a row's labels are observed (a first sight, or a row that
 * existed before Q5), one row carries the whole set as `added`
 * with removed = [] (action = the delivery's action, or
 * "backfill" from the sweep), written only when the item has no
 * label history yet — so a reader can replay any item's label
 * timeline from its first row. Same fail-open rule as Q7.
 */
import { Turso, iArg, tArg, type TursoArg } from "./turso";
import { queueNow, type SinkEnv } from "./sink";
import { EVENT_INGEST_DDL } from "./refs";
import { SYNC_QUEUE_DDL, enqueueRehostSyncStmt } from "./sync_queue";

export const DEFAULT_META_STALE_AFTER_SECONDS = 3600;

export const MIRROR_DDL: string[] = [
  `CREATE TABLE IF NOT EXISTS github_mirror_issues (
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     title TEXT, body_hash TEXT, state TEXT,
     labels TEXT NOT NULL DEFAULT '[]',
     assignees TEXT NOT NULL DEFAULT '[]',
     comments INTEGER NOT NULL DEFAULT 0,
     comments_gh_updated_at TEXT,
     latest_agent_note_id INTEGER, latest_agent_note_url TEXT,
     author TEXT, html_url TEXT,
     gh_created_at TEXT, gh_updated_at TEXT,
     parent_number INTEGER,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, number))`,
  `CREATE TABLE IF NOT EXISTS github_mirror_pull_requests (
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     title TEXT, body TEXT, body_hash TEXT, state TEXT,
     visibility TEXT,
     merged INTEGER NOT NULL DEFAULT 0,
     draft INTEGER NOT NULL DEFAULT 0,
     head_sha TEXT, head_ref TEXT, base_ref TEXT,
     head_repo TEXT,
     is_fork INTEGER NOT NULL DEFAULT 0,
     merged_at TEXT,
     mergeable TEXT,
     source_provenance TEXT,
     labels TEXT NOT NULL DEFAULT '[]',
     assignees TEXT NOT NULL DEFAULT '[]',
     comments INTEGER NOT NULL DEFAULT 0,
     comments_gh_updated_at TEXT,
     latest_agent_note_id INTEGER, latest_agent_note_url TEXT,
     author TEXT, html_url TEXT,
     gh_created_at TEXT, gh_updated_at TEXT,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, number))`,
  `CREATE TABLE IF NOT EXISTS github_mirror_meta (
     repo TEXT PRIMARY KEY,
     last_webhook_at TEXT, last_webhook_event TEXT,
     last_backfill_at TEXT,
     stale_after_seconds INTEGER NOT NULL DEFAULT 3600,
     source_provenance TEXT,
     last_sync_at TEXT,
     last_generation_id TEXT)`,
  `CREATE TABLE IF NOT EXISTS github_mirror_tombstones (
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     gh_updated_at TEXT,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, number))`,
  `CREATE TABLE IF NOT EXISTS github_mirror_deleted_notes (
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     comment_id INTEGER NOT NULL,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, number, comment_id))`,
  `CREATE TABLE IF NOT EXISTS github_issue_history (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     is_pr INTEGER NOT NULL DEFAULT 0,
     kind TEXT NOT NULL,
     detail TEXT NOT NULL DEFAULT '{}',
     actor TEXT, gh_updated_at TEXT,
     mirrored_at TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS github_issue_history_issue
     ON github_issue_history(repo, number, id)`,
  `CREATE TABLE IF NOT EXISTS github_label_history (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     repo TEXT NOT NULL, number INTEGER NOT NULL,
     is_pr INTEGER NOT NULL DEFAULT 0,
     added TEXT NOT NULL DEFAULT '[]',
     removed TEXT NOT NULL DEFAULT '[]',
     label_set TEXT NOT NULL,
     action TEXT NOT NULL,
     actor TEXT, gh_updated_at TEXT,
     mirrored_at TEXT NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS github_label_history_issue
     ON github_label_history(repo, number, id)`,
  `CREATE TABLE IF NOT EXISTS github_mirror_pr_comments (
     repo TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     comment_id INTEGER NOT NULL,
     kind TEXT NOT NULL,
     body TEXT,
     author TEXT,
     html_url TEXT,
     path TEXT,
     line INTEGER,
     side TEXT,
     commit_id TEXT,
     in_reply_to_id INTEGER,
     thread_id TEXT,
     thread_resolved INTEGER,
     gh_created_at TEXT,
     gh_updated_at TEXT,
     deleted_at TEXT,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, pr_number, kind, comment_id))`,
  `CREATE INDEX IF NOT EXISTS github_mirror_pr_comments_pr
     ON github_mirror_pr_comments(repo, pr_number, kind, gh_created_at, comment_id)`,
  `CREATE TABLE IF NOT EXISTS github_mirror_pr_reviews (
     repo TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     review_id INTEGER NOT NULL,
     state TEXT,
     body TEXT,
     author TEXT,
     commit_id TEXT,
     html_url TEXT,
     submitted_at TEXT,
     dismissed_at TEXT,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, pr_number, review_id))`,
  `CREATE INDEX IF NOT EXISTS github_mirror_pr_reviews_pr
     ON github_mirror_pr_reviews(repo, pr_number, submitted_at, review_id)`,
  `CREATE TABLE IF NOT EXISTS github_mirror_check_summaries (
     repo TEXT NOT NULL,
     head_sha TEXT NOT NULL,
     check_id TEXT NOT NULL,
     source TEXT NOT NULL,
     name TEXT,
     app_slug TEXT,
     status TEXT,
     conclusion TEXT,
     summary TEXT,
     details_url TEXT,
     started_at TEXT,
     completed_at TEXT,
     gh_updated_at TEXT,
     mirrored_at TEXT NOT NULL,
     PRIMARY KEY (repo, head_sha, source, check_id))`,
  `CREATE INDEX IF NOT EXISTS github_mirror_check_summaries_sha
     ON github_mirror_check_summaries(repo, head_sha, source, name)`,
  ...EVENT_INGEST_DDL,
  ...SYNC_QUEUE_DDL,
];

type Obj = Record<string, unknown>;

function str(o: Obj, k: string): string | null {
  const v = o[k];
  return typeof v === "string" ? v : null;
}

function num(o: Obj, k: string): number | null {
  const v = Number(o[k] ?? 0);
  return Number.isFinite(v) && v !== 0 ? v : null;
}

/** Label names, sorted — stable JSON so backfill diffs stay clean. */
export function labelsOf(obj: Obj): string[] {
  const raw = Array.isArray(obj.labels) ? obj.labels : [];
  return raw
    .map((l) => (typeof l === "string" ? l : str((l ?? {}) as Obj, "name")))
    .filter((n): n is string => !!n)
    .sort();
}

/** Assignee logins: the assignees array, falling back to the single assignee. */
export function assigneesOf(obj: Obj): string[] {
  const many = Array.isArray(obj.assignees) ? obj.assignees : [];
  const logins = many.map((a) => str((a ?? {}) as Obj, "login")).filter((n): n is string => !!n);
  if (logins.length) return logins.sort();
  const one = str((obj.assignee ?? {}) as Obj, "login");
  return one ? [one] : [];
}

export interface ParentInfo {
  /**
   * True when the object states its parent: the field is present
   * and either null (no parent) or a parseable URL. An absent or
   * unparseable field means the payload does not say — the stored
   * projection must stand, never be cleared by silence.
   */
  known: boolean;
  parent: number | null;
  /** The parent's repo (owner/name) parsed from the URL, when named. */
  parentRepo: string | null;
}

/**
 * The sub-issue parent of an issue object, from `parent_issue_url`
 * (the REST issue schema field; webhook issue objects and the
 * backfill's API objects carry the same shape). A parent can live
 * in another repo under the same owner, so the URL is parsed for
 * both repo and number; the projection column stores the number
 * (design §8.4) and history details carry the repo.
 */
export function parentOf(obj: Obj): ParentInfo {
  if (!("parent_issue_url" in obj)) return { known: false, parent: null, parentRepo: null };
  const url = obj.parent_issue_url;
  if (url === null) return { known: true, parent: null, parentRepo: null };
  if (typeof url !== "string") return { known: false, parent: null, parentRepo: null };
  const m = /\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)$/.exec(url);
  if (!m) return { known: false, parent: null, parentRepo: null };
  return { known: true, parent: Number(m[2]), parentRepo: m[1] };
}

export interface IssueRow {
  repo: string;
  number: number | null;
  title: string | null;
  body_hash: string | null;
  state: string | null;
  labels: string;
  assignees: string;
  comments: number;
  author: string | null;
  html_url: string | null;
  gh_created_at: string | null;
  gh_updated_at: string | null;
  /**
   * Sub-issue parent projection (#14170 Q7): parent_number is
   * meaningful only when parent_known — an object that does not
   * state a parent must not overwrite the stored projection.
   * parent_repo is not a column; it rides parent_changed history
   * details (a parent may live in another repo).
   */
  parent_number: number | null;
  parent_known: boolean;
  parent_repo: string | null;
}

export function buildIssueRow(payload: Obj, repo: string, bodyHash: string | null): IssueRow {
  const issue = (payload.issue ?? {}) as Obj;
  const parent = parentOf(issue);
  return {
    repo,
    number: num(issue, "number"),
    title: str(issue, "title"),
    body_hash: bodyHash,
    state: str(issue, "state"),
    labels: JSON.stringify(labelsOf(issue)),
    assignees: JSON.stringify(assigneesOf(issue)),
    comments: Number(issue.comments ?? 0) || 0,
    author: str((issue.user ?? {}) as Obj, "login"),
    html_url: str(issue, "html_url"),
    gh_created_at: str(issue, "created_at"),
    gh_updated_at: str(issue, "updated_at"),
    parent_number: parent.parent,
    parent_known: parent.known,
    parent_repo: parent.parentRepo,
  };
}

export interface PrRow extends IssueRow {
  body: string | null;
  visibility: string | null;
  merged: number;
  draft: number;
  head_sha: string | null;
  head_ref: string | null;
  base_ref: string | null;
  head_repo: string | null;
  is_fork: number;
  merged_at: string | null;
  mergeable: string | null;
  source_provenance: string;
  /**
   * The version of the comments count, kept separate from the
   * snapshot version (gh_updated_at): the backfill sweep joins the
   * count from the issues-list object, whose updated_at is the
   * count's own version. Webhook payloads carry no separate field,
   * so buildPrRow falls back to the PR's updated_at — the count and
   * the snapshot then share one object and one version, as before.
   */
  comments_gh_updated_at: string | null;
}

/**
 * Determine repository visibility from a webhook payload.
 * Returns "public" | "private" | "internal" when determinable, else null.
 * Callers store body/summary text ONLY when visibility === "public".
 */
export function visibilityOf(payload: Obj): string | null {
  const repoObj = (payload.repository ?? {}) as Obj;
  const vis = str(repoObj, "visibility");
  if (vis === "public" || vis === "private" || vis === "internal") return vis;
  if (typeof repoObj.private === "boolean") return repoObj.private ? "private" : "public";
  return null;
}

/**
 * Determine whether a PR comes from a fork repository relative to `baseRepo`.
 * Note: a PR whose head repo equals `baseRepo` (even when `baseRepo` itself is
 * a fork repo like developing-today-forks/opencode) is a same-repo branch PR,
 * NOT a cross-repo fork PR. An omitted, deleted, or incomplete head repo
 * (`head.repo` absent/null or missing a non-empty `full_name`) is treated
 * conservatively as a fork (fail-closed).
 */
function isCrossRepoForkPr(_head: Obj, baseRepo: string, headRepo: string | null): number {
  if (headRepo === null || !headRepo.trim()) return 1;
  return headRepo.toLowerCase() !== baseRepo.toLowerCase() ? 1 : 0;
}

function mergeableText(pr: Obj): string | null {
  if (typeof pr.mergeable === "boolean") return pr.mergeable ? "true" : "false";
  return str(pr, "mergeable");
}

export function buildPrRow(
  payload: Obj,
  repo: string,
  bodyHash: string | null,
  sourceProvenance = "webhook:pull_request",
): PrRow {
  const pr = (payload.pull_request ?? {}) as Obj;
  const head = (pr.head ?? {}) as Obj;
  const headRepoObj = (head.repo ?? null) as Obj | null;
  const headRepo = headRepoObj ? str(headRepoObj, "full_name") : null;
  const base = buildIssueRow({ issue: pr }, repo, bodyHash);
  const visibility = visibilityOf(payload);
  const body = visibility === "public" ? str(pr, "body") : null;
  return {
    ...base,
    body,
    visibility,
    comments_gh_updated_at: str(pr, "comments_updated_at") ?? base.gh_updated_at,
    merged: pr.merged === true || typeof pr.merged_at === "string" ? 1 : 0,
    draft: pr.draft === true ? 1 : 0,
    head_sha: str(head, "sha"),
    head_ref: str(head, "ref"),
    base_ref: str((pr.base ?? {}) as Obj, "ref"),
    head_repo: headRepo,
    is_fork: isCrossRepoForkPr(head, repo, headRepo),
    merged_at: str(pr, "merged_at"),
    mergeable: mergeableText(pr),
    source_provenance: sourceProvenance,
  };
}

export interface CommentTouch {
  repo: string;
  number: number | null;
  isPr: boolean;
  comments: number;
  /** The carrying issue/PR object's updated_at: the count's version. */
  ghUpdatedAt: string | null;
  /** Set only when the comment carries the fleet agent-note marker. */
  agentNoteId: number | null;
  agentNoteUrl: string | null;
  /**
   * Set only on a `deleted` delivery whose comment was an agent note:
   * the pointer must never be assigned from a deletion, and a stored
   * pointer naming this comment is cleared (the sweep re-derives the
   * latest surviving note on its next pass).
   */
  deletedNoteId: number | null;
}

/** Agent notes carry the machine marker; the emoji header is the fallback. */
export function isAgentNote(body: string | null | undefined): boolean {
  if (!body) return false;
  return body.includes("<!-- agent-note:v1") || body.startsWith("🤖 **Agent note**");
}

export function buildCommentTouch(payload: Obj, repo: string): CommentTouch {
  const issue = (payload.issue ?? {}) as Obj;
  const comment = (payload.comment ?? {}) as Obj;
  const note = isAgentNote(str(comment, "body"));
  const deleted = payload.action === "deleted";
  return {
    repo,
    number: num(issue, "number"),
    isPr: !!issue.pull_request,
    comments: Number(issue.comments ?? 0) || 0,
    ghUpdatedAt: str(issue, "updated_at"),
    agentNoteId: note && !deleted ? num(comment, "id") : null,
    agentNoteUrl: note && !deleted ? str(comment, "html_url") : null,
    deletedNoteId: note && deleted ? num(comment, "id") : null,
  };
}

/** SHA-256 hex of the issue/PR body (change detection for the sweep). */
export async function bodyHashOf(obj: Obj): Promise<string | null> {
  const body = str(obj, "body");
  if (body === null) return null;
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(body));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

interface Stmt {
  sql: string;
  args?: TursoArg[];
}

function metaStamp(repo: string, event: string, at: string): Stmt {
  // Throttled to one write per repo per 60s (3,540 writes/2h measured
  // 2027-01-02): last_webhook_at is a staleness display, never a gate
  // (see header), so minute granularity loses nothing.
  return {
    sql: `INSERT INTO github_mirror_meta (repo, last_webhook_at, last_webhook_event, stale_after_seconds, source_provenance)
          VALUES (?, ?, ?, ?, ?)
          ON CONFLICT(repo) DO UPDATE SET last_webhook_at = excluded.last_webhook_at,
            last_webhook_event = excluded.last_webhook_event,
            stale_after_seconds = excluded.stale_after_seconds,
            source_provenance = excluded.source_provenance
          WHERE github_mirror_meta.last_webhook_at IS NULL
             OR strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_meta.last_webhook_at) IS NULL
             OR strftime('%Y-%m-%dT%H:%M:%fZ', github_mirror_meta.last_webhook_at)
                  <= strftime('%Y-%m-%dT%H:%M:%fZ', excluded.last_webhook_at, '-60 seconds')`,
    args: [tArg(repo), tArg(at), tArg(event), iArg(DEFAULT_META_STALE_AFTER_SECONDS), tArg(`webhook:${event}`)],
  };
}

/**
 * Staleness check matching IC-1 (`git.security.cab` contract):
 * stale when the newest observed timestamp (`last_sync_at`, `last_webhook_at`,
 * or `last_backfill_at`) is missing/unparseable or older than
 * `stale_after_seconds`.
 */
export function isMirrorMetaStale(
  meta: {
    last_webhook_at?: string | null;
    last_backfill_at?: string | null;
    last_sync_at?: string | null;
    stale_after_seconds?: number | null;
  },
  nowMs: number = Date.now(),
): boolean {
  const candidates = [meta.last_sync_at, meta.last_webhook_at, meta.last_backfill_at]
    .filter((v): v is string => typeof v === "string" && v.length > 0)
    .map((v) => Date.parse(v))
    .filter((ms) => Number.isFinite(ms));
  if (candidates.length === 0) return true;
  const newestMs = Math.max(...candidates);
  const staleAfter =
    typeof meta.stale_after_seconds === "number" &&
    Number.isFinite(meta.stale_after_seconds) &&
    meta.stale_after_seconds > 0
      ? meta.stale_after_seconds
      : DEFAULT_META_STALE_AFTER_SECONDS;
  return (nowMs - newestMs) / 1000 > staleAfter;
}

const MIRROR_TABLES = ["github_mirror_issues", "github_mirror_pull_requests"];

/**
 * Idempotent column migration for databases created before
 * comments_gh_updated_at, parent_number, or Epic #32234 PR/meta columns
 * existed: CREATE TABLE IF NOT EXISTS cannot add a column to an existing
 * table, so probe pragma_table_info and ALTER only when a column is absent.
 * A null probe (no COUNT row) means the table state is unreadable — skip
 * and let the writes surface any real error rather than guessing.
 */
// In-isolate memo (#37270): the probe ran on every webhook
// (3,036 calls/3h, 2027-01-02). Columns only appear via this
// migration or a deploy, so a steady-state probe is trusted for
// the TTL; a non-steady or unreadable probe is never memoized.
let columnsEnsuredUntil = 0;

/** Test seam: drop the column-ensure memo between cases. */
export function resetMirrorSchemaMemoForTests(): void {
  columnsEnsuredUntil = 0;
}

async function ensureMirrorColumns(q: Turso): Promise<void> {
  if (Date.now() < columnsEnsuredUntil) return;
  const alters: [string, string][] = [
    ...MIRROR_TABLES.map((t): [string, string] => [t, "comments_gh_updated_at TEXT"]),
    ["github_mirror_issues", "parent_number INTEGER"],
    ["github_mirror_pull_requests", "body TEXT"],
    ["github_mirror_pull_requests", "visibility TEXT"],
    ["github_mirror_pull_requests", "head_repo TEXT"],
    ["github_mirror_pull_requests", "is_fork INTEGER NOT NULL DEFAULT 0"],
    ["github_mirror_pull_requests", "merged_at TEXT"],
    ["github_mirror_pull_requests", "mergeable TEXT"],
    ["github_mirror_pull_requests", "source_provenance TEXT"],
    ["github_mirror_meta", "stale_after_seconds INTEGER NOT NULL DEFAULT 3600"],
    ["github_mirror_meta", "source_provenance TEXT"],
    ["github_mirror_meta", "last_sync_at TEXT"],
    ["github_mirror_meta", "last_generation_id TEXT"],
  ];
  const probeParts = alters.map(([table, colDef]) => {
    const colName = colDef.split(" ")[0];
    return `(SELECT COUNT(*) FROM pragma_table_info('${table}') WHERE name = '${colName}')`;
  });
  const present = await q.queryText(`SELECT ${probeParts.join("\n          + ")}`);
  // Steady state: all migrated columns present; null = unreadable probe.
  if (present === String(alters.length)) {
    columnsEnsuredUntil = Date.now() + 10 * 60 * 1000;
    return;
  }
  if (present === null) return;
  for (const [table, column] of alters) {
    try {
      await q.execute(`ALTER TABLE ${table} ADD COLUMN ${column}`);
    } catch (e) {
      // One table may already carry the column (mixed state); only a
      // duplicate-column error is ignorable here.
      if (!String(e).includes("duplicate column")) throw e;
    }
  }
  columnsEnsuredUntil = Date.now() + 10 * 60 * 1000;
}

/**
 * The tombstone rule (projector deletionBlocks, #6782, carried to
 * the mirror by Codex P2 on PR #8604): a deletion marker whose
 * version is at or after the incoming item's source version absorbs
 * the item. `markerVersion` is null when no marker row exists, and
 * the empty string when a marker row exists without a recorded
 * version — that marker still absorbs, because the deletion is a
 * fact even when its timestamp was not captured. An item whose own
 * version is unknown cannot prove it post-dates the deletion, so a
 * marker absorbs it too; only a strictly newer source version
 * passes.
 */
export function deletionBlocks(markerVersion: string | null, sourceUpdatedAt: string | null): boolean {
  if (markerVersion === null) return false;
  if (sourceUpdatedAt === null) return true;
  if (markerVersion === "") return true;
  return markerVersion >= sourceUpdatedAt;
}

/**
 * The tombstone guard: the SQL spelling of deletionBlocks, embedded
 * in every insertion path (the issue and PR snapshot upserts, the
 * comment seed, and the comment update). It binds, in order: repo,
 * number, source version, source version. Encoding the check in the
 * statement itself keeps it atomic with the write it guards — no
 * read-then-write window, and no extra pipeline round-trip.
 */
const TOMBSTONE_GUARD_SQL = `NOT EXISTS (
              SELECT 1 FROM github_mirror_tombstones m
              WHERE m.repo = ? AND m.number = ?
                AND (? IS NULL OR m.gh_updated_at IS NULL
                     OR m.gh_updated_at >= ?))`;

function cellText(row: TursoArg[], i: number): string | null {
  const c = row[i];
  return !c || c.type === "null" ? null : "value" in c ? String(c.value) : null;
}

/**
 * The stored mirror row as the history diff reads it (#14170 Q7),
 * plus the deletion marker for the item: tombstoneVersion is null
 * when no marker row exists, and "" when a marker exists without a
 * recorded version — deletionBlocks' three-state spelling.
 */
export interface StoredMirrorRow {
  bodyHash: string | null;
  comments: number;
  commentsGhUpdatedAt: string | null;
  ghUpdatedAt: string | null;
  /** Issues table only; always null for PR rows. */
  parentNumber: number | null;
  tombstoneVersion: string | null;
  /**
   * The stored label set as JSON text (#14170 Q5). Optional so the
   * Q7 callers that build a stored view by hand keep compiling;
   * absent or null reads as "labels not known" and yields no label
   * diff.
   */
  labels?: string | null;
}

/**
 * Read the stored row BEFORE an upsert lands (the upsert overwrites
 * exactly the values the history diff compares), in one pipeline
 * round-trip with the item's deletion marker. Callers ensure the
 * schema first: the read names parent_number, which pre-Q7
 * databases gain only via ensureMirrorColumns. A failed read fails
 * the event like any mirror read/write failure — only the history
 * WRITE is fail-open (writeHistoryFailOpen).
 */
export async function readStoredMirrorRow(
  q: Turso,
  isPr: boolean,
  repo: string,
  number: number,
): Promise<StoredMirrorRow | null> {
  const table = isPr ? "github_mirror_pull_requests" : "github_mirror_issues";
  const results = await q.batch([
    {
      sql: `SELECT body_hash, comments, comments_gh_updated_at, gh_updated_at,
              ${isPr ? "NULL" : "parent_number"}, labels
            FROM ${table} WHERE repo = ? AND number = ?`,
      args: [tArg(repo), iArg(number)],
    },
    {
      sql: `SELECT gh_updated_at FROM github_mirror_tombstones WHERE repo = ? AND number = ?`,
      args: [tArg(repo), iArg(number)],
    },
  ]);
  const row = results[0]?.response?.result?.rows?.[0];
  if (!row) return null;
  const tRow = results[1]?.response?.result?.rows?.[0];
  return {
    bodyHash: cellText(row, 0),
    comments: Number(cellText(row, 1) ?? 0) || 0,
    commentsGhUpdatedAt: cellText(row, 2),
    ghUpdatedAt: cellText(row, 3),
    parentNumber: cellText(row, 4) === null ? null : Number(cellText(row, 4)),
    tombstoneVersion: !tRow ? null : (cellText(tRow, 0) ?? ""),
    labels: cellText(row, 5),
  };
}

/**
 * The TS spelling of the upserts' version guard (cf. deletionBlocks,
 * the other dual-spelled rule): an incoming version applies when it
 * is unknown, the stored version is unknown, or it is at least the
 * stored version.
 */
function versionAccepts(incoming: string | null, stored: string | null): boolean {
  return incoming === null || stored === null || incoming >= stored;
}

/** The history kinds Q7 writes (design §8; the rest are reserved). */
export type HistoryKind =
  | "body_edited"
  | "comment_added"
  | "comment_removed"
  | "comment_count_changed"
  | "parent_changed";

export interface HistoryRow {
  repo: string;
  number: number;
  isPr: boolean;
  kind: HistoryKind;
  detail: Obj;
  /** Webhook sender login, or "backfill" for sweep-written rows. */
  actor: string | null;
  ghUpdatedAt: string | null;
}

export function historyInsertStmt(h: HistoryRow): Stmt {
  return {
    sql: `INSERT INTO github_issue_history
            (repo, number, is_pr, kind, detail, actor, gh_updated_at, mirrored_at)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
    args: [
      tArg(h.repo),
      iArg(h.number),
      iArg(h.isPr ? 1 : 0),
      tArg(h.kind),
      tArg(JSON.stringify(h.detail)),
      tArg(h.actor),
      tArg(h.ghUpdatedAt),
      tArg(queueNow()),
    ],
  };
}

/**
 * The history rows a snapshot upsert implies, or none when the
 * upsert itself would be refused (tombstone-blocked or version-
 * stale): history never records a change that did not land. The
 * count follows its own version guard, exactly as the upsert's
 * CASE does — an accepted snapshot can still leave the count (and
 * its history) untouched. The parent moves only when the incoming
 * object states one (parent_known).
 */
export function snapshotHistory(
  stored: StoredMirrorRow,
  row: IssueRow,
  countVersion: string | null,
  isPr: boolean,
  actor: string | null,
): HistoryRow[] {
  const number = row.number;
  if (number === null) return [];
  if (deletionBlocks(stored.tombstoneVersion, row.gh_updated_at)) return [];
  if (!versionAccepts(row.gh_updated_at, stored.ghUpdatedAt)) return [];
  const base = { repo: row.repo, number, isPr, actor, ghUpdatedAt: row.gh_updated_at };
  const out: HistoryRow[] = [];
  // Hashes only, never bodies (design §8.1); a first observed hash
  // (stored null) is the row's defined start, not an edit.
  if (stored.bodyHash !== null && row.body_hash !== null && stored.bodyHash !== row.body_hash) {
    out.push({ ...base, kind: "body_edited", detail: { old_hash: stored.bodyHash, new_hash: row.body_hash } });
  }
  if (versionAccepts(countVersion, stored.commentsGhUpdatedAt) && stored.comments !== row.comments) {
    out.push({ ...base, kind: "comment_count_changed", detail: { from: stored.comments, to: row.comments } });
  }
  if (!isPr && row.parent_known && stored.parentNumber !== row.parent_number) {
    const detail: Obj = { from: stored.parentNumber, to: row.parent_number };
    if (row.parent_number !== null && row.parent_repo !== null) detail.parent_repo = row.parent_repo;
    out.push({ ...base, kind: "parent_changed", detail });
  }
  return out;
}

/**
 * The history row an issue_comment delivery implies. Counts only
 * (design §8.2): the direction kinds are used because the delivery
 * itself names the direction; any other action that moves the
 * count is comment_count_changed. A delivery that also moves the
 * agent-note pointer carries the note id in the same row's detail
 * (pointer moves always coincide with count moves: a new note is
 * +1, a deleted note is −1).
 */
export function commentHistory(
  stored: StoredMirrorRow,
  touch: CommentTouch,
  action: string | null,
  actor: string | null,
): HistoryRow[] {
  const number = touch.number;
  if (number === null) return [];
  if (deletionBlocks(stored.tombstoneVersion, touch.ghUpdatedAt)) return [];
  if (!versionAccepts(touch.ghUpdatedAt, stored.commentsGhUpdatedAt)) return [];
  if (stored.comments === touch.comments) return [];
  const kind: HistoryKind =
    action === "created" ? "comment_added" : action === "deleted" ? "comment_removed" : "comment_count_changed";
  const detail: Obj = { from: stored.comments, to: touch.comments };
  const noteId = touch.agentNoteId ?? touch.deletedNoteId;
  if (noteId !== null) detail.agent_note_id = noteId;
  return [{ repo: touch.repo, number, isPr: touch.isPr, kind, detail, actor, ghUpdatedAt: touch.ghUpdatedAt }];
}

/** One github_label_history row (#14170 Q5, design §7.2). */
export interface LabelHistoryRow {
  repo: string;
  number: number;
  isPr: boolean;
  /** Names added by this change, sorted. */
  added: string[];
  /** Names removed by this change, sorted. */
  removed: string[];
  /** The full set after the change, sorted (the mirror's own shape). */
  labelSet: string[];
  /** Webhook action (labeled | unlabeled | opened | edited | …) or "backfill". */
  action: string;
  /** Webhook sender login, or "backfill" for sweep-written rows. */
  actor: string | null;
  ghUpdatedAt: string | null;
}

/** Parse a stored label set; null when absent or not a JSON array of names. */
export function parseLabelSet(json: string | null | undefined): string[] | null {
  if (json === null || json === undefined) return null;
  try {
    const v: unknown = JSON.parse(json);
    if (!Array.isArray(v) || !v.every((n) => typeof n === "string")) return null;
    return [...(v as string[])].sort();
  } catch {
    return null;
  }
}

/** The exact added / removed names between two label sets, each sorted. */
export function labelDiff(before: string[], after: string[]): { added: string[]; removed: string[] } {
  const b = new Set(before);
  const a = new Set(after);
  return {
    added: [...a].filter((n) => !b.has(n)).sort(),
    removed: [...b].filter((n) => !a.has(n)).sort(),
  };
}

export function labelHistoryInsertStmt(h: LabelHistoryRow): Stmt {
  return {
    sql: `INSERT INTO github_label_history
            (repo, number, is_pr, added, removed, label_set, action, actor, gh_updated_at, mirrored_at)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    args: [
      tArg(h.repo),
      iArg(h.number),
      iArg(h.isPr ? 1 : 0),
      tArg(JSON.stringify(h.added)),
      tArg(JSON.stringify(h.removed)),
      tArg(JSON.stringify(h.labelSet)),
      tArg(h.action),
      tArg(h.actor),
      tArg(h.ghUpdatedAt),
      tArg(queueNow()),
    ],
  };
}

/**
 * Whether the stored row's labels were ever observed: a row the
 * comment or sub_issues paths seeded minimal carries the column
 * default '[]' and no snapshot version, so its set is unknown, not
 * empty — diffing against it would record a fictional "added".
 */
export function storedLabelsObserved(stored: StoredMirrorRow): boolean {
  return stored.ghUpdatedAt !== null && parseLabelSet(stored.labels) !== null;
}

/**
 * The label-history row a snapshot upsert implies (#14170 Q5), or
 * none when the upsert itself would be refused (tombstone-blocked
 * or version-stale) or the set did not move. Labels ride the
 * snapshot version (gh_updated_at), so the same acceptance rules
 * as snapshotHistory apply. For labeled / unlabeled deliveries the
 * stored→incoming diff is the payload-named change whenever the
 * delivery is accepted in order; out-of-order deliveries degrade
 * to "as observed", like all mirror history.
 */
export function snapshotLabelHistory(
  stored: StoredMirrorRow,
  row: IssueRow,
  isPr: boolean,
  action: string | null,
  actor: string | null,
): LabelHistoryRow[] {
  const number = row.number;
  if (number === null) return [];
  if (!storedLabelsObserved(stored)) return [];
  if (deletionBlocks(stored.tombstoneVersion, row.gh_updated_at)) return [];
  if (!versionAccepts(row.gh_updated_at, stored.ghUpdatedAt)) return [];
  const before = parseLabelSet(stored.labels) ?? [];
  const after = parseLabelSet(row.labels) ?? [];
  const { added, removed } = labelDiff(before, after);
  if (added.length === 0 && removed.length === 0) return [];
  return [
    {
      repo: row.repo,
      number,
      isPr,
      added,
      removed,
      labelSet: after,
      action: action ?? "snapshot",
      actor,
      ghUpdatedAt: row.gh_updated_at,
    },
  ];
}

/**
 * The label-history START row (#14170 Q5): the item's current
 * mirror set as `added`, removed = [], written only when the
 * mirror row exists with an observed snapshot (gh_updated_at set)
 * AND the item has no label history yet. Read from the mirror row
 * itself, so a first-sight upsert the tombstone guard refused
 * writes nothing (no row to read), and a redelivery writes no
 * second start. With number = null it seeds every unseeded,
 * observed row of the repo in one statement — the sweep's form.
 */
export function labelStartStmt(
  repo: string,
  number: number | null,
  isPr: boolean,
  action: string,
  actor: string | null,
): Stmt {
  const table = isPr ? "github_mirror_pull_requests" : "github_mirror_issues";
  const one = number !== null;
  return {
    sql: `INSERT INTO github_label_history
            (repo, number, is_pr, added, removed, label_set, action, actor, gh_updated_at, mirrored_at)
          SELECT m.repo, m.number, ?, m.labels, '[]', m.labels, ?, ?, m.gh_updated_at, ?
          FROM ${table} m
          WHERE m.repo = ?${one ? " AND m.number = ?" : ""}
            AND m.gh_updated_at IS NOT NULL
            AND NOT EXISTS (
              SELECT 1 FROM github_label_history h
              WHERE h.repo = m.repo AND h.number = m.number AND h.is_pr = ?)`,
    args: [
      iArg(isPr ? 1 : 0),
      tArg(action),
      tArg(actor),
      tArg(queueNow()),
      tArg(repo),
      ...(one ? [iArg(number)] : []),
      iArg(isPr ? 1 : 0),
    ],
  };
}

/**
 * The label-history statements one snapshot event writes: the diff
 * row when the stored set was observed, else the start row (first
 * sight, a minimal seed, or a row from before Q5). Both are written
 * after the mirror batch lands, fail-open.
 */
export function labelHistoryStmts(
  stored: StoredMirrorRow | null,
  row: IssueRow,
  isPr: boolean,
  action: string | null,
  actor: string | null,
): Stmt[] {
  if (row.number === null) return [];
  if (stored && storedLabelsObserved(stored)) {
    return snapshotLabelHistory(stored, row, isPr, action, actor).map(labelHistoryInsertStmt);
  }
  return [labelStartStmt(row.repo, row.number, isPr, action ?? "snapshot", actor)];
}

/**
 * Write history rows FAIL-OPEN (design §10.3): their own batch,
 * after the mirror batch has landed, inside a catch. The mirror
 * never gates work and neither does its history — a killed history
 * write is logged and dropped, and the backfill sweep's diff rows
 * are the repair path.
 */
export async function writeHistoryFailOpen(env: SinkEnv, rows: HistoryRow[], labelStmts: Stmt[] = []): Promise<void> {
  const n = rows.length + labelStmts.length;
  if (n === 0) return;
  try {
    const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
    await q.batch([...MIRROR_DDL.map((sql) => ({ sql })), ...rows.map(historyInsertStmt), ...labelStmts]);
  } catch (e) {
    console.error(`github mirror: history write failed open (${n} row(s) dropped): ${String(e)}`);
  }
}

/** The webhook sender login, when the payload carries one. */
function senderOf(payload: Obj): string | null {
  return str((payload.sender ?? {}) as Obj, "login");
}

async function mirrorBatch(env: SinkEnv, event: string, repo: string, stmts: Stmt[]): Promise<void> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const at = queueNow();
  await q.batch(MIRROR_DDL.map((sql) => ({ sql })));
  await ensureMirrorColumns(q);
  await q.batch([...stmts, metaStamp(repo, event, at)]);
}

/**
 * The Q7 event flow shared by the webhook paths that record
 * history: ensure the schema, read the stored row, let the caller
 * plan the mirror statements and the history rows from it (the
 * sub_issues path's statement choice itself depends on the stored
 * row), land the mirror batch, then write the history fail-open.
 * Same pipeline shape as mirrorBatch plus the one read — the DDL
 * batch and the column probe are shared, not repeated.
 */
async function mirrorEvent(
  env: SinkEnv,
  event: string,
  repo: string,
  isPr: boolean,
  number: number | null,
  plan: (stored: StoredMirrorRow | null) => { stmts: Stmt[]; history: HistoryRow[]; labelHistory?: Stmt[] },
): Promise<void> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  const at = queueNow();
  await q.batch(MIRROR_DDL.map((sql) => ({ sql })));
  await ensureMirrorColumns(q);
  const stored = number !== null ? await readStoredMirrorRow(q, isPr, repo, number) : null;
  const { stmts, history, labelHistory } = plan(stored);
  await q.batch([...stmts, metaStamp(repo, event, at)]);
  await writeHistoryFailOpen(env, history, labelHistory ?? []);
}

/**
 * Sweep support (#8580 remainder, task 16834): the backfill/repair
 * sweep (scripts/backfill.ts) reconciles the mirror from the GitHub
 * API. It reuses the same statement builders as the webhook paths —
 * one definition of every guard — but writes WITHOUT the webhook
 * meta stamp: last_webhook_at must keep meaning "a webhook landed",
 * so the sweep stamps only last_backfill_at, once per repo per run.
 */

/** Ensure the mirror schema without stamping any meta row. */
export async function ensureMirrorSchema(env: SinkEnv): Promise<void> {
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.batch(MIRROR_DDL.map((sql) => ({ sql })));
  await ensureMirrorColumns(q);
}

/** Run sweep statements (no meta stamp; see backfillStampStmt). */
export async function mirrorSweepBatch(env: SinkEnv, stmts: Stmt[]): Promise<void> {
  if (stmts.length === 0) return;
  const q = new Turso(env.TURSO_QUEUE_URL, env.TURSO_QUEUE_TOKEN);
  await q.batch(stmts);
}

/** The sweep's meta stamp: last_backfill_at only, never the webhook fields. */
export function backfillStampStmt(repo: string, at: string): Stmt {
  return {
    sql: `INSERT INTO github_mirror_meta (repo, last_backfill_at)
          VALUES (?, ?)
          ON CONFLICT(repo) DO UPDATE SET last_backfill_at = excluded.last_backfill_at`,
    args: [tArg(repo), tArg(at)],
  };
}

/**
 * Remove an item the sweep found missing on GitHub: tombstone first
 * (a version-less marker absorbs every later insertion — GitHub never
 * reuses a number, so no genuine snapshot can post-date it), then the
 * row deletes in both tables (numbers share one namespace per repo).
 */
export function tombstoneDeleteStmts(repo: string, number: number): Stmt[] {
  return [
    {
      sql: `INSERT INTO github_mirror_tombstones (repo, number, gh_updated_at, mirrored_at)
            VALUES (?, ?, NULL, ?)
            ON CONFLICT(repo, number) DO UPDATE SET
              gh_updated_at = excluded.gh_updated_at,
              mirrored_at = excluded.mirrored_at`,
      args: [tArg(repo), iArg(number), tArg(queueNow())],
    },
    {
      sql: "DELETE FROM github_mirror_issues WHERE repo = ? AND number = ?",
      args: [tArg(repo), iArg(number)],
    },
    {
      sql: "DELETE FROM github_mirror_pull_requests WHERE repo = ? AND number = ?",
      args: [tArg(repo), iArg(number)],
    },
  ];
}

/**
 * Clear a stored agent-note pointer the sweep proved stale — the
 * pointed-at comment was deleted, or edited so it is no longer an
 * agent note. The clear is CONDITIONAL on the pointer still naming
 * the inspected comment: a webhook may have installed a newer note
 * after the sweep listed comments, and stale sweep work must never
 * erase it. When the comment is gone (not merely edited), its
 * deletion is also recorded in github_mirror_deleted_notes, so a
 * delayed created/edited delivery of that comment cannot resurrect
 * the pointer through the comment path's empty-pointer branch.
 */
/**
 * Sweep-only repair: set a row's comments count + version directly.
 * The version guard on the upserts is the right rule for webhooks,
 * but it cannot repair a count that a previous sweep wrote with a
 * WRONG count under a NEWER version stamp (the 2026-11-14 truncated
 * list run stamped pulls-list versions onto zeroed counts). The
 * write is conditional on the stored comments version still being
 * the exact stamp the sweep diffed against (guardVersion): if a
 * webhook has updated the row since, its version differs and this
 * statement is a no-op — a repair never overwrites a newer webhook
 * count with an older API count. The sweep re-reads the API count
 * immediately before repairing, so the value written is current.
 * Never used by a webhook path.
 */
export function forceCommentsStmt(
  repo: string,
  number: number,
  isPr: boolean,
  comments: number,
  commentsGhUpdatedAt: string | null,
  guardVersion: string | null,
): Stmt {
  const table = isPr ? "github_mirror_pull_requests" : "github_mirror_issues";
  return {
    sql: `UPDATE ${table} SET comments = ?, comments_gh_updated_at = ?, mirrored_at = ?
          WHERE repo = ? AND number = ? AND comments_gh_updated_at IS ?`,
    args: [iArg(comments), tArg(commentsGhUpdatedAt), tArg(queueNow()), tArg(repo), iArg(number), tArg(guardVersion)],
  };
}

export function clearAgentNotePointerStmts(
  repo: string,
  number: number,
  isPr: boolean,
  noteId: number,
  recordDeletion: boolean,
): Stmt[] {
  const table = isPr ? "github_mirror_pull_requests" : "github_mirror_issues";
  return [
    ...(recordDeletion
      ? [
          {
            sql: `INSERT INTO github_mirror_deleted_notes
                    (repo, number, comment_id, mirrored_at)
                  VALUES (?, ?, ?, ?)
                  ON CONFLICT(repo, number, comment_id) DO NOTHING`,
            args: [tArg(repo), iArg(number), iArg(noteId), tArg(queueNow())],
          },
        ]
      : []),
    {
      sql: `UPDATE ${table} SET latest_agent_note_id = NULL,
              latest_agent_note_url = NULL, mirrored_at = ?
            WHERE repo = ? AND number = ? AND latest_agent_note_id = ?`,
      args: [tArg(queueNow()), tArg(repo), iArg(number), iArg(noteId)],
    },
  ];
}

/** The issue snapshot upsert as a statement (shared by the webhook path and the sweep). */
export function issueUpsertStmt(row: IssueRow): Stmt {
  return {
    sql: `INSERT INTO github_mirror_issues (repo, number, title, body_hash, state,
            labels, assignees, comments, comments_gh_updated_at, author,
            html_url, gh_created_at, gh_updated_at, parent_number, mirrored_at)
          SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
          WHERE ${TOMBSTONE_GUARD_SQL}
          ON CONFLICT(repo, number) DO UPDATE SET
            title = excluded.title, body_hash = excluded.body_hash,
            state = excluded.state, labels = excluded.labels,
            assignees = excluded.assignees,
            parent_number = CASE WHEN ? = 1 THEN ?
              ELSE github_mirror_issues.parent_number END,
            comments = CASE
              WHEN excluded.gh_updated_at IS NULL
                   OR github_mirror_issues.comments_gh_updated_at IS NULL
                   OR excluded.gh_updated_at >= github_mirror_issues.comments_gh_updated_at
              THEN excluded.comments ELSE github_mirror_issues.comments END,
            comments_gh_updated_at = CASE
              WHEN excluded.gh_updated_at IS NULL
                   OR github_mirror_issues.comments_gh_updated_at IS NULL
                   OR excluded.gh_updated_at >= github_mirror_issues.comments_gh_updated_at
              THEN COALESCE(excluded.gh_updated_at, github_mirror_issues.comments_gh_updated_at)
              ELSE github_mirror_issues.comments_gh_updated_at END,
            author = excluded.author, html_url = excluded.html_url,
            gh_created_at = excluded.gh_created_at,
            gh_updated_at = excluded.gh_updated_at,
            mirrored_at = excluded.mirrored_at
          WHERE excluded.gh_updated_at IS NULL
             OR github_mirror_issues.gh_updated_at IS NULL
             OR excluded.gh_updated_at >= github_mirror_issues.gh_updated_at`,
    args: [
      tArg(row.repo),
      iArg(row.number),
      tArg(row.title),
      tArg(row.body_hash),
      tArg(row.state),
      tArg(row.labels),
      tArg(row.assignees),
      iArg(row.comments),
      tArg(row.gh_updated_at),
      tArg(row.author),
      tArg(row.html_url),
      tArg(row.gh_created_at),
      tArg(row.gh_updated_at),
      iArg(row.parent_number),
      tArg(queueNow()),
      tArg(row.repo),
      iArg(row.number),
      tArg(row.gh_updated_at),
      tArg(row.gh_updated_at),
      // The parent CASE binds: an object that does not state a
      // parent (parent_known = 0) keeps the stored projection.
      iArg(row.parent_known ? 1 : 0),
      iArg(row.parent_number),
    ],
  };
}

/** Upsert the issue mirror row from an `issues` webhook payload. */
export async function mirrorIssueEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  if (payload.action === "deleted") {
    const issue = (payload.issue ?? {}) as Obj;
    // Order is the fix (Codex P2, PR #8604, two rounds): the
    // tombstone is written BEFORE the row is deleted. Turso.batch
    // is a sequence of separate executes, not a transaction, so a
    // DELETE-then-marker order leaves a window in which a delayed
    // pre-deletion delivery can insert after the DELETE but before
    // the marker exists — and the later marker then leaves that
    // resurrected row in place forever. Marker first closes the
    // window: once the marker lands, every insertion path is
    // guard-blocked (TOMBSTONE_GUARD_SQL), and the DELETE that
    // follows removes any row inserted before the marker landed.
    await mirrorBatch(env, "issues", repo, [
      {
        // The tombstone: evidence of the deletion, carrying the
        // deleted issue's version, so a delayed pre-deletion
        // delivery cannot resurrect the row (Codex P2, PR #8604).
        // A later deletion of a recreated issue refreshes it.
        sql: `INSERT INTO github_mirror_tombstones (repo, number, gh_updated_at, mirrored_at)
              VALUES (?, ?, ?, ?)
              ON CONFLICT(repo, number) DO UPDATE SET
                gh_updated_at = excluded.gh_updated_at,
                mirrored_at = excluded.mirrored_at`,
        args: [tArg(repo), iArg(num(issue, "number")), tArg(str(issue, "updated_at")), tArg(queueNow())],
      },
      {
        sql: "DELETE FROM github_mirror_issues WHERE repo = ? AND number = ?",
        args: [tArg(repo), iArg(num(issue, "number"))],
      },
    ]);
    return;
  }
  const row = buildIssueRow(payload, repo, await bodyHashOf((payload.issue ?? {}) as Obj));
  // Q7 history: the diff is computed from the stored row read
  // inside mirrorEvent, before the upsert overwrites the compared
  // values; the history write is fail-open (mirrorEvent).
  await mirrorEvent(env, "issues", repo, false, row.number, (stored) => ({
    stmts: [issueUpsertStmt(row)],
    history: stored ? snapshotHistory(stored, row, row.gh_updated_at, false, senderOf(payload)) : [],
    // Q5 label history: the diff row, or the item's start row.
    labelHistory: labelHistoryStmts(stored, row, false, str(payload, "action"), senderOf(payload)),
  }));
}
/** The PR snapshot upsert as a statement (shared by the webhook path and the sweep). */
export function prUpsertStmt(row: PrRow): Stmt {
  return {
    sql: `INSERT INTO github_mirror_pull_requests (repo, number, title, body_hash,
            state, merged, draft, head_sha, head_ref, base_ref, labels,
            assignees, comments, comments_gh_updated_at, author, html_url,
            gh_created_at, gh_updated_at, mirrored_at,
            head_repo, is_fork, merged_at, mergeable, source_provenance,
            body, visibility)
          SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
          WHERE ${TOMBSTONE_GUARD_SQL}
          ON CONFLICT(repo, number) DO UPDATE SET
            title = excluded.title, body = excluded.body, body_hash = excluded.body_hash,
            state = excluded.state, visibility = excluded.visibility, merged = excluded.merged,
            draft = excluded.draft, head_sha = excluded.head_sha,
            head_ref = excluded.head_ref, base_ref = excluded.base_ref,
            head_repo = excluded.head_repo, is_fork = excluded.is_fork,
            merged_at = excluded.merged_at, mergeable = excluded.mergeable,
            source_provenance = excluded.source_provenance,
            labels = excluded.labels, assignees = excluded.assignees,
            comments = CASE
              WHEN excluded.comments_gh_updated_at IS NULL
                   OR github_mirror_pull_requests.comments_gh_updated_at IS NULL
                   OR excluded.comments_gh_updated_at >= github_mirror_pull_requests.comments_gh_updated_at
              THEN excluded.comments ELSE github_mirror_pull_requests.comments END,
            comments_gh_updated_at = CASE
              WHEN excluded.comments_gh_updated_at IS NULL
                   OR github_mirror_pull_requests.comments_gh_updated_at IS NULL
                   OR excluded.comments_gh_updated_at >= github_mirror_pull_requests.comments_gh_updated_at
              THEN COALESCE(excluded.comments_gh_updated_at, github_mirror_pull_requests.comments_gh_updated_at)
              ELSE github_mirror_pull_requests.comments_gh_updated_at END,
            author = excluded.author,
            html_url = excluded.html_url,
            gh_created_at = excluded.gh_created_at,
            gh_updated_at = excluded.gh_updated_at,
            mirrored_at = excluded.mirrored_at
          WHERE excluded.gh_updated_at IS NULL
             OR github_mirror_pull_requests.gh_updated_at IS NULL
             OR excluded.gh_updated_at >= github_mirror_pull_requests.gh_updated_at`,
    args: [
      tArg(row.repo),
      iArg(row.number),
      tArg(row.title),
      tArg(row.body_hash),
      tArg(row.state),
      iArg(row.merged),
      iArg(row.draft),
      tArg(row.head_sha),
      tArg(row.head_ref),
      tArg(row.base_ref),
      tArg(row.labels),
      tArg(row.assignees),
      iArg(row.comments),
      tArg(row.comments_gh_updated_at),
      tArg(row.author),
      tArg(row.html_url),
      tArg(row.gh_created_at),
      tArg(row.gh_updated_at),
      tArg(queueNow()),
      tArg(row.head_repo),
      iArg(row.is_fork),
      tArg(row.merged_at),
      tArg(row.mergeable),
      tArg(row.source_provenance),
      tArg(row.body),
      tArg(row.visibility),
      tArg(row.repo),
      iArg(row.number),
      tArg(row.gh_updated_at),
      tArg(row.gh_updated_at),
    ],
  };
}

/** Upsert the PR mirror row from a `pull_request` webhook payload. */
export async function mirrorPrEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const row = buildPrRow(payload, repo, await bodyHashOf((payload.pull_request ?? {}) as Obj));
  const dirtyRefs: string[] = [];
  if (row.number !== null) dirtyRefs.push(`refs/pull/${row.number}/head`);
  if (row.head_ref && !row.is_fork) dirtyRefs.push(`refs/heads/${row.head_ref}`);
  const syncStmt = enqueueRehostSyncStmt({
    repo,
    dirtyRefs,
    sourceProvenance: `webhook:pull_request:${String(payload.action ?? "")}`,
  });
  // Q7 history, as in mirrorIssueEvent; a PR's count version is its
  // own comments_gh_updated_at, and PRs carry no parent projection.
  await mirrorEvent(env, "pull_request", repo, true, row.number, (stored) => ({
    stmts: [prUpsertStmt(row), syncStmt],
    history: stored ? snapshotHistory(stored, row, row.comments_gh_updated_at, true, senderOf(payload)) : [],
    labelHistory: labelHistoryStmts(stored, row, true, str(payload, "action"), senderOf(payload)),
  }));
}
/**
 * Apply an `issue_comment` payload: refresh the comments count and, when
 * the comment is an agent note, the latest-agent-note pointer — replaced
 * only when the incoming note is at least as new as the stored one
 * (comment ids are creation order), so a delayed or redelivered older
 * note never overwrites the pointer to a newer note. The comments
 * count is versioned separately (the carrying object's updated_at
 * against the stored comments_gh_updated_at — the snapshot version
 * gh_updated_at is never read or moved here), so a delayed delivery
 * cannot regress a newer count and a comment landing before a delayed
 * older snapshot cannot make that snapshot look stale. Only the
 * comment fields move — title/state stay with the issues/PR events and
 * the backfill sweep. A row the mirror has never seen is seeded minimal
 * (the sweep fills the rest).
 */
/** The comment-touch statements as a list (shared by the webhook path and the sweep). */
export function commentTouchStmts(touch: CommentTouch): Stmt[] {
  const table = touch.isPr ? "github_mirror_pull_requests" : "github_mirror_issues";
  return [
    {
      sql: `INSERT INTO ${table} (repo, number, mirrored_at) SELECT ?, ?, ?
          WHERE ${TOMBSTONE_GUARD_SQL}
          ON CONFLICT(repo, number) DO NOTHING`,
      args: [
        tArg(touch.repo),
        iArg(touch.number),
        tArg(queueNow()),
        tArg(touch.repo),
        iArg(touch.number),
        tArg(touch.ghUpdatedAt),
        tArg(touch.ghUpdatedAt),
      ],
    },
    {
      sql: `UPDATE ${table} SET
            comments = CASE
              WHEN ? IS NULL OR comments_gh_updated_at IS NULL
                   OR ? >= comments_gh_updated_at
              THEN ? ELSE comments END,
            comments_gh_updated_at = CASE
              WHEN ? IS NULL OR comments_gh_updated_at IS NULL
                   OR ? >= comments_gh_updated_at
              THEN COALESCE(?, comments_gh_updated_at)
              ELSE comments_gh_updated_at END,
            mirrored_at = ?,
            latest_agent_note_id = CASE
              WHEN ? IS NOT NULL
               AND NOT EXISTS (
                     SELECT 1 FROM github_mirror_deleted_notes d
                     WHERE d.repo = ? AND d.number = ? AND d.comment_id = ?)
               AND (latest_agent_note_id IS NULL
                    OR ? >= latest_agent_note_id)
              THEN ? ELSE latest_agent_note_id END,
            latest_agent_note_url = CASE
              WHEN ? IS NOT NULL
               AND NOT EXISTS (
                     SELECT 1 FROM github_mirror_deleted_notes d
                     WHERE d.repo = ? AND d.number = ? AND d.comment_id = ?)
               AND (latest_agent_note_id IS NULL
                    OR ? >= latest_agent_note_id)
              THEN ? ELSE latest_agent_note_url END
          WHERE repo = ? AND number = ? AND ${TOMBSTONE_GUARD_SQL}`,
      args: [
        tArg(touch.ghUpdatedAt),
        tArg(touch.ghUpdatedAt),
        iArg(touch.comments),
        tArg(touch.ghUpdatedAt),
        tArg(touch.ghUpdatedAt),
        tArg(touch.ghUpdatedAt),
        tArg(queueNow()),
        iArg(touch.agentNoteId),
        tArg(touch.repo),
        iArg(touch.number),
        iArg(touch.agentNoteId),
        iArg(touch.agentNoteId),
        iArg(touch.agentNoteId),
        iArg(touch.agentNoteId),
        tArg(touch.repo),
        iArg(touch.number),
        iArg(touch.agentNoteId),
        iArg(touch.agentNoteId),
        tArg(touch.agentNoteUrl),
        tArg(touch.repo),
        iArg(touch.number),
        tArg(touch.repo),
        iArg(touch.number),
        tArg(touch.ghUpdatedAt),
        tArg(touch.ghUpdatedAt),
      ],
    },
    // A deleted agent note never becomes the pointer (above), and a
    // stored pointer naming the deleted comment is cleared here.
    ...(touch.deletedNoteId !== null
      ? [
          {
            // Record the deletion itself: a delayed created/edited
            // redelivery of this comment must not resurrect the
            // pointer through the empty-pointer branch (Codex P2).
            sql: `INSERT INTO github_mirror_deleted_notes
                  (repo, number, comment_id, mirrored_at)
                VALUES (?, ?, ?, ?)
                ON CONFLICT(repo, number, comment_id) DO NOTHING`,
            args: [tArg(touch.repo), iArg(touch.number), iArg(touch.deletedNoteId), tArg(queueNow())],
          },
          {
            sql: `UPDATE ${table} SET latest_agent_note_id = NULL,
                  latest_agent_note_url = NULL, mirrored_at = ?
                WHERE repo = ? AND number = ? AND latest_agent_note_id = ?`,
            args: [tArg(queueNow()), tArg(touch.repo), iArg(touch.number), iArg(touch.deletedNoteId)],
          },
        ]
      : []),
  ];
}

export async function mirrorCommentEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const touch = buildCommentTouch(payload, repo);
  const prComment = touch.isPr ? buildPrCommentRow(payload, repo, "issue") : null;
  const isDeleted = payload.action === "deleted";
  // Q7 history, as in mirrorIssueEvent: the count delta is diffed
  // against the stored row before the touch lands. A row the mirror
  // has never seen is seeded by the touch — a first sight, no row.
  await mirrorEvent(env, "issue_comment", repo, touch.isPr, touch.number, (stored) => ({
    stmts: [
      ...commentTouchStmts(touch),
      ...(prComment && prComment.pr_number !== null && prComment.comment_id !== null
        ? isDeleted
          ? prCommentDeleteStmts(
              repo,
              prComment.pr_number,
              prComment.comment_id,
              "issue",
              prComment.gh_updated_at ?? queueNow(),
            )
          : [prCommentUpsertStmt(prComment)]
        : []),
    ],
    history: stored ? commentHistory(stored, touch, str(payload, "action"), senderOf(payload)) : [],
  }));
}

/**
 * Apply a `sub_issues` webhook delivery (#14170 Q7): the payload
 * names both ends of the link — sub_issue is the child, parent_issue
 * the parent — so the child's parent_number projection moves
 * directly, without waiting for a snapshot or the sweep. (Ordinary
 * issues snapshots also refresh the projection, via parent_issue_url
 * in the issue object.) Actions parent_issue_added / sub_issue_added
 * set the parent; parent_issue_removed / sub_issue_removed clear it;
 * anything else (a reprioritization changes order, not parentage) is
 * ignored beyond the meta stamp. The projection write is a normal
 * mirror write (fatal on failure, like every mirror write); the
 * parent_changed history row is fail-open like all history. A child
 * the mirror has never seen is seeded minimal with its parent — a
 * first sight, so no history row.
 */
export async function mirrorSubIssueEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const action = str(payload, "action");
  const child = (payload.sub_issue ?? {}) as Obj;
  const parent = (payload.parent_issue ?? {}) as Obj;
  const childNumber = num(child, "number");
  const added = action === "parent_issue_added" || action === "sub_issue_added";
  const removed = action === "parent_issue_removed" || action === "sub_issue_removed";
  if (childNumber === null || (!added && !removed)) {
    await mirrorBatch(env, "sub_issues", repo, []);
    return;
  }
  const newParent = added ? num(parent, "number") : null;
  const childVersion = str(child, "updated_at");
  const at = queueNow();
  await mirrorEvent(env, "sub_issues", repo, false, childNumber, (stored) => {
    if (stored === null) {
      // First sight: seed the row minimal with its parent (the
      // sweep fills the rest); the tombstone guard absorbs seeds
      // for deleted issues. No history row — a first sight is a
      // defined start, not a change.
      return {
        stmts: [
          {
            sql: `INSERT INTO github_mirror_issues (repo, number, parent_number, mirrored_at)
                  SELECT ?, ?, ?, ?
                  WHERE ${TOMBSTONE_GUARD_SQL}
                  ON CONFLICT(repo, number) DO NOTHING`,
            args: [
              tArg(repo),
              iArg(childNumber),
              iArg(newParent),
              tArg(at),
              tArg(repo),
              iArg(childNumber),
              tArg(childVersion),
              tArg(childVersion),
            ],
          },
        ],
        history: [],
      };
    }
    return {
      stmts: [
        {
          sql: `UPDATE github_mirror_issues SET parent_number = ?, mirrored_at = ?
                WHERE repo = ? AND number = ? AND parent_number IS NOT ?
                  AND ${TOMBSTONE_GUARD_SQL}`,
          args: [
            iArg(newParent),
            tArg(at),
            tArg(repo),
            iArg(childNumber),
            iArg(newParent),
            tArg(repo),
            iArg(childNumber),
            tArg(childVersion),
            tArg(childVersion),
          ],
        },
      ],
      history:
        stored.parentNumber !== newParent && !deletionBlocks(stored.tombstoneVersion, childVersion)
          ? [
              {
                repo,
                number: childNumber,
                isPr: false,
                kind: "parent_changed" as const,
                detail: { from: stored.parentNumber, to: newParent },
                actor: senderOf(payload),
                ghUpdatedAt: childVersion,
              },
            ]
          : [],
    };
  });
}

// =========================================================================
// PR Metadata Replication (#32402, #32234): comments, reviews, check runs
// and commit statuses. Bodies and summaries are stored ONLY for public
// repos (visibility === "public"); non-public repos store NULL.
// Actions logs and artifacts are never stored here.
// =========================================================================

export type PrCommentKind = "issue" | "review";

export interface PrCommentRow {
  repo: string;
  pr_number: number | null;
  comment_id: number | null;
  kind: PrCommentKind;
  body: string | null;
  author: string | null;
  html_url: string | null;
  path: string | null;
  line: number | null;
  side: string | null;
  commit_id: string | null;
  in_reply_to_id: number | null;
  thread_id: string | null;
  thread_resolved: number | null;
  gh_created_at: string | null;
  gh_updated_at: string | null;
  deleted_at: string | null;
}

export function buildPrCommentRow(payload: Obj, repo: string, kind: PrCommentKind): PrCommentRow {
  const comment = (payload.comment ?? {}) as Obj;
  const parentObj = (kind === "issue" ? payload.issue : payload.pull_request) as Obj | undefined;
  const prNumber = num((parentObj ?? {}) as Obj, "number");
  const commentId = num(comment, "id");
  const visibility = visibilityOf(payload);
  const body = visibility === "public" ? str(comment, "body") : null;
  const inReplyTo = kind === "review" ? num(comment, "in_reply_to_id") : null;
  const rawThreadId = comment.thread_id ?? comment.pull_request_review_id;
  const threadId =
    kind === "review"
      ? typeof rawThreadId === "string"
        ? rawThreadId
        : typeof rawThreadId === "number" && Number.isFinite(rawThreadId)
          ? String(rawThreadId)
          : inReplyTo !== null
            ? String(inReplyTo)
            : commentId !== null
              ? String(commentId)
              : null
      : null;
  const threadObj = (payload.thread ?? {}) as Obj;
  const threadResolved =
    typeof comment.thread_resolved === "boolean"
      ? comment.thread_resolved
        ? 1
        : 0
      : typeof threadObj.is_resolved === "boolean"
        ? threadObj.is_resolved
          ? 1
          : 0
        : null;
  const rawLine = comment.line ?? comment.original_line;
  const line = typeof rawLine === "number" && Number.isFinite(rawLine) ? Math.trunc(rawLine) : null;
  return {
    repo,
    pr_number: prNumber,
    comment_id: commentId,
    kind,
    body,
    author: str((comment.user ?? {}) as Obj, "login"),
    html_url: str(comment, "html_url"),
    path: kind === "review" ? str(comment, "path") : null,
    line: kind === "review" ? line : null,
    side: kind === "review" ? str(comment, "side") : null,
    commit_id: kind === "review" ? str(comment, "commit_id") : null,
    in_reply_to_id: inReplyTo,
    thread_id: threadId,
    thread_resolved: kind === "review" ? threadResolved : null,
    gh_created_at: str(comment, "created_at"),
    gh_updated_at: str(comment, "updated_at") ?? str(comment, "created_at"),
    deleted_at: null,
  };
}

/**
 * Monotonic PR comment upsert: refuses to insert a previously deleted
 * comment (github_mirror_deleted_notes guard) and refuses to overwrite a
 * row that is already deleted or carries a strictly newer gh_updated_at.
 */
export function prCommentUpsertStmt(row: PrCommentRow): Stmt {
  return {
    sql: `INSERT INTO github_mirror_pr_comments (
            repo, pr_number, comment_id, kind, body, author, html_url,
            path, line, side, commit_id, in_reply_to_id, thread_id,
            thread_resolved, gh_created_at, gh_updated_at, deleted_at, mirrored_at)
          SELECT ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?
          WHERE NOT EXISTS (
            SELECT 1 FROM github_mirror_deleted_notes d
            WHERE d.repo = ? AND d.number = ? AND d.comment_id = ?)
          ON CONFLICT(repo, pr_number, kind, comment_id) DO UPDATE SET
            body = excluded.body,
            author = excluded.author,
            html_url = excluded.html_url,
            path = excluded.path,
            line = excluded.line,
            side = excluded.side,
            commit_id = excluded.commit_id,
            in_reply_to_id = excluded.in_reply_to_id,
            thread_id = COALESCE(excluded.thread_id, github_mirror_pr_comments.thread_id),
            thread_resolved = COALESCE(excluded.thread_resolved, github_mirror_pr_comments.thread_resolved),
            gh_created_at = COALESCE(github_mirror_pr_comments.gh_created_at, excluded.gh_created_at),
            gh_updated_at = excluded.gh_updated_at,
            mirrored_at = excluded.mirrored_at
          WHERE github_mirror_pr_comments.deleted_at IS NULL
            AND (excluded.gh_updated_at IS NULL
                 OR github_mirror_pr_comments.gh_updated_at IS NULL
                 OR excluded.gh_updated_at >= github_mirror_pr_comments.gh_updated_at)`,
    args: [
      tArg(row.repo),
      iArg(row.pr_number),
      iArg(row.comment_id),
      tArg(row.kind),
      tArg(row.body),
      tArg(row.author),
      tArg(row.html_url),
      tArg(row.path),
      iArg(row.line),
      tArg(row.side),
      tArg(row.commit_id),
      iArg(row.in_reply_to_id),
      tArg(row.thread_id),
      iArg(row.thread_resolved),
      tArg(row.gh_created_at),
      tArg(row.gh_updated_at),
      tArg(queueNow()),
      tArg(row.repo),
      iArg(row.pr_number),
      iArg(row.comment_id),
    ],
  };
}

/**
 * Monotonic PR comment delete: records the deletion marker in
 * github_mirror_deleted_notes FIRST, then sets deleted_at and clears body
 * so a delayed created/edited redelivery cannot resurrect the comment or
 * restore its body.
 */
export function prCommentDeleteStmts(
  repo: string,
  prNumber: number,
  commentId: number,
  kind: PrCommentKind,
  deletedAt: string,
): Stmt[] {
  const at = queueNow();
  return [
    {
      sql: `INSERT INTO github_mirror_deleted_notes (repo, number, comment_id, mirrored_at)
            VALUES (?, ?, ?, ?)
            ON CONFLICT(repo, number, comment_id) DO NOTHING`,
      args: [tArg(repo), iArg(prNumber), iArg(commentId), tArg(at)],
    },
    {
      sql: `INSERT INTO github_mirror_pr_comments (
              repo, pr_number, comment_id, kind, body, deleted_at, mirrored_at)
            VALUES (?, ?, ?, ?, NULL, ?, ?)
            ON CONFLICT(repo, pr_number, kind, comment_id) DO UPDATE SET
              body = NULL,
              deleted_at = COALESCE(github_mirror_pr_comments.deleted_at, excluded.deleted_at),
              mirrored_at = excluded.mirrored_at`,
      args: [tArg(repo), iArg(prNumber), iArg(commentId), tArg(kind), tArg(deletedAt), tArg(at)],
    },
  ];
}

/** Apply a `pull_request_review_comment` webhook delivery. */
export async function mirrorPrReviewCommentEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const row = buildPrCommentRow(payload, repo, "review");
  if (row.pr_number === null || row.comment_id === null) {
    await mirrorBatch(env, "pull_request_review_comment", repo, []);
    return;
  }
  const stmts =
    payload.action === "deleted"
      ? prCommentDeleteStmts(repo, row.pr_number, row.comment_id, "review", row.gh_updated_at ?? queueNow())
      : [prCommentUpsertStmt(row)];
  await mirrorBatch(env, "pull_request_review_comment", repo, stmts);
}

export interface PrReviewRow {
  repo: string;
  pr_number: number | null;
  review_id: number | null;
  state: string | null;
  body: string | null;
  author: string | null;
  commit_id: string | null;
  html_url: string | null;
  submitted_at: string | null;
  dismissed_at: string | null;
}

export function buildPrReviewRow(payload: Obj, repo: string): PrReviewRow {
  const pr = (payload.pull_request ?? {}) as Obj;
  const review = (payload.review ?? {}) as Obj;
  const visibility = visibilityOf(payload);
  const dismissed = payload.action === "dismissed";
  const rawState = str(review, "state");
  const state = dismissed ? "DISMISSED" : rawState ? rawState.toUpperCase() : null;
  const body = visibility === "public" ? str(review, "body") : null;
  return {
    repo,
    pr_number: num(pr, "number"),
    review_id: num(review, "id"),
    state,
    body,
    author: str((review.user ?? {}) as Obj, "login"),
    commit_id: str(review, "commit_id"),
    html_url: str(review, "html_url"),
    submitted_at: str(review, "submitted_at"),
    dismissed_at: dismissed ? (str(review, "dismissed_at") ?? queueNow()) : str(review, "dismissed_at"),
  };
}

/**
 * Monotonic PR review upsert: once a review is dismissed (dismissed_at IS
 * NOT NULL), a delayed submitted/edited delivery cannot clear dismissed_at
 * or regress state away from DISMISSED.
 */
export function prReviewUpsertStmt(row: PrReviewRow): Stmt {
  return {
    sql: `INSERT INTO github_mirror_pr_reviews (
            repo, pr_number, review_id, state, body, author, commit_id,
            html_url, submitted_at, dismissed_at, mirrored_at)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          ON CONFLICT(repo, pr_number, review_id) DO UPDATE SET
            state = CASE
              WHEN github_mirror_pr_reviews.dismissed_at IS NOT NULL THEN 'DISMISSED'
              ELSE excluded.state END,
            body = excluded.body,
            author = excluded.author,
            commit_id = excluded.commit_id,
            html_url = excluded.html_url,
            submitted_at = COALESCE(github_mirror_pr_reviews.submitted_at, excluded.submitted_at),
            dismissed_at = COALESCE(github_mirror_pr_reviews.dismissed_at, excluded.dismissed_at),
            mirrored_at = excluded.mirrored_at`,
    args: [
      tArg(row.repo),
      iArg(row.pr_number),
      iArg(row.review_id),
      tArg(row.state),
      tArg(row.body),
      tArg(row.author),
      tArg(row.commit_id),
      tArg(row.html_url),
      tArg(row.submitted_at),
      tArg(row.dismissed_at),
      tArg(queueNow()),
    ],
  };
}

/** Apply a `pull_request_review` webhook delivery. */
export async function mirrorPrReviewEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const row = buildPrReviewRow(payload, repo);
  if (row.pr_number === null || row.review_id === null) {
    await mirrorBatch(env, "pull_request_review", repo, []);
    return;
  }
  await mirrorBatch(env, "pull_request_review", repo, [prReviewUpsertStmt(row)]);
}

export type CheckSummarySource = "check_run" | "status";

export interface CheckSummaryRow {
  repo: string;
  head_sha: string | null;
  check_id: string | null;
  source: CheckSummarySource;
  name: string | null;
  app_slug: string | null;
  status: string | null;
  conclusion: string | null;
  summary: string | null;
  details_url: string | null;
  started_at: string | null;
  completed_at: string | null;
  gh_updated_at: string | null;
}

const MAX_CHECK_SUMMARY_BYTES = 4096;

function clampSummary(raw: string | null): string | null {
  if (raw === null) return null;
  return raw.length > MAX_CHECK_SUMMARY_BYTES ? raw.slice(0, MAX_CHECK_SUMMARY_BYTES) : raw;
}

export function buildCheckRunSummaryRow(payload: Obj, repo: string): CheckSummaryRow {
  const run = (payload.check_run ?? {}) as Obj;
  const output = (run.output ?? {}) as Obj;
  const app = (run.app ?? {}) as Obj;
  const visibility = visibilityOf(payload);
  const rawId = run.id;
  const checkId =
    typeof rawId === "number" && Number.isFinite(rawId)
      ? String(rawId)
      : typeof rawId === "string" && rawId
        ? rawId
        : null;
  const completedAt = str(run, "completed_at");
  const startedAt = str(run, "started_at");
  return {
    repo,
    head_sha: str(run, "head_sha")?.toLowerCase() ?? null,
    check_id: checkId,
    source: "check_run",
    name: str(run, "name"),
    app_slug: str(app, "slug"),
    status: str(run, "status"),
    conclusion: str(run, "conclusion"),
    summary: visibility === "public" ? clampSummary(str(output, "summary")) : null,
    details_url: str(run, "details_url") ?? str(run, "html_url"),
    started_at: startedAt,
    completed_at: completedAt,
    gh_updated_at: completedAt ?? startedAt,
  };
}

export function buildStatusSummaryRow(payload: Obj, repo: string): CheckSummaryRow {
  const visibility = visibilityOf(payload);
  const rawState = str(payload, "state");
  const context = str(payload, "context");
  const rawId = payload.id;
  const checkId =
    context ??
    (typeof rawId === "number" && Number.isFinite(rawId)
      ? String(rawId)
      : typeof rawId === "string" && rawId
        ? rawId
        : null);
  const conclusion =
    rawState === "success" ? "success" : rawState === "failure" ? "failure" : rawState === "error" ? "failure" : null;
  const status = rawState === "pending" ? "in_progress" : rawState ? "completed" : null;
  const updatedAt = str(payload, "updated_at") ?? str(payload, "created_at");
  return {
    repo,
    head_sha: str(payload, "sha")?.toLowerCase() ?? null,
    check_id: checkId,
    source: "status",
    name: context,
    app_slug: null,
    status,
    conclusion,
    summary: visibility === "public" ? clampSummary(str(payload, "description")) : null,
    details_url: str(payload, "target_url"),
    started_at: str(payload, "created_at"),
    completed_at: status === "completed" ? updatedAt : null,
    gh_updated_at: updatedAt,
  };
}

/**
 * Monotonic head-SHA-bound check summary upsert. Refuses stale updates
 * whose gh_updated_at is older than the stored row.
 */
export function checkSummaryUpsertStmt(row: CheckSummaryRow): Stmt {
  return {
    sql: `INSERT INTO github_mirror_check_summaries (
            repo, head_sha, check_id, source, name, app_slug, status,
            conclusion, summary, details_url, started_at, completed_at,
            gh_updated_at, mirrored_at)
          VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
          ON CONFLICT(repo, head_sha, source, check_id) DO UPDATE SET
            name = excluded.name,
            app_slug = excluded.app_slug,
            status = excluded.status,
            conclusion = excluded.conclusion,
            summary = excluded.summary,
            details_url = excluded.details_url,
            started_at = COALESCE(github_mirror_check_summaries.started_at, excluded.started_at),
            completed_at = COALESCE(excluded.completed_at, github_mirror_check_summaries.completed_at),
            gh_updated_at = excluded.gh_updated_at,
            mirrored_at = excluded.mirrored_at
          WHERE excluded.gh_updated_at IS NULL
             OR github_mirror_check_summaries.gh_updated_at IS NULL
             OR excluded.gh_updated_at >= github_mirror_check_summaries.gh_updated_at`,
    args: [
      tArg(row.repo),
      tArg(row.head_sha),
      tArg(row.check_id),
      tArg(row.source),
      tArg(row.name),
      tArg(row.app_slug),
      tArg(row.status),
      tArg(row.conclusion),
      tArg(row.summary),
      tArg(row.details_url),
      tArg(row.started_at),
      tArg(row.completed_at),
      tArg(row.gh_updated_at),
      tArg(queueNow()),
    ],
  };
}

/** Apply a `check_run` webhook delivery (metadata only; no logs/artifacts). */
export async function mirrorCheckRunEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const row = buildCheckRunSummaryRow(payload, repo);
  if (!row.head_sha || !row.check_id) {
    await mirrorBatch(env, "check_run", repo, []);
    return;
  }
  await mirrorBatch(env, "check_run", repo, [checkSummaryUpsertStmt(row)]);
}

/** Apply a commit `status` webhook delivery (metadata only; no logs/artifacts). */
export async function mirrorStatusEvent(env: SinkEnv, payload: Obj, repo: string): Promise<void> {
  const row = buildStatusSummaryRow(payload, repo);
  if (!row.head_sha || !row.check_id) {
    await mirrorBatch(env, "status", repo, []);
    return;
  }
  await mirrorBatch(env, "status", repo, [checkSummaryUpsertStmt(row)]);
}
