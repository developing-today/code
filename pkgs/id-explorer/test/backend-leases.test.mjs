import assert from "node:assert/strict";
import test from "node:test";
import { backendCapacity } from "../src/backend/capacity.mjs";
import { counterService } from "../src/backend/counter.mjs";
import { hostedWorld } from "../src/backend/world.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { player, request, version, worldPolicy, worlds } from "./backend/world-fixture.mjs";

test("workerd: abandoned clients cannot keep a full world busy or consume all seats after restart", async t => {
  const { install, turn, restart, inspect, send } = await worlds(t, [version(1, { idle: "freeze" })]);
  await install();
  for (let i = 1; i <= 128; i++)
    assert.equal((await turn("join", {}, 0, { actor: player(i) })).status, "join");
  const guest = { actor: player(129, 92) };
  assert.equal(await turn("join", {}, 0, guest), "refused");
  const full = await inspect();
  assert.equal(full.online, 128);
  assert.equal(full.turns, 0);
  assert.equal(full.timer, null);
  await restart();
  assert.equal((await inspect(299999)).online, 128);
  const expired = await inspect(300000);
  assert.equal(expired.online, 0);
  assert.equal(expired.lastActive, 0);
  assert.equal(expired.checkpoint, full.checkpoint);
  assert.equal(await turn("call", request(1), 300000), "refused");
  const before = (await send("report", [], 300000)).backends[0];
  assert.deepEqual(before.recent, { distinct: 0, playerMs: 0, concurrent: 0 });
  assert.equal((await turn("join", {}, 300000, guest)).status, "join");
  const rejoined = await inspect(300000);
  assert.equal(rejoined.online, 1);
  assert.equal(rejoined.checkpoint, full.checkpoint);
  assert.equal(rejoined.through, 300000);
  assert.equal(rejoined.turns, 0);
  assert.equal(rejoined.history.filter(row => row.action === "clients-expired").length, 1);
  assert.ok(!JSON.stringify(rejoined).includes(guest.actor.id));
  await restart();
  assert.equal((await inspect(300000)).online, 1);
});

test("workerd: only a completed player turn renews its own session, never a duplicate or second shard", async t => {
  const { install, turn, inspect, restart, send } = await worlds(t, [version(1, { stepMs: 3600000 })]);
  const west = { instance: "a2" };
  const peer = { actor: player(2) };
  for (const options of [{}, west]) {
    await install(1, null, 0, options);
    await turn("join", {}, 0, options);
  }
  await turn("join", {}, 0, peer);
  await turn("call", request(1), 0, peer);
  assert.equal((await turn("call", request(1), 299990, peer)).status, "duplicate");
  assert.equal((await turn("call", request(1), 299999)).status, "call");
  await restart();
  assert.equal((await inspect(300000)).online, 1);
  assert.equal((await inspect(300000, west)).online, 0);
  assert.equal(await turn("call", request(2), 300000, peer), "refused");
  const { recent } = (await send("report", [], 300000)).backends[0];
  assert.equal(recent.distinct, 1);
  assert.equal(recent.concurrent, 1);
  assert.equal((await turn("join", {}, 300000, peer)).status, "join");
  assert.equal((await turn("call", request(1), 300000, peer)).status, "duplicate");
  assert.equal(JSON.parse((await inspect(300000)).checkpoint).inputs, 2);
});

test("workerd: a timed-out player's catch-up reservation releases without applying their abandoned input", async t => {
  const { install, turn, inspect, restart } = await worlds(t, [version(1, { stepMs: 50000 })]);
  await install();
  await turn("join");
  assert.equal((await turn("call", request(1, "97"), 299999)).status, "catch-up");
  await restart();
  assert.equal((await inspect(299999)).waiting, true);
  const expired = await inspect(300000);
  assert.equal(expired.waiting, false);
  assert.equal(expired.online, 0);
  const next = { actor: player(2, 92) };
  assert.equal((await turn("join", {}, 300000, next)).status, "join");
  const resumed = await inspect(300000);
  assert.equal(resumed.through, 300000);
  assert.equal(JSON.parse(resumed.checkpoint).inputs, 0);
  assert.ok(resumed.history.some(row => row.action === "input-expired"));
  assert.equal((await turn("call", request(1), 300000, next)).status, "call");
});

function local(t) {
  const { ctx: { storage }, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const clock = { at: 0, delay: 0 };
  const now = () => clock.at;
  const host = counterService();
  const pool = backendCapacity({ storage, policy: worldPolicy(), now, allowed: () => true });
  const plan = version(1, { idle: "freeze", stepMs: 60000 });
  const open = clientLeaseMs => hostedWorld({ storage, pool, instance: "a1", clientLeaseMs, now,
    authority: { allowed: () => true, admitted: () => plan, caller: () => player(1) },
    executor: { ...host, async run(...args) {
      const result = host.run(...args);
      clock.at += clock.delay;
      return result;
    } },
  });
  const world = open(1000);
  world.install(plan.version, null);
  return { world, open, clock, pool, storage };
}

test("a stopped worker is metered even if its caller expires before the checkpoint can commit", async t => {
  const { world, clock, pool } = local(t);
  await world.turn("join");
  const before = world.inspect();
  clock.at = 900;
  clock.delay = 100;
  await assert.rejects(world.turn("call", request(1)), /backend-world-refused/);
  assert.equal(pool.reservation("a1").pending, false);
  assert.equal(pool.reservation("a1").sequence, 1);
  assert.equal(pool.report().backends[0].used.fuel, 3);
  assert.equal(world.inspect().checkpoint, before.checkpoint);
  assert.equal(world.inspect().online, 0);
  await world.turn("join");
  assert.equal((await world.turn("call", request(1))).status, "call");
  assert.equal(JSON.parse(world.inspect().checkpoint).inputs, 1);
});

test("the operator bounds client leases, never extends old leases, and requires legacy clients to rejoin", async t => {
  const { world, open, clock, storage } = local(t);
  for (const value of [0, 999, 3600001, 1000.5]) assert.throws(() => open(value));
  await world.turn("join", { clientLeaseMs: 3600000 });
  clock.at = 1000;
  assert.equal(open(3600000).inspect().online, 0);
  const prior = world.inspect().checkpoint;
  const { id, artifact } = player(1);
  const [{ state }] = storage.sql.exec("SELECT state FROM backend_worlds").toArray();
  storage.sql.exec("UPDATE backend_worlds SET state=?", JSON.stringify({ ...JSON.parse(state),
    clients: ["app:" + id + ":" + artifact] }));
  const restored = open(2000);
  assert.equal(restored.inspect().online, 0);
  await assert.rejects(restored.turn("call", request(1)));
  await restored.turn("join");
  assert.equal(restored.inspect().checkpoint, prior);
  assert.equal(restored.inspect().online, 1);
  clock.at = 2000;
  assert.equal(open(1000).inspect().online, 0);
});
