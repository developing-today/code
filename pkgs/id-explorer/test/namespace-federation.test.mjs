import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceFederation, verifyOrigin } from "../src/namespace-federation.mjs";
import { GlobalRegistry, approveHome, registerLocal } from "../src/namespace-global.mjs";
import { MirrorSignals } from "../src/namespace-mirror-signals.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { catalogRoot } from "../src/namespace-state.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [alice, bob] = ["a", "b"].map(c => "u-" + c.repeat(64));
const registry = id(1), group = "group:" + id(2);
const normalize = raw => {
  const normalized = raw.normalize("NFC").toLowerCase();
  return { raw, normalized, skeleton: normalized.replace(/0/g, "o") };
};
const genesis = receipt => JSON.parse(new TextDecoder().decode(receipt.genesis.bytes));
const denied = op => assert.rejects(op, { code: "federation" });

async function signer() {
  const { privateKey, publicKey } = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const key = Buffer.from(await crypto.subtle.exportKey("raw", publicKey)).toString("hex");
  return { privateKey, key };
}

async function fixture(t, foreignName = "STUDIO") {
  const clock = { now: Date.UTC(2026, 1, 2) };
  t.mock.method(Date, "now", () => clock.now);
  async function site(raw, verified) {
    const db = catalogDb();
    t.after(db.close);
    const authority = new NamespaceAuthority(db);
    const primary = await authority.primary(alice);
    const claims = new NamedClaims(authority, {
      normalize, evidence(actor, normalized, skeleton) {
        const stamp = { actor, normalized, skeleton, issued: clock.now, expires: clock.now + 1000 };
        return { ...stamp, owner: actor, classification: normalized === "hidden" ? "private" : "public",
          ceiling: "private", standing: "good", gate: "standard", minAgeMs: 0, minActivity: 1,
          verification: verified ? { ...stamp, kind: "project", reference: id(7) } : null };
      },
    });
    const named = await claims.claim(alice, raw);
    return { authority, claims, primary, named, home: primary.claim.event.home, ns: named.genesis.id };
  }
  const local = await site("Studio", false);
  const foreign = await site(foreignName, true);
  const operators = await Promise.all([signer(), signer()]);
  const db = catalogDb();
  t.after(db.close);
  const global = new GlobalRegistry(new NamespaceAuthority(db), {
    registry, operators: operators.map(s => s.key), threshold: 2, normalize,
  });
  const pins = new Set([foreign.home]), calls = [];
  const rank = candidates => {
    calls.push(candidates);
    return [...candidates].reverse();
  };
  const create = overrides => new NamespaceFederation(local.authority, {
    normalize, pin: home => pins.has(home), registry: global, rank, ...overrides,
  });
  const federation = create();
  async function submit(server = foreign, namespace = server.ns, previous = null) {
    const entry = await registerLocal(server.authority, { registry, namespace, normalize,
      sequence: (previous?.entry.current.sequence ?? 0) + 1, previous: previous?.id ?? null,
      expires: clock.now + 86_400_000, active: true });
    const approvals = await Promise.all(operators.map(op => approveHome(op.privateKey, op.key, entry)));
    return global.submit(entry, approvals);
  }
  return { local, foreign, global, create, federation, clock, calls, submit, pins };
}

test("stable genesis binds home and creator independently of colliding public IDs and signed strings", async t => {
  const { local, foreign } = await fixture(t);
  assert.notEqual(local.primary.genesis.id, foreign.primary.genesis.id);
  assert.notEqual(local.ns, foreign.ns);
  for (const receipt of [foreign.primary, foreign.named]) {
    const g = genesis(receipt), { claim } = receipt;
    const origin = await verifyOrigin(foreign.home, g, claim, normalize);
    assert.equal(origin.namespace, receipt.genesis.id);
    assert.equal(origin.owner, alice);
    assert.equal(origin.proof, receipt.proof.id);
    assert.equal(origin.classification, "public");
    await denied(verifyOrigin(local.home, g, claim, normalize));
    await denied(verifyOrigin(foreign.home, { ...g, creator: bob }, claim, normalize));
    await denied(verifyOrigin(foreign.home, { ...g, metadata: 0 }, claim, normalize));
    const changed = structuredClone(claim);
    changed.event.actor = bob;
    await denied(verifyOrigin(foreign.home, g, changed, normalize));
    const forged = structuredClone(claim);
    forged.receipt.signature = "0".repeat(128);
    await denied(verifyOrigin(foreign.home, g, forged, normalize));
  }
  const { named } = foreign;
  await denied(verifyOrigin(foreign.home, genesis(named), named.claim, raw => ({ ...normalize(raw), skeleton: "different" })));
  const altered = { ...genesis(named), nonce: "f".repeat(64) };
  await denied(verifyOrigin(foreign.home, altered, named.claim, normalize));
});

test("home and mirror count the same Unicode scalars in a normalized namespace", async t => {
  // A Deseret letter uses two UTF-16 units and the decomposed accent combines under NFC.
  const { foreign, global, federation, submit } = await fixture(t, "\u{10400}e\u0301x");
  const proof = await submit();
  await federation.recognize(proof.entry, proof);
  const trust = { normalize, ceiling: () => "public", eligible: () => true, exists: () => false };
  const home = await new NamespaceSignals(foreign.authority, trust).read(foreign.ns, bob);
  const mirror = await new MirrorSignals(federation, global, trust).read(foreign.ns, bob);
  assert.equal(home.normalized, "\u{10428}éx");
  assert.equal(mirror.normalized, home.normalized);
  assert.equal(home.nameLength, 3);
  assert.equal(mirror.length, home.nameLength);
  assert.equal(home.reverts, 0);
  assert.equal(mirror.reverts, null);
});

test("explicit resolution bypasses ranking and colliding claims remain distinct after restart", async t => {
  const { local, foreign, global, create, federation, calls, submit } = await fixture(t);
  const proof = await submit();
  assert.equal(await federation.resolve({ raw: "Studio", home: foreign.home }, "public"), null);
  const [discovered] = await global.discover("studio");
  assert.deepEqual(discovered, proof);
  const mirror = await federation.recognize(discovered.entry, discovered);
  assert.equal(mirror.readOnly, true);
  assert.equal(mirror.registration, proof.id);
  assert.equal(mirror.proof, foreign.named.proof.id);
  assert.deepEqual(mirror.provenance.claim, foreign.named.claim);
  assert.deepEqual(mirror.provenance.genesis, genesis(foreign.named));
  assert.equal(catalogRoot(local.authority.sql, foreign.ns), null);
  const restart = create();
  assert.deepEqual(await restart.recognize(proof.entry, proof), mirror);
  assert.equal((await restart.resolve("STUDIO", "public")).namespace, local.ns);
  assert.equal((await restart.resolve({ raw: "STUDIO", home: local.home }, "public")).namespace, local.ns);
  assert.equal((await restart.resolve(local.ns, "public")).readOnly, false);
  for (const key of [foreign.ns, "StuDio@" + foreign.home, { raw: "studio", home: foreign.home }])
    assert.deepEqual(await restart.resolve(key, "public"), mirror);
  assert.equal(await restart.resolve({ raw: "studio", home: "f".repeat(64) }, "public"), null);
  await denied(restart.resolve("studio@invalid", "public"));
  await denied(restart.resolve({ raw: "studio", home: local.home, other: true }, "public"));
  assert.equal(calls.length, 0);
  const ranked = await restart.global("studio", "public");
  assert.deepEqual(ranked.map(row => row.namespace), [foreign.ns, local.ns]);
  assert.equal(calls.length, 1);
  assert.ok(Object.isFrozen(calls[0]));
  assert.ok(Object.isFrozen(ranked[0].provenance.registration.entry.current));
  assert.throws(() => { ranked[0].owner = bob; });
  for (const rank of [a => [a[0]], a => [a[0], a[0]], a => [a[0], { ...a[1], owner: bob }]])
    await denied(create({ rank }).global("studio", "public"));
  assert.equal(local.authority.sql("SELECT count(*) AS n FROM namespace_mirrors")[0].n, 1);
  assert.throws(() => local.authority.sql("DELETE FROM namespace_mirrors"), /immutable/);
  const primary = await submit(foreign, foreign.primary.genesis.id);
  await restart.recognize(primary.entry, primary);
  assert.equal((await restart.resolve(alice, "public")).namespace, local.primary.genesis.id);
  assert.equal((await restart.resolve(alice + "@" + foreign.home, "public")).namespace, foreign.primary.genesis.id);
});

test("home pins, current approval, classification and expiry are checked independently", async t => {
  const { local, foreign, submit, pins, federation, create, clock } = await fixture(t);
  const proof = await submit();
  const own = await submit(local);
  pins.add(local.home);
  await denied(federation.recognize(own.entry, own));
  pins.delete(foreign.home);
  await denied(federation.recognize(proof.entry, proof));
  await denied(create({ pin: async () => true }).recognize(proof.entry, proof));
  pins.add(foreign.home);
  const privateClaim = await foreign.claims.claim(alice, "hidden");
  await assert.rejects(submit(foreign, privateClaim.genesis.id));
  const hidden = await local.claims.claim(alice, "hidden");
  assert.equal(await federation.resolve(hidden.genesis.id, "internal"), null);
  assert.deepEqual(await federation.global("hidden", "public"), []);
  assert.equal((await federation.resolve("hidden", "private")).namespace, hidden.genesis.id);
  for (const key of ["entry", "approvals"]) {
    const bad = structuredClone(proof);
    if (key === "entry") bad.entry.current.owner = bob;
    else bad.approvals.pop();
    await assert.rejects(federation.recognize(bad.entry, bad));
  }
  // The client cannot replace a validated object while WebCrypto yields.
  const supplied = structuredClone(proof);
  const pending = federation.recognize(supplied.entry, supplied);
  supplied.entry.current.owner = bob;
  assert.equal((await pending).owner, alice);
  assert.equal(await federation.resolve(foreign.ns, "bogus"), null);
  const revoked = create({ rank(candidates) {
    pins.delete(foreign.home);
    return candidates;
  } });
  await denied(revoked.global("studio", "public"));
  assert.equal(await federation.resolve(foreign.ns, "public"), null);
  pins.add(foreign.home);
  clock.now = proof.entry.current.expires;
  assert.equal(await federation.resolve(foreign.ns, "public"), null);
  assert.deepEqual((await federation.global("studio", "public")).map(r => r.namespace), [local.ns]);
});

test("a signed group transfer supersedes the old owner and verification without rewriting genesis", async t => {
  const { submit, foreign, federation, local, clock } = await fixture(t);
  const first = await submit();
  const before = await federation.recognize(first.entry, first);
  assert.equal(before.claimClass, "verified");
  await foreign.authority.primary(bob);
  const keys = new Map([[alice, await signer()], [bob, await signer()]]);
  const control = new NamespaceControl(foreign.authority, {
    key: actor => keys.get(actor).key, ceiling: () => "public",
    groupExists: principal => principal === group,
    membership: (principal, actor, op) => principal === group && actor === bob && op === "accept" ? id(10) : null,
  });
  async function command(actor, operation, data) {
    return control.commit(await signControl(keys.get(actor).privateKey, {
      schema: "id.namespace.control/v1", actor, namespace: foreign.ns, era: before.era, operation,
      at: clock.now, nonce: crypto.randomUUID(), data,
    }));
  }
  const offer = await command(alice, "offer", { recipient: group });
  const move = await command(bob, "accept", { offer: offer.id });
  clock.now++;
  const next = await submit(foreign, foreign.ns, first);
  assert.equal(await federation.resolve(foreign.ns, "public"), null);
  const after = await federation.recognize(next.entry, next);
  assert.equal(after.owner, group);
  assert.equal(after.era, move.outcome.era);
  assert.equal(after.claimClass, "standard");
  assert.deepEqual(after.provenance.genesis, before.provenance.genesis);
  assert.equal(after.provenance.claim.event.actor, alice);
  await assert.rejects(federation.recognize(first.entry, first));
  assert.deepEqual(await federation.resolve(foreign.ns, "public"), after);
  assert.equal(local.authority.sql("SELECT count(*) AS n FROM namespace_mirrors")[0].n, 2);
});

test("restored mirror content must exactly match the approved graph commitment", async t => {
  const { submit, foreign, local, federation, create } = await fixture(t);
  const proof = await submit();
  await federation.recognize(proof.entry, proof);
  const { sql } = local.authority;
  sql("DROP TRIGGER immutable_mirror_UPDATE");
  const altered = structuredClone(proof);
  altered.entry.current.owner = bob;
  sql("UPDATE namespace_mirrors SET record=?", JSON.stringify(altered));
  const restart = create();
  await denied(restart.resolve(foreign.ns, "public"));
  await denied(restart.global("studio", "public"));
});
