// Usage: node pkgs/id/apps/pair-paths/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the endpoints and the
// player's paths. For each 5x5 deal this test finds a full solution with an
// independent search (every pair joined, every cell covered), plays it with
// pointer taps, and checks snapshot round trips and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/pair-paths-web.wasm", import.meta.url),
);

function neighbors(n, i) {
  const r = Math.floor(i / n),
    c = i % n,
    out = [];
  if (r > 0) out.push(i - n);
  if (r < n - 1) out.push(i + n);
  if (c > 0) out.push(i - 1);
  if (c < n - 1) out.push(i + 1);
  return out;
}

// Grow one path at a time from its first endpoint until it reaches the
// other; succeed when every pair is joined and no cell is left empty.
function solve(n, ends) {
  const N = n * n,
    colors = [...new Set(ends.filter((v) => v))].sort((a, b) => a - b),
    owner = ends.slice(),
    paths = [];
  const pairEnds = (k) => ends.flatMap((v, i) => (v === k ? [i] : []));
  const grow = (ci, path) => {
    if (ci === colors.length) return owner.every((v) => v) ? true : false;
    const k = colors[ci],
      [, goal] = pairEnds(k),
      tip = path[path.length - 1];
    for (const j of neighbors(n, tip)) {
      if (j === goal) {
        paths[ci] = [...path, j];
        const next = colors[ci + 1];
        if (grow(ci + 1, next === undefined ? [] : [pairEnds(next)[0]]))
          return true;
      } else if (!owner[j]) {
        owner[j] = k;
        if (grow(ci, [...path, j])) return true;
        owner[j] = 0;
      }
    }
    return false;
  };
  if (N === 0 || colors.length === 0) return null;
  return grow(0, [pairEnds(colors[0])[0]]) ? paths : null;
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

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n]) {
  const game = await WebWasmApp.instantiate(bytes, 0n);
  const twin = await WebWasmApp.instantiate(bytes, 0n);
  game.update(1, `new ${seed} 5`);
  twin.update(1, `new ${seed} 5`);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must give the same deal");
  assert.equal(initial.won, false);
  assert.equal(initial.size, 5);
  assert.ok(!("routes" in initial), "the records never hold the routes");
  const n = initial.size;
  const ends = initial.grid.flatMap((row) =>
    [...row].map((ch) => (ch >= "A" && ch <= "L" ? ch.charCodeAt(0) - 64 : 0)),
  );
  assert.equal(ends.filter((v) => v).length, initial.pairs * 2);

  const free = ends.findIndex((v) => v === 0);
  for (const bad of [
    "draw a 0,1",
    "draw z 1,1",
    "clear a",
    "nonsense",
    click("primary", n, 0),
    click("primary", free % n, Math.floor(free / n)),
  ]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(game.snapshot(), before, `illegal move changed state: ${bad}`);
  }

  const paths = solve(n, ends);
  assert.ok(paths, `seed ${seed}: the deal must have a full solution`);
  for (const [k, path] of paths.entries()) {
    assert.equal(game.records().won, false);
    for (const i of path) game.update(1, click("primary", i % n, Math.floor(i / n)));
    const saved = game.snapshot();
    const resumed = await WebWasmApp.instantiate(bytes, 0n);
    resumed.restore(saved);
    assert.equal(resumed.snapshot(), saved);
    assert.deepEqual(resumed.records(), game.records());
    assert.equal(resumed.view(), game.view());
    assert.equal(game.records().joined, k + 1);
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: the found solution should win`);
  assert.equal(done.filled, n * n);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, click("secondary", 0, 0));
  assert.equal(game.snapshot(), after, "moves after the win are rejected");
  played += 1;
}
console.log(
  `Pair Paths web WASM: ${played} seeded 5x5 deals were solved independently and won by taps`,
);
