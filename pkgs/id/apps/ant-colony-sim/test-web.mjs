// Run with Node after web/build.sh. An independent JavaScript model of the
// same rules is the oracle: every tick of three full runs must match.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the last outcome; the body is the app state.
const snapshotBody = (text) => text.split("\n#outcome ")[0];
const file = new URL("./web/ant-colony-sim-web.wasm", import.meta.url);
const bytes = await readFile(file);

const W = 24, H = 12, NX = 2, NY = 6, ANTS = 12, SOURCES = 3, PER = 40;
const DEP = 1000, CAP = 50000, EVAP = 40, BASE = 50, BIAS = 600, TICK_CAP = 20000;
const DIRS = [[0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1]];
function sample(state, range) {
  for (;;) {
    state.rng = (state.rng * 48271) % 2147483647;
    const raw = state.rng - 1;
    if (raw < 2147483646 - (2147483646 % range)) return raw % range;
  }
}
function init(seed) {
  const m = { rng: (seed % 2147483646) + 1, ticks: 0, stored: 0, food: [], ants: [] };
  for (let i = 0; i < SOURCES; i++) {
    const x = 12 + sample(m, 10), y = 1 + sample(m, 10);
    m.food.push([x, y, PER]);
  }
  for (let i = 0; i < ANTS; i++) m.ants.push([NX, NY, i % 8, false]);
  m.toFood = new Array(W * H).fill(0);
  m.toHome = new Array(W * H).fill(0);
  return m;
}
const cheb = (x, y) => Math.max(Math.abs(x - NX), Math.abs(y - NY));
const over = m => m.ticks >= TICK_CAP || m.stored === SOURCES * PER;
function tick(m) {
  if (over(m)) return;
  const fade = p => p - Math.floor((p * EVAP + 999) / 1000);
  m.toFood = m.toFood.map(fade);
  m.toHome = m.toHome.map(fade);
  const next = [];
  for (const [x, y, h, carrying] of m.ants) {
    const here = y * W + x;
    const trail = carrying ? m.toFood : m.toHome;
    trail[here] = Math.min(CAP, trail[here] + DEP);
    const open = [h, (h + 1) % 8, (h + 7) % 8]
      .map(d => [d, x + DIRS[d][0], y + DIRS[d][1]])
      .filter(([, cx, cy]) => cx >= 0 && cx < W && cy >= 0 && cy < H);
    if (open.length === 0) { next.push([x, y, (h + 4) % 8, carrying]); continue; }
    if (!carrying) {
      let hit = null;
      for (const [d, cx, cy] of open) {
        const source = m.food.find(f => f[0] === cx && f[1] === cy && f[2] > 0);
        if (source) { hit = [d, cx, cy, source]; break; }
      }
      if (hit) { hit[3][2]--; next.push([hit[1], hit[2], (hit[0] + 4) % 8, true]); continue; }
    }
    const weights = open.map(([, cx, cy]) => carrying
      ? m.toHome[cy * W + cx] + BASE + (cheb(cx, cy) < cheb(x, y) ? BIAS : 0)
      : m.toFood[cy * W + cx] + BASE);
    let r = sample(m, weights.reduce((a, b) => a + b, 0)), k = 0;
    while (r >= weights[k]) r -= weights[k++];
    const [d, cx, cy] = open[k];
    if (carrying && cx === NX && cy === NY) { m.stored++; next.push([cx, cy, (d + 4) % 8, false]); }
    else next.push([cx, cy, d, carrying]);
  }
  m.ants = next;
  m.ticks++;
}

const app = await WebWasmApp.instantiate(bytes, 0n);
let ticks = 0;
for (const seed of [0, 1, 42]) {
  app.reset(BigInt(seed));
  const model = init(seed);
  let restoredAt = null;
  while (!over(model)) {
    // Alternate the host tick event and the text command.
    if (model.ticks % 2 === 0) app.update(0, JSON.stringify({ v: 1, cap: "time.tick" }));
    else app.update(1, "tick");
    tick(model);
    ticks++;
    const r = app.records();
    assert.equal(r.tick, model.ticks);
    assert.equal(r.stored, model.stored, `seed ${seed} tick ${model.ticks}`);
    assert.deepEqual(r.food, model.food, `seed ${seed} tick ${model.ticks}`);
    assert.deepEqual(r.ants, model.ants, `seed ${seed} tick ${model.ticks}`);
    assert.equal(r.food_left + r.carrying + r.stored, SOURCES * PER);
    if (model.ticks === 300) {
      const snap = app.snapshot();
      assert.equal(snapshotBody(snap), `ant-colony v4 seed ${seed} season 1 tick 300 wins 0 campaign 0 attempts 0 debt 0 scents none`);
      const before = app.recordsRaw();
      app.reset(7n);
      app.restore(snap);
      assert.equal(app.recordsRaw().replace(/"outcome":"[a-z]*"/, ""), before.replace(/"outcome":"[a-z]*"/, ""));
      restoredAt = 300;
    }
  }
  assert.equal(restoredAt, 300);
  const done = app.records();
  assert.equal(done.app_result.outcome, "done");
  assert.match(app.view(), new RegExp(`All food stored after ${model.ticks} ticks`));
  assert.deepEqual(app.wants().subscribe, []);
  app.update(1, "tick");
  assert.equal(app.records().tick, model.ticks, "a finished run stays finished");
  console.log(`seed ${seed}: all food stored after ${model.ticks} ticks`);
}
console.log("Verified", ticks, "ticks against the JavaScript model, with snapshot restores");
