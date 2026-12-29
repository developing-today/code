import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  type CredentialSession,
  type CredentialSql,
  type TenantTokenIssuer,
  issueCredential,
  revokeCredential,
} from "../src/credentials.ts";

interface MockRow {
  account_state?: string | null;
  binding_account_id?: string | null;
  binding_status?: string | null;
  tenant_state?: string | null;
  tenant_backend?: string | null;
  tenant_turso_db_id?: string | null;
}

function makeSql(prereq: MockRow | null, opts: { failInsert?: boolean } = {}) {
  const credentials = new Map<string, { jti: string; revoked_at: string | null }>();
  let selectCount = 0;
  let insertCount = 0;

  const sql: CredentialSql = {
    exec(query: string, ...params: (string | null)[]) {
      if (query.startsWith("SELECT a.state")) {
        selectCount++;
        return { toArray: () => (prereq ? [prereq as Record<string, unknown>] : []) };
      }
      if (query.startsWith("INSERT INTO credential")) {
        insertCount++;
        if (opts.failInsert) throw new Error("sql_insert_failed");
        const [credentialId, , , , , , jti] = params;
        credentials.set(credentialId as string, { jti: jti as string, revoked_at: null });
        return { toArray: () => [] };
      }
      if (query.startsWith("SELECT jti, revoked_at FROM credential")) {
        const row = credentials.get(params[0] as string);
        return { toArray: () => (row ? [row] : []) };
      }
      if (query.startsWith("UPDATE credential SET revoked_at")) {
        const [revokedAt, credentialId] = params;
        const row = credentials.get(credentialId as string);
        if (row && row.revoked_at === null) row.revoked_at = revokedAt;
        return { toArray: () => [] };
      }
      throw new Error(`unexpected query: ${query}`);
    },
  };

  return { sql, credentials, stats: () => ({ selectCount, insertCount }) };
}

const ACTIVE_ROW: MockRow = {
  account_state: "active",
  binding_account_id: "acct-1",
  binding_status: "active",
  tenant_state: "active",
  tenant_backend: "turso",
  tenant_turso_db_id: "turso-db-01",
};

const LIVE_SESSION: CredentialSession = {
  accountId: "acct-1",
  bindingId: "bind-1",
  live: true,
};

describe("credentials scale, refusal ordering, and rollback invariants (1604z)", () => {
  it("enforces exact section 7 refusal order without invoking the token issuer", async () => {
    let issueCalls = 0;
    const issuer: TenantTokenIssuer = {
      async issue() {
        issueCalls++;
        return "should-not-mint";
      },
    };

    const notLive = await issueCredential(
      makeSql(ACTIVE_ROW).sql,
      { accountId: "acct-1", bindingId: "bind-1", live: false as unknown as true },
      "read",
      { issuer },
    );
    assert.deepEqual(notLive, { ok: false, reason: "session_not_live" });

    const cases: Array<[MockRow | null, string, string]> = [
      [null, "read", "account_not_active"],
      [{ ...ACTIVE_ROW, account_state: "suspended" }, "read", "account_not_active"],
      [{ ...ACTIVE_ROW, binding_status: "revoked" }, "read", "binding_not_active"],
      [{ ...ACTIVE_ROW, binding_account_id: "acct-other" }, "read", "not_owner"],
      [{ ...ACTIVE_ROW, tenant_state: "draining" }, "read", "tenant_not_active"],
      [{ ...ACTIVE_ROW, tenant_backend: "d1" }, "read", "binding_is_credential"],
      [{ ...ACTIVE_ROW, tenant_turso_db_id: "" }, "read", "tenant_not_active"],
      [ACTIVE_ROW, "admin", "invalid_scope"],
    ];

    for (const [row, scope, expected] of cases) {
      const mock = makeSql(row);
      const res = await issueCredential(mock.sql, LIVE_SESSION, scope, { issuer });
      assert.deepEqual(res, { ok: false, reason: expected });
      assert.equal(mock.stats().selectCount, 1);
      assert.equal(mock.stats().insertCount, 0);
    }
    assert.equal(issueCalls, 0);
  });

  it("clamps TTL bounds and issues 500 distinct credentials with single-SELECT efficiency", async () => {
    const mock = makeSql(ACTIVE_ROW);
    const issuedTtls: number[] = [];
    let seq = 0;
    const issuer: TenantTokenIssuer = {
      async issue(input) {
        issuedTtls.push(input.ttlSeconds);
        return `tok-${input.jti}`;
      },
    };
    const fixedNow = new Date("2026-12-25T16:00:00.000Z");
    const ttlInputs: Array<number | undefined> = [
      -10,
      0,
      1,
      120.9,
      900,
      9999,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      undefined,
    ];
    const expectedTtls = [1, 1, 1, 120, 900, 900, 900, 900, 900];

    const ids = new Set<string>();
    for (let i = 0; i < 500; i++) {
      const idx = i % ttlInputs.length;
      const res = await issueCredential(mock.sql, LIVE_SESSION, i % 2 === 0 ? "read" : "readwrite", {
        issuer,
        ttlSeconds: ttlInputs[idx],
        now: () => fixedNow,
        newId: () => `id-${++seq}`,
      });
      assert.equal(res.ok, true);
      if (!res.ok) continue;
      assert.equal(ids.has(res.credentialId), false);
      ids.add(res.credentialId);
      assert.equal(issuedTtls[i], expectedTtls[idx]);
      assert.equal(res.expiresAt, new Date(fixedNow.getTime() + expectedTtls[idx] * 1000).toISOString());
    }
    assert.equal(mock.stats().selectCount, 500);
    assert.equal(mock.stats().insertCount, 500);
  });

  it("revokes minted jti on SQL insert failure without masking the SQL error, and revokes idempotently", async () => {
    const revokedJtis: string[] = [];
    let seq = 0;
    const failingMock = makeSql(ACTIVE_ROW, { failInsert: true });

    await assert.rejects(
      () =>
        issueCredential(failingMock.sql, LIVE_SESSION, "read", {
          newId: () => `fail-${++seq}`,
          issuer: {
            async issue({ jti }) {
              return `tok-${jti}`;
            },
            async revoke(jti) {
              revokedJtis.push(jti);
              throw new Error("revoke_network_error");
            },
          },
        }),
      /sql_insert_failed/,
    );
    assert.deepEqual(revokedJtis, ["fail-2"]);

    const okMock = makeSql(ACTIVE_ROW);
    const liveRevokes: string[] = [];
    const issued = await issueCredential(okMock.sql, LIVE_SESSION, "readwrite", {
      newId: () => `ok-${++seq}`,
      issuer: {
        async issue({ jti }) {
          return `tok-${jti}`;
        },
        async revoke(jti) {
          liveRevokes.push(jti);
        },
      },
    });
    assert.equal(issued.ok, true);
    if (!issued.ok) return;

    assert.equal(await revokeCredential(okMock.sql, "", { revoke: async () => {} }), false);
    assert.equal(await revokeCredential(okMock.sql, "missing-id", { revoke: async () => {} }), false);
    assert.equal(
      await revokeCredential(okMock.sql, issued.credentialId, { revoke: async (jti) => void liveRevokes.push(jti) }),
      true,
    );
    assert.equal(
      await revokeCredential(okMock.sql, issued.credentialId, { revoke: async (jti) => void liveRevokes.push(jti) }),
      true,
    );
    assert.equal(liveRevokes.length, 1);
  });
});
