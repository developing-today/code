// Usage: node pkgs/id/apps/traffic-jam/test-web.mjs after building the web target.
// Oracle: an independent breadth-first solver reads each lot from the
// browser WASM records, checks that its par is the fewest moves that clear
// it, then plays its solution with pointer clicks (select a vehicle, click
// an empty cell in line), checking undo, snapshot round trips, the clear and
// the best score.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/traffic-jam-web.wasm", import.meta.url),
);

const SIZE = 6;

function parse(rows) {
  const seen = new Map();
  rows.forEach((row, y) =>
    [...row].forEach((ch, x) => {
      if (ch === ".") return;
      if (!seen.has(ch)) seen.set(ch, []);
      seen.get(ch).push([x, y]);
    }),
  );
  return [...seen.entries()].map(([id, cells]) => ({
    id,
    horiz: cells.length > 1 && cells[1][1] === cells[0][1],
    len: cells.length,
    x: cells[0][0],
    y: cells[0][1],
  }));
}

const covers = (c, x, y) =>
  c.horiz
    ? y === c.y && x >= c.x && x < c.x + c.len
    : x === c.x && y >= c.y && y < c.y + c.len;

function* slides(cars) {
  const occupied = (x, y) => cars.some((c) => covers(c, x, y));
  for (const [i, c] of cars.entries()) {
    for (const sign of [-1, 1]) {
      for (let n = 1; ; n++) {
        const nx = c.horiz ? c.x + sign * n : c.x;
        const ny = c.horiz ? c.y : c.y + sign * n;
        const ex = c.horiz ? (sign < 0 ? nx : nx + c.len - 1) : nx;
        const ey = c.horiz ? ny : sign < 0 ? ny : ny + c.len - 1;
        if (ex < 0 || ey < 0 || ex >= SIZE || ey >= SIZE) break;
        if (occupied(ex, ey)) break;
        const next = cars.slice();
        next[i] = { ...c, x: nx, y: ny };
        yield { car: c, x: nx, y: ny, cars: next };
      }
    }
  }
}

const keyOf = (cars) => cars.map((c) => `${c.x},${c.y}`).join(";");
const out = (cars, exitRow) =>
  cars.some(
    (c) => c.id === "X" && c.horiz && c.y === exitRow && c.x + c.len === SIZE,
  );

function solve(rows, exitRow) {
  const start = parse(rows);
  const seen = new Set([keyOf(start)]);
  const queue = [{ cars: start, path: [] }];
  for (let i = 0; i < queue.length; i++) {
    const { cars, path } = queue[i];
    if (out(cars, exitRow)) return path;
    for (const s of slides(cars)) {
      const k = keyOf(s.cars);
      if (!seen.has(k)) {
        seen.add(k);
        queue.push({ cars: s.cars, path: [...path, s] });
      }
    }
  }
  throw new Error("lot has no solution");
}

const click = (x, y) =>
  JSON.stringify({
    type: "pointer",
    event: "release",
    button: "primary",
    is_click: true,
    x,
    y,
  });

// The cell to click so that the vehicle slides to (x, y): its far end in
// the direction of travel.
function target(car, x, y) {
  if (car.horiz) return [x > car.x ? x + car.len - 1 : x, y];
  return [x, y > car.y ? y + car.len - 1 : y];
}

let cleared = 0;
const pars = [];
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(
    initial,
    twin.records(),
    "same seed must give the same lot",
  );
  assert.equal(initial.episode, Number(seed) + 1);
  assert.equal(initial.won, false);
  assert.equal(initial.selected, "");

  for (const bad of [
    "undo",
    "restart",
    `episode ${initial.episode}`,
    "episode 0",
    "episode 99",
    "jump",
    "Zl1",
    "Xl9",
    click(99, 99),
  ]) {
    const before = game.records();
    game.update(1, bad);
    const afterBad = game.records();
    assert.deepEqual(afterBad.rows, before.rows, `illegal command moved cars: ${bad}`);
    assert.equal(afterBad.moves, before.moves, `illegal command spent a move: ${bad}`);
    assert.equal(afterBad.fuel, before.fuel, `illegal command spent fuel: ${bad}`);
    assert.notEqual(afterBad.notice, "", `illegal command gave no notice: ${bad}`);
  }

  const path = solve(initial.rows, initial.exit_row);
  assert.equal(
    path.length,
    initial.par,
    `episode ${initial.episode}: par must be the fewest moves`,
  );
  pars.push(path.length);

  // A slide and its undo leave the lot as it was.
  const [first] = path;
  game.update(1, click(first.car.x, first.car.y));
  game.update(1, click(...target(first.car, first.x, first.y)));
  assert.equal(game.records().moves, 1);
  game.update(1, "undo");
  assert.deepEqual(game.records().rows, initial.rows);

  for (const [i, s] of path.entries()) {
    assert.equal(game.records().won, false);
    const live = parse(game.records().rows).find((c) => c.id === s.car.id);
    assert.deepEqual([live.x, live.y], [s.car.x, s.car.y]);
    if (game.records().selected !== s.car.id) {
      game.update(1, click(live.x, live.y));
      assert.equal(game.records().selected, s.car.id);
    }
    game.update(1, click(...target(live, s.x, s.y)));
    if (i % 5 === 0 || i === path.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(
    done.won,
    true,
    `episode ${done.episode}: the solver's path should clear it`,
  );
  assert.equal(done.moves, path.length);
  assert.equal(done.best[done.episode - 1], done.moves);
  assert.equal(done.app_result.outcome, "won");
  assert.match(game.view(), /X IS OUT/);
  const after = game.records();
  game.update(1, "Xl1");
  assert.equal(game.records().moves, after.moves, "moves after the clear are refused");
  assert.notEqual(game.records().notice, "", "refused move after clear explains itself");
  cleared += 1;
}
for (let i = 1; i < pars.length; i++) {
  assert.ok(pars[i] > pars[i - 1], "the episode bank is graded by par");
}
console.log(
  `Traffic Jam web WASM cleared all ${cleared} lots at par (${pars.join(", ")}) with solver paths played as pointer clicks`,
);
