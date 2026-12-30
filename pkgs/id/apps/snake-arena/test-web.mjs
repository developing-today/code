// Usage: node pkgs/id/apps/snake-arena/test-web.mjs after building the web target.
// Verifies the real Snake Arena WASM module (#26001): a scripted
// deterministic session, records/view, replay, checkpoint resume, and
// tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp, parseTickIntervals } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/snake-arena-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
const route = ["tick", "east", "tick", "north", "tick", "tick", "west", "tick", "tick", "south", "tick"];

app.reset(17);
const rec0 = app.records();
assert.equal(rec0.app_result.outcome, "in_progress");
assert.equal(rec0.outcome, "playing");
assert.equal(rec0.round, 1);
assert.equal(rec0.ticks, 0);
assert.ok(app.view().includes("SNAKE ARENA  R1"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// A host subscription must survive the real integer-only interval parser.
assert.deepEqual(parseTickIntervals(app.wants()), [400]);
app.update(0, JSON.stringify({ cap: "time.tick", interval: 400, now: 400 }));
assert.equal(app.records().ticks, 1);
app.reset(17);

for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.app_result.app_id, "snake-arena");
assert.equal(rec.round, 1);
assert.ok(rec.ticks > 0);
assert.ok(["playing", "player_won", "rival_won", "draw"].includes(rec.outcome));
assert.ok(app.snapshot().startsWith("SA3|"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset returns to the initial state for the same seed.
app.update(1, "reset");
assert.equal(app.records().app_result.outcome, "in_progress");
app.reset(17);
const initSnap = app.snapshot();
assert.equal(app.snapshot(), initSnap);

// Replaying the same seed + inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(17);
for (const key of route.slice(0, 5)) app.update(1, key);
const checkpoint = app.snapshot();
for (const key of route.slice(5)) app.update(1, key);
const direct = app.snapshot();
assert.equal(direct, snap);
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const key of route.slice(5)) resumed.update(1, key);
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to seed 0.
app.reset(0);
const init0 = app.snapshot();
for (const bad of [`${snap}q`, ...["SA3", "SA3|bad", "SA2", "bad", ""]]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
}

console.log("snake-arena web WASM verified: scripted session, replay, checkpoint, tamper guard, records/view");
