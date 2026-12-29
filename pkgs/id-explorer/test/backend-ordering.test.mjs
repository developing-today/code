import assert from "node:assert/strict";
import test from "node:test";
import { caller, player, request, version, worlds } from "./backend/world-fixture.mjs";
import { tag } from "./backend/fixture.mjs";

test("workerd: a two-client race across idle chunks respects the first input time even after restart", async t => {
  const schedule = { intervalMs: 1000, review: tag(72) };
  const { install, turn, restart, inspect } = await worlds(t, [version(1, { schedule })]);
  const { timer } = await install();
  const second = { actor: player(2, 92) };
  await turn("join");
  await turn("join", {}, 0, second);
  const first = request(1, "73"), later = request(1, "89");
  assert.equal((await turn("call", first, 1050)).remaining, 7);
  await restart();
  const waiting = await inspect(1200);
  assert.equal(waiting.waiting, true);
  assert.equal((await turn("call", later, 1200, second)).status, "backpressure");
  assert.equal((await turn("wake", timer, 1200)).status, "backpressure");
  assert.equal(await turn("call", request(1, "74"), 1200), "refused");
  assert.equal((await inspect(1200)).checkpoint, waiting.checkpoint);
  for (const [index, remaining] of [4, 1, 0].entries())
    assert.equal((await turn("call", first, 1200 + index * 100)).remaining, remaining);
  const after = await inspect(1400);
  assert.equal(after.through, 1000);
  assert.equal(after.waiting, false);
  assert.equal((await turn("call", later, 1650, second)).remaining, 3);
  assert.equal((await turn("call", later, 1850, second)).status, "call");
  const final = await inspect(1850);
  let value = 1;
  for (let tick = 1; tick <= 16; tick++) {
    value = (value * 17 + 7) % 1000003;
    if (tick === 10) value = (value + 73) % 1000003;
    if (tick === 16) value = (value + 89) % 1000003;
  }
  assert.deepEqual(JSON.parse(final.checkpoint), { value, inputs: 2, intervals: 0 });
  assert.equal(final.through, 1600);
  assert.equal((await turn("call", first, 1850)).status, "duplicate");
});

test("workerd: disconnect and finite leases release abandoned input order without replaying the input", async t => {
  const { install, turn, restart, inspect } = await worlds(t);
  await install();
  const second = { actor: player(2, 92) };
  await turn("join");
  await turn("join", {}, 0, second);
  assert.equal((await turn("call", request(1), 800)).status, "catch-up");
  await turn("leave", {}, 900);
  assert.equal((await inspect(900)).waiting, false);
  assert.equal((await turn("call", request(1), 900, second)).status, "catch-up");
  await restart();
  assert.equal((await inspect(30899)).waiting, true);
  assert.equal((await inspect(30900)).waiting, false);
  assert.equal((await turn("join", {}, 30900)).status, "catch-up");
  const state = await inspect(30900);
  assert.equal(JSON.parse(state.checkpoint).inputs, 0);
  assert.ok(state.history.some(row => row.action === "input-expired"));
});

for (const principal of ["player", "backend"]) {
  test(`workerd: a late ${principal} reply cannot consume the reserved input after restart`, async t => {
    const { install, turn, inspect, send, restart } = await worlds(t, [
      version(1), version(8, { backend: "grove", artifact: tag(93) }),
    ]);
    await install();
    if (principal === "backend") await install(8, null, 0, { instance: "b1" });
    else await turn("join");
    const options = principal === "backend" ? caller() : {};
    const first = request(1, "73");
    assert.equal((await turn("call", first, 500, { ...options, retryLeaseMs: 100 })).remaining, 2);
    const before = await inspect(500);
    await restart();
    // Neither a longer policy nor starting the final chunk before expiry
    // should buy more time. The host receives the reply exactly at expiry.
    assert.equal((await inspect(590)).waiting, true);
    assert.equal(await turn("call", first, 590, { ...options, replyMs: 10 }), "refused");
    const after = await inspect(600);
    assert.deepEqual(after, { ...before, waiting: false });
    assert.equal((await send("report", [], 600)).backends[0].used.fuel, 4 + 5);
    const next = request(1, "89");
    assert.equal((await turn("call", next, 600, options)).status, "call");
    assert.equal((await turn("call", next, 600, options)).status, "duplicate");
    // Continuous model through six steps with only the replacement input.
    let value = 1;
    for (let i = 0; i < 6; i++) value = (value * 17 + 7) % 1000003;
    assert.deepEqual(JSON.parse((await inspect(600)).checkpoint),
      { value: (value + 89) % 1000003, inputs: 1, intervals: 0 });
  });
}

test("workerd: a tighter retry policy counts from the first chunk and survives restart", async t => {
  const { install, turn, inspect, restart } = await worlds(t);
  const west = { instance: "a2" };
  const input = request(1);
  for (const options of [{}, west]) {
    await install(1, null, 0, options);
    await turn("join", {}, 0, options);
  }
  for (const options of [{}, west])
    assert.equal((await turn("call", input, 800, options)).remaining, 5);
  for (const options of [{}, west])
    assert.equal((await turn("call", input, 850, { ...options, retryLeaseMs: 100 })).remaining, 2);
  await restart();
  assert.equal((await inspect(899)).waiting, true);
  assert.equal((await turn("call", input, 899)).status, "call");
  assert.equal((await inspect(899, west)).waiting, true);
  assert.equal((await inspect(900, west)).waiting, false);
  assert.equal(JSON.parse((await inspect(900)).checkpoint).inputs, 1);
  assert.equal(JSON.parse((await inspect(900, west)).checkpoint).inputs, 0);
});

test("workerd: a stalled initial chunk cannot reserve an already expired input", async t => {
  const { install, turn, inspect } = await worlds(t);
  await install();
  await turn("join");
  const start = await inspect();
  assert.equal(await turn("call", request(1), 500, { retryLeaseMs: 100, replyMs: 101 }), "refused");
  assert.deepEqual(await inspect(601), start);
  assert.equal((await turn("call", request(1, "89"), 601)).status, "catch-up");
});
