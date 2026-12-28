import test from "node:test";
import assert from "node:assert/strict";
import { backendCapacity } from "../src/backend/capacity.mjs";
import { countryPrivilege } from "../src/backend/country.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { all, cost, fixture, policy, receipt, tag } from "./backend/fixture.mjs";

test("workerd: shared reservations, measured refunds, hard limits and interrupted work survive actor restart", async t => {
  const { send, restart } = await fixture(t);
  assert.equal(await send("report", [], 0, { deny: "initialize" }), "refused");
  assert.equal(await send("report", [], 0, { deny: "aggregate" }), "refused");
  assert.equal(await send("reserve", ["a1", 1, all(5)], 0, { interrupt: "run" }), "refused");
  assert.equal(await send("reserve", ["a3", 1, all(1)]), "refused");
  const first = await send("reserve", ["a1", 1, cost(72, 14)]);
  assert.equal(first.ok, true); // Spare capacity, over soft entitlement.
  assert.equal((await send("reserve", ["a1", 1, all(1)])).reason, "sequence");
  assert.deepEqual(await send("reserve", ["a2", 1, cost(14)]), { ok: false, reason: "hard", metric: "fuel" });
  assert.deepEqual(await send("reserve", ["a2", 1, cost(1, 81)]), { ok: false, reason: "hard", metric: "memoryBytes" });
  await restart();
  assert.equal(await send("reservation", ["a1"], 0, { deny: "reconcile" }), "refused");
  assert.deepEqual(await send("reservation", ["a1"]), {
    backend: "garden", shard: "east", host: "edge", sequence: 1, pending: true, pause: null,
  });
  assert.equal(await send("settle", ["a1", 1, receipt(cost(73))]), "refused");
  assert.deepEqual(await send("settle", ["a1", 1, receipt(cost(60, 10))]), { charged: cost(60, 10) });
  assert.equal(await send("settle", ["a1", 1, receipt(cost(1))]), "refused");
  assert.equal((await send("reserve", ["a2", 1, cost(25)])).ok, true);
  const current = (await send("report")).backends[0];
  assert.equal(current.used.fuel, 85);
  assert.equal(current.pause, null);
  assert.equal((await send("report", [], 1000)).backends[0].used.fuel, 25);
  const lost = { source: "backend", elapsedMs: 1, partial: true, outcome: "worker" };
  assert.deepEqual(await send("settle", ["a2", 1, lost], 1000), { charged: cost(25) });
  // Fuel and guest traps may supply complete counters. Neither represents
  // successful work or releases room in the shared backend window.
  for (const [index, outcome] of ["fuel", "guest"].entries()) {
    const seq = index + 2;
    assert.equal((await send("reserve", ["a1", seq, all(30)], 1000)).ok, true);
    const trap = { ...receipt(all(1)), outcome };
    assert.deepEqual(await send("settle", ["a1", seq, trap], 1000), { charged: all(30) });
  }
  await restart();
  assert.equal((await send("reserve", ["a2", 2, all(1)], 1000)).reason, "hard");
  assert.equal((await send("report", [], 1000)).backends[0].used.fuel, 85);
  assert.equal(await send("report", [], 999), "refused");
  assert.equal(await send("report", [], 1000, { policy: { ...policy(), maxPlayers: 32 } }), "refused");
});

test("workerd: recent distinct activity and player time are unioned across shards and rate-limited", async t => {
  const config = policy();
  config.maxPlayers = 2;
  const { send, restart } = await fixture(t, config);
  const id = tag(942);
  assert.equal(await send("pulse", ["a1", "192.0.2.1"]), "refused");
  assert.equal(await send("pulse", ["a1", id]), true);
  for (let i = 0; i < 6; i++) assert.equal(await send("pulse", ["a2", id], i * 100), false);
  assert.equal(await send("pulse", ["a2", tag(2)], 500), true);
  assert.equal(await send("pulse", ["a1", tag(3)], 500), false);
  for (let tick = 1; tick <= 5; tick++)
    assert.equal(await send("pulse", [tick % 2 ? "a2" : "a1", id], tick * 1000), true);
  await restart();
  const report = await send("report", [], 5000);
  assert.deepEqual(report.backends[0].recent, { distinct: 2, concurrent: 1, playerMs: 6000 });
  assert.equal(report.backends[0].soft.fuel, 50);
  assert.equal(report.backends[1].soft.fuel, 30);
  for (const value of [id, tag(2), "192.0.2.1", "country", "address", "shard"])
    assert.equal(JSON.stringify(report).includes(value), false);
  assert.deepEqual((await send("report", [], 11000)).backends[0].recent, { distinct: 0, concurrent: 0, playerMs: 0 });
});

test("workerd: pressure targets only the largest resource-specific excess and fences recovery", async t => {
  const { send, restart } = await fixture(t);
  await send("demand", ["a1", cost(28, 1)]);
  await send("demand", ["a2", cost(30, 1)]);
  await send("demand", ["b1", cost(35, 71)]);
  assert.deepEqual((await send("report")).history, []);
  await send("demand", ["c1", cost(10, 2)]);
  const report = await send("report");
  const reason = report.backends[0].pause;
  assert.deepEqual(reason, { metric: "fuel", excess: 28, generation: 1 });
  assert.deepEqual(report.backends.slice(1).map(row => row.pause), [null, null]);
  assert.equal((await send("reserve", ["a1", 1, cost(28)])).reason, "pressure");
  assert.equal((await send("reserve", ["c1", 1, cost(10, 2)])).ok, true);
  await restart();
  assert.equal(await send("recover", ["a1", 1]), false);
  await send("demand", ["b1", all(0)]);
  assert.equal(await send("recover", ["a1", 2]), false);
  assert.equal(await send("recover", ["a1", 1]), true);
  assert.equal(await send("recover", ["a1", 1]), false);
  await send("demand", ["a1", cost(1, 32)], 1000);
  await send("demand", ["b1", cost(1, 70)], 1000);
  const next = await send("report", [], 1000);
  assert.equal(next.backends[1].pause.metric, "memoryBytes");
  assert.equal(next.backends[0].pause, null);
  assert.deepEqual(next.history.map(row => row.action), ["pause", "resume", "pause"]);
});

test("workerd: recent players break an otherwise larger excess without a diversity requirement", async t => {
  const { send } = await fixture(t);
  for (const n of [1, 2, 3]) await send("pulse", ["a1", tag(n)]);
  await send("demand", ["a1", cost(56)]);
  await send("demand", ["b1", cost(51)]);
  const { backends } = await send("report");
  assert.equal(backends[0].pause, null);
  assert.equal(backends[1].pause.excess, 21);
});

test("generated multi-shard traffic never exceeds a pooled window or backend ceiling", t => {
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  let at = 0, seed = 32514;
  const random = n => (seed = Math.imul(seed, 1664525) + 1013904223 >>> 0) % n;
  const p = policy(), sequences = new Map();
  const pool = backendCapacity({ storage: ctx.storage, policy: p, now: () => at, allowed: () => true });
  for (let turn = 0; turn < 280; turn++) {
    at += random(160);
    const { instance } = p.slots[random(4)];
    const next = (sequences.get(instance) ?? 0) + 1;
    const request = cost(1 + random(70), 1 + random(50), 1 + random(65), 1 + random(20));
    const result = pool.reserve(instance, next, request);
    if (result.ok) {
      sequences.set(instance, next);
      pool.settle(instance, next, receipt(request));
    } else if (result.reason === "pressure") pool.recover(instance, result.generation);
    const { backends } = pool.report();
    for (const key of Object.keys(request)) {
      assert.ok(backends.every(row => row.used[key] <= 85));
      assert.ok(backends.reduce((sum, row) => sum + row.used[key], 0) <= 100);
    }
  }
});

test("country is an independently reviewed website or APK privilege and never a pool signal", () => {
  const actor = tag(9), artifact = tag(10), id = tag(11);
  let surface = "website", approved = false, audits = 0;
  const read = countryPrivilege({
    principal: () => ({ actor, surface, artifact }),
    review: request => ({ ...request, id, approved }),
    current: request => request.reason === "regional-language",
    coarse: () => ({ source: "declared", code: "CA", ignored: "private metadata" }),
    audit: () => ++audits > 0,
  });
  assert.throws(() => read());
  assert.throws(() => read("regional-language"));
  approved = true;
  assert.throws(() => read("other"));
  assert.deepEqual(read("regional-language"), { source: "declared", code: "CA" });
  surface = "apk";
  assert.equal(read("regional-language").code, "CA");
  surface = "guest";
  assert.throws(() => read("regional-language"));
  assert.equal(audits, 2);
});
