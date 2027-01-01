/**
 * Operator-console agent-login management (Drew, 2026-12-31: the
 * PM APK/console manages all kinds of MCPX clients). Oracle: an
 * owner/orchestrator session with operator management composed
 * can mint for any active tenant (recorded under that tenant's
 * owner), list logins across tenants without digests, revoke any
 * of them, and read lifecycle audit — while the default
 * composition keeps own-binding-only rules, and the exchange
 * stays an honest 503 until a signer is configured.
 */
import { describe, expect, test } from "bun:test";
import { InMemoryAgentCredentialStore } from "../src/agent-credential-store.ts";
import { D1AgentCredentialStore } from "../src/agent-credential-d1.ts";
import {
  issueAgentCredential,
  listAgentCredentials,
  revokeAgentCredential,
  type AgentCredentialAuditEvent,
  type AgentCredentialDeps,
} from "../src/agent-credentials.ts";
import { createSurfaceCHandler } from "../src/surface-c-api.ts";
import { renderAgentCredentialsPage } from "../src/agent-credentials-ui.ts";
import { renderMcpxClientPage } from "../src/mcpx-client-ui.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

const OWNER: ResolvedPrincipal = {
  accountId: "operator-account",
  bindingId: "operator-binding",
  roles: ["owner"],
  providerSub: "operator-sub",
  tokenId: "operator-session",
};
const TENANTS: Record<string, { accountId: string; bindingId: string }> = {
  "tenant-a": { accountId: "account-a", bindingId: "tenant-a" },
  "tenant-b": { accountId: "account-b", bindingId: "tenant-b" },
};

function deps(audits: AgentCredentialAuditEvent[], operator = true): AgentCredentialDeps {
  let n = 0;
  return {
    store: new InMemoryAgentCredentialStore(),
    now: () => 1_800_000_000,
    generateJti: () => `cred-${++n}`,
    generateSecret: () => `secret-${n}`,
    auditLifecycle: async (event) => {
      audits.push(event);
    },
    ...(operator
      ? { operatorManagement: { resolveTenant: async (tenantId: string) => TENANTS[tenantId] ?? null } }
      : {}),
  };
}

describe("operator agent-login management", () => {
  test("owner mints across tenants, lists all without digests, revokes any", async () => {
    const audits: AgentCredentialAuditEvent[] = [];
    const d = deps(audits);
    const a = await issueAgentCredential(OWNER, { tenantId: "tenant-a", audience: "mcpx" }, d);
    const b = await issueAgentCredential(OWNER, { tenantId: "tenant-b", audience: "mcpx" }, d);
    expect(a.ok && a.credential.accountId).toBe("account-a");
    expect(b.ok && b.credential.bindingId).toBe("tenant-b");

    const listed = await listAgentCredentials(OWNER, d);
    expect(listed.ok).toBe(true);
    if (!listed.ok) throw new Error("list denied");
    expect(listed.credentials.map((c) => c.tenantId).sort()).toEqual(["tenant-a", "tenant-b"]);
    expect(listed.credentials.every((c) => c.status === "active")).toBe(true);
    expect(JSON.stringify(listed)).not.toContain("secretDigest");
    expect(JSON.stringify(listed)).not.toContain("secret-");

    const revoked = await revokeAgentCredential(OWNER, "cred-1", d);
    expect(revoked).toEqual({ ok: true });
    const after = await listAgentCredentials(OWNER, d);
    if (!after.ok) throw new Error("list denied");
    expect(after.credentials.find((c) => c.jti === "cred-1")?.status).toBe("revoked");
    expect(audits.map((e) => `${e.kind}:${e.tenantId}:${e.actorTokenId}`)).toEqual([
      "issued:tenant-a:operator-session",
      "issued:tenant-b:operator-session",
      "revoked:tenant-a:operator-session",
    ]);
  });

  test("unknown tenant and non-owner sessions are denied; default stays own-binding", async () => {
    const d = deps([]);
    expect(await issueAgentCredential(OWNER, { tenantId: "nope", audience: "mcpx" }, d)).toEqual({
      ok: false,
      reason: "invalid_tenant",
    });
    const agent: ResolvedPrincipal = { ...OWNER, roles: ["agent"] };
    expect(await listAgentCredentials(agent, d)).toEqual({ ok: false, reason: "not_minting_role" });

    const plain = deps([], false);
    expect(await issueAgentCredential(OWNER, { tenantId: "tenant-a", audience: "mcpx" }, plain)).toEqual({
      ok: false,
      reason: "invalid_tenant",
    });
    const own = await issueAgentCredential(OWNER, { tenantId: "operator-binding", audience: "mcpx" }, plain);
    expect(own.ok).toBe(true);
    const listed = await listAgentCredentials(OWNER, plain);
    if (!listed.ok) throw new Error("list denied");
    expect(listed.credentials).toHaveLength(1);
  });

  test("surface API: list + audit work while exchange is unconfigured; cross-origin denied", async () => {
    const audits: AgentCredentialAuditEvent[] = [];
    const d = deps(audits);
    const handler = createSurfaceCHandler({
      store: d.store,
      resolveOwnerSession: async () => OWNER,
      frontDoor: {
        issuer: "",
        audience: "",
        jwks: { keys: [] },
        resolveAccountId: async () => null,
        loadRoles: async () => [],
        audit: async () => {},
      },
      mintAccessToken: async () => {
        throw new Error("no signer");
      },
      auditLifecycle: d.auditLifecycle,
      operatorManagement: d.operatorManagement,
      listAudit: async () => audits,
      exchangeConfigured: false,
      now: d.now,
      generateJti: d.generateJti,
      generateSecret: d.generateSecret,
    });
    const base = "https://pm.example.test";
    const minted = await handler(
      new Request(`${base}/api/agent-credentials`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: base },
        body: JSON.stringify({ tenantId: "tenant-b", audience: "mcpx" }),
      }),
    );
    expect(minted.status).toBe(201);
    const listed = await handler(new Request(`${base}/api/agent-credentials`));
    expect(listed.status).toBe(200);
    const listedBody = (await listed.json()) as { credentials: { tenantId: string }[] };
    expect(listedBody.credentials.map((c) => c.tenantId)).toEqual(["tenant-b"]);
    const audit = await handler(new Request(`${base}/api/agent-credentials/audit`));
    expect(audit.status).toBe(200);
    const exchange = await handler(
      new Request(`${base}/oauth/token`, { method: "POST", body: "grant_type=client_credentials" }),
    );
    expect(exchange.status).toBe(503);
    const crossOrigin = await handler(
      new Request(`${base}/api/agent-credentials`, {
        method: "POST",
        headers: { "content-type": "application/json", origin: "https://evil.example" },
        body: JSON.stringify({ tenantId: "tenant-b", audience: "mcpx" }),
      }),
    );
    expect(crossOrigin.status).toBe(403);
  });
});

/** Minimal D1 double interpreting only the statements the store issues. */
class FakeD1 {
  credentials: Record<string, unknown>[] = [];
  audit: Record<string, unknown>[] = [];
  prepare(sql: string) {
    const db = this;
    let values: unknown[] = [];
    const statement = {
      bind(...bound: unknown[]) {
        values = bound;
        return statement;
      },
      async run() {
        if (sql.startsWith("INSERT INTO agent_credential_audit")) {
          db.audit.push({
            kind: values[0],
            jti: values[1],
            actor_token_id: values[2],
            account_id: values[3],
            binding_id: values[4],
            tenant_id: values[5],
            at: values[6],
          });
        } else if (sql.startsWith("INSERT INTO agent_credential")) {
          const [jti, account_id, binding_id, tenant_id, audience, issued_at, expires_at, revoked_at, secret_digest] =
            values;
          db.credentials.push({
            jti,
            account_id,
            binding_id,
            tenant_id,
            audience,
            role: "agent",
            issued_at,
            expires_at,
            revoked_at,
            secret_digest,
          });
        } else if (sql.startsWith("UPDATE agent_credential")) {
          const row = db.credentials.find((r) => r.jti === values[1]);
          if (row && row.revoked_at === null) row.revoked_at = values[0];
        }
        return { success: true };
      },
      async all<T>() {
        let results: unknown[] = [];
        if (sql.includes("FROM binding JOIN account")) {
          const tenant = TENANTS[String(values[0])];
          results = tenant ? [{ account_id: tenant.accountId, binding_id: tenant.bindingId }] : [];
        } else if (sql.includes("FROM agent_credential_audit")) {
          results = [...db.audit].reverse();
        } else if (sql.includes("WHERE jti = ?")) {
          results = db.credentials.filter((r) => r.jti === values[0]);
        } else if (sql.includes("FROM agent_credential")) {
          results = [...db.credentials].sort((x, y) => Number(y.issued_at) - Number(x.issued_at));
        }
        return { success: true, results: results as T[] };
      },
    };
    return statement;
  }
}

describe("D1 agent-credential store", () => {
  test("round-trips put/list/revoke/audit and resolves tenants", async () => {
    const store = new D1AgentCredentialStore(new FakeD1() as never);
    const audits: AgentCredentialAuditEvent[] = [];
    const d: AgentCredentialDeps = {
      store,
      now: () => 1_800_000_000,
      generateJti: () => "d1-cred-1",
      generateSecret: () => "d1-secret",
      auditLifecycle: (event) => store.auditLifecycle(event),
      operatorManagement: store.operatorManagement(),
    };
    const issued = await issueAgentCredential(OWNER, { tenantId: "tenant-a", audience: "mcpx" }, d);
    expect(issued.ok).toBe(true);
    expect((await store.list()).map((r) => r.tenantId)).toEqual(["tenant-a"]);
    expect(await revokeAgentCredential(OWNER, "d1-cred-1", d)).toEqual({ ok: true });
    const events = await store.listAudit();
    expect(events.map((e) => e.kind)).toEqual(["revoked", "issued"]);
    expect(events[0]?.actorTokenId).toBe("operator-session");
    expect(audits).toHaveLength(0);
  });
});

describe("management UI copy", () => {
  test("agent logins page lists existing logins and activity in plain words", () => {
    const html = renderAgentCredentialsPage();
    expect(html).toContain("Existing logins");
    expect(html).toContain("across all tenants");
    expect(html).toContain('fetch("/api/agent-credentials")');
    expect(html).toContain('fetch("/api/agent-credentials/audit")');
    expect(html).not.toContain("orchestrator");
  });

  test("MCPX clients page manages every kind in one place", async () => {
    const principal: ResolvedPrincipal = { ...OWNER, issuer: "https://accounts.google.com" };
    const response = renderMcpxClientPage(
      new Request("https://pm.security.cab/settings/mcpx-clients"),
      principal,
      { canManage: () => true },
      "https://pm.security.cab",
    );
    expect(response.status).toBe(200);
    const html = await response.text();
    expect(html).toContain("Every kind of MCPX client in one place");
    expect(html).toContain("Agent logins");
    expect(html).toContain("Private clients");
    expect(html).toContain("One-time code to connect a new agent");
    expect(html).toContain('id="agent-form"');
    expect(html).toContain('id="agent-logins"');
    expect(html).not.toContain("Surface C");
    const script = /<script nonce="[a-f0-9]+">([\s\S]*?)<\/script>/.exec(html);
    expect(script).not.toBeNull();
    expect(() => new Function(script![1] as string)).not.toThrow();
  });
});
