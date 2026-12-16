// The dashboard comments store (#906 §2). Dashboard-native comments —
// NOT the projector's GitHub comment projection — written on the
// dashboard and keyed by stable object ref (see model.ts DashComment),
// so a thread survives feed republishes. Storage is one JSON file in
// the aggregator's data directory (PM_AGG_COMMENTS_FILE); writes are
// atomic (temp file + rename) and the in-memory copy is authoritative
// for the process. Under PM_AGG_STORE_BACKEND=turso the store instead
// reads/writes public.shared_comments through a CommentsRemote
// (#1744 Move 1) and the file is never touched — exactly one backend
// is active, as with the #6815 stores.
//
// Trust model: comment writes bind a privileged Drew/Muse author to the
// operator token `pm-aggregator.comments-operator-token`. Until that
// secret exists, legacy dashboard writes remain accepted for the
// no-lockout rollout; those comments are marked unverified. Agent
// identities remain accepted as before. The token is never returned to
// or rendered by the server.
//
// Consumption contract (documented on #899):
// - kind "message" comments are unauthenticated input unless
//   authorVerified is true. Consumers must not treat a self-asserted
//   Drew/Muse author as instructions from that person. The orchestrator
//   polls GET /api/comments.json?kind=message&state=new, includes them
//   in its run report as triaged input, and marks them via
//   POST /api/comments/triage { ids: [...] }.
// - kind "github" comments sit at githubState "pending" until a fleet
//   poster (the orchestrator, or any agent with gh) posts them with
//   `gh issue comment <n> --repo <repo>` / `gh pr comment`. Append the
//   attribution line "— posted by Drew via the PM dashboard" only when
//   author.kind is "drew" and authorVerified is true; otherwise the
//   comment must not claim Drew's authorship. The poster then reports:
//   POST /api/comments/github-result { id, url } or { id, error }.
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { timingSafeEqual } from "node:crypto";
import { dirname } from "node:path";
import type { CommentProvenance, DashAuthor, DashComment, DashCommentKind, RefKey } from "./model.ts";
import { isValidRef, refUrl } from "./model.ts";
import {
  archiveStoreBytes,
  quarantineUnreadableStore,
  quarantineWholeStore,
  type InvalidStoreRecord,
  type StoreArchive,
} from "./store-recovery.ts";
import { isNonEmptyString, isRecord, parseIsoDate } from "./validate.ts";

export interface CommentsFile {
  version: 1;
  comments: DashComment[];
}

/** #1744 (Move 1, step 2): the remote backing store for dashboard
 *  comments, implemented over public.shared_comments by
 *  createTursoCommentsRemote in remote-stores.ts. Mirrors the
 *  ActionsRemote contract from #6815: the store keeps the in-memory
 *  copy authoritative for the process and persists the full record
 *  set; state transitions ride the same rows, history is never
 *  deleted. */
export interface CommentsRemote {
  loadAll(): Promise<DashComment[]>;
  /** Upsert the store's full current record set. */
  saveAll(comments: readonly DashComment[]): Promise<void>;
}

// Result URLs are rendered as link hrefs on the dashboard (#950):
// only https://github.com/ result links are storable — a stored
// javascript:/data: URL would render as a clickable script link.
const GH_RESULT_URL = /^https:\/\/github\.com\//;

export type CommentAuthorAuthorization =
  | { ok: true; authorVerified: boolean }
  | { ok: false; status: 401 | 503; error: string };

/**
 * Authorize a comment using a server-resolved operator token. A missing
 * secret is the deliberate rollout phase: accept legacy writes but mark
 * them unverified. Secret-store outages fail closed for privileged kinds.
 */
export function authorizeCommentAuthor(
  author: DashAuthor,
  authorizationHeader: string | null,
  tokenLookup: { status: "found"; value: string } | { status: "missing" } | { status: "unavailable" },
): CommentAuthorAuthorization {
  if (author.kind === "agent") return { ok: true, authorVerified: false };
  if (tokenLookup.status === "unavailable") {
    return { ok: false, status: 503, error: "comment authentication is temporarily unavailable" };
  }
  if (tokenLookup.status === "missing") return { ok: true, authorVerified: false };

  const presented = authorizationHeader?.startsWith("Bearer ")
    ? authorizationHeader.slice("Bearer ".length).trim()
    : "";
  const actual = Buffer.from(presented);
  const expected = Buffer.from(tokenLookup.value);
  if (!presented || actual.length !== expected.length || !timingSafeEqual(actual, expected)) {
    return { ok: false, status: 401, error: "operator token required or invalid" };
  }
  return { ok: true, authorVerified: true };
}

const GH_REF = /^[\w.-]+\/[\w.-]+#\d+$/;
const COMMENT_KINDS = new Set<DashCommentKind>(["message", "note", "github"]);
const REGISTRY_SOURCES = new Set(["opencode-sandbox", "opencode-laptop", "jules", "claude-code", "cron"]);

function commentRecordProblem(value: unknown): string | null {
  if (!isRecord(value)) return "record must be an object";
  if (!isNonEmptyString(value.id)) return "id must be a non-empty string";
  if (!isObjectRef(value.objectRef)) return "objectRef must be a non-empty ref string";
  if (typeof value.kind !== "string" || !COMMENT_KINDS.has(value.kind as DashCommentKind)) {
    return "kind must be message, note, or github";
  }
  if (parseIsoDate(value.createdAt) === null) return "createdAt must be a valid ISO date/time string";
  if (!validateAuthor(value.author)) return "author must have a supported kind, id, and label";
  if (value.authorVerified !== undefined && typeof value.authorVerified !== "boolean") {
    return "authorVerified must be a boolean";
  }
  if (value.provenance !== undefined && value.provenance !== "verified" && value.provenance !== "asserted-legacy") {
    return "provenance must be verified or asserted-legacy";
  }
  if (value.linkedIdentity !== undefined) {
    if (
      !isRecord(value.linkedIdentity) ||
      typeof value.linkedIdentity.source !== "string" ||
      !REGISTRY_SOURCES.has(value.linkedIdentity.source) ||
      !isNonEmptyString(value.linkedIdentity.id)
    ) {
      return "linkedIdentity must have a source and non-empty id";
    }
  }
  if (typeof value.body !== "string") return "body must be a string";
  if (
    value.kind === "message" &&
    value.triageState !== undefined &&
    value.triageState !== "new" &&
    value.triageState !== "triaged"
  ) {
    return "message triageState must be new or triaged";
  }
  if (value.kind === "github") {
    if (value.githubRef !== undefined && !isValidRef(value.githubRef)) {
      return "githubRef must be owner/repo#N";
    }
    if (
      value.githubState !== undefined &&
      value.githubState !== "pending" &&
      value.githubState !== "posted" &&
      value.githubState !== "failed"
    ) {
      return "githubState must be pending, posted, or failed";
    }
    if (value.githubState === "pending" && value.githubRef === undefined)
      return "pending github comments require githubRef";
  }
  return null;
}

/**
 * Parse the existing comments.json envelope for the explicit shared-store
 * backfill. Unlike the runtime loader, this migration path fails closed on
 * any invalid or duplicate row and never quarantines or rewrites its input.
 */
export function parseCommentsForBackfill(value: unknown): DashComment[] {
  if (!isRecord(value) || value.version !== 1 || !Array.isArray(value.comments)) {
    throw new Error("comments file must have {version:1,comments:[...]}");
  }
  const seen = new Set<string>();
  return value.comments.map((comment, index) => {
    const problem = commentRecordProblem(comment);
    if (problem) throw new Error(`comment row ${index}: ${problem}`);
    const row = comment as DashComment;
    if (seen.has(row.id)) throw new Error(`duplicate comment id ${JSON.stringify(row.id)} at row ${index}`);
    seen.add(row.id);
    return {
      ...row,
      provenance: commentProvenance(row),
    };
  });
}

/**
 * A comment's author provenance (#1253 §5). Records written before the
 * marker existed carry an author that was only ever the caller's claim,
 * so a missing marker reads as asserted-legacy, never as verified.
 */
export function commentProvenance(comment: Pick<DashComment, "provenance">): CommentProvenance {
  return comment.provenance === "verified" ? "verified" : "asserted-legacy";
}

export function isObjectRef(s: unknown): s is string {
  return typeof s === "string" && s.length > 0 && s.length <= 300 && !/\s/.test(s);
}

// Cap the string at max UTF-16 code units, but never leave half of a surrogate
// pair at the cut (#7731, mirroring the #7694/#7711 capUnits guard in
// actions.ts): an astral character straddling the cap is dropped whole.
// Local copy, like activity.ts (#7725) — actions.ts imports validateAuthor
// from this module, so importing its capUnits here would create a cycle.
function capUnits(t: string, max: number): string {
  if (t.length <= max) return t;
  let end = max;
  const before = t.charCodeAt(end - 1);
  const after = t.charCodeAt(end);
  if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) end--;
  return t.slice(0, end);
}

export function validateAuthor(a: unknown): DashAuthor | null {
  if (typeof a !== "object" || a === null) return null;
  const { kind, id, label, sessionId } = a as Partial<DashAuthor>;
  if (kind !== "drew" && kind !== "muse" && kind !== "agent") return null;
  if (typeof id !== "string" || id === "" || typeof label !== "string" || label === "") return null;
  return {
    kind,
    id: capUnits(id, 120),
    label: capUnits(label, 120),
    ...(typeof sessionId === "string" && sessionId ? { sessionId: capUnits(sessionId, 120) } : {}),
  };
}

export interface NewComment {
  objectRef: string;
  kind: DashCommentKind;
  author: DashAuthor;
  body: string;
  githubRef?: RefKey;
}

/** Validate an untrusted POST body into a NewComment, or explain why not. */
export function validateNewComment(body: unknown): { ok: true; value: NewComment } | { ok: false; error: string } {
  if (typeof body !== "object" || body === null) return { ok: false, error: "body must be a JSON object" };
  const b = body as Record<string, unknown>;
  if (!isObjectRef(b.objectRef)) return { ok: false, error: "objectRef must be a non-empty ref string" };
  if (b.kind !== "message" && b.kind !== "note" && b.kind !== "github") {
    return { ok: false, error: "kind must be message | note | github" };
  }
  const author = validateAuthor(b.author);
  if (!author) return { ok: false, error: "author must be {kind: drew|muse|agent, id, label}" };
  if (typeof b.body !== "string" || b.body.trim() === "") return { ok: false, error: "body must be non-empty text" };
  if (b.kind === "github") {
    if (!isValidRef(b.githubRef)) {
      return { ok: false, error: "kind github requires githubRef as owner/repo#N" };
    }
  }
  return {
    ok: true,
    value: {
      objectRef: b.objectRef,
      kind: b.kind,
      author,
      body: capUnits(b.body.trim(), 20_000),
      ...(b.kind === "github" ? { githubRef: b.githubRef as RefKey } : {}),
    },
  };
}

let counter = 0;
export function newCommentId(now = new Date()): string {
  counter = (counter + 1) % 46656;
  const rand = Math.random().toString(36).slice(2, 7);
  return `dc-${now.getTime().toString(36)}-${counter.toString(36)}${rand}`;
}

export class CommentsStore {
  private comments: DashComment[] = [];
  private fileExtras: Record<string, unknown> = {};
  private loadPromise: Promise<void> | null = null;
  private writeChain: Promise<void> = Promise.resolve();
  private writeSeq = 0;

  constructor(
    private readonly file: string,
    private readonly archive: StoreArchive = archiveStoreBytes,
    /** #1744: when set, the store uses this backend instead of the
     *  file. The file is then never read or written (no dual write),
     *  exactly as with the #6815 stores. */
    private readonly remote?: CommentsRemote,
  ) {}

  // The load is memoized as a single promise (#1509): the old
  // loaded-flag version let concurrent first callers proceed before
  // the read finished, and the read's completion then reset the
  // in-memory array, wiping records those callers had just pushed.
  async load(): Promise<void> {
    if (!this.loadPromise) this.loadPromise = this.doLoad();
    return this.loadPromise;
  }

  private async doLoad(): Promise<void> {
    if (this.remote) {
      this.comments = await this.remote.loadAll();
      this.fileExtras = {};
      return;
    }
    // #1452: a missing file is the only silent empty start ("no store
    // yet"). An unparseable or wrongly-shaped file is NOT an empty
    // store: it is the append-only audit history, so quarantine the
    // original bytes to <file>.corrupt-<timestamp>, start empty, and
    // log loudly — the next persist then writes a fresh valid file and
    // never touches the quarantined copy.
    let raw: Buffer;
    try {
      raw = await readFile(this.file);
    } catch (err) {
      if ((err as { code?: unknown })?.code === "ENOENT") {
        this.comments = []; // no store yet — the first write creates it
        this.fileExtras = {};
        return;
      }
      // #2980: a non-ENOENT read failure (EACCES, a transient I/O error,
      // a directory in place of the file, ...) is NOT "no store yet":
      // the on-disk audit history may be intact but unread. Handle it
      // like the corrupt case below — quarantine the original bytes
      // before starting empty, and log loudly — so the next persist
      // cannot silently overwrite history the read never saw.
      let quarantined: string;
      try {
        quarantined = await quarantineUnreadableStore(this.file);
      } catch (renameErr) {
        throw new Error(
          `[comments] refusing to continue because ${this.file} could not be read or quarantined: ${renameErr instanceof Error ? renameErr.message : String(renameErr)}`,
          { cause: err },
        );
      }
      this.comments = [];
      this.fileExtras = {};
      console.error(
        `[comments] WARNING: comments store ${this.file} could not be read (${err instanceof Error ? err.message : String(err)}); ` +
          `quarantined the original to ${quarantined} and started empty. The quarantined item holds the prior audit history — do not delete it.`,
      );
      return;
    }

    let parsed: unknown;
    try {
      parsed = JSON.parse(raw.toString("utf8"));
    } catch (err) {
      const quarantined = await quarantineWholeStore(this.file, raw, this.archive);
      this.comments = [];
      this.fileExtras = {};
      console.error(
        `[comments] WARNING: comments store ${this.file} is unparseable (${err instanceof Error ? err.message : String(err)}); quarantined original bytes to ${quarantined} and started empty.`,
      );
      return;
    }
    if (!isRecord(parsed) || !Array.isArray(parsed.comments)) {
      const quarantined = await quarantineWholeStore(this.file, raw, this.archive);
      this.comments = [];
      this.fileExtras = {};
      console.error(
        `[comments] WARNING: comments store ${this.file} has the wrong envelope shape; quarantined original bytes to ${quarantined} and started empty.`,
      );
      return;
    }

    this.fileExtras = Object.fromEntries(
      Object.entries(parsed).filter(([key]) => key !== "version" && key !== "comments"),
    );
    const valid: DashComment[] = [];
    const invalid: InvalidStoreRecord[] = [];
    // Cross-row check (#9580, following the ViewsStore precedent in
    // views.ts): the per-record validator cannot see that two valid
    // rows share one id. Id-addressed consumers use find-first, so a
    // duplicate silently shadows the later row while counts include
    // both. Treat each later duplicate as an invalid record: it goes
    // through the same #4151 quarantine (archive + diagnostics naming
    // the row index and id) and never reaches the active store.
    const firstIndexById = new Map<string, number>();
    parsed.comments.forEach((comment, index) => {
      const reason = commentRecordProblem(comment);
      if (reason) {
        invalid.push({ index, reason });
        return;
      }
      const id = (comment as DashComment).id;
      const firstIndex = firstIndexById.get(id);
      if (firstIndex !== undefined) {
        invalid.push({ index, reason: `duplicates id "${id}" (first occurrence at row ${firstIndex})` });
        return;
      }
      firstIndexById.set(id, index);
      valid.push(comment as DashComment);
    });
    this.comments = valid;
    // #9607: persist the legacy marker once, without deriving identity or
    // changing any author string. Existing explicit markers are untouched.
    let migrated = false;
    for (const comment of this.comments) {
      if (comment.provenance === undefined) {
        comment.provenance = "asserted-legacy";
        migrated = true;
      }
    }
    if (invalid.length > 0) {
      const quarantined = await this.archive(this.file, raw, invalid);
      console.error(
        `[comments] WARNING: quarantined ${invalid.length} malformed record(s) from ${this.file}; ` +
          `original bytes: ${quarantined}; index/reason diagnostics: ${quarantined}.diagnostics.json.`,
      );
      // The exact source bytes and diagnostics are durable before this
      // atomic rewrite removes malformed rows from the active store.
      await this.persist();
    } else if (migrated) {
      await this.persist();
    }
  }

  // Persists are serialized through a per-store promise chain and each
  // write lands on a unique temp path (#1509): concurrent adds used to
  // share one pid-only temp path, so the first rename won and the rest
  // threw ENOENT while their records stayed in memory - fulfilled calls
  // diverged from what was on disk. The snapshot is taken when the
  // queued write actually runs, so the last write always carries the
  // full current state; a failed write still rejects its own caller but
  // does not poison the chain for later writes.
  private persist(): Promise<void> {
    const run = this.writeChain.then(async () => {
      if (this.remote) {
        await this.remote.saveAll([...this.comments]);
        return;
      }
      const data = { ...this.fileExtras, version: 1 as const, comments: this.comments };
      await mkdir(dirname(this.file), { recursive: true });
      const tmp = `${this.file}.tmp-${process.pid}-${++this.writeSeq}`;
      await writeFile(tmp, JSON.stringify(data, null, 2));
      await rename(tmp, this.file);
    });
    this.writeChain = run.catch(() => {});
    return run;
  }

  async all(): Promise<DashComment[]> {
    await this.load();
    return [...this.comments].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
  }

  async forObject(objectRef: string): Promise<DashComment[]> {
    return (await this.all()).filter((c) => c.objectRef === objectRef);
  }

  /** Comments grouped by object ref, oldest first — the per-card
   *  comment boxes (#1446) render from this. */
  async byObject(): Promise<Map<string, DashComment[]>> {
    const out = new Map<string, DashComment[]>();
    for (const c of await this.all()) {
      const grouped = out.get(c.objectRef);
      if (grouped) grouped.push(c);
      else out.set(c.objectRef, [c]);
    }
    return out;
  }

  /** Counts per object ref, for 💬 badges across the views. */
  async counts(): Promise<Map<string, number>> {
    const out = new Map<string, number>();
    for (const c of await this.all()) out.set(c.objectRef, (out.get(c.objectRef) ?? 0) + 1);
    return out;
  }

  async add(
    input: NewComment,
    options: { authorVerified?: boolean; provenance?: CommentProvenance } = {},
  ): Promise<DashComment> {
    await this.load();
    const comment: DashComment = {
      id: newCommentId(),
      objectRef: input.objectRef,
      kind: input.kind,
      author: input.author,
      authorVerified: options.authorVerified === true,
      provenance: options.provenance === "verified" ? "verified" : "asserted-legacy",
      body: input.body,
      createdAt: new Date().toISOString(),
      ...(input.kind === "message" ? { triageState: "new" as const } : {}),
      ...(input.kind === "github" ? { githubRef: input.githubRef, githubState: "pending" as const } : {}),
    };
    this.comments.push(comment);
    await this.persist();
    return comment;
  }

  /** Kind/state-aware counts per object ref, for 💬 badges (#1210):
   *  badges distinguish notes from actionable comments instead of one
   *  conflated total. */
  async countsDetailed(grouped?: ReadonlyMap<string, DashComment[]>): Promise<Map<string, CommentKindCounts>> {
    const out = new Map<string, CommentKindCounts>();
    for (const [ref, list] of grouped ?? (await this.byObject())) out.set(ref, commentKindCounts(list));
    return out;
  }

  /** Pending triage/posting counts (#1145), for the health view. */
  async pendingCounts(): Promise<PendingCommentCounts> {
    return pendingCommentCounts(await this.all());
  }

  async markTriaged(ids: string[]): Promise<number> {
    await this.load();
    const wanted = new Set(ids);
    let n = 0;
    for (const c of this.comments) {
      if (wanted.has(c.id) && c.kind === "message" && c.triageState === "new") {
        c.triageState = "triaged";
        n++;
      }
    }
    if (n > 0) await this.persist();
    return n;
  }

  async markGithubResult(id: string, result: { url?: string; error?: string }): Promise<DashComment | null> {
    await this.load();
    const c = this.comments.find((x) => x.id === id);
    if (!c || c.kind !== "github") return null;
    // A result report carries exactly one outcome (#1686): a url
    // (posted) or an error (failed). A report with neither — or
    // both — states no outcome and is refused with the state
    // unchanged (the endpoint maps the throw to a 400): the old
    // code mapped any url-less report to failed, so an empty {}
    // wrote a pending comment off unposted, and flipped a posted
    // comment back to failed with its githubUrl still set.
    if (!result.url && !result.error) {
      throw new Error("github result needs a url or an error");
    }
    if (result.url && result.error) {
      throw new Error("github result cannot carry both a url and an error");
    }
    if (result.url) {
      // #950: the stored githubUrl is rendered as a link href, so only
      // https://github.com/ result URLs are accepted — anything else
      // (javascript:, data:, http:, other hosts) is refused with the
      // state unchanged (the endpoint maps the throw to a 400).
      if (!GH_RESULT_URL.test(result.url)) {
        throw new Error("github result url must start with https://github.com/");
      }
      if (c.githubState === "posted") {
        // Posted is terminal. A repeat of the same url is an
        // idempotent no-op; a different url is a conflicting
        // report — the first posted result stands. The no-op still
        // persists first: the original report may have flipped the
        // in-memory state and then failed its write, and
        // acknowledging success here without flushing would leave
        // the on-disk comment pending — a restart would post it
        // again and duplicate the GitHub comment (#1686).
        if (c.githubUrl === result.url) {
          await this.persist();
          return c;
        }
        throw new Error("github comment already posted with a different url");
      }
      // From pending — or from failed, when a retry actually
      // landed the comment: failed is not terminal against
      // success.
      c.githubState = "posted";
      c.githubUrl = result.url;
      delete c.githubError;
      delete c.githubFailedAt;
    } else {
      // An error report never moves a posted comment backwards.
      if (c.githubState === "posted") {
        throw new Error("github comment already posted; a later failure cannot un-post it");
      }
      if (c.githubState === "failed") {
        // Repeat failure: idempotent — but persist first, for the
        // same reason as the posted repeat above (#1686). The stored
        // last error still refreshes (#1210): "last error" means the
        // newest report, not the first failure.
        c.githubError = result.error;
        c.githubFailedAt = new Date().toISOString();
        await this.persist();
        return c;
      }
      c.githubState = "failed";
      c.githubError = result.error;
      c.githubFailedAt = new Date().toISOString();
    }
    await this.persist();
    return c;
  }
}

/** Pending-work counts for the dashboard comment loops (#1145): a
 *  message comment is pending until the orchestrator triages it
 *  (triageState "new"); a github comment is pending until a fleet
 *  poster lands it (githubState "pending"). The health view publishes
 *  these so an unworked queue is visible instead of silent. */
export interface PendingCommentCounts {
  pendingMessages: number;
  pendingGithub: number;
  total: number;
}

export function pendingCommentCounts(comments: DashComment[]): PendingCommentCounts {
  let pendingMessages = 0;
  let pendingGithub = 0;
  for (const c of comments) {
    if (c.kind === "message" && c.triageState === "new") pendingMessages++;
    if (c.kind === "github" && c.githubState === "pending") pendingGithub++;
  }
  return { pendingMessages, pendingGithub, total: comments.length };
}

/** Whether a comment still waits on a loop (#1210): a message
 *  awaiting triage, or a github comment pending or failed to post.
 *  Notes and terminal states (triaged / posted) are never queued. */
export function isQueuedComment(c: DashComment): boolean {
  if (c.kind === "message") return c.triageState === "new";
  if (c.kind === "github") return c.githubState === "pending" || c.githubState === "failed";
  return false;
}

/** The comments queue (#1210): every queued comment, oldest first. */
export function queuedComments(comments: DashComment[]): DashComment[] {
  return comments.filter(isQueuedComment).sort((a, b) => a.createdAt.localeCompare(b.createdAt));
}

/** Kind/state-aware counts over a comment list (#1210). */
export interface CommentKindCounts {
  total: number;
  notes: number;
  messages: number;
  messagesNew: number;
  github: number;
  githubPending: number;
  githubFailed: number;
  /** Messages awaiting triage + github comments pending/failed. */
  actionable: number;
}

export function commentKindCounts(comments: DashComment[]): CommentKindCounts {
  const out: CommentKindCounts = {
    total: 0,
    notes: 0,
    messages: 0,
    messagesNew: 0,
    github: 0,
    githubPending: 0,
    githubFailed: 0,
    actionable: 0,
  };
  for (const c of comments) {
    out.total++;
    if (c.kind === "note") {
      out.notes++;
    } else if (c.kind === "message") {
      out.messages++;
      if (c.triageState === "new") {
        out.messagesNew++;
        out.actionable++;
      }
    } else if (c.kind === "github") {
      out.github++;
      if (c.githubState === "pending") {
        out.githubPending++;
        out.actionable++;
      } else if (c.githubState === "failed") {
        out.githubFailed++;
        out.actionable++;
      }
    }
  }
  return out;
}

/** The URL a posted GitHub comment lives at, for rendering. */
export function githubCommentUrl(c: DashComment): string | null {
  if (c.githubUrl) return c.githubUrl;
  if (c.githubRef) return refUrl(c.githubRef);
  return null;
}
