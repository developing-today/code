import {
  ALL_AUTHZ_SCOPE_SET,
  isTenantScope,
  isWildcardTenantScope,
} from "../../../pkgs/hosted-primitives/src/authz.ts";
import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import { loadBody, mutationAllowed, response } from "./mcpx-client-admin.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

export const MCPX_BOOTSTRAP_MINT_PATH = "/api/mcpx/bootstrap/mint";

export interface BootstrapMintInput {
  seat: string;
  scope?: string;
  repos?: string[];
  installations?: string[];
  capabilities?: string[];
  resource?: string;
  client_id?: string;
  agent_id?: string;
  ttl_seconds?: number;
  token_ttl_seconds?: number;
}

export type BootstrapMintResult =
  | {
      ok: true;
      status: 201;
      body: {
        bootstrap_token: string;
        expires_at: number;
        expires_in: number;
        agent_id: string;
        seat: string;
        repos: string[];
        installations: string[];
        capabilities: string[];
        scope: string;
        resource: string;
      };
    }
  | {
      ok: false;
      status: 400 | 500;
      error: string;
      error_description: string;
    };

export interface McpxBootstrapBinding {
  mintBootstrapCode(input: BootstrapMintInput): Promise<BootstrapMintResult>;
}

const ALLOWED_KEYS: readonly string[] = [
  "seat",
  "scope",
  "repos",
  "installations",
  "capabilities",
  "client_id",
  "ttl_seconds",
  "token_ttl_seconds",
];

const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

const isPositiveSafeInt = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value > 0;

function parseBootstrapMintInput(body: Record<string, unknown>): BootstrapMintInput | null {
  if (!Object.keys(body).every((key) => ALLOWED_KEYS.includes(key))) return null;
  if (typeof body.seat !== "string" || body.seat.trim() === "") return null;

  const input: BootstrapMintInput = { seat: body.seat.trim() };

  if (body.scope !== undefined) {
    if (typeof body.scope !== "string") return null;
    const tokens = body.scope.trim().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return null;
    for (const token of tokens) {
      if (token === "*" || isWildcardTenantScope(token)) return null;
      const validCanonical = ALL_AUTHZ_SCOPE_SET.has(token);
      const validTenant = isTenantScope(token);
      if (!validCanonical && !validTenant) return null;
    }
    input.scope = tokens.join(" ");
  }
  if (body.client_id !== undefined) {
    if (typeof body.client_id !== "string") return null;
    input.client_id = body.client_id;
  }
  if (body.repos !== undefined) {
    if (!isStringArray(body.repos)) return null;
    input.repos = body.repos;
  }
  if (body.installations !== undefined) {
    if (!isStringArray(body.installations)) return null;
    input.installations = body.installations;
  }
  if (body.capabilities !== undefined) {
    if (!isStringArray(body.capabilities)) return null;
    input.capabilities = body.capabilities;
  }
  if (body.ttl_seconds !== undefined) {
    if (!isPositiveSafeInt(body.ttl_seconds)) return null;
    input.ttl_seconds = body.ttl_seconds;
  }
  if (body.token_ttl_seconds !== undefined) {
    if (!isPositiveSafeInt(body.token_ttl_seconds)) return null;
    input.token_ttl_seconds = body.token_ttl_seconds;
  }

  return input;
}

/**
 * Owner-only bootstrap code mint endpoint. Called after PM's live browser
 * session check and configuredMcpxRegistry(env) gate. Forwards to mcpx via
 * the internal McpxBootstrapEntrypoint service binding.
 */
export async function handleMcpxBootstrapMint(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
  mcpx?: McpxBootstrapBinding,
): Promise<Response> {
  const url = new URL(req.url);
  if (
    url.origin !== expectedOrigin ||
    !authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed ||
    !registry.canManage(principal)
  ) {
    return response({ error: "forbidden" }, 403);
  }
  if (req.method !== "POST") return response({ error: "method_not_allowed" }, 405);
  if (url.search || !mutationAllowed(req, expectedOrigin)) {
    return response({ error: "invalid_origin_or_media_type" }, 403);
  }
  const body = await loadBody(req, 40 * 1024);
  if (!body) return response({ error: "invalid_body" }, 400);
  const input = parseBootstrapMintInput(body);
  if (!input) return response({ error: "invalid_body" }, 400);
  if (!mcpx) return response({ error: "bootstrap_mint_unavailable" }, 503);
  try {
    const result = await mcpx.mintBootstrapCode(input);
    if (result.ok) return response(result.body, 201);
    return response({ error: result.error, error_description: result.error_description }, result.status);
  } catch {
    return response({ error: "bootstrap_mint_unavailable" }, 503);
  }
}
