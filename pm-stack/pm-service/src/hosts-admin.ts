// Owner-authenticated same-origin proxies to fleet-hosted /v1/hosts* and
// /v1/pools* (preferring the FLEET_HOSTED Service Binding and requiring
// FLEET_HOSTS_TOKEN, never falling back to FLEET_SECRETS_DOOR_TOKEN), plus
// device-code approval proxy calling env.MCPX Service Binding RPC.

import {
  ALL_AUTHZ_SCOPE_SET,
  MAX_AUTHZ_SCOPES,
  isTenantScope,
  isWildcardTenantScope,
} from "../../../pkgs/hosted-primitives/src/authz.ts";
import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import { loadBody, response } from "./mcpx-client-admin.ts";
import type { McpxPmConfiguration } from "./mcpx-client-configuration.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

const DEFAULT_FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
export const ENROLL_DEVICE_API_PATH = "/api/mcpx/enroll/device";
/**
 * Matches `MAX_ACCESS_TOKEN_TTL_S` (86400s / 24h) in `pkgs/mcpx/worker/src/oauth.ts`,
 * because `approveDeviceCodeRecord` silently falls back instead of honoring >86400s.
 */
export const MAX_DEVICE_APPROVAL_TTL_SECONDS = 86400;
const MAX_DEVICE_APPROVAL_BODY_BYTES = 32 * 1024;
const MAX_DEVICE_SCOPE_CHARS = 1024;
const SAFE_TOKEN_RE = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,63}$/;
const ALLOWED_DEVICE_APPROVAL_KEYS: ReadonlySet<string> = new Set([
  "user_code",
  "decision",
  "ttl_seconds",
  "scope",
  "expected_capabilities",
  "disallow_extra_capabilities",
  "auto_pools",
]);

export interface McpxDeviceRpcBinding {
  lookupDeviceCode?(userCode: string): Promise<{ ok: boolean; status?: number; record?: unknown; error?: string }>;
  approveDeviceCode?(input: {
    user_code: string;
    approved_by: string;
    ttl_seconds?: number;
    scope?: string;
    expected_capabilities?: string[];
    disallow_extra_capabilities?: boolean;
    auto_pools?: string[];
  }): Promise<{ ok: boolean; status?: number; user_code?: string; agent_id?: string; error?: string }>;
  denyDeviceCode?(userCode: string): Promise<{ ok: boolean; status?: number; user_code?: string; error?: string }>;
}

export function isHostsOrPoolsAdminPath(path: string): boolean {
  return (
    path === "/api/hosts" ||
    path.startsWith("/api/hosts/") ||
    path === "/api/pools" ||
    path.startsWith("/api/pools/")
  );
}

/**
 * Body-aware same-origin CSRF validation for hosts/pools/device admin mutations:
 * - Always requires exact `Origin`, `x-pm-mcpx-admin: 1`, and same-origin `sec-fetch-site` (when present).
 * - Requires `content-type: application/json` for POST/PUT/PATCH (and any other method except DELETE).
 * - Allows bodyless DELETE without `content-type`, while still rejecting any non-JSON `content-type` if sent.
 */
function hostsMutationAllowed(req: Request, expectedOrigin: string): boolean {
  const secFetchSite = req.headers.get("sec-fetch-site");
  const originOk = req.headers.get("origin") === expectedOrigin;
  const headerOk = req.headers.get("x-pm-mcpx-admin") === "1";
  const fetchSiteOk = !secFetchSite || secFetchSite === "same-origin";
  if (!originOk || !headerOk || !fetchSiteOk) return false;

  const rawContentType = req.headers.get("content-type");
  const mediaType = rawContentType?.split(";", 1)[0]?.trim().toLowerCase() ?? "";
  if (req.method === "DELETE") {
    return rawContentType === null || rawContentType.trim() === "" || mediaType === "application/json";
  }
  return mediaType === "application/json";
}

function sanitizeTokenList(raw: unknown, max: number): string[] | null {
  if (!Array.isArray(raw) || raw.length > max) return null;
  const out = new Set<string>();
  for (const item of raw) {
    if (typeof item !== "string") return null;
    const trimmed = item.trim();
    if (!trimmed) continue;
    if (!SAFE_TOKEN_RE.test(trimmed)) return null;
    out.add(trimmed);
  }
  return [...out];
}

function validateDeviceScope(raw: unknown): string | null {
  if (typeof raw !== "string" || raw.length > MAX_DEVICE_SCOPE_CHARS) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const tokens = trimmed.split(/\s+/);
  if (tokens.length > MAX_AUTHZ_SCOPES) return null;
  const canonical = new Set<string>();
  for (const token of tokens) {
    if (token === "*" || isWildcardTenantScope(token)) return null;
    if (!ALL_AUTHZ_SCOPE_SET.has(token) && !isTenantScope(token)) return null;
    canonical.add(token);
  }
  return [...canonical].join(" ");
}

export async function handleHostsPoolsAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
  env: Pick<McpxPmConfiguration, "FLEET_HOSTED_BASE" | "FLEET_HOSTS_TOKEN" | "FLEET_HOSTED">,
): Promise<Response> {
  if (!authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed || !registry.canManage(principal)) {
    return response({ error: "forbidden" }, 403);
  }
  const url = new URL(req.url);
  if (!isHostsOrPoolsAdminPath(url.pathname)) return response({ error: "not_found" }, 404);
  if (req.method !== "GET" && req.method !== "HEAD" && !hostsMutationAllowed(req, expectedOrigin)) {
    return response({ error: "invalid_origin_or_header" }, 403);
  }
  const hostsToken = typeof env.FLEET_HOSTS_TOKEN === "string" ? env.FLEET_HOSTS_TOKEN.trim() : "";
  if (!hostsToken) return response({ error: "hosts_admin_unconfigured" }, 503);

  const rawBase =
    typeof env.FLEET_HOSTED_BASE === "string" && env.FLEET_HOSTED_BASE.trim()
      ? env.FLEET_HOSTED_BASE.trim().replace(/\/+$/, "")
      : DEFAULT_FLEET_HOSTED_BASE;
  // Map /api/hosts* -> /v1/hosts*, /api/pools* -> /v1/pools*
  const targetPath = url.pathname.replace(/^\/api\//, "/v1/");
  const upstreamUrl = `${rawBase}${targetPath}${url.search}`;
  const headers: Record<string, string> = {
    authorization: `Bearer ${hostsToken}`,
    accept: "application/json",
  };
  let body: string | undefined;
  if (req.method !== "GET" && req.method !== "HEAD") {
    const rawBody = await req.text();
    body = rawBody.length > 0 ? rawBody : undefined;
    if (body !== undefined) headers["content-type"] = "application/json";
  }
  const doFetch = (u: string, init: RequestInit) =>
    env.FLEET_HOSTED ? env.FLEET_HOSTED.fetch(u, init) : fetch(u, init);
  try {
    const res = await doFetch(upstreamUrl, { method: req.method, headers, body, redirect: "manual" });
    if (res.status >= 300 && res.status < 400) return response({ error: "upstream_redirect" }, 502);
    const text = await res.text();
    return new Response(text, {
      status: res.status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  } catch {
    return response({ error: "hosts_admin_unavailable" }, 503);
  }
}

export async function handleEnrollDeviceAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
  mcpx: McpxDeviceRpcBinding | undefined,
): Promise<Response> {
  if (!authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed || !registry.canManage(principal)) {
    return response({ error: "forbidden" }, 403);
  }
  if (!mcpx) return response({ error: "mcpx_binding_unavailable" }, 503);
  const url = new URL(req.url);

  if (req.method === "GET") {
    const code = (url.searchParams.get("user_code") ?? "").trim();
    if (!code) return response({ error: "user_code_required" }, 400);
    if (!mcpx.lookupDeviceCode) return response({ error: "device_lookup_unavailable" }, 503);
    const res = await mcpx.lookupDeviceCode(code);
    return response(res, res.ok ? 200 : res.status ?? 404);
  }

  if (req.method === "POST") {
    if (!hostsMutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
    const body = await loadBody(req, MAX_DEVICE_APPROVAL_BODY_BYTES);
    if (!body) return response({ error: "invalid_body" }, 400);
    if (!Object.keys(body).every((key) => ALLOWED_DEVICE_APPROVAL_KEYS.has(key))) {
      return response({ error: "invalid_device_approval_params" }, 400);
    }
    if (body.decision !== undefined && body.decision !== "approve" && body.decision !== "deny") {
      return response({ error: "invalid_device_approval_params" }, 400);
    }
    const decision: "approve" | "deny" = body.decision ?? "approve";
    const code = typeof body.user_code === "string" ? body.user_code.trim() : "";
    if (!code) return response({ error: "user_code_required" }, 400);

    let ttlSeconds: number | undefined;
    if (body.ttl_seconds !== undefined) {
      if (
        typeof body.ttl_seconds !== "number" ||
        !Number.isSafeInteger(body.ttl_seconds) ||
        body.ttl_seconds <= 0 ||
        body.ttl_seconds > MAX_DEVICE_APPROVAL_TTL_SECONDS
      ) {
        return response({ error: "invalid_device_approval_params" }, 400);
      }
      ttlSeconds = body.ttl_seconds;
    }

    let scope: string | undefined;
    if (body.scope !== undefined) {
      const validatedScope = validateDeviceScope(body.scope);
      if (validatedScope === null) {
        return response({ error: "invalid_device_approval_params" }, 400);
      }
      scope = validatedScope;
    }

    let expectedCapabilities: string[] | undefined;
    if (body.expected_capabilities !== undefined) {
      const sanitized = sanitizeTokenList(body.expected_capabilities, 32);
      if (sanitized === null) {
        return response({ error: "invalid_device_approval_params" }, 400);
      }
      expectedCapabilities = sanitized;
    }

    let disallowExtraCapabilities: boolean | undefined;
    if (body.disallow_extra_capabilities !== undefined) {
      if (typeof body.disallow_extra_capabilities !== "boolean") {
        return response({ error: "invalid_device_approval_params" }, 400);
      }
      disallowExtraCapabilities = body.disallow_extra_capabilities;
    }

    let autoPools: string[] | undefined;
    if (body.auto_pools !== undefined) {
      const sanitized = sanitizeTokenList(body.auto_pools, 16);
      if (sanitized === null) {
        return response({ error: "invalid_device_approval_params" }, 400);
      }
      autoPools = sanitized;
    }

    if (decision === "deny") {
      if (!mcpx.denyDeviceCode) return response({ error: "device_deny_unavailable" }, 503);
      const res = await mcpx.denyDeviceCode(code);
      return response(res, res.ok ? 200 : res.status ?? 400);
    }
    if (!mcpx.approveDeviceCode) return response({ error: "device_approve_unavailable" }, 503);

    const res = await mcpx.approveDeviceCode({
      user_code: code,
      approved_by: `pm:${principal.accountId}`,
      ...(ttlSeconds !== undefined ? { ttl_seconds: ttlSeconds } : {}),
      ...(scope !== undefined ? { scope } : {}),
      ...(expectedCapabilities !== undefined ? { expected_capabilities: expectedCapabilities } : {}),
      ...(disallowExtraCapabilities !== undefined
        ? { disallow_extra_capabilities: disallowExtraCapabilities }
        : {}),
      ...(autoPools !== undefined ? { auto_pools: autoPools } : {}),
    });
    return response(res, res.ok ? 200 : res.status ?? 400);
  }

  return response({ error: "method_not_allowed" }, 405);
}
