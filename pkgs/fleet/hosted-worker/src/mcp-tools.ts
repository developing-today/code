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
  type GitHubCredentialIdentity,
  type GitHubMcpSurface,
  type GitHubRateLimit,
} from "./github.ts";
import { MemoryMcpAuditStore, type McpAuditStore } from "./mcp-audit-store.ts";
import { executeQueueVerb, type QueueEnv } from "./queue.ts";
import type { Json, JsonObject } from "./queue-validate.ts";
import { NO_DEP_PROBE } from "./queue-store.ts";
import { UnavailableRehostClient, type RehostClient } from "./rehost-client.ts";

export const FLEET_SCOPES = [
  "fleet:read",
  "fleet:queue",
  "fleet:test",
  "fleet:issue:write",
  "fleet:pr:write",
  "fleet:pr:merge",
] as const;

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

export interface TestProfileDef {
  workflowId: (typeof ALLOWLISTED_WORKFLOWS)[number];
  description: string;
  allowedRefPattern: RegExp;
  allowedInputKeys: readonly string[];
}

export const TEST_PROFILES: Readonly<Record<string, TestProfileDef>> = {
  "hosted-worker-tests": {
    workflowId: "fleet-hosted-worker-tests.yml",
    description: "Run hosted Fleet worker unit and typecheck tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "mcpx-worker-tests": {
    workflowId: "mcpx-worker-tests.yml",
    description: "Run MCPX worker unit and typecheck tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "github-backup-tests": {
    workflowId: "github-backup-tests.yml",
    description: "Run Git replica and backup tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "github-ci-worker-tests": {
    workflowId: "github-ci-worker-tests.yml",
    description: "Run GitHub CI mirror worker tests.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["filter", "sha"],
  },
  "fleet-command": {
    workflowId: "fleet-command.yml",
    description: "Dispatch a typed fleet-command workflow run.",
    allowedRefPattern: /^[A-Za-z0-9._/-]+$/,
    allowedInputKeys: ["command", "sha"],
  },
};

export const GIT_READ_SOURCE = {
  type: "string",
  enum: ["auto", "github", "mirror"],
  description:
    "auto: prefer GitHub, fall back to the read-only mirror when unavailable; github or mirror: use only that source.",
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
  "fleet.repo.pulls.comments.list",
  "fleet.repo.pulls.reviews.list",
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
    name: "fleet.repo.commits.list",
    description: "List repository commits (paginated, ETag-cached).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        sha: { type: "string" },
        path: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.commits.get",
    description: "Get commit details including stats and bounded changed files.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "ref"],
      properties: {
        repo: { type: "string" },
        ref: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.file.get",
    description: "Read a repository file at an optional ref with bounded byte size.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "path"],
      properties: {
        repo: { type: "string" },
        path: { type: "string" },
        ref: { type: "string" },
        max_bytes: { type: "integer", minimum: 1, maximum: 262144 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.branch.create",
    description:
      "Create a feature branch from an existing commit SHA through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "branch", "from_sha"],
      properties: {
        repo: { type: "string" },
        branch: { type: "string" },
        from_sha: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.file.put",
    description:
      "Create or update a file on a feature branch through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "path", "branch", "message", "content"],
      properties: {
        repo: { type: "string" },
        path: { type: "string" },
        branch: { type: "string" },
        message: { type: "string" },
        content: { type: "string" },
        sha: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.commit.create",
    description:
      "Create a multi-file commit on a feature branch via the Git Data API using the hosted GitHub App pool (refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "branch", "message", "files"],
      properties: {
        repo: { type: "string" },
        branch: { type: "string" },
        message: { type: "string" },
        expected_head_sha: { type: "string" },
        files: {
          type: "array",
          minItems: 1,
          maxItems: 25,
          items: {
            type: "object",
            required: ["path"],
            properties: {
              path: { type: "string" },
              content: { type: "string" },
              delete: { type: "boolean" },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.branch.delete",
    description:
      "Delete a feature branch through the hosted GitHub App pool (refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "branch"],
      properties: {
        repo: { type: "string" },
        branch: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.workflow.dispatch",
    description:
      "Dispatch any repository GitHub Actions workflow by filename through the hosted GitHub App pool (idempotency_key required).",
    scope: "fleet:test",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "workflow_id", "ref"],
      properties: {
        repo: { type: "string" },
        workflow_id: { type: "string" },
        ref: { type: "string" },
        inputs: { type: "object", additionalProperties: { type: "string" } },
        poll_for_run_ms: { type: "integer", minimum: 0, maximum: 15000 },
        poll_interval_ms: { type: "integer", minimum: 50, maximum: 5000 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.pulls.comments.list",
    description: "List pull request review comments (paginated, read-only mirror fallback on GitHub outage).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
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
    name: "fleet.repo.pulls.reviews.list",
    description: "List pull request reviews (paginated, read-only mirror fallback on GitHub outage).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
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
    name: "fleet.repo.checks.list",
    description: "List check runs and combined commit statuses for a commit ref/SHA.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "ref"],
      properties: {
        repo: { type: "string" },
        ref: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.issues.comments.list",
    description: "List comments on an issue or pull request (paginated, ETag-cached).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.issues.graph",
    description: "Get issue parent, sub-issues, blocked-by, and blocking dependency graph.",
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
    name: "fleet.queue.claim",
    description:
      "Claim a task from the durable Fleet D1 queue for an authorized repository (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        worker: { type: "string" },
        lane: { type: "string" },
        queue: { type: "string" },
        task_id: { type: "integer", minimum: 1 },
        filter: { type: "string" },
        lease_seconds: { type: "integer", minimum: 30, maximum: 86400 },
        count: { type: "integer", minimum: 1, maximum: 5 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.status",
    description: "Get queue health summary or single task status from the durable Fleet D1 queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string" },
        queue: { type: "string" },
        task_id: { type: "integer", minimum: 1 },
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
    description: `Dispatch a typed test profile (${Object.keys(TEST_PROFILES).join(", ")}) or allowlisted workflow (${ALLOWLISTED_WORKFLOWS.join(", ")}). Returns real run_id/job_ids/head_sha or run_pending=true. idempotency_key required.`,
    scope: "fleet:test",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "ref"],
      properties: {
        repo: { type: "string" },
        profile: { type: "string", enum: Object.keys(TEST_PROFILES) },
        workflow_id: { type: "string", enum: [...ALLOWLISTED_WORKFLOWS] },
        ref: { type: "string" },
        inputs: { type: "object", additionalProperties: { type: "string" } },
        poll_for_run_ms: { type: "integer", minimum: 0, maximum: 15000 },
        poll_interval_ms: { type: "integer", minimum: 50, maximum: 5000 },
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
    name: "fleet.test.artifacts.list",
    description: "List workflow run CI artifact metadata (no download tokens or raw URLs).",
    scope: "fleet:test",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "run_id"],
      properties: {
        repo: { type: "string" },
        run_id: { type: "integer", minimum: 1 },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
        limit: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.issue.create",
    description: "Create a GitHub issue through the hosted credential pool (idempotency_key required).",
    scope: "fleet:issue:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "title"],
      properties: {
        repo: { type: "string" },
        title: { type: "string" },
        body: { type: "string" },
        labels: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.issue.update",
    description: "Update a GitHub issue with optional expected_state guard (idempotency_key required).",
    scope: "fleet:issue:write",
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
        state_reason: { type: "string", enum: ["completed", "not_planned", "reopened"] },
        labels: { type: "array", items: { type: "string" } },
        expected_state: { type: "string", enum: ["open", "closed"] },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.issue.comment",
    description: "Post a comment on a GitHub issue (idempotency_key required).",
    scope: "fleet:issue:write",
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
    name: "fleet.pr.review",
    description: "Submit a pull request review guarded by expected_head_sha (idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number", "expected_head_sha", "event"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        expected_head_sha: { type: "string" },
        event: { type: "string", enum: ["APPROVE", "REQUEST_CHANGES", "COMMENT"] },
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

export type McpResultStatus = "ok" | "degraded" | "not_found" | "conflict" | "error";

export interface McpIdentity {
  leg: string;
  kind: "github_app" | "personal" | "service" | "mirror" | "none";
  app_slug?: string;
  installation_id?: number | null;
  actor: string;
}

export interface McpPermission {
  caller_scopes: string[];
  required_scope: string;
  repo_authorized: boolean;
  read_only_mode: boolean;
}

export interface McpFreshness {
  source: McpToolEnvelope["source"];
  stale: boolean;
  generated_at: string;
  etag?: string | null;
  age_seconds?: number | null;
  head_sha?: string | null;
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
  identity: McpIdentity;
  permission: McpPermission;
  freshness: McpFreshness;
  result: McpResultStatus;
  data: unknown;
}

function identityFromGitHub(id?: GitHubCredentialIdentity): McpIdentity {
  if (!id) {
    return { leg: "github", kind: "github_app", actor: "github-app" };
  }
  return {
    leg: id.legKey,
    kind: id.kind,
    ...(id.appSlug !== undefined ? { app_slug: id.appSlug } : {}),
    ...(id.installationId !== undefined ? { installation_id: id.installationId } : {}),
    actor: id.actor,
  };
}

function mirrorIdentity(): McpIdentity {
  return { leg: "rehost_mirror", kind: "mirror", actor: "git.security.cab" };
}

function serviceIdentity(caller: EffectiveMcpCaller): McpIdentity {
  return { leg: "queue_d1", kind: "service", actor: caller.agentId };
}

function noneIdentity(): McpIdentity {
  return { leg: "none", kind: "none", actor: "none" };
}

function buildEnvelope(opts: {
  ok: boolean;
  tool: FleetToolDef;
  caller: EffectiveMcpCaller;
  source: McpToolEnvelope["source"];
  stale: boolean;
  generatedAt: string;
  readOnlyMode: boolean;
  rateLimit?: McpToolEnvelope["rate_limit"];
  identity: McpIdentity;
  etag?: string | null;
  ageSeconds?: number | null;
  headSha?: string | null;
  result?: McpResultStatus;
  idempotencyKey?: string;
  idempotentReplay?: boolean;
  data: unknown;
}): McpToolEnvelope {
  const result: McpResultStatus =
    opts.result ?? (opts.ok ? (opts.stale || opts.readOnlyMode ? "degraded" : "ok") : "error");
  return {
    ok: opts.ok,
    tool: opts.tool.name,
    source: opts.source,
    stale: opts.stale,
    generated_at: opts.generatedAt,
    read_only_mode: opts.readOnlyMode,
    rate_limit: opts.rateLimit ?? null,
    ...(opts.idempotencyKey !== undefined ? { idempotency_key: opts.idempotencyKey } : {}),
    ...(opts.idempotentReplay !== undefined ? { idempotent_replay: opts.idempotentReplay } : {}),
    identity: opts.identity,
    permission: {
      caller_scopes: [...opts.caller.scopes],
      required_scope: opts.tool.scope,
      repo_authorized: true,
      read_only_mode: opts.readOnlyMode,
    },
    freshness: {
      source: opts.source,
      stale: opts.stale,
      generated_at: opts.generatedAt,
      ...(opts.etag !== undefined ? { etag: opts.etag } : {}),
      ...(opts.ageSeconds !== undefined ? { age_seconds: opts.ageSeconds } : {}),
      ...(opts.headSha !== undefined ? { head_sha: opts.headSha } : {}),
    },
    result,
    data: opts.data,
  };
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
  if (
    source !== "mirror" ||
    typeof cursor !== "string" ||
    !cursor.trim() ||
    cursor.length > 512 ||
    args["page"] !== undefined
  ) {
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
    if (
      source === "github" ||
      !mirrorCanAnswer ||
      !isGitHubUnavailableError(err) ||
      (err instanceof FailClosed && err.code === "github_not_configured")
    )
      throw err;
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

  if (tool.mutating && argsRaw["source"] === "mirror") {
    throw new FailClosed(400, "invalid_args", "mutating tools cannot execute against the read-only mirror");
  }

  if (tool.mutating && argsRaw["replica_stale"] === true) {
    throw new FailClosed(409, "stale_replica_write_refused", "a stale replica must never authorize a write or merge");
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
      const errEnvelope = buildEnvelope({
        ok: false,
        tool,
        caller,
        source: "unavailable",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        rateLimit: null,
        identity: noneIdentity(),
        result: status === 404 ? "not_found" : status === 409 ? "conflict" : "error",
        idempotencyKey,
        idempotentReplay: false,
        data: { error: code, message },
      });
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

const SECRET_INPUT_KEY_PATTERN = /(token|secret|password|passwd|api[_-]?key|private[_-]?key|credential|auth)/i;
const SHELL_META_PATTERN = /[;&|`$<>()\n\r\0]/;

function validateSafeString(value: string, label: string): string {
  if (SHELL_META_PATTERN.test(value)) {
    throw new FailClosed(400, "invalid_args", `${label} contains disallowed control or shell metacharacters`);
  }
  return value;
}

function validateStringArray(raw: unknown, key: string): string[] | undefined {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || !raw.every((x) => typeof x === "string" && x.trim() !== "")) {
    throw new FailClosed(400, "invalid_args", `args.${key} must be an array of non-empty strings`);
  }
  return (raw as string[]).map((x) => x.trim());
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
      const source = githubAvailable ? "github_live" : replica.available ? "rehost_mirror" : "unavailable";
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source,
        stale: !githubAvailable ? replica.stale : false,
        generatedAt: nowIso,
        readOnlyMode,
        rateLimit: formatRateLimit(rateLimit),
        identity: githubAvailable ? identityFromGitHub() : replica.available ? mirrorIdentity() : noneIdentity(),
        ageSeconds: replica.status?.age_seconds ?? null,
        headSha: replica.status?.head ?? null,
        result: githubAvailable ? "ok" : replica.available ? "degraded" : "degraded",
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
          test_profiles: Object.keys(TEST_PROFILES),
          protected_labels: [...PROTECTED_LABELS],
        },
      });
    }

    case "fleet.repo.branches.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.listBranches(repo!, {
            page,
            perPage: optInt(args, "per_page"),
            limit: optInt(args, "limit"),
          });
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: res.meta.source,
            stale: res.meta.stale,
            generatedAt: res.meta.generatedAt,
            readOnlyMode: false,
            rateLimit: formatRateLimit(res.meta.rateLimit),
            identity: identityFromGitHub(res.meta.identity),
            etag: res.meta.etag,
            data: {
              repo,
              branches: res.items,
              page: res.page,
              per_page: res.perPage,
              has_next: res.hasNext,
            },
          });
        },
        async () => {
          const mirror = await rehost.getRefs(repo!, {
            prefix: "refs/heads/",
            cursor,
            limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 30,
          });
          if (!mirror.available) return null;
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: "rehost_mirror",
            stale: mirror.stale,
            generatedAt: mirror.generated_at ?? nowIso,
            readOnlyMode: true,
            rateLimit: null,
            identity: mirrorIdentity(),
            result: "degraded",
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
          });
        },
        page === undefined || page === 1,
      );
    }

    case "fleet.repo.commits.list": {
      const gh = requireGitHubMcp(deps);
      const res = await gh.listCommits(repo!, {
        sha: typeof args["sha"] === "string" && args["sha"].trim() ? args["sha"].trim() : undefined,
        path: typeof args["path"] === "string" && args["path"].trim() ? args["path"].trim() : undefined,
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: {
          repo,
          commits: res.items,
          page: res.page,
          per_page: res.perPage,
          has_next: res.hasNext,
        },
      });
    }

    case "fleet.repo.commits.get": {
      const gh = requireGitHubMcp(deps);
      const ref = requireNonEmptyString(args, "ref").trim();
      const res = await gh.getCommit(repo!, ref);
      if (!res.data) throw new FailClosed(404, "commit_not_found", `commit ${repo}@${ref} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        headSha: res.data.sha,
        data: res.data,
      });
    }

    case "fleet.repo.file.get": {
      const gh = requireGitHubMcp(deps);
      const path = requireNonEmptyString(args, "path").trim();
      const ref = typeof args["ref"] === "string" && args["ref"].trim() ? args["ref"].trim() : undefined;
      const maxBytes = optInt(args, "max_bytes");
      const res = await gh.getFileContent(repo!, path, {
        ...(ref !== undefined ? { ref } : {}),
        ...(maxBytes !== undefined ? { maxBytes } : {}),
      });
      if (!res.data) throw new FailClosed(404, "file_not_found", `file ${repo}:${path} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: res.data,
      });
    }

    case "fleet.repo.pulls.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      const state = optState(args);
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.listPullRequests(repo!, {
            state,
            page,
            perPage: optInt(args, "per_page"),
            limit: optInt(args, "limit"),
          });
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: res.meta.source,
            stale: res.meta.stale,
            generatedAt: res.meta.generatedAt,
            readOnlyMode: false,
            rateLimit: formatRateLimit(res.meta.rateLimit),
            identity: identityFromGitHub(res.meta.identity),
            etag: res.meta.etag,
            data: {
              repo,
              pulls: res.items,
              page: res.page,
              per_page: res.perPage,
              has_next: res.hasNext,
            },
          });
        },
        async () => {
          const mirror = await rehost.getPulls(repo!, {
            state,
            cursor,
            limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 30,
          });
          if (!mirror.available) return null;
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: "rehost_mirror",
            stale: mirror.stale,
            generatedAt: mirror.generated_at ?? nowIso,
            readOnlyMode: true,
            rateLimit: null,
            identity: mirrorIdentity(),
            result: "degraded",
            data: {
              repo,
              pulls: mirror.pulls,
              page: 1,
              per_page: mirror.pulls.length,
              has_next: mirror.next_cursor !== null,
              next_cursor: mirror.next_cursor,
            },
          });
        },
        page === undefined || page === 1,
      );
    }

    case "fleet.repo.pulls.get": {
      const source = readGitSource(args);
      const number = requirePositiveInt(args, "number");
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.getPullRequest(repo!, number);
          if (!res.data) throw new FailClosed(404, "pr_not_found", `PR ${repo}#${number} not found`);
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: res.meta.source,
            stale: res.meta.stale,
            generatedAt: res.meta.generatedAt,
            readOnlyMode: false,
            rateLimit: formatRateLimit(res.meta.rateLimit),
            identity: identityFromGitHub(res.meta.identity),
            etag: res.meta.etag,
            headSha: res.data.headSha,
            data: res.data,
          });
        },
        async () => {
          const mirror = await rehost.getPull(repo!, number);
          if (!mirror.available || !mirror.pull || mirror.pull.number !== number) return null;
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: "rehost_mirror",
            stale: mirror.stale,
            generatedAt: mirror.generated_at ?? nowIso,
            readOnlyMode: true,
            rateLimit: null,
            identity: mirrorIdentity(),
            headSha: mirror.pull.head_sha,
            result: "degraded",
            data: mirror.pull,
          });
        },
      );
    }

    case "fleet.repo.pulls.diff": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const res = await gh.getPullRequestDiffSummary(repo!, number);
      if (!res.data) throw new FailClosed(404, "pr_not_found", `PR ${repo}#${number} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: res.data,
      });
    }

    case "fleet.repo.pulls.comments.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      const number = requirePositiveInt(args, "number");
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.listPullRequestComments(repo!, number, {
            page,
            perPage: optInt(args, "per_page"),
            limit: optInt(args, "limit"),
          });
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: res.meta.source,
            stale: res.meta.stale,
            generatedAt: res.meta.generatedAt,
            readOnlyMode: false,
            rateLimit: formatRateLimit(res.meta.rateLimit),
            identity: identityFromGitHub(res.meta.identity),
            etag: res.meta.etag,
            data: {
              repo,
              number,
              comments: res.items,
              page: res.page,
              per_page: res.perPage,
              has_next: res.hasNext,
            },
          });
        },
        async () => {
          const mirror = await rehost.getPullComments(repo!, number, {
            kind: "review",
            cursor,
            limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 50,
          });
          if (!mirror.available) return null;
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: "rehost_mirror",
            stale: mirror.stale,
            generatedAt: mirror.generated_at ?? nowIso,
            readOnlyMode: true,
            rateLimit: null,
            identity: mirrorIdentity(),
            result: "degraded",
            data: {
              repo,
              number,
              comments: mirror.comments,
              completeness: mirror.completeness,
              page: 1,
              per_page: mirror.comments.length,
              has_next: mirror.next_cursor !== null,
              next_cursor: mirror.next_cursor,
            },
          });
        },
        page === undefined || page === 1,
      );
    }

    case "fleet.repo.pulls.reviews.list": {
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      const number = requirePositiveInt(args, "number");
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.listPullRequestReviews(repo!, number, {
            page,
            perPage: optInt(args, "per_page"),
            limit: optInt(args, "limit"),
          });
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: res.meta.source,
            stale: res.meta.stale,
            generatedAt: res.meta.generatedAt,
            readOnlyMode: false,
            rateLimit: formatRateLimit(res.meta.rateLimit),
            identity: identityFromGitHub(res.meta.identity),
            etag: res.meta.etag,
            data: {
              repo,
              number,
              reviews: res.items,
              page: res.page,
              per_page: res.perPage,
              has_next: res.hasNext,
            },
          });
        },
        async () => {
          const mirror = await rehost.getPullReviews(repo!, number, {
            cursor,
            limit: optInt(args, "limit") ?? optInt(args, "per_page") ?? 50,
          });
          if (!mirror.available) return null;
          return buildEnvelope({
            ok: true,
            tool,
            caller,
            source: "rehost_mirror",
            stale: mirror.stale,
            generatedAt: mirror.generated_at ?? nowIso,
            readOnlyMode: true,
            rateLimit: null,
            identity: mirrorIdentity(),
            result: "degraded",
            data: {
              repo,
              number,
              reviews: mirror.reviews,
              completeness: mirror.completeness,
              page: 1,
              per_page: mirror.reviews.length,
              has_next: mirror.next_cursor !== null,
              next_cursor: mirror.next_cursor,
            },
          });
        },
        page === undefined || page === 1,
      );
    }

    case "fleet.repo.checks.list": {
      const gh = requireGitHubMcp(deps);
      const ref = requireNonEmptyString(args, "ref").trim();
      const res = await gh.listCheckRuns(repo!, ref, {
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      if (!res.data) throw new FailClosed(404, "checks_not_found", `checks for ${repo}@${ref} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        headSha: /^[0-9a-f]{40}$/i.test(ref) ? ref.toLowerCase() : null,
        data: res.data,
      });
    }

    case "fleet.repo.issues.list": {
      const gh = requireGitHubMcp(deps);
      const res = await gh.listIssues(repo!, {
        state: optState(args),
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: {
          repo,
          issues: res.items,
          page: res.page,
          per_page: res.perPage,
          has_next: res.hasNext,
        },
      });
    }

    case "fleet.repo.issues.get": {
      const number = requirePositiveInt(args, "number");
      if (!Number.isSafeInteger(number)) {
        throw new FailClosed(400, "invalid_args", "args.number must be a safe positive integer");
      }
      if (deps.githubItems) {
        const issue = await deps.githubItems.getItem(repo!, "issue", number);
        if (!issue) throw new FailClosed(404, "issue_not_found", `Issue ${repo}#${number} not found`);
        return buildEnvelope({
          ok: true,
          tool,
          caller,
          source: "github_live",
          stale: false,
          generatedAt: nowIso,
          readOnlyMode: false,
          rateLimit: null,
          identity: identityFromGitHub(),
          data: issue,
        });
      }
      const gh = requireGitHubMcp(deps);
      const res = await gh.getIssue(repo!, number);
      if (!res.data) throw new FailClosed(404, "issue_not_found", `Issue ${repo}#${number} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: res.data,
      });
    }

    case "fleet.repo.issues.comments.list": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const res = await gh.listIssueCommentsMcp(repo!, number, {
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: {
          repo,
          number,
          comments: res.items,
          page: res.page,
          per_page: res.perPage,
          has_next: res.hasNext,
        },
      });
    }

    case "fleet.repo.issues.graph": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const res = await gh.getIssueGraph(repo!, number);
      if (!res.data) throw new FailClosed(404, "issue_not_found", `Issue ${repo}#${number} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: res.data,
      });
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
      return buildEnvelope({
        ok: resp["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: resp,
      });
    }

    case "fleet.queue.claim": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      const worker =
        typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId;
      const lane = typeof args["lane"] === "string" && args["lane"].trim() ? args["lane"].trim() : caller.seat;
      const claimReq: JsonObject = {
        worker,
        lane,
        ...(typeof args["queue"] === "string" && args["queue"].trim() ? { queue: args["queue"].trim() } : {}),
        ...(args["task_id"] !== undefined ? { task_id: requirePositiveInt(args, "task_id") } : {}),
        ...(typeof args["filter"] === "string" && args["filter"].trim() ? { filter: args["filter"].trim() } : {}),
        ...(args["lease_seconds"] !== undefined ? { lease_seconds: requirePositiveInt(args, "lease_seconds") } : {}),
        ...(args["count"] !== undefined ? { count: requirePositiveInt(args, "count") } : {}),
      };
      const resp = await executeQueueVerb(deps.queueStore, "claim", claimReq, env);
      const claimedRows: Record<string, unknown>[] = [];
      if (resp["ok"] === true) {
        if (isRecord(resp["row"])) {
          claimedRows.push(resp["row"]);
        } else if (Array.isArray(resp["rows"])) {
          for (const r of resp["rows"]) {
            if (isRecord(r)) claimedRows.push(r);
          }
        }
      }
      for (const row of claimedRows) {
        const taskRepos = extractTaskRepos(row);
        const unauthorized =
          !taskRepos || taskRepos.length === 0 || !taskRepos.every((r) => r === repo && caller.repos.includes(r));
        if (unauthorized) {
          const id = typeof row["id"] === "number" ? row["id"] : undefined;
          if (id !== undefined) {
            await executeQueueVerb(
              deps.queueStore,
              "release",
              { task_id: id, worker, lane, reason: "mcp_repo_scope_mismatch" },
              env,
            );
          }
          throw new FailClosed(
            403,
            "forbidden_capability",
            `claimed task ${id ?? "unknown"} does not belong to authorized repo ${repo}`,
          );
        }
      }
      let readback: JsonObject | null = null;
      const singleId =
        claimedRows.length === 1 && typeof claimedRows[0]!["id"] === "number"
          ? (claimedRows[0]!["id"] as number)
          : undefined;
      if (singleId !== undefined) {
        readback = await executeQueueVerb(deps.queueStore, "show", { task_id: singleId }, env);
      }
      return buildEnvelope({
        ok: resp["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: {
          ...resp,
          worker,
          lane,
          repo,
          receipt_readback: readback,
        },
      });
    }

    case "fleet.queue.status": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      if (args["task_id"] !== undefined) {
        const taskId = requirePositiveInt(args, "task_id");
        const resp = await executeQueueVerb(deps.queueStore, "show", { task_id: taskId }, env);
        if (resp["ok"] === true) {
          const taskRepos = extractTaskRepos(resp["row"]);
          const allowedRepos = new Set(caller.repos);
          if (!taskRepos || taskRepos.length === 0 || !taskRepos.every((r) => allowedRepos.has(r))) {
            throw new FailClosed(
              403,
              "forbidden_capability",
              `task ${taskId} is missing a repository identity or belongs to an unauthorized repository`,
            );
          }
        }
        return buildEnvelope({
          ok: resp["ok"] === true,
          tool,
          caller,
          source: "queue_d1",
          stale: false,
          generatedAt: nowIso,
          readOnlyMode: false,
          identity: serviceIdentity(caller),
          data: resp,
        });
      }
      const healthReq: JsonObject = {
        ...(typeof args["queue"] === "string" && args["queue"].trim() ? { queue: args["queue"].trim() } : {}),
      };
      const resp = await executeQueueVerb(deps.queueStore, "health", healthReq, env);
      return buildEnvelope({
        ok: resp["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: resp,
      });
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
        return buildEnvelope({
          ok: resp["ok"] === true,
          tool,
          caller,
          source: "queue_d1",
          stale: false,
          generatedAt: nowIso,
          readOnlyMode: false,
          identity: serviceIdentity(caller),
          data: resp,
        });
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
      return buildEnvelope({
        ok: scopedResp["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: scopedResp,
      });
    }

    case "fleet.test.dispatch": {
      const gh = requireGitHubMcp(deps);
      const ref = validateSafeString(requireNonEmptyString(args, "ref").trim(), "args.ref");
      const profileName = typeof args["profile"] === "string" ? args["profile"].trim() : undefined;
      let workflowId: string;
      let profileDef: TestProfileDef | undefined;
      if (profileName !== undefined) {
        if (!profileName || !Object.hasOwn(TEST_PROFILES, profileName)) {
          throw new FailClosed(400, "invalid_test_profile", `unknown test profile: ${profileName}`);
        }
        profileDef = TEST_PROFILES[profileName]!;
        if (!profileDef.allowedRefPattern.test(ref)) {
          throw new FailClosed(
            400,
            "invalid_args",
            `args.ref does not match allowed pattern for profile ${profileName}`,
          );
        }
        if (args["workflow_id"] !== undefined && args["workflow_id"] !== profileDef.workflowId) {
          throw new FailClosed(
            400,
            "invalid_args",
            `args.workflow_id conflicts with profile ${profileName} (${profileDef.workflowId})`,
          );
        }
        workflowId = profileDef.workflowId;
      } else {
        workflowId = requireNonEmptyString(args, "workflow_id").trim();
      }
      let inputs: Record<string, string> | undefined;
      if (args["inputs"] !== undefined) {
        if (!isRecord(args["inputs"])) {
          throw new FailClosed(400, "invalid_args", "args.inputs must be a flat object of strings");
        }
        inputs = {};
        for (const [k, v] of Object.entries(args["inputs"])) {
          if (SECRET_INPUT_KEY_PATTERN.test(k)) {
            throw new FailClosed(400, "forbidden_input", `input key ${k} is not permitted on test dispatch`);
          }
          if (typeof v !== "string") {
            throw new FailClosed(400, "invalid_args", `args.inputs.${k} must be a string`);
          }
          if (profileDef && !profileDef.allowedInputKeys.includes(k)) {
            throw new FailClosed(400, "invalid_args", `input key ${k} is not allowed for profile ${profileName}`);
          }
          inputs[k] = validateSafeString(v, `args.inputs.${k}`);
        }
      }
      const pollForRunMs = optInt(args, "poll_for_run_ms");
      const pollIntervalMs = optInt(args, "poll_interval_ms");
      const result = await gh.dispatchWorkflow(repo!, {
        workflowId,
        ref,
        inputs,
        ...(pollForRunMs !== undefined ? { pollForRunMs } : {}),
        ...(pollIntervalMs !== undefined ? { pollIntervalMs } : {}),
      });
      const runPending = result.matchStatus !== "matched" || result.runId === null;
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(result.identity),
        headSha: result.headSha ?? null,
        data: {
          ...result,
          profile: profileName ?? null,
          run_id: result.runId,
          run_url: result.runUrl,
          job_ids: result.jobIds ?? [],
          head_sha: result.headSha ?? null,
          run_pending: runPending,
        },
      });
    }

    case "fleet.test.status": {
      const gh = requireGitHubMcp(deps);
      const runId = requirePositiveInt(args, "run_id");
      const run = await gh.getWorkflowRun(repo!, runId);
      if (!run) throw new FailClosed(404, "workflow_run_not_found", `workflow run ${repo}#${runId} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: run.headSha,
        data: run,
      });
    }

    case "fleet.test.logs": {
      const gh = requireGitHubMcp(deps);
      const runId = requirePositiveInt(args, "run_id");
      const logs = await gh.getWorkflowRunLogs(repo!, runId);
      if (!logs) throw new FailClosed(404, "workflow_run_not_found", `workflow run ${repo}#${runId} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data: logs,
      });
    }

    case "fleet.test.artifacts.list": {
      const gh = requireGitHubMcp(deps);
      const runId = requirePositiveInt(args, "run_id");
      const res = await gh.listWorkflowRunArtifacts(repo!, runId, {
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
        limit: optInt(args, "limit"),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: res.meta.source,
        stale: res.meta.stale,
        generatedAt: res.meta.generatedAt,
        readOnlyMode: false,
        rateLimit: formatRateLimit(res.meta.rateLimit),
        identity: identityFromGitHub(res.meta.identity),
        etag: res.meta.etag,
        data: {
          repo,
          run_id: runId,
          artifacts: res.items,
          page: res.page,
          per_page: res.perPage,
          has_next: res.hasNext,
        },
      });
    }

    case "fleet.issue.create": {
      const gh = requireGitHubMcp(deps);
      const title = requireNonEmptyString(args, "title");
      const body = typeof args["body"] === "string" ? args["body"] : undefined;
      const labels = validateStringArray(args["labels"], "labels");
      const issue = await gh.createIssue(repo!, { title, body, labels });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(issue.identity),
        data: issue,
      });
    }

    case "fleet.issue.update": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const state = args["state"];
      if (state !== undefined && state !== "open" && state !== "closed") {
        throw new FailClosed(400, "invalid_args", "args.state must be open or closed");
      }
      const stateReason = args["state_reason"];
      if (
        stateReason !== undefined &&
        stateReason !== "completed" &&
        stateReason !== "not_planned" &&
        stateReason !== "reopened"
      ) {
        throw new FailClosed(400, "invalid_args", "args.state_reason must be completed, not_planned, or reopened");
      }
      const expectedState = args["expected_state"];
      if (expectedState !== undefined && expectedState !== "open" && expectedState !== "closed") {
        throw new FailClosed(400, "invalid_args", "args.expected_state must be open or closed");
      }
      if (expectedState !== undefined) {
        const current = await gh.getIssue(repo!, number, { bypassCache: true });
        if (!current.data) throw new FailClosed(404, "issue_not_found", `Issue ${repo}#${number} not found`);
        if (current.data.state !== expectedState) {
          throw new FailClosed(
            409,
            "issue_state_mismatch",
            `Issue ${repo}#${number} state is ${current.data.state}, expected ${expectedState}`,
          );
        }
      }
      const labels = validateStringArray(args["labels"], "labels");
      const issue = await gh.updateIssue(repo!, number, {
        ...(typeof args["title"] === "string" ? { title: args["title"] } : {}),
        ...(typeof args["body"] === "string" ? { body: args["body"] } : {}),
        ...(state !== undefined ? { state } : {}),
        ...(stateReason !== undefined ? { stateReason } : {}),
        ...(labels !== undefined ? { labels } : {}),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(issue.identity),
        data: issue,
      });
    }

    case "fleet.issue.comment": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const body = requireNonEmptyString(args, "body");
      const res = await gh.postIssueCommentMcp(repo!, number, body);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(res.identity),
        data: res,
      });
    }

    case "fleet.repo.branch.create": {
      const gh = requireGitHubMcp(deps);
      const branch = requireNonEmptyString(args, "branch").replace(/^refs\/heads\//, "");
      if (branch === "main" || branch === "master" || branch.includes("..") || branch.startsWith("/")) {
        throw new FailClosed(400, "invalid_args", "branch must be a valid non-default branch name");
      }
      const fromSha = requireNonEmptyString(args, "from_sha");
      const created = await gh.createBranch(repo!, { branch, fromSha });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: created.sha,
        data: created,
      });
    }

    case "fleet.repo.file.put": {
      const gh = requireGitHubMcp(deps);
      const path = requireNonEmptyString(args, "path").replace(/^\/+/, "");
      const branch = requireNonEmptyString(args, "branch").replace(/^refs\/heads\//, "");
      if (branch === "main" || branch === "master" || branch.includes("..") || branch.startsWith("/")) {
        throw new FailClosed(400, "invalid_args", "branch must be a valid non-default branch name");
      }
      const message = requireNonEmptyString(args, "message");
      if (typeof args["content"] !== "string") {
        throw new FailClosed(400, "invalid_args", "args.content must be a string");
      }
      const sha = typeof args["sha"] === "string" && args["sha"].trim() ? args["sha"].trim() : undefined;
      const updated = await gh.putFile(repo!, { path, branch, message, content: args["content"], sha });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: updated.commitSha,
        data: updated,
      });
    }

    case "fleet.repo.commit.create": {
      const gh = requireGitHubMcp(deps);
      const branch = requireNonEmptyString(args, "branch").replace(/^refs\/heads\//, "");
      if (branch === "main" || branch === "master" || branch.includes("..") || branch.startsWith("/")) {
        throw new FailClosed(400, "invalid_args", "branch must be a valid non-default branch name");
      }
      const message = requireNonEmptyString(args, "message");
      const rawFiles = args["files"];
      if (!Array.isArray(rawFiles) || rawFiles.length === 0 || rawFiles.length > 25) {
        throw new FailClosed(400, "invalid_args", "args.files must be an array of 1 to 25 file entries");
      }
      const files: Array<{ path: string; content?: string; delete?: boolean }> = [];
      for (const entry of rawFiles) {
        if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
          throw new FailClosed(400, "invalid_args", "each entry in args.files must be an object");
        }
        const rec = entry as Record<string, unknown>;
        const filePath = typeof rec["path"] === "string" ? rec["path"].trim().replace(/^\/+/, "") : "";
        if (!filePath || filePath.includes("..")) {
          throw new FailClosed(400, "invalid_args", "each file entry must have a valid relative path");
        }
        const del = rec["delete"] === true;
        if (!del && typeof rec["content"] !== "string") {
          throw new FailClosed(400, "invalid_args", `file ${filePath} requires string content unless delete: true`);
        }
        files.push(del ? { path: filePath, delete: true } : { path: filePath, content: rec["content"] as string });
      }
      const expectedHeadSha =
        typeof args["expected_head_sha"] === "string" && args["expected_head_sha"].trim()
          ? args["expected_head_sha"].trim()
          : undefined;
      const created = await gh.createCommit(repo!, { branch, message, files, expectedHeadSha });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: created.commitSha,
        data: created,
      });
    }

    case "fleet.repo.branch.delete": {
      const gh = requireGitHubMcp(deps);
      const branch = requireNonEmptyString(args, "branch").replace(/^refs\/heads\//, "");
      if (branch === "main" || branch === "master" || branch.includes("..") || branch.startsWith("/")) {
        throw new FailClosed(400, "invalid_args", "branch must be a valid non-default branch name");
      }
      const deleted = await gh.deleteBranch(repo!, branch);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data: deleted,
      });
    }

    case "fleet.workflow.dispatch": {
      const gh = requireGitHubMcp(deps);
      const workflowId = requireNonEmptyString(args, "workflow_id");
      const ref = requireNonEmptyString(args, "ref");
      const rawInputs = args["inputs"];
      let inputs: Record<string, string> | undefined;
      if (rawInputs !== undefined) {
        if (!rawInputs || typeof rawInputs !== "object" || Array.isArray(rawInputs)) {
          throw new FailClosed(400, "invalid_args", "args.inputs must be a flat string object");
        }
        inputs = {};
        for (const [k, v] of Object.entries(rawInputs as Record<string, unknown>)) {
          if (typeof v !== "string") {
            throw new FailClosed(400, "invalid_args", `args.inputs.${k} must be a string`);
          }
          inputs[k] = v;
        }
      }
      const pollForRunMs =
        typeof args["poll_for_run_ms"] === "number" && Number.isFinite(args["poll_for_run_ms"])
          ? Math.max(0, Math.min(15000, Math.floor(args["poll_for_run_ms"])))
          : undefined;
      const pollIntervalMs =
        typeof args["poll_interval_ms"] === "number" && Number.isFinite(args["poll_interval_ms"])
          ? Math.max(50, Math.min(5000, Math.floor(args["poll_interval_ms"])))
          : undefined;
      const dispatched = await gh.dispatchWorkflow(
        repo!,
        { workflowId, ref, inputs, pollForRunMs, pollIntervalMs },
        { allowAnyWorkflow: true },
      );
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(dispatched.identity),
        headSha: dispatched.headSha ?? undefined,
        data: dispatched,
      });
    }

    case "fleet.pr.create": {
      const gh = requireGitHubMcp(deps);
      const title = requireNonEmptyString(args, "title");
      const body = typeof args["body"] === "string" ? args["body"] : "";
      const head = requireNonEmptyString(args, "head");
      const base = requireNonEmptyString(args, "base");
      const draft = args["draft"] === true;
      const pr = await gh.createPullRequest(repo!, { title, body, head, base, draft });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: pr.headSha,
        data: pr,
      });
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
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        headSha: pr.headSha,
        data: pr,
      });
    }

    case "fleet.pr.comment": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const body = requireNonEmptyString(args, "body");
      const res = await gh.postPullRequestComment(repo!, number, body);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(res.identity),
        data: res,
      });
    }

    case "fleet.pr.review": {
      const gh = requireGitHubMcp(deps);
      const number = requirePositiveInt(args, "number");
      const expectedHeadSha = requireNonEmptyString(args, "expected_head_sha").trim();
      const event = args["event"];
      if (event !== "APPROVE" && event !== "REQUEST_CHANGES" && event !== "COMMENT") {
        throw new FailClosed(400, "invalid_args", "args.event must be APPROVE, REQUEST_CHANGES, or COMMENT");
      }
      const body = typeof args["body"] === "string" ? args["body"] : undefined;
      const res = await gh.createPullRequestReview(repo!, number, {
        expectedHeadSha,
        event,
        ...(body !== undefined ? { body } : {}),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(res.identity),
        headSha: res.commitId ?? expectedHeadSha,
        data: res,
      });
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
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(res.identity),
        headSha: res.sha ?? expectedHeadSha,
        data: res,
      });
    }

    default:
      throw new FailClosed(403, "forbidden_capability", `unknown tool ${tool.name}`);
  }
}
