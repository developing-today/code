// Usage: node pkgs/id/apps/gauntlet-crawl/test-web.mjs after building the web target.
// Oracle: the browser WASM plays the seed 5 Valkyrie route from game/Game.roc
// and must leave the third floor on beat 270 with the same health and score as
// the Roc tests, round-trip its snapshot every hundred inputs, let a second
// player join, ignore keys it does not know and show a 12 by 24 board.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/gauntlet-crawl-web.wasm", import.meta.url),
);
const source = await readFile(
  new URL("./game/Game.roc", import.meta.url),
  "utf8",
);
const route = source.match(/^route_five = "([wasdfg1234.]+)"$/m)?.[1];
assert.ok(route, "the seed 5 route is in game/Game.roc");

const fresh = await WebWasmApp.instantiate(bytes, 0n);
let rec = fresh.records();
assert.equal(rec.board.length, 12);
assert.ok(rec.board.every((row) => row.length === 24));
assert.equal(rec.board[1], "#W.....#.......G.....$.#");
assert.deepEqual(
  [rec.floor, rec.beat, rec.keys, rec.generators, rec.humans, rec.phase],
  [1, 0, 0, 4, 1, "in_progress"],
);
assert.deepEqual(rec.party, [
  { hero: "Warrior", hp: 500, alive: true, potions: 0, score: 0 },
]);
assert.deepEqual(fresh.wants().subscribe, [], "no beat before the first key");
for (const bad of ["q", "jump", "tick", "5"]) {
  // Unknown input changes no play state. It may tape a "?" so the help
  // message it shows replays from the snapshot.
  const before = fresh.snapshot();
  const party = JSON.stringify(fresh.records().party);
  fresh.update(1, bad);
  const after = fresh.snapshot();
  assert.ok(after === before || after === `${before}?`, `ignored input changed state: ${bad} (${after})`);
  assert.equal(JSON.stringify(fresh.records().party), party, `ignored input changed the party: ${bad}`);
}

const pair = await WebWasmApp.instantiate(bytes, 0n);
pair.update(1, "j");
rec = pair.records();
assert.equal(rec.humans, 2);
assert.deepEqual(rec.app_result.players, ["p1", "p2"]);
assert.equal(rec.party[1].hero, "Valkyrie");
assert.equal(rec.board[2][1], "V");

const game = await WebWasmApp.instantiate(bytes, 5n);
let floors = 1;
for (const [k, ch] of [...route].entries()) {
  game.update(1, ch === "." ? "tick" : ch);
  const now = game.records().floor;
  if (now !== floors) {
    assert.equal(now, floors + 1, "floors go down one at a time");
    floors = now;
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
assert.equal(floors, 3);
assert.equal(rec.phase, "won");
assert.equal(rec.app_result.outcome, "won");
assert.deepEqual(
  [rec.beat, rec.keys, rec.score, rec.party[0].hero, rec.party[0].hp],
  [270, 1, 4140, "Valkyrie", 328],
);
assert.match(game.view(), /The party escaped the dungeon!/);
// Input after the win changes no play state (a key may still tape, so
// replay gives back the same snapshot).
const done = JSON.stringify(game.records());
game.update(1, "d");
game.update(1, "tick");
assert.equal(JSON.stringify(game.records()), done, "input after the win is ignored");
const replayed = await WebWasmApp.instantiate(bytes, 0n);
replayed.restore(game.snapshot());
assert.equal(replayed.snapshot(), game.snapshot());
game.update(1, "reset");
assert.equal(game.records().beat, 0);
console.log(
  `gauntlet crawl web WASM: the Valkyrie cleared all ${floors} floors on seed 5 by beat ${rec.beat}`,
);
