// Usage: node pkgs/id/apps/wallpaper-rolls/test-web.mjs after building the web target.
// Oracle: the worked example's roll count is the hand calculation recorded in
// README.md (7 rolls by area, 8 by 2.93 m drops), not a number read back from
// the app. The test drives the built WASM through the same commands a shell
// sends and recomputes rolls, covered area and leftover independently.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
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

assert.deepEqual(app.records().lines, [], "a fresh instance has no results");

// The worked example: 14.00 m of wall at 2.40 m, 0.53 m wide rolls 10.05 m
// long, one 0.53 m repeat and a 1.50 sq m window.
app.update(1, "example");
const example = app.records();
assert.equal(example.ok, true);
assert.deepEqual(
  example.lines,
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
    record.lines[0],
    truth.rolls === 1 ? "Buy 1 roll" : `Buy ${truth.rolls} rolls`,
    line,
  );
  assert.equal(record.lines[2], `Covered area: ${twoDp(truth.covered)} sq m`, line);
  assert.equal(record.lines[3], `Roll coverage: ${twoDp(truth.available)} sq m`, line);
  assert.equal(record.lines[4], `Left over: ${twoDp(truth.left)} sq m`, line);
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
  assert.deepEqual(refused.lines, [], line);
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
assert.deepEqual(app.records().lines, []);

console.log(
  `Wallpaper Rolls web WASM: worked example (${worked.rolls} rolls and ${cases.length} independent cases) matched; ${refusals.length} refusals kept prior state`,
);
