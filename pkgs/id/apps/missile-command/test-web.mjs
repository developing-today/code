// Usage: node pkgs/id/apps/missile-command/test-web.mjs after building the web target.
// Oracle: the browser WASM plays the seed 5 route from game/Game.roc and must
// survive all five waves on beat 317 with every city standing and the same
// score as the Roc tests, round-trip its snapshot every hundred inputs, refuse
// keys it does not know loudly without changing state, declare a state-aware
// Buttons row and grade line, and show a 14 by 25 sky.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/missile-command-web.wasm", import.meta.url),
);
const source = await readFile(
  new URL("./game/Game.roc", import.meta.url),
  "utf8",
);
const route = source.match(/^route_five = "([wasdfjkl.]+)"$/m)?.[1];
assert.ok(route, "the seed 5 route is in game/Game.roc");

const fresh = await WebWasmApp.instantiate(bytes, 0n);
let rec = fresh.records();
assert.equal(rec.board.length, 14);
assert.ok(rec.board.every((row) => row.length === 25));
assert.equal(rec.board[13], "==A==C=C=C==A==C=C=C==A==");
assert.equal(rec.board[6][12], "+");
assert.deepEqual(
  [rec.wave, rec.beat, rec.warheads, rec.humans, rec.phase],
  [1, 0, 0, 1, "in_progress"],
);
assert.deepEqual(rec.ammo, [10, 10, 10]);
assert.deepEqual(fresh.wants().subscribe, [], "no beat before the first key");
assert.match(fresh.view(), /Buttons: \[Up\] \[Down\] \[Left\] \[Right\]/);
assert.match(fresh.view(), /\[FireLeft\] \[FireMiddle\] \[FireRight\] \[Fire\] \[Track\]/);
assert.match(fresh.view(), /Goal: keep a city alive through wave 5/);
assert.match(fresh.view(), /Grade: D if the sky clears now/);
for (const bad of ["jump", "tick", "5", "WASD", ""]) {
  const before = fresh.snapshot();
  fresh.update(1, bad);
  assert.equal(fresh.snapshot(), before, `refused input changed state: ${bad}`);
}
assert.match(fresh.view(), /Unknown command/);
// Button labels are accepted verbatim: leap, silo fire, pause and resume.
fresh.update(1, "UpLeft");
assert.equal(fresh.records().board[1][7], "+");
fresh.update(1, "FireLeft");
assert.deepEqual(fresh.records().ammo, [9, 10, 10]);
fresh.update(1, "Pause");
assert.match(fresh.view(), /Buttons: \[Resume\] \[Help\] \[Restart\] \[Next\]/);
fresh.update(1, "Resume");
assert.match(fresh.view(), /\[Track\] \[Tick\] \[Pause\]/);

const game = await WebWasmApp.instantiate(bytes, 5n);
let waves = 1;
for (const [k, ch] of [...route].entries()) {
  game.update(1, ch === "." ? "tick" : ch);
  const now = game.records().wave;
  if (now !== waves) {
    assert.equal(now, waves + 1, "waves come one at a time");
    waves = now;
  }
  if (k % 100 === 99) {
    const saved = game.snapshot();
    const resumed = await WebWasmApp.instantiate(bytes, 0n);
    resumed.restore(saved);
    assert.equal(resumed.snapshot(), saved);
    assert.deepEqual(resumed.records(), game.records());
    assert.equal(resumed.view(), game.view());
  }
}
rec = game.records();
assert.equal(waves, 5);
assert.equal(rec.phase, "won");
assert.equal(rec.app_result.outcome, "won");
assert.deepEqual([rec.beat, rec.score], [317, 5015]);
assert.deepEqual(rec.cities, [true, true, true, true, true, true]);
assert.deepEqual(rec.ammo, [2, 6, 9]);
assert.match(game.view(), /The cities held through every wave!/);
assert.match(game.view(), /Final grade: S/);
assert.match(game.view(), /Buttons: \[Restart\] \[Next\] \[Help\]/);
const done = game.snapshot();
game.update(1, "d");
game.update(1, "tick");
assert.equal(game.snapshot(), done, "input after the win is ignored");
game.update(1, "Restart");
assert.equal(game.records().beat, 0);
assert.equal(game.records().seed, 5);
console.log(
  `missile command web WASM: all six cities held through ${waves} waves on seed 5 by beat ${rec.beat}`,
);
