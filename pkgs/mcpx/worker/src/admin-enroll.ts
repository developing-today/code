// Programmatic admin enrollment (#35123).
//
// Allows first-party automation to mint the exact same enrollment object
// produced by interactive OAuth consent, without a browser prompt:
//   - Auth: owner Cloudflare Access JWT OR timing-safe MACHINE_BEARER.
//   - Validation: explicit non-empty repos (no wildcards), mandatory TTL,
//     non-empty seat, validated scopes/capabilities/resource.
//   - Audit: records method="admin-programmatic", authorized_by, timestamp,
//     and secret_name in enroll_audit:<agent_id>.
//   - Delivery: pushes the minted grant JSON to the Fleet Secrets Door
//     (POST ${FLEET_HOSTED_BASE}/v1/secrets/sync). Never returns raw tokens
//     in the HTTP response body. Fails closed and burns the minted token
//     family if Secrets Door is unconfigured or rejects the write.

import {
  MAX_ACCESS_TOKEN_TTL_S,
  burnFamily,
  hasIdGrantPair,
  hasLaunchpadGrantPair,
  hasMismatchedIdGrant,
  hasMismatchedLaunchpadGrant,
  json,
  mintTokenFamily,
  oauthError,
  timingSafeEqual,
  validateAgentId,
  validateCapabilities,
  validateInstallations,
  validateRepos,
  validateResource,
  validateScopes,
  validateSeat,
  validateTtlSeconds,
  verifyAccessAssertion,
  writeEnrollmentAudit,
  type OAuthEnv,
} from "./oauth";

const DEFAULT_FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
const DELIVERY_NAME_PATTERN = /^[a-zA-Z0-9._-]{3,128}$/;

export interface AdminEnrollEnv extends OAuthEnv {
  MACHINE_BEARER?: string;
  FLEET_HOSTED_BASE?: string;
  FLEET_HOSTED_SERVICE_TOKEN?: string;
  FLEET_SECRETS_DOOR_TOKEN?: string;
}

function sanitizeKeySegment(value: string): string {
  return (
    value
      .toLowerCase()
      .replace(/[^a-z0-9._-]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 64) || "seat"
  );
}

function extractBearer(request: Request): string | null {
  const header = request.headers.get("authorization");
  if (!header) return null;
  const match = /^Bearer\s+(.+)$/i.exec(header);
  if (!match) return null;
  const token = match[1].trim();
  return token.length > 0 ? token : null;
}

async function authorizeAdminEnroll(
  request: Request,
  env: AdminEnrollEnv,
): Promise<{ ok: true; authorizedBy: string } | { ok: false; response: Response }> {
  const claims = await verifyAccessAssertion(request, env);
  if (claims) {
    return { ok: true, authorizedBy: `access:${claims.email ?? "owner"}` };
  }

  const configuredBearer = (env.MACHINE_BEARER ?? "").trim();
  const presented = extractBearer(request);
  if (!configuredBearer && !presented) {
    return {
      ok: false,
      response: oauthError("server_error", "admin enrollment authentication is not configured", 503),
    };
  }
  if (!configuredBearer) {
    return {
      ok: false,
      response: oauthError("server_error", "MACHINE_BEARER is not configured for programmatic enrollment", 503),
    };
  }
  if (!presented || !timingSafeEqual(presented, configuredBearer)) {
    return {
      ok: false,
      response: oauthError("invalid_token", "owner Access assertion or valid admin Bearer token required", 401),
    };
  }
  return { ok: true, authorizedBy: "admin:machine_bearer" };
}

export async function adminEnrollEndpoint(
  request: Request,
  env: AdminEnrollEnv,
  fetchImpl: typeof fetch = fetch,
): Promise<Response> {
  const authz = await authorizeAdminEnroll(request, env);
  if (!authz.ok) return authz.response;

  let body: Record<string, unknown>;
  try {
    const parsed = (await request.json()) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return oauthError("invalid_request", "request body must be a JSON object");
    }
    body = parsed as Record<string, unknown>;
  } catch {
    return oauthError("invalid_request", "request body must be a JSON object");
  }

  const seatResult = validateSeat(body.seat, "", true);
  if (!seatResult.ok) return oauthError("invalid_request", seatResult.error);

  // Explicit non-empty repos required for programmatic enrollments (no wildcards).
  const reposResult = validateRepos(body.repos);
  if (!reposResult.ok) return oauthError("invalid_request", reposResult.error);
  if (reposResult.repos.length === 0) {
    return oauthError("invalid_request", "repos must be a non-empty list of explicit owner/repo names");
  }

  // Mandatory TTL for disposable/programmatic seats.
  if (body.ttl_seconds === undefined || body.ttl_seconds === null || body.ttl_seconds === "") {
    return oauthError("invalid_request", "ttl_seconds is required for programmatic enrollment");
  }
  const ttlResult = validateTtlSeconds(body.ttl_seconds, 0, MAX_ACCESS_TOKEN_TTL_S);
  if (!ttlResult.ok) return oauthError("invalid_request", ttlResult.error);

  const scopeResult = validateScopes(typeof body.scope === "string" ? body.scope : undefined, false);
  if (!scopeResult.ok) return oauthError("invalid_scope", scopeResult.error);

  const resourceResult = validateResource(typeof body.resource === "string" ? body.resource : undefined);
  if (!resourceResult.ok) return oauthError("invalid_target", resourceResult.error);

  const capabilitiesResult = validateCapabilities(body.capabilities);
  if (!capabilitiesResult.ok) return oauthError("invalid_request", capabilitiesResult.error);

  if (hasMismatchedLaunchpadGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return oauthError("invalid_scope", "Launchpad requires both its exact catalog scope and tool capability.");
  }
  if (hasMismatchedIdGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return oauthError("invalid_scope", "id.nav requires both its exact nav scope and tool capability.");
  }

  const installationsResult = validateInstallations(body.installations);
  if (!installationsResult.ok) return oauthError("invalid_request", installationsResult.error);

  const agentIdResult = validateAgentId(body.agent_id);
  if (!agentIdResult.ok) return oauthError("invalid_request", agentIdResult.error);

  let customDeliveryName: string | undefined;
  if (body.delivery_name !== undefined && body.delivery_name !== null && body.delivery_name !== "") {
    if (
      typeof body.delivery_name !== "string" ||
      !DELIVERY_NAME_PATTERN.test(body.delivery_name) ||
      body.delivery_name.includes("..")
    ) {
      return oauthError("invalid_request", "delivery_name must match [a-zA-Z0-9._-]{3,128}");
    }
    customDeliveryName = body.delivery_name;
  }

  const doorToken = (env.FLEET_SECRETS_DOOR_TOKEN || env.FLEET_HOSTED_SERVICE_TOKEN || "").trim();
  if (!doorToken) {
    return oauthError("server_error", "Secrets Door token is not configured for credential delivery", 503);
  }
  const fleetBase = (env.FLEET_HOSTED_BASE || DEFAULT_FLEET_HOSTED_BASE).replace(/\/+$/, "");

  const clientId =
    typeof body.client_id === "string" && body.client_id.trim().length > 0 && body.client_id.trim().length <= 128
      ? body.client_id.trim()
      : "admin-programmatic";

  const launchpadGrant = hasLaunchpadGrantPair(scopeResult.scope, capabilitiesResult.capabilities) ? true : undefined;
  const idGrant = hasIdGrantPair(scopeResult.scope, capabilitiesResult.capabilities) ? true : undefined;

  const minted = await mintTokenFamily(env, {
    client_id: clientId,
    seat: seatResult.seat,
    resource: resourceResult.resource,
    scope: scopeResult.scope,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    token_ttl_s: ttlResult.ttl,
    agent_id: agentIdResult.agent_id,
    enrollment_method: "admin-programmatic",
    ...(launchpadGrant ? { launchpad_owner_grant: true as const } : {}),
    ...(idGrant ? { id_owner_grant: true as const } : {}),
  });

  const secretName = customDeliveryName ?? `mcpx.enrollment.${sanitizeKeySegment(seatResult.seat)}.${minted.agent_id}`;
  const now = Math.floor(Date.now() / 1000);

  let doorRes: Response;
  try {
    doorRes = await fetchImpl(`${fleetBase}/v1/secrets/sync`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${doorToken}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        name: secretName,
        value: JSON.stringify(minted.payload),
        metadata: {
          source: "mcpx-admin-enroll",
          method: "admin-programmatic",
          agent_id: minted.agent_id,
          seat: seatResult.seat,
          authorized_by: authz.authorizedBy,
          expires_in: minted.token_ttl_s,
        },
      }),
    });
  } catch {
    await burnFamily(env, minted.family_id, minted.agent_id, "secrets_door_delivery_error");
    return oauthError("server_error", "failed to deliver credentials to Secrets Door", 502);
  }

  if (!doorRes.ok) {
    await burnFamily(env, minted.family_id, minted.agent_id, "secrets_door_delivery_rejected");
    return oauthError("server_error", `Secrets Door rejected credential delivery (${doorRes.status})`, 502);
  }

  await writeEnrollmentAudit(env, {
    agent_id: minted.agent_id,
    family_id: minted.family_id,
    client_id: clientId,
    seat: seatResult.seat,
    method: "admin-programmatic",
    authorized_by: authz.authorizedBy,
    authorized_at: now,
    resource: resourceResult.resource,
    scope: scopeResult.scope,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    token_ttl_s: minted.token_ttl_s,
    secret_name: secretName,
  });

  // Never return raw access_token or refresh_token in HTTP response body.
  return json(
    {
      ok: true,
      method: "admin-programmatic",
      agent_id: minted.agent_id,
      seat: seatResult.seat,
      resource: resourceResult.resource,
      scope: scopeResult.scope,
      repos: reposResult.repos,
      installations: installationsResult.installations,
      capabilities: capabilitiesResult.capabilities,
      expires_in: minted.token_ttl_s,
      secret_name: secretName,
      authorized_by: authz.authorizedBy,
      authorized_at: now,
    },
    201,
    { "cache-control": "no-store" },
  );
}
