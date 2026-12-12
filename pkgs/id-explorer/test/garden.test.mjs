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
          actor: req => req.headers.get("cookie") === "__Host-launchpad=signed"
            ? { id: "u-" + "1".repeat(64) } : { guest: true },
        });
      } };
    },
  };
  const get = (suffix = "", headers = {}) =>
    gardenResponse(new Request(url + suffix, { headers }), store, cache);
  const post = (data, extra = {}) => {
    const body = JSON.stringify(data);
    return gardenResponse(new Request(url, {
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
  const sign = n => post({ plot: 0, moves: [[n, 1]] },
    { cookie: "__Host-launchpad=signed", "cf-connecting-ip": "192.0.2." + n });
  for (let n = 0; n < 90; ++n) assert.equal((await (await sign(n)).json()).guest, false);
  const limit = await sign(90);
  assert.equal(limit.status, 429);
  assert.ok(Number(limit.headers.get("retry-after")) > 0);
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

test("oracle: a complete million-cell world uses 16 shard reads and has bounded public cache keys", async t => {
  const cache = new Map();
  const { get, shards, requests } = setup(t, {
    match: async req => cache.get(req.url)?.clone(),
    async put(req, res) {
      assert.equal(req.headers.has("cookie"), false);
      assert.equal(res.headers.has("set-cookie"), false);
      cache.set(req.url, res);
    },
  });
  // Populate through SQL so the test covers the actual map aggregation
  // without turning the remote load check into 44,000 HTTP requests.
  for (let i = 0; i < 16; i++) await get("?plot=" + i);
  assert.equal(shards.size, 16);
  for (const [n, db] of [...shards.values()].entries()) {
    for (let plot = n; plot < 1024; plot += 16) {
      db.sql.exec("INSERT INTO garden_plots VALUES(?,?,?,?,?,?,?)", plot, "5".repeat(1024),
        1024, 1024, 1024, today(), "1".repeat(1024));
    }
  }
  requests.length = 0;
  const map = await (await get()).json();
  assert.deepEqual([map.planted, map.bloomed, map.nectar], [1048576, 1048576, 1048576]);
  assert.equal(map.plots.length, 1024);
  assert.ok(map.plots.every(row => row.every(n => n === 1024)));
  assert.equal(requests.length, 16);
  assert.ok(JSON.stringify(map).length < 24576);
  assert.deepEqual(await (await get("", { cookie: "__Host-launchpad=signed" })).json(), map);
  assert.equal(requests.length, 16);
  assert.equal(cache.size, 17);
  assert.equal((await (await get("?plot=1023")).json()).cells, "5".repeat(1024));
});
