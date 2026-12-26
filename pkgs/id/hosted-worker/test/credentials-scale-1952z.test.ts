import assert from "node:assert/strict";
import test from "node:test";
import {
  issueCredential,
  revokeCredential,
  type CredentialSession,
  type CredentialSql,
  type TenantTokenIssuer,
} from "../src/credentials.ts";

interface MockPrereq {
  account_state: string | null;
  binding_account_id: string | null;
  binding_status: string | null;
  tenant_state: string | null;
  tenant_backend: string | null;
  tenant_turso_db_id: string | null;
}

interface StoredCredential {
  credential_id: string;
  tenant_id: string;
  audience: string;
  scope: string;
  issued_at: string;
  expires_at: string;
  revoked_at: string | null;
  jti: string;
}

function createMockSql(prereq: MockPrereq | null, failInsert = false) {
  const credentials = new Map<string, StoredCredential>();
  const sql: CredentialSql = {
    exec(query: string, ...params: (string | null)[]) {
      if (query.startsWith("SELECT a.state AS account_state")) {
        return { toArray: () => (prereq ? [prereq as unknown as Record<string, unknown>] : []) };
      }
      if (query.startsWith("INSERT INTO credential")) {
        if (failInsert) {
          throw new Error("simulated_d1_write_failure");
        }
        const [credential_id, tenant_id, audience, scope, issued_at, expires_at, jti] = params as string[];
        credentials.set(credential_id, {
          credential_id,
          tenant_id,
          audience,
          scope,
          issued_at,
          expires_at,
          revoked_at: null,
          jti,
        });
        return { toArray: () => [] };
      }
      if (query.startsWith("SELECT jti, revoked_at FROM credential")) {
        const row = credentials.get(params[0] ?? "");
        return { toArray: () => (row ? [{ jti: row.jti, revoked_at: row.revoked_at }] : []) };
      }
      if (query.startsWith("UPDATE credential SET revoked_at")) {
        const [revokedAt, credentialId] = params as string[];
        const row = credentials.get(credentialId);
        if (row && row.revoked_at === null) {
          row.revoked_at = revokedAt;
        }
        return { toArray: () => [] };
      }
      throw new Error(`unexpected SQL query: ${query}`);
    },
  };
  return { sql, credentials };
}

const LIVE_SESSION: CredentialSession = {
  accountId: "acct-1952z",
  bindingId: "bind-1952z",
  live: true,
};

const ACTIVE_TURSO_PREREQ: MockPrereq = {
  account_state: "active",
  binding_account_id: "acct-1952z",
  binding_status: "active",
  tenant_state: "active",
  tenant_backend: "turso",
  tenant_turso_db_id: "turso-db-1952z",
};

test("issueCredential enforces strict section-7 refusal order without invoking the token signer", async () => {
  let issueCalls = 0;
  const issuer: TenantTokenIssuer = {
    async issue() {
      issueCalls += 1;
      return "should-not-mint";
    },
  };

  const cases: Array<{
    name: string;
    session: CredentialSession;
    prereq: MockPrereq | null;
    scope: string;
    expected: string;
  }> = [
    {
      name: "session_not_live",
      session: { ...LIVE_SESSION, live: false as unknown as true },
      prereq: ACTIVE_TURSO_PREREQ,
      scope: "read",
      expected: "session_not_live",
    },
    {
      name: "account_not_active",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, account_state: "suspended" },
      scope: "read",
      expected: "account_not_active",
    },
    {
      name: "binding_not_active",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, binding_status: "revoked" },
      scope: "read",
      expected: "binding_not_active",
    },
    {
      name: "not_owner",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, binding_account_id: "other-acct" },
      scope: "read",
      expected: "not_owner",
    },
    {
      name: "tenant_not_active",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, tenant_state: "draining" },
      scope: "read",
      expected: "tenant_not_active",
    },
    {
      name: "binding_is_credential_for_d1",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, tenant_backend: "d1" },
      scope: "readwrite",
      expected: "binding_is_credential",
    },
    {
      name: "missing_turso_db_id",
      session: LIVE_SESSION,
      prereq: { ...ACTIVE_TURSO_PREREQ, tenant_turso_db_id: "" },
      scope: "read",
      expected: "tenant_not_active",
    },
    {
      name: "invalid_scope",
      session: LIVE_SESSION,
      prereq: ACTIVE_TURSO_PREREQ,
      scope: "admin",
      expected: "invalid_scope",
    },
  ];

  for (const c of cases) {
    const { sql } = createMockSql(c.prereq);
    const res = await issueCredential(sql, c.session, c.scope, { issuer });
    assert.deepEqual(res, { ok: false, reason: c.expected }, c.name);
  }
  assert.equal(issueCalls, 0);
});

test("issueCredential clamps TTL bounds and scales across 100 concurrent issuances", async () => {
  const { sql, credentials } = createMockSql(ACTIVE_TURSO_PREREQ);
  const observedTtls: number[] = [];
  let seq = 0;
  const issuer: TenantTokenIssuer = {
    async issue(input) {
      observedTtls.push(input.ttlSeconds);
      return `tok-${input.jti}`;
    },
  };
  const fixedNow = new Date("2026-12-25T19:52:00.000Z");

  const ttlInputs = [-50, 0, 1.9, 120.7, 900, 9_999, Number.NaN, Number.POSITIVE_INFINITY, undefined];
  const expectedTtls = [1, 1, 1, 120, 900, 900, 900, 900, 900];
  for (let i = 0; i < ttlInputs.length; i++) {
    const res = await issueCredential(sql, LIVE_SESSION, i % 2 === 0 ? "read" : "readwrite", {
      issuer,
      now: () => fixedNow,
      newId: () => `id-${++seq}`,
      ttlSeconds: ttlInputs[i],
    });
    assert.equal(res.ok, true);
    if (res.ok) {
      assert.equal(
        res.expiresAt,
        new Date(fixedNow.getTime() + expectedTtls[i] * 1000).toISOString(),
      );
    }
  }
  assert.deepEqual(observedTtls, expectedTtls);

  const concurrent = await Promise.all(
    Array.from({ length: 100 }, (_, i) =>
      issueCredential(sql, LIVE_SESSION, i % 2 === 0 ? "read" : "readwrite", {
        issuer,
        now: () => fixedNow,
        newId: () => `bulk-${++seq}`,
        ttlSeconds: 300,
      }),
    ),
  );
  assert.equal(concurrent.every((r) => r.ok), true);
  assert.equal(credentials.size, ttlInputs.length + 100);
});

test("issueCredential revokes minted token on SQL persistence failure and preserves original error", async () => {
  const { sql } = createMockSql(ACTIVE_TURSO_PREREQ, true);
  const revokedJtis: string[] = [];
  let seq = 0;
  const issuer: TenantTokenIssuer = {
    async issue(input) {
      return `tok-${input.jti}`;
    },
    async revoke(jti) {
      revokedJtis.push(jti);
      throw new Error("secondary_revoke_failure");
    },
  };

  await assert.rejects(
    () =>
      issueCredential(sql, LIVE_SESSION, "readwrite", {
        issuer,
        newId: () => `fail-${++seq}`,
      }),
    /simulated_d1_write_failure/,
  );
  assert.deepEqual(revokedJtis, ["fail-2"]);
});

test("revokeCredential is idempotent and returns false for unknown or empty handles", async () => {
  const { sql } = createMockSql(ACTIVE_TURSO_PREREQ);
  const revokedJtis: string[] = [];
  let seq = 0;
  const issuer: TenantTokenIssuer = {
    async issue(input) {
      return `tok-${input.jti}`;
    },
    async revoke(jti) {
      revokedJtis.push(jti);
    },
  };

  assert.equal(await revokeCredential(sql, "", issuer), false);
  assert.equal(await revokeCredential(sql, "missing-cred", issuer), false);

  const issued = await issueCredential(sql, LIVE_SESSION, "read", {
    issuer,
    newId: () => `rev-${++seq}`,
  });
  assert.equal(issued.ok, true);
  if (!issued.ok) return;

  const t1 = new Date("2026-12-25T19:53:00.000Z");
  const t2 = new Date("2026-12-25T19:54:00.000Z");
  assert.equal(await revokeCredential(sql, issued.credentialId, issuer, t1), true);
  assert.equal(await revokeCredential(sql, issued.credentialId, issuer, t2), true);
  assert.deepEqual(revokedJtis, ["rev-2"]);
});
