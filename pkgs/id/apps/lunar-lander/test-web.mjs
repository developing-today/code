// Usage: node pkgs/id/apps/lunar-lander/test-web.mjs after building the web target.
// Verifies the real Lunar Lander WASM module (#25997): a scripted
// deterministic session, records/view, replay, checkpoint resume, and
// tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp, parseTickIntervals } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/lunar-lander-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
// Oracle trace from game/Game.roc: thrust/coast toggles around fixed ticks.
const route = ["thrust", "tick", "tick", "coast", "tick", "tick", "thrust", "tick"];

app.reset(41);
const rec0 = app.records();
assert.equal(rec0.app_id, "lunar-lander");
assert.equal(rec0.app_result.outcome, "in_progress");
assert.equal(rec0.outcome, "flying");
assert.equal(rec0.stage, 1);
assert.equal(rec0.ticks, 0);
assert.ok(app.view().includes("LUNAR LANDER  Stage 1/"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// A 100 ms clock event advances six fixed 60 Hz physics steps.
assert.deepEqual(parseTickIntervals(app.wants()), [100]);
app.update(0, JSON.stringify({ cap: "time.tick", interval: 100, now: 100 }));
assert.equal(app.records().ticks, 6);
app.reset(41);

for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.app_result.app_id, "lunar-lander");
assert.equal(rec.outcome, "flying");
// Each thrust or coast also advances six ticks: 3 x 6 + 5 manual ticks.
assert.equal(rec.ticks, 23);
assert.ok(snap.startsWith("LL2|41|23|1|"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset returns to the initial state for the same seed.
app.update(1, "reset");
assert.equal(app.records().ticks, 0);
app.reset(41);
const initSnap = app.snapshot();
assert.equal(app.snapshot(), initSnap);

// Replaying the same seed + inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(41);
for (const key of route.slice(0, 4)) app.update(1, key);
const checkpoint = app.snapshot();
for (const key of route.slice(4)) app.update(1, key);
const direct = app.snapshot();
assert.equal(direct, snap);
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const key of route.slice(4)) resumed.update(1, key);
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to seed 0.
app.reset(0);
const init0 = app.snapshot();
for (const bad of [`${snap}q`, ...["LL2", "LL2|bad", "bad", ""]]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
}

console.log("lunar-lander web WASM verified: scripted session, replay, checkpoint, tamper guard, records/view");
