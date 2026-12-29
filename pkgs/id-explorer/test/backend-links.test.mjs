import assert from "node:assert/strict";
import test from "node:test";
import { tag, cost } from "./backend/fixture.mjs";
import { caller, request, version, worldPolicy, worlds } from "./backend/world-fixture.mjs";

async function setup(t, config = worldPolicy()) {
  const host = await worlds(t, [version(1), version(8, { backend: "grove", artifact: tag(93) })], config);
  await host.install(1);
  await host.install(1, null, 0, { instance: "a2" });
  await host.install(8, null, 0, { instance: "b1" });
  return host;
}

test("workerd: a server grant pins the active source, target shard, version and operation at both boundaries", async t => {
  const { turn, send, inspect, restart, control } = await setup(t);
  const source = { instance: "b1" };
  const { actor, link } = caller();
  const invoke = (sequence, args = {}, at = 0) => turn("call", request(sequence), at, { ...caller(), ...args });
  for (const change of [
    { link: null }, { actor: { ...actor, id: tag(55) } }, { actor: { ...actor, artifact: tag(94) } },
    { instance: "a2" }, { deny: "invoke" }, { deny: "call" },
  ]) assert.equal(await invoke(1, change), "refused");
  for (const delta of [
    { abi: "id.backend.call/v2" }, { operation: "install" }, { actor: tag(56) }, { maxBytes: 0 },
    { source: { ...link.source, shard: "west" } }, { source: { ...link.source, version: tag(7) } },
    { source: { ...link.source, generation: 2 } }, { target: { ...link.target, version: tag(2) } },
    { target: { ...link.target, instance: "a2" } }, { target: { ...link.target, generation: 2 } },
  ]) assert.equal(await invoke(1, { link: { ...link, ...delta } }), "refused");
  assert.equal(await turn("call", request(1, "123"), 0, { actor, link: { ...link, maxBytes: 2 } }), "refused");
  assert.equal(await invoke(1, { fault: "withdraw-link" }), "refused");
  assert.equal((await inspect()).turns, 0);
  assert.equal((await invoke(1)).status, "call");
  await restart();
  assert.equal((await invoke(1)).status, "duplicate");
  const row = (await inspect()).history.at(-1);
  assert.deepEqual(row.link, { grant: tag(200), version: tag(8), generation: 1 });
  assert.equal(row.actor, tag(93));
  assert.equal(row.version, tag(1));
  assert.equal((await send("report")).backends[0].recent.distinct, 0);
  await control("pause", 1, 0, source);
  assert.equal(await invoke(2), "refused");
  await control("resume", 2, 0, source);
  assert.equal(await invoke(2), "refused");
  const renewed = { ...link, id: tag(202), source: { ...link.source, generation: 3 } };
  assert.equal((await invoke(2, { link: renewed })).status, "call");
  assert.equal(await invoke(3, { link: renewed }, 4000), "refused");
  await control("revoke", 3, 4000, source);
  assert.equal(await invoke(3, { link: { ...renewed, expires: 5000 } }, 4000), "refused");
});

test("workerd: identical scoped calls on edge and operator placements preserve ordering through backpressure", async t => {
  const { turn, send, inspect } = await setup(t);
  for (const [instance, shard] of [["a1", "east"], ["a2", "west"]]) {
    const scope = caller();
    Object.assign(scope.link.target, { instance, shard });
    scope.link.id = tag(instance === "a1" ? 201 : 202);
    const options = { ...scope, instance };
    const lock = await send("reserve", [instance, 1, cost(1)]);
    assert.ok(lock.ok);
    assert.equal((await turn("call", request(1), 0, options)).status, "backpressure");
    await send("settle", [instance, 1]);
    assert.equal((await turn("call", request(1), 0, options)).status, "call");
    assert.equal((await turn("call", request(2, "8"), 0, options)).status, "call");
  }
  const east = await inspect(), west = await inspect(0, { instance: "a2" });
  assert.equal(east.checkpoint, west.checkpoint);
  assert.equal(east.turns, 2);
  assert.equal(west.turns, 2);
});

test("regional backend calls pin both deployments independently of shard names and recheck on return", async t => {
  const config = worldPolicy();
  config.slots[0].region = "north-zone";
  config.slots[2].region = "south-zone";
  const { turn, inspect, restart } = await setup(t, config);
  const who = caller();
  const invoke = fault => turn("call", request(1), 0, { ...who, fault });
  assert.equal(await invoke(), "refused");
  who.link.target.region = "north-zone";
  assert.equal(await invoke(), "refused");
  who.link.source.region = "north-zone";
  assert.equal(await invoke(), "refused");
  who.link.source.region = "south-zone";
  who.link.target.region = "south-zone";
  assert.equal(await invoke(), "refused");
  who.link.target.region = "north-zone";
  assert.equal(await invoke("move-source"), "refused");
  assert.equal((await inspect()).turns, 0);
  await restart();
  assert.equal((await invoke()).status, "call");
  assert.equal((await invoke()).status, "duplicate");
  assert.equal((await inspect()).turns, 1);
});
