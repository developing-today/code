import assert from "node:assert/strict";
import test from "node:test";
import { DatabaseSync } from "node:sqlite";
import { activity, relations } from "../community/action-record.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { peopleResponse } from "../src/people.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CanonicalNamespaces } from "../src/namespace-canonical.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceFederation } from "../src/namespace-federation.mjs";
import { GlobalRegistry, approveHome, registerLocal } from "../src/namespace-global.mjs";
import { MirrorSignals } from "../src/namespace-mirror-signals.mjs";
import { RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { atlasRanking } from "../src/namespace-atlas.mjs";
import { NamespaceSearch, localNameIndex } from "../src/namespace-search.mjs";
import { NamespaceWeights, signWeights, readPublishedWeights, weightsPath } from "../src/namespace-weights.mjs";
import { verifyRanking } from "../src/namespace-ranking-reader.mjs";
import { privateGraphBrowser } from "../src/private-graph-browser.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { intakeFor } from "./takedown-accounts.mjs";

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
  const storage = catalogDb();
  t.after(storage.close);
  const accounts = new PublisherAccounts(storage), authority = accounts.namespaces;
  const keys = new Map(), pins = new Map(), objects = new Map();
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
  return { authority, keys, pins, objects, clock, trust, search, primary, put, publish, index, denied, names, weights,
    storage, accounts, delegates, canonical };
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
  const { authority, keys, pins, trust, search, publish, put, index, objects, clock, accounts } = await fixture(t);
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
  // The signed mirror uses the same public spelling as the local reader.
  // It still cannot earn ownership points or consult local relationships.
  trust.socialOrigin = "https://catalog.test";
  trust.personalize = (reader, namespace) => reader === alice && namespace === local.entry.namespace;
  const http = new Request(trust.socialOrigin, { method: "POST", headers: { origin: trust.socialOrigin,
    cookie: "__Host-launchpad=" + "a".repeat(64) } });
  authority.sql("INSERT INTO web_sessions VALUES(?,?,?)", await accounts.session(http), alice, clock.now + 60000);
  const personalized = await search.resolveForSession(accounts, http, query);
  const own = binding => personalized.ranked.find(row => row.binding === binding)
    .contributions.find(row => row.signal === "own").value;
  assert.equal(own(entry.binding), null);
  assert.equal(own(local.entry.binding), 1000);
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

async function directory(t) {
  const f = await fixture(t);
  const { accounts, storage, authority, search, trust, weights } = f;
  const origin = "https://catalog.test";
  const cookies = new Map();
  const request = (actor, init = {}) => new Request(origin + "/private", {
    method: "POST", headers: { origin, cookie: cookies.get(actor) ?? "" }, ...init,
  });
  for (const actor of [alice, bob, operator]) {
    cookies.set(actor, "__Host-launchpad=" + crypto.randomUUID().replaceAll("-", "").repeat(2));
    authority.sql("INSERT INTO web_sessions VALUES(?,?,?)", await accounts.session(request(actor)), actor, Date.now() + 60000);
  }
  trust.socialOrigin = origin;
  trust.personalize = () => true;
  trust.social = () => assert.fail("session ranking cannot use a supplied relationship");
  for (const key of RANK_SIGNALS) weights.values[key] = ({ own: 8, friend: 4, contact: 1 })[key] ?? 0;
  const lookup = (actor, input = query) => search.resolveForSession(accounts, request(actor), input);
  async function act(owner, subject, action, extra = {}) {
    const body = JSON.stringify({ op: "social", owner, subject, action, ...extra });
    const res = await peopleResponse(request(owner, { body, headers: { origin, cookie: cookies.get(owner),
      "content-type": "application/json", "content-length": String(Buffer.byteLength(body)) } }),
      storage, accounts, () => true);
    assert.equal(res.status, 200);
    return res.json();
  }
  return { ...f, lookup, act, request };
}

async function rankedBrowser(t) {
  const f = await directory(t);
  const { accounts, authority, pins, trust, request, put, publish } = f;
  const origin = trust.socialOrigin;
  const registry = new GlobalRegistry(catalog(t), { registry: id(52), normalize,
    operators: [pins.get(alice), pins.get(bob)] });
  const a = await publish(alice, put("first")), b = await publish(bob, put("second"));
  const roots = [a.entry.namespace, b.entry.namespace];
  const access = { allowed: true };
  const ranking = { operator: pins.get(operator), userKey: trust.key,
    allow: (reader, q) => access.allowed && [alice, bob].includes(reader) && q.name === query.name };
  const policies = new NamespaceWeights(authority, ranking);
  const index = localNameIndex(authority, () => roots);
  const browser = privateGraphBrowser({ accounts, origin, ranking, trust: {
    ...trust, index, federation: new NamespaceFederation(authority, { registry, normalize, pin: () => false }),
    weights: () => assert.fail("browser cannot use an unverified policy"),
    object: () => null, canRead: () => false, bindings: () => [],
    evidence(scope, reader) {
      access.during?.();
      return trust.evidence(scope, reader);
    },
  } });
  const search = (actor, input = query) => browser.fetch(new Request(origin + "/private/graph-browser", {
    method: "POST", headers: { origin, "content-type": "application/json",
      cookie: request(actor).headers.get("cookie") }, body: JSON.stringify({ method: "search", query: input }),
  }));
  return { ...f, a, b, access, index, ranking, search, catalog: policies };
}

test("two authenticated typed searches bind independent signed overlays to anonymous immutable vectors", async t => {
  const { keys, ranking, authority, search, a, b, catalog, pins } = await rankedBrowser(t);
  const update = (actor, values, previous = null) => signWeights(keys.get(actor), {
    actor: actor === operator ? "operator" : actor, operator: ranking.operator, kind: "text", previous, values,
  }).then(signed => catalog.commit(signed));
  await update(operator, { comments: 37 });
  const receipt = await update(alice, { own: 23 });
  const [left, right] = await Promise.all([search(alice), search(bob)]);
  for (const r of [left, right]) {
    assert.equal(r.status, 200);
    assert.equal(r.headers.get("cache-control"), "private, no-store");
  }
  const mine = await left.json(), theirs = await right.json();
  assert.equal(mine.winner.binding, a.entry.binding);
  assert.equal(theirs.winner.binding, b.entry.binding);
  assert.equal(mine.ranked.length, 2);
  assert.notEqual(mine.trace.weights, theirs.trace.weights);
  assert.equal(mine.trace.via, "ranked");
  for (const privateValue of [alice, bob, receipt, ...pins.values()])
    assert.ok(!JSON.stringify(mine).includes(privateValue));

  // Independent oracle: after an update, the earlier private decision
  // must still reconcile with its own historic public vector.
  await update(alice, { own: -1000 }, receipt);
  const changed = await (await search(alice)).json();
  assert.equal(changed.winner.binding, b.entry.binding);
  const origin = "https://weights.test";
  const read = (result, version = result.trace.weights) => verifyRanking(origin, query, result, {
    fetcher(request) {
      assert.equal(request.url, origin + weightsPath + version);
      assert.equal(request.credentials, "omit");
      assert.equal(request.redirect, "error");
      assert.equal(request.referrerPolicy, "no-referrer");
      assert.deepEqual([...request.headers], []);
      return readPublishedWeights(request, authority);
    },
  });
  const replay = await read(mine);
  assert.equal(replay.document.values.own, 23);
  assert.equal(replay.document.values.comments, 37);
  assert.equal((await read(changed)).document.values.own, -1000);
  await read(theirs);
  for (const mutate of [
    d => d.trace.weights = changed.trace.weights,
    d => d.trace.target = b.result.id,
    d => d.ranked[1].score++,
    d => d.ranked[1].contributions.pop(),
    d => d.ranked[1].contributions[0].weight++,
    d => d.ranked[1].contributions[1].points++,
    d => d.ranked[1].binding = d.ranked[0].binding,
  ]) {
    const tampered = structuredClone(mine);
    mutate(tampered);
    await assert.rejects(read(tampered));
  }
  const missing = await (await search(alice, { ...query, signature: "(int,int)" })).json();
  assert.equal((await read(missing)).winner, null);
});

test("scoped discovery preserves exact pins, denies selectors and stops on loss of permission", async t => {
  const { index, a, publish, put, search, access, authority } = await rankedBrowser(t);
  const fresh = await publish(alice, put("updated"));
  const explicit = { ...query, namespace: a.entry.namespace };
  assert.deepEqual(index(explicit, alice, null), [fresh.entry]);
  assert.deepEqual(index(explicit, alice, { binding: a.entry.binding }), [a.entry]);
  for (const input of [explicit, { ...query, pin: a.entry }, { ...query, reader: bob },
    { ...query, weights: {} }, { name: "elsewhere" }]) assert.equal((await search(alice, input)).status, 403);
  assert.equal((await search(null)).status, 403);
  assert.equal((await search(operator)).status, 403);
  assert.deepEqual(authority.sql("SELECT * FROM ranking_public_weights"), []);
  access.during = () => { access.allowed = false; };
  const denied = await search(alice);
  assert.equal(denied.status, 403);
  assert.deepEqual(await denied.json(), { error: "revision-unavailable" });
});

test("session ranking explains a revert from signed local history without releasing the old target", async t => {
  const { lookup, publish, put, weights, objects } = await directory(t);
  weights.values.reverts = -4;
  const a = put("first"), b = put("second"), other = put("stable");
  await publish(alice, a);
  await publish(alice, b);
  await publish(alice, a);
  await publish(bob, other);
  const answer = await lookup(operator);
  assert.equal(answer.winner.target, other);
  const row = answer.ranked.find(item => item.target === a);
  assert.equal(row.score, -668);
  assert.deepEqual(row.contributions.find(c => c.signal === "reverts"),
    { signal: "reverts", weight: -4, value: 167, points: -668 });
  assert.ok(!JSON.stringify(answer).includes(b));
  objects.delete(b);
  assert.equal((await lookup(operator)).ranked.find(item => item.target === a).score, 0);
});

test("session rank reads only the reader's follows and accepted pairs after admission", async t => {
  const { lookup, publish, put, act, authority } = await directory(t);
  const a = put("a"), b = put("b");
  await publish(alice, a);
  await publish(bob, b);
  const score = async () => (await lookup(operator)).ranked.find(row => row.target === b).score;
  assert.equal((await lookup(alice)).winner.score, 8000);
  assert.equal(await score(), 0);
  assert.equal(authority.sql("SELECT name FROM sqlite_master WHERE name LIKE 'social_%'").length, 0);
  await act(bob, operator, "follow");
  assert.equal(await score(), 0, "incoming bookmarks stay private");
  const { ticket } = (await act(operator, bob, "invite")).pair;
  assert.equal(await score(), 0, "no credit for pending invitations");
  await act(operator, bob, "follow");
  assert.equal(await score(), 1000);
  await act(bob, operator, "accept", { ticket });
  await act(bob, operator, "send", { ticket, text: "private message", nonce: crypto.randomUUID() });
  const result = await lookup(operator);
  assert.equal(result.winner.target, b);
  assert.equal(result.winner.score, 5000);
  assert.equal(result.trace.mode, "live");
  for (const secret of [bob, operator, ticket, "private message"]) assert.ok(!JSON.stringify(result).includes(secret));
  await act(operator, bob, "disconnect", { ticket });
  assert.equal(await score(), 1000);
  const next = (await act(bob, operator, "invite")).pair.ticket;
  await act(operator, bob, "accept", { ticket: next });
  await act(operator, bob, "unfollow");
  assert.equal(await score(), 5000, "an accepted friend is also a contact");
  await act(bob, operator, "block");
  assert.equal(await score(), 0);
  await act(operator, bob, "follow");
  assert.equal(await score(), 1000, "a bookmark must not reveal the peer's private block");
  await act(operator, bob, "block");
  assert.equal(await score(), 0);
});

test("explicit, canonical, hidden and unproved targets bypass personal signals", async t => {
  const { lookup, publish, put, primary, trust, denied, objects } = await directory(t);
  const target = put("ordinary");
  await publish(alice, target);
  trust.personalize = () => assert.fail("must not inspect social facts");
  assert.equal((await lookup(bob, { ...query, namespace: primary })).trace.via, "explicit");
  objects.get(target).retained = false;
  assert.equal((await lookup(bob)).winner, null);
  objects.get(target).retained = true;
  denied.add(primary);
  const official = await publish(operator, put("reserved"));
  const result = await lookup(bob);
  assert.equal(result.trace.via, "server-canonical");
  assert.equal(result.winner.binding, official.entry.binding);
});

test("session ranking refuses switched or foreign sessions, unsigned inputs and pinned live observations", async t => {
  const { accounts, search, publish, put, lookup, request, trust } = await directory(t);
  await publish(bob, put("b"));
  const http = request(alice);
  await assert.rejects(lookup(null), { code: "session" });
  await assert.rejects(search.resolveForSession(accounts, request(alice, { method: "GET" }), query), { code: "session" });
  await assert.rejects(search.resolveForSession(accounts, request(alice, { headers: { origin: "https://other.test",
    cookie: http.headers.get("cookie") } }), query), { code: "session" });
  const other = catalogDb();
  t.after(other.close);
  await assert.rejects(search.resolveForSession(new PublisherAccounts(other), http, query), { code: "session" });
  await assert.rejects(lookup(alice, { ...query, social: { friend: true } }));
  await assert.rejects(lookup(alice, { ...query, reader: bob }));
  trust.personalize = () => false;
  await assert.rejects(lookup(alice), { code: "stale" });
  trust.personalize = () => true;
  trust.snapshot = () => ({ mode: "deterministic", state: id(22), asOf: Date.now() });
  await assert.rejects(lookup(alice), { code: "stale" });
  delete trust.snapshot;
  assert.ok(accounts.links.join(alice, bob));
  assert.ok(accounts.links.choose(await accounts.session(http), alice, bob));
  await assert.rejects(lookup(alice), { code: "session" });
});

test("withdrawal during evidence, a copied ownership proof, and a scoring-time disconnect all refuse release", async t => {
  const { trust, lookup, publish, put, act, weights, authority } = await directory(t);
  await publish(bob, put("b"));
  const signals = trust.signals;
  trust.signals = { read: async (...args) => structuredClone(await signals.read(...args)) };
  await assert.rejects(lookup(alice), { code: "stale" });
  trust.signals = { read: namespace => signals.read(namespace, bob) };
  await assert.rejects(lookup(alice), { code: "stale" });
  trust.signals = signals;
  let allowed = true;
  trust.personalize = () => allowed;
  trust.prepareEvidence = async () => {
    allowed = false;
    return { current: () => true, evidence: trust.evidence };
  };
  await assert.rejects(lookup(alice), { code: "stale" });
  allowed = true;
  delete trust.prepareEvidence;
  const { ticket } = (await act(alice, bob, "invite")).pair;
  await act(bob, alice, "accept", { ticket });
  weights.values.probe = 0;
  trust.extensions = { probe() {
    authority.sql("DELETE FROM social_pairs WHERE ticket=?", ticket);
    return 0;
  } };
  await assert.rejects(lookup(alice), { code: "stale" });
  trust.extensions.probe = () => { allowed = false; return 0; };
  await assert.rejects(lookup(alice), { code: "stale" });
  allowed = true;
  trust.extensions.probe = () => { authority.sql("DELETE FROM web_sessions WHERE publisher=?", alice); return 0; };
  await assert.rejects(lookup(alice), { code: "stale" });
});

test("delegation never lends ownership weight, and an in-flight transfer requires a fresh lookup", async t => {
  const { authority, keys, delegates, clock, put, index, names, lookup, trust } = await directory(t);
  const claims = new NamedClaims(authority, { normalize, evidence(actor, normalized, skeleton) {
    return { actor, normalized, skeleton, issued: clock.now, expires: clock.now + 30000,
      owner: actor, standing: "good", classification: "public", ceiling: "public", minActivity: 1,
      minAgeMs: 0, gate: "standard", verification: null };
  } });
  const claim = await claims.claim(alice, "Studio");
  const namespace = claim.genesis.id, era = claim.proof.id;
  const sign = (actor, details) => signNamespaceAction(keys.get(actor), {
    schema: "id.namespace.action/v1", namespace, era, owner: alice, actor, grant: null,
    nonce: crypto.randomUUID(), at: clock.now, ...details,
  });
  const grant = await delegates.commit(await sign(alice, { operation: "grant",
    area: { namespace, prefix: "text", recipient: bob, role: "publish", start: clock.now } }));
  const published = await delegates.commit(await sign(bob, { operation: "publish", grant: grant.id,
    path: "text", version: "", target: put("issued by delegate") }));
  index.push({ namespace, path: "text", binding: published.id });
  names.set(published.id, query.name);
  assert.equal((await lookup(alice)).winner.score, 8000);
  assert.equal((await lookup(bob)).winner.score, 0);
  await delegates.commit(await sign(alice, { operation: "revoke", target: grant.id }));
  const control = new NamespaceControl(authority, { ...trust, operator: actor => actor === operator });
  const command = async (actor, operation, data) => control.commit(await signControl(keys.get(actor), {
    schema: "id.namespace.control/v1", actor, namespace, era, operation, data, nonce: crypto.randomUUID(), at: clock.now,
  }));
  const offer = await command(alice, "offer", { recipient: bob });
  trust.prepareEvidence = async () => {
    clock.now++;
    await command(bob, "accept", { offer: offer.id });
    return { current: () => true, evidence: trust.evidence };
  };
  await assert.rejects(lookup(alice), { code: "stale" });
  delete trust.prepareEvidence;
  assert.equal((await lookup(alice)).winner.score, 0);
  assert.equal((await lookup(bob)).winner.score, 8000);
});

async function delegatedSession(t) {
  const f = await directory(t);
  const { authority, primary, keys, delegates, clock, put, index, names, lookup, weights } = f;
  const era = (await authority.primary(alice)).proof.id;
  const issue = async (actor, data) => delegates.commit(await signNamespaceAction(keys.get(actor), {
    schema: "id.namespace.action/v1", namespace: primary, era, owner: alice, actor, grant: null,
    nonce: crypto.randomUUID(), at: clock.now, ...data,
  }));
  const window = { namespace: primary, start: clock.now, end: clock.now + 2000 };
  const manager = await issue(alice, { operation: "grant",
    area: { ...window, prefix: "math", recipient: operator, role: "manage-delegates" } });
  const grant = await issue(operator, { operation: "grant", grant: manager.id,
    area: { ...window, prefix: "math/fn", recipient: bob, role: "publish" } });
  const path = "math/fn/add", target = put("delegated text");
  const { id: binding } = await issue(bob, { operation: "publish", grant: grant.id, path, version: "", target });
  index.push({ namespace: primary, path, binding });
  names.set(binding, path);
  Object.assign(weights.values, { delegated: 3, delegateFriend: 4 });
  const permission = (reader, scope, owner, actor) => reader === operator && owner === alice && actor === bob &&
    scope.namespace === primary && scope.binding === binding && scope.era === era && scope.path === path &&
    scope.target === target && scope.kind === "text" && scope.signature === null;
  const ranked = () => lookup(operator, { name: names.get(binding), kind: "text" });
  const score = async () => (await ranked()).winner.score;
  return { ...f, permission, manager, grant, binding, path, issue, ranked, score, end: window.end };
}

test("live delegated weight and the reader's accepted pair apply only to the admitted signed path", async t => {
  const { trust, score, ranked, manager, grant, act, permission, names, binding, path, primary, lookup } =
    await delegatedSession(t);
  assert.equal(await score(), 0, "owner personalization does not opt in the delegate");
  trust.personalizeDelegate = permission;
  assert.equal(await score(), 3000);
  await act(operator, bob, "follow");
  const { ticket } = (await act(operator, bob, "invite")).pair;
  assert.equal(await score(), 3000, "neither a bookmark nor a pending invitation is a friendship");
  await act(bob, operator, "accept", { ticket });
  const answer = await ranked();
  assert.equal(answer.winner.score, 7000);
  const points = key => answer.winner.contributions.find(item => item.signal === key).points;
  assert.deepEqual(["delegated", "delegateFriend", "own", "friend", "contact"].map(points), [3000, 4000, 0, 0, 0]);
  for (const secret of [alice, bob, operator, manager.id, grant.id, ticket])
    assert.ok(!JSON.stringify(answer).includes(secret));
  names.set(binding, "math/fn/sub");
  assert.equal(await score(), 7000);
  names.set(binding, "math/fns/add");
  assert.equal(await score(), 0, "an indexed alias cannot widen the grant");
  names.set(binding, path);
  await act(operator, bob, "block");
  assert.equal(await score(), 3000);
  trust.personalizeDelegate = () => assert.fail("explicit and kind-mismatched requests never consult delegates");
  assert.equal((await lookup(operator, { name: path, namespace: primary })).trace.via, "explicit");
  assert.equal((await lookup(operator, { name: path, kind: "data" })).winner, null);
});

test("manager key changes and ancestor revocation remove credit without erasing a committed binding", async t => {
  const { trust, score, permission, manager, issue, pins } = await delegatedSession(t);
  trust.personalizeDelegate = permission;
  const prior = pins.get(operator);
  pins.set(operator, pins.get(bob));
  assert.equal(await score(), 0);
  pins.set(operator, prior);
  assert.equal(await score(), 3000);
  await issue(alice, { operation: "revoke", target: manager.id });
  assert.equal(await score(), 0);
});

test("a changing delegation permission, pair or grant expiry cancels a live score", async t => {
  const { trust, ranked, permission, clock, end, weights, act, authority, score } = await delegatedSession(t);
  const { ticket } = (await act(operator, bob, "invite")).pair;
  await act(bob, operator, "accept", { ticket });
  trust.personalizeDelegate = permission;
  weights.values.probe = 0;
  trust.extensions = { probe() { trust.personalizeDelegate = () => false; return 0; } };
  await assert.rejects(ranked(), { code: "stale" });
  trust.personalizeDelegate = permission;
  trust.extensions.probe = () => { authority.sql("DELETE FROM social_pairs WHERE ticket=?", ticket); return 0; };
  await assert.rejects(ranked(), { code: "stale" });
  trust.extensions.probe = () => { clock.now = end; return 0; };
  await assert.rejects(ranked(), { code: "stale" });
  assert.equal(await score(), 0);
});

async function scopedAtlas(t) {
  const f = await directory(t);
  const { trust, weights, put, authority, keys, delegates, index, names } = f;
  const claims = new NamedClaims(authority, { normalize, evidence(actor, normalized, skeleton) {
    const stamp = { actor, normalized, skeleton, issued: Date.now(), expires: Date.now() + 30000 };
    return { ...stamp, owner: actor, standing: "good", classification: "public", ceiling: "public", minActivity: 1,
      minAgeMs: 0, gate: "verified", verification: { ...stamp, kind: "project", reference: id(121) } };
  } });
  const claim = await claims.claim(bob, "Studio");
  const namespace = claim.genesis.id, era = claim.proof.id, target = put("a verified publication");
  const { id: binding } = await delegates.commit(await signNamespaceAction(keys.get(bob), {
    schema: "id.namespace.action/v1", namespace, era, owner: bob, actor: bob, grant: null,
    nonce: crypto.randomUUID(), at: Date.now(), operation: "publish", path: "text", version: "", target,
  }));
  index.push({ namespace, path: "text", binding });
  names.set(binding, query.name);
  const home = authority.sql("SELECT home FROM namespace_signer WHERE slot=1")[0].home;
  const session = "project:catalog/17", principal = "d".repeat(64);
  const record = { reader: alice, session, name: query.name, policy: trust.policy(alice), source: "graph",
    excluded: false, sensitivity: "public", owners: [principal], owner: bob, principal, trusted: true,
    proof: id(122), expires: Date.now() + 30000, home, namespace, era, binding, target, path: "text",
    kind: "text", signature: null };
  const state = { allowed: true, projection: record, echo: alice, query: query.name, requests: [], reads: [],
    rows: [{ title: session, score: -100, snippet: "private body" }, { title: session }] };
  const env = { ATLAS_DOOR_TOKEN: "fixture-only", ATLAS_DOOR_URL: "https://forbidden.invalid/",
    PM_SEARCH_DOOR_SVC: { async fetch(url, init) {
      state.requests.push({ url, body: JSON.parse(init.body), headers: init.headers });
      state.during?.();
      return Response.json({ query: state.query, launchpadUser: state.echo,
        groups: [{ source: "atlas-live", status: "ok", results: state.rows }] });
    } } };
  weights.values.trustedFriend = 2;
  weights.values.verifiedTrusted = 11;
  trust.atlas = atlasRanking({ env, permitted: scope => state.allowed && scope.reader === alice,
    publication(key) {
      state.reads.push(key);
      return key === session ? state.projection : null;
    } });
  return { ...f, state, record, env };
}

test("Atlas hints score only admitted reader-bound publications with independently verified ownership", async t => {
  const { lookup, act, publish, put, state, record, objects } = await scopedAtlas(t);
  await publish(alice, put("my default"));
  const ranked = await lookup(alice);
  assert.equal(ranked.winner.target, record.target);
  assert.equal(ranked.winner.score, 11000, "one verified contribution regardless of repeated hits and raw scores");
  assert.equal(ranked.trace.mode, "live");
  assert.deepEqual(state.requests, [{ url: "https://pm-search-door.internal/search",
    body: { query: "qotd", launchpad_user: alice, perSource: 10 },
    headers: { authorization: "Bearer fixture-only", "content-type": "application/json", accept: "application/json" } }]);
  for (const hidden of [alice, bob, record.session, record.principal, record.proof, "private body"])
    assert.ok(!JSON.stringify(ranked).includes(hidden));
  const { ticket } = (await act(alice, bob, "invite")).pair;
  await act(bob, alice, "accept", { ticket });
  assert.equal((await lookup(alice)).winner.score, 18000, "trust can overlap verified, contact and friend evidence");
  objects.get(record.target).retained = false;
  assert.equal((await lookup(alice)).ranked.length, 1);
  assert.equal((await lookup(alice)).winner.score, 8000);
});

test("Atlas trust is lost when any identity, classification or binding dimension changes", async t => {
  const { lookup, state, record, trust } = await scopedAtlas(t);
  for (const change of [
    { session: "different" }, { reader: bob }, { name: "other" }, { policy: id(1) }, { source: "other" },
    { excluded: true }, { trusted: false }, { sensitivity: "private" }, { sensitivity: "internal" },
    { owner: alice }, { owners: [] }, { owners: [record.principal, record.principal] },
    { principal: "e".repeat(64) }, { expires: Date.now() }, { proof: "" }, { home: "a".repeat(64) },
    { namespace: id(1) }, { era: id(2) }, { binding: id(3) }, { target: id(4) }, { path: "other" },
    { kind: "data" }, { signature: "other" },
  ]) {
    state.projection = { ...record, ...change };
    assert.equal((await lookup(alice)).winner.score, 0, JSON.stringify(change));
  }
  state.projection = { ...record, sensitivity: "internal" };
  trust.ceiling = () => "internal";
  assert.equal((await lookup(alice)).winner.score, 11000);
  state.rows = [{ title: record.session + " " }, { title: record.session + "x".repeat(200) },
    { title: "chunk 55", score: 99999, trusted: true, snippet: record.session }];
  state.reads.length = 0;
  assert.equal((await lookup(alice)).winner.score, 0);
  assert.deepEqual(state.reads, []);
});

test("Atlas is live and opt-in, rechecks the grant and refuses unavailable or mismatched scoped answers", async t => {
  const { lookup, state, trust, record, env, authority, weights } = await scopedAtlas(t);
  assert.equal((await lookup(alice, { ...query, namespace: record.namespace })).trace.via, "explicit");
  state.allowed = false;
  await assert.rejects(lookup(alice), { code: "atlas" });
  state.allowed = true;
  trust.snapshot = () => ({ mode: "deterministic", asOf: Date.now(), state: id(7) });
  await assert.rejects(lookup(alice), { code: "stale" });
  delete trust.snapshot;
  assert.equal(state.requests.length, 0);
  state.echo = bob;
  await assert.rejects(lookup(alice), { code: "atlas" });
  state.echo = alice;
  state.query = "other";
  await assert.rejects(lookup(alice), { code: "atlas" });
  state.query = query.name;
  state.during = () => { state.allowed = false; };
  await assert.rejects(lookup(alice), { code: "atlas" });
  assert.deepEqual(state.reads, []);
  state.allowed = true;
  delete state.during;
  weights.values.probe = 0;
  trust.extensions = { probe() { state.projection = null; return 0; } };
  await assert.rejects(lookup(alice), { code: "stale" });
  const service = env.PM_SEARCH_DOOR_SVC;
  delete env.PM_SEARCH_DOOR_SVC;
  await assert.rejects(lookup(alice), { code: "atlas" });
  env.PM_SEARCH_DOOR_SVC = service;
  state.reads.length = 0;
  state.during = () => { authority.sql("DELETE FROM web_sessions WHERE publisher=?", alice); };
  await assert.rejects(lookup(alice), { code: "stale" });
  assert.deepEqual(state.reads, []);
});

async function interactionDirectory(t) {
  const f = await directory(t);
  const { trust, put, publish, weights, primary } = f;
  const target = put("public target"), { entry } = await publish(alice, target);
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  db.exec(`CREATE TABLE events(seq INTEGER PRIMARY KEY,id,actor,room,created,reply);
    CREATE TABLE post_context(seq INTEGER PRIMARY KEY,target,category,quote_id,image);
    CREATE TABLE publication_actions(seq INTEGER PRIMARY KEY,id,body,verb,edge);
    CREATE TABLE publication_refs(ref,seq,PRIMARY KEY(ref,seq));
    CREATE TABLE objects(id TEXT PRIMARY KEY,body);`);
  const add = (key, file) => db.prepare("INSERT INTO objects VALUES(?,?)").run(key, JSON.stringify(file));
  function publishEvent(seq, actor, fields) {
    const file = { kind: "file", format: "text", label: "public", size: 1, hash: id(seq), sources: [] };
    const source = descriptor(file);
    const record = activity({ actor, room: "links", object: source, ...fields });
    const edge = relations(source, record.value, record.id).at(-1);
    add(source, file);
    add(record.id, record.object);
    add(edge.id, edge.object);
    db.prepare("INSERT INTO events VALUES(?,?,?,?,?,?)").run(seq, source, actor, "links", seq * 1000, record.value.replyTo);
    db.prepare("INSERT INTO post_context VALUES(?,?,NULL,?,NULL)").run(seq, record.value.target, record.value.quote);
    db.prepare("INSERT INTO publication_actions VALUES(?,?,?,?,?)")
      .run(seq, record.id, JSON.stringify(record.value), fields.verb, edge.id);
    db.prepare("INSERT INTO publication_refs VALUES(?,?)").run(target, seq);
    return record;
  }
  const first = publishEvent(1, alice, { verb: "comment", target, subject: target });
  publishEvent(2, alice, { verb: "quote", quote: target });
  publishEvent(3, bob, { verb: "reply", replyTo: target });
  const state = { queries: 0, allowed: true, hidden: false };
  trust.publicInteractions = {
    db: {
      prepare: sql => ({ bind: (...args) => {
        assert.deepEqual(args, [target, 129]);
        return () => db.prepare(sql).all(...args);
      } }),
      async batch(statements) {
        state.queries++;
        await state.beforeRead?.();
        return statements.map(statement => ({ success: true, results: statement() }));
      },
    },
    permitted: (reader, scope) => state.allowed && reader === operator && scope.target === target &&
      scope.classification === "public" && scope.namespace === primary && scope.binding === entry.binding &&
      scope.name === query.name && scope.kind === query.kind,
    visibility: (reader, scope, event) => event.actor === bob && state.hidden ? "private" : "public",
  };
  Object.assign(weights.values, { uniqueUsers: 1, comments: 1, links: 1 });
  return { ...f, db, first, target, state };
}

test("session counts distinct public participants, comments and direct links after admission only", async t => {
  const { lookup, state, first, primary, objects, target } = await interactionDirectory(t);
  await lookup(operator, { ...query, namespace: primary });
  await lookup(operator, { ...query, kind: "data" });
  objects.get(target).status = "withdrawn";
  assert.equal((await lookup(operator)).winner, null);
  objects.get(target).status = "verified";
  state.allowed = false;
  assert.equal((await lookup(operator)).winner.score, 0);
  assert.equal(state.queries, 0);
  state.allowed = true;
  const answer = await lookup(operator);
  const facts = answer.winner.contributions.filter(row => row.source === "public-interactions");
  assert.deepEqual(facts.map(row => [row.signal, row.value]), [["uniqueUsers", 44], ["comments", 91], ["links", 130]]);
  assert.equal(state.queries, 2);
  for (const secret of [alice, bob, operator, first.id, first.value.object, "firstSeen"])
    assert.ok(!JSON.stringify(answer).includes(secret));
  state.hidden = true;
  assert.equal((await lookup(operator)).winner.score, 162);
});

test("a stale public action, visibility, permission or target cancels the live result", async t => {
  const { lookup, trust, weights, state, db, objects, target } = await interactionDirectory(t);
  weights.values.probe = 0;
  trust.extensions = { probe() { state.hidden = true; return 0; } };
  const stale = () => assert.rejects(lookup(operator), { code: "stale" });
  await stale();
  state.hidden = false;
  trust.extensions.probe = () => { state.allowed = false; return 0; };
  await stale();
  state.allowed = true;
  trust.extensions.probe = () => { db.exec("DELETE FROM publication_refs WHERE seq=1"); return 0; };
  await stale();
  trust.extensions.probe = () => 0;
  state.queries = 0;
  state.beforeRead = () => { if (state.queries === 2) objects.get(target).status = "withdrawn"; };
  await stale();
  objects.get(target).status = "verified";
  db.prepare("UPDATE events SET actor=? WHERE seq=2").run(bob);
  await stale();
});

test("an oversized public reference history never contributes a partial count", async t => {
  const { lookup, db, target } = await interactionDirectory(t);
  const ref = db.prepare("INSERT INTO publication_refs VALUES(?,?)");
  const event = db.prepare("INSERT INTO events VALUES(?,?,?,?,?,NULL)");
  for (let seq = 4; seq <= 129; seq++) {
    event.run(seq, target, alice, "chat", 9000);
    ref.run(target, seq);
  }
  const { winner } = await lookup(operator);
  for (const signal of ["uniqueUsers", "comments", "links"]) {
    const contribution = winner.contributions.find(row => row.signal === signal);
    assert.equal(contribution.value, null);
    assert.equal(contribution.points, 0);
  }
});

test("a signed binding hold removes only that candidate, never retargets a pin or exposes a hidden match", async t => {
  const { storage, put, publish, search, primary, trust, denied, delegates } = await fixture(t);
  const old = put("first"), alternative = put("another owner"), replacement = put("corrected");
  const { entry } = await publish(alice, old);
  await publish(bob, alternative);
  const resolve = () => search.resolve(query, alice);
  const exact = () => search.resolve({ ...query, namespace: primary }, alice,
    { pin: { binding: entry.binding, target: old } });
  assert.equal((await resolve()).winner.target, old);
  // Install intake on the same catalog after both services have opened.
  const report = await intakeFor({ db: storage, query: { namespace: primary } });
  const decision = await report(entry.binding, "binding");
  const annotated = await resolve();
  assert.equal(annotated.winner.target, old);
  assert.deepEqual(annotated.trace.takedowns, [{ scope: "binding", state: "annotated",
    rationale: "abusive-content", label: "under takedown review" }]);
  await decision.suspend();
  const social = trust.social;
  trust.social = scope => {
    assert.notEqual(scope.binding, entry.binding);
    return social(scope);
  };
  const fallback = await resolve();
  assert.deepEqual(fallback.ranked.map(row => row.target), [alternative]);
  assert.deepEqual(fallback.trace.takedowns, [{ scope: "binding", state: "suspended", rationale: "abusive-content" }]);
  for (const secret of [entry.binding, old, "Private decision", "Private report"])
    assert.equal(JSON.stringify(fallback).includes(secret), false);
  denied.add(primary);
  assert.equal((await resolve()).trace.takedowns, undefined);
  denied.clear();
  assert.equal((await search.resolve({ ...query, kind: "data" }, alice)).trace.takedowns, undefined);
  await publish(alice, replacement);
  assert.equal((await resolve()).winner.target, replacement);
  assert.equal((await exact()).winner, null);
  assert.deepEqual(delegates.history(primary, query.name, "public").map(row => row.event.target), [replacement, old]);
  await decision.clear();
  assert.equal((await exact()).winner.target, old);
  assert.equal((await resolve()).winner.target, replacement);
});

test("signed path and namespace suspensions compose without freezing grants, revocations or other publishers", async t => {
  const { storage, put, publish, search, primary, names, keys, authority, delegates } = await fixture(t);
  const target = put("one shared object");
  const { entry } = await publish(alice, target);
  names.set(entry.binding, "alias");
  const resolve = () => search.resolve({ name: "alias", namespace: primary }, alice);
  const report = await intakeFor({ db: storage, query: { namespace: primary } });
  const path = await report(digest(new TextEncoder().encode(query.name)), "name");
  await path.suspend();
  assert.equal((await resolve()).winner, null);
  await assert.rejects(publish(alice, target), /Namespace action refused/);
  await publish(bob, target);
  await publish(alice, target, "another-path");
  const root = await report(primary, "namespace-resolution");
  await root.suspend();
  await path.clear();
  assert.equal((await resolve()).winner, null);
  await assert.rejects(publish(alice, target, "another-path"), /Namespace action refused/);
  const { proof } = await authority.primary(alice);
  const control = async fields => delegates.commit(await signNamespaceAction(keys.get(alice), {
    schema: "id.namespace.action/v1", namespace: primary, owner: alice, actor: alice, era: proof.id,
    grant: null, nonce: crypto.randomUUID(), at: Date.now(), ...fields,
  }));
  const grant = await control({ operation: "grant", area: {
    namespace: primary, role: "publish", recipient: bob, prefix: "another-path",
    start: Date.now(), end: Date.now() + 1000,
  } });
  await control({ operation: "revoke", target: grant.id });
  await root.clear();
  assert.equal((await resolve()).winner.target, target);
  await publish(alice, target, "another-path");
});

test("object decisions cover server answers and the publication transaction after countersigning", async t => {
  const { storage, put, publish, search, primary, canonical, authority, delegates } = await fixture(t);
  const target = put("server answer"), other = put("available");
  await publish(alice, other);
  const official = await publish(operator, target);
  const resolve = () => canonical.resolve(query.name, "today", "public");
  const report = await intakeFor({ db: storage, query: { namespace: primary } });
  const object = await report(target);
  assert.equal((await resolve()).trace.takedowns[0].state, "annotated");
  const attest = authority.attestAction.bind(authority);
  authority.attestAction = async (...args) => {
    authority.attestAction = attest;
    const receipt = await attest(...args);
    await object.suspend();
    return receipt;
  };
  await assert.rejects(publish(alice, target), /Namespace action refused/);
  assert.deepEqual(delegates.history(primary, query.name, "public").map(row => row.event.target), [other]);
  await assert.rejects(publish(operator, target), /Canonical namespace refused/);
  await assert.rejects(resolve(), /Canonical namespace refused/);
  assert.equal((await search.resolve(query, alice)).winner.target, other);
  assert.equal((await canonical.history(query.name, "today", "public"))[0].id, official.entry.binding);
  await object.clear();
  assert.equal((await resolve()).id, official.entry.binding);
  await publish(alice, target);
});

test("an indirect byte hold removes the entire verified candidate only after the type and evidence match", async t => {
  const { storage, put, publish, search, primary, objects } = await fixture(t);
  const dep = put("dependency"), target = put("root", { dependencies: [dep] });
  await publish(alice, target);
  const report = await intakeFor({ db: storage, query: { namespace: primary } });
  const bytes = await report(objects.get(dep).file.hash);
  await bytes.suspend();
  const answer = await search.resolve(query, alice);
  assert.equal(answer.winner, null);
  assert.deepEqual(answer.trace.takedowns, [{ scope: "object", state: "suspended", rationale: "abusive-content" }]);
  objects.get(dep).classification = "private";
  assert.equal((await search.resolve(query, alice)).trace.takedowns, undefined);
  objects.get(dep).classification = "public";
  await bytes.clear();
  assert.equal((await search.resolve(query, alice)).winner.target, target);
});

test("public interaction reads skip withheld candidates and reject a ruling during the last read", async t => {
  const { storage, primary, target, lookup, state } = await interactionDirectory(t);
  const report = await intakeFor({ db: storage, query: { namespace: primary } });
  const decision = await report(target);
  state.beforeRead = async () => { if (state.queries === 2) await decision.suspend(); };
  await assert.rejects(lookup(operator), { code: "stale" });
  assert.equal(state.queries, 2);
  assert.equal((await lookup(operator)).winner, null);
  assert.equal(state.queries, 2);
  await decision.clear();
  assert.equal((await lookup(operator)).winner.target, target);
});
