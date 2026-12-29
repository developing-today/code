// Oracles: projection of the current follow set over verified activity,
// the signed filing IDs and equality of PM/ID per-account read state.
import assert from "node:assert/strict";
import test from "node:test";
import { contactRecord } from "../src/takedown-copyright.mjs";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
function inbox(send, user) {
  const command = data => send(user, "notifications", { owner: user.actor, ...data });
  return {
    list: (page = {}) => command({ op: "inbox", ...page }),
    priority: (page = {}) => command({ op: "priority", ...page }),
    resolve: id => command({ op: "resolve", id }),
    follow: (kind, subject, enabled = true) => command({ op: "follow", kind, subject, enabled }),
    state: topics => command({ op: "follow-state", topics }),
    mark: (id, read = true) => command({ op: "mark", id, read }),
  };
}

const activity = (actor, n, changes = {}) => ({
  ref: proof(n), kind: "activity", source: "community", classification: "public", at: Date.now(),
  actor: actor.actor, thread: null, chatroom: null, ...changes,
});

test("workerd: overlapping follows deliver one item and per-account state survives restarts", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const self = inbox(send, a), other = inbox(send, operator);
  const thread = proof(20), room = proof(21);
  await send(operator, "source", activity(b, 1));
  assert.deepEqual(await self.follow("user", b.actor), { kind: "user", subject: b.actor, enabled: true });
  await self.follow("thread", thread);
  await self.follow("chatroom", room);
  await other.follow("thread", thread);
  const shared = activity(b, 2, { kind: "comment", thread, chatroom: room });
  const comment = await send(operator, "source", shared);
  assert.deepEqual(await send(operator, "source", shared), comment);
  assert.deepEqual(await send(operator, "source", { ...shared, chatroom: null }), denied);
  await send(operator, "source", activity(b, 3));
  await send(operator, "source", activity(operator, 4, { thread }));
  await send(operator, "source", activity(operator, 5, { chatroom: room }));
  const first = await self.list({ limit: 2 });
  const next = await self.list({ before: first.at(-1).id });
  assert.deepEqual([...first, ...next].map(row => row.ref), [5, 4, 3, 2].map(proof));
  assert.equal(next.at(-1).kind, "comment");
  assert.deepEqual(await self.mark(comment.id), { id: comment.id, read: true });
  assert.deepEqual(await inbox(send, b).mark(comment.id), denied);
  await restart();
  assert.equal((await self.list()).at(-1).read, true);
  assert.equal((await other.list()).at(-1).read, false);
  assert.deepEqual(await self.mark(comment.id, false), { id: comment.id, read: false });
  await self.follow("user", b.actor, false);
  assert.deepEqual((await self.list()).map(row => row.ref), [5, 4, 2].map(proof));
  await self.follow("thread", thread, false);
  await self.follow("chatroom", room, false);
  await self.follow("user", b.actor);
  assert.deepEqual(await self.list(), []);
  await send(operator, "source", activity(b, 6));
  assert.deepEqual((await self.list()).map(row => row.ref), [proof(6)]);
});

test("workerd: follow state is scoped to the current reader and requested, visible topics", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const self = inbox(send, a);
  const topics = [{ kind: "user", subject: b.actor }, { kind: "thread", subject: proof(20) },
    { kind: "chatroom", subject: proof(20) }, { kind: "thread", subject: proof(98) }];
  const read = { op: "follow-state", owner: a.actor, topics };
  assert.deepEqual(await self.state(topics), [false, false, false, null]);
  await self.follow("user", b.actor);
  await self.follow("thread", proof(20));
  await self.follow("chatroom", proof(21));
  await restart();
  assert.deepEqual(await self.state(topics), [true, true, false, null]);
  assert.deepEqual(await self.state([]), []);
  assert.deepEqual(await inbox(send, operator).state(topics), [false, false, false, null]);
  for (const user of [null, b]) assert.deepEqual(await send(user, "notifications", read), denied);
  assert.deepEqual(await send(a, "notifications", read, null, "https://other.test"), denied);
  assert.deepEqual(await send(a, "notifications", { ...read, enabled: true }), denied);
  for (const invalid of [null, {}, [null], [{ ...topics[0], enabled: false }], [{ kind: "user", subject: proof(1) }],
    [{ kind: "other", subject: proof(1) }], Array(65).fill(topics[0])])
    assert.deepEqual(await self.state(invalid), denied);
  await send(operator, "unfollowable", b.actor);
  assert.deepEqual(await self.state(topics), [null, true, false, null]);
  await send(operator, "unfollowable", null);
  await self.follow("thread", proof(20), false);
  assert.deepEqual(await self.state(topics), [true, false, false, null]);
});

test("workerd: account binding, current ceiling and withdrawn access gate reads and writes", async t => {
  const { a, b, operator, send } = await fixture(t);
  const self = inbox(send, a);
  const read = { owner: a.actor, op: "inbox" };
  for (const user of [null, b]) assert.deepEqual(await send(user, "notifications", read), denied);
  assert.deepEqual(await send(a, "notifications", read, null, "https://other.test"), denied);
  assert.deepEqual(await send(a, "notifications", { ...read, operator: true }), denied);
  assert.deepEqual(await self.follow("thread", proof(98)), denied);
  assert.deepEqual(await self.follow("thread", "poster"), denied);
  assert.deepEqual(await self.follow("claim", proof(1)), denied);
  await self.follow("user", b.actor);
  const privateEvent = activity(b, 7, { classification: "private" });
  const { id } = await send(operator, "source", privateEvent);
  assert.equal((await self.list()).length, 1);
  await send(operator, "restrict", true);
  assert.deepEqual(await self.list(), []);
  assert.deepEqual(await self.list({ before: id }), denied);
  assert.deepEqual(await self.list({ before: proof(250) }), denied);
  assert.deepEqual(await self.mark(id), denied);
  await send(operator, "restrict", false);
  await send(operator, "revoke", privateEvent.ref);
  assert.deepEqual(await self.list(), []);
  await send(operator, "revoke", null);
  await send(operator, "unfollowable", b.actor);
  assert.deepEqual(await self.list(), []);
  assert.deepEqual(await self.mark(id), denied);
  for (const change of [{ accuser: b.actor }, { source: "takedown" }, { classification: "sensitive" }])
    assert.deepEqual(await send(operator, "source", { ...activity(b, 8), ...change }), denied);
});

test("workerd: six admin classes, priority receipts and permanent separation from public activity", async t => {
  const { a, b, operator, form, send, restart } = await fixture(t);
  const admin = inbox(send, operator), user = inbox(send, b);
  await user.follow("user", a.actor);
  const first = await submit(a, note(a, "T4", [object, { scope: "name", id: proof(8), namespace: a.id }]));
  const one = await send(a, "file", first);
  assert.deepEqual(await send(a, "file", first), one);
  const copyright = { kind: "regular", claim: null, ownership: null, contact: null };
  const regular = await submit(a, note(a, "T2", [object], { copyright }));
  assert.ok((await form(a, "/takedown", { signed: regular, contact: null })).id);
  const contact = { realName: "Sample Creator", address: "Sample Street" }, nonce = crypto.randomUUID();
  const rights = { ...copyright, kind: "official", ownership: proof(70),
    contact: contactRecord(a.actor, nonce, contact).commitment };
  const signed = await submit(a, note(a, "T2", [object], {
    copyright: rights, evidence: [{ kind: "first-publish", id: proof(2) }, { kind: "support", id: proof(70) }],
  }), { nonce });
  assert.ok((await form(a, "/dmca", { signed, contact })).id);
  // Opaque retained-delivery fixture only. No mailbox address, message or delivery.
  const mail = { source: "retained-delivery", ref: proof(81), kind: "dmca-email",
    classification: "private", at: Date.now() };
  const person = { source: "account-review", ref: proof(82), kind: "user",
    classification: "internal", at: Date.now() };
  for (const event of [mail, person]) {
    const notice = await send(operator, "source", event);
    assert.ok(notice.id);
    assert.deepEqual(await send(operator, "source", event), notice);
  }
  for (const change of [{ source: "header" }, { sender: "ignored" }, { classification: "internal" }])
    assert.deepEqual(await send(operator, "source", { ...mail, ...change, ref: proof(83) }), denied);
  await restart();
  const rows = await admin.list();
  assert.deepEqual(rows.map(row => row.kind).sort(),
    ["content", "copyright", "dmca-email", "dmca-form", "namespace", "user"]);
  const priority = rows.find(row => row.kind === "dmca-email");
  assert.equal(priority.destination, "priority");
  assert.equal(rows.filter(row => row.ref === one.id).length, 2);
  assert.equal(rows.filter(row => row.caseId).length, 4);
  for (const secret of [a.actor, "Sample", "private statement", "accuser", "evidence", "sender"])
    assert.equal(JSON.stringify(rows).includes(secret), false);
  assert.deepEqual(await user.list(), []);
  assert.deepEqual(await user.mark(priority.id), denied);
  await send(operator, "restrict", true);
  assert.equal((await admin.list()).length, 5);
  assert.deepEqual(await admin.mark(priority.id), denied);
  await send(operator, "restrict", false);
  await send(a, "file", await submit(a, note(a, "T1", [{ ...object, id: proof(7) }])));
  await send(operator, "restrict", true);
  assert.deepEqual((await admin.list()).map(row => row.kind), ["user"]);
  await send(operator, "demote", true);
  assert.deepEqual(await admin.list(), []);
});

test("workerd: private priority pages exclude unrelated notices and share one read ledger", async t => {
  const { a, operator, send, restart } = await fixture(t);
  const admin = inbox(send, operator), reader = inbox(send, a);
  const receipt = async n => {
    const row = { ref: proof(n), kind: "dmca-email", classification: "private",
      source: "retained-delivery", at: Date.now() };
    const notice = await send(operator, "source", row);
    assert.ok(notice.id);
    assert.deepEqual(await send(operator, "source", row), notice);
    return notice.id;
  };
  assert.deepEqual(await reader.priority(), denied);
  assert.deepEqual(await admin.priority(), []);
  const first = await receipt(1);
  for (let n = 2; n <= 40; n++) {
    assert.ok((await send(operator, "source", { ref: proof(n), kind: "user", classification: "private",
      source: "account-review", at: Date.now() })).id);
  }
  const second = await receipt(41);
  const newest = await admin.priority({ limit: 1 });
  assert.deepEqual(newest.map(row => row.id), [second]);
  const third = await receipt(42);
  const page = await admin.priority({ before: second });
  assert.deepEqual(page.map(row => row.id), [first]);
  assert.equal(page[0].destination, "priority");
  assert.equal(page[0].read, false);
  assert.deepEqual(await admin.resolve(first), page[0]);
  assert.deepEqual(await admin.mark(first), { id: first, read: true });
  await restart();
  assert.deepEqual((await admin.priority()).map(row => [row.id, row.read]),
    [[third, false], [second, false], [first, true]]);
  const all = await admin.list({ limit: 64 });
  assert.deepEqual(await admin.priority(), all.filter(row => row.kind === "dmca-email"));
  assert.equal((await admin.resolve(first)).read, true);
  const unrelated = all.find(row => row.kind === "user");
  for (const arg of [{ before: unrelated.id }, { limit: 0 }, { limit: 65 }, { kind: "user" }])
    assert.deepEqual(await admin.priority(arg), denied);
  assert.deepEqual(await reader.resolve(first), denied);
  assert.deepEqual(await send(operator, "notifications", { op: "resolve", owner: operator.actor,
    id: second, ref: proof(41) }), denied);
  await send(operator, "revoke", proof(41));
  assert.deepEqual((await admin.priority()).map(row => row.id), [third, first]);
  assert.deepEqual(await admin.priority({ before: second }), denied);
  assert.deepEqual(await admin.resolve(second), denied);
  assert.deepEqual(await admin.mark(second), denied);
  await send(operator, "revoke", null);
  await send(operator, "restrict", true);
  assert.deepEqual(await admin.priority(), denied);
  assert.deepEqual(await admin.resolve(first), denied);
  await send(operator, "restrict", false);
  await send(operator, "demote", true);
  assert.deepEqual(await admin.priority(), denied);
  assert.deepEqual(await admin.resolve(first), denied);
});

test("workerd: a held report alerts review once and keeps its read state when approved", async t => {
  const { a, operator, send } = await fixture(t), admin = inbox(send, operator);
  const file = async n => send(a, "file", await submit(a, note(a, "T1", [{ ...object, id: proof(n) }])));
  for (const n of [5, 6]) {
    const filing = await file(n);
    const finding = await submit(operator, { filing: filing.id, item: 0, prior: null, state: "clear",
      rationale: "bad-faith", reason: "reviewed" }, { operation: "find-bad-faith" });
    assert.ok((await send(operator, "decide", finding)).id);
  }
  const held = await file(77);
  const pending = (await admin.list()).find(row => row.ref === held.id);
  assert.equal(pending.destination, "screening");
  assert.equal(pending.caseId, undefined);
  await admin.mark(pending.id);
  const approval = await submit(operator, { filing: held.id, accepted: true, reason: "verified" },
    { operation: "screen-takedown" });
  assert.ok((await send(operator, "moderate", approval)).id);
  const rows = (await admin.list()).filter(row => row.ref === held.id);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].id, pending.id);
  assert.equal(rows[0].read, true);
  assert.equal(rows[0].destination, "review");
  assert.ok(rows[0].caseId);
});

test("workerd: generated follow changes agree with a per-topic delivery model", async t => {
  const { a, b, operator, send } = await fixture(t);
  const self = inbox(send, a), active = new Set(), events = [];
  const topics = [["user", b.actor], ["thread", proof(90)], ["chatroom", proof(91)]];
  let seed = 32561;
  const draw = n => (seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) >>> (32 - n);
  for (let i = 0; i < 48; i++) {
    const n = draw(2);
    if (n < 3 && draw(1)) {
      const enabled = !active.has(n);
      await self.follow(...topics[n], enabled);
      if (enabled) active.add(n);
      else {
        active.delete(n);
        for (const event of events) event.topics.delete(n);
      }
    } else {
      const match = [draw(1), draw(1), draw(1)];
      const row = activity(match[0] ? b : operator, 100 + i, {
        thread: match[1] ? topics[1][1] : null, chatroom: match[2] ? topics[2][1] : null,
      });
      await send(operator, "source", row);
      events.unshift({ ref: row.ref, topics: new Set([...active].filter(index => match[index])) });
    }
    const states = await self.state(topics.map(([kind, subject]) => ({ kind, subject })));
    assert.deepEqual(states, topics.map((_, index) => active.has(index)));
    const expected = events.filter(event => event.topics.size > 0).map(event => event.ref);
    assert.deepEqual((await self.list({ limit: 64 })).map(row => row.ref), expected);
  }
});
