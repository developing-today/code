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
  FLEET_HOSTED_BASE?: string;
  FLEET_SECRETS_DOOR_TOKEN?: string;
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
  // Fleet queue admin & backlog
  ["fleet.queue.cancel", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "reason"], required: ["repo", "task_id"] }],
  ["fleet.queue.release", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "worker", "reason"], required: ["repo", "task_id"] }],
  ["fleet.queue.requeue", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "reason"], required: ["repo", "task_id"] }],
  ["fleet.queue.complete", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "worker", "result"], required: ["repo", "task_id"] }],
  ["fleet.queue.fail", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "worker", "reason"], required: ["repo", "task_id"] }],
  ["fleet.queue.note", { scopes: ["fleet:queue:admin"], params: ["repo", "task_id", "note", "kind"], required: ["repo", "task_id", "note"] }],
  ["fleet.queue.repair", { scopes: ["fleet:queue:admin"], params: ["repo", "dry_run"], required: ["repo"] }],
  ["fleet.queue.health", { scopes: ["fleet:queue:admin"], params: ["repo", "queue"], required: [] }],
  ["fleet.queue.backlog", { scopes: ["fleet:queue:admin"], params: ["repo", "queue", "limit", "state"], required: [] }],
  // Fleet secrets metadata only (never raw values)
  ["fleet.secrets.list", { scopes: ["fleet:secrets:meta"], params: ["prefix", "limit"], required: [] }],
  ["fleet.secrets.exists", { scopes: ["fleet:secrets:meta"], params: ["name"], required: ["name"] }],
  ["fleet.secrets.sync", { scopes: ["fleet:secrets:write"], params: ["entries"], required: ["entries"] }],
  ["fleet.oidc.grants.list", { scopes: ["fleet:oidc:admin"], params: [], required: [] }],
  [
    "fleet.oidc.grants.upsert",
    {
      scopes: ["fleet:oidc:admin"],
      params: ["id", "repo", "workflow", "ref", "events", "mode", "names", "tools", "description"],
      required: ["id", "repo", "workflow", "events", "mode", "names"],
    },
  ],
  ["fleet.oidc.grants.delete", { scopes: ["fleet:oidc:admin"], params: ["id"], required: ["id"] }],
  ["fleet.secrets.sync_status", { scopes: ["fleet:secrets:meta"], params: ["name"], required: [] }],
  // Fleet bridge, KV, decisions, feed/sessions/stamps
  ["fleet.bridge.status", { scopes: ["fleet:bridge"], params: ["target"], required: [] }],
  ["fleet.bridge.call", { scopes: ["fleet:bridge"], params: ["target", "tool", "args"], required: ["target", "tool"] }],
  ["fleet.kv.get", { scopes: ["fleet:kv"], params: ["namespace", "key"], required: ["namespace", "key"] }],
  ["fleet.kv.list", { scopes: ["fleet:kv"], params: ["namespace", "prefix", "limit"], required: ["namespace"] }],
  ["fleet.kv.put", { scopes: ["fleet:kv"], params: ["namespace", "key", "value", "ttl_seconds"], required: ["namespace", "key", "value"] }],
  ["fleet.decisions.list", { scopes: ["fleet:decisions"], params: ["repo", "status", "limit"], required: [] }],
  ["fleet.decisions.get", { scopes: ["fleet:decisions"], params: ["id"], required: ["id"] }],
  ["fleet.decisions.record", { scopes: ["fleet:decisions"], params: ["title", "decision", "rationale", "refs"], required: ["title", "decision"] }],
  ["fleet.feed.list", { scopes: ["fleet:feed"], params: ["stream", "since", "limit"], required: [] }],
  ["fleet.sessions.list", { scopes: ["fleet:feed"], params: ["worker", "status", "limit"], required: [] }],
  ["fleet.stamps.list", { scopes: ["fleet:feed"], params: ["repo", "limit"], required: [] }],
  // Fleet GitHub admin
  ["fleet.github.labels.list", { scopes: ["fleet:github:admin"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  ["fleet.github.labels.set", { scopes: ["fleet:github:admin"], params: ["repo", "number", "labels"], required: ["repo", "number", "labels"] }],
  ["fleet.github.releases.list", { scopes: ["fleet:github:admin"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  ["fleet.github.compare", { scopes: ["fleet:github:admin"], params: ["repo", "base", "head"], required: ["repo", "base", "head"] }],
  ["fleet.github.tree", { scopes: ["fleet:github:admin"], params: ["repo", "ref", "path", "recursive"], required: ["repo"] }],
  ["fleet.github.search", { scopes: ["fleet:github:admin"], params: ["repo", "kind", "query", "limit"], required: ["kind", "query"] }],
  ["fleet.github.workflow.runs", { scopes: ["fleet:github:admin"], params: ["repo", "workflow_id", "branch", "status", "limit"], required: ["repo"] }],
  ["fleet.github.workflow.rerun", { scopes: ["fleet:github:admin"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  ["fleet.github.workflow.cancel", { scopes: ["fleet:github:admin"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  ["fleet.github.rate_limit", { scopes: ["fleet:github:admin"], params: [], required: [] }],
  // Git replica (unauthenticated read-only mirror)
  ["git.replica.status", { scopes: ["git:replica:read"], params: [], required: [] }],
  ["git.replica.repos.list", { scopes: ["git:replica:read"], params: ["limit", "page"], required: [] }],
  ["git.replica.refs.list", { scopes: ["git:replica:read"], params: ["repo", "prefix", "limit"], required: ["repo"] }],
  ["git.replica.pulls.list", { scopes: ["git:replica:read"], params: ["repo", "state", "limit", "page"], required: ["repo"] }],
  ["git.replica.pulls.get", { scopes: ["git:replica:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  ["git.replica.pulls.comments", { scopes: ["git:replica:read"], params: ["repo", "number", "limit"], required: ["repo", "number"] }],
  ["git.replica.pulls.reviews", { scopes: ["git:replica:read"], params: ["repo", "number", "limit"], required: ["repo", "number"] }],
  ["git.replica.pulls.checks", { scopes: ["git:replica:read"], params: ["repo", "number", "limit"], required: ["repo", "number"] }],
  // Atlas search & admin
  ["atlas.search", { scopes: ["atlas:read"], params: ["query", "limit", "filters", "mode"], required: ["query"] }],
  ["atlas.cache.inspect", { scopes: ["atlas:admin"], params: ["key", "prefix", "limit"], required: [] }],
  ["atlas.cache.purge", { scopes: ["atlas:admin"], params: ["key", "prefix"], required: [] }],
  ["atlas.retained.list", { scopes: ["atlas:admin"], params: ["prefix", "limit"], required: [] }],
  ["atlas.retained.get", { scopes: ["atlas:admin"], params: ["id"], required: ["id"] }],
  // Cloudflare API v4
  ["cf.account.get", { scopes: ["cf:read"], params: ["account_id"], required: [] }],
  ["cf.zones.list", { scopes: ["cf:read"], params: ["name", "status", "page", "per_page"], required: [] }],
  ["cf.dns.list", { scopes: ["cf:read"], params: ["zone_id", "type", "name", "page", "per_page"], required: ["zone_id"] }],
  ["cf.dns.upsert", { scopes: ["cf:write"], params: ["zone_id", "record_id", "type", "name", "content", "ttl", "proxied"], required: ["zone_id", "type", "name", "content"] }],
  ["cf.workers.list", { scopes: ["cf:read"], params: ["account_id"], required: [] }],
  ["cf.workers.versions", { scopes: ["cf:read"], params: ["script_name", "limit"], required: ["script_name"] }],
  ["cf.workers.deployments", { scopes: ["cf:read"], params: ["script_name", "limit"], required: ["script_name"] }],
  ["cf.workers.deploy", { scopes: ["cf:write"], params: ["script_name", "version_id", "message"], required: ["script_name", "version_id"] }],
  ["cf.kv.list", { scopes: ["cf:read"], params: ["namespace_id", "prefix", "limit"], required: ["namespace_id"] }],
  ["cf.kv.put", { scopes: ["cf:write"], params: ["namespace_id", "key", "value", "expiration_ttl"], required: ["namespace_id", "key", "value"] }],
  ["cf.d1.query", { scopes: ["cf:write"], params: ["database_id", "sql", "params"], required: ["database_id", "sql"] }],
  ["cf.r2.list", { scopes: ["cf:read"], params: ["bucket", "prefix", "limit"], required: ["bucket"] }],
  ["cf.queues.list", { scopes: ["cf:read"], params: ["account_id"], required: [] }],
  ["cf.routes.list", { scopes: ["cf:read"], params: ["zone_id"], required: ["zone_id"] }],
  // Turso & d1-gateway
  ["turso.orgs.list", { scopes: ["turso:read"], params: [], required: [] }],
  ["turso.dbs.list", { scopes: ["turso:read"], params: ["org"], required: [] }],
  ["turso.dbs.inspect", { scopes: ["turso:read"], params: ["org", "database"], required: ["database"] }],
  ["turso.query", { scopes: ["turso:read"], params: ["database", "sql", "args"], required: ["database", "sql"] }],
  ["turso.exec", { scopes: ["turso:write"], params: ["database", "sql", "args"], required: ["database", "sql"] }],
  ["turso.d1_gateway.query", { scopes: ["turso:read"], params: ["target", "sql", "params"], required: ["target", "sql"] }],
  // Launchpad expanded API
  ["launchpad.profile.get", { scopes: ["launchpad:read"], params: ["user_id"], required: [] }],
  ["launchpad.graph.get", { scopes: ["launchpad:read"], params: ["user_id", "depth", "limit"], required: [] }],
  ["launchpad.store.list", { scopes: ["launchpad:read"], params: ["query", "category", "limit"], required: [] }],
  ["launchpad.semantic.search", { scopes: ["launchpad:read"], params: ["query", "limit"], required: ["query"] }],
  ["launchpad.realms.list", { scopes: ["launchpad:read"], params: ["limit"], required: [] }],
  ["launchpad.record.put", { scopes: ["launchpad:write"], params: ["collection", "key", "value"], required: ["collection", "key", "value"] }],
  // ID expanded API
  ["id.whoami", { scopes: ["id:read"], params: [], required: [] }],
  ["id.profile.get", { scopes: ["id:read"], params: ["id"], required: [] }],
  ["id.graph.read", { scopes: ["id:read"], params: ["id", "edge_type", "limit"], required: ["id"] }],
  ["id.graph.write", { scopes: ["id:write"], params: ["from", "to", "edge_type", "metadata"], required: ["from", "to", "edge_type"] }],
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
