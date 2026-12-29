import assert from "node:assert/strict";
import test from "node:test";
import { tag, cost } from "./backend/fixture.mjs";
import { caller as backendCaller, player, request, version, worlds } from "./backend/world-fixture.mjs";

test("workerd: two clients rejoin after idle and bounded pure chunks match a continuous reference", async t => {
  const { install, turn, inspect, restart, send } = await worlds(t);
  const second = { actor: player(2, 92) };
  assert.equal((await install()).timer, null);
  assert.equal((await turn("join")).status, "join");
  assert.equal((await turn("join", {}, 0, second)).status, "join");
  assert.equal((await turn("call", request(1))).status, "call");
  assert.equal((await turn("call", request(1, "7"), 0, second)).status, "call");
  assert.equal((await inspect()).online, 2);
  assert.equal((await send("report")).backends[0].recent.distinct, 2);
  await turn("leave");
  await turn("leave", {}, 0, second);
  await restart();
  const idle = await inspect(1050);
  assert.equal(idle.online, 0);
  assert.equal(idle.lastActive, 0);
  assert.equal(idle.turns, 2);
  assert.equal(idle.timer, null);
  for (const remaining of [7, 4, 1, 0]) {
    const row = await turn("join", {}, 1050);
    assert.equal(row.status, remaining ? "catch-up" : "join");
    assert.equal(row.remaining, remaining);
  }
  let reference = 1 + 5 + 7;
  for (let i = 0; i < 10; i++) reference = (reference * 17 + 7) % 1000003;
  const resumed = await inspect(1050);
  assert.equal(resumed.through, 1000);
  assert.deepEqual(JSON.parse(resumed.checkpoint), { value: reference, inputs: 2, intervals: 0 });
  assert.equal((await turn("call", request(1), 1050)).status, "duplicate");
  assert.equal(await turn("call", request(1, "8"), 1050), "refused");
  assert.equal(await turn("call", request(3), 1050), "refused");
  assert.equal((await turn("call", request(2), 1100)).status, "call");
  assert.equal(JSON.parse((await inspect(1100)).checkpoint).value, (reference * 17 + 7) % 1000003 + 5);
});

test("workerd: interval approval, coalesced wakes, durable cancellation and timer fencing", async t => {
  const scheduled = version(1, { idle: "freeze", schedule: { intervalMs: 1000, review: tag(42) } });
  const { install, turn, restart, control, inspect } = await worlds(t, [scheduled,
    version(2, { schedule: { intervalMs: 1, review: tag(42) } })]);
  assert.equal(await install(2), "refused");
  assert.equal(await install(1, null, 0, { deny: "interval" }), "refused");
  const { timer } = await install();
  assert.equal((await turn("wake", timer, 999)).status, "stale");
  assert.equal(await turn("wake", timer, 1000, { deny: "interval" }), "refused");
  await restart();
  const wake = await turn("wake", timer, 7600);
  assert.equal(wake.status, "wake");
  assert.equal(wake.timer.due, 8600);
  assert.equal((await turn("wake", timer, 7600)).status, "stale");
  const state = await inspect(7600);
  assert.deepEqual(JSON.parse(state.checkpoint), { value: 1, inputs: 0, intervals: 1 });
  assert.equal(state.lastWake, 7600);
  await control("cancel", 1, 7800);
  await restart();
  assert.equal((await turn("wake", wake.timer, 9000)).status, "stale");
  await control("pause", 2, 9000);
  assert.equal((await control("resume", 3, 9000)).timer, null);
});

test("workerd: interruption charges the turn, preserves the checkpoint and permits only a fenced retry", async t => {
  const { send, restart, turn, install, inspect } = await worlds(t);
  await install();
  await turn("join");
  const initial = await inspect();
  for (const fault of ["crash", "revoked", "overspend"]) {
    assert.equal(await turn("call", request(1), 0, { fault }), "refused");
    assert.equal((await inspect()).checkpoint, initial.checkpoint);
  }
  // Crash and overspend retain the full reservation. The revoked call
  // finished in three measured units before its state commit was refused.
  assert.equal((await send("report")).backends[0].used.fuel, 8 + 3 + 8);
  await send("demand", ["b1", cost(75)]);
  // The other backend is the largest excess, so this turn is allowed.
  assert.equal((await turn("call", request(1))).status, "call");
  await send("demand", ["b1", cost(0, 0, 0, 0)]);
  assert.equal((await send("reserve", ["a2", 1, cost(60)])).ok, true);
  const before = await inspect();
  assert.equal((await turn("call", request(2))).reason, "hard");
  await restart();
  assert.equal((await inspect()).checkpoint, before.checkpoint);
  await send("settle", ["a2", 1]);
  assert.equal((await turn("call", request(2), 1000)).status, "catch-up");
});

test("workerd: exact caller scopes, host placement, disclosure, compatible rollout and rollback", async t => {
  const { install, turn, inspect, control, send, call } = await worlds(t, [
    version(1, { effects: ["clock"] }), version(2), version(3, { codec: "other" }),
    version(8, { backend: "grove", artifact: tag(93) }),
  ]);
  const west = { instance: "a2" };
  assert.equal(await install(9), "refused");
  assert.equal(await install(1, null, 0, { instance: "b1" }), "refused");
  await install();
  await install(1, null, 0, west);
  const beforeReview = await inspect();
  assert.deepEqual(await call("reviewJoin", [], 0, {}), {
    backend: "garden", version: tag(1), effects: ["clock"], intervalMs: null,
  });
  for (const options of [{ deny: "join" }, { actor: player(1, 19) }, backendCaller()])
    assert.equal(await call("reviewJoin", [], 0, options), "refused");
  assert.deepEqual(await inspect(), beforeReview);
  assert.equal((await turn("join")).status, "disclose");
  assert.equal(await turn("join", { ack: tag(1) }, 0, { actor: player(1, 19) }), "refused");
  await turn("join", { ack: tag(1) });
  await turn("join", { ack: tag(1) }, 0, west);
  assert.equal((await send("report")).backends[0].recent.distinct, 1);
  await install(8, null, 0, { instance: "b1" });
  const caller = backendCaller();
  assert.equal(await turn("call", request(1), 0, { ...caller, deny: "call" }), "refused");
  assert.equal((await turn("call", request(1), 0, caller)).status, "call");
  const checkpoint = (await inspect()).checkpoint;
  assert.notEqual((await inspect(0, west)).checkpoint, checkpoint);
  assert.equal(await install(3, 1), "refused");
  assert.equal(await install(2, 0), "refused");
  assert.equal((await install(2, 1)).generation, 2);
  assert.deepEqual(await turn("join", { ack: tag(1) }), { status: "disclose", version: tag(2), effects: [] });
  assert.equal((await inspect()).online, 0);
  assert.equal((await inspect()).checkpoint, checkpoint);
  assert.equal(await turn("call", request(1)), "refused");
  assert.equal((await install(1, 2)).generation, 3);
  assert.equal(await turn("call", request(1), 0, caller), "refused");
  caller.link.target.generation = 3;
  caller.link.id = tag(201);
  assert.equal((await turn("call", request(1), 0, caller)).status, "duplicate");
  assert.equal((await inspect()).checkpoint, checkpoint);
  await control("revoke", 3, 0);
  assert.equal(await turn("join"), "refused");
  assert.equal(await turn("join", {}, 0, west), "refused");
  await install(2, 4);
  assert.equal(await install(1, 5), "refused");
});

test("workerd: pooled pressure and in-flight backpressure retain input order across a restart", async t => {
  const { install, turn, inspect, restart, send } = await worlds(t);
  await install();
  await turn("join");
  const start = await inspect();
  await send("demand", ["a2", cost(60)]);
  await send("demand", ["b1", cost(35)]);
  assert.deepEqual(await turn("call", request(1)), { status: "capacity", reason: "pressure", metric: "fuel" });
  await restart();
  assert.equal((await inspect()).checkpoint, start.checkpoint);
  const { pause } = await send("reservation", ["a1"]);
  assert.equal(await send("recover", ["a1", pause.generation]), false);
  await send("demand", ["b1", cost(0, 0, 0, 0)]);
  assert.equal(await send("recover", ["a1", pause.generation]), true);
  assert.equal((await turn("call", request(1))).status, "call");
  await send("reserve", ["a1", 2, cost(1)]);
  assert.equal((await turn("call", request(2))).status, "backpressure");
  await send("settle", ["a1", 2]);
  assert.equal((await turn("call", request(2))).status, "call");
  assert.equal(JSON.parse((await inspect()).checkpoint).inputs, 2);
});
