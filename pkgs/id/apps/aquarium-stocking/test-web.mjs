// Usage: node pkgs/id/apps/aquarium-stocking/test-web.mjs after building the web target.
// Verifies the real Aquarium Stocking WASM module (#26140): scripted
// calculations, records/view, replay, checkpoint resume, and
// tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/aquarium-stocking-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
const route = ["change 75 40 20", "mix 75 40 20 10"];

app.reset(0);
const rec0 = app.records();
assert.equal(rec0.app_id, "aquarium-stocking");
assert.equal(rec0.ok, true);
assert.deepEqual(rec0.lines, []);
assert.equal(snapshotBody(app.snapshot()), "");
assert.ok(app.view().includes("Aquarium Water-Change Calculator"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Golden calculation: (40-20)/40 = 50%; half of 75 L is 37.50 L.
app.update(1, route[0]);
assert.deepEqual(app.records().lines, ["Nitrate reduction: 50%", "Water change: 37.50 L"]);

// Source-water dilution: (40-20)/(40-10) = 67%; 75 * 20/30 = 50.00 L.
app.update(1, route[1]);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.ok, true);
assert.deepEqual(rec.lines, [
  "Source water: 10 ppm nitrate",
  "Effective change: 67%",
  "Water change: 50.00 L",
]);
assert.ok(snap.length > 0);
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset clears the calculation and workspace.
app.update(1, "reset");
assert.equal(snapshotBody(app.snapshot()), "");
assert.deepEqual(app.records().lines, []);

// Replaying the same inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(snapshotBody(app.snapshot()), snapshotBody(snap));

// Checkpoint resume matches direct execution.
app.reset(0);
app.update(1, route[0]);
const checkpoint = app.snapshot();
app.update(1, route[1]);
const direct = app.snapshot();
assert.equal(snapshotBody(direct), snapshotBody(snap));
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
resumed.update(1, route[1]);
assert.equal(snapshotBody(resumed.snapshot()), snapshotBody(direct));

// Malformed snapshots reset safely to the initial state.
for (const bad of ["ws1\nbad", "change 0 40 20", "bad", ""]) {
  resumed.restore(bad);
  assert.equal(snapshotBody(resumed.snapshot()), "", `expected reset for ${JSON.stringify(bad)}`);
}

// Every state must be one document, with no trailing terminal button row.
function actions() {
  const doc = JSON.parse(app.view());
  assert.equal(doc.kind, "semantic");
  assert.ok(doc.actions.every(({ label }) => label.trim()));
  return doc.actions.map(({ action }) => action);
}

app.reset(0);
for (const command of ["change 100 40 20", "mix 75 40 20 10", "series 80 40 50 2", "stock 100 40"]) {
  app.update(1, command);
  assert.equal(app.records().ok, true);
  assert.ok(!actions().includes("hint"));
  for (const line of app.records().lines) assert.ok(app.view().includes(line));
  if (command.startsWith("change")) {
    assert.ok(app.view().includes("50.00 L"));
    assert.ok(app.view().includes("0 ppm nitrate"));
  }
}

// Tank Rescue: state-aware actions, costed hint debt, oracle lock.
app.reset(0);
assert.deepEqual(actions(), ["play", "play easy", "play hard", "change 75 40 20", "reset"]);
app.update(1, "[play]");
assert.deepEqual(actions(), ["pour 10", "pour 25", "pour 50", "hint", "retry", "reset"]);
assert.ok(app.view().includes("GOAL:"));
app.update(1, "hint");
assert.ok(app.snapshot().includes("game2 1 1 1 400 3 7620 0 0 - 0 25 1 0 0"));
const locked = app.snapshot();
app.update(1, "mix 60 40 20 0");
assert.equal(snapshotBody(app.snapshot()), snapshotBody(locked));
app.update(1, "[POUR 50]");
assert.deepEqual(actions(), ["next", "retry", "play", "reset"]);
app.update(1, "reset");
assert.ok(actions().includes("change 75 40 20"));

console.log("aquarium-stocking web WASM verified: scripted calculations, replay, checkpoint, tamper guard, records/view, Tank Rescue buttons/debt/oracle-lock");
