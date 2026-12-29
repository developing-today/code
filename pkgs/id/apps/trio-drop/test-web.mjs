// Usage: node pkgs/id/apps/trio-drop/test-web.mjs after building the web target.
// Oracle: the seed-1 corner pieces descend 12, 10, ..., 0 rows at two points
// per row. The seventh piece fills the spawn column, ending the run.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp, parseTickIntervals } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/trio-drop-web.wasm", import.meta.url));
const game = await WebWasmApp.instantiate(bytes, 1n);
let points = 0;
for (let rows = 12; rows >= 0; rows -= 2) {
  const playing = game.records();
  assert.equal(playing.phase, "play");
  assert.equal(playing.ranked, false);
  assert.equal(playing.app_result.outcome, "in_progress");
  assert.equal(playing.app_result.excluded_reason, "in_progress");
  assert.equal(playing.app_result.leaderboard_eligible, false);
  assert.equal(playing.score, points);
  game.update(1, "x");
  points += 2 * rows;
}

const completed = game.records();
assert.deepEqual(parseTickIntervals(game.wants()), []);
assert.deepEqual(completed, {
  app_id: "trio-drop",
  score: 84,
  lines: 0,
  level: 0,
  next: "L",
  ticks: 0,
  phase: "over",
  run_schema: "id.run/v1",
  seed: 1,
  tick: 0,
  seq: 0,
  round: 1,
  paused: false,
  last_step_mode: "play",
  next_tick_assisted: false,
  adjusted: false,
  offline: false,
  settings_rev: 0,
  cohort: "default",
  settings: {},
  ranked: true,
  app_result: {
    app_id: "trio-drop",
    result_kind: "score",
    metric: "points",
    cohort: "default",
    provenance: "self_reported",
    leaderboard_eligible: true,
    players: ["player"],
    outcome: "finished",
    summary: "Game over: 84 points, 0 lines",
    score: 84,
  },
});

const snapshot = game.snapshot();
game.update(1, "tick");
assert.deepEqual(game.records(), completed);
game.update(1, "reset");
// A reset re-deals attempt-salted (never the identical piece order), so
// only the fresh-round fields are pinned, not the next piece.
const redealt = game.records();
assert.equal(redealt.phase, "play");
assert.equal(redealt.score, 0);
assert.equal(redealt.lines, 0);
assert.equal(redealt.seed, 1);
// Gravity uses one simulation tick per 100 ms and stops while paused.
assert.deepEqual(parseTickIntervals(game.wants()), [100]);
game.update(0, JSON.stringify({ cap: "time.tick", interval: 100, now: 100 }));
assert.equal(game.records().ticks, 1);
game.update(1, "pause");
assert.deepEqual(parseTickIntervals(game.wants()), []);
game.restore(snapshot);
assert.deepEqual(game.records(), completed);
console.log("Trio Drop live score, reset and restore passed");
