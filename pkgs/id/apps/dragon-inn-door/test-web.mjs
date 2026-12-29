// Commands and end states measured on the published a123c5156bdc guest,
// before #35088. Drive the public browser ABI without editing game state.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const wasm = await WebAssembly.compile(
  await readFile(new URL("./web/dragon-inn-door-web.wasm", import.meta.url)),
);
const fresh = (seed) => WebWasmApp.fromModule(wasm, BigInt(seed));

function play(app, command) {
  app.update(1, command);
  const r = JSON.parse(app.recordsRaw());
  const points = r.xp + 100 * r.level + 10 * r.kills + Math.min(r.prestige, 100)
    + 1000 * (r.dragon_slain + r.wins);
  assert.equal(r.conserved, true);
  assert.equal(r.max_hp, 40 + (r.level - 1) * 15);
  assert.ok(r.hp >= 0 && r.hp <= r.max_hp);
  assert.equal(r.score, Math.max(0, points - r.assist_debt));
  assert.equal(r.app_result.score, r.score);
  assert.equal(r.app_result.outcome, r.phase);
  return r;
}

async function restore(app, tape = app.snapshot()) {
  const resumed = await fresh(555);
  resumed.restore(tape);
  for (const read of ["snapshot", "recordsRaw", "wantsRaw", "view", "layout"]) {
    assert.deepEqual(resumed[read](40, 22), app[read](40, 22), read + " after restore");
  }
  return resumed;
}

// Raw alias tapes predate the canonical writer. Compare with the equivalent
// commands and advance one turn to catch differences in the restored RNG.
const legacy = await fresh(42);
for (const command of ["buy short_sword", "equip short_sword", "forest", "attack"]) {
  play(legacy, command);
}
const resumed = await restore(legacy, "DI1:42:4:buy sword;equip sword;f;a");
assert.deepEqual(play(resumed, "attack"), play(legacy, "attack"));

// Seed, turns to win, forest kills, final purse. A stalled campaign or
// changed win condition must fail within the original turn count.
for (const [seed, turns, kills, gold] of [
  [0, 45, 5, 720],
  [1, 50, 6, 760],
  [42, 47, 7, 700],
  [99, 49, 7, 700],
]) {
  let app = await fresh(seed);
  play(app, "talk");
  play(app, "buy short_sword");
  let r = play(app, "equip short_sword");
  assert.equal(r.gold, 30);
  assert.match(app.view(), /Short Sword/);
  const kit = [["leather", 45], ["long_sword", 180]];
  let equip = null;
  for (let turn = 4; turn <= turns; turn++) {
    assert.equal(r.phase, "in_progress");
    let command;
    if (equip) {
      command = "equip " + equip;
      equip = null;
    } else if (r.buttons.includes("attack")) command = "attack";
    else if (r.hp < r.max_hp * 0.68 && r.gold >= 10) command = "rest";
    else if (kit.length && r.gold >= kit[0][1]) {
      [equip] = kit.shift();
      command = "buy " + equip;
    } else if (r.level >= 5) command = "dragon";
    else if (r.xp >= r.level * 40) command = "challenge";
    else command = r.fights_left ? "forest" : "nextday";
    r = play(app, command);
    if (turn % 15 === 0) app = await restore(app);
  }
  assert.deepEqual([r.phase, r.level, r.kills, r.gold, r.hp, r.dragon_slain],
    ["won", 5, kills, gold, 39, 1]);
  app = await restore(app);
  const next = play(app, "rematch");
  assert.deepEqual([next.level, next.day, next.wins, next.dragon_slain, next.prestige],
    [1, 1, 1, 0, r.prestige]);
  assert.match(app.view(), /day 27/);
  play(app, "dragon");
  assert.match(app.view(), /180\/180/);
  await restore(app);
}

const late = await fresh(42);
for (let day = 2; day <= 31; day++) {
  const r = play(late, "nextday");
  assert.equal(r.phase, day > 30 ? "lost" : "in_progress");
}
const retry = play(await restore(late), "next");
assert.deepEqual([retry.phase, retry.wins, retry.day], ["in_progress", 0, 1]);
console.log("Dragon Inn Door campaigns, scoring, legacy saves, rematches and deadline passed");
