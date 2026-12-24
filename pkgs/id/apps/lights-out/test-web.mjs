// Usage: node pkgs/id/apps/lights-out/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the lights. This test solves
// each deal from the lights alone by Gaussian elimination over GF(2), takes
// the smallest of the solving sets, checks it matches the reported par,
// plays it with pointer clicks, and checks snapshot round trips,
// illegal-move rejection, the par toggle and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/lights-out-web.wasm", import.meta.url));

const parse = rows => rows.join("").split("").map(ch => (ch === "*" ? 1 : 0));
const reach = i => {
  const r = Math.floor(i / 5), c = i % 5, out = [i];
  if (r > 0) out.push(i - 5);
  if (r < 4) out.push(i + 5);
  if (c > 0) out.push(i - 1);
  if (c < 4) out.push(i + 1);
  return out;
};

// Every press set that clears the board.
function solutions(lights) {
  const rows = Array.from({ length: 25 }, (_, j) => {
    const row = new Array(26).fill(0);
    for (let i = 0; i < 25; i++) if (reach(i).includes(j)) row[i] = 1;
    row[25] = lights[j];
    return row;
  });
  const pivots = [];
  let r = 0;
  for (let c = 0; c < 25 && r < 25; c++) {
    const p = rows.findIndex((row, k) => k >= r && row[c]);
    if (p < 0) continue;
    [rows[r], rows[p]] = [rows[p], rows[r]];
    for (let k = 0; k < 25; k++) if (k !== r && rows[k][c]) rows[k] = rows[k].map((v, t) => v ^ rows[r][t]);
    pivots.push(c);
    r += 1;
  }
  for (let k = r; k < 25; k++) assert.equal(rows[k][25], 0, "the deal must be solvable");
  const free = [...Array(25).keys()].filter(c => !pivots.includes(c));
  const out = [];
  for (let mask = 0; mask < 1 << free.length; mask++) {
    const x = new Array(25).fill(0);
    free.forEach((c, k) => (x[c] = (mask >> k) & 1));
    pivots.forEach((c, k) => {
      let v = rows[k][25];
      for (const f of free) v ^= rows[k][f] & x[f];
      x[c] = v;
    });
    out.push(x);
  }
  return out;
}

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "lights-out");
  assert.equal(initial.won, false);
  const lights = parse(initial.lights);
  assert.equal(initial.lit, lights.filter(Boolean).length);
  assert.ok(initial.lit > 0);
  const sets = solutions(lights);
  assert.equal(sets.length, 4, "5x5 Lights Out has four solving sets");
  const best = sets.reduce((a, b) => (b.filter(Boolean).length < a.filter(Boolean).length ? b : a));
  assert.equal(initial.par, best.filter(Boolean).length, `seed ${seed}: par is the smallest solving set`);

  for (const bad of ["press 0 1", "press 6 1", "press 1", "nonsense", click("secondary", 0, 0), click("primary", 5, 0)]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(game.snapshot(), before, `illegal move changed state: ${bad}`);
  }

  game.update(1, "par");
  assert.equal(game.records().show_par, true);
  assert.ok(game.view().includes(`Par ${initial.par} presses`));
  game.update(1, "par");
  assert.equal(game.records().show_par, false);

  const cells = best.flatMap((v, i) => (v ? [i] : []));
  for (const [k, i] of cells.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, click("primary", i % 5, Math.floor(i / 5)));
    const saved = game.snapshot();
    const resumed = await WebWasmApp.instantiate(bytes, 0n);
    resumed.restore(saved);
    assert.equal(resumed.snapshot(), saved);
    assert.deepEqual(resumed.records(), game.records());
    assert.equal(resumed.view(), game.view());
    assert.equal(game.records().moves, k + 1);
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: pressing the smallest solving set should clear the board`);
  assert.equal(done.lit, 0);
  assert.equal(done.moves, done.par);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, click("primary", 0, 0));
  assert.equal(game.snapshot(), after, "presses after the win are rejected");
  played += 1;
}
console.log(`Lights Out web WASM cleared ${played} seeded deals in par from the lights alone`);
