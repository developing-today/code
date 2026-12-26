// Lane C (0043z) scale and hardening tests for src/credentials.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { issueCredential, revokeCredential, type CredentialSql } from "../src/credentials.ts";

const migrationsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const AT = new Date("2026-12-25T00:00:00.000Z");

function setupDb() {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const file of readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrationsDir, file), "utf8"));
  }
  const sql: CredentialSql = {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
  return { db, sql };
}

function seedTenant(
  db: DatabaseSync,
  accountId: string,
  bindingId: string,
  backend: "turso" | "d1",
  tursoDbId: string | null,
) {
  db.prepare(
    "INSERT INTO account (account_id, sub, created_at, state, tier) VALUES (?, ?, ?, 'active', 'standard')",
  ).run(accountId, `sub-${accountId}`, AT.toISOString());
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, 'active', ?)",
  ).run(bindingId, accountId, `iroh-${accountId}`, AT.toISOString());
  db.prepare(
    "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', ?, ?, 'us', ?, 'active', 1, ?)",
  ).run(bindingId, tursoDbId, tursoDbId ? `https://${tursoDbId}.turso.io` : null, backend, AT.toISOString());
}

test("issues and idempotently revokes 100 credentials across tenants while enforcing TTL clamps", async () => {
  const { db, sql } = setupDb();
  const binding = "11111111111111111111111111111111";
  seedTenant(db, "acct-scale", binding, "turso", "db-scale");

  let seq = 0;
  const issuedTtls: number[] = [];
  const revokedJtis: string[] = [];
  const issuer = {
    async issue(input: { audience: string; scope: "read" | "readwrite"; ttlSeconds: number; jti: string }) {
      issuedTtls.push(input.ttlSeconds);
      return `tok-${input.jti}`;
    },
    async revoke(jti: string) {
      revokedJtis.push(jti);
    },
  };

  const session = { accountId: "acct-scale", bindingId: binding, live: true as const };
  const ttlSamples = [Number.NaN, Number.POSITIVE_INFINITY, -50, 0, 1, 120.9, 900, 99999];
  const ids: string[] = [];

  for (let i = 0; i < 100; i += 1) {
    const ttl = ttlSamples[i % ttlSamples.length];
    const res = await issueCredential(sql, session, i % 2 === 0 ? "read" : "readwrite", {
      now: () => AT,
      newId: () => `id-${++seq}`,
      ttlSeconds: ttl,
      issuer,
    });
    assert.equal(res.ok, true);
    if (res.ok) ids.push(res.credentialId);
  }

  assert.equal(ids.length, 100);
  // Check clamped TTLs on first cycle of samples
  assert.deepEqual(issuedTtls.slice(0, 8), [900, 900, 1, 1, 1, 120, 900, 900]);

  // Revoke all 100, then repeat revocation — second pass must not re-call issuer.revoke
  for (const id of ids) {
    assert.equal(await revokeCredential(sql, id, issuer, AT), true);
  }
  assert.equal(revokedJtis.length, 100);
  for (const id of ids) {
    assert.equal(await revokeCredential(sql, id, issuer, AT), true);
  }
  assert.equal(revokedJtis.length, 100);
  assert.equal(await revokeCredential(sql, "", issuer, AT), false);
  assert.equal(await revokeCredential(sql, "missing-id", issuer, AT), false);
});

test("D1 tenants fail closed with binding_is_credential before invoking the token signer", async () => {
  const { db, sql } = setupDb();
  const binding = "22222222222222222222222222222222";
  seedTenant(db, "acct-d1", binding, "d1", null);

  let signerCalls = 0;
  const res = await issueCredential(
    sql,
    { accountId: "acct-d1", bindingId: binding, live: true },
    "readwrite",
    {
      now: () => AT,
      issuer: {
        async issue() {
          signerCalls += 1;
          return "must-never-mint";
        },
      },
    },
  );
  assert.deepEqual(res, { ok: false, reason: "binding_is_credential" });
  assert.equal(signerCalls, 0);
});

test("SQL persistence failure revokes minted jti and preserves original SQL error even if revoke throws", async () => {
  const { db, sql } = setupDb();
  const binding = "33333333333333333333333333333333";
  seedTenant(db, "acct-fault", binding, "turso", "db-fault");

  const failingSql: CredentialSql = {
    exec(query, ...params) {
      if (/^\s*insert\s+into\s+credential/i.test(query)) {
        throw new Error("simulated_sql_disk_full");
      }
      return sql.exec(query, ...params);
    },
  };

  const revoked: string[] = [];
  await assert.rejects(
    () =>
      issueCredential(
        failingSql,
        { accountId: "acct-fault", bindingId: binding, live: true },
        "read",
        {
          now: () => AT,
          newId: (() => {
            let n = 0;
            return () => `fault-${++n}`;
          })(),
          issuer: {
            async issue() {
              return "ephemeral-token";
            },
            async revoke(jti: string) {
              revoked.push(jti);
              throw new Error("secondary_revoke_failure");
            },
          },
        },
      ),
    /simulated_sql_disk_full/,
  );
  assert.deepEqual(revoked, ["fault-2"]);
});
