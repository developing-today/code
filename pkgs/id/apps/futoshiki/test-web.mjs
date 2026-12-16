// Usage: node pkgs/id/apps/futoshiki/test-web.mjs after building the web target.
// Oracle: the browser WASM records expose only the givens, the signs and the
// player's entries. This test solves each deal from those clues alone with an
// independent backtracking solver, checks the solution is unique, plays it
// with clicks and digit keys, and checks snapshot round trips, illegal-move
// rejection, mistake counting and the win.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/futoshiki-web.wasm", import.meta.url));

const parse = rows => rows.join("").split("").map(ch => (ch === "." ? 0 : Number(ch)));

// [smaller, larger] cell pairs from the sign rows.
function relations(hRows, vRows) {
  const out = [];
  hRows.forEach((row, r) => [...row].forEach((ch, c) => {
    const a = r * 5 + c, b = a + 1;
    if (ch === "<") out.push([a, b]);
    else if (ch === ">") out.push([b, a]);
    else assert.equal(ch, ".");
  }));
  vRows.forEach((row, r) => [...row].forEach((ch, c) => {
    const a = r * 5 + c, b = a + 5;
    if (ch === "^") out.push([a, b]);
    else if (ch === "v") out.push([b, a]);
    else assert.equal(ch, ".");
  }));
  return out;
}

// Count solutions up to `cap`, keeping the first one found.
function solve(grid, rels, cap = 2) {
  let count = 0, first = null;
  const ok = g => rels.every(([lo, hi]) => !g[lo] || !g[hi] || g[lo] < g[hi]);
  const walk = g => {
    if (count >= cap || !ok(g)) return;
    const i = g.indexOf(0);
    if (i < 0) { count += 1; if (!first) first = g.slice(); return; }
    const r = Math.floor(i / 5), c = i % 5;
    for (let d = 1; d <= 5; d++) {
      let clash = false;
      for (let k = 0; k < 5; k++) if (g[r * 5 + k] === d || g[k * 5 + c] === d) clash = true;
      if (clash) continue;
      g[i] = d; walk(g); g[i] = 0;
    }
  };
  walk(grid.slice());
  return { count, first };
}

const click = (button, x, y) => JSON.stringify({ type: "pointer", event: "release", button, is_click: true, x, y });
const keep = { easy: 28, medium: 22, hard: 16 };

let played = 0;
for (const seed of [0n, 1n, 2n, 3n, 4n, 5n]) {
  const game = await WebWasmApp.instantiate(bytes, seed);
  const twin = await WebWasmApp.instantiate(bytes, seed);
  const initial = game.records();
  assert.deepEqual(initial, twin.records(), "same seed must produce the same deal");
  assert.equal(initial.app_id, "futoshiki");
  assert.equal(initial.won, false);
  assert.ok(Object.keys(keep).includes(initial.level));
  assert.equal(initial.h_signs.length, 5);
  assert.equal(initial.v_signs.length, 4);
  const givens = parse(initial.givens);
  const rels = relations(initial.h_signs, initial.v_signs);
  assert.deepEqual(parse(initial.cells), givens);
  const kept = givens.filter(Boolean).length + rels.length;
  assert.equal(kept, keep[initial.level], `${initial.level} deal keeps ${kept} givens and signs`);
  const { count, first: answer } = solve(givens, rels);
  assert.equal(count, 1, `seed ${seed}: the clues must have exactly one solution`);

  const given = givens.findIndex(Boolean);
  const empties = givens.flatMap((v, i) => (v ? [] : [i]));
  const spot = i => `${Math.floor(i / 5) + 1} ${(i % 5) + 1}`;
  const bad = [`place ${spot(empties[0])} 0`, "place 6 1 1", `clear ${spot(empties[0])}`, "4", "nonsense", click("primary", 5, 0)];
  if (given >= 0) bad.push(`place ${spot(given)} 5`, `clear ${spot(given)}`);
  for (const move of bad) {
    const before = game.snapshot();
    game.update(1, move);
    assert.equal(game.snapshot(), before, `illegal move changed state: ${move}`);
  }

  // A wrong digit is a mistake and is flagged; notes go on the selection.
  const e = empties[0];
  const wrong = [1, 2, 3, 4, 5].find(d => d !== answer[e]);
  game.update(1, click("primary", e % 5, Math.floor(e / 5)));
  assert.equal(game.records().selected, e);
  game.update(1, String(wrong));
  const clashes = game.records().conflicts;
  game.update(1, click("secondary", e % 5, Math.floor(e / 5)));
  game.update(1, "n3");
  assert.equal(game.records().notes[e], "3");
  const mistakes = game.records().mistakes;
  assert.equal(mistakes, clashes.includes(e) ? 1 : 0);

  for (const [k, i] of empties.entries()) {
    assert.equal(game.records().won, false);
    game.update(1, click("primary", i % 5, Math.floor(i / 5)));
    game.update(1, String(answer[i]));
    if (k % 4 === 0 || k === empties.length - 1) {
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
  assert.equal(done.mistakes, mistakes);
  assert.deepEqual(done.conflicts, []);
  assert.equal(done.app_result.outcome, "won");
  const after = game.snapshot();
  game.update(1, click("secondary", e % 5, Math.floor(e / 5)));
  assert.equal(game.snapshot(), after, "moves after the win are rejected");
  played += 1;
}
console.log(`Futoshiki web WASM solved and won ${played} seeded deals from the clues alone`);
