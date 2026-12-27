// Usage: node pkgs/id/apps/joust-flap/test-web.mjs after building the web target.
// Oracle: the browser WASM plays the seed 2 route from game/Game.roc and must
// win all three waves with the same score and beat count as the Roc tests,
// round-trip its snapshot every hundred inputs, ignore keys it does not
// know, show an 11 by 24 board and stop asking for beats once the game ends.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/joust-flap-web.wasm", import.meta.url),
);
const source = await readFile(
  new URL("./game/Game.roc", import.meta.url),
  "utf8",
);
const route = source.match(/^route_two = "([adf.]+)"$/m)?.[1];
assert.ok(route, "the seed 2 route is in game/Game.roc");

const fresh = await WebWasmApp.instantiate(bytes, 0n);
let rec = fresh.records();
assert.equal(rec.board.length, 11);
assert.ok(rec.board.every((row) => row.length === 24));
assert.equal(rec.board[9][11], "P");
assert.equal(rec.board.join("").split("E").length - 1, 2);
assert.equal(rec.board[10], "~~~~~==============~~~~~");
assert.deepEqual(
  [rec.wave, rec.lives, rec.riders, rec.eggs, rec.beat, rec.phase],
  [1, 3, 2, 0, 0, "in_progress"],
);
assert.deepEqual(fresh.wants().subscribe, [], "no beat before the first key");

for (const bad of ["x", "jump", "tick", "F"]) {
  const before = fresh.snapshot();
  fresh.update(1, bad);
  assert.equal(fresh.snapshot(), before, `ignored input changed state: ${bad}`);
}

const game = await WebWasmApp.instantiate(bytes, 2n);
game.update(1, route[0]);
assert.deepEqual(game.wants().subscribe, ["time.tick:150"]);
for (const [k, ch] of [...route].slice(1).entries()) {
  game.update(1, ch === "." ? "tick" : ch);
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
assert.equal(rec.phase, "won");
assert.equal(rec.app_result.outcome, "won");
assert.deepEqual(
  [rec.wave, rec.lives, rec.score, rec.beat, rec.riders, rec.eggs],
  [3, 2, 9750, 280, 0, 0],
);
assert.match(game.view(), /All three waves cleared!/);
const done = game.snapshot();
game.update(1, "f");
game.update(1, "tick");
assert.equal(game.snapshot(), done, "input after the win is ignored");
assert.deepEqual(game.wants().subscribe, []);
game.update(1, "reset");
assert.equal(game.records().phase, "in_progress");
assert.equal(game.records().beat, 0);
console.log(
  "joust flap web WASM: won all three waves on seed 2 and round-tripped every save",
);
