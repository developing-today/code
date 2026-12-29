// Scale, batched lookup, keyset pagination, and stats tests for PublishIndex (#12800, #16889, #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  PUBLISH_INDEX_SCHEMA_STATEMENTS,
  listPublishedByTenant,
  lookupPublishBatch,
  publish,
  publishIndexStats,
  publishPreimage,
  retract,
  type PublishIndexSql,
  type PublishInput,
} from "../src/publish-index.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";

const migrationsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TENANT = BINDING;
const ARTIFACT_BYTES = new TextEncoder().encode("scale-test-artifact");

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

async function setup() {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const file of readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrationsDir, file), "utf8"));
  }
  for (const statement of PUBLISH_INDEX_SCHEMA_STATEMENTS) db.exec(statement);
  const key: IdKey = await importIdKey(new Uint8Array(32).fill(9));
  const at = "2026-12-23T00:00:00.000Z";
  db.prepare(
    "INSERT INTO account (account_id, sub, created_at, state, tier) VALUES ('a', 'sub', ?, 'active', 'standard')",
  ).run(at);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'a', ?, 'active', ?)",
  ).run(BINDING, key.publicHex, at);
  db.prepare(
    "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'db-a', 'https://db-a.turso.io', 'us', 'turso', 'active', 1, ?)",
  ).run(TENANT, at);
  db.prepare(
    "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, 'publisher', ?, ?, 'test', NULL)",
  ).run(BINDING, TENANT, at);
  db.prepare(
    "INSERT INTO peer_policy (peer_id, tenant_id, class, operations, relay_granted, scope, policy_version, valid_from, expires_at) VALUES (?, ?, 'fully_trusted', '[\"accept_data\",\"send_data\"]', 0, ?, 3, NULL, NULL)",
  ).run(TENANT, TENANT, TENANT);

  let selectQueries = 0;
  const sql: PublishIndexSql = {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        selectQueries++;
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
  return {
    db,
    sql,
    key,
    digest: await sha256Hex(ARTIFACT_BYTES),
    resetSelects: () => (selectQueries = 0),
    getSelects: () => selectQueries,
  };
}

function hashOf(n: number): string {
  return n.toString(16).padStart(64, "0");
}

async function publishOne(s: Awaited<ReturnType<typeof setup>>, n: number, kind: string, ts: string) {
  const input: PublishInput = {
    tenantId: TENANT,
    publisherBindingId: BINDING,
    contentHash: hashOf(n),
    kind,
    artifact: {
      envelopeId: `env-${n}`,
      digest: s.digest,
      artifactBytes: ARTIFACT_BYTES,
      signerKeyHex: s.key.publicHex,
      signatureHex: "",
    },
  };
  input.artifact.signatureHex = bytesToHex(await s.key.sign(publishPreimage(input)));
  const res = await publish(s.sql, input, { now: () => new Date(ts) });
  assert.equal(res.ok, true);
}

test("lookupPublishBatch resolves live hashes in one query and omits retracted entries", async () => {
  const s = await setup();
  await publishOne(s, 1, "document", "2026-12-23T00:01:00.000Z");
  await publishOne(s, 2, "note", "2026-12-23T00:02:00.000Z");
  await publishOne(s, 3, "artifact", "2026-12-23T00:03:00.000Z");
  assert.equal(retract(s.sql, { publishId: "env-2", publisherBindingId: BINDING }).ok, true);

  s.resetSelects();
  const map = lookupPublishBatch(s.sql, [hashOf(1), hashOf(2), hashOf(3), hashOf(99), hashOf(1)]);
  assert.equal(s.getSelects(), 1);
  assert.equal(map.size, 2);
  assert.equal(map.get(hashOf(1))?.publishId, "env-1");
  assert.equal(map.get(hashOf(3))?.publishId, "env-3");
  assert.equal(map.has(hashOf(2)), false);
});

test("listPublishedByTenant paginates newest-first with kind filter and stats summarizes live index", async () => {
  const s = await setup();
  await publishOne(s, 1, "document", "2026-12-23T00:01:00.000Z");
  await publishOne(s, 2, "document", "2026-12-23T00:02:00.000Z");
  await publishOne(s, 3, "note", "2026-12-23T00:03:00.000Z");
  await publishOne(s, 4, "document", "2026-12-23T00:04:00.000Z");

  const stats = publishIndexStats(s.sql);
  assert.deepEqual(stats, {
    liveEntries: 4,
    distinctTenants: 1,
    byKind: { document: 3, note: 1 },
  });

  const page1 = listPublishedByTenant(s.sql, TENANT, { kind: "document", limit: 2 });
  assert.equal(page1.hasMore, true);
  assert.deepEqual(
    page1.items.map((e) => e.publishId),
    ["env-4", "env-2"],
  );

  const page2 = listPublishedByTenant(s.sql, TENANT, {
    kind: "document",
    limit: 2,
    cursor: page1.nextCursor ?? undefined,
  });
  assert.equal(page2.hasMore, false);
  assert.equal(page2.nextCursor, null);
  assert.deepEqual(
    page2.items.map((e) => e.publishId),
    ["env-1"],
  );
  assert.throws(() => listPublishedByTenant(s.sql, TENANT, { limit: 0 }), /publish list limit/);
  assert.throws(() => listPublishedByTenant(s.sql, TENANT, { kind: "unknown" }), /unknown publish kind/);
});

test("publish consolidates replay probes and short-circuits malformed digests", async () => {
  const s = await setup();

  // Verify the covering kind-filtered index is installed by PUBLISH_INDEX_SCHEMA_STATEMENTS.
  const idx = s.db
    .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'publish_index_entry_by_tenant_kind'")
    .get() as { name?: string } | undefined;
  assert.equal(idx?.name, "publish_index_entry_by_tenant_kind");

  // Admitted publish executes 5 SELECTs total: binding, tenant, grant, policy, and 1 consolidated replay probe.
  s.resetSelects();
  await publishOne(s, 10, "document", "2026-12-23T00:10:00.000Z");
  assert.equal(s.getSelects(), 5);

  // Malformed digest is rejected in stage (4) without invoking SHA-256 over artifact bytes.
  const badInput: PublishInput = {
    tenantId: TENANT,
    publisherBindingId: BINDING,
    contentHash: hashOf(11),
    kind: "document",
    artifact: {
      envelopeId: "env-11",
      digest: "not-a-64-hex-digest",
      artifactBytes: ARTIFACT_BYTES,
      signerKeyHex: s.key.publicHex,
      signatureHex: "",
    },
  };
  badInput.artifact.signatureHex = bytesToHex(await s.key.sign(publishPreimage(badInput)));
  const badRes = await publish(s.sql, badInput, { now: () => new Date("2026-12-23T00:11:00.000Z") });
  assert.deepEqual(badRes, { ok: false, reason: "invalid_artifact" });
});

test("publishIndexStats uses a single SELECT across multiple tenants and retract executes atomically", async () => {
  const s = await setup();
  const bindingB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const keyB = await importIdKey(new Uint8Array(32).fill(7));
  const at = "2026-12-23T00:00:00.000Z";
  s.db
    .prepare(
      "INSERT INTO account (account_id, sub, created_at, state, tier) VALUES ('b', 'sub-b', ?, 'active', 'standard')",
    )
    .run(at);
  s.db
    .prepare("INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, 'b', ?, 'active', ?)")
    .run(bindingB, keyB.publicHex, at);
  s.db
    .prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'db-b', 'https://db-b.turso.io', 'us', 'turso', 'active', 1, ?)",
    )
    .run(bindingB, at);
  s.db
    .prepare(
      "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by, revoked_at) VALUES (?, 'publisher', ?, ?, 'test', NULL)",
    )
    .run(bindingB, bindingB, at);
  s.db
    .prepare(
      "INSERT INTO peer_policy (peer_id, tenant_id, class, operations, relay_granted, scope, policy_version, valid_from, expires_at) VALUES (?, ?, 'fully_trusted', '[\"accept_data\"]', 0, ?, 1, NULL, NULL)",
    )
    .run(bindingB, bindingB, bindingB);

  await publishOne(s, 20, "document", "2026-12-23T00:20:00.000Z");
  await publishOne(s, 21, "note", "2026-12-23T00:21:00.000Z");

  const inputB: PublishInput = {
    tenantId: bindingB,
    publisherBindingId: bindingB,
    contentHash: hashOf(22),
    kind: "document",
    artifact: {
      envelopeId: "env-22",
      digest: s.digest,
      artifactBytes: ARTIFACT_BYTES,
      signerKeyHex: keyB.publicHex,
      signatureHex: "",
    },
  };
  inputB.artifact.signatureHex = bytesToHex(await keyB.sign(publishPreimage(inputB)));
  assert.equal((await publish(s.sql, inputB, { now: () => new Date("2026-12-23T00:22:00.000Z") })).ok, true);

  s.resetSelects();
  const stats = publishIndexStats(s.sql);
  assert.equal(s.getSelects(), 1);
  assert.deepEqual(stats, {
    liveEntries: 3,
    distinctTenants: 2,
    byKind: { document: 2, note: 1 },
  });

  let txCount = 0;
  const txSql: PublishIndexSql = {
    exec: s.sql.exec,
    transaction(fn) {
      txCount++;
      return fn();
    },
  };
  const firstRetract = retract(txSql, { publishId: "env-21", publisherBindingId: BINDING });
  assert.equal(firstRetract.ok, true);
  assert.equal(txCount, 1);

  const secondRetract = retract(txSql, { publishId: "env-21", publisherBindingId: BINDING });
  assert.deepEqual(secondRetract, { ok: false, reason: "already_retracted" });
  assert.equal(txCount, 2);

  s.resetSelects();
  assert.deepEqual(publishIndexStats(s.sql), {
    liveEntries: 2,
    distinctTenants: 2,
    byKind: { document: 2 },
  });
  assert.equal(s.getSelects(), 1);
});
