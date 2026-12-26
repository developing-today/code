// Usage: node pkgs/id/apps/sokoban/test-web.mjs after building the web target.
// Oracle: an independent breadth-first solver reads each episode from the
// browser WASM records, then the test plays its solution with pointer
// clicks, checking undo, snapshot round trips, the clear and the best score.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// The snapshot keeps the notice line so a restored world publishes the same
// records (#32066); a refused command may change only that line.
const withoutStatus = (text) => {
  const doc = JSON.parse(text);
  delete doc.notice;
  return JSON.stringify(doc);
};

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/sokoban-web.wasm", import.meta.url),
);

const STEPS = { u: [0, -1], d: [0, 1], l: [-1, 0], r: [1, 0] };

function parse(rows) {
  const walls = new Set(),
    goals = new Set(),
    boxes = [];
  let player = null;
  rows.forEach((row, y) =>
    [...row].forEach((ch, x) => {
      const k = `${x},${y}`;
      if (ch === "#") walls.add(k);
      if (".*+".includes(ch)) goals.add(k);
      if ("$*".includes(ch)) boxes.push(k);
      if ("@+".includes(ch)) player = [x, y];
    }),
  );
  return { walls, goals, boxes, player };
}

function solve(rows) {
  const { walls, goals, boxes, player } = parse(rows);
  const key = (p, b) => `${p[0]},${p[1]}|${[...b].sort().join(";")}`;
  const start = { p: player, b: new Set(boxes), path: "" };
  const seen = new Set([key(player, start.b)]);
  const queue = [start];
  for (let i = 0; i < queue.length; i++) {
    const { p, b, path } = queue[i];
    if ([...b].every((k) => goals.has(k))) return path;
    for (const [dir, [dx, dy]] of Object.entries(STEPS)) {
      const n = [p[0] + dx, p[1] + dy];
      const nk = `${n[0]},${n[1]}`;
      if (walls.has(nk)) continue;
      let nb = b;
      if (b.has(nk)) {
        const beyond = `${n[0] + dx},${n[1] + dy}`;
        if (walls.has(beyond) || b.has(beyond)) continue;
        nb = new Set(b);
        nb.delete(nk);
        nb.add(beyond);
      }
      const k = key(n, nb);
      if (!seen.has(k)) {
        seen.add(k);
        queue.push({ p: n, b: nb, path: path + dir });
      }
    }
  }
  throw new Error("episode has no solution");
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
const playerOf = (rec) => parse(rec.rows).player;

let cleared = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(
    initial,
    twin.records(),
    "same seed must give the same episode",
  );
  assert.equal(initial.episode, Number(seed) + 1);
  assert.equal(initial.won, false);
  assert.equal(initial.deadlock, false);
  assert.equal(initial.on_goals < initial.crates, true);

  for (const bad of [
    "undo",
    "restart",
    `episode ${initial.episode}`,
    "episode 0",
    "episode 99",
    "jump",
    click(0, 0),
    click(99, 99),
  ]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(
      withoutStatus(game.snapshot()),
      withoutStatus(before),
      `illegal command changed state: ${bad}`,
    );
  }

  const path = solve(initial.rows);
  // A step and its undo leave the board as it was.
  const [dir0] = path;
  const p0 = playerOf(game.records());
  game.update(1, click(p0[0] + STEPS[dir0][0], p0[1] + STEPS[dir0][1]));
  assert.equal(game.records().moves, 1);
  game.update(1, "undo");
  assert.deepEqual(game.records().rows, initial.rows);

  for (const [i, dir] of [...path].entries()) {
    assert.equal(game.records().won, false);
    const p = playerOf(game.records());
    game.update(1, click(p[0] + STEPS[dir][0], p[1] + STEPS[dir][1]));
    if (i % 8 === 0 || i === path.length - 1) {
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
  assert.equal(done.on_goals, done.crates);
  assert.equal(done.best[done.episode - 1], path.length);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, path[0]);
  assert.equal(withoutStatus(game.snapshot()), withoutStatus(after), "steps after the clear are refused");
  cleared += 1;
}
console.log(
  `Sokoban web WASM cleared all ${cleared} episodes with solver paths played as pointer clicks`,
);
