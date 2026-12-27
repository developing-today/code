import assert from "node:assert/strict";
import test from "node:test";

import {
  issueCredential,
  revokeCredential,
  type CredentialSession,
  type CredentialSql,
  type TenantTokenIssuer,
} from "../src/credentials.ts";

function makePrereqSql(row: Record<string, unknown> | null, opts?: { failInsert?: boolean }): {
  sql: CredentialSql;
  inserts: (string | null)[][];
} {
  const inserts: (string | null)[][] = [];
  const sql: CredentialSql = {
    exec(query: string, ...params: (string | null)[]) {
      if (query.startsWith("INSERT INTO credential")) {
        if (opts?.failInsert) throw new Error("sql_insert_failed");
        inserts.push(params);
        return { toArray: () => [] };
      }
      return { toArray: () => (row ? [row] : []) };
    },
  };
  return { sql, inserts };
}

const LIVE_SESSION: CredentialSession = {
  accountId: "acct-1",
  bindingId: "bind-1",
  live: true,
};

const ACTIVE_TURSO_ROW = {
  account_state: "active",
  binding_account_id: "acct-1",
  binding_status: "active",
  tenant_state: "active",
  tenant_backend: "turso",
  tenant_turso_db_id: "turso-db-001",
};

test("issueCredential enforces exact §7 refusal order without calling signer on any refusal", async () => {
  let signCalls = 0;
  const issuer: TenantTokenIssuer = {
    async issue() {
      signCalls += 1;
      return "tok-should-not-mint";
    },
  };

  // 1. session_not_live
  const badSession = { accountId: "acct-1", bindingId: "bind-1", live: false } as unknown as CredentialSession;
  assert.deepEqual(await issueCredential(makePrereqSql(ACTIVE_TURSO_ROW).sql, badSession, "read", { issuer }), {
    ok: false,
    reason: "session_not_live",
  });

  // 2. account_not_active
  assert.deepEqual(
    await issueCredential(
      makePrereqSql({ ...ACTIVE_TURSO_ROW, account_state: "suspended" }).sql,
      LIVE_SESSION,
      "read",
      { issuer },
    ),
    { ok: false, reason: "account_not_active" },
  );

  // 3. binding_not_active
  assert.deepEqual(
    await issueCredential(
      makePrereqSql({ ...ACTIVE_TURSO_ROW, binding_status: "disabled" }).sql,
      LIVE_SESSION,
      "read",
      { issuer },
    ),
    { ok: false, reason: "binding_not_active" },
  );

  // 4. not_owner
  assert.deepEqual(
    await issueCredential(
      makePrereqSql({ ...ACTIVE_TURSO_ROW, binding_account_id: "acct-other" }).sql,
      LIVE_SESSION,
      "read",
      { issuer },
    ),
    { ok: false, reason: "not_owner" },
  );

  // 5. tenant_not_active
  assert.deepEqual(
    await issueCredential(
      makePrereqSql({ ...ACTIVE_TURSO_ROW, tenant_state: "provisioning" }).sql,
      LIVE_SESSION,
      "read",
      { issuer },
    ),
    { ok: false, reason: "tenant_not_active" },
  );

  // 6. binding_is_credential (D1 tenants never mint bearer tokens, #15538)
  assert.deepEqual(
    await issueCredential(
      makePrereqSql({ ...ACTIVE_TURSO_ROW, tenant_backend: "d1" }).sql,
      LIVE_SESSION,
      "read",
      { issuer },
    ),
    { ok: false, reason: "binding_is_credential" },
  );

  // 7. invalid_scope
  assert.deepEqual(
    await issueCredential(makePrereqSql(ACTIVE_TURSO_ROW).sql, LIVE_SESSION, "admin", { issuer }),
    { ok: false, reason: "invalid_scope" },
  );

  assert.equal(signCalls, 0);
});

test("issueCredential clamps TTL to [1, 900]s, persists metadata, and revokes on SQL insert failure", async () => {
  const issued: Array<{ audience: string; scope: string; ttlSeconds: number; jti: string }> = [];
  const revoked: string[] = [];
  let idSeq = 0;
  const fixedNow = new Date("2026-12-26T03:00:00.000Z");

  const issuer: TenantTokenIssuer = {
    async issue(input) {
      issued.push(input);
      return `signed-${input.jti}`;
    },
    async revoke(jti) {
      revoked.push(jti);
    },
  };

  // Clamp high TTL > 900s down to 900s.
  const okDb = makePrereqSql(ACTIVE_TURSO_ROW);
  const resHigh = await issueCredential(okDb.sql, LIVE_SESSION, "readwrite", {
    issuer,
    ttlSeconds: 3_600,
    now: () => fixedNow,
    newId: () => `id-${++idSeq}`,
  });
  assert.equal(resHigh.ok, true);
  if (resHigh.ok) {
    assert.equal(resHigh.audience, "turso-db-001");
    assert.equal(resHigh.scope, "readwrite");
    assert.equal(resHigh.expiresAt, "2026-12-26T03:15:00.000Z");
  }
  assert.equal(issued[0].ttlSeconds, 900);
  assert.equal(okDb.inserts.length, 1);

  // Clamp low TTL <= 0 up to 1s.
  const resLow = await issueCredential(okDb.sql, LIVE_SESSION, "read", {
    issuer,
    ttlSeconds: 0,
    now: () => fixedNow,
    newId: () => `id-${++idSeq}`,
  });
  assert.equal(resLow.ok, true);
  assert.equal(issued[1].ttlSeconds, 1);

  // SQL insert failure triggers rollback revocation and preserves original SQL error even if revoke throws.
  const failDb = makePrereqSql(ACTIVE_TURSO_ROW, { failInsert: true });
  const failingRevokeIssuer: TenantTokenIssuer = {
    async issue(input) {
      issued.push(input);
      return `signed-${input.jti}`;
    },
    async revoke(jti) {
      revoked.push(jti);
      throw new Error("revoke_network_error");
    },
  };
  await assert.rejects(
    () =>
      issueCredential(failDb.sql, LIVE_SESSION, "read", {
        issuer: failingRevokeIssuer,
        now: () => fixedNow,
        newId: () => `id-${++idSeq}`,
      }),
    /sql_insert_failed/,
  );
  assert.equal(revoked.length, 1);
  assert.equal(revoked[0], issued[2].jti);
});

test("revokeCredential handles missing rows, idempotent repeats, and active revocations", async () => {
  const revokedJtis: string[] = [];
  const updates: (string | null)[][] = [];
  let row: Record<string, unknown> | null = { jti: "jti-live", revoked_at: null };

  const sql: CredentialSql = {
    exec(query: string, ...params: (string | null)[]) {
      if (query.startsWith("UPDATE credential")) {
        updates.push(params);
        if (row) row = { ...row, revoked_at: params[0] };
        return { toArray: () => [] };
      }
      return { toArray: () => (row ? [row] : []) };
    },
  };
  const issuer = {
    async revoke(jti: string) {
      revokedJtis.push(jti);
    },
  };

  assert.equal(await revokeCredential(sql, "", issuer), false);
  assert.equal(await revokeCredential(sql, "cred-1", issuer, new Date("2026-12-26T03:05:00.000Z")), true);
  assert.deepEqual(revokedJtis, ["jti-live"]);
  assert.equal(updates.length, 1);

  // Second call sees revoked_at != null and returns true without re-invoking issuer.revoke.
  assert.equal(await revokeCredential(sql, "cred-1", issuer, new Date("2026-12-26T03:06:00.000Z")), true);
  assert.deepEqual(revokedJtis, ["jti-live"]);
  assert.equal(updates.length, 1);

  row = null;
  assert.equal(await revokeCredential(sql, "cred-missing", issuer), false);
});
