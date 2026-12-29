import assert from "node:assert/strict";
import test from "node:test";
import { fixture, proof } from "./takedown-fixture.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";

const denied = { refused: true };
const post = (circle, text, replyTo = null) => ({ op: "post", circle, text, replyTo, nonce: crypto.randomUUID() });

async function setup(t) {
  const f = await fixture(t, { circles: true });
  const { a, b, operator, send, circle } = f;
  await circle(a, { op: "list" });
  const { id } = await circle(b, { op: "create", name: "Private practice group" });
  await circle(b, { op: "add", circle: id, member: a.actor });
  const { id: root } = await circle(b, post(id, "Practice only"));
  const topics = (user, target = root) => send(user, "circle-topics", { owner: user.actor, circle: id, post: target });
  const inbox = (user, op = "inbox", args = {}) => send(user, "notifications", { owner: user.actor, op, ...args });
  const follow = async (user, kind, enabled = true) => {
    const { subject } = (await topics(a)).find(item => item.kind === kind);
    return inbox(user, "follow", { kind, enabled, subject });
  };
  const open = (user, id) => send(user, "circle-open", { owner: user.actor, id });
  assert.deepEqual(await topics(operator), denied);
  return { ...f, id, root, topics, inbox, follow, open };
}

test("workerd: authorized Circles posts index once across follows, restarts and live access changes", async t => {
  const { a, b, operator, send, restart, circle, id, root, topics, inbox, follow, open } = await setup(t);
  const choices = await topics(a);
  assert.deepEqual(choices.map(x => x.kind), ["chatroom", "thread", "user"]);
  assert.equal(choices[2].subject, b.actor);
  const states = () => inbox(a, "follow-state", { topics: choices.map(({ kind, subject }) => ({ kind, subject })) });
  assert.deepEqual(await states(), [false, false, false]);
  for (const { kind } of choices) {
    assert.deepEqual(await follow(operator, kind), denied);
    assert.equal((await follow(a, kind)).enabled, true);
  }
  assert.deepEqual(await inbox(a), []);
  const reply = post(id, "My private comment", root);
  const saved = await circle(b, reply);
  assert.deepEqual(await circle(b, reply), saved);
  await circle(b, { ...reply, text: "Changed" }, 409);
  const [seen] = await inbox(a);
  assert.ok(seen);
  assert.equal(seen.kind, "comment");
  assert.equal(seen.destination, "activity");
  assert.deepEqual(await inbox(a), [seen]);
  for (const hidden of ["private", "Practice", id, b.actor, saved.id, root])
    assert.equal(JSON.stringify(seen).includes(hidden), false);
  assert.deepEqual(await inbox(operator), []);
  assert.deepEqual(await open(operator, seen.id), denied);
  const route = await open(a, seen.id);
  assert.deepEqual(route, { viewer: a.actor, op: "object", circle: id, id: saved.id });
  assert.equal((await circle(a, route)).object.text, reply.text);
  await inbox(a, "mark", { id: seen.id, read: true });
  await restart();
  assert.deepEqual(await inbox(a), [{ ...seen, read: true }]);
  assert.deepEqual(await states(), [true, true, true]);
  assert.deepEqual(await open(a, seen.id), route);
  await send(operator, "restrict", true);
  assert.deepEqual(await states(), [null, null, null]);
  assert.deepEqual(await topics(a), denied);
  assert.deepEqual(await inbox(a), []);
  assert.deepEqual(await open(a, seen.id), denied);
  await send(operator, "restrict", false);
  await send(operator, "revoke", seen.ref);
  assert.deepEqual(await inbox(a), []);
  await send(operator, "revoke", null);
  await circle(b, { op: "remove", circle: id, member: a.actor });
  assert.deepEqual(await states(), [null, null, null]);
  assert.deepEqual(await topics(a), denied);
  assert.deepEqual(await inbox(a), []);
  assert.deepEqual(await open(a, seen.id), denied);
  assert.deepEqual(await inbox(a, "mark", { id: seen.id, read: false }), denied);
  await circle(a, route, 404);
});

test("workerd: follow topics match only their author, room or direct discussion", async t => {
  const { a, b, operator, send, circle, id, root, topics, inbox, follow } = await setup(t);
  await circle(operator, { op: "list" });
  await circle(b, { op: "add", circle: id, member: operator.actor });
  await follow(a, "thread");
  const sibling = await circle(b, post(id, "Other thread"));
  await circle(b, post(id, "Reply elsewhere", sibling.id));
  assert.deepEqual(await inbox(a), []);
  await circle(operator, post(id, "New reply", root));
  assert.deepEqual((await inbox(a)).map(x => x.kind), ["comment"]);
  await follow(a, "thread", false);
  await follow(a, "user");
  await circle(operator, post(id, "Other author", root));
  assert.deepEqual(await inbox(a), []);
  const { id: other } = await circle(b, { op: "create", name: "Other circle" });
  await circle(b, post(other, "Elsewhere"));
  assert.deepEqual(await inbox(a), []);
  await circle(b, post(id, "Author activity"));
  await circle(b, post(id, "Author comment", root));
  assert.deepEqual((await inbox(a)).map(x => x.kind), ["comment", "activity"]);
  await follow(a, "user", false);
  await follow(a, "chatroom");
  await circle(operator, post(id, "Room activity"));
  assert.deepEqual((await inbox(a)).map(x => x.kind), ["activity"]);
  const room = (await topics(a))[0].subject;
  assert.deepEqual(await inbox(a, "follow", { kind: "thread", subject: room, enabled: true }), denied);
  await send(operator, "unfollowable", room);
  assert.deepEqual(await inbox(a), []);
  assert.deepEqual((await topics(a)).map(x => x.kind), ["thread", "user"]);
});

test("workerd: Circle choices page only readable post references in the selected membership", async t => {
  const { a, b, operator, send, circle, id, root, topics, inbox, follow } = await setup(t);
  const options = (input = {}) => send(a, "circle-choices", { owner: a.actor, ...input });
  const page = before => options({ circle: id, before });
  const revoke = post => send(operator, "revoke", graphRecord({ schema: "id.circle.activity/v1", circle: id, post }).id);
  const other = await circle(b, { op: "create", name: "Restricted room" });
  assert.deepEqual(await options(), { rooms: [{ id, name: "Private practice group" }] });
  assert.deepEqual(await options({ owner: operator.actor }), denied);
  assert.deepEqual(await options({ circle: other.id }), denied);
  assert.deepEqual(await page(0), denied);
  assert.deepEqual(await send(a, "circle-choices", { owner: a.actor }, null, "https://other.test"), denied);
  const [room, thread] = await topics(a);
  await send(operator, "unfollowable", room.subject);
  assert.deepEqual(await options(), { rooms: [] });
  assert.deepEqual(await page(), denied);
  await send(operator, "unfollowable", null);
  await follow(a, "thread");
  const ids = [root];
  for (let i = 0; i < 18; i++) ids.unshift((await circle(b, post(id, "Hidden body " + i))).id);
  await revoke(ids[1]);
  const first = await page(), second = await page(first.next);
  const visible = ids.filter(ref => ref !== ids[1]);
  assert.deepEqual(first.posts.map(row => row.id), visible.slice(0, 16));
  assert.deepEqual(second.posts.map(row => row.id), visible.slice(16));
  assert.equal(second.next, null);
  assert.equal(first.next, visible[15]);
  for (const row of first.posts) assert.deepEqual(Object.keys(row).sort(), ["created", "id"]);
  assert.deepEqual(await page(ids[1]), denied);
  assert.deepEqual(await topics(a, ids[1]), denied);
  await revoke(root);
  assert.deepEqual(await topics(a), denied);
  assert.deepEqual(await inbox(a, "follow-state", { topics: [{ kind: "thread", subject: thread.subject }] }), [null]);
  assert.deepEqual(await inbox(a, "follow", { kind: "thread", subject: thread.subject, enabled: true }), denied);
  await send(operator, "restrict", true);
  assert.deepEqual(await options(), denied);
  await send(operator, "restrict", false);
  await circle(b, { op: "remove", circle: id, member: a.actor });
  assert.deepEqual(await page(), denied);
  assert.deepEqual(await options(), { rooms: [] });
});

test("workerd: one transaction commits the new post and activity or neither", async t => {
  const { a, b, operator, send, circle, id, root, inbox, follow } = await setup(t);
  await follow(a, "chatroom");
  await send(operator, "refuse-post", true);
  const reply = post(id, "Retry this message", root);
  await circle(b, reply, 503);
  assert.equal((await circle(a, { op: "read", circle: id })).items.length, 1);
  assert.deepEqual(await inbox(a), []);
  await send(operator, "refuse-post", false);
  await circle(b, reply);
  assert.equal((await circle(a, { op: "read", circle: id })).items.length, 2);
  assert.equal((await inbox(a)).length, 1);
  assert.deepEqual(await send(operator, "source", { ref: proof(53), source: "community",
    actor: b.actor, kind: "activity", classification: "public", thread: null, chatroom: null, at: Date.now() }), denied);
  assert.ok((await send(operator, "source", { ref: proof(45), kind: "user",
    source: "account-review", classification: "internal", at: Date.now() })).id);
  assert.deepEqual((await inbox(operator)).map(x => x.kind), ["user"]);
});
