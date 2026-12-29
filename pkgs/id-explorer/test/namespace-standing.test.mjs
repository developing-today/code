import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl, verifyControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { chargeClaim, initializeStanding } from "../src/namespace-standing.mjs";
import { catalogDb } from "./catalog-db.mjs";

const [alice, bob, admin] = ["a", "b", "c"].map(c => "u-" + c.repeat(64));
const id = n => digest(Uint8Array.of(n));

function database(t) {
  const storage = catalogDb();
  t.after(storage.close);
  return new NamespaceAuthority(storage);
}

test("oracle: 64 per minute, independently per actor, with no fixed bucket rollover or total ownership cap", t => {
  const { sql, atomic } = database(t);
  initializeStanding(sql);
  const charge = (actor, now, policy) => atomic(() => chargeClaim(sql, actor, now, policy));
  for (let i = 0; i < 64; i++) charge(alice, 59_999);
  initializeStanding(sql);
  assert.throws(() => charge(alice, 60_000), { code: "rate-limit" });
  charge(bob, 60_000);
  assert.throws(() => charge(alice, 119_998), { code: "rate-limit" });
  charge(alice, 119_999);
  assert.throws(() => charge(alice, 119_998), { code: "rate-limit" });
  for (const policy of [{ limit: 0 }, { limit: 1.5 }, { windowMs: -1 }, { windowMs: Infinity },
    { limit: Number.MAX_SAFE_INTEGER + 1 }, { quota: 2 }, { standing: "good" }, null])
    assert.throws(() => charge(alice, 120_000, policy), { code: "rate-policy" });
  assert.equal(sql("SELECT count(*) AS n FROM namespace_claim_charges WHERE actor=?", alice)[0].n, 65);
});

test("oracle: every debit matches a per-account sliding window model across server policy changes", t => {
  const { sql, atomic } = database(t);
  initializeStanding(sql);
  const model = new Map([[alice, []], [bob, []]]);
  let now = 0, seed = 32495;
  for (let n = 0; n < 1000; n++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    now += seed % 9;
    const actor = seed & 16 ? alice : bob;
    const policy = { windowMs: 10 + (seed % 200), limit: 1 + (seed % 13) };
    const times = model.get(actor);
    const attempt = () => atomic(() => chargeClaim(sql, actor, now, policy));
    if (times.filter(at => at > now - policy.windowMs).length < policy.limit) {
      attempt();
      times.push(now);
    } else assert.throws(attempt, { code: "rate-limit" });
  }
  for (const [actor, times] of model) {
    const rows = sql("SELECT charged FROM namespace_claim_charges WHERE actor=? ORDER BY charged", actor);
    assert.deepEqual(rows.map(row => row.charged), times);
  }
});

async function fixture(t, limit = 2) {
  const authority = database(t);
  const clock = { now: Date.UTC(2026, 11, 20) };
  t.mock.method(Date, "now", () => clock.now);
  const pins = new Map(), keys = new Map(), roots = new Map();
  for (const actor of [alice, bob, admin]) {
    const key = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", key.publicKey)).toString("hex"));
    keys.set(actor, key);
    roots.set(actor, await authority.primary(actor));
  }
  const options = {
    bulkPolicy: { limit, windowMs: 1000 },
    normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
    evidence: (actor, normalized, skeleton) => ({
      actor, normalized, skeleton, owner: actor, classification: "public", ceiling: "public",
      issued: clock.now, expires: clock.now + 10_000, standing: "good", gate: "standard",
      minAgeMs: 0, minActivity: 1, verification: null,
    }),
  };
  const claims = new NamedClaims(authority, options);
  const sources = new Map();
  const control = new NamespaceControl(authority, {
    key: actor => pins.get(actor), ceiling: () => "public", operator: actor => actor === admin,
    standingEvidence: (...args) => sources.get(args[2]) === JSON.stringify(args),
  });
  async function submit(actor, namespace, data, operation = "standing", at = clock.now) {
    const { era } = control.inspect(namespace, actor);
    const signed = await signControl(keys.get(actor).privateKey, { schema: "id.namespace.control/v1",
      actor, namespace, era, operation, at, nonce: crypto.randomUUID(), data });
    return control.commit(signed);
  }
  function fact(account, namespace, name, at = clock.now) {
    const { era } = control.inspect(namespace, admin);
    const evidence = id(sources.size + 1);
    sources.set(evidence, JSON.stringify([account, name, evidence, namespace, era, at]));
    return { account, fact: name, evidence, delta: name === "lost-dispute" ? -1 : 1 };
  }
  return { authority, sql: authority.sql, keys, clock, roots, claims, options, submit, fact };
}

test("oracle: only committed new claims consume capacity, including concurrent different spellings", async t => {
  const { authority, sql, claims, clock, options } = await fixture(t);
  const first = await claims.claim(alice, "Studio");
  assert.deepEqual(await claims.claim(alice, "STUDIO"), first);
  await assert.rejects(claims.claim(bob, "Studio"), { code: "taken" });
  await assert.rejects(claims.claim(alice, "admin"), { code: "reserved" });
  sql(`CREATE TRIGGER failed_claim BEFORE INSERT ON namespace_spelling
    BEGIN SELECT RAISE(ABORT,'insertion failed'); END`);
  await assert.rejects(claims.claim(alice, "other"), /insertion failed/);
  sql("DROP TRIGGER failed_claim");
  assert.deepEqual(sql("SELECT actor FROM namespace_claim_charges"), [{ actor: alice }]);
  const restarted = new NamedClaims(authority, options);
  const attempts = await Promise.allSettled([claims.claim(alice, "one"), restarted.claim(alice, "two")]);
  assert.equal(attempts.filter(row => row.status === "fulfilled").length, 1);
  assert.equal(attempts.find(row => row.status === "rejected").reason.code, "rate-limit");
  assert.deepEqual(await restarted.claim(alice, "studio"), first);
  await restarted.claim(bob, "other");
  clock.now += 1000;
  await restarted.claim(alice, "three");
  assert.equal(sql("SELECT count(*) AS n FROM named_namespace_claims WHERE actor=?", alice)[0].n, 3);
});

test("oracle: only signed operator facts with bound evidence and the prescribed direction enter the append-only history", async t => {
  const { roots, keys, claims, submit, fact, sql, clock } = await fixture(t, 1);
  const primary = roots.get(alice), namespace = primary.genesis.id;
  const good = fact(alice, namespace, "age");
  await assert.rejects(submit(alice, namespace, good), { code: "standing" });
  for (const bad of [{ ...good, delta: 2 }, { ...good, delta: -1 }, { ...good, score: 99 },
    { ...good, evidence: id(99) }, { ...good, fact: "activity" }, { ...good, account: bob },
    fact(alice, namespace, "quota")])
    await assert.rejects(submit(admin, namespace, bad), { code: "standing" });
  assert.equal(sql("SELECT count(*) AS n FROM namespace_controls")[0].n, 0);
  for (const name of ["age", "activity", "verification", "good-use", "lost-dispute"]) {
    const data = name === "age" ? good : fact(alice, namespace, name);
    const { id: command, signed, receipt, outcome } = await submit(admin, namespace, data);
    assert.deepEqual(outcome, data);
    assert.ok(await verifyControl(keys.get(admin).publicKey, signed));
    assert.ok(await verifyActionReceipt(receipt, primary.claim.event.home));
    const [row] = sql("SELECT * FROM namespace_standing WHERE command=?", command);
    assert.equal(row.operator, admin);
    assert.equal(row.era, primary.proof.id);
    assert.equal(row.evidence, data.evidence);
    assert.equal(row.delta, name === "lost-dispute" ? -1 : 1);
    await assert.rejects(submit(admin, namespace, data), { code: "standing" });
    clock.now++;
  }
  const stale = clock.now - 3;
  await assert.rejects(submit(admin, namespace, fact(alice, namespace, "activity", stale), "standing", stale),
    { code: "standing" });
  assert.equal(sql("SELECT count(*) AS n FROM namespace_controls")[0].n, 5);
  assert.throws(() => sql("UPDATE namespace_standing SET delta=1"), /immutable standing fact/);
  assert.throws(() => sql("DELETE FROM namespace_standing"), /immutable standing fact/);
  await claims.claim(alice, "still-eligible");
  await assert.rejects(claims.claim(alice, "same-window"), { code: "rate-limit" });
  clock.now += 1000;
  await claims.claim(alice, "no-total-quota");
});

test("oracle: a former holder requires a verified lost dispute, and transferring never refunds a charge", async t => {
  const { submit, claims, fact } = await fixture(t, 1);
  const name = await claims.claim(alice, "Studio");
  const namespace = name.genesis.id;
  const offer = await submit(alice, namespace, { recipient: bob }, "offer");
  await submit(bob, namespace, { offer: offer.id }, "accept");
  const loss = fact(alice, namespace, "lost-dispute");
  await assert.rejects(submit(admin, namespace, { ...loss, delta: 1 }), { code: "standing" });
  await assert.rejects(submit(admin, namespace, { ...loss, evidence: id(99) }), { code: "standing" });
  await assert.rejects(submit(admin, namespace, fact(alice, namespace, "good-use")), { code: "standing" });
  await assert.rejects(submit(admin, namespace, fact(admin, namespace, "lost-dispute")), { code: "standing" });
  assert.deepEqual((await submit(admin, namespace, loss)).outcome, loss);
  await assert.rejects(claims.claim(alice, "new"), { code: "rate-limit" });
  await claims.claim(bob, "already-holds-one");
});
