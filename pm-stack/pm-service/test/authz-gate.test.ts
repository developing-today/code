/**
 * Unified `evaluateAuthz` non-MCP route enforcement tests for pm-service (P2-3).
 *
 * Oracle: `pkgs/hosted-primitives/src/authz.ts` (`evaluateAuthz`, `PM_CANONICAL_SCOPES`,
 * `expandRoleScopes`, `formatTenantScope`) — every non-MCP pm-service route enforces
 * canonical scope + `tenant:<id>` isolation through `authz-gate.ts` without weakening
 * owner pin checks or breaking existing HTTP status/error contracts.
 */
import { describe, expect, test } from "bun:test";
import { PM_CANONICAL_SCOPES } from "../../../pkgs/hosted-primitives/src/authz.ts";
import { authorizePmRoute, authorizeSurfaceCAgent, toAuthPrincipal } from "../src/authz-gate.ts";
import { derivePrincipalScopes, type ResolvedPrincipal } from "../src/front-door.ts";
import { handleMcpxClientAdmin } from "../src/mcpx-client-admin.ts";
import { renderMcpxClientPage } from "../src/mcpx-client-ui.ts";
import { handleMcpxBootstrapMint } from "../src/mcpx-bootstrap-mint.ts";
import { handleMcpxOidcAdmin, MCPX_OIDC_GRANTS_PATH } from "../src/mcpx-oidc-admin.ts";
import { handleHostsPoolsAdmin, handleEnrollDeviceAdmin, ENROLL_DEVICE_API_PATH } from "../src/hosts-admin.ts";
import { renderHostsPage } from "../src/hosts-ui.ts";
import { renderPoolsPage } from "../src/pools-ui.ts";
import { renderEnrollPage } from "../src/enroll-ui.ts";
import { handleEnrollLinksAdmin, ENROLL_LINKS_API_PATH } from "../src/enroll-links.ts";
import { issueAgentCredential, listAgentCredentials, revokeAgentCredential } from "../src/agent-credentials.ts";
import { InMemoryAgentCredentialStore } from "../src/agent-credential-store.ts";
import { createSurfaceCHandler } from "../src/surface-c-api.ts";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";
import type { BrowserOAuthD1Database } from "../src/browser-oauth-storage.ts";

const ORIGIN = "https://pm.security.cab";
const OWNER: ResolvedPrincipal = {
  accountId: "acc-owner",
  bindingId: "bind-owner",
  roles: ["owner"],
  providerSub: "sub-owner",
  tokenId: "tok-owner",
  issuer: "https://accounts.google.com",
  authMethod: "browser-oauth",
};

describe("authz-gate unified evaluateAuthz contract (P2-3)", () => {
  test("oracle: authorizePmRoute enforces exact PM_CANONICAL_SCOPES per role and tenant isolation", () => {
    const ownerP = OWNER;
    for (const scope of PM_CANONICAL_SCOPES) {
      expect(authorizePmRoute(ownerP, scope, ownerP.bindingId)).toEqual({ allowed: true });
      // Cross-tenant access denied when principal only holds tenant:bind-owner
      const cross = authorizePmRoute(ownerP, scope, "other-tenant");
      expect(cross.allowed).toBe(false);
    }

    const orchP: ResolvedPrincipal = { ...OWNER, roles: ["orchestrator"] };
    expect(authorizePmRoute(orchP, "pm:read").allowed).toBe(true);
    expect(authorizePmRoute(orchP, "pm:write").allowed).toBe(true);
    expect(authorizePmRoute(orchP, "pm:agent-credentials:admin").allowed).toBe(true);
    expect(authorizePmRoute(orchP, "pm:mcpx:admin").allowed).toBe(false);
    expect(authorizePmRoute(orchP, "pm:oidc:admin").allowed).toBe(false);

    const readOnlyP: ResolvedPrincipal = { ...OWNER, roles: ["read-only"] };
    expect(authorizePmRoute(readOnlyP, "pm:read").allowed).toBe(true);
    expect(authorizePmRoute(readOnlyP, "pm:write").allowed).toBe(false);
    expect(authorizePmRoute(readOnlyP, "pm:agent-credentials:admin").allowed).toBe(false);
    expect(authorizePmRoute(readOnlyP, "pm:mcpx:admin").allowed).toBe(false);

    // Empty bindingId or empty roles always fail closed
    expect(authorizePmRoute({ ...OWNER, bindingId: "" }, "pm:read").allowed).toBe(false);
    expect(authorizePmRoute({ ...OWNER, roles: [] }, "pm:read").allowed).toBe(false);
    expect(authorizePmRoute(OWNER, "pm:read", "tenant:*").allowed).toBe(false);
    expect(authorizePmRoute(OWNER, "pm:read", "../bad").allowed).toBe(false);
  });

  test("oracle: explicit narrowed principal.scopes cannot be bypassed by owner role", () => {
    const narrowed: ResolvedPrincipal = {
      ...OWNER,
      scopes: new Set(["pm:read", "tenant:bind-owner"]),
    };
    expect(authorizePmRoute(narrowed, "pm:read").allowed).toBe(true);
    expect(authorizePmRoute(narrowed, "pm:mcpx:admin").allowed).toBe(false);
    expect(authorizePmRoute(narrowed, "pm:oidc:admin").allowed).toBe(false);
    expect(authorizePmRoute(narrowed, "pm:agent-credentials:admin").allowed).toBe(false);

    const authP = toAuthPrincipal({
      ...OWNER,
      authMethod: "cf-access",
      scopes: derivePrincipalScopes(["owner"], OWNER.bindingId),
    });
    expect(authP.authMethod).toBe("cf-access");
    expect(authP.tenants).toEqual(["bind-owner"]);
    expect(authP.scopes.has("pm:mcpx:admin")).toBe(true);
  });

  test("oracle: authorizeSurfaceCAgent rejects wildcard tenant:* and foreign tenants fail-closed", () => {
    const ok = authorizeSurfaceCAgent(
      {
        bindingId: "bind-1",
        accountId: "acc-1",
        tokenId: "jti-1",
        scopes: new Set(["pm:read", "pm:write", "tenant:bind-1"]),
      },
      "pm:read",
      "bind-1",
    );
    expect(ok).toEqual({ allowed: true });

    const foreign = authorizeSurfaceCAgent(
      {
        bindingId: "bind-1",
        accountId: "acc-1",
        tokenId: "jti-1",
        scopes: new Set(["pm:read", "pm:write", "tenant:bind-1"]),
      },
      "pm:read",
      "bind-2",
    );
    expect(foreign.allowed).toBe(false);

    // Surface C principals may NEVER hold tenant:* (createAuthPrincipal throws -> fail closed)
    const wildcard = authorizeSurfaceCAgent(
      {
        bindingId: "bind-1",
        accountId: "acc-1",
        tokenId: "jti-1",
        scopes: new Set(["pm:read", "tenant:*"]),
      },
      "pm:read",
      "bind-1",
    );
    expect(wildcard.allowed).toBe(false);
  });

  test("oracle: every non-MCP admin/UI handler denies an owner principal whose explicit scopes omit the required PM scope", async () => {
    // Even if a permissive stub registry.canManage returns true, evaluateAuthz MUST deny!
    const permissiveRegistry = {
      canManage: () => true,
      create: async () => null,
      list: async () => [],
      audit: async () => [],
      rotate: async () => null,
      renew: async () => null,
      revoke: async () => null,
      replacePolicy: async () => null,
    };
    const readOnlyScopesOwner: ResolvedPrincipal = {
      ...OWNER,
      scopes: new Set(["pm:read", "tenant:bind-owner"]),
    };
    const noOidcScopesOwner: ResolvedPrincipal = {
      ...OWNER,
      scopes: new Set(["pm:read", "pm:mcpx:admin", "tenant:bind-owner"]),
    };

    // /api/mcpx/clients -> 403
    expect(
      (
        await handleMcpxClientAdmin(
          new Request(`${ORIGIN}/api/mcpx/clients`),
          readOnlyScopesOwner,
          permissiveRegistry,
          ORIGIN,
        )
      ).status,
    ).toBe(403);

    // /settings/mcpx-clients -> preserves 404 "Not found" contract!
    const mcpxUi = renderMcpxClientPage(
      new Request(`${ORIGIN}/settings/mcpx-clients`),
      readOnlyScopesOwner,
      permissiveRegistry,
      ORIGIN,
    );
    expect(mcpxUi.status).toBe(404);

    // /api/mcpx/bootstrap/mint -> 403
    expect(
      (
        await handleMcpxBootstrapMint(
          new Request(`${ORIGIN}/api/mcpx/bootstrap/mint`, { method: "POST" }),
          readOnlyScopesOwner,
          permissiveRegistry,
          ORIGIN,
        )
      ).status,
    ).toBe(403);

    // /api/mcpx/oidc/grants requires pm:oidc:admin specifically -> 403 when only pm:mcpx:admin present
    expect(
      (
        await handleMcpxOidcAdmin(
          new Request(`${ORIGIN}${MCPX_OIDC_GRANTS_PATH}`),
          noOidcScopesOwner,
          permissiveRegistry,
          ORIGIN,
          { FLEET_SECRETS_DOOR_TOKEN: "tok" },
        )
      ).status,
    ).toBe(403);

    // /api/hosts, /api/mcpx/enroll/device, /settings/{hosts,pools,enroll}, /api/enroll-links -> 403
    expect(
      (
        await handleHostsPoolsAdmin(
          new Request(`${ORIGIN}/api/hosts`),
          readOnlyScopesOwner,
          permissiveRegistry,
          ORIGIN,
          { FLEET_HOSTS_TOKEN: "tok" },
        )
      ).status,
    ).toBe(403);
    expect(
      (
        await handleEnrollDeviceAdmin(
          new Request(`${ORIGIN}${ENROLL_DEVICE_API_PATH}?user_code=ABCD-EFGH`),
          readOnlyScopesOwner,
          permissiveRegistry,
          ORIGIN,
          {},
        )
      ).status,
    ).toBe(403);
    expect(
      renderHostsPage(new Request(`${ORIGIN}/settings/hosts`), readOnlyScopesOwner, permissiveRegistry, ORIGIN).status,
    ).toBe(403);
    expect(
      renderPoolsPage(new Request(`${ORIGIN}/settings/pools`), readOnlyScopesOwner, permissiveRegistry, ORIGIN).status,
    ).toBe(403);
    expect(
      renderEnrollPage(new Request(`${ORIGIN}/settings/enroll`), readOnlyScopesOwner, permissiveRegistry, ORIGIN)
        .status,
    ).toBe(403);
    const dummyDb = {
      prepare() {
        throw new Error("should not hit DB on authz deny");
      },
    } as unknown as BrowserOAuthD1Database;
    expect(
      (
        await handleEnrollLinksAdmin(
          new Request(`${ORIGIN}${ENROLL_LINKS_API_PATH}`),
          readOnlyScopesOwner,
          permissiveRegistry,
          dummyDb,
          ORIGIN,
        )
      ).status,
    ).toBe(403);

    // Surface C / agent-credentials management requires pm:agent-credentials:admin and preserves not_minting_role
    const store = new InMemoryAgentCredentialStore();
    const credDeps = { store, auditLifecycle: async () => {} };
    expect(
      await issueAgentCredential(readOnlyScopesOwner, { tenantId: OWNER.bindingId, audience: "mcpx" }, credDeps),
    ).toEqual({ ok: false, reason: "not_minting_role" });
    expect(await listAgentCredentials(readOnlyScopesOwner, credDeps)).toEqual({
      ok: false,
      reason: "not_minting_role",
    });
    expect(await revokeAgentCredential(readOnlyScopesOwner, "jti-1", credDeps)).toEqual({
      ok: false,
      reason: "not_minting_role",
    });
    const surfaceC = createSurfaceCHandler({
      store,
      resolveOwnerSession: async () => readOnlyScopesOwner,
      frontDoor: {
        issuer: "",
        audience: "",
        jwks: { keys: [] },
        resolveAccountId: async () => null,
        loadRoles: async () => [],
        audit: async () => {},
      },
      mintAccessToken: async () => "",
      auditLifecycle: async () => {},
      listAudit: async () => [],
    });
    const auditRes = await surfaceC(new Request(`${ORIGIN}/api/agent-credentials/audit`));
    expect(auditRes.status).toBe(403);
    expect(await auditRes.json()).toEqual({ error: "not_minting_role" });

    // worker.ts session gate enforces pm:read via evaluateAuthz -> 403 when pm:read missing
    const noReadPrincipal: ResolvedPrincipal = {
      ...OWNER,
      scopes: new Set(["pm:write", "tenant:bind-owner"]),
    };
    const now = 1_800_000_000_000;
    const workerEnv: PmServiceEnv = {
      BROWSER_OAUTH: {
        now: () => now,
        resolveLivePrincipal: async () => noReadPrincipal,
        sessions: {
          async get(id: string) {
            return id === "sess-ok" ? { id, principal: noReadPrincipal, createdAt: now, lastSeenAt: now } : null;
          },
          async touch() {},
        },
      } as PmServiceEnv["BROWSER_OAUTH"],
    };
    const gatedRes = await handlePmServiceFetch(
      new Request(`${ORIGIN}/agent-credentials`, { headers: { cookie: "__Host-pm_session=sess-ok" } }),
      workerEnv,
    );
    expect(gatedRes.status).toBe(403);
    expect(await gatedRes.json()).toEqual({ error: "forbidden" });
  });
});
