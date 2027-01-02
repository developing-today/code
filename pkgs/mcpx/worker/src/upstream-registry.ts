// Declarative upstream registry, canonical scopes, adapter contract, and
// centralized secret-scrubbing helper for the unified MCPX front door.

import {
  MCPX_CANONICAL_SCOPES,
  isTenantScope,
  isWildcardTenantScope,
  type AuthMethod,
  type McpxCanonicalScope,
  type OidcClaims,
} from "../../../hosted-primitives/src/authz";

export const ALL_CANONICAL_SCOPES = MCPX_CANONICAL_SCOPES;

export type CanonicalScope = McpxCanonicalScope;

export const ALL_CANONICAL_SCOPE_SET: ReadonlySet<string> = new Set<string>(ALL_CANONICAL_SCOPES);

/**
 * Validate a scope string against the 49 canonical MCPX scopes or a concrete
 * `tenant:<id>` scope. Rejects `..`, whitespace, wildcards, and malformed
 * `tenant:` strings. Rejects `tenant:*` unless `allowWildcardTenant` is
 * explicitly true (owner/admin cross-tenant grants only).
 */
export function isValidCanonicalScopeOrTenant(scope: string, options?: { allowWildcardTenant?: boolean }): boolean {
  if (!scope || /\s/.test(scope) || scope.includes("..") || scope === "*") {
    return false;
  }
  if (ALL_CANONICAL_SCOPE_SET.has(scope)) {
    return true;
  }
  if (isWildcardTenantScope(scope)) {
    return options?.allowWildcardTenant === true;
  }
  if (isTenantScope(scope)) {
    return true;
  }
  return false;
}

export interface AdapterToolDefinition {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  readOnly: boolean;
}

export interface AdapterCallContext {
  clientId: string;
  ownerVerified: boolean;
  grantedScopes: ReadonlySet<string>;
  /**
   * Explicitly verified authorization to invoke the private `id-nav` executor
   * (requires OAuth `id_owner_grant` + `id:nav:read` + exact `"id.nav"` capability,
   * or PM-managed `evaluateMcpxAuthz` + exact `"id.nav"` capability). Fail-closed
   * when omitted or false.
   */
  idNavAuthorized?: boolean;
  authMethod?: AuthMethod;
  issuer?: string;
  oidcClaims?: OidcClaims;
}

export type AdapterCallResult =
  | { ok: true; data: unknown }
  | { ok: false; status: number; error: string; message: string };

export interface AdapterModule {
  scopes: readonly string[];
  requiredScopes: Readonly<Record<string, string>>;
  tools: ReadonlyArray<AdapterToolDefinition>;
  handleToolCall: (
    toolName: string,
    args: Record<string, unknown>,
    env: unknown,
    context: AdapterCallContext,
  ) => Promise<AdapterCallResult>;
}

export type UpstreamKind = "native-adapter" | "mcp-streamable-http";

export interface UpstreamRegistryEntry {
  namespace: string;
  prefix: string;
  kind: UpstreamKind;
  scopes: readonly CanonicalScope[];
  description: string;
  requiredEnv?: readonly string[];
  defaultBaseUrl?: string;
}

export const UPSTREAM_REGISTRY: readonly UpstreamRegistryEntry[] = [
  {
    namespace: "fleet",
    prefix: "fleet.",
    kind: "native-adapter",
    scopes: [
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
    ],
    description:
      "Hosted Fleet MCP backend (repos, issues, PRs, queue, backlog, tests, secrets metadata, KV, feed, dispatch, orgs, deploy, cert, remote).",
    requiredEnv: ["FLEET_HOSTED_SERVICE_TOKEN"],
  },
  {
    namespace: "host",
    prefix: "host.",
    kind: "native-adapter",
    scopes: ["hosts:read", "hosts:write", "hosts:exec", "hosts:admin"],
    description:
      "Multi-host control plane (hosts, capabilities, 4 transports, self-tests, telemetry, sticky sessions, Desktop Commander).",
    requiredEnv: ["FLEET_HOSTED_SERVICE_TOKEN"],
  },
  {
    namespace: "pool",
    prefix: "pool.",
    kind: "native-adapter",
    scopes: ["pools:read", "pools:write"],
    description: "Host pools (required/wanted/excluded capabilities, least-busy round-robin selection, membership).",
    requiredEnv: ["FLEET_HOSTED_SERVICE_TOKEN"],
  },
  {
    namespace: "agent",
    prefix: "agent.",
    kind: "native-adapter",
    scopes: ["agents:read", "agents:run"],
    description: "Coding agents as MCP tool calls targeting a direct host or pool with model and sticky session_id.",
    requiredEnv: ["FLEET_HOSTED_SERVICE_TOKEN"],
  },
  {
    namespace: "git.replica",
    prefix: "git.replica.",
    kind: "native-adapter",
    scopes: ["git:replica:read"],
    description: "Read-only Cloudflare Git replica over https://git.security.cab (bypasses GitHub API rate limits).",
    defaultBaseUrl: "https://git.security.cab",
  },
  {
    namespace: "atlas",
    prefix: "atlas.",
    kind: "mcp-streamable-http",
    scopes: ["atlas:read", "atlas:admin"],
    description: "Atlas Search Streamable-HTTP MCP proxy and gated cache/retained admin routes.",
    requiredEnv: ["ATLAS_SEARCH_BASE"],
  },
  {
    namespace: "cf",
    prefix: "cf.",
    kind: "native-adapter",
    scopes: ["cf:read", "cf:write"],
    description:
      "Cloudflare API v4 adapter (accounts, zones, DNS, workers, versions, deployments, KV, D1, R2, queues).",
    requiredEnv: ["CF_API_TOKEN"],
  },
  {
    namespace: "turso",
    prefix: "turso.",
    kind: "native-adapter",
    scopes: ["turso:read", "turso:write"],
    description: "Turso Platform API, Hrana SQL pipeline, and d1-gateway adapter.",
    requiredEnv: ["TURSO_PLATFORM_API_TOKEN"],
  },
  {
    namespace: "launchpad",
    prefix: "launchpad.",
    kind: "native-adapter",
    scopes: ["launchpad:catalog:read", "launchpad:read", "launchpad:write"],
    description: "ID Launchpad API with auto-provisioned Ed25519 user graph ID.",
    defaultBaseUrl: "https://id-launchpad.developing-today.workers.dev",
  },
  {
    namespace: "id",
    prefix: "id.",
    kind: "native-adapter",
    scopes: ["id:nav:read", "id:read", "id:write"],
    description:
      "Full hosted ID graph read/write API, off-AMD id.nav navigation, per-client Ed25519 sign/verify vault, publications/catalog/replays, circles, and host-routed id.host.exec.",
  },
  {
    namespace: "ai",
    prefix: "ai.",
    kind: "native-adapter",
    scopes: ["ai:rerank", "ai:embed", "ai:decision", "ai:batch", "ai:usage", "ai:admin"],
    description: "AI router pool (rerank, embed, typed decisions, batches, usage, provider pool).",
    requiredEnv: ["AI_ROUTER_TOKEN"],
  },
  {
    namespace: "pm",
    prefix: "pm.",
    kind: "native-adapter",
    scopes: ["pm:read"],
    description: "PM Read API (byte-for-byte identical to pm.security.cab/api/*.json).",
  },
] as const;

export function findUpstreamByToolName(toolName: string): UpstreamRegistryEntry | undefined {
  const normalized = toolName.trim().toLowerCase();
  return UPSTREAM_REGISTRY.find((entry) => normalized.startsWith(entry.prefix));
}

// Known environment secret keys across all M1–M3 upstreams. Never log or return raw values.
export interface UpstreamEnvSecrets {
  FLEET_HOSTED_SERVICE_TOKEN?: string;
  FLEET_SECRETS_DOOR_TOKEN?: string;
  ID_NAV_SERVICE_TOKEN?: string;
  ID_KEY_VAULT_KEK?: string;
  ACCESS_CLIENT_ID?: string;
  ACCESS_CLIENT_SECRET?: string;
  MACHINE_BEARER?: string;
  ATLAS_SEARCH_TOKEN?: string;
  ATLAS_AGENT_TOKEN?: string;
  ATLAS_SERVICE_TOKEN?: string;
  ATLAS_API_TOKEN?: string;
  CF_API_TOKEN?: string;
  CLOUDFLARE_API_TOKEN?: string;
  TURSO_PLATFORM_API_TOKEN?: string;
  TURSO_FLEET_QUEUE_TOKEN?: string;
  TURSO_ATLAS_RO_TOKEN?: string;
  TURSO_SQL_TOKEN?: string;
  TURSO_API_TOKEN?: string;
  TURSO_DB_TOKEN?: string;
  D1_GATEWAY_TOKEN?: string;
  GIT_REPLICA_TOKEN?: string;
  AI_ROUTER_TOKEN?: string;
}

const ENV_SECRET_KEYS: readonly (keyof UpstreamEnvSecrets)[] = [
  "FLEET_HOSTED_SERVICE_TOKEN",
  "FLEET_SECRETS_DOOR_TOKEN",
  "ID_NAV_SERVICE_TOKEN",
  "ID_KEY_VAULT_KEK",
  "ACCESS_CLIENT_ID",
  "ACCESS_CLIENT_SECRET",
  "MACHINE_BEARER",
  "ATLAS_SEARCH_TOKEN",
  "ATLAS_AGENT_TOKEN",
  "ATLAS_SERVICE_TOKEN",
  "ATLAS_API_TOKEN",
  "CF_API_TOKEN",
  "CLOUDFLARE_API_TOKEN",
  "TURSO_PLATFORM_API_TOKEN",
  "TURSO_FLEET_QUEUE_TOKEN",
  "TURSO_ATLAS_RO_TOKEN",
  "TURSO_SQL_TOKEN",
  "TURSO_API_TOKEN",
  "TURSO_DB_TOKEN",
  "D1_GATEWAY_TOKEN",
  "GIT_REPLICA_TOKEN",
  "AI_ROUTER_TOKEN",
];

export function collectEnvSecrets(
  env?: UpstreamEnvSecrets | Record<string, unknown> | null,
  extraSecrets?: readonly (string | null | undefined)[],
): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  const push = (val: unknown) => {
    if (typeof val !== "string") return;
    const trimmed = val.trim();
    if (trimmed.length < 4 || seen.has(trimmed)) return;
    seen.add(trimmed);
    out.push(trimmed);
  };

  if (env && typeof env === "object") {
    const rec = env as Record<string, unknown>;
    for (const key of ENV_SECRET_KEYS) {
      push(rec[key]);
    }
  }
  if (extraSecrets) {
    for (const s of extraSecrets) push(s);
  }
  return out;
}

export function scrubSecrets(
  text: string,
  env?: UpstreamEnvSecrets | Record<string, unknown> | null,
  extraSecrets?: readonly (string | null | undefined)[],
): string {
  const secrets = collectEnvSecrets(env, extraSecrets);
  let out = text;
  for (const secret of secrets) {
    out = out.replaceAll(secret, "[REDACTED]");
  }
  return out;
}

export function scrubJsonSecrets(
  value: unknown,
  env?: UpstreamEnvSecrets | Record<string, unknown> | null,
  extraSecrets?: readonly (string | null | undefined)[],
): unknown {
  const secrets = collectEnvSecrets(env, extraSecrets);
  const walk = (node: unknown): unknown => {
    if (typeof node === "string") {
      let s = node;
      for (const secret of secrets) s = s.replaceAll(secret, "[REDACTED]");
      return s;
    }
    if (Array.isArray(node)) return node.map(walk);
    if (node !== null && typeof node === "object") {
      const out: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(node as Record<string, unknown>)) {
        if (k === "__proto__" || k === "constructor" || k === "prototype") continue;
        let scrubbedKey = k;
        for (const secret of secrets) scrubbedKey = scrubbedKey.replaceAll(secret, "[REDACTED]");
        if (scrubbedKey === "__proto__" || scrubbedKey === "constructor" || scrubbedKey === "prototype") continue;
        out[scrubbedKey] = walk(v);
      }
      return out;
    }
    return node;
  };
  return walk(value);
}

const CAPABILITY_NS_PATTERN = /^ns:[A-Za-z0-9_-]{1,64}$/;
const NAMESPACE_CAPABILITY_PATTERNS: readonly RegExp[] = [
  /^fleet(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^host(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^pool(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^agent(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^git(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^atlas(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^cf(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^turso(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^launchpad(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^id(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^pm(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
  /^ai(?:\.[A-Za-z0-9_]+)*(?:\.\*)?$/,
];
const BARE_NAMESPACE_NAMES = new Set([
  "fleet",
  "host",
  "pool",
  "agent",
  "git",
  "atlas",
  "cf",
  "turso",
  "launchpad",
  "id",
  "pm",
  "ai",
]);

export function isValidCanonicalCapability(cap: string): boolean {
  if (!cap || cap === "*" || cap === "ns:*" || cap.includes("..")) return false;
  if (cap === "mcpx:discovery" || cap === "mcpx:bridge:*") return true;
  if (CAPABILITY_NS_PATTERN.test(cap)) return true;
  if (BARE_NAMESPACE_NAMES.has(cap)) return false;
  return NAMESPACE_CAPABILITY_PATTERNS.some((re) => re.test(cap));
}
