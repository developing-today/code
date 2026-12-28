import test from "node:test";
import assert from "node:assert/strict";
import { counterService } from "../src/backend/counter.mjs";
import { cost, fixture, tag } from "./backend/fixture.mjs";
import { placement } from "./backend/placement.mjs";
import { request, version, worldPolicy } from "./backend/world-fixture.mjs";

async function setup(t, idle = "freeze", config = worldPolicy()) {
  const executor = counterService();
  const manifest = version(1, { idle, callers: [], budget: cost(8, 65536, 2048, 800) });
  const p = await placement(t, { config, manifest, instance: "a2", executor,
    initial: executor.initial(manifest), admitted: () => manifest });
  await p.install();
  await p.turn("join");
  return p;
}

test("workerd places a bounded transition on a separate host and keeps custody and telemetry in the pool", async t => {
  const { control, install, inspect, turn, send, restart, advance } = await setup(t, "pure");
  const edge = { target: "a1" };
  await install(edge);
  await turn("join", {}, edge);
  assert.equal((await turn("call", request(1), edge)).status, "call");
  assert.equal(control.requests, 0);
  const before = (await send("report")).backends[0];
  assert.equal((await turn("call", request(1))).status, "call");
  assert.equal(control.launches, 1);
  const after = (await send("report")).backends[0];
  assert.equal(after.recent.distinct, 1);
  assert.equal(after.used.fuel - before.used.fuel, 3);
  assert.ok(after.used.bandwidthBytes > 2 * before.used.bandwidthBytes);
  assert.equal((await inspect()).checkpoint, (await inspect(edge)).checkpoint);
  await turn("leave");
  await restart();
  advance(450);
  assert.equal((await turn("join")).remaining, 1);
  assert.equal((await turn("join")).remaining, 0);
  assert.equal((await turn("call", request(1))).status, "duplicate");
  assert.equal(control.launches, 3);
  assert.equal(JSON.parse((await inspect()).checkpoint).inputs, 1);
  assert.equal((await inspect(edge)).turns, 1);
  assert.ok(!JSON.stringify(await send("report")).includes(tag(321)));
});

test("lost delivery is fenced durably before retry, including a delayed original and a lost result", async t => {
  const { control, inspect, turn, send, restart, drain, advance } = await setup(t);
  const before = await inspect();
  for (const drop of ["before", "redirect", "after", "mismatch", "oversize"]) {
    control.drop = drop;
    assert.equal(await turn("call", request(1)), "refused");
    const { replay } = control;
    delete control.drop;
    assert.equal((await send("reservation", "a2")).pending, true);
    assert.equal((await turn("call", request(1))).status, "backpressure");
    await restart();
    advance(1000);
    assert.equal((await send("report")).backends[0].used.fuel, 8);
    assert.equal(await drain({ fault: "changed" }), "refused");
    assert.equal(await drain({ deny: "drain" }), "refused");
    assert.equal(await drain(), true);
    assert.equal((await replay()).status, 403);
    assert.equal((await send("reservation", "a2")).pending, false);
    assert.equal((await inspect()).checkpoint, before.checkpoint);
  }
  assert.equal(control.launches, 3);
  // The connected player kept simulation live for five seconds. Preserve
  // the pending command across all 50 elapsed steps, three at a time.
  for (let remaining = 47; remaining > 0; remaining -= 3) {
    const chunk = await turn("call", request(1));
    assert.equal(chunk.status, "catch-up");
    assert.equal(chunk.remaining, remaining);
    assert.equal(JSON.parse((await inspect()).checkpoint).inputs, 0);
  }
  assert.equal((await turn("call", request(1))).status, "call");
  assert.equal((await inspect()).through, 5000);
  assert.equal(JSON.parse((await inspect()).checkpoint).inputs, 1);
});

test("an operator still running holds the shared ceiling through actor restart and pause", async t => {
  const { control, turn, inspect, change, send, drain, restart } = await setup(t);
  let finish;
  control.wait = new Promise(resolve => { finish = resolve; });
  control.drop = "running";
  assert.equal(await turn("call", request(1)), "refused");
  delete control.drop;
  assert.equal(await drain(), false);
  await restart();
  assert.equal((await send("reserve", "a1", 1, cost(78))).reason, "hard");
  assert.equal((await change("pause", 1)).generation, 2);
  assert.equal(await drain(), false);
  finish();
  assert.equal((await control.flight).status, 200);
  assert.equal(await drain(), true);
  assert.equal((await inspect()).turns, 0);
  assert.equal((await send("report")).backends[0].used.fuel, 8);
  await change("resume", 2);
  await turn("join");
  assert.equal((await turn("call", request(1))).status, "call");
});

test("no fallback, sender substitution or delivery after an authority change", async t => {
  const { control, turn, inspect, drain } = await setup(t);
  assert.equal(await turn("call", request(1), { deny: "turn" }), "refused");
  assert.equal(control.requests, 0);
  const sender = control.sender;
  control.sender = tag(999);
  assert.equal(await turn("call", request(1)), "refused");
  assert.equal(control.launches, 0);
  control.sender = sender;
  assert.equal(await drain(), true);
  control.enabled = false;
  assert.equal(await turn("call", request(1)), "refused");
  assert.equal(control.launches, 0);
  assert.equal(await drain(), true);
  control.enabled = true;
  assert.equal(await turn("call", request(1), { deny: "deliver" }), "refused");
  assert.equal(await drain(), true);
  assert.equal((await inspect()).turns, 0);
  assert.equal((await turn("call", request(1))).status, "call");
});

test("regional slots bind the edge, remote receiver, return path and recovery to the operator's placement", async t => {
  const config = worldPolicy();
  const [edge, remote] = config.slots;
  edge.region = "north-zone";
  remote.region = "south-zone";
  const { control, send, inspect, install, turn, drain, restart, change } = await setup(t, "freeze", config);
  const local = { target: edge.instance };
  await install(local);
  await turn("join", {}, local);
  assert.equal((await inspect(local)).region, edge.region);
  assert.equal((await inspect()).region, remote.region);
  assert.equal((await send("reservation", remote.instance)).region, remote.region);
  assert.equal(await turn("call", request(1), { ...local, fault: "edge-region" }), "refused");
  const completed = await turn("call", request(1), local);
  assert.equal(completed.status, "call");
  assert.equal("region" in completed, false);
  assert.equal(await turn("call", request(1), { fault: "roster" }), "refused");
  assert.equal(await turn("call", request(1), { fault: "turn-region" }), "refused");
  assert.equal(control.requests, 0);
  assert.equal((await send("reservation", remote.instance)).pending, false);

  // The intended sender is authenticated, but the receiving host has
  // been bound to another region. Do not start a worker or skip the fence.
  control.region = edge.region;
  await restart();
  assert.equal(await turn("call", request(1)), "refused");
  assert.equal(control.launches, 0);
  assert.equal(await drain(), "refused");
  assert.equal((await send("reservation", remote.instance)).pending, true);
  control.region = remote.region;
  await restart();
  assert.equal(await drain({ fault: "drain-region" }), "refused");
  assert.equal(await drain(), true);

  assert.equal(await turn("call", request(1), { fault: "deliver-region" }), "refused");
  assert.equal(control.launches, 1);
  assert.equal((await inspect()).turns, 0);
  assert.equal(await drain(), true);
  assert.equal((await turn("call", request(1))).status, "call");
  assert.equal(control.launches, 2);
  assert.equal((await inspect()).checkpoint, (await inspect(local)).checkpoint);
  assert.equal((await turn("call", request(1))).status, "duplicate");
  const summary = JSON.stringify(await send("report"));
  assert.ok(!summary.includes(edge.region) && !summary.includes(remote.region));

  // A caller cannot rewrite placement in a durable policy or supply an address.
  remote.region = "moved-zone";
  assert.equal(await inspect(), "refused");
  remote.region = "south-zone";
  assert.equal((await inspect()).turns, 1);
  const stale = { fault: "roster" };
  assert.equal((await change("pause", 1, stale)).generation, 2);
  assert.equal(await change("resume", 2, stale), "refused");
  assert.equal((await change("revoke", 2, stale)).timer, null);
  assert.equal((await inspect()).status, "revoked");
});

test("a deployment region is an operator token, never a network address", async t => {
  const config = worldPolicy();
  config.slots[0].region = "192.0.2.3";
  const { send } = await fixture(t, config);
  assert.equal(await send("report"), "refused");
  config.slots[0].region = "west-zone";
  assert.equal((await send("reservation", ["a1"])).region, "west-zone");
});
