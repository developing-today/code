import assert from "node:assert/strict";
import test from "node:test";
import { signOverridePolicy } from "../src/namespace-override-policy.mjs";
import { fixture, proof, submit } from "./takedown-fixture.mjs";

const denied = { refused: true };
const branch = "newest-within-branch", newest = "float-to-newest";
const defaults = { stable: branch, pre1: branch, nonSemVer: newest, tie: "ascii" };
const overview = user => ({ op: "overview", owner: user.actor });

async function change(user, row, field, value, extra = {}) {
  const signed = await submit(user, { id: row.id, kind: row.kind, expected: row.expected,
    field, value, reason: "Review publication", ...extra }, { operation: "curate-release" });
  return { owner: user.actor, op: "curate", signed };
}
async function policy(user, previous = null, settings = defaults, context = "play") {
  return { owner: user.actor, op: "policy", signed: await signOverridePolicy(user.keys.privateKey,
    { admin: user.actor.slice(2), context, previous, settings, reason: "Review version strategy" }) };
}

test("workerd: two direct account origins share signed catalog edits and enforce independent roles", async t => {
  // Oracle: a release is featured only after a successful signed change.
  // Stale, wrong-owner, cross-origin and withdrawn commands leave one audit row.
  const { a, operator, login, client, send, accountRequest, restart } = await fixture(t, { sharedReview: true });
  const site = "https://pm.test";
  const reviewer = await login(operator.keys, site);
  assert.equal(reviewer.actor, operator.actor);
  assert.notEqual(reviewer.cookie, operator.cookie);
  const id = client(operator), pm = client(reviewer, site);
  const manage = (surface, value = overview(operator)) => surface.call("administration", value);
  const app = await send(a, "admin:publish", { name: "Atlas", kind: "app" });
  const row = (await manage(pm)).releases[0];
  assert.equal(row.id, app.id);
  assert.deepEqual((await manage(id)).releases, [row]);
  const feature = await change(reviewer, row, "featured", true);
  const stale = await change(operator, row, "hidden", true);
  await assert.rejects(manage(client(a), overview(a)));
  await assert.rejects(manage(pm, { ...feature, owner: a.actor }));
  await assert.rejects(manage(id, { ...feature, admin: true }));
  const cross = await accountRequest(reviewer, site + "/private/takedowns", {
    method: "POST", headers: { origin: "https://id.test", "content-type": "application/json" },
    body: JSON.stringify({ actor: reviewer.actor, op: "administration", value: feature }),
  });
  assert.equal(cross.status, 403);
  assert.match(cross.headers.get("cache-control"), /no-store/);
  await send(operator, "admin:access", { role: "resolution" });
  await assert.rejects(manage(pm, feature));
  assert.deepEqual((await manage(id)).releases, []);
  await send(operator, "admin:access", { role: "catalog" });
  assert.ok((await manage(pm, feature)).id);
  await assert.rejects(manage(id, stale));
  await restart();
  assert.deepEqual(await manage(id), await manage(pm));
  const current = (await manage(id)).releases[0];
  assert.equal(current.featured, true);
  assert.equal(current.hidden, false);
  assert.equal((await send(a, "admin:read")).find(item => item.id === app.id).featured, true);
  assert.deepEqual(await send(operator, "admin:counts"), { curations: 1, policies: 0 });
});

test("workerd: signed curation changes actual catalog visibility and cannot lift a package hold", async t => {
  const { send, operator, a, restart } = await fixture(t);
  const manage = value => send(operator, "administration", value);
  const snapshot = () => manage(overview(operator));
  const visible = () => send(a, "admin:read");
  const app = await send(a, "admin:publish", { name: "Atlas", kind: "app" });
  await send(a, "admin:publish", { name: "Cove", kind: "cabinet", version: 2, classification: "private" });
  let { releases } = await snapshot();
  assert.deepEqual(releases.map(row => row.kind), ["app", "cabinet"]);
  assert.equal(releases[0].id, app.id);
  const feature = await change(operator, releases[0], "featured", true);
  const hide = await change(operator, releases[0], "hidden", true);
  const results = await Promise.all([manage(feature), manage(hide)]);
  assert.equal(results.filter(row => row.id).length, 1);
  assert.equal(results.filter(row => row.refused).length, 1);
  assert.deepEqual(await manage(feature), denied);
  assert.deepEqual(await manage(hide), denied);
  let current = (await snapshot()).releases[0];
  if (current.hidden) {
    assert.ok((await manage(await change(operator, current, "hidden", false))).id);
    current = (await snapshot()).releases[0];
  }
  if (!current.featured) assert.ok((await manage(await change(operator, current, "featured", true))).id);
  assert.equal((await visible()).find(row => row.id === app.id).featured, true);
  current = (await snapshot()).releases[0];
  assert.ok((await manage(await change(operator, current, "hidden", true))).id);
  assert.equal((await visible()).some(row => row.id === app.id), false);
  await restart();
  assert.equal((await visible()).some(row => row.id === app.id), false);
  assert.ok(await send(operator, "admin:suspend", app));
  current = (await snapshot()).releases[0];
  assert.equal(current.suspended, true);
  assert.ok((await manage(await change(operator, current, "hidden", false))).id);
  assert.equal((await snapshot()).releases[0].hidden, false);
  assert.equal((await visible()).some(row => row.id === app.id), false);
  const cabinet = (await snapshot()).releases[1];
  assert.ok((await manage(await change(operator, cabinet, "hidden", true))).id);
  assert.deepEqual(await visible(), []);
});

test("workerd: direct authority, current release, clearance, exact signature and commit-time role", async t => {
  const { send, operator, a } = await fixture(t);
  const manage = (request, interrupt) => send(operator, "administration", request, interrupt);
  const view = overview(operator);
  const app = { name: "Cove", kind: "cabinet", classification: "private" };
  await send(a, "admin:publish", app);
  const first = (await manage(view)).releases[0];
  for (const user of [null, a]) assert.deepEqual(await send(user, "administration", view), denied);
  assert.deepEqual(await send(a, "administration", overview(a)), denied);
  assert.deepEqual(await send(operator, "administration", view, null, "https://other.test"), denied);
  assert.deepEqual(await manage({ ...view, admin: true }), denied);
  const valid = await change(operator, first, "featured", true);
  const wrongKey = await change({ ...operator, keys: a.keys }, first, "featured", true);
  for (const bad of [wrongKey, await change(operator, first, "alias", true),
    await change(operator, first, "featured", true, { kind: "app" }),
    await change(operator, first, "hidden", true, { reason: " " }),
    await change(operator, first, "featured", 1)]) assert.deepEqual(await manage(bad), denied);
  await send(operator, "admin:access", { role: "resolution" });
  assert.deepEqual((await manage(view)).releases, []);
  assert.deepEqual(await manage(valid), denied);
  await send(operator, "admin:access", { role: "catalog", ceiling: "internal" });
  assert.deepEqual(await manage(view), { releases: [], policies: [] });
  assert.deepEqual(await manage(valid), denied);
  await send(operator, "admin:access", {});
  await send(a, "admin:publish", { ...app, version: 2 });
  assert.deepEqual(await manage(valid), denied);
  const fresh = await change(operator, (await manage(view)).releases[0], "featured", true);
  assert.deepEqual(await manage(fresh, "admin-revoke"), denied);
  assert.deepEqual(await send(operator, "admin:counts"), { curations: 0, policies: 0 });
});

test("workerd: signed float choices drive real pre-1.0 resolution and preserve other policy settings", async t => {
  const { send, a, operator, restart } = await fixture(t);
  const manage = (request, interrupt) => send(operator, "administration", request, interrupt);
  const read = async () => (await manage(overview(operator))).policies[0];
  assert.equal((await read()).settings, null);
  const first = await policy(operator);
  assert.deepEqual(await manage(await policy(operator, null, defaults, "unknown")), denied);
  assert.deepEqual(await manage(await policy({ ...operator, keys: a.keys })), denied);
  await send(operator, "admin:access", { role: "catalog" });
  assert.deepEqual(await manage(first), denied);
  await send(operator, "admin:access", {});
  assert.deepEqual(await manage(first, "admin-revoke"), denied);
  await send(operator, "admin:access", {});
  const result = await manage(first);
  assert.ok(result.id);
  assert.deepEqual(await manage(first), denied);
  assert.deepEqual(await send(a, "admin:resolve"), { binding: proof(31), version: result.id });
  const different = { ...defaults, strategies: ["ranking-led"] };
  assert.deepEqual(await manage(await policy(operator, result.id, different)), denied);
  const next = await manage(await policy(operator, result.id, { ...defaults, pre1: newest }));
  assert.ok(next.id);
  assert.deepEqual(await send(a, "admin:resolve"), { binding: proof(30), version: next.id });
  await restart();
  assert.equal((await read()).settings.pre1, newest);
  assert.deepEqual(await send(operator, "admin:counts"), { curations: 0, policies: 2 });
});

test("oracle: fixed aggregate only for a direct metrics operator with private clearance at delivery", async t => {
  const { send, operator, a, login } = await fixture(t);
  const command = { op: "stages", owner: operator.actor };
  const read = (extra = {}, interrupt) => send(operator, "administration", { ...command, ...extra }, interrupt);
  const access = (role, ceiling = "private") => send(operator, "admin:access", { role, ceiling });
  for (const role of ["none", "catalog", "runtime", "resolution", "accounts", "network", "recordings"]) {
    await access(role);
    assert.deepEqual(await read(), denied);
  }
  await access("metrics", "internal");
  assert.deepEqual(await read(), denied);
  await access("metrics");
  assert.deepEqual(await send(null, "administration", command), denied);
  assert.deepEqual(await send(a, "administration", { ...command, owner: a.actor }), denied);
  assert.deepEqual(await send(operator, "administration", command, null, "https://other.test"), denied);
  assert.deepEqual(await read({ owner: a.actor }), denied);
  for (const key of ["filter", "scopes", "windowMs", "deployment", "query", "through", "tags", "signed"])
    assert.deepEqual(await read({ [key]: null }), denied);
  assert.deepEqual(await send(operator, "administration", overview(operator)), denied);
  const report = await read();
  assert.deepEqual(report.selection, { site: "instance", query: "pull" });
  assert.deepEqual([report.tags.appId, report.n, report.through - report.since, report.incomplete],
    ["checklist", 3, 1000, true]);
  assert.deepEqual(report.series[0].metrics.elapsedMs, { n: 3, p50: 5, p90: null, p99: null });
  const pin = n => n.toString(16).padStart(64, "0");
  assert.deepEqual([report.tags.buildSha256, report.tags.variantHash], [pin(211), pin(212)]);
  for (const secret of [operator.actor, a.actor, pin(213), pin(214), pin(215), pin(216),
    "scopes", "spans", "traceId", "push"]) assert.equal(JSON.stringify(report).includes(secret), false);
  assert.deepEqual(await read({}, "metrics-withdraw"), denied);
  assert.deepEqual(await read({}, "metrics-revoke"), denied);
  assert.deepEqual(await read(), denied);
  await access("metrics");
  for (const interruption of ["metrics-expire", "metrics-sign-out"]) {
    const device = await login(operator.keys);
    const current = interrupt => send(device, "administration", command, interrupt);
    assert.deepEqual(await current(), report);
    assert.deepEqual(await current(interruption), denied);
    assert.deepEqual(await current(), denied);
  }
});
