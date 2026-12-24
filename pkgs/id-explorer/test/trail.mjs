// Usage: node test/trail.mjs after bash ../id/apps/loomdeep/trail/build.sh
// Exercise the same import-free Roc program and WebWasmApp as the player.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument " + process.argv[2]);
const bytes = readFileSync("../id/apps/loomdeep/trail/trail.wasm");
const fresh = seed => WebWasmApp.instantiate(bytes, seed);
const seen = new Set();
const companions = ["flick", "mica", "pip"];
const ranks = ["garden", "forge", "ward"];
const perks = [...companions, ...ranks, "beacon"];
const commands = ["dig", "mine", "farm", "mend", "delve", "build", "take", "share", "left", "right", ...perks];
const rankTotal = s => s.garden + s.forge + s.ward;

// Oracle: actual outcomes match the advertised costs and benefits. Floor,
// crew, upgrades, clock and medals follow the independent player rules.
function play(app, before, key) {
  const preview = before.moves[key];
  assert.ok(preview, key + " unavailable in " + app.snapshot());
  seen.add(key);
  app.update(1, key);
  const after = app.records();
  for (const field of ["food", "ore", "hp", "depth", "falls", "region", "goal",
    "companion", "picked", ...ranks, "stars", "wallet", "medals"]) {
    assert.equal(after[field], preview[field], key + " forecast " + field);
  }
  const exit = before.depth === before.goal;
  if (exit || before.find) assert.ok(perks.every(order => !before.moves[order]));
  const task = before.stage < 3 ? 0 : 1 + (3 * before.stage + before.region) % 5;
  const met = [false, before.food >= 18, before.ore >= 18, before.hp >= 18,
    before.food >= 12 && before.ore >= 12, before.day - before.since <= before.par - 3][task];
  assert.equal(before.task, task);
  assert.equal(before.met, Number(met));
  assert.equal(after.day, before.day + (exit || before.find || perks.includes(key) ? 0 : 1));
  assert.equal(after.stage, before.stage + Number(exit));
  assert.equal(after.depth, before.depth + (key === "delve" ? 2 : Number(key === "dig")));
  assert.equal(after.crew, after.depth < 3 ? 2 : 3);
  assert.equal(after.works, before.works + Number(key === "build"));
  assert.equal(after.treasures, before.treasures + Number(key === "take"));
  assert.equal(after.relics.length, 15);
  assert.equal(after.treasures, after.relics.reduce((a,b) => a+b, 0));
  assert.equal(after.medals, before.medals + (exit ? before.reward : 0));
  assert.equal(after.wallet, before.wallet + (exit ? before.reward : 0) - (ranks.includes(key) ? 4 : 0));
  assert.equal(after.wallet, after.medals - 4 * (rankTotal(after) + 3 * after.stars));
  assert.ok(after.wallet >= 0 && rankTotal(after) <= 3);
  assert.equal(after.companion, companions.includes(key) ? companions.indexOf(key) + 1 : before.companion);
  assert.equal(after.picked, exit ? 0 : companions.includes(key) ? 1 : before.picked);
  assert.equal(after.stars, before.stars + Number(key === "beacon"));
  for (const rank of ranks) assert.equal(after[rank], key === "beacon" ? 0 : before[rank] + Number(key === rank));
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
    const base = 4 + Math.min(Math.floor(before.stage / 3), 4) + Math.min(before.stars, 5);
    const short = before.moves.left.goal - before.goal;
    assert.ok(short >= base && short <= base + 2);
  }
  return after;
}

// Oracle: a new player's first three digs and the two free decisions.
const opening = await fresh(7);
const start = opening.snapshot();
for (const [pid,key] of [[0,"dig"], [2,"farm"], [1,"left"], [1,"build"], [1,"typo"], ...perks.map(key => [1, key])]) {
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
const legacy = "LT1" + fork.slice(3, -14);
opening.restore(legacy);
assert.equal(opening.snapshot(), fork);
frame = play(opening, frame, "right");
const branch = opening.snapshot();
assert.ok(companions.every(key => frame.moves[key]));
assert.ok(ranks.every(key => !frame.moves[key]));
const recruited = play(opening, frame, "flick");
assert.ok(companions.every(key => !recruited.moves[key]));
assert.equal(recruited.moves.mine.food, frame.moves.mine.food + 2);
for (const key of companions) {
  opening.update(1, key);
  assert.deepEqual(opening.records(), recruited);
}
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
for (const bad of [fork.replace("LT2|","LT3|"), fork.slice(0,-1), legacy + "|0",
  legacy.replace("LT1|", "LT2|"), legacy.replace("LT1|", "LT2|") + "|4|1|0|0|0|0|0",
  "X".repeat(1025)]) {
  opening.restore(fork);
  opening.restore(bad);
  assert.equal(opening.snapshot(), fallback);
}

// A legacy camp with a full wallet, one floor into a long route.
// Day 60 is summer. The next shift has no meal, shock or discovery.
function camp({ depth = 36, stage = 10, day = 60, region = 0, medals = 18 } = {}) {
  const parts = legacy.split("|");
  const hall = parts[1].split(",");
  hall.splice(8, 5, 12, 20, 20, depth, 0);
  parts[1] = hall.join(",");
  parts.splice(3, 10, day, stage, region, depth - 1, depth + 9, day - 1, depth + 3, 0, 0, medals);
  const old = parts.join("|");
  opening.restore(old);
  assert.equal(opening.snapshot(), "LT2" + old.slice(3) + "|0".repeat(7));
  return opening.records();
}

const base = camp();
assert.deepEqual([base.medals, base.wallet, base.reward], [18, 18, 4]);
const early = camp({ depth: 35 });
const short = camp({ medals: 3 });
assert.ok(ranks.every(key => !early.moves[key] && !short.moves[key]));
for (const key of [...ranks, "beacon"]) {
  opening.update(1, key);
  assert.deepEqual(opening.records(), short);
}
const gather = play(opening, camp(), "flick");
assert.deepEqual([gather.moves.mine.food, gather.moves.mine.ore], [22, 29]);
const digger = play(opening, camp(), "mica");
assert.deepEqual([digger.moves.dig.food, digger.moves.dig.ore], [21, 16]);
const diver = play(opening, camp(), "pip");
assert.deepEqual([base.moves.delve.hp, diver.moves.delve.hp], [9, 11]);
const safe = play(opening, camp({ region: 2 }), "pip");
assert.equal(safe.moves.delve.hp, safe.hp);

let ready = camp();
for (const key of ranks) ready = play(opening, ready, key);
assert.deepEqual([ready.moves.farm.food, ready.moves.mine.ore, ready.moves.mend.hp], [36, 30, 17]);
assert.ok(ranks.every(key => !ready.moves[key]));
const lit = play(opening, ready, "beacon");
assert.deepEqual([lit.wallet, lit.medals, lit.stars, lit.food, lit.ore, lit.hp], [6, 18, 1, 28, 28, 16]);
assert.equal(lit.reward, 5); // The longer route still pays after lighting a beacon mid-cave.
assert.ok(!lit.moves.beacon);
const saved = opening.snapshot();
opening.restore(saved);
assert.equal(opening.snapshot(), saved);
for (const ending of ["0|1|0|0|0|1|0", "2|0|3|1|0|0|0", "0|0|0|0|0|2|0", "0|0|0|0|0|1|2"]) {
  opening.restore(saved.slice(0, -13) + ending);
  assert.equal(opening.snapshot(), fallback);
}

// Three ranks on one path stack with the biome and the active companion.
let rich = play(opening, camp({ region: 1 }), "flick");
for (let i = 0; i < 3; i++) rich = play(opening, rich, "forge");
const mined = play(opening, rich, "mine");
assert.deepEqual([mined.food, mined.ore, mined.wallet], [22, 35, 6]);

// U64 route progress crosses the 32-bit boundary without losing a floor.
const far = camp({ depth: 2 ** 32 - 1, stage: 400000000, day: 2 ** 33, medals: 900000000 });
const advanced = play(opening, far, "delve");
assert.equal(advanced.depth, 2 ** 32 + 1);
const distant = opening.snapshot();
opening.restore(distant);
assert.deepEqual(opening.records(), advanced);

// Property run: seeded choices exercise all biomes, winter, upgrades,
// optional detours and both exits. Replay independently after a cold start.
const trail = await fresh(173);
let rng = 85;
const pick = () => (rng = (Math.imul(rng, 1664525) + 1013904223) >>> 0) >>> 16;
function choose(s) {
  if (s.find) return pick() % 3 ? "take" : "share";
  if (s.depth === s.goal) return pick() % 2 ? "left" : "right";
  if (s.moves.beacon) return "beacon";
  for (const available of [ranks, companions]) {
    const options = available.filter(key => s.moves[key]);
    if (options.length) return options[pick() % options.length];
  }
  if (s.moves.build) return "build";
  if (s.works < 3 && s.depth >= [6,18,36][s.works]) return s.food < 10 ? "farm" : "mine";
  if (s.food < 5) return "farm";
  if (s.hp < 9 && s.moves.mend) return "mend";
  if (s.moves.delve && pick() % 2) return "delve";
  if (!s.moves.dig || pick() % 4 === 0) return "mine";
  return "dig";
}

const regions = new Set();
let replay, moves = 0, maxBytes = 0, long = false;
let state = trail.records();
while (state.stage <= 1024) {
  if (++moves > 90000) assert.fail("Stalled at " + trail.snapshot());
  regions.add(state.region);
  const key = choose(state);
  const reward = 1 + Number(long) + Number(state.day - state.since <= state.par)
    + state.met * (1 + Number(state.stars > 0));
  assert.equal(state.reward, reward);
  if (state.depth === state.goal) long = key === "right";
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
assert.equal(state.stage, 1025);
assert.ok(state.depth > 10000 && state.stars > 50);
assert.ok(maxBytes <= 1024);
assert.deepEqual(replay.records(), state);
console.log("TRAIL verified", { caves: state.stage - 1, moves, days: state.day, depth: state.depth, stars: state.stars, maxBytes });
