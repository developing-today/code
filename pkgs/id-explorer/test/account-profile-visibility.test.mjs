import assert from "node:assert/strict";
import test from "node:test";
import { fixture, submit } from "./takedown-fixture.mjs";

test("workerd: profile visibility is reversible, independent of login and preserves private nicknames", async t => {
  const { a, b, operator, people, signInFrom, send, restart } = await fixture(t);
  await send(a, "admin:person");
  const manage = (command, interrupt) => send(operator, "administration", command, interrupt);
  const current = async () => (await manage({ op: "overview", owner: operator.actor })).subjects.find(row => row.id === a.actor);
  const change = async row => ({
    op: "profile", owner: operator.actor, signed: await submit(operator, {
      kind: row.kind, id: row.id, prior: row.profile.prior, hidden: !row.profile.hidden, reason: "Visibility review",
    }, { operation: "set-profile-visibility" }),
  });
  const read = async user => (await people(user, { op: "lookup", ids: [a.actor] })).people[0];
  await people(a, { op: "profile", owner: a.actor, alias: "Moss", hue: 30, about: "Gardening" });
  await people(b, { op: "pet", owner: b.actor, subject: a.actor, pet: "Neighbor" });
  const before = await read(b);
  assert.equal(before.alias, "Moss");
  assert.equal(before.pet, "Neighbor");
  const hide = await change(await current());
  for (const access of [{ role: "network" }, { role: "catalog" }, { ceiling: "internal" }]) {
    await send(operator, "admin:access", access);
    assert.deepEqual(await manage(hide), { refused: true });
  }
  await send(operator, "admin:access", { role: "accounts" });
  assert.deepEqual(await manage(hide, "admin-revoke"), { refused: true });
  await send(operator, "admin:access", { role: "accounts" });
  assert.ok((await manage(hide)).id);
  assert.deepEqual(await manage(hide), { refused: true });
  assert.deepEqual(await read(b), { id: a.actor, alias: "", hue: null, pet: "Neighbor" });
  assert.deepEqual(await read(null), { id: a.actor, alias: "", hue: null });
  assert.equal((await read(a)).alias, "Moss");
  assert.equal((await read(a)).about, "Gardening");
  assert.deepEqual((await people(b, { op: "activity", owner: b.actor, subject: a.actor })).items, []);
  assert.equal((await signInFrom("one", a)).issued, true);
  await restart();
  assert.equal((await read(b)).alias, "");
  assert.ok((await manage(await change(await current()))).id);
  assert.deepEqual(await read(b), before);
});
