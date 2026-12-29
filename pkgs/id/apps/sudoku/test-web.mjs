// Usage: node pkgs/id/apps/sudoku/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the givens and the player's
// entries. This test solves each deal from the givens alone with an
// independent backtracking solver, checks the solution is unique, plays it
// with clicks and digit keys, and checks snapshot round trips, illegal-move
// rejection, mistake counting and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/sudoku-web.wasm", import.meta.url));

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

// Count solutions up to `cap`, keeping the first one found.
function solve(grid, cap = 2) {
  let count = 0, first = null;
  const walk = g => {
    if (count >= cap) return;
    let best = -1, bestCands = null;
    for (let i = 0; i < 81; i++) {
      if (g[i]) continue;
      const used = new Set(PEERS[i].map(j => g[j]));
      const cands = [1, 2, 3, 4, 5, 6, 7, 8, 9].filter(d => !used.has(d));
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
const clues = { easy: 40, medium: 32, hard: 26 };

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "sudoku");
  assert.equal(initial.won, false);
  assert.ok(Object.keys(clues).includes(initial.level));
  const givens = parse(initial.givens);
  assert.deepEqual(parse(initial.cells), givens);
  const clueCount = givens.filter(Boolean).length;
  assert.ok(clueCount >= clues[initial.level], `${initial.level} deal has ${clueCount} clues`);
  if (initial.level !== "hard") assert.equal(clueCount, clues[initial.level]);
  const { count, first: answer } = solve(givens);
  assert.equal(count, 1, `seed ${seed}: the givens must have exactly one solution`);

  const given = givens.findIndex(Boolean);
  const empties = givens.flatMap((v, i) => (v ? [] : [i]));
  const spot = i => `${Math.floor(i / 9) + 1} ${(i % 9) + 1}`;
  assert.ok(game.view().includes("GOAL: fill every cell"));
  assert.ok(game.view().includes("Buttons: [select "));
  for (const bad of [`place ${spot(given)} 5`, `clear ${spot(given)}`, `place ${spot(empties[0])} 0`, "place 10 1 1", `clear ${spot(empties[0])}`, "7", "nonsense", "hint please", click("primary", 9, 0)]) {
    const before = game.records();
    game.update(1, bad);
    const after = game.records();
    assert.deepEqual(after.cells, before.cells, `illegal move changed cells: ${bad}`);
    assert.equal(after.mistakes, before.mistakes, `illegal move changed mistakes: ${bad}`);
    assert.equal(after.won, before.won, `illegal move changed win flag: ${bad}`);
    assert.ok(game.view().includes("NOTICE:"), `illegal move gave no notice: ${bad}`);
  }

  // A wrong digit that repeats in its row is a mistake and is flagged.
  const e = empties[0];
  const rowDigit = givens.slice(e - (e % 9), e - (e % 9) + 9).find(Boolean);
  game.update(1, click("primary", e % 9, Math.floor(e / 9)));
  assert.equal(game.records().selected, e);
  game.update(1, String(rowDigit));
  assert.equal(game.records().mistakes, 1);
  assert.ok(game.records().conflicts.includes(e));
  game.update(1, click("secondary", e % 9, Math.floor(e / 9)));
  game.update(1, "n3");
  assert.equal(game.records().notes[e], "3");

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
  const after = game.records();
  game.update(1, click("secondary", e % 9, Math.floor(e / 9)));
  assert.deepEqual(game.records().cells, after.cells, "moves after the win are rejected");
  assert.ok(game.view().includes("Buttons: [next] [reset] [help]"));
  played += 1;
}
console.log(`Sudoku web WASM solved and won ${played} seeded deals from the givens alone`);
