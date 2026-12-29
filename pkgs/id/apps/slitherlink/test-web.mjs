// Usage: node pkgs/id/apps/slitherlink/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the clues and the player's
// edges. This test solves each deal from the clues alone with an independent
// propagation solver, plays the loop with pointer clicks, and checks snapshot
// round trips, illegal-move rejection and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/slitherlink-web.wasm", import.meta.url),
);

// Edges: horizontal (r, c) for r in 0..n, c in 0..n-1, then vertical (r, c)
// for r in 0..n-1, c in 0..n. Points are r * (n + 1) + c.
function geometry(n) {
  const H = n * (n + 1);
  const h = (r, c) => r * n + c;
  const v = (r, c) => H + r * (n + 1) + c;
  const cells = [];
  for (let r = 0; r < n; r++)
    for (let c = 0; c < n; c++)
      cells.push([h(r, c), h(r + 1, c), v(r, c), v(r, c + 1)]);
  const points = [];
  for (let r = 0; r <= n; r++)
    for (let c = 0; c <= n; c++) {
      const es = [];
      if (c > 0) es.push(h(r, c - 1));
      if (c < n) es.push(h(r, c));
      if (r > 0) es.push(v(r - 1, c));
      if (r < n) es.push(v(r, c));
      points.push(es);
    }
  const ends = [];
  for (let r = 0; r <= n; r++)
    for (let c = 0; c < n; c++)
      ends[h(r, c)] = [r * (n + 1) + c, r * (n + 1) + c + 1];
  for (let r = 0; r < n; r++)
    for (let c = 0; c <= n; c++)
      ends[v(r, c)] = [r * (n + 1) + c, (r + 1) * (n + 1) + c];
  // Lattice position of each edge for pointer clicks.
  const spot = (e) =>
    e < H
      ? { x: 2 * (e % n) + 1, y: 2 * Math.floor(e / n) }
      : {
          x: 2 * ((e - H) % (n + 1)),
          y: 2 * Math.floor((e - H) / (n + 1)) + 1,
        };
  return { cells, points, ends, spot, count: 2 * H };
}

function pathEnd(g, s, start) {
  let prev = -1,
    at = start,
    length = 0;
  for (;;) {
    const next = g.points[at].find((e) => e !== prev && s[e] === 1);
    if (next === undefined) return { at, length };
    const [a, b] = g.ends[next];
    at = a === at ? b : a;
    prev = next;
    length += 1;
    if (at === start) return { at, length };
  }
}

function solve(n, clues) {
  const g = geometry(n);
  const s = new Array(g.count).fill(0);
  const settle = (es, lo, hi) => {
    const lines = es.filter((e) => s[e] === 1).length;
    const open = es.filter((e) => s[e] === 0);
    assert.ok(lines <= hi && lines + open.length >= lo, "clues contradict");
    if (open.length && lines === hi) open.forEach((e) => (s[e] = 2));
    else if (open.length && lines + open.length === lo)
      open.forEach((e) => (s[e] = 1));
    else return false;
    return true;
  };
  for (let changed = true; changed; ) {
    changed = false;
    clues.forEach((k, i) => {
      if (k !== null && settle(g.cells[i], k, k)) changed = true;
    });
    for (const es of g.points) {
      const lines = es.filter((e) => s[e] === 1).length;
      const open = es.filter((e) => s[e] === 0);
      assert.ok(
        lines <= 2 && !(lines === 1 && open.length === 0),
        "point degree",
      );
      if (open.length && lines === 2) {
        open.forEach((e) => (s[e] = 2));
        changed = true;
      } else if (open.length === 1 && lines === 1) {
        s[open[0]] = 1;
        changed = true;
      } else if (open.length === 1 && lines === 0) {
        s[open[0]] = 2;
        changed = true;
      }
    }
    const deg = g.points.map((es) => es.filter((e) => s[e] === 1).length);
    const total = s.filter((x) => x === 1).length;
    for (let e = 0; e < g.count; e++) {
      const [a, b] = g.ends[e];
      if (s[e] === 0 && deg[a] === 1 && deg[b] === 1) {
        const end = pathEnd(g, s, a);
        if (end.at === b && end.length < total) {
          s[e] = 2;
          changed = true;
        }
      }
    }
  }
  assert.ok(
    s.every((x) => x !== 0),
    "clues must decide every edge",
  );
  const loop = s.flatMap((x, e) => (x === 1 ? [e] : []));
  assert.equal(
    pathEnd(g, s, g.ends[loop[0]][0]).length,
    loop.length,
    "one closed loop",
  );
  return { g, s, loop };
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
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n, 8n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(
    initial,
    twin.records(),
    "same seed must produce the same deal",
  );
  assert.equal(initial.won, false);
  assert.equal(initial.grade, "-");
  assert.match(game.view(), /GOAL: draw ONE closed loop/);
  assert.match(game.view(), /Buttons: \[hint\] \[check\] \[reset\]/);
  assert.ok(!("solution" in initial), "the records never hold the solution");
  const n = initial.size;
  assert.ok([5, 7, 10].includes(n));
  assert.equal(initial.clues.length, n);
  assert.equal(initial.h_edges.length, n + 1);
  assert.equal(initial.v_edges.length, n);

  for (const bad of [
    "line h 0 1",
    `line h ${n + 2} 1`,
    `line v 1 ${n + 2}`,
    "clear h 1 1",
    "line h 1",
    "nonsense",
    click("primary", 0, 0),
    click("primary", 1, 1),
    click("primary", 2 * n + 1, 0),
  ]) {
    const before = game.records();
    game.update(1, bad);
    assert.deepEqual(game.records(), before, `illegal move changed state: ${bad}`);
    assert.match(game.view(), /nothing changed/, `illegal move was silent: ${bad}`);
  }

  const clues = initial.clues.flatMap((row) =>
    [...row].map((ch) => (ch === "." ? null : Number(ch))),
  );
  const { g, s, loop } = solve(n, clues);
  const blocked = s.findIndex((x) => x === 2);
  const b = g.spot(blocked);
  game.update(1, click("secondary", b.x, b.y));
  assert.equal(game.records().moves, 1, "a secondary click crosses an edge");
  for (const [k, e] of loop.entries()) {
    assert.equal(game.records().won, false);
    const p = g.spot(e);
    game.update(1, click("primary", p.x, p.y));
    if (k % 9 === 0 || k === loop.length - 1) {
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
    `seed ${seed}: drawing the solved loop should win`,
  );
  assert.equal(done.app_result.outcome, "won");
  assert.equal(done.grade, "S", "a hint-free solve grades S");
  assert.match(game.view(), /Buttons: \[undo\] \[next\] \[reset\]/);
  const after = game.records();
  const first = g.spot(loop[0]);
  game.update(1, click("primary", first.x, first.y));
  assert.deepEqual(game.records(), after, "moves after the win are rejected");
  played += 1;
}
{
  const game = await WebWasmApp.instantiate(bytes, 0n);
  const budget = game.records().moves_left;
  for (let i = 0; i < budget; i++)
    game.update(1, i % 2 === 0 ? "line h 1 1" : "clear h 1 1");
  const lost = game.records();
  assert.equal(lost.lost, true, "spending the move budget loses");
  assert.equal(lost.grade, "F");
  assert.equal(lost.app_result.outcome, "lost");
  assert.match(game.view(), /Buttons: \[next\] \[reset\]/);
  game.update(1, "next");
  assert.equal(game.records().lost, false, "next skips the lost puzzle");
  assert.equal(game.records().size, lost.size, "the skip keeps the grid size");

  const hinted = await WebWasmApp.instantiate(bytes, 0n);
  hinted.update(1, "hint");
  hinted.update(1, "hint");
  hinted.update(1, "hint");
  assert.equal(hinted.records().hints_left, 0);
  hinted.update(1, "reset");
  assert.equal(
    hinted.records().hints_left,
    0,
    "reset must not refund hints already spent",
  );
}
console.log(
  `Slitherlink web WASM solved and won ${played} seeded deals from clues alone, and lost one on budget`,
);
