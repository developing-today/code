// Usage: node pkgs/id/apps/yarn-yardage-scaler/test-web.mjs after building the web target.
// Verifies the real Yarn Yardage WASM module (#26134): scripted calculations,
// records/view, replay, checkpoint resume, and tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/yarn-yardage-scaler-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
const route = ["example", "scale 500 dk dk 100 40"];

app.reset(0);
const rec0 = app.records();
assert.equal(rec0.app_id, "yarn-yardage-scaler");
assert.equal(rec0.ok, true);
assert.deepEqual(rec0.lines.filter(isAnswer), []);
assert.equal(snapshotBody(app.snapshot()), "");
assert.ok(app.view().includes("Yarn Yardage & Substitution Scaler"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Worked example: 7 skeins, 1050 m purchased, 350 g, gauge risk flagged.
app.update(1, route[0]);
assert.deepEqual(app.records().lines.filter(isAnswer), [
  "Buy 7 skeins",
  "Purchased yardage: 1050 m",
  "Total project weight: 350 g",
  "Gauge risk: DK substituted for Worsted; swatch before using.",
]);

app.update(1, route[1]);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.ok, true);
assert.deepEqual(rec.lines.filter(isAnswer), [
  "Buy 5 skeins",
  "Purchased yardage: 500 m",
  "Total project weight: 200 g",
  "No yarn-weight mismatch.",
]);
assert.equal(snapshotBody(snap), route[1]);
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset clears the accepted calculation.
app.update(1, "reset");
assert.equal(snapshotBody(app.snapshot()), "");
assert.deepEqual(app.records().lines.filter(isAnswer), []);

// Replaying the same inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(0);
app.update(1, route[0]);
const checkpoint = app.snapshot();
app.update(1, route[1]);
const direct = app.snapshot();
assert.equal(direct, snap);
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
resumed.update(1, route[1]);
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to the initial state.
for (const bad of [`${snapshotBody(snap)}q`, ...["scale bad", "bad", ""]]) {
  resumed.restore(bad);
  assert.equal(snapshotBody(resumed.snapshot()), "", `expected reset for ${JSON.stringify(bad)}`);
}

console.log("yarn-yardage-scaler web WASM verified: scripted calculations, replay, checkpoint, tamper guard, records/view");
