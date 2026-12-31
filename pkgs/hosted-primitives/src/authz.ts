// Canonical authorization contract shared across MCPX, PM, Fleet hosted-worker,
// and ID hosted/capability boundaries.
//
// Design constraints:
// - Single self-contained module with ZERO relative imports so it compiles and
//   runs cleanly under `tsc` (with or without `allowImportingTsExtensions`),
//   `vitest`, `bun test`, and `node --experimental-transform-types --test`.
// - Models tenancy uniformly as `tenant:<id>` scopes (and `tenant:*` only for
//   explicit owner/admin cross-tenant grants, never single-tenant agent /
//   Surface C / monotonic ID boundaries).
// - Preserves all 29 existing MCPX canonical scopes verbatim while adding PM
//   and ID world/capability scopes under one `MAX_AUTHZ_SCOPES` ceiling.

export const FLEET_CANONICAL_SCOPES = [
  "fleet:read",
  "fleet:queue",
  "fleet:queue:admin",
  "fleet:test",
  "fleet:issue:write",
  "fleet:pr:write",
  "fleet:pr:merge",
  "fleet:secrets:meta",
  "fleet:secrets:write",
  "fleet:oidc:admin",
  "fleet:bridge",
  "fleet:kv",
  "fleet:decisions",
  "fleet:feed",
  "fleet:github:admin",
  "fleet:dispatch",
  "fleet:orgs",
  "fleet:deploy",
  "fleet:cert",
  "fleet:remote",
] as const;

export type FleetCanonicalScope = (typeof FLEET_CANONICAL_SCOPES)[number];

export const MCPX_CANONICAL_SCOPES = [
  "mcpx",
  // Fleet hosted scopes (20)
  ...FLEET_CANONICAL_SCOPES,
  // Git replica (git.security.cab) read-only scope
  "git:replica:read",
  // Atlas Search MCP + admin scopes
  "atlas:read",
  "atlas:admin",
  // Cloudflare API v4 scopes
  "cf:read",
  "cf:write",
  // Turso Platform + Hrana + d1-gateway scopes
  "turso:read",
  "turso:write",
  // ID Launchpad scopes
  "launchpad:catalog:read",
  "launchpad:read",
  "launchpad:write",
  // ID Graph / Nav scopes
  "id:nav:read",
  "id:read",
  "id:write",
  // PM Read API scope (shared with PM_CANONICAL_SCOPES)
  "pm:read",
  // Multi-host control plane scopes
  "hosts:read",
  "hosts:write",
  "hosts:exec",
  "hosts:admin",
  // Host pool scopes
  "pools:read",
  "pools:write",
  // Coding agent runner scopes
  "agents:read",
  "agents:run",
] as const;

export type McpxCanonicalScope = (typeof MCPX_CANONICAL_SCOPES)[number];

const PM_NON_MCPX_SCOPES = [
  "pm:write",
  "pm:mcpx:admin",
  "pm:agent-credentials:admin",
  "pm:oidc:admin",
] as const;

export const PM_CANONICAL_SCOPES = ["pm:read", ...PM_NON_MCPX_SCOPES] as const;

export type PmCanonicalScope = (typeof PM_CANONICAL_SCOPES)[number];

export const ID_WORLD_CANONICAL_SCOPES = [
  "id:world:join",
  "id:world:chat",
  "id:world:input",
  "id:world:history",
  "id:world:delegate",
  "id:world:builder",
  "id:world:moderator",
] as const;

export type IdWorldCanonicalScope = (typeof ID_WORLD_CANONICAL_SCOPES)[number];

export const ALL_AUTHZ_SCOPES = [
  ...MCPX_CANONICAL_SCOPES,
  ...PM_NON_MCPX_SCOPES,
  ...ID_WORLD_CANONICAL_SCOPES,
] as const;

export type AuthzScope = (typeof ALL_AUTHZ_SCOPES)[number];

export const ALL_AUTHZ_SCOPE_SET: ReadonlySet<string> = new Set<string>(ALL_AUTHZ_SCOPES);

/**
 * Single source of truth for the maximum number of scopes permitted in a policy
 * or token exchange (resolves PM's prior 64-vs-32 mismatch).
 */
export const MAX_AUTHZ_SCOPES = 96;

// ---------------------------------------------------------------------------
// Tenants as Scopes
// ---------------------------------------------------------------------------

export const TENANT_SCOPE_PREFIX = "tenant:";
export const WILDCARD_TENANT_SCOPE = "tenant:*";

/**
 * Covers 32-hex `binding_id` values and safe tenant slugs (1..64 chars).
 * Rejects empty strings, wildcards, whitespace, colons, slashes, and path chars.
 */
export const TENANT_ID_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;

export function isValidTenantId(tenantId: string): boolean {
  if (!TENANT_ID_RE.test(tenantId)) return false;
  if (tenantId.includes("..")) return false;
  return true;
}

export function isWildcardTenantScope(scope: string): boolean {
  return scope === WILDCARD_TENANT_SCOPE;
}

export function isTenantScope(scope: string): boolean {
  if (scope === WILDCARD_TENANT_SCOPE) return true;
  if (!scope.startsWith(TENANT_SCOPE_PREFIX)) return false;
  return isValidTenantId(scope.slice(TENANT_SCOPE_PREFIX.length));
}

export function formatTenantScope(tenantId: string): string {
  if (!isValidTenantId(tenantId)) {
    throw new Error(`Invalid tenant ID: ${JSON.stringify(tenantId)}`);
  }
  return `${TENANT_SCOPE_PREFIX}${tenantId}`;
}

/**
 * Parse a concrete (non-wildcard) `tenant:<id>` scope. Returns `null` for
 * `tenant:*`, non-tenant scopes, and invalid tenant IDs.
 */
export function parseTenantScope(scope: string): string | null {
  if (!scope.startsWith(TENANT_SCOPE_PREFIX) || scope === WILDCARD_TENANT_SCOPE) {
    return null;
  }
  const tenantId = scope.slice(TENANT_SCOPE_PREFIX.length);
  return isValidTenantId(tenantId) ? tenantId : null;
}

export function extractTenants(scopes: Iterable<string>): {
  tenants: string[];
  hasWildcardTenant: boolean;
} {
  const seen = new Set<string>();
  let hasWildcardTenant = false;
  for (const scope of scopes) {
    if (isWildcardTenantScope(scope)) {
      hasWildcardTenant = true;
      continue;
    }
    const tenantId = parseTenantScope(scope);
    if (tenantId !== null) {
      seen.add(tenantId);
    }
  }
  return { tenants: [...seen], hasWildcardTenant };
}

/**
 * Expand a legacy `role_grant.scope` value (`"*"`, bare `<binding_id>`, or
 * already-prefixed `tenant:<id>` / `tenant:*`) into a canonical tenant scope.
 * Returns `null` for invalid values.
 */
export function expandLegacyRoleGrantScope(rawScope: string): string | null {
  if (rawScope === "*" || rawScope === WILDCARD_TENANT_SCOPE) {
    return WILDCARD_TENANT_SCOPE;
  }
  if (rawScope.startsWith(TENANT_SCOPE_PREFIX)) {
    return isTenantScope(rawScope) ? rawScope : null;
  }
  return isValidTenantId(rawScope) ? `${TENANT_SCOPE_PREFIX}${rawScope}` : null;
}

// ---------------------------------------------------------------------------
// Role Expansion & ID Monotonic Bridge
// ---------------------------------------------------------------------------

export type AuthzRole = "owner" | "orchestrator" | "agent" | "read-only";

export function expandRoleScopes(role: AuthzRole, tenantScope?: string): string[] {
  const scopes: string[] = [];
  switch (role) {
    case "owner":
      scopes.push(...PM_CANONICAL_SCOPES);
      break;
    case "orchestrator":
      scopes.push("pm:read", "pm:write", "pm:agent-credentials:admin");
      break;
    case "agent":
      scopes.push("pm:read", "pm:write");
      break;
    case "read-only":
      scopes.push("pm:read");
      break;
  }

  if (tenantScope !== undefined) {
    const normalized = expandLegacyRoleGrantScope(tenantScope);
    if (normalized === null) {
      throw new Error(`Invalid tenant scope for role ${role}: ${JSON.stringify(tenantScope)}`);
    }
    if (role === "agent" && isWildcardTenantScope(normalized)) {
      throw new Error("Role 'agent' cannot be granted wildcard tenant scope 'tenant:*'");
    }
    scopes.push(normalized);
  }

  return scopes;
}

export type IdCredentialScope = "read" | "readwrite" | "ddl";

export function mapIdCredentialScopeToCanonical(scope: IdCredentialScope): readonly string[] {
  switch (scope) {
    case "read":
      return ["id:read"];
    case "readwrite":
    case "ddl":
      return ["id:read", "id:write"];
  }
}

export type WildcardValidationResult =
  | { valid: true }
  | { valid: false; invalidScope: string; reason: string };

/**
 * Enforce the monotonic no-wildcard invariant required at ID capability/grant
 * boundaries (`id-caps`, `id-grants`, `cap_expr`). Rejects `"*"`, `"tenant:*"`,
 * and any scope containing `"*"`.
 */
export function validateNoWildcardsForId(scopes: Iterable<string>): WildcardValidationResult {
  for (const scope of scopes) {
    if (scope === "*" || scope === WILDCARD_TENANT_SCOPE || scope.includes("*")) {
      return {
        valid: false,
        invalidScope: scope,
        reason: `Wildcard scope ${JSON.stringify(scope)} is forbidden at monotonic ID boundaries`,
      };
    }
  }
  return { valid: true };
}

// ---------------------------------------------------------------------------
// Standard GitHub Actions OIDC Claims & Unforgeability
// ---------------------------------------------------------------------------

/**
 * Standard GitHub Actions OIDC JWT claims documented at:
 * https://docs.github.com/en/actions/reference/security/oidc
 * plus `workflow_ref` and `iss`.
 */
export const STANDARD_GITHUB_OIDC_CLAIMS = [
  "jti",
  "sub",
  "aud",
  "iss",
  "ref",
  "sha",
  "repository",
  "repository_owner",
  "repository_owner_id",
  "run_id",
  "run_number",
  "run_attempt",
  "repository_visibility",
  "repository_id",
  "actor_id",
  "actor",
  "workflow",
  "workflow_ref",
  "head_ref",
  "base_ref",
  "event_name",
  "ref_type",
  "environment",
  "job_workflow_ref",
  "runner_environment",
] as const;

export type StandardGithubOidcClaim = (typeof STANDARD_GITHUB_OIDC_CLAIMS)[number];

/**
 * Claim keys that callers may never forge or override inside tool arguments.
 */
export const UNFORGEABLE_OIDC_CLAIM_KEYS: ReadonlySet<string> = new Set<string>([
  ...STANDARD_GITHUB_OIDC_CLAIMS,
  "exp",
  "iat",
  "nbf",
  "workflow_sha",
  "job_workflow_sha",
]);

/**
 * Strictly execution-identity claim keys: if passed directly in tool arguments
 * with a value differing from the verified OIDC claim, fail closed.
 * (`repo`/`repository`, `ref`, `head_ref`, `base_ref` are intentionally excluded
 * so authorized tools can still target other allowed repos/refs.)
 */
const STRICT_IDENTITY_ARG_KEYS: ReadonlySet<string> = new Set<string>([
  "workflow",
  "workflow_ref",
  "job_workflow_ref",
  "run_id",
  "run_number",
  "run_attempt",
  "actor_id",
  "repository_id",
  "repository_owner_id",
  "jti",
  "sub",
  "iss",
  "aud",
]);

export const RESERVED_OIDC_ARG_KEYS = ["oidc_claims", "_oidc", "caller"] as const;

export type OidcClaims = Readonly<Record<string, unknown>>;

export function freezeOidcClaims(raw: Record<string, unknown> | undefined | null): OidcClaims | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return undefined;
  const copy: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(raw)) {
    if (k === "__proto__" || k === "constructor" || k === "prototype") continue;
    copy[k] = v;
  }
  return Object.freeze(copy);
}

export type SanitizeOidcArgsResult =
  | { ok: true; args: Record<string, unknown>; oidcClaims: OidcClaims | undefined; strippedKeys: string[] }
  | { ok: false; error: "forbidden_claim_override"; key: string; message: string };

/**
 * Strips reserved caller-supplied claim containers (`oidc_claims`, `_oidc`, `caller`),
 * rejects spoofed `oidc_claims` / `_oidc` overrides and conflicting unforgeable
 * execution-identity claim arguments, and returns frozen verified claims.
 */
export function sanitizeAndInjectOidcClaims(
  args: Record<string, unknown>,
  verifiedClaims: OidcClaims | undefined | null,
): SanitizeOidcArgsResult {
  const sanitized: Record<string, unknown> = {};
  const strippedKeys: string[] = [];

  for (const [key, value] of Object.entries(args)) {
    if (key === "oidc_claims" || key === "_oidc") {
      return {
        ok: false,
        error: "forbidden_claim_override",
        key,
        message: `caller argument "${key}" may not override verified OIDC claims`,
      };
    }
    if (key === "caller") {
      strippedKeys.push(key);
      continue;
    }
    if (verifiedClaims && STRICT_IDENTITY_ARG_KEYS.has(key) && value !== undefined) {
      const claimVal = verifiedClaims[key];
      if (claimVal !== undefined && String(value) !== String(claimVal)) {
        return {
          ok: false,
          error: "forbidden_claim_override",
          key,
          message: `caller argument "${key}" conflicts with verified OIDC claim`,
        };
      }
    }
    sanitized[key] = value;
  }

  return {
    ok: true,
    args: sanitized,
    oidcClaims: verifiedClaims ? freezeOidcClaims(verifiedClaims) : undefined,
    strippedKeys,
  };
}

export type OidcDefaultableArg =
  | "repo"
  | "ref"
  | "workflow"
  | "actor"
  | "sha"
  | "run_id"
  | "run_attempt";

function readNonEmptyClaimString(claims: OidcClaims, key: string): string | undefined {
  const v = claims[key];
  if (typeof v === "string") {
    const t = v.trim();
    return t.length > 0 ? t : undefined;
  }
  if (typeof v === "number" && Number.isFinite(v)) {
    return String(v);
  }
  return undefined;
}

/**
 * Fill missing/empty caller args from verified OIDC claims without ever
 * overwriting an explicit caller-supplied value or widening grant scope.
 */
export function applyOidcArgDefaults(
  args: Record<string, unknown>,
  verifiedClaims: OidcClaims | undefined | null,
  defaults: readonly OidcDefaultableArg[] = ["repo", "ref", "workflow", "actor"],
): Record<string, unknown> {
  if (!verifiedClaims) return { ...args };
  const out: Record<string, unknown> = { ...args };

  const isMissing = (key: string): boolean => {
    const v = out[key];
    return v === undefined || v === null || (typeof v === "string" && v.trim() === "");
  };

  for (const key of defaults) {
    if (!isMissing(key)) continue;
    let fallback: string | undefined;
    switch (key) {
      case "repo":
        fallback = readNonEmptyClaimString(verifiedClaims, "repository");
        break;
      case "ref":
        fallback =
          readNonEmptyClaimString(verifiedClaims, "head_ref") ??
          readNonEmptyClaimString(verifiedClaims, "ref");
        break;
      case "workflow":
        fallback =
          readNonEmptyClaimString(verifiedClaims, "workflow") ??
          readNonEmptyClaimString(verifiedClaims, "workflow_ref");
        break;
      case "actor":
        fallback = readNonEmptyClaimString(verifiedClaims, "actor");
        break;
      case "sha":
        fallback = readNonEmptyClaimString(verifiedClaims, "sha");
        break;
      case "run_id":
        fallback = readNonEmptyClaimString(verifiedClaims, "run_id");
        break;
      case "run_attempt":
        fallback = readNonEmptyClaimString(verifiedClaims, "run_attempt");
        break;
    }
    if (fallback !== undefined) {
      out[key] = fallback;
    }
  }

  return out;
}

// ---------------------------------------------------------------------------
// Single AuthPrincipal, Extensible Provider Registry & AuthZ Evaluator
// ---------------------------------------------------------------------------

export type AuthMethod =
  | "browser-oauth"
  | "cf-access"
  | "surface-c"
  | "oauth-code"
  | "hosted-approval"
  | "bootstrap"
  | "admin-programmatic"
  | "pm-managed"
  | "gha-oidc"
  | "machine_bearer";

export type AuthProviderKind = "oidc" | "cf-access" | "oauth" | "api-token" | "capability";

export interface AuthProviderDescriptor {
  id: AuthMethod | string;
  kind: AuthProviderKind;
  issuer?: string;
  label?: string;
  distinctFrom?: readonly string[];
}

/**
 * Canonical provider registry. Cloudflare Access (`cf-access`) and Google Sign-In
 * (`browser-oauth`) are explicitly modeled as DISTINCT authentication providers
 * with separate issuers, alongside `gha-oidc` and extensible ID/Launchpad slots.
 */
export const AUTH_PROVIDER_REGISTRY: Readonly<Record<string, AuthProviderDescriptor>> = Object.freeze({
  "cf-access": Object.freeze({
    id: "cf-access",
    kind: "cf-access" as const,
    issuer: "https://<team>.cloudflareaccess.com",
    label: "Cloudflare Access",
    distinctFrom: Object.freeze(["browser-oauth"]),
  }),
  "browser-oauth": Object.freeze({
    id: "browser-oauth",
    kind: "oauth" as const,
    issuer: "https://accounts.google.com",
    label: "Google Sign-In",
    distinctFrom: Object.freeze(["cf-access"]),
  }),
  "gha-oidc": Object.freeze({
    id: "gha-oidc",
    kind: "oidc" as const,
    issuer: "https://token.actions.githubusercontent.com",
    label: "GitHub Actions OIDC",
  }),
  "surface-c": Object.freeze({
    id: "surface-c",
    kind: "api-token" as const,
    label: "PM Surface C Agent Credential",
  }),
  "oauth-code": Object.freeze({
    id: "oauth-code",
    kind: "oauth" as const,
    label: "MCPX OAuth 2.1 Authorization Code + PKCE",
  }),
  "hosted-approval": Object.freeze({
    id: "hosted-approval",
    kind: "oauth" as const,
    label: "MCPX RFC 8628 Device / Hosted Approval",
  }),
  bootstrap: Object.freeze({
    id: "bootstrap",
    kind: "api-token" as const,
    label: "MCPX Bootstrap Token",
  }),
  "admin-programmatic": Object.freeze({
    id: "admin-programmatic",
    kind: "api-token" as const,
    label: "MCPX Programmatic Admin Enrollment",
  }),
  "pm-managed": Object.freeze({
    id: "pm-managed",
    kind: "oauth" as const,
    label: "PM-Managed Client Credentials",
  }),
  machine_bearer: Object.freeze({
    id: "machine_bearer",
    kind: "api-token" as const,
    label: "Legacy Machine Bearer",
  }),
  "id-graph-capability": Object.freeze({
    id: "id-graph-capability",
    kind: "capability" as const,
    label: "ID Graph Capability Grant",
  }),
  "launchpad-oidc": Object.freeze({
    id: "launchpad-oidc",
    kind: "oidc" as const,
    label: "ID Launchpad OIDC",
  }),
});

export function extendAuthProviderRegistry(
  base: Readonly<Record<string, AuthProviderDescriptor>>,
  descriptor: AuthProviderDescriptor,
): Readonly<Record<string, AuthProviderDescriptor>> {
  const id = descriptor.id.trim();
  if (!id) throw new Error("AuthProviderDescriptor.id must be non-empty");
  return Object.freeze({
    ...base,
    [id]: Object.freeze({
      ...descriptor,
      id,
      ...(descriptor.distinctFrom ? { distinctFrom: Object.freeze([...descriptor.distinctFrom]) } : {}),
    }),
  });
}

export function areAuthProvidersDistinct(
  a: string,
  b: string,
  registry: Readonly<Record<string, AuthProviderDescriptor>> = AUTH_PROVIDER_REGISTRY,
): boolean {
  if (a === b) return false;
  const da = registry[a];
  const db = registry[b];
  if (!da || !db) return a !== b;
  if (da.distinctFrom?.includes(b) || db.distinctFrom?.includes(a)) return true;
  if (da.issuer && db.issuer) return da.issuer !== db.issuer;
  return da.kind !== db.kind || da.id !== db.id;
}

export interface AuthPrincipal {
  principalId: string;
  accountId?: string;
  authMethod: AuthMethod;
  ownerVerified: boolean;
  scopes: ReadonlySet<string>;
  tenants: readonly string[];
  hasWildcardTenant: boolean;
  capabilities: readonly string[];
  capabilitiesMode: "explicit" | "scope-implies-tools";
  repos: readonly string[];
  installations: readonly string[];
  idGraphId?: string;
  keyRef?: string;
  tokenId?: string;
  expiresAt?: number;
  issuer?: string;
  authProvider?: string;
  verifiedClaims?: OidcClaims;
}

export interface CreateAuthPrincipalInput {
  principalId: string;
  accountId?: string;
  authMethod: AuthMethod;
  ownerVerified: boolean;
  scopes: Iterable<string>;
  capabilities?: readonly string[];
  capabilitiesMode?: "explicit" | "scope-implies-tools";
  repos?: readonly string[];
  installations?: readonly string[];
  idGraphId?: string;
  keyRef?: string;
  tokenId?: string;
  expiresAt?: number;
  issuer?: string;
  authProvider?: string;
  verifiedClaims?: OidcClaims;
}

export function createAuthPrincipal(input: CreateAuthPrincipalInput): AuthPrincipal {
  const scopeSet = new Set<string>();
  for (const raw of input.scopes) {
    const s = raw.trim();
    if (!s) continue;
    scopeSet.add(s);
  }

  const { tenants, hasWildcardTenant } = extractTenants(scopeSet);

  // Surface C agent credentials are strictly single-tenant and may never hold tenant:*.
  if (input.authMethod === "surface-c" && hasWildcardTenant) {
    throw new Error("Surface C credentials cannot hold wildcard tenant scope 'tenant:*'");
  }

  const verifiedClaims = input.verifiedClaims
    ? freezeOidcClaims(input.verifiedClaims as Record<string, unknown>)
    : undefined;

  return {
    principalId: input.principalId,
    accountId: input.accountId,
    authMethod: input.authMethod,
    ownerVerified: input.ownerVerified,
    scopes: scopeSet,
    tenants,
    hasWildcardTenant,
    capabilities: input.capabilities ? [...input.capabilities] : [],
    capabilitiesMode: input.capabilitiesMode ?? "explicit",
    repos: input.repos ? [...input.repos] : [],
    installations: input.installations ? [...input.installations] : [],
    idGraphId: input.idGraphId,
    keyRef: input.keyRef,
    tokenId: input.tokenId,
    expiresAt: input.expiresAt,
    issuer: input.issuer,
    authProvider: input.authProvider ?? input.authMethod,
    verifiedClaims,
  };
}

export interface AuthzAction {
  requiredScope: string;
  tenant?: string;
  capability?: string;
  repo?: string;
  requireRepoAllowlist?: boolean;
}

export type AuthzDecision = { allowed: true } | { allowed: false; reason: string };

const BRIDGE_FULL_CAPABILITY = "mcpx:bridge:*";
const BRIDGE_DISCOVERY_CAPABILITY = "mcpx:discovery";

/**
 * Returns true when `grant` semantically covers `target` without ever
 * accepting bare `"*"` or `"ns:*"` wildcards.
 */
export function capabilityCovers(grant: string, target: string): boolean {
  if (!grant || !target) return false;
  if (grant === "*" || grant === "ns:*") return false;
  if (target === "*" || target === "ns:*") return false;
  if (grant === target) return true;
  if (grant === BRIDGE_FULL_CAPABILITY) {
    return target.startsWith("ns:") || target === BRIDGE_DISCOVERY_CAPABILITY;
  }
  if (grant === "fleet.*") {
    return target.startsWith("fleet.") && target.length > "fleet.".length;
  }
  if (grant.endsWith(".*") && !grant.includes(":")) {
    const prefix = grant.slice(0, -1); // retains trailing "."
    return target.startsWith(prefix) && target.length > prefix.length;
  }
  return false;
}

export function hasTenantScope(principal: AuthPrincipal, tenantId: string): boolean {
  if (!isValidTenantId(tenantId)) return false;
  return principal.hasWildcardTenant || principal.tenants.includes(tenantId);
}

/**
 * Single authoritative authorization evaluator across all AuthN interfaces.
 *
 * - Exact `requiredScope` match (NO phantom `fleet:*` or `*` bypasses).
 * - Fail-closed tenant isolation when `action.tenant` is set.
 * - Capability matching respecting `capabilitiesMode` (`"explicit"` denies `[]`).
 * - Exact repo allow-list matching when `action.repo` or `requireRepoAllowlist` is set.
 */
export function evaluateAuthz(principal: AuthPrincipal, action: AuthzAction): AuthzDecision {
  // 1. Exact scope requirement (reject empty/wildcard requiredScope and any bypasses).
  if (!action.requiredScope || action.requiredScope === "*" || action.requiredScope === "fleet:*") {
    return { allowed: false, reason: "invalid_required_scope" };
  }
  if (!principal.scopes.has(action.requiredScope)) {
    return { allowed: false, reason: `missing_scope:${action.requiredScope}` };
  }

  // 2. Tenant isolation (fail-closed whenever action.tenant is provided).
  if (action.tenant !== undefined) {
    if (!hasTenantScope(principal, action.tenant)) {
      return { allowed: false, reason: `tenant_denied:${action.tenant}` };
    }
  }

  // 3. Capability check respecting explicit vs legacy scope-implies-tools mode.
  if (action.capability !== undefined) {
    if (principal.capabilitiesMode === "explicit") {
      if (principal.capabilities.length === 0) {
        return { allowed: false, reason: "missing_capability:empty" };
      }
      if (!principal.capabilities.some((grant) => capabilityCovers(grant, action.capability!))) {
        return { allowed: false, reason: `missing_capability:${action.capability}` };
      }
    } else if (
      principal.capabilities.length > 0 &&
      !principal.capabilities.some((grant) => capabilityCovers(grant, action.capability!))
    ) {
      return { allowed: false, reason: `missing_capability:${action.capability}` };
    }
  }

  // 4. Exact repo allow-list matching.
  if (action.requireRepoAllowlist && principal.repos.length === 0) {
    return { allowed: false, reason: "repo_allowlist_required" };
  }
  if (action.repo !== undefined) {
    if (!action.repo || action.repo.includes("*")) {
      return { allowed: false, reason: "invalid_repo" };
    }
    if (principal.repos.length > 0 && !principal.repos.includes(action.repo)) {
      return { allowed: false, reason: `repo_denied:${action.repo}` };
    }
  }

  return { allowed: true };
}

// ---------------------------------------------------------------------------
// Canonical Tool-Pattern -> Scope Derivation
// ---------------------------------------------------------------------------

const FLEET_QUEUE_ADMIN_TOOLS = new Set([
  "fleet.queue.cancel",
  "fleet.queue.revive",
  "fleet.queue.reprioritize",
  "fleet.queue.repair",
  "fleet.queue.lane",
  "fleet.sync.queue_github",
  "fleet.sync.project",
  "fleet.ingestion.sweep",
  "fleet.ingestion.backfill",
]);

const FLEET_PR_WRITE_TOOLS = new Set([
  "fleet.repo.git.push",
  "fleet.repo.commit.create",
  "fleet.repo.commits.push",
  "fleet.repo.patch.apply",
  "fleet.repo.file.put",
  "fleet.pr.create",
  "fleet.pr.update",
  "fleet.pr.comment",
  "fleet.pr.review",
]);

/**
 * Derive canonical MCPX scopes from granted tool names/patterns when a grant omits
 * explicit `scopes`. Covers all 43 canonical MCPX scopes (including all 20 `fleet:*`
 * scopes for `fleet.*` and all 43 for `*`).
 */
export function deriveScopesFromToolPatterns(patterns: readonly string[]): string[] {
  const scopes = new Set<string>();
  for (const raw of patterns) {
    const t = raw.trim();
    if (!t) continue;

    if (t === "*") {
      for (const s of MCPX_CANONICAL_SCOPES) scopes.add(s);
    } else if (t === "fleet.*") {
      for (const s of FLEET_CANONICAL_SCOPES) scopes.add(s);
    } else if (FLEET_PR_WRITE_TOOLS.has(t) || t.startsWith("fleet.repo.branch.")) {
      scopes.add("fleet:pr:write");
    } else if (t === "fleet.pr.merge") {
      scopes.add("fleet:pr:merge");
    } else if (t.startsWith("fleet.issue.")) {
      scopes.add("fleet:issue:write");
    } else if (FLEET_QUEUE_ADMIN_TOOLS.has(t) || t.startsWith("fleet.queue.admin.")) {
      scopes.add("fleet:queue:admin");
    } else if (t.startsWith("fleet.queue.") || t === "fleet.sessions.open" || t === "fleet.sessions.close") {
      scopes.add("fleet:queue");
    } else if (
      t.startsWith("fleet.test.") ||
      t.startsWith("fleet.workflow.") ||
      t.startsWith("fleet.actions.")
    ) {
      scopes.add("fleet:test");
    } else if (
      t === "fleet.secrets.list" ||
      t === "fleet.secrets.exists" ||
      t === "fleet.secrets.sync_status" ||
      t.startsWith("fleet.secrets.meta")
    ) {
      scopes.add("fleet:secrets:meta");
    } else if (t === "fleet.secrets.sync" || t.startsWith("fleet.secrets.")) {
      scopes.add("fleet:secrets:write");
    } else if (t.startsWith("fleet.oidc.grants.")) {
      scopes.add("fleet:oidc:admin");
    } else if (t.startsWith("fleet.bridge.")) {
      scopes.add("fleet:bridge");
    } else if (t.startsWith("fleet.kv.")) {
      scopes.add("fleet:kv");
    } else if (t.startsWith("fleet.decisions.")) {
      scopes.add("fleet:decisions");
    } else if (t.startsWith("fleet.feed.")) {
      scopes.add("fleet:feed");
    } else if (t === "fleet.repo.milestones.create" || t.startsWith("fleet.github.admin.")) {
      scopes.add("fleet:github:admin");
    } else if (t.startsWith("fleet.dispatch.") || t.startsWith("fleet.dispatch_test.")) {
      scopes.add("fleet:dispatch");
    } else if (t.startsWith("fleet.orgs.")) {
      scopes.add("fleet:orgs");
    } else if (t.startsWith("fleet.deploy.")) {
      scopes.add("fleet:deploy");
    } else if (t.startsWith("fleet.cert.")) {
      scopes.add("fleet:cert");
    } else if (t.startsWith("fleet.remote.")) {
      scopes.add("fleet:remote");
    } else if (t.startsWith("fleet.")) {
      scopes.add("fleet:read");
    } else if (t === "host.*") {
      scopes.add("hosts:read");
      scopes.add("hosts:write");
      scopes.add("hosts:exec");
      scopes.add("hosts:admin");
    } else if (t.startsWith("host.")) {
      if (
        t === "host.exec" ||
        t === "host.selftest" ||
        t.startsWith("host.commander.")
      ) {
        scopes.add("hosts:exec");
      } else if (
        t === "host.delete" ||
        t === "host.configure" ||
        t.startsWith("host.transport.")
      ) {
        scopes.add("hosts:admin");
      } else if (
        t === "host.create" ||
        t === "host.update" ||
        t === "host.checkin" ||
        t === "host.sync" ||
        t.startsWith("host.purpose.") ||
        t.startsWith("host.capability.") ||
        t === "host.telemetry.ingest" ||
        t === "host.session.close"
      ) {
        scopes.add("hosts:write");
      } else {
        scopes.add("hosts:read");
      }
    } else if (t === "pool.*") {
      scopes.add("pools:read");
      scopes.add("pools:write");
    } else if (t.startsWith("pool.")) {
      if (t === "pool.list" || t === "pool.get" || t === "pool.select_preview") {
        scopes.add("pools:read");
      } else {
        scopes.add("pools:write");
      }
    } else if (t === "agent.*") {
      scopes.add("agents:read");
      scopes.add("agents:run");
    } else if (t.startsWith("agent.")) {
      if (
        t === "agent.models" ||
        t === "agent.session.list" ||
        t === "agent.session.get" ||
        t === "agent.session.messages"
      ) {
        scopes.add("agents:read");
      } else {
        scopes.add("agents:run");
      }
    } else if (t.startsWith("git.replica.")) {
      scopes.add("git:replica:read");
    } else if (t === "atlas.*") {
      scopes.add("atlas:read");
      scopes.add("atlas:admin");
    } else if (t.startsWith("atlas.")) {
      if (/(admin|reindex|rebuild|write|delete|create|update|put|set)/i.test(t)) {
        scopes.add("atlas:admin");
      } else {
        scopes.add("atlas:read");
      }
    } else if (t === "cf.*") {
      scopes.add("cf:read");
      scopes.add("cf:write");
    } else if (t.startsWith("cf.")) {
      scopes.add("cf:read");
      if (/(create|update|delete|put|set|purge|deploy|write)/i.test(t)) {
        scopes.add("cf:write");
      }
    } else if (t === "turso.*") {
      scopes.add("turso:read");
      scopes.add("turso:write");
    } else if (t.startsWith("turso.")) {
      scopes.add("turso:read");
      if (/(create|update|delete|mint|write|rotate)/i.test(t)) {
        scopes.add("turso:write");
      }
    } else if (t === "launchpad.*") {
      scopes.add("launchpad:catalog:read");
      scopes.add("launchpad:read");
      scopes.add("launchpad:write");
    } else if (t.startsWith("launchpad.catalog.")) {
      scopes.add("launchpad:catalog:read");
    } else if (t.startsWith("launchpad.")) {
      scopes.add("launchpad:read");
      if (/(create|update|delete|put|set|publish|write|upload)/i.test(t)) {
        scopes.add("launchpad:write");
      }
    } else if (t === "id.*") {
      scopes.add("id:nav:read");
      scopes.add("id:read");
      scopes.add("id:write");
    } else if (t === "id.nav" || t.startsWith("id.nav.")) {
      scopes.add("id:nav:read");
    } else if (t.startsWith("id.")) {
      scopes.add("id:read");
      if (/(create|update|delete|put|set|write)/i.test(t)) {
        scopes.add("id:write");
      }
    } else if (t === "pm.*") {
      scopes.add("pm:read");
      scopes.add("pm:write");
    } else if (t.startsWith("pm.")) {
      scopes.add("pm:read");
      if (/(create|update|delete|put|set|write)/i.test(t)) {
        scopes.add("pm:write");
      }
    } else if (t === "mcpx.bridge" || t.startsWith("mcpx.")) {
      scopes.add("mcpx");
    }
  }
  return [...scopes];
}
