// The pre-control #32490 schema kept uniqueness on the immutable claim.
// Seed it directly so this test still exercises a real upgrade after the
// current NamedClaims constructor starts initializing mutable spellings.
import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceAuthority, verifyNamedClaim } from "../src/namespace-registry.mjs";
import { initializeNames } from "../src/namespace-state.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const source = n => digest(Uint8Array.of(n));
// Minimal alphabet for the collision oracle. Unicode Wasm has a separate proof.
function normalize(raw) {
  const normalized = raw.normalize("NFC").toLowerCase();
  return { raw, normalized, skeleton: normalized.replaceAll("0", "o") };
}
function evidence(actor, normalized, skeleton) {
  return { actor, owner: actor, normalized, skeleton, classification: "public", ceiling: "public",
    gate: "standard", standing: "good", verification: null, issued: Date.now(), expires: Date.now() + 60000,
    minAgeMs: 0, minActivity: 2 };
}

async function legacy(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const { sql } = authority;
  sql(`CREATE TABLE named_namespace_claims(
    id TEXT PRIMARY KEY, actor TEXT NOT NULL REFERENCES primary_namespaces(actor),
    normalized TEXT UNIQUE NOT NULL, skeleton TEXT NOT NULL, created INTEGER NOT NULL,
    classification TEXT NOT NULL CHECK(classification IN ('public','internal','private')),
    genesis BLOB NOT NULL, claim_id TEXT UNIQUE NOT NULL, claim TEXT NOT NULL)`);
  sql("CREATE INDEX named_skeleton ON named_namespace_claims(skeleton,created)");
  for (const op of ["update", "delete"]) sql(`CREATE TRIGGER immutable_named_claim_${op}
    BEFORE ${op} ON named_namespace_claims BEGIN SELECT RAISE(ABORT,'immutable namespace claim'); END`);
  sql(`CREATE TABLE named_namespace_activity(
    namespace TEXT NOT NULL REFERENCES named_namespace_claims(id),
    source TEXT NOT NULL, PRIMARY KEY(namespace,source))`);

  async function seed(actor, raw, decision, activity) {
    await authority.primary(actor);
    const name = normalize(raw), created = Date.now();
    const signed = await authority.namedReceipt(actor, name, decision, created);
    const { genesis, claim, proof } = signed;
    sql("INSERT INTO named_namespace_claims VALUES(?,?,?,?,?,?,?,?,?)",
      genesis.id, actor, name.normalized, name.skeleton, created, decision.classification,
      genesis.bytes.buffer, proof.id, JSON.stringify(claim));
    for (const n of activity) sql("INSERT INTO named_namespace_activity VALUES(?,?)", genesis.id, source(n));
    return signed;
  }
  const orbit = await seed(alice, "Orbit", { classification: "public", claimClass: "standard" }, [1, 2]);
  const cafe = await seed(bob, "Cafe\u0301", {
    classification: "private", claimClass: "verified", verification: source(9),
  }, [3]);
  const rows = (prefix = "named_namespace") => ({
    claims: sql("SELECT * FROM " + prefix + "_claims ORDER BY id"),
    activity: sql("SELECT * FROM " + prefix + "_activity ORDER BY namespace,source"),
  });
  const restart = () => new NamedClaims(new NamespaceAuthority(storage), { normalize, evidence });
  return { authority, sql, orbit, cafe, rows, before: rows(), restart };
}

test("oracle: migration keeps both signed claims byte-for-byte and the established-name activity screen", async t => {
  const { sql, orbit, cafe, rows, before, restart } = await legacy(t);
  const claims = restart();
  assert.deepEqual(rows(), before);
  assert.deepEqual(rows("original_named"), before);
  assert.deepEqual(sql("PRAGMA foreign_key_check"), []);
  assert.deepEqual(sql("SELECT * FROM namespace_spelling ORDER BY normalized"), [
    { id: cafe.genesis.id, ...normalize("Cafe\u0301") }, { id: orbit.genesis.id, ...normalize("Orbit") },
  ]);
  for (const original of [orbit, cafe]) {
    const { event } = original.claim;
    for (const key of [event.normalized.toUpperCase(), original.genesis.id]) {
      const { genesis, claim, proof, current } = await claims.resolve(key, event.classification);
      assert.deepEqual({ genesis, claim, proof }, original);
      assert.ok(await verifyNamedClaim(claim, event.home));
      assert.equal(current.owner, event.actor);
      assert.equal(current.era, proof.id);
      assert.equal(current.raw, event.raw);
      assert.equal(current.claimClass, event.claimClass);
    }
  }
  await assert.rejects(claims.resolve("CAFÉ", "public"), { code: "not-found" });
  await assert.rejects(claims.claim(bob, "ORBIT"), { code: "taken" });
  await assert.rejects(claims.claim(bob, "0rbit"), { code: "verification" });
  assert.equal(claims.recordActivity(orbit.genesis.id, source(2)), false);
  assert.equal(claims.recordActivity(orbit.genesis.id, source(4)), true);
  const again = restart();
  assert.equal(again.recordActivity(orbit.genesis.id, source(4)), false);
  assert.deepEqual((await again.resolve("orbit", "public")).proof, orbit.proof);
  assert.deepEqual(rows("original_named"), before);
  assert.equal(rows().activity.length, before.activity.length + 1);
  for (const name of ["original_named_claims", "original_named_activity"]) {
    for (const statement of ["DELETE FROM " + name, "INSERT INTO " + name + " SELECT * FROM " + name + " LIMIT 1",
      name.endsWith("_claims") ? "UPDATE original_named_claims SET claim=claim" :
        "UPDATE original_named_activity SET source=source"])
      assert.throws(() => sql(statement), /immutable migration evidence/);
  }
  assert.throws(() => sql("DELETE FROM named_namespace_claims"), /immutable namespace claim/);
});

test("oracle: an interrupted spelling copy rolls back the schema, triggers and data, then retries exactly once", async t => {
  const { authority, sql, rows, before, orbit, restart } = await legacy(t);
  const schema = () => sql("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY type,name");
  const original = schema();
  const interrupted = {
    atomic: authority.atomic,
    sql(statement, ...args) {
      const result = sql(statement, ...args);
      if (/CREATE TABLE (?:IF NOT EXISTS )?namespace_spelling\b/i.test(statement)) {
        sql(`CREATE TRIGGER interrupt_copy AFTER INSERT ON namespace_spelling
          WHEN (SELECT count(*) FROM namespace_spelling)=2
          BEGIN SELECT RAISE(ABORT,'migration interrupted'); END`);
      }
      return result;
    },
  };
  assert.throws(() => initializeNames(interrupted), /migration interrupted/);
  assert.deepEqual(schema(), original);
  assert.deepEqual(rows(), before);
  assert.throws(() => sql("UPDATE named_namespace_claims SET normalized='other'"), /immutable namespace claim/);
  initializeNames(authority);
  const after = schema();
  initializeNames(authority);
  assert.deepEqual(schema(), after);
  assert.deepEqual(rows(), before);
  assert.deepEqual(rows("original_named"), before);
  assert.equal(sql("SELECT count(*) AS n FROM namespace_spelling")[0].n, before.claims.length);
  assert.deepEqual((await restart().resolve("ORBIT", "public")).proof, orbit.proof);
  assert.deepEqual(sql("PRAGMA foreign_key_check"), []);
});
