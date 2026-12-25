// Usage: node pkgs/id/apps/quiet-march/test-web.mjs after building the web target.
// Oracle: the browser WASM must hide caravan A's sealed plan, resolve a
// contested bridge by bid (forage refunds included), refuse junk input
// with zero state change, round-trip a half-sealed snapshot, cap hints
// with debt, and end the march when a caravan holds the bridge three
// times.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/quiet-march-web.wasm", import.meta.url),
);

const game = await WebWasmApp.instantiate(bytes, 0n);
let rec = game.records();
assert.deepEqual(
  [
    rec.round,
    rec.score_a,
    rec.score_b,
    rec.purse_a,
    rec.purse_b,
    rec.sealed,
    rec.phase,
  ],
  [1, 0, 0, 10, 10, false, "in_progress"],
);
assert.match(
  game.view(),
  /Buttons: safe \| bold \| bluff \| all-in \| cpu \| versus \| hint \| help \| retry/,
);
assert.match(game.view(), /GOAL: first to 3 bridges/);
assert.match(game.view(), /DANGER:/);
assert.match(game.view(), /SCORE: A 0 bridges/);
for (const bad of ["q", "2 7 1", "2 3", "2 3 11", "tick", "next", "solo"]) {
  const before = game.snapshot();
  game.update(1, bad);
  assert.equal(game.snapshot(), before, `junk input changed state: ${bad}`);
  assert.match(game.view(), /ERROR:/, `junk input not loud: ${bad}`);
}
game.update(1, "2 3 4");
assert.equal(game.records().sealed, true);
assert.doesNotMatch(game.view(), /2 3 4/, "A's plan stays hidden");
const half = game.snapshot();
const resumed = await WebWasmApp.instantiate(bytes, 0n);
resumed.restore(half);
assert.equal(resumed.snapshot(), half);
assert.equal(resumed.view(), game.view());

game.update(2, "3 4 2");
rec = game.records();
assert.deepEqual(
  [rec.round, rec.score_a, rec.purse_a, rec.purse_b, rec.bridge],
  [2, 1, 7, 9, "A"], // bids spent, forage refunded +1 each
);
for (const plan of ["3 3 2", "0 1 0", "3 3 2", "0 1 0"]) game.update(1, plan);
rec = game.records();
assert.deepEqual([rec.phase, rec.winner, rec.score_a], ["finished", "A", 3]);
assert.equal(rec.app_result.outcome, "A");
assert.match(game.view(), /Caravan A wins the march!/);
const done = game.snapshot();
game.update(1, "3 3 0");
assert.equal(game.snapshot(), done, "plans after the end change nothing");
assert.match(game.view(), /ERROR: the march is over/);
assert.match(game.view(), /Buttons: next \| retry \| help/);
game.update(1, "retry"); // retrying a won march adds debt
assert.equal(game.records().round, 1);
assert.equal(game.records().debt, 1);
game.update(1, "hint");
game.update(1, "hint");
game.update(1, "hint");
assert.equal(game.records().debt, 4);
const capped = game.snapshot();
game.update(1, "hint");
assert.equal(game.snapshot(), capped, "fourth hint is capped");
assert.match(game.view(), /ERROR: hint cap reached/);
console.log(
  "quiet march web WASM: a sealed plan, a bid-won bridge and a three-point win",
);
