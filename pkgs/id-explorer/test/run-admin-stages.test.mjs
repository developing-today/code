import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { newRunSpan } from "../player/run-trace.mjs";
import { adminStages, stageContributor } from "../src/run-admin-stages.mjs";
import { sqliteMeter } from "./run-meter-fixture.mjs";

const sha = value => createHash("sha256").update(String(value)).digest("hex");
const tags = { appId: "checklist", buildSha256: sha("build"), variantHash: sha("variant"),
  source: "private-budget", cache: "cold" };
const scopes = [sha("left"), sha("right")];
const site = { deployment: sha("deployment"), instance: sha("instance") };
const filter = { ...site, query: "pull" };
const plan = { tags, scopes, filter, windowMs: 1000 };
const approved = (role, policy, through, scope) => through === 4000 && policy.tags.appId === tags.appId &&
  policy.scopes.join() === scopes.join() && (role === "administrator" || role === "contribute" && scopes.includes(scope));
const unavailable = { message: "Stage aggregate unavailable" };

function admin(sources, extra = {}) {
  return adminStages({ tags, sources, filter, windowMs: plan.windowMs,
    allowed: approved, now: () => 4000, signal: new AbortController().signal, ...extra });
}

function sample(elapsedMs, patch = {}) {
  return { ...site, component: "peer", stage: "sync", query: "pull", elapsedMs, outcome: "complete",
    requests: 1, transferredBytes: elapsedMs * 10, at: 3999, ...patch };
}

function source(scope, spans, changes = {}) {
  const contribute = stageContributor({ scope, tags, allowed: () => true,
    snapshot: () => ({ spans, since: 2100, through: 4100, truncated: false, lifetimeLoss: { droppedSpans: 0 } }),
    ...changes });
  return { scope, contribute };
}

test("oracle: two private SQLite actors supply exact costs without granting a reader access to either actor", async t => {
  const left = await sqliteMeter(t, tags), right = await sqliteMeter(t, tags);
  const calls = [left, right], inputs = [], trace = newRunSpan();
  async function add(index, at, elapsedMs, patch = {}) {
    const { component, deployment, instance, ...row } = sample(elapsedMs, patch);
    const origin = { component, deployment, instance };
    assert.equal(await calls[index]("span", [origin, { ...row, trace: newRunSpan(trace), path: "/private/file" }],
      { at, scope: scopes[index], roles: ["write", "span"] }), true);
  }
  // Both endpoints of the window and an actor clock later than the cutoff.
  await add(0, 3000, 87);
  await add(0, 3200, 10, { cacheHits: 23 });
  await add(0, 3500, 4);
  await add(0, 3600, 91, { deployment: sha("other-deployment") });
  await add(0, 3800, 92, { instance: sha("other-instance") });
  await add(0, 3900, 95, { query: "push" });
  await add(0, 4000, 2, { component: "server" });
  await add(0, 4001, 97);
  await add(1, 4000, 7, { outcome: "failed", transferredBytes: undefined });
  const sources = scopes.map((scope, i) => ({
    scope, async contribute(plan, through) {
      const result = await calls[i]("contribute", [plan, through], {
        scope, at: 4200 + i, roles: ["aggregate", "private-service", "contribute"], durable: true,
      });
      inputs.push(result);
      return result;
    },
  }));
  const report = await admin(sources)();
  assert.equal(inputs.length, 2);
  for (const input of inputs) {
    assert.equal(JSON.stringify(input).includes(trace.traceId), false);
    assert.doesNotMatch(JSON.stringify(input), /spanId|traceId|private\/file|parentSpan|receipts|"at":/);
  }
  assert.deepEqual([report.tags, report.since, report.through, report.series.length, report.incomplete],
    [tags, 3000, 4000, 1, false]);
  const [row] = report.series;
  assert.deepEqual([row.component, row.stage, row.failed], ["peer", "sync", 1]);
  assert.deepEqual(row.metrics.elapsedMs, { n: 3, p50: 7, p90: null, p99: null });
  assert.deepEqual(row.metrics.requests, { n: 3, p50: 1, p90: null, p99: null });
  assert.equal(row.totals.requests, 3);
  assert.equal(row.metrics.cacheHits.n, 0, "single-contributor metric stays withheld");
  assert.equal(row.totals.transferredBytes, null, "no other partition measured bytes");
  for (const secret of [...scopes, ...Object.values(site), trace.traceId, "private/file", "scope", "spans", "data"])
    assert.equal(JSON.stringify(report).includes(secret), false);

  // The authorized service pins each comparison, never the reader.
  const projections = [
    [{}, 6, 10], [{ deployment: site.deployment }, 5, 10], [site, 4, 7], [{ query: "pull" }, 5, 10],
  ];
  for (const [selection, n, median] of projections) {
    const summary = await admin(sources, { filter: selection })();
    assert.equal(summary.n, n);
    assert.equal(summary.series.length, 1, "the other member lacks the server stage");
    assert.equal(summary.series[0].metrics.elapsedMs.p50, median);
    assert.equal(summary.series[0].totals.requests, n);
    for (const secret of [...scopes, ...Object.values(site), trace.traceId])
      assert.equal(JSON.stringify(summary).includes(secret), false);
  }
  const opts = { scope: scopes[0], at: 4300 };
  for (const roles of [[], ["aggregate"], ["receipts", "aggregate"], ["private-service", "contribute"],
    ["aggregate", "private-service"], ["aggregate", "contribute"]])
    assert.equal(await left("contribute", [plan, 4000], { ...opts, roles }), "refused");
  for (const action of ["read", "spans"])
    assert.equal(await left(action, [], { ...opts, roles: ["aggregate", "private-service", "contribute"] }), "refused");
});

test("oracle: ranks come from all underlying samples across uneven populations, even with missing counters", async () => {
  for (const n of [2, 3, 9, 10, 11, 99, 100, 101, 137]) {
    const all = Array.from({ length: n }, (_, i) => sample(n - i));
    const sources = [source(scopes[0], all.slice(0, -1)), source(scopes[1], all.slice(-1))];
    const [row] = (await admin(sources)()).series;
    const expected = { n, p50: Math.ceil(n / 2), p90: n < 10 ? null : Math.ceil(n * 0.9),
      p99: n < 100 ? null : Math.ceil(n * 0.99) };
    assert.deepEqual(row.metrics.elapsedMs, expected);
    assert.equal(row.totals.transferredBytes, 5 * n * (n + 1));
  }
  const empty = [source(scopes[0], [sample(1)]), source(scopes[1], [])];
  assert.deepEqual((await admin(empty)()).series, []);
  const huge = scopes.map(scope => source(scope, [sample(1, { requests: Number.MAX_SAFE_INTEGER })]));
  assert.equal((await admin(huge)()).series[0].totals.requests, null);
});

test("oracle: an immutable policy rejects changed scope, missing cohorts and withdrawal while a call is pending", async () => {
  const sources = scopes.map(scope => source(scope, [sample(3)]));
  const malformed = [[], [sources[0]], [sources[0], sources[0]], Array(9).fill(sources[0])];
  for (const set of malformed) assert.throws(() => admin(set));
  for (const fields of [{ query: "secret" }, { instance: site.instance }, { text: "private" }])
    assert.throws(() => admin(sources, { filter: fields }));
  const allowed = (role, plan, through, scope) => role === "administrator" && approved(role, plan, through, scope);
  for (const extra of [{ allowed }, { allowed: async () => true }, { allowed: () => false },
    { signal: undefined }, { signal: AbortSignal.abort() }, { now: () => -1 }])
    await assert.rejects(admin(sources, extra), unavailable);
  const issued = { ...filter };
  const copy = [...sources];
  const read = admin(copy, { filter: issued });
  issued.query = "push";
  copy[0] = sources[1];
  assert.equal((await read()).series.length, 1);

  for (const withdraw of ["administrator", "contribute", "abort"]) {
    const controller = new AbortController();
    let active = true;
    const pending = { scope: scopes[1], async contribute(...args) {
      const result = sources[1].contribute(...args);
      await Promise.resolve();
      active = false;
      if (withdraw === "abort") controller.abort();
      return result;
    } };
    const read = admin([sources[0], pending], {
      signal: controller.signal, allowed: role => role !== withdraw || active,
    });
    await assert.rejects(read(), unavailable);
  }
  let granted = true;
  const revoked = source(scopes[0], [], { allowed: () => granted, snapshot() {
    granted = false;
    return { spans: [], since: 2000, through: 4100, lifetimeLoss: { droppedSpans: 0 } };
  } });
  await assert.rejects(admin([revoked, sources[1]]), unavailable);
});

test("oracle: stale windows, mislabeled data and failed actors never produce a partial or identifying report", async () => {
  const sources = scopes.map(scope => source(scope, [sample(2)]));
  const reply = sources[0].contribute(plan, 4000);
  const [row] = reply.data;
  for (const patch of [{ scope: scopes[1] }, { through: 4001 }, { plan: { ...plan, windowMs: 1 } },
    { plan: { ...plan, tags: { ...tags, cache: "warm" } } }, { plan: { ...plan, filter: {} } },
    { data: [row, row] }, { data: [{ ...row, stage: "private" }] }, { data: [{ ...row, failed: 2 }] },
    { data: [{ ...row, requests: [-1] }] }, { data: [{ ...row, elapsedMs: [NaN] }] },
    { data: [{ ...row, elapsedMs: Array(4097).fill(1) }] }]) {
    const bad = { scope: scopes[0], contribute: () => ({ ...reply, ...patch }) };
    await assert.rejects(admin([bad, sources[1]]), unavailable);
  }
  assert.throws(() => sources[0].contribute(plan, 3000));
  assert.throws(() => sources[0].contribute(plan, 4101));
  const ticks = [4000, 5001];
  await assert.rejects(admin(sources, { now: () => ticks.shift() }), unavailable);
  const missing = { scope: scopes[0], contribute() { throw Error("/private/outage"); } };
  await assert.rejects(admin([missing, sources[1]]), unavailable);
  const loss = { scope: scopes[0], contribute: () => ({ ...reply, incomplete: true }) };
  assert.equal((await admin([loss, sources[1]])()).incomplete, true);
});

test("oracle: withdrawal settles even if a selected actor never responds", async () => {
  const control = new AbortController();
  const blocked = { scope: scopes[0], contribute() {
    control.abort();
    return new Promise(() => {});
  } };
  await assert.rejects(admin([blocked, source(scopes[1], [sample(1)])], { signal: control.signal })(), unavailable);
});
