import assert from "node:assert/strict";
import test from "node:test";
import { fixture, note, proof, submit } from "./takedown-fixture.mjs";

test("workerd: private operator counter queue checks current authority and keeps owner details separate", async t => {
  const { operator, a, b, send, restart } = await fixture(t);
  await send(operator, "owner", b.actor);
  const filing = await send(a, "file", await submit(a, note(a, "T4")));
  const ruling = await submit(operator, { filing: filing.id, item: 0, prior: null, state: "suspended",
    rationale: "abusive-content", reason: "Private rationale" }, { operation: "grant-takedown" });
  const { id: decision } = await send(operator, "decide", ruling);
  let prior = decision;
  const act = async (user, action, details = {}) => {
    const signed = await submit(user, { decision, prior, action, details }, { operation: "review-takedown" });
    const result = await send(user, "review", signed);
    assert.ok(result.id);
    prior = result.id;
  };
  const queue = (user, options = {}) => send(user, "notices", { review: true, ...options });
  const denied = { refused: true };
  assert.deepEqual(await queue(operator, { pending: true }), denied);
  assert.deepEqual(await queue(operator, { review: 1 }), denied);
  assert.deepEqual(await queue(operator), []);
  await act(operator, "send");
  assert.deepEqual(await queue(operator), []);
  await act(b, "counter", { evidence: proof(12) });
  await restart();
  const [card] = await queue(operator);
  assert.equal(card.status.status, "filed");
  assert.equal(card.accuser, a.actor);
  assert.equal(card.owner, b.actor);
  assert.equal(card.current, true);
  assert.equal(card.effect, "suspended");
  assert.deepEqual(await queue(operator, { after: card.seq }), []);
  for (const user of [a, b]) assert.deepEqual(await queue(user), denied);
  assert.deepEqual(await send(a, "notices"), []);
  await act(operator, "screen", { accepted: true, rationale: "reviewed" });
  await act(b, "request-lift", { reason: "Private request" });
  assert.equal((await queue(operator))[0].requested, true);
  await act(operator, "decide-lift", { approve: false, reason: "Private refusal" });
  const [owner] = await send(b, "notices");
  assert.equal(owner.requested, false);
  assert.equal(owner.effect, "suspended");
  assert.equal(owner.status.status, "evidence");
  for (const secret of [a.actor, operator.actor, "Private", proof(12)]) assert.equal(JSON.stringify(owner).includes(secret), false);
  await send(operator, "demote", true);
  assert.deepEqual(await queue(operator), denied);
  assert.deepEqual(await send(b, "notices"), [owner]);
});
