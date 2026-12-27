import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { defaultWeights, NamespaceWeights, signWeights } from "../src/namespace-weights.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = "u-" + "1".repeat(64), bob = "u-" + "2".repeat(64);
async function fixture(t) {
  const db = catalogDb();
  t.after(db.close);
  const authority = new NamespaceAuthority(db);
  const keys = new Map(), pins = new Map();
  for (const who of ["operator", alice, bob]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    pins.set(who, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    keys.set(who, pair.privateKey);
  }
  const operator = pins.get("operator"), userKey = who => pins.get(who);
  const open = () => new NamespaceWeights(authority, { operator, userKey });
  const sign = (actor, values, kind = null, previous = null, signer = actor) =>
    signWeights(keys.get(signer), { actor, values, previous, kind, operator });
  return { open, pins, sign, authority };
}

test("all features have bounded generic and computed kind defaults", () => {
  for (const kind of [null, "roc fn", "data", "text", "audio"]) {
    const values = defaultWeights(kind);
    assert.deepEqual(Object.keys(values), RANK_SIGNALS);
    assert.ok(Object.isFrozen(values));
    assert.ok(values.reverts < 0 && values.comments > 0 && values.lookalike < 0);
    assert.ok(values.own > Object.entries(values).reduce((sum, [k, v]) =>
      k === "own" ? sum : sum + Math.max(0, v), 0));
  }
  assert.ok(defaultWeights("roc fn").delegated > defaultWeights().delegated);
  assert.ok(defaultWeights("data").uniqueUsers > defaultWeights().uniqueUsers);
  assert.ok(defaultWeights("text").links > defaultWeights().links);
});

test("signed operator and personal layers publish the effective weights with no subject association", async t => {
  const { open, sign, pins } = await fixture(t);
  const catalog = open();
  const initial = (await catalog.prepare(null))(null, null);
  await catalog.commit(await sign("operator", { comments: 60, age: 130 }));
  await catalog.commit(await sign("operator", { comments: 70 }, "text"));
  await catalog.commit(await sign(alice, { comments: 80 }));
  const revision = await catalog.commit(await sign(alice, { comments: 90, edits: 0 }, "text"));
  const read = await catalog.prepare(alice, "text");
  const active = read(alice, "text");
  assert.equal(active.values.age, 130);
  assert.equal(active.values.comments, 90);
  assert.equal(active.values.edits, 0);
  assert.equal((await catalog.prepare(bob, "text"))(bob, "text").values.comments, 70);
  assert.equal((await catalog.prepare(alice))(alice, null).values.comments, 80);
  assert.throws(() => read(bob, "text"));
  assert.throws(() => read(alice, null));
  const response = open().response(active.version);
  const document = await response.json();
  assert.equal(graphRecord(document).id, active.version);
  assert.deepEqual(document.values, active.values);
  assert.match(response.headers.get("cache-control"), /public/);
  for (const secret of [alice, pins.get(alice), pins.get("operator"), revision])
    assert.ok(!JSON.stringify(document).includes(secret));
  assert.equal(open().response(revision).status, 404);
  assert.equal(open().response("bad").status, 404);
  await open().commit(await sign(alice, {}, "text", revision));
  assert.throws(() => read(alice, "text"));
  assert.deepEqual(open().published(initial.version).values, defaultWeights());
  const later = (await open().prepare(alice, "text"))(alice, "text");
  assert.equal(later.values.comments, 80);
  assert.notEqual(later.version, active.version);
  assert.deepEqual(open().published(active.version), document);
});

test("fail closed on unauthorized updates, stale predecessors, key drift and corrupt publications", async t => {
  const { open, sign, pins, authority } = await fixture(t);
  const catalog = open();
  for (const input of [{ friend: -0 }, { friend: 1.5 }, { links: 1_000_001 }, { unknown: 1 }])
    await assert.rejects(sign(alice, input));
  await assert.rejects(catalog.commit(await sign("operator", { own: 1 }, null, null, alice)));
  await assert.rejects(catalog.commit(await sign(alice, { own: 1 }, null, null, bob)));
  const receipt = await sign(alice, { own: 15 });
  const attempts = await Promise.allSettled([catalog.commit(receipt), catalog.commit(receipt)]);
  assert.equal(attempts.filter(x => x.status === "fulfilled").length, 1);
  const read = await catalog.prepare(alice);
  const { version } = read(alice, null);
  pins.set(alice, pins.get(bob));
  assert.throws(() => read(alice, null));
  await assert.rejects(catalog.prepare(alice));
  assert.throws(() => authority.sql("DELETE FROM ranking_weight_policies"), /immutable/);
  assert.throws(() => authority.sql("DELETE FROM ranking_public_weights"), /immutable/);
  authority.sql("DROP TRIGGER immutable_ranking_public_weights_UPDATE");
  authority.sql("UPDATE ranking_public_weights SET document='{}'");
  assert.throws(() => open().published(version));
});
