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
