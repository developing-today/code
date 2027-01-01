// Tests for MCPX Unified AuthZ adapter and shared canonical contract integration.
// Oracles:
//   - ALL_CANONICAL_SCOPES matches MCPX_CANONICAL_SCOPES verbatim (exact 29 scopes).
//   - isValidCanonicalScopeOrTenant accepts the 29 canonical scopes and concrete
//     `tenant:<id>` scopes, rejecting `..`, whitespace, wildcards, and `tenant:*`
//     by default (allowing `tenant:*` only when explicitly opted in for owner/admin).
//   - evaluateMcpxAuthz enforces `expiresAt` fail-closed before delegating to evaluateAuthz.
//   - Single evaluator matrix enforces scopes, cross-tenant denial, wildcard rejection
//     (`*`, `fleet:*`, `tenant:*` on agent/single-tenant), and explicit vs legacy
//     `capabilitiesMode` semantics on `capabilities: []`.
//   - oidc-exchange.ts emits canonical `"git.replica"` (matching UPSTREAM_REGISTRY),
//     never `"git_replica"`.
//   - git-http.ts rejects phantom `"fleet:*"` / `"*"` scopes and denies empty
//     `capabilities: []` on `git-receive-pack`.
//   - managed-mcp.ts never copies untrusted `args["repo"]` into synthetic TokenRecord.repos.
//   - oauth.ts validateScopes accepts concrete `tenant:<id>` scopes and rejects
//     malformed `tenant:` strings and wildcards.

import { describe, expect, it } from "vitest";
import { MCPX_CANONICAL_SCOPES } from "../../../hosted-primitives/src/authz";
import {
  ALL_CANONICAL_SCOPES,
  UPSTREAM_REGISTRY,
  isValidCanonicalScopeOrTenant,
} from "../src/upstream-registry";
import {
  evaluateMcpxAuthz,
  extractTenantFromArgs,
  principalFromManagedGrant,
  principalFromTokenRecord,
} from "../src/authz-adapter";
import { authorizeFleetToolCall } from "../src/fleet-mcp";
import { handleGitHttpRequest, type GitHttpEnv } from "../src/git-http";
import { handleOidcExchange } from "../src/oidc-exchange";
import { sha256Hex, validateScopes, type TokenRecord } from "../src/oauth";
import { dispatchOAuthAdapterCall, type Env } from "../src/index";
import { LAUNCHPAD_TOOL_DEFINITIONS, LAUNCHPAD_TOOL_REQUIRED_SCOPES } from "../src/launchpad-mcp";
import { ID_TOOL_DEFINITIONS, ID_TOOL_REQUIRED_SCOPES } from "../src/id-mcp";
import { ATLAS_TOOL_DEFINITIONS, ATLAS_TOOL_REQUIRED_SCOPES } from "../src/atlas-mcp";
import { GIT_REPLICA_TOOL_DEFINITIONS, GIT_REPLICA_TOOL_REQUIRED_SCOPES } from "../src/git-replica-mcp";

function makeToken(overrides: Partial<TokenRecord> = {}): TokenRecord {
  const now = Math.floor(Date.now() / 1000);
  return {
    client_id: "client-1",
    agent_id: "agent-1",
    seat: "seat-1",
    resource: "https://mcpx.security.cab/mcp",
    scope: "fleet:read tenant:alpha",
    repos: ["developing-today/code"],
    installations: [],
    capabilities: ["fleet.repo.branches.list"],
    family_id: "fam-1",
    issued_at: now - 60,
    expires_at: now + 3600,
    ...overrides,
  };
}

function makeMockKv(initial: Record<string, string> = {}) {
  const store = new Map<string, string>(Object.entries(initial));
  return {
    store,
    get: async (key: string, type?: string) => {
      const v = store.get(key);
      if (v === undefined) return null;
      return type === "json" ? JSON.parse(v) : v;
    },
    put: async (key: string, value: string) => {
      store.set(key, value);
    },
    delete: async (key: string) => {
      store.delete(key);
    },
  };
}

describe("MCPX unified AuthZ adapter (authz-adapter.ts)", () => {
  it("oracle: ALL_CANONICAL_SCOPES has exact 43-scope parity with MCPX_CANONICAL_SCOPES", () => {
    expect(ALL_CANONICAL_SCOPES.length).toBe(43);
    expect([...ALL_CANONICAL_SCOPES]).toEqual([...MCPX_CANONICAL_SCOPES]);
    expect(ALL_CANONICAL_SCOPES).toBe(MCPX_CANONICAL_SCOPES);
  });

  it("oracle: isValidCanonicalScopeOrTenant accepts canonical + concrete tenant:<id> and rejects wildcards/traversal/whitespace", () => {
    for (const s of MCPX_CANONICAL_SCOPES) {
      expect(isValidCanonicalScopeOrTenant(s)).toBe(true);
    }
    expect(isValidCanonicalScopeOrTenant("tenant:alpha")).toBe(true);
    expect(isValidCanonicalScopeOrTenant("tenant:0123456789abcdef0123456789abcdef")).toBe(true);
    expect(isValidCanonicalScopeOrTenant("tenant:team_a.1-prod")).toBe(true);

    // Rejected by default (non-owner / single-tenant)
    expect(isValidCanonicalScopeOrTenant("tenant:*")).toBe(false);
    expect(isValidCanonicalScopeOrTenant("tenant:*", { allowWildcardTenant: true })).toBe(true);

    // Always rejected
    for (const bad of [
      "",
      "*",
      "fleet:*",
      "tenant:",
      "tenant:..",
      "tenant:a..b",
      "tenant:../etc",
      "tenant:foo bar",
      "tenant:foo*",
      "tenant:a:b",
      "pm:nonexistent",
      "mcpx ",
    ]) {
      expect(isValidCanonicalScopeOrTenant(bad)).toBe(false);
      expect(isValidCanonicalScopeOrTenant(bad, { allowWildcardTenant: true })).toBe(false);
    }
  });

  it("oracle: oauth validateScopes allows concrete tenant:<id> scopes and rejects malformed tenant:/wildcards", () => {
    const ok = validateScopes("fleet:read tenant:alpha");
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      expect(ok.scopes).toEqual(["fleet:read", "tenant:alpha"]);
    }
    expect(validateScopes("fleet:read tenant:*").ok).toBe(false);
    expect(validateScopes("fleet:read tenant:").ok).toBe(false);
    expect(validateScopes("fleet:read tenant:../x").ok).toBe(false);
    expect(validateScopes("*").ok).toBe(false);
    expect(validateScopes("fleet:*").ok).toBe(false);
  });

  it("oracle: evaluateMcpxAuthz enforces expiresAt fail-closed", () => {
    const now = 1_700_000_000;
    const valid = principalFromTokenRecord(makeToken({ expires_at: now + 10 }));
    expect(
      evaluateMcpxAuthz(valid, { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" }, now).allowed,
    ).toBe(true);

    const exactBoundary = principalFromTokenRecord(makeToken({ expires_at: now }));
    expect(
      evaluateMcpxAuthz(
        exactBoundary,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" },
        now,
      ),
    ).toEqual({ allowed: false, reason: "token_expired" });

    const expired = principalFromTokenRecord(makeToken({ expires_at: now - 1 }));
    expect(
      evaluateMcpxAuthz(expired, { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" }, now),
    ).toEqual({ allowed: false, reason: "token_expired" });

    const nanExpiry = principalFromTokenRecord(makeToken({ expires_at: Number.NaN }));
    expect(
      evaluateMcpxAuthz(nanExpiry, { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" }, now),
    ).toEqual({ allowed: false, reason: "token_expired" });
  });

  it("oracle: evaluator matrix enforces tenant isolation, wildcard rejection, and capabilitiesMode semantics", () => {
    const now = Math.floor(Date.now() / 1000);

    // Cross-tenant denied (fail-closed)
    const tenantAlpha = principalFromTokenRecord(makeToken({ scope: "fleet:read tenant:alpha", expires_at: now + 60 }));
    expect(
      evaluateMcpxAuthz(
        tenantAlpha,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list", tenant: "alpha" },
        now,
      ).allowed,
    ).toBe(true);
    expect(
      evaluateMcpxAuthz(
        tenantAlpha,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list", tenant: "beta" },
        now,
      ),
    ).toEqual({ allowed: false, reason: "tenant_denied:beta" });

    // Missing tenant scope denies tenant-bound action fail-closed
    const noTenant = principalFromTokenRecord(makeToken({ scope: "fleet:read", expires_at: now + 60 }));
    expect(
      evaluateMcpxAuthz(
        noTenant,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list", tenant: "alpha" },
        now,
      ),
    ).toEqual({ allowed: false, reason: "tenant_denied:alpha" });

    // Phantom wildcard scopes never bypass exact scope check
    const phantomWildcard = principalFromTokenRecord(makeToken({ scope: "fleet:* * tenant:alpha", expires_at: now + 60 }));
    expect(
      evaluateMcpxAuthz(
        phantomWildcard,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" },
        now,
      ),
    ).toEqual({ allowed: false, reason: "missing_scope:fleet:read" });

    // Empty capabilities: denied in explicit mode, allowed in legacy scope-implies-tools mode
    const emptyExplicit = principalFromTokenRecord(
      makeToken({ scope: "fleet:read", capabilities: [], expires_at: now + 60 }),
      { capabilitiesMode: "explicit" },
    );
    expect(
      evaluateMcpxAuthz(
        emptyExplicit,
        { requiredScope: "fleet:read", capability: "fleet.repo.branches.list" },
        now,
      ),
    ).toEqual({ allowed: false, reason: "missing_capability:empty" });

    const emptyLegacy = principalFromTokenRecord(
      makeToken({ scope: "cf:read", capabilities: [], expires_at: now + 60 }),
      { capabilitiesMode: "scope-implies-tools" },
    );
    expect(
      evaluateMcpxAuthz(emptyLegacy, { requiredScope: "cf:read", capability: "cf.zones.list" }, now).allowed,
    ).toBe(true);

    // Malformed tenant arg never silently dropped
    expect(extractTenantFromArgs({ tenant: "  " })).toBe("");
    expect(extractTenantFromArgs({ tenant: 123 })).toBe("");
    expect(extractTenantFromArgs({ tenant: "alpha" })).toBe("alpha");
    expect(extractTenantFromArgs({})).toBeUndefined();
  });

  it("oracle: authorizeFleetToolCall enforces tenant isolation and rejects empty capabilities", () => {
    const emptyCapToken = makeToken({ scope: "fleet:read", capabilities: [] });
    expect(authorizeFleetToolCall(emptyCapToken, "fleet.repo.branches.list", { repo: "developing-today/code" })).toMatchObject({
      ok: false,
      status: 403,
      error: "forbidden_capability",
    });

    const tenantToken = makeToken({ scope: "fleet:read tenant:alpha", capabilities: ["fleet.repo.branches.list"] });
    expect(
      authorizeFleetToolCall(tenantToken, "fleet.repo.branches.list", {
        repo: "developing-today/code",
        tenant: "alpha",
      }).ok,
    ).toBe(true);
    expect(
      authorizeFleetToolCall(tenantToken, "fleet.repo.branches.list", {
        repo: "developing-today/code",
        tenant: "beta",
      }),
    ).toMatchObject({
      ok: false,
      status: 403,
      error: "forbidden_capability",
    });
  });

  it("oracle: principalFromManagedGrant never fabricates repos from untrusted args", () => {
    const principal = principalFromManagedGrant({
      clientId: "pm-client-1",
      tool: "fleet.pr.create",
      requiredScope: "fleet:pr:write",
    });
    expect(principal.repos).toEqual([]);
    expect(principal.capabilitiesMode).toBe("explicit");
    expect(principal.capabilities).toEqual(["fleet.pr.create"]);
  });

  it("oracle: oidc-exchange.ts emits canonical git.replica namespace matching UPSTREAM_REGISTRY", async () => {
    const registered = UPSTREAM_REGISTRY.find((entry) => entry.namespace === "git.replica");
    expect(registered).toBeDefined();

    const kv = makeMockKv();
    const env: any = {
      OAUTH_KV: kv,
      ACCESS_AUD: "aud",
      ACCESS_TEAM_DOMAIN: "t.cloudflareaccess.com",
      FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
      FLEET_HOSTED_SERVICE_TOKEN: "svc-token-for-test",
      FLEET_HOSTED: {
        fetch: async () =>
          new Response(
            JSON.stringify({
              ok: true,
              repository: "developing-today/code",
              run_id: "42",
              scopes: ["git:replica:read"],
              tools: ["git.replica.refs.list"],
              repos: ["developing-today/code"],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          ),
      },
    };
    const res = await handleOidcExchange(
      new Request("https://mcpx.security.cab/oidc/exchange", {
        method: "POST",
        headers: { authorization: "Bearer fake.jwt.sig" },
      }),
      env,
    );
    expect(res.status).toBe(200);
    const body = (await res.json()) as { access_token: string };
    const hash = await sha256Hex(body.access_token);
    const stored = JSON.parse(kv.store.get(`at:${hash}`)!) as TokenRecord;
    expect(stored.namespace_grants).toEqual(["git.replica"]);
    expect(stored.namespace_grants).not.toContain("git_replica");
  });

  it("oracle: git-http.ts rejects phantom fleet:* / * scopes and denies empty capabilities on git-receive-pack", async () => {
    const rawWildcardToken = "tok_wildcard_test_1234";
    const rawEmptyCapToken = "tok_emptycap_test_1234";
    const rawValidToken = "tok_valid_test_123456";
    const wildcardHash = await sha256Hex(rawWildcardToken);
    const emptyCapHash = await sha256Hex(rawEmptyCapToken);
    const validHash = await sha256Hex(rawValidToken);

    const kv = makeMockKv({
      [`at:${wildcardHash}`]: JSON.stringify(
        makeToken({ scope: "fleet:* *", capabilities: ["fleet.repo.git.push"] }),
      ),
      [`at:${emptyCapHash}`]: JSON.stringify(
        makeToken({ scope: "fleet:pr:write", capabilities: [] }),
      ),
      [`at:${validHash}`]: JSON.stringify(
        makeToken({ scope: "fleet:pr:write tenant:alpha", capabilities: ["fleet.repo.git.push"] }),
      ),
    });

    const env = {
      OAUTH_KV: kv,
      ACCESS_AUD: "aud",
      ACCESS_TEAM_DOMAIN: "t.cloudflareaccess.com",
      FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
      FLEET_HOSTED_SERVICE_TOKEN: "svc-secret-git-http",
      FLEET_HOSTED: {
        fetch: async () =>
          new Response("0000", {
            status: 200,
            headers: { "content-type": "application/x-git-receive-pack-advertisement" },
          }),
      },
    } as unknown as GitHttpEnv;

    const wildcardRes = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack", {
        headers: { authorization: `Bearer ${rawWildcardToken}` },
      }),
      env,
    );
    expect(wildcardRes.status).toBe(403);

    const emptyCapRes = await handleGitHttpRequest(
      new Request("https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack", {
        headers: { authorization: `Bearer ${rawEmptyCapToken}` },
      }),
      env,
    );
    expect(emptyCapRes.status).toBe(403);

    // Cross-tenant query fails closed with 403
    const crossTenantRes = await handleGitHttpRequest(
      new Request(
        "https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack&tenant=beta",
        { headers: { authorization: `Bearer ${rawValidToken}` } },
      ),
      env,
    );
    expect(crossTenantRes.status).toBe(403);

    // Matching tenant + exact scope + explicit capability succeeds
    const validRes = await handleGitHttpRequest(
      new Request(
        "https://mcpx.security.cab/git/developing-today/code.git/info/refs?service=git-receive-pack&tenant=alpha",
        { headers: { authorization: `Bearer ${rawValidToken}` } },
      ),
      env,
    );
    expect(validRes.status).toBe(200);
  });

  it("oracle: dispatchOAuthAdapterCall does not inject repo/ref/workflow/actor into strict-schema adapters while preserving frozen ctx.oidcClaims", async () => {
    const oidcClaims = {
      iss: "https://token.actions.githubusercontent.com",
      repository: "developing-today/code",
      ref: "refs/heads/feat/oidc",
      head_ref: "feat/oidc",
      workflow: "CI",
      actor: "github-actions[bot]",
      run_id: "9001",
      custom_claim: "preserved",
    };
    const oidcToken = makeToken({
      client_id: "gha-oidc:developing-today/code",
      scope: "launchpad:catalog:read launchpad:read id:nav:read id:read atlas:read atlas:admin git:replica:read",
      capabilities: [],
      enrollment_method: "gha-oidc",
      oidc_issuer: "https://token.actions.githubusercontent.com",
      oidc_claims: oidcClaims,
    });
    const env = {} as Env;
    const scrub = (s: string) => s;
    const atlasTool =
      ATLAS_TOOL_DEFINITIONS.find((d) => Object.keys((d.inputSchema["properties"] as object) ?? {}).length === 0)
        ?.name ?? ATLAS_TOOL_DEFINITIONS[0]!.name;

    const strictCases = [
      {
        ns: "launchpad",
        tool: LAUNCHPAD_TOOL_DEFINITIONS[0]!.name,
        requiredScopes: LAUNCHPAD_TOOL_REQUIRED_SCOPES,
        defs: LAUNCHPAD_TOOL_DEFINITIONS,
        scope: LAUNCHPAD_TOOL_REQUIRED_SCOPES[LAUNCHPAD_TOOL_DEFINITIONS[0]!.name]!,
      },
      {
        ns: "id",
        tool: ID_TOOL_DEFINITIONS[0]!.name,
        requiredScopes: ID_TOOL_REQUIRED_SCOPES,
        defs: ID_TOOL_DEFINITIONS,
        scope: ID_TOOL_REQUIRED_SCOPES[ID_TOOL_DEFINITIONS[0]!.name]!,
      },
      {
        ns: "atlas",
        tool: atlasTool,
        requiredScopes: ATLAS_TOOL_REQUIRED_SCOPES,
        defs: ATLAS_TOOL_DEFINITIONS,
        scope: ATLAS_TOOL_REQUIRED_SCOPES[atlasTool]!,
      },
    ];

    for (const c of strictCases) {
      let seenArgs: Record<string, unknown> | undefined;
      let seenClaims: Record<string, unknown> | undefined;
      const outcome = await dispatchOAuthAdapterCall(
        { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: c.tool, arguments: {} } },
        c.tool,
        c.requiredScopes,
        async (_name, args, _env, ctx) => {
          seenArgs = args;
          seenClaims = ctx.oidcClaims;
          return { ok: true, data: { ok: true } };
        },
        env,
        new Set([c.scope]),
        [],
        oidcToken.client_id,
        true,
        scrub,
        c.ns,
        oidcToken,
        c.defs,
      );
      expect(outcome.status, `${c.ns}:${c.tool}`).toBe(200);
      expect(seenArgs).toEqual({});
      expect(seenClaims?.["run_id"]).toBe("9001");
      expect(seenClaims?.["custom_claim"]).toBe("preserved");
      expect(Object.isFrozen(seenClaims)).toBe(true);
    }

    // Adapter tool that declares `repo` in inputSchema.properties DOES receive `repo` defaulted (and NOT ref/workflow/actor)
    let replicaArgs: Record<string, unknown> | undefined;
    let replicaClaims: Record<string, unknown> | undefined;
    const replicaOutcome = await dispatchOAuthAdapterCall(
      { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "git.replica.status", arguments: {} } },
      "git.replica.status",
      GIT_REPLICA_TOOL_REQUIRED_SCOPES,
      async (_name, args, _env, ctx) => {
        replicaArgs = args;
        replicaClaims = ctx.oidcClaims;
        return { ok: true, data: { ok: true } };
      },
      env,
      new Set(["git:replica:read"]),
      [],
      oidcToken.client_id,
      true,
      scrub,
      "git.replica",
      oidcToken,
      GIT_REPLICA_TOOL_DEFINITIONS,
    );
    expect(replicaOutcome.status).toBe(200);
    expect(replicaArgs).toEqual({ repo: "developing-today/code" });
    expect(replicaClaims?.["run_id"]).toBe("9001");
    expect(Object.isFrozen(replicaClaims)).toBe(true);
  });
});

