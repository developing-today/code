import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { Catalog } from "./mcpx-client-policy.ts";
import { McpxClientRegistry } from "./mcpx-client-registry.ts";

export interface McpxPmConfiguration {
  PM_AUTH_DB?: BrowserOAuthD1Database;
  PM_OAUTH_ISSUER?: string;
  PM_BROWSER_BINDING_ID?: string;
  ACCESS_TEAM_DOMAIN?: string;
  PM_MCPX_MANAGEMENT?: string;
  PM_MCPX_AUTHORITY?: string;
  PM_MCPX_OWNER_ACCOUNT?: string;
  PM_MCPX_OWNER_BINDING?: string;
  PM_MCPX_OWNER_SUB?: string;
}
// Server-owned catalogue of all hosted tools across Launchpad, ID, and Fleet.
// Managed token dispatch re-checks the canonical tool schema and underlying
// provider authorization separately; callers can only use owner-approved aliases.
export const MCPX_ADMIN_CATALOG: Catalog = new Map([
  ["launchpad.catalog.search", { scopes: ["launchpad:catalog:read"], params: ["query", "limit"], required: [] }],
  ["id.nav", { scopes: ["id:nav:read"], params: ["op", "id", "target", "limit", "max_depth"], required: ["op", "id"] }],
  ["fleet.enrollment.status", { scopes: ["fleet:read"], params: ["repo"], required: [] }],
  [
    "fleet.repo.branches.list",
    { scopes: ["fleet:read"], params: ["repo", "page", "per_page", "limit"], required: ["repo"] },
  ],
  [
    "fleet.repo.pulls.list",
    { scopes: ["fleet:read"], params: ["repo", "state", "page", "per_page", "limit"], required: ["repo"] },
  ],
  ["fleet.repo.pulls.get", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  ["fleet.repo.pulls.diff", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "fleet.repo.pulls.comments.list",
    { scopes: ["fleet:read"], params: ["repo", "number", "page", "per_page", "limit"], required: ["repo", "number"] },
  ],
  [
    "fleet.repo.pulls.reviews.list",
    { scopes: ["fleet:read"], params: ["repo", "number", "page", "per_page", "limit"], required: ["repo", "number"] },
  ],
  [
    "fleet.repo.checks.list",
    { scopes: ["fleet:read"], params: ["repo", "ref", "page", "per_page", "limit"], required: ["repo", "ref"] },
  ],
  [
    "fleet.repo.issues.list",
    { scopes: ["fleet:read"], params: ["repo", "state", "page", "per_page", "limit"], required: ["repo"] },
  ],
  ["fleet.repo.issues.get", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "fleet.repo.issues.comments.list",
    { scopes: ["fleet:read"], params: ["repo", "number", "page", "per_page", "limit"], required: ["repo", "number"] },
  ],
  ["fleet.repo.issues.graph", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "fleet.repo.commits.list",
    { scopes: ["fleet:read"], params: ["repo", "sha", "path", "page", "per_page", "limit"], required: ["repo"] },
  ],
  ["fleet.repo.commits.get", { scopes: ["fleet:read"], params: ["repo", "ref"], required: ["repo", "ref"] }],
  [
    "fleet.repo.file.get",
    { scopes: ["fleet:read"], params: ["repo", "path", "ref", "max_bytes"], required: ["repo", "path"] },
  ],
  [
    "fleet.repo.branch.create",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "branch", "from_sha", "idempotency_key"],
      required: ["repo", "branch", "from_sha"],
    },
  ],
  [
    "fleet.repo.file.put",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "path", "branch", "message", "content", "sha", "idempotency_key"],
      required: ["repo", "path", "branch", "message", "content"],
    },
  ],
  [
    "fleet.repo.commit.create",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "branch", "message", "files", "expected_head_sha", "idempotency_key"],
      required: ["repo", "branch", "message", "files"],
    },
  ],
  [
    "fleet.repo.branch.delete",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "branch", "idempotency_key"],
      required: ["repo", "branch"],
    },
  ],
  [
    "fleet.workflow.dispatch",
    {
      scopes: ["fleet:test"],
      params: ["repo", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms", "idempotency_key"],
      required: ["repo", "workflow_id", "ref"],
    },
  ],
  ["mcpx.bridge", { scopes: ["mcpx"], params: ["ns"], required: [] }],
  [
    "fleet.queue.enqueue",
    {
      scopes: ["fleet:queue"],
      params: ["repo", "queue", "packet", "dry_run", "platform", "metadata"],
      required: ["repo", "queue", "packet"],
    },
  ],
  [
    "fleet.queue.claim",
    {
      scopes: ["fleet:queue"],
      params: ["repo", "worker", "lane", "queue", "task_id", "filter", "lease_seconds", "count"],
      required: ["repo"],
    },
  ],
  ["fleet.queue.status", { scopes: ["fleet:queue"], params: ["repo", "queue", "task_id"], required: [] }],
  ["fleet.queue.readback", { scopes: ["fleet:queue"], params: ["repo", "task_id", "queue", "state"], required: [] }],
  [
    "fleet.test.dispatch",
    {
      scopes: ["fleet:test"],
      params: ["repo", "profile", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms"],
      required: ["repo", "ref"],
    },
  ],
  ["fleet.test.status", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  ["fleet.test.logs", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  [
    "fleet.test.artifacts.list",
    { scopes: ["fleet:test"], params: ["repo", "run_id", "page", "per_page", "limit"], required: ["repo", "run_id"] },
  ],
  [
    "fleet.issue.create",
    {
      scopes: ["fleet:issue:write"],
      params: ["repo", "title", "body", "labels", "idempotency_key"],
      required: ["repo", "title"],
    },
  ],
  [
    "fleet.issue.update",
    {
      scopes: ["fleet:issue:write"],
      params: ["repo", "number", "title", "body", "state", "state_reason", "labels", "expected_state", "idempotency_key"],
      required: ["repo", "number"],
    },
  ],
  [
    "fleet.issue.comment",
    {
      scopes: ["fleet:issue:write"],
      params: ["repo", "number", "body", "idempotency_key"],
      required: ["repo", "number", "body"],
    },
  ],
  [
    "fleet.pr.create",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "title", "body", "head", "base", "draft", "idempotency_key"],
      required: ["repo", "title", "body", "head", "base"],
    },
  ],
  [
    "fleet.pr.update",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "number", "title", "body", "state", "idempotency_key"],
      required: ["repo", "number"],
    },
  ],
  [
    "fleet.pr.comment",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "number", "body", "idempotency_key"],
      required: ["repo", "number", "body"],
    },
  ],
  [
    "fleet.pr.review",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "number", "expected_head_sha", "event", "body", "idempotency_key"],
      required: ["repo", "number", "expected_head_sha", "event"],
    },
  ],
  [
    "fleet.pr.merge",
    {
      scopes: ["fleet:pr:merge"],
      params: ["repo", "number", "expected_head_sha", "merge_method", "commit_title", "idempotency_key"],
      required: ["repo", "number", "expected_head_sha"],
    },
  ],
]);
export const PM_MCPX_ORIGIN = "https://pm.security.cab";

/** Uses the D1 binding itself, not a read-replica session. */
export function configuredMcpxRegistry(env: McpxPmConfiguration): McpxClientRegistry | null {
  const accountId = env.PM_MCPX_OWNER_ACCOUNT,
    bindingId = env.PM_MCPX_OWNER_BINDING;
  const providerSub = env.PM_MCPX_OWNER_SUB,
    issuer = env.PM_OAUTH_ISSUER;
  if (
    env.PM_MCPX_MANAGEMENT !== "enabled" ||
    !env.PM_AUTH_DB ||
    !accountId ||
    !bindingId ||
    !providerSub ||
    issuer !== "https://accounts.google.com"
  )
    return null;
  return new McpxClientRegistry(env.PM_AUTH_DB, { accountId, bindingId, providerSub, issuer }, MCPX_ADMIN_CATALOG);
}

/**
 * Resolve the MCPX client registry for an already-authenticated live principal.
 * Keeps the strict explicit Google-owner pin when PM_MCPX_OWNER_* vars are set;
 * otherwise allows the Cloudflare Access-verified owner of PM_BROWSER_BINDING_ID
 * (verified against live D1 roles by authenticateCloudflareAccess).
 */
export function configuredMcpxRegistryForPrincipal(
  env: McpxPmConfiguration,
  principal: ResolvedPrincipal,
): McpxClientRegistry | null {
  const explicit = configuredMcpxRegistry(env);
  if (explicit) return explicit;
  const hasPartialOwner = Boolean(env.PM_MCPX_OWNER_ACCOUNT || env.PM_MCPX_OWNER_BINDING || env.PM_MCPX_OWNER_SUB);
  if (hasPartialOwner) return null;
  if (env.PM_MCPX_MANAGEMENT !== "enabled" || !env.PM_AUTH_DB) return null;
  const teamDomain = typeof env.ACCESS_TEAM_DOMAIN === "string" ? env.ACCESS_TEAM_DOMAIN.trim().toLowerCase() : "";
  const pinnedBinding = typeof env.PM_BROWSER_BINDING_ID === "string" ? env.PM_BROWSER_BINDING_ID.trim() : "";
  if (!teamDomain || !pinnedBinding) return null;
  if (principal.issuer !== `https://${teamDomain}`) return null;
  if (!principal.roles.includes("owner")) return null;
  if (!principal.bindingId || principal.bindingId !== pinnedBinding) return null;
  if (!principal.accountId || !principal.providerSub) return null;
  return new McpxClientRegistry(
    env.PM_AUTH_DB,
    {
      accountId: principal.accountId,
      bindingId: principal.bindingId,
      providerSub: principal.providerSub,
      issuer: principal.issuer,
    },
    MCPX_ADMIN_CATALOG,
  );
}
