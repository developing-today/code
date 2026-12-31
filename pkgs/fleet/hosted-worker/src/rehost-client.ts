// Replica freshness client for #32234 / #32402 (git.security.cab / fleet-git-rehost).
// Implements the read-side consumer of Interface Contract IC-1:
//   GET /api/v1/repos
//   GET /api/v1/<owner>/<repo>/status
//   GET /api/v1/<owner>/<repo>/refs?prefix=&cursor=&limit=
//   GET /api/v1/<owner>/<repo>/pulls?state=&cursor=&limit=
//   GET /api/v1/<owner>/<repo>/pulls/<number>
//   GET /api/v1/<owner>/<repo>/pulls/<number>/comments?kind=&cursor=&limit=
//   GET /api/v1/<owner>/<repo>/pulls/<number>/reviews?cursor=&limit=
//   GET /api/v1/<owner>/<repo>/pulls/<number>/checks?head_sha=&cursor=&limit=
//
// Graceful degradation invariant: an unreachable, timing-out, 503, or
// malformed mirror NEVER crashes callers such as fleet.enrollment.status
// or read fallbacks. It returns { available: false, stale: true,
// read_only: true, offline_mode: true, error }.
//
// Read/write separation: this client is strictly read-only and never
// performs mutations. Callers MUST NOT treat mirror availability as
// permission to succeed on mutating operations.

export const DEFAULT_REHOST_BASE_URL = "https://git.security.cab";
export const DEFAULT_REHOST_TIMEOUT_MS = 3000;

const REPO_PATTERN = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;

export interface RehostStatus {
  repo: string;
  read_only: true;
  offline_mode: boolean;
  generation_id: string | null;
  head_ref: string | null;
  head: string | null;
  generated_at: string | null;
  age_seconds: number | null;
  stale_after_seconds: number;
  stale: boolean;
  refs_count: number | null;
  heads_count: number | null;
  tags_count: number | null;
  pull_refs_count: number | null;
  tombstones_count: number | null;
  source_provenance: string | null;
  pack_bytes: number | null;
  incremental: boolean;
}

export interface RehostRefEntry {
  name: string;
  oid: string;
  kind: "head" | "tag" | "pull" | "other";
}

export interface RehostPullSummary {
  number: number;
  title: string;
  state: string;
  draft: boolean;
  merged: boolean;
  merged_at: string | null;
  head_ref: string;
  head_sha: string;
  head_repo: string | null;
  is_fork: boolean;
  base_ref: string;
  labels: string[];
  author: string | null;
  html_url: string;
  gh_updated_at: string | null;
}

export type RehostMetaCompleteness = "unavailable" | "partial" | "complete";

export interface RehostPrComment {
  id: number;
  kind: "issue" | "review";
  body: string | null;
  author: string | null;
  html_url: string | null;
  created_at: string | null;
  updated_at: string | null;
  edited: boolean;
  path?: string | null;
  line?: number | null;
  side?: string | null;
  commit_id?: string | null;
  in_reply_to_id?: number | null;
  thread_id?: string | null;
  thread_resolved?: boolean | null;
}

export interface RehostPrReview {
  id: number;
  state: string;
  body: string | null;
  author: string | null;
  commit_id: string | null;
  html_url: string | null;
  submitted_at: string | null;
  dismissed_at: string | null;
  edited: boolean;
}

export interface RehostCheckEntry {
  id: number | string;
  source: string;
  name: string;
  app_slug: string | null;
  status: string;
  conclusion: string | null;
  summary: string | null;
  details_url: string | null;
  started_at: string | null;
  completed_at: string | null;
  updated_at: string | null;
  head_sha: string | null;
}

export interface RehostStatusResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  status: RehostStatus | null;
  error: string | null;
}

export interface RehostRefsResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  generation_id: string | null;
  generated_at: string | null;
  refs: RehostRefEntry[];
  next_cursor: string | null;
  error: string | null;
}

export interface RehostPullsResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  generated_at: string | null;
  source: "pulls_manifest" | "unavailable";
  pulls: RehostPullSummary[];
  next_cursor: string | null;
  error: string | null;
}

export interface RehostPullDetailResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  generated_at: string | null;
  source_provenance: string | null;
  pull: RehostPullSummary | null;
  error: string | null;
}

export interface RehostPrCommentsResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  number: number;
  kind: "all" | "issue" | "review";
  completeness: RehostMetaCompleteness;
  source: "pulls_meta_manifest" | "unavailable";
  generated_at: string | null;
  comments: RehostPrComment[];
  next_cursor: string | null;
  error: string | null;
}

export interface RehostPrReviewsResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  number: number;
  completeness: RehostMetaCompleteness;
  source: "pulls_meta_manifest" | "unavailable";
  generated_at: string | null;
  reviews: RehostPrReview[];
  next_cursor: string | null;
  error: string | null;
}

export interface RehostPrChecksResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  repo: string;
  number: number;
  completeness: RehostMetaCompleteness;
  source: "pulls_meta_manifest" | "unavailable";
  generated_at: string | null;
  head_sha: string | null;
  requested_head_sha: string | null;
  head_sha_mismatch: boolean;
  checks: RehostCheckEntry[];
  next_cursor: string | null;
  error: string | null;
}

export interface RehostRepoSummary {
  repo: string;
  head: string | null;
  head_ref: string | null;
  generated_at: string | null;
  stale: boolean;
  read_only: true;
}

export interface RehostReposResult {
  available: boolean;
  stale: boolean;
  read_only: true;
  offline_mode: boolean;
  service: string | null;
  repos: RehostRepoSummary[];
  error: string | null;
}

export interface RehostClient {
  getRepos(): Promise<RehostReposResult>;
  getStatus(repo: string): Promise<RehostStatusResult>;
  getRefs(repo: string, opts?: { prefix?: string; cursor?: string; limit?: number }): Promise<RehostRefsResult>;
  getPulls(
    repo: string,
    opts?: { state?: "open" | "closed" | "all"; cursor?: string; limit?: number },
  ): Promise<RehostPullsResult>;
  getPull(repo: string, number: number): Promise<RehostPullDetailResult>;
  getPullComments(
    repo: string,
    number: number,
    opts?: { kind?: "all" | "issue" | "review"; cursor?: string; limit?: number },
  ): Promise<RehostPrCommentsResult>;
  getPullReviews(
    repo: string,
    number: number,
    opts?: { cursor?: string; limit?: number },
  ): Promise<RehostPrReviewsResult>;
  getPullChecks(
    repo: string,
    number: number,
    opts?: { headSha?: string; cursor?: string; limit?: number },
  ): Promise<RehostPrChecksResult>;
}

export type RehostFetchFn = (url: string, init?: RequestInit) => Promise<Response>;

export interface HttpRehostClientOptions {
  fetchFn?: RehostFetchFn;
  timeoutMs?: number;
  now?: () => number;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function validRepo(repo: string): boolean {
  if (!REPO_PATTERN.test(repo)) return false;
  const parts = repo.split("/");
  return parts.length === 2 && !parts.includes(".") && !parts.includes("..");
}

function normalizeBaseUrl(raw: string): string {
  const trimmed = raw.trim().replace(/\/+$/, "");
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return DEFAULT_REHOST_BASE_URL;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return DEFAULT_REHOST_BASE_URL;
  }
  return `${parsed.origin}${parsed.pathname.replace(/\/+$/, "")}`;
}

function strOrNull(v: unknown): string | null {
  return typeof v === "string" ? v : null;
}

function numOrNull(v: unknown): number | null {
  return typeof v === "number" && Number.isFinite(v) ? v : null;
}

function computeStale(
  generatedAt: string | null,
  staleAfterSeconds: number,
  serverStale: boolean,
  nowMs: number,
): boolean {
  if (serverStale) return true;
  if (!generatedAt) return true;
  const parsed = Date.parse(generatedAt);
  if (!Number.isFinite(parsed)) return true;
  const ageSeconds = (nowMs - parsed) / 1000;
  return ageSeconds > staleAfterSeconds;
}

function parsePullSummary(raw: unknown): RehostPullSummary | null {
  if (!isRecord(raw)) return null;
  if (
    typeof raw["number"] !== "number" ||
    !Number.isInteger(raw["number"]) ||
    typeof raw["title"] !== "string" ||
    typeof raw["state"] !== "string" ||
    typeof raw["head_ref"] !== "string" ||
    typeof raw["head_sha"] !== "string" ||
    typeof raw["base_ref"] !== "string" ||
    typeof raw["html_url"] !== "string"
  ) {
    return null;
  }
  const labels = Array.isArray(raw["labels"])
    ? raw["labels"].filter((item): item is string => typeof item === "string")
    : [];
  return {
    number: raw["number"],
    title: raw["title"],
    state: raw["state"],
    draft: raw["draft"] === true,
    merged: raw["merged"] === true,
    merged_at: strOrNull(raw["merged_at"]),
    head_ref: raw["head_ref"],
    head_sha: raw["head_sha"],
    head_repo: strOrNull(raw["head_repo"]),
    is_fork: raw["is_fork"] === true,
    base_ref: raw["base_ref"],
    labels,
    author: strOrNull(raw["author"]),
    html_url: raw["html_url"],
    gh_updated_at: strOrNull(raw["gh_updated_at"]),
  };
}

function parseRefEntry(raw: unknown): RehostRefEntry | null {
  if (!isRecord(raw)) return null;
  if (typeof raw["name"] !== "string" || typeof raw["oid"] !== "string") return null;
  const kind = raw["kind"];
  if (kind !== "head" && kind !== "tag" && kind !== "pull" && kind !== "other") return null;
  return { name: raw["name"], oid: raw["oid"], kind };
}

function parseCompleteness(v: unknown): RehostMetaCompleteness {
  if (v === "complete" || v === "partial") return v;
  return "unavailable";
}

function parsePrComment(raw: unknown): RehostPrComment | null {
  if (!isRecord(raw)) return null;
  if (typeof raw["id"] !== "number" || !Number.isInteger(raw["id"])) return null;
  const kind = raw["kind"];
  if (kind !== "issue" && kind !== "review") return null;
  const base: RehostPrComment = {
    id: raw["id"],
    kind,
    body: strOrNull(raw["body"]),
    author: strOrNull(raw["author"]),
    html_url: strOrNull(raw["html_url"]),
    created_at: strOrNull(raw["created_at"]),
    updated_at: strOrNull(raw["updated_at"]),
    edited: raw["edited"] === true,
  };
  if (kind === "review") {
    base.path = strOrNull(raw["path"]);
    base.line = numOrNull(raw["line"]);
    base.side = strOrNull(raw["side"]);
    base.commit_id = strOrNull(raw["commit_id"]);
    base.in_reply_to_id = numOrNull(raw["in_reply_to_id"]);
    base.thread_id = strOrNull(raw["thread_id"]);
    base.thread_resolved = typeof raw["thread_resolved"] === "boolean" ? raw["thread_resolved"] : null;
  }
  return base;
}

function parsePrReview(raw: unknown): RehostPrReview | null {
  if (!isRecord(raw)) return null;
  if (typeof raw["id"] !== "number" || !Number.isInteger(raw["id"])) return null;
  if (typeof raw["state"] !== "string") return null;
  return {
    id: raw["id"],
    state: raw["state"],
    body: strOrNull(raw["body"]),
    author: strOrNull(raw["author"]),
    commit_id: strOrNull(raw["commit_id"]),
    html_url: strOrNull(raw["html_url"]),
    submitted_at: strOrNull(raw["submitted_at"]),
    dismissed_at: strOrNull(raw["dismissed_at"]),
    edited: raw["edited"] === true,
  };
}

function parseCheckEntry(raw: unknown): RehostCheckEntry | null {
  if (!isRecord(raw)) return null;
  const id = raw["id"];
  if ((typeof id !== "number" || !Number.isInteger(id)) && typeof id !== "string") return null;
  if (typeof raw["name"] !== "string" || typeof raw["status"] !== "string") return null;
  return {
    id,
    source: typeof raw["source"] === "string" ? raw["source"] : "check_run",
    name: raw["name"],
    app_slug: strOrNull(raw["app_slug"]),
    status: raw["status"],
    conclusion: strOrNull(raw["conclusion"]),
    summary: strOrNull(raw["summary"]),
    details_url: strOrNull(raw["details_url"]),
    started_at: strOrNull(raw["started_at"]),
    completed_at: strOrNull(raw["completed_at"]),
    updated_at: strOrNull(raw["updated_at"]),
    head_sha: strOrNull(raw["head_sha"]),
  };
}

function classifyError(err: unknown): string {
  if (err instanceof Error) {
    if (err.name === "AbortError" || err.name === "TimeoutError") return "rehost_timeout";
    return `rehost_unreachable`;
  }
  return "rehost_unreachable";
}

export class HttpRehostClient implements RehostClient {
  private readonly baseUrl: string;
  private readonly fetchFn: RehostFetchFn;
  private readonly timeoutMs: number;
  private readonly now: () => number;

  constructor(baseUrl: string = DEFAULT_REHOST_BASE_URL, opts: HttpRehostClientOptions = {}) {
    this.baseUrl = normalizeBaseUrl(baseUrl);
    this.fetchFn = opts.fetchFn ?? ((url, init) => fetch(url, init));
    this.timeoutMs = opts.timeoutMs ?? DEFAULT_REHOST_TIMEOUT_MS;
    this.now = opts.now ?? (() => Date.now());
  }

  private async fetchJson(
    path: string,
  ): Promise<{ ok: true; status: number; body: Record<string, unknown> } | { ok: false; error: string }> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.timeoutMs);
    try {
      const res = await this.fetchFn(`${this.baseUrl}${path}`, {
        method: "GET",
        headers: { accept: "application/json" },
        signal: controller.signal,
      });
      if (res.status === 404) return { ok: false, error: "rehost_not_found" };
      if (res.status === 503) return { ok: false, error: "rehost_unavailable_503" };
      if (res.status !== 200) return { ok: false, error: `rehost_http_${res.status}` };
      let parsed: unknown;
      try {
        parsed = await res.json();
      } catch {
        return { ok: false, error: "rehost_invalid_json" };
      }
      if (!isRecord(parsed)) return { ok: false, error: "rehost_invalid_response" };
      return { ok: true, status: res.status, body: parsed };
    } catch (err) {
      return { ok: false, error: classifyError(err) };
    } finally {
      clearTimeout(timer);
    }
  }

  async getRepos(): Promise<RehostReposResult> {
    const unavailable = (error: string): RehostReposResult => ({
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      service: null,
      repos: [],
      error,
    });
    const result = await this.fetchJson("/api/v1/repos");
    if (!result.ok) return unavailable(result.error);
    const body = result.body;
    if (body["ok"] !== true || !Array.isArray(body["repos"])) {
      return unavailable("rehost_invalid_repos_schema");
    }
    const repos: RehostRepoSummary[] = [];
    for (const raw of body["repos"]) {
      if (!isRecord(raw) || typeof raw["repo"] !== "string" || !validRepo(raw["repo"])) continue;
      repos.push({
        repo: raw["repo"],
        head: strOrNull(raw["head"]),
        head_ref: strOrNull(raw["head_ref"]),
        generated_at: strOrNull(raw["generated_at"]),
        stale: raw["stale"] !== false,
        read_only: true,
      });
    }
    const stale = repos.length === 0 ? true : repos.every((r) => r.stale);
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      service: strOrNull(body["service"]),
      repos,
      error: null,
    };
  }

  async getStatus(repo: string): Promise<RehostStatusResult> {
    if (!validRepo(repo)) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        status: null,
        error: "invalid_repo",
      };
    }
    const [owner, name] = repo.split("/");
    const result = await this.fetchJson(`/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/status`);
    if (!result.ok) {
      return { available: false, stale: true, read_only: true, offline_mode: true, status: null, error: result.error };
    }
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        status: null,
        error: "rehost_invalid_status_schema",
      };
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const staleAfterSeconds = numOrNull(body["stale_after_seconds"]) ?? 3600;
    const serverStale = body["stale"] !== false;
    const stale = computeStale(generatedAt, staleAfterSeconds, serverStale, this.now());
    const status: RehostStatus = {
      repo,
      read_only: true,
      offline_mode: body["offline_mode"] === true,
      generation_id: strOrNull(body["generation_id"]),
      head_ref: strOrNull(body["head_ref"]),
      head: strOrNull(body["head"]),
      generated_at: generatedAt,
      age_seconds: numOrNull(body["age_seconds"]),
      stale_after_seconds: staleAfterSeconds,
      stale,
      refs_count: numOrNull(body["refs_count"]),
      heads_count: numOrNull(body["heads_count"]),
      tags_count: numOrNull(body["tags_count"]),
      pull_refs_count: numOrNull(body["pull_refs_count"]),
      tombstones_count: numOrNull(body["tombstones_count"]),
      source_provenance: strOrNull(body["source_provenance"]),
      pack_bytes: numOrNull(body["pack_bytes"]),
      incremental: body["incremental"] === true,
    };
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: status.offline_mode,
      status,
      error: null,
    };
  }

  async getRefs(
    repo: string,
    opts: { prefix?: string; cursor?: string; limit?: number } = {},
  ): Promise<RehostRefsResult> {
    if (!validRepo(repo)) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generation_id: null,
        generated_at: null,
        refs: [],
        next_cursor: null,
        error: "invalid_repo",
      };
    }
    const [owner, name] = repo.split("/");
    const params = new URLSearchParams();
    if (opts.prefix) params.set("prefix", opts.prefix);
    if (opts.cursor) params.set("cursor", opts.cursor);
    if (opts.limit !== undefined) params.set("limit", String(Math.max(1, Math.min(500, Math.floor(opts.limit)))));
    const qs = params.toString();
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/refs${qs ? `?${qs}` : ""}`,
    );
    if (!result.ok) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generation_id: null,
        generated_at: null,
        refs: [],
        next_cursor: null,
        error: result.error,
      };
    }
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo || !Array.isArray(body["refs"])) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generation_id: null,
        generated_at: null,
        refs: [],
        next_cursor: null,
        error: "rehost_invalid_refs_schema",
      };
    }
    const refs: RehostRefEntry[] = [];
    for (const entry of body["refs"]) {
      const parsed = parseRefEntry(entry);
      if (parsed) refs.push(parsed);
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const stale = body["stale"] !== false || !generatedAt || !Number.isFinite(Date.parse(generatedAt));
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      generation_id: strOrNull(body["generation_id"]),
      generated_at: generatedAt,
      refs,
      next_cursor: strOrNull(body["next_cursor"]),
      error: null,
    };
  }

  async getPulls(
    repo: string,
    opts: { state?: "open" | "closed" | "all"; cursor?: string; limit?: number } = {},
  ): Promise<RehostPullsResult> {
    if (!validRepo(repo)) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source: "unavailable",
        pulls: [],
        next_cursor: null,
        error: "invalid_repo",
      };
    }
    const [owner, name] = repo.split("/");
    const params = new URLSearchParams();
    if (opts.state) params.set("state", opts.state);
    if (opts.cursor) params.set("cursor", opts.cursor);
    if (opts.limit !== undefined) params.set("limit", String(Math.max(1, Math.min(100, Math.floor(opts.limit)))));
    const qs = params.toString();
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/pulls${qs ? `?${qs}` : ""}`,
    );
    if (!result.ok) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source: "unavailable",
        pulls: [],
        next_cursor: null,
        error: result.error,
      };
    }
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo || !Array.isArray(body["pulls"])) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source: "unavailable",
        pulls: [],
        next_cursor: null,
        error: "rehost_invalid_pulls_schema",
      };
    }
    const pulls: RehostPullSummary[] = [];
    for (const entry of body["pulls"]) {
      const parsed = parsePullSummary(entry);
      if (parsed) pulls.push(parsed);
    }
    const source = body["source"] === "pulls_manifest" ? "pulls_manifest" : "unavailable";
    const generatedAt = strOrNull(body["generated_at"]);
    const stale =
      source !== "pulls_manifest" ||
      body["stale"] !== false ||
      !generatedAt ||
      !Number.isFinite(Date.parse(generatedAt));
    return {
      available: source === "pulls_manifest",
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      generated_at: generatedAt,
      source,
      pulls,
      next_cursor: strOrNull(body["next_cursor"]),
      error: source === "pulls_manifest" ? null : "rehost_pulls_unavailable",
    };
  }

  async getPull(repo: string, number: number): Promise<RehostPullDetailResult> {
    if (!validRepo(repo) || !Number.isInteger(number) || number <= 0) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source_provenance: null,
        pull: null,
        error: "invalid_repo_or_pull",
      };
    }
    const [owner, name] = repo.split("/");
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/pulls/${number}`,
    );
    if (!result.ok) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source_provenance: null,
        pull: null,
        error: result.error,
      };
    }
    const body = result.body;
    const candidate = isRecord(body["pull"]) ? body["pull"] : body;
    const pull = parsePullSummary(candidate);
    if (body["ok"] !== true || !pull) {
      return {
        available: false,
        stale: true,
        read_only: true,
        offline_mode: true,
        repo,
        generated_at: null,
        source_provenance: null,
        pull: null,
        error: "rehost_invalid_pull_schema",
      };
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const stale = body["stale"] !== false || !generatedAt || !Number.isFinite(Date.parse(generatedAt));
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      generated_at: generatedAt,
      source_provenance: strOrNull(body["source_provenance"]),
      pull,
      error: null,
    };
  }

  async getPullComments(
    repo: string,
    number: number,
    opts: { kind?: "all" | "issue" | "review"; cursor?: string; limit?: number } = {},
  ): Promise<RehostPrCommentsResult> {
    const kind: "all" | "issue" | "review" = opts.kind ?? "all";
    const unavailable = (error: string): RehostPrCommentsResult => ({
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      kind,
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      comments: [],
      next_cursor: null,
      error,
    });
    if (!validRepo(repo) || !Number.isInteger(number) || number <= 0) {
      return unavailable("invalid_repo_or_pull");
    }
    const [owner, name] = repo.split("/");
    const params = new URLSearchParams();
    if (opts.kind) params.set("kind", opts.kind);
    if (opts.cursor) params.set("cursor", opts.cursor);
    if (opts.limit !== undefined) params.set("limit", String(Math.max(1, Math.min(100, Math.floor(opts.limit)))));
    const qs = params.toString();
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/pulls/${number}/comments${qs ? `?${qs}` : ""}`,
    );
    if (!result.ok) return unavailable(result.error);
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo || !Array.isArray(body["comments"])) {
      return unavailable("rehost_invalid_comments_schema");
    }
    const source = body["source"] === "pulls_meta_manifest" ? "pulls_meta_manifest" : "unavailable";
    const completeness = parseCompleteness(body["completeness"]);
    if (source !== "pulls_meta_manifest" || completeness === "unavailable") {
      return unavailable("rehost_comments_unavailable");
    }
    const comments: RehostPrComment[] = [];
    for (const entry of body["comments"]) {
      const parsed = parsePrComment(entry);
      if (parsed) comments.push(parsed);
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const stale = body["stale"] !== false || !generatedAt || !Number.isFinite(Date.parse(generatedAt));
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      kind,
      completeness,
      source,
      generated_at: generatedAt,
      comments,
      next_cursor: strOrNull(body["next_cursor"]),
      error: null,
    };
  }

  async getPullReviews(
    repo: string,
    number: number,
    opts: { cursor?: string; limit?: number } = {},
  ): Promise<RehostPrReviewsResult> {
    const unavailable = (error: string): RehostPrReviewsResult => ({
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      reviews: [],
      next_cursor: null,
      error,
    });
    if (!validRepo(repo) || !Number.isInteger(number) || number <= 0) {
      return unavailable("invalid_repo_or_pull");
    }
    const [owner, name] = repo.split("/");
    const params = new URLSearchParams();
    if (opts.cursor) params.set("cursor", opts.cursor);
    if (opts.limit !== undefined) params.set("limit", String(Math.max(1, Math.min(100, Math.floor(opts.limit)))));
    const qs = params.toString();
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/pulls/${number}/reviews${qs ? `?${qs}` : ""}`,
    );
    if (!result.ok) return unavailable(result.error);
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo || !Array.isArray(body["reviews"])) {
      return unavailable("rehost_invalid_reviews_schema");
    }
    const source = body["source"] === "pulls_meta_manifest" ? "pulls_meta_manifest" : "unavailable";
    const completeness = parseCompleteness(body["completeness"]);
    if (source !== "pulls_meta_manifest" || completeness === "unavailable") {
      return unavailable("rehost_reviews_unavailable");
    }
    const reviews: RehostPrReview[] = [];
    for (const entry of body["reviews"]) {
      const parsed = parsePrReview(entry);
      if (parsed) reviews.push(parsed);
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const stale = body["stale"] !== false || !generatedAt || !Number.isFinite(Date.parse(generatedAt));
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness,
      source,
      generated_at: generatedAt,
      reviews,
      next_cursor: strOrNull(body["next_cursor"]),
      error: null,
    };
  }

  async getPullChecks(
    repo: string,
    number: number,
    opts: { headSha?: string; cursor?: string; limit?: number } = {},
  ): Promise<RehostPrChecksResult> {
    const requestedSha = opts.headSha ? opts.headSha.trim().toLowerCase() : null;
    const unavailable = (error: string): RehostPrChecksResult => ({
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      head_sha: null,
      requested_head_sha: requestedSha,
      head_sha_mismatch: false,
      checks: [],
      next_cursor: null,
      error,
    });
    if (!validRepo(repo) || !Number.isInteger(number) || number <= 0) {
      return unavailable("invalid_repo_or_pull");
    }
    if (requestedSha !== null && !/^[0-9a-f]{7,40}$/.test(requestedSha)) {
      return unavailable("invalid_head_sha");
    }
    const [owner, name] = repo.split("/");
    const params = new URLSearchParams();
    if (requestedSha) params.set("head_sha", requestedSha);
    if (opts.cursor) params.set("cursor", opts.cursor);
    if (opts.limit !== undefined) params.set("limit", String(Math.max(1, Math.min(100, Math.floor(opts.limit)))));
    const qs = params.toString();
    const result = await this.fetchJson(
      `/api/v1/${encodeURIComponent(owner!)}/${encodeURIComponent(name!)}/pulls/${number}/checks${qs ? `?${qs}` : ""}`,
    );
    if (!result.ok) return unavailable(result.error);
    const body = result.body;
    if (body["ok"] !== true || body["repo"] !== repo || !Array.isArray(body["checks"])) {
      return unavailable("rehost_invalid_checks_schema");
    }
    const source = body["source"] === "pulls_meta_manifest" ? "pulls_meta_manifest" : "unavailable";
    const completeness = parseCompleteness(body["completeness"]);
    if (source !== "pulls_meta_manifest" || completeness === "unavailable") {
      return unavailable("rehost_checks_unavailable");
    }
    const headShaMismatch = body["head_sha_mismatch"] === true;
    const checks: RehostCheckEntry[] = [];
    if (!headShaMismatch) {
      for (const entry of body["checks"]) {
        const parsed = parseCheckEntry(entry);
        if (parsed) checks.push(parsed);
      }
    }
    const generatedAt = strOrNull(body["generated_at"]);
    const stale = body["stale"] !== false || !generatedAt || !Number.isFinite(Date.parse(generatedAt));
    return {
      available: true,
      stale,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness,
      source,
      generated_at: generatedAt,
      head_sha: strOrNull(body["head_sha"]),
      requested_head_sha: strOrNull(body["requested_head_sha"]) ?? requestedSha,
      head_sha_mismatch: headShaMismatch,
      checks,
      next_cursor: headShaMismatch ? null : strOrNull(body["next_cursor"]),
      error: null,
    };
  }
}

/** Convenience fallback client when no live rehost URL is configured. */
export class UnavailableRehostClient implements RehostClient {
  private readonly error: string;

  constructor(error = "rehost_unconfigured") {
    this.error = error;
  }

  async getRepos(): Promise<RehostReposResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      service: null,
      repos: [],
      error: this.error,
    };
  }

  async getStatus(_repo: string): Promise<RehostStatusResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      status: null,
      error: this.error,
    };
  }

  async getRefs(repo: string): Promise<RehostRefsResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      generation_id: null,
      generated_at: null,
      refs: [],
      next_cursor: null,
      error: this.error,
    };
  }

  async getPulls(repo: string): Promise<RehostPullsResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      generated_at: null,
      source: "unavailable",
      pulls: [],
      next_cursor: null,
      error: this.error,
    };
  }

  async getPull(repo: string): Promise<RehostPullDetailResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      generated_at: null,
      source_provenance: null,
      pull: null,
      error: this.error,
    };
  }

  async getPullComments(
    repo: string,
    number: number,
    opts: { kind?: "all" | "issue" | "review" } = {},
  ): Promise<RehostPrCommentsResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      kind: opts.kind ?? "all",
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      comments: [],
      next_cursor: null,
      error: this.error,
    };
  }

  async getPullReviews(repo: string, number: number): Promise<RehostPrReviewsResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      reviews: [],
      next_cursor: null,
      error: this.error,
    };
  }

  async getPullChecks(repo: string, number: number, opts: { headSha?: string } = {}): Promise<RehostPrChecksResult> {
    return {
      available: false,
      stale: true,
      read_only: true,
      offline_mode: true,
      repo,
      number,
      completeness: "unavailable",
      source: "unavailable",
      generated_at: null,
      head_sha: null,
      requested_head_sha: opts.headSha ? opts.headSha.trim().toLowerCase() : null,
      head_sha_mismatch: false,
      checks: [],
      next_cursor: null,
      error: this.error,
    };
  }
}
