// Usage: node pkgs/id/apps/nonogram-picross/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only clues and the player's marks.
// This test solves each deal from the clues alone with an independent line
// solver, plays the answer with pointer clicks, and checks snapshot round
// trips, illegal-move rejection and that the picture stays hidden until won.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/nonogram-picross-web.wasm", import.meta.url));

// All arrangements of runs in a line of length n consistent with known cells
// (0 unknown, 1 filled, 2 empty); returns the forced line or null.
function solveLine(clue, line) {
  const n = line.length;
  let canFill = new Array(n).fill(false);
  let canEmpty = new Array(n).fill(false);
  let any = false;
  const place = (j, pos, acc) => {
    if (j === clue.length) {
      const full = acc.concat(new Array(n - acc.length).fill(2));
      if (full.some((v, i) => (line[i] === 1 && v !== 1) || (line[i] === 2 && v === 1))) return;
      any = true;
      full.forEach((v, i) => (v === 1 ? (canFill[i] = true) : (canEmpty[i] = true)));
      return;
    }
    const len = clue[j];
    for (let s = pos; s + len <= n; s++) {
      const gap = j + 1 < clue.length ? 1 : 0;
      if (s + len + gap > n) break;
      const next = acc.concat(new Array(s - acc.length).fill(2), new Array(len).fill(1), gap ? [2] : []);
      if (next.some((v, i) => (line[i] === 1 && v !== 1) || (line[i] === 2 && v === 1))) continue;
      place(j + 1, s + len + gap, next);
    }
  };
  place(0, 0, []);
  if (!any) return null;
  return line.map((v, i) => (canFill[i] && !canEmpty[i] ? 1 : canEmpty[i] && !canFill[i] ? 2 : 0));
}

function solve(rows, cols) {
  const n = rows.length;
  const grid = new Array(n * n).fill(0);
  for (let changed = true; changed; ) {
    changed = false;
    for (let r = 0; r < n; r++) {
      const line = grid.slice(r * n, r * n + n);
      const next = solveLine(rows[r], line);
      assert.ok(next, `row ${r} contradicts its clue`);
      next.forEach((v, c) => { if (grid[r * n + c] !== v) { grid[r * n + c] = v; changed = true; } });
    }
    for (let c = 0; c < n; c++) {
      const line = Array.from({ length: n }, (_, r) => grid[r * n + c]);
      const next = solveLine(cols[c], line);
      assert.ok(next, `column ${c} contradicts its clue`);
      next.forEach((v, r) => { if (grid[r * n + c] !== v) { grid[r * n + c] = v; changed = true; } });
    }
  }
  assert.ok(grid.every(v => v !== 0), "clues must determine every cell");
  return grid;
}

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });

// Junk input is a loud ERROR message with zero game-state change, so
// state comparisons ignore only the message field of the snapshot.
const stateOf = (saved) => {
  const doc = JSON.parse(saved);
  delete doc.message;
  return JSON.stringify(doc);
};

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n, 6n, 7n, 8n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.won, false);
  assert.equal(initial.picture, "", "the picture name stays hidden before the win");
  const n = initial.size;
  assert.ok([5, 10, 15].includes(n));
  assert.equal(initial.row_clues.length, n);
  assert.equal(initial.col_clues.length, n);

  assert.ok(game.view().includes("Buttons: hint | next | reset | help |"), "verbatim state-aware Buttons row");
  assert.ok(game.view().includes("SCORE:") && game.view().includes("GRADE:"), "score and grade lines");
  for (const bad of ["fill 0 1", `fill ${n + 1} 1`, "clear 1 1", "row 1 #", "nonsense", click("primary", n, 0)]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(stateOf(game.snapshot()), stateOf(before), `illegal move changed state: ${bad}`);
    assert.ok(game.view().includes("ERROR:"), `illegal move must be a loud ERROR: ${bad}`);
  }

  const answer = solve(initial.row_clues, initial.col_clues);
  game.update(1, click("secondary", 0, 0));
  game.update(1, click("secondary", 0, 0));
  const targets = answer.flatMap((v, i) => (v === 1 ? [i] : []));
  for (const [k, i] of targets.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, click("primary", i % n, Math.floor(i / n)));
    if (k % 7 === 0 || k === targets.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: filling the solved cells should win`);
  assert.notEqual(done.picture, "");
  const after = game.snapshot();
  game.update(1, click("primary", 0, 0));
  assert.equal(stateOf(game.snapshot()), stateOf(after), "moves after the win are rejected");
  assert.ok(game.view().includes("ERROR:"), "moves after the win are a loud ERROR");
  played += 1;
}
console.log(`Nonogram Picross web WASM solved and won ${played} seeded deals from clues alone`);
