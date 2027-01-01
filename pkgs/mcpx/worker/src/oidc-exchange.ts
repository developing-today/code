// GitHub Actions OIDC -> short-lived MCPX/Git token exchange endpoint.
//   POST /oidc/exchange
//
// Accepts a GitHub Actions OIDC JWT via `Authorization: Bearer <jwt>` or JSON body
// `{ oidc_jwt, scopes?, tools? }`, verifies it via `fleet-hosted` `POST /v1/oidc/verify`
// (which enforces DynamicOidcGrant repo/workflow/ref/event/tools/scopes), and mints a
// 15-minute opaque access token stored under SHA-256 in OAUTH_KV (no refresh token).
// The resulting token authenticates both `https://mcpx.security.cab/mcp` and
// `https://mcpx.security.cab/git/<owner>/<repo>.git`.

import { resolveFleetUpstream, scrubSecrets, type FleetHostedEnv } from "./fleet-mcp";
import { RESOURCE, randomToken, sha256Hex, type OAuthEnv, type TokenRecord } from "./oauth";

export const OIDC_ACCESS_TOKEN_TTL_S = 900; // 15 minutes

function jsonNoStore(body: unknown, status: number): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json",
      "cache-control": "no-store",
      pragma: "no-cache",
    },
  });
}

function deriveNamespacesFromScopes(scopes: readonly string[]): string[] {
  const ns = new Set<string>();
  for (const s of scopes) {
    if (s === "*" || s === "mcpx") continue;
    if (s.startsWith("fleet:")) ns.add("fleet");
    else if (s.startsWith("launchpad:")) ns.add("launchpad");
    else if (s.startsWith("id:")) ns.add("id");
    else if (s.startsWith("git:replica:")) ns.add("git.replica");
    else if (s.startsWith("atlas:")) ns.add("atlas");
    else if (s.startsWith("cf:")) ns.add("cf");
    else if (s.startsWith("turso:")) ns.add("turso");
    else if (s.startsWith("pm:")) ns.add("pm");
  }
  return [...ns];
}

function extractBearer(request: Request): string | null {
  const auth = request.headers.get("authorization");
  if (!auth) return null;
  const m = auth.match(/^Bearer\s+(.+)$/i);
  const val = m?.[1]?.trim();
  return val || null;
}

export async function handleOidcExchange(request: Request, env: OAuthEnv & FleetHostedEnv): Promise<Response> {
  if (request.method !== "POST") {
    return jsonNoStore({ error: "method_not_allowed", message: "use POST /oidc/exchange" }, 405);
  }

  let body: Record<string, unknown> = {};
  const rawText = await request.text().catch(() => "");
  if (rawText.trim()) {
    try {
      const parsed = JSON.parse(rawText) as unknown;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        return jsonNoStore({ error: "invalid_request", message: "request body must be a JSON object" }, 400);
      }
      body = parsed as Record<string, unknown>;
    } catch {
      return jsonNoStore({ error: "invalid_request", message: "request body must be valid JSON" }, 400);
    }
  }

  const oidcJwt =
    extractBearer(request) ?? (typeof body.oidc_jwt === "string" && body.oidc_jwt.trim() ? body.oidc_jwt.trim() : null);
  if (!oidcJwt) {
    return jsonNoStore(
      {
        error: "missing_token",
        message: "provide a GitHub Actions OIDC JWT via Authorization Bearer or body.oidc_jwt",
      },
      401,
    );
  }

  const upstream = resolveFleetUpstream(env);
  if (!upstream) {
    return jsonNoStore({ error: "fleet_unavailable", message: "fleet-hosted upstream is not configured" }, 503);
  }

  const requestedScopes = Array.isArray(body.scopes)
    ? body.scopes.filter((s): s is string => typeof s === "string" && s.trim().length > 0).map((s) => s.trim())
    : undefined;
  const requestedTools = Array.isArray(body.tools)
    ? body.tools.filter((t): t is string => typeof t === "string" && t.trim().length > 0).map((t) => t.trim())
    : undefined;

  let verifyRes: Response;
  try {
    verifyRes = await upstream.fetcher(`${upstream.baseUrl}/v1/oidc/verify`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${upstream.serviceToken}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        oidc_jwt: oidcJwt,
        ...(requestedScopes && requestedScopes.length > 0 ? { requested_scopes: requestedScopes } : {}),
        ...(requestedTools && requestedTools.length > 0 ? { requested_tools: requestedTools } : {}),
      }),
    });
  } catch (err) {
    const msg = err instanceof Error ? err.message : "upstream verification failed";
    return jsonNoStore({ error: "upstream_error", message: scrubSecrets(msg, [upstream.serviceToken, oidcJwt]) }, 502);
  }

  const verifyText = await verifyRes.text().catch(() => "");
  if (!verifyRes.ok) {
    const scrubbed = scrubSecrets(verifyText, [upstream.serviceToken, oidcJwt]);
    return new Response(scrubbed || JSON.stringify({ error: "oidc_denied" }), {
      status: verifyRes.status,
      headers: {
        "content-type": verifyRes.headers.get("content-type") ?? "application/json",
        "cache-control": "no-store",
        pragma: "no-cache",
      },
    });
  }

  let verified: {
    ok?: boolean;
    issuer?: string;
    sub?: string;
    repository?: string;
    workflow_ref?: string;
    ref?: string;
    event_name?: string;
    run_id?: string;
    actor?: string;
    oidc_claims?: Record<string, unknown>;
    grant_ids?: string[];
    scopes?: string[];
    tools?: string[];
    repos?: string[];
  };
  try {
    verified = JSON.parse(verifyText) as typeof verified;
  } catch {
    return jsonNoStore({ error: "upstream_error", message: "malformed verification response" }, 502);
  }

  if (!verified.ok || !Array.isArray(verified.scopes) || verified.scopes.length === 0) {
    return jsonNoStore({ error: "oidc_denied", message: "OIDC grant resolved no usable scopes" }, 403);
  }

  const repository = typeof verified.repository === "string" ? verified.repository : "";
  const repos =
    Array.isArray(verified.repos) && verified.repos.length > 0 ? verified.repos : repository ? [repository] : [];
  const capabilities = Array.isArray(verified.tools) ? verified.tools : [];
  const scopes = verified.scopes;
  const namespaces = deriveNamespacesFromScopes(scopes);
  const nowSec = Math.floor(Date.now() / 1000);

  const oidcIssuer =
    typeof verified.issuer === "string" && verified.issuer.trim()
      ? verified.issuer.trim()
      : "https://token.actions.githubusercontent.com";

  // Preserve all verified claims verbatim; fall back to top-level fields if an older upstream omitted oidc_claims.
  const rawClaims: Record<string, unknown> =
    verified.oidc_claims && typeof verified.oidc_claims === "object" && !Array.isArray(verified.oidc_claims)
      ? { ...verified.oidc_claims }
      : {};
  if (typeof verified.sub === "string" && rawClaims.sub === undefined) rawClaims.sub = verified.sub;
  if (repository && rawClaims.repository === undefined) rawClaims.repository = repository;
  if (typeof verified.workflow_ref === "string" && rawClaims.workflow_ref === undefined)
    rawClaims.workflow_ref = verified.workflow_ref;
  if (typeof verified.ref === "string" && rawClaims.ref === undefined) rawClaims.ref = verified.ref;
  if (typeof verified.event_name === "string" && rawClaims.event_name === undefined)
    rawClaims.event_name = verified.event_name;
  if (typeof verified.run_id === "string" && rawClaims.run_id === undefined) rawClaims.run_id = verified.run_id;
  if (typeof verified.actor === "string" && rawClaims.actor === undefined) rawClaims.actor = verified.actor;
  if (rawClaims.iss === undefined) rawClaims.iss = oidcIssuer;
  const oidcClaims = Object.freeze(rawClaims);

  const strClaim = (k: string): string => (typeof oidcClaims[k] === "string" ? (oidcClaims[k] as string) : "");

  const accessToken = randomToken(32);
  const tokenHash = await sha256Hex(accessToken);
  const record: TokenRecord = {
    client_id: `gha-oidc:${repository || "unknown"}`,
    agent_id: `gha:${repository || "unknown"}:${verified.run_id || "run"}`,
    seat: "gha-oidc",
    resource: RESOURCE,
    scope: scopes.join(" "),
    capabilities,
    repos,
    installations: [],
    family_id: `gha-oidc:${tokenHash.slice(0, 16)}`,
    issued_at: nowSec,
    expires_at: nowSec + OIDC_ACCESS_TOKEN_TTL_S,
    token_ttl_s: OIDC_ACCESS_TOKEN_TTL_S,
    enrollment_method: "gha-oidc",
    oidc_issuer: oidcIssuer,
    oidc_claims: oidcClaims,
    ...(namespaces.length > 0 ? { namespace_grants: namespaces } : {}),
    ...(namespaces.includes("launchpad") ? { launchpad_owner_grant: true as const } : {}),
    ...(namespaces.includes("id") ? { id_owner_grant: true as const } : {}),
    exp: nowSec + OIDC_ACCESS_TOKEN_TTL_S,
  };

  await env.OAUTH_KV.put(`at:${tokenHash}`, JSON.stringify(record), {
    expirationTtl: OIDC_ACCESS_TOKEN_TTL_S,
  });

  return jsonNoStore(
    {
      access_token: accessToken,
      token_type: "Bearer",
      expires_in: OIDC_ACCESS_TOKEN_TTL_S,
      scope: record.scope,
      capabilities,
      repos,
      grant_ids: Array.isArray(verified.grant_ids) ? verified.grant_ids : [],
      mcp_url: RESOURCE,
      git_url: repository ? `https://mcpx.security.cab/git/${repository}.git` : null,
      oidc_issuer: oidcIssuer,
      oidc_claims: oidcClaims,
      repository,
      ref: strClaim("head_ref") || strClaim("ref"),
      workflow: strClaim("workflow") || strClaim("workflow_ref"),
      actor: strClaim("actor"),
      run_id: strClaim("run_id"),
      sha: strClaim("sha"),
    },
    200,
  );
}
