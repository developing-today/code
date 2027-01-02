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
  applyUnifiedHunks,
  buildReceivePackRequest,
  parseGitBundle,
  parseInfoRefsAdvertisement,
  parsePatchSeries,
  parseReceivePackResponse,
  validateNonDefaultBranch,
  validatePushRef,
} from "./git-push.ts";
import {
  ALLOWLISTED_WORKFLOWS,
  PROTECTED_LABELS,
  validateRepoName,
  type GitHubCredentialIdentity,
  type GitHubMcpSurface,
  type GitHubRateLimit,
} from "./github.ts";
import { MemoryMcpAuditStore, type McpAuditStore } from "./mcp-audit-store.ts";
import { backfillDepsFrom, backfillRunStoreFrom, runDivergenceReport, runMetadataBackfill } from "./backfill.ts";
import {
  handleDecisionsGetDraft,
  handleDecisionsImport,
  handleDecisionsPutDraft,
  handleDecisionsRetire,
  handleDecisionsSubmit,
} from "./decisions-door.ts";
import { handleFeedPublish } from "./feed-door.ts";
import { ingestionDepsFrom, runIngestionSweep } from "./ingestion.ts";
import { handleMembershipMutation, handleNamespaceOwnershipMutation } from "./membership-door.ts";
import { parseQueryFilter, runMetadataQuery } from "./query.ts";
import { executeQueueVerb, QUEUE_VERBS, type QueueEnv, type QueueVerb } from "./queue.ts";
import type { Json, JsonObject } from "./queue-validate.ts";
import { NO_DEP_PROBE, type QueueStore } from "./queue-store.ts";
import { UnavailableRehostClient, type RehostClient } from "./rehost-client.ts";
import {
  checkedSecretName,
  deleteDynamicOidcGrant,
  DYNAMIC_OIDC_GRANTS_KEY,
  listAllOidcGrantsPayload,
  loadDynamicOidcGrants,
  MAX_SECRET_VALUE_BYTES,
  SECRETS_ROUTE_NAME,
  upsertDynamicOidcGrant,
} from "./secrets-door.ts";
import {
  checkedSessionId,
  getOwnedSession,
  mintSessionId,
  requireOpenSession,
  sessionRecordJson,
  type SessionRecord,
} from "./sessions.ts";
import { importStampVerifyKeys } from "./stamp-sig.ts";
import {
  flowSyncDepsFrom,
  parseFlowSyncRequest,
  parseProjectSyncRequest,
  projectSyncDepsFrom,
  runFlowSync,
  runProjectSync,
} from "./sync.ts";
import {
  FLEET_CANONICAL_SCOPES,
  applyOidcArgDefaults,
  freezeOidcClaims,
  sanitizeAndInjectOidcClaims,
  type FleetCanonicalScope,
  type OidcClaims,
} from "../../../hosted-primitives/src/authz.ts";

export const FLEET_SCOPES = FLEET_CANONICAL_SCOPES;

export type FleetScope = FleetCanonicalScope;

export interface EffectiveMcpCaller {
  agentId: string;
  seat: string;
  bindingId: string;
  scopes: string[];
  repos: string[];
  capabilities: string[];
  oidcIssuer?: string;
  oidcClaims?: OidcClaims;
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
  "fleet.repo.checks.list",
]);

export const FLEET_TOOLS: readonly FleetToolDef[] = [
  {
    name: "fleet.enrollment.status",
    description:
      "Report agent identity, granted scopes/repos, GitHub rate-limit budget, git replica freshness, and read-only mirror mode.",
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
      "Create a multi-file commit (up to 100 files, UTF-8 or base64, executable/symlink modes, optional branch creation and author) via the Git Data API using the hosted GitHub App pool (refuses main/master; idempotency_key required).",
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
        create_branch_from: { type: "string" },
        author: {
          type: "object",
          required: ["name", "email"],
          properties: {
            name: { type: "string" },
            email: { type: "string" },
            date: { type: "string" },
          },
          additionalProperties: false,
        },
        files: {
          type: "array",
          minItems: 1,
          maxItems: 100,
          items: {
            type: "object",
            required: ["path"],
            properties: {
              path: { type: "string" },
              content: { type: "string" },
              delete: { type: "boolean" },
              encoding: { type: "string", enum: ["utf-8", "base64"] },
              mode: { type: "string", enum: ["100644", "100755", "120000"] },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.commits.push",
    description:
      "Push a chain of 1 to 20 commits atomically to a non-default branch (optionally creating the branch from a base ref/SHA) using the hosted GitHub App pool (refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "branch", "commits"],
      properties: {
        repo: { type: "string" },
        branch: { type: "string" },
        create_branch_from: { type: "string" },
        expected_head_sha: { type: "string" },
        commits: {
          type: "array",
          minItems: 1,
          maxItems: 20,
          items: {
            type: "object",
            required: ["message", "files"],
            properties: {
              message: { type: "string" },
              author: {
                type: "object",
                required: ["name", "email"],
                properties: {
                  name: { type: "string" },
                  email: { type: "string" },
                  date: { type: "string" },
                },
                additionalProperties: false,
              },
              files: {
                type: "array",
                minItems: 1,
                maxItems: 100,
                items: {
                  type: "object",
                  required: ["path"],
                  properties: {
                    path: { type: "string" },
                    content: { type: "string" },
                    delete: { type: "boolean" },
                    encoding: { type: "string", enum: ["utf-8", "base64"] },
                    mode: { type: "string", enum: ["100644", "100755", "120000"] },
                  },
                  additionalProperties: false,
                },
              },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.patch.apply",
    description:
      "Apply a unified diff, single `git format-patch` mbox, or multi-patch series onto a non-default branch (tracks file overlays across commits; supports dry_run and create_branch_from; refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "branch"],
      properties: {
        repo: { type: "string" },
        branch: { type: "string" },
        patch: { type: "string" },
        patches: { type: "array", items: { type: "string" }, minItems: 1, maxItems: 20 },
        message: { type: "string" },
        create_branch_from: { type: "string" },
        expected_head_sha: { type: "string" },
        dry_run: { type: "boolean" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.git.push",
    description:
      "Push a base64-encoded `git bundle` (v2/v3) or raw Git packfile + ref updates via Smart HTTP `git-receive-pack` using the hosted GitHub App pool (max 12 MiB decoded; refuses main/master; idempotency_key required).",
    scope: "fleet:pr:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        bundle_base64: { type: "string" },
        target_branch: { type: "string" },
        ref_map: { type: "object", additionalProperties: { type: "string" } },
        pack_base64: { type: "string" },
        updates: {
          type: "array",
          minItems: 1,
          maxItems: 50,
          items: {
            type: "object",
            required: ["ref", "new_sha"],
            properties: {
              ref: { type: "string" },
              old_sha: { type: "string" },
              new_sha: { type: "string" },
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
    description:
      "List check runs and combined commit statuses for a commit ref/SHA (supports source=auto|github|mirror when pull_number is given).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "ref"],
      properties: {
        repo: { type: "string" },
        ref: { type: "string" },
        pull_number: { type: "integer", minimum: 1 },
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
  // --- M1: Replica repos (git.security.cab) ---
  {
    name: "fleet.replica.repos",
    description: "List published read-only replica repositories and freshness status from git.security.cab.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  // --- M1: Secrets metadata-only tools (NEVER return values) ---
  {
    name: "fleet.secrets.list",
    description:
      "List stored secret names and count from the Fleet Secrets Door (metadata only; never returns values).",
    scope: "fleet:secrets:meta",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.secrets.exists",
    description: "Check whether a named secret exists in the Fleet Secrets Door (metadata only; never returns values).",
    scope: "fleet:secrets:meta",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["name"],
      properties: { name: { type: "string", description: "Secret name matching ^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$." } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.secrets.sync",
    description:
      "Write or rotate named secrets in the Fleet Secrets Door (write-only; returns written names only, never echoes values).",
    scope: "fleet:secrets:write",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["entries"],
      properties: {
        entries: {
          type: "array",
          minItems: 1,
          maxItems: 50,
          items: {
            type: "object",
            required: ["name", "value"],
            properties: {
              name: { type: "string" },
              value: { type: "string" },
            },
            additionalProperties: false,
          },
        },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.secrets.sync_status",
    description:
      "Inspect Fleet Secrets Door configuration and stored secret metadata (names/count only; never returns values).",
    scope: "fleet:secrets:meta",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.oidc.grants.list",
    description: "List all static and dynamic GitHub Actions OIDC grants managed by the Fleet Secrets Door.",
    scope: "fleet:oidc:admin",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.oidc.grants.upsert",
    description:
      "Create or update a dynamic GitHub Actions OIDC grant (supports org wildcards owner/*, repo, workflow, ref, events, mode read/write/mcp, secret names, scopes, and mapped MCP tools).",
    scope: "fleet:oidc:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["id", "repo", "workflow", "events", "mode"],
      properties: {
        id: { type: "string" },
        repo: { type: "string" },
        workflow: { type: "string" },
        ref: { type: "string" },
        events: { type: "array", items: { type: "string" }, minItems: 1, maxItems: 16 },
        mode: { type: "string", enum: ["read", "write", "mcp"] },
        names: { type: "array", items: { type: "string" }, maxItems: 64 },
        tools: { type: "array", items: { type: "string" }, maxItems: 64 },
        scopes: { type: "array", items: { type: "string" }, maxItems: 32 },
        description: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.oidc.grants.delete",
    description: "Delete a dynamic GitHub Actions OIDC grant by id.",
    scope: "fleet:oidc:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["id"],
      properties: { id: { type: "string" } },
      additionalProperties: false,
    },
  },
  // --- M1: Fleet Queue & Backlog full parity ---
  {
    name: "fleet.queue.verb",
    description:
      "Execute a Fleet Queue verb against the durable queue store. Safe operational verbs require fleet:queue; admin/repair/cancel/reprioritize verbs require fleet:queue:admin.",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["verb"],
      properties: {
        verb: { type: "string", enum: [...QUEUE_VERBS] },
        payload: { type: "object" },
        repo: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.list",
    description: "List tasks in the durable Fleet Queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        queue: { type: "string" },
        state: { type: "string" },
        limit: { type: "integer", minimum: 1, maximum: 500 },
        rich: { type: "boolean" },
        repo: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.show",
    description: "Show a single Fleet Queue task by task_id.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, repo: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.health",
    description: "Return Fleet Queue health metrics.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { queue: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.timeline",
    description: "Read the event timeline for a Fleet Queue task.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { task_id: { type: "integer", minimum: 1 }, limit: { type: "integer", minimum: 1, maximum: 500 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.meta",
    description: "Read Fleet Queue metadata keys (read-only).",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { op: { type: "string" }, key: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.staleness",
    description: "Compute Fleet Queue staleness report.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { queue: { type: "string" } }, additionalProperties: false },
  },
  {
    name: "fleet.queue.needs_user",
    description: "List Fleet Queue items needing user action.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { queue: { type: "string" } }, additionalProperties: false },
  },
  {
    name: "fleet.queue.signal_count",
    description: "Return signal counts from the Fleet Queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { queue: { type: "string" } }, additionalProperties: false },
  },
  {
    name: "fleet.queue.lane_share_rows",
    description: "Return lane share rows from the Fleet Queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.queue.outbox.list",
    description: "List creation_outbox entries from the Fleet Queue (read-only).",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { state: { type: "string" }, limit: { type: "integer", minimum: 1, maximum: 500 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.outbox.metrics",
    description: "Return creation_outbox metrics from the Fleet Queue (read-only).",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.queue.note.list",
    description: "List notes attached to a Fleet Queue task.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.note.add",
    description: "Add a note to a Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id", "body"],
      properties: { task_id: { type: "integer", minimum: 1 }, body: { type: "string" }, author: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.link.list",
    description: "List links attached to a Fleet Queue task.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.link.add",
    description: "Add a link to a Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id", "url"],
      properties: { task_id: { type: "integer", minimum: 1 }, url: { type: "string" }, label: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.stack.list",
    description: "List merge-intent stack entries in the Fleet Queue.",
    scope: "fleet:queue",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { state: { type: "string" } }, additionalProperties: false },
  },
  {
    name: "fleet.queue.heartbeat",
    description: "Extend a leased Fleet Queue task heartbeat (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: {
        task_id: { type: "integer", minimum: 1 },
        worker: { type: "string" },
        lease_seconds: { type: "integer", minimum: 30, maximum: 86400 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.checkpoint",
    description: "Write a checkpoint on a leased Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id", "message"],
      properties: {
        task_id: { type: "integer", minimum: 1 },
        worker: { type: "string" },
        message: { type: "string" },
        data: { type: "object" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.park",
    description: "Park a Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id", "reason"],
      properties: { task_id: { type: "integer", minimum: 1 }, worker: { type: "string" }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.release",
    description: "Release a leased Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: {
        task_id: { type: "integer", minimum: 1 },
        worker: { type: "string" },
        lane: { type: "string" },
        reason: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.wake",
    description: "Wake a parked Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.block",
    description: "Mark a Fleet Queue task blocked (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: {
        task_id: { type: "integer", minimum: 1 },
        reason: { type: "string" },
        blocked_by: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.unblock",
    description: "Unblock a Fleet Queue task (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.fail",
    description: "Mark a Fleet Queue task failed (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, worker: { type: "string" }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.complete",
    description: "Mark a Fleet Queue task complete (idempotency_key required).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, worker: { type: "string" }, result: { type: "object" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.cancel",
    description: "Cancel a Fleet Queue task (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.revive",
    description: "Revive a failed/cancelled Fleet Queue task (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id"],
      properties: { task_id: { type: "integer", minimum: 1 }, reason: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.reprioritize",
    description: "Change a Fleet Queue task priority (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["task_id", "priority"],
      properties: {
        task_id: { type: "integer", minimum: 1 },
        priority: { type: "integer" },
        reason: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.queue.repair",
    description: "Run Fleet Queue repair verb (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { payload: { type: "object" } }, additionalProperties: false },
  },
  {
    name: "fleet.queue.lane",
    description: "Inspect or update Fleet Queue lane state (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: { type: "object", properties: { payload: { type: "object" } }, additionalProperties: false },
  },
  // --- M1: Auxiliary hosted doors ---
  {
    name: "fleet.decisions.sets.list",
    description: "List decision sets from the Fleet Decisions Door.",
    scope: "fleet:decisions",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.decisions.sets.get",
    description: "Get a single decision set by set_id from the Fleet Decisions Door.",
    scope: "fleet:decisions",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["set_id"],
      properties: { set_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.decisions.drafts.list",
    description: "List decision drafts from the Fleet Decisions Door.",
    scope: "fleet:decisions",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.decisions.feed",
    description: "List decision events feed from the Fleet Decisions Door.",
    scope: "fleet:decisions",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { set_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.feed.get",
    description: "Fetch the latest hosted Fleet feed snapshot.",
    scope: "fleet:feed",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.feed.health",
    description: "Check hosted Fleet feed health and freshness.",
    scope: "fleet:feed",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.feed.ainventory_sources",
    description: "List Google Drive workbook sources indexed in fleet-config D1.",
    scope: "fleet:feed",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.query",
    description: "Run a structured metadata query against the Fleet Metadata store.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string" },
        lane: { type: "string" },
        kind: { type: "string", enum: ["issue", "pr"] },
        direct_parent: { type: "string" },
        session_id: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sessions.resolve",
    description: "Resolve a Fleet session record owned by the authenticated caller.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["session_id"],
      properties: { session_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.bridge.agents",
    description: "List registered agents from the Fleet message bridge.",
    scope: "fleet:bridge",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.bridge.messages",
    description: "Read messages from the Fleet message bridge log.",
    scope: "fleet:bridge",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        limit: { type: "integer", minimum: 1, maximum: 200 },
        order: { type: "string", enum: ["newest", "oldest"] },
        to: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.bridge.send",
    description: "Send a message via the Fleet message bridge (idempotency_key required).",
    scope: "fleet:bridge",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["to", "body"],
      properties: {
        to: { type: "array", items: { type: "string" }, minItems: 1 },
        body: { type: "string" },
        kind: { type: "string", enum: ["message", "command"] },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.kv.pipeline",
    description: "Execute a scoped Hrana pipeline request against the Fleet KV primary store.",
    scope: "fleet:kv",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["requests"],
      properties: { requests: { type: "array", minItems: 1, maxItems: 50 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sync.queue_github",
    description: "Run a hosted Fleet queue-github flow sync (requires fleet:queue:admin; idempotency_key required).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["payload"],
      properties: { payload: { type: "object" } },
      additionalProperties: false,
    },
  },
  // --- Full HTTP API parity: decisions, feed, sessions, sync, kv, ingestion ---
  {
    name: "fleet.decisions.sets.create",
    description: "Create or refresh a decision set via the Fleet Decisions Door (mirrors POST /v1/decisions/sets).",
    scope: "fleet:decisions",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["payload"],
      properties: { payload: { type: "object" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.decisions.import",
    description:
      "Import a decision set record or chunked part via the Fleet Decisions Door (mirrors POST /v1/decisions/import).",
    scope: "fleet:decisions",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["payload"],
      properties: { payload: { type: "object" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.decisions.draft.get",
    description: "Fetch a decision set draft by set_id (mirrors GET /v1/decisions/sets/:setId/draft).",
    scope: "fleet:decisions",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["set_id"],
      properties: { set_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.decisions.draft.put",
    description: "Save a decision set draft by set_id (mirrors PUT /v1/decisions/sets/:setId/draft).",
    scope: "fleet:decisions",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["set_id", "draft"],
      properties: {
        set_id: { type: "string" },
        draft: { type: "object" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.decisions.sets.retire",
    description: "Retire a decision set by set_id (mirrors POST /v1/decisions/sets/:setId/retire).",
    scope: "fleet:decisions",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["set_id"],
      properties: { set_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.feed.publish",
    description: "Publish a hosted Fleet feed snapshot (mirrors POST /v1/feed).",
    scope: "fleet:feed",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["payload"],
      properties: { payload: { type: "object" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sessions.open",
    description: "Open a hosted Fleet session record owned by the authenticated caller (mirrors POST /v1/sessions).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: {
        lane: { type: "string" },
        model: { type: "string" },
        lane_start_issues: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sessions.resume",
    description:
      "Resume an open hosted Fleet session owned by the authenticated caller (mirrors POST /v1/sessions/resume).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["session_id"],
      properties: { session_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sessions.close",
    description:
      "Close an open hosted Fleet session owned by the authenticated caller (mirrors POST /v1/sessions/close).",
    scope: "fleet:queue",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["session_id"],
      properties: { session_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.sync.project",
    description: "Run a hosted Fleet project-reconcile sync (mirrors POST /v1/sync/project).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["payload"],
      properties: { payload: { type: "object" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.kv.memberships",
    description: "Append a KV tenancy membership mutation (mirrors POST /v1/kv/memberships).",
    scope: "fleet:kv",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["operation", "mutation_id", "binding_id", "group_id", "expected_revision"],
      properties: {
        operation: { type: "string", enum: ["add", "remove"] },
        mutation_id: { type: "string" },
        binding_id: { type: "string" },
        group_id: { type: "string" },
        expected_revision: { type: "integer", minimum: 0 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.kv.namespace_owners",
    description: "Append a KV namespace ownership mutation (mirrors POST /v1/kv/namespace-owners).",
    scope: "fleet:kv",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["operation", "mutation_id", "registry", "namespace", "owner_binding_id", "expected_revision"],
      properties: {
        operation: { type: "string", enum: ["assign", "revoke"] },
        mutation_id: { type: "string" },
        registry: { type: "string" },
        namespace: { type: "string" },
        owner_binding_id: { type: "string" },
        expected_revision: { type: "integer", minimum: 0 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.ingestion.sweep",
    description:
      "Run an ingestion sweep across configured or requested repositories (mirrors POST /v1/ingestion/sweep).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { repos: { type: "array", items: { type: "string" } } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.ingestion.backfill",
    description:
      "Run a metadata backfill across configured or requested repositories (mirrors POST /v1/ingestion/backfill).",
    scope: "fleet:queue:admin",
    mutating: true,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { repos: { type: "array", items: { type: "string" } } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.ingestion.backfill.runs",
    description: "List recorded metadata backfill runs (mirrors GET /v1/ingestion/backfill/runs).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.ingestion.divergence",
    description:
      "Run a metadata divergence report across configured or requested repositories (mirrors POST /v1/ingestion/divergence).",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      properties: { repos: { type: "array", items: { type: "string" } } },
      additionalProperties: false,
    },
  },
  // --- M1: GitHub / Git gaps ---
  {
    name: "fleet.repo.metadata",
    description: "Fetch repository metadata (default branch, visibility, topics, permissions) from GitHub.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: { repo: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.labels.list",
    description: "List labels defined on a repository.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.issue.labels.update",
    description: `Add or remove labels on a GitHub issue/PR (refuses removing protected labels ${PROTECTED_LABELS.join(", ")} without fleet:github:admin; idempotency_key required).`,
    scope: "fleet:issue:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        add: { type: "array", items: { type: "string" } },
        remove: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.milestones.list",
    description: "List milestones on a repository.",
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
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.milestones.create",
    description: "Create a repository milestone (requires fleet:github:admin; idempotency_key required).",
    scope: "fleet:github:admin",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "title"],
      properties: {
        repo: { type: "string" },
        title: { type: "string" },
        description: { type: "string" },
        state: { type: "string", enum: ["open", "closed"] },
        due_on: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.assignees.list",
    description: "List available assignees on a repository.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.issue.assignees.set",
    description: "Set assignees on a GitHub issue/PR (idempotency_key required).",
    scope: "fleet:issue:write",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "number", "assignees"],
      properties: {
        repo: { type: "string" },
        number: { type: "integer", minimum: 1 },
        assignees: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.releases.list",
    description: "List releases for a repository.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.tags.list",
    description: "List Git tags for a repository.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.compare",
    description: "Compare two commits/refs in a repository.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "base", "head"],
      properties: { repo: { type: "string" }, base: { type: "string" }, head: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.repo.tree",
    description: "List the Git tree of a repository at a ref.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "ref"],
      properties: { repo: { type: "string" }, ref: { type: "string" }, recursive: { type: "boolean" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.github.search",
    description: "Search GitHub issues/PRs or code.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: {
      type: "object",
      required: ["kind", "query"],
      properties: {
        kind: { type: "string", enum: ["issues", "code"] },
        query: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.actions.workflows.list",
    description: "List GitHub Actions workflows in a repository.",
    scope: "fleet:test",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.actions.runs.list",
    description: "List GitHub Actions workflow runs in a repository.",
    scope: "fleet:test",
    mutating: false,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: {
        repo: { type: "string" },
        workflow_id: { type: "string" },
        branch: { type: "string" },
        status: { type: "string" },
        page: { type: "integer", minimum: 1 },
        per_page: { type: "integer", minimum: 1, maximum: 100 },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.actions.runs.rerun",
    description: "Rerun a GitHub Actions workflow run (idempotency_key required).",
    scope: "fleet:test",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "run_id"],
      properties: { repo: { type: "string" }, run_id: { type: "integer", minimum: 1 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.actions.runs.cancel",
    description: "Cancel a GitHub Actions workflow run (idempotency_key required).",
    scope: "fleet:test",
    mutating: true,
    requiresRepo: true,
    inputSchema: {
      type: "object",
      required: ["repo", "run_id"],
      properties: { repo: { type: "string" }, run_id: { type: "integer", minimum: 1 } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.github.rate_limit",
    description: "Return full GitHub App pool rate-limit status across core, search, and graphql resources.",
    scope: "fleet:read",
    mutating: false,
    requiresRepo: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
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

const SECRET_META_TOOL_ALLOWLIST = new Set([
  "fleet.secrets.list",
  "fleet.secrets.exists",
  "fleet.secrets.sync_status",
  "fleet.secrets.sync",
]);
const LABEL_WRITE_TOOL_ALLOWLIST = new Set(["fleet.issue.labels.update"]);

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
  if (SECRET_META_TOOL_ALLOWLIST.has(trimmed) || LABEL_WRITE_TOOL_ALLOWLIST.has(trimmed)) {
    return false;
  }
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

function assertQueueTaskReposAllowed(taskId: number, row: unknown, allowedRepos: readonly string[]): void {
  const taskRepos = extractTaskRepos(row);
  if (!taskRepos || taskRepos.length === 0 || !taskRepos.every((repo) => allowedRepos.includes(repo))) {
    throw new FailClosed(
      403,
      "forbidden_capability",
      `task ${taskId} is missing a repository identity or belongs to an unauthorized repository`,
    );
  }
}

function projectVisibleQueueRows(
  rows: unknown[],
  options: {
    allowedRepos: ReadonlySet<string>;
    exactRepo?: string;
    rich: boolean;
  },
): Json[] {
  const visibleRows: Json[] = [];
  for (const row of rows) {
    if (!isRecord(row)) continue;
    const taskRepos = extractTaskRepos(row);
    if (!taskRepos || !taskRepos.every((repo) => options.allowedRepos.has(repo))) continue;
    if (options.exactRepo && !taskRepos.every((repo) => repo === options.exactRepo)) continue;
    if (options.rich) visibleRows.push(row as Json);
    else {
      const baseRow: JsonObject = {};
      for (const key of QUEUE_READBACK_BASE_KEYS) {
        baseRow[key] = (row[key] ?? null) as Json;
      }
      visibleRows.push(baseRow);
    }
  }
  return visibleRows;
}

async function executeScopedQueueList(
  store: QueueStore,
  env: QueueEnv,
  request: JsonObject,
  options: {
    allowedRepos: ReadonlySet<string>;
    exactRepo?: string;
    requestedLimit: number;
    rich: boolean;
  },
): Promise<JsonObject> {
  let offset = 0;
  let visibleTotal = 0;
  const visibleRows: Json[] = [];
  let lastResponse: JsonObject = { ok: true, rows: [] };

  while (true) {
    const response = await executeQueueVerb(store, "list", { ...request, rich: true, limit: 500, offset }, env);
    if (response["ok"] !== true || !Array.isArray(response["rows"])) {
      return response["ok"] === true ? { ok: true, rows: [], total: 0, truncated: false } : response;
    }
    lastResponse = response;
    const pageRows = projectVisibleQueueRows(response["rows"], options);
    visibleTotal += pageRows.length;
    if (visibleRows.length < options.requestedLimit) {
      visibleRows.push(...pageRows.slice(0, options.requestedLimit - visibleRows.length));
    }

    const rawPageLength = response["rows"].length;
    if (rawPageLength === 0 || response["truncated"] !== true) break;
    offset += rawPageLength;
  }

  return {
    ...lastResponse,
    rows: visibleRows,
    total: visibleTotal,
    truncated: visibleTotal > options.requestedLimit,
  };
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

  let oidcIssuer: string | undefined;
  let oidcClaims: OidcClaims | undefined;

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
    if (ctx.kind === "service") {
      if (typeof bodyCaller["oidc_issuer"] === "string" && bodyCaller["oidc_issuer"].trim()) {
        oidcIssuer = bodyCaller["oidc_issuer"].trim();
      }
      const rawClaims = bodyCaller["oidc_claims"];
      if (rawClaims !== undefined) {
        if (!isRecord(rawClaims)) {
          throw new FailClosed(400, "invalid_caller", "caller.oidc_claims must be a JSON object");
        }
        oidcClaims = freezeOidcClaims(rawClaims);
      }
    }
  }

  let base: McpServicePolicy | null = null;
  let defaultAgentId = ctx.serviceLabel ?? ctx.sessionId ?? ctx.bindingId;
  let defaultSeat = ctx.serviceLabel ?? ctx.lane ?? ctx.kind;

  if (ctx.kind === "service") {
    const policy = ctx.serviceLabel ? (config.mcpServicePolicies.get(ctx.serviceLabel) ?? null) : null;
    if (policy) {
      base = policy;
      if (ctx.serviceLabel === "mcpx-broker") {
        // #36394 + P1-5 (#36064): the deployed policy ceiling predates the
        // host/pool/agent and fleet parity tool surfaces, so consent-granted
        // scopes (checked by mcpx before this call) would be intersected away
        // here. Union the host/pool/agent and fleet parity scopes and capability
        // prefixes into the ceiling; mcpx's per-token scope+capability gate
        // remains the grant check.
        base = {
          scopes: [
            ...new Set([
              ...policy.scopes,
              "hosts:read",
              "hosts:write",
              "hosts:exec",
              "hosts:admin",
              "pools:read",
              "pools:write",
              "agents:read",
              "agents:run",
              "fleet:dispatch",
              "fleet:orgs",
              "fleet:deploy",
              "fleet:cert",
              "fleet:remote",
            ]),
          ],
          repos: policy.repos,
          capabilities: [
            ...new Set([
              ...policy.capabilities,
              "host.*",
              "pool.*",
              "agent.*",
              "fleet.dispatch.*",
              "fleet.dispatch_test.*",
              "fleet.orgs.*",
              "fleet.deploy.*",
              "fleet.cert.*",
              "fleet.agent.*",
              "fleet.remote.*",
            ]),
          ],
        };
      }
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

  // Extended host/pool/agent scopes are canonical mcpx scopes but not in
  // FLEET_CANONICAL_SCOPES; filtering them out here made consent-granted
  // host.exec unreachable (#36394).
  const EXTENDED_SCOPES = [
    "hosts:read",
    "hosts:write",
    "hosts:exec",
    "hosts:admin",
    "pools:read",
    "pools:write",
    "agents:read",
    "agents:run",
  ];
  scopes = scopes.filter((s) => (FLEET_SCOPES as readonly string[]).includes(s) || EXTENDED_SCOPES.includes(s));

  return {
    agentId: requested.agentId || defaultAgentId,
    seat: requested.seat || defaultSeat,
    bindingId: ctx.bindingId,
    scopes,
    repos,
    capabilities,
    ...(oidcIssuer ? { oidcIssuer } : {}),
    ...(oidcClaims ? { oidcClaims } : {}),
  };
}

export function isRepoAllowed(repo: string, allowedRepos: readonly string[]): boolean {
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
  source:
    | "github_live"
    | "github_cache"
    | "rehost_mirror"
    | "queue_d1"
    | "secrets_meta"
    | "decisions"
    | "feed"
    | "bridge"
    | "kv"
    | "metadata"
    | "unavailable";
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

interface CommitFileInput {
  path: string;
  content?: string;
  delete?: boolean;
  encoding?: "utf-8" | "base64";
  mode?: "100644" | "100755" | "120000";
}

function parseCommitFilesArg(rawFiles: unknown, maxFiles: number): CommitFileInput[] {
  if (!Array.isArray(rawFiles) || rawFiles.length === 0 || rawFiles.length > maxFiles) {
    throw new FailClosed(400, "invalid_args", `args.files must be an array of 1 to ${maxFiles} file entries`);
  }
  const files: CommitFileInput[] = [];
  for (const entry of rawFiles) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
      throw new FailClosed(400, "invalid_args", "each entry in args.files must be an object");
    }
    const rec = entry as Record<string, unknown>;
    const filePath = typeof rec["path"] === "string" ? rec["path"].trim().replace(/^\/+/, "") : "";
    if (!filePath || filePath.includes("..") || filePath.includes("\0")) {
      throw new FailClosed(400, "invalid_args", "each file entry must have a valid relative path");
    }
    const rawMode = rec["mode"];
    let mode: CommitFileInput["mode"] | undefined;
    if (rawMode !== undefined) {
      if (rawMode !== "100644" && rawMode !== "100755" && rawMode !== "120000") {
        throw new FailClosed(400, "invalid_args", `file ${filePath} mode must be 100644, 100755, or 120000`);
      }
      mode = rawMode;
    }
    const del = rec["delete"] === true;
    if (del) {
      files.push({ path: filePath, delete: true, ...(mode ? { mode } : {}) });
      continue;
    }
    if (typeof rec["content"] !== "string") {
      throw new FailClosed(400, "invalid_args", `file ${filePath} requires string content unless delete: true`);
    }
    const rawEncoding = rec["encoding"];
    let encoding: CommitFileInput["encoding"] | undefined;
    if (rawEncoding !== undefined) {
      if (rawEncoding !== "utf-8" && rawEncoding !== "base64") {
        throw new FailClosed(400, "invalid_args", `file ${filePath} encoding must be utf-8 or base64`);
      }
      encoding = rawEncoding;
    }
    files.push({
      path: filePath,
      content: rec["content"] as string,
      ...(encoding ? { encoding } : {}),
      ...(mode ? { mode } : {}),
    });
  }
  return files;
}

function parseCommitAuthorArg(raw: unknown): { name: string; email: string; date?: string } | undefined {
  if (raw === undefined) return undefined;
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new FailClosed(400, "invalid_args", "args.author must be an object with name and email");
  }
  const rec = raw as Record<string, unknown>;
  const name = typeof rec["name"] === "string" ? rec["name"].trim() : "";
  const email = typeof rec["email"] === "string" ? rec["email"].trim() : "";
  if (!name || !email) {
    throw new FailClosed(400, "invalid_args", "args.author requires non-empty name and email");
  }
  const date = typeof rec["date"] === "string" && rec["date"].trim() ? rec["date"].trim() : undefined;
  return { name, email, ...(date ? { date } : {}) };
}

function decodeBase64Strict(b64: string, maxBytes: number, fieldName: string): Uint8Array {
  const cleaned = b64.replace(/\s+/g, "");
  if (!cleaned) {
    throw new FailClosed(400, "invalid_args", `${fieldName} must be non-empty base64`);
  }
  // Rough upper bound check before decoding
  const approxBytes = Math.floor((cleaned.length * 3) / 4);
  if (approxBytes > maxBytes + 3) {
    throw new FailClosed(413, "payload_too_large", `${fieldName} exceeds maximum decoded size of ${maxBytes} bytes`);
  }
  let binary: string;
  try {
    binary = atob(cleaned);
  } catch {
    throw new FailClosed(400, "invalid_args", `${fieldName} is not valid base64`);
  }
  if (binary.length > maxBytes) {
    throw new FailClosed(413, "payload_too_large", `${fieldName} exceeds maximum decoded size of ${maxBytes} bytes`);
  }
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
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

  const rawArgsInput = rawBody["args"] ?? {};
  if (!isRecord(rawArgsInput)) {
    throw new FailClosed(400, "invalid_args", "args must be a JSON object");
  }

  const sanitized = sanitizeAndInjectOidcClaims(rawArgsInput, caller.oidcClaims);
  if (!sanitized.ok) {
    throw new FailClosed(403, sanitized.error, sanitized.message);
  }
  const toolProps = isRecord(tool.inputSchema["properties"]) ? tool.inputSchema["properties"] : undefined;
  const allowedOidcDefaults = (["repo", "ref", "workflow", "actor"] as const).filter((k) =>
    k === "repo" ? tool.requiresRepo : toolProps !== undefined && Object.hasOwn(toolProps, k),
  );
  const argsRaw = applyOidcArgDefaults(sanitized.args, sanitized.oidcClaims, allowedOidcDefaults);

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

async function decodeDoorResponse(res: Response): Promise<unknown> {
  const text = await res.text();
  let parsed: unknown = null;
  if (text.length > 0) {
    try {
      parsed = JSON.parse(text);
    } catch {
      throw new FailClosed(502, "malformed_response", "delegated door handler returned non-JSON body");
    }
  }
  if (!res.ok) {
    const rec = isRecord(parsed) ? parsed : {};
    const code = typeof rec["error"] === "string" ? rec["error"] : `http_${res.status}`;
    const msg =
      typeof rec["message"] === "string"
        ? rec["message"]
        : typeof rec["detail"] === "string"
          ? rec["detail"]
          : `door returned HTTP ${res.status}`;
    throw new FailClosed(res.status, code, msg);
  }
  return parsed;
}

function syntheticAdminCaller(caller: EffectiveMcpCaller): CallerContext {
  return {
    kind: "service",
    bindingId: caller.bindingId,
    roles: ["kv-admin"],
    serviceRoutes: ["kv", "kv-admin", "decisions", "feed"],
  };
}

function resolveIngestionScope(deps: AuthDeps, caller: EffectiveMcpCaller, args: Record<string, unknown>): string[] {
  const rawRepos = args["repos"];
  let repos: string[] | undefined;
  if (rawRepos !== undefined) {
    if (!Array.isArray(rawRepos) || !rawRepos.every((r) => typeof r === "string")) {
      throw new FailClosed(400, "invalid_args", "args.repos must be an array of owner/name strings");
    }
    repos = rawRepos.map((r) => {
      const trimmed = r.trim();
      validateRepoName(trimmed);
      return trimmed;
    });
  }
  const scope = repos ?? deps.config.ingestionRepos;
  if (scope.length === 0) {
    throw new FailClosed(
      503,
      "ingestion_not_configured",
      "no repo scope: the request names no repos and this deployment configures none (INGESTION_REPOS); failing closed",
    );
  }
  if (caller.repos.length > 0) {
    for (const r of scope) {
      if (!caller.repos.includes(r)) {
        throw new FailClosed(403, "forbidden_capability", `repo ${r} is outside caller allowlist`);
      }
    }
  }
  return scope;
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
      const source = readGitSource(args);
      const cursor = readMirrorCursor(args, source);
      const page = optInt(args, "page");
      const ref = requireNonEmptyString(args, "ref").trim();
      const pullNumber = optInt(args, "pull_number");
      return gitReadWithSource(
        source,
        async () => {
          const gh = requireGitHubMcp(deps);
          const res = await gh.listCheckRuns(repo!, ref, {
            page,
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
        },
        async () => {
          if (pullNumber === undefined) return null;
          const mirror = await rehost.getPullChecks(repo!, pullNumber, {
            headSha: /^[0-9a-f]{7,40}$/i.test(ref) ? ref : undefined,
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
            headSha: mirror.head_sha,
            result: "degraded",
            data: {
              repo,
              ref,
              pull_number: pullNumber,
              head_sha: mirror.head_sha,
              requested_head_sha: mirror.requested_head_sha,
              head_sha_mismatch: mirror.head_sha_mismatch,
              completeness: mirror.completeness,
              checks: mirror.checks,
              page: 1,
              per_page: mirror.checks.length,
              has_next: mirror.next_cursor !== null,
              next_cursor: mirror.next_cursor,
            },
          });
        },
        page === undefined || page === 1,
      );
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
          assertQueueTaskReposAllowed(taskId, resp["row"], caller.repos);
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
          assertQueueTaskReposAllowed(taskId, resp["row"], caller.repos);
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
      const listReq: JsonObject = {
        ...(typeof args["queue"] === "string" ? { queue: args["queue"] } : {}),
        ...(typeof args["state"] === "string" ? { state: args["state"] } : {}),
        rich: true,
      };
      const scopedResp = await executeScopedQueueList(deps.queueStore, env, listReq, {
        allowedRepos,
        ...(repo ? { exactRepo: repo } : {}),
        requestedLimit,
        rich: wantRich,
      });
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
      const branch = validateNonDefaultBranch(requireNonEmptyString(args, "branch"));
      const message = requireNonEmptyString(args, "message");
      const files = parseCommitFilesArg(args["files"], 100);
      const expectedHeadSha =
        typeof args["expected_head_sha"] === "string" && args["expected_head_sha"].trim()
          ? args["expected_head_sha"].trim()
          : undefined;
      const createBranchFrom =
        typeof args["create_branch_from"] === "string" && args["create_branch_from"].trim()
          ? args["create_branch_from"].trim()
          : undefined;
      const author = parseCommitAuthorArg(args["author"]);
      const created = await gh.createCommit(repo!, {
        branch,
        message,
        files,
        expectedHeadSha,
        createBranchFrom,
        author,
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
        headSha: created.commitSha,
        data: created,
      });
    }

    case "fleet.repo.commits.push": {
      const gh = requireGitHubMcp(deps);
      if (!gh.pushCommits) {
        throw new FailClosed(501, "not_supported", "GitHub surface does not support multi-commit push");
      }
      const branch = validateNonDefaultBranch(requireNonEmptyString(args, "branch"));
      const rawCommits = args["commits"];
      if (!Array.isArray(rawCommits) || rawCommits.length === 0 || rawCommits.length > 20) {
        throw new FailClosed(400, "invalid_args", "args.commits must be an array of 1 to 20 commit objects");
      }
      const commits: Array<{
        message: string;
        files: CommitFileInput[];
        author?: { name: string; email: string; date?: string };
      }> = [];
      for (const entry of rawCommits) {
        if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
          throw new FailClosed(400, "invalid_args", "each entry in args.commits must be an object");
        }
        const rec = entry as Record<string, unknown>;
        const message = typeof rec["message"] === "string" ? rec["message"].trim() : "";
        if (!message) {
          throw new FailClosed(400, "invalid_args", "each commit requires a non-empty message");
        }
        const files = parseCommitFilesArg(rec["files"], 100);
        const author = parseCommitAuthorArg(rec["author"]);
        commits.push({ message, files, ...(author ? { author } : {}) });
      }
      const expectedHeadSha =
        typeof args["expected_head_sha"] === "string" && args["expected_head_sha"].trim()
          ? args["expected_head_sha"].trim()
          : undefined;
      const createBranchFrom =
        typeof args["create_branch_from"] === "string" && args["create_branch_from"].trim()
          ? args["create_branch_from"].trim()
          : undefined;
      const pushed = await gh.pushCommits(repo!, {
        branch,
        commits,
        createBranchFrom,
        expectedHeadSha,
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
        headSha: pushed.headSha,
        data: pushed,
      });
    }

    case "fleet.repo.patch.apply": {
      const gh = requireGitHubMcp(deps);
      const branch = validateNonDefaultBranch(requireNonEmptyString(args, "branch"));
      const patch = typeof args["patch"] === "string" ? args["patch"] : undefined;
      const patches = Array.isArray(args["patches"])
        ? (args["patches"].filter((p): p is string => typeof p === "string") as string[])
        : undefined;
      if (args["patches"] !== undefined && (!Array.isArray(args["patches"]) || args["patches"].length === 0)) {
        throw new FailClosed(400, "invalid_args", "args.patches must be a non-empty array of strings");
      }
      const defaultMessage = typeof args["message"] === "string" ? args["message"] : undefined;
      const createBranchFrom =
        typeof args["create_branch_from"] === "string" && args["create_branch_from"].trim()
          ? args["create_branch_from"].trim()
          : undefined;
      const expectedHeadSha =
        typeof args["expected_head_sha"] === "string" && args["expected_head_sha"].trim()
          ? args["expected_head_sha"].trim()
          : undefined;
      const dryRun = args["dry_run"] === true;

      const parsedCommits = parsePatchSeries({ patch, patches, defaultMessage });
      if (parsedCommits.length > 20) {
        throw new FailClosed(400, "invalid_args", "patch series exceeds maximum of 20 commits");
      }

      // Overlay tracks file contents across sequential commits in the patch series
      // so commit N+1 applies cleanly onto commit N's outputs.
      const overlay = new Map<string, string | null>();
      const baseRef = createBranchFrom ?? branch;
      const readBaseFile = async (filePath: string): Promise<string | null> => {
        if (overlay.has(filePath)) return overlay.get(filePath)!;
        const fetched = await gh.getFileContent(repo!, filePath, { ref: baseRef });
        if (!fetched.data) {
          overlay.set(filePath, null);
          return null;
        }
        overlay.set(filePath, fetched.data.content);
        return fetched.data.content;
      };

      const preparedCommits: Array<{
        message: string;
        files: CommitFileInput[];
        author?: { name: string; email: string; date?: string };
      }> = [];
      const summary: Array<{ message: string; files: Array<{ path: string; op: string }> }> = [];

      for (const pc of parsedCommits) {
        const commitFiles: CommitFileInput[] = [];
        const fileSummary: Array<{ path: string; op: string }> = [];
        for (const fp of pc.files) {
          if (fp.op === "create") {
            const newPath = fp.newPath!;
            const content = applyUnifiedHunks("", fp.hunks, newPath);
            overlay.set(newPath, content);
            commitFiles.push({
              path: newPath,
              content,
              encoding: "utf-8",
              ...(fp.mode ? { mode: fp.mode } : {}),
            });
            fileSummary.push({ path: newPath, op: "create" });
          } else if (fp.op === "delete") {
            const oldPath = fp.oldPath!;
            const existing = await readBaseFile(oldPath);
            if (existing === null) {
              throw new FailClosed(409, "patch_apply_failed", `cannot delete missing file ${oldPath}`);
            }
            overlay.set(oldPath, null);
            commitFiles.push({ path: oldPath, delete: true });
            fileSummary.push({ path: oldPath, op: "delete" });
          } else if (fp.op === "rename") {
            const oldPath = fp.oldPath!;
            const newPath = fp.newPath!;
            const existing = await readBaseFile(oldPath);
            if (existing === null) {
              throw new FailClosed(409, "patch_apply_failed", `cannot rename missing file ${oldPath}`);
            }
            const nextContent = fp.hunks.length > 0 ? applyUnifiedHunks(existing, fp.hunks, oldPath) : existing;
            overlay.set(oldPath, null);
            overlay.set(newPath, nextContent);
            commitFiles.push({ path: oldPath, delete: true });
            commitFiles.push({
              path: newPath,
              content: nextContent,
              encoding: "utf-8",
              ...(fp.mode ? { mode: fp.mode } : {}),
            });
            fileSummary.push({ path: `${oldPath} -> ${newPath}`, op: "rename" });
          } else {
            const filePath = fp.newPath!;
            const existing = await readBaseFile(filePath);
            if (existing === null) {
              throw new FailClosed(409, "patch_apply_failed", `cannot modify missing file ${filePath}`);
            }
            const nextContent = applyUnifiedHunks(existing, fp.hunks, filePath);
            overlay.set(filePath, nextContent);
            commitFiles.push({
              path: filePath,
              content: nextContent,
              encoding: "utf-8",
              ...(fp.mode ? { mode: fp.mode } : {}),
            });
            fileSummary.push({ path: filePath, op: "modify" });
          }
        }
        preparedCommits.push({
          message: pc.message,
          files: commitFiles,
          ...(pc.author ? { author: pc.author } : {}),
        });
        summary.push({ message: pc.message, files: fileSummary });
      }

      if (dryRun) {
        return buildEnvelope({
          ok: true,
          tool,
          caller,
          source: "github_live",
          stale: false,
          generatedAt: nowIso,
          readOnlyMode: true,
          identity: identityFromGitHub(),
          data: {
            dry_run: true,
            branch,
            commit_count: preparedCommits.length,
            commits: summary,
          },
        });
      }

      if (!gh.pushCommits) {
        throw new FailClosed(501, "not_supported", "GitHub surface does not support multi-commit push");
      }
      const pushed = await gh.pushCommits(repo!, {
        branch,
        commits: preparedCommits,
        createBranchFrom,
        expectedHeadSha,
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
        headSha: pushed.headSha,
        data: {
          dry_run: false,
          ...pushed,
          summary,
        },
      });
    }

    case "fleet.repo.git.push": {
      const gh = requireGitHubMcp(deps);
      if (!gh.proxyGitSmartHttp) {
        throw new FailClosed(501, "not_supported", "GitHub surface does not support Smart HTTP git push");
      }
      const MAX_PACK_BYTES = 12 * 1024 * 1024;
      const bundleB64 = typeof args["bundle_base64"] === "string" ? args["bundle_base64"].trim() : "";
      const packB64 = typeof args["pack_base64"] === "string" ? args["pack_base64"].trim() : "";
      if (Boolean(bundleB64) === Boolean(packB64)) {
        throw new FailClosed(400, "invalid_args", "provide exactly one of bundle_base64 or pack_base64");
      }

      let packBytes: Uint8Array;
      let rawUpdates: Array<{ ref: string; old_sha?: string; new_sha: string }>;

      if (bundleB64) {
        const bundleBytes = decodeBase64Strict(bundleB64, MAX_PACK_BYTES, "bundle_base64");
        const bundle = parseGitBundle(bundleBytes);
        packBytes = bundle.packBytes;

        const targetBranch =
          typeof args["target_branch"] === "string" && args["target_branch"].trim()
            ? validateNonDefaultBranch(args["target_branch"])
            : undefined;
        const refMap =
          args["ref_map"] && typeof args["ref_map"] === "object" && !Array.isArray(args["ref_map"])
            ? (args["ref_map"] as Record<string, unknown>)
            : undefined;

        if (targetBranch && bundle.refs.length !== 1) {
          throw new FailClosed(400, "invalid_args", "target_branch can only be used with a single-ref bundle");
        }
        if (bundle.refs.length === 0) {
          throw new FailClosed(400, "invalid_args", "git bundle contains no refs to push");
        }

        rawUpdates = bundle.refs.map((br) => {
          let destRef = br.ref;
          if (targetBranch) {
            destRef = `refs/heads/${targetBranch}`;
          } else if (refMap && typeof refMap[br.ref] === "string") {
            destRef = (refMap[br.ref] as string).trim();
          }
          return { ref: validatePushRef(destRef), new_sha: br.sha };
        });
      } else {
        packBytes = decodeBase64Strict(packB64, MAX_PACK_BYTES, "pack_base64");
        const updatesArg = args["updates"];
        if (!Array.isArray(updatesArg) || updatesArg.length === 0 || updatesArg.length > 50) {
          throw new FailClosed(
            400,
            "invalid_args",
            "args.updates must be an array of 1 to 50 ref updates when using pack_base64",
          );
        }
        rawUpdates = updatesArg.map((u) => {
          if (!u || typeof u !== "object" || Array.isArray(u)) {
            throw new FailClosed(400, "invalid_args", "each entry in args.updates must be an object");
          }
          const rec = u as Record<string, unknown>;
          const ref = validatePushRef(typeof rec["ref"] === "string" ? rec["ref"] : "");
          const newSha = typeof rec["new_sha"] === "string" ? rec["new_sha"].trim().toLowerCase() : "";
          if (!/^[0-9a-f]{40}$/.test(newSha)) {
            throw new FailClosed(400, "invalid_args", `invalid new_sha for ${ref}`);
          }
          const oldSha =
            typeof rec["old_sha"] === "string" && rec["old_sha"].trim()
              ? rec["old_sha"].trim().toLowerCase()
              : undefined;
          if (oldSha !== undefined && !/^[0-9a-f]{40}$/.test(oldSha)) {
            throw new FailClosed(400, "invalid_args", `invalid old_sha for ${ref}`);
          }
          return { ref, ...(oldSha ? { old_sha: oldSha } : {}), new_sha: newSha };
        });
      }

      // Fetch remote ref advertisement when any update omits old_sha.
      let remoteRefs: Map<string, string> | null = null;
      if (rawUpdates.some((u) => !u.old_sha)) {
        const adv = await gh.proxyGitSmartHttp(repo!, {
          service: "git-receive-pack",
          endpoint: "info/refs",
          method: "GET",
          accept: "application/x-git-receive-pack-advertisement",
        });
        if (adv.status !== 200) {
          throw new FailClosed(502, "github_git_http_failed", `info/refs failed (HTTP ${adv.status})`);
        }
        remoteRefs = parseInfoRefsAdvertisement(adv.body);
      }

      const resolvedUpdates = rawUpdates.map((u) => ({
        ref: u.ref,
        oldSha: u.old_sha ?? remoteRefs?.get(u.ref) ?? "0".repeat(40),
        newSha: u.new_sha,
      }));

      const pktBody = buildReceivePackRequest(resolvedUpdates, packBytes);
      const pushRes = await gh.proxyGitSmartHttp(repo!, {
        service: "git-receive-pack",
        endpoint: "git-receive-pack",
        method: "POST",
        body: pktBody,
        contentType: "application/x-git-receive-pack-request",
        accept: "application/x-git-receive-pack-result",
      });
      if (pushRes.status !== 200) {
        throw new FailClosed(502, "github_git_http_failed", `git-receive-pack failed (HTTP ${pushRes.status})`);
      }

      const parsed = parseReceivePackResponse(pushRes.body);
      const failedRefs = parsed.refs.filter((r) => !r.ok);
      if (!parsed.unpackOk || failedRefs.length > 0) {
        const detail = !parsed.unpackOk
          ? `unpack failed: ${parsed.unpackStatus}`
          : `rejected refs: ${failedRefs.map((r) => `${r.ref} (${r.reason ?? "rejected"})`).join(", ")}`;
        throw new FailClosed(409, "git_push_rejected", detail);
      }

      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(pushRes.identity),
        headSha: resolvedUpdates[0]?.newSha,
        data: {
          unpack: parsed.unpackStatus,
          updates: resolvedUpdates,
          refs: parsed.refs,
        },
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

    // --- M1: Replica repos ---
    case "fleet.replica.repos": {
      const repos = await rehost.getRepos();
      return buildEnvelope({
        ok: repos.available,
        tool,
        caller,
        source: repos.available ? "rehost_mirror" : "unavailable",
        stale: repos.stale,
        generatedAt: nowIso,
        readOnlyMode: true,
        rateLimit: null,
        identity: repos.available ? mirrorIdentity() : noneIdentity(),
        result: repos.available ? (repos.stale ? "degraded" : "ok") : "degraded",
        data: repos,
      });
    }

    // --- M1: Secrets metadata-only (NEVER return values) ---
    case "fleet.secrets.list": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const names = await deps.secretsStore.listNames();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: { names, count: names.length },
      });
    }

    case "fleet.secrets.exists": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const name = checkedSecretName(args["name"]);
      const exists = (await deps.secretsStore.get(name)) !== null;
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: { name, exists },
      });
    }

    case "fleet.secrets.sync": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const rawEntries = args["entries"];
      if (!Array.isArray(rawEntries) || rawEntries.length === 0 || rawEntries.length > 50) {
        throw new FailClosed(400, "invalid_args", "args.entries must be an array of 1 to 50 {name, value} entries");
      }
      const encoder = new TextEncoder();
      const validated: Array<{ name: string; value: string }> = [];
      for (const entry of rawEntries) {
        if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
          throw new FailClosed(400, "invalid_args", "each entry must be an object with name and value");
        }
        const rec = entry as Record<string, unknown>;
        const name = checkedSecretName(rec["name"]);
        if (typeof rec["value"] !== "string" || rec["value"].length === 0) {
          throw new FailClosed(400, "invalid_args", `entry ${name} requires a non-empty string value`);
        }
        if (encoder.encode(rec["value"]).byteLength > MAX_SECRET_VALUE_BYTES) {
          throw new FailClosed(
            400,
            "invalid_args",
            `entry ${name} exceeds MAX_SECRET_VALUE_BYTES (${MAX_SECRET_VALUE_BYTES})`,
          );
        }
        validated.push({ name, value: rec["value"] });
      }
      const written: string[] = [];
      for (const { name, value } of validated) {
        await deps.secretsStore.put(name, value);
        written.push(name);
      }
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { written, count: written.length },
      });
    }

    case "fleet.secrets.sync_status": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const allNames = await deps.secretsStore.listNames();
      const dynamicOidcGrantsPresent = (await deps.secretsStore.get(DYNAMIC_OIDC_GRANTS_KEY)) !== null;
      const names = allNames.filter((n) => n !== DYNAMIC_OIDC_GRANTS_KEY).sort();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: {
          route: SECRETS_ROUTE_NAME,
          configured: true,
          secret_count: names.length,
          names,
          dynamic_oidc_grants_present: dynamicOidcGrantsPresent,
          checked_at: nowIso,
        },
      });
    }

    case "fleet.oidc.grants.list": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const dynamic = await loadDynamicOidcGrants(deps.secretsStore);
      const { static_read, static_write } = listAllOidcGrantsPayload(dynamic);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: { static_read, static_write, dynamic, count: dynamic.length },
      });
    }

    case "fleet.oidc.grants.upsert": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const grant = await upsertDynamicOidcGrant(deps.secretsStore, args);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { grant },
      });
    }

    case "fleet.oidc.grants.delete": {
      if (!deps.secretsStore) {
        throw new FailClosed(
          503,
          "secrets_store_not_configured",
          "this deployment has no secrets store wired; failing closed",
        );
      }
      const id = requireNonEmptyString(args, "id");
      const deleted = await deleteDynamicOidcGrant(deps.secretsStore, id);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "secrets_meta",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { id, deleted },
      });
    }

    // --- M1: Fleet Queue & Backlog full parity ---
    case "fleet.queue.verb": {
      const rawVerb = requireNonEmptyString(args, "verb").trim();
      if (!(QUEUE_VERBS as readonly string[]).includes(rawVerb)) {
        throw new FailClosed(400, "invalid_args", `unknown queue verb: ${rawVerb}`);
      }
      const verb = rawVerb as QueueVerb;
      if (QUEUE_ADMIN_VERBS.has(verb) && !caller.scopes.includes("fleet:queue:admin")) {
        throw new FailClosed(403, "forbidden_capability", `queue verb ${verb} requires scope fleet:queue:admin`);
      }
      const payload = isRecord(args["payload"]) ? (args["payload"] as JsonObject) : ({} as JsonObject);
      if (payload["task_id"] !== undefined) {
        if (!deps.queueStore) {
          throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
        }
        const taskId = requirePositiveInt(payload, "task_id");
        const env: QueueEnv = {
          nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
          depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
          bindingId: caller.bindingId,
        };
        const task = await executeQueueVerb(deps.queueStore, "show", { task_id: taskId }, env);
        if (task["ok"] !== true) {
          throw new FailClosed(404, "queue_task_not_found", `task ${taskId} was not found`);
        }
        assertQueueTaskReposAllowed(taskId, task["row"], caller.repos);
      }
      return runQueueTool(deps, caller, tool, verb, payload, nowIso);
    }

    case "fleet.queue.list": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const requestedLimit =
        typeof args["limit"] === "number" && Number.isInteger(args["limit"])
          ? Math.max(1, Math.min(500, args["limit"]))
          : 20;
      const exactRepo = typeof args["repo"] === "string" ? args["repo"].trim() : "";
      const listReq: JsonObject = {
        ...(typeof args["queue"] === "string" ? { queue: args["queue"] } : {}),
        ...(typeof args["state"] === "string" ? { state: args["state"] } : {}),
      };
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      const scopedResponse = await executeScopedQueueList(deps.queueStore, env, listReq, {
        allowedRepos: new Set(caller.repos),
        ...(exactRepo ? { exactRepo } : {}),
        requestedLimit,
        rich: args["rich"] === true,
      });
      return buildEnvelope({
        ok: scopedResponse["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: scopedResponse,
      });
    }
    case "fleet.queue.show": {
      if (!deps.queueStore) {
        throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
      }
      const taskId = requirePositiveInt(args, "task_id");
      const env: QueueEnv = {
        nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
        depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
        bindingId: caller.bindingId,
      };
      const resp = await executeQueueVerb(deps.queueStore, "show", { task_id: taskId }, env);
      if (resp["ok"] === true) {
        assertQueueTaskReposAllowed(taskId, resp["row"], caller.repos);
      }
      return buildEnvelope({
        ok: resp["ok"] === true,
        tool,
        caller,
        source: "queue_d1",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: resp,
      });
    }
    case "fleet.queue.health":
      return runQueueTool(
        deps,
        caller,
        tool,
        "health",
        typeof args["queue"] === "string" ? { queue: args["queue"] } : {},
        nowIso,
      );
    case "fleet.queue.timeline": {
      const payload: JsonObject = {
        ...(args["task_id"] !== undefined ? { task_id: requirePositiveInt(args, "task_id") } : {}),
        ...(args["limit"] !== undefined ? { limit: requirePositiveInt(args, "limit") } : {}),
      };
      return runQueueTool(deps, caller, tool, "timeline", payload, nowIso);
    }
    case "fleet.queue.meta": {
      const payload: JsonObject = {
        ...(typeof args["op"] === "string" ? { op: args["op"] } : {}),
        ...(typeof args["key"] === "string" ? { key: args["key"] } : {}),
      };
      return runQueueTool(deps, caller, tool, "meta", payload, nowIso);
    }
    case "fleet.queue.staleness":
      return runQueueTool(
        deps,
        caller,
        tool,
        "staleness",
        typeof args["queue"] === "string" ? { queue: args["queue"] } : {},
        nowIso,
      );
    case "fleet.queue.needs_user":
      return runQueueTool(
        deps,
        caller,
        tool,
        "needs-user",
        typeof args["queue"] === "string" ? { queue: args["queue"] } : {},
        nowIso,
      );
    case "fleet.queue.signal_count":
      return runQueueTool(
        deps,
        caller,
        tool,
        "signal-count",
        typeof args["queue"] === "string" ? { queue: args["queue"] } : {},
        nowIso,
      );
    case "fleet.queue.lane_share_rows":
      return runQueueTool(deps, caller, tool, "lane-share-rows", {}, nowIso);
    case "fleet.queue.outbox.list": {
      const payload: JsonObject = {
        ...(typeof args["state"] === "string" ? { state: args["state"] } : {}),
        ...(args["limit"] !== undefined ? { limit: requirePositiveInt(args, "limit") } : {}),
      };
      return runQueueTool(deps, caller, tool, "outbox-list", payload, nowIso);
    }
    case "fleet.queue.outbox.metrics":
      return runQueueTool(deps, caller, tool, "outbox-metrics", {}, nowIso);
    case "fleet.queue.note.list":
      return runQueueTool(deps, caller, tool, "note-list", { task_id: requirePositiveInt(args, "task_id") }, nowIso);
    case "fleet.queue.note.add":
      return runQueueTool(
        deps,
        caller,
        tool,
        "note-add",
        {
          task_id: requirePositiveInt(args, "task_id"),
          body: requireNonEmptyString(args, "body"),
          ...(typeof args["author"] === "string" ? { author: args["author"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.link.list":
      return runQueueTool(deps, caller, tool, "link-list", { task_id: requirePositiveInt(args, "task_id") }, nowIso);
    case "fleet.queue.link.add":
      return runQueueTool(
        deps,
        caller,
        tool,
        "link-add",
        {
          task_id: requirePositiveInt(args, "task_id"),
          url: requireNonEmptyString(args, "url"),
          ...(typeof args["label"] === "string" ? { label: args["label"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.stack.list":
      return runQueueTool(
        deps,
        caller,
        tool,
        "stack-list",
        typeof args["state"] === "string" ? { state: args["state"] } : {},
        nowIso,
      );
    case "fleet.queue.heartbeat":
      return runQueueTool(
        deps,
        caller,
        tool,
        "heartbeat",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          ...(args["lease_seconds"] !== undefined ? { lease_seconds: requirePositiveInt(args, "lease_seconds") } : {}),
        },
        nowIso,
      );
    case "fleet.queue.checkpoint":
      return runQueueTool(
        deps,
        caller,
        tool,
        "checkpoint",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          message: requireNonEmptyString(args, "message"),
          ...(isRecord(args["data"]) ? { data: args["data"] as JsonObject } : {}),
        },
        nowIso,
      );
    case "fleet.queue.park":
      return runQueueTool(
        deps,
        caller,
        tool,
        "park",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          reason: requireNonEmptyString(args, "reason"),
        },
        nowIso,
      );
    case "fleet.queue.release":
      return runQueueTool(
        deps,
        caller,
        tool,
        "release",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          ...(typeof args["lane"] === "string" ? { lane: args["lane"] } : {}),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.wake":
      return runQueueTool(
        deps,
        caller,
        tool,
        "wake",
        {
          task_id: requirePositiveInt(args, "task_id"),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.block":
      return runQueueTool(
        deps,
        caller,
        tool,
        "block",
        {
          task_id: requirePositiveInt(args, "task_id"),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
          ...(Array.isArray(args["blocked_by"])
            ? { blocked_by: validateStringArray(args["blocked_by"], "blocked_by") as Json }
            : {}),
        },
        nowIso,
      );
    case "fleet.queue.unblock":
      return runQueueTool(
        deps,
        caller,
        tool,
        "unblock",
        {
          task_id: requirePositiveInt(args, "task_id"),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.fail":
      return runQueueTool(
        deps,
        caller,
        tool,
        "fail",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.complete":
      return runQueueTool(
        deps,
        caller,
        tool,
        "complete",
        {
          task_id: requirePositiveInt(args, "task_id"),
          worker: typeof args["worker"] === "string" && args["worker"].trim() ? args["worker"].trim() : caller.agentId,
          ...(isRecord(args["result"]) ? { result: args["result"] as JsonObject } : {}),
        },
        nowIso,
      );
    case "fleet.queue.cancel":
      return runQueueTool(
        deps,
        caller,
        tool,
        "cancel",
        {
          task_id: requirePositiveInt(args, "task_id"),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.revive":
      return runQueueTool(
        deps,
        caller,
        tool,
        "revive",
        {
          task_id: requirePositiveInt(args, "task_id"),
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    case "fleet.queue.reprioritize": {
      const priority = args["priority"];
      if (typeof priority !== "number" || !Number.isInteger(priority)) {
        throw new FailClosed(400, "invalid_args", "args.priority must be an integer");
      }
      return runQueueTool(
        deps,
        caller,
        tool,
        "reprioritize",
        {
          task_id: requirePositiveInt(args, "task_id"),
          priority,
          ...(typeof args["reason"] === "string" ? { reason: args["reason"] } : {}),
        },
        nowIso,
      );
    }
    case "fleet.queue.repair":
      return runQueueTool(
        deps,
        caller,
        tool,
        "repair",
        isRecord(args["payload"]) ? (args["payload"] as JsonObject) : ({} as JsonObject),
        nowIso,
      );
    case "fleet.queue.lane":
      return runQueueTool(
        deps,
        caller,
        tool,
        "lane",
        isRecord(args["payload"]) ? (args["payload"] as JsonObject) : ({} as JsonObject),
        nowIso,
      );

    // --- M1: Auxiliary hosted doors ---
    case "fleet.decisions.sets.list": {
      if (!deps.decisionsStore) {
        throw new FailClosed(503, "decisions_store_not_configured", "decisions store is not configured");
      }
      const sets = await deps.decisionsStore.listSets();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { sets, count: sets.length },
      });
    }
    case "fleet.decisions.sets.get": {
      if (!deps.decisionsStore) {
        throw new FailClosed(503, "decisions_store_not_configured", "decisions store is not configured");
      }
      const setId = requireNonEmptyString(args, "set_id").trim();
      const set = await deps.decisionsStore.getSet(setId);
      if (!set) throw new FailClosed(404, "decision_set_not_found", `decision set ${setId} not found`);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: set,
      });
    }
    case "fleet.decisions.drafts.list": {
      if (!deps.decisionsStore) {
        throw new FailClosed(503, "decisions_store_not_configured", "decisions store is not configured");
      }
      const drafts = await deps.decisionsStore.listDrafts();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { drafts, count: drafts.length },
      });
    }
    case "fleet.decisions.feed": {
      if (!deps.decisionsStore) {
        throw new FailClosed(503, "decisions_store_not_configured", "decisions store is not configured");
      }
      const setId = typeof args["set_id"] === "string" && args["set_id"].trim() ? args["set_id"].trim() : undefined;
      const events = await deps.decisionsStore.listEvents(setId);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { events, count: events.length },
      });
    }
    case "fleet.feed.get": {
      if (!deps.feedStore) {
        throw new FailClosed(503, "feed_store_not_configured", "feed store is not configured");
      }
      const feed = await deps.feedStore.get();
      return buildEnvelope({
        ok: feed !== null,
        tool,
        caller,
        source: "feed",
        stale: feed === null,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        result: feed ? "ok" : "not_found",
        data: feed ?? { available: false },
      });
    }
    case "fleet.feed.health": {
      if (!deps.feedStore) {
        throw new FailClosed(503, "feed_store_not_configured", "feed store is not configured");
      }
      const feed = await deps.feedStore.get();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "feed",
        stale: feed === null,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: {
          available: feed !== null,
          published_at: feed ? ((feed as unknown as Record<string, unknown>)["publishedAt"] ?? null) : null,
        },
      });
    }
    case "fleet.feed.ainventory_sources": {
      if (!deps.ainventorySources) {
        throw new FailClosed(
          503,
          "ainventory_source_store_not_configured",
          "the fleet-config D1 read path is unavailable",
        );
      }
      const batches = await deps.ainventorySources.listDriveWorkbooks();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "feed",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: { route: "fleet-config-ainventory-sources", batches },
      });
    }
    case "fleet.query": {
      if (!deps.metadataStore) {
        throw new FailClosed(503, "metadata_store_not_configured", "metadata store is not configured");
      }
      const filter = parseQueryFilter(args);
      const verifyKeys = deps.config.stamp.verifyKeys
        ? await importStampVerifyKeys(deps.config.stamp.verifyKeys)
        : null;
      const result = await runMetadataQuery(
        {
          store: deps.metadataStore,
          githubItems: deps.githubItems,
          verifyKeys,
        },
        caller.bindingId,
        filter,
      );
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: result,
      });
    }
    case "fleet.sessions.resolve": {
      if (!deps.sessions) {
        throw new FailClosed(503, "session_registry_not_configured", "session registry is not configured");
      }
      const sessionId = checkedSessionId(args["session_id"]);
      const rec = await requireOpenSession(deps.sessions, caller.bindingId, sessionId);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: sessionRecordJson(rec),
      });
    }
    case "fleet.bridge.agents": {
      if (!deps.bridge) {
        throw new FailClosed(503, "bridge_not_configured", "bridge surface is not configured");
      }
      const data = await deps.bridge.agents();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "bridge",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.bridge.messages": {
      if (!deps.bridge) {
        throw new FailClosed(503, "bridge_not_configured", "bridge surface is not configured");
      }
      const order = args["order"] === "oldest" ? "asc" : "desc";
      const data = await deps.bridge.messages({
        ...(args["limit"] !== undefined ? { limit: requirePositiveInt(args, "limit") } : {}),
        order,
        ...(typeof args["to"] === "string" ? { to: args["to"] } : {}),
      });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "bridge",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.bridge.send": {
      if (!deps.bridge) {
        throw new FailClosed(503, "bridge_not_configured", "bridge surface is not configured");
      }
      const to = validateStringArray(args["to"], "to");
      if (!to || to.length === 0) throw new FailClosed(400, "invalid_args", "args.to must be a non-empty array");
      const body = requireNonEmptyString(args, "body");
      const kind = args["kind"] === "command" ? "command" : "message";
      const data = await deps.bridge.send({ to, body, kind });
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "bridge",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.kv.pipeline": {
      if (!deps.kvPrimary) {
        throw new FailClosed(503, "kv_primary_not_configured", "KV primary store is not configured");
      }
      if (!Array.isArray(args["requests"]) || args["requests"].length === 0 || args["requests"].length > 50) {
        throw new FailClosed(400, "invalid_args", "args.requests must be an array of 1 to 50 pipeline requests");
      }
      const res = await deps.kvPrimary.pipeline({ requests: args["requests"] });
      return buildEnvelope({
        ok: res.status >= 200 && res.status < 300,
        tool,
        caller,
        source: "kv",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: { status: res.status, body: res.body },
      });
    }
    case "fleet.sync.queue_github": {
      const engine = flowSyncDepsFrom(deps);
      if (!isRecord(args["payload"])) {
        throw new FailClosed(400, "invalid_args", "args.payload must be a JSON object");
      }
      const request = parseFlowSyncRequest(args["payload"]);
      const data = await runFlowSync(engine, caller.bindingId, request);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }

    // --- Full HTTP API parity: decisions, feed, sessions, sync, kv, ingestion ---
    case "fleet.decisions.sets.create": {
      if (!isRecord(args["payload"])) {
        throw new FailClosed(400, "invalid_args", "args.payload must be a JSON object");
      }
      const req = new Request("https://fleet-hosted.internal/v1/decisions/sets", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args["payload"]),
      });
      const data = await decodeDoorResponse(await handleDecisionsSubmit(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.decisions.import": {
      if (!isRecord(args["payload"])) {
        throw new FailClosed(400, "invalid_args", "args.payload must be a JSON object");
      }
      const req = new Request("https://fleet-hosted.internal/v1/decisions/import", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args["payload"]),
      });
      const data = await decodeDoorResponse(await handleDecisionsImport(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.decisions.draft.get": {
      const setId = requireNonEmptyString(args, "set_id");
      const req = new Request(`https://fleet-hosted.internal/v1/decisions/sets/${encodeURIComponent(setId)}/draft`, {
        method: "GET",
      });
      const data = await decodeDoorResponse(await handleDecisionsGetDraft(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.decisions.draft.put": {
      const setId = requireNonEmptyString(args, "set_id");
      if (!isRecord(args["draft"])) {
        throw new FailClosed(400, "invalid_args", "args.draft must be a JSON object");
      }
      const req = new Request(`https://fleet-hosted.internal/v1/decisions/sets/${encodeURIComponent(setId)}/draft`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args["draft"]),
      });
      const data = await decodeDoorResponse(await handleDecisionsPutDraft(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.decisions.sets.retire": {
      const setId = requireNonEmptyString(args, "set_id");
      const req = new Request(`https://fleet-hosted.internal/v1/decisions/sets/${encodeURIComponent(setId)}/retire`, {
        method: "POST",
      });
      const data = await decodeDoorResponse(await handleDecisionsRetire(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "decisions",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.feed.publish": {
      if (!isRecord(args["payload"])) {
        throw new FailClosed(400, "invalid_args", "args.payload must be a JSON object");
      }
      const req = new Request("https://fleet-hosted.internal/v1/feed", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args["payload"]),
      });
      const data = await decodeDoorResponse(await handleFeedPublish(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "feed",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.sessions.open": {
      if (!deps.sessions) {
        throw new FailClosed(503, "session_registry_not_configured", "session registry is not configured");
      }
      const lane = typeof args["lane"] === "string" && args["lane"].trim() ? args["lane"].trim() : null;
      const model = typeof args["model"] === "string" && args["model"].trim() ? args["model"].trim() : null;
      const laneStartIssues = validateStringArray(args["lane_start_issues"], "lane_start_issues") ?? [];
      let sessionId = mintSessionId();
      while ((await deps.sessions.get(sessionId)) !== null) {
        sessionId = mintSessionId();
      }
      const record: SessionRecord = {
        sessionId,
        bindingId: caller.bindingId,
        lane,
        model,
        openedAt: nowIso,
        closedAt: null,
        laneStartIssues,
      };
      await deps.sessions.insert(record);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: sessionRecordJson(record),
      });
    }
    case "fleet.sessions.resume": {
      if (!deps.sessions) {
        throw new FailClosed(503, "session_registry_not_configured", "session registry is not configured");
      }
      const sessionId = checkedSessionId(args["session_id"]);
      const rec = await requireOpenSession(deps.sessions, caller.bindingId, sessionId);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: sessionRecordJson(rec),
      });
    }
    case "fleet.sessions.close": {
      if (!deps.sessions) {
        throw new FailClosed(503, "session_registry_not_configured", "session registry is not configured");
      }
      const sessionId = checkedSessionId(args["session_id"]);
      const rec = await getOwnedSession(deps.sessions, caller.bindingId, sessionId);
      if (rec.closedAt !== null) {
        throw new FailClosed(409, "session_closed", `session ${sessionId} is already closed`);
      }
      const closed = await deps.sessions.markClosed(sessionId, nowIso);
      if (!closed) {
        throw new FailClosed(404, "session_unknown", "session id was not minted by this service for this account");
      }
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data: sessionRecordJson(closed),
      });
    }
    case "fleet.sync.project": {
      const engine = projectSyncDepsFrom(deps);
      if (!isRecord(args["payload"])) {
        throw new FailClosed(400, "invalid_args", "args.payload must be a JSON object");
      }
      const request = parseProjectSyncRequest(args["payload"]);
      const data = await runProjectSync(engine, caller.bindingId, request);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.kv.memberships": {
      const req = new Request("https://fleet-hosted.internal/v1/kv/memberships", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          operation: args["operation"],
          mutation_id: args["mutation_id"],
          binding_id: args["binding_id"],
          group_id: args["group_id"],
          expected_revision: args["expected_revision"],
        }),
      });
      const data = await decodeDoorResponse(await handleMembershipMutation(req, syntheticAdminCaller(caller), deps));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "kv",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.kv.namespace_owners": {
      const req = new Request("https://fleet-hosted.internal/v1/kv/namespace-owners", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          operation: args["operation"],
          mutation_id: args["mutation_id"],
          registry: args["registry"],
          namespace: args["namespace"],
          owner_binding_id: args["owner_binding_id"],
          expected_revision: args["expected_revision"],
        }),
      });
      const data = await decodeDoorResponse(
        await handleNamespaceOwnershipMutation(req, syntheticAdminCaller(caller), deps),
      );
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "kv",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.ingestion.sweep": {
      const scope = resolveIngestionScope(deps, caller, args);
      const data = await runIngestionSweep(ingestionDepsFrom(deps), scope);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.ingestion.backfill": {
      const scope = resolveIngestionScope(deps, caller, args);
      const data = await runMetadataBackfill(backfillDepsFrom(deps), scope);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: serviceIdentity(caller),
        data,
      });
    }
    case "fleet.ingestion.backfill.runs": {
      const runs = await backfillRunStoreFrom(deps).list();
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data: { runs, count: runs.length },
      });
    }
    case "fleet.ingestion.divergence": {
      const scope = resolveIngestionScope(deps, caller, args);
      const data = await runDivergenceReport(ingestionDepsFrom(deps), scope);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "metadata",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: serviceIdentity(caller),
        data,
      });
    }

    // --- M1: GitHub / Git gaps ---
    case "fleet.repo.metadata": {
      const gh = requireGitHubMcp(deps);
      if (!gh.getRepoMetadata) throw new FailClosed(501, "not_implemented", "getRepoMetadata is not supported");
      const res = await gh.getRepoMetadata(repo!);
      if (!res.data) throw new FailClosed(404, "repo_not_found", `repository ${repo} not found`);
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
    case "fleet.repo.labels.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listLabels) throw new FailClosed(501, "not_implemented", "listLabels is not supported");
      const res = await gh.listLabels(repo!, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { repo, labels: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.issue.labels.update": {
      const gh = requireGitHubMcp(deps);
      if (!gh.editIssueLabelsMcp) {
        throw new FailClosed(501, "not_implemented", "editIssueLabelsMcp is not supported");
      }
      const number = requirePositiveInt(args, "number");
      const add = validateStringArray(args["add"], "add") ?? [];
      const remove = validateStringArray(args["remove"], "remove") ?? [];
      const lowerProtected = new Set(PROTECTED_LABELS.map((l) => l.trim().toLowerCase()));
      const protectedRemoved = remove.filter((l) => lowerProtected.has(l.trim().toLowerCase()));
      if (protectedRemoved.length > 0 && !caller.scopes.includes("fleet:github:admin")) {
        throw new FailClosed(
          403,
          "protected_label_refused",
          `removing protected labels (${protectedRemoved.join(", ")}) requires fleet:github:admin`,
        );
      }
      const data = await gh.editIssueLabelsMcp(repo!, number, add, remove);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data,
      });
    }
    case "fleet.repo.milestones.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listMilestones) throw new FailClosed(501, "not_implemented", "listMilestones is not supported");
      const res = await gh.listMilestones(repo!, {
        state: optState(args),
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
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
        data: { repo, milestones: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.repo.milestones.create": {
      const gh = requireGitHubMcp(deps);
      if (!gh.createMilestone) throw new FailClosed(501, "not_implemented", "createMilestone is not supported");
      const state = args["state"];
      if (state !== undefined && state !== "open" && state !== "closed") {
        throw new FailClosed(400, "invalid_args", "args.state must be open or closed");
      }
      const data = await gh.createMilestone(repo!, {
        title: requireNonEmptyString(args, "title"),
        ...(typeof args["description"] === "string" ? { description: args["description"] } : {}),
        ...(state !== undefined ? { state } : {}),
        ...(typeof args["due_on"] === "string" ? { dueOn: args["due_on"] } : {}),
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
        data,
      });
    }
    case "fleet.repo.assignees.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listAssignees) throw new FailClosed(501, "not_implemented", "listAssignees is not supported");
      const res = await gh.listAssignees(repo!, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { repo, assignees: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.issue.assignees.set": {
      const gh = requireGitHubMcp(deps);
      if (!gh.setIssueAssignees) throw new FailClosed(501, "not_implemented", "setIssueAssignees is not supported");
      const number = requirePositiveInt(args, "number");
      const assignees = validateStringArray(args["assignees"], "assignees") ?? [];
      const data = await gh.setIssueAssignees(repo!, number, assignees);
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data,
      });
    }
    case "fleet.repo.releases.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listReleases) throw new FailClosed(501, "not_implemented", "listReleases is not supported");
      const res = await gh.listReleases(repo!, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { repo, releases: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.repo.tags.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listTags) throw new FailClosed(501, "not_implemented", "listTags is not supported");
      const res = await gh.listTags(repo!, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { repo, tags: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.repo.compare": {
      const gh = requireGitHubMcp(deps);
      if (!gh.compareCommits) throw new FailClosed(501, "not_implemented", "compareCommits is not supported");
      const base = requireNonEmptyString(args, "base").trim();
      const head = requireNonEmptyString(args, "head").trim();
      const res = await gh.compareCommits(repo!, base, head);
      if (!res.data) throw new FailClosed(404, "compare_not_found", `compare ${repo} ${base}...${head} not found`);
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
    case "fleet.repo.tree": {
      const gh = requireGitHubMcp(deps);
      if (!gh.getTree) throw new FailClosed(501, "not_implemented", "getTree is not supported");
      const ref = requireNonEmptyString(args, "ref").trim();
      const res = await gh.getTree(repo!, ref, { recursive: args["recursive"] === true });
      if (!res.data) throw new FailClosed(404, "tree_not_found", `tree ${repo}@${ref} not found`);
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
    case "fleet.github.search": {
      const gh = requireGitHubMcp(deps);
      if (!gh.searchGitHub) throw new FailClosed(501, "not_implemented", "searchGitHub is not supported");
      const kind = args["kind"];
      if (kind !== "issues" && kind !== "code") {
        throw new FailClosed(400, "invalid_args", "args.kind must be issues or code");
      }
      const query = requireNonEmptyString(args, "query");
      const res = await gh.searchGitHub(kind, query, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { kind, query, items: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.actions.workflows.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listWorkflows) throw new FailClosed(501, "not_implemented", "listWorkflows is not supported");
      const res = await gh.listWorkflows(repo!, { page: optInt(args, "page"), perPage: optInt(args, "per_page") });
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
        data: { repo, workflows: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.actions.runs.list": {
      const gh = requireGitHubMcp(deps);
      if (!gh.listWorkflowRuns) throw new FailClosed(501, "not_implemented", "listWorkflowRuns is not supported");
      const res = await gh.listWorkflowRuns(repo!, {
        ...(typeof args["workflow_id"] === "string" ? { workflowId: args["workflow_id"] } : {}),
        ...(typeof args["branch"] === "string" ? { branch: args["branch"] } : {}),
        ...(typeof args["status"] === "string" ? { status: args["status"] } : {}),
        page: optInt(args, "page"),
        perPage: optInt(args, "per_page"),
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
        data: { repo, workflow_runs: res.items, page: res.page, per_page: res.perPage, has_next: res.hasNext },
      });
    }
    case "fleet.actions.runs.rerun": {
      const gh = requireGitHubMcp(deps);
      if (!gh.rerunWorkflowRun) throw new FailClosed(501, "not_implemented", "rerunWorkflowRun is not supported");
      const data = await gh.rerunWorkflowRun(repo!, requirePositiveInt(args, "run_id"));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data,
      });
    }
    case "fleet.actions.runs.cancel": {
      const gh = requireGitHubMcp(deps);
      if (!gh.cancelWorkflowRun) throw new FailClosed(501, "not_implemented", "cancelWorkflowRun is not supported");
      const data = await gh.cancelWorkflowRun(repo!, requirePositiveInt(args, "run_id"));
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: false,
        identity: identityFromGitHub(),
        data,
      });
    }
    case "fleet.github.rate_limit": {
      const gh = requireGitHubMcp(deps);
      const data = gh.getRateLimitFull ? await gh.getRateLimitFull() : { rate_limit: await gh.getRateLimit() };
      return buildEnvelope({
        ok: true,
        tool,
        caller,
        source: "github_live",
        stale: false,
        generatedAt: nowIso,
        readOnlyMode: true,
        identity: identityFromGitHub(),
        data,
      });
    }

    default:
      throw new FailClosed(403, "forbidden_capability", `unknown tool ${tool.name}`);
  }
}

const QUEUE_ADMIN_VERBS = new Set<QueueVerb>([
  "cancel",
  "revive",
  "reprioritize",
  "lane",
  "bind",
  "repair",
  "dep-recheck",
  "quarantine-recheck",
  "time-recheck",
  "manual-only-update",
  "resume-update",
  "resolution-backfill",
  "events-append",
  "events-seen",
  "events-count",
  "events-prune",
]);

async function runQueueTool(
  deps: AuthDeps,
  caller: EffectiveMcpCaller,
  tool: FleetToolDef,
  verb: QueueVerb,
  payload: JsonObject,
  nowIso: string,
): Promise<McpToolEnvelope> {
  if (!deps.queueStore) {
    throw new FailClosed(503, "queue_store_not_configured", "queue store is not configured");
  }
  const env: QueueEnv = {
    nowEpoch: () => Math.floor((deps.now?.() ?? Date.now()) / 1000),
    depProbe: deps.queueDepProbe ?? NO_DEP_PROBE,
    bindingId: caller.bindingId,
  };
  const resp = await executeQueueVerb(deps.queueStore, verb, payload, env);
  return buildEnvelope({
    ok: resp["ok"] === true,
    tool,
    caller,
    source: "queue_d1",
    stale: false,
    generatedAt: nowIso,
    readOnlyMode: !tool.mutating,
    identity: serviceIdentity(caller),
    data: resp,
  });
}
