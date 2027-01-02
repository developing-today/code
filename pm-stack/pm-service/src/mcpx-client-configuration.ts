import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { Catalog } from "./mcpx-client-policy.ts";
import { McpxClientRegistry } from "./mcpx-client-registry.ts";
import { createD1LivePrincipalResolver } from "./tenancy-principal.ts";
import type { D1DatabaseLike } from "./tenant-store/d1.ts";

export interface McpxPmConfiguration {
  PM_AUTH_DB?: BrowserOAuthD1Database;
  TENANCY_DB?: D1DatabaseLike;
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
  FLEET_HOSTS_TOKEN?: string;
  FLEET_HOSTED?: { fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> };
}
// Server-owned catalogue of all hosted tools across Launchpad, ID, and Fleet.
// Managed token dispatch re-checks the canonical tool schema and underlying
// provider authorization separately; callers can only use owner-approved aliases.
export const MCPX_ADMIN_CATALOG: Catalog = new Map([
  // MCPX bridge (Desktop Commander routing on client_credentials + mcpx:bridge:*)
  ["mcpx.bridge", { scopes: ["mcpx"], params: ["ns"], required: [] }],
  // Fleet (reconciled with pkgs/fleet/hosted-worker/src/mcp-tools.ts)
  ["fleet.actions.runs.cancel", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  [
    "fleet.actions.runs.list",
    {
      scopes: ["fleet:test"],
      params: ["repo", "workflow_id", "branch", "status", "page", "per_page"],
      required: ["repo"],
    },
  ],
  ["fleet.actions.runs.rerun", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  [
    "fleet.actions.workflows.list",
    { scopes: ["fleet:test"], params: ["repo", "page", "per_page"], required: ["repo"] },
  ],
  ["fleet.bridge.agents", { scopes: ["fleet:bridge"], params: [], required: [] }],
  ["fleet.bridge.messages", { scopes: ["fleet:bridge"], params: ["limit", "order", "to"], required: [] }],
  ["fleet.bridge.send", { scopes: ["fleet:bridge"], params: ["to", "body", "kind"], required: ["to", "body"] }],
  ["fleet.decisions.drafts.list", { scopes: ["fleet:decisions"], params: [], required: [] }],
  ["fleet.decisions.feed", { scopes: ["fleet:decisions"], params: ["set_id"], required: [] }],
  ["fleet.decisions.sets.get", { scopes: ["fleet:decisions"], params: ["set_id"], required: ["set_id"] }],
  ["fleet.decisions.sets.list", { scopes: ["fleet:decisions"], params: [], required: [] }],
  ["fleet.enrollment.status", { scopes: ["fleet:read"], params: ["repo"], required: [] }],
  ["fleet.feed.ainventory_sources", { scopes: ["fleet:feed"], params: [], required: [] }],
  ["fleet.feed.get", { scopes: ["fleet:feed"], params: [], required: [] }],
  ["fleet.feed.health", { scopes: ["fleet:feed"], params: [], required: [] }],
  ["fleet.github.rate_limit", { scopes: ["fleet:read"], params: [], required: [] }],
  [
    "fleet.github.search",
    { scopes: ["fleet:read"], params: ["kind", "query", "page", "per_page"], required: ["kind", "query"] },
  ],
  [
    "fleet.issue.assignees.set",
    {
      scopes: ["fleet:issue:write"],
      params: ["repo", "number", "assignees"],
      required: ["repo", "number", "assignees"],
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
    "fleet.issue.create",
    {
      scopes: ["fleet:issue:write"],
      params: ["repo", "title", "body", "labels", "idempotency_key"],
      required: ["repo", "title"],
    },
  ],
  [
    "fleet.issue.labels.update",
    { scopes: ["fleet:issue:write"], params: ["repo", "number", "add", "remove"], required: ["repo", "number"] },
  ],
  [
    "fleet.issue.update",
    {
      scopes: ["fleet:issue:write"],
      params: [
        "repo",
        "number",
        "title",
        "body",
        "state",
        "state_reason",
        "labels",
        "expected_state",
        "idempotency_key",
      ],
      required: ["repo", "number"],
    },
  ],
  ["fleet.kv.pipeline", { scopes: ["fleet:kv"], params: ["requests"], required: ["requests"] }],
  ["fleet.oidc.grants.delete", { scopes: ["fleet:oidc:admin"], params: ["id"], required: ["id"] }],
  ["fleet.oidc.grants.list", { scopes: ["fleet:oidc:admin"], params: [], required: [] }],
  [
    "fleet.oidc.grants.upsert",
    {
      scopes: ["fleet:oidc:admin"],
      params: ["id", "repo", "workflow", "ref", "events", "mode", "names", "tools", "scopes", "description"],
      required: ["id", "repo", "workflow", "events", "mode"],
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
    "fleet.pr.create",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "title", "body", "head", "base", "draft", "idempotency_key"],
      required: ["repo", "title", "body", "head", "base"],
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
  [
    "fleet.pr.review",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "number", "expected_head_sha", "event", "body", "idempotency_key"],
      required: ["repo", "number", "expected_head_sha", "event"],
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
    "fleet.query",
    { scopes: ["fleet:read"], params: ["repo", "lane", "kind", "direct_parent", "session_id"], required: [] },
  ],
  [
    "fleet.queue.block",
    { scopes: ["fleet:queue"], params: ["task_id", "reason", "blocked_by"], required: ["task_id"] },
  ],
  ["fleet.queue.cancel", { scopes: ["fleet:queue:admin"], params: ["task_id", "reason"], required: ["task_id"] }],
  [
    "fleet.queue.checkpoint",
    { scopes: ["fleet:queue"], params: ["task_id", "worker", "message", "data"], required: ["task_id", "message"] },
  ],
  [
    "fleet.queue.claim",
    {
      scopes: ["fleet:queue"],
      params: ["repo", "worker", "lane", "queue", "task_id", "filter", "lease_seconds", "count"],
      required: ["repo"],
    },
  ],
  ["fleet.queue.complete", { scopes: ["fleet:queue"], params: ["task_id", "worker", "result"], required: ["task_id"] }],
  [
    "fleet.queue.enqueue",
    {
      scopes: ["fleet:queue"],
      params: ["repo", "queue", "packet", "dry_run", "platform", "metadata"],
      required: ["repo", "queue", "packet"],
    },
  ],
  ["fleet.queue.fail", { scopes: ["fleet:queue"], params: ["task_id", "worker", "reason"], required: ["task_id"] }],
  ["fleet.queue.health", { scopes: ["fleet:queue"], params: ["queue"], required: [] }],
  [
    "fleet.queue.heartbeat",
    { scopes: ["fleet:queue"], params: ["task_id", "worker", "lease_seconds"], required: ["task_id"] },
  ],
  ["fleet.queue.lane", { scopes: ["fleet:queue:admin"], params: ["payload"], required: [] }],
  ["fleet.queue.lane_share_rows", { scopes: ["fleet:queue"], params: [], required: [] }],
  [
    "fleet.queue.link.add",
    { scopes: ["fleet:queue"], params: ["task_id", "url", "label"], required: ["task_id", "url"] },
  ],
  ["fleet.queue.link.list", { scopes: ["fleet:queue"], params: ["task_id"], required: ["task_id"] }],
  ["fleet.queue.list", { scopes: ["fleet:queue"], params: ["queue", "state", "limit", "rich", "repo"], required: [] }],
  ["fleet.queue.meta", { scopes: ["fleet:queue"], params: ["op", "key"], required: [] }],
  ["fleet.queue.needs_user", { scopes: ["fleet:queue"], params: ["queue"], required: [] }],
  [
    "fleet.queue.note.add",
    { scopes: ["fleet:queue"], params: ["task_id", "body", "author"], required: ["task_id", "body"] },
  ],
  ["fleet.queue.note.list", { scopes: ["fleet:queue"], params: ["task_id"], required: ["task_id"] }],
  ["fleet.queue.outbox.list", { scopes: ["fleet:queue"], params: ["state", "limit"], required: [] }],
  ["fleet.queue.outbox.metrics", { scopes: ["fleet:queue"], params: [], required: [] }],
  [
    "fleet.queue.park",
    { scopes: ["fleet:queue"], params: ["task_id", "worker", "reason"], required: ["task_id", "reason"] },
  ],
  ["fleet.queue.readback", { scopes: ["fleet:queue"], params: ["repo", "task_id", "queue", "state"], required: [] }],
  [
    "fleet.queue.release",
    { scopes: ["fleet:queue"], params: ["task_id", "worker", "lane", "reason"], required: ["task_id"] },
  ],
  ["fleet.queue.repair", { scopes: ["fleet:queue:admin"], params: ["payload"], required: [] }],
  [
    "fleet.queue.reprioritize",
    { scopes: ["fleet:queue:admin"], params: ["task_id", "priority", "reason"], required: ["task_id", "priority"] },
  ],
  ["fleet.queue.revive", { scopes: ["fleet:queue:admin"], params: ["task_id", "reason"], required: ["task_id"] }],
  ["fleet.queue.show", { scopes: ["fleet:queue"], params: ["task_id", "repo"], required: ["task_id"] }],
  ["fleet.queue.signal_count", { scopes: ["fleet:queue"], params: ["queue"], required: [] }],
  ["fleet.queue.stack.list", { scopes: ["fleet:queue"], params: ["state"], required: [] }],
  ["fleet.queue.staleness", { scopes: ["fleet:queue"], params: ["queue"], required: [] }],
  ["fleet.queue.status", { scopes: ["fleet:queue"], params: ["repo", "queue", "task_id"], required: [] }],
  ["fleet.queue.timeline", { scopes: ["fleet:queue"], params: ["task_id", "limit"], required: [] }],
  ["fleet.queue.unblock", { scopes: ["fleet:queue"], params: ["task_id", "reason"], required: ["task_id"] }],
  ["fleet.queue.verb", { scopes: ["fleet:queue"], params: ["verb", "payload", "repo"], required: ["verb"] }],
  ["fleet.queue.wake", { scopes: ["fleet:queue"], params: ["task_id", "reason"], required: ["task_id"] }],
  ["fleet.replica.repos", { scopes: ["fleet:read"], params: [], required: [] }],
  ["fleet.repo.assignees.list", { scopes: ["fleet:read"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  [
    "fleet.repo.branch.create",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "branch", "from_sha", "idempotency_key"],
      required: ["repo", "branch", "from_sha"],
    },
  ],
  [
    "fleet.repo.branch.delete",
    { scopes: ["fleet:pr:write"], params: ["repo", "branch", "idempotency_key"], required: ["repo", "branch"] },
  ],
  [
    "fleet.repo.branches.list",
    { scopes: ["fleet:read"], params: ["repo", "source", "cursor", "page", "per_page", "limit"], required: ["repo"] },
  ],
  [
    "fleet.repo.checks.list",
    {
      scopes: ["fleet:read"],
      params: ["repo", "ref", "pull_number", "source", "cursor", "page", "per_page", "limit"],
      required: ["repo", "ref"],
    },
  ],
  [
    "fleet.repo.commit.create",
    {
      scopes: ["fleet:pr:write"],
      params: [
        "repo",
        "branch",
        "message",
        "expected_head_sha",
        "create_branch_from",
        "author",
        "files",
        "idempotency_key",
      ],
      required: ["repo", "branch", "message", "files"],
    },
  ],
  ["fleet.repo.commits.get", { scopes: ["fleet:read"], params: ["repo", "ref"], required: ["repo", "ref"] }],
  [
    "fleet.repo.commits.list",
    { scopes: ["fleet:read"], params: ["repo", "sha", "path", "page", "per_page", "limit"], required: ["repo"] },
  ],
  [
    "fleet.repo.commits.push",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "branch", "commits", "create_branch_from", "expected_head_sha", "idempotency_key"],
      required: ["repo", "branch", "commits"],
    },
  ],
  [
    "fleet.repo.compare",
    { scopes: ["fleet:read"], params: ["repo", "base", "head"], required: ["repo", "base", "head"] },
  ],
  [
    "fleet.repo.file.get",
    { scopes: ["fleet:read"], params: ["repo", "path", "ref", "max_bytes"], required: ["repo", "path"] },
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
    "fleet.repo.git.push",
    {
      scopes: ["fleet:pr:write"],
      params: ["repo", "bundle_base64", "target_branch", "ref_map", "pack_base64", "updates", "idempotency_key"],
      required: ["repo"],
    },
  ],
  [
    "fleet.repo.issues.comments.list",
    { scopes: ["fleet:read"], params: ["repo", "number", "page", "per_page", "limit"], required: ["repo", "number"] },
  ],
  ["fleet.repo.issues.get", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  ["fleet.repo.issues.graph", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "fleet.repo.issues.list",
    { scopes: ["fleet:read"], params: ["repo", "state", "page", "per_page", "limit"], required: ["repo"] },
  ],
  ["fleet.repo.labels.list", { scopes: ["fleet:read"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  ["fleet.repo.metadata", { scopes: ["fleet:read"], params: ["repo"], required: ["repo"] }],
  [
    "fleet.repo.milestones.create",
    {
      scopes: ["fleet:github:admin"],
      params: ["repo", "title", "description", "state", "due_on"],
      required: ["repo", "title"],
    },
  ],
  [
    "fleet.repo.milestones.list",
    { scopes: ["fleet:read"], params: ["repo", "state", "page", "per_page"], required: ["repo"] },
  ],
  [
    "fleet.repo.patch.apply",
    {
      scopes: ["fleet:pr:write"],
      params: [
        "repo",
        "branch",
        "patch",
        "patches",
        "message",
        "create_branch_from",
        "expected_head_sha",
        "dry_run",
        "idempotency_key",
      ],
      required: ["repo", "branch"],
    },
  ],
  [
    "fleet.repo.pulls.comments.list",
    {
      scopes: ["fleet:read"],
      params: ["repo", "number", "source", "cursor", "page", "per_page", "limit"],
      required: ["repo", "number"],
    },
  ],
  ["fleet.repo.pulls.diff", { scopes: ["fleet:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "fleet.repo.pulls.get",
    { scopes: ["fleet:read"], params: ["repo", "source", "number"], required: ["repo", "number"] },
  ],
  [
    "fleet.repo.pulls.list",
    {
      scopes: ["fleet:read"],
      params: ["repo", "source", "cursor", "state", "page", "per_page", "limit"],
      required: ["repo"],
    },
  ],
  [
    "fleet.repo.pulls.reviews.list",
    {
      scopes: ["fleet:read"],
      params: ["repo", "number", "source", "cursor", "page", "per_page", "limit"],
      required: ["repo", "number"],
    },
  ],
  ["fleet.repo.releases.list", { scopes: ["fleet:read"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  ["fleet.repo.tags.list", { scopes: ["fleet:read"], params: ["repo", "page", "per_page"], required: ["repo"] }],
  ["fleet.repo.tree", { scopes: ["fleet:read"], params: ["repo", "ref", "recursive"], required: ["repo", "ref"] }],
  ["fleet.secrets.exists", { scopes: ["fleet:secrets:meta"], params: ["name"], required: ["name"] }],
  ["fleet.secrets.list", { scopes: ["fleet:secrets:meta"], params: [], required: [] }],
  ["fleet.secrets.sync", { scopes: ["fleet:secrets:write"], params: ["entries"], required: ["entries"] }],
  ["fleet.sessions.resolve", { scopes: ["fleet:read"], params: ["session_id"], required: ["session_id"] }],
  ["fleet.sync.queue_github", { scopes: ["fleet:queue:admin"], params: ["payload"], required: ["payload"] }],
  [
    "fleet.test.artifacts.list",
    { scopes: ["fleet:test"], params: ["repo", "run_id", "page", "per_page", "limit"], required: ["repo", "run_id"] },
  ],
  [
    "fleet.test.dispatch",
    {
      scopes: ["fleet:test"],
      params: ["repo", "profile", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms"],
      required: ["repo", "ref"],
    },
  ],
  ["fleet.test.logs", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  ["fleet.test.status", { scopes: ["fleet:test"], params: ["repo", "run_id"], required: ["repo", "run_id"] }],
  [
    "fleet.workflow.dispatch",
    {
      scopes: ["fleet:test"],
      params: ["repo", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms", "idempotency_key"],
      required: ["repo", "workflow_id", "ref"],
    },
  ],
  // Git replica (pkgs/mcpx/worker/src/git-replica-mcp.ts)
  [
    "git.replica.pulls.checks.list",
    {
      scopes: ["git:replica:read"],
      params: ["repo", "number", "head_sha", "cursor", "limit"],
      required: ["repo", "number"],
    },
  ],
  [
    "git.replica.pulls.comments.list",
    {
      scopes: ["git:replica:read"],
      params: ["repo", "number", "kind", "cursor", "limit"],
      required: ["repo", "number"],
    },
  ],
  ["git.replica.pulls.get", { scopes: ["git:replica:read"], params: ["repo", "number"], required: ["repo", "number"] }],
  [
    "git.replica.pulls.list",
    { scopes: ["git:replica:read"], params: ["repo", "state", "cursor", "limit"], required: ["repo"] },
  ],
  [
    "git.replica.pulls.reviews.list",
    { scopes: ["git:replica:read"], params: ["repo", "number", "cursor", "limit"], required: ["repo", "number"] },
  ],
  [
    "git.replica.refs.list",
    { scopes: ["git:replica:read"], params: ["repo", "prefix", "cursor", "limit"], required: ["repo"] },
  ],
  ["git.replica.repos.list", { scopes: ["git:replica:read"], params: ["cursor", "limit"], required: [] }],
  ["git.replica.status", { scopes: ["git:replica:read"], params: ["repo"], required: ["repo"] }],
  // Atlas search & admin (pkgs/mcpx/worker/src/atlas-mcp.ts)
  ["atlas.cache.inspect", { scopes: ["atlas:admin"], params: ["query", "k"], required: ["query"] }],
  ["atlas.cache.purge", { scopes: ["atlas:admin"], params: ["query", "k"], required: ["query"] }],
  ["atlas.retained.audit", { scopes: ["atlas:admin"], params: ["object", "version"], required: ["object", "version"] }],
  [
    "atlas.retained.compare",
    { scopes: ["atlas:admin"], params: ["object", "from", "to"], required: ["object", "from", "to"] },
  ],
  ["atlas.retained.promote", { scopes: ["atlas:admin"], params: ["class"], required: ["class"] }],
  ["atlas.retained.report", { scopes: ["atlas:admin"], params: [], required: [] }],
  ["atlas.search", { scopes: ["atlas:read"], params: ["query", "k", "no_cache", "realtime"], required: ["query"] }],
  // Cloudflare API v4 (pkgs/mcpx/worker/src/cf-mcp.ts)
  ["cf.account.get", { scopes: ["cf:read"], params: [], required: [] }],
  ["cf.d1.databases.list", { scopes: ["cf:read"], params: ["name", "page", "per_page"], required: [] }],
  ["cf.d1.query", { scopes: ["cf:read"], params: ["database_id", "sql", "params"], required: ["database_id", "sql"] }],
  ["cf.dns.list", { scopes: ["cf:read"], params: ["zone_id", "name", "type", "per_page"], required: ["zone_id"] }],
  [
    "cf.dns.upsert",
    {
      scopes: ["cf:write"],
      params: ["zone_id", "record_id", "type", "name", "content", "ttl", "proxied", "priority"],
      required: ["zone_id", "type", "name", "content"],
    },
  ],
  ["cf.kv.delete", { scopes: ["cf:write"], params: ["namespace_id", "key"], required: ["namespace_id", "key"] }],
  [
    "cf.kv.keys.list",
    { scopes: ["cf:read"], params: ["namespace_id", "prefix", "limit", "cursor"], required: ["namespace_id"] },
  ],
  ["cf.kv.namespaces.list", { scopes: ["cf:read"], params: ["page", "per_page"], required: [] }],
  [
    "cf.kv.put",
    {
      scopes: ["cf:write"],
      params: ["namespace_id", "key", "value", "expiration_ttl"],
      required: ["namespace_id", "key", "value"],
    },
  ],
  ["cf.queues.list", { scopes: ["cf:read"], params: [], required: [] }],
  [
    "cf.r2.bucket.create",
    { scopes: ["cf:write"], params: ["name", "location_hint", "jurisdiction"], required: ["name"] },
  ],
  ["cf.r2.buckets.list", { scopes: ["cf:read"], params: ["name_contains", "per_page"], required: [] }],
  ["cf.routes.list", { scopes: ["cf:read"], params: ["zone_id"], required: ["zone_id"] }],
  ["cf.workers.deployments.list", { scopes: ["cf:read"], params: ["script_name"], required: ["script_name"] }],
  ["cf.workers.list", { scopes: ["cf:read"], params: [], required: [] }],
  ["cf.workers.versions.list", { scopes: ["cf:read"], params: ["script_name", "per_page"], required: ["script_name"] }],
  ["cf.zones.list", { scopes: ["cf:read"], params: ["name", "page", "per_page"], required: [] }],
  // Turso (pkgs/mcpx/worker/src/turso-mcp.ts)
  ["turso.database.create", { scopes: ["turso:write"], params: ["name", "group"], required: ["name"] }],
  ["turso.database.get", { scopes: ["turso:read"], params: ["database"], required: ["database"] }],
  ["turso.databases.list", { scopes: ["turso:read"], params: [], required: [] }],
  ["turso.sql.exec", { scopes: ["turso:write"], params: ["database", "sql", "args"], required: ["database", "sql"] }],
  ["turso.sql.query", { scopes: ["turso:read"], params: ["database", "sql", "args"], required: ["database", "sql"] }],
  [
    "turso.token.mint",
    {
      scopes: ["turso:write"],
      params: ["database", "authorization", "expiration", "target_secret_name"],
      required: ["database", "target_secret_name"],
    },
  ],
  // Launchpad API (pkgs/mcpx/worker/src/launchpad-mcp.ts)
  ["launchpad.atlas.search", { scopes: ["launchpad:read"], params: ["query", "limit"], required: ["query"] }],
  ["launchpad.auth.status", { scopes: ["launchpad:read"], params: [], required: [] }],
  ["launchpad.catalog.search", { scopes: ["launchpad:catalog:read"], params: ["query", "limit"], required: [] }],
  ["launchpad.community.circles", { scopes: ["launchpad:read"], params: ["query"], required: [] }],
  ["launchpad.garden.api", { scopes: ["launchpad:read"], params: ["method", "query", "body"], required: [] }],
  [
    "launchpad.graph.get",
    { scopes: ["launchpad:read"], params: ["reference", "range", "epoch", "query"], required: [] },
  ],
  ["launchpad.graph.post", { scopes: ["launchpad:write"], params: ["body"], required: ["body"] }],
  ["launchpad.haven.api", { scopes: ["launchpad:read"], params: ["method", "query", "body"], required: [] }],
  ["launchpad.league.api", { scopes: ["launchpad:read"], params: ["method", "query", "body"], required: [] }],
  ["launchpad.profile.get", { scopes: ["launchpad:read"], params: [], required: [] }],
  ["launchpad.realms.api", { scopes: ["launchpad:read"], params: ["method", "query", "body"], required: [] }],
  ["launchpad.semantic.search", { scopes: ["launchpad:read"], params: ["query", "limit"], required: ["query"] }],
  ["launchpad.store.api.get", { scopes: ["launchpad:read"], params: ["query"], required: [] }],
  ["launchpad.store.api.post", { scopes: ["launchpad:write"], params: ["body"], required: ["body"] }],
  ["fleet.secrets.sync_status", { scopes: ["fleet:secrets:meta"], params: [], required: [] }],
  ["fleet.decisions.sets.create", { scopes: ["fleet:decisions"], params: ["payload"], required: ["payload"] }],
  ["fleet.decisions.import", { scopes: ["fleet:decisions"], params: ["payload"], required: ["payload"] }],
  ["fleet.decisions.draft.get", { scopes: ["fleet:decisions"], params: ["set_id"], required: ["set_id"] }],
  [
    "fleet.decisions.draft.put",
    { scopes: ["fleet:decisions"], params: ["set_id", "draft"], required: ["set_id", "draft"] },
  ],
  ["fleet.decisions.sets.retire", { scopes: ["fleet:decisions"], params: ["set_id"], required: ["set_id"] }],
  ["fleet.feed.publish", { scopes: ["fleet:feed"], params: ["payload"], required: ["payload"] }],
  ["fleet.sessions.open", { scopes: ["fleet:queue"], params: ["lane", "model", "lane_start_issues"], required: [] }],
  ["fleet.sessions.resume", { scopes: ["fleet:read"], params: ["session_id"], required: ["session_id"] }],
  ["fleet.sessions.close", { scopes: ["fleet:queue"], params: ["session_id"], required: ["session_id"] }],
  ["fleet.sync.project", { scopes: ["fleet:queue:admin"], params: ["payload"], required: ["payload"] }],
  [
    "fleet.kv.memberships",
    {
      scopes: ["fleet:kv"],
      params: ["operation", "mutation_id", "binding_id", "group_id", "expected_revision"],
      required: ["operation", "mutation_id", "binding_id", "group_id", "expected_revision"],
    },
  ],
  [
    "fleet.kv.namespace_owners",
    {
      scopes: ["fleet:kv"],
      params: ["operation", "mutation_id", "registry", "namespace", "owner_binding_id", "expected_revision"],
      required: ["operation", "mutation_id", "registry", "namespace", "owner_binding_id", "expected_revision"],
    },
  ],
  ["fleet.ingestion.sweep", { scopes: ["fleet:queue:admin"], params: ["repos"], required: [] }],
  ["fleet.ingestion.backfill", { scopes: ["fleet:queue:admin"], params: ["repos"], required: [] }],
  ["fleet.ingestion.backfill.runs", { scopes: ["fleet:read"], params: [], required: [] }],
  ["fleet.ingestion.divergence", { scopes: ["fleet:read"], params: ["repos"], required: [] }],
  // ID API (pkgs/mcpx/worker/src/id-mcp.ts)
  ["id.nav", { scopes: ["id:nav:read"], params: ["op", "id", "target", "limit", "max_depth"], required: ["op", "id"] }],
  ["id.whoami", { scopes: ["id:read"], params: [], required: [] }],
  // PM Read API (pkgs/mcpx/worker/src/pm-mcp.ts)
  ["pm.projects.list", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  ["pm.item.get", { scopes: ["pm:read"], params: ["ref", "tenant"], required: ["ref"] }],
  [
    "pm.search",
    {
      scopes: ["pm:read"],
      params: ["q", "limit", "board", "state", "kind", "label", "assignee", "repo", "tenant"],
      required: [],
    },
  ],
  [
    "pm.sessions.list",
    { scopes: ["pm:read"], params: ["q", "limit", "offset", "cursor", "state", "agent", "tenant"], required: [] },
  ],
  [
    "pm.discuss.get",
    { scopes: ["pm:read"], params: ["ref", "limit", "offset", "cursor", "tenant"], required: ["ref"] },
  ],
  [
    "pm.conflicts.list",
    { scopes: ["pm:read"], params: ["limit", "offset", "cursor", "state", "tenant"], required: [] },
  ],
  ["pm.roadmap.get", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  ["pm.releases.list", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  [
    "pm.events.list",
    { scopes: ["pm:read"], params: ["limit", "offset", "cursor", "since", "type", "tenant"], required: [] },
  ],
  ["pm.quota.get", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  ["pm.program.get", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  ["pm.overview.get", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  ["pm.queue.get", { scopes: ["pm:read"], params: ["tenant"], required: [] }],
  // AI router (pkgs/mcpx/worker/src/ai-mcp.ts, #37170)
  ["ai.rerank", { scopes: ["ai:rerank"], params: ["query", "documents", "top_k"], required: ["query", "documents"] }],
  ["ai.embed", { scopes: ["ai:embed"], params: ["text", "texts", "space"], required: [] }],
  [
    "ai.decision",
    { scopes: ["ai:decision"], params: ["state", "questions", "quality"], required: ["state", "questions"] },
  ],
  ["ai.batch_submit", { scopes: ["ai:batch"], params: ["items"], required: ["items"] }],
  ["ai.batch_retrieve", { scopes: ["ai:batch"], params: ["job_id"], required: ["job_id"] }],
  ["ai.usage", { scopes: ["ai:usage"], params: [], required: [] }],
  ["ai.pool", { scopes: ["ai:usage"], params: [], required: [] }],
  ["ai.pool_set", { scopes: ["ai:admin"], params: ["changes"], required: ["changes"] }],
  ["ai.providers", { scopes: ["ai:usage"], params: [], required: [] }],
  ["ai.queries", { scopes: ["ai:usage"], params: ["limit"], required: [] }],
  ["ai.events", { scopes: ["ai:usage"], params: ["limit"], required: [] }],
  // Multi-host, pool, agent, and fleet parity tools (pkgs/fleet/hosted-worker/src/extended-mcp-tools.ts)
  ["host.list", { scopes: ["hosts:read"], params: [], required: [] }],
  ["host.get", { scopes: ["hosts:read"], params: ["host"], required: ["host"] }],
  [
    "host.create",
    {
      scopes: ["hosts:write"],
      params: [
        "host_id",
        "hostname",
        "display_name",
        "client_id",
        "instance_id",
        "capabilities",
        "expected_capabilities",
        "disallow_extra_capabilities",
        "auto_pools",
        "transports",
        "tags",
      ],
      required: ["hostname"],
    },
  ],
  [
    "host.checkin",
    {
      scopes: ["hosts:write"],
      params: [
        "host_id",
        "hostname",
        "client_id",
        "instance_id",
        "status",
        "capabilities",
        "expected_capabilities",
        "disallow_extra_capabilities",
        "auto_pools",
      ],
      required: ["hostname"],
    },
  ],
  [
    "host.update",
    {
      scopes: ["hosts:write"],
      params: [
        "host",
        "enabled",
        "display_name",
        "status",
        "disallow_extra_capabilities",
        "purposes",
        "capabilities",
        "transports",
        "tags",
      ],
      required: ["host"],
    },
  ],
  [
    "host.purpose.set",
    { scopes: ["hosts:write"], params: ["host", "purpose", "enabled"], required: ["host", "purpose", "enabled"] },
  ],
  [
    "host.capability.set",
    {
      scopes: ["hosts:write"],
      params: ["host", "capability", "enabled", "poolable", "expected", "present", "config"],
      required: ["host", "capability"],
    },
  ],
  [
    "host.transport.set",
    {
      scopes: ["hosts:admin"],
      params: [
        "host",
        "transports",
        "transport",
        "id",
        "kind",
        "enabled",
        "priority",
        "url",
        "tunnel_id",
        "relay_host_id",
        "target_address",
        "port",
        "ssh_user",
        "ssh_host",
        "ssh_port",
        "ssh_key_secret",
        "pinned_host_key",
        "access_client_id_secret",
        "access_client_secret_secret",
        "bearer_secret",
        "remove",
      ],
      required: ["host"],
    },
  ],
  ["host.delete", { scopes: ["hosts:admin"], params: ["host"], required: ["host"] }],
  ["host.selftest", { scopes: ["hosts:exec"], params: ["host", "capability"], required: ["host"] }],
  [
    "host.configure",
    { scopes: ["hosts:admin"], params: ["host", "transport_kind", "config_patch", "repair"], required: ["host"] },
  ],
  ["host.telemetry.get", { scopes: ["hosts:read"], params: ["host"], required: ["host"] }],
  ["host.telemetry.history", { scopes: ["hosts:read"], params: ["host", "limit"], required: ["host"] }],
  ["host.telemetry.ingest", { scopes: ["hosts:write"], params: ["host", "snapshot"], required: ["host", "snapshot"] }],
  [
    "host.exec",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "command",
        "cwd",
        "timeout_sec",
      ],
      required: ["command"],
    },
  ],
  [
    "host.commander.call",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "tool",
        "arguments",
      ],
      required: ["tool"],
    },
  ],
  [
    "host.commander.exec",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "command",
        "timeout_ms",
        "shell",
      ],
      required: ["command"],
    },
  ],
  [
    "host.commander.read_file",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "path",
        "offset",
        "length",
      ],
      required: ["path"],
    },
  ],
  [
    "host.commander.write_file",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "path",
        "content",
        "mode",
      ],
      required: ["path", "content"],
    },
  ],
  [
    "host.commander.list_dir",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "path",
        "depth",
      ],
      required: ["path"],
    },
  ],
  [
    "host.commander.process_list",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
      ],
      required: [],
    },
  ],
  [
    "host.commander.process_kill",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "transport_kind",
        "pid",
      ],
      required: ["pid"],
    },
  ],
  [
    "host.local_mcp.servers",
    {
      scopes: ["hosts:read"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "timeout_sec",
      ],
      required: [],
    },
  ],
  [
    "host.local_mcp.search",
    {
      scopes: ["hosts:read"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "query",
        "timeout_sec",
      ],
      required: ["query"],
    },
  ],
  [
    "host.local_mcp.call",
    {
      scopes: ["hosts:exec"],
      params: [
        "host",
        "pool",
        "session_id",
        "max_session_age_sec",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
        "server",
        "tool",
        "arguments",
        "timeout_sec",
      ],
      required: ["server", "tool"],
    },
  ],
  ["host.session.list", { scopes: ["hosts:read"], params: ["limit"], required: [] }],
  ["host.session.history", { scopes: ["hosts:read"], params: ["session_id", "limit"], required: ["session_id"] }],
  ["host.session.close", { scopes: ["hosts:write"], params: ["session_id"], required: ["session_id"] }],
  ["pool.list", { scopes: ["pools:read"], params: [], required: [] }],
  ["pool.get", { scopes: ["pools:read"], params: ["pool_id"], required: ["pool_id"] }],
  [
    "pool.create",
    {
      scopes: ["pools:write"],
      params: [
        "pool_id",
        "name",
        "description",
        "required_capabilities",
        "wanted_capabilities",
        "excluded_capabilities",
        "auto_enroll",
        "max_session_age_sec",
      ],
      required: ["name"],
    },
  ],
  [
    "pool.update",
    {
      scopes: ["pools:write"],
      params: [
        "pool_id",
        "name",
        "description",
        "enabled",
        "auto_enroll",
        "max_session_age_sec",
        "required_capabilities",
        "wanted_capabilities",
        "excluded_capabilities",
      ],
      required: ["pool_id"],
    },
  ],
  ["pool.delete", { scopes: ["pools:write"], params: ["pool_id"], required: ["pool_id"] }],
  [
    "pool.member.add",
    { scopes: ["pools:write"], params: ["pool_id", "host_id", "drained", "weight"], required: ["pool_id", "host_id"] },
  ],
  ["pool.member.remove", { scopes: ["pools:write"], params: ["pool_id", "host_id"], required: ["pool_id", "host_id"] }],
  [
    "pool.member.drain",
    { scopes: ["pools:write"], params: ["pool_id", "host_id", "drained"], required: ["pool_id", "host_id"] },
  ],
  ["pool.select_preview", { scopes: ["pools:read"], params: ["pool_id", "capability"], required: ["pool_id"] }],
  ["agent.models", { scopes: ["agents:read"], params: ["host", "pool", "session_id"], required: [] }],
  [
    "agent.run",
    {
      scopes: ["agents:run"],
      params: [
        "host",
        "pool",
        "session_id",
        "prompt",
        "model",
        "directory",
        "title",
        "watched_pid",
        "watched_pname",
        "allow_new_host",
        "allow_new",
        "allow_stale_session",
        "allow_invalidated_watch",
      ],
      required: ["prompt"],
    },
  ],
  ["agent.session.list", { scopes: ["agents:read"], params: ["host", "pool", "session_id"], required: [] }],
  [
    "agent.session.get",
    {
      scopes: ["agents:read"],
      params: ["host", "pool", "session_id", "agent_session_id"],
      required: ["agent_session_id"],
    },
  ],
  [
    "agent.session.messages",
    {
      scopes: ["agents:read"],
      params: ["host", "pool", "session_id", "agent_session_id"],
      required: ["agent_session_id"],
    },
  ],
  [
    "agent.session.prompt",
    {
      scopes: ["agents:run"],
      params: ["host", "pool", "session_id", "agent_session_id", "text", "model"],
      required: ["agent_session_id", "text"],
    },
  ],
  [
    "agent.session.interrupt",
    {
      scopes: ["agents:run"],
      params: ["host", "pool", "session_id", "agent_session_id", "force"],
      required: ["agent_session_id"],
    },
  ],
  ["fleet.remote.list", { scopes: ["fleet:remote"], params: [], required: [] }],
  ["fleet.remote.show", { scopes: ["fleet:remote"], params: ["name"], required: ["name"] }],
  ["fleet.remote.stats", { scopes: ["fleet:remote"], params: [], required: [] }],
  [
    "fleet.remote.add",
    {
      scopes: ["fleet:remote"],
      params: ["name", "host_id", "hostname", "display_name", "transports", "capabilities", "tags"],
      required: [],
    },
  ],
  ["fleet.remote.remove", { scopes: ["fleet:remote"], params: ["name"], required: ["name"] }],
  ["fleet.orgs.list", { scopes: ["fleet:orgs"], params: ["cached_only"], required: [] }],
  ["fleet.orgs.sync", { scopes: ["fleet:orgs"], params: [], required: [] }],
  ["fleet.deploy.registry", { scopes: ["fleet:deploy"], params: [], required: [] }],
  ["fleet.deploy.plan", { scopes: ["fleet:deploy"], params: ["paths"], required: ["paths"] }],
  ["fleet.cert.algorithms", { scopes: ["fleet:cert"], params: [], required: [] }],
  ["fleet.cert.profile", { scopes: ["fleet:cert"], params: ["role"], required: [] }],
  ["fleet.cert.inventory", { scopes: ["fleet:cert"], params: [], required: [] }],
  [
    "fleet.cert.explain",
    { scopes: ["fleet:cert"], params: ["pem", "stamp_sig", "public_key_b64url", "key_id"], required: [] },
  ],
  [
    "fleet.cert.verify",
    {
      scopes: ["fleet:cert"],
      params: ["provenance", "message", "encoding", "signature_b64url", "public_key_b64url", "key_id"],
      required: [],
    },
  ],
  ["fleet.cert.doctor", { scopes: ["fleet:cert"], params: [], required: [] }],
  ["fleet.agent.kinds", { scopes: ["fleet:read"], params: [], required: [] }],
  ["fleet.agent.doctor", { scopes: ["fleet:read"], params: [], required: [] }],
  ["fleet.agent.next", { scopes: ["fleet:read"], params: ["queue"], required: [] }],
  ["fleet.agent.shortlist.list", { scopes: ["fleet:read"], params: [], required: [] }],
  [
    "fleet.agent.shortlist.add",
    {
      scopes: ["fleet:queue"],
      params: ["id", "title", "repo", "issue_number", "task_id", "priority", "notes"],
      required: ["title"],
    },
  ],
  ["fleet.agent.shortlist.remove", { scopes: ["fleet:queue"], params: ["id"], required: ["id"] }],
  ["fleet.dispatch.status", { scopes: ["fleet:dispatch"], params: [], required: [] }],
  [
    "fleet.dispatch.launch",
    {
      scopes: ["fleet:dispatch"],
      params: [
        "repo",
        "workflow_id",
        "ref",
        "inputs",
        "host",
        "pool",
        "session_id",
        "transport_kind",
        "command",
        "cwd",
        "env",
      ],
      required: [],
    },
  ],
  [
    "fleet.dispatch.enqueue",
    {
      scopes: ["fleet:dispatch"],
      params: ["queue", "repo", "title", "body", "priority", "dedupe_key", "platform", "payload"],
      required: [],
    },
  ],
  ["fleet.dispatch_test.status", { scopes: ["fleet:dispatch"], params: [], required: [] }],
  ["fleet.dispatch_test.scan", { scopes: ["fleet:dispatch"], params: ["repo", "workflow_id"], required: [] }],
  [
    "fleet.dispatch_test.submit",
    { scopes: ["fleet:dispatch"], params: ["repo", "profile", "workflow_id", "ref", "inputs"], required: ["repo"] },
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

/**
 * Resolve the MCPX client registry for private service-binding authority RPCs
 * (`exchange`, `discover`, `authorize`, `authenticateHostClient`).
 *
 * Preserves the explicit Google-owner pin when `PM_MCPX_OWNER_*` vars are set
 * (and fails closed if partially set). When `PM_MCPX_OWNER_*` are unset, resolves
 * the active owner account for `PM_BROWSER_BINDING_ID` from `TENANCY_DB` and
 * verifies a live `"owner"` role grant. The returned fallback registry carries
 * empty `providerSub` and `issuer` so `canManage()` always returns `false`
 * (authority-only, never usable for browser management).
 */
export async function configuredMcpxAuthorityRegistry(env: McpxPmConfiguration): Promise<McpxClientRegistry | null> {
  if (env.PM_MCPX_AUTHORITY !== "enabled" || !env.PM_AUTH_DB) return null;
  const explicit = configuredMcpxRegistry(env);
  if (explicit) return explicit;
  const hasPartialOwner = Boolean(env.PM_MCPX_OWNER_ACCOUNT || env.PM_MCPX_OWNER_BINDING || env.PM_MCPX_OWNER_SUB);
  if (hasPartialOwner) return null;
  if (!env.TENANCY_DB) return null;
  const pinnedBinding = typeof env.PM_BROWSER_BINDING_ID === "string" ? env.PM_BROWSER_BINDING_ID.trim() : "";
  if (!pinnedBinding) return null;
  try {
    const bindingRow = await env.TENANCY_DB.prepare(
      `SELECT binding.account_id AS account_id
       FROM binding
       JOIN account ON account.account_id = binding.account_id
       WHERE binding.binding_id = ?
         AND binding.status = 'active'
         AND account.state = 'active'
       LIMIT 1`,
    )
      .bind(pinnedBinding)
      .all<{ account_id: string }>();
    if (bindingRow.success !== true || !Array.isArray(bindingRow.results)) return null;
    const accountId = bindingRow.results[0]?.account_id;
    if (typeof accountId !== "string" || accountId.length === 0) return null;
    const roles = await createD1LivePrincipalResolver(env.TENANCY_DB, "cf-access").loadRoles(accountId, pinnedBinding);
    if (!roles.includes("owner")) return null;
    return new McpxClientRegistry(
      env.PM_AUTH_DB,
      { accountId, bindingId: pinnedBinding, providerSub: "", issuer: "" },
      MCPX_ADMIN_CATALOG,
    );
  } catch {
    return null;
  }
}
