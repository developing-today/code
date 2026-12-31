// Owner-authenticated same-origin proxies to fleet-hosted /v1/hosts* and
// /v1/pools* (same pattern as mcpx-oidc-admin.ts), plus device-code approval
// proxy calling env.MCPX Service Binding RPC.

import type { ResolvedPrincipal } from "./front-door.ts";
import { mutationAllowed, response } from "./mcpx-client-admin.ts";
import type { McpxPmConfiguration } from "./mcpx-client-configuration.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

const DEFAULT_FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
export const ENROLL_DEVICE_API_PATH = "/api/mcpx/enroll/device";

export interface McpxDeviceRpcBinding {
  lookupDeviceCode?(userCode: string): Promise<{ ok: boolean; status?: number; record?: unknown; error?: string }>;
  approveDeviceCode?(input: {
    user_code: string;
    approved_by: string;
    ttl_seconds?: number;
    scope?: string;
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

export async function handleHostsPoolsAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
  env: Pick<McpxPmConfiguration, "FLEET_HOSTED_BASE" | "FLEET_SECRETS_DOOR_TOKEN">,
): Promise<Response> {
  if (!registry.canManage(principal)) return response({ error: "forbidden" }, 403);
  const url = new URL(req.url);
  if (!isHostsOrPoolsAdminPath(url.pathname)) return response({ error: "not_found" }, 404);
  if (req.method !== "GET" && req.method !== "HEAD" && !mutationAllowed(req, expectedOrigin)) {
    return response({ error: "invalid_origin_or_header" }, 403);
  }
  const doorToken = typeof env.FLEET_SECRETS_DOOR_TOKEN === "string" ? env.FLEET_SECRETS_DOOR_TOKEN.trim() : "";
  if (!doorToken) return response({ error: "hosts_admin_unconfigured" }, 503);

  const rawBase =
    typeof env.FLEET_HOSTED_BASE === "string" && env.FLEET_HOSTED_BASE.trim()
      ? env.FLEET_HOSTED_BASE.trim().replace(/\/+$/, "")
      : DEFAULT_FLEET_HOSTED_BASE;
  // Map /api/hosts* -> /v1/hosts*, /api/pools* -> /v1/pools*
  const targetPath = url.pathname.replace(/^\/api\//, "/v1/");
  const upstreamUrl = `${rawBase}${targetPath}${url.search}`;
  const headers: Record<string, string> = {
    authorization: `Bearer ${doorToken}`,
    accept: "application/json",
  };
  let body: string | undefined;
  if (req.method !== "GET" && req.method !== "HEAD") {
    body = await req.text();
    if (body) headers["content-type"] = "application/json";
  }
  try {
    const res = await fetch(upstreamUrl, { method: req.method, headers, body, redirect: "manual" });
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
  if (!registry.canManage(principal)) return response({ error: "forbidden" }, 403);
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
    if (!mutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
    const body = (await req.json().catch(() => null)) as Record<string, unknown> | null;
    const code = typeof body?.user_code === "string" ? body.user_code.trim() : "";
    const decision = body?.decision === "deny" ? "deny" : "approve";
    if (!code) return response({ error: "user_code_required" }, 400);
    if (decision === "deny") {
      if (!mcpx.denyDeviceCode) return response({ error: "device_deny_unavailable" }, 503);
      const res = await mcpx.denyDeviceCode(code);
      return response(res, res.ok ? 200 : res.status ?? 400);
    }
    if (!mcpx.approveDeviceCode) return response({ error: "device_approve_unavailable" }, 503);
    const res = await mcpx.approveDeviceCode({
      user_code: code,
      approved_by: `pm:${principal.accountId}`,
      ttl_seconds: typeof body?.ttl_seconds === "number" ? body.ttl_seconds : undefined,
      scope: typeof body?.scope === "string" ? body.scope : undefined,
    });
    return response(res, res.ok ? 200 : res.status ?? 400);
  }

  return response({ error: "method_not_allowed" }, 405);
}
