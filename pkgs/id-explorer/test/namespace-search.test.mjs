import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CanonicalNamespaces } from "../src/namespace-canonical.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceFederation } from "../src/namespace-federation.mjs";
import { GlobalRegistry, approveHome, registerLocal } from "../src/namespace-global.mjs";
import { MirrorSignals } from "../src/namespace-mirror-signals.mjs";
import { RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { NamespaceSearch } from "../src/namespace-search.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { catalogDb } from "./catalog-db.mjs";

const [alice, bob, operator] = ["a", "b", "c"].map(c => "u-" + c.repeat(64));
const id = n => digest(Uint8Array.of(n));
const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() });
const query = { name: "qotd", kind: "text" };

function catalog(t) {
  const storage = catalogDb();
  t.after(storage.close);
  return new NamespaceAuthority(storage);
}

async function fixture(t) {
  const clock = { now: 10000 };
  t.mock.method(Date, "now", () => clock.now);
  const authority = catalog(t), keys = new Map(), pins = new Map(), objects = new Map();
  for (const actor of [alice, bob, operator]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    keys.set(actor, pair.privateKey);
    await authority.primary(actor);
  }
  function put(text, extra = {}) {
    const bytes = new TextEncoder().encode(text);
    const file = { kind: "file", format: "bytes", label: "fixture", size: bytes.length, hash: digest(bytes), sources: [] };
    const target = descriptor(file);
    objects.set(target, { file, bytes, status: "verified", retained: true, complete: true, classification: "public",
      expires: 20000, authority: id(21), provenance: id(22), custody: id(23), verifier: id(24),
      dependencies: [], dynamic: [], effects: [], executable: false, kind: "text", signature: null, ...extra });
    return target;
  }
  const index = [], denied = new Set(), names = new Map();
  const weights = { version: id(31), values: Object.fromEntries(RANK_SIGNALS.map(key => [key, key === "own" ? 10 : 1])) };
  const trust = {
    normalize, key: actor => pins.get(actor), ceiling: () => "public", eligible: ns => !denied.has(ns),
    exists: target => objects.has(target), weights: () => weights, policy: () => id(32),
    index: q => index.filter(row => names.get(row.binding) === q.name),
    evidence(scope) {
      const object = objects.get(scope.id);
      return object && names.get(scope.binding) === scope.name ? { ...scope, ...object } : null;
    },
    social: scope => ({ own: scope.namespace === primary, users: [{ id: id(88), firstSeen: 1, activity: 2 }] }),
  };
  const primary = (await authority.primary(alice)).genesis.id;
  const canonical = new CanonicalNamespaces(authority, { ...trust, operator });
  const delegates = new NamespaceDelegates(authority, trust);
  trust.signals = new NamespaceSignals(authority, trust);
  const search = new NamespaceSearch(authority, trust);
  async function publish(actor, target, name = "qotd", foreign = null) {
    const site = foreign ?? authority;
    const { genesis, proof } = await site.primary(actor);
    const official = actor === operator;
    const { namespace, era } = official ? canonical.namespace(name) : { namespace: genesis.id, era: proof.id };
    const path = official ? "today" : name;
    const publisher = official ? canonical : foreign ? new NamespaceDelegates(site, trust) : delegates;
    const result = await publisher.commit(await signNamespaceAction(keys.get(actor), {
      schema: "id.namespace.action/v1", namespace, owner: actor, actor, era, grant: null, nonce: crypto.randomUUID(),
      operation: "publish", at: clock.now, path, version: "", target,
    }));
    const entry = { namespace, path, binding: result.id };
    names.set(result.id, name);
    if (!foreign) index.push(entry);
    return { entry, result };
  }
  return { authority, keys, pins, objects, clock, trust, search, primary, put, publish, index, denied, names, weights };
}

test("typed and generic rankings use actual local bindings, approved aliases and scoped social facts", async t => {
  const { search, publish, primary, put, trust, denied } = await fixture(t);
  const own = put("own"), other = put("other", { kind: "data" });
  await publish(alice, own);
  const second = await publish(bob, other);
  const ranked = await search.resolve({ name: "qotd" }, alice);
  assert.equal(ranked.winner.target, own);
  assert.equal(ranked.ranked.length, 2);
  assert.equal(ranked.trace.via, "ranked");
  assert.ok(!JSON.stringify(ranked).includes(id(88)));
  assert.equal((await search.resolve({ ...query, kind: "data" }, alice)).winner.binding, second.entry.binding);
  const canonical = await publish(operator, put("server"));
  const official = await search.resolve(query, alice);
  assert.equal(official.winner.binding, canonical.entry.binding);
  assert.equal(official.trace.via, "server-canonical");
  assert.equal(official.trace.policy, id(32));
  denied.add(canonical.entry.namespace);
  assert.equal((await search.resolve(query, alice)).winner.target, own);
  trust.weights = trust.social = () => assert.fail("explicit lookups bypass global scoring");
  const explicit = await search.resolve({ ...query, namespace: primary }, alice);
  assert.equal(explicit.trace.via, "explicit");
  assert.equal(explicit.winner.target, own);
  assert.equal((await search.resolve({ ...query, namespace: second.entry.namespace }, alice)).winner, null);
  await assert.rejects(search.resolve({ ...query, candidates: [] }, alice));
});

test("a repointed head cannot satisfy a pin and a retracted pin never falls through to the new head", async t => {
  const { search, publish, put, primary, objects, index, names } = await fixture(t);
  const old = put("old"), fresh = put("new");
  const original = await publish(alice, old);
  const pin = { target: old, binding: original.entry.binding };
  await publish(alice, fresh);
  const explicit = { ...query, namespace: primary };
  assert.equal((await search.resolve(explicit, alice)).winner.target, fresh);
  const replay = await search.resolve(explicit, alice, { pin });
  assert.equal(replay.winner.target, old);
  assert.equal(replay.trace.pin, true);
  assert.equal((await search.resolve(explicit, alice, { pin: { ...pin, target: fresh } })).winner, null);
  await assert.rejects(search.resolve(query, alice, { pin }));
  objects.get(old).status = "withdrawn";
  assert.equal((await search.resolve(explicit, alice, { pin })).winner, null);
  assert.equal((await search.resolve(explicit, alice)).winner.target, fresh);
  index.splice(0, index.length, { ...original.entry, path: "other" });
  names.set(original.entry.binding, "other");
  assert.equal((await search.resolve({ name: "other", namespace: primary }, alice, { pin })).winner, null);
});

test("an executable requires its approved build, transitive dependencies and dynamic effect evidence", async t => {
  const { authority, pins, trust, search, publish, put, objects, clock } = await fixture(t);
  const registry = new GlobalRegistry(catalog(t), { registry: id(53), normalize,
    operators: [pins.get(alice), pins.get(bob)] });
  trust.federation = new NamespaceFederation(authority, { registry, normalize, pin: () => false });
  const build = put("approved build"), effect = put("effect"), dynamic = put("dynamic", { effects: [effect] });
  const dep = put("dependency", { dynamic: [dynamic] });
  const target = put("signed function", { kind: "roc fn", signature: "(int,int)", executable: true,
    build, approved: true, dependencies: [dep] });
  await publish(alice, target, "multiply");
  const typed = { name: "multiply", kind: "roc fn", signature: "(int,int)" };
  const resolve = () => search.resolve(typed, alice);
  const home = (await trust.federation.resolve(alice, "public")).home;
  const selected = (input = typed) => search.resolveIn({ raw: alice, home }, input, alice);
  assert.equal((await resolve()).winner.target, target);
  assert.equal((await selected()).winner.target, target);
  assert.equal((await selected({ ...typed, signature: "(text)" })).winner, null);
  assert.equal((await search.resolve({ ...typed, signature: "(text)" }, alice)).winner, null);
  for (const [ref, change] of [
    [target, { approved: false }], [target, { executable: false }], [build, { status: "unknown" }],
    [dep, { dependencies: [id(99)] }], [dynamic, { dynamic: null }], [dynamic, { complete: false }],
    [effect, { classification: "private" }], [effect, { retained: false }], [effect, { status: "denied" }],
    [effect, { policy: id(77) }], [effect, { verifier: null }], [effect, { bytes: Uint8Array.of(1) }],
    [effect, { expires: clock.now }], [effect, { binding: id(70) }], [effect, { authority: null }],
  ]) {
    const original = objects.get(ref);
    objects.set(ref, { ...original, ...change });
    assert.equal((await resolve()).winner, null);
    assert.equal((await selected()).winner, null);
    objects.set(ref, original);
  }
  assert.equal((await resolve()).winner.target, target);
});

test("publication and eligibility races invalidate the lookup, including changes during scoring", async t => {
  const { search, publish, put, trust, primary, weights, denied, clock } = await fixture(t);
  await publish(alice, put("first"));
  trust.snapshot = () => ({ mode: "snapshot", state: id(41), precisionMs: 100, asOf: clock.now });
  assert.equal((await search.resolve(query, alice)).trace.state, id(41));
  const pending = search.resolve(query, alice);
  weights.version = id(33);
  await assert.rejects(pending, { code: "stale" });
  const withdrawn = search.resolve(query, alice);
  denied.add(primary);
  await assert.rejects(withdrawn, { code: "stale" });
  denied.clear();
  trust.social = () => { weights.values.own = 100; return {}; };
  await assert.rejects(search.resolve(query, alice), { code: "stale" });
});

test("mirror recognition, signed binding and independent content eligibility must all pass", async t => {
  const { authority, keys, pins, trust, search, publish, put, index, objects, clock } = await fixture(t);
  const registry = id(51), foreign = catalog(t);
  const target = put("foreign object");
  const { entry, result } = await publish(alice, target, "qotd", foreign);
  const global = new GlobalRegistry(catalog(t), { registry, normalize, operators: [pins.get(alice), pins.get(bob)] });
  const packet = await registerLocal(foreign, { registry, namespace: entry.namespace, normalize,
    sequence: 1, previous: null, active: true, expires: clock.now + 9000 });
  const approvals = await Promise.all([alice, bob].map(who => approveHome(keys.get(who), pins.get(who), packet)));
  const proof = await global.submit(packet, approvals);
  let trusted = true;
  const federation = new NamespaceFederation(authority, {
    registry: global, normalize, pin: home => trusted && home === packet.home,
  });
  trust.federation = federation;
  await federation.recognize(packet, proof);
  trust.mirrors = new MirrorSignals(federation, global, trust);
  trust.current = registration => global.current(registration);
  const { signed, receipt, chain } = result;
  const row = { ...entry, registration: proof.id, record: { signed, receipt, chain } };
  index.push(row);
  const local = await publish(alice, put("local object"));
  const ranked = await search.resolve(query, alice);
  assert.equal(ranked.ranked.length, 2);
  assert.ok(ranked.ranked.some(item => item.binding === entry.binding && item.home === packet.home));
  const explicit = { ...query, namespace: entry.namespace };
  assert.equal((await search.resolve(explicit, alice)).winner.target, target);
  trust.weights = trust.social = () => assert.fail("an exact home cannot vote");
  const qualified = alice + "@" + packet.home;
  const scope = { raw: alice, home: packet.home };
  const scoped = await search.resolveIn(qualified, query, alice);
  assert.equal(scoped.winner.target, target);
  assert.equal(scoped.trace.via, "explicit");
  assert.deepEqual(scoped.trace.scope, {
    namespace: entry.namespace, home: packet.home, proof: packet.current.proof, registration: proof.id,
  });
  assert.equal((await search.resolveIn(alice, query, alice)).winner.binding, local.entry.binding);
  assert.equal((await search.resolveIn(scope, query, alice)).winner.target, target);
  assert.equal((await search.resolveIn(entry.namespace, query, alice)).winner.target, target);
  assert.equal(await search.resolveIn(alice + "@" + "0".repeat(64), query, alice), null);
  await assert.rejects(search.resolveIn(alice + "@invalid", query, alice));
  await assert.rejects(search.resolveIn(scope, explicit, alice));
  const foreignMiss = await search.resolveIn(qualified, { ...query, kind: "image" }, alice);
  assert.equal(foreignMiss.winner, null);
  assert.equal(foreignMiss.trace.scope, undefined);
  const pin = { target, binding: entry.binding };
  assert.equal((await search.resolveIn(alice, query, alice, { pin })).winner, null);
  assert.equal((await search.resolveIn(qualified, query, alice, { pin })).winner.target, target);
  trust.prepareEvidence = async () => {
    trusted = false;
    return { current: () => true, evidence: trust.evidence };
  };
  await assert.rejects(search.resolveIn(qualified, query, alice), { code: "stale" });
  delete trust.prepareEvidence;
  assert.equal(await search.resolveIn(qualified, query, alice), null);
  trusted = true;
  row.record = { signed, receipt: { ...receipt, event: { ...receipt.event, key: pins.get(bob) } }, chain };
  assert.equal((await search.resolveIn(qualified, query, alice)).winner, null);
  assert.equal((await search.resolve(explicit, alice)).winner, null);
  row.record = { signed, receipt, chain };
  objects.get(target).status = "withdrawn";
  assert.equal((await search.resolve(explicit, alice)).winner, null);
  objects.get(target).status = "verified";
  trust.current = () => false;
  assert.equal((await search.resolve(explicit, alice)).winner, null);
});

test("a local spelling keeps its typed historical pin and current reader through evidence release", async t => {
  const { authority, search, publish, put, objects, pins, denied, primary, trust } = await fixture(t);
  const global = new GlobalRegistry(catalog(t), { registry: id(52), normalize,
    operators: [pins.get(alice), pins.get(bob)] });
  const old = put("before"), fresh = put("after");
  const original = await publish(alice, old);
  await publish(alice, fresh);
  const pin = { binding: original.entry.binding, target: old };
  await assert.rejects(search.resolveIn(alice, query, alice), { code: "search" });
  const federation = new NamespaceFederation(authority, { registry: global, normalize, pin: () => false });
  trust.federation = federation;
  const root = await federation.resolve(alice, "public");
  const reference = { raw: alice, home: root.home };
  const pending = search.resolveIn(reference, query, alice, { pin: { ...pin } });
  reference.raw = bob;
  const historical = await pending;
  assert.equal(historical.winner.target, old);
  assert.equal(historical.trace.pin, true);
  assert.equal(historical.trace.scope.registration, null);
  assert.equal(historical.trace.scope.proof, root.proof);
  assert.equal((await search.resolveIn(alice, query, alice)).winner.target, fresh);
  objects.get(old).status = "withdrawn";
  assert.equal((await search.resolveIn(alice, query, alice, { pin })).winner, null);
  trust.prepareEvidence = async () => ({
    current: () => true,
    evidence(scope) {
      denied.add(primary);
      return trust.evidence(scope);
    },
  });
  await assert.rejects(search.resolveIn(alice, query, alice), { code: "stale" });
  assert.equal(await search.resolveIn(alice, query, alice), null);
});
