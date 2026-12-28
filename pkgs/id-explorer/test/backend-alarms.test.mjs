import assert from "node:assert/strict";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { backendAlarms } from "../src/backend/alarms.mjs";
import { backendCapacity } from "../src/backend/capacity.mjs";
import { hostedWorld } from "../src/backend/world.mjs";
import { counterService } from "../src/backend/counter.mjs";
import { fixture, tag } from "./backend/fixture.mjs";
import { version, worldPolicy, worlds } from "./backend/world-fixture.mjs";

const schedule = { intervalMs: 1000, review: tag(52) };
const frozen = version(1, { schedule, idle: "freeze" });

test("workerd: the actual SQLite actor alarm wakes an empty scheduled world and cancellation disarms it", async t => {
  const policy = worldPolicy();
  const { send } = await fixture(t, policy,
    `import { backendAlarms } from "./src/backend/alarms.mjs";
     import { hostedWorld } from "./src/backend/world.mjs";
     import { counterService } from "./src/backend/counter.mjs";
     function bind(ctx) {
       const storage = ctx.storage;
       const pool = backendCapacity({ storage, policy: ${JSON.stringify(policy)}, allowed: () => true });
       const manifest = ${JSON.stringify(frozen)};
       const world = hostedWorld({ storage, pool, instance: "a1", executor: counterService(),
         authority: { allowed: () => true, interval: () => true, admitted: () => manifest } });
       return { world, scheduler: backendAlarms(ctx, { resolve: () => world }) };
     }`,
    `const { world, scheduler } = bind(this.ctx);
     if (action === "start") return Response.json(await scheduler.change("a1", "install", ...args));
     if (action === "stop") return Response.json(await scheduler.change("a1", "control", "cancel", 1));
     if (action === "state") return Response.json({ ...world.inspect(), alarm: await storage.getAlarm() });`,
    "async alarm() { await bind(this.ctx).scheduler.alarm(); }");
  const start = await send("start", [tag(1), null]);
  let snapshot = await send("state");
  assert.equal(snapshot.alarm, start.timer.due);
  for (let i = 0; i < 100 && snapshot.lastWake === null; ++i) {
    await delay(100);
    snapshot = await send("state");
  }
  assert.ok(snapshot.lastWake >= start.timer.due);
  assert.equal(snapshot.online, 0);
  assert.ok(JSON.parse(snapshot.checkpoint).intervals >= 1);
  await send("stop");
  const stopped = await send("state");
  assert.equal(stopped.alarm, null);
  assert.equal(stopped.timer, null);
  await delay(1100);
  assert.equal((await send("state")).turns, stopped.turns);
});

test("pure backlog consumes only one bounded chunk per reviewed deadline", async t => {
  const { install, turn, inspect, restart } = await worlds(t, [version(1, { schedule })]);
  const { timer } = await install();
  const result = await turn("wake", timer, 5000);
  assert.equal(result.status, "catch-up");
  assert.equal(result.timer.due, 6000);
  await restart();
  assert.equal((await turn("wake", timer, 5000)).status, "stale");
  assert.equal((await inspect(5000)).through, 300);
  assert.equal(JSON.parse((await inspect(5000)).checkpoint).intervals, 0);
});

function controlled(t, batch = 2) {
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const control = { at: 0, armed: null, fail: false, blocked: null };
  const now = () => control.at;
  const { storage } = ctx;
  ctx.blockConcurrencyWhile = run => run();
  storage.getAlarm = async () => control.armed;
  storage.deleteAlarm = async () => { control.armed = null; };
  storage.setAlarm = async at => {
    if (control.fail) throw Error("alarm unavailable");
    control.armed = at;
  };
  const pool = backendCapacity({ storage, policy: worldPolicy(), allowed: () => true, now });
  const resolve = instance => hostedWorld({ storage, pool, instance, now, executor: counterService(),
    authority: { allowed: ({ action }) => action !== "wake" || control.blocked !== instance,
      admitted: () => frozen, interval: () => true } });
  const create = () => backendAlarms(ctx, { resolve, now, batch });
  return { control, pool, resolve, create };
}

test("failed arming leaves no install, retry backoff survives restart and another shard keeps progressing", async t => {
  const { control, pool, resolve, create } = controlled(t);
  const scheduler = create();
  control.fail = true;
  await assert.rejects(scheduler.change("a1", "install", tag(1), null));
  assert.throws(() => resolve("a1").inspect());
  control.fail = false;
  for (const id of ["a1", "a2"]) await scheduler.change(id, "install", tag(1), null);
  assert.equal(control.armed, 1000);
  control.at = 1000;
  control.blocked = "a1";
  assert.deepEqual(await scheduler.alarm(), { committed: 1, deferred: 1, next: 2000 });
  assert.equal(resolve("a2").inspect().turns, 1);
  assert.equal(resolve("a1").inspect().turns, 0);
  control.armed = null;
  assert.equal(await create().startup(), 2000);
  control.at = 2000;
  assert.deepEqual(await create().alarm(), { committed: 1, deferred: 1, next: 3000 });
  control.blocked = null;
  control.at = 3000;
  assert.deepEqual(await create().alarm(), { committed: 1, deferred: 0, next: 4000 });
  assert.equal(resolve("a1").inspect().turns, 0);
  control.at = 4000;
  assert.deepEqual(await create().alarm(), { committed: 2, deferred: 0, next: 5000 });
  assert.equal(resolve("a1").inspect().turns, 1);
  assert.equal(pool.report().backends[0].used.fuel, 6);
  await create().change("a1", "control", "revoke", 1);
  assert.equal(control.armed, null);
});

test("a bounded batch yields to control work and resumes overdue shards without duplicating the first", async t => {
  const { control, resolve, create } = controlled(t, 1);
  const scheduler = create();
  for (const id of ["a1", "a2"]) await scheduler.change(id, "install", tag(1), null);
  control.at = 1000;
  assert.deepEqual(await scheduler.alarm(), { committed: 1, deferred: 0, next: 1025 });
  control.at = 1025;
  assert.deepEqual(await scheduler.alarm(), { committed: 1, deferred: 0, next: 2000 });
  assert.deepEqual(["a1", "a2"].map(id => resolve(id).inspect().turns), [1, 1]);
});
