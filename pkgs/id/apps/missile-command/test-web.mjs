// Usage: node pkgs/id/apps/missile-command/test-web.mjs after building the web target.
// Oracle: the browser WASM plays the seed 5 route from game/Game.roc and must
// survive all five waves on beat 317 with every city standing and the same
// score as the Roc tests, round-trip its snapshot every hundred inputs, ignore
// keys it does not know and show a 14 by 25 sky.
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
for (const bad of ["q", "jump", "tick", "W", "5"]) {
  const before = fresh.snapshot();
  fresh.update(1, bad);
  assert.equal(fresh.snapshot(), before, `ignored input changed state: ${bad}`);
}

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
const done = game.snapshot();
game.update(1, "d");
game.update(1, "tick");
assert.equal(game.snapshot(), done, "input after the win is ignored");
game.update(1, "reset");
assert.equal(game.records().beat, 0);
console.log(
  `missile command web WASM: all six cities held through ${waves} waves on seed 5 by beat ${rec.beat}`,
);
