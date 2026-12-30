import test from "node:test";
import assert from "node:assert/strict";
import { digest } from "../graph/pack.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CanonicalNamespaces } from "../src/namespace-canonical.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { catalogRoot } from "../src/namespace-state.mjs";
import { catalogDb } from "./catalog-db.mjs";

const [alice, bob, operator, reporter] = ["a", "b", "c", "d"].map(c => "u-" + c.repeat(64));
const id = n => digest(Uint8Array.of(n));
const day = 86_400_000;
const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase().replace(/[0ö]/g, "o") });

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const clock = { now: 10000 };
  t.mock.method(Date, "now", () => clock.now);
  const authority = new NamespaceAuthority(storage), keys = new Map(), pins = new Map();
  for (const actor of [alice, bob, operator, reporter]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    keys.set(actor, pair.privateKey);
    await authority.primary(actor);
  }
  const primary = (await authority.primary(alice)).genesis.id;
  const claims = new NamedClaims(authority, { normalize, evidence(actor, normalized, skeleton) {
    const stamp = { actor, normalized, skeleton, issued: clock.now, expires: clock.now + day };
    return { ...stamp, owner: actor, standing: "good", gate: "standard", minAgeMs: 0, minActivity: 2,
      classification: normalized === "studiö" ? "private" : "public", ceiling: "private",
      verification: { ...stamp, kind: "project", reference: id(9) } };
  } });
  const ns = (await claims.claim(alice, "Studio")).genesis.id;
  const available = new Set([id(1), id(2)]), activity = new Map();
  const trust = {
    normalize, key: actor => pins.get(actor), operator: actor => actor === operator,
    ceiling: actor => actor === operator ? "private" : "public",
    eligible: () => true, exists: target => available.has(target), activity: source => activity.get(source),
    disputeEvidence: () => true, publicText: () => true, succession: () => true,
    merge: () => true, mergeAppeal: () => true,
  };
  const control = new NamespaceControl(authority, trust), delegates = new NamespaceDelegates(authority, trust);
  const signals = new NamespaceSignals(authority, trust);
  async function command(actor, operation, data, namespace = ns) {
    const era = catalogRoot(authority.sql, namespace).era;
    return control.commit(await signControl(keys.get(actor), {
      schema: "id.namespace.control/v1", actor, namespace, era, operation, data,
      nonce: crypto.randomUUID(), at: clock.now,
    }));
  }
  async function act(actor, fields = {}, namespace = ns, canonical = null) {
    const { owner, era } = canonical ? canonical.namespace(namespace) : control.inspect(namespace, operator);
    const publication = { operation: "publish", path: "text", version: "", target: id(1) };
    return (canonical ?? delegates).commit(await signNamespaceAction(keys.get(actor), {
      schema: "id.namespace.action/v1", actor, owner, namespace, era, grant: null, at: clock.now,
      nonce: crypto.randomUUID(), ...(fields.operation ? {} : publication), ...fields,
    }));
  }
  return { ns, primary, clock, authority, trust, signals, command, act, claims, available, activity };
}

test("publication age survives transfer while the active era starts with zero edits and no inherited verification", async t => {
  const { ns, clock, signals, command, act, activity, claims } = await fixture(t);
  const initial = await signals.read(ns, bob);
  assert.equal(initial.firstPublished, null);
  assert.equal(initial.verified, true);
  clock.now = 11000;
  const grant = await act(alice, { operation: "grant", area: {
    namespace: ns, prefix: "text", recipient: bob, role: "publish", start: clock.now,
  } });
  clock.now = 12000;
  const published = await act(bob, { grant: grant.id });
  await act(alice, { operation: "revoke", target: grant.id });
  const offer = await command(alice, "offer", { recipient: bob });
  clock.now = 13000;
  const accepted = await command(bob, "accept", { offer: offer.id });
  const clean = await signals.read(ns, bob);
  assert.equal(clean.edits, 0);
  assert.equal(clean.verified, false);
  assert.equal(clean.era, accepted.outcome.era);
  assert.equal(clean.eras[0].ended, 13000);
  assert.equal(clean.eras[1].started, 13000);
  assert.equal(clean.eras[1].reason, "transfer");
  clock.now = 14000;
  await act(bob);
  for (const source of [id(4), id(5), id(6)]) claims.recordActivity(ns, source);
  const stamp = { namespace: ns, era: initial.era, classification: "public", timestamp: 12500 };
  activity.set(id(4), { ...stamp, source: id(4) });
  activity.set(id(5), { ...stamp, source: id(5), timestamp: 13900 }); // outside the asserted era
  const facts = await signals.read(ns, bob);
  assert.equal(facts.ageMs, 2000);
  assert.equal(facts.latestEdit, 14000);
  assert.deepEqual(facts.activity, [14000]);
  assert.deepEqual(facts.eras[0].activity, [12000, 12500]);
  assert.equal(facts.eras[0].edits, 1);
  assert.equal(facts.edits, 1);
  assert.throws(() => facts.eras[0].editTimes.push(42));
  for (const value of [bob, alice, grant.id, published.id, id(1)]) assert.ok(!JSON.stringify(facts).includes(value));
  assert.equal(await signals.provenance(ns, alice), null);
  const page = await signals.provenance(ns, operator, { limit: 3 });
  const rest = await signals.provenance(ns, operator, { after: page.next });
  assert.equal(rest.next, null);
  const all = [...page.items, ...rest.items];
  assert.deepEqual(all.map(row => row.operation).sort(), ["accept","claim","grant","offer","publish","publish","revoke"]);
  assert.equal(all.find(row => row.id === published.id).authority, grant.id);
  assert.equal(all.find(row => row.id === accepted.id).nextEra, clean.era);
  assert.ok(all.every(row => row.actor && row.authority && row.timestamp && row.status === "verified"));
});

test("lookalike counts honor the current reader and candidate eligibility without listing peers", async t => {
  const { ns, claims, signals, trust } = await fixture(t);
  const publicId = (await claims.claim(bob, "Studi0")).genesis.id;
  const hiddenId = (await claims.claim(bob, "Studiö")).genesis.id;
  assert.equal(await signals.read(hiddenId, alice), null);
  assert.deepEqual((await signals.read(ns, alice)).similarity, { sameSpelling: 0, lookalikes: 1 });
  assert.deepEqual((await signals.read(ns, operator)).similarity, { sameSpelling: 0, lookalikes: 2 });
  trust.eligible = key => key !== publicId;
  assert.equal((await signals.read(ns, alice)).similarity.lookalikes, 0);
  assert.equal(await signals.read(publicId, alice), null);
  const unlisted = signals.read(ns, bob);
  trust.eligible = undefined;
  assert.equal(await unlisted, null);
  assert.equal(await signals.read(ns, bob), null);
  trust.eligible = () => true;
  const pending = signals.read(hiddenId, operator);
  trust.ceiling = () => "public";
  assert.equal(await pending, null);
  assert.equal(await signals.provenance(ns, operator), null);
});

test("control and full freezes protect private facts, with operator-only attribution and public annotations", async t => {
  const { ns, command, signals, clock } = await fixture(t);
  const { id: caseId } = await command(reporter, "file", { ground: "abuse", evidence: id(39) });
  const rationale = "Reviewed";
  await command(operator, "screen", { caseId, accepted: true, rationale });
  const split = await signals.read(ns, alice);
  assert.equal(split.freeze, "control");
  for (const secret of [caseId, reporter, id(39)]) assert.ok(!JSON.stringify(split).includes(secret));
  await command(operator, "emergency", { caseId, full: true, rationale });
  assert.equal(await signals.read(ns, alice), null);
  const { items } = await signals.provenance(ns, operator);
  assert.equal(items.find(item => item.operation === "file").actor, reporter);
  assert.equal(items.filter(item => item.effect === "freeze").length, 2);
  assert.ok(!JSON.stringify(items).includes(id(39)));
  clock.now += 14 * day;
  await command(operator, "decide", { caseId, rationale, remedies: [{ kind: "annotate", text: "Corrected" }] });
  const resolved = await signals.read(ns, bob);
  assert.equal(resolved.freeze, "none");
  assert.deepEqual(resolved.annotations, ["Corrected"]);
});

test("a single primary merge and its appeal carry evidence into each affected namespace", async t => {
  const { ns, primary, signals, command, act } = await fixture(t);
  await act(alice, {}, primary);
  const merge = await command(alice, "merge", { from: alice, to: bob, proof: id(11) }, primary);
  await command(operator, "merge-appeal", { merge: merge.id, decision: id(12) }, primary);
  for (const key of [ns, primary]) {
    const facts = await signals.read(key, bob);
    assert.deepEqual(facts.eras.map(item => item.reason), ["claim", "merge", "merge-appeal"]);
    assert.ok((await signals.provenance(key, operator)).items.some(item => item.id === merge.id));
  }
  const facts = await signals.read(primary, bob);
  assert.equal(facts.eras[0].edits, 1);
  assert.ok(!JSON.stringify(facts).includes(alice));
});

test("detection alone never lapses a spelling, and succession changes the era", async t => {
  const { ns, signals, clock, command } = await fixture(t);
  clock.now += 90 * day;
  await command(operator, "detect", {});
  assert.equal((await signals.read(ns, operator)).dormant, true);
  assert.equal((await signals.read(ns, bob)).dormant, null);
  clock.now += 500 * day;
  assert.equal((await signals.read(ns, operator)).lapsed, false);
  const { id: designation } = await command(alice, "designate", { recipient: bob, conditions: id(13) });
  await command(operator, "activate", { designation, proof: id(14) });
  const facts = await signals.read(ns, operator);
  assert.equal(facts.dormant, false);
  assert.equal(facts.eras.at(-1).reason, "succession");
  const { items } = await signals.provenance(ns, operator);
  assert.equal(items.find(row => row.operation === "activate").nextEra, facts.era);
});

test("reverts follow signed catalog order within a visible path, version rank and current era", async t => {
  const { ns, signals, command, act, available, clock } = await fixture(t);
  const count = async () => (await signals.read(ns, bob)).reverts;
  assert.equal(await count(), 0);
  // Equal timestamps, two unrelated edits and a repeated target.
  await act(alice, { version: "1" });
  await act(alice, { version: "2", target: id(2) });
  await act(alice, { path: "other", version: "1", target: id(2) });
  await act(alice, { version: "1" });
  assert.equal(await count(), 0);
  await act(alice, { version: "1.0", target: id(2) });
  await act(alice, { version: "1.0.0" });
  await act(alice, { version: "1" });
  const facts = await signals.read(ns, bob);
  assert.equal(facts.reverts, 1);
  for (const secret of [id(1), id(2), "other"]) assert.ok(!JSON.stringify(facts).includes(secret));
  available.delete(id(2));
  assert.equal(await count(), 0);
  available.add(id(2));
  clock.now++;
  const offer = await command(alice, "offer", { recipient: bob });
  clock.now++;
  await command(bob, "accept", { offer: offer.id });
  await act(bob, { version: "1", target: id(2) });
  await act(bob, { version: "1" });
  assert.equal(await count(), 0);
});

test("a withheld publication breaks the visible sequence for its binding only", async t => {
  const { ns, signals, act, available } = await fixture(t);
  available.add(id(3));
  await act(alice);
  await act(alice, { path: "other" });
  await act(alice, { target: id(3) });
  for (const path of ["text", "other"]) {
    await act(alice, { path, target: id(2) });
    await act(alice, { path });
  }
  assert.equal((await signals.read(ns, alice)).reverts, 2);
  available.delete(id(3));
  assert.equal((await signals.read(ns, alice)).reverts, 1);
});

test("server-canonical repointings retain attribution while unavailable targets leave ranking", async t => {
  const { authority, trust, signals, act, available } = await fixture(t);
  const canonical = new CanonicalNamespaces(authority, { ...trust, operator });
  const { namespace } = canonical.namespace("qotd");
  await act(operator, {}, namespace, canonical);
  await act(operator, { target: id(2) }, namespace, canonical);
  assert.equal((await signals.read(namespace, alice)).edits, 2);
  available.delete(id(2));
  const facts = await signals.read(namespace, alice);
  assert.equal(facts.canonical, true);
  assert.equal(facts.edits, 1);
  const { items } = await signals.provenance(namespace, operator);
  const moved = items.find(item => item.effect === "canonical-repoint");
  assert.equal(moved.actor, operator);
  assert.equal(moved.status, "withheld");
  assert.equal(moved.target, undefined);
});

test("a corrupt projection never becomes a ranking fact or audit record", async t => {
  const { ns, authority, act, signals } = await fixture(t);
  await act(alice);
  authority.sql("DROP TRIGGER immutable_namespace_action_UPDATE");
  authority.sql("UPDATE namespace_actions SET path='wrong'");
  await assert.rejects(signals.read(ns, bob));
  await assert.rejects(signals.provenance(ns, operator));
});
