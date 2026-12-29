// Oracles are direct sums over all written rows and exact nearest ranks.
// The fixture recreates the meter against workerd SQLite on every call.
import assert from "node:assert/strict";
import test from "node:test";
import { sqliteMeter } from "./run-meter-fixture.mjs";

const tags = { appId: "owned", buildSha256: "a".repeat(64), variantHash: "b".repeat(64),
  cache: "cold", source: "reviewed" };
const bundle = "c".repeat(64);
const read = ["aggregate", "assigned", "visible"];
const options = { retentionMs: 3000, capacity: 128 };
const write = { options, roles: ["write", "assigned", "visible"] };
const view = { options, roles: read };

test("overview uses the whole private window and weights ratios by actual byte and probe counts", async t => {
  const call = await sqliteMeter(t, tags);
  assert.deepEqual(await call("append", [{ latencyMs: 600 }], { ...write, at: 3000 }), [true]);
  const rows = Array.from({ length: 100 }, (_, i) => ({ latencyMs: 100 - i, bandwidth: i / 2,
    bundle, edgeHit: i % 4 === 0, private: "private-name" }));
  const decision = { policy: "d".repeat(64), estimatedBytes: 99, actualBytes: 200, strategy: "reusable",
    inputs: { sizes: [200], ratios: [1], bandwidth: 1, latencyMs: 5555, parallel: 1, load: 1, overheadMs: 0 } };
  rows[1] = { ...rows[1], decision, load: 0, assemblyMs: 4, assembledBytes: 42,
    probes: 1, falseHits: 1, objectBytes: 100, diffBytes: 2, reusableBytes: 200, wasteBytes: 40,
    compression: [{ type: "wasm", codec: "brotli", original: 100, packed: 60 }] };
  rows[2] = { ...rows[2], decision, load: 0.5, assemblyMs: 3, assembledBytes: 64,
    probes: 9, falseHits: 0, objectBytes: 300, diffBytes: 198, reusableBytes: 100, wasteBytes: 20,
    compression: [{ type: "wasm", codec: "brotli", original: 900, packed: 90 },
      { type: "text", codec: "raw", original: 0, packed: 0 }] };
  assert.deepEqual(await call("append", rows, write), Array(100).fill(true));
  const summary = await call("summary", [1000], view);
  assert.deepEqual([summary.tags, summary.since, summary.through], [tags, 3000, 4000]);
  assert.deepEqual(summary.metrics.latencyMs, { n: 100, p50: 50, p90: 90, p99: 99 });
  assert.deepEqual(summary.metrics.bandwidth, { n: 100, p50: 24.5, p90: 44.5, p99: 49 });
  assert.deepEqual(summary.metrics.load, { n: 2, p50: 0, p90: null, p99: null });
  assert.equal(summary.metrics.diffBytes.p50, 2);
  assert.equal(summary.metrics.assemblyMs.p50, 3);
  assert.equal(summary.metrics.assembledBytes.p50, 42);
  assert.equal(summary.rates.edge.ratio, 0.25);
  assert.equal(summary.rates.waste.ratio, 0.2);
  assert.equal(summary.rates.bloom.ratio, 0.1);
  assert.equal(summary.rates.diff.ratio, 0.5);
  assert.deepEqual(summary.compression[0], { type: "wasm", codec: "brotli", n: 2, numerator: 150,
    denominator: 1000, ratio: 0.15, overflow: false });
  assert.equal(summary.compression[1].ratio, null);
  assert.doesNotMatch(JSON.stringify(summary), /private-name|decision|inputs|5555|c{64}|d{64}/);
  const hidden = await call("summary", [1000], { options, roles: ["assigned", "aggregate"] });
  assert.equal(hidden.rates.edge.n, 0);
  assert.equal(hidden.rates.edge.ratio, null);
  assert.equal(hidden.metrics.latencyMs.n, 100);
  const later = await call("summary", [1000], { ...view, at: 5000 });
  assert.equal(later.metrics.latencyMs.n, 0);
  assert.deepEqual(later.compression, []);
});

test("overview checks scope and access at both ends and distinguishes dropped, overwritten and overflow", async t => {
  const call = await sqliteMeter(t, tags);
  const big = { probes: Number.MAX_SAFE_INTEGER, falseHits: 1 };
  const limited = { ...options, capacity: 2 };
  assert.deepEqual(await call("append", [{ latencyMs: 3 }, big, big, { bandwidth: -1 }],
    { ...write, options: limited }), [true, true, true, false]);
  for (const roles of [["assigned"], ["aggregate"], [...read, "withdraw"], [...read, "reassigned"]])
    assert.equal(await call("summary", [500], { options: limited, roles }), "refused");
  const permission = { ...view, options: limited };
  assert.equal(await call("summary", [500], { ...permission, scope: "e".repeat(64) }), "refused");
  for (const window of [0, 0.5, -1, 3001, null])
    assert.equal(await call("summary", [window], permission), "refused");
  const summary = await call("summary", [500], permission);
  assert.deepEqual(summary.lifetimeLoss, { dropped: 1, overwritten: 1 });
  assert.deepEqual(summary.rates.bloom, { n: 2, overflow: true, numerator: null, denominator: null, ratio: null });
  assert.deepEqual(summary.metrics.latencyMs, { n: 0, p50: null, p90: null, p99: null });
});

test("assembly time and input size stay paired with the observed load range across report pages", async t => {
  const call = await sqliteMeter(t, tags);
  const rows = Array.from({ length: 100 }, (_, i) => ({
    load: i % 2 ? 0.9 : 1, assemblyMs: 100 - i, assembledBytes: 1000 + i,
  }));
  rows.push({ load: 0, assemblyMs: 0, assembledBytes: 50 },
    { load: 0.099, assemblyMs: 1, assembledBytes: 10 },
    { load: 0.1, assemblyMs: 8976, assembledBytes: 9999 });
  assert.deepEqual(await call("append", rows, write), Array(rows.length).fill(true));
  const summary = await call("summary", [1000], view);
  assert.deepEqual(summary.assemblyByLoad, [
    { band: 0, assemblyMs: { n: 2, p50: 0, p90: null, p99: null },
      assembledBytes: { n: 2, p50: 10, p90: null, p99: null } },
    { band: 1, assemblyMs: { n: 1, p50: null, p90: null, p99: null },
      assembledBytes: { n: 1, p50: null, p90: null, p99: null } },
    { band: 9, assemblyMs: { n: 100, p50: 50, p90: 90, p99: 99 },
      assembledBytes: { n: 100, p50: 1049, p90: 1089, p99: 1098 } },
  ]);
  const later = await call("summary", [1000], { ...view, at: 5000 });
  assert.deepEqual(later.assemblyByLoad, []);
});

test("an assignment is pinned by the first authorized writer and cannot change between requests", async t => {
  const call = await sqliteMeter(t, tags);
  const row = { latencyMs: 9, tags: { ...tags, appId: "guest-label" } };
  for (const role of ["withdraw", "reassigned"])
    assert.equal(await call("append", [row], { options, roles: [...write.roles, role] }), "refused");
  const different = { ...tags, appId: "new-app" };
  assert.deepEqual(await call("append", [row], { ...write, tags: different }), [true]);
  for (const change of [{ appId: "owned" }, { buildSha256: "f".repeat(64) },
    { variantHash: "e".repeat(64) }, { cache: "warm" }, { source: "other" }]) {
    const shifted = { ...different, ...change };
    assert.deepEqual(await call("append", [row], { ...write, tags: shifted }), [false]);
    assert.equal(await call("summary", [1000], { ...view, tags: shifted }), "refused");
  }
  assert.deepEqual(await call("append", [row], { options, roles: ["write"] }), [false]);
  const report = await call("summary", [1000], { ...view, tags: different });
  assert.deepEqual(report.tags, different);
  assert.deepEqual(report.lifetimeLoss, { dropped: 0, overwritten: 0 });
  assert.equal(report.metrics.latencyMs.n, 1);
});

test("a later assignment cannot claim an untagged transfer history", async t => {
  const call = await sqliteMeter(t, tags);
  const untagged = { options, roles: ["write"] };
  assert.deepEqual(await call("append", [{ latencyMs: 1 }], untagged), [true]);
  assert.equal(await call("summary", [1000], view), "refused");
  assert.deepEqual(await call("append", [{ latencyMs: 2 }], write), [false]);
  assert.deepEqual(await call("append", [{ latencyMs: 3 }], untagged), [true]);
});
