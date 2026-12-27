// Phase-1 new-issue intake for #1480: poll the four repos for issues
// created since a persisted watermark, so the hourly orchestration pass
// can assess, label, and comment on every new issue in the same pass.
//
// This module holds the pure logic (watermark guards, issue selection,
// item shaping). The CLI that talks to GitHub lives in
// scripts/gh-intake-poll.ts. Assessment itself stays agent-driven in the
// pass — this harness guarantees no new issue is silently skipped and the
// watermark advances only after a successful pass.

/** The four repos the intake pass polls (#1480). */
export const INTAKE_REPOS = [
  "developing-today/code",
  "developing-today/opencode",
  "developing-today/openchamber",
  "dezren39/nix",
] as const;

export type IntakeRepo = (typeof INTAKE_REPOS)[number];

/** Persisted intake state: a single ISO watermark. ISO-8601 UTC. */
export interface IntakeState {
  watermark: string;
}

/** A raw issue object as returned by `gh api repos/{repo}/issues`. */
export interface RawIssue {
  number?: unknown;
  title?: unknown;
  created_at?: unknown;
  html_url?: unknown;
  labels?: unknown;
  body?: unknown;
  pull_request?: unknown;
}

/** One new issue for the pass to assess. */
export interface IntakeItem {
  ref: string;
  repo: string;
  number: number;
  title: string;
  createdAt: string;
  url: string;
  labels: string[];
  bodyExcerpt: string;
}

export function isValidIsoTimestamp(ts: unknown): ts is string {
  if (typeof ts !== "string" || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/.test(ts)) {
    return false;
  }
  const ms = Date.parse(ts);
  return Number.isFinite(ms);
}

/** Parse persisted state text. Unknown shape or bad watermark → error, never a silent epoch. */
export function loadState(text: string): IntakeState {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error("intake state is not valid JSON");
  }
  const watermark = (parsed as { watermark?: unknown })?.watermark;
  if (!isValidIsoTimestamp(watermark)) {
    throw new Error("intake state has no valid ISO watermark");
  }
  return { watermark };
}

/** Serialize state. */
export function saveState(state: IntakeState): string {
  return JSON.stringify(state, null, 2) + "\n";
}

/**
 * Advance the watermark forward only (#1480: the watermark advances only
 * after a successful pass, and never backward — a backward move would
 * re-intake or, worse, a clobbered state would silently drop intake).
 */
export function advanceWatermark(current: IntakeState, to: string): IntakeState {
  if (!isValidIsoTimestamp(to)) throw new Error(`refusing to advance intake watermark to invalid timestamp: ${to}`);
  if (Date.parse(to) <= Date.parse(current.watermark)) {
    throw new Error(
      `refusing to move intake watermark backward or sideways (current ${current.watermark}, requested ${to})`,
    );
  }
  return { watermark: to };
}

/** True for real issues; the issues endpoint also returns PRs, which intake skips. */
export function isIntakeIssue(obj: RawIssue): boolean {
  if (obj == null || typeof obj !== "object") return false;
  if ((obj as { pull_request?: unknown }).pull_request != null) return false;
  return typeof obj.number === "number" && isValidIsoTimestamp(obj.created_at);
}

function labelNames(labels: unknown): string[] {
  if (!Array.isArray(labels)) return [];
  const out: string[] = [];
  for (const l of labels) {
    if (typeof l === "string") out.push(l);
    else if (l != null && typeof l === "object" && typeof (l as { name?: unknown }).name === "string") {
      out.push((l as { name: string }).name);
    }
  }
  return out;
}

/** Shape one raw issue into the item the pass assesses. */
export function shapeIntakeItem(repo: string, obj: RawIssue): IntakeItem {
  const number = obj.number as number;
  const createdAt = obj.created_at as string;
  const body = typeof obj.body === "string" ? obj.body : "";
  return {
    ref: `${repo}#${number}`,
    repo,
    number,
    title: typeof obj.title === "string" ? obj.title : "",
    createdAt,
    url: typeof obj.html_url === "string" ? obj.html_url : `https://github.com/${repo}/issues/${number}`,
    labels: labelNames(obj.labels),
    bodyExcerpt: body.slice(0, 500),
  };
}

/**
 * Select issues created strictly after the watermark, oldest first (the
 * pass assesses in creation order). Input order does not matter.
 */
export function selectNewIssues(repo: string, objs: RawIssue[], watermark: string): IntakeItem[] {
  const mark = Date.parse(watermark);
  const items: IntakeItem[] = [];
  for (const obj of objs) {
    if (!isIntakeIssue(obj)) continue;
    const created = Date.parse(obj.created_at as string);
    if (created > mark) items.push(shapeIntakeItem(repo, obj));
  }
  items.sort((a, b) => (a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : a.number - b.number));
  return items;
}

// ---------------------------------------------------------------------
// Phase 2: issue-comment intake (#1480). Every new comment on an open
// issue is read in the pass: the owner's comments are directives to
// route to the owning lane (with any priority/timeframe change they
// state reflected in labels + Horizon); other people's comments are
// assessed for state changes. Machine-written comments — bot accounts,
// agent notes, and the intake's own triage comments — are counted but
// not returned, so intake never re-reads its own output.
// ---------------------------------------------------------------------

/** GitHub logins whose human-written comments are owner directives. */
export const INTAKE_OWNER_LOGINS = ["dezren39"] as const;

/**
 * Marker the pass puts in every triage comment it posts, so the next
 * poll recognises intake's own output. Agents share the owner's login,
 * so authorship alone cannot tell a directive from an agent note.
 */
export const INTAKE_COMMENT_MARKER = "<!-- intake:1480 -->";

/** Body markers that identify machine-written comments. */
export const AGENT_COMMENT_MARKERS: readonly RegExp[] = [
  /<!--\s*intake:1480\s*-->/,
  /agent-note:v1/,
  /Generated (?:by|with) \[Claude Code\]/,
  /^\s*Claimed by lane\b/m,
  /^\s*(?:\*\*|##\s*)?(?:Issue )?census\b/im,
];

/** A raw comment as returned by `gh api repos/{repo}/issues/comments`. */
export interface RawComment {
  id?: unknown;
  user?: unknown;
  created_at?: unknown;
  html_url?: unknown;
  issue_url?: unknown;
  body?: unknown;
}

/** Issue facts the pass needs to decide whether a comment is intake. */
export interface IssueFacts {
  open: boolean;
  isPullRequest: boolean;
}

export type CommentAuthorKind = "owner" | "other" | "agent" | "bot";

/** What the pass does with a comment it returns. */
export type CommentRoute = "directive" | "assess";

/** One new issue comment for the pass to read. */
export interface CommentIntakeItem {
  ref: string;
  repo: string;
  issueNumber: number;
  commentId: number;
  author: string;
  authorKind: "owner" | "other";
  route: CommentRoute;
  createdAt: string;
  url: string;
  bodyExcerpt: string;
}

/** Why a new comment was not returned, counted per reason. */
export interface CommentSkipCounts {
  bot: number;
  agent: number;
  closedIssue: number;
  pullRequest: number;
  unknownIssue: number;
}

export interface CommentSelection {
  items: CommentIntakeItem[];
  skipped: CommentSkipCounts;
}

/** The issue number a comment belongs to, from its `issue_url`. */
export function commentIssueNumber(obj: RawComment): number | null {
  if (typeof obj?.issue_url !== "string") return null;
  const m = /\/issues\/(\d+)$/.exec(obj.issue_url);
  return m ? Number(m[1]) : null;
}

/** True for well-formed comment rows. */
export function isIntakeComment(obj: RawComment): boolean {
  if (obj == null || typeof obj !== "object") return false;
  return typeof obj.id === "number" && isValidIsoTimestamp(obj.created_at) && commentIssueNumber(obj) != null;
}

function commentLogin(obj: RawComment): { login: string; type: string } {
  const user = obj.user as { login?: unknown; type?: unknown } | null | undefined;
  return {
    login: typeof user?.login === "string" ? user.login : "",
    type: typeof user?.type === "string" ? user.type : "",
  };
}

/** Classify who wrote a comment. Body markers win over the login. */
export function classifyCommentAuthor(
  obj: RawComment,
  ownerLogins: readonly string[] = INTAKE_OWNER_LOGINS,
): CommentAuthorKind {
  const { login, type } = commentLogin(obj);
  if (type === "Bot" || login.endsWith("[bot]")) return "bot";
  const body = typeof obj.body === "string" ? obj.body : "";
  if (AGENT_COMMENT_MARKERS.some((re) => re.test(body))) return "agent";
  if (ownerLogins.includes(login)) return "owner";
  return "other";
}

/**
 * Select comments created strictly after the watermark on open issues,
 * oldest first. Comments on pull requests, on closed issues, on issues
 * the caller could not resolve, and machine-written comments are
 * counted in `skipped` instead — never silently dropped.
 */
export function selectNewComments(
  repo: string,
  objs: RawComment[],
  watermark: string,
  issues: ReadonlyMap<number, IssueFacts>,
  ownerLogins: readonly string[] = INTAKE_OWNER_LOGINS,
): CommentSelection {
  const mark = Date.parse(watermark);
  const skipped: CommentSkipCounts = { bot: 0, agent: 0, closedIssue: 0, pullRequest: 0, unknownIssue: 0 };
  const items: CommentIntakeItem[] = [];
  const seen = new Set<number>();
  for (const obj of objs) {
    if (!isIntakeComment(obj)) continue;
    if (Date.parse(obj.created_at as string) <= mark) continue;
    const commentId = obj.id as number;
    if (seen.has(commentId)) continue;
    seen.add(commentId);
    const issueNumber = commentIssueNumber(obj)!;
    const facts = issues.get(issueNumber);
    if (facts == null) {
      skipped.unknownIssue++;
      continue;
    }
    if (facts.isPullRequest) {
      skipped.pullRequest++;
      continue;
    }
    if (!facts.open) {
      skipped.closedIssue++;
      continue;
    }
    const kind = classifyCommentAuthor(obj, ownerLogins);
    if (kind === "bot" || kind === "agent") {
      skipped[kind]++;
      continue;
    }
    const body = typeof obj.body === "string" ? obj.body : "";
    items.push({
      ref: `${repo}#${issueNumber}`,
      repo,
      issueNumber,
      commentId,
      author: commentLogin(obj).login,
      authorKind: kind,
      route: kind === "owner" ? "directive" : "assess",
      createdAt: obj.created_at as string,
      url: typeof obj.html_url === "string" ? obj.html_url : `https://github.com/${repo}/issues/${issueNumber}`,
      bodyExcerpt: body.slice(0, 500),
    });
  }
  items.sort((a, b) => (a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : a.commentId - b.commentId));
  return { items, skipped };
}
