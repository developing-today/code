import assert from "node:assert/strict";
import test from "node:test";
import { fixture, proof } from "./takedown-fixture.mjs";

const retained = (n, at = Date.now() - 1000) => ({
  kind: "dmca-email", ref: proof(n), source: "retained-delivery", classification: "private", at,
});

function inbox(client, user, origin) {
  const surface = client(user, origin);
  return (op, input = {}) => surface.call("notifications", { op, owner: user.actor, ...input });
}

test("workerd: replayed deliveries reach authenticated PM and ID once, including after restart", async t => {
  // Oracle: one opaque priority card for each distinct retained receipt,
  // shared per-account read marks and no takedown side effects.
  const { operator, client, login, send, restart, a } = await fixture(t, {
    accountHost: true, sharedReview: true, circles: true, mail: true,
  });
  const origin = "https://pm.test";
  const reviewer = await login(operator.keys, origin);
  assert.equal(reviewer.actor, operator.actor);
  assert.notEqual(reviewer.cookie, operator.cookie);
  const id = inbox(client, operator), pm = inbox(client, reviewer, origin), reader = inbox(client, a);
  const first = retained(1), second = retained(2, first.at);
  const deliver = (row, fault) => send(operator, "mail-deliver", row, fault);

  for (const op of ["mail-deliver", "mail-lookup", "recordSource"])
    await assert.rejects(client(operator).call(op, first));
  assert.deepEqual(await deliver(first, "fail-delivery"), { refused: true });
  assert.equal(await send(operator, "mail-lookup", first.ref), null);
  assert.deepEqual(await pm("priority"), []);

  const { id: event } = await deliver(first);
  const other = await deliver(second);
  assert.ok(event && other.id && event !== other.id);
  const card = (row, id, read = false) => ({
    id, ref: row.ref, kind: "dmca-email", at: row.at, destination: "priority", read,
  });
  assert.deepEqual(await pm("inbox"), [card(second, other.id), card(first, event)]);
  assert.deepEqual(await id("priority"), await pm("inbox"));
  await pm("mark", { id: event, read: true });
  await restart();
  assert.deepEqual(await send(operator, "mail-lookup", first.ref), first);
  assert.deepEqual(await deliver(first), { id: event });
  assert.deepEqual(await deliver({ ...first, at: first.at - 1 }), { refused: true });
  assert.deepEqual(await id("priority"), [card(second, other.id), card(first, event, true)]);
  assert.deepEqual(await pm("inbox"), await id("priority"));
  assert.deepEqual(await send(operator, "model"), { count: 0, freezes: 0 });

  assert.deepEqual(await reader("inbox"), []);
  await assert.rejects(reader("priority"));
  await assert.rejects(reader("resolve", { id: event }));
  await send(operator, "revoke", first.ref);
  assert.deepEqual(await pm("priority"), [card(second, other.id)]);
  await assert.rejects(id("resolve", { id: event }));
  await assert.rejects(pm("mark", { id: event, read: false }));
  await send(operator, "restrict", true);
  assert.deepEqual(await id("inbox"), []);
  await assert.rejects(pm("priority"));
  await send(operator, "restrict", false);
  await send(operator, "demote", true);
  assert.deepEqual(await pm("inbox"), []);
  await assert.rejects(id("priority"));
});

test("workerd: only the retained delivery projection enters the catalog", async t => {
  // Oracle: removing any field or adding private data cannot create
  // either a receipt or a notification, even on the trusted writer.
  const { operator, client, send } = await fixture(t, { accountHost: true, mail: true });
  const receipt = retained(8);
  const changes = [
    { source: "community" }, { classification: "internal" }, { kind: "dmca-form" },
    { at: Number.MAX_SAFE_INTEGER }, { at: -1 }, { at: 1.2 }, { ref: "sender@example.invalid" },
    { subject: "Private subject" }, { body: "private" }, { actor: operator.actor },
    { bucket: "evidence" }, { messageId: "not an identity" },
    ...Object.keys(receipt).map(key => ({ [key]: undefined })),
  ];
  for (const change of changes)
    assert.deepEqual(await send(operator, "mail-deliver", { ...receipt, ...change }), { refused: true });
  assert.equal(await send(operator, "mail-lookup", receipt.ref), null);
  const id = inbox(client, operator);
  assert.deepEqual(await id("priority"), []);
  const accepted = await send(operator, "mail-deliver", receipt);
  assert.ok(accepted.id);
  assert.equal((await id("priority"))[0].id, accepted.id);
});
