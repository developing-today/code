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
  MAX_ACCESS_TOKEN_TTL_S,
  MIN_ACCESS_TOKEN_TTL_S,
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
  parseOptionalBooleanFlag,
  pickHostEnrollmentMetadata,
  randomToken,
  renderHostEnrollmentHtmlRows,
  sha256Hex,
  validateAgentId,
  validateCapabilities,
  validateHostEnrollmentMetadata,
  validateHostStringList,
  validateInstallations,
  validateRepos,
  validateResource,
  validateScopes,
  validateSeat,
  validateTtlSeconds,
  verifyAccessAssertion,
  writeEnrollmentAudit,
  type HostEnrollmentMetadata,
  type OAuthEnv,
} from "./oauth";
import { issuerForHost } from "./hosts";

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
  enrollment_kind?: "host" | "client";
  hostname?: string;
  allow_as_host?: boolean;
  expected_capabilities?: string[];
  disallow_extra_capabilities?: boolean;
  auto_pools?: string[];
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

  const hostMetaResult = validateHostEnrollmentMetadata({
    enrollment_kind: body.enrollment_kind,
    hostname: body.hostname,
    allow_as_host: body.allow_as_host,
    expected_capabilities: body.expected_capabilities,
    disallow_extra_capabilities: body.disallow_extra_capabilities,
    auto_pools: body.auto_pools,
  });
  if (!hostMetaResult.ok) return oauthError("invalid_request", hostMetaResult.error);

  const now = Math.floor(Date.now() / 1000);
  const deviceCode = randomToken(32);
  const deviceHash = await sha256Hex(deviceCode);
  const userCode = generateUserCode();
  const normalizedUserCode = normalizeUserCode(userCode);
  const hostMeta = pickHostEnrollmentMetadata(hostMetaResult.metadata);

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
    ...hostMeta,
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

  // Always advertise PM Web / Android APK App Link URI alongside mcpx fallback.
  // Use PM URI as primary for host enrollment or explicit prefer_pm_uri; keep
  // mcpx URI as primary for legacy RFC 8628 clients.
  const pmVerificationUri = "https://pm.security.cab/settings/enroll";
  const pmVerificationUriComplete = `${pmVerificationUri}?user_code=${encodeURIComponent(userCode)}`;
  const mcpxVerificationUri = `${issuerForHost(new URL(request.url).hostname)}/authorize/device`;
  const mcpxVerificationUriComplete = `${mcpxVerificationUri}?user_code=${encodeURIComponent(userCode)}`;
  const usePmPrimary = hostMeta.enrollment_kind === "host" || body.prefer_pm_uri === true;
  return json(
    {
      device_code: deviceCode,
      user_code: userCode,
      verification_uri: usePmPrimary ? pmVerificationUri : mcpxVerificationUri,
      verification_uri_complete: usePmPrimary ? pmVerificationUriComplete : mcpxVerificationUriComplete,
      pm_verification_uri: pmVerificationUri,
      pm_verification_uri_complete: pmVerificationUriComplete,
      mcpx_verification_uri: mcpxVerificationUri,
      mcpx_verification_uri_complete: mcpxVerificationUriComplete,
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
<html lang="en"><head><meta charset="utf-8"><title>Developing MCP — device approval</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 34rem; margin: 3rem auto; padding: 0 1rem;">
<h1>Developing MCP — device approval</h1>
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
  const capabilitiesDisplay = record.capabilities.length > 0 ? record.capabilities.join(", ") : "none (discovery only)";
  const hostRowsHtml = renderHostEnrollmentHtmlRows(record);
  const expectedCapsValue = (record.expected_capabilities ?? []).join(", ");
  const autoPoolsValue = (record.auto_pools ?? []).join(", ");
  const disallowExtraSelKeep = record.disallow_extra_capabilities === undefined ? " selected" : "";
  const disallowExtraSelTrue = record.disallow_extra_capabilities === true ? " selected" : "";
  const disallowExtraSelFalse = record.disallow_extra_capabilities === false ? " selected" : "";

  const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Developing MCP — approve device</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 38rem; margin: 3rem auto; padding: 0 1rem;">
<h1>Developing MCP — hosted approval</h1>
<p>Approve enrollment code <code>${escapeHtml(record.user_code)}</code> for seat
<strong>${escapeHtml(record.seat)}</strong> (client <code>${escapeHtml(record.client_id)}</code>)?</p>
<dl style="background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 6px; padding: 1rem;">
  <dt><strong>Seat</strong></dt><dd>${escapeHtml(record.seat)}</dd>
  <dt><strong>Agent identity</strong></dt><dd><code>${escapeHtml(agentDisplay)}</code></dd>
  <dt><strong>Resource audience</strong></dt><dd><code>${escapeHtml(record.resource)}</code></dd>
  <dt><strong>Scopes</strong></dt><dd><code>${escapeHtml(record.scope)}</code></dd>
  <dt><strong>Capabilities</strong></dt><dd><code>${escapeHtml(capabilitiesDisplay)}</code></dd>
  <dt><strong>Repositories</strong></dt><dd><code>${escapeHtml(reposDisplay)}</code></dd>
  <dt><strong>Installations</strong></dt><dd><code>${escapeHtml(installationsDisplay)}</code></dd>${hostRowsHtml}
  <dt><strong>Access token TTL</strong></dt><dd>${escapeHtml(formatTtl(record.token_ttl_s))}</dd>
  <dt><strong>Pickup window</strong></dt><dd>${escapeHtml(formatTtl(DEVICE_PICKUP_TTL_S))}</dd>
</dl>
<p>Approving mints a revocable grant held for single-use pickup by the seat's secret
<code>device_code</code>. No code leaves this host in a redirect URL.</p>
<form method="POST" action="/authorize/device">
<input type="hidden" name="nonce" value="${escapeHtml(nonce)}">
<details style="margin: 1rem 0; padding: 0.75rem; border: 1px solid #cbd5e1; border-radius: 6px;">
  <summary style="cursor: pointer; font-weight: 600;">Customize grant before approving (optional)</summary>
  <div style="margin-top: 0.75rem; display: grid; gap: 0.5rem;">
    <label><strong>Scopes</strong><br>
      <input type="text" name="scope" value="${escapeHtml(record.scope)}" style="width: 100%; padding: 0.35rem; font-family: monospace;">
    </label>
    <label><strong>Access token TTL (seconds)</strong><br>
      <input type="number" name="ttl_seconds" min="1" max="${MAX_ACCESS_TOKEN_TTL_S}" value="${record.token_ttl_s}" style="width: 12rem; padding: 0.35rem;">
    </label>
    <label><strong>Expected capabilities (comma-separated)</strong><br>
      <input type="text" name="expected_capabilities" value="${escapeHtml(expectedCapsValue)}" style="width: 100%; padding: 0.35rem; font-family: monospace;">
    </label>
    <label><strong>Disallow extra capabilities</strong><br>
      <select name="disallow_extra_capabilities" style="padding: 0.35rem;">
        <option value=""${disallowExtraSelKeep}>Keep requested</option>
        <option value="true"${disallowExtraSelTrue}>Yes</option>
        <option value="false"${disallowExtraSelFalse}>No</option>
      </select>
    </label>
    <label><strong>Auto pools (comma-separated)</strong><br>
      <input type="text" name="auto_pools" value="${escapeHtml(autoPoolsValue)}" style="width: 100%; padding: 0.35rem; font-family: monospace;">
    </label>
  </div>
</details>
<button type="submit" name="decision" value="approve" style="padding: 0.5rem 1.25rem;">Approve</button>
<button type="submit" name="decision" value="deny" style="padding: 0.5rem 1.25rem;">Deny</button>
</form>
</body></html>`;
  return new Response(html, { status: 200, headers: CONSENT_SECURITY_HEADERS });
}

interface DeviceApprovalOverrideResult {
  scope: string;
  token_ttl_s: number;
  hostOverrides: Pick<HostEnrollmentMetadata, "expected_capabilities" | "disallow_extra_capabilities" | "auto_pools">;
}

const DEVICE_APPROVAL_CONTROL_CHARS = /[\x00-\x1f\x7f]/;

function validateStrictApprovalTtlSeconds(
  raw: unknown,
  allowStringForm: boolean,
): { ok: true; ttl: number | undefined } | { ok: false; error: string } {
  if (raw === undefined) {
    return { ok: true, ttl: undefined };
  }
  if (allowStringForm) {
    if (raw === null) return { ok: true, ttl: undefined };
    if (typeof raw === "string") {
      if (DEVICE_APPROVAL_CONTROL_CHARS.test(raw)) {
        return {
          ok: false,
          error: `ttl_seconds must be an integer between ${MIN_ACCESS_TOKEN_TTL_S} and ${MAX_ACCESS_TOKEN_TTL_S}`,
        };
      }
      const trimmed = raw.trim();
      if (!trimmed) return { ok: true, ttl: undefined };
      if (!/^[0-9]+$/.test(trimmed)) {
        return {
          ok: false,
          error: `ttl_seconds must be an integer between ${MIN_ACCESS_TOKEN_TTL_S} and ${MAX_ACCESS_TOKEN_TTL_S}`,
        };
      }
      const parsed = Number(trimmed);
      if (
        !Number.isFinite(parsed) ||
        !Number.isInteger(parsed) ||
        parsed < MIN_ACCESS_TOKEN_TTL_S ||
        parsed > MAX_ACCESS_TOKEN_TTL_S
      ) {
        return {
          ok: false,
          error: `ttl_seconds must be an integer between ${MIN_ACCESS_TOKEN_TTL_S} and ${MAX_ACCESS_TOKEN_TTL_S}`,
        };
      }
      return { ok: true, ttl: parsed };
    }
  }
  if (
    typeof raw !== "number" ||
    !Number.isFinite(raw) ||
    !Number.isInteger(raw) ||
    raw < MIN_ACCESS_TOKEN_TTL_S ||
    raw > MAX_ACCESS_TOKEN_TTL_S
  ) {
    return {
      ok: false,
      error: `ttl_seconds must be an integer between ${MIN_ACCESS_TOKEN_TTL_S} and ${MAX_ACCESS_TOKEN_TTL_S}`,
    };
  }
  return { ok: true, ttl: raw };
}

function validateAndApplyApprovalOverrides(
  record: DeviceRecord,
  overrides: {
    scope?: unknown;
    ttl_seconds?: unknown;
    expected_capabilities?: unknown;
    disallow_extra_capabilities?: unknown;
    auto_pools?: unknown;
  },
  options?: { allowStringLists?: boolean },
): { ok: true; value: DeviceApprovalOverrideResult } | { ok: false; status: 400; error: string; description: string } {
  const allowFormStrings = options?.allowStringLists === true;
  let effectiveScope = record.scope;
  const scopeProvided = allowFormStrings
    ? overrides.scope !== undefined && overrides.scope !== null && overrides.scope !== ""
    : overrides.scope !== undefined;
  if (scopeProvided) {
    if (typeof overrides.scope !== "string") {
      return { ok: false, status: 400, error: "invalid_scope", description: "scope must be a string" };
    }
    const scopeCheck = validateScopes(overrides.scope, false);
    if (!scopeCheck.ok) {
      return { ok: false, status: 400, error: "invalid_scope", description: scopeCheck.error };
    }
    effectiveScope = scopeCheck.scope;
  }
  if (hasMismatchedLaunchpadGrant(effectiveScope, record.capabilities)) {
    return {
      ok: false,
      status: 400,
      error: "invalid_scope",
      description: "Launchpad requires both its exact catalog scope and tool capability.",
    };
  }
  if (hasMismatchedIdGrant(effectiveScope, record.capabilities)) {
    return {
      ok: false,
      status: 400,
      error: "invalid_scope",
      description: "id.nav requires both its exact nav scope and tool capability.",
    };
  }

  let effectiveTtl = record.token_ttl_s;
  const ttlCheck = validateStrictApprovalTtlSeconds(overrides.ttl_seconds, allowFormStrings);
  if (!ttlCheck.ok) {
    return { ok: false, status: 400, error: "invalid_request", description: ttlCheck.error };
  }
  if (ttlCheck.ttl !== undefined) {
    effectiveTtl = ttlCheck.ttl;
  }

  let expectedCapabilities = record.expected_capabilities;
  if (overrides.expected_capabilities !== undefined && overrides.expected_capabilities !== null) {
    if (!options?.allowStringLists && !Array.isArray(overrides.expected_capabilities)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_request",
        description: "expected_capabilities must be an array of strings",
      };
    }
    const capCheck = validateHostStringList(overrides.expected_capabilities, "expected_capabilities", 32, {
      allowEmptyStringClear: options?.allowStringLists && record.expected_capabilities !== undefined,
    });
    if (!capCheck.ok) {
      return { ok: false, status: 400, error: "invalid_request", description: capCheck.error };
    }
    if (capCheck.provided) {
      expectedCapabilities = capCheck.value;
    }
  }

  let disallowExtra = record.disallow_extra_capabilities;
  if (overrides.disallow_extra_capabilities !== undefined && overrides.disallow_extra_capabilities !== null) {
    if (!options?.allowStringLists && typeof overrides.disallow_extra_capabilities !== "boolean") {
      return {
        ok: false,
        status: 400,
        error: "invalid_request",
        description: "disallow_extra_capabilities must be a boolean",
      };
    }
    const disallowCheck = parseOptionalBooleanFlag(
      overrides.disallow_extra_capabilities,
      "disallow_extra_capabilities",
    );
    if (!disallowCheck.ok) {
      return { ok: false, status: 400, error: "invalid_request", description: disallowCheck.error };
    }
    if (disallowCheck.provided) {
      disallowExtra = disallowCheck.value;
    }
  }

  let autoPools = record.auto_pools;
  if (overrides.auto_pools !== undefined && overrides.auto_pools !== null) {
    if (!options?.allowStringLists && !Array.isArray(overrides.auto_pools)) {
      return {
        ok: false,
        status: 400,
        error: "invalid_request",
        description: "auto_pools must be an array of strings",
      };
    }
    const poolCheck = validateHostStringList(overrides.auto_pools, "auto_pools", 16, {
      allowEmptyStringClear: options?.allowStringLists && record.auto_pools !== undefined,
    });
    if (!poolCheck.ok) {
      return { ok: false, status: 400, error: "invalid_request", description: poolCheck.error };
    }
    if (poolCheck.provided) {
      autoPools = poolCheck.value;
    }
  }

  return {
    ok: true,
    value: {
      scope: effectiveScope,
      token_ttl_s: effectiveTtl,
      hostOverrides: {
        ...(expectedCapabilities !== undefined ? { expected_capabilities: expectedCapabilities } : {}),
        ...(disallowExtra !== undefined ? { disallow_extra_capabilities: disallowExtra } : {}),
        ...(autoPools !== undefined ? { auto_pools: autoPools } : {}),
      },
    },
  };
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

  if (decision !== "approve") {
    await env.OAUTH_KV.delete(`dev_user:${normalizedUserCode}`);
    record.status = "denied";
    record.denied_at = now;
    await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: DEVICE_CODE_TTL_S });
    return authorizeErrorPage(200, `Enrollment request ${record.user_code} for seat "${record.seat}" was denied.`);
  }

  const readFormStr = (key: string): string | undefined => {
    const val = form.get(key);
    return typeof val === "string" ? val : undefined;
  };
  const overridesResult = validateAndApplyApprovalOverrides(
    record,
    {
      scope: readFormStr("scope"),
      ttl_seconds: readFormStr("ttl_seconds"),
      expected_capabilities: readFormStr("expected_capabilities"),
      disallow_extra_capabilities: readFormStr("disallow_extra_capabilities"),
      auto_pools: readFormStr("auto_pools"),
    },
    { allowStringLists: true },
  );
  if (!overridesResult.ok) {
    return authorizeErrorPage(400, `${overridesResult.error}: ${overridesResult.description}`);
  }

  // User code is single-decision once validated.
  await env.OAUTH_KV.delete(`dev_user:${normalizedUserCode}`);

  record.scope = overridesResult.value.scope;
  record.token_ttl_s = overridesResult.value.token_ttl_s;
  if (overridesResult.value.hostOverrides.expected_capabilities !== undefined) {
    record.expected_capabilities = overridesResult.value.hostOverrides.expected_capabilities;
  }
  if (overridesResult.value.hostOverrides.disallow_extra_capabilities !== undefined) {
    record.disallow_extra_capabilities = overridesResult.value.hostOverrides.disallow_extra_capabilities;
  }
  if (overridesResult.value.hostOverrides.auto_pools !== undefined) {
    record.auto_pools = overridesResult.value.hostOverrides.auto_pools;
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
    ...pickHostEnrollmentMetadata(record),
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
<html lang="en"><head><meta charset="utf-8"><title>Developing MCP — approved</title></head>
<body style="font-family: system-ui, sans-serif; max-width: 34rem; margin: 3rem auto; padding: 0 1rem;">
<h1>Developing MCP</h1>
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

export async function lookupDeviceCodeRecord(
  userCode: string,
  env: OAuthEnv,
): Promise<{ ok: true; record: Omit<DeviceRecord, "approved_by"> } | { ok: false; status: number; error: string }> {
  const normalized = normalizeUserCode(userCode);
  if (!normalized) return { ok: false, status: 400, error: "invalid_user_code" };
  const deviceHash = await env.OAUTH_KV.get(`dev_user:${normalized}`);
  if (!deviceHash) return { ok: false, status: 404, error: "not_found" };
  const record = await env.OAUTH_KV.get<DeviceRecord>(`dev_code:${deviceHash}`, "json");
  if (!record) return { ok: false, status: 404, error: "not_found" };
  const now = Math.floor(Date.now() / 1000);
  if (record.status === "pending" && record.expires_at <= now) {
    return { ok: false, status: 410, error: "expired" };
  }
  const { approved_by: _ignored, ...safe } = record;
  return { ok: true, record: safe };
}

export interface ApproveDeviceCodeInput {
  user_code: string;
  approved_by: string;
  ttl_seconds?: number;
  scope?: string;
  expected_capabilities?: string[];
  disallow_extra_capabilities?: boolean;
  auto_pools?: string[];
}

export async function approveDeviceCodeRecord(
  input: ApproveDeviceCodeInput,
  env: OAuthEnv,
): Promise<
  { ok: true; user_code: string; agent_id: string; status: "approved" } | { ok: false; status: number; error: string }
> {
  const normalized = normalizeUserCode(input.user_code);
  if (!normalized) return { ok: false, status: 400, error: "invalid_user_code" };
  const deviceHash = await env.OAUTH_KV.get(`dev_user:${normalized}`);
  if (!deviceHash) return { ok: false, status: 404, error: "not_found" };
  const deviceKey = `dev_code:${deviceHash}`;
  const record = await env.OAUTH_KV.get<DeviceRecord>(deviceKey, "json");
  if (!record) return { ok: false, status: 404, error: "not_found" };
  const now = Math.floor(Date.now() / 1000);
  if (record.status !== "pending") return { ok: false, status: 409, error: `already_${record.status}` };
  if (record.expires_at <= now) return { ok: false, status: 410, error: "expired" };

  const overridesResult = validateAndApplyApprovalOverrides(
    record,
    {
      scope: input.scope,
      ttl_seconds: input.ttl_seconds,
      expected_capabilities: input.expected_capabilities,
      disallow_extra_capabilities: input.disallow_extra_capabilities,
      auto_pools: input.auto_pools,
    },
    { allowStringLists: false },
  );
  if (!overridesResult.ok) {
    return { ok: false, status: overridesResult.status, error: overridesResult.error };
  }

  record.scope = overridesResult.value.scope;
  record.token_ttl_s = overridesResult.value.token_ttl_s;
  if (overridesResult.value.hostOverrides.expected_capabilities !== undefined) {
    record.expected_capabilities = overridesResult.value.hostOverrides.expected_capabilities;
  }
  if (overridesResult.value.hostOverrides.disallow_extra_capabilities !== undefined) {
    record.disallow_extra_capabilities = overridesResult.value.hostOverrides.disallow_extra_capabilities;
  }
  if (overridesResult.value.hostOverrides.auto_pools !== undefined) {
    record.auto_pools = overridesResult.value.hostOverrides.auto_pools;
  }

  const minted = await mintTokenFamily(env, {
    client_id: record.client_id,
    seat: record.seat,
    agent_id: record.agent_id,
    resource: record.resource,
    scope: record.scope,
    repos: record.repos,
    installations: record.installations,
    capabilities: record.capabilities,
    token_ttl_s: record.token_ttl_s,
    enrollment_method: "hosted-approval",
    launchpad_owner_grant: hasLaunchpadGrantPair(record.scope, record.capabilities) ? true : undefined,
    id_owner_grant: hasIdGrantPair(record.scope, record.capabilities) ? true : undefined,
    ...pickHostEnrollmentMetadata(record),
  });

  await writeEnrollmentAudit(env, {
    agent_id: minted.agent_id,
    family_id: minted.family_id,
    client_id: record.client_id,
    seat: record.seat,
    method: "hosted-approval",
    authorized_by: input.approved_by,
    authorized_at: now,
    resource: record.resource,
    scope: record.scope,
    repos: record.repos,
    installations: record.installations,
    capabilities: record.capabilities,
    token_ttl_s: minted.token_ttl_s,
  });

  await env.OAUTH_KV.put(`dev_pickup:${deviceHash}`, JSON.stringify(minted.payload), {
    expirationTtl: DEVICE_PICKUP_TTL_S,
  });
  record.status = "approved";
  record.approved_at = now;
  record.approved_by = input.approved_by;
  record.pickup_expires_at = now + DEVICE_PICKUP_TTL_S;
  record.minted_agent_id = minted.agent_id;
  record.minted_family_id = minted.family_id;
  await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: REVOCATION_TTL_S });
  return { ok: true, user_code: record.user_code, agent_id: minted.agent_id, status: "approved" };
}

export async function denyDeviceCodeRecord(
  userCode: string,
  env: OAuthEnv,
): Promise<{ ok: true; user_code: string; status: "denied" } | { ok: false; status: number; error: string }> {
  const normalized = normalizeUserCode(userCode);
  if (!normalized) return { ok: false, status: 400, error: "invalid_user_code" };
  const deviceHash = await env.OAUTH_KV.get(`dev_user:${normalized}`);
  if (!deviceHash) return { ok: false, status: 404, error: "not_found" };
  const deviceKey = `dev_code:${deviceHash}`;
  const record = await env.OAUTH_KV.get<DeviceRecord>(deviceKey, "json");
  if (!record) return { ok: false, status: 404, error: "not_found" };
  if (record.status !== "pending") return { ok: false, status: 409, error: `already_${record.status}` };
  record.status = "denied";
  record.denied_at = Math.floor(Date.now() / 1000);
  await env.OAUTH_KV.put(deviceKey, JSON.stringify(record), { expirationTtl: REVOCATION_TTL_S });
  return { ok: true, user_code: record.user_code, status: "denied" };
}
