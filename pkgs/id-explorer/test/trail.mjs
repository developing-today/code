// Usage: node test/trail.mjs after bash ../id/apps/loomdeep/trail/build.sh
// Exercise the same import-free Roc program and WebWasmApp as the player.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument " + process.argv[2]);
const bytes = readFileSync("../id/apps/loomdeep/trail/trail.wasm");
const fresh = seed => WebWasmApp.instantiate(bytes, seed);
const seen = new Set();
const commands = ["dig", "mine", "farm", "mend", "delve", "build", "take", "share", "left", "right"];

// Oracle: actual outcomes match the advertised costs and benefits. Floor,
// crew, upgrades, clock and medals follow the independent player rules.
function play(app, before, key) {
  const preview = before.moves[key];
  assert.ok(preview, key + " unavailable in " + app.snapshot());
  seen.add(key);
  app.update(1, key);
  const after = app.records();
  for (const field of ["food", "ore", "hp", "depth", "falls", "region", "goal"]) {
    assert.equal(after[field], preview[field], key + " forecast " + field);
  }
  const exit = before.depth === before.goal;
  const task = before.stage < 3 ? 0 : 1 + (3 * before.stage + before.region) % 5;
  const met = [false, before.food >= 18, before.ore >= 18, before.hp >= 18,
    before.food >= 12 && before.ore >= 12, before.day - before.since <= before.par - 3][task];
  assert.equal(before.task, task);
  assert.equal(before.met, Number(met));
  assert.equal(after.day, before.day + (exit || before.find ? 0 : 1));
  assert.equal(after.stage, before.stage + Number(exit));
  assert.equal(after.depth, before.depth + (key === "delve" ? 2 : Number(key === "dig")));
  assert.equal(after.crew, after.depth < 3 ? 2 : 3);
  assert.equal(after.works, before.works + Number(key === "build"));
  assert.equal(after.treasures, before.treasures + Number(key === "take"));
  assert.equal(after.relics.length, 15);
  assert.equal(after.treasures, after.relics.reduce((a,b) => a+b, 0));
  assert.equal(after.medals, before.medals + (exit ? before.reward : 0));
  assert.ok(after.start <= after.depth && after.depth <= after.goal);
  assert.ok(after.hp > 0 && after.hp <= 20);
  assert.ok(after.food >= 0 && after.food <= 48 && after.ore >= 0 && after.ore <= 48);
  if (exit) {
    assert.notEqual(after.region, before.region);
    assert.equal(after.start, before.goal);
    assert.equal(after.since, before.day);
    assert.equal(after.streak, before.streak + 1);
    assert.equal(after.best, Math.max(before.best, after.streak));
    assert.notEqual(before.moves.left.region, before.moves.right.region);
    assert.equal(before.moves.right.goal, before.moves.left.goal + 3);
  }
  return after;
}

// Oracle: a new player's first three digs and the two free decisions.
const opening = await fresh(7);
const start = opening.snapshot();
for (const [pid,key] of [[0,"dig"], [2,"farm"], [1,"left"], [1,"build"], [1,"typo"]]) {
  opening.update(pid, key);
  assert.equal(opening.snapshot(), start);
}
let frame = play(opening, opening.records(), "dig");
assert.deepEqual([frame.food, frame.ore, frame.hp, frame.find], [17,6,16,1]);
assert.deepEqual(Object.keys(frame.moves).sort(), ["share", "take"]);
const encounter = opening.snapshot();
frame = play(opening, frame, "share");
assert.equal(frame.ore, 15);
opening.restore(encounter);
frame = play(opening, opening.records(), "take");
assert.deepEqual([frame.food, frame.ore, frame.relics[0]], [13,9,1]);
for (let i = 0; i < 2; i++) frame = play(opening, frame, "dig");
assert.deepEqual([frame.depth, frame.day, frame.reward], [3,3,2]);
assert.deepEqual(Object.keys(frame.moves).sort(), ["left","right"]);
const fork = opening.snapshot();
frame = play(opening, frame, "right");
const branch = opening.snapshot();
opening.restore(fork);
opening.update(1, "right");
assert.equal(opening.snapshot(), branch);

// Oracle: exhausting stores triggers rescue, preserving previous progress.
let maxOre = 0;
for (let i = 0; i < 64 && !frame.falls; i++) {
  frame = play(opening, frame, "mine");
  maxOre = Math.max(maxOre, frame.ore);
}
assert.equal(maxOre, 48);
assert.deepEqual([frame.hp, frame.food, frame.ore, frame.falls, frame.streak], [14,14,9,1,0]);
assert.deepEqual([frame.stage, frame.depth, frame.medals, frame.treasures], [2,3,2,1]);
frame = play(opening, frame, "mend");
assert.ok(frame.hp > 14);

// Oracle: malformed and incompatible saves cannot leave a partial model.
const fallback = (await fresh(0)).snapshot();
for (const bad of [fork.replace("LT1|","LT2|"), fork.slice(0,-1), "X".repeat(1025)]) {
  opening.restore(fork);
  opening.restore(bad);
  assert.equal(opening.snapshot(), fallback);
}

// Property run: seeded choices exercise all biomes, winter, upgrades,
// optional detours and both exits. Replay independently after a cold start.
const trail = await fresh(173);
let rng = 85;
const pick = () => (rng = (Math.imul(rng, 1664525) + 1013904223) >>> 0) >>> 16;
function choose(s) {
  if (s.find) return pick() % 3 ? "take" : "share";
  if (s.depth === s.goal) return pick() % 2 ? "left" : "right";
  if (s.moves.build) return "build";
  if (s.works < 3 && s.depth >= [6,18,36][s.works]) return s.food < 10 ? "farm" : "mine";
  if (s.food < 5) return "farm";
  if (s.hp < 9 && s.moves.mend) return "mend";
  if (s.moves.delve && pick() % 2) return "delve";
  if (!s.moves.dig || pick() % 4 === 0) return "mine";
  return "dig";
}

const regions = new Set();
let replay, moves = 0, maxBytes = 0;
let state = trail.records();
while (state.stage <= 1000) {
  if (++moves > 60000) assert.fail("Stalled at " + trail.snapshot());
  regions.add(state.region);
  const key = choose(state);
  state = play(trail, state, key);
  const save = trail.snapshot();
  maxBytes = Math.max(maxBytes, save.length);
  if (replay) {
    replay.update(1, key);
    assert.equal(replay.snapshot(), save);
  } else if (state.stage === 501) {
    replay = await fresh(0);
    replay.restore(save);
    assert.equal(replay.snapshot(), save);
  }
}
assert.deepEqual([...seen].sort(), commands.sort());
assert.equal(regions.size, 5);
assert.equal(state.works, 3);
assert.equal(state.stage, 1001);
assert.ok(maxBytes <= 1024);
assert.deepEqual(replay.records(), state);
console.log("TRAIL verified", { caves: state.stage - 1, moves, days: state.day, maxBytes });
