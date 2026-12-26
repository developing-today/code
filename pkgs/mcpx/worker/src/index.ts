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

import {
  authenticateAccessToken,
  authorizationServerMetadata,
  authorizeGet,
  authorizePost,
  bootstrapExchangeEndpoint,
  bootstrapMintEndpoint,
  logoutEndpoint,
  protectedResourceMetadata,
  registerClient,
  revokeEndpoint,
  tokenEndpoint,
  type OAuthEnv,
} from "./oauth";
import {
  authorizeFilterSelector,
  filterMcpResponse,
  gateMcpRequestBody,
  jsonRpcError,
  mergeBatchRejections,
  type FilterSelector,
  type JsonRpcMessage,
} from "./filter";

export interface Env extends OAuthEnv {
  BRIDGE_BASE: string;
  ACCESS_CLIENT_ID: string;
  ACCESS_CLIENT_SECRET: string;
  // Bearer for the owner's machine clients (mcpx, curl): a Worker
  // secret staged by the automatic release workflow from the environment
  // secret of the same name; canonical value in fleet secrets as
  // mcpx.machine-bearer.
  MACHINE_BEARER: string;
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

/** The #15793 criterion-1 answer: the deployed commit from the
 * VERSION var (stamped per deploy), or "unknown" unstamped — the
 * `version`-field shape the edge probe reads (commitOf in
 * pm-stack/console/edge/src/worker-checks.ts). */
export function versionAnswer(env: Env): { ok: true; service: string; version: string } {
  const version = typeof env.VERSION === "string" ? env.VERSION.trim() : "";
  return { ok: true, service: "mcpx", version: version || "unknown" };
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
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
      return protectedResourceMetadata();
    }
    if (path === "/.well-known/oauth-authorization-server") {
      return authorizationServerMetadata();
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

    // Bare-path equivalence: / is the same door as /mcp.
    if (path !== "/mcp" && path !== "/") {
      return json({ error: "not found" }, 404);
    }

    const auth = await authenticateAccessToken(request, env);
    if (!auth.ok) {
      const headers: Record<string, string> = { "content-type": "application/json" };
      if (auth.status === 401) {
        headers["WWW-Authenticate"] =
          'Bearer resource_metadata="https://mcpx.security.cab/.well-known/oauth-protected-resource"';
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
    if (!env.ACCESS_CLIENT_ID || !env.ACCESS_CLIENT_SECRET) {
      return json({ error: "bridge credentials are not configured" }, 500);
    }

    // Enforce the requested `ns` selector strictly against the
    // authenticated TokenRecord's scope and capabilities (#32235, F20).
    // Caller-supplied `?ns=*` can never widen access beyond the token.
    const authz = authorizeFilterSelector(url, {
      scope: auth.token.scope,
      capabilities: auth.token.capabilities,
    });
    if (!authz.ok) {
      return json({ error: authz.error, error_description: authz.reason }, authz.status, {
        "cache-control": "no-store",
      });
    }
    return proxyMcp(request, env, authz.selector);
  },
};

// Transparent streamable-HTTP proxy to the bridge door. The upstream
// path is always /mcp (bare-path equivalence), the caller's own
// credentials are swapped for the Worker's bridge egress token, and
// the `ns` selector parameter is consumed here, never forwarded.
export async function proxyMcp(request: Request, env: Env, selector: FilterSelector): Promise<Response> {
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
    const raw = await request.text();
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
  };
  if (bodyText !== undefined) {
    init.body = bodyText;
  }

  const upstream = await fetch(target, init);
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
