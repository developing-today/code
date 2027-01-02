// Fleet MCP namespace routing (`fleet.*` -> fleet-hosted) for the mcpx Worker
// (#32235, Milestone M6 / F28, Interface Contracts IC-2 & IC-3).
//
// Security invariants:
//   1. Authorization is checked server-side strictly against the verified
//      TokenRecord from authenticateAccessToken (src/oauth.ts) BEFORE
//      contacting fleet-hosted or the laptop bridge.
//   2. Required scope AND capabilityCovers(token.capabilities, toolName) AND
//      exact repository match in token.repos (no wildcard escalation) are
//      enforced on every `fleet.*` call.
//   3. Forbidden tools (shell/exec/secret export/label writes/project writes)
//      and unknown `fleet.*` tools are always refused with 403 / -32003
//      (`forbidden_capability`) without touching upstream.
//   4. Caller-supplied `caller` objects inside arguments and untrusted headers
//      (`x-fleet-*`, `x-mcp-*`) are strictly ignored/stripped; the `caller`
//      sent to fleet-hosted is constructed solely from TokenRecord.
//   5. Raw OAuth bearer tokens and FLEET_HOSTED_SERVICE_TOKEN are never
//      forwarded in user payloads or echoed in errors/responses.
//   6. If FLEET_HOSTED_SERVICE_TOKEN or upstream target (FLEET_HOSTED_BASE /
//      FLEET_HOSTED service binding) is unconfigured, `fleet.*` requests fail
//      closed with 503 (`fleet_hosted_unconfigured`) and never fall through to
//      the laptop bridge.

import {
  applyOidcArgDefaults,
  freezeOidcClaims,
  sanitizeAndInjectOidcClaims,
  type OidcClaims,
} from "../../../hosted-primitives/src/authz";
import { evaluateMcpxAuthz, extractTenantFromArgs, principalFromTokenRecord } from "./authz-adapter";
import { capabilityCovers, parseScopeSet, type JsonRpcMessage } from "./filter";
import type { TokenRecord } from "./oauth";

export interface FleetHostedEnv {
  FLEET_HOSTED_BASE?: string;
  FLEET_HOSTED_SERVICE_TOKEN?: string;
  FLEET_HOSTED?: Fetcher;
}

export const FLEET_SCOPES = [
  "fleet:read",
  "fleet:queue",
  "fleet:queue:admin",
  "fleet:test",
  "fleet:issue:write",
  "fleet:pr:write",
  "fleet:pr:merge",
  "fleet:secrets:meta",
  "fleet:secrets:write",
  "fleet:oidc:admin",
  "fleet:bridge",
  "fleet:kv",
  "fleet:decisions",
  "fleet:feed",
  "fleet:github:admin",
  "fleet:dispatch",
  "fleet:orgs",
  "fleet:deploy",
  "fleet:cert",
  "fleet:remote",
  "hosts:read",
  "hosts:write",
  "hosts:exec",
  "hosts:admin",
  "pools:read",
  "pools:write",
  "agents:read",
  "agents:run",
  "ai:read",
  "ai:run",
] as const;

export type FleetScope = (typeof FLEET_SCOPES)[number];

const FLEET_SCOPE_SET = new Set<string>(FLEET_SCOPES);

const FLEET_SECRETS_ALLOWED_TOOLS = new Set<string>([
  "fleet.secrets.list",
  "fleet.secrets.exists",
  "fleet.secrets.sync_status",
  "fleet.secrets.sync",
]);

export const FLEET_EXEC_ALLOWED_TOOLS: ReadonlySet<string> = new Set<string>(["host.exec", "host.commander.exec"]);

export const FLEET_ACTIONS_EXEC_ALLOWED_TOOLS: ReadonlySet<string> = new Set<string>([
  "fleet.actions.exec.open",
  "fleet.actions.exec.bind",
  "fleet.actions.exec.command",
  "fleet.actions.exec.stream",
  "fleet.actions.exec.renew",
  "fleet.actions.exec.extend_request",
  "fleet.actions.exec.extend_decide",
  "fleet.actions.exec.close",
  "fleet.actions.exec.session_create",
  "fleet.actions.exec.session_get",
  "fleet.actions.exec.session_list",
]);
const ALLOWED_FLEET_CAP_PREFIXES = ["fleet.", "host.", "pool.", "agent."] as const;

export const FLEET_TOOL_REQUIRED_SCOPES: Readonly<Record<string, FleetScope>> = {
  // fleet:read (31)
  "fleet.enrollment.status": "fleet:read",
  "fleet.replica.repos": "fleet:read",
  "fleet.repo.branches.list": "fleet:read",
  "fleet.repo.pulls.list": "fleet:read",
  "fleet.repo.pulls.get": "fleet:read",
  "fleet.repo.pulls.diff": "fleet:read",
  "fleet.repo.pulls.comments.list": "fleet:read",
  "fleet.repo.pulls.reviews.list": "fleet:read",
  "fleet.repo.checks.list": "fleet:read",
  "fleet.repo.issues.get": "fleet:read",
  "fleet.repo.issues.list": "fleet:read",
  "fleet.repo.issues.comments.list": "fleet:read",
  "fleet.repo.issues.graph": "fleet:read",
  "fleet.repo.commits.list": "fleet:read",
  "fleet.repo.commits.get": "fleet:read",
  "fleet.repo.compare": "fleet:read",
  "fleet.repo.file.get": "fleet:read",
  "fleet.repo.tree": "fleet:read",
  "fleet.repo.metadata": "fleet:read",
  "fleet.repo.labels.list": "fleet:read",
  "fleet.repo.milestones.list": "fleet:read",
  "fleet.repo.assignees.list": "fleet:read",
  "fleet.repo.releases.list": "fleet:read",
  "fleet.repo.tags.list": "fleet:read",
  "fleet.github.search": "fleet:read",
  "fleet.github.rate_limit": "fleet:read",
  "fleet.query": "fleet:read",
  "fleet.sessions.resolve": "fleet:read",
  "fleet.sessions.resume": "fleet:read",
  "fleet.ingestion.backfill.runs": "fleet:read",
  "fleet.ingestion.divergence": "fleet:read",
  // fleet:pr:write (11)
  "fleet.repo.branch.create": "fleet:pr:write",
  "fleet.repo.file.put": "fleet:pr:write",
  "fleet.repo.commit.create": "fleet:pr:write",
  "fleet.repo.commits.push": "fleet:pr:write",
  "fleet.repo.patch.apply": "fleet:pr:write",
  "fleet.repo.git.push": "fleet:pr:write",
  "fleet.repo.branch.delete": "fleet:pr:write",
  "fleet.pr.create": "fleet:pr:write",
  "fleet.pr.update": "fleet:pr:write",
  "fleet.pr.comment": "fleet:pr:write",
  "fleet.pr.review": "fleet:pr:write",
  // fleet:pr:merge (1)
  "fleet.pr.merge": "fleet:pr:merge",
  // fleet:issue:write (5)
  "fleet.issue.create": "fleet:issue:write",
  "fleet.issue.update": "fleet:issue:write",
  "fleet.issue.comment": "fleet:issue:write",
  "fleet.issue.labels.update": "fleet:issue:write",
  "fleet.issue.assignees.set": "fleet:issue:write",
  // fleet:github:admin (1)
  "fleet.repo.milestones.create": "fleet:github:admin",
  // fleet:queue (32)
  "fleet.queue.enqueue": "fleet:queue",
  "fleet.queue.claim": "fleet:queue",
  "fleet.queue.status": "fleet:queue",
  "fleet.queue.readback": "fleet:queue",
  "fleet.queue.verb": "fleet:queue",
  "fleet.queue.list": "fleet:queue",
  "fleet.queue.show": "fleet:queue",
  "fleet.queue.health": "fleet:queue",
  "fleet.queue.timeline": "fleet:queue",
  "fleet.queue.meta": "fleet:queue",
  "fleet.queue.staleness": "fleet:queue",
  "fleet.queue.needs_user": "fleet:queue",
  "fleet.queue.signal_count": "fleet:queue",
  "fleet.queue.lane_share_rows": "fleet:queue",
  "fleet.queue.outbox.list": "fleet:queue",
  "fleet.queue.outbox.metrics": "fleet:queue",
  "fleet.queue.note.list": "fleet:queue",
  "fleet.queue.note.add": "fleet:queue",
  "fleet.queue.link.list": "fleet:queue",
  "fleet.queue.link.add": "fleet:queue",
  "fleet.queue.stack.list": "fleet:queue",
  "fleet.queue.heartbeat": "fleet:queue",
  "fleet.queue.checkpoint": "fleet:queue",
  "fleet.queue.park": "fleet:queue",
  "fleet.queue.release": "fleet:queue",
  "fleet.queue.wake": "fleet:queue",
  "fleet.queue.block": "fleet:queue",
  "fleet.queue.unblock": "fleet:queue",
  "fleet.queue.fail": "fleet:queue",
  "fleet.queue.complete": "fleet:queue",
  "fleet.sessions.open": "fleet:queue",
  "fleet.sessions.close": "fleet:queue",
  // fleet:queue:admin (9)
  "fleet.queue.cancel": "fleet:queue:admin",
  "fleet.queue.revive": "fleet:queue:admin",
  "fleet.queue.reprioritize": "fleet:queue:admin",
  "fleet.queue.repair": "fleet:queue:admin",
  "fleet.queue.lane": "fleet:queue:admin",
  "fleet.sync.queue_github": "fleet:queue:admin",
  "fleet.sync.project": "fleet:queue:admin",
  "fleet.ingestion.sweep": "fleet:queue:admin",
  "fleet.ingestion.backfill": "fleet:queue:admin",
  // fleet:secrets:meta (3)
  "fleet.secrets.list": "fleet:secrets:meta",
  "fleet.secrets.exists": "fleet:secrets:meta",
  "fleet.secrets.sync_status": "fleet:secrets:meta",
  // fleet:secrets:write (1)
  "fleet.secrets.sync": "fleet:secrets:write",
  // fleet:oidc:admin (3)
  "fleet.oidc.grants.list": "fleet:oidc:admin",
  "fleet.oidc.grants.upsert": "fleet:oidc:admin",
  "fleet.oidc.grants.delete": "fleet:oidc:admin",
  // fleet:test (9)
  "fleet.workflow.dispatch": "fleet:test",
  "fleet.test.dispatch": "fleet:test",
  "fleet.test.status": "fleet:test",
  "fleet.test.logs": "fleet:test",
  "fleet.test.artifacts.list": "fleet:test",
  "fleet.actions.workflows.list": "fleet:test",
  "fleet.actions.runs.list": "fleet:test",
  "fleet.actions.runs.rerun": "fleet:test",
  "fleet.actions.runs.cancel": "fleet:test",
  // fleet:decisions (9)
  "fleet.decisions.sets.list": "fleet:decisions",
  "fleet.decisions.sets.get": "fleet:decisions",
  "fleet.decisions.sets.create": "fleet:decisions",
  "fleet.decisions.sets.retire": "fleet:decisions",
  "fleet.decisions.import": "fleet:decisions",
  "fleet.decisions.draft.get": "fleet:decisions",
  "fleet.decisions.draft.put": "fleet:decisions",
  "fleet.decisions.drafts.list": "fleet:decisions",
  "fleet.decisions.feed": "fleet:decisions",
  // fleet:feed (4)
  "fleet.feed.get": "fleet:feed",
  "fleet.feed.health": "fleet:feed",
  "fleet.feed.publish": "fleet:feed",
  "fleet.feed.ainventory_sources": "fleet:feed",
  // fleet:bridge (3)
  "fleet.bridge.agents": "fleet:bridge",
  "fleet.bridge.messages": "fleet:bridge",
  "fleet.bridge.send": "fleet:bridge",
  // fleet:kv (3)
  "fleet.kv.pipeline": "fleet:kv",
  "fleet.kv.memberships": "fleet:kv",
  "fleet.kv.namespace_owners": "fleet:kv",
  // Extended multi-host, pool, agent, and fleet parity tools
  "host.list": "hosts:read",
  "host.get": "hosts:read",
  "host.create": "hosts:write",
  "host.checkin": "hosts:write",
  "host.update": "hosts:write",
  "host.purpose.set": "hosts:write",
  "host.capability.set": "hosts:write",
  "host.transport.set": "hosts:admin",
  "host.delete": "hosts:admin",
  "host.selftest": "hosts:exec",
  "host.configure": "hosts:admin",
  "host.telemetry.get": "hosts:read",
  "host.telemetry.history": "hosts:read",
  "host.telemetry.ingest": "hosts:write",
  "host.exec": "hosts:exec",
  "host.commander.call": "hosts:exec",
  "host.commander.exec": "hosts:exec",
  "host.commander.read_file": "hosts:exec",
  "host.commander.write_file": "hosts:exec",
  "host.commander.list_dir": "hosts:exec",
  "host.commander.process_list": "hosts:exec",
  "host.commander.process_kill": "hosts:exec",
  "ai.rerank": "ai:run",
  "ai.embed": "ai:run",
  "ai.decision": "ai:run",
  "ai.batch_submit": "ai:run",
  "ai.batch_retrieve": "ai:read",
  "ai.usage": "ai:read",
  "ai.pool": "ai:read",
  "ai.pool_set": "ai:run",
  "ai.providers": "ai:read",
  "ai.queries": "ai:read",
  "ai.events": "ai:read",
  "host.local_mcp.servers": "hosts:read",
  "host.local_mcp.search": "hosts:read",
  "host.local_mcp.call": "hosts:exec",
  "host.session.list": "hosts:read",
  "host.session.history": "hosts:read",
  "host.session.close": "hosts:write",
  "pool.list": "pools:read",
  "pool.get": "pools:read",
  "pool.create": "pools:write",
  "pool.update": "pools:write",
  "pool.delete": "pools:write",
  "pool.member.add": "pools:write",
  "pool.member.remove": "pools:write",
  "pool.member.drain": "pools:write",
  "pool.select_preview": "pools:read",
  "agent.models": "agents:read",
  "agent.run": "agents:run",
  "agent.session.list": "agents:read",
  "agent.session.get": "agents:read",
  "agent.session.messages": "agents:read",
  "agent.session.prompt": "agents:run",
  "agent.session.interrupt": "agents:run",
  "fleet.remote.list": "fleet:remote",
  "fleet.remote.show": "fleet:remote",
  "fleet.remote.stats": "fleet:remote",
  "fleet.remote.add": "fleet:remote",
  "fleet.remote.remove": "fleet:remote",
  "fleet.orgs.list": "fleet:orgs",
  "fleet.orgs.sync": "fleet:orgs",
  "fleet.deploy.registry": "fleet:deploy",
  "fleet.deploy.plan": "fleet:deploy",
  "fleet.cert.algorithms": "fleet:cert",
  "fleet.cert.profile": "fleet:cert",
  "fleet.cert.inventory": "fleet:cert",
  "fleet.cert.explain": "fleet:cert",
  "fleet.cert.verify": "fleet:cert",
  "fleet.cert.doctor": "fleet:cert",
  "fleet.agent.kinds": "fleet:read",
  "fleet.agent.doctor": "fleet:read",
  "fleet.agent.next": "fleet:read",
  "fleet.agent.shortlist.list": "fleet:read",
  "fleet.agent.shortlist.add": "fleet:queue",
  "fleet.agent.shortlist.remove": "fleet:queue",
  "fleet.dispatch.status": "fleet:dispatch",
  "fleet.dispatch.launch": "fleet:dispatch",
  "fleet.dispatch.enqueue": "fleet:dispatch",
  "fleet.dispatch_test.status": "fleet:dispatch",
  "fleet.dispatch_test.scan": "fleet:dispatch",
  "fleet.dispatch_test.submit": "fleet:dispatch",
};

/**
 * Exact set of `fleet.*` tools with `requiresRepo: true` in
 * `pkgs/fleet/hosted-worker/src/mcp-tools.ts`. Used to scope OIDC `repo`
 * argument defaulting so repo-less tools never receive a spurious `repo` arg.
 */
export const FLEET_TOOLS_REQUIRING_REPO: ReadonlySet<string> = new Set<string>([
  "fleet.repo.branches.list",
  "fleet.repo.pulls.list",
  "fleet.repo.pulls.get",
  "fleet.repo.pulls.diff",
  "fleet.repo.issues.list",
  "fleet.repo.issues.get",
  "fleet.repo.commits.list",
  "fleet.repo.commits.get",
  "fleet.repo.file.get",
  "fleet.repo.branch.create",
  "fleet.repo.file.put",
  "fleet.repo.commit.create",
  "fleet.repo.commits.push",
  "fleet.repo.patch.apply",
  "fleet.repo.git.push",
  "fleet.repo.branch.delete",
  "fleet.workflow.dispatch",
  "fleet.repo.pulls.comments.list",
  "fleet.repo.pulls.reviews.list",
  "fleet.repo.checks.list",
  "fleet.repo.issues.comments.list",
  "fleet.repo.issues.graph",
  "fleet.repo.labels.list",
  "fleet.queue.enqueue",
  "fleet.queue.claim",
  "fleet.test.dispatch",
  "fleet.test.status",
  "fleet.test.logs",
  "fleet.test.artifacts.list",
  "fleet.issue.create",
  "fleet.issue.update",
  "fleet.issue.comment",
  "fleet.pr.create",
  "fleet.pr.update",
  "fleet.pr.comment",
  "fleet.pr.review",
  "fleet.pr.merge",
  "fleet.repo.metadata",
  "fleet.issue.labels.update",
  "fleet.repo.milestones.list",
  "fleet.repo.milestones.create",
  "fleet.repo.assignees.list",
  "fleet.issue.assignees.set",
  "fleet.repo.releases.list",
  "fleet.repo.tags.list",
  "fleet.repo.compare",
  "fleet.repo.tree",
  "fleet.actions.workflows.list",
  "fleet.actions.runs.list",
  "fleet.actions.runs.rerun",
  "fleet.actions.runs.cancel",
]);

const EXACT_REPO_PATTERN = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;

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

// JSON-RPC application error codes used by the Fleet MCP router.
export const JSONRPC_FORBIDDEN_CODE = -32003;
export const JSONRPC_UNAVAILABLE_CODE = -32000;
export const JSONRPC_INVALID_PARAMS_CODE = -32602;
export const JSONRPC_METHOD_NOT_FOUND_CODE = -32601;

// User/model-facing name (Drew, 2027-01-01): "Developing MCP".
// "mcpx" is an internal detail and stays in code/package names only.
export const MCP_SERVER_INFO = {
  name: "developing-today-mcp",
  title: "Developing MCP",
  version: "0.2.0",
} as const;

export const SUPPORTED_PROTOCOL_VERSIONS = ["2025-03-26", "2025-06-18", "2025-11-25"] as const;
export type McpProtocolVersion = (typeof SUPPORTED_PROTOCOL_VERSIONS)[number];
export const DEFAULT_PROTOCOL_VERSION: McpProtocolVersion = "2025-11-25";
export const MCP_TOOLS_CAPABILITY = { listChanged: false } as const;

// Sent on initialize so a freshly connected client knows how to use
// this server without the owner teaching it by hand. Keep short:
// this text rides in every conversation's context.
export const MCP_SERVER_INSTRUCTIONS = [
  "Developing MCP (developing.today) is Drew's fleet tool server. Tools are grouped by namespace:",
  "fleet (queue, repos, PRs, secrets metadata, deploys), host/pool/agent (machines),",
  "cf (Cloudflare), turso (databases), atlas (search), launchpad (app catalog),",
  "id (identity graph), pm (project manager), git.replica (read-only git mirror).",
  "Your tool list contains exactly what the owner granted on the consent page;",
  "a tool that is not listed was not granted — do not retry or work around it,",
  "tell the owner which tool you need so they can re-consent.",
  "If mcpx_search / mcpx_catalog / mcpx_namespaces are present, use them to find",
  "bridge tools by keyword, then call through mcpx_call (or mcpx_batch for several).",
  "A refusal naming a missing scope or capability means the grant does not cover",
  "that call; report it in plain words instead of retrying variants.",
  "Prefer read tools first; writes that merge, deploy, run host commands, or touch",
  "secrets need explicit owner intent in the conversation.",
].join(" ");

export function negotiateProtocolVersion(params: unknown): McpProtocolVersion {
  if (!isRecord(params)) return DEFAULT_PROTOCOL_VERSION;
  const supplied = typeof params["protocolVersion"] === "string" ? params["protocolVersion"].trim() : "";
  return (SUPPORTED_PROTOCOL_VERSIONS as readonly string[]).includes(supplied)
    ? (supplied as McpProtocolVersion)
    : DEFAULT_PROTOCOL_VERSION;
}

export interface McpToolSchema {
  name: string;
  description?: string;
  inputSchema?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface FleetToolEnvelope {
  ok: boolean;
  tool?: string;
  source?: string;
  stale?: boolean;
  generated_at?: string;
  read_only_mode?: boolean;
  rate_limit?: { remaining: number; limit: number; reset_at: string | null } | null;
  idempotency_key?: string;
  idempotent_replay?: boolean;
  data?: unknown;
  [key: string]: unknown;
}

export interface BoundFleetCaller {
  agent_id: string;
  seat: string;
  scopes: FleetScope[];
  repos: string[];
  capabilities: string[];
  oidc_issuer?: string;
  oidc_claims?: OidcClaims;
}

export type FleetAuthzResult =
  | { ok: true; requiredScope: FleetScope; repo?: string }
  | {
      ok: false;
      status: 400 | 403;
      error: "forbidden_capability" | "insufficient_scope" | "invalid_args";
      message: string;
    };

export interface FleetRouteOutcome {
  status: number;
  message: JsonRpcMessage | null;
  extraHeaders?: Record<string, string>;
}

interface FleetUpstreamTarget {
  baseUrl: string;
  serviceToken: string;
  fetcher: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isExactRepo(value: string): boolean {
  if (!EXACT_REPO_PATTERN.test(value)) return false;
  if (value.includes("..")) return false;
  return true;
}

const INVISIBLE_FORMAT_RE = /[\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/g;

export function normalizeToolName(toolName: string): string {
  return toolName.replace(INVISIBLE_FORMAT_RE, "").trim().toLowerCase();
}

export function isForbiddenFleetTool(toolName: string): boolean {
  const normalized = normalizeToolName(toolName);
  if (!normalized) return true;
  if (FLEET_SECRETS_ALLOWED_TOOLS.has(normalized)) return false;
  if (FLEET_EXEC_ALLOWED_TOOLS.has(normalized) || FLEET_ACTIONS_EXEC_ALLOWED_TOOLS.has(normalized)) return false;
  return FORBIDDEN_TOOL_PATTERNS.some((re) => re.test(normalized));
}

export function isFleetToolName(toolName: unknown): toolName is string {
  if (typeof toolName !== "string") return false;
  const n = normalizeToolName(toolName);
  return n.startsWith("fleet.") || n.startsWith("host.") || n.startsWith("pool.") || n.startsWith("agent.");
}

const HOST_POOL_AGENT_SCOPES = [
  "hosts:read",
  "hosts:write",
  "hosts:exec",
  "hosts:admin",
  "pools:read",
  "pools:write",
  "agents:read",
  "agents:run",
  "ai:read",
  "ai:run",
] as const;

export function hasAnyFleetScope(token: TokenRecord): boolean {
  const scopes = parseScopeSet(token.scope);
  return FLEET_SCOPES.some((scope) => scopes.has(scope)) || HOST_POOL_AGENT_SCOPES.some((scope) => scopes.has(scope));
}

export function hasBridgeScope(token: TokenRecord): boolean {
  return parseScopeSet(token.scope).has("mcpx");
}

export function fleetScopesFromToken(token: TokenRecord): FleetScope[] {
  const scopes = parseScopeSet(token.scope);
  const out: FleetScope[] = [];
  for (const s of FLEET_SCOPES) {
    if (scopes.has(s)) out.push(s);
  }
  return out;
}

export function exactReposFromToken(token: TokenRecord): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const repo of token.repos ?? []) {
    if (typeof repo !== "string") continue;
    const trimmed = repo.trim();
    if (!trimmed || trimmed === "*" || !isExactRepo(trimmed)) continue;
    if (!seen.has(trimmed)) {
      seen.add(trimmed);
      out.push(trimmed);
    }
  }
  return out;
}

export function fleetCapabilitiesFromToken(token: TokenRecord): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const cap of token.capabilities ?? []) {
    if (typeof cap !== "string") continue;
    const trimmed = cap.trim();
    if (!trimmed || trimmed === "*" || trimmed === "ns:*") continue;
    if (!ALLOWED_FLEET_CAP_PREFIXES.some((prefix) => trimmed.startsWith(prefix) && trimmed.length > prefix.length)) {
      continue;
    }
    if (!seen.has(trimmed)) {
      seen.add(trimmed);
      out.push(trimmed);
    }
  }
  return out;
}

export function buildBoundFleetCaller(token: TokenRecord): BoundFleetCaller {
  const oidcClaims = token.oidc_claims ? freezeOidcClaims(token.oidc_claims as Record<string, unknown>) : undefined;
  return {
    agent_id: token.agent_id,
    seat: token.seat,
    scopes: fleetScopesFromToken(token),
    repos: exactReposFromToken(token),
    capabilities: fleetCapabilitiesFromToken(token),
    ...(token.oidc_issuer ? { oidc_issuer: token.oidc_issuer } : {}),
    ...(oidcClaims ? { oidc_claims: oidcClaims } : {}),
  };
}

export function isFleetToolPermitted(token: TokenRecord, toolName: string): boolean {
  if (isForbiddenFleetTool(toolName)) return false;
  const requiredScope = FLEET_TOOL_REQUIRED_SCOPES[toolName];
  if (!requiredScope) return false;
  const scopes = parseScopeSet(token.scope);
  if (!scopes.has(requiredScope)) return false;
  const caps = fleetCapabilitiesFromToken(token);
  return caps.some((cap) => capabilityCovers(cap, toolName));
}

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

export function authorizeFleetToolCall(
  token: TokenRecord,
  toolName: string,
  args: Record<string, unknown>,
): FleetAuthzResult {
  const trimmedTool = toolName.trim();
  if (!trimmedTool || isForbiddenFleetTool(trimmedTool)) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `tool ${trimmedTool || "<empty>"} is forbidden on the Fleet MCP surface`,
    };
  }

  const requiredScope = FLEET_TOOL_REQUIRED_SCOPES[trimmedTool];
  if (!requiredScope) {
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `unknown or disallowed Fleet tool: ${trimmedTool}`,
    };
  }

  const allowedRepos = exactReposFromToken(token);
  const principal = principalFromTokenRecord(token, {
    ownerVerified: true,
    capabilitiesMode: "explicit",
  });
  const effectiveArgs = applyOidcArgDefaults(
    args,
    principal.verifiedClaims,
    FLEET_TOOLS_REQUIRING_REPO.has(trimmedTool) ? ["repo"] : [],
  );
  let validatedRepo: string | undefined;

  if (effectiveArgs["repo"] !== undefined) {
    if (typeof effectiveArgs["repo"] !== "string" || !effectiveArgs["repo"].trim()) {
      return {
        ok: false,
        status: 400,
        error: "invalid_args",
        message: "args.repo must be a non-empty owner/repo string",
      };
    }
    const candidate = effectiveArgs["repo"].trim();
    if (candidate === "*" || candidate.includes("*") || !isExactRepo(candidate)) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: `repository "${candidate}" is invalid or wildcarded`,
      };
    }
    validatedRepo = candidate;
  }

  const decision = evaluateMcpxAuthz(principal, {
    requiredScope,
    capability: trimmedTool,
    repo: validatedRepo,
    requireRepoAllowlist: validatedRepo !== undefined,
    tenant: extractTenantFromArgs(args),
  });
  if (!decision.allowed) {
    if (decision.reason.startsWith("missing_scope:")) {
      return {
        ok: false,
        status: 403,
        error: "insufficient_scope",
        message: `tool ${trimmedTool} requires scope "${requiredScope}"`,
      };
    }
    if (decision.reason.startsWith("missing_capability:")) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: `token capabilities do not authorize ${trimmedTool}`,
      };
    }
    if (decision.reason === "repo_allowlist_required" || decision.reason.startsWith("repo_denied:")) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: `token is not authorized for repository "${validatedRepo ?? ""}"`,
      };
    }
    return {
      ok: false,
      status: 403,
      error: "forbidden_capability",
      message: `authorization denied: ${decision.reason}`,
    };
  }

  // Prevent smuggling a different repository inside fleet.queue.enqueue packet payloads
  // (including payload.implementation_repo and nested payload.packet.* fields).
  if (trimmedTool === "fleet.queue.enqueue" && isRecord(args["packet"])) {
    const nestedRepos: string[] = [];
    const invalidNested = collectPacketRepos(args["packet"], nestedRepos);
    if (invalidNested) {
      return {
        ok: false,
        status: 403,
        error: "forbidden_capability",
        message: invalidNested,
      };
    }
    for (const nestedRepo of nestedRepos) {
      if (nestedRepo !== validatedRepo || !allowedRepos.includes(nestedRepo)) {
        return {
          ok: false,
          status: 403,
          error: "forbidden_capability",
          message: `packet repo "${nestedRepo}" does not match authorized args.repo`,
        };
      }
    }
  }

  return { ok: true, requiredScope, repo: validatedRepo };
}

export function resolveFleetUpstream(env: FleetHostedEnv): FleetUpstreamTarget | null {
  const serviceToken = typeof env.FLEET_HOSTED_SERVICE_TOKEN === "string" ? env.FLEET_HOSTED_SERVICE_TOKEN.trim() : "";
  if (!serviceToken) return null;

  const rawBase = typeof env.FLEET_HOSTED_BASE === "string" ? env.FLEET_HOSTED_BASE.trim() : "";
  if (env.FLEET_HOSTED) {
    let baseUrl = "https://fleet-hosted.internal";
    if (rawBase) {
      try {
        baseUrl = new URL(rawBase).origin;
      } catch {
        return null;
      }
    }
    return {
      baseUrl,
      serviceToken,
      fetcher: (input, init) => env.FLEET_HOSTED!.fetch(input, init),
    };
  }

  if (!rawBase) return null;
  try {
    const parsed = new URL(rawBase);
    if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
    return {
      baseUrl: parsed.href.endsWith("/") ? parsed.href.slice(0, -1) : parsed.href,
      serviceToken,
      fetcher: (input, init) => fetch(input, init),
    };
  } catch {
    return null;
  }
}

export function isFleetHostedConfigured(env: FleetHostedEnv): boolean {
  return resolveFleetUpstream(env) !== null;
}

export function extractBearerSecret(request: Request): string | null {
  const header = request.headers.get("authorization");
  if (!header) return null;
  const match = header.match(/^Bearer\s+(.+)$/i);
  if (!match) return null;
  const value = match[1].trim();
  return value || null;
}

export function scrubSecrets(text: string, secrets: readonly (string | null | undefined)[]): string {
  let out = text;
  for (const secret of secrets) {
    if (!secret || secret.length < 4) continue;
    out = out.replaceAll(secret, "[REDACTED]");
  }
  return out;
}

function buildFleetErrorMessage(
  id: unknown,
  code: number,
  message: string,
  data: Record<string, unknown>,
  secrets: readonly (string | null | undefined)[],
): JsonRpcMessage {
  return {
    jsonrpc: "2.0",
    id: id ?? null,
    error: {
      code,
      message: scrubSecrets(message, secrets),
      data,
    },
  };
}

function sanitizeJsonValue(value: unknown, secrets: readonly (string | null | undefined)[]): unknown {
  if (typeof value === "string") return scrubSecrets(value, secrets);
  if (Array.isArray(value)) return value.map((item) => sanitizeJsonValue(item, secrets));
  if (isRecord(value)) {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      if (k === "__proto__" || k === "constructor" || k === "prototype") continue;
      const scrubbedKey = scrubSecrets(k, secrets);
      if (scrubbedKey === "__proto__" || scrubbedKey === "constructor" || scrubbedKey === "prototype") continue;
      out[scrubbedKey] = sanitizeJsonValue(v, secrets);
    }
    return out;
  }
  return value;
}

function fleetUnconfiguredOutcome(id: unknown): FleetRouteOutcome {
  return {
    status: 503,
    extraHeaders: { "cache-control": "no-store" },
    message: {
      jsonrpc: "2.0",
      id: id ?? null,
      error: {
        code: JSONRPC_UNAVAILABLE_CODE,
        message: "fleet-hosted upstream is not configured",
        data: {
          error: "fleet_hosted_unconfigured",
          status: 503,
          source: "unavailable",
          stale: true,
          read_only_mode: true,
        },
      },
    },
  };
}

export type FleetToolsListResult =
  | { ok: true; tools: McpToolSchema[] }
  | { ok: false; status: number; error: string; message: string };

export async function fetchAuthorizedFleetTools(
  env: FleetHostedEnv,
  token: TokenRecord,
  rawOAuthToken: string | null,
): Promise<FleetToolsListResult> {
  const upstream = resolveFleetUpstream(env);
  if (!upstream) {
    return {
      ok: false,
      status: 503,
      error: "fleet_hosted_unconfigured",
      message: "fleet-hosted upstream is not configured",
    };
  }

  const bound = buildBoundFleetCaller(token);
  const secrets = [upstream.serviceToken, rawOAuthToken];
  const url = new URL(`${upstream.baseUrl}/v1/mcp/tools`);
  if (bound.scopes.length > 0) url.searchParams.set("scopes", bound.scopes.join(","));
  if (bound.repos.length > 0) url.searchParams.set("repos", bound.repos.join(","));
  if (bound.capabilities.length > 0) url.searchParams.set("capabilities", bound.capabilities.join(","));

  let resp: Response;
  try {
    // Construct clean headers: never forward caller auth, cookies, or x-fleet-*/x-mcp-* headers.
    resp = await upstream.fetcher(url.toString(), {
      method: "GET",
      headers: {
        accept: "application/json",
        authorization: `Bearer ${upstream.serviceToken}`,
      },
    });
  } catch {
    return {
      ok: false,
      status: 503,
      error: "fleet_hosted_unavailable",
      message: "fleet-hosted upstream is unreachable",
    };
  }

  let parsed: unknown;
  try {
    parsed = await resp.json();
  } catch {
    return {
      ok: false,
      status: 502,
      error: "fleet_hosted_invalid_response",
      message: "fleet-hosted returned a non-JSON response",
    };
  }

  if (!resp.ok) {
    const rec = isRecord(parsed) ? parsed : {};
    const errCode = typeof rec["error"] === "string" ? scrubSecrets(rec["error"], secrets) : "fleet_hosted_error";
    const errMsg =
      typeof rec["message"] === "string"
        ? scrubSecrets(rec["message"], secrets)
        : typeof rec["error_description"] === "string"
          ? scrubSecrets(rec["error_description"], secrets)
          : `fleet-hosted returned HTTP ${resp.status}`;
    return {
      ok: false,
      status: resp.status >= 500 ? 502 : resp.status,
      error: errCode,
      message: errMsg,
    };
  }

  const rawTools = isRecord(parsed) && Array.isArray(parsed["tools"]) ? parsed["tools"] : null;
  if (!rawTools) {
    return {
      ok: false,
      status: 502,
      error: "fleet_hosted_invalid_response",
      message: "fleet-hosted response omitted tools array",
    };
  }

  // Defense-in-depth: re-filter returned tools strictly against TokenRecord.
  const filtered: McpToolSchema[] = [];
  for (const item of rawTools) {
    if (!isRecord(item) || typeof item["name"] !== "string") continue;
    const name = item["name"];
    if (!isFleetToolPermitted(token, name)) continue;
    filtered.push({
      name,
      ...(typeof item["description"] === "string" ? { description: item["description"] } : {}),
      ...(isRecord(item["inputSchema"]) ? { inputSchema: item["inputSchema"] } : {}),
    });
  }

  return { ok: true, tools: filtered };
}

export async function handleFleetToolCall(
  message: JsonRpcMessage,
  request: Request,
  env: FleetHostedEnv,
  token: TokenRecord,
  allowHeaderIdempotencyKey = true,
): Promise<FleetRouteOutcome> {
  const id = message.id ?? null;
  const params = isRecord(message.params) ? message.params : {};
  const toolName = typeof params["name"] === "string" ? params["name"] : "";
  const rawArgs = params["arguments"] === undefined ? {} : params["arguments"];

  if (!isRecord(rawArgs)) {
    return {
      status: 400,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        JSONRPC_INVALID_PARAMS_CODE,
        "params.arguments must be a JSON object",
        { error: "invalid_args", status: 400 },
        [env.FLEET_HOSTED_SERVICE_TOKEN, extractBearerSecret(request)],
      ),
    };
  }

  const rawOAuthToken = extractBearerSecret(request);
  const serviceTokenForScrub =
    typeof env.FLEET_HOSTED_SERVICE_TOKEN === "string" ? env.FLEET_HOSTED_SERVICE_TOKEN.trim() : null;
  const secrets = [serviceTokenForScrub, rawOAuthToken];

  // Sanitize spoofed claim containers/overrides BEFORE authz or upstream call.
  const sanitizedOidc = sanitizeAndInjectOidcClaims(rawArgs, token.oidc_claims);
  if (!sanitizedOidc.ok) {
    return {
      status: 403,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        JSONRPC_FORBIDDEN_CODE,
        sanitizedOidc.message,
        { error: sanitizedOidc.error, status: 403 },
        secrets,
      ),
    };
  }
  const defaultedArgs = applyOidcArgDefaults(
    sanitizedOidc.args,
    sanitizedOidc.oidcClaims,
    FLEET_TOOLS_REQUIRING_REPO.has(toolName.trim()) ? ["repo"] : [],
  );

  // Server-side authorization BEFORE checking upstream or making any network call.
  const authz = authorizeFleetToolCall(token, toolName, defaultedArgs);
  if (!authz.ok) {
    return {
      status: authz.status,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        authz.status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_INVALID_PARAMS_CODE,
        authz.message,
        { error: authz.error, status: authz.status },
        secrets,
      ),
    };
  }

  // Fail closed when fleet-hosted is not configured (never fall through to bridge).
  const upstream = resolveFleetUpstream(env);
  if (!upstream) {
    return fleetUnconfiguredOutcome(id);
  }

  // Extract idempotency_key from args or header (only hoist header on single requests).
  const argIdem =
    typeof rawArgs["idempotency_key"] === "string" && rawArgs["idempotency_key"].trim()
      ? rawArgs["idempotency_key"].trim()
      : undefined;
  const headerIdem =
    allowHeaderIdempotencyKey && request.headers.get("idempotency-key")?.trim()
      ? request.headers.get("idempotency-key")!.trim()
      : undefined;
  const idempotencyKey = argIdem ?? headerIdem;

  // Never forward caller-supplied `caller`, `oidc_claims`, `_oidc`, or `idempotency_key`.
  const forwardedArgs: Record<string, unknown> = { ...defaultedArgs };
  delete forwardedArgs["caller"];
  delete forwardedArgs["idempotency_key"];

  // Strictly bind caller identity, scopes, repos, capabilities, and frozen OIDC claims from TokenRecord.
  const boundCaller = buildBoundFleetCaller(token);

  const trimmedToolName = toolName.trim();
  const body: Record<string, unknown> = {
    name: trimmedToolName,
    arguments: forwardedArgs,
    tool: trimmedToolName,
    args: forwardedArgs,
    ...(idempotencyKey ? { idempotency_key: idempotencyKey } : {}),
    caller: boundCaller,
  };

  let resp: Response;
  try {
    // Clean header set: never forward caller auth, cookies, cf-access-*, x-fleet-*, or x-mcp-*.
    resp = await upstream.fetcher(`${upstream.baseUrl}/v1/mcp/tools/call`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        accept: "application/json",
        authorization: `Bearer ${upstream.serviceToken}`,
      },
      body: JSON.stringify(body),
    });
  } catch {
    return {
      status: 503,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        JSONRPC_UNAVAILABLE_CODE,
        "fleet-hosted upstream is unreachable",
        {
          error: "fleet_hosted_unavailable",
          status: 503,
          source: "unavailable",
          stale: true,
          read_only_mode: true,
        },
        secrets,
      ),
    };
  }

  let parsed: unknown;
  try {
    parsed = await resp.json();
  } catch {
    return {
      status: 502,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        JSONRPC_UNAVAILABLE_CODE,
        "fleet-hosted returned a non-JSON response",
        {
          error: "fleet_hosted_invalid_response",
          status: 502,
          source: "unavailable",
          stale: true,
          read_only_mode: true,
        },
        secrets,
      ),
    };
  }

  const sanitized = sanitizeJsonValue(parsed, secrets);

  if (!resp.ok) {
    const rec = isRecord(sanitized) ? sanitized : {};
    const errCode = typeof rec["error"] === "string" ? rec["error"] : "fleet_hosted_error";
    const errMsg =
      typeof rec["message"] === "string"
        ? rec["message"]
        : typeof rec["error_description"] === "string"
          ? rec["error_description"]
          : `fleet-hosted returned HTTP ${resp.status}`;
    const rpcCode =
      resp.status === 403
        ? JSONRPC_FORBIDDEN_CODE
        : resp.status === 400
          ? JSONRPC_INVALID_PARAMS_CODE
          : JSONRPC_UNAVAILABLE_CODE;
    const isServerErr = resp.status >= 500;
    const outStatus = isServerErr ? (resp.status === 503 ? 503 : 502) : resp.status;
    return {
      status: outStatus,
      extraHeaders: { "cache-control": "no-store" },
      message: buildFleetErrorMessage(
        id,
        rpcCode,
        errMsg,
        {
          error: errCode,
          status: resp.status,
          source: typeof rec["source"] === "string" ? rec["source"] : "unavailable",
          stale: typeof rec["stale"] === "boolean" ? rec["stale"] : isServerErr,
          read_only_mode: typeof rec["read_only_mode"] === "boolean" ? rec["read_only_mode"] : isServerErr,
          ...(rec["data"] !== undefined ? { upstream_data: rec["data"] } : {}),
        },
        secrets,
      ),
    };
  }

  const envelope = isRecord(sanitized) ? (sanitized as FleetToolEnvelope) : { ok: true, data: sanitized };
  const isError = envelope.ok === false;

  return {
    status: 200,
    extraHeaders: { "cache-control": "no-store" },
    message: {
      jsonrpc: "2.0",
      id,
      result: {
        content: [{ type: "text", text: JSON.stringify(envelope) }],
        structuredContent: envelope,
        isError,
      },
    },
  };
}

export function handleFleetInitialize(message: JsonRpcMessage): FleetRouteOutcome {
  return {
    status: 200,
    message: {
      jsonrpc: "2.0",
      id: message.id ?? null,
      result: {
        protocolVersion: negotiateProtocolVersion(message.params),
        capabilities: { tools: MCP_TOOLS_CAPABILITY },
        serverInfo: MCP_SERVER_INFO,
        instructions: MCP_SERVER_INSTRUCTIONS,
      },
    },
  };
}

export function handleFleetPing(message: JsonRpcMessage): FleetRouteOutcome {
  return {
    status: 200,
    message: {
      jsonrpc: "2.0",
      id: message.id ?? null,
      result: {},
    },
  };
}

export function isNotification(message: JsonRpcMessage): boolean {
  return typeof message.method === "string" && message.method.startsWith("notifications/") && !("id" in message);
}

export function parseJsonRpcPayload(raw: string): { batch: boolean; messages: JsonRpcMessage[] } | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return null;
  }
  const elements = Array.isArray(parsed) ? parsed : [parsed];
  if (elements.length === 0) return null;
  if (!elements.every((el) => isRecord(el))) return null;
  if (!elements.some((el) => "method" in el)) return null;
  return { batch: Array.isArray(parsed), messages: elements as JsonRpcMessage[] };
}

export function extractToolsFromMcpResponse(
  bodyText: string,
  contentType: string,
): {
  tools: McpToolSchema[];
  id: unknown;
  rawResult: Record<string, unknown>;
} | null {
  const isSse = contentType.toLowerCase().includes("text/event-stream");
  const candidates: string[] = [];
  if (isSse) {
    for (const line of bodyText.split("\n")) {
      if (!line.startsWith("data:")) continue;
      const payload = line.slice("data:".length).trim();
      if (payload && payload !== "[DONE]") candidates.push(payload);
    }
  } else {
    candidates.push(bodyText);
  }

  for (const payload of candidates) {
    try {
      const parsed = JSON.parse(payload) as JsonRpcMessage | JsonRpcMessage[];
      const messages = Array.isArray(parsed) ? parsed : [parsed];
      for (const msg of messages) {
        if (msg && isRecord(msg.result) && Array.isArray(msg.result["tools"])) {
          return {
            id: msg.id ?? null,
            tools: msg.result["tools"] as McpToolSchema[],
            rawResult: msg.result,
          };
        }
      }
    } catch {
      // ignore unparseable chunk
    }
  }
  return null;
}

export function messageTargetsFleet(message: JsonRpcMessage): boolean {
  if (message.method !== "tools/call") return false;
  const params = isRecord(message.params) ? message.params : {};
  return isFleetToolName(params["name"]);
}
