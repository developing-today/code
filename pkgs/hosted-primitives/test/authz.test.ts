import assert from "node:assert/strict";
import test from "node:test";

import {
  ALL_AUTHZ_SCOPES,
  ALL_AUTHZ_SCOPE_SET,
  FLEET_CANONICAL_SCOPES,
  ID_WORLD_CANONICAL_SCOPES,
  MAX_AUTHZ_SCOPES,
  MCPX_CANONICAL_SCOPES,
  PM_CANONICAL_SCOPES,
  capabilityCovers,
  createAuthPrincipal,
  deriveScopesFromToolPatterns,
  evaluateAuthz,
  expandLegacyRoleGrantScope,
  expandRoleScopes,
  extractTenants,
  formatTenantScope,
  hasTenantScope,
  isTenantScope,
  isWildcardTenantScope,
  mapIdCredentialScopeToCanonical,
  parseTenantScope,
  validateNoWildcardsForId,
} from "../src/index.ts";

test("oracle: canonical scope counts, uniqueness, and MAX_AUTHZ_SCOPES single source of truth", () => {
  assert.equal(FLEET_CANONICAL_SCOPES.length, 15);
  assert.equal(MCPX_CANONICAL_SCOPES.length, 29);
  assert.equal(PM_CANONICAL_SCOPES.length, 5);
  assert.equal(ID_WORLD_CANONICAL_SCOPES.length, 7);
  assert.equal(ALL_AUTHZ_SCOPES.length, 29 + 5 + 7);
  assert.equal(ALL_AUTHZ_SCOPE_SET.size, ALL_AUTHZ_SCOPES.length);
  assert.equal(MAX_AUTHZ_SCOPES, 64);

  // Ensure every fleet canonical scope is included verbatim in MCPX_CANONICAL_SCOPES.
  for (const s of FLEET_CANONICAL_SCOPES) {
    assert.equal(MCPX_CANONICAL_SCOPES.includes(s), true, `missing ${s}`);
  }
  // Ensure no phantom wildcards appear in the canonical scope catalog.
  for (const s of ALL_AUTHZ_SCOPES) {
    assert.equal(s.includes("*"), false, `unexpected wildcard in canonical scope: ${s}`);
  }
});

test("oracle: tenant-as-scope parsing, formatting, validation, and legacy role_grant expansion", () => {
  const bindingId = "00000000000000000000000000014969";
  assert.equal(formatTenantScope(bindingId), `tenant:${bindingId}`);
  assert.equal(formatTenantScope("acme-prod_1.0"), "tenant:acme-prod_1.0");
  assert.equal(isTenantScope(`tenant:${bindingId}`), true);
  assert.equal(isTenantScope("tenant:*"), true);
  assert.equal(isWildcardTenantScope("tenant:*"), true);
  assert.equal(isWildcardTenantScope(`tenant:${bindingId}`), false);
  assert.equal(isTenantScope("tenant:.."), false);
  assert.equal(isTenantScope("tenant:a..b"), false);
  assert.equal(isTenantScope("tenant:a/b"), false);
  assert.equal(isTenantScope("tenant:a b"), false);
  assert.equal(isTenantScope("tenant:"), false);
  assert.equal(isTenantScope("fleet:read"), false);

  assert.throws(() => formatTenantScope(".."));
  assert.throws(() => formatTenantScope("*"));
  assert.throws(() => formatTenantScope("foo bar"));

  assert.equal(parseTenantScope(`tenant:${bindingId}`), bindingId);
  assert.equal(parseTenantScope("tenant:*"), null);
  assert.equal(parseTenantScope("tenant:../escape"), null);
  assert.equal(parseTenantScope("pm:read"), null);

  assert.deepEqual(extractTenants([`tenant:${bindingId}`, "pm:read", "tenant:acme", `tenant:${bindingId}`]), {
    tenants: [bindingId, "acme"],
    hasWildcardTenant: false,
  });
  assert.deepEqual(extractTenants(["tenant:*", "tenant:acme"]), {
    tenants: ["acme"],
    hasWildcardTenant: true,
  });

  // Legacy role_grant.scope backwards compatibility
  assert.equal(expandLegacyRoleGrantScope("*"), "tenant:*");
  assert.equal(expandLegacyRoleGrantScope("tenant:*"), "tenant:*");
  assert.equal(expandLegacyRoleGrantScope(bindingId), `tenant:${bindingId}`);
  assert.equal(expandLegacyRoleGrantScope(`tenant:${bindingId}`), `tenant:${bindingId}`);
  assert.equal(expandLegacyRoleGrantScope("bad/tenant"), null);
  assert.equal(expandLegacyRoleGrantScope("tenant:bad..id"), null);
  assert.equal(expandLegacyRoleGrantScope(""), null);
});

test("oracle: expandRoleScopes enforces single-tenant constraint on agent role", () => {
  const bindingId = "0123456789abcdef0123456789abcdef";
  assert.deepEqual(expandRoleScopes("owner", "*"), [
    "pm:read",
    "pm:write",
    "pm:mcpx:admin",
    "pm:agent-credentials:admin",
    "pm:oidc:admin",
    "tenant:*",
  ]);
  assert.deepEqual(expandRoleScopes("orchestrator", bindingId), [
    "pm:read",
    "pm:write",
    "pm:agent-credentials:admin",
    `tenant:${bindingId}`,
  ]);
  assert.deepEqual(expandRoleScopes("agent", bindingId), [
    "pm:read",
    "pm:write",
    `tenant:${bindingId}`,
  ]);
  assert.deepEqual(expandRoleScopes("read-only"), ["pm:read"]);

  // Agent role may NEVER receive wildcard tenant:* directly or via legacy "*"
  assert.throws(() => expandRoleScopes("agent", "*"), /wildcard/);
  assert.throws(() => expandRoleScopes("agent", "tenant:*"), /wildcard/);
  assert.throws(() => expandRoleScopes("owner", "../bad"), /Invalid tenant scope/);
});

test("oracle: ID monotonic bridge maps credential scopes and rejects all wildcards", () => {
  assert.deepEqual(mapIdCredentialScopeToCanonical("read"), ["id:read"]);
  assert.deepEqual(mapIdCredentialScopeToCanonical("readwrite"), ["id:read", "id:write"]);
  assert.deepEqual(mapIdCredentialScopeToCanonical("ddl"), ["id:read", "id:write"]);

  assert.deepEqual(validateNoWildcardsForId(["id:read", "tenant:abc", "id:world:join"]), { valid: true });
  assert.equal(validateNoWildcardsForId(["*"]).valid, false);
  assert.equal(validateNoWildcardsForId(["tenant:*"]).valid, false);
  assert.equal(validateNoWildcardsForId(["fleet:*"]).valid, false);
  assert.equal(validateNoWildcardsForId(["id:read", "mcpx:bridge:*"]).valid, false);
});

test("oracle: createAuthPrincipal rejects tenant:* on surface-c single-tenant credentials", () => {
  assert.throws(
    () =>
      createAuthPrincipal({
        principalId: "agent-1",
        authMethod: "surface-c",
        ownerVerified: false,
        scopes: ["pm:read", "tenant:*"],
      }),
    /Surface C credentials cannot hold wildcard tenant scope/,
  );

  const ok = createAuthPrincipal({
    principalId: "agent-1",
    authMethod: "surface-c",
    ownerVerified: false,
    scopes: ["pm:read", "tenant:t1"],
  });
  assert.deepEqual(ok.tenants, ["t1"]);
  assert.equal(ok.hasWildcardTenant, false);
  assert.equal(hasTenantScope(ok, "t1"), true);
  assert.equal(hasTenantScope(ok, "t2"), false);
  assert.equal(hasTenantScope(ok, "*"), false);
});

test("oracle: capabilityCovers never accepts bare '*' or 'ns:*' wildcards", () => {
  assert.equal(capabilityCovers("*", "fleet.queue.list"), false);
  assert.equal(capabilityCovers("ns:*", "ns:github"), false);
  assert.equal(capabilityCovers("fleet.*", "fleet.queue.list"), true);
  assert.equal(capabilityCovers("fleet.*", "cf.zones.list"), false);
  assert.equal(capabilityCovers("mcpx:bridge:*", "ns:github"), true);
  assert.equal(capabilityCovers("mcpx:bridge:*", "mcpx:discovery"), true);
  assert.equal(capabilityCovers("mcpx:bridge:*", "fleet.queue.list"), false);
  assert.equal(capabilityCovers("cf.*", "cf.zones.list"), true);
  assert.equal(capabilityCovers("fleet.read", "fleet.read"), true);
  assert.equal(capabilityCovers("fleet.read", "fleet.write"), false);
});

test("oracle: evaluateAuthz enforces exact scope, fail-closed tenant, capabilitiesMode, and repo allowlist", () => {
  // No phantom fleet:* or * scope bypasses
  const wildcardScopePrincipal = createAuthPrincipal({
    principalId: "legacy",
    authMethod: "oauth-code",
    ownerVerified: true,
    scopes: ["*", "fleet:*"],
    capabilities: ["fleet.*"],
  });
  assert.deepEqual(evaluateAuthz(wildcardScopePrincipal, { requiredScope: "fleet:read" }), {
    allowed: false,
    reason: "missing_scope:fleet:read",
  });
  assert.deepEqual(evaluateAuthz(wildcardScopePrincipal, { requiredScope: "fleet:*" }), {
    allowed: false,
    reason: "invalid_required_scope",
  });

  // Explicit capabilitiesMode denies []
  const explicitEmpty = createAuthPrincipal({
    principalId: "p-empty",
    authMethod: "oauth-code",
    ownerVerified: true,
    scopes: ["fleet:read", "tenant:t1"],
    capabilities: [],
    capabilitiesMode: "explicit",
  });
  assert.deepEqual(
    evaluateAuthz(explicitEmpty, {
      requiredScope: "fleet:read",
      tenant: "t1",
      capability: "fleet.repo.branches.list",
    }),
    { allowed: false, reason: "missing_capability:empty" },
  );

  // Legacy scope-implies-tools allows [] when scope matches
  const impliedEmpty = createAuthPrincipal({
    principalId: "p-implied",
    authMethod: "oauth-code",
    ownerVerified: true,
    scopes: ["cf:read", "tenant:t1"],
    capabilities: [],
    capabilitiesMode: "scope-implies-tools",
  });
  assert.deepEqual(
    evaluateAuthz(impliedEmpty, {
      requiredScope: "cf:read",
      tenant: "t1",
      capability: "cf.zones.list",
    }),
    { allowed: true },
  );

  // Cross-tenant access fails closed
  assert.deepEqual(
    evaluateAuthz(impliedEmpty, {
      requiredScope: "cf:read",
      tenant: "t2",
      capability: "cf.zones.list",
    }),
    { allowed: false, reason: "tenant_denied:t2" },
  );

  // Repo allow-list matching & requireRepoAllowlist
  const repoScoped = createAuthPrincipal({
    principalId: "p-repo",
    authMethod: "gha-oidc",
    ownerVerified: false,
    scopes: ["fleet:pr:write", "tenant:t1"],
    capabilities: ["fleet.repo.git.push"],
    capabilitiesMode: "explicit",
    repos: ["developing-today/code"],
  });
  assert.deepEqual(
    evaluateAuthz(repoScoped, {
      requiredScope: "fleet:pr:write",
      tenant: "t1",
      capability: "fleet.repo.git.push",
      repo: "developing-today/code",
      requireRepoAllowlist: true,
    }),
    { allowed: true },
  );
  assert.deepEqual(
    evaluateAuthz(repoScoped, {
      requiredScope: "fleet:pr:write",
      tenant: "t1",
      capability: "fleet.repo.git.push",
      repo: "developing-today/other",
      requireRepoAllowlist: true,
    }),
    { allowed: false, reason: "repo_denied:developing-today/other" },
  );
  assert.deepEqual(
    evaluateAuthz(impliedEmpty, {
      requiredScope: "cf:read",
      repo: "developing-today/code",
      requireRepoAllowlist: true,
    }),
    { allowed: false, reason: "repo_allowlist_required" },
  );
});

test("oracle: deriveScopesFromToolPatterns covers all 29 MCPX canonical scopes for '*' and all 15 fleet scopes for 'fleet.*'", () => {
  const all = new Set(deriveScopesFromToolPatterns(["*"]));
  for (const s of MCPX_CANONICAL_SCOPES) {
    assert.equal(all.has(s), true, `missing scope for '*': ${s}`);
  }
  assert.equal(all.size, MCPX_CANONICAL_SCOPES.length);

  const fleetAll = new Set(deriveScopesFromToolPatterns(["fleet.*"]));
  for (const s of FLEET_CANONICAL_SCOPES) {
    assert.equal(fleetAll.has(s), true, `missing scope for 'fleet.*': ${s}`);
  }
  assert.equal(fleetAll.size, FLEET_CANONICAL_SCOPES.length);

  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.queue.cancel"])), new Set(["fleet:queue:admin"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.secrets.list"])), new Set(["fleet:secrets:meta"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.bridge.send"])), new Set(["fleet:bridge"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.kv.pipeline"])), new Set(["fleet:kv"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.decisions.feed"])), new Set(["fleet:decisions"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.feed.get"])), new Set(["fleet:feed"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["fleet.repo.milestones.create"])), new Set(["fleet:github:admin"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["atlas.admin.reindex"])), new Set(["atlas:admin"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["launchpad.catalog.search"])), new Set(["launchpad:catalog:read"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["id.nav"])), new Set(["id:nav:read"]));
  assert.deepEqual(new Set(deriveScopesFromToolPatterns(["mcpx.bridge"])), new Set(["mcpx"]));
});

test("oracle: GitHub OIDC standard claims, unforgeability, and sanitizeAndInjectOidcClaims", async () => {
  const {
    STANDARD_GITHUB_OIDC_CLAIMS,
    UNFORGEABLE_OIDC_CLAIM_KEYS,
    freezeOidcClaims,
    sanitizeAndInjectOidcClaims,
  } = await import("../src/authz.ts");

  const docStandardClaims = [
    "jti",
    "sub",
    "aud",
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
    "head_ref",
    "base_ref",
    "event_name",
    "ref_type",
    "environment",
    "job_workflow_ref",
    "runner_environment",
  ];
  for (const claim of docStandardClaims) {
    assert.equal(STANDARD_GITHUB_OIDC_CLAIMS.includes(claim as never), true, `missing standard claim ${claim}`);
    assert.equal(UNFORGEABLE_OIDC_CLAIM_KEYS.has(claim), true, `missing unforgeable key ${claim}`);
  }
  assert.equal(UNFORGEABLE_OIDC_CLAIM_KEYS.has("workflow_ref"), true);
  assert.equal(UNFORGEABLE_OIDC_CLAIM_KEYS.has("iss"), true);

  const verified = freezeOidcClaims({
    iss: "https://token.actions.githubusercontent.com",
    repository: "developing-today/code",
    workflow: "CI",
    run_id: "12345",
    run_attempt: "2",
    actor: "octocat",
    custom_claim: "preserved",
  });
  assert.equal(Object.isFrozen(verified), true);

  // Rejects spoofed oidc_claims container
  const spoof1 = sanitizeAndInjectOidcClaims({ oidc_claims: { actor: "evil" } }, verified);
  assert.equal(spoof1.ok, false);
  if (!spoof1.ok) assert.equal(spoof1.error, "forbidden_claim_override");

  // Rejects spoofed _oidc container
  const spoof2 = sanitizeAndInjectOidcClaims({ _oidc: { run_id: "999" } }, verified);
  assert.equal(spoof2.ok, false);

  // Rejects conflicting unforgeable execution-identity arg
  const spoof3 = sanitizeAndInjectOidcClaims({ run_id: "99999" }, verified);
  assert.equal(spoof3.ok, false);
  if (!spoof3.ok) assert.equal(spoof3.key, "run_id");

  // Strips caller container silently and injects frozen verified claims
  const ok = sanitizeAndInjectOidcClaims({ caller: { agent_id: "evil" }, limit: 10 }, verified);
  assert.equal(ok.ok, true);
  if (ok.ok) {
    assert.equal("caller" in ok.args, false);
    assert.equal(ok.args.limit, 10);
    assert.deepEqual(ok.strippedKeys, ["caller"]);
    assert.equal(Object.isFrozen(ok.oidcClaims), true);
    assert.equal(ok.oidcClaims?.custom_claim, "preserved");
  }
});

test("oracle: applyOidcArgDefaults fills missing repo/ref/workflow/actor/sha/run_id/run_attempt without overwriting explicit caller args", async () => {
  const { applyOidcArgDefaults } = await import("../src/authz.ts");

  const claims = Object.freeze({
    repository: "developing-today/code",
    ref: "refs/heads/main",
    head_ref: "feat/pr-branch",
    workflow: "Deploy",
    actor: "bot-user",
    sha: "abc123",
    run_id: "777",
    run_attempt: "3",
  });

  const defaulted = applyOidcArgDefaults(
    { repo: "", ref: undefined },
    claims,
    ["repo", "ref", "workflow", "actor", "sha", "run_id", "run_attempt"],
  );
  assert.equal(defaulted.repo, "developing-today/code");
  assert.equal(defaulted.ref, "feat/pr-branch");
  assert.equal(defaulted.workflow, "Deploy");
  assert.equal(defaulted.actor, "bot-user");
  assert.equal(defaulted.sha, "abc123");
  assert.equal(defaulted.run_id, "777");
  assert.equal(defaulted.run_attempt, "3");

  // Never overwrites explicit non-empty caller values
  const preserved = applyOidcArgDefaults(
    { repo: "developing-today/other", ref: "release/v1" },
    claims,
    ["repo", "ref", "workflow"],
  );
  assert.equal(preserved.repo, "developing-today/other");
  assert.equal(preserved.ref, "release/v1");
  assert.equal(preserved.workflow, "Deploy");
});

test("oracle: AUTH_PROVIDER_REGISTRY distinguishes CF Access vs Google Sign-In and extends cleanly for ID graph, Launchpad, and external OIDC without modifying evaluateAuthz", async () => {
  const {
    AUTH_PROVIDER_REGISTRY,
    areAuthProvidersDistinct,
    extendAuthProviderRegistry,
  } = await import("../src/authz.ts");

  assert.equal(AUTH_PROVIDER_REGISTRY["cf-access"].kind, "cf-access");
  assert.equal(AUTH_PROVIDER_REGISTRY["browser-oauth"].kind, "oauth");
  assert.notEqual(
    AUTH_PROVIDER_REGISTRY["cf-access"].issuer,
    AUTH_PROVIDER_REGISTRY["browser-oauth"].issuer,
  );
  assert.equal(areAuthProvidersDistinct("cf-access", "browser-oauth"), true);
  assert.equal(areAuthProvidersDistinct("cf-access", "gha-oidc"), true);
  assert.equal(areAuthProvidersDistinct("browser-oauth", "browser-oauth"), false);

  // Built-in extensible slots for ID graph capabilities and Launchpad OIDC
  assert.equal(AUTH_PROVIDER_REGISTRY["id-graph-capability"].kind, "capability");
  assert.equal(AUTH_PROVIDER_REGISTRY["launchpad-oidc"].kind, "oidc");

  // Arbitrary external OIDC provider plugs in cleanly with zero changes to evaluateAuthz
  const extended = extendAuthProviderRegistry(AUTH_PROVIDER_REGISTRY, {
    id: "corp-okta-oidc",
    kind: "oidc",
    issuer: "https://corp.okta.com/oauth2/default",
    label: "Corp Okta OIDC",
    distinctFrom: ["cf-access", "browser-oauth", "gha-oidc"],
  });
  assert.equal(areAuthProvidersDistinct("corp-okta-oidc", "cf-access", extended), true);
  assert.equal(areAuthProvidersDistinct("corp-okta-oidc", "browser-oauth", extended), true);

  const idPrincipal = createAuthPrincipal({
    principalId: "id-user-1",
    authMethod: "pm-managed",
    authProvider: "id-graph-capability",
    issuer: "id://graph/root",
    ownerVerified: false,
    scopes: [...mapIdCredentialScopeToCanonical("readwrite"), "tenant:t-id"],
    capabilities: ["id.record.write"],
    capabilitiesMode: "explicit",
    verifiedClaims: { id_graph_id: "g-123", custom: true },
  });
  assert.deepEqual(
    evaluateAuthz(idPrincipal, {
      requiredScope: "id:write",
      tenant: "t-id",
      capability: "id.record.write",
    }),
    { allowed: true },
  );
  assert.equal(idPrincipal.authProvider, "id-graph-capability");
  assert.equal(idPrincipal.verifiedClaims?.id_graph_id, "g-123");

  const launchpadPrincipal = createAuthPrincipal({
    principalId: "lp-user-1",
    authMethod: "gha-oidc",
    authProvider: "launchpad-oidc",
    issuer: "https://launchpad.security.cab",
    ownerVerified: false,
    scopes: ["launchpad:catalog:read", "tenant:t-lp"],
    capabilities: ["launchpad.catalog.search"],
    capabilitiesMode: "explicit",
  });
  assert.deepEqual(
    evaluateAuthz(launchpadPrincipal, {
      requiredScope: "launchpad:catalog:read",
      tenant: "t-lp",
      capability: "launchpad.catalog.search",
    }),
    { allowed: true },
  );
  assert.equal(launchpadPrincipal.authProvider, "launchpad-oidc");

  const externalPrincipal = createAuthPrincipal({
    principalId: "okta-user-1",
    authMethod: "gha-oidc",
    authProvider: "corp-okta-oidc",
    issuer: extended["corp-okta-oidc"].issuer,
    ownerVerified: false,
    scopes: ["fleet:read", "tenant:t-ext"],
    capabilities: ["fleet.enrollment.status"],
    capabilitiesMode: "explicit",
  });
  assert.deepEqual(
    evaluateAuthz(externalPrincipal, {
      requiredScope: "fleet:read",
      tenant: "t-ext",
      capability: "fleet.enrollment.status",
    }),
    { allowed: true },
  );
  assert.equal(externalPrincipal.authProvider, "corp-okta-oidc");
});
