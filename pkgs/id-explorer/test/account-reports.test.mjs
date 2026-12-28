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

test("workerd: same-matter reports merge across reporters and targets with independent private rulings", async t => {
  const { a, b, operator, send, login, restart } = await fixture(t);
  const c = await login(await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]));
  const first = await send(a, "reportUser", await file(a, b));
  const other = await send(c, "reportUser", await file(c, b));
  const reverse = await send(b, "reportUser", await file(b, a));
  const separate = await send(a, "reportUser", await file(a, b, { evidence: [] }));
  const read = (ref, after) => send(operator, "accountReport", { id: ref.id, after });
  const group = (await read(first)).related;
  assert.ok(group.caseId);
  assert.equal(group.graphCase, false);
  assert.deepEqual(group.reports, [
    { id: other.id, reporter: c.actor, target: b.actor, decision: null },
    { id: reverse.id, reporter: b.actor, target: a.actor, decision: null },
  ]);
  assert.equal(group.next, null);
  assert.equal((await read(separate)).related, undefined);
  assert.deepEqual(await read(first, separate.id), denied);
  assert.deepEqual(await read(separate, other.id), denied);
  assert.deepEqual(await read(first, first.id), denied);
  assert.deepEqual(await send(a, "reportUser", await file(a, b, { caseId: group.caseId })), denied);
  assert.deepEqual(await send(a, "reportUser", await file(a, b), "matter"), denied);
  await restart();
  const graph = await send(a, "file", await submit(a, note(a, "T4")));
  assert.ok(graph.id);
  assert.equal((await send(operator, "queue"))[0].id, group.caseId);
  assert.ok((await send(operator, "reviewUser", await decide(operator, other.id))).id);
  assert.ok((await send(operator, "reviewUser", await decide(operator, reverse.id, { decision: "dismiss" }))).id);
  await restart();
  const result = await read(first);
  assert.equal(result.ruling, null);
  assert.equal(result.related.caseId, group.caseId);
  assert.equal(result.related.graphCase, true);
  assert.deepEqual(result.related.reports.map(row => row.decision), ["refer", "dismiss"]);
  assert.equal((await read(reverse)).related.caseId, group.caseId);
  await send(operator, "revoke", other.id);
  const restricted = await read(first);
  assert.deepEqual(restricted.related.reports.map(row => row.id), [reverse.id]);
  assert.ok(!JSON.stringify(restricted).includes(c.actor));
  assert.deepEqual(await read(first, other.id), denied);
  assert.deepEqual(await read(other), denied);
  assert.equal((await inbox(send, operator)).some(row => Object.hasOwn(row, "caseId") && row.kind === "user"), false);
  assert.deepEqual((await send(operator, "log")).cases, []);
});

test("workerd: private case pagination skips hidden siblings and rechecks the cursor", async t => {
  const { a, b, operator, send } = await fixture(t);
  const refs = [];
  for (let i = 0; i < 12; ++i) refs.push((await send(a, "reportUser", await file(a, b))).id);
  const read = after => send(operator, "accountReport", { id: refs[0], after });
  await send(operator, "revoke", refs[1]);
  const { related } = await read();
  assert.deepEqual(related.reports.map(row => row.id), refs.slice(2, 10));
  assert.equal(related.next, refs[9]);
  const last = await read(related.next);
  assert.deepEqual(last.related.reports.map(row => row.id), refs.slice(10));
  assert.equal(last.related.next, null);
  await send(operator, "revoke", related.next);
  assert.deepEqual(await read(related.next), denied);
  await send(operator, "restrict", true);
  assert.deepEqual(await read(), denied);
});

test("workerd: graph review links only the first authorized account filing in the same matter", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const graph = await send(a, "file", await submit(a, note(a, "T4")));
  const [{ id }] = await send(operator, "queue");
  const pages = (actor, includeAccounts) => send(actor, "reports", { id, page: { includeAccounts } });
  const before = await pages(operator);
  assert.equal(before.reports[0].id, graph.id);
  assert.deepEqual(await pages(operator, true), before);
  const separate = await send(b, "reportUser", await file(b, a, { evidence: [] }));
  assert.ok(separate.id);
  assert.deepEqual(await pages(operator, true), before);
  const first = await send(b, "reportUser", await file(b, a));
  const next = await send(a, "reportUser", await file(a, b));
  assert.ok(first.id && next.id);
  await restart();
  assert.deepEqual(await pages(a, true), denied);
  assert.deepEqual(await pages(operator, "true"), denied);
  assert.deepEqual(await pages(operator), before);
  const linked = await pages(operator, true);
  const { accountReview, ...unchanged } = linked.reports[0];
  assert.equal(accountReview, first.id);
  assert.deepEqual(unchanged, before.reports[0]);
  for (const secret of [separate.id, next.id, b.actor, "Private report"])
    assert.ok(!JSON.stringify(linked).includes(secret));
  const { related } = await send(operator, "accountReport", { id: accountReview });
  assert.equal(related.caseId, id);
  assert.equal(related.graphCase, true);
  assert.deepEqual(related.reports.map(row => row.id), [next.id]);
  await send(operator, "revoke", first.id);
  assert.equal((await pages(operator, true)).reports[0].accountReview, next.id);
  await send(operator, "revoke", graph.id);
  assert.deepEqual(await pages(operator, true), before);
  await send(operator, "revoke", null);
  await send(operator, "restrict", true);
  assert.deepEqual(await pages(operator, true), before);
  assert.deepEqual((await send(null, "log")).cases, []);
});
