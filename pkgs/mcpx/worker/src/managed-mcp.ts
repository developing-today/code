/** Managed client credentials are isolated from public PKCE and legacy bearers. */
import {
  LAUNCHPAD_CATALOG_SCHEMA,
  LAUNCHPAD_CATALOG_SCOPE,
  LAUNCHPAD_CATALOG_TOOL,
  LAUNCHPAD_TOOL_DEFINITIONS,
  LAUNCHPAD_TOOL_REQUIRED_SCOPES,
  handleLaunchpadToolCall,
  searchLaunchpadCatalog,
  type LaunchpadEnv,
} from "./launchpad-mcp";
import {
  ID_NAV_SCHEMA,
  ID_NAV_SCOPE,
  ID_NAV_TOOL,
  ID_TOOL_DEFINITIONS,
  ID_TOOL_EXTRA_REQUIRED_SCOPES,
  ID_TOOL_REQUIRED_SCOPES,
  callIdNav,
  handleIdToolCall,
  type IdAdapterEnv,
  type IdNavEnv,
} from "./id-mcp";
import { PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES, handlePmToolCall, type PmAdapterEnv } from "./pm-mcp";
import { AI_TOOL_DEFINITIONS, AI_TOOL_REQUIRED_SCOPES, handleAiToolCall, type AiAdapterEnv } from "./ai-mcp";
import {
  FLEET_TOOL_REQUIRED_SCOPES,
  MCP_SERVER_INSTRUCTIONS,
  MCP_TOOLS_CAPABILITY,
  handleFleetToolCall,
  negotiateProtocolVersion,
  type FleetHostedEnv,
} from "./fleet-mcp";
import {
  GIT_REPLICA_TOOL_DEFINITIONS,
  GIT_REPLICA_TOOL_REQUIRED_SCOPES,
  handleGitReplicaToolCall,
  type GitReplicaEnv,
} from "./git-replica-mcp";
import { ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES, handleAtlasToolCall, type AtlasEnv } from "./atlas-mcp";
import { CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES, handleCfToolCall, type CfEnv } from "./cf-mcp";
import { TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES, handleTursoToolCall, type TursoEnv } from "./turso-mcp";
import {
  ALL_CANONICAL_SCOPE_SET,
  scrubSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
} from "./upstream-registry";
import { sanitizeAndInjectOidcClaims } from "../../../hosted-primitives/src/authz";
import {
  evaluateMcpxAuthz,
  extractTenantFromArgs,
  principalFromManagedGrant,
  type AuthPrincipal,
} from "./authz-adapter";
import { capabilityCovers } from "./filter";
import { issuerForHost } from "./hosts";
import type { TokenRecord } from "./oauth";

export const MANAGED_RESOURCE = "https://mcpx.security.cab/mcp";
export const MCPX_BRIDGE_TOOL = "mcpx.bridge";
const ACCESS = /^pmat_[A-Za-z0-9_-]{43}$/;
const ALIAS = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,95}$/;
const CLIENT = /^mcpx_[a-f0-9]{32}$/;
const SECRET = /^[A-Za-z0-9_-]{43}$/;
const MAX_TOKEN_FORM = 8192;
export const MAX_TOOL_BODY = 262144;
export const MAX_MANAGED_SCOPES = 64;
export const MAX_MANAGED_TOOLS = 256;
const SUPPORTED_SCOPE_SET = ALL_CANONICAL_SCOPE_SET;
type Denial = { ok: false; reason: string };
export interface PmManagedAuthorityBinding {
  exchange(
    clientId: string,
    secret: string,
    resource: string,
    scopes?: string[],
  ): Promise<Denial | { ok: true; accessToken: string; tokenType: string; expiresIn: number; scopes: string[] }>;
  discover(
    token: string,
    resource: string,
  ): Promise<Denial | { ok: true; aliases: string[]; tools: { alias: string; tool: string; params: string[] }[] }>;
  authorize(
    token: string,
    resource: string,
    alias: string,
    args: unknown,
  ): Promise<
    | Denial
    | {
        ok: true;
        clientId?: string;
        alias: string;
        tool: string;
        args: Record<string, unknown>;
        repos?: string[];
        scopes?: string[];
        capabilities?: string[];
        tenant?: string;
        expiresAt?: number;
      }
  >;
  readPmApi?(
    tool: string,
    args: Record<string, unknown>,
    tenantBindingId?: string,
  ): Promise<
    | { ok: true; status: number; data: unknown }
    | { ok: false; status?: number; error?: string; reason?: string; message?: string }
  >;
  /** Note commands that arrived at the door (#36123), for the
   * console's Live view. Metadata only. */
  recordMcpCommands?(entries: unknown): Promise<unknown>;
}

export interface ManagedMcpEnv
  extends FleetHostedEnv,
    IdNavEnv,
    IdAdapterEnv,
    GitReplicaEnv,
    AtlasEnv,
    CfEnv,
    TursoEnv,
    LaunchpadEnv,
    PmAdapterEnv,
    AiAdapterEnv {}

type AdapterCallFn = (
  toolName: string,
  args: Record<string, unknown>,
  env: unknown,
  context: AdapterCallContext,
) => Promise<AdapterCallResult>;

export interface ManagedMcpDeps {
  search?: typeof searchLaunchpadCatalog;
  idNav?: typeof callIdNav;
  fleetCall?: typeof handleFleetToolCall;
  gitReplicaCall?: typeof handleGitReplicaToolCall;
  atlasCall?: AdapterCallFn;
  cfCall?: AdapterCallFn;
  tursoCall?: AdapterCallFn;
  launchpadCall?: AdapterCallFn;
  idCall?: AdapterCallFn;
  pmCall?: AdapterCallFn;
  aiCall?: AdapterCallFn;
  listBridgeTools?: (
    request: Request,
    env: ManagedMcpEnv,
    msg: Record<string, unknown>,
    bridgeArgs?: Record<string, unknown>,
  ) => Promise<Record<string, unknown>[] | null>;
  proxyBridge?: (
    request: Request,
    env: ManagedMcpEnv,
    rawBody: string,
    bridgeArgs?: Record<string, unknown>,
  ) => Promise<Response>;
}

const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      "cache-control": "no-store",
      pragma: "no-cache",
      ...headers,
    },
  });
const authHeaderFor = (hostname?: string) => ({
  "www-authenticate": `Bearer resource_metadata="${issuerForHost(hostname)}/.well-known/oauth-protected-resource"`,
});
const oauthFailure = (error: string, status = 400) =>
  json({ error }, status, status === 401 ? { "www-authenticate": 'Basic realm="mcpx"' } : {});
const record = (body: unknown): body is Record<string, unknown> =>
  body !== null && typeof body === "object" && !Array.isArray(body);

async function limitedText(request: Request, limit: number): Promise<string | null> {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let total = 0,
    result = "";
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      total += next.value.length;
      if (total > limit) {
        await reader.cancel().catch(() => {});
        return null;
      }
      result += decoder.decode(next.value, { stream: true });
    }
    return result + decoder.decode();
  } catch {
    return null;
  } finally {
    reader.releaseLock();
  }
}

/** Bound token requests while the optional feature is enabled; preserve FormData parsing of legacy requests. */
export async function readManagedEnabledTokenForm(request: Request): Promise<FormData | null> {
  const text = await limitedText(request, MAX_TOKEN_FORM);
  if (text === null) return null;
  try {
    return await new Request(request.url, {
      method: "POST",
      headers: { "content-type": request.headers.get("content-type") ?? "" },
      body: text,
    }).formData();
  } catch {
    return null;
  }
}

function parseRequestedManagedScopes(raw: unknown): { ok: true; scopes?: string[] } | { ok: false } {
  if (raw === null) return { ok: true, scopes: undefined };
  if (typeof raw !== "string") return { ok: false };
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false };
  const parts = trimmed.split(/\s+/);
  const seen = new Set<string>();
  for (const part of parts) {
    if (!SUPPORTED_SCOPE_SET.has(part) || seen.has(part)) return { ok: false };
    seen.add(part);
  }
  return { ok: true, scopes: [...seen] };
}

export async function exchangeManagedClient(
  request: Request,
  form: FormData,
  authority: PmManagedAuthorityBinding | undefined,
): Promise<Response> {
  if (!authority) return oauthFailure("unsupported_grant_type");
  if (
    request.headers.get("content-type")?.split(";")[0]?.trim().toLowerCase() !== "application/x-www-form-urlencoded" ||
    [...form.keys()].some((key) => !["grant_type", "client_id", "client_secret", "resource", "scope"].includes(key)) ||
    [...form.keys()].some((key) => form.getAll(key).length > 1)
  )
    return oauthFailure("invalid_request");
  let id = form.get("client_id"),
    secret = form.get("client_secret");
  const header = request.headers.get("authorization");
  if (header !== null) {
    if (id !== null || secret !== null) return oauthFailure("invalid_request");
    const basic = /^Basic ([A-Za-z0-9+/=]{1,256})$/i.exec(header);
    if (!basic) return oauthFailure("invalid_client", 401);
    try {
      const decoded = atob(basic[1]);
      const colon = decoded.indexOf(":");
      if (colon < 0) return oauthFailure("invalid_client", 401);
      id = decoded.slice(0, colon);
      secret = decoded.slice(colon + 1);
    } catch {
      return oauthFailure("invalid_client", 401);
    }
  }
  if (typeof id !== "string" || !CLIENT.test(id) || typeof secret !== "string" || !SECRET.test(secret))
    return oauthFailure("invalid_client", 401);
  if (form.get("resource") !== MANAGED_RESOURCE) return oauthFailure("invalid_target");
  const requested = parseRequestedManagedScopes(form.get("scope"));
  if (!requested.ok) return oauthFailure("invalid_scope");
  try {
    const grant = await authority.exchange(id, secret, MANAGED_RESOURCE, requested.scopes);
    if (!grant.ok)
      return grant.reason === "invalid_scope"
        ? oauthFailure("invalid_scope")
        : grant.reason === "unavailable"
          ? oauthFailure("temporarily_unavailable", 503)
          : oauthFailure("invalid_client", 401);
    if (
      !ACCESS.test(grant.accessToken) ||
      grant.tokenType !== "Bearer" ||
      !Number.isSafeInteger(grant.expiresIn) ||
      grant.expiresIn <= 0 ||
      grant.expiresIn > 300 ||
      !Array.isArray(grant.scopes) ||
      grant.scopes.length === 0 ||
      grant.scopes.length > MAX_MANAGED_SCOPES ||
      grant.scopes.some((s) => typeof s !== "string" || !SUPPORTED_SCOPE_SET.has(s)) ||
      (requested.scopes && grant.scopes.some((s) => !requested.scopes!.includes(s)))
    )
      return oauthFailure("temporarily_unavailable", 503);
    const uniqueScopes = [...new Set(grant.scopes)];
    return json({
      access_token: grant.accessToken,
      token_type: "Bearer",
      expires_in: grant.expiresIn,
      scope: uniqueScopes.join(" "),
    });
  } catch {
    return oauthFailure("temporarily_unavailable", 503);
  }
}

/** Recognize even malformed managed bearer prefixes; never try legacy auth for them. */
export function managedBearer(request: Request): string | undefined {
  const value = request.headers.get("authorization");
  const bearer = value && /^Bearer\s+(pmat_.*)$/i.exec(value.trim());
  return bearer ? bearer[1] : undefined;
}

const rpc = (id: unknown, result: unknown) => json({ jsonrpc: "2.0", id, result });
const rpcError = (id: unknown, code: number, message: string, error: string, status: number, hostname?: string) =>
  json(
    { jsonrpc: "2.0", id, error: { code, message, data: { error, status } } },
    status,
    status === 401 ? authHeaderFor(hostname) : {},
  );

function authorityFailure(id: unknown, reason: string, hostname?: string): Response {
  if (reason === "invalid_token") return rpcError(id, -32001, "Invalid managed token.", "invalid_token", 401, hostname);
  if (reason === "unavailable") return rpcError(id, -32003, "Managed authorization unavailable.", "unavailable", 503);
  if (reason === "invalid_arguments")
    return rpcError(id, -32602, "Arguments not allowed by this client policy.", "invalid_arguments", 400);
  return rpcError(id, -32004, "Tool not allowed by this client policy.", "forbidden_capability", 403);
}

const ALL_ADAPTER_TOOL_DEFS: ReadonlyArray<AdapterToolDefinition> = [
  ...GIT_REPLICA_TOOL_DEFINITIONS,
  ...ATLAS_TOOL_DEFINITIONS,
  ...CF_TOOL_DEFINITIONS,
  ...TURSO_TOOL_DEFINITIONS,
  ...LAUNCHPAD_TOOL_DEFINITIONS,
  ...ID_TOOL_DEFINITIONS,
  ...PM_TOOL_DEFINITIONS,
  ...AI_TOOL_DEFINITIONS,
];

const ALL_ADAPTER_TOOL_DEF_MAP: ReadonlyMap<string, AdapterToolDefinition> = new Map(
  ALL_ADAPTER_TOOL_DEFS.map((def) => [def.name, def]),
);

const ALL_ADAPTER_REQUIRED_SCOPES: Readonly<Record<string, string>> = {
  ...GIT_REPLICA_TOOL_REQUIRED_SCOPES,
  ...ATLAS_TOOL_REQUIRED_SCOPES,
  ...CF_TOOL_REQUIRED_SCOPES,
  ...TURSO_TOOL_REQUIRED_SCOPES,
  ...LAUNCHPAD_TOOL_REQUIRED_SCOPES,
  ...ID_TOOL_REQUIRED_SCOPES,
  ...PM_TOOL_REQUIRED_SCOPES,
  ...AI_TOOL_REQUIRED_SCOPES,
};

function buildAdapterToolSchema(
  entry: { alias: string; tool: string; params: string[] },
  def: AdapterToolDefinition,
): Record<string, unknown> {
  const schemaProps = (def.inputSchema["properties"] ?? {}) as Record<string, unknown>;
  const schemaReq = Array.isArray(def.inputSchema["required"]) ? (def.inputSchema["required"] as string[]) : [];
  const filterKeys = entry.params.length > 0;
  const properties = filterKeys
    ? Object.fromEntries(Object.entries(schemaProps).filter(([key]) => entry.params.includes(key)))
    : schemaProps;
  const required = filterKeys ? schemaReq.filter((key) => entry.params.includes(key)) : schemaReq;
  return {
    name: entry.alias,
    description: def.description,
    inputSchema: {
      ...def.inputSchema,
      properties,
      ...(required.length > 0 ? { required } : {}),
    },
  };
}

function buildManagedToolSchema(entry: {
  alias: string;
  tool: string;
  params: string[];
}): Record<string, unknown> | null {
  if (!ALIAS.test(entry.alias) || !Array.isArray(entry.params)) return null;
  if (entry.tool === LAUNCHPAD_CATALOG_TOOL) {
    const schema = LAUNCHPAD_CATALOG_SCHEMA;
    const properties = Object.fromEntries(
      Object.entries(schema.inputSchema.properties).filter(([key]) => entry.params.includes(key)),
    );
    return { ...schema, name: entry.alias, inputSchema: { ...schema.inputSchema, properties } };
  }
  if (entry.tool === ID_NAV_TOOL) {
    const schema = ID_NAV_SCHEMA;
    const properties = Object.fromEntries(
      Object.entries(schema.inputSchema.properties).filter(([key]) => entry.params.includes(key)),
    );
    const required = schema.inputSchema.required.filter((key) => entry.params.includes(key));
    return { ...schema, name: entry.alias, inputSchema: { ...schema.inputSchema, properties, required } };
  }
  const adapterDef = ALL_ADAPTER_TOOL_DEF_MAP.get(entry.tool);
  if (adapterDef && Object.hasOwn(ALL_ADAPTER_REQUIRED_SCOPES, entry.tool)) {
    return buildAdapterToolSchema(entry, adapterDef);
  }
  if (Object.hasOwn(FLEET_TOOL_REQUIRED_SCOPES, entry.tool)) {
    const properties = Object.fromEntries(
      entry.params.filter((key) => typeof key === "string" && ALIAS.test(key)).map((key) => [key, {}]),
    );
    return {
      name: entry.alias,
      description: `Managed alias for ${entry.tool} (scope: ${FLEET_TOOL_REQUIRED_SCOPES[entry.tool]}).`,
      inputSchema: {
        type: "object",
        properties,
        additionalProperties: false,
      },
    };
  }
  return null;
}

function expandWildcardManagedTools(
  entries: ReadonlyArray<{ alias: string; tool: string; params: string[] }>,
): Record<string, unknown>[] {
  const out: Record<string, unknown>[] = [];
  const seen = new Set<string>();
  for (const entry of entries) {
    if (entry.tool.endsWith(".*") && !entry.tool.includes(":")) {
      // Expand namespace wildcards over known canonical tool definitions.
      for (const def of ALL_ADAPTER_TOOL_DEFS) {
        if (capabilityCovers(entry.tool, def.name) && !seen.has(def.name)) {
          seen.add(def.name);
          out.push({ name: def.name, description: def.description, inputSchema: def.inputSchema });
        }
      }
      for (const [toolName, reqScope] of Object.entries(FLEET_TOOL_REQUIRED_SCOPES)) {
        if (capabilityCovers(entry.tool, toolName) && !seen.has(toolName)) {
          seen.add(toolName);
          out.push({
            name: toolName,
            description: `Managed tool ${toolName} (scope: ${reqScope}).`,
            inputSchema: { type: "object", properties: {}, additionalProperties: true },
          });
        }
      }
      continue;
    }
    const built = buildManagedToolSchema(entry);
    if (built && typeof built["name"] === "string" && !seen.has(built["name"])) {
      seen.add(built["name"]);
      out.push(built);
    }
  }
  return out;
}

function buildFleetTokenFromPrincipal(principal: AuthPrincipal): TokenRecord {
  const now = Math.floor(Date.now() / 1000);
  return {
    client_id: principal.principalId,
    agent_id: principal.principalId,
    seat: principal.principalId,
    resource: MANAGED_RESOURCE,
    scope: [...principal.scopes].join(" "),
    repos: [...principal.repos],
    installations: [...principal.installations],
    capabilities: [...principal.capabilities],
    family_id: principal.principalId,
    issued_at: now,
    expires_at: principal.expiresAt ?? now + 60,
  };
}

export async function handleManagedMcp(
  request: Request,
  bearer: string,
  authority: PmManagedAuthorityBinding | undefined,
  env: ManagedMcpEnv = {},
  deps: ManagedMcpDeps | typeof searchLaunchpadCatalog = {},
): Promise<Response> {
  const resolvedDeps: ManagedMcpDeps = typeof deps === "function" ? { search: deps } : deps;
  const search = resolvedDeps.search ?? searchLaunchpadCatalog;
  const idNav = resolvedDeps.idNav ?? callIdNav;
  const fleetCall = resolvedDeps.fleetCall ?? handleFleetToolCall;
  const gitReplicaCall = resolvedDeps.gitReplicaCall ?? handleGitReplicaToolCall;
  const atlasCall: AdapterCallFn = resolvedDeps.atlasCall ?? handleAtlasToolCall;
  const cfCall: AdapterCallFn = resolvedDeps.cfCall ?? handleCfToolCall;
  const tursoCall: AdapterCallFn = resolvedDeps.tursoCall ?? handleTursoToolCall;
  const launchpadCall: AdapterCallFn = resolvedDeps.launchpadCall ?? handleLaunchpadToolCall;
  const idCall: AdapterCallFn = resolvedDeps.idCall ?? handleIdToolCall;
  const pmCall: AdapterCallFn = resolvedDeps.pmCall ?? handlePmToolCall;
  const aiCall: AdapterCallFn = resolvedDeps.aiCall ?? handleAiToolCall;

  if (!authority || !ACCESS.test(bearer))
    return rpcError(null, -32001, "Invalid managed token.", "invalid_token", 401, new URL(request.url).hostname);
  if (new URL(request.url).search)
    return rpcError(null, -32602, "Managed requests cannot select another upstream.", "invalid_params", 400);
  if (request.method !== "POST")
    return rpcError(null, -32600, "Use POST for managed MCP requests.", "method_not_allowed", 405);
  const text = await limitedText(request, MAX_TOOL_BODY);
  let message: unknown;
  try {
    message = text !== null ? JSON.parse(text) : null;
  } catch {
    message = null;
  }
  if (
    !record(message) ||
    message.jsonrpc !== "2.0" ||
    typeof message.method !== "string" ||
    (message.id !== undefined &&
      message.id !== null &&
      typeof message.id !== "string" &&
      !(typeof message.id === "number" && Number.isSafeInteger(message.id)))
  ) {
    return rpcError(null, -32600, "Expected a single JSON-RPC request.", "invalid_request", 400);
  }
  const { method, params } = message;
  const id = message.id ?? null;
  try {
    if (method === "tools/call") {
      if (
        id === null ||
        !record(params) ||
        typeof params.name !== "string" ||
        !ALIAS.test(params.name) ||
        Object.keys(params).some((key) => !["name", "arguments"].includes(key))
      ) {
        return rpcError(id, -32602, "Expected a named tool alias and its arguments.", "invalid_params", 400);
      }
      const grant = await authority.authorize(bearer, MANAGED_RESOURCE, params.name, params.arguments);
      if (!grant.ok) {
        if (grant.reason === "not_allowed" && resolvedDeps.proxyBridge) {
          const disc = await authority.discover(bearer, MANAGED_RESOURCE);
          const bridgeEntry =
            disc.ok && Array.isArray(disc.tools) ? disc.tools.find((t) => t.tool === MCPX_BRIDGE_TOOL) : undefined;
          if (bridgeEntry && ALIAS.test(bridgeEntry.alias)) {
            const bridgeGrant = await authority.authorize(bearer, MANAGED_RESOURCE, bridgeEntry.alias, {});
            if (bridgeGrant.ok && bridgeGrant.tool === MCPX_BRIDGE_TOOL) {
              return resolvedDeps.proxyBridge(request, env, text ?? "", bridgeGrant.args);
            }
          }
        }
        return authorityFailure(id, grant.reason, new URL(request.url).hostname);
      }
      if (grant.alias !== params.name || !record(grant.args))
        return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
      const trimmedClientId = typeof grant.clientId === "string" ? grant.clientId.trim() : "";
      const explicitClientId =
        trimmedClientId && trimmedClientId.toLowerCase() !== "pm-managed" ? trimmedClientId : null;
      const resolvedClientId = explicitClientId ?? "pm-managed";
      const requestedTenant = extractTenantFromArgs(grant.args);
      if (grant.tool === LAUNCHPAD_CATALOG_TOOL) {
        const principal = principalFromManagedGrant(
          {
            clientId: resolvedClientId,
            tool: LAUNCHPAD_CATALOG_TOOL,
            scopes: grant.scopes,
            requiredScope: LAUNCHPAD_CATALOG_SCOPE,
            capabilities: grant.capabilities,
            repos: grant.repos,
            tenant: grant.tenant,
            expiresAt: grant.expiresAt,
          },
          { capabilitiesMode: "explicit" },
        );
        const decision = evaluateMcpxAuthz(principal, {
          requiredScope: LAUNCHPAD_CATALOG_SCOPE,
          capability: LAUNCHPAD_CATALOG_TOOL,
          tenant: requestedTenant,
        });
        if (!decision.allowed) return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
        // Independent canonical Launchpad schema validation and fixed endpoint.
        const result = await search(
          {
            ownerVerified: principal.ownerVerified,
            capabilities: [...principal.capabilities],
            scopes: [...principal.scopes],
          },
          grant.args,
        );
        if (!result.ok) return rpc(id, { isError: true, content: [{ type: "text", text: result.error }] });
        return rpc(id, { content: [{ type: "text", text: JSON.stringify(result.results) }] });
      }
      if (grant.tool === ID_NAV_TOOL) {
        const principal = principalFromManagedGrant(
          {
            clientId: resolvedClientId,
            tool: ID_NAV_TOOL,
            scopes: grant.scopes,
            requiredScope: ID_NAV_SCOPE,
            capabilities: grant.capabilities,
            repos: grant.repos,
            tenant: grant.tenant,
            expiresAt: grant.expiresAt,
          },
          { capabilitiesMode: "explicit" },
        );
        const decision = evaluateMcpxAuthz(principal, {
          requiredScope: ID_NAV_SCOPE,
          capability: ID_NAV_TOOL,
          tenant: requestedTenant,
        });
        if (!decision.allowed || !principal.capabilities.includes(ID_NAV_TOOL)) {
          return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
        }
        const result = await idNav(
          {
            ownerVerified: principal.ownerVerified,
            capabilities: [...principal.capabilities],
            scopes: [...principal.scopes],
          },
          grant.args,
          env,
        );
        if (!result.ok) {
          const status = result.error === "forbidden_capability" ? 403 : result.error === "invalid_args" ? 400 : 503;
          const code = status === 403 ? -32004 : status === 400 ? -32602 : -32000;
          return rpcError(id, code, result.error, result.error, status);
        }
        return rpc(id, { content: [{ type: "text", text: JSON.stringify(result.data) }] });
      }
      const adapterDispatch: ReadonlyArray<[Readonly<Record<string, string>>, AdapterCallFn]> = [
        [GIT_REPLICA_TOOL_REQUIRED_SCOPES, gitReplicaCall],
        [ATLAS_TOOL_REQUIRED_SCOPES, atlasCall],
        [CF_TOOL_REQUIRED_SCOPES, cfCall],
        [TURSO_TOOL_REQUIRED_SCOPES, tursoCall],
        [LAUNCHPAD_TOOL_REQUIRED_SCOPES, launchpadCall],
        [ID_TOOL_REQUIRED_SCOPES, idCall],
        [
          PM_TOOL_REQUIRED_SCOPES,
          (tool, args, e, ctx) =>
            pmCall(
              tool,
              args,
              {
                ...(e as ManagedMcpEnv),
                PM_MANAGED_AUTHORITY: (e as ManagedMcpEnv).PM_MANAGED_AUTHORITY ?? authority,
              },
              ctx,
            ),
        ],
        [AI_TOOL_REQUIRED_SCOPES, aiCall],
      ];
      for (const [scopeMap, handler] of adapterDispatch) {
        if (Object.hasOwn(scopeMap, grant.tool)) {
          const requiresIsolatedClientId =
            scopeMap === LAUNCHPAD_TOOL_REQUIRED_SCOPES || scopeMap === ID_TOOL_REQUIRED_SCOPES;
          if (requiresIsolatedClientId && !explicitClientId) {
            return rpcError(
              id,
              -32004,
              "Per-client managed identity (clientId) is required for ID and Launchpad operations.",
              "forbidden_capability",
              403,
            );
          }
          const reqScope = scopeMap[grant.tool];
          const principal = principalFromManagedGrant(
            {
              clientId: requiresIsolatedClientId ? explicitClientId! : resolvedClientId,
              tool: grant.tool,
              scopes: grant.scopes,
              requiredScope: reqScope,
              capabilities: grant.capabilities,
              repos: grant.repos,
              tenant: grant.tenant,
              expiresAt: grant.expiresAt,
            },
            { capabilitiesMode: "explicit" },
          );
          const decision = evaluateMcpxAuthz(principal, {
            requiredScope: reqScope,
            capability: grant.tool,
            tenant: requestedTenant,
          });
          if (!decision.allowed) return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
          const extraScopes = Object.hasOwn(ID_TOOL_EXTRA_REQUIRED_SCOPES, grant.tool)
            ? ID_TOOL_EXTRA_REQUIRED_SCOPES[grant.tool]
            : undefined;
          if (extraScopes) {
            for (const extraScope of extraScopes) {
              const extraDecision = evaluateMcpxAuthz(principal, {
                requiredScope: extraScope,
                capability: grant.tool,
                tenant: requestedTenant,
              });
              if (!extraDecision.allowed) return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
            }
          }
          const sanitized = sanitizeAndInjectOidcClaims(grant.args, principal.verifiedClaims);
          if (!sanitized.ok) {
            return rpcError(id, -32004, sanitized.message, sanitized.error, 403);
          }
          const idNavAuthorized =
            scopeMap === ID_TOOL_REQUIRED_SCOPES &&
            principal.capabilities.includes(ID_NAV_TOOL) &&
            evaluateMcpxAuthz(principal, {
              requiredScope: ID_NAV_SCOPE,
              capability: ID_NAV_TOOL,
              tenant: requestedTenant,
            }).allowed;
          const result = await handler(grant.tool, sanitized.args, env, {
            clientId: principal.principalId,
            ownerVerified: principal.ownerVerified,
            grantedScopes: principal.scopes,
            idNavAuthorized,
            authMethod: principal.authMethod,
            issuer: principal.issuer,
            oidcClaims: sanitized.oidcClaims,
          });
          if (!result.ok) {
            const code = result.status === 403 ? -32004 : result.status === 400 ? -32602 : -32000;
            const safeMessage = scrubSecrets(result.message, env as Record<string, unknown>, [bearer]);
            return rpcError(id, code, safeMessage, result.error, result.status);
          }
          return rpc(id, {
            structuredContent: result.data,
            content: [{ type: "text", text: JSON.stringify(result.data) }],
          });
        }
      }
      const requiredFleetScope = Object.hasOwn(FLEET_TOOL_REQUIRED_SCOPES, grant.tool)
        ? FLEET_TOOL_REQUIRED_SCOPES[grant.tool]
        : undefined;
      if (requiredFleetScope) {
        const principal = principalFromManagedGrant(
          {
            clientId: resolvedClientId,
            tool: grant.tool,
            scopes: grant.scopes,
            requiredScope: requiredFleetScope,
            capabilities: grant.capabilities,
            repos: grant.repos,
            tenant: grant.tenant,
            expiresAt: grant.expiresAt,
          },
          { capabilitiesMode: "explicit" },
        );
        const decision = evaluateMcpxAuthz(principal, {
          requiredScope: requiredFleetScope,
          capability: grant.tool,
          tenant: requestedTenant,
        });
        if (!decision.allowed) return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
        const fleetToken = buildFleetTokenFromPrincipal(principal);
        const outcome = await fleetCall(
          { jsonrpc: "2.0", id, method: "tools/call", params: { name: grant.tool, arguments: grant.args } },
          request,
          env,
          fleetToken,
          false,
        );
        return json(outcome.message ?? { jsonrpc: "2.0", id, result: {} }, outcome.status, outcome.extraHeaders);
      }
      return authorityFailure(id, "not_allowed", new URL(request.url).hostname);
    }
    const grant = await authority.discover(bearer, MANAGED_RESOURCE);
    if (!grant.ok) return authorityFailure(id, grant.reason, new URL(request.url).hostname);
    if (method === "notifications/initialized" && id === null)
      return new Response(null, { status: 202, headers: { "cache-control": "no-store" } });
    if (id === null) return rpcError(null, -32600, "A request ID is required.", "invalid_request", 400);
    if (method === "initialize") {
      return rpc(id, {
        protocolVersion: negotiateProtocolVersion(params),
        capabilities: { tools: MCP_TOOLS_CAPABILITY },
        serverInfo: { name: "developing-today-mcp", title: "Developing MCP", version: "1" },
        instructions: MCP_SERVER_INSTRUCTIONS,
      });
    }
    if (method === "ping") return rpc(id, {});
    if (method === "tools/list") {
      if (!Array.isArray(grant.tools) || grant.tools.length > MAX_MANAGED_TOOLS)
        return authorityFailure(id, "unavailable", new URL(request.url).hostname);
      const tools = expandWildcardManagedTools(grant.tools);
      const bridgeEntry = grant.tools.find((entry) => entry.tool === MCPX_BRIDGE_TOOL);
      if (bridgeEntry && resolvedDeps.listBridgeTools) {
        let bridgeArgs: Record<string, unknown> | undefined;
        if (ALIAS.test(bridgeEntry.alias)) {
          const bg = await authority.authorize(bearer, MANAGED_RESOURCE, bridgeEntry.alias, {}).catch(() => null);
          if (bg && bg.ok && bg.tool === MCPX_BRIDGE_TOOL) bridgeArgs = bg.args;
        }
        const bridgeTools = await resolvedDeps.listBridgeTools(request, env, message, bridgeArgs).catch(() => null);
        if (Array.isArray(bridgeTools)) {
          const seen = new Set(tools.map((t) => String(t["name"] ?? "")));
          for (const bt of bridgeTools) {
            const name = typeof bt["name"] === "string" ? bt["name"] : "";
            if (!name || seen.has(name)) continue;
            seen.add(name);
            tools.push(bt);
          }
        }
      }
      return rpc(id, { tools });
    }
    return rpcError(id, -32601, "Method not available for managed clients.", "method_not_found", 404);
  } catch {
    return authorityFailure(id, "unavailable", new URL(request.url).hostname);
  }
}
