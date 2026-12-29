import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { claimDecision } from "../src/namespace-policy.mjs";
import { primaryActivity } from "../src/namespace-primary-activity.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = "u-" + "1".repeat(64);
const claimant = "u-" + "b".repeat(64);
const source = n => digest(Uint8Array.of(n));
// Narrow collision oracle for this SQL test. The production normalizer
// also maps the digit one to Latin ell before computing the skeleton.
const normalize = raw => ({ raw, normalized: raw, skeleton: raw.replaceAll("1", "l") });

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const { genesis, claim } = await authority.primary(actor);
  return { storage, authority, id: genesis.id, created: claim.event.timestamp };
}

test("an established primary blocks a confusable claim using enrollment age and distinct activity", async t => {
  const { storage, authority, id, created } = await fixture(t);
  const name = normalize("u-" + "l".repeat(64));
  const activity = primaryActivity(authority, normalize);
  const evaluate = (now, age, count, index = activity) => authority.atomic(() => claimDecision(name, claimant, {
    actor: claimant, owner: claimant, normalized: name.normalized, skeleton: name.skeleton,
    standing: "good", classification: "public", ceiling: "public", issued: now, expires: now + 1,
    minAgeMs: age, minActivity: count, gate: "standard", verification: null,
  }, (age, count) => index.established(name.skeleton, now - age, count), now));

  assert.throws(() => evaluate(created, 0, 0), { code: "evidence" });
  assert.throws(() => activity.established(name.skeleton, created, 0), { code: "evidence" });
  assert.equal(evaluate(created + 10000, 0, 1).claimClass, "standard");
  assert.equal(activity.record(id, source(1)), true);
  assert.throws(() => evaluate(created, 0, 1), { code: "verification" });
  assert.equal(activity.record(id, source(1)), false);
  assert.equal(evaluate(created + 1000, 1000, 2).claimClass, "standard");
  const restarted = primaryActivity(new NamespaceAuthority(storage), normalize);
  assert.equal(restarted.record(id, source(1)), false);
  assert.equal(restarted.record(id, source(2)), true);
  assert.equal(evaluate(created + 999, 1000, 2, restarted).claimClass, "standard");
  assert.throws(() => evaluate(created + 1000, 1000, 2, restarted), { code: "verification" });
  assert.equal(restarted.established("unrelated", created, 2), false);
  assert.equal(restarted.established(name.skeleton, -1, 2), false);
});

test("only known primary roots participate and distinct roots cannot pool activity", async t => {
  const { authority, id } = await fixture(t);
  const other = await authority.primary(claimant);
  const index = primaryActivity(authority, raw => ({ raw, normalized: raw, skeleton: "shared" }));
  const cutoff = Number.MAX_SAFE_INTEGER;
  assert.equal(index.record(source(0), source(1)), false);
  assert.throws(() => index.record(id, "not a source ID"), { code: "evidence" });
  assert.equal(index.established("shared", cutoff, 1), false);
  assert.equal(index.record(id, source(1)), true);
  assert.equal(index.record(other.genesis.id, source(2)), true);
  assert.equal(index.established("shared", cutoff, 1), true);
  assert.equal(index.established("shared", cutoff, 2), false);
  assert.equal(index.record(other.genesis.id, source(3)), true);
  assert.equal(index.established("shared", cutoff, 2), true);
  assert.equal(authority.sql("SELECT count(*) AS n FROM primary_namespaces")[0].n, 2);
});

test("an interrupted event rolls back the skeleton index and leaves the immutable enrollment intact", async t => {
  const { authority, id, created } = await fixture(t);
  const { sql } = authority;
  const before = sql("SELECT actor,id,claim FROM primary_namespaces");
  const bad = primaryActivity(authority, raw => ({ ...normalize(raw), normalized: claimant }));
  assert.throws(() => bad.record(id, source(1)), { code: "evidence" });
  const index = primaryActivity(authority, normalize);
  sql(`CREATE TRIGGER interrupt_activity BEFORE INSERT ON primary_namespace_activity
    BEGIN SELECT RAISE(ABORT,'activity interrupted'); END`);
  assert.throws(() => index.record(id, source(1)), /activity interrupted/);
  assert.deepEqual(sql("SELECT * FROM active_primary_namespaces"), []);
  assert.deepEqual(sql("SELECT * FROM primary_namespace_activity"), []);
  sql("DROP TRIGGER interrupt_activity");
  assert.equal(index.record(id, source(1)), true);
  assert.equal(index.established(normalize(actor).skeleton, created, 1), true);
  assert.deepEqual(sql("SELECT actor,id,claim FROM primary_namespaces"), before);
});
