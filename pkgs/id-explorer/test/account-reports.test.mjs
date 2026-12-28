// Oracle: one authenticated signed request yields exactly one opaque,
// private notification. Neither filing nor review changes enforcement.
import assert from "node:assert/strict";
import test from "node:test";
import { verifyActionReceipt } from "../src/namespace-registry.mjs";
import { fixture, note, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const file = (user, target, patch, options) => submit(user, {
  target: target.actor, reason: "Private report <img src=x>", evidence: [{ kind: "support", id: proof(5) }],
  ...patch,
}, { operation: "file-user-report", ...options });
const decide = (admin, report, patch = {}) => submit(admin, { decision: "refer", report, reason: "For review", ...patch },
  { operation: "review-user-report" });
const inbox = (send, user, data = {}) => send(user, "notifications", { owner: user.actor, op: "inbox", ...data });

test("workerd: durable private reports, one signed disposition and no implicit account penalties", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const signed = await file(a, b);
  const ref = await send(a, "reportUser", signed);
  assert.ok(ref.id);
  assert.deepEqual(await send(a, "reportUser", signed), ref);
  const other = await file(a, b, { reason: "Changed" }, { nonce: signed.event.nonce });
  assert.deepEqual(await send(a, "reportUser", other), denied);
  const collision = await submit(a, note(a, "T4"), { nonce: signed.event.nonce });
  assert.deepEqual(await send(a, "file", collision), denied);
  assert.deepEqual(await send(a, "file", signed), denied);
  for (const user of [a, b]) {
    assert.deepEqual(await inbox(send, user), []);
    assert.deepEqual(await send(user, "accountReport", ref), denied);
    assert.deepEqual(await send(user, "reviewUser", await decide(user, ref.id)), denied);
  }
  const cards = await inbox(send, operator);
  assert.equal(cards.length, 1);
  const [card] = cards;
  assert.deepEqual(card, { kind: "user", destination: "account-review", ref: ref.id,
    id: card.id, at: card.at, read: false });
  assert.ok((await inbox(send, operator, { op: "mark", id: card.id, read: true })).read);
  await restart();
  assert.deepEqual(await inbox(send, operator), [{ ...card, read: true }]);
  const { report, ruling } = await send(operator, "accountReport", ref);
  assert.equal(ruling, null);
  assert.deepEqual(report.signed, signed);
  assert.equal(report.review.classification, "private");
  assert.equal(await verifyActionReceipt(report.receipt, operator.home), true);
  assert.deepEqual(await send(operator, "reviewUser", await decide(operator, ref.id, { reason: " " })), denied);
  const decision = await decide(operator, ref.id);
  const accepted = await send(operator, "reviewUser", decision);
  assert.ok(accepted.id);
  assert.deepEqual(await send(operator, "reviewUser", decision), accepted);
  assert.deepEqual(await send(operator, "reviewUser", await decide(operator, ref.id, { decision: "dismiss" })), denied);
  await restart();
  const saved = await send(operator, "accountReport", ref);
  assert.deepEqual(saved.ruling.signed, decision);
  assert.equal(await verifyActionReceipt(saved.ruling.receipt, operator.home), true);
  assert.deepEqual(await send(operator, "model"), { freezes: 0, count: 0 });
  assert.deepEqual(await send(operator, "queue"), []);
  assert.deepEqual((await send(operator, "log")).cases, []);
  assert.deepEqual(await inbox(send, b), []);
});

test("workerd: scoped reasons, evidence, account identity and standing are checked through commit", async t => {
  const { a, b, operator, send } = await fixture(t);
  const signed = await file(a, b);
  for (const user of [null, b]) assert.deepEqual(await send(user, "reportUser", signed), denied);
  assert.deepEqual(await send(a, "reportUser", signed, null, "https://other.test"), denied);
  assert.deepEqual(await send(a, "reportUser", await file(a, b, {}, { era: proof(9) })), denied);
  assert.deepEqual(await send(a, "reportUser", { ...signed, signature: "0".repeat(128) }), denied);
  const item = signed.event.data.evidence[0];
  for (const change of [{ reason: "   " }, { reason: "a".repeat(2049) }, { reason: "re\u202eason" },
    { target: a.actor }, { target: "u-" + "b".repeat(64) }, { target: proof(6) },
    { evidence: [item, item] }, { evidence: [{ ...item, id: proof(99) }] },
    { evidence: [{ ...item, kind: "contact" }] }, { disposition: "block" }])
    assert.deepEqual(await send(a, "reportUser", await file(a, b, change)), denied);
  await send(operator, "unfollowable", b.actor);
  assert.deepEqual(await send(a, "reportUser", signed), denied);
  await send(operator, "unfollowable", null);
  assert.deepEqual(await send(a, "reportUser", signed, "standing"), denied);
  assert.deepEqual(await inbox(send, operator), []);
});

test("workerd: operator revocation, classification and interrupted account actions fail closed", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const ref = await send(a, "reportUser", await file(a, b));
  const [item] = await inbox(send, operator);
  for (const [op, value, restore] of [["revoke", ref.id, null], ["demote", true, false], ["restrict", true, false]]) {
    await send(operator, op, value);
    assert.deepEqual(await inbox(send, operator), []);
    assert.deepEqual(await inbox(send, operator, { op: "resolve", id: item.id }), denied);
    assert.deepEqual(await inbox(send, operator, { op: "mark", id: item.id, read: true }), denied);
    assert.deepEqual(await send(operator, "accountReport", ref), denied);
    assert.deepEqual(await send(operator, "reviewUser", await decide(operator, ref.id)), denied);
    await send(operator, op, restore);
  }
  assert.deepEqual(await send(operator, "reviewUser", await decide(operator, ref.id), "demote"), denied);
  await restart();
  assert.equal((await send(operator, "accountReport", ref)).ruling, null);
  assert.deepEqual(await send(a, "reportUser", await file(a, b), "logout"), denied);
  assert.equal((await inbox(send, operator)).length, 1);
});
