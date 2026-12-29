// Usage: node pkgs/id/apps/wallpaper-rolls/test-web.mjs after building the web target.
// Oracle: the worked example's roll count is the hand calculation recorded in
// README.md (7 rolls by area, 8 by 2.93 m drops), not a number read back from
// the app. The test drives the built WASM through the same commands a shell
// sends and recomputes rolls, covered area and leftover independently.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(
  new URL("./web/wallpaper-rolls-web.wasm", import.meta.url),
);

// Independent reference. Lengths are hundredths of a metre, opening areas
// hundredths of a square metre, so areas below are hundredths of a square
// metre as well.
function plan(length, height, width, roll, repeat, openings) {
  const covered = (length * height) / 100 - openings;
  const rollArea = (roll * width) / 100;
  const drops = Math.ceil(length / width);
  const strip = drops * (height + repeat);
  const rolls = Math.max(Math.ceil(strip / roll), Math.ceil(covered / rollArea));
  const available = rolls * rollArea;
  return { rolls, covered, available, left: available - covered };
}

const twoDp = (hundredths) => (Math.floor(hundredths + 0.5) / 100).toFixed(2);

const app = await WebWasmApp.instantiate(bytes);
const update = (line) => {
  app.update(1, line);
  return app.records();
};

assert.deepEqual(app.records().lines.filter(isAnswer), [], "a fresh instance has no results");

// The worked example: 14.00 m of wall at 2.40 m, 0.53 m wide rolls 10.05 m
// long, one 0.53 m repeat and a 1.50 sq m window.
app.update(1, "example");
const example = app.records();
assert.equal(example.ok, true);
assert.deepEqual(
  example.lines.filter(isAnswer),
  [
    "Buy 8 rolls",
    "Drops: 27 at 2.93 m",
    "Covered area: 32.10 sq m",
    "Roll coverage: 42.61 sq m",
    "Left over: 10.51 sq m",
  ],
  "the worked example is the hand calculation, not a reading of the app",
);
const worked = plan(1400, 240, 53, 1005, 53, 150);
assert.equal(worked.rolls, 8, "7 rolls by area, 8 by drops of 2.93 m");
assert.equal(Math.ceil(321000 / (1005 * 53)), 7);
assert.equal(Math.ceil(1400 / 53), 27);

const cases = [
  ["roll 10.6 2.4 0.53 10.05 0 0", 1060, 240, 53, 1005, 0, 0],
  ["roll 10.6 2.4 0.53 10.05 0.53 0", 1060, 240, 53, 1005, 53, 0],
  ["roll 2 3 0.53 10.05 0 4", 200, 300, 53, 1005, 0, 400],
  ["roll 0.01 0.01 0.01 0.01 0 0.00", 1, 1, 1, 1, 0, 0],
  ["roll 100 2.4 0.53 10.05 0.53 0", 10000, 240, 53, 1005, 53, 0],
];
for (const [line, length, height, width, roll, repeat, openings] of cases) {
  const truth = plan(length, height, width, roll, repeat, openings);
  const record = update(line);
  assert.equal(record.ok, true, line);
  assert.equal(
    record.lines.filter(isAnswer)[0],
    truth.rolls === 1 ? "Buy 1 roll" : `Buy ${truth.rolls} rolls`,
    line,
  );
  assert.equal(record.lines.filter(isAnswer)[2], `Covered area: ${twoDp(truth.covered)} sq m`, line);
  assert.equal(record.lines.filter(isAnswer)[3], `Roll coverage: ${twoDp(truth.available)} sq m`, line);
  assert.equal(record.lines.filter(isAnswer)[4], `Left over: ${twoDp(truth.left)} sq m`, line);
}

// Refusals leave the last good plan untouched.
update("roll 14 2.4 0.53 10.05 0.53 1.5");
const before = app.snapshot();
const refusals = [
  "roll 0 2.4 0.53 10.05 0.53 0",
  "roll 14 2.4 0.53 10.05 0.53 33.6",
  "roll 14 2.4 0.53 10.05 x 0",
  "roll 14 2.4 0.53 10.05 0.53",
  "paint 14 2.4 0.53 10.05 0.53 1.5",
];
for (const line of refusals) {
  const refused = update(line);
  assert.equal(refused.ok, false, line);
  assert.deepEqual(refused.lines.filter(isAnswer), [], line);
  assert.equal(snapshotBody(app.snapshot()), snapshotBody(before), `${line} kept the prior plan`);
}

// A snapshot round-trips the plan byte for byte.
update("roll 14 2.4 0.53 10.05 0.53 1.5");
assert.equal(app.records().ok, true);
const saved = app.snapshot();
assert.equal(snapshotBody(saved), "roll 14.00 2.40 0.53 10.05 0.53 1.50");
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(saved);
assert.equal(snapshotBody(resumed.snapshot()), snapshotBody(saved));
assert.deepEqual(resumed.records(), app.records());
assert.equal(resumed.view(), app.view());

// Reset returns a fresh instance.
app.update(1, "reset");
assert.equal(snapshotBody(app.snapshot()), "");
assert.deepEqual(app.records().lines.filter(isAnswer), []);

// Arcade: restore a canonical set-1 room (seed 0, answers 5, 6, 8, 11,
// 15 by the hand calculation in core/App.roc) and play it button-only:
// adjust the guess with up/up5/down and submit. The calculator is
// locked mid-room, so it cannot be used as an oracle for the room.
const game = await WebWasmApp.instantiate(bytes);
game.restore("ch1 1 0 0 0 3 0 0 0 0 1 0 0");
assert.match(game.view(), /GOAL: clear 5 rooms/);
assert.match(game.view(), /Buttons: \[down5\] \[down\] \[up\] \[up5\] \[submit\] \[hint\] \[quit\] \[help\]/);
const locked = (() => {
  game.update(1, "roll 10.6 2.4 0.53 10.05 0 0");
  return game.records();
})();
assert.equal(locked.ok, false, "calculator locked mid-room");
for (const line of [
  "up", "up", "up", "up", "submit", // guess 5
  "up", "submit", // 6
  "up", "up", "submit", // 8
  "up", "up", "up", "submit", // 11
  "up5", "down", "submit", // 15
]) {
  game.update(1, line);
}
assert.match(game.records().lines.filter(isAnswer).join("\n"), /YOU WIN! All 5 rooms cleared\. Score: 700 Grade: S/);
assert.match(game.view(), /Buttons: \[next\] \[example\] \[help\] \[reset\]/);
// The snapshot's first line is the run; a #status line after it keeps the message.
assert.equal(game.snapshot().split("\n")[0], "ch1 1 5 700 0 3 1 1 0 5 15 0 0");

// Button-only lose: submitting guess 1 three times spends all 3 lives
// (and 25 debt per wrong answer at score 0); next retries the same set
// unbanked with the debt kept plus 25 retry debt.
// A legacy 10-field snapshot still restores into the same room.
const losing = await WebWasmApp.instantiate(bytes);
losing.restore("ch1 1 0 0 0 3 0 0 0 0");
for (const line of ["submit", "submit", "submit"]) {
  losing.update(1, line);
}
assert.match(losing.records().lines.join("\n"), /GAME OVER - out of lives\. Score: 0 Grade: F/);
assert.equal(snapshotBody(losing.snapshot()), "ch1 1 0 0 0 0 1 0 0 0 1 0 75");
losing.update(1, "next");
assert.equal(snapshotBody(losing.snapshot()), "ch1 1 0 0 0 3 0 0 0 0 1 0 100");

console.log(
  `Wallpaper Rolls web WASM: worked example (${worked.rolls} rolls and ${cases.length} independent cases) matched; ${refusals.length} refusals kept prior state; button-only win (700, grade S) and lose/retry paths matched`,
);
