// mcpx Worker (#13657): the public MCP front door for the
// self-hosted mcpx endpoint.
//
// Shape:
//   AI client -> https://mcpx.security.cab/mcp
//     Hosted clients (Claude, ChatGPT) connect from their own servers
//     and cannot pass a Cloudflare Access login here, so /mcp is
//     guarded by this Worker's OAuth 2.1 authorization server
//     (src/oauth.ts): a Bearer access token issued through /authorize,
//     or the machine bearer for the owner's own tooling. The one path
//     still behind Access is /authorize — only the owner's Google
//     identity reaches the approval page.
//   this Worker -> https://mcpx-link.security.cab/mcp
//     A second Access app guards the bridge door with a service-token-
//     only policy; the Worker presents that token (ACCESS_CLIENT_ID /
//     ACCESS_CLIENT_SECRET, uploaded as per-version secrets).
//   bridge door -> sandbox-link Cloudflare Tunnel ->
//     http://localhost:8932 bridge proxy on the laptop -> the mcpx
//     daemon's /mcp endpoint, discovered via the daemon state
//     descriptor. The daemon is loopback-only and unauthenticated;
//     this door is its security boundary, and /v1/* is never proxied.
//
// Bare-path equivalence: requests to / are handled exactly as /mcp —
// same auth gate, same proxying (the upstream path is always /mcp).
//
// The /mcp proxy is a transparent streamable-HTTP proxy: method,
// headers and body pass through, and the response (including the
// Mcp-Session-Id header and any SSE stream) passes back untouched.
// The one query parameter the door consumes itself is `ns`: it is
// parsed once, in the router, into a per-request filter selector
// (src/filter.ts), stripped before proxying, and handed to the
// proxy/filter layer; every other query parameter passes through.

import { WorkerEntrypoint } from "cloudflare:workers";
import { applyOidcArgDefaults, sanitizeAndInjectOidcClaims } from "../../../hosted-primitives/src/authz";
import {
  authenticateAccessToken,
  authorizationServerMetadata,
  authorizeGet,
  authorizePost,
  bootstrapExchangeEndpoint,
  bootstrapMintEndpoint,
  logoutEndpoint,
  MAX_ACCESS_TOKEN_TTL_S,
  MIN_ACCESS_TOKEN_TTL_S,
  mintBootstrapFromInput,
  protectedResourceMetadata,
  registerClient,
  RESOURCE,
  resourceForHost,
  revokeEndpoint,
  tokenEndpoint,
  validateScopes,
  type BootstrapMintInput,
  type BootstrapMintResult,
  type OAuthEnv,
  type TokenRecord,
} from "./oauth";

export type { BootstrapMintInput, BootstrapMintResult };
import {
  authorizeFilterSelector,
  capabilityCovers,
  filterMcpResponse,
  gateMcpRequestBody,
  jsonRpcError,
  mergeBatchRejections,
  parseScopeSet,
  resolveFilterSelector,
  type FilterSelector,
  type JsonRpcMessage,
} from "./filter";
import {
  JSONRPC_FORBIDDEN_CODE,
  JSONRPC_METHOD_NOT_FOUND_CODE,
  JSONRPC_UNAVAILABLE_CODE,
  extractBearerSecret,
  extractToolsFromMcpResponse,
  fetchAuthorizedFleetTools,
  handleFleetInitialize,
  handleFleetPing,
  handleFleetToolCall,
  hasAnyFleetScope,
  hasBridgeScope,
  isForbiddenFleetTool,
  isNotification,
  messageTargetsFleet,
  normalizeToolName,
  parseJsonRpcPayload,
  type FleetHostedEnv,
  type McpToolSchema,
} from "./fleet-mcp";
import { evaluateMcpxAuthz, extractTenantFromArgs, principalFromTokenRecord } from "./authz-adapter";
import { handleGitHttpRequest, isGitHttpPath } from "./git-http";
import { handleOidcExchange } from "./oidc-exchange";
import {
  GIT_REPLICA_SCOPES,
  GIT_REPLICA_TOOL_DEFINITIONS,
  GIT_REPLICA_TOOL_REQUIRED_SCOPES,
  handleGitReplicaToolCall,
  isGitReplicaToolName,
  type GitReplicaEnv,
} from "./git-replica-mcp";
import {
  ATLAS_SCOPES,
  ATLAS_TOOL_DEFINITIONS,
  ATLAS_TOOL_REQUIRED_SCOPES,
  handleAtlasToolCall,
  type AtlasEnv,
} from "./atlas-mcp";
import {
  CF_SCOPES,
  CF_TOOL_DEFINITIONS,
  CF_TOOL_REQUIRED_SCOPES,
  handleCfToolCall,
  type CfEnv,
} from "./cf-mcp";
import {
  TURSO_SCOPES,
  TURSO_TOOL_DEFINITIONS,
  TURSO_TOOL_REQUIRED_SCOPES,
  handleTursoToolCall,
  type TursoEnv,
} from "./turso-mcp";
import {
  scrubSecrets as scrubEnvSecrets,
  type AdapterCallContext,
  type AdapterCallResult,
  type AdapterToolDefinition,
  type UpstreamEnvSecrets,
} from "./upstream-registry";
import {
  LAUNCHPAD_CATALOG_SCHEMA,
  LAUNCHPAD_CATALOG_SCOPE,
  LAUNCHPAD_CATALOG_TOOL,
  LAUNCHPAD_SCOPES,
  LAUNCHPAD_TOOL_DEFINITIONS,
  LAUNCHPAD_TOOL_REQUIRED_SCOPES,
  handleLaunchpadToolCall,
  searchLaunchpadCatalog,
  type LaunchpadEnv,
} from "./launchpad-mcp";
import {
  ID_HOST_EXEC_TOOL,
  ID_NAV_SCHEMA,
  ID_NAV_SCOPE,
  ID_NAV_TOOL,
  ID_SCOPES,
  ID_TOOL_DEFINITIONS,
  ID_TOOL_EXTRA_REQUIRED_SCOPES,
  ID_TOOL_REQUIRED_SCOPES,
  callIdNav,
  handleIdToolCall,
  type IdAdapterEnv,
  type IdNavEnv,
} from "./id-mcp";
import {
  PM_SCOPES,
  PM_TOOL_DEFINITIONS,
  PM_TOOL_REQUIRED_SCOPES,
  handlePmToolCall,
  isPmToolName,
} from "./pm-mcp";

import { handleManagedMcp, managedBearer } from "./managed-mcp";
import { recordCommands } from "./command-log";
import {
  approveDeviceCodeRecord,
  denyDeviceCodeRecord,
  deviceAuthorizationEndpoint,
  deviceAuthorizeGet,
  deviceAuthorizePost,
  lookupDeviceCodeRecord,
} from "./device-auth";
import { adminEnrollEndpoint } from "./admin-enroll";
import { handleEnrollLinkProxy, type EnrollLinkBinding } from "./enroll-links-proxy";

export interface Env
  extends OAuthEnv,
    FleetHostedEnv,
    IdNavEnv,
    Omit<IdAdapterEnv, "OAUTH_KV">,
    GitReplicaEnv,
    AtlasEnv,
    CfEnv,
    TursoEnv,
    Omit<LaunchpadEnv, "OAUTH_KV">,
    UpstreamEnvSecrets {
  BRIDGE_BASE: string;
  ACCESS_CLIENT_ID: string;
  ACCESS_CLIENT_SECRET: string;
  // Bearer for the owner's machine clients (mcpx, curl): a Worker
  // secret staged by the automatic release workflow from the environment
  // secret of the same name; canonical value in fleet secrets as
  // mcpx.machine-bearer.
  MACHINE_BEARER: string;
  // Optional Secrets Door token for programmatic enrollment delivery (#35123).
  FLEET_SECRETS_DOOR_TOKEN?: string;
  // The commit this deployment was built from, stamped per deploy as
  // a plain-text var (#15793 criterion 1); absent/blank when the deploy
  // was unstamped, in which case /version answers "unknown".
  VERSION?: string;
}

function json(body: unknown, status = 200, extraHeaders?: Record<string, string>): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...extraHeaders },
  });
}

function bridgeCredsMissing(env: Env): boolean {
  return !env.BRIDGE_BASE || !env.ACCESS_CLIENT_ID || !env.ACCESS_CLIENT_SECRET;
}

const BRIDGE_CONTROL_TIMEOUT_MS = 4_000;
const BRIDGE_TOOL_CALL_TIMEOUT_MS = 30_000;

export const RESERVED_TOOL_PREFIXES = [
  "fleet.",
  "host.",
  "pool.",
  "agent.",
  "pm.",
  "launchpad.",
  "id.",
  "cloudflare.",
  "turso.",
  "atlas.",
  "cf.",
  "git.",
] as const;

function isReservedToolPrefix(normalizedName: string): boolean {
  return RESERVED_TOOL_PREFIXES.some((prefix) => normalizedName.startsWith(prefix));
}

function bridgeTemporarilyUnavailable(response: Response): boolean {
  return response.status === 502 || response.status === 503 || response.status === 504;
}

export function resolveBridgeSelector(bridgeArgs?: Record<string, unknown>): FilterSelector {
  const fullSelector: FilterSelector = { raw: "*", profile: "*", mode: "full", namespaces: [] };
  if (!bridgeArgs || bridgeArgs["ns"] === undefined || bridgeArgs["ns"] === null) {
    return fullSelector;
  }
  const rawNs = bridgeArgs["ns"];
  let nsValue: string | null = null;
  if (typeof rawNs === "string") {
    nsValue = rawNs.trim();
  } else if (Array.isArray(rawNs)) {
    const parts = rawNs
      .filter((item): item is string => typeof item === "string")
      .map((item) => item.trim())
      .filter((item) => item.length > 0);
    nsValue = parts.join(",");
  }
  if (nsValue === null) return fullSelector;
  const synthetic = new URL("https://mcpx.security.cab/mcp");
  synthetic.searchParams.set("ns", nsValue);
  return resolveFilterSelector(synthetic);
}

type BridgeToolsListResult =
  | { ok: true; tools: McpToolSchema[] }
  | {
      ok: false;
      kind: "unavailable" | "unauthorized" | "error";
      error: "bridge_tools_unavailable" | "bridge_tools_unauthorized";
      http_status?: number;
    };

interface ProviderStatus {
  provider: "bridge" | "fleet" | "launchpad" | "id" | "git-replica" | "atlas" | "cf" | "turso" | "pm";
  status: "ok" | "degraded" | "unauthorized";
  error?: string;
  http_status?: number;
}

function clonePostRequestWithBody(original: Request, bodyText: string): Request {
  const headers = new Headers(original.headers);
  headers.delete("content-length");
  headers.set("content-type", "application/json");
  return new Request(original.url, {
    method: "POST",
    headers,
    body: bodyText,
  });
}

async function fetchBridgeToolsList(
  request: Request,
  env: Env,
  selector: FilterSelector,
  message: JsonRpcMessage,
): Promise<BridgeToolsListResult> {
  if (bridgeCredsMissing(env)) {
    return { ok: false, kind: "unavailable", error: "bridge_tools_unavailable" };
  }
  const subReq = clonePostRequestWithBody(request, JSON.stringify(message));
  let res: Response;
  try {
    res = await proxyMcp(
      subReq,
      env,
      selector,
      JSON.stringify(message),
      AbortSignal.timeout(BRIDGE_CONTROL_TIMEOUT_MS),
    );
  } catch {
    return { ok: false, kind: "unavailable", error: "bridge_tools_unavailable" };
  }
  if (!res.ok) {
    if (res.status === 401 || res.status === 403) {
      return { ok: false, kind: "unauthorized", error: "bridge_tools_unauthorized", http_status: res.status };
    }
    return {
      ok: false,
      kind: bridgeTemporarilyUnavailable(res) ? "unavailable" : "error",
      error: "bridge_tools_unavailable",
      http_status: res.status,
    };
  }
  const contentType = res.headers.get("content-type") ?? "";
  const text = await res.text();
  const extracted = extractToolsFromMcpResponse(text, contentType);
  if (!extracted) {
    return { ok: false, kind: "error", error: "bridge_tools_unavailable", http_status: res.status };
  }
  return { ok: true, tools: extracted.tools };
}

function launchpadToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return (
    message.method === "tools/call" && typeof name === "string" && normalizeToolName(name).startsWith("launchpad.")
  );
}

function idNavToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && typeof name === "string" && normalizeToolName(name).startsWith("id.");
}

function gitReplicaToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && isGitReplicaToolName(name);
}

function atlasToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && typeof name === "string" && normalizeToolName(name).startsWith("atlas.");
}

function cfToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && typeof name === "string" && normalizeToolName(name).startsWith("cf.");
}

function tursoToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && typeof name === "string" && normalizeToolName(name).startsWith("turso.");
}

function pmToolTarget(message: JsonRpcMessage): boolean {
  const name = message.params?.name;
  return message.method === "tools/call" && isPmToolName(name);
}

function filterAdapterSchemas(
  definitions: ReadonlyArray<AdapterToolDefinition>,
  requiredScopes: Readonly<Record<string, string>>,
  tokenScopes: ReadonlySet<string>,
  capabilities: readonly string[],
  skipNames?: ReadonlySet<string>,
): McpToolSchema[] {
  return definitions
    .filter((def) => {
      if (skipNames?.has(def.name)) return false;
      const reqScope = Object.hasOwn(requiredScopes, def.name) ? requiredScopes[def.name] : undefined;
      if (!reqScope || !tokenScopes.has(reqScope)) return false;
      return capabilities.length === 0 || capabilities.some((cap) => capabilityCovers(cap, def.name));
    })
    .map((def) => ({
      name: def.name,
      description: def.description,
      inputSchema: def.inputSchema,
    }));
}

export async function dispatchOAuthAdapterCall(
  msg: JsonRpcMessage,
  toolName: string,
  requiredScopes: Readonly<Record<string, string>>,
  handler: (
    name: string,
    args: Record<string, unknown>,
    env: unknown,
    context: AdapterCallContext,
  ) => Promise<AdapterCallResult>,
  env: Env,
  tokenScopes: ReadonlySet<string>,
  capabilities: readonly string[],
  clientId: string,
  ownerVerified: boolean,
  scrub: (text: string) => string,
  nsLabel: string,
  token?: TokenRecord,
  toolDefinitions?: ReadonlyArray<AdapterToolDefinition>,
  options?: {
    idNavAuthorized?: boolean;
    extraRequiredScopes?: Readonly<Record<string, readonly string[]>>;
  },
): Promise<{ status: number; message: JsonRpcMessage; extraHeaders: Record<string, string> }> {
  const reqScope = Object.hasOwn(requiredScopes, toolName) ? requiredScopes[toolName] : undefined;
  const rawArgs = msg.params?.["arguments"];
  if (rawArgs !== undefined && (rawArgs === null || typeof rawArgs !== "object" || Array.isArray(rawArgs))) {
    return {
      status: 400,
      extraHeaders: { "cache-control": "no-store" },
      message: makeRpcError(msg.id, -32602, "params.arguments must be a JSON object", "invalid_args", 400),
    };
  }
  const argsObj = (rawArgs ?? {}) as Record<string, unknown>;
  const principal = principalFromTokenRecord(
    token ?? {
      client_id: clientId,
      agent_id: clientId,
      seat: clientId,
      resource: RESOURCE,
      scope: [...tokenScopes].join(" "),
      repos: [],
      installations: [],
      capabilities: [...capabilities],
      family_id: clientId,
      issued_at: 0,
      expires_at: Number.MAX_SAFE_INTEGER,
    },
    {
      ownerVerified,
      // Preserve backwards compatibility for legacy non-fleet tokens with empty capabilities: [].
      capabilitiesMode: "scope-implies-tools",
    },
  );
  if (!reqScope) {
    return {
      status: 403,
      extraHeaders: { "cache-control": "no-store" },
      message: makeRpcError(msg.id, JSONRPC_FORBIDDEN_CODE, `${nsLabel} access not granted`, "forbidden_capability", 403),
    };
  }
  const sanitized = sanitizeAndInjectOidcClaims(argsObj, principal.verifiedClaims);
  if (!sanitized.ok) {
    return {
      status: 403,
      extraHeaders: { "cache-control": "no-store" },
      message: makeRpcError(msg.id, JSONRPC_FORBIDDEN_CODE, sanitized.message, sanitized.error, 403),
    };
  }
  const toolDef = toolDefinitions?.find((t) => t.name === toolName);
  const schemaProps =
    toolDef &&
    toolDef.inputSchema &&
    typeof toolDef.inputSchema["properties"] === "object" &&
    toolDef.inputSchema["properties"] !== null &&
    !Array.isArray(toolDef.inputSchema["properties"])
      ? (toolDef.inputSchema["properties"] as Record<string, unknown>)
      : undefined;
  const allowedOidcDefaults = schemaProps
    ? (["repo", "ref", "workflow", "actor"] as const).filter((k) => Object.hasOwn(schemaProps, k))
    : [];
  const effectiveArgs = applyOidcArgDefaults(sanitized.args, sanitized.oidcClaims, allowedOidcDefaults);
  const requestedTenant = extractTenantFromArgs(effectiveArgs);
  const decision = evaluateMcpxAuthz(principal, {
    requiredScope: reqScope,
    capability: toolName,
    tenant: requestedTenant,
  });
  if (!decision.allowed) {
    const errCode = decision.reason.startsWith("missing_scope:") ? "insufficient_scope" : "forbidden_capability";
    return {
      status: 403,
      extraHeaders: { "cache-control": "no-store" },
      message: makeRpcError(msg.id, JSONRPC_FORBIDDEN_CODE, `${nsLabel} access not granted`, errCode, 403),
    };
  }
  const extraScopes =
    options?.extraRequiredScopes && Object.hasOwn(options.extraRequiredScopes, toolName)
      ? options.extraRequiredScopes[toolName]
      : undefined;
  if (extraScopes) {
    for (const extraScope of extraScopes) {
      const extraDecision = evaluateMcpxAuthz(principal, {
        requiredScope: extraScope,
        capability: toolName,
        tenant: requestedTenant,
      });
      if (!extraDecision.allowed) {
        const errCode = extraDecision.reason.startsWith("missing_scope:")
          ? "insufficient_scope"
          : "forbidden_capability";
        return {
          status: 403,
          extraHeaders: { "cache-control": "no-store" },
          message: makeRpcError(msg.id, JSONRPC_FORBIDDEN_CODE, `${nsLabel} access not granted`, errCode, 403),
        };
      }
    }
  }
  const result = await handler(toolName, effectiveArgs, env, {
    clientId,
    ownerVerified: principal.ownerVerified,
    grantedScopes: principal.scopes,
    idNavAuthorized: options?.idNavAuthorized === true,
    authMethod: principal.authMethod,
    issuer: principal.issuer,
    oidcClaims: sanitized.oidcClaims,
  });
  if (!result.ok) {
    const rpcCode =
      result.status === 400 ? -32602 : result.status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_UNAVAILABLE_CODE;
    return {
      status: result.status,
      extraHeaders: { "cache-control": "no-store" },
      message: makeRpcError(msg.id, rpcCode, scrub(result.message), result.error, result.status),
    };
  }
  return {
    status: 200,
    extraHeaders: { "cache-control": "no-store" },
    message: {
      jsonrpc: "2.0",
      id: msg.id ?? null,
      result: {
        structuredContent: result.data,
        content: [{ type: "text", text: JSON.stringify(result.data) }],
      },
    },
  };
}

export function mergeToolLists(bridgeTools: McpToolSchema[], hostedTools: McpToolSchema[]): McpToolSchema[] {
  const out: McpToolSchema[] = [];
  const seen = new Set<string>();
  // Authorized hosted schemas (fleet.*, launchpad.*, id.*) take precedence over any bridge entry.
  for (const tool of hostedTools) {
    if (typeof tool?.name !== "string") continue;
    const normalized = normalizeToolName(tool.name);
    if (!normalized || seen.has(normalized)) continue;
    seen.add(normalized);
    out.push(tool);
  }
  for (const tool of bridgeTools) {
    if (typeof tool?.name !== "string") continue;
    const normalized = normalizeToolName(tool.name);
    if (!normalized || isReservedToolPrefix(normalized)) continue;
    if (!seen.has(normalized)) {
      seen.add(normalized);
      out.push(tool);
    }
  }
  return out;
}

function makeRpcError(id: unknown, code: number, message: string, error: string, status: number): JsonRpcMessage {
  return {
    jsonrpc: "2.0",
    id: id ?? null,
    error: {
      code,
      message,
      data: { error, status },
    },
  };
}

async function parseBridgeRpcMessage(
  passthrough: Response,
  id: unknown,
): Promise<{ status: number; message: JsonRpcMessage }> {
  const contentType = (passthrough.headers.get("content-type") ?? "").toLowerCase();
  const text = await passthrough.text();
  if (contentType.includes("text/event-stream")) {
    for (const line of text.split("\n")) {
      if (!line.startsWith("data:")) continue;
      const payload = line.slice("data:".length).trim();
      if (!payload || payload === "[DONE]") continue;
      try {
        const parsed = JSON.parse(payload) as JsonRpcMessage | JsonRpcMessage[];
        const first = Array.isArray(parsed) ? parsed[0] : parsed;
        if (first && typeof first === "object") {
          return { status: passthrough.status, message: first };
        }
      } catch {
        // continue scanning SSE events
      }
    }
    return {
      status: 502,
      message: makeRpcError(id, JSONRPC_UNAVAILABLE_CODE, "invalid bridge response", "bridge_invalid_response", 502),
    };
  }
  try {
    const parsed = JSON.parse(text) as JsonRpcMessage;
    return { status: passthrough.status, message: parsed };
  } catch {
    return {
      status: 502,
      message: makeRpcError(id, JSONRPC_UNAVAILABLE_CODE, "invalid bridge response", "bridge_invalid_response", 502),
    };
  }
}

/** The #15793 criterion-1 answer: the deployed commit from the
 * VERSION var (stamped per deploy), or "unknown" unstamped — the
 * `version`-field shape the edge probe reads (commitOf in
 * pm-stack/console/edge/src/worker-checks.ts). */
export function versionAnswer(env: Env): { ok: true; service: string; version: string } {
  const version = typeof env.VERSION === "string" ? env.VERSION.trim() : "";
  return { ok: true, service: "mcpx", version: version || "unknown" };
}

async function handleFetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname;

    // #15793 criterion 1: unauthenticated, ahead of every other
    // route — it reads no state and no secret.
    if (path === "/version") {
      if (request.method !== "GET") return json({ error: "method not allowed" }, 405);
      return json(versionAnswer(env));
    }

    if (path === "/healthz") {
      return json({ ok: true, service: "mcpx" });
    }

    // OAuth authorization-server surface (src/oauth.ts).
    if (path === "/.well-known/oauth-protected-resource" || path === "/.well-known/oauth-protected-resource/mcp") {
      return protectedResourceMetadata(url);
    }
    if (path === "/.well-known/oauth-authorization-server" || path === "/.well-known/openid-configuration") {
      return authorizationServerMetadata(env.PM_MANAGED_AUTHORITY !== undefined, url);
    }
    if (path === "/register") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return registerClient(request, env);
    }
    if (path === "/authorize") {
      if (request.method === "GET") return authorizeGet(request, env);
      if (request.method === "POST") return authorizePost(request, env);
      return json({ error: "method not allowed" }, 405);
    }
    if (path === "/oauth/device_authorization") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return deviceAuthorizationEndpoint(request, env);
    }
    if (path === "/authorize/device") {
      if (request.method === "GET") return deviceAuthorizeGet(request, env);
      if (request.method === "POST") return deviceAuthorizePost(request, env);
      return json({ error: "method not allowed" }, 405);
    }
    if (path === "/token") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return tokenEndpoint(request, env);
    }
    if (path === "/revoke") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return revokeEndpoint(request, env);
    }
    if (path === "/logout") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return logoutEndpoint(request, env);
    }
    if (path === "/oauth/bootstrap/mint") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return bootstrapMintEndpoint(request, env);
    }
    if (path === "/oauth/bootstrap/exchange") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return bootstrapExchangeEndpoint(request, env);
    }
    if (path === "/admin/enroll") {
      if (request.method !== "POST") return json({ error: "method not allowed" }, 405);
      return adminEnrollEndpoint(request, env);
    }
    if (path === "/oidc/exchange") {
      return handleOidcExchange(request, env);
    }
    if (isGitHttpPath(path)) {
      return handleGitHttpRequest(request, env);
    }
    const enrollLinkResponse = await handleEnrollLinkProxy(
      request,
      env.PM_MANAGED_AUTHORITY as EnrollLinkBinding | undefined,
    );
    if (enrollLinkResponse) {
      return enrollLinkResponse;
    }

    // Bare-path equivalence: / is the same door as /mcp.
    if (path !== "/mcp" && path !== "/") {
      return json({ error: "not found" }, 404);
    }

    const managed = managedBearer(request);
    if (managed !== undefined) {
      return handleManagedMcp(request, managed, env.PM_MANAGED_AUTHORITY, env, {
        listBridgeTools: async (req, _e, msg, bridgeArgs) => {
          if (bridgeCredsMissing(env)) return null;
          const res = await fetchBridgeToolsList(req, env, resolveBridgeSelector(bridgeArgs), msg as JsonRpcMessage);
          return res.ok ? (res.tools as Record<string, unknown>[]) : null;
        },
        proxyBridge: async (req, _e, rawBody, bridgeArgs) => {
          if (bridgeCredsMissing(env)) return json({ error: "bridge credentials are not configured" }, 503);
          return proxyMcp(
            req,
            env,
            resolveBridgeSelector(bridgeArgs),
            rawBody,
            AbortSignal.timeout(BRIDGE_TOOL_CALL_TIMEOUT_MS),
          );
        },
      });
    }
    const auth = await authenticateAccessToken(request, env);
    if (!auth.ok) {
      const headers: Record<string, string> = { "content-type": "application/json" };
      if (auth.status === 401) {
        // Point at this host's PRM document (host-relative resource
        // for known hosts, canonical otherwise) so clients that
        // entered an alternate hostname validate against it.
        const prmOrigin = new URL(resourceForHost(url.hostname)).origin;
        headers["WWW-Authenticate"] =
          `Bearer resource_metadata="${prmOrigin}/.well-known/oauth-protected-resource"`;
      }
      return new Response(
        JSON.stringify(
          auth.status === 401 && auth.error === "invalid_token" && auth.reason === "missing or malformed Bearer token"
            ? { error: "unauthorized" }
            : { error: auth.error, error_description: auth.reason },
        ),
        { status: auth.status, headers },
      );
    }

    // Enforce the requested `ns` selector strictly against the
    // authenticated TokenRecord's scope and capabilities (#32235, F20).
    // Caller-supplied `?ns=*` can never widen access beyond the token,
    // even when targeting `fleet.*` tools.
    const hasFleet = hasAnyFleetScope(auth.token);
    const hasBridge = hasBridgeScope(auth.token);
    const hasNsParam = [...url.searchParams.keys()].some((k) => k.toLowerCase() === "ns");
    const tokenScopes = parseScopeSet(auth.token.scope);
    const hasGitReplica = GIT_REPLICA_SCOPES.some((s) => tokenScopes.has(s));
    const hasAtlas = Object.values(ATLAS_SCOPES).some((s) => tokenScopes.has(s));
    const hasCf = Object.values(CF_SCOPES).some((s) => tokenScopes.has(s));
    const hasTurso = Object.values(TURSO_SCOPES).some((s) => tokenScopes.has(s));
    // This direct private namespace is not an upstream bridge selector.
    const launchpadGrant =
      auth.source === "oauth" && auth.token.launchpad_owner_grant === true && !hasNsParam
        ? {
            ownerVerified: true,
            scopes: [...tokenScopes],
            capabilities: auth.token.capabilities,
          }
        : undefined;
    const hasLaunchpad =
      launchpadGrant !== undefined &&
      launchpadGrant.scopes.includes(LAUNCHPAD_CATALOG_SCOPE) &&
      launchpadGrant.capabilities.includes(LAUNCHPAD_CATALOG_TOOL);
    const hasLaunchpadApi =
      !hasNsParam && (tokenScopes.has(LAUNCHPAD_SCOPES.READ) || tokenScopes.has(LAUNCHPAD_SCOPES.WRITE));
    const idNavGrant =
      auth.source === "oauth" && auth.token.id_owner_grant === true && !hasNsParam
        ? {
            ownerVerified: true,
            scopes: [...tokenScopes],
            capabilities: auth.token.capabilities,
          }
        : undefined;
    const hasIdNav =
      idNavGrant !== undefined &&
      idNavGrant.scopes.includes(ID_NAV_SCOPE) &&
      idNavGrant.capabilities.includes(ID_NAV_TOOL);
    const hasIdApi = !hasNsParam && (tokenScopes.has(ID_SCOPES.READ) || tokenScopes.has(ID_SCOPES.WRITE));
    const hasPm = !hasNsParam && PM_SCOPES.some((s) => tokenScopes.has(s));
    const hasAnyLaunchpad = hasLaunchpad || hasLaunchpadApi;
    const hasAnyId = hasIdNav || hasIdApi;
    const hasHostedNamespace =
      hasFleet || hasAnyLaunchpad || hasAnyId || hasGitReplica || hasAtlas || hasCf || hasTurso || hasPm;

    let selector: FilterSelector | null = null;
    if (hasBridge || hasNsParam) {
      const authz = authorizeFilterSelector(url, {
        scope: auth.token.scope,
        capabilities: auth.token.capabilities,
      });
      if (!authz.ok) {
        return json({ error: authz.error, error_description: authz.reason }, authz.status, {
          "cache-control": "no-store",
        });
      }
      selector = authz.selector;
    }

    // Non-POST requests (e.g., GET SSE stream / DELETE session) belong to the bridge door.
    if (request.method !== "POST") {
      if (!hasBridge) {
        return json({ error: "method not allowed" }, 405, { allow: "POST" });
      }
      if (bridgeCredsMissing(env)) {
        return json({ error: "bridge credentials are not configured" }, 500);
      }
      return proxyMcp(request, env, selector!);
    }

    const rawBody = await request.text();
    const parsed = parseJsonRpcPayload(rawBody);
    const anyFleetTarget = parsed ? parsed.messages.some(messageTargetsFleet) : false;

    const anyLaunchpadTarget = parsed ? parsed.messages.some(launchpadToolTarget) : false;
    const anyIdNavTarget = parsed ? parsed.messages.some(idNavToolTarget) : false;
    const anyGitReplicaTarget = parsed ? parsed.messages.some(gitReplicaToolTarget) : false;
    const anyAtlasTarget = parsed ? parsed.messages.some(atlasToolTarget) : false;
    const anyCfTarget = parsed ? parsed.messages.some(cfToolTarget) : false;
    const anyTursoTarget = parsed ? parsed.messages.some(tursoToolTarget) : false;
    const anyPmTarget = parsed ? parsed.messages.some(pmToolTarget) : false;

    // Pure legacy bridge path (no local tool scope or targeted local tool).
    if (
      !hasHostedNamespace &&
      !anyFleetTarget &&
      !anyLaunchpadTarget &&
      !anyIdNavTarget &&
      !anyGitReplicaTarget &&
      !anyAtlasTarget &&
      !anyCfTarget &&
      !anyTursoTarget &&
      !anyPmTarget
    ) {
      if (!hasBridge) {
        return json(
          {
            error: "insufficient_scope",
            error_description: 'token lacks "mcpx" bridge scope or a canonical hosted namespace scope',
          },
          403,
          { "cache-control": "no-store" },
        );
      }
      if (bridgeCredsMissing(env)) {
        return json({ error: "bridge credentials are not configured" }, 500);
      }
      return proxyMcp(request, env, selector!, rawBody);
    }

    if (!parsed) {
      if (hasBridge) {
        if (bridgeCredsMissing(env)) {
          return json({ error: "bridge credentials are not configured" }, 500);
        }
        return proxyMcp(request, env, selector!, rawBody);
      }
      return json({ jsonrpc: "2.0", id: null, error: { code: -32700, message: "Parse error" } }, 400, {
        "cache-control": "no-store",
      });
    }

    const rawOAuthToken = extractBearerSecret(request);
    const scrub = (text: string) => scrubEnvSecrets(text, env, [rawOAuthToken]);

    const dispatchSingleMessage = async (
      msg: JsonRpcMessage,
      isSingleRequest: boolean,
    ): Promise<{
      status: number;
      message: JsonRpcMessage | null;
      extraHeaders?: Record<string, string>;
      passthrough?: Response;
    }> => {
      if (isNotification(msg)) {
        if (hasBridge && !bridgeCredsMissing(env) && isSingleRequest) {
          const passthrough = await proxyMcp(
            request,
            env,
            selector!,
            rawBody,
            AbortSignal.timeout(BRIDGE_CONTROL_TIMEOUT_MS),
          );
          // Only an already authorized hosted namespace can keep working
          // during a bridge outage; never hide an authorization denial.
          if (!hasHostedNamespace || !bridgeTemporarilyUnavailable(passthrough)) {
            return { status: passthrough.status, message: null, passthrough };
          }
        }
        return { status: 202, message: null };
      }

      if (msg.method === "initialize") {
        if (hasBridge && !bridgeCredsMissing(env) && isSingleRequest) {
          const passthrough = await proxyMcp(
            request,
            env,
            selector!,
            rawBody,
            AbortSignal.timeout(BRIDGE_CONTROL_TIMEOUT_MS),
          );
          // Only an already authorized hosted namespace can keep working
          // during a bridge outage; never hide an authorization denial.
          if (!hasHostedNamespace || !bridgeTemporarilyUnavailable(passthrough)) {
            return { status: passthrough.status, message: null, passthrough };
          }
        }
        return handleFleetInitialize(msg);
      }

      if (msg.method === "ping") {
        if (hasBridge && !bridgeCredsMissing(env) && isSingleRequest) {
          const passthrough = await proxyMcp(
            request,
            env,
            selector!,
            rawBody,
            AbortSignal.timeout(BRIDGE_CONTROL_TIMEOUT_MS),
          );
          // Only an already authorized hosted namespace can keep working
          // during a bridge outage; never hide an authorization denial.
          if (!hasHostedNamespace || !bridgeTemporarilyUnavailable(passthrough)) {
            return { status: passthrough.status, message: null, passthrough };
          }
        }
        return handleFleetPing(msg);
      }

      if (msg.method === "tools/list") {
        const fleetRes = hasFleet ? await fetchAuthorizedFleetTools(env, auth.token, rawOAuthToken) : null;
        const gitReplicaSchemas: McpToolSchema[] = hasGitReplica
          ? GIT_REPLICA_TOOL_DEFINITIONS.filter(
              (def) =>
                auth.token.capabilities.length === 0 ||
                auth.token.capabilities.some((cap) => capabilityCovers(cap, def.name)),
            ).map((def) => ({
              name: def.name,
              description: def.description,
              inputSchema: def.inputSchema,
            }))
          : [];
        const atlasSchemas = hasAtlas
          ? filterAdapterSchemas(ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES, tokenScopes, auth.token.capabilities)
          : [];
        const cfSchemas = hasCf
          ? filterAdapterSchemas(CF_TOOL_DEFINITIONS, CF_TOOL_REQUIRED_SCOPES, tokenScopes, auth.token.capabilities)
          : [];
        const tursoSchemas = hasTurso
          ? filterAdapterSchemas(TURSO_TOOL_DEFINITIONS, TURSO_TOOL_REQUIRED_SCOPES, tokenScopes, auth.token.capabilities)
          : [];
        const launchpadApiSchemas = hasLaunchpadApi
          ? filterAdapterSchemas(
              LAUNCHPAD_TOOL_DEFINITIONS,
              LAUNCHPAD_TOOL_REQUIRED_SCOPES,
              tokenScopes,
              auth.token.capabilities,
              hasLaunchpad ? new Set([LAUNCHPAD_CATALOG_TOOL]) : undefined,
            )
          : [];
        const idSkipNames = new Set<string>([ID_NAV_TOOL]);
        if (!tokenScopes.has("hosts:exec")) {
          idSkipNames.add(ID_HOST_EXEC_TOOL);
        }
        const idApiSchemas = hasIdApi
          ? filterAdapterSchemas(
              ID_TOOL_DEFINITIONS,
              ID_TOOL_REQUIRED_SCOPES,
              tokenScopes,
              auth.token.capabilities,
              idSkipNames,
            )
          : [];
        const pmSchemas = hasPm
          ? filterAdapterSchemas(PM_TOOL_DEFINITIONS, PM_TOOL_REQUIRED_SCOPES, tokenScopes, auth.token.capabilities)
          : [];
        const hostedSchemas: McpToolSchema[] = [
          ...(fleetRes?.ok ? fleetRes.tools : []),
          ...(hasLaunchpad ? [LAUNCHPAD_CATALOG_SCHEMA] : []),
          ...launchpadApiSchemas,
          ...(hasIdNav ? [ID_NAV_SCHEMA] : []),
          ...idApiSchemas,
          ...gitReplicaSchemas,
          ...atlasSchemas,
          ...cfSchemas,
          ...tursoSchemas,
          ...pmSchemas,
        ];
        const hasAnyAdapter = hasAnyLaunchpad || hasAnyId || hasGitReplica || hasAtlas || hasCf || hasTurso || hasPm;

        const buildFleetProviderStatus = (): ProviderStatus | null => {
          if (!hasFleet || !fleetRes) return null;
          if (fleetRes.ok) return { provider: "fleet", status: "ok" };
          return {
            provider: "fleet",
            status: fleetRes.status === 401 || fleetRes.status === 403 ? "unauthorized" : "degraded",
            error: scrub(fleetRes.error),
            http_status: fleetRes.status,
          };
        };

        const appendAdapterProviders = (providers: ProviderStatus[]): void => {
          if (hasAnyLaunchpad) providers.push({ provider: "launchpad", status: "ok" });
          if (hasAnyId) providers.push({ provider: "id", status: "ok" });
          if (hasGitReplica) providers.push({ provider: "git-replica", status: "ok" });
          if (hasAtlas) providers.push({ provider: "atlas", status: "ok" });
          if (hasCf) providers.push({ provider: "cf", status: "ok" });
          if (hasTurso) providers.push({ provider: "turso", status: "ok" });
          if (hasPm) providers.push({ provider: "pm", status: "ok" });
        };

        if (!hasBridge) {
          if (hasAnyAdapter) {
            const tools = mergeToolLists([], hostedSchemas);
            const providers: ProviderStatus[] = [];
            const fleetStatus = buildFleetProviderStatus();
            if (fleetStatus) providers.push(fleetStatus);
            appendAdapterProviders(providers);
            const result =
              fleetRes && !fleetRes.ok
                ? {
                    tools,
                    _meta: {
                      fleet_tools_error: scrub(fleetRes.error),
                      fleet_tools_status: fleetRes.status,
                      providers,
                    },
                  }
                : { tools };
            return {
              status: 200,
              extraHeaders: { "cache-control": "no-store" },
              message: { jsonrpc: "2.0", id: msg.id ?? null, result },
            };
          }
          if (!fleetRes || !fleetRes.ok) {
            const status = fleetRes ? fleetRes.status : 403;
            const code = status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_UNAVAILABLE_CODE;
            const errCode = fleetRes ? fleetRes.error : "insufficient_scope";
            const errMsg = fleetRes ? scrub(fleetRes.message) : "token lacks fleet scope";
            return {
              status,
              extraHeaders: { "cache-control": "no-store" },
              message: makeRpcError(msg.id, code, errMsg, errCode, status),
            };
          }
          return {
            status: 200,
            extraHeaders: { "cache-control": "no-store" },
            message: { jsonrpc: "2.0", id: msg.id ?? null, result: { tools: mergeToolLists([], fleetRes.tools) } },
          };
        }

        // Dual-scope caller: merge authorized hosted tools with bridge tools.
        const bridgeRes = await fetchBridgeToolsList(request, env, selector!, msg);
        if (!bridgeRes.ok && (!fleetRes || !fleetRes.ok) && !hasAnyAdapter) {
          if (!fleetRes && bridgeRes.kind === "unauthorized") {
            const status = bridgeRes.http_status ?? 403;
            return {
              status,
              extraHeaders: { "cache-control": "no-store" },
              message: makeRpcError(
                msg.id,
                JSONRPC_FORBIDDEN_CODE,
                "bridge authorization denied",
                bridgeRes.error,
                status,
              ),
            };
          }
          const status = fleetRes
            ? fleetRes.status
            : bridgeRes.kind === "unauthorized"
              ? (bridgeRes.http_status ?? 403)
              : 503;
          const errCode = fleetRes ? fleetRes.error : bridgeRes.error;
          const errMsg = fleetRes ? scrub(fleetRes.message) : "upstream tools unavailable";
          return {
            status,
            extraHeaders: { "cache-control": "no-store" },
            message: makeRpcError(
              msg.id,
              status === 401 || status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_UNAVAILABLE_CODE,
              errMsg,
              errCode,
              status,
            ),
          };
        }
        const merged = mergeToolLists(bridgeRes.ok ? bridgeRes.tools : [], hostedSchemas);
        const resultPayload: Record<string, unknown> = { tools: merged };
        const upstreamStatus: Record<string, unknown> = {};
        const providers: ProviderStatus[] = [
          bridgeRes.ok
            ? { provider: "bridge", status: "ok" }
            : {
                provider: "bridge",
                status: bridgeRes.kind === "unauthorized" ? "unauthorized" : "degraded",
                error: bridgeRes.error,
                ...(bridgeRes.http_status !== undefined ? { http_status: bridgeRes.http_status } : {}),
              },
        ];
        const fleetStatus = buildFleetProviderStatus();
        if (fleetStatus) providers.push(fleetStatus);
        appendAdapterProviders(providers);

        if (!bridgeRes.ok) {
          upstreamStatus.bridge_tools_error = bridgeRes.error;
          if (bridgeRes.http_status !== undefined && bridgeRes.kind === "unauthorized") {
            upstreamStatus.bridge_tools_status = bridgeRes.http_status;
          }
        }
        if (fleetRes && !fleetRes.ok) {
          upstreamStatus.fleet_tools_error = scrub(fleetRes.error);
          upstreamStatus.fleet_tools_status = fleetRes.status;
        }
        if (Object.keys(upstreamStatus).length > 0) {
          upstreamStatus.providers = providers;
          resultPayload["_meta"] = upstreamStatus;
        }
        return {
          status: 200,
          extraHeaders: { "cache-control": "no-store" },
          message: { jsonrpc: "2.0", id: msg.id ?? null, result: resultPayload },
        };
      }

      if (msg.method === "tools/call") {
        if (launchpadToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          if (toolName === LAUNCHPAD_CATALOG_TOOL && hasLaunchpad) {
            const args = msg.params?.arguments;
            const result = await searchLaunchpadCatalog(launchpadGrant, args === undefined ? {} : args);
            if (!result.ok) {
              const status = result.error === "invalid_args" ? 400 : result.error === "forbidden_capability" ? 403 : 503;
              return {
                status,
                extraHeaders: { "cache-control": "no-store" },
                message: makeRpcError(
                  msg.id,
                  status === 400 ? -32602 : status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_UNAVAILABLE_CODE,
                  result.error === "catalog_unavailable"
                    ? "Launchpad catalog unavailable"
                    : "Launchpad catalog request refused",
                  result.error,
                  status,
                ),
              };
            }
            const data = { results: result.results };
            return {
              status: 200,
              extraHeaders: { "cache-control": "no-store" },
              message: {
                jsonrpc: "2.0",
                id: msg.id ?? null,
                result: {
                  structuredContent: data,
                  content: [{ type: "text", text: JSON.stringify(data) }],
                },
              },
            };
          }
          if (!hasLaunchpadApi || toolName === LAUNCHPAD_CATALOG_TOOL) {
            return {
              status: 403,
              extraHeaders: { "cache-control": "no-store" },
              message: makeRpcError(
                msg.id,
                JSONRPC_FORBIDDEN_CODE,
                "Launchpad catalog access not granted",
                "forbidden_capability",
                403,
              ),
            };
          }
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            LAUNCHPAD_TOOL_REQUIRED_SCOPES,
            handleLaunchpadToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "launchpad",
            auth.token,
            LAUNCHPAD_TOOL_DEFINITIONS,
          );
        }
        if (idNavToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          if (toolName === ID_NAV_TOOL && hasIdNav) {
            const args = msg.params?.arguments;
            const result = await callIdNav(idNavGrant, args === undefined ? {} : args, env);
            if (!result.ok) {
              const status = result.error === "invalid_args" ? 400 : result.error === "forbidden_capability" ? 403 : 503;
              const errMsg =
                result.error === "id_nav_unconfigured"
                  ? "id.nav executor is not configured"
                  : result.error === "id_nav_unavailable"
                    ? "id.nav executor unavailable"
                    : "id.nav request refused";
              return {
                status,
                extraHeaders: { "cache-control": "no-store" },
                message: makeRpcError(
                  msg.id,
                  status === 400 ? -32602 : status === 403 ? JSONRPC_FORBIDDEN_CODE : JSONRPC_UNAVAILABLE_CODE,
                  errMsg,
                  result.error,
                  status,
                ),
              };
            }
            return {
              status: 200,
              extraHeaders: { "cache-control": "no-store" },
              message: {
                jsonrpc: "2.0",
                id: msg.id ?? null,
                result: {
                  structuredContent: result.data,
                  content: [{ type: "text", text: JSON.stringify(result.data) }],
                },
              },
            };
          }
          if (!hasIdApi || toolName === ID_NAV_TOOL) {
            return {
              status: 403,
              extraHeaders: { "cache-control": "no-store" },
              message: makeRpcError(
                msg.id,
                JSONRPC_FORBIDDEN_CODE,
                "id.nav access not granted",
                "forbidden_capability",
                403,
              ),
            };
          }
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            ID_TOOL_REQUIRED_SCOPES,
            handleIdToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "id",
            auth.token,
            ID_TOOL_DEFINITIONS,
            {
              idNavAuthorized: hasIdNav,
              extraRequiredScopes: ID_TOOL_EXTRA_REQUIRED_SCOPES,
            },
          );
        }
        if (gitReplicaToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            GIT_REPLICA_TOOL_REQUIRED_SCOPES,
            handleGitReplicaToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "git.replica",
            auth.token,
            GIT_REPLICA_TOOL_DEFINITIONS,
          );
        }
        if (atlasToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            ATLAS_TOOL_REQUIRED_SCOPES,
            handleAtlasToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "atlas",
            auth.token,
            ATLAS_TOOL_DEFINITIONS,
          );
        }
        if (cfToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            CF_TOOL_REQUIRED_SCOPES,
            handleCfToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "cf",
            auth.token,
            CF_TOOL_DEFINITIONS,
          );
        }
        if (tursoToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            TURSO_TOOL_REQUIRED_SCOPES,
            handleTursoToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "turso",
            auth.token,
            TURSO_TOOL_DEFINITIONS,
          );
        }
        if (pmToolTarget(msg)) {
          const toolName = typeof msg.params?.["name"] === "string" ? msg.params["name"].trim() : "";
          return dispatchOAuthAdapterCall(
            msg,
            toolName,
            PM_TOOL_REQUIRED_SCOPES,
            handlePmToolCall,
            env,
            tokenScopes,
            auth.token.capabilities,
            auth.token.client_id,
            auth.source === "oauth" || auth.source === "machine_bearer",
            scrub,
            "pm",
            auth.token,
            PM_TOOL_DEFINITIONS,
          );
        }
        if (messageTargetsFleet(msg)) {
          return handleFleetToolCall(msg, request, env, auth.token, isSingleRequest);
        }
        if (!hasBridge) {
          const toolName =
            msg.params && typeof msg.params === "object" && typeof msg.params["name"] === "string"
              ? msg.params["name"]
              : "";
          const forbidden = isForbiddenFleetTool(toolName);
          return {
            status: 403,
            extraHeaders: { "cache-control": "no-store" },
            message: makeRpcError(
              msg.id,
              JSONRPC_FORBIDDEN_CODE,
              forbidden
                ? `tool ${toolName} is forbidden on the Fleet MCP surface`
                : 'non-fleet tool calls require the "mcpx" bridge scope',
              forbidden ? "forbidden_capability" : "insufficient_scope",
              403,
            ),
          };
        }
        if (bridgeCredsMissing(env)) {
          return {
            status: 500,
            message: makeRpcError(
              msg.id,
              JSONRPC_UNAVAILABLE_CODE,
              "bridge credentials are not configured",
              "bridge_unconfigured",
              500,
            ),
          };
        }
        const singleBody = isSingleRequest ? rawBody : JSON.stringify(msg);
        const subReq = isSingleRequest ? request : clonePostRequestWithBody(request, singleBody);
        const passthrough = await proxyMcp(
          subReq,
          env,
          selector!,
          singleBody,
          AbortSignal.timeout(BRIDGE_TOOL_CALL_TIMEOUT_MS),
        );
        if (isSingleRequest) {
          return { status: passthrough.status, message: null, passthrough };
        }
        return parseBridgeRpcMessage(passthrough, msg.id);
      }

      if (!hasBridge) {
        return {
          status: 404,
          extraHeaders: { "cache-control": "no-store" },
          message: makeRpcError(
            msg.id,
            JSONRPC_METHOD_NOT_FOUND_CODE,
            `method ${String(msg.method ?? "")} is not supported on the Fleet MCP surface`,
            "method_not_found",
            404,
          ),
        };
      }
      if (bridgeCredsMissing(env)) {
        return {
          status: 500,
          message: makeRpcError(
            msg.id,
            JSONRPC_UNAVAILABLE_CODE,
            "bridge credentials are not configured",
            "bridge_unconfigured",
            500,
          ),
        };
      }
      const singleBody = isSingleRequest ? rawBody : JSON.stringify(msg);
      const subReq = isSingleRequest ? request : clonePostRequestWithBody(request, singleBody);
      const passthrough = await proxyMcp(subReq, env, selector!, singleBody);
      if (isSingleRequest) {
        return { status: passthrough.status, message: null, passthrough };
      }
      return parseBridgeRpcMessage(passthrough, msg.id);
    };

    if (!parsed.batch) {
      const outcome = await dispatchSingleMessage(parsed.messages[0], true);
      if (outcome.passthrough) return outcome.passthrough;
      if (outcome.message === null) return new Response(null, { status: outcome.status });
      return json(outcome.message, outcome.status, outcome.extraHeaders);
    }

    const responses: JsonRpcMessage[] = [];
    const statuses: number[] = [];
    for (const msg of parsed.messages) {
      const outcome = await dispatchSingleMessage(msg, false);
      statuses.push(outcome.status);
      if (outcome.message !== null) responses.push(outcome.message);
    }
    if (responses.length === 0) {
      return new Response(null, { status: 202 });
    }
    const batchStatus = statuses.every((s) => s === statuses[0]) ? statuses[0] : 200;
    return json(responses, batchStatus, { "cache-control": "no-store" });
}

export default {
  async fetch(request: Request, env: Env, ctx?: ExecutionContext): Promise<Response> {
    const startedAt = Date.now();
    const path = new URL(request.url).pathname;
    // Note every command that comes into MCP (#36123) for the PM
    // Console's Live view. The body is read from a clone before the
    // answer is sent (the runtime refuses request-stream reads
    // after that); recording itself runs in waitUntil and never
    // gates the command.
    const isMcpDoor = request.method === "POST" && (path === "/mcp" || path === "/");
    const rawBody = isMcpDoor ? await request.clone().text().catch(() => "") : null;
    const response = await handleFetch(request, env);
    if (rawBody !== null) {
      const recording = recordCommands(request, rawBody, response.clone(), env, startedAt);
      if (ctx && typeof ctx.waitUntil === "function") ctx.waitUntil(recording);
      else void recording;
    }
    return response;
  },
};

// Transparent streamable-HTTP proxy to the bridge door. The upstream
// path is always /mcp (bare-path equivalence), the caller's own
// credentials are swapped for the Worker's bridge egress token, and
// the `ns` selector parameter is consumed here, never forwarded.
export async function proxyMcp(
  request: Request,
  env: Env,
  selector: FilterSelector,
  preReadBody?: string,
  signal?: AbortSignal,
): Promise<Response> {
  const url = new URL(request.url);
  const upstreamParams = new URLSearchParams(url.search);
  for (const key of [...upstreamParams.keys()]) {
    if (key.toLowerCase() === "ns") {
      upstreamParams.delete(key);
    }
  }
  // The code-mode surface is the only surface this door offers; drop
  // any caller request for the flat surface.
  upstreamParams.delete("codemode");
  const query = upstreamParams.toString();
  const target = new URL("/mcp" + (query ? `?${query}` : ""), env.BRIDGE_BASE);
  const headers = new Headers(request.headers);
  headers.delete("host");
  // The caller's own credentials are for the public door only; the
  // bridge door gets the Worker's egress token instead.
  headers.delete("authorization");
  headers.delete("cf-access-jwt-assertion");
  headers.delete("cf-access-client-id");
  headers.delete("cf-access-client-secret");
  headers.set("CF-Access-Client-Id", env.ACCESS_CLIENT_ID);
  headers.set("CF-Access-Client-Secret", env.ACCESS_CLIENT_SECRET);

  // The body is inspected before proxying so disallowed tools/call
  // requests are rejected without ever reaching the daemon.
  let bodyText: string | undefined;
  let allowed: JsonRpcMessage[] = [];
  let rejected: JsonRpcMessage[] = [];
  if (request.method !== "GET" && request.method !== "HEAD") {
    const raw = preReadBody !== undefined ? preReadBody : await request.text();
    const gate = gateMcpRequestBody(raw, selector);
    if (gate) {
      bodyText = gate.bodyText;
      allowed = gate.allowed;
      rejected = gate.rejected;
      // Every element was rejected: answer here, call nothing upstream.
      if (allowed.length === 0) {
        const body = gate.batch ? JSON.stringify(rejected) : JSON.stringify(rejected[0] ?? jsonRpcError(null));
        headers.delete("content-length");
        headers.delete("content-type");
        return new Response(body, {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }
    } else {
      bodyText = raw;
    }
  }

  const init: RequestInit = {
    method: request.method,
    headers,
    redirect: "manual",
    signal,
  };
  if (bodyText !== undefined) {
    init.body = bodyText;
  }

  let upstream: Response;
  try {
    upstream = await fetch(target, init);
  } catch {
    // Do not retry a tool call against a different upstream.
    return json({ error: "bridge_unreachable" }, 502, { "cache-control": "no-store" });
  }
  const response = new Response(upstream.body, {
    status: upstream.status,
    statusText: upstream.statusText,
    headers: new Headers(upstream.headers),
  });
  if (rejected.length > 0) {
    return mergeBatchRejections(response, selector, allowed, rejected);
  }
  return filterMcpResponse(response, selector, allowed);
}

/**
 * Internal-only WorkerEntrypoint RPC for trusted Cloudflare Service Binding
 * callers (such as pm-service after verifying the owner's browser session).
 *
 * Unreachable over public HTTP: fetch() exposes no route for this entrypoint,
 * and public POST /oauth/bootstrap/mint continues to require an owner
 * Cloudflare Access JWT.
 */
export class McpxBootstrapEntrypoint extends WorkerEntrypoint<Env> {
  async mintBootstrapCode(input: BootstrapMintInput): Promise<BootstrapMintResult> {
    try {
      return await mintBootstrapFromInput(input, this.env);
    } catch (err) {
      return {
        ok: false,
        status: 500,
        error: "server_error",
        error_description: err instanceof Error ? err.message : "bootstrap mint failed",
      };
    }
  }

  async lookupDeviceCode(userCode: unknown) {
    if (typeof userCode !== "string" || !userCode.trim()) {
      return { ok: false as const, status: 400, error: "invalid_user_code" };
    }
    return lookupDeviceCodeRecord(userCode, this.env);
  }

  async approveDeviceCode(input: {
    user_code: unknown;
    approved_by: unknown;
    ttl_seconds?: unknown;
    scope?: unknown;
    expected_capabilities?: unknown;
    disallow_extra_capabilities?: unknown;
    auto_pools?: unknown;
  }) {
    if (typeof input?.user_code !== "string" || typeof input?.approved_by !== "string") {
      return { ok: false as const, status: 400, error: "invalid_request" };
    }
    if (
      input.ttl_seconds !== undefined &&
      (typeof input.ttl_seconds !== "number" ||
        !Number.isFinite(input.ttl_seconds) ||
        !Number.isInteger(input.ttl_seconds) ||
        input.ttl_seconds < MIN_ACCESS_TOKEN_TTL_S ||
        input.ttl_seconds > MAX_ACCESS_TOKEN_TTL_S)
    ) {
      return { ok: false as const, status: 400, error: "invalid_request" };
    }
    if (input.scope !== undefined) {
      if (typeof input.scope !== "string" || !validateScopes(input.scope, false).ok) {
        return { ok: false as const, status: 400, error: "invalid_scope" };
      }
    }
    if (
      input.expected_capabilities !== undefined &&
      (!Array.isArray(input.expected_capabilities) ||
        !input.expected_capabilities.every((item) => typeof item === "string"))
    ) {
      return { ok: false as const, status: 400, error: "invalid_request" };
    }
    if (
      input.disallow_extra_capabilities !== undefined &&
      typeof input.disallow_extra_capabilities !== "boolean"
    ) {
      return { ok: false as const, status: 400, error: "invalid_request" };
    }
    if (
      input.auto_pools !== undefined &&
      (!Array.isArray(input.auto_pools) || !input.auto_pools.every((item) => typeof item === "string"))
    ) {
      return { ok: false as const, status: 400, error: "invalid_request" };
    }
    return approveDeviceCodeRecord(
      {
        user_code: input.user_code,
        approved_by: input.approved_by,
        ttl_seconds: input.ttl_seconds,
        scope: input.scope,
        expected_capabilities: input.expected_capabilities as string[] | undefined,
        disallow_extra_capabilities: input.disallow_extra_capabilities,
        auto_pools: input.auto_pools as string[] | undefined,
      },
      this.env,
    );
  }

  async denyDeviceCode(userCode: unknown) {
    if (typeof userCode !== "string" || !userCode.trim()) {
      return { ok: false as const, status: 400, error: "invalid_user_code" };
    }
    return denyDeviceCodeRecord(userCode, this.env);
  }
}
