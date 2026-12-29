import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { forkSelection } from "../src/fork-selection.mjs";
import { GraphForks, verifyFork } from "../src/graph-forks.mjs";
import { mergeRevisions } from "../src/graph-compare.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { NamespaceSignals } from "../src/namespace-signals.mjs";
import { NamespaceSearch } from "../src/namespace-search.mjs";
import { RANK_SIGNALS } from "../src/namespace-ranking.mjs";
import { catalogDb } from "./catalog-db.mjs";

const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64);
const id = n => digest(Uint8Array.of(n));
function text(label) {
  const bytes = new TextEncoder().encode(label);
  const file = { kind: "file", format: "text", label: "notes", sources: [], size: bytes.length, hash: digest(bytes) };
  return { id: descriptor(file), file, bytes };
}

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const keys = new Map(), roots = new Map(), pins = new Map(), hidden = new Set(), originals = new Map();
  const bindings = [];
  for (const actor of [alice, bob]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    keys.set(actor, pair.privateKey);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    const { genesis, proof } = await authority.primary(actor);
    roots.set(actor, { namespace: genesis.id, era: proof.id });
  }
  const home = (await authority.primary(alice)).claim.event.home;
  const origin = (label, classification = "public", document = null) => {
    const object = typeof label === "string" ? text(label) : label;
    originals.set(object.id, { ...object, classification, document, proof: id(7) });
    return object.id;
  };
  const base = origin("line one\nline two");
  const trust = {
    key: actor => pins.get(actor), ceiling: actor => actor === alice ? "private" : "public",
    object: target => originals.get(target), canRead: target => !hidden.has(target),
    authorize: () => id(8), bindings: object => bindings.filter(item => item.target === object),
    policy: () => id(9),
  };
  const forks = new GraphForks(authority, trust);
  const restart = () => new GraphForks(new NamespaceAuthority(storage), trust);
  const sign = (actor, operation, data, change = {}) => signControl(keys.get(actor), {
    schema: "id.namespace.control/v1", actor, ...roots.get(actor), operation,
    nonce: crypto.randomUUID(), at: Date.now(), data, ...change,
  });
  const propose = (parent, output, extra = {}) => ({
    target: output.id, base: parent, parents: [parent], classification: "public", nominated: false, ...extra,
  });
  const fork = async (actor, parent, output, extra) =>
    forks.commit(await sign(actor, "fork", propose(parent, output, extra)), output);
  return { forks, authority, home, keys, roots, trust, bindings, hidden, base, origin, restart, propose, sign, fork };
}

test("two independent signed children survive restart, related posts cannot become ancestors", async t => {
  const { forks, base, origin, fork, sign, propose, home, restart, authority, hidden } = await fixture(t);
  const left = text("my change"), right = text("their change"), similar = origin("their change ");
  const first = await fork(alice, base, left);
  const second = await fork(bob, base, right, { nominated: true });
  const linked = await forks.commit(await sign(bob, "related", { source: base, target: similar, classification: "public" }));
  for (const record of [first, second, linked]) {
    assert.ok(await verifyFork(record, home));
    assert.equal(await verifyFork(record, "f".repeat(64)), false);
    assert.equal(await verifyFork({ ...record, evidence: { ...record.evidence, authorization: id(19) } }, home), false);
  }
  const reopened = restart();
  const view = await reopened.view(base, bob);
  assert.deepEqual(view.children, [first, second]);
  assert.deepEqual(view.related, [linked]);
  assert.deepEqual((await reopened.view(similar, bob)).parents, []);
  assert.equal((await reopened.view(left.id, bob)).revision.signed.event.data.nominated, false);
  await assert.rejects(reopened.preview({ base, left: left.id, right: similar }, alice));
  const next = text("new version");
  await reopened.commit(await sign(alice, "update", propose(left.id, next)), next);
  assert.deepEqual((await reopened.view(next.id, bob)).parents, [left.id]);
  assert.deepEqual((await reopened.view(left.id, bob)).object.bytes, left.bytes);
  hidden.add(right.id);
  assert.deepEqual((await reopened.view(base, alice)).children, [first]);
  assert.equal(await reopened.view(right.id, alice), null);
  assert.throws(() => authority.sql("DELETE FROM graph_forks"), /immutable/);
  assert.throws(() => authority.sql("UPDATE graph_fork_bytes SET start=10"), /immutable/);
});

test("bounded revision reads refuse an extra edge, missing byte or permission lost at delivery", async t => {
  const { forks, base, fork, hidden } = await fixture(t);
  const left = text("left"), right = text("right");
  await fork(alice, base, left);
  await fork(bob, base, right);
  const bytes = (await forks.view(base, alice)).object.bytes.length + left.bytes.length + right.bytes.length;
  await assert.rejects(forks.prepareView(base, alice, { edges: 1, bytes }));
  await assert.rejects(forks.prepareView(base, alice, { edges: 2, bytes: bytes - 1 }), { code: "budget" });
  const read = await forks.prepareView(base, alice, { edges: 2, bytes });
  assert.equal(read().children.length, 2);
  hidden.add(left.id);
  assert.throws(read, { code: "stale" });
});

test("authorization, descriptor, scope and visibility are checked independently and after signing", async t => {
  const { base, origin, forks, propose, fork, sign, roots, authority, trust } = await fixture(t);
  const output = text("private working copy"), secret = origin("secret", "private");
  await assert.rejects(fork(alice, secret, output));
  await assert.rejects(fork(bob, secret, output, { classification: "private" }));
  await assert.rejects(fork(alice, secret, output, { classification: "private", nominated: true }));
  await assert.rejects(fork(alice, base, output, { similarity: 0.99 }));
  await assert.rejects(fork(alice, base, output, { base: secret }));
  await assert.rejects(fork(alice, base, text("line one\nline two")));
  const proposal = propose(base, output);
  await assert.rejects(forks.commit(await sign(bob, "fork", proposal, roots.get(alice)), output));
  const signed = await sign(alice, "fork", proposal);
  await assert.rejects(forks.commit({ ...signed, signature: "0".repeat(128) }, output));
  await assert.rejects(forks.commit(signed, { ...output, bytes: Uint8Array.of(1) }));
  const attest = authority.attestAction.bind(authority);
  authority.attestAction = async (...args) => {
    authority.attestAction = attest;
    const result = await attest(...args);
    trust.authorize = () => id(55);
    return result;
  };
  await assert.rejects(forks.commit(signed, output));
  assert.deepEqual((await forks.view(base, alice)).children, []);
  const privateEdit = await fork(alice, secret, output, { classification: "private" });
  assert.equal(await forks.view(output.id, bob), null);
  assert.equal((await forks.view(output.id, alice)).revision.id, privateEdit.id);
  await assert.rejects(forks.commit(privateEdit.signed, output));
  await assert.rejects(fork(alice, base, output));
  const large = text("word ".repeat(120000));
  await fork(alice, base, large);
  assert.equal(authority.sql("SELECT count(*) AS n FROM graph_fork_bytes WHERE target=?", large.id)[0].n, 2);
  assert.deepEqual((await forks.view(large.id, alice)).object.bytes, large.bytes);
});

test("only a resolved merge against the exact shared base can publish a new head", async t => {
  const { base, forks, fork, origin, sign, trust } = await fixture(t);
  const left = text("ours"), right = text("theirs");
  await fork(alice, base, left);
  await fork(bob, base, right);
  trust.merge = mergeRevisions;
  const pair = { base, left: left.id, right: right.id };
  await assert.rejects(forks.preview({ ...pair, base: origin("unrelated") }, alice));
  const blocked = await forks.preview(pair, alice);
  assert.equal(blocked.output, null);
  assert.equal(blocked.conflicts.length, 1);
  const [conflict] = blocked.conflicts;
  assert.deepEqual([conflict.left, conflict.right], ["ours", "theirs"]);
  const resolutions = [{ conflict: conflict.conflict, choice: "left" }];
  const plan = await forks.preview({ ...pair, resolutions }, alice), merged = plan.output;
  assert.deepEqual(merged.bytes, left.bytes);
  assert.notEqual(merged.id, left.id);
  const data = { target: merged.id, parents: [left.id, right.id], base, nominated: false,
    classification: "public", proof: plan.proof, resolutions };
  await assert.rejects(forks.commit(await sign(alice, "merge", { ...data, resolutions: [] }), merged), { code: "conflict" });
  await assert.rejects(forks.commit(await sign(alice, "merge", { ...data, proof: id(99) }), merged));
  const record = await forks.commit(await sign(alice, "merge", data), merged);
  assert.deepEqual(record.evidence.inputs.map(row => row.id), [base, left.id, right.id]);
  assert.deepEqual((await forks.view(merged.id, alice)).parents, data.parents);
  for (const parent of [left.id, right.id]) assert.equal((await forks.view(parent, alice)).children[0].id, record.id);
  assert.equal((await forks.view(base, alice)).children.length, 2);
});

test("doc heads share the fork graph and require a descriptor-scoped document engine receipt", async t => {
  const { origin, fork, forks, trust, sign } = await fixture(t);
  const document = id(33), base = origin(documentHead(document, "checkpoint"), "public", document);
  const left = documentHead(document, "doc A"), right = documentHead(document, "doc B"),
    output = documentHead(document, "doc AB");
  await assert.rejects(fork(alice, base, left), { code: "document" });
  trust.documentRevision = async () => true;
  await assert.rejects(fork(alice, base, left), { code: "document" });
  let checks = 0;
  trust.documentRevision = () => ++checks === 1;
  await assert.rejects(fork(alice, base, left), { code: "document" });
  assert.equal((await forks.view(base, alice)).children.length, 0);
  trust.documentRevision = ({ base: source, output: target }) =>
    source.id === base && [left.id, right.id].includes(target.id);
  await assert.rejects(fork(alice, base, output), { code: "document" });
  await assert.rejects(fork(alice, base, text("plain text")), { code: "document" });
  await fork(alice, base, left);
  await fork(bob, base, right);
  const pair = { base, left: left.id, right: right.id };
  trust.merge = () => assert.fail("document routed to text merger");
  await assert.rejects(forks.preview(pair, alice));
  trust.documentMerge = plan => {
    for (const item of [plan.base, plan.left, plan.right]) assert.equal(item.document, document);
    return { conflicts: [], output, proof: id(34) };
  };
  const { proof } = await forks.preview(pair, alice);
  const data = { base, parents: [left.id,right.id], target: output.id, classification: "public",
    nominated: false, proof, resolutions: [] };
  const result = await forks.commit(await sign(alice, "merge", data), output);
  assert.equal(result.evidence.document, document);
  assert.equal((await forks.view(output.id, bob)).object.document, document);
});

// Same canonical PM snapshot descriptors as graphDocumentRevision in the
// web adapter. The signed catalog links each head to the shared document.
function documentHead(document, value) {
  const pm = { content: [{ content: [{ text: value, type: "text" }], type: "paragraph" }], type: "doc" };
  const bytes = new TextEncoder().encode(JSON.stringify(pm, null, 2));
  const head = digest(bytes).split(".")[1];
  const source = graphRecord({ schema: "id.collab.revision/v1", doc: document, head }).id;
  const file = { kind: "file", format: "record", label: "id.collab.snapshot/v1",
    sources: [source], hash: digest(bytes), size: bytes.length };
  return { id: descriptor(file), file, bytes };
}

for (const kind of ["text", "document"]) test(kind + " heads retain a pin when the typed ranking winner changes", async t => {
  const { authority, base: original, forks, keys, roots, trust, bindings, fork, origin } = await fixture(t);
  const document = kind === "document" ? id(47) : null;
  const revision = value => document ? documentHead(document, value) : text(value);
  const base = document ? origin(revision("base"), "public", document) : original;
  const one = revision("first candidate"), two = revision("second candidate"), personal = revision("personal");
  if (document) trust.documentRevision = ({ base: parent, output }) =>
    parent.id === base && [one.id, two.id, personal.id, revision("private child").id].includes(output.id);
  await fork(alice, base, one, { nominated: true });
  await fork(bob, base, two, { nominated: true });
  await fork(alice, base, personal);
  const hidden = revision("private child");
  await fork(alice, base, hidden, { classification: "private" });
  assert.equal((await forks.view(one.id, bob)).object.document, document);
  assert.equal(await forks.resolve(base, bob, { pin: hidden.id }), null);
  assert.equal((await forks.resolve(base, alice, { pin: hidden.id })).target, hidden.id);
  const files = new Map([one, two, personal].map(file => [file.id, file]));
  let preferred = one.id;
  Object.assign(trust, {
    normalize: raw => ({ raw, normalized: raw, skeleton: raw }),
    eligible: () => true, exists: target => files.has(target), index: () => bindings,
    weights: () => ({ version: id(11), values: Object.fromEntries(RANK_SIGNALS.map(k => [k, k === "own" ? 1 : 0])) }),
    social: scope => ({ own: preferred === scope.target }),
    evidence: scope => ({ ...scope, ...files.get(scope.id), status: "verified", classification: "public",
      expires: Date.now() + 10000, retained: true, complete: true, kind, signature: null,
      executable: false, dependencies: [], dynamic: [], effects: [],
      authority: id(25), provenance: id(26), custody: id(27), verifier: id(28) }),
  });
  const delegates = new NamespaceDelegates(authority, trust);
  for (const [actor, target] of [[alice, one.id], [bob, two.id]]) {
    const { namespace, era } = roots.get(actor);
    const publish = await delegates.commit(await signNamespaceAction(keys.get(actor), {
      schema: "id.namespace.action/v1", namespace, owner: actor, actor, era, grant: null,
      at: Date.now(), nonce: crypto.randomUUID(), operation: "publish", path: "notes", version: "", target,
    }));
    bindings.push({ namespace, target, binding: publish.id, path: "notes", version: "", current: true });
  }
  trust.signals = new NamespaceSignals(authority, trust);
  const search = new NamespaceSearch(authority, trust);
  trust.rank = (query, reader, records) => {
    assert.deepEqual(records.map(row => row.signed.event.data.target), [one.id, two.id]);
    return search.resolve(query, reader);
  };
  const query = { name: "notes", kind }, pin = { pin: one.id };
  trust.active = () => true;
  const journal = forkSelection(authority, forks, trust, bob, query);
  async function retain(option) {
    const { target, rule, trace } = await journal.resolve(base, option);
    return journal.remember({ parent: base, target, rule, trace });
  }
  const fixed = await retain(pin), previous = await retain({ query });
  const first = await forks.resolve(base, bob, { query });
  assert.equal(first.target, one.id);
  assert.equal(first.trace.policy, trust.policy());
  assert.equal(first.trace.winner, bindings[0].binding);
  preferred = two.id;
  const next = await retain({ query });
  const reopened = forkSelection(authority, forks, trust, bob, query);
  assert.equal((await reopened.replay(fixed)).target, one.id);
  assert.equal((await reopened.replay(previous)).target, one.id);
  assert.equal((await reopened.replay(next)).target, two.id);
  assert.equal((await forks.resolve(base, bob, { query })).target, two.id);
  assert.equal((await forks.resolve(base, bob, pin)).target, one.id);
  assert.equal((await forks.resolve(base, bob, { pin: personal.id })).target, personal.id);
  assert.equal(await forks.resolve(base, bob, { pin: id(95) }), null);
  bindings[0].current = false;
  assert.equal((await forks.view(one.id, bob)).bindings[0].current, false);
  assert.equal((await forks.resolve(base, bob, pin)).target, one.id);
  const badRank = weights => ({ winner: { target: personal.id, binding: id(99) },
    trace: { target: personal.id, winner: id(99), weights, policy: trust.policy() } });
  trust.rank = () => badRank(id(1));
  await assert.rejects(forks.resolve(base, bob, { query }), { code: "stale" });
  trust.rank = () => badRank(trust.weights().version);
  await assert.rejects(forks.resolve(base, bob, { query }), { code: "candidate" });
});
