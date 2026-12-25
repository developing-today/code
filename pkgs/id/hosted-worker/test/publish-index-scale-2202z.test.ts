// Scale pagination, chunked batch lookup, and replay-guard tests for PublishIndex (#12800, #20785).
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";
import {
  listPublishedByTenant,
  lookupPublishBatch,
  publish,
  PUBLISH_INDEX_SCHEMA_STATEMENTS,
  publishIndexStats,
  publishPreimage,
  retract,
  type PublishIndexSql,
  type PublishListCursor,
  type PublishInput,
} from "../src/publish-index.ts";

const migrationsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const BINDING_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BINDING_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ARTIFACT_BYTES = new TextEncoder().encode("lane-c-2202z-publish-scale");

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

function hashOf(n: number): string {
  return n.toString(16).padStart(64, "0");
}

async function setupMultiTenant() {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const file of readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrationsDir, file), "utf8"));
  }
  for (const statement of PUBLISH_INDEX_SCHEMA_STATEMENTS) db.exec(statement);

  const keyA: IdKey = await importIdKey(new Uint8Array(32).fill(11));
  const keyB: IdKey = await importIdKey(new Uint8Array(32).fill(22));
  const at = "2026-12-24T00:00:00.000Z";
  for (const [acct, binding, key] of [
    ["acct-a", BINDING_A, keyA],
    ["acct-b", BINDING_B, keyB],
  ] as const) {
    db.prepare(
      "INSERT INTO account (account_id, sub, created_at, state, tier) VALUES (?, ?, ?, 'active', 'standard')",
    ).run(acct, `sub-${acct}`, at);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, 'active', ?)",
    ).run(binding, acct, key.publicHex, at);
    db.prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', ?, ?, 'us', 'turso', 'active', 1, ?)",
    ).run(binding, `db-${acct}`, `https://db-${acct}.turso.io`, at);
    db.prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, 'publisher', ?, ?, 'test', NULL)",
    ).run(binding, binding, at);
    db.prepare(
      `INSERT INTO peer_policy (peer_id, tenant_id, class, operations, relay_granted, scope, policy_version, valid_from, expires_at) VALUES (?, ?, 'fully_trusted', '["accept_data","send_data"]', 0, ?, 1, NULL, NULL)`,
    ).run(binding, binding, binding);
  }

  let selectQueries = 0;
  const sql: PublishIndexSql = {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        selectQueries += 1;
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
  return {
    sql,
    keyA,
    keyB,
    digest: await sha256Hex(ARTIFACT_BYTES),
    resetSelects: () => (selectQueries = 0),
    getSelects: () => selectQueries,
  };
}

async function publishItem(
  sql: PublishIndexSql,
  tenant: string,
  key: IdKey,
  digest: string,
  n: number,
  kind: string,
  ts: string,
) {
  const input: PublishInput = {
    tenantId: tenant,
    publisherBindingId: tenant,
    contentHash: hashOf(n),
    kind,
    artifact: {
      envelopeId: `env-${tenant.slice(0, 4)}-${n}`,
      digest,
      artifactBytes: ARTIFACT_BYTES,
      signerKeyHex: key.publicHex,
      signatureHex: "",
    },
  };
  input.artifact.signatureHex = bytesToHex(await key.sign(publishPreimage(input)));
  return publish(sql, input, { now: () => new Date(ts) });
}

test("lookupPublishBatch chunks >100 hashes and listPublishedByTenant exhausts keyset pages cleanly", async () => {
  const s = await setupMultiTenant();
  for (let i = 1; i <= 125; i++) {
    const ts = new Date(Date.UTC(2026, 11, 24, 0, 0, i)).toISOString();
    const res = await publishItem(s.sql, BINDING_A, s.keyA, s.digest, i, i % 2 === 0 ? "document" : "note", ts);
    assert.equal(res.ok, true);
  }
  for (let i = 1001; i <= 1010; i++) {
    const ts = new Date(Date.UTC(2026, 11, 24, 1, 0, i - 1000)).toISOString();
    const res = await publishItem(s.sql, BINDING_B, s.keyB, s.digest, i, "artifact", ts);
    assert.equal(res.ok, true);
  }

  // Batch lookup crossing the 100-item chunk boundary should run in 2 SELECT queries.
  s.resetSelects();
  const hashes = Array.from({ length: 125 }, (_, i) => hashOf(i + 1));
  const found = lookupPublishBatch(s.sql, hashes);
  assert.equal(found.size, 125);
  assert.equal(s.getSelects(), 2);

  // Full keyset traversal for tenant A documents yields all 62 items with zero duplicates.
  const seen = new Set<string>();
  let cursor: PublishListCursor | undefined;
  let pages = 0;
  for (;;) {
    const page = listPublishedByTenant(s.sql, BINDING_A, { kind: "document", limit: 15, cursor });
    pages += 1;
    for (const item of page.items) {
      assert.equal(seen.has(item.contentHash), false);
      seen.add(item.contentHash);
    }
    if (!page.hasMore) {
      assert.equal(page.nextCursor, null);
      break;
    }
    assert.ok(page.nextCursor !== null);
    cursor = page.nextCursor;
  }
  assert.equal(seen.size, 62);
  assert.equal(pages, 5);

  // Retracting one entry updates global stats and replay of an existing envelope is refused.
  assert.equal(retract(s.sql, { publishId: `env-${BINDING_A.slice(0, 4)}-1`, publisherBindingId: BINDING_A }).ok, true);
  const stats = publishIndexStats(s.sql);
  assert.equal(stats.liveEntries, 134);
  assert.equal(stats.distinctTenants, 2);

  const replay = await publishItem(s.sql, BINDING_A, s.keyA, s.digest, 2, "document", "2026-12-24T02:00:00.000Z");
  assert.deepEqual(replay, { ok: false, reason: "replay" });
});
