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
// A refused plan changes no play state. It may tape a refusal token
// (badform, badcell, badbid) so its message replays from the snapshot.
const play = (r) => {
  const { msg, message, notice, ...rest } = r;
  return JSON.stringify(rest);
};
for (const bad of ["q", "2 7 1", "2 3", "2 3 11", "tick"]) {
  const before = play(game.records());
  game.update(1, bad);
  assert.equal(play(game.records()), before, `ignored input changed state: ${bad}`);
  const again = await WebWasmApp.instantiate(bytes, 0n);
  again.restore(game.snapshot());
  assert.equal(again.snapshot(), game.snapshot(), `refusal does not replay: ${bad}`);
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
  [2, 1, 7, 9, "A"],
);
for (const plan of ["3 3 2", "0 1 0", "3 3 2", "0 1 0"]) game.update(1, plan);
rec = game.records();
assert.deepEqual([rec.phase, rec.winner, rec.score_a], ["finished", "A", 3]);
assert.equal(rec.app_result.outcome, "A");
assert.match(game.view(), /Caravan A wins the march!/);
// A plan after the end changes no play state; it tapes "done" so its
// message replays.
const done = play(game.records());
game.update(1, "3 3 0");
assert.equal(play(game.records()), done, "plans after the end are ignored");
game.update(1, "reset");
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
