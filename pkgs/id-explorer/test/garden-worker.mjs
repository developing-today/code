// Usage: node test/garden-worker.mjs. No arguments. Disposable Miniflare
// SQLite objects only. There are no production service bindings.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { build } from "esbuild";

if (process.argv.length !== 2) throw new Error("usage: node test/garden-worker.mjs");
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const { outputFiles } = await build({
  entryPoints: ["src/public.ts"], format: "esm", bundle: true, write: false,
  external: ["cloudflare:*", "node:*"],
});
const options = {
  workers: [{
    name: "garden",
    modules: [{ type: "ESModule", path: "garden-worker.mjs", contents: outputFiles[0].text }],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
  }],
};
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);

try {
  const origin = "https://garden.test";
  async function call(suffix, data) {
    const res = await mf.dispatchFetch(origin + "/try/garden/api" + suffix, data ? {
      method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify(data),
    } : {});
    if (!res.ok) throw new Error(res.status + " " + await res.text());
    return res.json();
  }
  // Oracle: 1024 independent batches cover all 16 shards. Each changes
  // exactly 24 cells with one commit, even with 64 requests in flight.
  // Keep daily harvest scenarios in one UTC day even on a midnight CI run.
  const remaining = 86400000 - Date.now() % 86400000;
  if (remaining < 60000) await new Promise(resolve => setTimeout(resolve, remaining + 100));
  const start = performance.now();
  let last;
  for (let batch = 0; batch < 16; batch++) {
    const rows = await Promise.all(Array.from({ length: 64 }, (_, i) =>
      call("", { plot: batch * 64 + i, moves: Array.from({ length: 24 }, (_, j) => [j, 1 + (j % 4)]) })));
    assert.ok(rows.every(r => r.changed === 24 && r.guest === true));
    last = rows.at(-1);
  }
  console.log("Bloom Commons workerd", 1024, "batches,", 24576, "seeds, 64 concurrent requests,",
    Math.round(performance.now() - start), "ms");
  // Oracle: the first water and first harvest win. Every duplicate
  // returns the same authoritative cell and only one gets nectar.
  const rivals = await Promise.all(Array.from({ length: 8 }, () =>
    call("", { plot: 1023, moves: [[23, 5], [23, 6]], day: last.day })));
  assert.equal(rivals.reduce((n, r) => n + r.changed, 0), 2);
  assert.equal(rivals.reduce((n, r) => n + r.collected, 0), 1);
  const final = await call("?plot=1023");
  assert.deepEqual([final.cells[23], final.harvested[23], final.revision], ["8", "1", 26]);
  assert.equal((await call("?plot=1023")).revision, 26);
  const map = await call("");
  assert.deepEqual([map.planted, map.bloomed, map.nectar], [24576, 1, 1]);
  assert.deepEqual(map.plots[1023], [24, 1, 1]);
  console.log("Bloom Commons concurrent watering, daily nectar and starting region summary OK");
  // Oracle: a quiet player can poll the last accepted plot and map
  // without downloading either JSON document again. Count response
  // bodies only. This is a local workerd exercise, excluding headers.
  const samples=[];
  for(const suffix of ["?plot=1023",""]) {
    const url=origin+"/try/garden/api"+suffix;
    const res=await mf.dispatchFetch(url);
    const tag=res.headers.get("etag");
    assert.equal(res.status,200);
    assert.ok(tag);
    samples.push({url,tag,size:(await res.arrayBuffer()).byteLength});
  }
  let skipped=0;
  for(let group=0;group<16;group++) {
    await Promise.all(Array.from({length:64},async (_,i)=>{
      const {url,tag,size}=samples[i%4===3?1:0];
      const res=await mf.dispatchFetch(url,{headers:{"If-None-Match":tag}});
      assert.equal(res.status,304);
      assert.equal((await res.arrayBuffer()).byteLength,0);
      skipped+=size;
    }));
  }
  assert.equal(skipped,samples[0].size*768+samples[1].size*256);
  console.log("Bloom Commons 768 quiet plot reads and 256 map reads omitted",skipped,"JSON bytes");

  // 2,048 logical clients start together. Each sends its own batch twice.
  // Measure through dispatchFetch and JSON decoding, including local queuing.
  // This does not measure deployed capacity or concurrent browser sockets.
  const players = 2048, hotspot = 512;
  async function exercise(crowded) {
    const begin = performance.now();
    const latencies = [];
    const results = await Promise.all(Array.from({ length: players }, async (_, id) => {
      const plot = crowded ? hotspot : id % 1024;
      const cell = crowded ? 26 : 24 + Math.floor(id / 1024);
      const kind = 1 + id % 4;
      const body = JSON.stringify({ day: last.day, plot, moves: [[cell, kind], [cell, 5], [cell, 6]] });
      const headers = { origin, "content-type": "application/json",
        "cf-connecting-ip": "2001:db8:1::" + (id + 1).toString(16) };
      async function attempt() {
        const sent = performance.now();
        const res = await mf.dispatchFetch(origin + "/try/garden/api", { method: "POST", headers, body });
        if (!res.ok) throw new Error(res.status + " " + await res.text());
        const row = await res.json();
        latencies.push(performance.now() - sent);
        assert.equal(row.guest, true);
        assert.equal(row.plot, plot);
        assert.equal(row.harvested[cell], "1");
        return row;
      }
      const first = await attempt(), retry = await attempt();
      if (!crowded || first.changed) {
        assert.equal(first.cells[cell], String(kind + 4));
        assert.deepEqual([first.changed, first.collected], [3, 1]);
      } else assert.equal(first.collected, 0);
      assert.deepEqual([retry.changed, retry.collected, retry.cells[cell]], [0, 0, first.cells[cell]]);
      return { flower: first.cells[cell], collected: first.collected };
    }));
    const elapsed = Math.round(performance.now() - begin);
    assert.equal(results.reduce((n, r) => n + r.collected, 0), crowded ? 1 : players);
    const species = new Set(results.map(r => r.flower));
    assert.equal(species.size, crowded ? 1 : 4);
    latencies.sort((a, b) => a - b);
    const percentile = p => Math.round(latencies[Math.ceil(latencies.length * p) - 1]);
    console.log("Bloom Commons workerd", crowded ? "one flower" : "1,024 plots",
      { players, requests: latencies.length, elapsedMs: elapsed, p50Ms: percentile(.5), p95Ms: percentile(.95) });
    return results[0].flower;
  }
  await exercise(false);
  const winner = await exercise(true);
  // A fresh edge cache key reads the same SQLite owners without waiting
  // for the earlier map's 30-second cache lifetime.
  const fresh = "https://verify.test/try/garden/api";
  const totals = await (await mf.dispatchFetch(fresh)).json();
  assert.deepEqual([totals.planted, totals.bloomed, totals.nectar], [26625, 2050, 2050]);
  assert.equal(totals.plots.length, 1024);
  for (const [i, counts] of totals.plots.entries()) {
    const shared = Number(i === hotspot), blooms = 2 + shared + Number(i === 1023);
    assert.deepEqual(counts, [26 + shared, blooms, blooms]);
  }
  const settled = await (await mf.dispatchFetch(fresh + "?plot=" + hotspot)).json();
  assert.deepEqual([settled.cells[26], settled.harvested[26], settled.revision], [winner, "1", 33]);
  console.log("Bloom Commons 2,048 distributed harvests, one contested winner, zero replay gains");

  // Touch every owner with the same 16 local plot numbers in every region.
  // Only the starting region should retain the earlier crowd's activity.
  const regions = Array.from({ length: 16 }, (_, zone) => zone);
  const regionStart = performance.now();
  await Promise.all(regions.flatMap(zone => regions.map(async index => {
    const plot = 1008 + index, kind = 1 + zone % 4;
    const result = await call(zone ? "?zone=" + zone : "", { plot, moves: [[1023, kind], [1023, 5]] });
    assert.deepEqual([result.zone, result.plot, result.changed, result.cells[1023]],
      [zone || undefined, plot, 2, String(kind + 4)]);
  })));
  const writeMs = Math.round(performance.now() - regionStart);
  const plotTags = new Set(), mapTags = new Set();
  for (const zone of regions) {
    const path = "?plot=1023" + (zone ? "&zone=" + zone : "");
    const edge = "https://world.test/try/garden/api";
    const plotResponse = await mf.dispatchFetch(edge + path, {
      headers: { "if-none-match": [...plotTags].at(-1) || '"other"' },
    });
    assert.equal(plotResponse.status, 200);
    const tag = plotResponse.headers.get("etag");
    plotTags.add(tag);
    const plot = await plotResponse.json();
    assert.deepEqual([plot.zone, plot.cells[1023], plot.revision],
      [zone || undefined, String(5 + zone % 4), zone ? 2 : 34]);
    // A cold edge must validate against the right owner, including zone 0.
    const quiet = await mf.dispatchFetch("https://cold.test/try/garden/api" + path,
      { headers: { "if-none-match": tag } });
    assert.equal(quiet.status, 304);
    assert.equal((await quiet.arrayBuffer()).byteLength, 0);
    const mapResponse = await mf.dispatchFetch(edge + (zone ? "?zone=" + zone : ""));
    mapTags.add(mapResponse.headers.get("etag"));
    const region = await mapResponse.json();
    assert.equal(region.zone, zone || undefined);
    assert.deepEqual([region.planted, region.bloomed, region.nectar], zone ? [16, 16, 0] : [26641, 2066, 2050]);
    assert.deepEqual(region.plots[1023], zone ? [1, 1, 0] : [27, 4, 3]);
  }
  assert.equal(plotTags.size, 16);
  assert.equal(mapTags.size, 16);
  console.log("Bloom Commons workerd 16 regions, 256 concurrent writes, independent maps and validators",
    { writeMs });
} finally { await mf.dispose(); }
