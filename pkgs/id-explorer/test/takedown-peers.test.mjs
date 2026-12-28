import assert from "node:assert/strict";
import test from "node:test";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const rule = (operator, filing, item = 0, prior = null, state = "suspended") => submit(operator,
  { filing, item, prior, state, rationale: "abusive-content", reason: "Private decision" },
  { operation: "decide-takedown" });
const visible = (kit, page) => kit.send(kit.operator, "peerNotices", page);
const receive = (kit, packet) => kit.send(null, "receivePeerNotice", packet);
const recognize = (kit, who) => kit.send(kit.operator, "peer", who?.home ?? null);

test("workerd: a scoped hash distinguishes public namespaces without broadening object scope", async t => {
  const { a, b, operator, send } = await fixture(t);
  const name = { scope: "name", id: proof(8), namespace: a.id };
  const other = { ...name, namespace: b.id };
  const file = async targets => send(a, "file", await submit(a, note(a, "T1", targets)));
  assert.deepEqual(await file([name, name]), denied);
  assert.deepEqual(await file([object, { ...object, namespace: a.id }]), denied);
  const { id } = await file([name, other]);
  assert.ok(id);
  const row = namespace => send(a, "inspect", { target: object.id, namespace, binding: proof(6), nameId: name.id });
  const one = await send(operator, "decide", await rule(operator, id));
  assert.equal((await row(a.id)).eligible, false);
  assert.equal((await row(b.id)).eligible, true);
  const two = await send(operator, "decide", await rule(operator, id, 1));
  assert.equal((await row(b.id)).eligible, false);
  const entries = (await send(null, "log")).cases[0].entries;
  assert.deepEqual(entries.map(event => event.hash), [name.id, name.id]);
  assert.deepEqual(entries.map(event => event.namespace), [a.id, b.id]);
  for (const [decision, namespace] of [[one, a.id], [two, b.id]]) {
    const packet = await send(operator, "peerNotice", decision.id);
    assert.equal(packet.notice.namespace, namespace);
    assert.equal(packet.notice.hash, name.id);
  }
  assert.ok((await send(operator, "decide", await rule(operator, id, 0, one.id, "clear"))).id);
  assert.equal((await row(a.id)).eligible, true);
  assert.equal((await row(b.id)).eligible, false);
});

test("workerd: signed home decisions are read-only peer evidence, with revocable recognition", async t => {
  const source = await fixture(t), peer = await fixture(t);
  const { a, b, operator, send } = source;
  await send(operator, "owner", b.actor);
  const { id } = await send(a, "file", await submit(a, note(a, "T4")));
  assert.deepEqual(await send(operator, "peerNotice", id), denied);
  const { id: decision } = await send(operator, "decide", await rule(operator, id));
  assert.deepEqual(await send(a, "peerNotice", decision), denied);
  assert.deepEqual(await send(operator, "peerNotice", decision, "demote"), denied);
  await send(operator, "demote", false);
  const envelope = await send(operator, "peerNotice", decision);
  assert.equal(envelope.notice.action, "suspended");
  assert.equal(envelope.notice.namespace, null);
  assert.equal(envelope.notice.home, a.home);
  for (const hidden of [a.actor, b.actor, operator.actor, "target-account", "Private decision",
    "public-label", "statement", "evidence", "accuser"])
    assert.equal(JSON.stringify(envelope).includes(hidden), false);
  await recognize(source, a);
  assert.deepEqual(await receive(source, envelope), denied);
  assert.deepEqual(await receive(peer, envelope), denied);
  await recognize(peer, a);
  for (const patch of [{ action: "clear" }, { hash: proof(8) }, { status: "reversed-on-counter" },
    { home: peer.a.home }, { reason: "private" }, { at: Date.now() + 10000 }, { original: proof(20) }])
    assert.deepEqual(await receive(peer, { ...envelope, notice: { ...envelope.notice, ...patch } }), denied);
  assert.deepEqual(await receive(peer, { ...envelope, extra: false }), denied);
  assert.deepEqual(await receive(peer, { ...envelope, attestation: null }), denied);
  assert.deepEqual(await visible(peer), []);
  const accepted = await receive(peer, envelope);
  assert.ok(accepted.id);
  assert.deepEqual(await receive(peer, await send(operator, "peerNotice", decision)), accepted);
  assert.deepEqual(await peer.send(peer.a, "peerNotices"), denied);
  assert.deepEqual(await peer.send(null, "peerNotices"), denied);
  assert.deepEqual(await visible(peer, { after: -1 }), denied);
  const [row] = await visible(peer);
  assert.equal(row.provenance, decision);
  assert.equal(row.attestation, undefined);
  assert.equal((await visible(peer)).length, 1);
  await peer.restart();
  assert.deepEqual(await visible(peer), []);
  await recognize(peer, a);
  assert.deepEqual(await visible(peer), [row]);
  assert.deepEqual(await peer.send(peer.operator, "model"), { freezes: 0, count: 0 });
  assert.deepEqual(await peer.send(null, "log"), { cases: [], after: null });
  assert.equal((await peer.send(peer.a, "inspect", { target: object.id })).eligible, true);
  assert.equal((await peer.send(peer.a, "bytes")).packed, 4);
  assert.equal((await send(a, "bytes")).packed, 1);

  const filed = await peer.send(peer.b, "file", await submit(peer.b, note(peer.b, "T4")));
  const local = await peer.send(peer.operator, "decide", await rule(peer.operator, filed.id));
  assert.ok(local.id);
  assert.equal((await peer.send(peer.a, "bytes")).packed, 1);
  const cleared = await send(operator, "decide", await rule(operator, id, 0, decision, "clear"));
  const update = await send(operator, "peerNotice", cleared.id);
  assert.equal(update.notice.action, "clear");
  assert.ok((await receive(peer, update)).id);
  assert.deepEqual((await visible(peer, { limit: 1, after: row.seq })).map(item => item.action), ["clear"]);
  assert.equal((await send(a, "bytes")).packed, 4);
  assert.equal((await peer.send(peer.a, "bytes")).packed, 1);
  await recognize(peer, null);
  assert.deepEqual(await visible(peer), []);
  assert.deepEqual(await receive(peer, update), denied);
});

test("workerd: the peer handoff excludes sealed records and rechecks privacy after signing", async t => {
  const { a, b, operator, send } = await fixture(t);
  const { id } = await send(a, "file", await submit(a, note(a, "T4", [object, { ...object, id: proof(6) }])));
  const first = await send(operator, "decide", await rule(operator, id));
  const next = await send(operator, "decide", await rule(operator, id, 1));
  assert.deepEqual(await send(operator, "peerNotice", first.id, "seal"), denied);
  assert.deepEqual(await send(operator, "peerNotice", first.id), denied);
  assert.equal((await send(operator, "peerNotice", next.id)).notice.hash, proof(6));
  await send(operator, "seal", null);
  assert.ok((await send(b, "file", await submit(b, note(b, "T1", [{ ...object, id: proof(7) }])))).id);
  assert.deepEqual(await send(operator, "peerNotice", first.id), denied);
  assert.deepEqual(await send(operator, "peerNotice", next.id), denied);
});

test("workerd: post-counter reversal references the original ruling without lifting a peer's policy", async t => {
  const source = await fixture(t), peer = await fixture(t);
  let { a, b, operator, send, login } = source;
  await recognize(peer, a);
  await send(operator, "owner", b.actor);
  const { id } = await send(a, "file", await submit(a, note(a, "T4")));
  const { id: decision } = await send(operator, "decide", await rule(operator, id));
  let prior = decision, offset = 0;
  const transfer = async () => {
    const packet = await send(operator, "peerNotice", prior);
    assert.ok((await receive(peer, packet)).id);
  };
  const act = async (user, action, details) => {
    const signed = await submit(user, { decision, prior, action, details },
      { operation: "review-takedown", at: Date.now() + offset });
    prior = (await send(user, "review", signed)).id;
    assert.ok(prior);
  };
  await transfer();
  await act(operator, "send", {});
  await act(b, "counter", { evidence: proof(12) });
  await act(operator, "screen", { accepted: true, rationale: "reviewed" });
  offset = 15 * 86400000;
  await send(operator, "clock", offset);
  await peer.send(peer.operator, "clock", offset);
  operator = await login(operator.keys);
  peer.operator = await peer.login(peer.operator.keys);
  await act(operator, "decide", { outcome: "restore", rationale: "reviewed" });
  await transfer();
  const notices = await visible(peer);
  assert.deepEqual(notices.map(row => row.status), ["stands", "reversed-on-counter"]);
  assert.equal(notices.at(-1).original, decision);
  assert.deepEqual(await peer.send(peer.operator, "model"), { freezes: 0, count: 0 });
});
