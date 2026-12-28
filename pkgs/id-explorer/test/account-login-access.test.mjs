import assert from "node:assert/strict";
import test from "node:test";
import { fixture, proof, submit } from "./takedown-fixture.mjs";

const granted = { status: 200, issued: true }, blocked = { status: 403, issued: false };
const denied = { refused: true };

async function change(actor, target, overrides = {}) {
  const { kind, id, prior } = target;
  const signed = await submit(actor, { kind, id, prior, reason: "Reviewed incident",
    blocked: !target.blocked, until: null, ...overrides }, { operation: "set-login-access" });
  return { op: "admission", owner: actor.actor, signed };
}

test("workerd: a network block takes effect between challenge and sign-in and survives restart until restored", async t => {
  const { a, b, operator, restart, send, signInFrom } = await fixture(t);
  const manage = command => send(operator, "administration", command);
  const source = async () => (await manage({ owner: operator.actor, op: "overview" })).subjects[0];
  assert.deepEqual(await signInFrom("one", a), granted);
  const decision = await change(operator, await source());
  assert.deepEqual(await signInFrom("one", a, async () => { assert.ok((await manage(decision)).id); }), blocked);
  assert.deepEqual(await signInFrom("one", b), blocked);
  assert.deepEqual(await signInFrom("two", a), granted);
  assert.deepEqual(await manage(decision), denied);
  await restart();
  assert.deepEqual(await signInFrom("one", a), blocked);
  const row = await source();
  assert.equal(row.blocked, true);
  assert.ok((await manage(await change(operator, row))).id);
  assert.deepEqual(await signInFrom("one", a), granted);
  assert.deepEqual(await signInFrom("unknown", a), blocked);
});

test("workerd: only current private network authorities can sign a scoped timeout", async t => {
  const { a, operator, send, signInFrom } = await fixture(t);
  const manage = (command, interrupt) => send(operator, "administration", command, interrupt);
  const view = { op: "overview", owner: operator.actor };
  const [target] = (await manage(view)).subjects;
  const decision = await change(operator, target, { until: Date.now() + 60000 });
  for (const overrides of [{ until: Date.now() - 10 }, { reason: " " }, { id: proof(204) },
    { kind: "user" }, { prior: proof(10) }, { blocked: false }]) {
    assert.deepEqual(await manage(await change(operator, target, overrides)), denied);
  }
  assert.deepEqual(await send(a, "administration", await change(a, target)), denied);
  for (const access of [{ role: "catalog" }, { role: "resolution" }, { ceiling: "internal" }]) {
    await send(operator, "admin:access", access);
    assert.equal((await manage(view)).subjects, undefined);
    assert.deepEqual(await manage(decision), denied);
  }
  await send(operator, "admin:access", { role: "network" });
  assert.deepEqual(await manage(decision, "admin-revoke"), denied);
  await send(operator, "admin:access", { role: "network" });
  assert.ok((await manage(decision)).id);
  assert.deepEqual(await signInFrom("one", a), blocked);
  await send(operator, "clock", 62000);
  assert.deepEqual(await signInFrom("one", a), granted);
  assert.equal((await manage(view)).subjects[0].blocked, false);
  assert.deepEqual(await manage(decision), denied);
});

test("workerd: user sign-in controls are separate from connection blocks and never on by default", async t => {
  const { a, b, operator, send, signInFrom } = await fixture(t);
  await send(a, "admin:person");
  await send(operator, "admin:person");
  const manage = command => send(operator, "administration", command);
  const view = { op: "overview", owner: operator.actor };
  await send(operator, "admin:access", { role: "accounts" });
  const { subjects } = await manage(view);
  assert.deepEqual(subjects.map(row => row.id), [a.actor]);
  assert.equal(subjects[0].blocked, false);
  const decision = await change(operator, subjects[0]);
  assert.deepEqual(await manage(await change(operator, subjects[0], { until: Date.now() + 60000 })), denied);
  await send(operator, "admin:access", { role: "network" });
  assert.deepEqual(await manage(decision), denied);
  await send(operator, "admin:access", { role: "accounts" });
  assert.deepEqual(await signInFrom("one", a), granted);
  assert.ok((await manage(decision)).id);
  for (const source of ["one", "two"]) {
    assert.deepEqual(await signInFrom(source, a), blocked);
    assert.deepEqual(await signInFrom(source, b), granted);
  }
  assert.ok((await manage(await change(operator, (await manage(view)).subjects[0]))).id);
  assert.deepEqual(await signInFrom("two", a), granted);
});

test("workerd: Android pairing checks the verified owner again before granting a new session", async t => {
  const { operator, a, b, send, pairFrom } = await fixture(t);
  const manage = command => send(operator, "administration", command);
  await send(a, "admin:person");
  const { subjects } = await manage({ op: "overview", owner: operator.actor });
  const target = subjects.find(row => row.id === a.actor);
  assert.deepEqual(await pairFrom("one", a), granted);
  assert.deepEqual(await pairFrom("one", a, async () => {
    assert.ok((await manage(await change(operator, target))).id);
  }), blocked);
  assert.deepEqual(await pairFrom("one", b), granted);
});
