/**
 * Unified authorization gate for all non-MCP pm-service routes (P2-3).
 *
 * Wraps the single canonical `evaluateAuthz` & `createAuthPrincipal` contract in
 * `pkgs/hosted-primitives/src/authz.ts` so every browser OAuth, Cloudflare Access,
 * and Surface C route evaluates canonical PM scopes (`pm:read`, `pm:write`,
 * `pm:mcpx:admin`, `pm:agent-credentials:admin`, `pm:oidc:admin`) and `tenant:<id>`
 * isolation through the same fail-closed evaluator.
 */
import {
  createAuthPrincipal,
  evaluateAuthz,
  isValidTenantId,
  type AuthMethod,
  type AuthPrincipal,
  type AuthzDecision,
  type PmCanonicalScope,
} from "../../../pkgs/hosted-primitives/src/authz.ts";
import { derivePrincipalScopes, type ResolvedPrincipal } from "./front-door.ts";

const KNOWN_AUTH_METHODS: ReadonlySet<string> = new Set<AuthMethod>([
  "browser-oauth",
  "cf-access",
  "surface-c",
  "oauth-code",
  "hosted-approval",
  "bootstrap",
  "admin-programmatic",
  "pm-managed",
  "gha-oidc",
  "machine_bearer",
]);

function normalizeAuthMethod(raw: unknown): AuthMethod {
  if (typeof raw === "string" && KNOWN_AUTH_METHODS.has(raw)) {
    return raw as AuthMethod;
  }
  return "browser-oauth";
}

export function toAuthPrincipal(principal: ResolvedPrincipal): AuthPrincipal {
  const scopes = principal.scopes ?? derivePrincipalScopes(principal.roles, principal.bindingId);
  return createAuthPrincipal({
    principalId: principal.accountId || principal.providerSub,
    accountId: principal.accountId || undefined,
    authMethod: normalizeAuthMethod(principal.authMethod),
    ownerVerified: principal.roles.includes("owner"),
    scopes,
    capabilitiesMode: "scope-implies-tools",
    tokenId: principal.tokenId,
    issuer: principal.issuer,
  });
}

/**
 * Fail-closed route authorization for browser OAuth / Cloudflare Access principals.
 * Requires a non-empty valid `bindingId`, at least one live role, the exact
 * `requiredScope`, and tenant scope coverage for `tenant ?? principal.bindingId`.
 */
export function authorizePmRoute(
  principal: ResolvedPrincipal,
  requiredScope: PmCanonicalScope,
  tenant?: string,
): AuthzDecision {
  if (!principal.bindingId || principal.roles.length === 0) {
    return { allowed: false, reason: "missing_binding_or_roles" };
  }
  const targetTenant = tenant ?? principal.bindingId;
  if (!isValidTenantId(targetTenant)) {
    return { allowed: false, reason: `tenant_denied:${targetTenant}` };
  }
  try {
    return evaluateAuthz(toAuthPrincipal(principal), {
      requiredScope,
      tenant: targetTenant,
    });
  } catch {
    return { allowed: false, reason: "invalid_principal" };
  }
}

/**
 * Fail-closed route authorization for Surface C agent credentials.
 * Uses `authMethod: "surface-c"`, which rejects `tenant:*` and enforces
 * exact single-tenant isolation via `evaluateAuthz`.
 */
export function authorizeSurfaceCAgent(
  principal: {
    bindingId: string;
    accountId: string;
    tokenId: string;
    scopes: ReadonlySet<string>;
  },
  requiredScope: PmCanonicalScope,
  tenant: string,
): AuthzDecision {
  if (!principal.bindingId || !isValidTenantId(principal.bindingId) || !isValidTenantId(tenant)) {
    return { allowed: false, reason: `tenant_denied:${tenant}` };
  }
  try {
    const authPrincipal = createAuthPrincipal({
      principalId: principal.accountId || principal.tokenId,
      accountId: principal.accountId || undefined,
      authMethod: "surface-c",
      ownerVerified: false,
      scopes: principal.scopes,
      capabilitiesMode: "scope-implies-tools",
      tokenId: principal.tokenId,
    });
    return evaluateAuthz(authPrincipal, {
      requiredScope,
      tenant,
    });
  } catch {
    return { allowed: false, reason: "invalid_surface_c_principal" };
  }
}
