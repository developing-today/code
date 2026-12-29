import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { GlobalRegistry, approveHome, registerLocal, registrationId, signHome, verifyHome } from "../src/namespace-global.mjs";
import { graphRecord, namedGenesis, NamespaceAuthority, primaryGenesis } from "../src/namespace-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";

const actor = "u-" + "a".repeat(64);
const id = n => digest(Uint8Array.of(n));
const registry = id(1);
const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() });
const sign = async (key, domain, value) => Buffer.from(await crypto.subtle.sign("Ed25519", key,
  new TextEncoder().encode(domain + "\n" + JSON.stringify(value)))).toString("hex");
async function signer() {
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const pin = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  return { pin, privateKey: keys.privateKey };
}

async function fixture(t) {
  const clock = { now: Date.UTC(2026, 11, 21) };
  t.mock.method(Date, "now", () => clock.now);
  const catalog = () => {
    const storage = catalogDb();
    t.after(storage.close);
    return new NamespaceAuthority(storage);
  };
  const authority = catalog();
  const operators = await Promise.all([signer(), signer(), signer()]);
  const options = { registry, normalize, threshold: 2, operators: operators.map(k => k.pin) };
  const open = patch => new GlobalRegistry(authority, { ...options, ...patch });
  const directory = open();
  async function vote(entry, signers = operators.slice(0, 2)) {
    return Promise.all(signers.map(({ privateKey, pin }) => approveHome(privateKey, pin, entry)));
  }
  const admit = async entry => directory.submit(entry, await vote(entry));
  async function local(raw = "Studio", classification = "public") {
    const server = catalog();
    const primary = await server.primary(actor);
    const claims = new NamedClaims(server, { normalize, evidence: (account, normalized, skeleton) => ({
      actor: account, owner: account, normalized, skeleton, issued: clock.now, expires: clock.now + 60000,
      standing: "good", classification, ceiling: "private", gate: "standard", verification: null,
      minAgeMs: 0, minActivity: 1,
    }) });
    const claim = raw === null ? primary : await claims.claim(actor, raw);
    const namespace = claim.genesis.id;
    const emit = patch => registerLocal(server, { registry, namespace, normalize, sequence: 1,
      previous: null, active: true, expires: clock.now + 60000, ...patch });
    return { server, namespace, emit, claim };
  }
  return { directory, open, authority, operators, clock, vote, admit, local };
}

test("oracle: a registry requires distinct pinned operators approving this exact home and statement", async t => {
  const { open, directory, local, vote, operators, authority } = await fixture(t);
  const home = await local();
  const entry = await home.emit();
  const [a, b] = await vote(entry);
  assert.throws(() => open({ threshold: 1 }));
  assert.throws(() => open({ operators: [a.operator, a.operator] }));
  assert.throws(() => open({ threshold: 3 })); // The existing registry pins its founding policy.
  const outsider = await signer();
  for (const approvals of [[], [a], [a, a], [a, { ...a, operator: b.operator }],
    await vote(entry, [operators[0], outsider]), await vote(await home.emit({ expires: entry.current.expires + 1 }))])
    await assert.rejects(directory.submit(entry, approvals));
  await assert.rejects(open({ registry: id(2) }).submit(entry, [a, b]));
  const wrongKey = await signHome(outsider.privateKey, {
    home: entry.home, genesis: entry.genesis, claim: entry.claim, current: entry.current,
  });
  await assert.rejects(directory.submit(wrongKey, await vote(wrongKey)));
  assert.equal(authority.sql("SELECT count(*) AS n FROM registry_entries")[0].n, 0);
  const proof = await directory.submit(entry, [b, a]);
  assert.equal(proof.id, registrationId(proof.entry, proof.approvals));
  assert.ok(proof.approvals[0].operator < proof.approvals[1].operator);
  const restarted = open({ operators: operators.map(k => k.pin).reverse() });
  assert.deepEqual(await restarted.recognize(entry, proof), { id: proof.id, ...entry.current });
  assert.throws(() => authority.sql("DELETE FROM registry_entries"), /immutable registry record/);
  assert.throws(() => authority.sql("UPDATE registry_policy SET policy='x'"), /immutable registry record/);
});

test("oracle: independent homes with the same creator and spelling remain distinct without mirror imports", async t => {
  const { directory, local, admit, clock } = await fixture(t);
  const a = await local(), b = await local("STUDIO");
  const first = await admit(await a.emit()), second = await admit(await b.emit());
  assert.notEqual(first.entry.home, second.entry.home);
  assert.notEqual(a.namespace, b.namespace);
  const found = await directory.discover("studio");
  assert.deepEqual(found.map(row => row.id).sort(), [first.id, second.id].sort());
  assert.ok(Object.isFrozen(found) && Object.isFrozen(found[0].entry.current));
  for (const proof of found) assert.equal((await directory.recognize(proof.entry, proof)).owner, actor);
  const removed = await admit(await a.emit({ sequence: 2, previous: first.id, active: false, expires: clock.now + 10 }));
  assert.equal(directory.current(removed.id), false);
  assert.equal(directory.current(first.id), false);
  await assert.rejects(directory.recognize(first.entry, first));
  await assert.rejects(directory.submit(first.entry, first.approvals));
  clock.now += 10;
  assert.deepEqual(await directory.discover("Studio"), [second]);
  clock.now = second.entry.current.expires;
  assert.deepEqual(await directory.discover("Studio"), []);
});

test("oracle: one winner per predecessor, stale branches never reappear, and approvals cannot be replayed", async t => {
  const { directory, local, admit, clock } = await fixture(t);
  const home = await local(null);
  const first = await admit(await home.emit());
  assert.equal(first.entry.current.claimClass, "primary");
  assert.equal(first.entry.current.era, home.claim.proof.id);
  const update = { sequence: 2, previous: first.id };
  const one = await home.emit(update), two = await home.emit({ ...update, expires: clock.now + 12345 });
  const race = await Promise.allSettled([admit(one), admit(two)]);
  assert.equal(race.filter(row => row.status === "rejected").length, 1);
  const winner = race.find(row => row.status === "fulfilled").value;
  await assert.rejects(admit(await home.emit({ sequence: 3, previous: first.id })));
  await assert.rejects(admit(await home.emit({ sequence: 4, previous: winner.id })));
  assert.deepEqual(await directory.discover(actor), [winner]);
  assert.equal(directory.current(first.id), false);
  clock.now = winner.entry.current.expires;
  assert.equal(directory.current(winner.id), false);
  assert.equal(directory.current(first.id), false);
});

test("oracle: a primary alias keeps its original genesis and spelling after consolidation", async t => {
  const { directory, local, admit, clock } = await fixture(t);
  const home = await local(null);
  const initial = await admit(await home.emit());
  const survivor = "u-" + "b".repeat(64);
  await home.server.primary(survivor);
  // Seed the committed ownership projection produced by #32493.
  home.server.sql("INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started) VALUES(?,?,?,?,?,?)",
    home.namespace, actor, survivor, id(8), "merge", clock.now);
  const merged = await admit(await home.emit({ sequence: 2, previous: initial.id }));
  assert.equal(merged.entry.current.owner, survivor);
  assert.equal(merged.entry.current.era, id(8));
  assert.deepEqual(merged.entry.genesis, initial.entry.genesis);
  assert.deepEqual(await directory.discover(actor), [merged]);
  assert.deepEqual(await directory.discover(survivor), []);
});

test("oracle: private, frozen or released local claims cannot supply a new public registration", async t => {
  const { directory, local, admit, clock } = await fixture(t);
  const hidden = await local("Hidden", "private");
  await assert.rejects(hidden.emit());
  const home = await local();
  await assert.rejects(home.emit({ expires: clock.now + 30 * 86400000 + 1 }));
  const proof = await admit(await home.emit());
  const { sql } = home.server;
  sql("INSERT INTO namespace_freeze VALUES(?, 'full')", home.namespace);
  const update = { sequence: 2, previous: proof.id };
  await assert.rejects(home.emit(update));
  sql("DELETE FROM namespace_spelling WHERE id=?", home.namespace);
  const withdrawal = await home.emit({ ...update, active: false });
  await admit(withdrawal);
  assert.deepEqual(await directory.discover("hidden"), []);
  assert.deepEqual(await directory.discover("studio"), []);
});

// Independent home implementation. The home and operator signatures can
// all be genuine while the original claim or current assignment is invalid.
async function foreign(issuer, nonce, issued) {
  const home = issuer.pin;
  const genesis = JSON.parse(new TextDecoder().decode(namedGenesis(home, actor, nonce.repeat(64)).bytes));
  const namespace = graphRecord(genesis).id;
  const event = { schema: "id.namespace.claim/v1", namespace, actor, authority: primaryGenesis(home, actor).id,
    ...normalize("Studio"), claimClass: "standard", classification: "public", timestamp: issued, home };
  const claim = { schema: "id.namespace.provenance/v1", event, receipt: { algorithm: "Ed25519", issuer: home,
    signature: await sign(issuer.privateKey, "id.namespace.receipt/v1", event) } };
  const proof = graphRecord(claim).id;
  const current = { schema: "id.namespace.home/v1", registry, home, namespace, proof, owner: actor, era: proof,
    raw: "Studio", normalized: "studio", classification: "public", claimClass: "standard",
    sequence: 1, previous: null, issued, expires: issued + 30000, active: true };
  return patch => signHome(issuer.privateKey, { home, genesis, claim, current: { ...current, ...patch } });
}

test("oracle: even quorum-backed claims must bind the origin, ownership era, normalized string and scoped home", async t => {
  const { directory, admit, clock } = await fixture(t);
  const issuer = await signer();
  const emit = await foreign(issuer, "a", clock.now);
  const first = await admit(await emit());
  await assert.rejects(verifyHome(first.entry, { registry, home: "0".repeat(64), normalize }));
  const duplicate = await foreign(issuer, "b", clock.now);
  await assert.rejects(admit(await duplicate()));
  const update = { sequence: 2, previous: first.id };
  for (const patch of [{ proof: id(9) }, { normalized: "other" }, { owner: "group:" + id(4) },
    { claimClass: "verified" }, { raw: actor, normalized: actor }, { issued: clock.now + 1 }])
    await assert.rejects(admit(await emit({ ...update, ...patch })));
  const moved = await admit(await emit({ ...update, era: id(5), owner: "group:" + id(4), raw: "New", normalized: "new" }));
  assert.deepEqual(await directory.discover("Studio"), []);
  assert.deepEqual(await directory.discover("new"), [moved]);
});

test("oracle: snapshot isolation and persisted proof rechecking reject forged or damaged rows", async t => {
  const { directory, local, vote, authority } = await fixture(t);
  const home = await local();
  const entry = structuredClone(await home.emit()), approvals = await vote(entry);
  let touched = false;
  const hostile = Object.defineProperty({ ...entry }, "claim", { get() { touched = true; return entry.claim; } });
  await assert.rejects(directory.submit(hostile, approvals));
  assert.equal(touched, false);
  const pending = directory.submit(entry, approvals);
  entry.current.owner = "u-" + "b".repeat(64);
  approvals[0] = null;
  const proof = await pending;
  assert.equal(proof.entry.current.owner, actor);
  await assert.rejects(directory.recognize(entry, proof));
  const corrupt = structuredClone(proof);
  corrupt.entry.current.owner = entry.current.owner;
  const { sql } = authority;
  sql("DROP TRIGGER immutable_registry_entries_UPDATE");
  sql("UPDATE registry_entries SET record=?", JSON.stringify(corrupt));
  assert.equal(directory.current(proof.id), false);
  await assert.rejects(directory.discover("studio"));
});
