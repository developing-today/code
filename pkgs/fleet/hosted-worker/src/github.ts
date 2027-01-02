// The GitHub write seam + the hosted rotation point (#12585;
// design §3.1, §2).
//
// Hosted, every GitHub write goes through a verb that can stamp —
// there is no raw passthrough — and the write itself is performed by
// the service through the fleet App's installation-token rotation,
// held as Worker secrets. That is #9016's "one rotation point"
// property, relocated server-side: callers never see a GitHub token.
//
// The rotation mirrors the native fleet gh semantics (#8887, design
// §1): installation tokens are tried in order, and a rate-limit or
// permission refusal fails over to the next installation; any other
// failure surfaces. Repo-scoped reads also fail over on 404 (#32398):
// repository visibility is per-installation (the production rotation
// spans two orgs), so one installation's 404 is not an answer for a
// repo another installation can see — only an all-installations 404
// is final, and list reads surface it as an error, never a silent
// empty page. Tokens are minted per installation from an App
// JWT (RS256, WebCrypto) exchanged at GitHub's access_tokens
// endpoint, and cached until shortly before expiry. The App's
// private key is configuration referenced by name only (see
// config.ts: GITHUB_APP_*), parsed to bytes there, never logged.
//
// SEAM: the writer is an interface with a fixture implementation —
// the TenancyDirectory / SessionRegistry idiom. The Worker wires the
// rotation writer when App configuration is present and the fixture
// otherwise (local/dev semantics; this package is not deployed — see
// wrangler.toml). Tests inject either, plus a fake fetch for the
// rotation writer, so no test touches the network.

import {
  DEFAULT_GITHUB_POOL_ORDER,
  type GitHubAppConfig,
  type GitHubAppSlug,
  type GitHubCredentialPoolConfig,
} from "./config.ts";
import { FailClosed } from "./errors.ts";

export interface GitHubCreateInput {
  /** "owner/name" — a claim the CLI assembles (design §3.2). */
  repo: string;
  kind: "issue" | "pr";
  title: string;
  /** The full body, Metadata block already stamped in. */
  body: string;
  /** PR only: the head branch claim (design §3.2). */
  head?: string;
  /** PR only: the base branch claim. */
  base?: string;
}

export interface GitHubCreatedItem {
  number: number;
  url: string;
}

export interface GitHubWriter {
  createItem(input: GitHubCreateInput): Promise<GitHubCreatedItem>;
}

/** One GitHub item as the query surface reads it (#12587): identity
 * plus the current body text, from which the Metadata block is
 * parsed. The optional fields are the ingestion check's
 * ascertainment inputs (#12590; #9060 §16: native parent marks,
 * labels, milestone, timestamps, actor) — the query door ignores
 * them; both implementations populate what the underlying read
 * carries and leave the rest undefined. */
export interface GitHubItem {
  repo: string;
  kind: "issue" | "pr";
  number: number;
  url: string;
  body: string;
  /** The item's current title. */
  title?: string;
  /** "open" | "closed" (a merged PR reads closed). */
  state?: string;
  /** Current label names. */
  labels?: string[];
  /** Milestone title, or null when unmilestoned. */
  milestone?: string | null;
  /** The item author's login (the §16 "actor" ascertainment). */
  authorLogin?: string | null;
  /** The item's creation time (ISO 8601). */
  createdAt?: string | null;
  /** PRs only: true when the PR is merged. Report-only for the
   * ingestion check — retroactive completion (§16) treats every
   * closed item as a valid target, merged or not. */
  merged?: boolean;
}

/** The body-edit seam for ingestion's write-back (#12590; #9060
 * §16): an item lacking a Metadata block gets the ascertained block
 * written back to its body "where the fleet has write access". A
 * refusal (no write access, item gone) is a thrown error the check
 * records as a named outcome — the DB row is already stored by
 * then, so a refused write-back never loses the record. The App
 * rotation class implements it as a PATCH through the same
 * failover rule as every write; the fixture implements it over
 * its recorded items. */
export interface GitHubBodyEditor {
  updateItemBody(repo: string, kind: "issue" | "pr", number: number, body: string): Promise<void>;
}

/** The GitHub read seam for the query surface (#12587; #9060 §13's
 * fallback + §15's body-vs-DB divergence check). The query door
 * reads bodies through this interface only: the current body is what
 * a hand-edit changes, so divergence can only be judged against a
 * fresh read, never against the writer's memory of the create. The
 * App rotation class below implements it over the same installation
 * tokens as the writes; the fixture writer implements it over its
 * recorded items (mutating a recorded body is how a test simulates
 * a hand-edit). */
export interface GitHubItemSource {
  /** The item's current state, or null when GitHub has no such
   * item (or it is not visible to the rotation). */
  getItem(repo: string, kind: "issue" | "pr", number: number): Promise<GitHubItem | null>;
  /** Every item in the repo (issues and PRs, any state), for the
   * not-yet-ingested fallback scan. Bounded: the App implementation
   * follows at most MAX_LIST_PAGES pages of 100. */
  listItems(repo: string): Promise<GitHubItem[]>;
}

/** The comment + label seam for the queue door's fallback-claim
 * protocol (#12589): when the queue backend is down, an issue's
 * comments carry the claim, so the hosted door performs the
 * protocol as a service over this surface — marker comments read
 * in order, claim/heartbeat/release comments posted, queue labels
 * flipped. The native CLI performs the same protocol through gh;
 * the marker format is shared, so both writings read identically.
 * listIssueComments is bounded like the native reader: at most
 * MAX_COMMENT_PAGES pages of 100, and a further page is a thrown
 * transport error, never a silently truncated marker set (a
 * truncated fold could crown the wrong holder). */
export interface GitHubCommentSurface {
  listIssueComments(repo: string, number: number): Promise<{ body: string }[]>;
  postIssueComment(repo: string, number: number, body: string): Promise<{ url: string }>;
  editIssueLabels(repo: string, number: number, add: string[], remove: string[]): Promise<void>;
}

/** Page cap for the fallback marker read (100 comments/page): the
 * native reader's bound, kept identical so both doors refuse the
 * same oversized threads. */
export const MAX_COMMENT_PAGES = 10;

/** One option of a project single-select field. */
export interface ProjectFieldOption {
  id: string;
  name: string;
}

/** A project single-select field with its options, ids resolved —
 * the resolution callers of `gh project` do by hand from
 * `gh project field-list` output, done once server-side. */
export interface ProjectSelectField {
  id: string;
  name: string;
  options: ProjectFieldOption[];
}

/** One project item as the sync door reads it: the item id, the
 * content it points at, and its current single-select values by
 * field name (an absent key is an unset field). */
export interface ProjectItemState {
  itemId: string;
  repo: string;
  kind: "issue" | "pr";
  number: number;
  values: Record<string, string>;
}

/** A project's sync-relevant state: identity, single-select
 * fields, and items. The door reads this once per request and
 * tracks its own writes against the snapshot as ops apply. */
export interface GitHubProjectState {
  projectId: string;
  owner: string;
  number: number;
  fields: ProjectSelectField[];
  items: ProjectItemState[];
}

/** The GitHub Projects seam for the sync door (#12591; design
 * §7.2): project-reconcile.sh's write set (item adds, single-select
 * field sets)
 * as typed surface calls executed over the rotation, replacing
 * per-call `gh project item-add` / `gh project item-edit`
 * invocations. Reads and writes alike go through the rotation's
 * failover rule; writes are single mutations, never batched —
 * the native retry-safety rule (a batched GraphQL mutation can
 * partially land, so replay could duplicate the part that did).
 * The fixture implements the surface over seeded projects; the
 * App rotation class implements it over GraphQL. */
export interface GitHubProjectSurface {
  /** The project's current state, or null when no project with
   * that owner/number is visible to the rotation. */
  getProjectState(owner: string, number: number): Promise<GitHubProjectState | null>;
  /** The content node id for an issue/PR, or null when GitHub
   * has no such item (or it is not visible to the rotation). */
  resolveContentId(repo: string, kind: "issue" | "pr", number: number): Promise<string | null>;
  /** Add content to the project; returns the new item's id. */
  addProjectItem(projectId: string, contentId: string): Promise<{ itemId: string }>;
  /** Set one single-select field value on one item. */
  setProjectItemSingleSelect(projectId: string, itemId: string, fieldId: string, optionId: string): Promise<void>;
}

// --- Hosted MCP GitHub App surface (#32235: F23, F24, F25) ---

export const PROTECTED_LABELS = ["held", "user/owned", "do-not-auto-edit", "do-not-merge"] as const;

export const ALLOWLISTED_WORKFLOWS = [
  "fleet-hosted-worker-tests.yml",
  "mcpx-worker-tests.yml",
  "github-backup-tests.yml",
  "github-ci-worker-tests.yml",
  "fleet-command.yml",
] as const;

export const MAX_DIFF_FILES = 100;
export const MAX_LOG_EXCERPT_BYTES = 4096;
export const MAX_ETAG_CACHE_ENTRIES = 256;
export const MAX_COOLDOWN_MS = 15 * 60 * 1000;
export const MAX_WORKFLOW_INPUTS = 10;
export const MAX_WORKFLOW_INPUT_VALUE_LEN = 256;
export const DEFAULT_FILE_CONTENT_MAX_BYTES = 65_536;
export const MAX_FILE_CONTENT_BYTES = 262_144;
export const MAX_DISPATCH_POLL_MS = 30_000;
export const DEFAULT_DISPATCH_POLL_INTERVAL_MS = 500;

const REPO_NAME_RE = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;
const SAFE_BRANCH_REF_RE = /^[A-Za-z0-9._/-]{1,128}$/;
const SHA_HEX_RE = /^[0-9a-f]{40}$/i;
const FORBIDDEN_INPUT_KEY_RE =
  /(?:^|[_-])(token|secret|password|passwd|apikey|api_key|private[_-]?key|auth|authorization|cookie|credential|pat|cmd|command|shell|exec|script|eval|run)(?:$|[_-])|(ghtoken|githubtoken|authtoken|oauthtoken|mytoken|secretkey|apisecret|clientsecret|sessioncookie|apitoken|apikey|privatekey|credential|passwd|accesskey)/i;
const SECRET_VALUE_RE =
  /(ghp_[A-Za-z0-9]{20,}|gho_[A-Za-z0-9]{20,}|ghs_[A-Za-z0-9]{20,}|ghu_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|AKIA[0-9A-Z]{16}|sk-[A-Za-z0-9_-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----)/;
const SHELL_META_RE = /[\0\r\n\x0b\x0c\u2028\u2029;|&`<>]|\$\(|\$\{|\uff04/;

export function validateRepoName(repo: string): void {
  if (!REPO_NAME_RE.test(repo)) {
    throw new FailClosed(400, "invalid_repo", `invalid repository name: ${repo}`);
  }
  const parts = repo.split("/");
  if (parts.length !== 2 || parts.includes(".") || parts.includes("..")) {
    throw new FailClosed(400, "invalid_repo", `invalid repository name: ${repo}`);
  }
}

export function validateGitRef(ref: string): void {
  if (!ref || ref.trim() !== ref) {
    throw new FailClosed(400, "invalid_workflow_input", "workflow ref must be a non-empty trimmed string");
  }
  if (SHA_HEX_RE.test(ref)) return;
  if (
    !SAFE_BRANCH_REF_RE.test(ref) ||
    ref.includes("..") ||
    ref.startsWith("/") ||
    ref.endsWith("/") ||
    ref.includes("//")
  ) {
    throw new FailClosed(400, "invalid_workflow_input", `unsafe workflow ref: ${ref}`);
  }
}

export function normalizeRepoPath(rawPath: string): string {
  const trimmed = rawPath.trim().replace(/^\/+/, "");
  if (!trimmed || trimmed.includes("\0") || trimmed.includes("\\")) {
    throw new FailClosed(400, "invalid_path", "repository file path is invalid");
  }
  const segments = trimmed.split("/");
  if (segments.some((s) => s === "" || s === "." || s === "..")) {
    throw new FailClosed(400, "invalid_path", "repository file path must not contain empty or traversal segments");
  }
  return segments.join("/");
}

function decodeBase64Utf8(b64: string): string {
  const cleaned = b64.replace(/\s+/g, "");
  const bin = atob(cleaned);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return new TextDecoder("utf-8", { fatal: false }).decode(bytes);
}

const WORKFLOW_FILE_RE = /^[A-Za-z0-9._-]{1,128}\.ya?ml$/;

export function validateWorkflowDispatch(input: GitHubDispatchWorkflowInput, allowAnyWorkflow = false): void {
  if (!allowAnyWorkflow) {
    if (!(ALLOWLISTED_WORKFLOWS as readonly string[]).includes(input.workflowId)) {
      throw new FailClosed(
        403,
        "workflow_not_allowlisted",
        `workflow ${input.workflowId} is not in the Fleet MCP allowlist`,
      );
    }
  } else if (!WORKFLOW_FILE_RE.test(input.workflowId) || input.workflowId.includes("..")) {
    throw new FailClosed(400, "invalid_workflow_id", `invalid workflow filename: ${input.workflowId}`);
  }
  validateGitRef(input.ref);
  if (input.inputs !== undefined) {
    if (typeof input.inputs !== "object" || input.inputs === null || Array.isArray(input.inputs)) {
      throw new FailClosed(400, "invalid_workflow_input", "workflow inputs must be a flat string object");
    }
    const entries = Object.entries(input.inputs);
    if (entries.length > MAX_WORKFLOW_INPUTS) {
      throw new FailClosed(400, "invalid_workflow_input", `workflow inputs exceed max of ${MAX_WORKFLOW_INPUTS}`);
    }
    for (const [k, v] of entries) {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(k)) {
        throw new FailClosed(400, "invalid_workflow_input", `invalid workflow input key: ${k}`);
      }
      if (FORBIDDEN_INPUT_KEY_RE.test(k)) {
        throw new FailClosed(403, "workflow_input_forbidden", `forbidden workflow input key: ${k}`);
      }
      if (typeof v !== "string") {
        throw new FailClosed(400, "invalid_workflow_input", `workflow input ${k} must be a string`);
      }
      if (v.length > MAX_WORKFLOW_INPUT_VALUE_LEN) {
        throw new FailClosed(400, "invalid_workflow_input", `workflow input ${k} exceeds max length`);
      }
      if (SECRET_VALUE_RE.test(v)) {
        throw new FailClosed(403, "workflow_input_forbidden", `workflow input ${k} appears to contain a secret`);
      }
      if (SHELL_META_RE.test(v)) {
        throw new FailClosed(403, "workflow_input_forbidden", `workflow input ${k} contains forbidden shell syntax`);
      }
    }
  }
}

export function redactSecrets(text: string): string {
  return text
    .replace(/-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g, "[REDACTED_PRIVATE_KEY]")
    .replace(/\b(ghp|gho|ghs|ghu|ghr)_[A-Za-z0-9]{16,}\b/g, "[REDACTED_GH_TOKEN]")
    .replace(/\bgithub_pat_[A-Za-z0-9_]{16,}\b/g, "[REDACTED_GH_PAT]")
    .replace(/\bAKIA[0-9A-Z]{16}\b/g, "[REDACTED_AWS_KEY]")
    .replace(/\bsk-[A-Za-z0-9_-]{20,}\b/g, "[REDACTED_API_KEY]")
    .replace(/(Bearer\s+)[A-Za-z0-9._~+/-]{12,}=*/gi, "$1[REDACTED]")
    .replace(/((?:token|secret|password|api_key|apikey)\s*[=:]\s*)[^\s"',;]{8,}/gi, "$1[REDACTED]");
}

function truncateUtf8(text: string, maxBytes: number): { text: string; truncated: boolean; byteLength: number } {
  const enc = new TextEncoder();
  const bytes = enc.encode(text);
  if (bytes.byteLength <= maxBytes) {
    return { text, truncated: false, byteLength: bytes.byteLength };
  }
  const sliced = new TextDecoder("utf-8", { fatal: false }).decode(bytes.subarray(0, maxBytes));
  return { text: sliced, truncated: true, byteLength: bytes.byteLength };
}

export interface GitHubRateLimit {
  remaining: number;
  limit: number;
  resetAt: string | null;
  used: number;
}

export interface GitHubBranch {
  name: string;
  sha: string;
  protected: boolean;
}

export interface GitHubPullRequestSummary {
  number: number;
  title: string;
  state: string;
  draft: boolean;
  merged: boolean;
  mergedAt: string | null;
  headRef: string;
  headSha: string;
  baseRef: string;
  baseSha: string;
  headRepo: string | null;
  isFork: boolean;
  labels: string[];
  author: string | null;
  htmlUrl: string;
  updatedAt: string | null;
}

export interface GitHubPullRequestDetail extends GitHubPullRequestSummary {
  body: string;
  mergeable: boolean | null;
  mergeableState: string | null;
}

export interface GitHubDiffFile {
  filename: string;
  status: string;
  additions: number;
  deletions: number;
  changes: number;
}

export interface GitHubPullRequestDiffSummary {
  number: number;
  filesCount: number;
  additions: number;
  deletions: number;
  changes: number;
  truncated: boolean;
  files: GitHubDiffFile[];
}

export interface GitHubCredentialIdentity {
  legKey: string;
  kind: "github_app" | "personal";
  appSlug?: GitHubAppSlug;
  installationId?: number | null;
  actor: string;
}

export interface GitHubReadMeta {
  source: "github_live" | "github_cache";
  stale: boolean;
  generatedAt: string;
  etag: string | null;
  rateLimit: GitHubRateLimit | null;
  identity?: GitHubCredentialIdentity;
}

export interface GitHubReadResult<T> {
  data: T;
  meta: GitHubReadMeta;
}

export interface GitHubPaginatedResult<T> {
  items: T[];
  page: number;
  perPage: number;
  hasNext: boolean;
  meta: GitHubReadMeta;
}

export interface GitHubListOpts {
  perPage?: number;
  page?: number;
  limit?: number;
  bypassCache?: boolean;
}

export interface GitHubListPullsOpts extends GitHubListOpts {
  state?: "open" | "closed" | "all";
}

export interface GitHubListIssuesOpts extends GitHubListOpts {
  state?: "open" | "closed" | "all";
}

export interface GitHubListCommitsOpts extends GitHubListOpts {
  sha?: string;
  path?: string;
}

export interface GitHubFileContentOpts {
  ref?: string;
  maxBytes?: number;
  bypassCache?: boolean;
}

export interface GitHubCommitSummary {
  sha: string;
  message: string;
  authorName: string | null;
  authorLogin: string | null;
  authorDate: string | null;
  htmlUrl: string | null;
  parents: string[];
}

export interface GitHubCommitDetail extends GitHubCommitSummary {
  stats: { additions: number; deletions: number; total: number } | null;
  files: GitHubDiffFile[];
  truncated: boolean;
}

export interface GitHubFileContent {
  path: string;
  ref: string | null;
  sha: string;
  size: number;
  encoding: "utf-8" | "base64" | "none";
  content: string;
  truncated: boolean;
}

export interface GitHubIssueComment {
  id: number;
  body: string;
  author: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  htmlUrl: string | null;
}

export interface GitHubPullRequestComment {
  id: number;
  body: string;
  author: string | null;
  path: string | null;
  line: number | null;
  side: string | null;
  commitId: string | null;
  inReplyToId: number | null;
  createdAt: string | null;
  updatedAt: string | null;
  htmlUrl: string | null;
}

export interface GitHubPullRequestReview {
  id: number;
  state: string;
  body: string;
  author: string | null;
  commitId: string | null;
  submittedAt: string | null;
  htmlUrl: string | null;
}

export interface GitHubCheckRun {
  id: number;
  name: string;
  status: string;
  conclusion: string | null;
  headSha: string | null;
  startedAt: string | null;
  completedAt: string | null;
  htmlUrl: string | null;
  outputTitle: string | null;
  outputSummary: string | null;
}

export interface GitHubCommitStatus {
  context: string;
  state: string;
  description: string | null;
  targetUrl: string | null;
  updatedAt: string | null;
}

export interface GitHubChecksSummary {
  ref: string;
  combinedState: string | null;
  totalCount: number;
  checkRuns: GitHubCheckRun[];
  statuses: GitHubCommitStatus[];
}

export interface GitHubIssueGraphRef {
  number: number;
  repo: string;
  title: string | null;
  state: string | null;
  htmlUrl: string | null;
}

export interface GitHubIssueGraph {
  number: number;
  parent: GitHubIssueGraphRef | null;
  subIssues: GitHubIssueGraphRef[];
  blockedBy: GitHubIssueGraphRef[];
  blocking: GitHubIssueGraphRef[];
}

export interface GitHubWorkflowRunArtifact {
  id: number;
  name: string;
  sizeInBytes: number;
  expired: boolean;
  createdAt: string | null;
  updatedAt: string | null;
  expiresAt: string | null;
  workflowRunId: number | null;
  workflowRunHeadSha: string | null;
}

export interface GitHubCreateIssueInput {
  title: string;
  body?: string;
  labels?: string[];
}

export interface GitHubUpdateIssueInput {
  title?: string;
  body?: string;
  state?: "open" | "closed";
  stateReason?: "completed" | "not_planned" | "reopened";
  labels?: string[];
}

export interface GitHubIssueMutationResult extends GitHubItem {
  identity?: GitHubCredentialIdentity;
}

export interface GitHubCommentResult {
  url: string;
  id?: number;
  identity?: GitHubCredentialIdentity;
}

export interface GitHubCreatePullRequestReviewInput {
  expectedHeadSha: string;
  event: "APPROVE" | "REQUEST_CHANGES" | "COMMENT";
  body?: string;
}

export interface GitHubPullRequestReviewResult {
  id: number | null;
  state: string;
  body: string;
  author: string | null;
  commitId: string | null;
  submittedAt: string | null;
  htmlUrl: string | null;
  identity?: GitHubCredentialIdentity;
}

export interface GitHubCreatePullRequestInput {
  title: string;
  body: string;
  head: string;
  base: string;
  draft?: boolean;
}

export interface GitHubUpdatePullRequestInput {
  title?: string;
  body?: string;
  state?: "open" | "closed";
}

export interface GitHubMergePullRequestInput {
  expectedHeadSha: string;
  mergeMethod?: "merge" | "squash" | "rebase";
  commitTitle?: string;
}

export interface GitHubMergeResult {
  merged: boolean;
  sha: string | null;
  message: string;
  readbackConfirmed: boolean;
  pr: GitHubPullRequestDetail;
  identity?: GitHubCredentialIdentity;
}

export interface GitHubDispatchWorkflowInput {
  workflowId: string;
  ref: string;
  inputs?: Record<string, string>;
  /** Optional bounded window (ms) to match the dispatched run + jobs. */
  pollForRunMs?: number;
  /** Optional poll interval (ms) while matching the dispatched run. */
  pollIntervalMs?: number;
}

export interface GitHubDispatchWorkflowResult {
  dispatched: true;
  repo: string;
  workflowId: string;
  ref: string;
  runId: number | null;
  runUrl: string | null;
  jobIds?: number[];
  headSha?: string | null;
  matchStatus?: "matched" | "pending";
  identity?: GitHubCredentialIdentity;
}

export interface GitHubWorkflowRun {
  id: number;
  name: string | null;
  status: string | null;
  conclusion: string | null;
  headSha: string | null;
  headBranch: string | null;
  htmlUrl: string | null;
  createdAt: string | null;
  updatedAt: string | null;
  event: string | null;
}

export interface GitHubWorkflowRunLogsSummary {
  runId: number;
  status: string | null;
  conclusion: string | null;
  excerpt: string;
  byteLength: number;
  truncated: boolean;
  jobsCount: number;
  logSource: "jobs_summary" | "logs_archive_unavailable" | "logs_text";
}

export interface CachedHttpEntry {
  etag: string | null;
  status: number;
  bodyText: string;
  linkHeader: string | null;
  cachedAtMs: number;
  rateLimit: GitHubRateLimit | null;
}

export interface GitHubEtagCache {
  get(key: string): Promise<CachedHttpEntry | null> | CachedHttpEntry | null;
  set(key: string, entry: CachedHttpEntry): Promise<void> | void;
}

export class MemoryEtagCache implements GitHubEtagCache {
  private readonly entries = new Map<string, CachedHttpEntry>();
  private readonly maxEntries: number;

  constructor(maxEntries: number = MAX_ETAG_CACHE_ENTRIES) {
    this.maxEntries = maxEntries;
  }

  get(key: string): CachedHttpEntry | null {
    const entry = this.entries.get(key);
    if (!entry) return null;
    // Refresh insertion order for basic LRU eviction.
    this.entries.delete(key);
    this.entries.set(key, entry);
    return entry;
  }

  set(key: string, entry: CachedHttpEntry): void {
    if (this.entries.has(key)) this.entries.delete(key);
    this.entries.set(key, entry);
    while (this.entries.size > this.maxEntries) {
      const oldest = this.entries.keys().next().value;
      if (oldest === undefined) break;
      this.entries.delete(oldest);
    }
  }
}

/** Minimal KV namespace surface for optional ETag response caching. */
export interface EtagKvNamespaceLike {
  get(key: string): Promise<string | null>;
  put(key: string, value: string, options?: { expirationTtl?: number }): Promise<void>;
}

/** Optional KV-backed ETag cache for sharing cached GitHub responses across isolates.
 * Best-effort: cache read/write errors degrade to a cache miss instead of failing reads. */
export class KvEtagCache implements GitHubEtagCache {
  private readonly kv: EtagKvNamespaceLike;
  private readonly keyPrefix: string;
  private readonly ttlSeconds: number;

  constructor(kv: EtagKvNamespaceLike, opts: { keyPrefix?: string; ttlSeconds?: number } = {}) {
    this.kv = kv;
    this.keyPrefix = opts.keyPrefix ?? "gh_etag:";
    this.ttlSeconds = opts.ttlSeconds ?? 3600;
  }

  private async kvKey(url: string): Promise<string> {
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(url));
    const hex = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
    return `${this.keyPrefix}${hex}`;
  }

  async get(key: string): Promise<CachedHttpEntry | null> {
    try {
      const raw = await this.kv.get(await this.kvKey(key));
      if (!raw) return null;
      const parsed = JSON.parse(raw) as Partial<CachedHttpEntry>;
      if (
        typeof parsed.status !== "number" ||
        typeof parsed.bodyText !== "string" ||
        typeof parsed.cachedAtMs !== "number"
      ) {
        return null;
      }
      return {
        etag: typeof parsed.etag === "string" ? parsed.etag : null,
        status: parsed.status,
        bodyText: parsed.bodyText,
        linkHeader: typeof parsed.linkHeader === "string" ? parsed.linkHeader : null,
        cachedAtMs: parsed.cachedAtMs,
        rateLimit: parsed.rateLimit ?? null,
      };
    } catch {
      return null;
    }
  }

  async set(key: string, entry: CachedHttpEntry): Promise<void> {
    try {
      await this.kv.put(await this.kvKey(key), JSON.stringify(entry), { expirationTtl: this.ttlSeconds });
    } catch {
      // Cache writes are best-effort; never fail a live GitHub read.
    }
  }
}

export interface GitHubMcpSurface {
  listBranches(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<GitHubBranch>>;
  listCommits(repo: string, opts?: GitHubListCommitsOpts): Promise<GitHubPaginatedResult<GitHubCommitSummary>>;
  getCommit(
    repo: string,
    ref: string,
    opts?: { bypassCache?: boolean },
  ): Promise<GitHubReadResult<GitHubCommitDetail | null>>;
  getFileContent(
    repo: string,
    path: string,
    opts?: GitHubFileContentOpts,
  ): Promise<GitHubReadResult<GitHubFileContent | null>>;
  listPullRequests(repo: string, opts?: GitHubListPullsOpts): Promise<GitHubPaginatedResult<GitHubPullRequestSummary>>;
  getPullRequest(
    repo: string,
    number: number,
    opts?: { bypassCache?: boolean },
  ): Promise<GitHubReadResult<GitHubPullRequestDetail | null>>;
  getPullRequestDiffSummary(
    repo: string,
    number: number,
    opts?: { bypassCache?: boolean },
  ): Promise<GitHubReadResult<GitHubPullRequestDiffSummary | null>>;
  listPullRequestComments(
    repo: string,
    number: number,
    opts?: GitHubListOpts,
  ): Promise<GitHubPaginatedResult<GitHubPullRequestComment>>;
  listPullRequestReviews(
    repo: string,
    number: number,
    opts?: GitHubListOpts,
  ): Promise<GitHubPaginatedResult<GitHubPullRequestReview>>;
  listCheckRuns(
    repo: string,
    ref: string,
    opts?: GitHubListOpts,
  ): Promise<GitHubReadResult<GitHubChecksSummary | null>>;
  listIssues(repo: string, opts?: GitHubListIssuesOpts): Promise<GitHubPaginatedResult<GitHubItem>>;
  getIssue(
    repo: string,
    number: number,
    opts?: { bypassCache?: boolean },
  ): Promise<GitHubReadResult<GitHubItem | null>>;
  listIssueCommentsMcp(
    repo: string,
    number: number,
    opts?: GitHubListOpts,
  ): Promise<GitHubPaginatedResult<GitHubIssueComment>>;
  getIssueGraph(
    repo: string,
    number: number,
    opts?: { bypassCache?: boolean },
  ): Promise<GitHubReadResult<GitHubIssueGraph | null>>;
  listWorkflowRunArtifacts(
    repo: string,
    runId: number,
    opts?: GitHubListOpts,
  ): Promise<GitHubPaginatedResult<GitHubWorkflowRunArtifact>>;
  getRateLimit(): Promise<GitHubRateLimit>;
  createIssue(repo: string, input: GitHubCreateIssueInput): Promise<GitHubIssueMutationResult>;
  updateIssue(repo: string, number: number, input: GitHubUpdateIssueInput): Promise<GitHubIssueMutationResult>;
  postIssueCommentMcp(repo: string, number: number, body: string): Promise<GitHubCommentResult>;
  createPullRequest(repo: string, input: GitHubCreatePullRequestInput): Promise<GitHubPullRequestDetail>;
  updatePullRequest(
    repo: string,
    number: number,
    input: GitHubUpdatePullRequestInput,
  ): Promise<GitHubPullRequestDetail>;
  postPullRequestComment(repo: string, number: number, body: string): Promise<GitHubCommentResult>;
  createPullRequestReview(
    repo: string,
    number: number,
    input: GitHubCreatePullRequestReviewInput,
  ): Promise<GitHubPullRequestReviewResult>;
  mergePullRequest(repo: string, number: number, input: GitHubMergePullRequestInput): Promise<GitHubMergeResult>;
  createBranch(
    repo: string,
    input: { branch: string; fromSha: string },
  ): Promise<{ ref: string; sha: string; url: string }>;
  putFile(
    repo: string,
    input: { path: string; branch: string; message: string; content: string; sha?: string },
  ): Promise<{ path: string; branch: string; commitSha: string; contentSha: string; htmlUrl: string }>;
  createCommit(
    repo: string,
    input: {
      branch: string;
      message: string;
      files: Array<{
        path: string;
        content?: string;
        delete?: boolean;
        encoding?: "utf-8" | "base64";
        mode?: "100644" | "100755" | "120000";
      }>;
      expectedHeadSha?: string;
      createBranchFrom?: string;
      author?: { name: string; email: string; date?: string };
    },
  ): Promise<{
    branch: string;
    commitSha: string;
    treeSha: string;
    parentSha: string;
    htmlUrl: string;
    createdBranch?: boolean;
  }>;
  pushCommits?(
    repo: string,
    input: {
      branch: string;
      commits: Array<{
        message: string;
        files: Array<{
          path: string;
          content?: string;
          delete?: boolean;
          encoding?: "utf-8" | "base64";
          mode?: "100644" | "100755" | "120000";
        }>;
        author?: { name: string; email: string; date?: string };
      }>;
      createBranchFrom?: string;
      expectedHeadSha?: string;
    },
  ): Promise<{
    branch: string;
    createdBranch: boolean;
    baseSha: string;
    headSha: string;
    commits: Array<{ commitSha: string; treeSha: string; parentSha: string; message: string; htmlUrl: string }>;
  }>;
  proxyGitSmartHttp?(
    repo: string,
    req: {
      service: "git-upload-pack" | "git-receive-pack";
      endpoint: "info/refs" | "git-upload-pack" | "git-receive-pack";
      method: "GET" | "POST";
      body?: Uint8Array;
      contentType?: string;
      accept?: string;
    },
  ): Promise<{
    status: number;
    contentType: string;
    body: Uint8Array;
    identity: GitHubCredentialIdentity;
  }>;
  deleteBranch(repo: string, branch: string): Promise<{ ref: string; deleted: true }>;
  dispatchWorkflow(
    repo: string,
    input: GitHubDispatchWorkflowInput,
    opts?: { allowAnyWorkflow?: boolean },
  ): Promise<GitHubDispatchWorkflowResult>;
  getWorkflowRun(repo: string, runId: number): Promise<GitHubWorkflowRun | null>;
  getWorkflowRunLogs(repo: string, runId: number): Promise<GitHubWorkflowRunLogsSummary | null>;
  // M1 GitHub / Git gap methods (optional so existing test doubles stay compatible).
  getRepoMetadata?(repo: string): Promise<GitHubReadResult<Record<string, unknown> | null>>;
  listLabels?(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  editIssueLabelsMcp?(
    repo: string,
    number: number,
    add: string[],
    remove: string[],
  ): Promise<{ number: number; add: string[]; remove: string[]; labels: string[] }>;
  listMilestones?(
    repo: string,
    opts?: GitHubListOpts & { state?: "open" | "closed" | "all" },
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  createMilestone?(
    repo: string,
    input: { title: string; description?: string; state?: "open" | "closed"; dueOn?: string },
  ): Promise<Record<string, unknown>>;
  listAssignees?(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  setIssueAssignees?(
    repo: string,
    number: number,
    assignees: string[],
  ): Promise<{ number: number; assignees: string[] }>;
  listReleases?(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  listTags?(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  compareCommits?(repo: string, base: string, head: string): Promise<GitHubReadResult<Record<string, unknown> | null>>;
  getTree?(
    repo: string,
    ref: string,
    opts?: { recursive?: boolean },
  ): Promise<GitHubReadResult<Record<string, unknown> | null>>;
  searchGitHub?(
    kind: "issues" | "code",
    query: string,
    opts?: GitHubListOpts,
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  listWorkflows?(repo: string, opts?: GitHubListOpts): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  listWorkflowRuns?(
    repo: string,
    opts?: GitHubListOpts & { workflowId?: string; branch?: string; status?: string },
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  listWorkflowRunJobs?(repo: string, runId: number): Promise<GitHubPaginatedResult<Record<string, unknown>>>;
  rerunWorkflowRun?(repo: string, runId: number): Promise<{ runId: number; rerunRequested: true }>;
  cancelWorkflowRun?(repo: string, runId: number): Promise<{ runId: number; cancelRequested: true }>;
  getRateLimitFull?(): Promise<Record<string, unknown>>;
  listOrgs?(): Promise<GitHubOrgRecord[]>;
}

export interface GitHubOrgRecord {
  login: string;
  id: number | null;
  type: string;
  app_slug?: string;
  installation_id?: number;
  repositories_url?: string;
}

export function parseRateLimitHeaders(headers: Headers): GitHubRateLimit | null {
  const remRaw = headers.get("x-ratelimit-remaining");
  const limRaw = headers.get("x-ratelimit-limit");
  if (remRaw === null && limRaw === null) return null;
  const remaining = remRaw !== null ? Number(remRaw) : Number.NaN;
  const limit = limRaw !== null ? Number(limRaw) : Number.NaN;
  if (!Number.isFinite(remaining) || !Number.isFinite(limit)) return null;
  const resetRaw = headers.get("x-ratelimit-reset");
  const resetSec = resetRaw !== null ? Number(resetRaw) : Number.NaN;
  const usedRaw = headers.get("x-ratelimit-used");
  const usedParsed = usedRaw !== null ? Number(usedRaw) : Number.NaN;
  return {
    remaining,
    limit,
    resetAt: Number.isFinite(resetSec) && resetSec > 0 ? new Date(resetSec * 1000).toISOString() : null,
    used: Number.isFinite(usedParsed) ? usedParsed : Math.max(0, limit - remaining),
  };
}

export function parseRetryAfterMs(headers: Headers, nowMs: number): number | null {
  const retryAfter = headers.get("retry-after");
  if (retryAfter !== null && retryAfter.trim() !== "") {
    const trimmed = retryAfter.trim();
    if (/^\d+$/.test(trimmed)) {
      return Math.min(MAX_COOLDOWN_MS, Math.max(0, Number(trimmed) * 1000));
    }
    const asDate = Date.parse(trimmed);
    if (Number.isFinite(asDate)) {
      return Math.min(MAX_COOLDOWN_MS, Math.max(0, asDate - nowMs));
    }
  }
  const rem = headers.get("x-ratelimit-remaining");
  const reset = headers.get("x-ratelimit-reset");
  if (rem === "0" && reset !== null && /^\d+$/.test(reset.trim())) {
    const delta = Number(reset.trim()) * 1000 - nowMs;
    return Math.min(MAX_COOLDOWN_MS, Math.max(0, delta));
  }
  return null;
}

function findProtectedLabels(labels: readonly string[]): string[] {
  const lowerProtected = new Set(PROTECTED_LABELS.map((l) => l.trim().toLowerCase()));
  return labels.filter((l) => lowerProtected.has(l.trim().toLowerCase()));
}

/** Fixture writer: records every created item in memory (bodies read
 * back exactly as written, which is how the endpoint's acceptance is
 * checked locally) and numbers items per repo, issues and PRs in one
 * sequence as GitHub does. Also the fixture GitHubItemSource: reads
 * answer from the same recorded items, so a test that mutates a
 * recorded body is simulating a post-create hand-edit on GitHub. */
export class FixtureGitHubWriter
  implements
    GitHubWriter,
    GitHubItemSource,
    GitHubCommentSurface,
    GitHubBodyEditor,
    GitHubProjectSurface,
    GitHubMcpSurface
{
  readonly items: (GitHubCreateInput & GitHubCreatedItem)[] = [];
  /** Comments posted through the fixture surface, in post order —
   * the fallback protocol's whole world in tests. */
  readonly comments: { repo: string; number: number; body: string; url: string }[] = [];
  /** Forced body-edit refusal knob (#12590): when true,
   * updateItemBody throws — how a test simulates an item the
   * fleet has no write access to. */
  failBodyEdits = false;
  private readonly labels = new Map<string, Set<string>>();
  /** The ingestion facts (#12590) recorded per item by seedItem:
   * the GitHubItem fields createItem's input does not carry. */
  private readonly facts = new Map<string, Partial<GitHubItem>>();
  private commentCounter = 0;
  private readonly counters = new Map<string, number>();

  private factKey(repo: string, kind: string, number: number): string {
    return `${repo}#${kind}#${number}`;
  }

  /** Test seeding (not part of any door contract): record an item
   * as if it already existed on GitHub — created outside the
   * service (web UI, plain gh), with the facts the ingestion
   * check ascertains from. Returns the recorded item. */
  seedItem(item: GitHubItem): GitHubItem {
    const url = item.url ?? `https://github.com/${item.repo}/${item.kind === "pr" ? "pull" : "issues"}/${item.number}`;
    const recorded: GitHubItem = { ...item, url };
    this.items.push({
      repo: item.repo,
      kind: item.kind,
      title: item.title ?? "",
      body: item.body,
      number: item.number,
      url,
    });
    this.facts.set(this.factKey(item.repo, item.kind, item.number), { ...recorded });
    const counter = this.counters.get(item.repo) ?? 0;
    if (item.number > counter) this.counters.set(item.repo, item.number);
    return recorded;
  }

  async createItem(input: GitHubCreateInput): Promise<GitHubCreatedItem> {
    const number = (this.counters.get(input.repo) ?? 0) + 1;
    this.counters.set(input.repo, number);
    const url = `https://github.com/${input.repo}/${input.kind === "pr" ? "pull" : "issues"}/${number}`;
    const item = { ...input, number, url };
    this.items.push(item);
    return { number, url };
  }

  private toItem(item: GitHubCreateInput & GitHubCreatedItem): GitHubItem {
    const facts = this.facts.get(this.factKey(item.repo, item.kind, item.number)) ?? {};
    return {
      repo: item.repo,
      kind: item.kind,
      number: item.number,
      url: item.url,
      body: item.body,
      title: facts.title ?? item.title,
      state: facts.state ?? "open",
      labels: facts.labels ?? [],
      milestone: facts.milestone ?? null,
      authorLogin: facts.authorLogin ?? null,
      createdAt: facts.createdAt ?? null,
      merged: facts.merged ?? false,
    };
  }

  async getItem(repo: string, kind: "issue" | "pr", number: number): Promise<GitHubItem | null> {
    const item = this.items.find((i) => i.repo === repo && i.kind === kind && i.number === number);
    if (!item) return null;
    return this.toItem(item);
  }

  async listItems(repo: string): Promise<GitHubItem[]> {
    return this.items.filter((i) => i.repo === repo).map((i) => this.toItem(i));
  }

  async updateItemBody(repo: string, kind: "issue" | "pr", number: number, body: string): Promise<void> {
    if (this.failBodyEdits) {
      throw new Error("fixture GitHub writer: body edit refused (failBodyEdits)");
    }
    const item = this.items.find((i) => i.repo === repo && i.kind === kind && i.number === number);
    if (!item) {
      throw new Error(`fixture GitHub writer: no such item ${repo}#${number}`);
    }
    item.body = body;
  }

  async listIssueComments(repo: string, number: number): Promise<{ body: string }[]> {
    return this.comments.filter((c) => c.repo === repo && c.number === number).map((c) => ({ body: c.body }));
  }

  async postIssueComment(repo: string, number: number, body: string): Promise<{ url: string }> {
    this.commentCounter += 1;
    const url = `https://github.com/${repo}/issues/${number}#issuecomment-${this.commentCounter}`;
    this.comments.push({ repo, number, body, url });
    return { url };
  }

  async editIssueLabels(repo: string, number: number, add: string[], remove: string[]): Promise<void> {
    const key = `${repo}#${number}`;
    const set = this.labels.get(key) ?? new Set<string>();
    for (const label of add) set.add(label);
    for (const label of remove) set.delete(label);
    this.labels.set(key, set);
  }

  /** The fixture's current label set for an issue (test reads). */
  labelsFor(repo: string, number: number): string[] {
    return [...(this.labels.get(`${repo}#${number}`) ?? new Set<string>())].sort();
  }

  // --- The project surface (#12591): seeded projects in memory.

  private readonly projects = new Map<string, GitHubProjectState>();
  private projectItemCounter = 0;

  private projectKey(owner: string, number: number): string {
    return `${owner}#${number}`;
  }

  /** Content ids in fixture-land are minted by resolveContentId
   * from the recorded items; the add path parses them back. An id
   * the fixture did not mint is unresolvable here — the real
   * surface accepts any GitHub node id. */
  private fixtureContentId(repo: string, kind: "issue" | "pr", number: number): string {
    return `fixture-content:${repo}:${kind}:${number}`;
  }

  /** Test seeding (not part of any door contract): record a
   * project with a Status single-select field and optional extra
   * single-select fields/items. Returns the recorded state snapshot. */
  seedProject(seed: {
    owner: string;
    number: number;
    projectId?: string;
    statusOptions?: string[];
    singleSelectFields?: { name: string; options: string[] }[];
    items?: {
      repo: string;
      kind: "issue" | "pr";
      number: number;
      values?: Record<string, string>;
    }[];
  }): GitHubProjectState {
    const options = (seed.statusOptions ?? ["Todo", "In Progress", "In Review", "Done"]).map((name, i) => ({
      id: `opt_${seed.number}_${i}`,
      name,
    }));
    const fields: ProjectSelectField[] = [
      { id: `field_status_${seed.number}`, name: "Status", options },
      ...(seed.singleSelectFields ?? []).map((field, fieldIndex) => ({
        id: `field_${fieldIndex}_${seed.number}`,
        name: field.name,
        options: field.options.map((name, optionIndex) => ({
          id: `opt_${fieldIndex}_${seed.number}_${optionIndex}`,
          name,
        })),
      })),
    ];
    const state: GitHubProjectState = {
      projectId: seed.projectId ?? `PVT_fixture_${seed.number}`,
      owner: seed.owner,
      number: seed.number,
      fields,
      items: (seed.items ?? []).map((item) => {
        this.projectItemCounter += 1;
        return {
          itemId: `PVTI_fixture_${this.projectItemCounter}`,
          repo: item.repo,
          kind: item.kind,
          number: item.number,
          values: { ...(item.values ?? {}) },
        };
      }),
    };
    this.projects.set(this.projectKey(seed.owner, seed.number), state);
    return this.snapshotProject(state);
  }

  private snapshotProject(state: GitHubProjectState): GitHubProjectState {
    return {
      ...state,
      fields: state.fields.map((f) => ({ ...f, options: f.options.map((o) => ({ ...o })) })),
      items: state.items.map((i) => ({ ...i, values: { ...i.values } })),
    };
  }

  async getProjectState(owner: string, number: number): Promise<GitHubProjectState | null> {
    const state = this.projects.get(this.projectKey(owner, number));
    return state ? this.snapshotProject(state) : null;
  }

  async resolveContentId(repo: string, kind: "issue" | "pr", number: number): Promise<string | null> {
    const item = this.items.find((i) => i.repo === repo && i.kind === kind && i.number === number);
    return item ? this.fixtureContentId(repo, kind, number) : null;
  }

  async addProjectItem(projectId: string, contentId: string): Promise<{ itemId: string }> {
    const state = [...this.projects.values()].find((p) => p.projectId === projectId);
    if (!state) {
      throw new Error(`fixture project surface: no such project ${projectId}`);
    }
    const match = /^fixture-content:(.+):(issue|pr):(\d+)$/.exec(contentId);
    if (!match) {
      throw new Error("fixture project surface: content id was not minted by resolveContentId");
    }
    const repo = match[1];
    const kind = match[2] as "issue" | "pr";
    const number = Number(match[3]);
    this.projectItemCounter += 1;
    const itemId = `PVTI_fixture_${this.projectItemCounter}`;
    state.items.push({ itemId, repo, kind, number, values: {} });
    return { itemId };
  }

  async setProjectItemSingleSelect(
    projectId: string,
    itemId: string,
    fieldId: string,
    optionId: string,
  ): Promise<void> {
    const state = [...this.projects.values()].find((p) => p.projectId === projectId);
    if (!state) {
      throw new Error(`fixture project surface: no such project ${projectId}`);
    }
    const field = state.fields.find((f) => f.id === fieldId);
    const option = field?.options.find((o) => o.id === optionId);
    const item = state.items.find((i) => i.itemId === itemId);
    if (!field || !option || !item) {
      throw new Error("fixture project surface: field, option or item not in the project");
    }
    item.values[field.name] = option.name;
  }

  // --- Hosted MCP GitHub App surface (#32235: F23, F24, F25) ---

  private readonly branches = new Map<string, GitHubBranch[]>();
  private readonly commits = new Map<string, GitHubCommitDetail[]>();
  private readonly files = new Map<string, GitHubFileContent>();
  private readonly pullRequests = new Map<string, GitHubPullRequestDetail>();
  private readonly prDiffs = new Map<string, GitHubPullRequestDiffSummary>();
  private readonly prComments = new Map<string, GitHubPullRequestComment[]>();
  private readonly prReviews = new Map<string, GitHubPullRequestReview[]>();
  private readonly issueCommentsMcp = new Map<string, GitHubIssueComment[]>();
  private readonly checkSummaries = new Map<string, GitHubChecksSummary>();
  private readonly issueGraphs = new Map<string, GitHubIssueGraph>();
  private readonly workflowRuns = new Map<string, GitHubWorkflowRun>();
  private readonly workflowArtifacts = new Map<string, GitHubWorkflowRunArtifact[]>();
  private readonly workflowLogs = new Map<string, GitHubWorkflowRunLogsSummary>();
  readonly dispatchedWorkflows: { repo: string; input: GitHubDispatchWorkflowInput }[] = [];
  fixtureRateLimit: GitHubRateLimit = {
    remaining: 4500,
    limit: 5000,
    resetAt: new Date(Date.now() + 3600_000).toISOString(),
    used: 500,
  };
  private workflowRunCounter = 1000;
  private reviewCounter = 0;

  private readonly fixtureIdentity: GitHubCredentialIdentity = {
    legKey: "fixture",
    kind: "github_app",
    appSlug: "fleet",
    installationId: 0,
    actor: "fixture-app[bot]",
  };

  seedBranch(repo: string, branch: GitHubBranch): void {
    const list = this.branches.get(repo) ?? [];
    const idx = list.findIndex((b) => b.name === branch.name);
    if (idx >= 0) list[idx] = { ...branch };
    else list.push({ ...branch });
    this.branches.set(repo, list);
  }

  seedCommit(repo: string, commit: GitHubCommitDetail): void {
    const list = this.commits.get(repo) ?? [];
    const idx = list.findIndex((c) => c.sha === commit.sha);
    const copy: GitHubCommitDetail = {
      ...commit,
      parents: [...commit.parents],
      stats: commit.stats ? { ...commit.stats } : null,
      files: commit.files.map((f) => ({ ...f })),
    };
    if (idx >= 0) list[idx] = copy;
    else list.push(copy);
    this.commits.set(repo, list);
  }

  seedFileContent(repo: string, file: GitHubFileContent): void {
    const key = `${repo}#${file.ref ?? ""}#${file.path}`;
    this.files.set(key, { ...file });
  }

  seedPullRequest(repo: string, pr: GitHubPullRequestDetail): GitHubPullRequestDetail {
    const copy = { ...pr, labels: [...pr.labels] };
    this.pullRequests.set(`${repo}#${pr.number}`, copy);
    const counter = this.counters.get(repo) ?? 0;
    if (pr.number > counter) this.counters.set(repo, pr.number);
    return copy;
  }

  seedPullRequestDiff(repo: string, diff: GitHubPullRequestDiffSummary): void {
    this.prDiffs.set(`${repo}#${diff.number}`, { ...diff, files: diff.files.map((f) => ({ ...f })) });
  }

  seedPullRequestComment(repo: string, number: number, comment: GitHubPullRequestComment): void {
    const key = `${repo}#${number}`;
    const list = this.prComments.get(key) ?? [];
    list.push({ ...comment });
    this.prComments.set(key, list);
  }

  seedPullRequestReview(repo: string, number: number, review: GitHubPullRequestReview): void {
    const key = `${repo}#${number}`;
    const list = this.prReviews.get(key) ?? [];
    list.push({ ...review });
    this.prReviews.set(key, list);
  }

  seedIssueCommentMcp(repo: string, number: number, comment: GitHubIssueComment): void {
    const key = `${repo}#${number}`;
    const list = this.issueCommentsMcp.get(key) ?? [];
    list.push({ ...comment });
    this.issueCommentsMcp.set(key, list);
  }

  seedChecks(repo: string, summary: GitHubChecksSummary): void {
    this.checkSummaries.set(`${repo}#${summary.ref}`, {
      ...summary,
      checkRuns: summary.checkRuns.map((r) => ({ ...r })),
      statuses: summary.statuses.map((s) => ({ ...s })),
    });
  }

  seedIssueGraph(repo: string, graph: GitHubIssueGraph): void {
    this.issueGraphs.set(`${repo}#${graph.number}`, {
      number: graph.number,
      parent: graph.parent ? { ...graph.parent } : null,
      subIssues: graph.subIssues.map((i) => ({ ...i })),
      blockedBy: graph.blockedBy.map((i) => ({ ...i })),
      blocking: graph.blocking.map((i) => ({ ...i })),
    });
  }

  seedWorkflowRun(repo: string, run: GitHubWorkflowRun): void {
    this.workflowRuns.set(`${repo}#${run.id}`, { ...run });
  }

  seedWorkflowArtifacts(repo: string, runId: number, artifacts: GitHubWorkflowRunArtifact[]): void {
    this.workflowArtifacts.set(
      `${repo}#${runId}`,
      artifacts.map((a) => ({ ...a })),
    );
  }

  seedWorkflowLogs(repo: string, summary: GitHubWorkflowRunLogsSummary): void {
    this.workflowLogs.set(`${repo}#${summary.runId}`, { ...summary });
  }

  private fixtureMeta(): GitHubReadMeta {
    return {
      source: "github_live",
      stale: false,
      generatedAt: new Date().toISOString(),
      etag: null,
      rateLimit: { ...this.fixtureRateLimit },
      identity: { ...this.fixtureIdentity },
    };
  }

  async listBranches(repo: string, opts: GitHubListOpts = {}): Promise<GitHubPaginatedResult<GitHubBranch>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all = (this.branches.get(repo) ?? []).map((b) => ({ ...b }));
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async listCommits(
    repo: string,
    opts: GitHubListCommitsOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubCommitSummary>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all: GitHubCommitSummary[] = (this.commits.get(repo) ?? []).map((c) => {
      const { stats: _s, files: _f, truncated: _t, ...summary } = c;
      void _s;
      void _f;
      void _t;
      return { ...summary, parents: [...summary.parents] };
    });
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async getCommit(
    repo: string,
    ref: string,
    _opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubCommitDetail | null>> {
    void _opts;
    validateRepoName(repo);
    validateGitRef(ref);
    const found = (this.commits.get(repo) ?? []).find((c) => c.sha === ref || c.sha.startsWith(ref));
    return {
      data: found
        ? {
            ...found,
            parents: [...found.parents],
            stats: found.stats ? { ...found.stats } : null,
            files: found.files.map((f) => ({ ...f })),
          }
        : null,
      meta: this.fixtureMeta(),
    };
  }

  async getFileContent(
    repo: string,
    path: string,
    opts: GitHubFileContentOpts = {},
  ): Promise<GitHubReadResult<GitHubFileContent | null>> {
    validateRepoName(repo);
    const cleanPath = normalizeRepoPath(path);
    if (opts.ref !== undefined) validateGitRef(opts.ref);
    const maxBytes = Math.min(
      MAX_FILE_CONTENT_BYTES,
      Math.max(1, Math.floor(opts.maxBytes ?? DEFAULT_FILE_CONTENT_MAX_BYTES)),
    );
    const found = this.files.get(`${repo}#${opts.ref ?? ""}#${cleanPath}`) ?? this.files.get(`${repo}##${cleanPath}`);
    if (!found) return { data: null, meta: this.fixtureMeta() };
    const trunc = truncateUtf8(found.content, maxBytes);
    return {
      data: {
        ...found,
        ref: opts.ref ?? found.ref,
        content: trunc.text,
        truncated: found.truncated || trunc.truncated,
      },
      meta: this.fixtureMeta(),
    };
  }

  async listPullRequests(
    repo: string,
    opts: GitHubListPullsOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestSummary>> {
    validateRepoName(repo);
    const state = opts.state ?? "open";
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const prefix = `${repo}#`;
    const all: GitHubPullRequestSummary[] = [];
    for (const [key, pr] of this.pullRequests.entries()) {
      if (!key.startsWith(prefix)) continue;
      if (state !== "all" && pr.state !== state) continue;
      const { body: _b, mergeable: _m, mergeableState: _ms, ...summary } = pr;
      void _b;
      void _m;
      void _ms;
      all.push({ ...summary, labels: [...summary.labels] });
    }
    all.sort((a, b) => b.number - a.number);
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async getPullRequest(
    repo: string,
    number: number,
    _opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubPullRequestDetail | null>> {
    void _opts;
    validateRepoName(repo);
    const pr = this.pullRequests.get(`${repo}#${number}`);
    return { data: pr ? { ...pr, labels: [...pr.labels] } : null, meta: this.fixtureMeta() };
  }

  async getPullRequestDiffSummary(
    repo: string,
    number: number,
    _opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubPullRequestDiffSummary | null>> {
    void _opts;
    validateRepoName(repo);
    const diff = this.prDiffs.get(`${repo}#${number}`);
    return { data: diff ? { ...diff, files: diff.files.map((f) => ({ ...f })) } : null, meta: this.fixtureMeta() };
  }

  async listPullRequestComments(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestComment>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all = (this.prComments.get(`${repo}#${number}`) ?? []).map((c) => ({ ...c }));
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async listPullRequestReviews(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestReview>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all = (this.prReviews.get(`${repo}#${number}`) ?? []).map((r) => ({ ...r }));
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async listCheckRuns(
    repo: string,
    ref: string,
    _opts: GitHubListOpts = {},
  ): Promise<GitHubReadResult<GitHubChecksSummary | null>> {
    void _opts;
    validateRepoName(repo);
    validateGitRef(ref);
    const found = this.checkSummaries.get(`${repo}#${ref}`);
    return {
      data: found
        ? {
            ...found,
            checkRuns: found.checkRuns.map((r) => ({ ...r })),
            statuses: found.statuses.map((s) => ({ ...s })),
          }
        : null,
      meta: this.fixtureMeta(),
    };
  }

  async listIssues(repo: string, opts: GitHubListIssuesOpts = {}): Promise<GitHubPaginatedResult<GitHubItem>> {
    validateRepoName(repo);
    const state = opts.state ?? "open";
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all = this.items
      .filter((i) => i.repo === repo && i.kind === "issue")
      .map((i) => this.toItem(i))
      .filter((i) => state === "all" || i.state === state);
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async getIssue(
    repo: string,
    number: number,
    _opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubItem | null>> {
    void _opts;
    validateRepoName(repo);
    const found = await this.getItem(repo, "issue", number);
    return { data: found, meta: this.fixtureMeta() };
  }

  async listIssueCommentsMcp(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubIssueComment>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const explicit = this.issueCommentsMcp.get(`${repo}#${number}`);
    const all: GitHubIssueComment[] = explicit
      ? explicit.map((c) => ({ ...c }))
      : this.comments
          .filter((c) => c.repo === repo && c.number === number)
          .map((c, idx) => ({
            id: idx + 1,
            body: c.body,
            author: this.fixtureIdentity.actor,
            createdAt: null,
            updatedAt: null,
            htmlUrl: c.url,
          }));
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async getIssueGraph(
    repo: string,
    number: number,
    _opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubIssueGraph | null>> {
    void _opts;
    validateRepoName(repo);
    const graph = this.issueGraphs.get(`${repo}#${number}`);
    if (graph) {
      return {
        data: {
          number: graph.number,
          parent: graph.parent ? { ...graph.parent } : null,
          subIssues: graph.subIssues.map((i) => ({ ...i })),
          blockedBy: graph.blockedBy.map((i) => ({ ...i })),
          blocking: graph.blocking.map((i) => ({ ...i })),
        },
        meta: this.fixtureMeta(),
      };
    }
    const issue = await this.getItem(repo, "issue", number);
    if (!issue) return { data: null, meta: this.fixtureMeta() };
    return {
      data: { number, parent: null, subIssues: [], blockedBy: [], blocking: [] },
      meta: this.fixtureMeta(),
    };
  }

  async listWorkflowRunArtifacts(
    repo: string,
    runId: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubWorkflowRunArtifact>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const all = (this.workflowArtifacts.get(`${repo}#${runId}`) ?? []).map((a) => ({ ...a }));
    const start = (page - 1) * perPage;
    const slice = all.slice(start, start + perPage);
    return { items: slice, page, perPage, hasNext: start + perPage < all.length, meta: this.fixtureMeta() };
  }

  async getRateLimit(): Promise<GitHubRateLimit> {
    return { ...this.fixtureRateLimit };
  }

  async createIssue(repo: string, input: GitHubCreateIssueInput): Promise<GitHubIssueMutationResult> {
    validateRepoName(repo);
    const created = await this.createItem({
      repo,
      kind: "issue",
      title: input.title,
      body: input.body ?? "",
    });
    const nowIso = new Date().toISOString();
    const facts: Partial<GitHubItem> = {
      title: input.title,
      state: "open",
      labels: input.labels ? [...input.labels] : [],
      authorLogin: this.fixtureIdentity.actor,
      createdAt: nowIso,
    };
    this.facts.set(this.factKey(repo, "issue", created.number), facts);
    if (input.labels && input.labels.length > 0) {
      await this.editIssueLabels(repo, created.number, input.labels, []);
    }
    const item = await this.getItem(repo, "issue", created.number);
    return { ...item!, identity: { ...this.fixtureIdentity } };
  }

  async updateIssue(repo: string, number: number, input: GitHubUpdateIssueInput): Promise<GitHubIssueMutationResult> {
    validateRepoName(repo);
    const item = this.items.find((i) => i.repo === repo && i.kind === "issue" && i.number === number);
    if (!item) throw new FailClosed(404, "issue_not_found", `issue ${repo}#${number} not found`);
    const facts = this.facts.get(this.factKey(repo, "issue", number)) ?? {};
    if (input.title !== undefined) {
      item.title = input.title;
      facts.title = input.title;
    }
    if (input.body !== undefined) {
      item.body = input.body;
    }
    if (input.state !== undefined) {
      facts.state = input.state;
    }
    if (input.labels !== undefined) {
      facts.labels = [...input.labels];
    }
    this.facts.set(this.factKey(repo, "issue", number), facts);
    return { ...this.toItem(item), identity: { ...this.fixtureIdentity } };
  }

  async postIssueCommentMcp(repo: string, number: number, body: string): Promise<GitHubCommentResult> {
    validateRepoName(repo);
    const res = await this.postIssueComment(repo, number, body);
    const id = this.commentCounter;
    const nowIso = new Date().toISOString();
    const list = this.issueCommentsMcp.get(`${repo}#${number}`) ?? [];
    list.push({
      id,
      body,
      author: this.fixtureIdentity.actor,
      createdAt: nowIso,
      updatedAt: nowIso,
      htmlUrl: res.url,
    });
    this.issueCommentsMcp.set(`${repo}#${number}`, list);
    return { url: res.url, id, identity: { ...this.fixtureIdentity } };
  }

  async createPullRequest(repo: string, input: GitHubCreatePullRequestInput): Promise<GitHubPullRequestDetail> {
    validateRepoName(repo);
    const created = await this.createItem({
      repo,
      kind: "pr",
      title: input.title,
      body: input.body,
      head: input.head,
      base: input.base,
    });
    const detail: GitHubPullRequestDetail = {
      number: created.number,
      title: input.title,
      body: input.body,
      state: "open",
      draft: input.draft === true,
      merged: false,
      mergedAt: null,
      headRef: input.head,
      headSha: "0".repeat(40),
      baseRef: input.base,
      baseSha: "0".repeat(40),
      headRepo: repo,
      isFork: false,
      labels: [],
      author: "fixture-app[bot]",
      htmlUrl: created.url,
      updatedAt: new Date().toISOString(),
      mergeable: true,
      mergeableState: "clean",
    };
    this.pullRequests.set(`${repo}#${created.number}`, detail);
    return { ...detail, labels: [...detail.labels] };
  }

  async createBranch(
    repo: string,
    input: { branch: string; fromSha: string },
  ): Promise<{ ref: string; sha: string; url: string }> {
    validateRepoName(repo);
    if (!SHA_HEX_RE.test(input.fromSha)) {
      throw new FailClosed(400, "invalid_args", "from_sha must be a 40-char hex SHA");
    }
    const ref = `refs/heads/${input.branch}`;
    const list = this.branches.get(repo) ?? [];
    if (!list.some((b) => b.name === input.branch)) {
      list.push({ name: input.branch, sha: input.fromSha, protected: false });
      this.branches.set(repo, list);
    }
    return {
      ref,
      sha: input.fromSha,
      url: `https://api.github.com/repos/${repo}/git/refs/heads/${encodeURIComponent(input.branch)}`,
    };
  }

  async putFile(
    repo: string,
    input: { path: string; branch: string; message: string; content: string; sha?: string },
  ): Promise<{ path: string; branch: string; commitSha: string; contentSha: string; htmlUrl: string }> {
    validateRepoName(repo);
    const commitSha = "1".repeat(40);
    const contentSha = "2".repeat(40);
    return {
      path: input.path,
      branch: input.branch,
      commitSha,
      contentSha,
      htmlUrl: `https://github.com/${repo}/blob/${encodeURIComponent(input.branch)}/${input.path}`,
    };
  }

  async createCommit(
    repo: string,
    input: {
      branch: string;
      message: string;
      files: Array<{
        path: string;
        content?: string;
        delete?: boolean;
        encoding?: "utf-8" | "base64";
        mode?: "100644" | "100755" | "120000";
      }>;
      expectedHeadSha?: string;
      createBranchFrom?: string;
      author?: { name: string; email: string; date?: string };
    },
  ): Promise<{
    branch: string;
    commitSha: string;
    treeSha: string;
    parentSha: string;
    htmlUrl: string;
    createdBranch?: boolean;
  }> {
    validateRepoName(repo);
    const list = this.branches.get(repo) ?? [];
    const existing = list.find((b) => b.name === input.branch);
    let createdBranch = false;
    let parentSha: string;
    if (existing) {
      parentSha = existing.sha;
    } else if (input.createBranchFrom) {
      createdBranch = true;
      const fromRef = list.find((b) => b.name === input.createBranchFrom);
      parentSha =
        fromRef?.sha ?? (/^[0-9a-f]{40}$/i.test(input.createBranchFrom) ? input.createBranchFrom : "0".repeat(40));
    } else {
      parentSha = "0".repeat(40);
    }
    if (input.expectedHeadSha && input.expectedHeadSha.toLowerCase() !== parentSha.toLowerCase()) {
      throw new FailClosed(409, "head_sha_mismatch", `expected ${input.expectedHeadSha}, actual ${parentSha}`);
    }
    const commitSha = "3".repeat(40);
    const treeSha = "4".repeat(40);
    if (existing) existing.sha = commitSha;
    else {
      list.push({ name: input.branch, sha: commitSha, protected: false });
      this.branches.set(repo, list);
    }
    return {
      branch: input.branch,
      commitSha,
      treeSha,
      parentSha,
      createdBranch,
      htmlUrl: `https://github.com/${repo}/commit/${commitSha}`,
    };
  }

  async pushCommits(
    repo: string,
    input: {
      branch: string;
      commits: Array<{
        message: string;
        files: Array<{
          path: string;
          content?: string;
          delete?: boolean;
          encoding?: "utf-8" | "base64";
          mode?: "100644" | "100755" | "120000";
        }>;
        author?: { name: string; email: string; date?: string };
      }>;
      createBranchFrom?: string;
      expectedHeadSha?: string;
    },
  ): Promise<{
    branch: string;
    createdBranch: boolean;
    baseSha: string;
    headSha: string;
    commits: Array<{ commitSha: string; treeSha: string; parentSha: string; message: string; htmlUrl: string }>;
  }> {
    validateRepoName(repo);
    const list = this.branches.get(repo) ?? [];
    const existing = list.find((b) => b.name === input.branch);
    let createdBranch = false;
    let baseSha: string;
    if (existing) {
      baseSha = existing.sha;
    } else if (input.createBranchFrom) {
      createdBranch = true;
      const fromRef = list.find((b) => b.name === input.createBranchFrom);
      baseSha =
        fromRef?.sha ?? (/^[0-9a-f]{40}$/i.test(input.createBranchFrom) ? input.createBranchFrom : "0".repeat(40));
    } else {
      throw new FailClosed(404, "branch_not_found", `branch ${input.branch} not found in ${repo}`);
    }
    if (input.expectedHeadSha && input.expectedHeadSha.toLowerCase() !== baseSha.toLowerCase()) {
      throw new FailClosed(409, "head_sha_mismatch", `expected ${input.expectedHeadSha}, actual ${baseSha}`);
    }
    const commits: Array<{ commitSha: string; treeSha: string; parentSha: string; message: string; htmlUrl: string }> =
      [];
    let prevSha = baseSha;
    for (let i = 0; i < input.commits.length; i++) {
      const c = input.commits[i]!;
      const commitSha = (i + 1).toString(16).padStart(40, "a");
      const treeSha = (i + 1).toString(16).padStart(40, "b");
      commits.push({
        commitSha,
        treeSha,
        parentSha: prevSha,
        message: c.message,
        htmlUrl: `https://github.com/${repo}/commit/${commitSha}`,
      });
      prevSha = commitSha;
    }
    if (existing) existing.sha = prevSha;
    else {
      list.push({ name: input.branch, sha: prevSha, protected: false });
      this.branches.set(repo, list);
    }
    return { branch: input.branch, createdBranch, baseSha, headSha: prevSha, commits };
  }

  async proxyGitSmartHttp(
    repo: string,
    req: {
      service: "git-upload-pack" | "git-receive-pack";
      endpoint: "info/refs" | "git-upload-pack" | "git-receive-pack";
      method: "GET" | "POST";
      body?: Uint8Array;
      contentType?: string;
      accept?: string;
    },
  ): Promise<{
    status: number;
    contentType: string;
    body: Uint8Array;
    identity: GitHubCredentialIdentity;
  }> {
    validateRepoName(repo);
    const enc = new TextEncoder();
    const pkt = (s: string) => `${(s.length + 4).toString(16).padStart(4, "0")}${s}`;
    const identity: GitHubCredentialIdentity = { legKey: "fixture", kind: "github_app", actor: "fixture-app" };
    if (req.endpoint === "info/refs") {
      const list = this.branches.get(repo) ?? [];
      let text = pkt(`# service=${req.service}\n`) + "0000";
      if (list.length === 0) {
        text += pkt(`${"0".repeat(40)} capabilities^{}\0report-status\n`);
      } else {
        for (let i = 0; i < list.length; i++) {
          const b = list[i]!;
          const suffix = i === 0 ? "\0report-status\n" : "\n";
          text += pkt(`${b.sha} refs/heads/${b.name}${suffix}`);
        }
      }
      text += "0000";
      return {
        status: 200,
        contentType: `application/x-${req.service}-advertisement`,
        body: enc.encode(text),
        identity,
      };
    }
    if (req.endpoint === "git-receive-pack") {
      const text = pkt("unpack ok\n") + "0000";
      return {
        status: 200,
        contentType: "application/x-git-receive-pack-result",
        body: enc.encode(text),
        identity,
      };
    }
    return {
      status: 200,
      contentType: "application/x-git-upload-pack-result",
      body: enc.encode(pkt("NAK\n")),
      identity,
    };
  }

  async deleteBranch(repo: string, branch: string): Promise<{ ref: string; deleted: true }> {
    validateRepoName(repo);
    const list = this.branches.get(repo) ?? [];
    const idx = list.findIndex((b) => b.name === branch);
    if (idx < 0) throw new FailClosed(404, "branch_not_found", `branch ${branch} not found in ${repo}`);
    list.splice(idx, 1);
    this.branches.set(repo, list);
    return { ref: `refs/heads/${branch}`, deleted: true };
  }

  async updatePullRequest(
    repo: string,
    number: number,
    input: GitHubUpdatePullRequestInput,
  ): Promise<GitHubPullRequestDetail> {
    validateRepoName(repo);
    const pr = this.pullRequests.get(`${repo}#${number}`);
    if (!pr) throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    if (input.title !== undefined) pr.title = input.title;
    if (input.body !== undefined) pr.body = input.body;
    if (input.state !== undefined) pr.state = input.state;
    pr.updatedAt = new Date().toISOString();
    return { ...pr, labels: [...pr.labels] };
  }

  async postPullRequestComment(repo: string, number: number, body: string): Promise<GitHubCommentResult> {
    validateRepoName(repo);
    const res = await this.postIssueComment(repo, number, body);
    return { url: res.url, id: this.commentCounter, identity: { ...this.fixtureIdentity } };
  }

  async createPullRequestReview(
    repo: string,
    number: number,
    input: GitHubCreatePullRequestReviewInput,
  ): Promise<GitHubPullRequestReviewResult> {
    validateRepoName(repo);
    if (!SHA_HEX_RE.test(input.expectedHeadSha)) {
      throw new FailClosed(400, "invalid_head_sha", "expectedHeadSha must be a 40-char hex SHA");
    }
    const pr = this.pullRequests.get(`${repo}#${number}`);
    if (!pr) throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    if (pr.headSha !== input.expectedHeadSha) {
      throw new FailClosed(
        409,
        "head_sha_mismatch",
        `PR ${repo}#${number} head SHA ${pr.headSha} does not match expected ${input.expectedHeadSha}`,
      );
    }
    this.reviewCounter += 1;
    const id = this.reviewCounter;
    const state =
      input.event === "APPROVE" ? "APPROVED" : input.event === "REQUEST_CHANGES" ? "CHANGES_REQUESTED" : "COMMENTED";
    const nowIso = new Date().toISOString();
    const review: GitHubPullRequestReview = {
      id,
      state,
      body: input.body ?? "",
      author: this.fixtureIdentity.actor,
      commitId: input.expectedHeadSha,
      submittedAt: nowIso,
      htmlUrl: `https://github.com/${repo}/pull/${number}#pullrequestreview-${id}`,
    };
    this.seedPullRequestReview(repo, number, review);
    return { ...review, identity: { ...this.fixtureIdentity } };
  }

  async mergePullRequest(repo: string, number: number, input: GitHubMergePullRequestInput): Promise<GitHubMergeResult> {
    validateRepoName(repo);
    const pr = this.pullRequests.get(`${repo}#${number}`);
    if (!pr) throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    const protectedHit = findProtectedLabels(pr.labels);
    if (protectedHit.length > 0) {
      throw new FailClosed(
        409,
        "protected_label",
        `PR ${repo}#${number} carries protected label(s): ${protectedHit.join(", ")}`,
      );
    }
    if (pr.draft || pr.state !== "open" || pr.merged || pr.mergeable === false) {
      throw new FailClosed(409, "pr_not_mergeable", `PR ${repo}#${number} is not mergeable`);
    }
    if (pr.headSha !== input.expectedHeadSha) {
      throw new FailClosed(
        409,
        "head_sha_mismatch",
        `PR ${repo}#${number} head SHA ${pr.headSha} does not match expected ${input.expectedHeadSha}`,
      );
    }
    pr.merged = true;
    pr.state = "closed";
    pr.mergedAt = new Date().toISOString();
    pr.updatedAt = pr.mergedAt;
    return {
      merged: true,
      sha: pr.headSha,
      message: "Pull Request successfully merged",
      readbackConfirmed: true,
      pr: { ...pr, labels: [...pr.labels] },
      identity: { ...this.fixtureIdentity },
    };
  }

  async dispatchWorkflow(
    repo: string,
    input: GitHubDispatchWorkflowInput,
    opts?: { allowAnyWorkflow?: boolean },
  ): Promise<GitHubDispatchWorkflowResult> {
    validateRepoName(repo);
    validateWorkflowDispatch(input, opts?.allowAnyWorkflow === true);
    this.dispatchedWorkflows.push({
      repo,
      input: { ...input, ...(input.inputs ? { inputs: { ...input.inputs } } : {}) },
    });
    this.workflowRunCounter += 1;
    const runId = this.workflowRunCounter;
    const runUrl = `https://github.com/${repo}/actions/runs/${runId}`;
    const headSha = /^[0-9a-f]{40}$/i.test(input.ref) ? input.ref : null;
    this.workflowRuns.set(`${repo}#${runId}`, {
      id: runId,
      name: input.workflowId,
      status: "queued",
      conclusion: null,
      headSha,
      headBranch: headSha ? null : input.ref,
      htmlUrl: runUrl,
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
      event: "workflow_dispatch",
    });
    return {
      dispatched: true,
      repo,
      workflowId: input.workflowId,
      ref: input.ref,
      runId,
      runUrl,
      jobIds: [],
      headSha,
      matchStatus: "matched",
      identity: { ...this.fixtureIdentity },
    };
  }

  async getWorkflowRun(repo: string, runId: number): Promise<GitHubWorkflowRun | null> {
    validateRepoName(repo);
    const run = this.workflowRuns.get(`${repo}#${runId}`);
    return run ? { ...run } : null;
  }

  async getWorkflowRunLogs(repo: string, runId: number): Promise<GitHubWorkflowRunLogsSummary | null> {
    validateRepoName(repo);
    const logs = this.workflowLogs.get(`${repo}#${runId}`);
    if (!logs) return null;
    const redacted = redactSecrets(logs.excerpt);
    const trunc = truncateUtf8(redacted, MAX_LOG_EXCERPT_BYTES);
    return {
      ...logs,
      excerpt: trunc.text,
      truncated: logs.truncated || trunc.truncated,
      byteLength: trunc.byteLength,
    };
  }

  private readonly seededOrgs: GitHubOrgRecord[] = [];

  seedOrg(org: GitHubOrgRecord): void {
    this.seededOrgs.push({ ...org });
  }

  async listOrgs(): Promise<GitHubOrgRecord[]> {
    const byLogin = new Map<string, GitHubOrgRecord>();
    for (const org of this.seededOrgs) {
      byLogin.set(org.login.toLowerCase(), { ...org });
    }
    return [...byLogin.values()].sort((a, b) => a.login.toLowerCase().localeCompare(b.login.toLowerCase()));
  }
}

// --- The App installation-token rotation (production writer).

export type FetchFn = (url: string, init: RequestInit) => Promise<Response>;

export interface AppRotationOptions {
  cache?: GitHubEtagCache;
  sleepFn?: (ms: number) => Promise<void>;
  maxBackoffMs?: number;
}

const GITHUB_API = "https://api.github.com";
/** GitHub 403s any request without a User-Agent ("Request forbidden
 * by administrative rules"), and the Workers runtime's fetch sends
 * none — the #32398 live proof's token exchanges all failed 403
 * until this header was set on every GitHub call (the bridge door
 * already sends the same value, src/bridge.ts). */
const GITHUB_USER_AGENT = "fleet-hosted";
/** App JWTs may live at most 10 minutes; mint at 9, backdate iat a
 * minute for clock drift (GitHub's documented practice). */
const APP_JWT_TTL_SECONDS = 540;
const APP_JWT_BACKDATE_SECONDS = 60;
/** Refresh an installation token this long before its expiry. */
const TOKEN_REFRESH_MARGIN_MS = 60_000;

function b64urlEncode(data: string | Uint8Array): string {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

interface CachedToken {
  token: string;
  expiresAtMs: number;
}

interface InstallationTokenRefusal {
  refusalStatus: number;
}

interface AppCredentialLeg {
  legKey: string;
  kind: "github_app";
  appSlug: GitHubAppSlug;
  appId: string;
  privateKeyPkcs8: Uint8Array;
  installationId: number;
  actor: string;
}

interface PersonalCredentialLeg {
  legKey: string;
  kind: "personal";
  token: string;
  actor: string;
}

type CredentialLeg = AppCredentialLeg | PersonalCredentialLeg;

function isPoolConfig(config: GitHubAppConfig | GitHubCredentialPoolConfig): config is GitHubCredentialPoolConfig {
  return "apps" in config && Array.isArray((config as GitHubCredentialPoolConfig).apps);
}

function normalizeToPool(config: GitHubAppConfig | GitHubCredentialPoolConfig): GitHubCredentialPoolConfig {
  if (isPoolConfig(config)) return config;
  return {
    order: [...DEFAULT_GITHUB_POOL_ORDER],
    apps: [{ slug: "fleet", ...config }],
    personal: null,
  };
}

function buildOrderedLegs(pool: GitHubCredentialPoolConfig): CredentialLeg[] {
  const legsBySlot = new Map<string, CredentialLeg[]>();
  for (const app of pool.apps) {
    const list = legsBySlot.get(app.slug) ?? [];
    for (const installationId of app.installationIds) {
      list.push({
        legKey: `app:${app.slug}:${installationId}`,
        kind: "github_app",
        appSlug: app.slug,
        appId: app.appId,
        privateKeyPkcs8: app.privateKeyPkcs8,
        installationId,
        actor: `app:${app.slug}[bot]`,
      });
    }
    legsBySlot.set(app.slug, list);
  }
  if (pool.personal) {
    legsBySlot.set("personal", [
      {
        legKey: "personal",
        kind: "personal",
        token: pool.personal.token,
        actor: pool.personal.actor,
      },
    ]);
  }
  const ordered: CredentialLeg[] = [];
  const seen = new Set<string>();
  const slots = pool.order.length > 0 ? pool.order : [...DEFAULT_GITHUB_POOL_ORDER];
  for (const slot of slots) {
    if (seen.has(slot)) continue;
    seen.add(slot);
    const slotLegs = legsBySlot.get(slot);
    if (slotLegs) ordered.push(...slotLegs);
  }
  for (const slot of DEFAULT_GITHUB_POOL_ORDER) {
    if (seen.has(slot)) continue;
    seen.add(slot);
    const slotLegs = legsBySlot.get(slot);
    if (slotLegs) ordered.push(...slotLegs);
  }
  return ordered;
}

function identityForLeg(leg: CredentialLeg): GitHubCredentialIdentity {
  if (leg.kind === "personal") {
    return {
      legKey: leg.legKey,
      kind: "personal",
      actor: leg.actor,
    };
  }
  return {
    legKey: leg.legKey,
    kind: "github_app",
    appSlug: leg.appSlug,
    installationId: leg.installationId,
    actor: leg.actor,
  };
}

/**
 * The hosted rotation point: performs GitHub calls across the ordered
 * credential pool (`fleet` → `devtoday` → `backup` → `personal` last).
 * Construction accepts either a legacy single-App `GitHubAppConfig` or
 * a `GitHubCredentialPoolConfig`, plus an optional fetch (tests inject
 * a fake; the Worker uses the platform fetch).
 */
export class AppRotationGitHubWriter
  implements
    GitHubWriter,
    GitHubItemSource,
    GitHubCommentSurface,
    GitHubBodyEditor,
    GitHubProjectSurface,
    GitHubMcpSurface
{
  private readonly legs: CredentialLeg[];
  private readonly fetchFn: FetchFn;
  private readonly now: () => number;
  private readonly cache: GitHubEtagCache;
  private readonly sleepFn: ((ms: number) => Promise<void>) | null;
  private readonly maxBackoffMs: number;
  private readonly appKeys = new Map<string, Promise<CryptoKey>>();
  private readonly tokens = new Map<string, CachedToken>();
  private readonly cooldowns = new Map<string, number>();
  private lastRateLimit: GitHubRateLimit | null = null;

  constructor(
    config: GitHubAppConfig | GitHubCredentialPoolConfig,
    fetchFn?: FetchFn,
    now?: () => number,
    options: AppRotationOptions = {},
  ) {
    const pool = normalizeToPool(config);
    this.legs = buildOrderedLegs(pool);
    // Every GitHub call from this writer carries the User-Agent
    // (see GITHUB_USER_AGENT): wrap the injected/default fetch once
    // here so no call site can forget it.
    const baseFetch = fetchFn ?? ((url, init) => fetch(url, init));
    this.fetchFn = (url, init) => {
      const headers = new Headers(init?.headers);
      if (!headers.has("user-agent")) headers.set("user-agent", GITHUB_USER_AGENT);
      return baseFetch(url, { ...init, headers });
    };
    this.now = now ?? (() => Date.now());
    this.cache = options.cache ?? new MemoryEtagCache();
    this.sleepFn = options.sleepFn ?? null;
    this.maxBackoffMs = options.maxBackoffMs ?? 2000;
  }

  private importAppKey(leg: AppCredentialLeg): Promise<CryptoKey> {
    const keyId = `${leg.appSlug}:${leg.appId}`;
    let existing = this.appKeys.get(keyId);
    if (!existing) {
      existing = crypto.subtle.importKey(
        "pkcs8",
        leg.privateKeyPkcs8 as BufferSource,
        { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
        false,
        ["sign"],
      );
      this.appKeys.set(keyId, existing);
    }
    return existing;
  }

  /** A short-lived App JWT (RS256) for the token exchange. Defaults to
   * the first configured App leg when called without arguments. */
  async mintAppJwt(leg?: AppCredentialLeg): Promise<string> {
    const target = leg ?? this.legs.find((l): l is AppCredentialLeg => l.kind === "github_app");
    if (!target) {
      throw new FailClosed(500, "github_app_not_configured", "no GitHub App leg configured for JWT minting");
    }
    const nowSec = Math.floor(this.now() / 1000);
    const header = { alg: "RS256", typ: "JWT" };
    const payload = {
      iss: target.appId,
      iat: nowSec - APP_JWT_BACKDATE_SECONDS,
      exp: nowSec + APP_JWT_TTL_SECONDS,
    };
    const input = `${b64urlEncode(JSON.stringify(header))}.${b64urlEncode(JSON.stringify(payload))}`;
    const signature = await crypto.subtle.sign(
      "RSASSA-PKCS1-v1_5",
      await this.importAppKey(target),
      new TextEncoder().encode(input),
    );
    return `${input}.${b64urlEncode(new Uint8Array(signature))}`;
  }

  private async legToken(leg: CredentialLeg, strictRateLimitOnly = false): Promise<string | InstallationTokenRefusal> {
    if (leg.kind === "personal") {
      return leg.token;
    }
    const cached = this.tokens.get(leg.legKey);
    if (cached && cached.expiresAtMs - this.now() > TOKEN_REFRESH_MARGIN_MS) {
      return cached.token;
    }
    const jwt = await this.mintAppJwt(leg);
    const res = await this.fetchFn(`${GITHUB_API}/app/installations/${leg.installationId}/access_tokens`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${jwt}`,
        accept: "application/vnd.github+json",
        "x-github-api-version": "2022-11-28",
      },
    });
    if (res.status !== 201) {
      const bodyText = await res.text().catch(() => "");
      const canRotate = strictRateLimitOnly
        ? this.isRateLimitRefusal(res.status, res.headers, bodyText)
        : this.isFailoverRefusal(res.status, res.headers, bodyText);
      if (canRotate) {
        return { refusalStatus: res.status };
      }
      throw new FailClosed(
        strictRateLimitOnly && (res.status === 401 || res.status === 403 || res.status === 422) ? res.status : 502,
        "github_token_exchange_failed",
        `installation token exchange failed for ${leg.legKey} (HTTP ${res.status})`,
      );
    }
    let body: { token?: unknown; expires_at?: unknown };
    try {
      body = (await res.json()) as { token?: unknown; expires_at?: unknown };
    } catch {
      throw new FailClosed(
        502,
        "github_token_exchange_failed",
        `installation token exchange returned a malformed body for ${leg.legKey}`,
      );
    }
    const expiresAtMs = typeof body.expires_at === "string" ? Date.parse(body.expires_at) : Number.NaN;
    if (typeof body.token !== "string" || body.token.trim() === "" || !Number.isFinite(expiresAtMs)) {
      throw new FailClosed(
        502,
        "github_token_exchange_failed",
        `installation token exchange returned a malformed body for ${leg.legKey}`,
      );
    }
    this.tokens.set(leg.legKey, {
      token: body.token,
      expiresAtMs,
    });
    return body.token;
  }

  /** The native rotation's failover rule (#8887): rate-limit and
   * permission refusals move to the next token; other statuses are
   * real failures and surface as-is. Used only by legacy non-MCP paths;
   * MCP paths use strict rate-limit-only rotation. */
  private isFailoverRefusal(status: number, headers: Headers, bodyText: string): boolean {
    if (status === 429) return true;
    if (status !== 403) return false;
    if (headers.get("x-ratelimit-remaining") === "0") return true;
    const lower = bodyText.toLowerCase();
    return (
      lower.includes("rate limit") ||
      lower.includes("secondary rate limit") ||
      lower.includes("resource not accessible by integration")
    );
  }

  async createItem(input: GitHubCreateInput): Promise<GitHubCreatedItem> {
    const path = input.kind === "pr" ? `/repos/${input.repo}/pulls` : `/repos/${input.repo}/issues`;
    const payload: Record<string, unknown> = { title: input.title, body: input.body };
    if (input.kind === "pr") {
      if (!input.head || !input.base) {
        throw new FailClosed(400, "invalid_body", "a PR create requires head and base branch claims");
      }
      payload["head"] = input.head;
      payload["base"] = input.base;
    }

    let lastStatus = 0;
    for (const leg of this.legs) {
      const token = await this.legToken(leg);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        continue;
      }
      const res = await this.fetchFn(`${GITHUB_API}${path}`, {
        method: "POST",
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/vnd.github+json",
          "x-github-api-version": "2022-11-28",
          "content-type": "application/json",
        },
        body: JSON.stringify(payload),
      });
      if (res.status === 201) {
        const created = (await res.json()) as { number?: unknown; html_url?: unknown };
        if (typeof created.number !== "number" || typeof created.html_url !== "string") {
          throw new FailClosed(502, "github_create_failed", "GitHub create returned a malformed body");
        }
        return { number: created.number, url: created.html_url };
      }
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      if (this.isFailoverRefusal(res.status, res.headers, bodyText)) {
        continue; // next installation in the rotation
      }
      throw new FailClosed(
        502,
        "github_create_failed",
        `GitHub create failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }
    throw new FailClosed(
      502,
      "github_create_failed",
      `GitHub create refused by every installation in the rotation (last HTTP ${lastStatus})`,
    );
  }

  /** A GET through the rotation, under the same failover rule as
   * the writes. Returns the response on the first installation that
   * answers non-failover (200, or a real failure, which surfaces);
   * a 404 fails over to the next installation (#32398: visibility is
   * per-installation) and only the last installation's 404 is
   * returned when every installation answers 404; throws when every
   * installation refuses failover-style. */
  private async getThroughRotation(url: string): Promise<Response> {
    let lastStatus = 0;
    let lastNotFound: Response | null = null;
    for (const leg of this.legs) {
      const token = await this.legToken(leg);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        continue;
      }
      const res = await this.fetchFn(url, {
        method: "GET",
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/vnd.github+json",
          "x-github-api-version": "2022-11-28",
        },
      });
      if (res.status === 200) return res;
      if (res.status === 404) {
        lastNotFound = res;
        lastStatus = 404;
        continue; // another installation may see this repo (#32398)
      }
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      if (this.isFailoverRefusal(res.status, res.headers, bodyText)) {
        continue; // next installation in the rotation
      }
      throw new FailClosed(
        502,
        "github_read_failed",
        `GitHub read failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }
    if (lastNotFound) return lastNotFound;
    throw new FailClosed(
      502,
      "github_read_failed",
      `GitHub read refused by every installation in the rotation (last HTTP ${lastStatus})`,
    );
  }

  /** The GitHub issues-API shape both reads consume: an entry is a
   * PR exactly when it carries the pull_request marker. The
   * ingestion facts (#12590) ride along from the same object —
   * labels as names, milestone as its title, the author as its
   * login, and merged from merged_at when the shape carries it
   * (the pull shape does; the issue-list shape does not) — and
   * only when the object carries them: a real GitHub response
   * always does, and a partial object yields an item without
   * them rather than invented values. */
  private toItem(repo: string, raw: Record<string, unknown>): GitHubItem | null {
    if (typeof raw["number"] !== "number" || typeof raw["html_url"] !== "string") return null;
    const item: GitHubItem = {
      repo,
      kind: "pull_request" in raw ? "pr" : "issue",
      number: raw["number"],
      url: raw["html_url"],
      body: typeof raw["body"] === "string" ? raw["body"] : "",
    };
    if (typeof raw["title"] === "string") item.title = raw["title"];
    if (typeof raw["state"] === "string") item.state = raw["state"];
    if (Array.isArray(raw["labels"])) {
      const labels: string[] = [];
      for (const label of raw["labels"]) {
        if (typeof label === "string") labels.push(label);
        else if (typeof label === "object" && label !== null) {
          const name = (label as Record<string, unknown>)["name"];
          if (typeof name === "string") labels.push(name);
        }
      }
      item.labels = labels;
    }
    if ("milestone" in raw) {
      const milestone = raw["milestone"];
      item.milestone =
        typeof milestone === "object" && milestone !== null
          ? (((milestone as Record<string, unknown>)["title"] as string) ?? null)
          : null;
    }
    if ("user" in raw) {
      const user = raw["user"];
      item.authorLogin =
        typeof user === "object" && user !== null
          ? (((user as Record<string, unknown>)["login"] as string) ?? null)
          : null;
    }
    if (typeof raw["created_at"] === "string") item.createdAt = raw["created_at"];
    if ("merged_at" in raw) item.merged = typeof raw["merged_at"] === "string";
    return item;
  }

  async getItem(repo: string, kind: "issue" | "pr", number: number): Promise<GitHubItem | null> {
    // The issues endpoint answers for PRs too (same object shape);
    // the kind the caller asked for is checked against the marker.
    const res = await this.getThroughRotation(`${GITHUB_API}/repos/${repo}/issues/${number}`);
    if (res.status === 404) return null;
    const raw = (await res.json()) as Record<string, unknown>;
    const item = this.toItem(repo, raw);
    if (!item || item.kind !== kind) return null;
    return item;
  }

  async listItems(repo: string): Promise<GitHubItem[]> {
    const out: GitHubItem[] = [];
    let url: string | null = `${GITHUB_API}/repos/${repo}/issues?state=all&per_page=100`;
    for (let page = 0; page < MAX_LIST_PAGES && url !== null; page++) {
      const res = await this.getThroughRotation(url);
      if (res.status === 404) return out;
      const rawList = (await res.json()) as unknown;
      if (!Array.isArray(rawList)) {
        throw new FailClosed(502, "github_read_failed", "GitHub list returned a malformed body");
      }
      for (const raw of rawList) {
        const item = this.toItem(repo, raw as Record<string, unknown>);
        if (item) out.push(item);
      }
      url = nextLinkUrl(res.headers.get("link"));
    }
    return out;
  }

  /** A write through the rotation, under the same failover rule as
   * the creates. Returns the first non-failover response (including
   * a 404, which label removal treats as already-absent); throws
   * when every installation refuses failover-style or a real
   * failure surfaces. */
  private async mutateThroughRotation(
    method: string,
    url: string,
    payload: unknown,
    errorCode: string,
  ): Promise<Response> {
    let lastStatus = 0;
    for (const leg of this.legs) {
      const token = await this.legToken(leg);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        continue;
      }
      const res = await this.fetchFn(url, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/vnd.github+json",
          "x-github-api-version": "2022-11-28",
          ...(payload !== undefined ? { "content-type": "application/json" } : {}),
        },
        body: payload !== undefined ? JSON.stringify(payload) : undefined,
      });
      if ((res.status >= 200 && res.status < 300) || res.status === 404) return res;
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      if (this.isFailoverRefusal(res.status, res.headers, bodyText)) {
        continue; // next installation in the rotation
      }
      throw new FailClosed(
        502,
        errorCode,
        `GitHub write failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }
    throw new FailClosed(
      502,
      errorCode,
      `GitHub write refused by every installation in the rotation (last HTTP ${lastStatus})`,
    );
  }

  async listIssueComments(repo: string, number: number): Promise<{ body: string }[]> {
    const out: { body: string }[] = [];
    let url: string | null = `${GITHUB_API}/repos/${repo}/issues/${number}/comments?per_page=100`;
    for (let page = 0; page < MAX_COMMENT_PAGES; page++) {
      if (url === null) return out;
      const res = await this.getThroughRotation(url);
      if (res.status === 404) return out;
      const rawList = (await res.json()) as unknown;
      if (!Array.isArray(rawList)) {
        throw new FailClosed(502, "github_read_failed", "GitHub comments returned a malformed body");
      }
      for (const raw of rawList) {
        const body = (raw as Record<string, unknown>)["body"];
        if (typeof body === "string") out.push({ body });
      }
      url = nextLinkUrl(res.headers.get("link"));
      if (url !== null && page === MAX_COMMENT_PAGES - 1) {
        // The native reader's bound: a truncated marker set could
        // crown the wrong holder, so this is a transport error,
        // never a partial fold.
        throw new FailClosed(
          502,
          "github_read_failed",
          "issue comments exceed the 10-page marker read bound (1000 comments); refusing to return a truncated marker set",
        );
      }
    }
    return out;
  }

  /** Ingestion write-back (#12590): replace an item's body with
   * the ascertained-block body, through the rotation under the
   * same failover rule as every write. The issues endpoint edits
   * PR bodies too (same object). A 404 means the item is gone —
   * the write-back is refused and the check records it. */
  async updateItemBody(repo: string, kind: "issue" | "pr", number: number, body: string): Promise<void> {
    void kind; // the issues endpoint serves both kinds (see getItem)
    const res = await this.mutateThroughRotation(
      "PATCH",
      `${GITHUB_API}/repos/${repo}/issues/${number}`,
      { body },
      "github_body_edit_failed",
    );
    if (res.status < 200 || res.status >= 300) {
      throw new FailClosed(502, "github_body_edit_failed", `GitHub body edit failed (HTTP ${res.status})`);
    }
  }

  async postIssueComment(repo: string, number: number, body: string): Promise<{ url: string }> {
    const res = await this.mutateThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/issues/${number}/comments`,
      { body },
      "github_comment_failed",
    );
    if (res.status !== 201) {
      throw new FailClosed(502, "github_comment_failed", `GitHub comment create failed (HTTP ${res.status})`);
    }
    const created = (await res.json()) as { html_url?: unknown };
    if (typeof created.html_url !== "string") {
      throw new FailClosed(502, "github_comment_failed", "GitHub comment returned a malformed body");
    }
    return { url: created.html_url };
  }

  // --- The project surface (#12591): Projects V2 over GraphQL,
  // through the same rotation and failover rule as every other
  // call. One mutation per call, never batched — the native
  // retry-safety rule (gh.rs): a batched GraphQL mutation can
  // partially land, so a replay could duplicate the part that
  // did; serial single mutations plus the door's already-applied
  // checks are what make a caller-level retry safe.

  /** A GraphQL call through the rotation. Success is HTTP 200
   * with a data payload and no errors; a rate-limit refusal —
   * HTTP-level, or a GraphQL errors payload naming one (GraphQL
   * answers some limits at 200) — fails over to the next
   * installation; any other failure surfaces value-free: the
   * message names the stage, never GitHub's error text (which
   * can carry node ids and other values). */
  private async graphqlThroughRotation(
    query: string,
    variables: Record<string, unknown>,
    stage: string,
  ): Promise<Record<string, unknown>> {
    let lastStatus = 0;
    for (const leg of this.legs) {
      const token = await this.legToken(leg);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        continue;
      }
      const res = await this.fetchFn(`${GITHUB_API}/graphql`, {
        method: "POST",
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/vnd.github+json",
          "x-github-api-version": "2022-11-28",
          "content-type": "application/json",
        },
        body: JSON.stringify({ query, variables }),
      });
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      if (res.status === 200) {
        let parsed: { data?: unknown; errors?: unknown };
        try {
          parsed = JSON.parse(bodyText) as { data?: unknown; errors?: unknown };
        } catch {
          throw new FailClosed(502, "github_project_failed", `GitHub GraphQL ${stage} returned a malformed body`);
        }
        const errors = Array.isArray(parsed.errors) ? parsed.errors : [];
        if (errors.length === 0 && typeof parsed.data === "object" && parsed.data !== null) {
          return parsed.data as Record<string, unknown>;
        }
        const errorText = errors
          .map((e) =>
            typeof (e as Record<string, unknown>)?.["message"] === "string"
              ? ((e as Record<string, unknown>)["message"] as string)
              : "",
          )
          .join(" ")
          .toLowerCase();
        if (errorText.includes("rate limit")) {
          continue; // next installation in the rotation
        }
        throw new FailClosed(
          502,
          "github_project_failed",
          `GitHub GraphQL ${stage} failed and is not a rotation failover case`,
        );
      }
      if (this.isFailoverRefusal(res.status, res.headers, bodyText)) {
        continue; // next installation in the rotation
      }
      throw new FailClosed(
        502,
        "github_project_failed",
        `GitHub GraphQL ${stage} failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }
    throw new FailClosed(
      502,
      "github_project_failed",
      `GitHub GraphQL ${stage} refused by every installation in the rotation (last HTTP ${lastStatus})`,
    );
  }

  async getProjectState(owner: string, number: number): Promise<GitHubProjectState | null> {
    // The owner may be an organization or a user; both fields are
    // queried and whichever resolves carries the project.
    const projectParts = `
      id
      fields(first: 50) {
        nodes {
          ... on ProjectV2SingleSelectField { id name options { id name } }
        }
      }
      items(first: 100, after: $cursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          content {
            __typename
            ... on Issue { id number repository { nameWithOwner } }
            ... on PullRequest { id number repository { nameWithOwner } }
          }
          fieldValues(first: 30) {
            nodes {
              ... on ProjectV2ItemFieldSingleSelectValue {
                name
                field { ... on ProjectV2SingleSelectField { name } }
              }
            }
          }
        }
      }`;
    const query = `
      query($login: String!, $number: Int!, $cursor: String) {
        organization(login: $login) { projectV2(number: $number) { ${projectParts} } }
        user(login: $login) { projectV2(number: $number) { ${projectParts} } }
      }`;
    interface RawItem {
      id?: unknown;
      content?: {
        number?: unknown;
        repository?: { nameWithOwner?: unknown };
        __typename?: unknown;
      } | null;
      fieldValues?: { nodes?: unknown[] };
    }
    let projectId: string | null = null;
    let fields: ProjectSelectField[] = [];
    const items: ProjectItemState[] = [];
    let cursor: string | null = null;
    for (let page = 0; page < MAX_PROJECT_PAGES; page++) {
      const data = await this.graphqlThroughRotation(query, { login: owner, number, cursor }, "project read");
      const holder = (data["organization"] ?? data["user"]) as
        | { projectV2?: Record<string, unknown> | null }
        | null
        | undefined;
      const project = holder?.projectV2 ?? null;
      if (!project) return null;
      if (typeof project["id"] === "string") projectId = project["id"];
      const rawFields = (project["fields"] as { nodes?: unknown[] } | undefined)?.nodes ?? [];
      fields = [];
      for (const raw of rawFields) {
        const f = raw as Record<string, unknown>;
        if (typeof f["id"] !== "string" || typeof f["name"] !== "string") continue;
        if (!Array.isArray(f["options"])) continue; // single-select fields only
        const options: ProjectFieldOption[] = [];
        for (const rawOption of f["options"]) {
          const o = rawOption as Record<string, unknown>;
          if (typeof o["id"] === "string" && typeof o["name"] === "string") {
            options.push({ id: o["id"], name: o["name"] });
          }
        }
        fields.push({ id: f["id"], name: f["name"], options });
      }
      const rawItems = (project["items"] as { nodes?: unknown[] } | undefined)?.nodes ?? [];
      for (const raw of rawItems) {
        const item = raw as RawItem;
        const content = item.content;
        if (typeof item.id !== "string" || !content) continue;
        // Only repo-addressable content is in the op vocabulary;
        // draft issues (no repository) are skipped, as are items
        // whose content the rotation cannot see.
        if (typeof content.number !== "number") continue;
        const repo = content.repository?.nameWithOwner;
        if (typeof repo !== "string") continue;
        const values: Record<string, string> = {};
        const rawValues = item.fieldValues?.nodes ?? [];
        for (const rawValue of rawValues) {
          const v = rawValue as Record<string, unknown>;
          const fieldName = (v["field"] as Record<string, unknown> | undefined)?.["name"];
          if (typeof v["name"] === "string" && typeof fieldName === "string") {
            values[fieldName] = v["name"];
          }
        }
        items.push({
          itemId: item.id,
          repo,
          kind: content.__typename === "PullRequest" ? "pr" : "issue",
          number: content.number,
          values,
        });
      }
      const pageInfo = (project["items"] as { pageInfo?: Record<string, unknown> } | undefined)?.pageInfo;
      if (pageInfo?.["hasNextPage"] === true && typeof pageInfo?.["endCursor"] === "string") {
        cursor = pageInfo["endCursor"];
      } else {
        break;
      }
    }
    if (projectId === null) return null;
    return { projectId, owner, number, fields, items };
  }

  async resolveContentId(repo: string, kind: "issue" | "pr", number: number): Promise<string | null> {
    const [owner, name] = repo.split("/");
    const data = await this.graphqlThroughRotation(
      `query($owner: String!, $name: String!, $number: Int!) {
        repository(owner: $owner, name: $name) {
          issue(number: $number) { id }
          pullRequest(number: $number) { id }
        }
      }`,
      { owner, name, number },
      "content resolve",
    );
    const repository = data["repository"] as Record<string, unknown> | null;
    if (!repository) return null;
    const node = repository[kind === "pr" ? "pullRequest" : "issue"] as Record<string, unknown> | null | undefined;
    return typeof node?.["id"] === "string" ? node["id"] : null;
  }

  async addProjectItem(projectId: string, contentId: string): Promise<{ itemId: string }> {
    const data = await this.graphqlThroughRotation(
      `mutation($projectId: ID!, $contentId: ID!) {
        addProjectV2ItemById(input: { projectId: $projectId, contentId: $contentId }) {
          item { id }
        }
      }`,
      { projectId, contentId },
      "item add",
    );
    const item = (data["addProjectV2ItemById"] as Record<string, unknown> | null)?.["item"] as
      | Record<string, unknown>
      | null
      | undefined;
    if (typeof item?.["id"] !== "string") {
      throw new FailClosed(502, "github_project_failed", "GitHub GraphQL item add returned a malformed body");
    }
    return { itemId: item["id"] };
  }

  async setProjectItemSingleSelect(
    projectId: string,
    itemId: string,
    fieldId: string,
    optionId: string,
  ): Promise<void> {
    await this.graphqlThroughRotation(
      `mutation($projectId: ID!, $itemId: ID!, $fieldId: ID!, $optionId: String!) {
        updateProjectV2ItemFieldValue(
          input: {
            projectId: $projectId
            itemId: $itemId
            fieldId: $fieldId
            value: { singleSelectOptionId: $optionId }
          }
        ) { projectV2Item { id } }
      }`,
      { projectId, itemId, fieldId, optionId },
      "field set",
    );
  }

  async editIssueLabels(repo: string, number: number, add: string[], remove: string[]): Promise<void> {
    const labelsUrl = `${GITHUB_API}/repos/${repo}/issues/${number}/labels`;
    if (add.length > 0) {
      const res = await this.mutateThroughRotation("POST", labelsUrl, { labels: add }, "github_label_failed");
      if (res.status < 200 || res.status >= 300) {
        throw new FailClosed(502, "github_label_failed", `GitHub label add failed (HTTP ${res.status})`);
      }
    }
    for (const label of remove) {
      // A 404 here means the label was not on the issue: the
      // removal is already true, which is all the caller needs.
      await this.mutateThroughRotation(
        "DELETE",
        `${labelsUrl}/${encodeURIComponent(label)}`,
        undefined,
        "github_label_failed",
      );
    }
  }

  // --- Hosted MCP GitHub App surface (#32235: F23, F24, F25) ---

  private recordRateLimit(headers: Headers): GitHubRateLimit | null {
    const rl = parseRateLimitHeaders(headers);
    if (rl) this.lastRateLimit = rl;
    return rl;
  }

  private isRateLimitRefusal(status: number, headers: Headers, bodyText: string): boolean {
    if (status === 429) return true;
    if (status !== 403) return false;
    if (headers.get("x-ratelimit-remaining") === "0") return true;
    if (headers.get("retry-after")?.trim()) return true;
    const lower = bodyText.toLowerCase();
    return lower.includes("rate limit") || lower.includes("secondary rate limit");
  }

  private orderedLegs(): CredentialLeg[] {
    const nowMs = this.now();
    const ready: CredentialLeg[] = [];
    const cooling: { leg: CredentialLeg; until: number }[] = [];
    for (const leg of this.legs) {
      const until = this.cooldowns.get(leg.legKey) ?? 0;
      if (until <= nowMs) ready.push(leg);
      else cooling.push({ leg, until });
    }
    cooling.sort((a, b) => a.until - b.until);
    return [...ready, ...cooling.map((c) => c.leg)];
  }

  private recordCooldown(legKey: string, headers: Headers): number | null {
    const retryMs = parseRetryAfterMs(headers, this.now());
    if (retryMs !== null) {
      this.cooldowns.set(legKey, this.now() + retryMs);
    }
    return retryMs;
  }

  private parsePullSummary(raw: Record<string, unknown>): GitHubPullRequestSummary | null {
    if (typeof raw["number"] !== "number" || typeof raw["html_url"] !== "string") return null;
    const head = (raw["head"] ?? {}) as Record<string, unknown>;
    const base = (raw["base"] ?? {}) as Record<string, unknown>;
    const headRepoObj = head["repo"] as Record<string, unknown> | null | undefined;
    const baseRepoObj = base["repo"] as Record<string, unknown> | null | undefined;
    const headRepo = typeof headRepoObj?.["full_name"] === "string" ? (headRepoObj["full_name"] as string) : null;
    const baseRepo = typeof baseRepoObj?.["full_name"] === "string" ? (baseRepoObj["full_name"] as string) : null;
    const labels: string[] = [];
    if (Array.isArray(raw["labels"])) {
      for (const label of raw["labels"]) {
        if (typeof label === "string") labels.push(label);
        else if (typeof label === "object" && label !== null) {
          const name = (label as Record<string, unknown>)["name"];
          if (typeof name === "string") labels.push(name);
        }
      }
    }
    const user = raw["user"] as Record<string, unknown> | null | undefined;
    const mergedAt = typeof raw["merged_at"] === "string" ? raw["merged_at"] : null;
    return {
      number: raw["number"],
      title: typeof raw["title"] === "string" ? raw["title"] : "",
      state: typeof raw["state"] === "string" ? raw["state"] : "open",
      draft: raw["draft"] === true,
      merged: raw["merged"] === true || mergedAt !== null,
      mergedAt,
      headRef: typeof head["ref"] === "string" ? head["ref"] : "",
      headSha: typeof head["sha"] === "string" ? head["sha"] : "",
      baseRef: typeof base["ref"] === "string" ? base["ref"] : "",
      baseSha: typeof base["sha"] === "string" ? base["sha"] : "",
      headRepo,
      isFork: headRepo !== null && baseRepo !== null ? headRepo !== baseRepo : headRepoObj?.["fork"] === true,
      labels,
      author: typeof user?.["login"] === "string" ? (user["login"] as string) : null,
      htmlUrl: raw["html_url"],
      updatedAt: typeof raw["updated_at"] === "string" ? raw["updated_at"] : null,
    };
  }

  private parsePullDetail(raw: Record<string, unknown>): GitHubPullRequestDetail | null {
    const summary = this.parsePullSummary(raw);
    if (!summary) return null;
    return {
      ...summary,
      body: typeof raw["body"] === "string" ? raw["body"] : "",
      mergeable: typeof raw["mergeable"] === "boolean" ? raw["mergeable"] : null,
      mergeableState: typeof raw["mergeable_state"] === "string" ? raw["mergeable_state"] : null,
    };
  }

  private async getCachedThroughRotation(
    url: string,
    opts: { bypassCache?: boolean; allowStaleFallback?: boolean } = {},
  ): Promise<{ status: number; bodyText: string; linkHeader: string | null; meta: GitHubReadMeta }> {
    const bypassCache = opts.bypassCache === true;
    const allowStaleFallback = opts.allowStaleFallback !== false;

    let lastStatus = 0;
    let sawRateLimit = false;
    let shortestRetryMs: number | null = null;
    let staleFallback: { cached: CachedHttpEntry; identity: GitHubCredentialIdentity } | null = null;
    // #32398: a 404 from one leg is recorded, not returned —
    // repository visibility is per-installation/credential, so the rotation
    // continues; only an all-legs 404 is the final answer.
    let notFound: { status: number; bodyText: string; linkHeader: string | null; meta: GitHubReadMeta } | null = null;

    for (const leg of this.orderedLegs()) {
      const identity = identityForLeg(leg);
      const cacheKey = `${leg.legKey}\n${url}`;
      const legCached = bypassCache ? null : await this.cache.get(cacheKey);
      const token = await this.legToken(leg, true);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        if (token.refusalStatus === 429) sawRateLimit = true;
        if (legCached && !staleFallback) staleFallback = { cached: legCached, identity };
        continue;
      }
      const headers: Record<string, string> = {
        authorization: `Bearer ${token}`,
        accept: "application/vnd.github+json",
        "x-github-api-version": "2022-11-28",
      };
      if (legCached?.etag && !bypassCache) {
        headers["if-none-match"] = legCached.etag;
      }
      const res = await this.fetchFn(url, { method: "GET", headers });
      const rl = this.recordRateLimit(res.headers);

      if (res.status === 304 && legCached) {
        return {
          status: 200,
          bodyText: legCached.bodyText,
          linkHeader: legCached.linkHeader,
          meta: {
            source: "github_cache",
            stale: false,
            generatedAt: new Date(legCached.cachedAtMs).toISOString(),
            etag: legCached.etag,
            rateLimit: rl ?? legCached.rateLimit ?? this.lastRateLimit,
            identity,
          },
        };
      }
      if (res.status === 200) {
        const bodyText = await res.text();
        const etag = res.headers.get("etag");
        const linkHeader = res.headers.get("link");
        const nowMs = this.now();
        await this.cache.set(cacheKey, {
          etag,
          status: 200,
          bodyText,
          linkHeader,
          cachedAtMs: nowMs,
          rateLimit: rl ?? this.lastRateLimit,
        });
        return {
          status: 200,
          bodyText,
          linkHeader,
          meta: {
            source: "github_live",
            stale: false,
            generatedAt: new Date(nowMs).toISOString(),
            etag,
            rateLimit: rl ?? this.lastRateLimit,
            identity,
          },
        };
      }
      if (res.status === 404) {
        notFound = {
          status: 404,
          bodyText: "",
          linkHeader: null,
          meta: {
            source: "github_live",
            stale: false,
            generatedAt: new Date(this.now()).toISOString(),
            etag: null,
            rateLimit: rl ?? this.lastRateLimit,
            identity,
          },
        };
        lastStatus = 404;
        continue; // another leg may see this repo (#32398)
      }
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      // IC-3 / F23 / #32361: MCP reads rotate ONLY on rate-limit refusals (429,
      // or 403 with rate-limit markers) and on repo-scoped 404s (#32398). Hard
      // 401/403 (including "Resource not accessible by integration"), 405/409,
      // and 422 fail closed without rotating.
      if (this.isRateLimitRefusal(res.status, res.headers, bodyText)) {
        sawRateLimit = true;
        if (legCached && !staleFallback) staleFallback = { cached: legCached, identity };
        const retryMs = this.recordCooldown(leg.legKey, res.headers);
        if (retryMs !== null && (shortestRetryMs === null || retryMs < shortestRetryMs)) {
          shortestRetryMs = retryMs;
        }
        if (this.sleepFn && retryMs !== null && retryMs > 0 && retryMs <= this.maxBackoffMs) {
          await this.sleepFn(retryMs);
        }
        continue;
      }
      const statusOut =
        res.status === 401 || res.status === 403 || res.status === 405 || res.status === 409 || res.status === 422
          ? res.status
          : 502;
      throw new FailClosed(
        statusOut,
        "github_read_failed",
        `GitHub read failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }

    // #32398: every leg answered 404 (none rate-limited into
    // silence) — that IS a definitive answer, so it beats the stale
    // fallback; callers surface it (item reads as null, list reads
    // as repo_not_visible), never as live data.
    if (notFound && !sawRateLimit) return notFound;
    if (allowStaleFallback && staleFallback) {
      return {
        status: 200,
        bodyText: staleFallback.cached.bodyText,
        linkHeader: staleFallback.cached.linkHeader,
        meta: {
          source: "github_cache",
          stale: true,
          generatedAt: new Date(staleFallback.cached.cachedAtMs).toISOString(),
          etag: staleFallback.cached.etag,
          rateLimit: this.lastRateLimit ?? staleFallback.cached.rateLimit,
          identity: staleFallback.identity,
        },
      };
    }
    if (sawRateLimit) {
      const hint = shortestRetryMs !== null ? ` (retry after ${Math.ceil(shortestRetryMs / 1000)}s)` : "";
      throw new FailClosed(429, "github_rate_limited", `GitHub rate limit exhausted across credentials${hint}`);
    }
    throw new FailClosed(
      502,
      "github_read_failed",
      `GitHub read refused by every credential in the rotation (last HTTP ${lastStatus})`,
    );
  }

  private async mutateMcpThroughRotation(
    method: string,
    url: string,
    payload: unknown,
    errorCode: string,
    passThroughStatuses: readonly number[] = [404],
  ): Promise<{ res: Response; identity: GitHubCredentialIdentity }> {
    let lastStatus = 0;
    let sawRateLimit = false;
    let shortestRetryMs: number | null = null;
    for (const leg of this.orderedLegs()) {
      const identity = identityForLeg(leg);
      const token = await this.legToken(leg, true);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        if (token.refusalStatus === 429) sawRateLimit = true;
        continue;
      }
      const res = await this.fetchFn(url, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          accept: "application/vnd.github+json",
          "x-github-api-version": "2022-11-28",
          ...(payload !== undefined ? { "content-type": "application/json" } : {}),
        },
        body: payload !== undefined ? JSON.stringify(payload) : undefined,
      });
      this.recordRateLimit(res.headers);
      if ((res.status >= 200 && res.status < 300) || passThroughStatuses.includes(res.status)) {
        return { res, identity };
      }
      const bodyText = await res.text().catch(() => "");
      lastStatus = res.status;
      // IC-3 / F23 / #32361: MCP writes rotate ONLY on rate-limit refusals
      // (429, or 403 with rate-limit markers). Hard 401/403 (including
      // "Resource not accessible by integration"), 422, and branch-protection
      // 405/409 fail closed without rotating.
      if (this.isRateLimitRefusal(res.status, res.headers, bodyText)) {
        sawRateLimit = true;
        const retryMs = this.recordCooldown(leg.legKey, res.headers);
        if (retryMs !== null && (shortestRetryMs === null || retryMs < shortestRetryMs)) {
          shortestRetryMs = retryMs;
        }
        if (this.sleepFn && retryMs !== null && retryMs > 0 && retryMs <= this.maxBackoffMs) {
          await this.sleepFn(retryMs);
        }
        continue;
      }
      const statusOut =
        res.status === 401 || res.status === 403 || res.status === 405 || res.status === 409 || res.status === 422
          ? res.status
          : 502;
      throw new FailClosed(
        statusOut,
        errorCode,
        `GitHub write failed (HTTP ${res.status}) and is not a rotation failover case`,
      );
    }
    if (sawRateLimit) {
      const hint = shortestRetryMs !== null ? ` (retry after ${Math.ceil(shortestRetryMs / 1000)}s)` : "";
      throw new FailClosed(429, "github_rate_limited", `GitHub rate limit exhausted across credentials${hint}`);
    }
    throw new FailClosed(
      502,
      errorCode,
      `GitHub write refused by every credential in the rotation (last HTTP ${lastStatus})`,
    );
  }

  async listBranches(repo: string, opts: GitHubListOpts = {}): Promise<GitHubPaginatedResult<GitHubBranch>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/branches?per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      // #32398: a list endpoint 404s only when NO configured
      // installation can see the repo (an empty repo answers 200
      // with []). That is an error, never a silent empty page.
      throw new FailClosed(
        404,
        "repo_not_visible",
        `repository ${repo} is not visible to any configured GitHub App installation (branches list 404 across the rotation)`,
      );
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub branches returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub branches returned a malformed body");
    }
    const items: GitHubBranch[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      const commit = obj["commit"] as Record<string, unknown> | undefined;
      if (typeof obj["name"] !== "string" || typeof commit?.["sha"] !== "string") continue;
      items.push({ name: obj["name"], sha: commit["sha"], protected: obj["protected"] === true });
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async listPullRequests(
    repo: string,
    opts: GitHubListPullsOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestSummary>> {
    validateRepoName(repo);
    const state = opts.state ?? "open";
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/pulls?state=${state}&per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      // #32398: see listBranches — an all-installations 404 is an
      // error (repo_not_visible), never a silent empty page.
      throw new FailClosed(
        404,
        "repo_not_visible",
        `repository ${repo} is not visible to any configured GitHub App installation (pulls list 404 across the rotation)`,
      );
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub pulls returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub pulls returned a malformed body");
    }
    const items: GitHubPullRequestSummary[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const parsed = this.parsePullSummary(entry as Record<string, unknown>);
      if (parsed) items.push(parsed);
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async getPullRequest(
    repo: string,
    number: number,
    opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubPullRequestDetail | null>> {
    validateRepoName(repo);
    const url = `${GITHUB_API}/repos/${repo}/pulls/${number}`;
    const res = await this.getCachedThroughRotation(url, {
      bypassCache: opts.bypassCache,
      allowStaleFallback: !opts.bypassCache,
    });
    if (res.status === 404) {
      return { data: null, meta: res.meta };
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub PR returned invalid JSON");
    }
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub PR returned a malformed body");
    }
    return { data: this.parsePullDetail(raw as Record<string, unknown>), meta: res.meta };
  }

  async getPullRequestDiffSummary(
    repo: string,
    number: number,
    opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubPullRequestDiffSummary | null>> {
    validateRepoName(repo);
    const url = `${GITHUB_API}/repos/${repo}/pulls/${number}/files?per_page=${MAX_DIFF_FILES}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      return { data: null, meta: res.meta };
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub PR files returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub PR files returned a malformed body");
    }
    const files: GitHubDiffFile[] = [];
    let additions = 0;
    let deletions = 0;
    let changes = 0;
    for (const entry of raw.slice(0, MAX_DIFF_FILES)) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["filename"] !== "string") continue;
      const add = typeof obj["additions"] === "number" ? obj["additions"] : 0;
      const del = typeof obj["deletions"] === "number" ? obj["deletions"] : 0;
      const chg = typeof obj["changes"] === "number" ? obj["changes"] : add + del;
      additions += add;
      deletions += del;
      changes += chg;
      files.push({
        filename: obj["filename"],
        status: typeof obj["status"] === "string" ? obj["status"] : "modified",
        additions: add,
        deletions: del,
        changes: chg,
      });
    }
    const truncated = raw.length > MAX_DIFF_FILES || nextLinkUrl(res.linkHeader) !== null;
    return {
      data: { number, filesCount: files.length, additions, deletions, changes, truncated, files },
      meta: res.meta,
    };
  }

  async listIssues(repo: string, opts: GitHubListIssuesOpts = {}): Promise<GitHubPaginatedResult<GitHubItem>> {
    validateRepoName(repo);
    const state = opts.state ?? "open";
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/issues?state=${state}&per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      // #32398: see listBranches — an all-installations 404 is an
      // error (repo_not_visible), never a silent empty page.
      throw new FailClosed(
        404,
        "repo_not_visible",
        `repository ${repo} is not visible to any configured GitHub App installation (issues list 404 across the rotation)`,
      );
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub issues returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub issues returned a malformed body");
    }
    const items: GitHubItem[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const item = this.toItem(repo, entry as Record<string, unknown>);
      if (item && item.kind === "issue") items.push(item);
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async getRateLimit(): Promise<GitHubRateLimit> {
    const res = await this.getCachedThroughRotation(`${GITHUB_API}/rate_limit`, {
      bypassCache: true,
      allowStaleFallback: false,
    });
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(res.bodyText) as Record<string, unknown>;
    } catch {
      if (this.lastRateLimit) return { ...this.lastRateLimit };
      throw new FailClosed(502, "github_read_failed", "GitHub rate_limit returned invalid JSON");
    }
    const core = ((parsed["resources"] as Record<string, unknown> | undefined)?.["core"] ?? parsed["rate"]) as
      | Record<string, unknown>
      | undefined;
    if (core && typeof core["remaining"] === "number" && typeof core["limit"] === "number") {
      const rl: GitHubRateLimit = {
        remaining: core["remaining"],
        limit: core["limit"],
        resetAt: typeof core["reset"] === "number" ? new Date(core["reset"] * 1000).toISOString() : null,
        used: typeof core["used"] === "number" ? core["used"] : Math.max(0, core["limit"] - core["remaining"]),
      };
      this.lastRateLimit = rl;
      return rl;
    }
    if (this.lastRateLimit) return { ...this.lastRateLimit };
    throw new FailClosed(502, "github_read_failed", "GitHub rate_limit returned a malformed body");
  }

  async listCommits(
    repo: string,
    opts: GitHubListCommitsOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubCommitSummary>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const params = new URLSearchParams({ per_page: String(perPage), page: String(page) });
    if (opts.sha !== undefined) {
      validateGitRef(opts.sha);
      params.set("sha", opts.sha);
    }
    if (opts.path !== undefined) {
      params.set("path", normalizeRepoPath(opts.path));
    }
    const url = `${GITHUB_API}/repos/${repo}/commits?${params.toString()}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      throw new FailClosed(
        404,
        "repo_not_visible",
        `repository ${repo} is not visible to any configured GitHub credential (commits list 404 across the rotation)`,
      );
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub commits returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub commits returned a malformed body");
    }
    const items: GitHubCommitSummary[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const parsed = this.parseCommitSummary(entry as Record<string, unknown>);
      if (parsed) items.push(parsed);
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  private parseCommitSummary(raw: Record<string, unknown>): GitHubCommitSummary | null {
    if (typeof raw["sha"] !== "string") return null;
    const commit = (raw["commit"] ?? {}) as Record<string, unknown>;
    const commitAuthor = (commit["author"] ?? {}) as Record<string, unknown>;
    const ghAuthor = raw["author"] as Record<string, unknown> | null | undefined;
    const parentsRaw = Array.isArray(raw["parents"]) ? raw["parents"] : [];
    const parents: string[] = [];
    for (const p of parentsRaw) {
      if (typeof p === "object" && p !== null && typeof (p as Record<string, unknown>)["sha"] === "string") {
        parents.push((p as Record<string, unknown>)["sha"] as string);
      }
    }
    return {
      sha: raw["sha"],
      message: typeof commit["message"] === "string" ? commit["message"] : "",
      authorName: typeof commitAuthor["name"] === "string" ? commitAuthor["name"] : null,
      authorLogin: typeof ghAuthor?.["login"] === "string" ? (ghAuthor["login"] as string) : null,
      authorDate: typeof commitAuthor["date"] === "string" ? commitAuthor["date"] : null,
      htmlUrl: typeof raw["html_url"] === "string" ? raw["html_url"] : null,
      parents,
    };
  }

  async getCommit(
    repo: string,
    ref: string,
    opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubCommitDetail | null>> {
    validateRepoName(repo);
    validateGitRef(ref);
    const url = `${GITHUB_API}/repos/${repo}/commits/${encodeURIComponent(ref)}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) return { data: null, meta: res.meta };
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub commit returned invalid JSON");
    }
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub commit returned a malformed body");
    }
    const obj = raw as Record<string, unknown>;
    const summary = this.parseCommitSummary(obj);
    if (!summary) {
      throw new FailClosed(502, "github_read_failed", "GitHub commit returned a malformed body");
    }
    const rawStats = obj["stats"] as Record<string, unknown> | undefined;
    const stats =
      rawStats && typeof rawStats["additions"] === "number" && typeof rawStats["deletions"] === "number"
        ? {
            additions: rawStats["additions"],
            deletions: rawStats["deletions"],
            total:
              typeof rawStats["total"] === "number" ? rawStats["total"] : rawStats["additions"] + rawStats["deletions"],
          }
        : null;
    const rawFiles = Array.isArray(obj["files"]) ? obj["files"] : [];
    const files: GitHubDiffFile[] = [];
    for (const entry of rawFiles.slice(0, MAX_DIFF_FILES)) {
      if (typeof entry !== "object" || entry === null) continue;
      const f = entry as Record<string, unknown>;
      if (typeof f["filename"] !== "string") continue;
      const add = typeof f["additions"] === "number" ? f["additions"] : 0;
      const del = typeof f["deletions"] === "number" ? f["deletions"] : 0;
      files.push({
        filename: f["filename"],
        status: typeof f["status"] === "string" ? f["status"] : "modified",
        additions: add,
        deletions: del,
        changes: typeof f["changes"] === "number" ? f["changes"] : add + del,
      });
    }
    return {
      data: { ...summary, stats, files, truncated: rawFiles.length > MAX_DIFF_FILES },
      meta: res.meta,
    };
  }

  async getFileContent(
    repo: string,
    path: string,
    opts: GitHubFileContentOpts = {},
  ): Promise<GitHubReadResult<GitHubFileContent | null>> {
    validateRepoName(repo);
    const cleanPath = normalizeRepoPath(path);
    const encodedPath = cleanPath.split("/").map(encodeURIComponent).join("/");
    let query = "";
    if (opts.ref !== undefined) {
      validateGitRef(opts.ref);
      query = `?ref=${encodeURIComponent(opts.ref)}`;
    }
    const maxBytes = Math.min(
      MAX_FILE_CONTENT_BYTES,
      Math.max(1, Math.floor(opts.maxBytes ?? DEFAULT_FILE_CONTENT_MAX_BYTES)),
    );
    const url = `${GITHUB_API}/repos/${repo}/contents/${encodedPath}${query}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) return { data: null, meta: res.meta };
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub contents returned invalid JSON");
    }
    if (Array.isArray(raw)) {
      throw new FailClosed(400, "path_is_directory", `path ${cleanPath} is a directory, not a file`);
    }
    if (typeof raw !== "object" || raw === null) {
      throw new FailClosed(502, "github_read_failed", "GitHub contents returned a malformed body");
    }
    const obj = raw as Record<string, unknown>;
    if (obj["type"] === "dir") {
      throw new FailClosed(400, "path_is_directory", `path ${cleanPath} is a directory, not a file`);
    }
    const sha = typeof obj["sha"] === "string" ? obj["sha"] : "";
    const size = typeof obj["size"] === "number" ? obj["size"] : 0;
    const rawEncoding = typeof obj["encoding"] === "string" ? obj["encoding"] : "none";
    const rawContent = typeof obj["content"] === "string" ? obj["content"] : "";
    let decoded = rawContent;
    let encoding: GitHubFileContent["encoding"] = "none";
    if (rawEncoding === "base64" && rawContent) {
      try {
        decoded = decodeBase64Utf8(rawContent);
        encoding = "utf-8";
      } catch {
        decoded = rawContent;
        encoding = "base64";
      }
    } else if (rawContent) {
      encoding = "utf-8";
    }
    const trunc = truncateUtf8(decoded, maxBytes);
    return {
      data: {
        path: typeof obj["path"] === "string" ? obj["path"] : cleanPath,
        ref: opts.ref ?? null,
        sha,
        size,
        encoding,
        content: trunc.text,
        truncated: trunc.truncated || (size > maxBytes && encoding === "none"),
      },
      meta: res.meta,
    };
  }

  async getIssue(
    repo: string,
    number: number,
    opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubItem | null>> {
    validateRepoName(repo);
    const url = `${GITHUB_API}/repos/${repo}/issues/${number}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) return { data: null, meta: res.meta };
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub issue returned invalid JSON");
    }
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub issue returned a malformed body");
    }
    const item = this.toItem(repo, raw as Record<string, unknown>);
    if (!item || item.kind !== "issue") return { data: null, meta: res.meta };
    return { data: item, meta: res.meta };
  }

  async listIssueCommentsMcp(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubIssueComment>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/issues/${number}/comments?per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      throw new FailClosed(404, "issue_not_found", `issue ${repo}#${number} not found`);
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub issue comments returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub issue comments returned a malformed body");
    }
    const items: GitHubIssueComment[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["id"] !== "number") continue;
      const user = obj["user"] as Record<string, unknown> | null | undefined;
      items.push({
        id: obj["id"],
        body: typeof obj["body"] === "string" ? obj["body"] : "",
        author: typeof user?.["login"] === "string" ? (user["login"] as string) : null,
        createdAt: typeof obj["created_at"] === "string" ? obj["created_at"] : null,
        updatedAt: typeof obj["updated_at"] === "string" ? obj["updated_at"] : null,
        htmlUrl: typeof obj["html_url"] === "string" ? obj["html_url"] : null,
      });
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async listPullRequestComments(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestComment>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/pulls/${number}/comments?per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub PR review comments returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub PR review comments returned a malformed body");
    }
    const items: GitHubPullRequestComment[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["id"] !== "number") continue;
      const user = obj["user"] as Record<string, unknown> | null | undefined;
      items.push({
        id: obj["id"],
        body: typeof obj["body"] === "string" ? obj["body"] : "",
        author: typeof user?.["login"] === "string" ? (user["login"] as string) : null,
        path: typeof obj["path"] === "string" ? obj["path"] : null,
        line: typeof obj["line"] === "number" ? obj["line"] : null,
        side: typeof obj["side"] === "string" ? obj["side"] : null,
        commitId: typeof obj["commit_id"] === "string" ? obj["commit_id"] : null,
        inReplyToId: typeof obj["in_reply_to_id"] === "number" ? obj["in_reply_to_id"] : null,
        createdAt: typeof obj["created_at"] === "string" ? obj["created_at"] : null,
        updatedAt: typeof obj["updated_at"] === "string" ? obj["updated_at"] : null,
        htmlUrl: typeof obj["html_url"] === "string" ? obj["html_url"] : null,
      });
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async listPullRequestReviews(
    repo: string,
    number: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubPullRequestReview>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/pulls/${number}/reviews?per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    let raw: unknown;
    try {
      raw = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub PR reviews returned invalid JSON");
    }
    if (!Array.isArray(raw)) {
      throw new FailClosed(502, "github_read_failed", "GitHub PR reviews returned a malformed body");
    }
    const items: GitHubPullRequestReview[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["id"] !== "number") continue;
      const user = obj["user"] as Record<string, unknown> | null | undefined;
      items.push({
        id: obj["id"],
        state: typeof obj["state"] === "string" ? obj["state"] : "COMMENTED",
        body: typeof obj["body"] === "string" ? obj["body"] : "",
        author: typeof user?.["login"] === "string" ? (user["login"] as string) : null,
        commitId: typeof obj["commit_id"] === "string" ? obj["commit_id"] : null,
        submittedAt: typeof obj["submitted_at"] === "string" ? obj["submitted_at"] : null,
        htmlUrl: typeof obj["html_url"] === "string" ? obj["html_url"] : null,
      });
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async listCheckRuns(
    repo: string,
    ref: string,
    opts: GitHubListOpts = {},
  ): Promise<GitHubReadResult<GitHubChecksSummary | null>> {
    validateRepoName(repo);
    validateGitRef(ref);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const encRef = encodeURIComponent(ref);
    const checksRes = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/commits/${encRef}/check-runs?per_page=${perPage}&page=${page}`,
      { bypassCache: opts.bypassCache },
    );
    if (checksRes.status === 404) return { data: null, meta: checksRes.meta };
    let checksRaw: Record<string, unknown>;
    try {
      checksRaw = JSON.parse(checksRes.bodyText) as Record<string, unknown>;
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub check-runs returned invalid JSON");
    }
    const checkRuns: GitHubCheckRun[] = [];
    const rawRuns = Array.isArray(checksRaw["check_runs"]) ? checksRaw["check_runs"] : [];
    for (const entry of rawRuns) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["id"] !== "number" || typeof obj["name"] !== "string") continue;
      const output = obj["output"] as Record<string, unknown> | undefined;
      checkRuns.push({
        id: obj["id"],
        name: obj["name"],
        status: typeof obj["status"] === "string" ? obj["status"] : "unknown",
        conclusion: typeof obj["conclusion"] === "string" ? obj["conclusion"] : null,
        headSha: typeof obj["head_sha"] === "string" ? obj["head_sha"] : null,
        startedAt: typeof obj["started_at"] === "string" ? obj["started_at"] : null,
        completedAt: typeof obj["completed_at"] === "string" ? obj["completed_at"] : null,
        htmlUrl: typeof obj["html_url"] === "string" ? obj["html_url"] : null,
        outputTitle: typeof output?.["title"] === "string" ? (output["title"] as string) : null,
        outputSummary: typeof output?.["summary"] === "string" ? (output["summary"] as string) : null,
      });
    }
    let combinedState: string | null = null;
    const statuses: GitHubCommitStatus[] = [];
    const statusRes = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/commits/${encRef}/status?per_page=100`,
      { bypassCache: opts.bypassCache },
    );
    if (statusRes.status === 200) {
      try {
        const statusRaw = JSON.parse(statusRes.bodyText) as Record<string, unknown>;
        if (typeof statusRaw["state"] === "string") combinedState = statusRaw["state"];
        const rawStatuses = Array.isArray(statusRaw["statuses"]) ? statusRaw["statuses"] : [];
        for (const entry of rawStatuses) {
          if (typeof entry !== "object" || entry === null) continue;
          const s = entry as Record<string, unknown>;
          if (typeof s["context"] !== "string" || typeof s["state"] !== "string") continue;
          statuses.push({
            context: s["context"],
            state: s["state"],
            description: typeof s["description"] === "string" ? s["description"] : null,
            targetUrl: typeof s["target_url"] === "string" ? s["target_url"] : null,
            updatedAt: typeof s["updated_at"] === "string" ? s["updated_at"] : null,
          });
        }
      } catch {
        // Ignore malformed optional combined status; check-runs remain authoritative.
      }
    }
    const totalCount = typeof checksRaw["total_count"] === "number" ? checksRaw["total_count"] : checkRuns.length;
    return {
      data: { ref, combinedState, totalCount, checkRuns, statuses },
      meta: checksRes.meta,
    };
  }

  private parseIssueGraphRefs(defaultRepo: string, bodyText: string): GitHubIssueGraphRef[] {
    let raw: unknown;
    try {
      raw = JSON.parse(bodyText);
    } catch {
      return [];
    }
    if (!Array.isArray(raw)) return [];
    const out: GitHubIssueGraphRef[] = [];
    for (const entry of raw) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["number"] !== "number") continue;
      const repoObj = obj["repository"] as Record<string, unknown> | undefined;
      const repo = typeof repoObj?.["full_name"] === "string" ? (repoObj["full_name"] as string) : defaultRepo;
      out.push({
        number: obj["number"],
        repo,
        title: typeof obj["title"] === "string" ? obj["title"] : null,
        state: typeof obj["state"] === "string" ? obj["state"] : null,
        htmlUrl: typeof obj["html_url"] === "string" ? obj["html_url"] : null,
      });
    }
    return out;
  }

  private async readOptionalIssueGraphList(
    defaultRepo: string,
    url: string,
    bypassCache: boolean,
  ): Promise<GitHubIssueGraphRef[]> {
    try {
      const res = await this.getCachedThroughRotation(url, { bypassCache });
      if (res.status !== 200) return [];
      return this.parseIssueGraphRefs(defaultRepo, res.bodyText);
    } catch (err) {
      // Never swallow auth/rate-limit errors; only treat 404/422 (feature unavailable) as empty.
      if (err instanceof FailClosed && (err.status === 404 || err.status === 422)) {
        return [];
      }
      throw err;
    }
  }

  async getIssueGraph(
    repo: string,
    number: number,
    opts: { bypassCache?: boolean } = {},
  ): Promise<GitHubReadResult<GitHubIssueGraph | null>> {
    validateRepoName(repo);
    const bypassCache = opts.bypassCache === true;
    const issueRes = await this.getCachedThroughRotation(`${GITHUB_API}/repos/${repo}/issues/${number}`, {
      bypassCache,
    });
    if (issueRes.status === 404) return { data: null, meta: issueRes.meta };
    let parent: GitHubIssueGraphRef | null = null;
    try {
      const raw = JSON.parse(issueRes.bodyText) as Record<string, unknown>;
      const parentUrl = raw["parent_issue_url"];
      if (typeof parentUrl === "string") {
        const m = /\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)$/.exec(parentUrl);
        if (m) {
          parent = {
            number: Number(m[2]),
            repo: m[1],
            title: null,
            state: null,
            htmlUrl: null,
          };
        }
      }
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub issue returned invalid JSON");
    }
    const [subIssues, blockedBy, blocking] = await Promise.all([
      this.readOptionalIssueGraphList(
        repo,
        `${GITHUB_API}/repos/${repo}/issues/${number}/sub_issues?per_page=100`,
        bypassCache,
      ),
      this.readOptionalIssueGraphList(
        repo,
        `${GITHUB_API}/repos/${repo}/issues/${number}/dependencies/blocked_by?per_page=100`,
        bypassCache,
      ),
      this.readOptionalIssueGraphList(
        repo,
        `${GITHUB_API}/repos/${repo}/issues/${number}/dependencies/blocking?per_page=100`,
        bypassCache,
      ),
    ]);
    return {
      data: { number, parent, subIssues, blockedBy, blocking },
      meta: issueRes.meta,
    };
  }

  async listWorkflowRunArtifacts(
    repo: string,
    runId: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<GitHubWorkflowRunArtifact>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const url = `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/artifacts?per_page=${perPage}&page=${page}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: opts.bypassCache });
    if (res.status === 404) {
      throw new FailClosed(404, "workflow_run_not_found", `workflow run ${repo}#${runId} not found`);
    }
    let raw: Record<string, unknown>;
    try {
      raw = JSON.parse(res.bodyText) as Record<string, unknown>;
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub artifacts returned invalid JSON");
    }
    const list = Array.isArray(raw["artifacts"]) ? raw["artifacts"] : [];
    const items: GitHubWorkflowRunArtifact[] = [];
    for (const entry of list) {
      if (typeof entry !== "object" || entry === null) continue;
      const obj = entry as Record<string, unknown>;
      if (typeof obj["id"] !== "number" || typeof obj["name"] !== "string") continue;
      const wfRun = obj["workflow_run"] as Record<string, unknown> | undefined;
      // Metadata only: never expose archive_download_url or download tokens.
      items.push({
        id: obj["id"],
        name: obj["name"],
        sizeInBytes: typeof obj["size_in_bytes"] === "number" ? obj["size_in_bytes"] : 0,
        expired: obj["expired"] === true,
        createdAt: typeof obj["created_at"] === "string" ? obj["created_at"] : null,
        updatedAt: typeof obj["updated_at"] === "string" ? obj["updated_at"] : null,
        expiresAt: typeof obj["expires_at"] === "string" ? obj["expires_at"] : null,
        workflowRunId: typeof wfRun?.["id"] === "number" ? (wfRun["id"] as number) : runId,
        workflowRunHeadSha: typeof wfRun?.["head_sha"] === "string" ? (wfRun["head_sha"] as string) : null,
      });
    }
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async createIssue(repo: string, input: GitHubCreateIssueInput): Promise<GitHubIssueMutationResult> {
    validateRepoName(repo);
    const payload: Record<string, unknown> = { title: input.title };
    if (input.body !== undefined) payload["body"] = input.body;
    if (input.labels !== undefined) payload["labels"] = input.labels;
    const { res, identity } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/issues`,
      payload,
      "github_issue_create_failed",
      [],
    );
    const raw = (await res.json()) as Record<string, unknown>;
    const item = this.toItem(repo, raw);
    if (!item) {
      throw new FailClosed(502, "github_issue_create_failed", "GitHub issue create returned a malformed body");
    }
    return { ...item, identity };
  }

  async updateIssue(repo: string, number: number, input: GitHubUpdateIssueInput): Promise<GitHubIssueMutationResult> {
    validateRepoName(repo);
    const payload: Record<string, unknown> = {};
    if (input.title !== undefined) payload["title"] = input.title;
    if (input.body !== undefined) payload["body"] = input.body;
    if (input.state !== undefined) payload["state"] = input.state;
    if (input.stateReason !== undefined) payload["state_reason"] = input.stateReason;
    if (input.labels !== undefined) payload["labels"] = input.labels;
    const { res, identity } = await this.mutateMcpThroughRotation(
      "PATCH",
      `${GITHUB_API}/repos/${repo}/issues/${number}`,
      payload,
      "github_issue_update_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "issue_not_found", `issue ${repo}#${number} not found`);
    }
    const raw = (await res.json()) as Record<string, unknown>;
    const item = this.toItem(repo, raw);
    if (!item) {
      throw new FailClosed(502, "github_issue_update_failed", "GitHub issue update returned a malformed body");
    }
    return { ...item, identity };
  }

  async postIssueCommentMcp(repo: string, number: number, body: string): Promise<GitHubCommentResult> {
    validateRepoName(repo);
    const { res, identity } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/issues/${number}/comments`,
      { body },
      "github_comment_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "issue_not_found", `issue ${repo}#${number} not found`);
    }
    const created = (await res.json()) as { html_url?: unknown; id?: unknown };
    if (typeof created.html_url !== "string") {
      throw new FailClosed(502, "github_comment_failed", "GitHub comment returned a malformed body");
    }
    return {
      url: created.html_url,
      ...(typeof created.id === "number" ? { id: created.id } : {}),
      identity,
    };
  }

  async createPullRequest(repo: string, input: GitHubCreatePullRequestInput): Promise<GitHubPullRequestDetail> {
    validateRepoName(repo);
    const { res } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/pulls`,
      {
        title: input.title,
        body: input.body,
        head: input.head,
        base: input.base,
        ...(input.draft !== undefined ? { draft: input.draft } : {}),
      },
      "github_pr_create_failed",
      [],
    );
    const raw = (await res.json()) as Record<string, unknown>;
    const detail = this.parsePullDetail(raw);
    if (!detail) {
      throw new FailClosed(502, "github_pr_create_failed", "GitHub PR create returned a malformed body");
    }
    return detail;
  }

  async createBranch(
    repo: string,
    input: { branch: string; fromSha: string },
  ): Promise<{ ref: string; sha: string; url: string }> {
    validateRepoName(repo);
    if (!SHA_HEX_RE.test(input.fromSha)) {
      throw new FailClosed(400, "invalid_args", "from_sha must be a 40-char hex SHA");
    }
    const { res } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/git/refs`,
      { ref: `refs/heads/${input.branch}`, sha: input.fromSha },
      "github_branch_create_failed",
      [],
    );
    const raw = (await res.json()) as { ref?: unknown; url?: unknown; object?: { sha?: unknown } };
    if (typeof raw.ref !== "string" || typeof raw.object?.sha !== "string") {
      throw new FailClosed(502, "github_branch_create_failed", "GitHub branch create returned a malformed body");
    }
    return {
      ref: raw.ref,
      sha: raw.object.sha,
      url: typeof raw.url === "string" ? raw.url : "",
    };
  }

  async putFile(
    repo: string,
    input: { path: string; branch: string; message: string; content: string; sha?: string },
  ): Promise<{ path: string; branch: string; commitSha: string; contentSha: string; htmlUrl: string }> {
    validateRepoName(repo);
    const encodedPath = input.path
      .split("/")
      .map((seg) => encodeURIComponent(seg))
      .join("/");
    const bytes = new TextEncoder().encode(input.content);
    let binary = "";
    for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]!);
    const base64Content = btoa(binary);
    const { res } = await this.mutateMcpThroughRotation(
      "PUT",
      `${GITHUB_API}/repos/${repo}/contents/${encodedPath}`,
      {
        message: input.message,
        branch: input.branch,
        content: base64Content,
        ...(input.sha ? { sha: input.sha } : {}),
      },
      "github_file_put_failed",
      [],
    );
    const raw = (await res.json()) as {
      content?: { path?: unknown; sha?: unknown; html_url?: unknown };
      commit?: { sha?: unknown };
    };
    if (typeof raw.commit?.sha !== "string" || typeof raw.content?.sha !== "string") {
      throw new FailClosed(502, "github_file_put_failed", "GitHub file put returned a malformed body");
    }
    return {
      path: typeof raw.content.path === "string" ? raw.content.path : input.path,
      branch: input.branch,
      commitSha: raw.commit.sha,
      contentSha: raw.content.sha,
      htmlUrl: typeof raw.content.html_url === "string" ? raw.content.html_url : "",
    };
  }

  private async resolveBaseForBranchWrite(
    repo: string,
    branch: string,
    createBranchFrom?: string,
    expectedHeadSha?: string,
  ): Promise<{ parentSha: string; baseTree: string; createdBranch: boolean }> {
    const refUrl = `${GITHUB_API}/repos/${repo}/git/ref/heads/${encodeURIComponent(branch)}`;
    const refRes = await this.getCachedThroughRotation(refUrl, { bypassCache: true, allowStaleFallback: false });
    let parentSha = "";
    let createdBranch = false;

    if (refRes.status === 200) {
      const refData = JSON.parse(refRes.bodyText) as { object?: { sha?: unknown } };
      parentSha = typeof refData.object?.sha === "string" ? refData.object.sha : "";
      if (!parentSha) {
        throw new FailClosed(502, "github_ref_read_failed", "GitHub ref read returned malformed SHA");
      }
    } else if (refRes.status === 404) {
      if (!createBranchFrom) {
        throw new FailClosed(404, "branch_not_found", `branch ${branch} not found in ${repo}`);
      }
      createdBranch = true;
      const trimmedFrom = createBranchFrom.trim().replace(/^refs\/heads\//, "");
      if (/^[0-9a-f]{40}$/i.test(trimmedFrom)) {
        parentSha = trimmedFrom.toLowerCase();
      } else {
        const fromUrl = `${GITHUB_API}/repos/${repo}/git/ref/heads/${encodeURIComponent(trimmedFrom)}`;
        const fromRes = await this.getCachedThroughRotation(fromUrl, { bypassCache: true, allowStaleFallback: false });
        if (fromRes.status === 404) {
          throw new FailClosed(404, "base_branch_not_found", `base branch ${trimmedFrom} not found in ${repo}`);
        }
        if (fromRes.status !== 200) {
          throw new FailClosed(502, "github_ref_read_failed", `GitHub base ref read failed (HTTP ${fromRes.status})`);
        }
        const fromData = JSON.parse(fromRes.bodyText) as { object?: { sha?: unknown } };
        parentSha = typeof fromData.object?.sha === "string" ? fromData.object.sha : "";
        if (!parentSha) {
          throw new FailClosed(502, "github_ref_read_failed", "GitHub base ref read returned malformed SHA");
        }
      }
    } else {
      throw new FailClosed(502, "github_ref_read_failed", `GitHub ref read failed (HTTP ${refRes.status})`);
    }

    if (expectedHeadSha && expectedHeadSha.toLowerCase() !== parentSha.toLowerCase()) {
      throw new FailClosed(409, "head_sha_mismatch", `expected ${expectedHeadSha}, actual ${parentSha}`);
    }

    const parentCommitUrl = `${GITHUB_API}/repos/${repo}/git/commits/${parentSha}`;
    const parentRes = await this.getCachedThroughRotation(parentCommitUrl, {
      bypassCache: true,
      allowStaleFallback: false,
    });
    if (parentRes.status !== 200) {
      throw new FailClosed(502, "github_commit_read_failed", `GitHub commit read failed (HTTP ${parentRes.status})`);
    }
    const parentCommit = JSON.parse(parentRes.bodyText) as { tree?: { sha?: unknown } };
    const baseTree = typeof parentCommit.tree?.sha === "string" ? parentCommit.tree.sha : "";
    if (!baseTree) {
      throw new FailClosed(502, "github_commit_read_failed", "GitHub parent commit missing tree SHA");
    }
    return { parentSha, baseTree, createdBranch };
  }

  private async buildGitTreeEntries(
    repo: string,
    files: Array<{
      path: string;
      content?: string;
      delete?: boolean;
      encoding?: "utf-8" | "base64";
      mode?: "100644" | "100755" | "120000";
    }>,
  ): Promise<Array<Record<string, unknown>>> {
    const entries: Array<Record<string, unknown>> = [];
    for (const f of files) {
      const mode = f.mode ?? "100644";
      if (f.delete === true) {
        entries.push({ path: f.path, mode, type: "blob", sha: null });
        continue;
      }
      if (f.encoding === "base64") {
        const { res: blobRes } = await this.mutateMcpThroughRotation(
          "POST",
          `${GITHUB_API}/repos/${repo}/git/blobs`,
          { content: f.content ?? "", encoding: "base64" },
          "github_blob_create_failed",
          [],
        );
        const blobData = (await blobRes.json()) as { sha?: unknown };
        if (typeof blobData.sha !== "string") {
          throw new FailClosed(502, "github_blob_create_failed", "GitHub blob create returned malformed SHA");
        }
        entries.push({ path: f.path, mode, type: "blob", sha: blobData.sha });
      } else {
        entries.push({ path: f.path, mode, type: "blob", content: f.content ?? "" });
      }
    }
    return entries;
  }

  private async finalizeBranchRef(
    repo: string,
    branch: string,
    headSha: string,
    createdBranch: boolean,
  ): Promise<void> {
    if (createdBranch) {
      await this.mutateMcpThroughRotation(
        "POST",
        `${GITHUB_API}/repos/${repo}/git/refs`,
        { ref: `refs/heads/${branch}`, sha: headSha },
        "github_ref_create_failed",
        [],
      );
    } else {
      await this.mutateMcpThroughRotation(
        "PATCH",
        `${GITHUB_API}/repos/${repo}/git/refs/heads/${encodeURIComponent(branch)}`,
        { sha: headSha, force: false },
        "github_ref_update_failed",
        [],
      );
    }
  }

  async createCommit(
    repo: string,
    input: {
      branch: string;
      message: string;
      files: Array<{
        path: string;
        content?: string;
        delete?: boolean;
        encoding?: "utf-8" | "base64";
        mode?: "100644" | "100755" | "120000";
      }>;
      expectedHeadSha?: string;
      createBranchFrom?: string;
      author?: { name: string; email: string; date?: string };
    },
  ): Promise<{
    branch: string;
    commitSha: string;
    treeSha: string;
    parentSha: string;
    htmlUrl: string;
    createdBranch?: boolean;
  }> {
    validateRepoName(repo);
    const { parentSha, baseTree, createdBranch } = await this.resolveBaseForBranchWrite(
      repo,
      input.branch,
      input.createBranchFrom,
      input.expectedHeadSha,
    );
    const treeEntries = await this.buildGitTreeEntries(repo, input.files);
    const { res: treeRes } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/git/trees`,
      { base_tree: baseTree, tree: treeEntries },
      "github_tree_create_failed",
      [],
    );
    const treeData = (await treeRes.json()) as { sha?: unknown };
    if (typeof treeData.sha !== "string") {
      throw new FailClosed(502, "github_tree_create_failed", "GitHub tree create returned malformed SHA");
    }
    const commitPayload: Record<string, unknown> = {
      message: input.message,
      tree: treeData.sha,
      parents: [parentSha],
    };
    if (input.author) {
      commitPayload["author"] = input.author;
    }
    const { res: commitRes } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/git/commits`,
      commitPayload,
      "github_commit_create_failed",
      [],
    );
    const commitData = (await commitRes.json()) as { sha?: unknown; html_url?: unknown };
    if (typeof commitData.sha !== "string") {
      throw new FailClosed(502, "github_commit_create_failed", "GitHub commit create returned malformed SHA");
    }
    await this.finalizeBranchRef(repo, input.branch, commitData.sha, createdBranch);
    return {
      branch: input.branch,
      commitSha: commitData.sha,
      treeSha: treeData.sha,
      parentSha,
      createdBranch,
      htmlUrl:
        typeof commitData.html_url === "string"
          ? commitData.html_url
          : `https://github.com/${repo}/commit/${commitData.sha}`,
    };
  }

  async pushCommits(
    repo: string,
    input: {
      branch: string;
      commits: Array<{
        message: string;
        files: Array<{
          path: string;
          content?: string;
          delete?: boolean;
          encoding?: "utf-8" | "base64";
          mode?: "100644" | "100755" | "120000";
        }>;
        author?: { name: string; email: string; date?: string };
      }>;
      createBranchFrom?: string;
      expectedHeadSha?: string;
    },
  ): Promise<{
    branch: string;
    createdBranch: boolean;
    baseSha: string;
    headSha: string;
    commits: Array<{ commitSha: string; treeSha: string; parentSha: string; message: string; htmlUrl: string }>;
  }> {
    validateRepoName(repo);
    const {
      parentSha: baseSha,
      baseTree: initialTree,
      createdBranch,
    } = await this.resolveBaseForBranchWrite(repo, input.branch, input.createBranchFrom, input.expectedHeadSha);
    let prevSha = baseSha;
    let prevTree = initialTree;
    const pushed: Array<{ commitSha: string; treeSha: string; parentSha: string; message: string; htmlUrl: string }> =
      [];

    for (const c of input.commits) {
      const treeEntries = await this.buildGitTreeEntries(repo, c.files);
      const { res: treeRes } = await this.mutateMcpThroughRotation(
        "POST",
        `${GITHUB_API}/repos/${repo}/git/trees`,
        { base_tree: prevTree, tree: treeEntries },
        "github_tree_create_failed",
        [],
      );
      const treeData = (await treeRes.json()) as { sha?: unknown };
      if (typeof treeData.sha !== "string") {
        throw new FailClosed(502, "github_tree_create_failed", "GitHub tree create returned malformed SHA");
      }
      const commitPayload: Record<string, unknown> = {
        message: c.message,
        tree: treeData.sha,
        parents: [prevSha],
      };
      if (c.author) {
        commitPayload["author"] = c.author;
      }
      const { res: commitRes } = await this.mutateMcpThroughRotation(
        "POST",
        `${GITHUB_API}/repos/${repo}/git/commits`,
        commitPayload,
        "github_commit_create_failed",
        [],
      );
      const commitData = (await commitRes.json()) as { sha?: unknown; html_url?: unknown };
      if (typeof commitData.sha !== "string") {
        throw new FailClosed(502, "github_commit_create_failed", "GitHub commit create returned malformed SHA");
      }
      pushed.push({
        commitSha: commitData.sha,
        treeSha: treeData.sha,
        parentSha: prevSha,
        message: c.message,
        htmlUrl:
          typeof commitData.html_url === "string"
            ? commitData.html_url
            : `https://github.com/${repo}/commit/${commitData.sha}`,
      });
      prevSha = commitData.sha;
      prevTree = treeData.sha;
    }

    await this.finalizeBranchRef(repo, input.branch, prevSha, createdBranch);
    return {
      branch: input.branch,
      createdBranch,
      baseSha,
      headSha: prevSha,
      commits: pushed,
    };
  }

  async proxyGitSmartHttp(
    repo: string,
    req: {
      service: "git-upload-pack" | "git-receive-pack";
      endpoint: "info/refs" | "git-upload-pack" | "git-receive-pack";
      method: "GET" | "POST";
      body?: Uint8Array;
      contentType?: string;
      accept?: string;
    },
  ): Promise<{
    status: number;
    contentType: string;
    body: Uint8Array;
    identity: GitHubCredentialIdentity;
  }> {
    validateRepoName(repo);
    const targetUrl =
      req.endpoint === "info/refs"
        ? `https://github.com/${repo}.git/info/refs?service=${encodeURIComponent(req.service)}`
        : `https://github.com/${repo}.git/${req.endpoint}`;

    let lastStatus = 0;
    let sawRateLimit = false;
    for (const leg of this.orderedLegs()) {
      const identity = identityForLeg(leg);
      const token = await this.legToken(leg, true);
      if (typeof token !== "string") {
        lastStatus = token.refusalStatus;
        if (token.refusalStatus === 429) sawRateLimit = true;
        continue;
      }
      const headers = new Headers();
      headers.set("authorization", `Basic ${btoa(`x-access-token:${token}`)}`);
      headers.set("user-agent", "git/2.45.0");
      if (req.accept) headers.set("accept", req.accept);
      if (req.contentType) headers.set("content-type", req.contentType);

      const res = await this.fetchFn(targetUrl, {
        method: req.method,
        headers,
        body: req.method === "POST" && req.body ? (req.body as unknown as BodyInit) : undefined,
      });
      if (res.status === 429) {
        sawRateLimit = true;
        lastStatus = res.status;
        this.recordCooldown(leg.legKey, res.headers);
        continue;
      }
      const bodyBytes = new Uint8Array(await res.arrayBuffer());
      const contentType = res.headers.get("content-type") ?? "application/octet-stream";
      if (res.status === 401 || res.status === 403) {
        // Never leak upstream auth headers or token values.
        const msg =
          res.status === 401
            ? "GitHub Smart HTTP rejected credentials"
            : "GitHub Smart HTTP denied access for this repository";
        throw new FailClosed(res.status, "github_git_http_denied", msg);
      }
      return {
        status: res.status,
        contentType,
        body: bodyBytes,
        identity,
      };
    }

    if (sawRateLimit) {
      throw new FailClosed(
        429,
        "github_rate_limited",
        `all GitHub credential legs rate-limited (last HTTP ${lastStatus})`,
      );
    }
    throw new FailClosed(503, "github_unavailable", `no GitHub credential leg available (last HTTP ${lastStatus})`);
  }

  async deleteBranch(repo: string, branch: string): Promise<{ ref: string; deleted: true }> {
    validateRepoName(repo);
    const { res } = await this.mutateMcpThroughRotation(
      "DELETE",
      `${GITHUB_API}/repos/${repo}/git/refs/heads/${encodeURIComponent(branch)}`,
      {},
      "github_branch_delete_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "branch_not_found", `branch ${branch} not found in ${repo}`);
    }
    return { ref: `refs/heads/${branch}`, deleted: true };
  }

  async updatePullRequest(
    repo: string,
    number: number,
    input: GitHubUpdatePullRequestInput,
  ): Promise<GitHubPullRequestDetail> {
    validateRepoName(repo);
    const payload: Record<string, unknown> = {};
    if (input.title !== undefined) payload["title"] = input.title;
    if (input.body !== undefined) payload["body"] = input.body;
    if (input.state !== undefined) payload["state"] = input.state;
    const { res } = await this.mutateMcpThroughRotation(
      "PATCH",
      `${GITHUB_API}/repos/${repo}/pulls/${number}`,
      payload,
      "github_pr_update_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    const raw = (await res.json()) as Record<string, unknown>;
    const detail = this.parsePullDetail(raw);
    if (!detail) {
      throw new FailClosed(502, "github_pr_update_failed", "GitHub PR update returned a malformed body");
    }
    return detail;
  }

  async postPullRequestComment(repo: string, number: number, body: string): Promise<GitHubCommentResult> {
    validateRepoName(repo);
    const { res, identity } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/issues/${number}/comments`,
      { body },
      "github_comment_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    const created = (await res.json()) as { html_url?: unknown; id?: unknown };
    if (typeof created.html_url !== "string") {
      throw new FailClosed(502, "github_comment_failed", "GitHub comment returned a malformed body");
    }
    return {
      url: created.html_url,
      ...(typeof created.id === "number" ? { id: created.id } : {}),
      identity,
    };
  }

  async createPullRequestReview(
    repo: string,
    number: number,
    input: GitHubCreatePullRequestReviewInput,
  ): Promise<GitHubPullRequestReviewResult> {
    validateRepoName(repo);
    if (!SHA_HEX_RE.test(input.expectedHeadSha)) {
      throw new FailClosed(400, "invalid_head_sha", "expectedHeadSha must be a 40-char hex SHA");
    }
    const fresh = await this.getPullRequest(repo, number, { bypassCache: true });
    if (!fresh.data) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    if (fresh.data.headSha !== input.expectedHeadSha) {
      throw new FailClosed(
        409,
        "head_sha_mismatch",
        `PR ${repo}#${number} head SHA ${fresh.data.headSha} does not match expected ${input.expectedHeadSha}`,
      );
    }
    const payload: Record<string, unknown> = {
      commit_id: input.expectedHeadSha,
      event: input.event,
    };
    if (input.body !== undefined) payload["body"] = input.body;
    const { res, identity } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/pulls/${number}/reviews`,
      payload,
      "github_pr_review_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    const raw = (await res.json()) as Record<string, unknown>;
    const user = raw["user"] as Record<string, unknown> | null | undefined;
    return {
      id: typeof raw["id"] === "number" ? raw["id"] : null,
      state: typeof raw["state"] === "string" ? raw["state"] : input.event,
      body: typeof raw["body"] === "string" ? raw["body"] : (input.body ?? ""),
      author: typeof user?.["login"] === "string" ? (user["login"] as string) : null,
      commitId: typeof raw["commit_id"] === "string" ? raw["commit_id"] : input.expectedHeadSha,
      submittedAt: typeof raw["submitted_at"] === "string" ? raw["submitted_at"] : null,
      htmlUrl: typeof raw["html_url"] === "string" ? raw["html_url"] : null,
      identity,
    };
  }

  async mergePullRequest(repo: string, number: number, input: GitHubMergePullRequestInput): Promise<GitHubMergeResult> {
    validateRepoName(repo);
    const fresh = await this.getPullRequest(repo, number, { bypassCache: true });
    if (!fresh.data) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    const pr = fresh.data;
    const protectedHit = findProtectedLabels(pr.labels);
    if (protectedHit.length > 0) {
      throw new FailClosed(
        409,
        "protected_label",
        `PR ${repo}#${number} carries protected label(s): ${protectedHit.join(", ")}`,
      );
    }
    if (pr.draft || pr.state !== "open" || pr.merged || pr.mergeable === false) {
      throw new FailClosed(
        409,
        "pr_not_mergeable",
        `PR ${repo}#${number} is not mergeable (state=${pr.state}, draft=${pr.draft}, merged=${pr.merged}, mergeable=${String(pr.mergeable)})`,
      );
    }
    if (pr.headSha !== input.expectedHeadSha) {
      throw new FailClosed(
        409,
        "head_sha_mismatch",
        `PR ${repo}#${number} head SHA ${pr.headSha} does not match expected ${input.expectedHeadSha}`,
      );
    }

    const payload: Record<string, unknown> = {
      sha: input.expectedHeadSha,
      merge_method: input.mergeMethod ?? "merge",
    };
    if (input.commitTitle) payload["commit_title"] = input.commitTitle;

    let ambiguous = false;
    let mergeResponse: Response | null = null;
    let mergeIdentity: GitHubCredentialIdentity | undefined;
    try {
      const out = await this.mutateMcpThroughRotation(
        "PUT",
        `${GITHUB_API}/repos/${repo}/pulls/${number}/merge`,
        payload,
        "github_merge_failed",
        [404, 405, 409],
      );
      mergeResponse = out.res;
      mergeIdentity = out.identity;
    } catch (err) {
      if (
        err instanceof FailClosed &&
        (err.status === 401 ||
          err.status === 403 ||
          err.status === 405 ||
          err.status === 409 ||
          err.status === 422 ||
          err.status === 429)
      ) {
        throw err;
      }
      ambiguous = true;
    }

    if (ambiguous || !mergeResponse) {
      const readback = await this.getPullRequest(repo, number, { bypassCache: true }).catch(() => null);
      if (readback?.data?.merged) {
        return {
          merged: true,
          sha: readback.data.headSha,
          message: "Merge confirmed via post-write readback after ambiguous response",
          readbackConfirmed: true,
          pr: readback.data,
          ...(readback.meta.identity ? { identity: readback.meta.identity } : {}),
        };
      }
      throw new FailClosed(
        502,
        "github_merge_ambiguous",
        `PR ${repo}#${number} merge outcome was ambiguous and post-write readback did not confirm merge`,
      );
    }

    if (mergeResponse.status === 404) {
      throw new FailClosed(404, "pr_not_found", `pull request ${repo}#${number} not found`);
    }
    if (mergeResponse.status === 405 || mergeResponse.status === 409) {
      throw new FailClosed(
        409,
        "github_merge_refused",
        `GitHub refused merge for ${repo}#${number} (HTTP ${mergeResponse.status})`,
      );
    }

    const body = (await mergeResponse.json().catch(() => ({}))) as {
      merged?: unknown;
      sha?: unknown;
      message?: unknown;
    };
    const readback = await this.getPullRequest(repo, number, { bypassCache: true }).catch(() => null);
    const confirmed = readback?.data?.merged === true;
    return {
      merged: body.merged === true || confirmed,
      sha: typeof body.sha === "string" ? body.sha : (readback?.data?.headSha ?? null),
      message: typeof body.message === "string" ? body.message : "Pull Request merge processed",
      readbackConfirmed: confirmed,
      pr: readback?.data ?? pr,
      ...(mergeIdentity ? { identity: mergeIdentity } : {}),
    };
  }

  private async matchDispatchedWorkflowRun(
    repo: string,
    workflowId: string,
    ref: string,
    dispatchedAtMs: number,
    pollMs: number,
    intervalMs: number,
  ): Promise<{ runId: number; runUrl: string | null; headSha: string | null; jobIds: number[] } | null> {
    const windowStartMs = dispatchedAtMs - 5_000;
    const createdAfter = new Date(windowStartMs).toISOString();
    const isShaRef = SHA_HEX_RE.test(ref);
    const deadline = this.now() + pollMs;
    const runsUrl =
      `${GITHUB_API}/repos/${repo}/actions/workflows/${encodeURIComponent(workflowId)}` +
      `/runs?event=workflow_dispatch&created=${encodeURIComponent(`>=${createdAfter}`)}&per_page=10`;

    for (;;) {
      const runsRes = await this.getCachedThroughRotation(runsUrl, {
        bypassCache: true,
        allowStaleFallback: false,
      });
      if (runsRes.status === 200) {
        try {
          const parsed = JSON.parse(runsRes.bodyText) as { workflow_runs?: unknown[] };
          const runs = Array.isArray(parsed.workflow_runs) ? parsed.workflow_runs : [];
          for (const raw of runs) {
            if (typeof raw !== "object" || raw === null) continue;
            const r = raw as Record<string, unknown>;
            if (typeof r["id"] !== "number") continue;
            const ev = r["event"];
            if (typeof ev === "string" && ev !== "workflow_dispatch") continue;
            const headSha = typeof r["head_sha"] === "string" ? r["head_sha"] : null;
            const headBranch = typeof r["head_branch"] === "string" ? r["head_branch"] : null;
            if (isShaRef && headSha && headSha.toLowerCase() !== ref.toLowerCase()) continue;
            if (!isShaRef && headBranch && headBranch !== ref) continue;
            if (typeof r["created_at"] === "string") {
              const createdMs = Date.parse(r["created_at"]);
              if (Number.isFinite(createdMs) && createdMs < windowStartMs) continue;
            }
            const runId = r["id"];
            const runUrl = typeof r["html_url"] === "string" ? r["html_url"] : null;
            const jobIds = await this.fetchWorkflowRunJobIds(repo, runId);
            return { runId, runUrl, headSha, jobIds };
          }
        } catch {
          // Malformed poll response; do not fabricate IDs.
        }
      }
      if (this.now() >= deadline) return null;
      const waitMs = Math.min(intervalMs, Math.max(0, deadline - this.now()));
      if (waitMs > 0) {
        if (this.sleepFn) await this.sleepFn(waitMs);
        else await new Promise((resolve) => setTimeout(resolve, waitMs));
      } else {
        return null;
      }
    }
  }

  private async fetchWorkflowRunJobIds(repo: string, runId: number): Promise<number[]> {
    const jobsRes = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/jobs?per_page=30`,
      { bypassCache: true, allowStaleFallback: false },
    );
    if (jobsRes.status !== 200) return [];
    try {
      const parsed = JSON.parse(jobsRes.bodyText) as { jobs?: unknown[] };
      const jobs = Array.isArray(parsed.jobs) ? parsed.jobs : [];
      const ids: number[] = [];
      for (const entry of jobs) {
        if (
          typeof entry === "object" &&
          entry !== null &&
          typeof (entry as Record<string, unknown>)["id"] === "number"
        ) {
          ids.push((entry as Record<string, unknown>)["id"] as number);
        }
      }
      return ids;
    } catch {
      return [];
    }
  }

  async dispatchWorkflow(
    repo: string,
    input: GitHubDispatchWorkflowInput,
    opts?: { allowAnyWorkflow?: boolean },
  ): Promise<GitHubDispatchWorkflowResult> {
    validateRepoName(repo);
    validateWorkflowDispatch(input, opts?.allowAnyWorkflow === true);
    const dispatchedAtMs = this.now();
    const url = `${GITHUB_API}/repos/${repo}/actions/workflows/${encodeURIComponent(input.workflowId)}/dispatches`;
    const { res, identity } = await this.mutateMcpThroughRotation(
      "POST",
      url,
      {
        ref: input.ref,
        ...(input.inputs ? { inputs: input.inputs } : {}),
      },
      "github_dispatch_failed",
      [404],
    );
    if (res.status === 404) {
      throw new FailClosed(404, "workflow_not_found", `workflow ${input.workflowId} not found in ${repo}`);
    }
    const pollMs =
      typeof input.pollForRunMs === "number" && Number.isFinite(input.pollForRunMs) && input.pollForRunMs > 0
        ? Math.min(MAX_DISPATCH_POLL_MS, Math.floor(input.pollForRunMs))
        : 0;
    if (pollMs > 0) {
      const intervalMs =
        typeof input.pollIntervalMs === "number" && Number.isFinite(input.pollIntervalMs) && input.pollIntervalMs >= 0
          ? Math.min(5_000, Math.floor(input.pollIntervalMs))
          : DEFAULT_DISPATCH_POLL_INTERVAL_MS;
      const matched = await this.matchDispatchedWorkflowRun(
        repo,
        input.workflowId,
        input.ref,
        dispatchedAtMs,
        pollMs,
        intervalMs,
      );
      if (matched) {
        return {
          dispatched: true,
          repo,
          workflowId: input.workflowId,
          ref: input.ref,
          runId: matched.runId,
          runUrl: matched.runUrl,
          jobIds: matched.jobIds,
          headSha: matched.headSha,
          matchStatus: "matched",
          identity,
        };
      }
    }
    return {
      dispatched: true,
      repo,
      workflowId: input.workflowId,
      ref: input.ref,
      runId: null,
      runUrl: null,
      jobIds: [],
      headSha: null,
      matchStatus: "pending",
      identity,
    };
  }

  async getWorkflowRun(repo: string, runId: number): Promise<GitHubWorkflowRun | null> {
    validateRepoName(repo);
    const url = `${GITHUB_API}/repos/${repo}/actions/runs/${runId}`;
    const res = await this.getCachedThroughRotation(url, { bypassCache: true, allowStaleFallback: false });
    if (res.status === 404) return null;
    let raw: Record<string, unknown>;
    try {
      raw = JSON.parse(res.bodyText) as Record<string, unknown>;
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub workflow run returned invalid JSON");
    }
    if (typeof raw["id"] !== "number") {
      throw new FailClosed(502, "github_read_failed", "GitHub workflow run returned a malformed body");
    }
    return {
      id: raw["id"],
      name: typeof raw["name"] === "string" ? raw["name"] : null,
      status: typeof raw["status"] === "string" ? raw["status"] : null,
      conclusion: typeof raw["conclusion"] === "string" ? raw["conclusion"] : null,
      headSha: typeof raw["head_sha"] === "string" ? raw["head_sha"] : null,
      headBranch: typeof raw["head_branch"] === "string" ? raw["head_branch"] : null,
      htmlUrl: typeof raw["html_url"] === "string" ? raw["html_url"] : null,
      createdAt: typeof raw["created_at"] === "string" ? raw["created_at"] : null,
      updatedAt: typeof raw["updated_at"] === "string" ? raw["updated_at"] : null,
      event: typeof raw["event"] === "string" ? raw["event"] : null,
    };
  }

  async getWorkflowRunLogs(repo: string, runId: number): Promise<GitHubWorkflowRunLogsSummary | null> {
    validateRepoName(repo);
    const run = await this.getWorkflowRun(repo, runId);
    if (!run) return null;
    const jobsRes = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/jobs?per_page=30`,
      { bypassCache: true, allowStaleFallback: false },
    );
    if (jobsRes.status === 404) {
      return {
        runId,
        status: run.status,
        conclusion: run.conclusion,
        excerpt: "",
        byteLength: 0,
        truncated: false,
        jobsCount: 0,
        logSource: "logs_archive_unavailable",
      };
    }
    let jobsRaw: { jobs?: unknown[] } = {};
    try {
      jobsRaw = JSON.parse(jobsRes.bodyText) as { jobs?: unknown[] };
    } catch {
      return {
        runId,
        status: run.status,
        conclusion: run.conclusion,
        excerpt: "job metadata unavailable",
        byteLength: 24,
        truncated: false,
        jobsCount: 0,
        logSource: "logs_archive_unavailable",
      };
    }
    const jobs = Array.isArray(jobsRaw.jobs) ? jobsRaw.jobs : [];
    const lines: string[] = [];
    for (const rawJob of jobs) {
      if (typeof rawJob !== "object" || rawJob === null) continue;
      const job = rawJob as Record<string, unknown>;
      const jName = typeof job["name"] === "string" ? job["name"] : "unnamed-job";
      const jStatus = typeof job["status"] === "string" ? job["status"] : "unknown";
      const jConc = typeof job["conclusion"] === "string" ? job["conclusion"] : "pending";
      lines.push(`[job] ${jName}: status=${jStatus} conclusion=${jConc}`);
      const steps = Array.isArray(job["steps"]) ? job["steps"] : [];
      for (const rawStep of steps) {
        if (typeof rawStep !== "object" || rawStep === null) continue;
        const step = rawStep as Record<string, unknown>;
        if (
          step["conclusion"] === "failure" ||
          step["conclusion"] === "cancelled" ||
          step["conclusion"] === "timed_out"
        ) {
          const sName = typeof step["name"] === "string" ? step["name"] : "unnamed-step";
          lines.push(`  [step-failed] ${sName}: ${String(step["conclusion"])}`);
        }
      }
    }
    const safe = redactSecrets(lines.join("\n"));
    const trunc = truncateUtf8(safe, MAX_LOG_EXCERPT_BYTES);
    return {
      runId,
      status: run.status,
      conclusion: run.conclusion,
      excerpt: trunc.text,
      byteLength: trunc.byteLength,
      truncated: trunc.truncated,
      jobsCount: jobs.length,
      logSource: "jobs_summary",
    };
  }

  private async getPaginatedRecords(
    url: string,
    page: number,
    perPage: number,
    itemsKey?: string,
    bypassCache?: boolean,
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    const res = await this.getCachedThroughRotation(url, { bypassCache });
    if (res.status === 404) {
      return { items: [], page, perPage, hasNext: false, meta: res.meta };
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub returned invalid JSON");
    }
    const rawList = itemsKey
      ? isRecord(parsed) && Array.isArray(parsed[itemsKey])
        ? parsed[itemsKey]
        : []
      : Array.isArray(parsed)
        ? parsed
        : [];
    const items = rawList.filter((item): item is Record<string, unknown> => isRecord(item));
    return { items, page, perPage, hasNext: nextLinkUrl(res.linkHeader) !== null, meta: res.meta };
  }

  async getRepoMetadata(repo: string): Promise<GitHubReadResult<Record<string, unknown> | null>> {
    validateRepoName(repo);
    const res = await this.getCachedThroughRotation(`${GITHUB_API}/repos/${repo}`);
    if (res.status === 404) return { data: null, meta: res.meta };
    let parsed: unknown;
    try {
      parsed = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub repo metadata returned invalid JSON");
    }
    return { data: isRecord(parsed) ? parsed : null, meta: res.meta };
  }

  async listLabels(repo: string, opts: GitHubListOpts = {}): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 50)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/labels?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      undefined,
      opts.bypassCache,
    );
  }

  async editIssueLabelsMcp(
    repo: string,
    number: number,
    add: string[],
    remove: string[],
  ): Promise<{ number: number; add: string[]; remove: string[]; labels: string[] }> {
    validateRepoName(repo);
    await this.editIssueLabels(repo, number, add, remove);
    const current = await this.getCachedThroughRotation(`${GITHUB_API}/repos/${repo}/issues/${number}/labels`, {
      bypassCache: true,
      allowStaleFallback: false,
    });
    const labels: string[] = [];
    try {
      const parsed: unknown = JSON.parse(current.bodyText);
      if (Array.isArray(parsed)) {
        for (const item of parsed) {
          if (isRecord(item) && typeof item["name"] === "string") labels.push(item["name"]);
        }
      }
    } catch {
      // Best-effort readback; keep mutation result.
    }
    return { number, add, remove, labels };
  }

  async listMilestones(
    repo: string,
    opts: GitHubListOpts & { state?: "open" | "closed" | "all" } = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const state = opts.state ?? "open";
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/milestones?state=${encodeURIComponent(state)}&per_page=${perPage}&page=${page}`,
      page,
      perPage,
      undefined,
      opts.bypassCache,
    );
  }

  async createMilestone(
    repo: string,
    input: { title: string; description?: string; state?: "open" | "closed"; dueOn?: string },
  ): Promise<Record<string, unknown>> {
    validateRepoName(repo);
    const payload: Record<string, unknown> = { title: input.title };
    if (input.description !== undefined) payload["description"] = input.description;
    if (input.state !== undefined) payload["state"] = input.state;
    if (input.dueOn !== undefined) payload["due_on"] = input.dueOn;
    const { res } = await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/milestones`,
      payload,
      "github_milestone_create_failed",
    );
    const parsed: unknown = await res.json();
    return isRecord(parsed) ? parsed : { title: input.title };
  }

  async listAssignees(
    repo: string,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/assignees?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      undefined,
      opts.bypassCache,
    );
  }

  async setIssueAssignees(
    repo: string,
    number: number,
    assignees: string[],
  ): Promise<{ number: number; assignees: string[] }> {
    validateRepoName(repo);
    const { res } = await this.mutateMcpThroughRotation(
      "PATCH",
      `${GITHUB_API}/repos/${repo}/issues/${number}`,
      { assignees },
      "github_assignees_update_failed",
    );
    const parsed: unknown = await res.json();
    const actual: string[] = [];
    if (isRecord(parsed) && Array.isArray(parsed["assignees"])) {
      for (const a of parsed["assignees"]) {
        if (isRecord(a) && typeof a["login"] === "string") actual.push(a["login"]);
      }
    }
    return { number, assignees: actual.length > 0 || assignees.length === 0 ? actual : assignees };
  }

  async listReleases(repo: string, opts: GitHubListOpts = {}): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/releases?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      undefined,
      opts.bypassCache,
    );
  }

  async listTags(repo: string, opts: GitHubListOpts = {}): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/tags?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      undefined,
      opts.bypassCache,
    );
  }

  async compareCommits(
    repo: string,
    base: string,
    head: string,
  ): Promise<GitHubReadResult<Record<string, unknown> | null>> {
    validateRepoName(repo);
    validateGitRef(base);
    validateGitRef(head);
    const res = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/compare/${encodeURIComponent(base)}...${encodeURIComponent(head)}`,
    );
    if (res.status === 404) return { data: null, meta: res.meta };
    let parsed: unknown;
    try {
      parsed = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub compare returned invalid JSON");
    }
    return { data: isRecord(parsed) ? parsed : null, meta: res.meta };
  }

  async getTree(
    repo: string,
    ref: string,
    opts: { recursive?: boolean } = {},
  ): Promise<GitHubReadResult<Record<string, unknown> | null>> {
    validateRepoName(repo);
    validateGitRef(ref);
    const qs = opts.recursive ? "?recursive=1" : "";
    const res = await this.getCachedThroughRotation(
      `${GITHUB_API}/repos/${repo}/git/trees/${encodeURIComponent(ref)}${qs}`,
    );
    if (res.status === 404) return { data: null, meta: res.meta };
    let parsed: unknown;
    try {
      parsed = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub tree returned invalid JSON");
    }
    return { data: isRecord(parsed) ? parsed : null, meta: res.meta };
  }

  async searchGitHub(
    kind: "issues" | "code",
    query: string,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 20)));
    const endpoint = kind === "code" ? "code" : "issues";
    return this.getPaginatedRecords(
      `${GITHUB_API}/search/${endpoint}?q=${encodeURIComponent(query)}&per_page=${perPage}&page=${page}`,
      page,
      perPage,
      "items",
      opts.bypassCache,
    );
  }

  async listWorkflows(
    repo: string,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/actions/workflows?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      "workflows",
      opts.bypassCache,
    );
  }

  async listWorkflowRuns(
    repo: string,
    opts: GitHubListOpts & { workflowId?: string; branch?: string; status?: string } = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    const params = new URLSearchParams({ per_page: String(perPage), page: String(page) });
    if (opts.branch) params.set("branch", opts.branch);
    if (opts.status) params.set("status", opts.status);
    const base = opts.workflowId
      ? `${GITHUB_API}/repos/${repo}/actions/workflows/${encodeURIComponent(opts.workflowId)}/runs`
      : `${GITHUB_API}/repos/${repo}/actions/runs`;
    return this.getPaginatedRecords(`${base}?${params.toString()}`, page, perPage, "workflow_runs", opts.bypassCache);
  }

  /** Jobs of one workflow run (GET /repos/{repo}/actions/runs/{runId}/jobs).
   * Bypasses the ETag cache: the atlas scheduler reads step start times
   * to decide whether a failed neuron-capped run may be retried. */
  async listWorkflowRunJobs(
    repo: string,
    runId: number,
    opts: GitHubListOpts = {},
  ): Promise<GitHubPaginatedResult<Record<string, unknown>>> {
    validateRepoName(repo);
    if (!Number.isInteger(runId) || runId <= 0) {
      throw new FailClosed(400, "invalid_workflow_run_id", `invalid workflow run id: ${runId}`);
    }
    const page = Math.max(1, Math.floor(opts.page ?? 1));
    const perPage = Math.max(1, Math.min(100, Math.floor(opts.perPage ?? opts.limit ?? 30)));
    return this.getPaginatedRecords(
      `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/jobs?per_page=${perPage}&page=${page}`,
      page,
      perPage,
      "jobs",
      opts.bypassCache ?? true,
    );
  }

  async rerunWorkflowRun(repo: string, runId: number): Promise<{ runId: number; rerunRequested: true }> {
    validateRepoName(repo);
    await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/rerun`,
      {},
      "github_workflow_rerun_failed",
    );
    return { runId, rerunRequested: true };
  }

  async cancelWorkflowRun(repo: string, runId: number): Promise<{ runId: number; cancelRequested: true }> {
    validateRepoName(repo);
    await this.mutateMcpThroughRotation(
      "POST",
      `${GITHUB_API}/repos/${repo}/actions/runs/${runId}/cancel`,
      {},
      "github_workflow_cancel_failed",
    );
    return { runId, cancelRequested: true };
  }

  async getRateLimitFull(): Promise<Record<string, unknown>> {
    const res = await this.getCachedThroughRotation(`${GITHUB_API}/rate_limit`, {
      bypassCache: true,
      allowStaleFallback: false,
    });
    let parsed: unknown;
    try {
      parsed = JSON.parse(res.bodyText);
    } catch {
      throw new FailClosed(502, "github_read_failed", "GitHub rate_limit returned invalid JSON");
    }
    return isRecord(parsed) ? parsed : {};
  }

  /** List GitHub organizations / accounts visible to configured App installations
   *  (via RS256 App JWT -> GET /app/installations) and optional personal leg
   *  (GET /user/orgs). Deduplicated by lowercase login, sorted alphabetically,
   *  and never returns tokens or JWT material. */
  async listOrgs(): Promise<GitHubOrgRecord[]> {
    const byLogin = new Map<string, GitHubOrgRecord>();
    const seenApps = new Set<string>();
    let attempted = 0;
    let succeeded = 0;
    let lastError = "";

    for (const leg of this.legs) {
      if (leg.kind === "github_app") {
        const appKey = `${leg.appSlug}:${leg.appId}`;
        if (seenApps.has(appKey)) continue;
        seenApps.add(appKey);
        attempted += 1;
        try {
          const jwt = await this.mintAppJwt(leg);
          const res = await this.fetchFn(`${GITHUB_API}/app/installations?per_page=100`, {
            method: "GET",
            headers: {
              authorization: `Bearer ${jwt}`,
              accept: "application/vnd.github+json",
              "x-github-api-version": "2022-11-28",
            },
          });
          if (!res.ok) {
            lastError = `app ${leg.appSlug} installations HTTP ${res.status}`;
            continue;
          }
          const raw: unknown = await res.json();
          if (!Array.isArray(raw)) {
            lastError = `app ${leg.appSlug} installations returned non-array JSON`;
            continue;
          }
          succeeded += 1;
          for (const entry of raw) {
            if (!isRecord(entry)) continue;
            const account = isRecord(entry["account"]) ? entry["account"] : null;
            const login = typeof account?.["login"] === "string" ? account["login"].trim() : "";
            if (!login) continue;
            const key = login.toLowerCase();
            if (!byLogin.has(key)) {
              const idRaw = account?.["id"];
              const typeRaw = account?.["type"];
              const instIdRaw = entry["id"];
              const reposUrlRaw = entry["repositories_url"];
              byLogin.set(key, {
                login,
                id: typeof idRaw === "number" && Number.isFinite(idRaw) ? idRaw : null,
                type: typeof typeRaw === "string" && typeRaw.trim() ? typeRaw.trim() : "Organization",
                app_slug: leg.appSlug,
                ...(typeof instIdRaw === "number" && Number.isFinite(instIdRaw) ? { installation_id: instIdRaw } : {}),
                ...(typeof reposUrlRaw === "string" && reposUrlRaw.trim()
                  ? { repositories_url: reposUrlRaw.trim() }
                  : {}),
              });
            }
          }
        } catch (err) {
          lastError = `app ${leg.appSlug} installations failed: ${err instanceof Error ? err.message : String(err)}`;
        }
      } else {
        attempted += 1;
        try {
          const res = await this.fetchFn(`${GITHUB_API}/user/orgs?per_page=100`, {
            method: "GET",
            headers: {
              authorization: `Bearer ${leg.token}`,
              accept: "application/vnd.github+json",
              "x-github-api-version": "2022-11-28",
            },
          });
          if (!res.ok) {
            lastError = `personal orgs HTTP ${res.status}`;
            continue;
          }
          const raw: unknown = await res.json();
          if (!Array.isArray(raw)) {
            lastError = "personal orgs returned non-array JSON";
            continue;
          }
          succeeded += 1;
          for (const entry of raw) {
            if (!isRecord(entry)) continue;
            const login = typeof entry["login"] === "string" ? entry["login"].trim() : "";
            if (!login) continue;
            const key = login.toLowerCase();
            if (!byLogin.has(key)) {
              const idRaw = entry["id"];
              const reposUrlRaw = entry["repos_url"];
              byLogin.set(key, {
                login,
                id: typeof idRaw === "number" && Number.isFinite(idRaw) ? idRaw : null,
                type: "Organization",
                ...(typeof reposUrlRaw === "string" && reposUrlRaw.trim()
                  ? { repositories_url: reposUrlRaw.trim() }
                  : {}),
              });
            }
          }
        } catch (err) {
          lastError = `personal orgs failed: ${err instanceof Error ? err.message : String(err)}`;
        }
      }
    }

    if (attempted > 0 && succeeded === 0) {
      throw new FailClosed(502, "github_orgs_failed", `failed to list GitHub orgs (${lastError || "upstream error"})`);
    }

    return [...byLogin.values()].sort((a, b) => a.login.toLowerCase().localeCompare(b.login.toLowerCase()));
  }
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** Page cap for the fallback scan (100 items/page): a bound, stated
 * here, so a huge repo's scan terminates; ingestion (#12590) is the
 * completeness mechanism, the query fallback is a stopgap (§13). */
const MAX_LIST_PAGES = 10;

/** Page cap for the project item read (100 items/page): the
 * script's ITEM_LIMIT bound (project-reconcile.sh reads at most
 * 1000 items per pass), kept identical so both doors reconcile
 * against the same board. */
const MAX_PROJECT_PAGES = 10;

/** The rel="next" URL from a GitHub Link header, or null. */
function nextLinkUrl(linkHeader: string | null): string | null {
  if (!linkHeader) return null;
  for (const part of linkHeader.split(",")) {
    const match = /<([^>]+)>\s*;\s*rel="next"/.exec(part);
    if (match) return match[1];
  }
  return null;
}
