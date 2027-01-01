// Native Git Smart HTTP front door on mcpx.security.cab:
//   GET  /git/<owner>/<repo>(.git)?/info/refs?service=git-upload-pack|git-receive-pack
//   POST /git/<owner>/<repo>(.git)?/git-upload-pack
//   POST /git/<owner>/<repo>(.git)?/git-receive-pack
//
// Authentication:
//   - Accepts `Authorization: Bearer <mcpx_token>` or `Authorization: Basic <base64(user:pass)>`
//     (extracting `pass || user` as the MCPX token).
//   - When unauthenticated, responds 401 with `WWW-Authenticate: Basic realm="mcpx-git"` so
//     native `git` clients and credential helpers prompt/supply credentials seamlessly.
//   - Delegates strictly to `fleet-hosted` `/v1/git/<owner>/<repo>/...` with delegated caller
//     headers (scopes, repos, capabilities) and never exposes upstream tokens.

import {
  evaluateMcpxAuthz,
  extractTenantFromArgs,
  principalFromManagedGrant,
  principalFromTokenRecord,
} from "./authz-adapter";
import { resolveFleetUpstream, scrubSecrets, type FleetHostedEnv } from "./fleet-mcp";
import { MANAGED_RESOURCE, type PmManagedAuthorityBinding } from "./managed-mcp";
import { authenticateAccessToken, type OAuthEnv } from "./oauth";

export interface GitHttpEnv extends OAuthEnv, FleetHostedEnv {
  PM_MANAGED_AUTHORITY?: PmManagedAuthorityBinding;
}

const GIT_ROUTE_RE =
  /^\/git\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+?)(?:\.git)?\/(info\/refs|git-upload-pack|git-receive-pack)$/;
const MAX_BODY_BYTES = 16 * 1024 * 1024;

export function isGitHttpPath(pathname: string): boolean {
  return pathname.startsWith("/git/");
}

function extractGitAuthToken(request: Request): string | null {
  const header = request.headers.get("authorization");
  if (!header) return null;
  const bearerMatch = header.match(/^Bearer\s+(.+)$/i);
  if (bearerMatch) {
    const val = bearerMatch[1].trim();
    return val || null;
  }
  const basicMatch = header.match(/^Basic\s+(.+)$/i);
  if (basicMatch) {
    try {
      const decoded = atob(basicMatch[1].trim());
      const colon = decoded.indexOf(":");
      if (colon < 0) return decoded.trim() || null;
      const user = decoded.slice(0, colon);
      const pass = decoded.slice(colon + 1);
      const token = (pass || user).trim();
      return token || null;
    } catch {
      return null;
    }
  }
  return null;
}

function unauthorizedResponse(message = "authentication required"): Response {
  return new Response(JSON.stringify({ error: "unauthorized", message }), {
    status: 401,
    headers: {
      "content-type": "application/json",
      "www-authenticate": 'Basic realm="mcpx-git"',
    },
  });
}

function jsonError(status: number, error: string, message: string): Response {
  return new Response(JSON.stringify({ error, message }), {
    status,
    headers: { "content-type": "application/json" },
  });
}

export async function handleGitHttpRequest(request: Request, env: GitHttpEnv): Promise<Response> {
  const url = new URL(request.url);
  const match = url.pathname.match(GIT_ROUTE_RE);
  if (!match) {
    return jsonError(404, "not_found", "unknown git endpoint path");
  }
  const owner = match[1]!;
  const repoName = match[2]!;
  const endpoint = match[3]! as "info/refs" | "git-upload-pack" | "git-receive-pack";
  const repo = `${owner}/${repoName}`;

  let service: "git-upload-pack" | "git-receive-pack";
  if (endpoint === "info/refs") {
    if (request.method !== "GET") return jsonError(405, "method_not_allowed", "info/refs requires GET");
    const svc = url.searchParams.get("service");
    if (svc !== "git-upload-pack" && svc !== "git-receive-pack") {
      return jsonError(400, "invalid_args", "query parameter service must be git-upload-pack or git-receive-pack");
    }
    service = svc;
  } else {
    if (request.method !== "POST") return jsonError(405, "method_not_allowed", `${endpoint} requires POST`);
    service = endpoint;
  }

  const token = extractGitAuthToken(request);
  if (!token) {
    return unauthorizedResponse();
  }

  let delegatedScopes: string[];
  let allowedRepos: string[];
  let capabilities: string[];

  const requestedTenant = extractTenantFromArgs(
    url.searchParams.has("tenant") ? { tenant: url.searchParams.get("tenant") ?? "" } : undefined,
  );
  const requiredScope = service === "git-receive-pack" ? "fleet:pr:write" : "fleet:read";
  const targetTool = service === "git-receive-pack" ? "fleet.repo.git.push" : "fleet.repo.branches.list";

  if (token.startsWith("pmat_")) {
    if (!env.PM_MANAGED_AUTHORITY) {
      return jsonError(503, "managed_authority_unavailable", "PM managed authority is not configured");
    }
    const grant = await env.PM_MANAGED_AUTHORITY.authorize(token, MANAGED_RESOURCE, targetTool, { repo });
    if (!grant.ok) {
      if (grant.reason === "invalid_token") {
        return unauthorizedResponse("invalid managed token");
      }
      return jsonError(
        403,
        "forbidden_capability",
        `managed token denied for ${targetTool} on ${repo}: ${grant.reason}`,
      );
    }
    const principal = principalFromManagedGrant(
      {
        clientId: grant.clientId,
        tool: targetTool,
        scopes: grant.scopes,
        requiredScope,
        capabilities: grant.capabilities,
        repos: grant.repos,
        tenant: grant.tenant,
        expiresAt: grant.expiresAt,
      },
      { capabilitiesMode: "explicit" },
    );
    const decision = evaluateMcpxAuthz(principal, {
      requiredScope,
      capability: targetTool,
      repo,
      requireRepoAllowlist: true,
      tenant: requestedTenant,
    });
    if (!decision.allowed) {
      return jsonError(
        403,
        "forbidden_capability",
        `managed token denied for ${targetTool} on ${repo}: ${decision.reason}`,
      );
    }
    delegatedScopes = [...principal.scopes];
    allowedRepos = [...principal.repos];
    capabilities = [...principal.capabilities];
  } else {
    // Synthesize a Bearer request so we reuse the standard OAuth access-token verifier.
    const synthHeaders = new Headers(request.headers);
    synthHeaders.set("authorization", `Bearer ${token}`);
    const synthReq = new Request(request.url, { method: request.method, headers: synthHeaders });
    const auth = await authenticateAccessToken(synthReq, env);
    if (!auth.ok) {
      if (auth.status === 401) return unauthorizedResponse(auth.reason);
      return jsonError(auth.status, auth.error, auth.reason);
    }

    const principal = principalFromTokenRecord(auth.token, {
      ownerVerified: true,
      // Empty capabilities on write/push MUST deny; read-only upload-pack allows scope-implies-tools.
      capabilitiesMode: service === "git-receive-pack" ? "explicit" : "scope-implies-tools",
    });
    const decision = evaluateMcpxAuthz(principal, {
      requiredScope,
      capability: service === "git-receive-pack" ? "fleet.repo.git.push" : undefined,
      repo,
      tenant: requestedTenant,
    });
    if (!decision.allowed) {
      return jsonError(403, "forbidden_capability", `token denied for ${service} on ${repo}: ${decision.reason}`);
    }
    delegatedScopes = [...principal.scopes];
    allowedRepos = [...principal.repos];
    capabilities = [...principal.capabilities];
  }

  const upstream = resolveFleetUpstream(env);
  if (!upstream) {
    return jsonError(503, "fleet_unavailable", "fleet-hosted upstream is not configured");
  }

  const upstreamUrl = new URL(`${upstream.baseUrl}/v1/git/${owner}/${repoName}/${endpoint}`);
  if (endpoint === "info/refs") {
    upstreamUrl.searchParams.set("service", service);
  }
  if (delegatedScopes.length > 0) {
    upstreamUrl.searchParams.set("scopes", delegatedScopes.join(","));
  }
  if (allowedRepos.length > 0) {
    upstreamUrl.searchParams.set("repos", allowedRepos.join(","));
  }
  if (capabilities.length > 0) {
    upstreamUrl.searchParams.set("capabilities", capabilities.join(","));
  }

  let bodyBytes: Uint8Array | undefined;
  if (request.method === "POST") {
    const cl = request.headers.get("content-length");
    if (cl) {
      const parsedLen = Number.parseInt(cl, 10);
      if (Number.isFinite(parsedLen) && parsedLen > MAX_BODY_BYTES) {
        return jsonError(413, "payload_too_large", `request body exceeds ${MAX_BODY_BYTES} bytes`);
      }
    }
    bodyBytes = new Uint8Array(await request.arrayBuffer());
    if (bodyBytes.byteLength > MAX_BODY_BYTES) {
      return jsonError(413, "payload_too_large", `request body exceeds ${MAX_BODY_BYTES} bytes`);
    }
  }

  const upstreamHeaders = new Headers();
  upstreamHeaders.set("authorization", `Bearer ${upstream.serviceToken}`);
  const accept = request.headers.get("accept");
  if (accept) upstreamHeaders.set("accept", accept);
  const contentType = request.headers.get("content-type");
  if (contentType) upstreamHeaders.set("content-type", contentType);

  let resp: Response;
  try {
    resp = await upstream.fetcher(upstreamUrl.toString(), {
      method: request.method,
      headers: upstreamHeaders,
      body: bodyBytes,
    });
  } catch (err) {
    const rawMsg = err instanceof Error ? err.message : "upstream fetch failed";
    return jsonError(502, "upstream_error", scrubSecrets(rawMsg, [upstream.serviceToken, token]));
  }

  if (resp.status >= 400) {
    const errText = await resp.text().catch(() => "");
    return new Response(scrubSecrets(errText, [upstream.serviceToken, token]), {
      status: resp.status,
      headers: { "content-type": resp.headers.get("content-type") ?? "application/json" },
    });
  }

  return new Response(resp.body, {
    status: resp.status,
    headers: {
      "content-type": resp.headers.get("content-type") ?? "application/octet-stream",
      "cache-control": "no-cache",
    },
  });
}
