import assert from "node:assert/strict";
import test from "node:test";
import { fixture, note, object, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const privacy = (actor, caseId, prior, mode) => submit(actor,
  { caseId, prior, mode, reason: "Private request from owner" }, { operation: "set-takedown-publicity" });
const decide = (actor, filing, item) => submit(actor,
  { filing, item, state: "suspended", rationale: "impersonation", prior: null, reason: "Internal review" },
  { operation: "grant-takedown" });

test("workerd: a merged case has one privacy decision across all visible target usernames", async t => {
  const { a, b, operator, send, restart } = await fixture(t);
  const file = async (actor, n) => send(actor, "file", await submit(actor,
    note(actor, "T4", [{ ...object, id: proof(n) }])));
  const first = await file(a, 5), second = await file(b, 6);
  const [{ id: caseId }] = await send(operator, "queue");
  const view = () => send(operator, "logReview", { caseId });
  assert.deepEqual(await view(), { caseId, filings: 2, prior: null, anonymous: false, entries: [], next: null });
  for (const user of [a, b]) assert.deepEqual(await send(user, "logReview", { caseId }), denied);
  const one = await send(operator, "decide", await decide(operator, first.id, 0));
  const two = await send(operator, "decide", await decide(operator, second.id, 0));
  const visible = await view();
  assert.deepEqual(visible.entries, (await send(null, "log", { caseId })).cases[0].entries);
  assert.equal(visible.prior, two.id);
  assert.deepEqual(visible.entries.map(x => x.username), ["target-account", "target-account"]);
  const change = async (prior, mode, interrupt) => send(operator, "moderate",
    await privacy(operator, caseId, prior, mode), interrupt);
  for (const mode of ["include-accuser", "show-string", "restore-username"])
    assert.deepEqual(await change(two.id, mode), denied);
  assert.deepEqual(await change(one.id, "anonymize"), denied);
  const hidden = await change(two.id, "anonymize");
  assert.ok(hidden.id);
  assert.deepEqual(await change(hidden.id, "anonymize"), denied);
  await restart();
  const redacted = await view();
  assert.equal(redacted.anonymous, true);
  assert.equal(redacted.entries[2].action, "anonymize");
  assert.deepEqual(redacted.entries.slice(0, 2).map(x => x.hash), [proof(5), proof(6)]);
  for (const text of [a.actor, b.actor, "target-account", "Private request", "Internal review"])
    assert.equal(JSON.stringify(redacted).includes(text), false);
  assert.deepEqual(await change(hidden.id, "restore-username", "demote"), denied);
  assert.deepEqual(await view(), denied);
  await send(operator, "demote", false);
  const restored = await change(hidden.id, "restore-username");
  assert.ok(restored.id);
  assert.equal((await view()).entries[1].username, "target-account");
  const last = await change(restored.id, "anonymize");
  await file(a, 7); // The newly merged target raises the entire case to private.
  assert.deepEqual((await view()).entries, []);
  assert.deepEqual(await change(last.id, "restore-username"), denied);
  await send(operator, "restrict", true);
  assert.deepEqual(await view(), denied);
});

test("workerd: decision preview checks the case and current predecessor on every page", async t => {
  const { a, operator, send } = await fixture(t);
  const targets = Array.from({ length: 16 }, (_, i) => ({ ...object, id: proof(143 + i) }));
  const { id } = await send(a, "file", await submit(a, note(a, "T1", targets)));
  const [{ id: caseId }] = await send(operator, "queue");
  for (let i = 0; i < 16; i++) assert.ok((await send(operator, "decide", await decide(operator, id, i))).id);
  const view = args => send(operator, "logReview", { caseId, ...args });
  const before = await view();
  assert.equal(before.next, null);
  assert.ok((await send(operator, "moderate", await privacy(operator, caseId, before.prior, "anonymize"))).id);
  const page = await view();
  assert.equal(page.entries.length, 16);
  assert.equal(page.next, before.prior);
  const next = { prior: page.prior, after: page.next };
  assert.deepEqual((await view(next)).entries.map(x => x.action), ["anonymize"]);
  assert.deepEqual(await view({ ...next, after: proof(9) }), denied);
  assert.deepEqual(await view({ after: page.next }), denied);
  assert.ok((await send(operator, "moderate", await privacy(operator, caseId, page.prior, "restore-username"))).id);
  assert.deepEqual(await view(next), denied);
});
