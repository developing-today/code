import test from "node:test";
import assert from "node:assert/strict";
import { privateWorldRoster, serveWorldRoster } from "../src/backend/roster.mjs";
import { runMeterStore } from "../src/run-meter-store.mjs";
import { newRunSpan } from "../player/run-trace.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { tag } from "./backend/fixture.mjs";
import { rosterWorkers } from "./backend/roster-workers.mjs";

const tags = { appId: "garden", buildSha256: tag(41), variantHash: tag(42), source: "backend", cache: "warm" };
const scope = tag(52), id = tag(53), through = 100;
const site = { component: "server", deployment: tag(54), instance: tag(55) };
const allowed = () => true;
const world = { activeSite: () => ({ ...site, ignored: "never-leave" }) };
const receiver = options => serveWorldRoster({ scope, tags, id, worlds: [world], authenticate: allowed,
  allowed, ...options });
function reader(fetch, options) {
  return privateWorldRoster({ scope, tags, sources: [{ id, deployments: [site.deployment], binding: { fetch } }], allowed, ...options });
}

test("private roster binds a fresh reply to the assignment and snapshot, with no partial results", async () => {
  const receive = receiver();
  let original;
  const read = reader(async request => {
    const wire = await request.clone().text();
    assert.deepEqual(Object.keys(JSON.parse(wire)).sort(), ["key", "nonce", "through"]);
    for (const hidden of [scope, tags.appId, tags.variantHash, id]) assert.ok(!wire.includes(hidden));
    const response = await receive(request);
    assert.equal(response.headers.get("cache-control"), "no-store");
    original = await response.clone().text();
    assert.ok(!original.includes("never-leave"));
    return response;
  });
  assert.deepEqual(await read(scope, tags, through), [{ deployment: site.deployment, instance: site.instance }]);
  const deny = fn => assert.rejects(fn(scope, tags, through), /Private roster unavailable/);
  await deny(reader(() => Response.json(JSON.parse(original))));
  await deny(reader(() => Response.redirect("https://else.invalid", 307)));
  await deny(reader(() => Response.json({ pad: "x".repeat(4096) })));
  await deny(reader(receiver({ authenticate: () => false })));
  await deny(reader(receiver({ scope: tag(79) })));
  await deny(reader(receiver({ tags: { ...tags, cache: "cold" } })));
  await deny(reader(receiver({ id: tag(77) })));
  await deny(reader(receiver({ worlds: [world, world] })));
  await deny(reader(receiver({ worlds: [{ activeSite: () => ({ ...site, component: "browser" }) }] })));
  let checks = 0;
  await deny(reader(receiver({ allowed: () => ++checks < 2 })));
  for (const mutate of [reply => { ++reply.through; }, reply => { reply.sites = []; },
      reply => { reply.sites[0].deployment = tag(33); },
      reply => { reply.sites[0].extra = "never"; }, reply => { reply.sites[0].instance = "east"; }]) {
    await deny(reader(async request => {
      const reply = await (await receive(request)).json();
      mutate(reply);
      return Response.json(reply);
    }));
  }
  const other = tag(99);
  const sources = [{ id, deployments: [site.deployment], binding: { fetch: receive } },
    { id: other, deployments: [site.deployment], binding: { fetch: receiver({ id: other }) } }];
  await deny(privateWorldRoster({ scope, tags, sources, allowed })); // duplicate pair
  assert.throws(() => privateWorldRoster({ scope, tags, sources: [sources[0], sources[0]], allowed }));
  assert.throws(() => reader(receive, { sources: [{ ...sources[0], deployments: Array(17).fill(site.deployment) }] }));
  assert.throws(() => reader(receive, { sources: [] }));
  assert.throws(() => reader(receive, { timeoutMs: 0 }));
});

test("roster authorization, timeout and cancellation stop every pending binding", async () => {
  const pendingRequests = [];
  const never = req => {
    pendingRequests.push(req);
    return new Promise(() => {});
  };
  const controller = new AbortController();
  const read = reader(never, { signal: controller.signal,
    sources: [id, tag(88)].map(id => ({ id, deployments: [site.deployment], binding: { fetch: never } })) });
  await assert.rejects(read(tag(89), tags, through));
  await assert.rejects(read(scope, { ...tags, variantHash: tag(99) }, through));
  await assert.rejects(reader(never, { allowed: () => false })(scope, tags, through));
  assert.equal(pendingRequests.length, 0);
  const pending = read(scope, tags, through);
  controller.abort();
  await assert.rejects(pending);
  await assert.rejects(read(scope, tags, through));
  await assert.rejects(reader(never, { timeoutMs: 15 })(scope, tags, through));
  assert.equal(pendingRequests.length, 3);
  for (const request of pendingRequests) assert.equal(request.signal.aborted, true);
  let checks = 0;
  await assert.rejects(reader(receiver(), { allowed: () => ++checks < 2 })(scope, tags, through));
});

test("the collector freezes spans before private reads and rechecks aggregate permission on completion", async t => {
  const storage = catalogDb();
  t.after(() => storage.close());
  let release, granted = true, requests = 0, now = through;
  const read = reader(request => {
    ++requests;
    return new Promise(resolve => { release = () => resolve(receiver()(request)); });
  });
  const meter = runMeterStore({ storage, tags, scope, now: () => now, activeSites: read, retentionMs: 100,
    allowed: action => action !== "aggregate" || granted });
  const push = ms => meter.writer(site)({ stage: "turn", elapsedMs: ms, outcome: "complete", trace: newRunSpan() });
  assert.equal(push(3), true);
  assert.throws(() => meter.views(100, []));
  assert.equal(requests, 0);
  const first = meter.views();
  assert.equal(push(9), true);
  release();
  assert.deepEqual((await first).views.map(v => v.n), [1, 1, 1]);
  const second = meter.views();
  release();
  assert.deepEqual((await second).views[1].series[0].metrics.elapsedMs, { n: 2, p50: 3, p90: null, p99: null });
  const last = meter.views();
  granted = false;
  release();
  await assert.rejects(last);
  assert.throws(() => meter.views());
  assert.equal(requests, 3);
  granted = true;
  const expiring = meter.views();
  now += 100;
  release();
  await assert.rejects(expiring);
});

test("reverse completion preserves ordinal order and combines full-resolution active distributions", async t => {
  const storage = catalogDb();
  t.after(() => storage.close());
  const other = { ...site, instance: tag(67) }, retired = { ...site, instance: tag(68) };
  const activeSites = privateWorldRoster({ scope, tags, allowed,
    sources: [site, other].map((origin, i) => {
      const id = tag(85 + i);
      const serve = receiver({ id, worlds: [{ activeSite: () => origin }] });
      return { id, deployments: [origin.deployment], binding: { async fetch(request) {
        if (!i) await new Promise(resolve => { release = resolve; });
        const reply = await serve(request);
        if (i) release();
        return reply;
      } } };
    }),
  });
  let release;
  const meter = runMeterStore({ storage, tags, scope, now: () => through, activeSites, allowed });
  for (let i = 1; i <= 101; i++) {
    const source = i <= 90 ? site : i <= 100 ? other : retired;
    assert.equal(meter.writer(source)({ stage: "query", query: "get", trace: newRunSpan(),
      outcome: "complete", requests: 1, elapsedMs: i, transferredBytes: i }), true);
  }
  const { views } = await meter.views();
  assert.deepEqual(views.map(({ level, n }) => [level, n]),
    [["app", 101], ["deployment", 100], ["instance", 90], ["instance", 10], ["query", 101]]);
  const [all, deployed, first, second, query] = views;
  assert.deepEqual(all.series, query.series);
  assert.equal(query.query, "get");
  assert.equal(all.series[0].totals.transferredBytes, 5151);
  assert.equal(deployed.series[0].totals.transferredBytes, 5050);
  assert.deepEqual(deployed.series[0].metrics.elapsedMs, { n: 100, p50: 50, p90: 90, p99: 99 });
  assert.equal(first.series[0].metrics.elapsedMs.p50, 45);
  assert.equal(second.series[0].metrics.elapsedMs.p50, 95);
  assert.equal(second.series[0].metrics.elapsedMs.p99, null);
});

test("workerd synchronizes two private backend authorities with a separate SQLite collector", async t => {
  const { call, restart } = await rosterWorkers(t);
  const counts = result => result.views.map(({ level, n }) => [level, n]);
  for (const target of [0, 1]) assert.equal(await call("install", target), true);
  assert.deepEqual(counts(await call("views")), [["app", 0], ["deployment", 0], ["instance", 0], ["instance", 0]]);
  for (const target of [0, 1, 1]) assert.equal(await call("turn", target), true);
  const report = await call("views");
  assert.deepEqual(counts(report), [["app", 3], ["deployment", 3], ["instance", 1], ["instance", 2]]);
  assert.deepEqual(report.views[0].series, report.views[1].series);
  assert.equal(report.views[1].series[0].totals.requests, 3);
  for (const hidden of [tag(61), tag(62), tag(63), "traceId", "spanId", "checkpoint", "payload", "shard"])
    assert.ok(!JSON.stringify(report).includes(hidden));
  await restart();
  assert.deepEqual(counts(await call("views")), counts(report));
  assert.equal(await call("pause", 1), true);
  assert.deepEqual(counts(await call("views")), [["app", 3], ["deployment", 1], ["instance", 1]]);
  assert.equal(await call("resume", 1), true);
  assert.deepEqual(counts(await call("views")), [["app", 3], ["deployment", 1], ["instance", 1], ["instance", 0]]);
  assert.equal(await call("turn", 1), true);
  assert.deepEqual(counts(await call("views")), [["app", 4], ["deployment", 2], ["instance", 1], ["instance", 1]]);
  for (const fault of ["missing", "changed", "stale", "withdrawn", "aggregate"])
    assert.equal(await call("views", 0, fault), "refused");
  assert.equal((await call("views")).views[1].n, 2);
});
