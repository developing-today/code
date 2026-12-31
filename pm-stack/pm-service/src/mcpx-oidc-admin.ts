import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxPmConfiguration } from "./mcpx-client-configuration.ts";
import { response } from "./mcpx-client-admin.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

export const MCPX_OIDC_GRANTS_PATH = "/api/mcpx/oidc/grants";
const DEFAULT_FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
const MAX_BODY = 32 * 1024;
const GRANT_ID_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/i;

function mutationAllowed(req: Request, expectedOrigin: string): boolean {
  const secFetchSite = req.headers.get("sec-fetch-site");
  const originOk = req.headers.get("origin") === expectedOrigin;
  const headerOk = req.headers.get("x-pm-mcpx-admin") === "1";
  const fetchSiteOk = !secFetchSite || secFetchSite === "same-origin";
  if (!originOk || !headerOk || !fetchSiteOk) return false;
  if (req.method === "PUT") {
    return req.headers.get("content-type")?.split(";", 1)[0]?.trim().toLowerCase() === "application/json";
  }
  return true;
}

/** Owner-authenticated same-origin proxy to fleet-hosted /v1/oidc/grants. */
export async function handleMcpxOidcAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
  env: Pick<McpxPmConfiguration, "FLEET_HOSTED_BASE" | "FLEET_SECRETS_DOOR_TOKEN" | "FLEET_HOSTED">,
): Promise<Response> {
  if (!authorizePmRoute(principal, "pm:oidc:admin", principal.bindingId).allowed || !registry.canManage(principal)) {
    return response({ error: "forbidden" }, 403);
  }
  const url = new URL(req.url);
  if (url.pathname !== MCPX_OIDC_GRANTS_PATH) return response({ error: "not_found" }, 404);
  const doorToken = typeof env.FLEET_SECRETS_DOOR_TOKEN === "string" ? env.FLEET_SECRETS_DOOR_TOKEN.trim() : "";
  if (!doorToken) {
    return response({ error: "oidc_admin_unconfigured" }, 503);
  }
  const rawBase =
    typeof env.FLEET_HOSTED_BASE === "string" && env.FLEET_HOSTED_BASE.trim()
      ? env.FLEET_HOSTED_BASE.trim().replace(/\/+$/, "")
      : DEFAULT_FLEET_HOSTED_BASE;
  const upstreamUrl = `${rawBase}/v1/oidc/grants`;
  const headers: Record<string, string> = {
    authorization: `Bearer ${doorToken}`,
    accept: "application/json",
  };
  const doFetch = (u: string, init: RequestInit) =>
    env.FLEET_HOSTED ? env.FLEET_HOSTED.fetch(u, init) : fetch(u, init);
  try {
    if (req.method === "GET") {
      const res = await doFetch(upstreamUrl, { method: "GET", headers, redirect: "manual" });
      if (res.status >= 300 && res.status < 400) return response({ error: "upstream_redirect" }, 502);
      const body = await res.text();
      return new Response(body, {
        status: res.status,
        headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
      });
    }
    if (req.method === "PUT") {
      if (!mutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
      const text = await req.text();
      if (text.length > MAX_BODY) return response({ error: "invalid_body" }, 413);
      headers["content-type"] = "application/json";
      const res = await doFetch(upstreamUrl, { method: "PUT", headers, body: text, redirect: "manual" });
      if (res.status >= 300 && res.status < 400) return response({ error: "upstream_redirect" }, 502);
      return new Response(await res.text(), {
        status: res.status,
        headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
      });
    }
    if (req.method === "DELETE") {
      if (!mutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
      const id = (url.searchParams.get("id") ?? "").trim();
      if (!GRANT_ID_RE.test(id)) return response({ error: "invalid_grant_id" }, 400);
      const res = await doFetch(`${upstreamUrl}?id=${encodeURIComponent(id)}`, {
        method: "DELETE",
        headers,
        redirect: "manual",
      });
      if (res.status >= 300 && res.status < 400) return response({ error: "upstream_redirect" }, 502);
      return new Response(await res.text(), {
        status: res.status,
        headers: { "content-type": "application/json", "cache-control": "no-store", pragma: "no-cache" },
      });
    }
    return response({ error: "method_not_allowed" }, 405);
  } catch {
    return response({ error: "oidc_admin_unavailable" }, 503);
  }
}
