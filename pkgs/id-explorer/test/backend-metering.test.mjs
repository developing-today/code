import test from "node:test";
import assert from "node:assert/strict";
import { counterService } from "../src/backend/counter.mjs";
import { cost, tag } from "./backend/fixture.mjs";
import { placement } from "./backend/placement.mjs";
import { request, version, worldPolicy } from "./backend/world-fixture.mjs";

const edge = { target: "a1" };
async function start(t) {
  const executor = counterService();
  const manifest = version(1, { idle: "freeze", callers: [], budget: cost(8, 65536, 2048, 800) });
  const p = await placement(t, { config: worldPolicy(), manifest, instance: "a2", executor,
    initial: executor.initial(manifest), admitted: () => manifest, metered: true });
  for (const options of [edge, {}]) {
    await p.install(options);
    await p.turn("join", {}, options);
  }
  return p;
}
const counts = result => result.views.map(({ level, n }) => [level, n]);

test("active backend views follow committed edge and operator turns, restart and same-clock readmission", async t => {
  const { control, turn, change, restart, views, spans } = await start(t);
  assert.equal((await turn("call", request(1, "12345"), edge)).status, "call");
  const response = await turn("call", request(1, "12345"));
  assert.deepEqual(Object.keys(response).sort(), ["remaining", "status", "timer", "turn"]);
  assert.equal((await turn("call", request(1, "12345"))).status, "duplicate");
  const wire = control.wire;
  assert.ok(wire > 100);
  await restart();
  const report = await views();
  assert.deepEqual(counts(report), [["app", 2], ["deployment", 2], ["instance", 1], ["instance", 1]]);
  const [all, deployed, local, remote] = report.views.map(view => view.series[0]);
  assert.deepEqual(all, deployed);
  assert.equal(all.component, "server");
  assert.equal(all.stage, "turn");
  assert.equal(all.metrics.elapsedMs.n, 2);
  assert.equal(all.totals.requests, 2);
  assert.equal(local.totals.transferredBytes, null);
  assert.equal(remote.totals.transferredBytes, wire);
  assert.equal(all.totals.transferredBytes, wire);
  const rows = (await spans()).spans;
  assert.equal(rows.length, 2);
  for (const row of rows) {
    assert.equal(row.traceId, "3".repeat(32));
    assert.equal(row.parentSpanId, "4".repeat(16));
    assert.ok(row.elapsedMs >= 0);
    for (const hidden of [tag(321), tag(41), "payload", "checkpoint", "caller", "shard", "operator"])
      assert.ok(!JSON.stringify(row).includes(hidden));
    for (const hidden of [row.traceId, row.spanId, row.deployment, row.instance, '"12345"'])
      assert.ok(!JSON.stringify(report).includes(hidden));
  }
  assert.notEqual(rows[0].instance, rows[1].instance);
  await change("pause", 1);
  assert.deepEqual(counts(await views()), [["app", 2], ["deployment", 1], ["instance", 1]]);
  await change("resume", 2);
  assert.deepEqual(counts(await views()), [["app", 2], ["deployment", 1], ["instance", 1], ["instance", 0]]);
  await turn("join");
  await turn("call", request(2));
  assert.deepEqual(counts(await views()), [["app", 3], ["deployment", 2], ["instance", 1], ["instance", 1]]);
  assert.notEqual((await spans()).spans[2].instance, rows[1].instance);
  // Revocation covers both shards of this exact backend version.
  await change("revoke", 3);
  assert.deepEqual(counts(await views()), [["app", 3]]);
  assert.equal((await spans()).spans.length, 3);
});

test("failed or revoked backend measurements preserve checkpoint, retry and capacity semantics", async t => {
  const { control, turn, send, inspect, drain, spans, views } = await start(t);
  await turn("call", request(1), edge);
  assert.equal(await views({ deny: "aggregate" }), "refused");
  assert.equal(await views({ deny: "meter" }), "refused");
  assert.equal(await views({ interrupt: "meter" }), "refused");
  assert.equal(await spans({ deny: "receipts" }), "refused");
  let sequence = 1;
  for (const options of [{ deny: "meter" }, { deny: "span" }, { deny: "write" }, { interrupt: "meter" },
      ...["withdraw", "version", "artifact", "variant", "slot", "offline", "dropped"].map(fault => ({ fault }))]) {
    assert.equal((await turn("call", request(sequence), { ...options, ...edge })).status, "duplicate");
    sequence++;
    assert.equal((await turn("call", request(sequence), { ...options, ...edge })).status, "call");
  }
  assert.equal((await inspect(edge)).turns, sequence);
  assert.equal((await send("report")).backends[0].used.fuel, sequence * 3);
  assert.equal((await spans()).spans.length, 1);
  control.drop = "after";
  assert.equal(await turn("call", request(1)), "refused");
  assert.equal((await send("reservation", "a2")).pending, true);
  assert.equal((await spans()).spans.length, 1);
  delete control.drop;
  assert.equal(await drain(), true);
  assert.equal((await turn("call", request(1))).status, "call");
  assert.equal((await spans()).spans.length, 2);
});

test("backend roster requires the exact collector assignment and excludes pooled pressure pauses", async t => {
  const { send, turn, views, advance } = await start(t);
  advance(42);
  await turn("call", request(1), edge);
  for (const fault of ["partition", "release", "stale", "slot", "artifact", "variant"])
    assert.equal(await views({ fault }), "refused");
  await send("demand", "a1", cost(28));
  await send("demand", "a2", cost(30));
  await send("demand", "b1", cost(35));
  await send("demand", "c1", cost(10));
  const before = await send("report");
  assert.equal(before.backends[0].pause.metric, "fuel");
  assert.deepEqual(counts(await views()), [["app", 1]]);
  assert.deepEqual(await send("report"), before);
  await send("demand", "b1", cost(0, 0, 0, 0));
  assert.equal(await send("recover", "a1", before.backends[0].pause.generation), true);
  assert.deepEqual(counts(await views()), [["app", 1], ["deployment", 1], ["instance", 1], ["instance", 0]]);
});
