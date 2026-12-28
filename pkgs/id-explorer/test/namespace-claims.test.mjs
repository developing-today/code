import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { graphRecord, NamespaceAuthority, verifyNamedClaim, verifyPrimaryClaim } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const source = n => digest(Uint8Array.of(n));
// Deliberately small test alphabet. The production Unicode adapter has a
// separate integration test. Here the oracle is the account SQL and proof.
function normalize(raw) {
  if (!raw) throw new Error("private normalizer detail");
  const normalized = raw.normalize("NFC").toLowerCase();
  return { raw, normalized, skeleton: normalized.replace(/[0ö]/g, "o") };
}

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const first = await authority.primary(alice);
  await authority.primary(bob);
  const state = { classification: "public", gate: "standard", ceiling: "public", verified: false };
  function evidence(actor, normalized, skeleton) {
    const { classification, gate, ceiling, verified } = state;
    const stamp = { actor, normalized, skeleton, issued: Date.now(), expires: Date.now() + 60000 };
    return { ...stamp, owner: actor, classification, gate, ceiling, minAgeMs: 1000, minActivity: 2,
      standing: "good", verification: verified ? { ...stamp, kind: "project", reference: source(99) } : null };
  }
  const options = { normalize, evidence };
  const claims = new NamedClaims(authority, options);
  const restart = () => new NamedClaims(new NamespaceAuthority(storage), options);
  const count = () => authority.sql("SELECT count(*) AS n FROM named_namespace_claims")[0].n;
  return { claims, authority, first, options, state, restart, count };
}

test("first eligible arrival wins, a lost response returns the original signed spelling after restart", async t => {
  const { claims, authority, first, options, restart, count } = await fixture(t);
  await assert.rejects(claims.claim("u-" + "c".repeat(64), "Café"), { code: "forbidden" });
  await assert.rejects(claims.claim(alice, ""), { code: "name" });
  const concurrent = new NamedClaims(authority, options);
  const [winner, loser, retry] = await Promise.allSettled([
    claims.claim(alice, "Cafe\u0301"), concurrent.claim(bob, "CAFÉ"), claims.claim(alice, "café"),
  ]);
  assert.equal(winner.status, "fulfilled");
  assert.equal(loser.reason.code, "taken");
  assert.deepEqual(retry.value, winner.value);
  assert.equal(count(), 1);
  const { claim, genesis, proof } = winner.value;
  assert.deepEqual(await restart().claim(alice, "Café"), winner.value);
  assert.deepEqual(await restart().resolve("CAFÉ", "public"), winner.value);
  assert.deepEqual(await restart().resolve(genesis.id, "public"), winner.value);
  assert.equal(claim.event.namespace, genesis.id);
  assert.equal(claim.event.authority, first.genesis.id);
  assert.equal(claim.event.actor, alice);
  assert.equal(claim.event.raw, "Cafe\u0301");
  assert.equal(claim.event.normalized, "café");
  assert.equal(claim.event.claimClass, "standard");
  assert.ok(!Object.hasOwn(claim.event, "verification"));
  assert.equal(descriptor(genesis.file), genesis.id);
  assert.equal(descriptor(proof.file), proof.id);
  assert.equal(digest(genesis.bytes), genesis.file.hash);
  assert.equal(digest(proof.bytes), proof.file.hash);
  const entity = JSON.parse(new TextDecoder().decode(genesis.bytes));
  assert.match(entity.nonce, /^[a-f0-9]{64}$/);
  assert.deepEqual(Object.keys(entity), ["schema", "home", "creator", "primary", "nonce"]);
  assert.ok(await verifyNamedClaim(claim, first.claim.event.home));
  assert.equal(await verifyPrimaryClaim(claim, first.claim.event.home), false);
  assert.equal(await verifyNamedClaim(first.claim, first.claim.event.home), false);
  assert.equal(await verifyNamedClaim(claim, "0".repeat(64)), false);
  for (const patch of [{ actor: bob }, { authority: source(1) }, { classification: "private" },
    { raw: "café" }, { normalized: "fake" }, { skeleton: "fake" }, { timestamp: 1 },
    { verification: source(2) }, { claimClass: "verified" }]) {
    assert.equal(await verifyNamedClaim({ ...claim, event: { ...claim.event, ...patch } }, first.claim.event.home), false);
  }
});

test("the skeleton screen rechecks both age and deduplicated server activity before commit", async t => {
  let clock = 10000;
  t.mock.method(Date, "now", () => clock);
  const { claims, authority, state, count, restart } = await fixture(t);
  const original = await claims.claim(alice, "Orbit");
  const id = original.genesis.id;
  assert.ok(claims.recordActivity(id, source(1)));
  assert.equal(restart().recordActivity(id, source(1)), false);
  clock += 1000;
  const early = await claims.claim(bob, "0rbit");
  const sign = authority.namedReceipt.bind(authority);
  authority.namedReceipt = async (...args) => {
    const record = await sign(...args);
    claims.recordActivity(id, source(2));
    return record;
  };
  await assert.rejects(claims.claim(bob, "Örbit"), { code: "verification" });
  assert.equal(count(), 2);
  assert.deepEqual(await restart().resolve("0rbit", "public"), early);
  state.verified = true;
  const approved = await claims.claim(bob, "Örbit");
  assert.equal(approved.claim.event.claimClass, "verified");
  assert.equal(approved.claim.event.verification, source(99));
  assert.equal(approved.claim.event.skeleton, original.claim.event.skeleton);
  assert.notEqual(approved.genesis.id, early.genesis.id);
  assert.deepEqual(await restart().resolve(approved.genesis.id, "public"), approved);
  const recent = await claims.claim(alice, "Book");
  claims.recordActivity(recent.genesis.id, source(3));
  claims.recordActivity(recent.genesis.id, source(4));
  state.verified = false;
  const young = await claims.claim(bob, "B00k");
  assert.equal(young.claim.event.claimClass, "standard");
});

test("authority changes across signing cause a fresh receipt or refusal and both lookup paths enforce ceilings", async t => {
  const { claims, authority, state, count } = await fixture(t);
  const sign = authority.namedReceipt.bind(authority);
  let signatures = 0;
  authority.namedReceipt = async (...args) => {
    const proposal = await sign(...args);
    signatures++;
    if (signatures === 1) Object.assign(state, { classification: "private", ceiling: "private" });
    return proposal;
  };
  const record = await claims.claim(alice, "Team");
  assert.equal(signatures, 2);
  assert.equal(record.claim.event.classification, "private");
  for (const key of [record.genesis.id, "TEAM"]) {
    for (const ceiling of [undefined, "bogus", "public", "internal"])
      await assert.rejects(claims.resolve(key, ceiling), { code: "not-found" });
    assert.deepEqual(await claims.resolve(key, "private"), record);
    assert.deepEqual(await claims.resolve(key, "sensitive"), record);
  }
  authority.namedReceipt = async (...args) => {
    const proposal = await sign(...args);
    state.gate = "reserved";
    return proposal;
  };
  await assert.rejects(claims.claim(bob, "Held"), { code: "reserved" });
  assert.equal(count(), 1);
  state.gate = "standard";
  authority.namedReceipt = async (...args) => {
    const proposal = await sign(...args);
    state.classification = state.classification === "public" ? "internal" : "public";
    return proposal;
  };
  await assert.rejects(claims.claim(bob, "Flapping"), { code: "retry" });
  assert.equal(count(), 1);
});

test("immutable graph evidence detects even storage damage with a recomputed proof hash", async t => {
  const { claims, authority, restart } = await fixture(t);
  const { claim, genesis } = await claims.claim(alice, "Studio");
  const { sql } = authority;
  assert.throws(() => sql("DELETE FROM named_namespace_claims"), /immutable/);
  assert.throws(() => sql("UPDATE named_namespace_claims SET actor=?", bob), /immutable/);
  sql("DROP TRIGGER immutable_named_claim_update");
  const damaged = { ...claim, event: { ...claim.event, raw: "studio" } };
  sql("UPDATE named_namespace_claims SET claim=?,claim_id=?", JSON.stringify(damaged), graphRecord(damaged).id);
  await assert.rejects(restart().resolve(genesis.id, "public"), { code: "evidence" });
});

test("the same eligible account may hold many independent namespaces without a quota", async t => {
  const { claims, count } = await fixture(t);
  const items = await Promise.all(Array.from({ length: 32 }, (_, i) => claims.claim(alice, "studio-" + i)));
  assert.equal(count(), 32);
  assert.equal(new Set(items.map(result => result.genesis.id)).size, 32);
});

test("a stamp minted across a clock tick is current, an expired commit stamp is refused", async t => {
  let now = 1000;
  t.mock.method(Date, "now", () => now);
  const { authority, options, count } = await fixture(t);
  let reads = 0;
  const claims = new NamedClaims(authority, { ...options, evidence(...args) {
    now++;
    const stamp = options.evidence(...args);
    if (++reads === 4) stamp.expires = now;
    return stamp;
  } });
  assert.equal((await claims.claim(alice, "new")).claim.event.timestamp, 1001);
  await assert.rejects(claims.claim(alice, "expired"), { code: "evidence" });
  assert.equal(reads, 4);
  assert.equal(count(), 1);
});

async function authenticated(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage), authority = accounts.namespaces;
  await authority.primary(alice);
  await authority.primary(bob);
  assert.ok(accounts.links.join(alice, bob));
  const origin = "https://example.test";
  const make = (token, site = origin, method = "POST") => new Request(origin + "/claim", {
    method, headers: { origin: site, cookie: "__Host-launchpad=" + token.repeat(64) },
  });
  const a = make("a"), b = make("b");
  const hash = await accounts.session(a);
  authority.sql("INSERT INTO web_sessions VALUES(?,?,?),(?,?,?)",
    hash, alice, Date.now() + 60000, await accounts.session(b), bob, Date.now() + 60000);
  const claims = new NamedClaims(authority, { normalize, evidence(actor, normalized, skeleton) {
    return { actor, normalized, skeleton, issued: Date.now(), expires: Date.now() + 30000,
      owner: actor, standing: "good", classification: "public", ceiling: "public", minActivity: 1,
      minAgeMs: 0, gate: "standard", verification: null };
  } });
  const claim = request => claims.claimForSession(accounts, request, "Field");
  return { claims, authority, claim, a, b, make, hash, accounts };
}

test("the catalog derives the selected actor and refuses cross-site, guest and foreign sessions", async t => {
  const { claim, accounts, a, make, hash, claims } = await authenticated(t);
  for (const request of [make("c"), make("a", "https://other.test"), make("a", undefined, "GET")])
    await assert.rejects(claim(request), { code: "session" });
  const other = await authenticated(t);
  await assert.rejects(claims.claimForSession(other.accounts, a, "Field"), { code: "session" });
  assert.equal(accounts.links.choose(hash, alice, bob), true);
  assert.equal((await claim(a)).claim.event.actor, bob);
});

test("lost authority during signing leaves no name or charge and the next eligible session wins", async t => {
  for (const change of ["remove", "expire", "switch"]) {
    const { claim, authority, accounts, hash, a, b } = await authenticated(t);
    const sign = authority.namedReceipt.bind(authority);
    let ready, resume;
    const started = new Promise(resolve => { ready = resolve; });
    const finish = new Promise(resolve => { resume = resolve; });
    t.mock.method(authority, "namedReceipt", async (...args) => {
      const proposal = await sign(...args);
      if (args[0] === alice) { ready(); await finish; }
      return proposal;
    });
    const attempt = claim(a);
    await started;
    const next = claim(b);
    if (change === "remove") authority.sql("DELETE FROM web_sessions WHERE hash=?", hash);
    if (change === "expire") authority.sql("UPDATE web_sessions SET expires=0 WHERE hash=?", hash);
    if (change === "switch") assert.equal(accounts.links.choose(hash, alice, bob), true);
    resume();
    await assert.rejects(attempt, { code: "session" });
    const winner = await next;
    assert.equal(winner.claim.event.actor, bob);
    assert.deepEqual(await claim(b), winner);
    assert.deepEqual(authority.sql("SELECT actor FROM namespace_claim_charges"), [{ actor: bob }]);
    assert.deepEqual(authority.sql("SELECT actor FROM named_namespace_claims"), [{ actor: bob }]);
  }
});

test("a session lost while verifying an existing receipt cannot collect it", async t => {
  const { claim, authority, hash, a } = await authenticated(t);
  const first = await claim(a);
  const transaction = authority.atomic;
  t.mock.method(authority, "atomic", fn => {
    const result = transaction(fn);
    if (result?.existing) authority.sql("DELETE FROM web_sessions WHERE hash=?", hash);
    return result;
  });
  await assert.rejects(claim(a), { code: "session" });
  assert.deepEqual(authority.sql("SELECT id FROM named_namespace_claims"), [{ id: first.genesis.id }]);
});
