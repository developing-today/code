// Usage: node pkgs/id/apps/killer-sudoku/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the givens, the cage map and
// totals and the player's entries. This test checks the cages partition the
// grid, solves each deal from the givens and cages alone with an independent
// backtracking solver, checks the solution is unique, plays it
// with clicks and digit keys, and checks snapshot round trips, illegal-move
// rejection, mistake counting and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/killer-sudoku-web.wasm", import.meta.url));

const parse = rows => rows.join("").split("").map(ch => (ch === "." ? 0 : Number(ch)));
const peers = i => {
  const r = Math.floor(i / 9), c = i % 9, br = r - (r % 3), bc = c - (c % 3);
  const out = [];
  for (let j = 0; j < 81; j++) {
    const jr = Math.floor(j / 9), jc = j % 9;
    if (j !== i && (jr === r || jc === c || (jr - (jr % 3) === br && jc - (jc % 3) === bc))) out.push(j);
  }
  return out;
};
const PEERS = Array.from({ length: 81 }, (_, i) => peers(i));

// Count solutions up to `cap` under the cages, keeping the first one found.
function solve(grid, cageOf, sums, cap = 2) {
  const members = sums.map((_, k) => cageOf.flatMap((c, i) => (c === k ? [i] : [])));
  let count = 0, first = null;
  const fits = (g, i, d) => {
    const cage = members[cageOf[i]];
    const placed = cage.filter(j => j !== i && g[j]);
    if (placed.some(j => g[j] === d)) return false;
    const total = placed.reduce((t, j) => t + g[j], 0) + d;
    const left = sums[cageOf[i]] - total;
    const open = cage.length - placed.length - 1;
    if (open === 0) return left === 0;
    return left >= (open * (open + 1)) / 2 && left <= (open * (19 - open)) / 2;
  };
  const walk = g => {
    if (count >= cap) return;
    let best = -1, bestCands = null;
    for (let i = 0; i < 81; i++) {
      if (g[i]) continue;
      const used = new Set(PEERS[i].map(j => g[j]));
      const cands = [1, 2, 3, 4, 5, 6, 7, 8, 9].filter(d => !used.has(d) && fits(g, i, d));
      if (best < 0 || cands.length < bestCands.length) { best = i; bestCands = cands; }
      if (cands.length === 0) return;
    }
    if (best < 0) { count += 1; if (!first) first = g.slice(); return; }
    for (const d of bestCands) { g[best] = d; walk(g); g[best] = 0; }
  };
  walk(grid.slice());
  return { count, first };
}

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });
const clues = { easy: 24, medium: 12, hard: 6 };

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "killer-sudoku");
  const cageOf = initial.cage_of, sums = initial.cage_sums;
  assert.equal(cageOf.length, 81);
  assert.ok(cageOf.every(k => Number.isInteger(k) && k >= 0 && k < sums.length));
  for (const [k, total] of sums.entries()) {
    const cells = cageOf.flatMap((c, i) => (c === k ? [i] : []));
    assert.ok(cells.length >= 1 && cells.length <= 4, `cage ${k} has ${cells.length} cells`);
    assert.ok(total >= 1 && total <= 30, `cage ${k} total ${total}`);
  }
  assert.equal(initial.won, false);
  assert.ok(Object.keys(clues).includes(initial.level));
  const givens = parse(initial.givens);
  assert.deepEqual(parse(initial.cells), givens);
  const clueCount = givens.filter(Boolean).length;
  assert.ok(clueCount >= clues[initial.level], `${initial.level} deal has ${clueCount} clues`);
  if (initial.level !== "hard") assert.equal(clueCount, clues[initial.level]);
  const { count, first: answer } = solve(givens, cageOf, sums);
  assert.equal(count, 1, `seed ${seed}: the givens and cages must have exactly one solution`);

  const given = givens.findIndex(Boolean);
  const empties = givens.flatMap((v, i) => (v ? [] : [i]));
  const spot = i => `${Math.floor(i / 9) + 1} ${(i % 9) + 1}`;
  for (const bad of [`place ${spot(given)} 5`, `clear ${spot(given)}`, `place ${spot(empties[0])} 0`, "place 10 1 1", `clear ${spot(empties[0])}`, "7", "nonsense", click("primary", 9, 0)]) {
    const before = game.snapshot();
    game.update(1, bad);
    assert.equal(game.snapshot(), before, `illegal move changed state: ${bad}`);
  }

  // A wrong digit that repeats in its row is a mistake and is flagged.
  const e = empties.find(i => givens.slice(i - (i % 9), i - (i % 9) + 9).some(Boolean));
  const rowDigit = givens.slice(e - (e % 9), e - (e % 9) + 9).find(Boolean);
  game.update(1, click("primary", e % 9, Math.floor(e / 9)));
  assert.equal(game.records().selected, e);
  assert.match(game.view(), /cage \S+ total \d+ over \d cells/);
  game.update(1, String(rowDigit));
  assert.equal(game.records().mistakes, 1);
  assert.ok(game.records().conflicts.includes(e));
  game.update(1, click("secondary", e % 9, Math.floor(e / 9)));
  game.update(1, "n3");
  assert.equal(game.records().notes[e], "3");

  for (const [k, total] of sums.entries()) {
    const cells = cageOf.flatMap((c, i) => (c === k ? [i] : []));
    assert.equal(cells.reduce((t, i) => t + answer[i], 0), total, `cage ${k} adds up in the solution`);
  }
  for (const [k, i] of empties.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, click("primary", i % 9, Math.floor(i / 9)));
    game.update(1, String(answer[i]));
    if (k % 9 === 0 || k === empties.length - 1) {
      const saved = game.snapshot();
      const resumed = await WebWasmApp.instantiate(bytes, 0n);
      resumed.restore(saved);
      assert.equal(resumed.snapshot(), saved);
      assert.deepEqual(resumed.records(), game.records());
      assert.equal(resumed.view(), game.view());
    }
  }
  const done = game.records();
  assert.equal(done.won, true, `seed ${seed}: filling the solution should win`);
  assert.deepEqual(parse(done.cells), answer);
  assert.equal(done.mistakes, 1);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, click("secondary", e % 9, Math.floor(e / 9)));
  assert.equal(game.snapshot(), after, "moves after the win are rejected");
  played += 1;
}
console.log(`Killer Sudoku web WASM solved and won ${played} seeded deals from the givens and cages alone`);
