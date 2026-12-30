// #27795: block, unblock and rejection ordering for Super chat over real
// WebSockets to a disposable workerd world. Oracle: a message the world
// accepted before a block reaches everyone; after the block neither side hears
// the other while a third guest hears both; a refused message reaches nobody;
// after unblocking, delivery resumes.
import assert from "node:assert/strict";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { acquireTarget, openWebSocket } from "./super-e2e/harness/clients.mjs";

async function join(target, name) {
  const ws = await openWebSocket(target, "/api/super/world");
  ws.sendJson({ type: "hi", key: crypto.randomUUID(), name, color: "#74f3c5" });
  const welcome = await ws.nextJson("welcome", 15000);
  return { ws, id: welcome.player.id };
}

const chatIndex = (guest, text) => guest.ws.frames.findIndex(f => f.json?.type === "chat" && f.json.text === text);
const heard = (guest, text) => chatIndex(guest, text) >= 0;
const copies = (guest, text) => guest.ws.frames.filter(f => f.json?.type === "chat" && f.json.text === text).length;

test("chat accepted before a block reaches the blocker, nothing crosses after it, and refused chat reaches nobody", async t => {
  const target = await acquireTarget({ target: "miniflare" });
  t.after(() => target.dispose());
  const alice = await join(target, "Alice"), bob = await join(target, "Bob"), carol = await join(target, "Carol");
  await delay(500);
  const say = async (guest, text) => {
    guest.ws.sendJson({ type: "chat", text });
    await guest.ws.nextJson(m => (m.type === "chat" && m.text === text) || m.type === "safety", 6000);
    await delay(1100); // one message per guest per 900 ms
  };
  const settle = () => delay(1000);

  await say(bob, "before the block");
  await settle();
  for (const guest of [alice, carol]) assert.ok(heard(guest, "before the block"));

  alice.ws.sendJson({ type: "safety", request: 1, op: "block", peer: bob.id });
  const reply = await alice.ws.nextJson(m => m.type === "safety" && m.request === 1, 6000);
  assert.deepEqual(reply.blocks.map(b => b.peer), [bob.id], JSON.stringify(reply));
  const replyAt = alice.ws.frames.findIndex(f => f.json?.type === "safety" && f.json.request === 1);
  assert.ok(chatIndex(alice, "before the block") < replyAt, "the earlier message arrived before the block took effect");

  await say(bob, "bob after the block");
  await say(alice, "alice after the block");
  await settle();
  assert.ok(heard(bob, "bob after the block"), "Bob still sees his own message");
  assert.ok(!heard(alice, "bob after the block"), "Alice must not receive Bob's message");
  assert.ok(!heard(bob, "alice after the block"), "Bob must not receive Alice's message");
  assert.ok(heard(carol, "bob after the block") && heard(carol, "alice after the block"), "Carol hears both");

  // A repeat within ten seconds is refused with a notice to the sender only.
  bob.ws.sendJson({ type: "chat", text: "bob after the block" });
  const notice = await bob.ws.nextJson(m => m.type === "safety" && typeof m.notice === "string", 6000);
  assert.match(notice.notice, /paused/i);
  await settle();
  assert.equal(copies(carol, "bob after the block"), 1, "a refused repeat reaches nobody");
  assert.equal(copies(bob, "bob after the block"), 1);

  alice.ws.sendJson({ type: "safety", request: 2, op: "unblock", peer: bob.id });
  const cleared = await alice.ws.nextJson(m => m.type === "safety" && m.request === 2, 6000);
  assert.deepEqual(cleared.blocks, []);
  await delay(1100);
  await say(bob, "after unblocking");
  await settle();
  for (const guest of [alice, carol]) assert.ok(heard(guest, "after unblocking"));
});
