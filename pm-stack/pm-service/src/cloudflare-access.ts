/**
 * Strict, zero-dependency WebCrypto RS256 verifier for Cloudflare Access JWTs.
 *
 * Never trusts ambient identity headers (e.g. cf-access-authenticated-user-email).
 * Extracts the raw signed JWT from `cf-access-jwt-assertion` (falling back to the
 * `CF_Authorization` cookie), verifies RS256 signature against the team domain JWKS,
 * checks issuer, audience, exp/nbf/iat with 60s skew, email_verified (undefined or true), and
 * explicit lowercase owner email allowlist, then resolves the pinned owner principal
 * against live D1 tenancy tables. Fails closed (returns null) on any error.
 */
import { derivePrincipalScopes, type ResolvedPrincipal } from "./front-door.ts";
import { createD1LivePrincipalResolver } from "./tenancy-principal.ts";
import type { BrowserTenantPin } from "./tenant-routing.ts";
import type { D1DatabaseLike } from "./tenant-store/d1.ts";

const GOOGLE_ISSUER = "https://accounts.google.com";
const JWKS_CACHE_MS = 5 * 60 * 1000;
const JWKS_REFRESH_COOLDOWN_MS = 30_000;
const JWKS_TIMEOUT_MS = 5_000;
const CLOCK_SKEW_MS = 60 * 1000;
const TEAM_DOMAIN_RE = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)*\.cloudflareaccess\.com$/;

interface AccessJwk {
  kid?: unknown;
  kty?: unknown;
  n?: unknown;
  e?: unknown;
  alg?: unknown;
  use?: unknown;
}

interface CachedJwks {
  until: number;
  keys: AccessJwk[];
}

const jwksCache = new Map<string, CachedJwks>();
const jwksLastForcedRefreshMs = new Map<string, number>();

export interface CloudflareAccessEnvironment {
  ACCESS_TEAM_DOMAIN?: string;
  ACCESS_AUD?: string;
  ACCESS_OWNER_EMAILS?: string;
  PM_MCPX_OWNER_ACCOUNT?: string;
  PM_MCPX_OWNER_BINDING?: string;
  PM_MCPX_OWNER_SUB?: string;
  PM_OAUTH_ISSUER?: string;
  TENANCY_DB?: D1DatabaseLike;
}

export interface CloudflareAccessOptions {
  fetchImpl?: typeof fetch;
  nowMs?: () => number;
  tenantPin?: BrowserTenantPin;
}

function base64urlDecode(input: string): Uint8Array | null {
  if (!input || !/^[A-Za-z0-9_-]+$/.test(input)) return null;
  try {
    const binary = atob(input.replace(/-/g, "+").replace(/_/g, "/"));
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
  } catch {
    return null;
  }
}

function decodeJsonPart(input: string): Record<string, unknown> | null {
  const bytes = base64urlDecode(input);
  if (bytes === null) return null;
  try {
    const parsed: unknown = JSON.parse(new TextDecoder().decode(bytes));
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) return null;
    return parsed as Record<string, unknown>;
  } catch {
    return null;
  }
}

function parseTeamDomain(raw: string | undefined): string | null {
  if (typeof raw !== "string") return null;
  const normalized = raw.trim().toLowerCase();
  if (!normalized || !TEAM_DOMAIN_RE.test(normalized)) return null;
  return normalized;
}

function parseOwnerEmails(raw: string | undefined): Set<string> | null {
  if (typeof raw !== "string") return null;
  const emails = raw
    .split(",")
    .map((entry) => entry.trim().toLowerCase())
    .filter((entry) => entry.length > 0);
  if (emails.length === 0) return null;
  return new Set(emails);
}

function extractAccessToken(req: Request): string | null {
  const headerToken = req.headers.get("cf-access-jwt-assertion")?.trim();
  if (headerToken) return headerToken;
  const cookieHeader = req.headers.get("cookie");
  if (!cookieHeader) return null;
  for (const part of cookieHeader.split(";")) {
    const eq = part.indexOf("=");
    if (eq > 0 && part.slice(0, eq).trim() === "CF_Authorization") {
      const value = part.slice(eq + 1).trim();
      if (value) return value;
    }
  }
  return null;
}

function audienceMatches(aud: unknown, expected: string): boolean {
  if (typeof aud === "string") return aud === expected;
  if (Array.isArray(aud)) return aud.some((entry) => typeof entry === "string" && entry === expected);
  return false;
}

function findRsaKey(keys: AccessJwk[], kid: string): AccessJwk | undefined {
  return keys.find(
    (k) =>
      k.kid === kid &&
      k.kty === "RSA" &&
      typeof k.n === "string" &&
      typeof k.e === "string" &&
      (k.use === undefined || k.use === "sig") &&
      (k.alg === undefined || k.alg === "RS256"),
  );
}

async function fetchAccessJwks(
  jwksUrl: string,
  fetchImpl: typeof fetch,
  nowMs: number,
  forceRefresh: boolean,
): Promise<{ keys: AccessJwk[]; fromCache: boolean }> {
  const cached = jwksCache.get(jwksUrl);
  if (!forceRefresh) {
    if (cached && cached.until > nowMs) return { keys: cached.keys, fromCache: true };
  } else if (cached) {
    const lastForced = jwksLastForcedRefreshMs.get(jwksUrl);
    if (lastForced !== undefined && nowMs >= lastForced && nowMs - lastForced < JWKS_REFRESH_COOLDOWN_MS) {
      return { keys: cached.keys, fromCache: true };
    }
    jwksLastForcedRefreshMs.set(jwksUrl, nowMs);
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), JWKS_TIMEOUT_MS);
  try {
    const response = await fetchImpl(jwksUrl, {
      method: "GET",
      headers: { accept: "application/json" },
      cache: "no-store",
      signal: controller.signal,
    });
    if (!response.ok) throw new Error("access JWKS unavailable");
    const body: unknown = await response.json();
    if (
      typeof body !== "object" ||
      body === null ||
      Array.isArray(body) ||
      !Array.isArray((body as Record<string, unknown>).keys)
    ) {
      throw new Error("access JWKS malformed");
    }
    const keys = (body as { keys: unknown[] }).keys.filter(
      (entry): entry is AccessJwk => typeof entry === "object" && entry !== null && !Array.isArray(entry),
    );
    if (keys.length === 0) throw new Error("access JWKS empty");
    jwksCache.set(jwksUrl, { until: nowMs + JWKS_CACHE_MS, keys });
    return { keys, fromCache: false };
  } finally {
    clearTimeout(timer);
  }
}

export async function authenticateCloudflareAccess(
  req: Request,
  env: CloudflareAccessEnvironment,
  options: CloudflareAccessOptions = {},
): Promise<ResolvedPrincipal | null> {
  try {
    const teamDomain = parseTeamDomain(env.ACCESS_TEAM_DOMAIN);
    const expectedAud = typeof env.ACCESS_AUD === "string" ? env.ACCESS_AUD.trim() : "";
    const ownerEmails = parseOwnerEmails(env.ACCESS_OWNER_EMAILS);
    const ownerAccount = env.PM_MCPX_OWNER_ACCOUNT?.trim() ?? "";
    const ownerBinding = env.PM_MCPX_OWNER_BINDING?.trim() ?? "";
    const ownerSub = env.PM_MCPX_OWNER_SUB?.trim() ?? "";
    const issuer = env.PM_OAUTH_ISSUER;
    const tenancyDb = env.TENANCY_DB;
    const tenantPin = options.tenantPin;

    if (!teamDomain || !expectedAud || !ownerEmails || !tenancyDb || !tenantPin) {
      return null;
    }

    const hasExplicitMcpxOwner = Boolean(ownerAccount || ownerBinding || ownerSub);
    if (hasExplicitMcpxOwner) {
      if (
        !ownerAccount ||
        !ownerBinding ||
        !ownerSub ||
        issuer !== GOOGLE_ISSUER ||
        tenantPin.bindingId !== ownerBinding
      ) {
        return null;
      }
    }

    const token = extractAccessToken(req);
    if (!token) return null;

    const parts = token.split(".");
    if (parts.length !== 3) return null;
    const [encodedHeader, encodedPayload, encodedSignature] = parts as [string, string, string];

    const header = decodeJsonPart(encodedHeader);
    const claims = decodeJsonPart(encodedPayload);
    const signature = base64urlDecode(encodedSignature);
    if (!header || !claims || !signature) return null;

    if (header.alg !== "RS256") return null;
    if (typeof header.kid !== "string" || header.kid.length === 0) return null;

    const expectedIssuer = `https://${teamDomain}`;
    const jwksUrl = `${expectedIssuer}/cdn-cgi/access/certs`;
    const fetchImpl = options.fetchImpl ?? fetch;
    const nowMs = (options.nowMs ?? Date.now)();

    const firstFetch = await fetchAccessJwks(jwksUrl, fetchImpl, nowMs, false);
    let jwk = findRsaKey(firstFetch.keys, header.kid);
    if (!jwk && firstFetch.fromCache) {
      const refreshed = await fetchAccessJwks(jwksUrl, fetchImpl, nowMs, true);
      jwk = findRsaKey(refreshed.keys, header.kid);
    }
    if (!jwk) return null;

    const key = await crypto.subtle.importKey(
      "jwk",
      { kty: "RSA", n: jwk.n as string, e: jwk.e as string },
      { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
      false,
      ["verify"],
    );
    const signedBytes = new TextEncoder().encode(`${encodedHeader}.${encodedPayload}`);
    const valid = await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, signature, signedBytes);
    if (!valid) return null;

    if (claims.iss !== expectedIssuer) return null;
    if (!audienceMatches(claims.aud, expectedAud)) return null;

    if (typeof claims.exp !== "number" || !Number.isFinite(claims.exp) || claims.exp * 1000 < nowMs - CLOCK_SKEW_MS) {
      return null;
    }
    if (
      claims.nbf !== undefined &&
      (typeof claims.nbf !== "number" || !Number.isFinite(claims.nbf) || claims.nbf * 1000 > nowMs + CLOCK_SKEW_MS)
    ) {
      return null;
    }
    if (
      claims.iat !== undefined &&
      (typeof claims.iat !== "number" || !Number.isFinite(claims.iat) || claims.iat * 1000 > nowMs + CLOCK_SKEW_MS)
    ) {
      return null;
    }

    if (claims.email_verified !== undefined && claims.email_verified !== true) return null;
    if (typeof claims.email !== "string") return null;
    const email = claims.email.trim().toLowerCase();
    if (!email || !ownerEmails.has(email)) return null;

    const tokenId =
      typeof claims.jti === "string" && claims.jti.length > 0
        ? claims.jti
        : typeof claims.sub === "string" && claims.sub.length > 0
          ? claims.sub
          : "cf-access";

    if (hasExplicitMcpxOwner) {
      const resolver = createD1LivePrincipalResolver(tenancyDb, "google");
      const resolvedAccountId = await resolver.resolveAccountId(ownerSub);
      if (resolvedAccountId !== ownerAccount) return null;

      const roles = await resolver.loadRoles(ownerAccount, ownerBinding);
      if (roles.length === 0) return null;

      const cfSub = typeof claims.sub === "string" && claims.sub.length > 0 ? claims.sub : email;
      return {
        accountId: ownerAccount,
        bindingId: ownerBinding,
        roles,
        scopes: derivePrincipalScopes(roles, ownerBinding),
        providerSub: cfSub,
        linkedGoogleSub: ownerSub,
        tokenId,
        issuer: expectedIssuer,
        authMethod: "cf-access",
      };
    }

    // Fallback when PM_MCPX_OWNER_* / Google link are not configured:
    // resolve the pinned binding's active account and require a live "owner" role.
    const bindingRow = await tenancyDb
      .prepare(
        `SELECT binding.account_id AS account_id
         FROM binding
         JOIN account ON account.account_id = binding.account_id
         WHERE binding.binding_id = ?
           AND binding.status = 'active'
           AND account.state = 'active'
         LIMIT 1`,
      )
      .bind(tenantPin.bindingId)
      .all<{ account_id: string }>();
    if (bindingRow.success !== true || !Array.isArray(bindingRow.results)) return null;
    const accountId = bindingRow.results[0]?.account_id;
    if (typeof accountId !== "string" || accountId.length === 0) return null;

    const roles = await createD1LivePrincipalResolver(tenancyDb, "cf-access").loadRoles(accountId, tenantPin.bindingId);
    if (!roles.includes("owner")) return null;

    const providerSub = typeof claims.sub === "string" && claims.sub.length > 0 ? claims.sub : email;
    return {
      accountId,
      bindingId: tenantPin.bindingId,
      roles,
      scopes: derivePrincipalScopes(roles, tenantPin.bindingId),
      providerSub,
      tokenId,
      issuer: expectedIssuer,
      authMethod: "cf-access",
    };
  } catch {
    return null;
  }
}

export function clearCloudflareAccessJwksCache(): void {
  jwksCache.clear();
  jwksLastForcedRefreshMs.clear();
}
