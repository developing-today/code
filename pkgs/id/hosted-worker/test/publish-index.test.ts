// E5 slice 1 (#12800). Oracle: hosted-tenancy design §6 (public plane:
// signed publish through PublishIndex, publish_record as the only
// grant, references not copies), §8 (the #9106/B31 tenancy projection:
// class is a ceiling, configuration is the grant) and the B32 gate
// order (presence, signer binding, validity, semantics, authorization,
// replay) — every refusal happens before any write, so a refused
// publish leaves neither a publish_record nor an index entry.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  PUBLISH_INDEX_SCHEMA_STATEMENTS,
  listTenantPublishes,
  lookupPublish,
  publish,
  publishPreimage,
  retract,
  type PublishIndexSql,
  type PublishInput,
} from "../src/publish-index.ts";
import { bytesToHex, importIdKey, type IdKey } from "../src/ed25519.ts";

const migrationsDir = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TENANT = BINDING;
const AT = new Date("2026-11-29T12:00:00.000Z");
const CONTENT_HASH = "ab".repeat(32);
const ARTIFACT_BYTES = new TextEncoder().encode("the signed artifact bytes");

async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes as BufferSource);
  return bytesToHex(new Uint8Array(digest));
}

interface Setup {
  db: DatabaseSync;
  sql: PublishIndexSql;
  key: IdKey;
  digest: string;
}

async function setup(): Promise<Setup> {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const file of readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort())
    db.exec(readFileSync(join(migrationsDir, file), "utf8"));
  for (const statement of PUBLISH_INDEX_SCHEMA_STATEMENTS) db.exec(statement);
  const key = await importIdKey(new Uint8Array(32).fill(7));
  const at = AT.toISOString();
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
  const sql: PublishIndexSql = {
    exec(query, ...params) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query))
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
  return { db, sql, key, digest: await sha256Hex(ARTIFACT_BYTES) };
}

async function signedInput(s: Setup, overrides: Partial<PublishInput> = {}): Promise<PublishInput> {
  const base: PublishInput = {
    tenantId: TENANT,
    publisherBindingId: BINDING,
    contentHash: CONTENT_HASH,
    kind: "document",
    artifact: {
      envelopeId: "env-1",
      digest: s.digest,
      artifactBytes: ARTIFACT_BYTES,
      signerKeyHex: s.key.publicHex,
      signatureHex: "",
    },
  };
  const merged = { ...base, ...overrides, artifact: { ...base.artifact, ...(overrides.artifact ?? {}) } };
  merged.artifact.signatureHex = bytesToHex(await s.key.sign(publishPreimage(merged)));
  return merged;
}

function counts(db: DatabaseSync): { records: number; entries: number } {
  const records = db.prepare("SELECT COUNT(*) AS n FROM publish_record").get() as { n: number };
  const entries = db.prepare("SELECT COUNT(*) AS n FROM publish_index_entry").get() as { n: number };
  return { records: Number(records.n), entries: Number(entries.n) };
}

const deps = { now: () => AT };

test("accepted signed publish writes exactly one publish_record and one index entry", async () => {
  const s = await setup();
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.equal(result.ok, true);
  if (!result.ok) return;
  assert.equal(result.publishId, "env-1");
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
  const row = s.db.prepare("SELECT * FROM publish_record").get() as Record<string, unknown>;
  assert.equal(row.publish_id, "env-1");
  assert.equal(row.tenant_id, TENANT);
  assert.equal(row.content_hash, CONTENT_HASH);
  assert.equal(row.kind, "document");
  assert.equal(row.signed_artifact, `${s.digest}:env-1`);
  assert.equal(row.published_at, AT.toISOString());
  assert.equal(row.retracted_at, null);
  assert.equal(row.policy_version, 3);
  const found = lookupPublish(s.sql, CONTENT_HASH);
  assert.equal(found?.publishId, "env-1");
  assert.equal(found?.tenantId, TENANT);
});

test("unsigned publish is refused before any write", async () => {
  const s = await setup();
  const input = await signedInput(s);
  delete input.artifact.signatureHex;
  const result = await publish(s.sql, input, deps);
  assert.deepEqual(result, { ok: false, reason: "unsigned" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("a signer key not bound to the publisher binding is refused", async () => {
  const s = await setup();
  const other = await importIdKey(new Uint8Array(32).fill(9));
  const input = await signedInput(s);
  input.artifact.signerKeyHex = other.publicHex;
  input.artifact.signatureHex = bytesToHex(await other.sign(publishPreimage(input)));
  const result = await publish(s.sql, input, deps);
  assert.deepEqual(result, { ok: false, reason: "signer_unbound" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("a signature over different content is refused", async () => {
  const s = await setup();
  const input = await signedInput(s);
  input.contentHash = "cd".repeat(32);
  const result = await publish(s.sql, input, deps);
  assert.deepEqual(result, { ok: false, reason: "bad_signature" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("an artifact whose bytes do not match its declared digest is refused", async () => {
  const s = await setup();
  const input = await signedInput(s);
  input.artifact.artifactBytes = new TextEncoder().encode("different bytes");
  // The signature still verifies: it binds the declared digest. The
  // semantic stage is what catches the mismatch (B32 stage 4).
  const result = await publish(s.sql, input, deps);
  assert.deepEqual(result, { ok: false, reason: "invalid_artifact" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("a kind outside the closed vocabulary is refused", async () => {
  const s = await setup();
  const input = await signedInput(s, { kind: "executable" });
  const result = await publish(s.sql, input, deps);
  assert.deepEqual(result, { ok: false, reason: "invalid_artifact" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("a tenant that is not active is refused", async () => {
  const s = await setup();
  s.db.prepare("UPDATE tenant_db SET state = 'suspended' WHERE tenant_id = ?").run(TENANT);
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.deepEqual(result, { ok: false, reason: "tenant_not_active" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("a publisher whose role grant is revoked is refused", async () => {
  const s = await setup();
  s.db.prepare("UPDATE role_grant SET revoked_at = ? WHERE binding_id = ?").run(AT.toISOString(), BINDING);
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.deepEqual(result, { ok: false, reason: "not_publisher" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("the #9106 gate refuses a send_only peer class even with a valid signature and role", async () => {
  const s = await setup();
  s.db.prepare("UPDATE peer_policy SET class = 'send_only' WHERE peer_id = ?").run(TENANT);
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.deepEqual(result, { ok: false, reason: "gate_refused" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("the #9106 gate refuses when accept_data is not configured, however trusted the class", async () => {
  const s = await setup();
  s.db.prepare("UPDATE peer_policy SET operations = '[\"send_data\"]' WHERE peer_id = ?").run(TENANT);
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.deepEqual(result, { ok: false, reason: "gate_refused" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("the #9106 gate refuses an expired policy and a missing policy", async () => {
  const s = await setup();
  s.db.prepare("UPDATE peer_policy SET expires_at = '2026-01-01T00:00:00.000Z' WHERE peer_id = ?").run(TENANT);
  assert.deepEqual(await publish(s.sql, await signedInput(s), deps), { ok: false, reason: "gate_refused" });
  s.db.prepare("DELETE FROM peer_policy WHERE peer_id = ?").run(TENANT);
  assert.deepEqual(await publish(s.sql, await signedInput(s), deps), { ok: false, reason: "gate_refused" });
  assert.deepEqual(counts(s.db), { records: 0, entries: 0 });
});

test("accept_signed_from with accept_data configured passes the gate", async () => {
  const s = await setup();
  s.db.prepare("UPDATE peer_policy SET class = 'accept_signed_from' WHERE peer_id = ?").run(TENANT);
  const result = await publish(s.sql, await signedInput(s), deps);
  assert.equal(result.ok, true);
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
});

test("replaying an admitted envelope is refused and writes nothing new", async () => {
  const s = await setup();
  const input = await signedInput(s);
  assert.equal((await publish(s.sql, input, deps)).ok, true);
  assert.deepEqual(await publish(s.sql, input, deps), { ok: false, reason: "replay" });
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
});

test("re-publishing live content under a new envelope is refused as a replay", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  const again = await signedInput(s, { artifact: { envelopeId: "env-2" } });
  assert.deepEqual(await publish(s.sql, again, deps), { ok: false, reason: "replay" });
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
});

// ---- retraction (E5 slice 2, #16889) ----

test("the owning publisher retracts: record kept with retracted_at, index entry removed, lookup goes dark", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  const result = retract(s.sql, { publishId: "env-1", publisherBindingId: BINDING }, deps);
  assert.deepEqual(result, { ok: true, publishId: "env-1", retractedAt: AT.toISOString() });
  // The append-only record remains, marked; the index entry is gone.
  assert.deepEqual(counts(s.db), { records: 1, entries: 0 });
  const row = s.db.prepare("SELECT retracted_at FROM publish_record WHERE publish_id = 'env-1'").get() as {
    retracted_at: string;
  };
  assert.equal(row.retracted_at, AT.toISOString());
  assert.equal(lookupPublish(s.sql, CONTENT_HASH), null);
});

test("retracting an unknown publish is refused and writes nothing", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  assert.deepEqual(retract(s.sql, { publishId: "env-nope", publisherBindingId: BINDING }, deps), {
    ok: false,
    reason: "not_found",
  });
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
});

test("a binding without the owning tenant's publisher grant cannot retract", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  const other = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  assert.deepEqual(retract(s.sql, { publishId: "env-1", publisherBindingId: other }, deps), {
    ok: false,
    reason: "not_publisher",
  });
  assert.deepEqual(counts(s.db), { records: 1, entries: 1 });
  assert.equal(lookupPublish(s.sql, CONTENT_HASH)?.publishId, "env-1");
});

test("a second retraction is refused as already retracted", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  assert.equal(retract(s.sql, { publishId: "env-1", publisherBindingId: BINDING }, deps).ok, true);
  assert.deepEqual(retract(s.sql, { publishId: "env-1", publisherBindingId: BINDING }, deps), {
    ok: false,
    reason: "already_retracted",
  });
  assert.deepEqual(counts(s.db), { records: 1, entries: 0 });
});

test("retracted content can be published again under a new envelope", async () => {
  const s = await setup();
  assert.equal((await publish(s.sql, await signedInput(s), deps)).ok, true);
  assert.equal(retract(s.sql, { publishId: "env-1", publisherBindingId: BINDING }, deps).ok, true);
  const again = await signedInput(s, { artifact: { envelopeId: "env-2" } });
  assert.equal((await publish(s.sql, again, deps)).ok, true);
  assert.deepEqual(counts(s.db), { records: 2, entries: 1 });
  assert.equal(lookupPublish(s.sql, CONTENT_HASH)?.publishId, "env-2");
});

test("listTenantPublishes paginates live entries in reverse chronological order and excludes retractions", async () => {
  const s = await setup();
  const h1 = "11".repeat(32);
  const h2 = "22".repeat(32);
  const h3 = "33".repeat(32);
  await publish(s.sql, await signedInput(s, { contentHash: h1, artifact: { envelopeId: "env-1", digest: s.digest, artifactBytes: ARTIFACT_BYTES, signerKeyHex: s.key.publicHex } }), { now: () => new Date("2026-11-29T12:00:00.000Z") });
  await publish(s.sql, await signedInput(s, { contentHash: h2, artifact: { envelopeId: "env-2", digest: s.digest, artifactBytes: ARTIFACT_BYTES, signerKeyHex: s.key.publicHex } }), { now: () => new Date("2026-11-29T12:01:00.000Z") });
  await publish(s.sql, await signedInput(s, { contentHash: h3, artifact: { envelopeId: "env-3", digest: s.digest, artifactBytes: ARTIFACT_BYTES, signerKeyHex: s.key.publicHex } }), { now: () => new Date("2026-11-29T12:02:00.000Z") });
  assert.equal(retract(s.sql, { publishId: "env-2", publisherBindingId: BINDING }, deps).ok, true);
  const page1 = listTenantPublishes(s.sql, TENANT, { limit: 1 });
  assert.equal(page1.length, 1);
  assert.equal(page1[0].publishId, "env-3");
  const page2 = listTenantPublishes(s.sql, TENANT, { limit: 10, beforePublishedAt: page1[0].publishedAt });
  assert.deepEqual(page2.map((e) => e.publishId), ["env-1"]);
});
