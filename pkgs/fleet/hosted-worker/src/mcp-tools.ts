// Typed fleet.* MCP tool endpoints for fleet-hosted (#32235, F27).
// Implements Interface Contract IC-3:
//   GET  /v1/mcp/tools
//   POST /v1/mcp/tools/call
//
// Security invariants:
//   1. Unauthenticated requests are refused (401) by router + handler.
//   2. Untrusted caller-widening headers (x-fleet-*, x-mcp-*) are refused (403).
//   3. Unrestricted shell/exec, secret/credential export, and project/queue-label
//      writes are ALWAYS refused (403 forbidden_capability), regardless of scopes.
//   4. Cross-repo escalation outside caller.repos (and MCP_ALLOWED_REPOS ceiling)
//      is refused (403 forbidden_capability).
//   5. All mutating tools require non-empty idempotency_key (400 missing_idempotency_key),
//      persist a durable audit row in D1 (fleet_mcp_audit), replay cached results on
//      matching retries, and refuse mismatched payload reuse (409 idempotency_conflict).
//   6. Mutating tools NEVER succeed against the #32234 read-only mirror fallback.

import { sha256Hex, type AuthDeps, type CallerContext } from "./auth.ts";
import type { HostedConfig, McpServicePolicy } from "./config.ts";
import { FailClosed } from "./errors.ts";
import {
  ALLOWLISTED_WORKFLOWS,
  PROTECTED_LABELS,
  validateRepoName,
  type GitHubMcpSurface,
  type GitHubRateLimit,
} from "./github.ts";
import { MemoryMcpAuditStore, type McpAuditStore } from "./mcp-audit-store.ts";
import { executeQueueVerb, type QueueEnv } from "./queue.ts";
import type { Json, JsonObject } from "./queue-validate.ts";
import { NO_DEP_PROBE } from "./queue-store.ts";
import { UnavailableRehostClient, type RehostClient } from "./rehost-client.ts";

export const FLEET_SCOPES = ["fleet:read", "fleet:queue", "fleet:test", "fleet:pr:write", "fleet:pr:merge"] as const;

export type FleetScope = (typeof FLEET_SCOPES)[number];

export interface EffectiveMcpCaller {
  agentId: string;
  seat: string;
  bindingId: string;
  scopes: string[];
  repos: string[];
  capabilities: string[];
}

export interface FleetToolDef {
  name: string;
  description: string;
  scope: FleetScope;
  mutating: boolean;
  requiresRepo: boolean;
  inputSchema: Record<string, unknown>;
}

export const GIT_READ_SOURCE = {
  type: "string",
  enum: ["auto", "github", "mirror"],
  description: "auto: prefer GitHub, fall back to the read-only mirror when unavailable; github or mirror: use only that source.",
} as const;
const MIRROR_CURSOR = {
  type: "string",
  maxLength: 512,
  description: "Use next_cursor from a mirror response with source=mirror. GitHub uses page instead.",
} as const;
const MIRRORED_GIT_READS = new Set([
  "fleet.repo.branches.list",
  "fleet.repo.pulls.list",
  "fleet.repo.pulls.get",
]);

const FLEET_TOOLS: readonly FleetToolDef[] = [
  {
    name: "fleet.enrollment.status",
    description:
      "Report agent identity, granted scopes/repos, GitHub rate-limit budget, #32234 replica freshness, and read-only mirror mode.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string", description: "Optional owner/name repo to check replica freshness against." },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.branches.list",
    description: "List repository branches (paginated, ETag-cached, read-only mirror fallback on GitHub outage).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        source: GIT_READ_SOURCE,
        cursor: MIRROR_CURSOR,
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.pulls.list",
    description: "List pull requests (paginated, ETag-cached, read-only mirror fallback on GitHub outage).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        source: GIT_READ_SOURCE,
        cursor: MIRROR_CURSOR,
        state: { type: "string", enum: ["open", "closed", "all"] },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.pulls.get",
    description: "Get full pull request details including head/base SHA, draft, merged, mergeable, and labels.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        source: GIT_READ_SOURCE,
        number: { type: "integer", minimum: 1 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.pulls.diff",
    description: "Get bounded pull request diff summary (changed files list, additions, deletions, file count).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.issues.list",
    description: "List repository issues (paginated, ETag-cached).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        state: { type: "string", enum: ["open", "closed", "all"] },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.issues.get",
    description: "Get the current GitHub issue by repository and number, including its body, state, and labels.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1, maximum: Number.MAX_SAFE_INTEGER },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.enqueue",
    description: "Enqueue a repo-task/v1 packet into the durable Fleet D1 queue (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "queue", "packet"],
      properties: {
        repo: { type: "string" },
        queue: { type: "string" },
        packet: { type: "object" },
        dry_run: { type: "boolean" },
        platform: { type: "string" },
        metadata: { type: "object" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.readback",
    description: "Read back a task by task_id or list tasks in a queue from the durable Fleet D1 queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string" },
        task_id: { type: "integer", minimum: 1 },
        queue: { type: "string" },
        state: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.test.dispatch",
    description: `Dispatch an allowlisted Actions workflow (${ALLOWLISTED_WORKFLOWS.join(", ")}). idempotency_key required.`,
    scope: "fleet:test",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "workflow_id", "ref"],
      properties: {
        repo: { type: "string" },
        workflow_id: { type: "string", enum: [...ALLOWLISTED_WORKFLOWS] },
        ref: { type: "string" },
        inputs: { type: "object", additionalProperties: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.test.status",
    description: "Fetch workflow run status, conclusion, head SHA, branch, and timestamps.",
    scope: "fleet:test",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "run_id"],
      properties: {
        repo: { type: "string" },
        run_id: { type: "integer", minimum: 1 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.test.logs",
    description: "Fetch a bounded, secret-redacted summary of workflow run logs/jobs.",
    scope: "fleet:test",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "run_id"],
      properties: {
        repo: { type: "string" },
        run_id: { type: "integer", minimum: 1 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.pr.create",
    description: "Create a pull request through the hosted GitHub App rotation (idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "title", "body", "head", "base"],
      properties: {
        repo: { type: "string" },
        title: { type: "string" },
        body: { type: "string" },
        head: { type: "string" },
        base: { type: "string" },
        draft: { type: "boolean" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.pr.update",
    description: "Update a pull request title, body, or open/closed state (idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        title: { type: "string" },
        body: { type: "string" },
        state: { type: "string", enum: ["open", "closed"] },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.pr.comment",
    description: "Post a comment on a pull request (idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number", "body"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        body: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.pr.merge",
    description: `Merge a pull request with expected_head_sha guard, refusing protected labels (${PROTECTED_LABELS.join(", ")}), with post-write readback. idempotency_key required.`,
    scope: "fleet:pr:merge",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number", "expected_head_sha"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        expected_head_sha: { type: "string" },
        merge_method: { type: "string", enum: ["merge", "squash", "rebase"] },
        commit_title: { type: "string" },
      },
      additionalProperties: false,
    },
  },
];

const TOOL_BY_NAME = new Map(FLEET_TOOLS.map((t) => [t.name, t]));

const UNTRUSTED_CALLER_HEADERS = [
  "x-fleet-scopes",
  "x-fleet-repos",
  "x-fleet-capabilities",
  "x-mcp-scopes",
  "x-mcp-repos",
  "x-mcp-capabilities",
] as const;

const FORBIDDEN_TOOL_PATTERNS: readonly RegExp[] = [
  /(^|[._-])(shell|exec|bash|sh|cmd|command|eval|subprocess)($|[._-])/i,
  /(^|[._-])(secret|secrets|credential|credentials|creds)($|[._-])/i,
  /token[._-]?export/i,
  /export[._-]?(secret|token|credential|key)/i,
  /(^|[._-])labels?[._-](write|edit|add|remove|set|delete)/i,
  /(^|[._-])queue[._-]labels?/i,
  /(^|[._-])project[._-](write|edit|set|add|delete)/i,
  /^project\./i,
];

export function isForbiddenTool(toolName: string): boolean {
  const trimmed = toolName.trim();
  if (!trimmed) return true;
  if (FORBIDDEN_TOOL_PATTERNS.some((re) => re.test(trimmed))) return true;
  return false;
}

export function matchesCapability(pattern: string, toolName: string): boolean {
  if (pattern === toolName) return true;
  if (pattern === "*") return true;
  if (pattern.endsWith(".*")) {
    const prefix = pattern.slice(0, -1); // keeps trailing dot
    return toolName.startsWith(prefix);
  }
  return false;
}

function isToolPermitted(caller: EffectiveMcpCaller, tool: FleetToolDef): boolean {
  if (isForbiddenTool(tool.name)) return false;
  if (!caller.scopes.includes(tool.scope)) return false;
  return caller.capabilities.some((cap) => matchesCapability(cap, tool.name));
}

function intersectStrings(requested: string[], ceiling: string[]): string[] {
  const set = new Set(ceiling);
  return requested.filter((item) => set.has(item));
}

function intersectCapabilities(requested: string[], ceiling: string[]): string[] {
  const out: string[] = [];
  for (const r of requested) {
    if (ceiling.some((c) => c === r || c === "*" || (c.endsWith(".*") && r.startsWith(c.slice(0, -1))))) {
      if (!out.includes(r)) out.push(r);
    }
  }
  return out;
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

const QUEUE_READBACK_BASE_KEYS = [
  "id",
  "queue",
  "title",
  "priority",
  "status",
  "dedupe_key",
  "created_at",
  "not_before",
  "platform",
] as const;

function collectPacketRepos(
  node: unknown,
  out: string[],
  depth = 0,
  seen: WeakSet<object> = new WeakSet(),
): string | null {
  if (node === null || typeof node !== "object") return null;
  if (depth > 16) return "packet nesting depth exceeds limit";
  if (seen.has(node)) return null;
  seen.add(node);
  if (Array.isArray(node)) {
    for (const item of node) {
      const err = collectPacketRepos(item, out, depth + 1, seen);
      if (err) return err;
    }
    return null;
  }
  const record = node as Record<string, unknown>;
  for (const key of ["repo", "implementation_repo"] as const) {
    const raw = record[key];
    if (raw === undefined || raw === null) continue;
    if (typeof raw !== "string") {
      return `packet ${key} must be a repository string`;
    }
    const trimmed = raw.trim();
    if (trimmed) out.push(trimmed);
  }
  for (const value of Object.values(record)) {
    if (value !== null && typeof value === "object") {
      const err = collectPacketRepos(value, out, depth + 1, seen);
      if (err) return err;
    }
  }
  return null;
}

function extractTaskRepos(row: unknown): string[] | null {
  if (!isRecord(row)) return null;
  let payload: unknown = row["payload"];
  if (typeof payload === "string") {
    try {
      payload = JSON.parse(payload);
    } catch {
      return null;
    }
  }
  if (!isRecord(payload)) return null;
  const repos: string[] = [];
  if (collectPacketRepos(payload, repos) !== null) return null;
  return repos.length > 0 ? repos : null;
}

function parseStringArrayField(raw: unknown, field: string): string[] | undefined {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || !raw.every((x) => typeof x === "string" && x.trim() !== "")) {
    throw new FailClosed(400, "invalid_caller", `caller.${field} must be an array of non-empty strings`);
  }
  return [...new Set(raw.map((x) => (x as string).trim()))];
}

function assertNoUntrustedWideningHeaders(req: Request): void {
  for (const name of UNTRUSTED_CALLER_HEADERS) {
    if (req.headers.get(name) !== null) {
      throw new FailClosed(
        403,
        "forbidden_capability",
        `untrusted caller header ${name} is not accepted for capability or repo widening`,
      );
    }
  }
}

export function resolveEffectiveCaller(
  req: Request,
  ctx: CallerContext,
  bodyCaller: unknown,
  config: HostedConfig,
): EffectiveMcpCaller {
  assertNoUntrustedWideningHeaders(req);

  let requested: {
    agentId?: string;
    seat?: string;
    bindingId?: string;
    scopes?: string[];
    repos?: string[];
    capabilities?: string[];
  } = {};

  if (bodyCaller !== undefined) {
    if (!isRecord(bodyCaller)) {
      throw new FailClosed(400, "invalid_caller", "caller must be a JSON object");
    }
    if (bodyCaller["binding_id"] !== undefined && bodyCaller["binding_id"] !== ctx.bindingId) {
      throw new FailClosed(403, "cross_tenant_refused", "caller.binding_id differs from authenticated credential");
    }
    requested = {
      agentId: typeof bodyCaller["agent_id"] === "string" ? bodyCaller["agent_id"].trim() : undefined,
      seat: typeof bodyCaller["seat"] === "string" ? bodyCaller["seat"].trim() : undefined,
      bindingId: typeof bodyCaller["binding_id"] === "string" ? bodyCaller["binding_id"].trim() : undefined,
      scopes: parseStringArrayField(bodyCaller["scopes"], "scopes"),
      repos: parseStringArrayField(bodyCaller["repos"], "repos"),
      capabilities: parseStringArrayField(bodyCaller["capabilities"], "capabilities"),
    };
  }

  let base: McpServicePolicy | null = null;
  let defaultAgentId = ctx.serviceLabel ?? ctx.sessionId ?? ctx.bindingId;
  let defaultSeat = ctx.serviceLabel ?? ctx.lane ?? ctx.kind;

  if (ctx.kind === "service") {
    const policy = ctx.serviceLabel ? (config.mcpServicePolicies.get(ctx.serviceLabel) ?? null) : null;
    if (policy) {
      base = policy;
    } else if (bodyCaller !== undefined) {
      // Production deployments should configure MCP_SERVICE_POLICIES_JSON with an
      // explicit ceiling per serviceLabel. When omitted, callers must supply
      // explicit non-wildcard scopes, repos, and capabilities (never "*").
      if (!requested.scopes || !requested.repos || !requested.capabilities) {
        throw new FailClosed(
          403,
          "forbidden_capability",
          "caller must specify explicit scopes, repos, and capabilities",
        );
      }
      if (requested.capabilities.some((cap) => cap.includes("*"))) {
        throw new FailClosed(
          403,
          "forbidden_capability",
          "unpolicied service token must supply an explicit non-wildcard capability allowlist",
        );
      }
      base = {
        scopes: requested.scopes,
        repos: requested.repos.filter((r) => r !== "*"),
        capabilities: requested.capabilities.map((c) => c.trim()).filter((c) => c.length > 0),
      };
    } else {
      throw new FailClosed(
        403,
        "forbidden_capability",
        "service token has no caller policy and request omitted caller claims",
      );
    }
  } else {
    // RP / Agent caller
    if (ctx.kind === "agent" && requested.agentId && ctx.sessionId && requested.agentId !== ctx.sessionId) {
      throw new FailClosed(403, "cross_agent_refused", "caller.agent_id differs from agent credential session");
    }
    defaultAgentId = ctx.sessionId ?? ctx.bindingId;
    defaultSeat = ctx.lane ?? ctx.kind;
    const isOwner = ctx.roles.includes("owner");
    const scopes = isOwner ? [...FLEET_SCOPES] : ["fleet:read"];
    const capabilities = isOwner ? ["fleet.*"] : ["fleet.enrollment.status", "fleet.repo.*"];
    const repos = config.mcpAllowedRepos
      ? [...config.mcpAllowedRepos]
      : (requested.repos ?? []).filter((r) => r !== "*");
    base = { scopes, repos, capabilities };
  }

  let scopes = requested.scopes ? intersectStrings(requested.scopes, base.scopes) : [...base.scopes];
  let repos = requested.repos ? intersectStrings(requested.repos, base.repos) : [...base.repos];
  let capabilities = requested.capabilities
    ? intersectCapabilities(requested.capabilities, base.capabilities)
    : [...base.capabilities];

  if (config.mcpAllowedRepos !== null) {
    repos = intersectStrings(repos, config.mcpAllowedRepos);
  }

  // Never allow wildcard repos unless explicitly configured in both policy and caller
  // and no global repo allowlist is set.
  if (config.mcpAllowedRepos !== null) {
    repos = repos.filter((r) => r !== "*");
  }

  scopes = scopes.filter((s) => (FLEET_SCOPES as readonly string[]).includes(s));

  return {
    agentId: requested.agentId || defaultAgentId,
    seat: requested.seat || defaultSeat,
    bindingId: ctx.bindingId,
    scopes,
    repos,
    capabilities,
  };
}

function isRepoAllowed(repo: string, allowedRepos: readonly string[]): boolean {
  if (allowedRepos.includes(repo)) return true;
  if (allowedRepos.includes("*")) return true;
  return false;
}

function canonicalize(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonicalize);
  if (typeof value === "object" && value !== null) {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value as Record<string, unknown>).sort()) {
      out[key] = canonicalize((value as Record<string, unknown>)[key]);
    }
    return out;
  }
  return value;
}

function canonicalJson(value: unknown): string {
  return JSON.stringify(canonicalize(value));
}

export interface McpToolEnvelope {
  ok: boolean;
  tool: string;
  source: "github_live" | "github_cache" | "rehost_mirror" | "queue_d1" | "unavailable";
  stale: boolean;
  generated_at: string;
  read_only_mode: boolean;
  rate_limit: { remaining: number; limit: number; reset_at: string | null } | null;
  idempotency_key?: string;
  idempotent_replay?: boolean;
  data: unknown;
}

function formatRateLimit(rl: GitHubRateLimit | null): McpToolEnvelope["rate_limit"] {
  if (!rl) return null;
  return { remaining: rl.remaining, limit: rl.limit, reset_at: rl.resetAt };
}

function isGitHubUnavailableError(err: unknown): boolean {
  if (err instanceof FailClosed) {
    // Hard auth/permission/validation refusals MUST NOT fall back to mirror!
    if (err.status === 401 || err.status === 403 || err.status === 404 || err.status === 409 || err.status === 422) {
      return false;
    }
    return err.status === 429 || err.status >= 500;
  }
  return true;
}

type GitReadSource = "auto" | "github" | "mirror";

function readGitSource(args: Record<string, unknown>): GitReadSource {
  const source = args["source"] === undefined ? "auto" : args["source"];
  if (source !== "auto" && source !== "github" && source !== "mirror") {
    throw new FailClosed(400, "invalid_args", "args.source must be auto, github, or mirror");
  }
  return source;
}

function readMirrorCursor(args: Record<string, unknown>, source: GitReadSource): string | undefined {
  const cursor = args["cursor"];
  if (cursor === undefined) return undefined;
  if (source !== "mirror" || typeof cursor !== "string" || !cursor.trim() ||
      cursor.length > 512 || args["page"] !== undefined) {
    throw new FailClosed(400, "invalid_args", "args.cursor requires source=mirror and cannot be combined with page");
  }
  return cursor;
}

async function gitReadWithSource(
  source: GitReadSource,
  github: () => Promise<McpToolEnvelope>,
  mirror: () => Promise<McpToolEnvelope | null>,
  mirrorCanAnswer = true,
): Promise<McpToolEnvelope> {
  if (source === "mirror") {
    if (!mirrorCanAnswer) {
      throw new FailClosed(400, "invalid_args", "mirror pagination uses cursor, not page numbers above 1");
    }
    const out = await mirror();
    if (!out) throw new FailClosed(503, "mirror_unavailable", "the read-only mirror could not answer this request");
    return out;
  }
  try {
    return await github();
  } catch (err) {
    if (source === "github" || !mirrorCanAnswer || !isGitHubUnavailableError(err) ||
        (err instanceof FailClosed && err.code === "github_not_configured")) throw err;
    const out = await mirror();
    if (out) return out;
    throw err;
  }
}

function requirePositiveInt(args: Record<string, unknown>, key: string): number {
  const v = args[key];
  if (typeof v !== "number" || !Number.isInteger(v) || v <= 0) {
    throw new FailClosed(400, "invalid_args", `args.${key} must be a positive integer`);
  }
  return v;
}

function requireNonEmptyString(args: Record<string, unknown>, key: string): string {
  const v = args[key];
  if (typeof v !== "string" || v.trim() === "") {
    throw new FailClosed(400, "invalid_args", `args.${key} must be a non-empty string`);
  }
  return v;
}

function optInt(args: Record<string, unknown>, key: string): number | undefined {
  const v = args[key];
  if (v === undefined) return undefined;
  if (typeof v !== "number" || !Number.isInteger(v) || v <= 0) {
    throw new FailClosed(400, "invalid_args", `args.${key} must be a positive integer`);
  }
  return v;
}

function optState(args: Record<string, unknown>): "open" | "closed" | "all" | undefined {
  const v = args["state"];
  if (v === undefined) return undefined;
  if (v !== "open" && v !== "closed" && v !== "all") {
    throw new FailClosed(400, "invalid_args", `args.state must be open, closed, or all`);
  }
  return v;
}

function getAuditStore(deps: AuthDeps): McpAuditStore {
  return deps.mcpAuditStore ?? fallbackAuditStore;
}

const fallbackAuditStore = new MemoryMcpAuditStore();

function getRehostClient(deps: AuthDeps): RehostClient {
  return deps.rehostClient ?? new UnavailableRehostClient();
}

function requireGitHubMcp(deps: AuthDeps): GitHubMcpSurface {
  if (!deps.githubMcp) {
    throw new FailClosed(
      503,
      "github_not_configured",
      "this deployment has no GitHub App MCP surface configured; failing closed",
    );
  }
  return deps.githubMcp;
}

export function listToolsForCaller(caller: EffectiveMcpCaller): FleetToolDef[] {
  return FLEET_TOOLS.filter((t) => isToolPermitted(caller, t));
}

export async function callFleetTool(
  deps: AuthDeps,
  caller: EffectiveMcpCaller,
  rawBody: Record<string, unknown>,
): Promise<{ status: number; body: McpToolEnvelope }> {
  const nowMs = deps.now?.() ?? Date.now();
  const nowIso = new Date(nowMs).toISOString();

  const toolName = typeof rawBody["tool"] === "string" ? rawBody["tool"].trim() : "";
  if (!toolName) {
    throw new FailClosed(400, "missing_tool", "request body must include a non-empty tool name");
  }

  // Hard refusal for forbidden tool categories BEFORE lookup or execution.
  if (isForbiddenTool(toolName)) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `tool ${toolName} is permanently forbidden on the hosted Fleet MCP surface`,
    );
  }

  const tool = TOOL_BY_NAME.get(toolName);
  if (!tool) {
    throw new FailClosed(403, "forbidden_capability", `unknown or disallowed tool: ${toolName}`);
  }

  if (!isToolPermitted(caller, tool)) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `caller ${caller.agentId} lacks scope/capability for ${toolName}`,
    );
  }

  const argsRaw = rawBody["args"] ?? {};
  if (!isRecord(argsRaw)) {
    throw new FailClosed(400, "invalid_args", "args must be a JSON object");
  }

  if ((Object.hasOwn(argsRaw, "source") || Object.hasOwn(argsRaw, "cursor")) && !MIRRORED_GIT_READS.has(toolName)) {
    throw new FailClosed(400, "invalid_args", "source and cursor are only supported by mirrored repository reads");
  }

  if (Object.hasOwn(argsRaw, "cursor") && !toolName.endsWith(".list")) {
    throw new FailClosed(400, "invalid_args", "cursor applies only to mirrored list results");
  }

  const repoRaw = typeof argsRaw["repo"] === "string" ? argsRaw["repo"].trim() : undefined;
  if (tool.requiresRepo) {
    if (!repoRaw) {
      throw new FailClosed(400, "invalid_args", `args.repo is required for ${toolName}`);
    }
    validateRepoName(repoRaw);
    if (!isRepoAllowed(repoRaw, caller.repos)) {
      throw new FailClosed(
        403,
        "forbidden_capability",
        `caller ${caller.agentId} is not authorized for repository ${repoRaw}`,
      );
    }
  } else if (repoRaw !== undefined) {
    validateRepoName(repoRaw);
    if (!isRepoAllowed(repoRaw, caller.repos)) {
      throw new FailClosed(
        403,
        "forbidden_capability",
        `caller ${caller.agentId} is not authorized for repository ${repoRaw}`,
      );
    }
  }

  const rawIdemKey = rawBody["idempotency_key"];
  let idempotencyKey: string | undefined;
  if (rawIdemKey !== undefined) {
    if (typeof rawIdemKey !== "string" || rawIdemKey.trim() === "" || rawIdemKey.trim().length > 128) {
      throw new FailClosed(400, "missing_idempotency_key", "idempotency_key must be a non-empty string (<= 128 chars)");
    }
    idempotencyKey = rawIdemKey.trim();
  }

  if (tool.mutating && !idempotencyKey) {
    throw new FailClosed(400, "missing_idempotency_key", `mutating tool ${toolName} requires idempotency_key`);
  }

  const auditStore = getAuditStore(deps);
  const requestHash = await sha256Hex(
    canonicalJson({
      tool: toolName,
      args: argsRaw,
      repo: repoRaw ?? null,
      agent_id: caller.agentId,
    }),
  );

  if (tool.mutating && idempotencyKey) {
    const claim = await auditStore.claimIdempotency({
      idempotencyKey,
      requestHash,
      tool: toolName,
      agentId: caller.agentId,
      seat: caller.seat,
      repo: repoRaw ?? null,
      nowIso,
    });
    if (claim.kind === "conflict") {
      throw new FailClosed(
        409,
        "idempotency_conflict",
        `idempotency_key ${idempotencyKey} was already used with different tool/args/caller`,
      );
    }
    if (claim.kind === "in_progress") {
      throw new FailClosed(409, "idempotency_in_progress", `idempotency_key ${idempotencyKey} is currently executing`);
    }
    if (claim.kind === "replay") {
      const cachedBody = claim.record.resultJson ? (JSON.parse(claim.record.resultJson) as McpToolEnvelope) : null;
      if (cachedBody) {
        return {
          status: claim.record.httpStatus || 200,
          body: {
            ...cachedBody,
            idempotency_key: idempotencyKey,
            idempotent_replay: true,
          },
        };
      }
    }
  }

  try {
    const envelope = await executeTool(deps, caller, tool, argsRaw, repoRaw, nowIso);
    if (idempotencyKey) envelope.idempotency_key = idempotencyKey;
    if (tool.mutating && idempotencyKey) {
      envelope.idempotent_replay = false;
      const resultJson = JSON.stringify(envelope);
      const resultHash = await sha256Hex(resultJson);
      await auditStore.completeIdempotency({
        idempotencyKey,
        status: "ok",
        httpStatus: 200,
        resultHash,
        resultJson,
        nowIso: new Date(deps.now?.() ?? Date.now()).toISOString(),
      });
    }
    return { status: 200, body: envelope };
  } catch (err) {
    if (tool.mutating && idempotencyKey) {
      const status = err instanceof FailClosed ? err.status : 500;
      if (status === 429 || status === 502 || status === 503 || status === 504) {
        await auditStore.releaseIdempotency(idempotencyKey);
        throw err;
      }
      const code = err instanceof FailClosed ? err.code : "internal";
      const message = err instanceof FailClosed ? err.message : "internal error";
      const errEnvelope: McpToolEnvelope = {
        ok: false,
        tool: toolName,
        source: "unavailable",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        idempotency_key: idempotencyKey,
        idempotent_replay: false,
        data: { error: code, message },
      };
      const resultJson = JSON.stringify(errEnvelope);
      const resultHash = await sha256Hex(resultJson);
      await auditStore.completeIdempotency({
        idempotencyKey,
        status: "error",
        httpStatus: status,
        resultHash,
        resultJson,
        nowIso: new Date(deps.now?.() ?? Date.now()).toISOString(),
      });
    }
    throw err;
  }
}

async function executeTool(
  deps: AuthDeps,
  caller: EffectiveMcpCaller,
  tool: FleetToolDef,
  args: Record<string, unknown>,
  repo: string | undefined,
  nowIso: string,
): Promise<McpToolEnvelope> {
  const rehost = getRehostClient(deps);

  switch (tool.name) {
    case "fleet.enrollment.status": {
      const checkRepo = repo ?? caller.repos[0];
      let rateLimit: GitHubRateLimit | null = null;
      let githubAvailable = false;
      let githubError: string | null = null;
      if (deps.githubMcp) {
        try {
          rateLimit = await deps.githubMcp.getRateLimit();
          githubAvailable = true;
        } catch (err) {
          githubError = err instanceof Error ? err.message : "github_unavailable";
        }
      } else {
        githubError = "github_not_configured";
      }
      const replica = checkRepo
        ? await rehost.getStatus(checkRepo)
        : {
            available: false,
            stale: true,
            read_only: true as const,
            offline_mode: true,
            status: null,
            error: "no_repo_selected",
          };
      const readOnlyMode = !githubAvailable;
      return {
        ok: true,
        tool: tool.name,
        source: githubAvailable ? "github_live" : replica.available ? "rehost_mirror" : "unavailable",
        stale: !githubAvailable ? replica.stale : false,
        generated_at: nowIso,
        read_only_mode: readOnlyMode,
        rate_limit: formatRateLimit(rateLimit),
        data: {
          agent_id: caller.agentId,
          seat: caller.seat,
          binding_id: caller.bindingId,
          scopes: caller.scopes,
          repos: caller.repos,
          capabilities: caller.capabilities,
          github: { available: githubAvailable, error: githubError, rate_limit: formatRateLimit(rateLimit) },
          replica_freshness: replica,
          read_only_mode: readOnlyMode,
          allowlisted_workflows: [...ALLOWLISTED_WORKFLOWS],
          protected_labels: [...PROTECTED_LABELS],
        },
      };
    }

    case "fleet.repo.branches.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      return gitReadWithSource(source, async () => {
        const gh = requireGitHubMcp(deps);
        const res = await gh.listBranches(repo!, {
          page,
          perPage: optInt(args, "per_page"),
          limit: optInt(args, "limit"),
        });
        return {
          ok: true,
          tool: tool.name,
          source: res.meta.source,
          stale: res.meta.stale,
          generated_at: res.meta.generatedAt,
          read_only_mode: false,
          rate_limit: formatRateLimit(res.meta.rateLimit),
          data: {
            repo,
            branches: res.items,
            page: res.page,
            per_page: res.perPage,
            has_next: res.hasNext,
          },
        };
      }, async () => {
        const mirror = await rehost.getRefs(repo!, {
          prefix: "refs/heads/",
          cursor,
          limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 30,
        });
        if (!mirror.available) return null;
        return {
          ok: true,
          tool: tool.name,
          source: "rehost_mirror",
          stale: mirror.stale,
          generated_at: mirror.generated_at ?? nowIso,
          read_only_mode: true,
          rate_limit: null,
          data: {
            repo,
            branches: mirror.refs.map((r) => ({
              name: r.name.replace(/^refs\/heads\//, ""),
              sha: r.oid,
              protected: null, // Mirror refs do not describe GitHub branch protection.
            })),
            page: 1,
            per_page: mirror.refs.length,
            has_next: mirror.next_cursor !== null,
            next_cursor: mirror.next_cursor,
          },
        };
      }, page === undefined || page === 1);
    }

    case "fleet.repo.pulls.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      const state = optState(args);
      return gitReadWithSource(source, async () => {
        const gh = requireGitHubMcp(deps);
        const res = await gh.listPullRequests(repo!, {
          state,
          page,
          perPage: optInt(args, "per_page"),
          limit: optInt(args, "limit"),
        });
        return {
          ok: true,
          tool: tool.name,
          source: res.meta.source,
          stale: res.meta.stale,
          generated_at: res.meta.generatedAt,
          read_only_mode: false,
          rate_limit: formatRateLimit(res.meta.rateLimit),
          data: {
            repo,
            pulls: res.items,
            page: res.page,
            per_page: res.perPage,
            has_next: res.hasNext,
          },
        };
      }, async () => {
        const mirror = await rehost.getPulls(repo!, {
          state,
          cursor,
          limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 30,
        });
        if (!mirror.available) return null;
        return {
          ok: true,
          tool: tool.name,
          source: "rehost_mirror",
          stale: mirror.stale,
          generated_at: mirror.generated_at ?? nowIso,
          read_only_mode: true,
          rate_limit: null,
          data: {
            repo,
            pulls: mirror.pulls,
            page: 1,
            per_page: mirror.pulls.length,
            has_next: mirror.next_cursor !== null,
            next_cursor: mirror.next_cursor,
          },
        };
      }, page === undefined || page === 1);
    }

    case "fleet.repo.pulls.get": {
      const source = readGitSource(args);
      const number = requirePositiveInt(args, "number");
      return gitReadWithSource(source, async () => {
        const gh = requireGitHubMcp(deps);
        const res = await gh.getPullRequest(repo!, number);
        if (!res.data) throw new FailClosed(404, "pr_not_found", `PR ${repo}#${number} not found`);
        return {
          ok: true,
          tool: tool.name,
          source: res.meta.source,
          stale: res.meta.stale,
          generated_at: res.meta.generatedAt,
          read_only_mode: false,
          rate_limit: formatRateLimit(res.meta.rateLimit),
          data: res.data,
        };
      }, async () => {
        const mirror = await rehost.getPull(repo!, number);
        if (!mirror.available || !mirror.pull || mirror.pull.number !== number) return null;
        return {
          ok: true,
          tool: tool.name,
          source: "rehost_mirror",
          stale: mirror.stale,
          generated_at: mirror.generated_at ?? nowIso,
          read_only_mode: true,
          rate_limit: null,
          data: mirror.pull,
        };
      });
    }

    case "fleet.repo.pulls.diff": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const res = await gh.getPullRequestDiffSummary(repo!, number);
      if (!res.data) throw new FailClosed(404, "pr_not_found", `PR ${repo}#${number} not found`);
      return {
        ok: true,
        tool: tool.name,
        source: res.meta.source,
        stale: res.meta.stale,
        generated_at: res.meta.generatedAt,
        read_only_mode: false,
        rate_limit: formatRateLimit(res.meta.rateLimit),
        data: res.data,
      };
    }

    case "fleet.repo.issues.list": {
      const gh = requireGitHubMcp(deps);
      const res = await gh.listIssues(repo!, {
        state: optState(args),
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      return {
        ok: true,
        tool: tool.name,
        source: res.meta.source,
        stale: res.meta.stale,
        generated_at: res.meta.generatedAt,
        read_only_mode: false,
        rate_limit: formatRateLimit(res.meta.rateLimit),
        data: {
          repo,
          issues: res.items,
          page: res.page,
          per_page: res.perPage,
          has_next: res.hasNext,
        },
      };
    }

    case "fleet.repo.issues.get": {
      const number = requirePositiveInt(args, "number");
      if (!Number.isSafeInteger(number)) {
        throw new FailClosed(400, "invalid_args", "args.number must be a safe positive integer");
      }
      if (!deps.githubItems) {
        throw new FailClosed(503, "github_not_configured", "this deployment has no GitHub issue reader configured");
      }
      const issue = await deps.githubItems.getItem(repo!, "issue", number);
      if (!issue) throw new FailClosed(404, "issue_not_found", `Issue ${repo}#${number} not found`);
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: issue,
      };
    }

    case "fleet.queue.enqueue": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const queueName = requireNonEmptyString(args, "queue");
      const packet = args["packet"];
      if (!isRecord(packet)) {
        throw new FailClosed(400, "invalid_args", "args.packet must be a JSON object");
      }
      // Prevent smuggling a different repo inside packet, payload.implementation_repo,
      // or nested payload.packet.* objects.
      const nestedRepos: string[] = [];
      const invalidNested = collectPacketRepos(packet, nestedRepos);
      if (invalidNested) {
        throw new FailClosed(403, "forbidden_capability", invalidNested);
      }
      for (const nestedRepo of nestedRepos) {
        if (nestedRepo !== repo || !caller.repos.includes(nestedRepo)) {
          throw new FailClosed(
            403,
            "forbidden_capability",
            `packet repo ${nestedRepo} does not match authorized args.repo ${repo}`,
          );
        }
      }
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      const reqPayload: JsonObject = {
        queue: queueName,
        packet: packet as JsonObject,
        ...(typeof args["dry_run"] === "boolean" ? { dry_run: args["dry_run"] } : {}),
        ...(typeof args["platform"] === "string" ? { platform: args["platform"] } : {}),
        ...(isRecord(args["metadata"]) ? { metadata: args["metadata"] as JsonObject } : {}),
      };
      const resp = await executeQueueVerb(deps.queueStore, "enqueue", reqPayload, env);
      return {
        ok: resp["ok"] === true,
        tool: tool.name,
        source: "queue_d1",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: resp,
      };
    }

    case "fleet.queue.readback": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      const allowedRepos = new Set(caller.repos);
      if (args["task_id"] !== undefined) {
        const taskId = requirePositiveInt(args, "task_id");
        const resp = await executeQueueVerb(deps.queueStore, "show", { task_id: taskId }, env);
        if (resp["ok"] === true) {
          const taskRepos = extractTaskRepos(resp["row"]);
          if (!taskRepos || taskRepos.length === 0 || !taskRepos.every((r) => allowedRepos.has(r))) {
            throw new FailClosed(
              403,
              "forbidden_capability",
              `task ${taskId} is missing a repository identity or belongs to an unauthorized repository`,
            );
          }
        }
        return {
          ok: resp["ok"] === true,
          tool: tool.name,
          source: "queue_d1",
          stale: false,
          generated_at: nowIso,
          read_only_mode: false,
          rate_limit: null,
          data: resp,
        };
      }
      const wantRich = args["rich"] === true;
      const requestedLimit =
        typeof args["limit"] === "number" && Number.isInteger(args["limit"])
          ? Math.max(1, Math.min(500, args["limit"]))
          : 20;
      const fetchLimit = Math.min(500, Math.max(requestedLimit * 5, 100));
      const listReq: JsonObject = {
        ...(typeof args["queue"] === "string" ? { queue: args["queue"] } : {}),
        ...(typeof args["state"] === "string" ? { state: args["state"] } : {}),
        rich: true,
        limit: fetchLimit,
      };
      const resp = await executeQueueVerb(deps.queueStore, "list", listReq, env);
      let scopedResp: JsonObject = resp;
      if (resp["ok"] === true && Array.isArray(resp["rows"])) {
        const filteredAll: Json[] = [];
        for (const row of resp["rows"]) {
          const taskRepos = extractTaskRepos(row);
          if (!taskRepos || taskRepos.length === 0) continue;
          if (!taskRepos.every((r) => allowedRepos.has(r))) continue;
          if (repo && !taskRepos.every((r) => r === repo)) continue;
          if (wantRich || !isRecord(row)) {
            filteredAll.push(row as Json);
          } else {
            const baseRow: JsonObject = {};
            for (const k of QUEUE_READBACK_BASE_KEYS) {
              baseRow[k] = (row[k] ?? null) as Json;
            }
            filteredAll.push(baseRow);
          }
        }
        const pageRows = filteredAll.slice(0, requestedLimit);
        scopedResp = {
          ...resp,
          rows: pageRows,
          total: filteredAll.length,
          truncated: filteredAll.length > requestedLimit,
        };
      }
      return {
        ok: scopedResp["ok"] === true,
        tool: tool.name,
        source: "queue_d1",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: scopedResp,
      };
    }

    case "fleet.test.dispatch": {
      const gh = requireGitHubMcp(deps);
      const workflowId = requireNonEmptyString(args, "workflow_id");
      const ref = requireNonEmptyString(args, "ref");
      let inputs: Record<string, string> | undefined;
      if (args["inputs"] !== undefined) {
        if (!isRecord(args["inputs"])) {
          throw new FailClosed(400, "invalid_args", "args.inputs must be a flat object of strings");
        }
        inputs = args["inputs"] as Record<string, string>;
      }
      const result = await gh.dispatchWorkflow(repo!, { workflowId, ref, inputs });
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: result,
      };
    }

    case "fleet.test.status": {
      const gh = requireGitHubMcp(deps);
      const runId = requirePositiveInt(args, "run_id");
      const run = await gh.getWorkflowRun(repo!, runId);
      if (!run) throw new FailClosed(404, "workflow_run_not_found", `workflow run ${repo}#${runId} not found`);
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: run,
      };
    }

    case "fleet.test.logs": {
      const gh = requireGitHubMcp(deps);
      const runId = requirePositiveInt(args, "run_id");
      const logs = await gh.getWorkflowRunLogs(repo!, runId);
      if (!logs) throw new FailClosed(404, "workflow_run_not_found", `workflow run ${repo}#${runId} not found`);
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: logs,
      };
    }

    case "fleet.pr.create": {
      const gh = requireGitHubMcp(deps);
      const title = requireNonEmptyString(args, "title");
      const body = typeof args["body"] === "string" ? args["body"] : "";
      const head = requireNonEmptyString(args, "head");
      const base = requireNonEmptyString(args, "base");
      const draft = args["draft"] === true;
      const pr = await gh.createPullRequest(repo!, { title, body, head, base, draft });
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: pr,
      };
    }

    case "fleet.pr.update": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const state = args["state"];
      if (state !== undefined && state !== "open" && state !== "closed") {
        throw new FailClosed(400, "invalid_args", "args.state must be open or closed");
      }
      const pr = await gh.updatePullRequest(repo!, number, {
        ...(typeof args["title"] === "string" ? { title: args["title"] } : {}),
        ...(typeof args["body"] === "string" ? { body: args["body"] } : {}),
        ...(state !== undefined ? { state } : {}),
      });
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: pr,
      };
    }

    case "fleet.pr.comment": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const body = requireNonEmptyString(args, "body");
      const res = await gh.postPullRequestComment(repo!, number, body);
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: res,
      };
    }

    case "fleet.pr.merge": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const expectedHeadSha = requireNonEmptyString(args, "expected_head_sha");
      const methodRaw = args["merge_method"];
      if (methodRaw !== undefined && methodRaw !== "merge" && methodRaw !== "squash" && methodRaw !== "rebase") {
        throw new FailClosed(400, "invalid_args", "args.merge_method must be merge, squash, or rebase");
      }
      const res = await gh.mergePullRequest(repo!, number, {
        expectedHeadSha,
        mergeMethod: methodRaw,
        ...(typeof args["commit_title"] === "string" ? { commitTitle: args["commit_title"] } : {}),
      });
      return {
        ok: true,
        tool: tool.name,
        source: "github_live",
        stale: false,
        generated_at: nowIso,
        read_only_mode: false,
        rate_limit: null,
        data: res,
      };
    }

    default:
      throw new FailClosed(403, "forbidden_capability", `unknown tool ${tool.name}`);
  }
}
