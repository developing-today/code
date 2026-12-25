// Usage: node pkgs/id/apps/word-search/test-web.mjs after building the web target.
// Oracle: browser WASM records expose every planted path; selecting each one
// reaches the same terminal state before and after each canonical restore.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/word-search-web.wasm", import.meta.url));
const game = await WebWasmApp.instantiate(bytes, 73n);
const sameSeed = await WebWasmApp.instantiate(bytes, 73n);
const otherSeed = await WebWasmApp.instantiate(bytes, 74n);
const initial = game.records();
assert.deepEqual(initial, sameSeed.records(), "same seed must produce same deal");
assert.notEqual(initial.board, otherSeed.records().board, "different seeds should vary board");
assert.equal(initial.won, false);
assert.ok(initial.words.length > 0, "seeded game must include targets");
assert.equal(initial.placements.length, initial.words.length);
for (const placement of initial.placements) {
  assert.equal(placement.cells.length, placement.word.length);
  assert.equal(placement.cells.map(cell => initial.board[cell]).join(""), placement.word);
}

for (const bad of ["select -1 2", "select 0 100", "nonsense"]) {
  const before = game.snapshot();
  game.update(1, bad);
  assert.equal(game.snapshot(), before, `illegal command changed state: ${bad}`);
}
// A straight path that matches no word is a real attempt: it costs one
// mistake and changes nothing else.
{
  const saved = game.snapshot();
  const before = JSON.parse(saved);
  game.update(1, "select 0 99");
  const after = JSON.parse(game.snapshot());
  assert.equal(after.mistakes, before.mistakes + 1, "a missed attempt costs a mistake");
  assert.deepEqual({ ...after, mistakes: before.mistakes }, before, "a missed attempt changed more than mistakes");
  game.restore(saved);
  assert.equal(game.snapshot(), saved);
}
const click = cell => JSON.stringify({
  type: "pointer", event: "release", button: "primary", is_click: true,
  x: cell % 10, y: Math.floor(cell / 10),
});
for (const [index, placement] of initial.placements.entries()) {
  const end = placement.cells.at(-1);
  game.update(1, click(placement.start));
  if (index === 0) {
    game.update(1, click(placement.start)); // one-cell selection is rejected and cleared
    assert.equal(game.records().anchor, 100);
    game.update(1, click(placement.start)); // a new selection can start immediately
  }
  game.update(1, click(end));
  assert.ok(game.records().found.includes(placement.word), `${placement.word} should be found at its recorded path`);
  const saved = game.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes, 0n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(), saved);
  assert.deepEqual(resumed.records(), game.records());
  assert.equal(resumed.view(), game.view());
}
assert.equal(game.records().won, true, "finding every word should win");
console.log(`Word Search web WASM verified ${initial.placements.length} seeded placements and snapshot round trips`);

// Oracle: the visible letters on the reported board, independent of planted paths.
const seed = 1797646291436n;
for (const [word, paths] of [
  ["ROCKET", [[70, 75], [36, 86]]],
  ["ORBIT", [[4, 8], [82, 86], [98, 94]]],
]) {
  for (const [start, end] of paths) {
    const run = await WebWasmApp.instantiate(bytes, seed);
    const cells = Array.from(word, (_, i) => start + i * (end - start) / (word.length - 1));
    assert.equal(cells.map(i => run.records().board[i]).join(""), word);
    run.update(1, `select ${start} ${end}`);
    assert.deepEqual(run.records().found, [word]);
    assert.deepEqual(run.records().selected, cells);
    const saved = run.snapshot();
    const replay = await WebWasmApp.instantiate(bytes, 0n);
    replay.restore(saved);
    assert.equal(replay.snapshot(), saved);
    for (const [a, b] of paths) {
      replay.update(1, `select ${b} ${a}`);
      assert.equal(replay.snapshot(), saved, "each target scores only once");
    }
    const reverse = await WebWasmApp.instantiate(bytes, seed);
    reverse.update(1, click(end));
    reverse.update(1, click(start));
    assert.deepEqual(reverse.records(), run.records());
  }
}

const mixed = await WebWasmApp.instantiate(bytes, seed);
mixed.update(1, "select 75 70");
mixed.update(1, "select 82 86");
for (const { cells } of mixed.records().placements) {
  mixed.update(1, `select ${cells[0]} ${cells.at(-1)}`);
}
assert.equal(mixed.records().won, true);
assert.equal(mixed.records().found.length, mixed.records().words.length);
const finished = await WebWasmApp.instantiate(bytes, 0n);
finished.restore(mixed.snapshot());
assert.equal(finished.snapshot(), mixed.snapshot());
console.log("Reported seed verified in both directions, including duplicates, restore and WIN");
