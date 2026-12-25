import assert from "node:assert/strict";
import { test } from "node:test";
import { gardenResponse, gardenShard, tendPlot } from "../src/garden.mjs";
import { catalogDb } from "./catalog-db.mjs";

const origin = "https://garden.test", url = origin + "/try/garden/api";
const today = () => new Date().toISOString().slice(0, 10);
const blank = "0".repeat(1024);
function setup(t, cache = null) {
  const shards = new Map(), requests = [];
  t.after(() => { for (const db of shards.values()) db.close(); });
  const store = {
    idFromName: name => name,
    get(name) {
      if (!shards.has(name)) shards.set(name, catalogDb());
      return { fetch(request) {
        requests.push([name, request]);
        return gardenShard(request, shards.get(name), {
          actor: req => req.headers.get("cookie") === "__Host-launchpad=" + "a".repeat(64)
            ? { id: "u-" + "1".repeat(64) } : { guest: true },
        });
      } };
    },
  };
  const get = (suffix = "", headers = {}) =>
    gardenResponse(new Request(url + suffix, { headers }), store, cache);
  const post = (data, extra = {}, suffix = "") => {
    const body = JSON.stringify(data);
    return gardenResponse(new Request(url + suffix, {
      method: "POST", body,
      headers: { origin, "content-type": "application/json", "content-length": String(Buffer.byteLength(body)), ...extra },
    }), store, cache);
  };
  return { shards, requests, get, post };
}

test("oracle: 4,096 deterministic brush strokes match a set model and retries add nothing", () => {
  const species = new Map(), flowers = new Set(), picked = new Set();
  let state = { plot: 0, revision: 0, day: today(), cells: blank, harvested: blank,
    planted: 0, bloomed: 0, nectar: 0 };
  let rng = 359;
  function draw(n) {
    rng = (Math.imul(1664525, rng) + 1013904223) >>> 0;
    return Math.floor(rng * n / 4294967296);
  }
  for (let k = 0; k < 4096; k++) {
    const actions = [];
    for (let j = 0; j < 12; j++) {
      const i = j * 85 + draw(85), kind = draw(6) + 1;
      actions.push([i, kind]);
      if (kind <= 4 && !species.has(i)) species.set(i, kind);
      if (kind === 5 && species.has(i)) flowers.add(i);
      if (kind === 6 && flowers.has(i)) picked.add(i);
    }
    const next = tendPlot(state, actions);
    assert.deepEqual([next.planted, next.bloomed, next.nectar], [species.size, flowers.size, picked.size]);
    for (const [i] of actions) {
      assert.equal(+next.cells[i], (species.get(i) ?? 0) + (flowers.has(i) ? 4 : 0));
      assert.equal(+next.harvested[i], Number(picked.has(i)));
    }
    assert.equal(next.changed, next.revision - state.revision);
    assert.deepEqual(tendPlot(next, actions), { ...next, changed: 0, collected: 0 });
    state = next;
  }
});

test("oracle: two users racing for a flower yield one breed, bloom and harvest per UTC day", async t => {
  const { get, post, shards, requests } = setup(t);
  const start = await (await get("?plot=1023")).json();
  assert.deepEqual([start.cells, start.harvested, start.revision], [blank, blank, 0]);
  const plant = kind => post({ plot: 1023, moves: [[1023, kind], [1023, 5], [1023, 6]], day: start.day });
  const pair = await Promise.all([plant(1), plant(4)]);
  const records = await Promise.all(pair.map(r => r.json()));
  const garden = await (await get("?plot=1023")).json();
  assert.deepEqual(records.map(r => r.changed).sort(), [0, 3]);
  assert.ok(["5", "8"].includes(garden.cells[1023]));
  assert.deepEqual([garden.revision, garden.harvested[1023], garden.nectar], [3, "1", 1]);
  assert.ok(requests.every(([name]) => name !== "catalog"));
  const db = [...shards.values()][0];
  db.sql.exec("UPDATE garden_plots SET day='2001-01-01'");
  const tomorrow = await (await get("?plot=1023")).json();
  assert.deepEqual([tomorrow.harvested, tomorrow.bloomed, tomorrow.nectar], [blank, 1, 1]);
  const stale = await post({ plot: 1023, day: "2001-01-01", moves: [[0, 1], [1023, 6]] });
  assert.equal(stale.status, 409);
  const next = await (await plant(3)).json();
  assert.deepEqual([next.changed, next.collected, next.nectar, next.cells], [1, 1, 2, garden.cells]);
});

test("oracle: invalid commands never reach storage, including mixed batches and internal route names", async t => {
  const { get, post, requests } = setup(t);
  for (const suffix of ["?actor=1", "?summary=1", "?plot=1&plot=1", "?plot=1024", "?plot=00", "?plot=-2"]) {
    assert.equal((await get(suffix)).status, 400);
  }
  const valid = { plot: 0, moves: [[0, 1]] };
  for (const suffix of ["?zone", "?zone=0", "?zone=01", "?zone=-1", "?zone=1.0", "?zone=16",
    "?zone=1&zone=2", "?zone=8&actor=1", "?zone=2&summary=1", "?zone=15&extra=1", "?region=9"]) {
    assert.equal((await get(suffix)).status, 400, suffix);
    assert.equal((await post(valid, {}, suffix)).status, 400, suffix);
  }
  assert.equal((await get("?plot=1&zone=1&plot=2")).status, 400);
  assert.equal((await post(valid, {}, "?plot=1&zone=2")).status, 400);
  assert.equal((await post({ ...valid, zone: 1 })).status, 400);
  for (const body of [null, { ...valid, plot: 0.5 }, { ...valid, plot: 1024 }, { ...valid, player: "alice" },
    ...[[], [[0, 0]], [[0, 6]], [[55, 7]], [[1, 1], [1024, 3]], [[0, 5], [0, 4]], [[1, "4"]],
      [[4, 3, 2]], Array(25).fill([1, 1])].map(moves => ({ plot: 0, moves }))]) {
    assert.equal((await post(body)).status, 400, JSON.stringify(body));
  }
  assert.equal((await post(valid, { origin: "https://other.test" })).status, 403);
  assert.equal((await post(valid, { "content-type": "text/plain" })).status, 403);
  assert.equal((await post(valid, { "content-length": "1025" })).status, 413);
  assert.equal(requests.length, 0);
});

test("oracle: one signed account shares a quota across devices and public reads reveal no identity", async t => {
  const { get, post, requests } = setup(t);
  let time = Date.now();
  t.mock.method(Date, "now", () => time);
  const sign = (n, suffix = "") => post({ plot: 0, moves: [[n, 1]] },
    { cookie: "__Host-launchpad=" + "a".repeat(64), "cf-connecting-ip": "192.0.2." + n }, suffix);
  for (let n = 0; n < 90; ++n) assert.equal((await (await sign(n)).json()).guest, false);
  const limit = await sign(90);
  assert.equal(limit.status, 429);
  assert.ok(Number(limit.headers.get("retry-after")) > 0);
  const limitedKey = requests.at(-1)[1].headers.get("x-garden-rate");
  const otherRegion = await (await sign(90, "?zone=15")).json();
  assert.deepEqual([otherRegion.zone, otherRegion.guest, otherRegion.planted], [15, false, 1]);
  assert.notEqual(requests.at(-1)[1].headers.get("x-garden-rate"), limitedKey);
  assert.equal((await sign(90)).status, 429);
  const guest = await post({ plot: 0, moves: [[99, 3]] },
    { "x-garden-guest": "0", "x-garden-rate": "arbitrary" });
  assert.equal((await guest.json()).guest, true);
  time += 60000;
  assert.equal((await sign(90)).status, 200);
  assert.ok(requests.filter(([name]) => name !== "catalog").every(([, req]) => !req.headers.has("cookie")));
  const plot = await (await get("?plot=0")).json();
  assert.equal(plot.planted, 92);
  assert.equal(Object.hasOwn(plot, "guest"), false);
});

test("oracle: identical coordinates have separate owners, keys and validators in all 16 regions", async t => {
  const cache = new Map();
  const { get, post, requests } = setup(t, {
    match: req => cache.get(req.url)?.clone(),
    put: (req, res) => cache.set(req.url, res),
  });
  const tags = new Set(), owners = new Set();
  for (let zone = 0; zone < 16; zone++) {
    const suffix = zone ? "?zone=" + zone : "";
    const path = "?plot=1023" + (zone ? "&zone=" + zone : "");
    const kind = 1 + zone % 4;
    const batch = { plot: 1023, moves: [[1023, kind]] };
    const written = await (await post(batch, { "x-garden-zone": "99" }, suffix)).json();
    const [owner] = requests.at(-1);
    owners.add(owner);
    assert.equal(written.changed, 1);
    assert.equal(written.zone, zone || undefined);
    const response = await get(path, { "if-none-match": [...tags].at(-1) || '"other"' });
    assert.equal(response.status, 200);
    const tag = response.headers.get("etag");
    tags.add(tag);
    const row = await response.json();
    assert.equal(requests.at(-1)[0], owner);
    assert.equal(requests.at(-1)[1].headers.has("x-garden-known"), false);
    assert.deepEqual([row.zone, row.cells[1023], row.revision], [zone || undefined, String(kind), 1]);
    if (!zone) {
      assert.equal(owner, "garden-v1-15");
      assert.equal(tag, 'W/"plot-v1-1023-' + row.day + '-1"');
      assert.ok(cache.has(url + "?plot=1023&day=" + row.day));
    }
    const before = requests.length;
    const reordered = zone ? suffix + "&plot=1023" : path;
    assert.equal((await get(reordered, { "if-none-match": tag })).status, 304);
    assert.equal(requests.length, before);
  }
  assert.equal(owners.size, 16);
  assert.equal(tags.size, 16);
  assert.equal(cache.size, 16);
  cache.clear();
  for (const [zone, tag] of [...tags].entries()) {
    const path = "?plot=1023" + (zone ? "&zone=" + zone : "");
    assert.equal((await get(path, { "if-none-match": tag })).status, 304);
    assert.equal(requests.at(-1)[1].headers.get("x-garden-known"), tag);
    assert.equal((await (await get(path)).json()).cells[1023], String(1 + zone % 4));
  }
});

test("oracle: a complete 16,777,216-cell world uses 16 shard reads per regional map", async t => {
  const cache = new Map();
  const { get, shards, requests } = setup(t, {
    match: async req => cache.get(req.url)?.clone(),
    async put(req, res) {
      assert.equal(req.headers.has("cookie"), false);
      assert.equal(res.headers.has("set-cookie"), false);
      cache.set(req.url, res);
    },
  });
  // Populate one region at a time through SQL. Keep all edge keys and
  // check every owner name for collisions, without holding 256 open DBs.
  const owners = new Set(), tags = new Set();
  let total = 0;
  for (let zone = 0; zone < 16; zone++) {
    const path = zone ? "?zone=" + zone : "";
    const suffix = zone ? "&zone=" + zone : "";
    for (let i = 0; i < 16; i++) await get("?plot=" + i + suffix);
    assert.equal(shards.size, 16);
    for (const [n, [name, db]] of [...shards].entries()) {
      assert.ok(!owners.has(name));
      owners.add(name);
      for (let plot = n; plot < 1024; plot += 16) {
        db.sql.exec("INSERT INTO garden_plots VALUES(?,?,?,?,?,?,?)", plot, "5".repeat(1024),
          1024, 1024, 1024, today(), "1".repeat(1024));
      }
    }
    requests.length = 0;
    const response = await get(path);
    tags.add(response.headers.get("etag"));
    const map = await response.json();
    assert.equal(map.zone, zone || undefined);
    assert.deepEqual([map.planted, map.bloomed, map.nectar], [1048576, 1048576, 1048576]);
    assert.equal(map.plots.length, 1024);
    assert.ok(map.plots.every(row => row.every(n => n === 1024)));
    assert.equal(requests.length, 16);
    assert.ok(requests.every(([name]) => shards.has(name)));
    assert.ok(JSON.stringify(map).length < 24576);
    assert.deepEqual(await (await get(path, { cookie: "__Host-launchpad=signed" })).json(), map);
    assert.equal(requests.length, 16);
    assert.equal(cache.size, zone * 18 + 17);
    assert.equal((await (await get("?plot=1023" + suffix)).json()).cells, "5".repeat(1024));
    total += map.planted;
    for (const db of shards.values()) db.close();
    shards.clear();
  }
  assert.equal(total, 16777216);
  assert.equal(owners.size, 256);
  assert.equal(tags.size, 16);
});

test("oracle: unchanged reads omit both bodies, changes invalidate tags and UTC resets the harvest mask", async t => {
  const midnight = Date.parse("2026-12-13T00:00:00Z");
  t.mock.timers.enable({ apis: ["Date"], now: midnight - 1000 });
  const cache = new Map();
  const { get, post, requests } = setup(t, {
    match: req => cache.get(req.url)?.clone(),
    put(req, res) {
      assert.equal(req.headers.has("if-none-match"), false);
      assert.equal(res.status, 200);
      cache.set(req.url, res);
    },
  });
  const plot = "?plot=35", paths = [plot, ""];
  const tags = new Map();
  async function read(path) {
    const previous = tags.get(path);
    const res = await get(path, previous ? { "if-none-match": previous } : {});
    assert.equal(res.status, 200);
    assert.equal(res.headers.get("cache-control"), "no-store");
    const tag = res.headers.get("etag");
    assert.ok(tag && tag !== previous);
    tags.set(path, tag);
    return res.json();
  }
  for (const path of paths) await read(path);
  const empty = tags.get(plot);
  assert.equal((await get("?plot=36", { "if-none-match": empty })).status, 200);
  assert.equal((await get("?plot=9999", { "if-none-match": "*" })).status, 400);
  for (const path of paths) {
    const tag = tags.get(path);
    cache.clear();
    requests.length = 0;
    for (const condition of [tag, '"unrelated", ' + tag.replace(/^W\//, ""), "*"]) {
      const res = await get(path, { "if-none-match": condition });
      assert.equal(res.status, 304);
      assert.equal(res.headers.get("etag"), tag);
      assert.equal(res.headers.get("cache-control"), "no-store");
      assert.equal(res.body, null);
    }
    assert.equal(requests.length, path === plot ? 1 : 16);
    if (path === plot) {
      const [marker] = cache.values();
      assert.equal(marker.headers.get("x-garden-marker"), "1");
      assert.equal(marker.body, null);
      assert.equal(requests[0][1].headers.get("x-garden-known"), tag);
    }
    const full = await get(path);
    assert.equal(full.status, 200);
    assert.equal(full.headers.has("x-garden-marker"), false);
    if (path === plot) assert.equal((await full.json()).cells, blank);
    assert.equal(requests.length, path === plot ? 2 : 16);
    assert.equal(cache.size, 1);
  }
  await post({ plot: 35, day: today(), moves: [[7, 3], [7, 5], [7, 6]] });
  cache.clear(); // Simulate expiry of both edge entries.
  const before = await read(plot);
  assert.equal(before.harvested[7], "1");
  assert.equal((await read("")).nectar, 1);
  t.mock.timers.setTime(midnight);
  const after = await read(plot);
  assert.equal(after.revision, before.revision);
  assert.equal(after.harvested[7], "0");
  assert.equal((await read("")).nectar, 1);
});

test("oracle: an unchanged SQL plot sends zero body bytes to the edge and stale clients recover", async t => {
  const { get, post, requests, shards } = setup(t);
  const path = "?plot=35";
  await post({ plot: 35, moves: [[7, 3]] });
  const tag = (await get(path)).headers.get("etag");
  const condition = { "if-none-match": tag.replace(/^W\//, ""), "x-garden-known": "spoof", cookie: "private" };
  const quiet = await get(path, condition);
  assert.equal(quiet.status, 304);
  const [name, request] = requests.at(-1);
  assert.equal(request.headers.get("x-garden-known"), tag);
  assert.equal(request.headers.has("cookie"), false);
  const internal = await gardenShard(request, shards.get(name), {});
  assert.equal(internal.status, 304);
  assert.equal(internal.body, null);
  for (const other of [tag.replace("-35-", "-36-"), tag.replace('-1"', '-01"'), '"other"']) {
    const full = await get(path, { "if-none-match": other, "x-garden-known": tag });
    assert.equal(requests.at(-1)[1].headers.has("x-garden-known"), false);
    assert.equal((await full.json()).cells[7], "3");
  }
  await post({ plot: 35, day: today(), moves: [[7, 5], [7, 6]] });
  const changed = await get(path, condition);
  assert.equal(changed.status, 200);
  assert.notEqual(changed.headers.get("etag"), tag);
  const row = await changed.json();
  assert.deepEqual([row.cells[7], row.harvested[7], row.revision], ["7", "1", 3]);
});

test("oracle: equal world totals with different plot activity require different map validators", async t => {
  const first = setup(t), second = setup(t);
  await first.post({ plot: 0, moves: [[0, 1]] });
  await second.post({ plot: 1, moves: [[0, 1]] });
  const tag = (await first.get()).headers.get("etag");
  const res = await second.get("", { "if-none-match": tag });
  assert.equal(res.status, 200);
  assert.notEqual(res.headers.get("etag"), tag);
  assert.deepEqual((await res.json()).plots[1], [1, 0, 0]);
});
