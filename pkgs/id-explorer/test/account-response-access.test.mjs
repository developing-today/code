import assert from "node:assert/strict";
import test from "node:test";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const response = (actor, decision, prior, action, details) =>
  submit(actor, { decision, prior, action, details }, { operation: "review-takedown" });
const appoint = agent => ({ agent, reason: "Review this decision only" });
const message = { kind: "plea", reason: "Private response" };

async function setup(t) {
  const kit = await fixture(t);
  const { a, b, operator, send, login } = kit;
  const agent = await login(await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]));
  await send(operator, "owner", b.actor);
  const { id: filing } = await send(a, "file", await submit(a,
    note(a, "T4", [object, { ...object, id: proof(6) }])));
  const rule = async item => {
    const { id } = await send(operator, "decide", await submit(operator, {
      filing, item, prior: null, rationale: "abusive-content", state: "suspended", reason: "Private operator decision",
    }, { operation: "decide-takedown" }));
    assert.ok(id);
    return id;
  };
  const decision = await rule(0);
  const bound = async (user, prior, action, details) =>
    send(user, "review", await response(user, decision, prior, action, details));
  assert.deepEqual(await bound(b, decision, "representative", appoint(agent.actor)), denied);
  const { id: sent } = await bound(operator, decision, "send", {});
  assert.ok(sent);
  return { ...kit, agent, decision, bound, sent, rule };
}

test("workerd: an owner's signed appointment grants only one decision, with no inbox or operator access", async t => {
  const { a, b, agent, operator, send, restart, decision, bound, sent, rule } = await setup(t);
  const other = await rule(1);
  assert.ok((await send(operator, "review", await response(operator, other, other, "send", {}))).id);
  assert.deepEqual(await bound(agent, sent, "plea", message), denied);
  for (const id of [null, "other", "u-" + "0".repeat(64), b.actor])
    assert.deepEqual(await bound(b, sent, "representative", appoint(id)), denied);
  for (const details of [{ ...message, reason: "  " }, { ...message, kind: "appeal" }, { ...message, agent: b.actor }])
    assert.deepEqual(await bound(b, sent, "plea", details), denied);
  const { id: grant } = await bound(b, sent, "representative", appoint(agent.actor));
  assert.ok(grant);
  await restart();
  const [row] = await send(agent, "notices");
  assert.equal(row.actingFor, b.actor);
  assert.equal(row.decision, decision);
  assert.equal(row.restricted, false);
  assert.equal(row.agent, undefined);
  assert.deepEqual(await send(agent, "notices", { decision: other }), denied);
  assert.deepEqual(await send(agent, "notifications", { owner: agent.actor, op: "inbox" }), []);
  const ownerCard = (await send(b, "notifications", { owner: b.actor, op: "inbox" }))[0];
  assert.deepEqual(await send(agent, "notifications", { owner: agent.actor, op: "resolve", id: ownerCard.id }), denied);
  assert.deepEqual(await send(agent, "reviews", { id: decision }), denied);
  assert.deepEqual(await bound(agent, grant, "representative", appoint(a.actor)), denied);
  const { id: plea } = await bound(agent, grant, "plea", message);
  assert.ok(plea);
  const [card] = await send(operator, "notices", { review: true });
  assert.equal(card.decision, decision);
  assert.equal(card.dispute, null);
  assert.equal(card.effect, "suspended");
  const reads = await send(operator, "reviews", { id: decision });
  assert.equal(reads.reviews.at(-1).actor, agent.actor);
  assert.equal(reads.reviews.at(-1).review.delegation, grant);
  const redacted = JSON.stringify(await send(null, "log"));
  for (const value of [a.actor, b.actor, agent.actor, message.reason, grant])
    assert.equal(redacted.includes(value), false);
  const { id: revoked } = await bound(b, plea, "representative", appoint(null));
  assert.ok(revoked);
  assert.deepEqual(await send(agent, "notices"), []);
  assert.deepEqual(await bound(agent, revoked, "plea", message), denied);
  assert.ok((await bound(b, revoked, "plea", { ...message, kind: "apology" })).id);
  assert.equal((await send(b, "inspect", { target: object.id })).withheld, true);
});

test("workerd: a separate signed response restriction blocks direct and delegated responses, never sign-in", async t => {
  const { a, b, agent, operator, send, restart, decision, bound, sent, signInFrom } = await setup(t);
  await send(b, "admin:person");
  await send(agent, "admin:person");
  const manage = (command, interrupt) => send(operator, "administration", command, interrupt);
  const current = async user => (await manage({ op: "overview", owner: operator.actor })).subjects
    .find(row => row.id === user.actor);
  const change = async (user, overrides = {}) => {
    const { responses: { prior, blocked } } = await current(user);
    return { op: "responses", owner: operator.actor, signed: await submit(operator,
      { kind: "user", id: user.actor, prior, blocked: !blocked, reason: "Review", ...overrides },
      { operation: "set-response-access" }) };
  };
  assert.deepEqual((await current(b)).responses, { prior: null, blocked: false });
  const { id: grant } = await bound(b, sent, "representative", appoint(agent.actor));
  const { id: counter } = await bound(agent, grant, "counter", { evidence: proof(12) });
  assert.ok(counter);
  const { id: dismissed } = await bound(operator, counter, "screen", { accepted: false, rationale: "reviewed" });
  assert.ok(dismissed);
  for (const overrides of [{ kind: "ip" }, { id: a.actor }, { prior: decision }, { reason: "" }, { blocked: false }])
    assert.deepEqual(await manage(await change(b, overrides)), denied);
  const block = await change(b);
  for (const access of [{ role: "network" }, { role: "catalog" }, { ceiling: "internal" }]) {
    await send(operator, "admin:access", access);
    assert.deepEqual(await manage(block), denied);
  }
  await send(operator, "admin:access", { role: "accounts" });
  assert.deepEqual(await manage(block, "admin-revoke"), denied);
  await send(operator, "admin:access", { role: "accounts" });
  assert.ok((await manage(block)).id);
  assert.deepEqual(await manage(block), denied);
  await restart();
  assert.equal((await signInFrom("one", b)).issued, true);
  assert.equal((await current(b)).blocked, false);
  assert.ok((await send(b, "file", await submit(b, note(b, "T4", [{ ...object, id: proof(77) }])))).id);
  const appeal = { evidence: proof(14) };
  for (const actor of [b, agent]) {
    const [row] = await send(actor, "notices", { decision });
    assert.equal(row.restricted, true);
    assert.deepEqual(await bound(actor, dismissed, "plea", message), denied);
    assert.deepEqual(await bound(actor, dismissed, "appeal", appeal), denied);
  }
  const { id: revoked } = await bound(b, dismissed, "representative", appoint(null));
  assert.ok(revoked);
  assert.deepEqual(await bound(b, revoked, "representative", appoint(agent.actor)), denied);
  assert.ok((await manage(await change(b))).id);
  const { id: next } = await bound(b, revoked, "representative", appoint(agent.actor));
  assert.ok(next);
  assert.ok((await manage(await change(agent))).id);
  assert.deepEqual(await bound(agent, next, "appeal", appeal), denied);
  assert.ok((await manage(await change(agent))).id);
  const login = await submit(operator, { kind: "user", id: b.actor, prior: null, blocked: true,
    until: null, reason: "Independent login review" }, { operation: "set-login-access" });
  assert.ok((await manage({ op: "admission", owner: operator.actor, signed: login })).id);
  assert.equal((await signInFrom("two", b)).issued, false);
  assert.equal((await current(b)).responses.blocked, false);
  const { id } = await bound(agent, next, "appeal", appeal);
  assert.ok(id);
  assert.deepEqual(await bound(b, id, "appeal", appeal), denied);
  assert.equal((await send(b, "dispute", counter)).round, 1);
  assert.equal((await send(b, "inspect", { target: object.id })).withheld, true);
});
