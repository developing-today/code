// Usage: node pkgs/id/apps/horde-survival/test-web.mjs after building the web target.
// The browser WASM replays the winning tape from the Roc tests and must
// last all 480 beats with the same kills and gear, pause the
// beat at every level up until an offer is taken, round-trip its snapshot
// every hundred inputs, ignore keys it does not know and show a 12 by 24 board.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/horde-survival-web.wasm", import.meta.url),
);
const source = await readFile(
  new URL("./game/Game.roc", import.meta.url),
  "utf8",
);
const route = source.match(/^route_five = "([wasdx123.]+)"$/m)?.[1];
assert.ok(route, "the seed 5 route is in game/Game.roc");

const fresh = await WebWasmApp.instantiate(bytes, 0n);
let rec = fresh.records();
assert.equal(rec.board.length, 12);
assert.ok(rec.board.every((row) => row.length === 24));
assert.equal(rec.board[6][12], "@");
assert.deepEqual(
  [rec.beat, rec.hp, rec.max_hp, rec.level, rec.kills, rec.wand, rec.phase],
  [0, 10, 10, 1, 0, 1, "in_progress"],
);
assert.deepEqual(fresh.wants().subscribe, [], "no beat before the first key");
assert.match(fresh.view(), /GOAL: survive 480 beats/);
assert.match(fresh.view(), /DANGER: tier 0/);
assert.match(fresh.view(), /SCORE: 0 {2}GRADE: F/);
assert.match(fresh.view(), /Buttons: \[w\] \[a\] \[s\] \[d\] \[x\] \[p\] \[hint\] \[reset\] \[help\]/);
fresh.update(1, "hint");
assert.equal(fresh.records().debt, 50, "hint is priced debt");
assert.match(fresh.view(), /HINT:/);
fresh.update(1, "reset");
assert.equal(fresh.records().debt, 50, "hint debt survives reset");
assert.deepEqual(fresh.wants().subscribe, [], "hint/reset never start the beat");
for (const bad of ["q", "h", "+", "-", "jump", "tick", "1", "quit", "next"]) {
  const before = fresh.snapshot();
  fresh.update(1, bad);
  assert.equal(fresh.snapshot(), before, `ignored input changed state: ${bad}`);
}

const game = await WebWasmApp.instantiate(bytes, 5n);
let offers = 0;
for (const [k, ch] of [...route].entries()) {
  if (ch === ".") {
    game.update(1, "tick");
  } else {
    if ("123".includes(ch)) {
      const before = game.records();
      assert.equal(before.offer.length, 3, "a level up offers three upgrades");
      assert.deepEqual(
        game.wants().subscribe,
        [],
        "the beat pauses at a level up",
      );
      const paused = game.snapshot();
      game.update(1, "tick");
      assert.equal(game.snapshot(), paused, "beats wait for the pick");
      offers += 1;
    }
    game.update(1, ch);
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
assert.equal(offers, 14);
assert.equal(rec.phase, "won");
assert.equal(rec.app_result.outcome, "won");
assert.deepEqual(
  [rec.beat, rec.hp, rec.level, rec.kills, rec.wand, rec.whip, rec.garlic],
  [480, 7, 15, 449, 5, 5, 5],
);
assert.match(game.view(), /you outlasted the horde!/i);
const done = game.snapshot();
game.update(1, "d");
game.update(1, "tick");
assert.equal(game.snapshot(), done, "input after the win is ignored");
game.update(1, "next");
assert.equal(game.records().beat, 0);
assert.equal(game.records().tier, 1, "a win escalates the next run");
assert.match(game.view(), /DANGER: tier \+1/);
game.update(1, "d");
game.update(1, "quit");
assert.equal(game.records().phase, "lost", "quit forfeits");
assert.match(game.view(), /GAME OVER - forfeited/);
console.log(
  `horde survival web WASM: lasted 480 beats on seed 5 through ${offers} level ups`,
);
