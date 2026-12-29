// Hosted-approval enrollment (RFC 8628 device-authorization shape, #35075).
//
// Removes the loopback-redirect mismatch when the owner approves in a
// browser on a different machine than the enrolling seat:
//   1. Seat calls POST /oauth/device_authorization -> receives device_code
//      (held privately by seat, stored only as SHA-256 hash) + user_code.
//   2. Owner opens GET /authorize/device?user_code=XXXX-XXXX (behind
//      Cloudflare Access) and inspects the exact requested grant.
//   3. Owner submits Approve or Deny via POST /authorize/device with a
//      single-use CSRF nonce. Approve mints the token family immediately
//      and stores a short-lived single-use pickup payload.
//   4. Seat polls POST /token with
//      grant_type=urn:ietf:params:oauth:grant-type:device_code until
//      pickup succeeds (once), is denied, or expires.

import {
  ACCESS_TOKEN_TTL_S,
  CONSENT_SECURITY_HEADERS,
  ISSUER,
  MAX_ACCESS_TOKEN_TTL_S,
  REVOCATION_TTL_S,
  authorizeErrorPage,
  escapeHtml,
  formatTtl,
  hasIdGrantPair,
  hasLaunchpadGrantPair,
  hasMismatchedIdGrant,
  hasMismatchedLaunchpadGrant,
  json,
  mintTokenFamily,
  oauthError,
  randomToken,
  sha256Hex,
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

export const DEVICE_CODE_TTL_S = 600;
export const DEVICE_PICKUP_TTL_S = 300;
export const DEVICE_POLL_INTERVAL_S = 5;
export const DEVICE_GRANT_TYPE = "urn:ietf:params:oauth:grant-type:device_code";

// Unambiguous Crockford-like alphabet (no I, O, 0, 1).
const USER_CODE_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

export type DeviceStatus = "pending" | "approved" | "denied" | "picked_up";

export interface DeviceRecord {
  status: DeviceStatus;
  client_id: string;
  seat: string;
  agent_id?: string;
  resource: string;
  scope: string;
  repos: string[];
  installations: string[];
  capabilities: string[];
  token_ttl_s: number;
  user_code: string;
  created_at: number;
  expires_at: number;
  last_polled_at?: number;
  approved_at?: number;
  approved_by?: string;
  pickup_expires_at?: number;
  denied_at?: number;
  picked_up_at?: number;
  minted_agent_id?: string;
  minted_family_id?: string;
}

interface DeviceNonceRecord {
  device_hash: string;
  user_code: string;
  created_at: number;
}

function generateUserCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  let chars = "";
  for (const byte of bytes) {
    chars += USER_CODE_ALPHABET[byte % USER_CODE_ALPHABET.length];
  }
  return `${chars.slice(0, 4)}-${chars.slice(4, 8)}`;
}

export function normalizeUserCode(raw: string): string {
  return raw.toUpperCase().replace(/[^A-Z0-9]/g, "");
}

function formatUserCode(normalized: string): string {
  if (normalized.length === 8) return `${normalized.slice(0, 4)}-${normalized.slice(4, 8)}`;
  return normalized;
}

async function readDeviceRequestBody(request: Request): Promise<Record<string, unknown> | null> {
  const contentType = (request.headers.get("content-type") ?? "").toLowerCase();
  if (contentType.includes("application/json")) {
    try {
      const parsed = (await request.json()) as unknown;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return null;
      return parsed as Record<string, unknown>;
    } catch {
      return null;
    }
  }
  try {
    const form = await request.formData();
    const out: Record<string, unknown> = {};
    for (const [k, v] of form.entries()) {
      out[k] = typeof v === "string" ? v : v.name;
    }
    return out;
  } catch {
    return null;
  }
}

export async function deviceAuthorizationEndpoint(request: Request, env: OAuthEnv): Promise<Response> {
  const body = await readDeviceRequestBody(request);
  if (!body) {
    return oauthError("invalid_request", "request body must be application/x-www-form-urlencoded or JSON");
  }

  const clientIdRaw = typeof body.client_id === "string" ? body.client_id.trim() : "";
  const clientId = clientIdRaw.length > 0 && clientIdRaw.length <= 256 ? clientIdRaw : "device-client";

  const resourceResult = validateResource(typeof body.resource === "string" ? body.resource : undefined);
  if (!resourceResult.ok) return oauthError("invalid_target", resourceResult.error);

  const scopeResult = validateScopes(typeof body.scope === "string" ? body.scope : undefined, true);
  if (!scopeResult.ok) return oauthError("invalid_scope", scopeResult.error);

  const seatResult = validateSeat(body.seat, clientId, false);
  if (!seatResult.ok) return oauthError("invalid_request", seatResult.error);

  const agentIdResult = validateAgentId(body.agent_id);
  if (!agentIdResult.ok) return oauthError("invalid_request", agentIdResult.error);

  const reposResult = validateRepos(body.repos);
  if (!reposResult.ok) return oauthError("invalid_request", reposResult.error);

  const installationsResult = validateInstallations(body.installations);
  if (!installationsResult.ok) return oauthError("invalid_request", installationsResult.error);

  const capabilitiesResult = validateCapabilities(body.capabilities);
  if (!capabilitiesResult.ok) return oauthError("invalid_request", capabilitiesResult.error);

  if (hasMismatchedLaunchpadGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return oauthError("invalid_scope", "Launchpad requires both its exact catalog scope and tool capability.");
  }
  if (hasMismatchedIdGrant(scopeResult.scope, capabilitiesResult.capabilities)) {
    return oauthError("invalid_scope", "id.nav requires both its exact nav scope and tool capability.");
  }

  const ttlResult = validateTtlSeconds(body.ttl_seconds, ACCESS_TOKEN_TTL_S, MAX_ACCESS_TOKEN_TTL_S);
  if (!ttlResult.ok) return oauthError("invalid_request", ttlResult.error);

  const now = Math.floor(Date.now() / 1000);
  const deviceCode = randomToken(32);
  const deviceHash = await sha256Hex(deviceCode);
  const userCode = generateUserCode();
  const normalizedUserCode = normalizeUserCode(userCode);

  const record: DeviceRecord = {
    status: "pending",
    client_id: clientId,
    seat: seatResult.seat,
    agent_id: agentIdResult.agent_id,
    resource: resourceResult.resource,
    scope: scopeResult.scope,
    repos: reposResult.repos,
    installations: installationsResult.installations,
    capabilities: capabilitiesResult.capabilities,
    token_ttl_s: ttlResult.ttl,
    user_code: userCode,
    created_at: now,
    expires_at: now + DEVICE_CODE_TTL_S,
  };

  // Store only SHA-256 hash of device_code; never store plaintext device_code.
  await env.OAUTH_KV.put(`dev_code:${deviceHash}`, JSON.stringify(record), {
    expirationTtl: DEVICE_CODE_TTL_S,
  });
  await env.OAUTH_KV.put(`dev_user:${normalizedUserCode}`, deviceHash, {
    expirationTtl: DEVICE_CODE_TTL_S,
  });

  const verificationUri = `${ISSUER}/authorize/device`;
  return json(
    {
      device_code: deviceCode,
      user_code: userCode,
      verification_uri: verificationUri,
      verification_uri_complete: `${verificationUri}?user_code=${encodeURIComponent(userCode)}`,
      expires_in: DEVICE_CODE_TTL_S,
      interval: DEVICE_POLL_INTERVAL_S,
    },
    200,
    { "cache-control": "no-store" },
  );
}

export async function deviceAuthorizeGet(request: Request, env: OAuthEnv): Promise<Response> {
  const claims = await verifyAccessAssertion(request, env);
  if (!claims) {
    return authorizeErrorPage(403, "This page is only reachable through the owner's Cloudflare Access sign-in.");
  }

  const url = new URL(request.url);
  const rawUserCode = url.searchParams.get("user_code") ?? "";
  const normalized = normalizeUserCode(rawUserCode);

  if (!normalized) {
    const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>mcpx — device approval</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 34rem; margin: 3rem auto; padding: 0 1rem;">
<h1>mcpx — device approval</h1>
<p>Enter the enrollment code displayed by the enrolling seat.</p>
<form method="GET" action="/authorize/device">
<label for="user_code"><strong>User code</strong></label><br>
<input id="user_code" name="user_code" type="text" required autocomplete="off"
  style="padding: 0.4rem 0.6rem; font-family: monospace; margin: 0.5rem 0; width: 12rem;">
<button type="submit" style="padding: 0.45rem 1rem;">Continue</button>
</form>
</body></html>`;
    return new Response(html, { status: 200, headers: CONSENT_SECURITY_HEADERS });
  }

  const deviceHash = await env.OAUTH_KV.get(`dev_user:${normalized}`);
  if (!deviceHash) {
    return authorizeErrorPage(404, "Unknown or expired device enrollment code.");
  }

  const record = await env.OAUTH_KV.get<DeviceRecord>(`dev_code:${deviceHash}`, "json");
  const now = Math.floor(Date.now() / 1000);
  if (!record || record.status !== "pending" || record.expires_at <= now) {
    return authorizeErrorPage(400, "This device enrollment request has expired or was already decided.");
  }

  const nonce = randomToken(24);
  const nonceRecord: DeviceNonceRecord = {
    device_hash: deviceHash,
    user_code: formatUserCode(normalized),
    created_at: now,
  };
  await env.OAUTH_KV.put(`dev_nonce:${nonce}`, JSON.stringify(nonceRecord), {
    expirationTtl: DEVICE_CODE_TTL_S,
  });

  const agentDisplay = record.agent_id ?? "new agent identity (generated on approval)";
  const reposDisplay = record.repos.length > 0 ? record.repos.join(", ") : "none";
  const installationsDisplay = record.installations.length > 0 ? record.installations.join(", ") : "none";
  const capabilitiesDisplay =
    record.capabilities.length > 0 ? record.capabilities.join(", ") : "none (discovery only)";

  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>mcpx — approve device</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 38rem; margin: 3rem auto; padding: 0 1rem;">
<h1>mcpx — hosted approval</h1>
<p>Approve enrollment code <code>${escapeHtml(record.user_code)}</code> for seat
<strong>${escapeHtml(record.seat)}</strong> (client <code>${escapeHtml(record.client_id)}</code>)?</p>
<dl style="background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 6px; padding: 1rem;">
  <dt><strong>Seat</strong></dt><dd>${escapeHtml(record.seat)}</dd>
  <dt><strong>Agent identity</strong></dt><dd><code>${escapeHtml(agentDisplay)}</code></dd>
  <dt><strong>Resource audience</strong></dt><dd><code>${escapeHtml(record.resource)}</code></dd>
  <dt><strong>Scopes</strong></dt><dd><code>${escapeHtml(record.scope)}</code></dd>
  <dt><strong>Capabilities</strong></dt><dd><code>${escapeHtml(capabilitiesDisplay)}</code></dd>
  <dt><strong>Repositories</strong></dt><dd><code>${escapeHtml(reposDisplay)}</code></dd>
  <dt><strong>Installations</strong></dt><dd><code>${escapeHtml(installationsDisplay)}</code></dd>
  <dt><strong>Access token TTL</strong></dt><dd>${escapeHtml(formatTtl(record.token_ttl_s))}</dd>
  <dt><strong>Pickup window</strong></dt><dd>${escapeHtml(formatTtl(DEVICE_PICKUP_TTL_S))}</dd>
</dl>
<p>Approving mints a revocable grant held for single-use pickup by the seat's secret
<code>device_code</code>. No code leaves this host in a redirect URL.</p>
<form method="POST" action="/authorize/device">
<input type="hidden" name="nonce" value="${escapeHtml(nonce)}">
<button type="submit" name="decision" value="approve" style="padding: 0.5rem 1.25rem;">Approve</button>
<button type="submit" name="decision" value="deny" style="padding: 0.5rem 1.25rem;">Deny</button>
</form>
</body></html>`;
  return new Response(html, { status: 200, headers: CONSENT_SECURITY_HEADERS });
}

export async function deviceAuthorizePost(request: Request, env: OAuthEnv): Promise<Response> {
  const claims = await verifyAccessAssertion(request, env);
  if (!claims) {
    return authorizeErrorPage(403, "This page is only reachable through the owner's Cloudflare Access sign-in.");
  }

  let form: FormData;
  try {
    form = await request.formData();
  } catch {
    return authorizeErrorPage(400, "Invalid form submission.");
  }
  const nonce = form.get("nonce");
  const decision = form.get("decision");
  if (typeof nonce !== "string" || !nonce) {
    return authorizeErrorPage(400, "Missing approval nonce.");
  }

  // Consume single-use CSRF nonce immediately.
  const nonceRecord = await env.OAUTH_KV.get<DeviceNonceRecord>(`dev_nonce:${nonce}`, "json");
  await env.OAUTH_KV.delete(`dev_nonce:${nonce}`);
  if (!nonceRecord) {
    return authorizeErrorPage(400, "This approval form has expired or was already submitted.");
  }

  const deviceKey = `dev_code:${nonceRecord.device_hash}`;
  const normalizedUserCode = normalizeUserCode(nonceRecord.user_code);
  const record = await env.OAUTH_KV.get<DeviceRecord>(deviceKey, "json");
  const now = Math.floor(Date.now() / 1000);
  if (!record || record.status !== "pending" || record.expires_at <= now) {
    await env.OAUTH_KV.delete(`dev_user:${normalizedUserCode}`);
    return authorizeErrorPage(400, "This device enrollment request has expired or was already decided.");
  }

  // User code is single-decision regardless of approve vs deny.
  await env.OAUTH_KV.delete(`dev_user:${normalizedUserCode}`);

  if (decision !== "approve") {
    record.status = "denied";
    record.denied_at = now;
    await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: DEVICE_CODE_TTL_S });
    return authorizeErrorPage(200, `Enrollment request ${record.user_code} for seat "${record.seat}" was denied.`);
  }

  const launchpadGrant = hasLaunchpadGrantPair(record.scope, record.capabilities) ? true : undefined;
  const idGrant = hasIdGrantPair(record.scope, record.capabilities) ? true : undefined;

  const minted = await mintTokenFamily(env, {
    client_id: record.client_id,
    seat: record.seat,
    resource: record.resource,
    scope: record.scope,
    repos: record.repos,
    installations: record.installations,
    capabilities: record.capabilities,
    token_ttl_s: record.token_ttl_s,
    agent_id: record.agent_id,
    enrollment_method: "hosted-approval",
    ...(launchpadGrant ? { launchpad_owner_grant: true as const } : {}),
    ...(idGrant ? { id_owner_grant: true as const } : {}),
  });

  const approvedBy = `access:${claims.email ?? "owner"}`;
  await writeEnrollmentAudit(env, {
    agent_id: minted.agent_id,
    family_id: minted.family_id,
    client_id: record.client_id,
    seat: record.seat,
    method: "hosted-approval",
    authorized_by: approvedBy,
    authorized_at: now,
    resource: record.resource,
    scope: record.scope,
    repos: record.repos,
    installations: record.installations,
    capabilities: record.capabilities,
    token_ttl_s: minted.token_ttl_s,
  });

  // Hold the minted token payload for short-lived, single-use pickup.
  await env.OAUTH_KV.put(`dev_pickup:${nonceRecord.device_hash}`, JSON.stringify(minted.payload), {
    expirationTtl: DEVICE_PICKUP_TTL_S,
  });

  record.status = "approved";
  record.approved_at = now;
  record.approved_by = approvedBy;
  record.pickup_expires_at = now + DEVICE_PICKUP_TTL_S;
  record.minted_agent_id = minted.agent_id;
  record.minted_family_id = minted.family_id;
  await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: REVOCATION_TTL_S });

  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>mcpx — approved</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 34rem; margin: 3rem auto; padding: 0 1rem;">
<h1>mcpx</h1>
<p>Approved enrollment <code>${escapeHtml(record.user_code)}</code> for seat
<strong>${escapeHtml(record.seat)}</strong> (agent <code>${escapeHtml(minted.agent_id)}</code>).</p>
<p>The enrolling seat can now pick up its credentials once within ${escapeHtml(formatTtl(DEVICE_PICKUP_TTL_S))}.</p>
</body></html>`;
  return new Response(html, { status: 200, headers: CONSENT_SECURITY_HEADERS });
}

export async function deviceTokenExchange(form: FormData, env: OAuthEnv): Promise<Response> {
  const deviceCode = form.get("device_code");
  if (typeof deviceCode !== "string" || !deviceCode.trim()) {
    return oauthError("invalid_request", "device_code is required");
  }

  const deviceHash = await sha256Hex(deviceCode.trim());
  const deviceKey = `dev_code:${deviceHash}`;
  const record = await env.OAUTH_KV.get<DeviceRecord>(deviceKey, "json");
  if (!record) {
    return oauthError("expired_token", "unknown or expired device_code");
  }

  const now = Math.floor(Date.now() / 1000);

  if (record.status === "denied") {
    return oauthError("access_denied", "device enrollment request was denied");
  }

  if (record.status === "picked_up") {
    return oauthError("invalid_grant", "device_code grant was already picked up");
  }

  if (record.status === "pending") {
    if (record.expires_at <= now) {
      return oauthError("expired_token", "device_code has expired");
    }
    if (typeof record.last_polled_at === "number" && now - record.last_polled_at < DEVICE_POLL_INTERVAL_S) {
      record.last_polled_at = now;
      await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), {
        expirationTtl: Math.max(record.expires_at - now, 60),
      });
      return oauthError("slow_down", "polling too frequently; wait before retrying");
    }
    record.last_polled_at = now;
    await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), {
      expirationTtl: Math.max(record.expires_at - now, 60),
    });
    return oauthError("authorization_pending", "authorization is pending owner approval");
  }

  // status === "approved"
  if (typeof record.pickup_expires_at === "number" && record.pickup_expires_at <= now) {
    await env.OAUTH_KV.delete(`dev_pickup:${deviceHash}`);
    return oauthError("expired_token", "approved grant pickup window expired");
  }

  const pickupKey = `dev_pickup:${deviceHash}`;
  const payload = await env.OAUTH_KV.get<Record<string, unknown>>(pickupKey, "json");
  // Consume pickup immediately before returning tokens.
  await env.OAUTH_KV.delete(pickupKey);
  if (!payload) {
    return oauthError("expired_token", "approved grant pickup payload is missing or expired");
  }

  record.status = "picked_up";
  record.picked_up_at = now;
  await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: REVOCATION_TTL_S });

  return json(payload, 200, { "cache-control": "no-store" });
}
