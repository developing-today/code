import assert from "node:assert/strict";
import test from "node:test";
import { fixture, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
async function change(user, row, overrides = {}, disabled = false) {
  const { id, kind, expected } = row;
  const data = { id, kind, expected, disabled, limits: { ...row.limits, ...overrides }, reason: "Runtime review" };
  return { owner: user.actor, op: "runtime", signed: await submit(user, data, { operation: "set-run-controls" }) };
}

test("workerd: signed runtime controls are per release, bounded by the host and independent of listing visibility", async t => {
  const { send, a, operator, restart } = await fixture(t);
  const manage = (command, interrupt) => send(operator, "administration", command, interrupt);
  const view = { owner: operator.actor, op: "overview" };
  const app = await send(a, "admin:publish", { kind: "app", name: "App" });
  const cabinet = await send(a, "admin:publish", { kind: "cabinet", name: "Cabinet", version: 2 });
  const run = (item, budget) => send(a, "admin:run", { id: item.id, budget });
  const [first, second] = (await manage(view)).runs;
  const update = await change(operator, first, { timeMs: 3000, fuel: 25000, pages: 256,
    outputBytes: 1024, bandwidthBytes: 2048 });
  const disable = await change(operator, second, {}, true);
  for (const overrides of [{ timeMs: 0 }, { fuel: -1 }, { pages: 0 }, { outputBytes: 0.25 },
    { bandwidthBytes: first.ceiling.bandwidthBytes + 1 }, { effects: 3 }]) {
    assert.deepEqual(await manage(await change(operator, first, overrides)), denied);
  }
  await send(operator, "admin:access", { role: "catalog" });
  assert.equal((await manage(view)).runs, undefined);
  assert.deepEqual(await manage(update), denied);
  await send(operator, "admin:access", { role: "runtime" });
  assert.deepEqual((await manage(view)).releases, []);
  assert.deepEqual(await manage(update, "admin-revoke"), denied);
  await send(operator, "admin:access", { role: "runtime" });
  assert.ok((await manage(update)).id);
  assert.deepEqual(await manage(update), denied);
  const configured = await run(app);
  assert.equal(configured.enabled, true);
  for (const [name, value] of Object.entries(update.signed.event.data.limits))
    assert.equal(configured.budget[name], value);
  const tighter = await run(app, { source: "lower-host", fuel: 750 });
  assert.equal(tighter.budget.fuel, 750);
  assert.notEqual(configured.budget.source, tighter.budget.source);
  assert.equal((await run(cabinet)).budget.fuel, second.ceiling.fuel);
  assert.ok((await manage(disable)).id);
  assert.equal((await run(cabinet)).enabled, false);
  assert.equal((await send(a, "admin:read")).length, 2);
  await restart();
  assert.equal((await run(cabinet)).enabled, false);
  assert.deepEqual(await run(app), configured);
  const changed = (await manage(view)).runs[1];
  await send(a, "admin:publish", { kind: "cabinet", name: "Cabinet", version: 3 });
  assert.deepEqual(await manage(await change(operator, changed)), denied);
  assert.ok((await manage(await change(operator, (await manage(view)).runs[1]))).id);
  assert.equal((await run(cabinet)).enabled, true);
});
