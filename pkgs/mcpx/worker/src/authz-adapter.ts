// MCPX adapter over the shared canonical AuthZ contract in
// `pkgs/hosted-primitives/src/authz.ts`.
//
// Responsibilities:
//   - Normalize MCPX AuthN records (`TokenRecord`, PM-managed `authorize` grant,
//     legacy `machine_bearer`) into `AuthPrincipal`.
//   - Enforce `principal.expiresAt` fail-closed before delegating to `evaluateAuthz`.
//   - Keep `capabilitiesMode` explicit (`"explicit"` denies `capabilities: []` on
//     fleet & new tokens; legacy non-fleet tokens opt into `"scope-implies-tools"`).
//   - Never fabricate repo allow-lists from untrusted request arguments.

import {
  createAuthPrincipal,
  evaluateAuthz,
  extractTenants,
  formatTenantScope,
  hasTenantScope,
  isTenantScope,
  isValidTenantId,
  isWildcardTenantScope,
  type AuthMethod,
  type AuthPrincipal,
  type AuthzAction,
  type AuthzDecision,
} from "../../../hosted-primitives/src/authz";
import type { TokenRecord } from "./oauth";

export {
  evaluateAuthz,
  extractTenants,
  hasTenantScope,
  isTenantScope,
  isValidTenantId,
  isWildcardTenantScope,
  type AuthMethod,
  type AuthPrincipal,
  type AuthzAction,
  type AuthzDecision,
};

export interface TokenPrincipalOptions {
  ownerVerified?: boolean;
  capabilitiesMode?: "explicit" | "scope-implies-tools";
  authMethod?: AuthMethod;
}

export interface ManagedGrantLike {
  clientId?: string;
  tool: string;
  scopes?: readonly string[];
  requiredScope?: string;
  capabilities?: readonly string[];
  repos?: readonly string[];
  tenant?: string;
  expiresAt?: number;
}

function splitScopes(raw: string | undefined | null): string[] {
  if (!raw || typeof raw !== "string") return [];
  return raw
    .trim()
    .split(/\s+/)
    .filter((s) => s.length > 0);
}

/**
 * Normalize an OAuth / bootstrap / hosted-approval / admin-programmatic / gha-oidc
 * `TokenRecord` into the canonical `AuthPrincipal`.
 */
export function principalFromTokenRecord(
  token: TokenRecord,
  options: TokenPrincipalOptions = {},
): AuthPrincipal {
  const scopes = splitScopes(token.scope);
  const authMethod: AuthMethod = options.authMethod ?? token.enrollment_method ?? "oauth-code";
  const expiresAt =
    typeof token.expires_at === "number"
      ? token.expires_at
      : typeof token.exp === "number"
        ? token.exp
        : undefined;
  return createAuthPrincipal({
    principalId: token.agent_id || token.client_id || "unknown",
    authMethod,
    ownerVerified: options.ownerVerified ?? true,
    scopes,
    capabilities: Array.isArray(token.capabilities) ? token.capabilities : [],
    capabilitiesMode: options.capabilitiesMode ?? "explicit",
    repos: Array.isArray(token.repos) ? token.repos : [],
    installations: Array.isArray(token.installations) ? token.installations : [],
    tokenId: token.family_id || undefined,
    expiresAt,
    issuer: token.oidc_issuer,
    authProvider: authMethod,
    verifiedClaims: token.oidc_claims,
  });
}

/**
 * Normalize a legacy `machine_bearer` synthetic `TokenRecord` into an `AuthPrincipal`.
 */
export function principalFromMachineBearer(
  token: TokenRecord,
  options: Omit<TokenPrincipalOptions, "authMethod" | "ownerVerified"> = {},
): AuthPrincipal {
  return principalFromTokenRecord(token, {
    ...options,
    authMethod: "machine_bearer",
    ownerVerified: true,
  });
}

/**
 * Normalize a PM-managed (`pmat_`) authority grant result into an `AuthPrincipal`.
 *
 * Security invariant: NEVER copies arbitrary `args["repo"]` into `repos`. Only
 * authoritative `grant.repos` returned by `PM_MANAGED_AUTHORITY` populates the
 * allow-list.
 */
export function principalFromManagedGrant(
  grant: ManagedGrantLike,
  options: { capabilitiesMode?: "explicit" | "scope-implies-tools" } = {},
): AuthPrincipal {
  const clientId =
    typeof grant.clientId === "string" && grant.clientId.trim() ? grant.clientId.trim() : "pm-managed";
  const scopes = new Set<string>();
  if (Array.isArray(grant.scopes) && grant.scopes.length > 0) {
    for (const s of grant.scopes) {
      if (typeof s === "string" && s.trim()) scopes.add(s.trim());
    }
  } else if (typeof grant.requiredScope === "string" && grant.requiredScope.trim()) {
    scopes.add(grant.requiredScope.trim());
  }
  if (typeof grant.tenant === "string" && isValidTenantId(grant.tenant)) {
    scopes.add(formatTenantScope(grant.tenant));
  }
  const capabilities = Array.isArray(grant.capabilities)
    ? grant.capabilities.filter((c): c is string => typeof c === "string" && c.trim().length > 0)
    : grant.tool.trim()
      ? [grant.tool.trim()]
      : [];
  const repos = Array.isArray(grant.repos)
    ? grant.repos.filter((r): r is string => typeof r === "string" && r.trim().length > 0)
    : [];
  return createAuthPrincipal({
    principalId: clientId,
    authMethod: "pm-managed",
    ownerVerified: true,
    scopes,
    capabilities,
    capabilitiesMode: options.capabilitiesMode ?? "explicit",
    repos,
    expiresAt: typeof grant.expiresAt === "number" ? grant.expiresAt : undefined,
  });
}

/**
 * Extract a caller/target `tenant` string from tool arguments without silently
 * dropping malformed values (so `evaluateAuthz` fails closed on invalid IDs).
 */
export function extractTenantFromArgs(args: Record<string, unknown> | undefined): string | undefined {
  if (!args || !Object.hasOwn(args, "tenant")) return undefined;
  const raw = args["tenant"];
  if (raw === undefined) return undefined;
  if (typeof raw !== "string") return "";
  return raw.trim();
}

/**
 * Evaluate an MCPX authorization decision fail-closed:
 *   1. Enforces `principal.expiresAt` (in Unix epoch seconds) when present.
 *   2. Delegates scope, tenant isolation, capability mode, and exact repo checks
 *      to the shared `evaluateAuthz(principal, action)`.
 */
export function evaluateMcpxAuthz(
  principal: AuthPrincipal,
  action: AuthzAction,
  nowSec: number = Math.floor(Date.now() / 1000),
): AuthzDecision {
  if (principal.expiresAt !== undefined) {
    if (!Number.isFinite(principal.expiresAt) || nowSec >= principal.expiresAt) {
      return { allowed: false, reason: "token_expired" };
    }
  }
  return evaluateAuthz(principal, action);
}
