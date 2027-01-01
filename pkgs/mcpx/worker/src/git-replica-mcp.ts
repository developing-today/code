// Read-only Cloudflare Git replica adapter (`git.replica.*`) over
// https://git.security.cab. Implements the Adapter Module Contract in PROJECT.md.
// Strictly read-only (GET only), bypasses GitHub API rate limits.

import { readBoundedText } from "./upstream-proxy";
import {
  scrubJsonSecrets,
  scrubSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
  type UpstreamEnvSecrets,
} from "./upstream-registry";

export const DEFAULT_GIT_REPLICA_BASE = "https://git.security.cab";
export const GIT_REPLICA_TIMEOUT_MS = 8_000;
export const GIT_REPLICA_MAX_BYTES = 1024 * 1024; // 1 MiB

export const GIT_REPLICA_SCOPES = ["git:replica:read"] as const;
export type GitReplicaScope = (typeof GIT_REPLICA_SCOPES)[number];

export interface GitReplicaEnv extends UpstreamEnvSecrets {
  GIT_REPLICA_BASE?: string;
}

const REPO_PATTERN = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;

export const GIT_REPLICA_TOOL_REQUIRED_SCOPES: Readonly<Record<string, GitReplicaScope>> = {
  "git.replica.repos.list": "git:replica:read",
  "git.replica.status": "git:replica:read",
  "git.replica.refs.list": "git:replica:read",
  "git.replica.pulls.list": "git:replica:read",
  "git.replica.pulls.get": "git:replica:read",
  "git.replica.pulls.comments.list": "git:replica:read",
  "git.replica.pulls.reviews.list": "git:replica:read",
  "git.replica.pulls.checks.list": "git:replica:read",
};

const REPO_PROP = {
  type: "string",
  description: "Exact repository in owner/repo format (e.g. developing-today/code).",
};
const CURSOR_PROP = { type: "string", description: "Optional pagination cursor." };
const LIMIT_PROP = { type: "integer", minimum: 1, maximum: 200, description: "Optional page size limit." };
const NUMBER_PROP = { type: "integer", minimum: 1, description: "Pull request number." };

export const GIT_REPLICA_TOOL_DEFINITIONS: ReadonlyArray<AdapterToolDefinition> = [
  {
    name: "git.replica.repos.list",
    description: "List repositories mirrored on the read-only Cloudflare Git replica (git.security.cab).",
    inputSchema: {
      type: "object",
      properties: { cursor: CURSOR_PROP, limit: LIMIT_PROP },
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.status",
    description: "Get mirror freshness, generation ID, head SHA, and ref counts for a repository on git.security.cab.",
    inputSchema: {
      type: "object",
      properties: { repo: REPO_PROP },
      required: ["repo"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.refs.list",
    description: "List git refs (heads, tags, pull refs) for a repository from the read-only replica.",
    inputSchema: {
      type: "object",
      properties: {
        repo: REPO_PROP,
        prefix: { type: "string", description: "Optional ref prefix filter (e.g. refs/heads/)." },
        cursor: CURSOR_PROP,
        limit: LIMIT_PROP,
      },
      required: ["repo"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.pulls.list",
    description: "List pull requests from the read-only replica pulls manifest.",
    inputSchema: {
      type: "object",
      properties: {
        repo: REPO_PROP,
        state: { type: "string", enum: ["open", "closed", "all"], description: "Optional PR state filter." },
        cursor: CURSOR_PROP,
        limit: LIMIT_PROP,
      },
      required: ["repo"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.pulls.get",
    description: "Fetch a single pull request summary from the read-only replica.",
    inputSchema: {
      type: "object",
      properties: { repo: REPO_PROP, number: NUMBER_PROP },
      required: ["repo", "number"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.pulls.comments.list",
    description: "List issue and review comments for a pull request from the read-only replica.",
    inputSchema: {
      type: "object",
      properties: {
        repo: REPO_PROP,
        number: NUMBER_PROP,
        kind: { type: "string", enum: ["issue", "review", "all"], description: "Optional comment kind filter." },
        cursor: CURSOR_PROP,
        limit: LIMIT_PROP,
      },
      required: ["repo", "number"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.pulls.reviews.list",
    description: "List reviews for a pull request from the read-only replica.",
    inputSchema: {
      type: "object",
      properties: { repo: REPO_PROP, number: NUMBER_PROP, cursor: CURSOR_PROP, limit: LIMIT_PROP },
      required: ["repo", "number"],
      additionalProperties: false,
    },
    readOnly: true,
  },
  {
    name: "git.replica.pulls.checks.list",
    description: "List check runs and commit statuses for a pull request from the read-only replica.",
    inputSchema: {
      type: "object",
      properties: {
        repo: REPO_PROP,
        number: NUMBER_PROP,
        head_sha: { type: "string", description: "Optional commit SHA filter." },
        cursor: CURSOR_PROP,
        limit: LIMIT_PROP,
      },
      required: ["repo", "number"],
      additionalProperties: false,
    },
    readOnly: true,
  },
];

function validateRepo(raw: unknown): { ok: true; owner: string; name: string } | { ok: false; message: string } {
  if (typeof raw !== "string" || !raw.trim()) {
    return { ok: false, message: "args.repo must be a non-empty owner/repo string" };
  }
  const repo = raw.trim();
  if (repo.includes("..") || repo.includes("*") || !REPO_PATTERN.test(repo)) {
    return { ok: false, message: `invalid repo "${repo}"; expected exact owner/repo` };
  }
  const [owner, name] = repo.split("/");
  return { ok: true, owner, name };
}

function validatePullNumber(args: Record<string, unknown>): { ok: true; num: number } | { ok: false; message: string } {
  const raw = args["number"] ?? args["pull_number"];
  if (typeof raw !== "number" || !Number.isSafeInteger(raw) || raw <= 0) {
    return { ok: false, message: "args.number must be a positive integer" };
  }
  return { ok: true, num: raw };
}

function appendOptionalParam(params: URLSearchParams, key: string, value: unknown): void {
  if (value === undefined || value === null || value === "") return;
  if (typeof value === "string") {
    params.set(key, value.trim());
  } else if (typeof value === "number" && Number.isSafeInteger(value)) {
    params.set(key, String(value));
  }
}

function resolveReplicaBase(env: unknown): string | null {
  const rec = env && typeof env === "object" ? (env as Record<string, unknown>) : {};
  const raw = typeof rec["GIT_REPLICA_BASE"] === "string" ? rec["GIT_REPLICA_BASE"].trim() : "";
  const candidate = raw || DEFAULT_GIT_REPLICA_BASE;
  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    return parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href;
  } catch {
    return null;
  }
}

export async function handleGitReplicaToolCall(
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
  fetchImpl: typeof fetch = fetch,
): Promise<AdapterCallResult> {
  const normalized = toolName.trim();
  const requiredScope = Object.hasOwn(GIT_REPLICA_TOOL_REQUIRED_SCOPES, normalized)
    ? GIT_REPLICA_TOOL_REQUIRED_SCOPES[normalized]
    : undefined;
  if (!requiredScope) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `unknown or disallowed git.replica tool: ${normalized}`,
    };
  }
  if (!context.grantedScopes.has(requiredScope)) {
    return {
      ok: false,
      status: 403,
      error: "insufficient_scope",
      message: `tool ${normalized} requires scope "${requiredScope}"`,
    };
  }

  const baseUrl = resolveReplicaBase(env);
  if (!baseUrl) {
    return {
      ok: false,
      status: 503,
      error: "git_replica_unconfigured",
      message: "GIT_REPLICA_BASE is invalid",
    };
  }

  const envSecrets = env && typeof env === "object" ? (env as UpstreamEnvSecrets) : undefined;
  let path = "";
  const params = new URLSearchParams();

  if (normalized === "git.replica.repos.list") {
    path = "/api/v1/repos";
    appendOptionalParam(params, "cursor", args["cursor"]);
    appendOptionalParam(params, "limit", args["limit"]);
  } else {
    const repo = validateRepo(args["repo"]);
    if (!repo.ok) return { ok: false, status: 400, error: "invalid_args", message: repo.message };
    const repoPath = `/api/v1/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.name)}`;

    if (normalized === "git.replica.status") {
      path = `${repoPath}/status`;
    } else if (normalized === "git.replica.refs.list") {
      path = `${repoPath}/refs`;
      appendOptionalParam(params, "prefix", args["prefix"]);
      appendOptionalParam(params, "cursor", args["cursor"]);
      appendOptionalParam(params, "limit", args["limit"]);
    } else if (normalized === "git.replica.pulls.list") {
      path = `${repoPath}/pulls`;
      appendOptionalParam(params, "state", args["state"]);
      appendOptionalParam(params, "cursor", args["cursor"]);
      appendOptionalParam(params, "limit", args["limit"]);
    } else {
      const pull = validatePullNumber(args);
      if (!pull.ok) return { ok: false, status: 400, error: "invalid_args", message: pull.message };
      const prPath = `${repoPath}/pulls/${pull.num}`;
      if (normalized === "git.replica.pulls.get") {
        path = prPath;
      } else if (normalized === "git.replica.pulls.comments.list") {
        path = `${prPath}/comments`;
        appendOptionalParam(params, "kind", args["kind"]);
        appendOptionalParam(params, "cursor", args["cursor"]);
        appendOptionalParam(params, "limit", args["limit"]);
      } else if (normalized === "git.replica.pulls.reviews.list") {
        path = `${prPath}/reviews`;
        appendOptionalParam(params, "cursor", args["cursor"]);
        appendOptionalParam(params, "limit", args["limit"]);
      } else if (normalized === "git.replica.pulls.checks.list") {
        path = `${prPath}/checks`;
        appendOptionalParam(params, "head_sha", args["head_sha"]);
        appendOptionalParam(params, "cursor", args["cursor"]);
        appendOptionalParam(params, "limit", args["limit"]);
      }
    }
  }

  const query = params.toString();
  const targetUrl = `${baseUrl}${path}${query ? `?${query}` : ""}`;
  const headers = new Headers({ accept: "application/json" });
  const token = envSecrets?.GIT_REPLICA_TOKEN?.trim();
  if (token) headers.set("authorization", `Bearer ${token}`);

  let res: Response;
  try {
    res = await fetchImpl(targetUrl, {
      method: "GET",
      headers,
      redirect: "manual",
      signal: AbortSignal.timeout(GIT_REPLICA_TIMEOUT_MS),
    });
  } catch (err) {
    const rawMsg = err instanceof Error ? err.message : "git replica request failed";
    return {
      ok: false,
      status: 503,
      error: "git_replica_unavailable",
      message: scrubSecrets(rawMsg, envSecrets),
    };
  }

  if (res.status >= 300 && res.status < 400) {
    return {
      ok: false,
      status: 502,
      error: "git_replica_redirect_refused",
      message: `git replica returned redirect HTTP ${res.status}`,
    };
  }

  const bounded = await readBoundedText(res, GIT_REPLICA_MAX_BYTES);
  if (!bounded.ok) {
    return {
      ok: false,
      status: 502,
      error: "git_replica_response_too_large",
      message: `git replica response exceeded ${GIT_REPLICA_MAX_BYTES} bytes`,
    };
  }

  if (!res.ok) {
    const errText = scrubSecrets(bounded.text.slice(0, 512), envSecrets);
    return {
      ok: false,
      status: res.status >= 500 ? 502 : res.status,
      error: "git_replica_error",
      message: errText || `git replica returned HTTP ${res.status}`,
    };
  }

  try {
    const parsed = JSON.parse(bounded.text) as unknown;
    return { ok: true, data: scrubJsonSecrets(parsed, envSecrets) };
  } catch {
    return {
      ok: false,
      status: 502,
      error: "git_replica_invalid_response",
      message: "git replica returned non-JSON response",
    };
  }
}

export function isGitReplicaToolName(toolName: unknown): toolName is string {
  return typeof toolName === "string" && toolName.trim().toLowerCase().startsWith("git.replica.");
}
