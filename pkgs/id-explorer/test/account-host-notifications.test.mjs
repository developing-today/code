// Oracles: the authenticated Circles timeline, original signed filing
// IDs and equality of notification projections across two account clients.
import assert from "node:assert/strict";
import test from "node:test";
import { contactRecord } from "../src/takedown-copyright.mjs";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const notify = (client, user) => (op, value = {}) =>
  client(user).call("notifications", { owner: user.actor, op, ...value });

test("workerd: one account host delivers real posts and rechecks the selected Circle at open", async t => {
  const { a, b, operator, client, circle, send, restart } = await fixture(t, { accountHost: true, circles: true });
  const { call } = client(a), notices = notify(client, a);
  await circle(a, { op: "list" });
  const { id } = await circle(b, { op: "create", name: "Private reading circle" });
  await circle(b, { op: "add", circle: id, member: a.actor });
  const post = (text, replyTo = null) => ({ op: "post", circle: id, nonce: crypto.randomUUID(), text, replyTo });
  const root = await circle(b, post("First post"));
  const selected = { owner: a.actor, circle: id, post: root.id };
  const rooms = await call("circle-choices", { owner: a.actor });
  assert.deepEqual(rooms.rooms.map(row => row.id), [id]);
  const topics = await call("circle-topics", selected);
  assert.deepEqual(topics.map(row => row.kind), ["chatroom", "thread", "user"]);
  await assert.rejects(client(operator).call("circle-topics", selected));
  for (const { kind, subject } of topics) await notices("follow", { kind, subject, enabled: true });
  assert.deepEqual(await notices("inbox"), []);
  const reply = post("Private reply", root.id);
  await send(operator, "refuse-post", true);
  await circle(b, reply, 503);
  assert.deepEqual(await notices("inbox"), []);
  await send(operator, "refuse-post", false);
  const saved = await circle(b, reply);
  assert.deepEqual(await circle(b, reply), saved);
  const cards = await notices("inbox");
  assert.equal(cards.length, 1);
  const [card] = cards;
  assert.equal(card.kind, "comment");
  assert.equal(card.destination, "activity");
  for (const hidden of [id, saved.id, root.id, b.actor, "Private"]) assert.ok(!JSON.stringify(card).includes(hidden));
  const open = () => call("circle-open", { owner: a.actor, id: card.id });
  const route = await open();
  assert.equal((await circle(a, route)).object.text, reply.text);
  const { readCircle } = client(a);
  assert.deepEqual(await readCircle(route), { viewer: a.actor, circle: id, id: saved.id, text: reply.text });
  await assert.rejects(readCircle({ ...route, op: "remove" }));
  await assert.rejects(client(b).readCircle(route));
  await assert.rejects(readCircle(route, AbortSignal.abort()));
  await notices("mark", { id: card.id, read: true });
  await restart();
  assert.deepEqual(await notices("inbox"), [{ ...card, read: true }]);
  await send(operator, "revoke", card.ref);
  await assert.rejects(open());
  assert.deepEqual(await notices("inbox"), []);
  await send(operator, "revoke", null);
  assert.equal((await open()).id, saved.id);
  await circle(b, { op: "remove", circle: id, member: a.actor });
  await assert.rejects(open());
  await assert.rejects(readCircle(route));
  await assert.rejects(call("circle-topics", selected));
  assert.deepEqual(await notices("inbox"), []);
});

test("workerd: signed intake and retained receipt IDs reach the shared account review inbox", async t => {
  const { a, b, operator, client, send, restart } = await fixture(t, { accountHost: true, circles: true });
  const filer = client(a), id = client(operator), pm = client(operator);
  const graph = await filer.submit("/takedown", { contact: null, signed: await submit(a, note(a, "T4",
    [object, { scope: "name", id: proof(8), namespace: a.id }])) });
  const person = await filer.call("reportUser", await submit(a, {
    target: b.actor, reason: "Private report", evidence: [],
  }, { operation: "file-user-report" }));
  const copyright = { kind: "regular", claim: null, ownership: null, contact: null };
  const regular = await filer.submit("/takedown", {
    signed: await submit(a, note(a, "T2", [object], { copyright })), contact: null,
  });
  const nonce = crypto.randomUUID(), contact = { realName: "Sample Creator", address: "Sample Street" };
  const rights = { ...copyright, kind: "official", ownership: proof(70),
    contact: contactRecord(a.actor, nonce, contact).commitment };
  const signed = await submit(a, note(a, "T2", [object], {
    copyright: rights, evidence: [{ kind: "first-publish", id: proof(2) }, { kind: "support", id: proof(70) }],
  }), { nonce });
  const official = await filer.submit("/dmca", { contact, signed });
  // Simulate an already-retained private review receipt. No mailbox, mail
  // parsing, user-submitted receipt or network transport is involved.
  const receipt = { source: "retained-delivery", ref: proof(81), kind: "dmca-email",
    classification: "private", at: Date.now() };
  for (const op of ["recordSource", "indexCirclePost"]) await assert.rejects(pm.call(op, receipt));
  assert.deepEqual(await send(operator, "source", { ...receipt, sender: "Extra" }), { refused: true });
  const priority = await send(operator, "source", receipt);
  assert.ok(priority.id);
  assert.deepEqual(await send(operator, "source", receipt), priority);
  const review = (surface, op, value) => surface.call("notifications", { owner: operator.actor, op, ...value });
  const all = await review(pm, "inbox");
  assert.equal(all.length, 6);
  assert.deepEqual(Object.fromEntries(all.map(row => [row.kind, row.ref])), {
    content: graph.id, namespace: graph.id, user: person.id, copyright: regular.id,
    "dmca-form": official.id, "dmca-email": receipt.ref,
  });
  assert.equal((await pm.call("accountReport", person)).report.id, person.id);
  for (const card of all.filter(row => row.destination === "review")) {
    const records = await id.call("reports", { id: card.caseId });
    assert.ok(records.reports.some(row => row.id === card.ref));
  }
  for (const hidden of [a.actor, b.actor, "Sample", "Private", "accuser", "evidence"])
    assert.ok(!JSON.stringify(all).includes(hidden));
  assert.deepEqual(await notify(client, b)("inbox"), []);
  await assert.rejects(notify(client, a)("priority"));
  const [card] = await review(id, "priority");
  assert.equal(card.id, priority.id);
  assert.equal(card.destination, "priority");
  await review(pm, "mark", { id: card.id, read: true });
  await restart();
  assert.deepEqual(await review(id, "priority"), [{ ...card, read: true }]);
  await send(operator, "revoke", receipt.ref);
  assert.deepEqual(await review(id, "priority"), []);
  await assert.rejects(review(pm, "resolve", { id: card.id }));
  await send(operator, "demote", true);
  assert.deepEqual(await review(pm, "inbox"), []);
  await assert.rejects(review(id, "priority"));
});
