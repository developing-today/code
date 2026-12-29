// Private Fleet measurements for our signed first-party fixtures only.
import assert from "node:assert/strict";
import { distribution } from "../player/run-metering.mjs";
import { sha } from "./release-fixture.mjs";

const caches = ["cold", "warm"];
const duration = n => Number.isFinite(n) && n >= 0;

// Fresh openings of one signed binding. Reset only the fixture's boot store.
export async function paired(f, id, steps) {
  const { binding, manifest: target, version } = f.first;
  const { plan, bundle } = f.pack;
  const build = sha(f.wasm.bytes);
  const rows = [];
  f.store.clear();
  for (const cache of caches) {
    const cold = cache === "cold";
    const report = Promise.withResolvers();
    const release = await f.open({ version, pin: { binding, target } }, {
      openBoot: f.host.names.openBoot, observeReleaseSession: report.resolve,
    });
    let timer;
    try {
      assert.equal(release.binding, binding);
      assert.equal(release.manifest, target);
      assert.equal(release.version, version);
      assert.equal(release.name, "apps/" + id);
      assert.equal(release.app, f.app);
      assert.equal(release.buildSha256, build);
      const { summary } = await release.checkDemo(f.demo.id);
      assert.ok(summary.started && summary.restored && summary.replayed);
      assert.equal(summary.demo, f.demo.id);
      assert.equal(summary.buildSha256, build);
      assert.equal(summary.steps, steps);
      timer = setTimeout(() => report.reject(Error("missing release session")), 10000);
      const row = await report.promise;
      assert.equal(row.schema, "id.roc.release-session/v1");
      assert.equal(row.cache, cache);
      assert.equal(row.appId, release.app);
      assert.equal(row.buildSha256, build);
      assert.equal(row.variantHash, plan.variant.variantHash);
      assert.equal(row.sizes.appId, release.app);
      assert.equal(row.sizes.buildSha256, build);
      assert.equal(row.sizes.compiledBytes, f.wasm.bytes.length);
      assert.ok(Number.isSafeInteger(row.sizes.gzipBytes) && row.sizes.gzipBytes > 0);
      assert.equal(row.transfer.requests, Number(cold));
      assert.equal(row.transfer.transferredBytes, cold ? bundle.bytes.length : 0);
      assert.equal(row.transfer.bootPackReads, row.transfer.requests);
      assert.equal(row.transfer.bootPackBytes, row.transfer.transferredBytes);
      assert.equal(row.transfer.cacheHits, cold ? 0 : plan.rows.length);
      assert.equal(row.transfer.cacheBytes, cold ? 0 : plan.rows.reduce((n, item) => n + item.file.size, 0));
      for (const key of ["fetchMs", "packVerificationMs"])
        if (cold) assert.ok(duration(row.startup[key]), key);
        else assert.equal(row.startup[key], null, key);
      for (const key of ["bootMs", "workerVerificationMs", "instantiateMs", "initMs", "firstViewMs"])
        assert.ok(duration(row.startup[key]), key);
      assert.equal(row.demo.steps, steps);
      assert.equal(row.demo.graphPulls, 0);
      assert.equal(row.demo.graphBytes, 0);
      assert.deepEqual(row.demo.passes.map(p => p.pass), ["run", "reload", "replay"]);
      for (const pass of row.demo.passes) {
        assert.ok(duration(pass.elapsedMs), pass.pass);
        assert.equal(pass.graphPulls, 0);
        assert.equal(pass.graphBytes, 0);
      }
      rows.push({ ...row, id, demoId: f.demo.id });
    } finally {
      clearTimeout(timer);
      release.disconnect();
    }
  }
  return rows;
}

// Validate the full selection before reporting either distribution. An
// extra cold sample cannot stand in for another app's missing warm one.
export function profile(rows, cache, ids) {
  assert.ok(caches.includes(cache));
  const selected = new Map(ids.map(id => [id, new Map()]));
  assert.equal(selected.size, ids.length, "duplicate selected demo");
  for (const row of rows) {
    const pair = selected.get(row.id);
    assert.ok(pair && caches.includes(row.cache), "unexpected demo sample");
    assert.ok(!pair.has(row.cache), "duplicate demo sample");
    pair.set(row.cache, row);
  }
  const sample = [];
  for (const [id, pair] of selected) {
    assert.equal(pair.size, 2, "missing demo sample for " + id);
    for (const key of ["appId", "buildSha256", "variantHash", "demoId"])
      assert.equal(pair.get("cold")[key], pair.get("warm")[key], "mismatched " + key);
    sample.push(pair.get(cache));
  }
  const ranks = value => distribution(sample.map(value).filter(Number.isFinite));
  return { cache, builds: sample.length,
    requests: ranks(s => s.transfer.requests),
    bootBytes: ranks(s => s.transfer.transferredBytes),
    cacheHits: ranks(s => s.transfer.cacheHits),
    cacheBytes: ranks(s => s.transfer.cacheBytes),
    moduleBytes: ranks(s => s.sizes.compiledBytes),
    gzipBytes: ranks(s => s.sizes.gzipBytes),
    bootMs: ranks(s => s.startup.bootMs),
    fetchMs: ranks(s => s.startup.fetchMs),
    packVerificationMs: ranks(s => s.startup.packVerificationMs),
    workerVerificationMs: ranks(s => s.startup.workerVerificationMs),
    instantiateMs: ranks(s => s.startup.instantiateMs),
    initMs: ranks(s => s.startup.initMs),
    firstViewMs: ranks(s => s.startup.firstViewMs),
    demoMs: ranks(s => s.demo.passes[0].elapsedMs),
    reloadMs: ranks(s => s.demo.passes[1].elapsedMs),
    replayMs: ranks(s => s.demo.passes[2].elapsedMs) };
}

export function reportProfiles(t, rows, ids) {
  for (const cache of caches) t.diagnostic(JSON.stringify(profile(rows, cache, ids)));
}
