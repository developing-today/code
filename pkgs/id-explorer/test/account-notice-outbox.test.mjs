import assert from "node:assert/strict";
import test from "node:test";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const pending = { pending: true };
const command = (operator, decision, prior, action, details = {}) =>
  submit(operator, { decision, prior, action, details }, { operation: "review-takedown" });
const ruling = (actor, filing, item = 0, prior = null, grant = false, rationale = "fraud-deception") =>
  submit(actor, { filing, item, prior, rationale, state: "suspended", reason: "Private judgment" },
    { operation: grant ? "grant-takedown" : "decide-takedown" });

test("workerd: the outbox checks a current fraud finding and never delivers on a timer", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  await send(operator, "owner", b.actor);
  const { id } = await send(a, "file", await submit(a, note(a, "T4", [{ ...object, id: proof(7) }])));
  const { id: decision } = await send(operator, "decide", await ruling(operator, id));
  assert.ok(decision);
  const queue = bucket => send(operator, "notices", { ...pending, bucket, decision });
  for (const row of [{ bucket: "held" }, { decision }, { ...pending, bucket: "other" },
    { ...pending, decision: "bad" }, { ...pending, decision, after: 1 }])
    assert.deepEqual(await send(operator, "notices", row), denied);
  assert.deepEqual(await send(a, "notices", { ...pending, decision }), denied);
  assert.equal((await queue("due"))[0].delayLimit, null);
  await send(operator, "fraud", true);
  const [row] = await queue("due");
  assert.equal(row.accuser, a.actor);
  assert.equal(row.owner, b.actor);
  assert.equal(row.grant, false);
  assert.equal(row.current, true);
  assert.ok(row.delayLimit > Date.now());
  const reason = "Ongoing fraud <private>", until = Date.now() + 60_000;
  for (const details of [{ reason, until: Date.now() + 600_000 }, { reason: " ", until }])
    assert.deepEqual(await send(operator, "review", await command(operator, decision, decision, "delay", details)), denied);
  const delay = await command(operator, decision, decision, "delay", { reason, until });
  assert.deepEqual(await send(operator, "review", delay, "fraud"), denied);
  await send(operator, "fraud", true);
  const { id: prior } = await send(operator, "review", delay);
  assert.ok(prior);
  const [held] = await queue("held");
  assert.equal(held.delayLimit, null);
  assert.equal(held.due, until);
  assert.equal(held.delayReason, reason);
  assert.equal(held.prior, prior);
  assert.deepEqual(await queue("due"), []);
  assert.deepEqual(await send(operator, "review", await command(operator, decision, decision, "send")), denied);
  await send(operator, "restrict", true);
  assert.deepEqual(await queue("held"), []);
  await send(operator, "restrict", false);
  await send(operator, "clock", 65_000);
  assert.deepEqual(await queue("held"), []);
  assert.equal((await queue("due"))[0].due, until);
  assert.deepEqual(await send(b, "notices"), []);
  await restart(); // The original authority is absent. The notice is immediately due.
  assert.deepEqual(await queue("held"), []);
  const [durable] = await queue("due");
  assert.equal(durable.prior, prior);
  assert.equal(durable.delayReason, reason);
  const deliver = await command(operator, decision, prior, "send");
  assert.deepEqual(await send(operator, "review", deliver, "demote"), denied);
  assert.deepEqual(await queue("due"), denied);
  await send(operator, "demote", false);
  const sent = await send(operator, "review", deliver);
  assert.ok(sent.id);
  assert.deepEqual(await send(operator, "review", deliver), sent);
  assert.deepEqual(await queue("due"), []);
  const inbox = await send(b, "notices");
  assert.equal(inbox.length, 1);
  const [card] = await notify(send, b);
  assert.equal(card.decision, decision);
  assert.equal(inbox[0].sent, sent.id);
  for (const value of [a.actor, operator.actor, reason, proof(38), "Private judgment", "delayLimit"])
    assert.equal(JSON.stringify(inbox).includes(value), false);
});

test("workerd: a newer grant returns an earlier hold to the due queue and cannot bury other notices", async t => {
  const { a, b, operator, send } = await fixture(t);
  await send(operator, "owner", b.actor);
  await send(operator, "fraud", true);
  const targets = Array.from({ length: 16 }, (_, i) => ({ ...object, id: proof(100 + i) }));
  const { id } = await send(a, "file", await submit(a, note(a, "T4", targets)));
  const { id: first } = await send(operator, "decide", await ruling(operator, id));
  const hold = await command(operator, first, first, "delay", { reason: "Ongoing fraud", until: Date.now() + 60_000 });
  assert.ok((await send(operator, "review", hold)).id);
  const due = args => send(operator, "notices", { ...pending, bucket: "due", ...args });
  const held = () => send(operator, "notices", { ...pending, bucket: "held" });
  assert.equal((await held()).length, 1);
  for (let i = 1; i < targets.length; i++) {
    const signed = await ruling(operator, id, i, null, false, "abusive-content");
    assert.ok((await send(operator, "decide", signed)).id);
  }
  const filtered = await due({ limit: 1 });
  assert.equal(filtered[0].target.id, targets[1].id);
  assert.equal(filtered[0].delayLimit, null);
  const { id: newer } = await send(operator, "decide", await ruling(operator, id, 0, first, true));
  const page = await due({ limit: 16 });
  assert.equal(page.length, 16);
  assert.equal(page[0].current, false);
  assert.equal(page[0].decision, first);
  assert.equal(page[0].delayLimit, null);
  assert.deepEqual(await held(), []);
  const next = await due({ limit: 16, after: page.at(-1).seq });
  assert.deepEqual(next.map(row => row.decision), [newer]);
  assert.equal(next[0].grant, true);
  assert.equal(next[0].current, true);
  assert.deepEqual((await due({ decision: newer })).map(row => row.decision), [newer]);
});

const notify = (send, user, op = "inbox", data = {}) =>
  send(user, "notifications", { owner: user.actor, op, ...data });

test("workerd: only signed sends deposit owner cards across restart and merged case changes", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  await send(operator, "owner", b.actor);
  const { id } = await send(a, "file", await submit(a, note(a, "T4")));
  const { id: first } = await send(operator, "decide", await ruling(operator, id));
  const { id: grant } = await send(operator, "decide", await ruling(operator, id, 0, first, true));
  const inbox = () => notify(send, b);
  assert.deepEqual(await notify(send, a), []);
  assert.deepEqual(await notify(send, a, "inbox", { owner: b.actor }), denied);
  assert.deepEqual(await send(b, "notices"), []);
  assert.deepEqual(await inbox(), []);
  const sent = [];
  for (const decision of [first, grant]) {
    const signed = await command(operator, decision, decision, "send");
    const result = await send(operator, "review", signed);
    assert.ok(result.id);
    assert.deepEqual(await send(operator, "review", signed), result);
    sent.push(result.id);
  }
  const newest = await notify(send, b, "inbox", { limit: 1 });
  assert.equal(newest.length, 1);
  const older = await notify(send, b, "inbox", { before: newest[0].id });
  assert.deepEqual(older.map(row => row.ref), [first]);
  const cards = [...newest, ...older];
  assert.deepEqual(await inbox(), cards);
  assert.deepEqual(cards.map(row => [row.decision, row.reason]), [[grant, "grant"], [first, "suspended"]]);
  const card = { id: newest[0].id };
  assert.deepEqual(await notify(send, a, "resolve", card), denied);
  assert.deepEqual(await send(a, "notices", { decision: first }), denied);
  assert.deepEqual(await send(b, "notices", { decision: first, after: 1 }), denied);
  assert.deepEqual(await send(b, "notices", { review: true, decision: grant }), denied);
  assert.deepEqual(await send(operator, "notices", pending), []);
  assert.deepEqual(await send(operator, "review", await command(operator, grant, grant, "send")), denied);
  const [row] = await send(b, "notices", { decision: grant });
  assert.equal(row.current, true);
  assert.equal(row.prior, sent[1]);
  assert.equal(row.sent, sent[1]);
  assert.equal((await send(b, "notices", { decision: first }))[0].current, false);
  for (const value of [a.actor, operator.actor, proof(38), "Private judgment", "delayLimit", "evidence:"])
    assert.equal(JSON.stringify({ cards, row }).includes(value), false);
  assert.deepEqual(await notify(send, b, "mark", { ...card, read: true }), { ...card, read: true });
  await restart();
  assert.deepEqual(await inbox(), [{ ...cards[0], read: true }, cards[1]]);
  assert.ok((await send(a, "file", await submit(a, note(a, "T4", [{ ...object, id: proof(7) }])))).id);
  await send(operator, "restrict", true);
  assert.deepEqual(await inbox(), []);
  assert.deepEqual(await notify(send, b, "resolve", card), denied);
  assert.deepEqual(await notify(send, b, "mark", { ...card, read: false }), denied);
  assert.deepEqual(await send(b, "notices", { decision: grant }), denied);
  await send(operator, "restrict", false);
  assert.deepEqual(await inbox(), [{ ...cards[0], read: true }, cards[1]]);
});

test("workerd: releasing or expiring a fraud hold still requires a separate signed send", async t => {
  const { a, b, operator, send } = await fixture(t);
  await send(operator, "owner", b.actor);
  const { id } = await send(a, "file", await submit(a,
    note(a, "T4", [object, { ...object, id: proof(6) }])));
  for (let item = 0; item < 2; item++) {
    await send(operator, "fraud", true);
    const { id: decision } = await send(operator, "decide", await ruling(operator, id, item));
    const details = { reason: "Protect ongoing fraud review", until: Date.now() + 60_000 };
    const { id: prior } = await send(operator, "review", await command(operator, decision, decision, "delay", details));
    assert.ok(prior);
    assert.equal((await notify(send, b)).length, item);
    assert.deepEqual(await send(b, "notices", { decision }), denied);
    const guessed = await command(b, decision, prior, "counter", { evidence: proof(12) });
    assert.deepEqual(await send(b, "review", guessed), denied);
    if (item) await send(operator, "clock", 65_000);
    else await send(operator, "fraud", false);
    assert.equal((await notify(send, b)).length, item);
    assert.deepEqual(await send(b, "notices", { decision }), denied);
    assert.equal((await send(operator, "notices", { ...pending, bucket: "due" }))[0].decision, decision);
    const sendNow = await submit(operator, { decision, prior, action: "send", details: {} },
      { operation: "review-takedown", at: Date.now() + (item ? 65_000 : 0) });
    const delivered = await send(operator, "review", sendNow);
    assert.ok(delivered.id);
    const cards = await notify(send, b);
    assert.equal(cards.length, item + 1);
    assert.equal(cards[0].decision, decision);
    const [row] = await send(b, "notices", { decision });
    assert.equal(row.prior, delivered.id);
    assert.equal(row.sent, delivered.id);
    assert.equal(JSON.stringify({ cards, row }).includes(details.reason), false);
    assert.deepEqual(await send(operator, "notices", pending), []);
  }
});

test("workerd: group delivery requires current authority for that exact decision", async t => {
  const { a, b, operator, send } = await fixture(t);
  const group = "group:" + proof(59);
  await send(operator, "owner", group);
  const { id } = await send(a, "file", await submit(a, note(a, "T4")));
  const { id: decision } = await send(operator, "decide", await ruling(operator, id));
  const authorize = (actor, ref) => send(operator, "represent", { actor, group, ref });
  const inbox = () => notify(send, b);
  const sent = await send(operator, "review", await command(operator, decision, decision, "send"));
  assert.ok(sent.id);
  await authorize(b.actor, id);
  assert.deepEqual(await inbox(), []);
  await authorize(b.actor, decision);
  const [card] = await inbox();
  assert.equal(card.ref, decision);
  assert.deepEqual(await notify(send, a), []);
  await authorize(a.actor, decision);
  assert.deepEqual(await inbox(), []);
  assert.deepEqual(await notify(send, b, "resolve", { id: card.id }), denied);
  assert.deepEqual(await send(b, "notices", { decision }), denied);
  assert.deepEqual(await send(b, "review", await command(b, decision, sent.id, "counter", { evidence: proof(12) })), denied);
  assert.deepEqual(await notify(send, a), [card]);
});
