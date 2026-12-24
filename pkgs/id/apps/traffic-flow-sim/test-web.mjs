// Usage: node pkgs/id/apps/traffic-flow-sim/test-web.mjs after building the web target.
// Oracle: an independent model of the city in this file, written from the
// rules in the README, runs the same seeds and plan edits. After every tick
// the browser WASM's records must match it car for car (position, heading,
// route and wait), with the same counters, score and hash. It also checks
// that no car ever enters an intersection on red, that cars never share a
// cell, and that a snapshot restored mid-run continues identically.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/traffic-flow-sim-web.wasm", import.meta.url),
);

const N = 15,
  HORIZON = 400;
const [E, W, S, NO] = [0, 1, 2, 3];
const DX = [1, -1, 0, 0],
  DY = [0, 0, 1, -1];
const ENTRY = [
  [0, 4, E],
  [14, 10, W],
  [4, 0, S],
  [10, 14, NO],
];
const CROSS = [
  [4, 4],
  [10, 4],
  [4, 10],
  [10, 10],
];
const MEETS = [
  [0, 1],
  [3, 2],
  [0, 2],
  [3, 1],
];
const M = 2147483648n;
const lcg = (x) => ((x % M) * 1103515245n + 12345n) % M;
const roll = (seed, t, i) =>
  Number(
    lcg(lcg(lcg(BigInt(seed) % M) ^ (BigInt(t) % M)) ^ BigInt(i)) / 65536n,
  );
const demand = (seed, lane) => 8 + (roll(seed, 999999, lane) % 15);
const crossingAt = (x, y) =>
  CROSS.findIndex(([cx, cy]) => cx === x && cy === y);
const road = (x, y) => y === 4 || y === 10 || x === 4 || x === 10;
const crossDir = (d, x, y) =>
  d === E || d === W ? (x === 4 ? S : NO) : y === 4 ? E : W;

class City {
  constructor(seed) {
    this.seed = seed;
    this.tick = 0;
    this.cars = []; // [id, x, y, dir, turn, wait]
    this.nextId = 0;
    this.exited = 0;
    this.exitedWait = 0;
    this.turned = 0;
    this.plans = [0, 1, 2, 3].map(() => [8, 8, 0]);
  }
  greenNs(k, t) {
    const [ns, ew, off] = this.plans[k];
    return (t + off) % (ns + ew) < ns;
  }
  step() {
    const t = this.tick,
      occ = new Set(this.cars.map((c) => c[1] + "," + c[2])),
      out = [];
    this.redRuns = 0;
    for (const [id, x, y, d0, t0, wait] of this.cars) {
      let d = d0,
        turn = t0;
      const k = crossingAt(x, y);
      if (k >= 0 && k === turn) {
        d = crossDir(d, x, y);
        turn = 4;
      }
      const nx = x + DX[d],
        ny = y + DY[d];
      if (nx < 0 || nx >= N || ny < 0 || ny >= N) {
        occ.delete(x + "," + y);
        this.exited++;
        this.exitedWait += wait;
        continue;
      }
      const nk = crossingAt(nx, ny);
      const vertical = d === S || d === NO;
      if (
        !occ.has(nx + "," + ny) &&
        (nk < 0 || this.greenNs(nk, t) === vertical)
      ) {
        occ.delete(x + "," + y);
        occ.add(nx + "," + ny);
        out.push([id, nx, ny, d, turn, wait]);
      } else out.push([id, x, y, d, turn, wait + 1]);
    }
    ENTRY.forEach(([ex, ey, d], lane) => {
      const r = roll(this.seed, t, lane);
      if (r % 100 >= demand(this.seed, lane)) return;
      if (occ.has(ex + "," + ey)) return void this.turned++;
      const route = Math.floor(r / 100) % 3;
      out.push([
        this.nextId++,
        ex,
        ey,
        d,
        route === 0 ? 4 : MEETS[lane][route - 1],
        0,
      ]);
      occ.add(ex + "," + ey);
    });
    this.cars = out;
    this.tick = t + 1;
  }
  advance(n) {
    for (let k = 0; k < n && this.tick < HORIZON; k++) this.step();
  }
  hash() {
    const nums = [
      this.tick,
      this.nextId,
      this.exited,
      this.exitedWait,
      this.turned,
      ...this.plans.flat(),
      ...this.cars.flat(),
    ];
    return nums.reduce(
      (h, n) => Math.imul((h ^ n) >>> 0, 16777619) >>> 0,
      2166136261,
    );
  }
  score() {
    const gained = 10 * this.exited,
      lost = 5 * this.turned + Math.floor(this.exitedWait / 10);
    return Math.max(0, gained - lost);
  }
}

function same(game, city, where) {
  const rec = game.records();
  assert.equal(rec.tick, city.tick, `${where}: tick`);
  assert.deepEqual(rec.cars, city.cars, `${where}: cars`);
  assert.deepEqual(rec.plans, city.plans, `${where}: plans`);
  assert.equal(rec.through, city.exited, `${where}: through`);
  assert.equal(rec.turned_away, city.turned, `${where}: turned away`);
  assert.equal(rec.wait_total, city.exitedWait, `${where}: wait`);
  assert.equal(rec.score, city.score(), `${where}: score`);
  assert.equal(rec.hash, city.hash(), `${where}: hash`);
  assert.deepEqual(
    rec.green_ns,
    [0, 1, 2, 3].map((k) => city.greenNs(k, city.tick)),
    `${where}: signals`,
  );
  return rec;
}

const click = (button, x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button,
    is_click: true,
    x,
    y,
  });

// Seeds with their own plan edits: by text, by clicks and mid-run.
const scripts = {
  0: [],
  1: [
    [0, "plan 0 3 13 0"],
    [0, "plan 1 13 3 4"],
  ],
  2: [
    [0, click("primary", 4, 4)],
    [120, "plan 3 5 12 7"],
  ],
  3: [
    [50, click("secondary", 10, 10)],
    [50, click("secondary", 10, 10)],
  ],
  4: [[200, "plan 2 30 1 0"]],
};
let ticksChecked = 0,
  carsThrough = 0;
for (const [seedText, script] of Object.entries(scripts)) {
  const seed = Number(seedText);
  const game = await WebWasmApp.instantiate(bytes, BigInt(seed));
  const city = new City(seed);
  assert.deepEqual(
    game.records().demand,
    [0, 1, 2, 3].map((l) => demand(seed, l)),
  );
  same(game, city, `seed ${seed} start`);
  while (city.tick < HORIZON) {
    for (const [at, input] of script) {
      if (at !== city.tick) continue;
      game.update(1, input);
      if (input.startsWith("plan")) {
        const [k, ns, ew, off] = input.split(" ").slice(1).map(Number);
        city.plans[k] = [ns, ew, off];
      } else {
        const { button, x, y } = JSON.parse(input);
        const k = crossingAt(x, y);
        const [ns, ew, off] = city.plans[k];
        const ns2 = button === "primary" ? (ns % 20) + 1 : ns;
        const ew2 = button === "secondary" ? (ew % 20) + 1 : ew;
        city.plans[k] = [ns2, ew2, off % (ns2 + ew2)];
      }
      same(game, city, `seed ${seed} edit at ${at}`);
    }
    const before = new Map(city.cars.map((c) => [c[0], c]));
    const t = city.tick;
    if (t % 3 === 0) game.sendHostEvent({ cap: "time.tick" });
    else game.update(1, "tick");
    city.step();
    const rec = same(game, city, `seed ${seed} tick ${city.tick}`);
    ticksChecked++;
    // Safety: no shared cells, cars stay on the road, no red-light entries.
    const cells = new Set(rec.cars.map((c) => c[1] + "," + c[2]));
    assert.equal(cells.size, rec.cars.length, `seed ${seed}: shared cell`);
    for (const [id, x, y, d] of rec.cars) {
      assert.ok(road(x, y), `car ${id} left the road`);
      const prev = before.get(id);
      const k = crossingAt(x, y);
      if (prev && k >= 0 && crossingAt(prev[1], prev[2]) < 0)
        assert.equal(
          city.greenNs(k, t),
          d === S || d === NO,
          `seed ${seed}: car ${id} ran a red light`,
        );
    }
    assert.equal(city.nextId, city.exited + city.cars.length);
    if (city.tick === 150) {
      const saved = game.snapshot();
      const copy = await WebWasmApp.instantiate(bytes, 77n);
      copy.restore(saved);
      assert.equal(copy.snapshot(), saved);
      copy.update(1, "tick 60");
      const ahead = new City(seed);
      Object.assign(ahead, structuredClone(city));
      ahead.advance(60);
      same(copy, ahead, `seed ${seed} restored copy`);
    }
  }
  const done = game.records();
  assert.equal(done.status, "finished");
  assert.equal(done.app_result.outcome, "finished");
  assert.deepEqual(game.wants().subscribe, []);
  const finished = game.snapshot();
  for (const late of ["tick", "run", "plan 0 5 5 0", click("primary", 4, 4)])
    game.update(1, late);
  game.sendHostEvent({ cap: "time.tick" });
  assert.equal(game.snapshot(), finished, "the run is over at the horizon");
  carsThrough += city.exited;
  if (seed === 0) assert.equal(done.through, 226);
}

// Reset reruns the seed with the edited plans; the result is the same.
{
  const game = await WebWasmApp.instantiate(bytes, 1n);
  game.update(1, "plan 0 3 13 0");
  game.update(1, "plan 1 13 3 4");
  game.update(1, "run");
  const first = game.records();
  game.update(1, "reset");
  assert.equal(game.records().tick, 0);
  game.update(1, "run");
  assert.deepEqual(game.records(), first);
}

console.log(
  `Traffic Flow web WASM: ${ticksChecked} ticks over 5 seeds matched the independent model car for car (${carsThrough} cars through), with no red-light entries, plan edits by text and clicks, and snapshots`,
);
