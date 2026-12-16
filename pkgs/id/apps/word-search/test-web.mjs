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

for (const bad of ["select -1 2", "select 0 100", "select 0 99", "nonsense"]) {
  const before = game.snapshot();
  game.update(1n, bad);
  assert.equal(game.snapshot(), before, `illegal command changed state: ${bad}`);
}
for (const placement of initial.placements) {
  const end = placement.cells.at(-1);
  game.update(1n, `select ${placement.start} ${end}`);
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
