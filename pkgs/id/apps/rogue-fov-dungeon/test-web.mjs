// Usage: node pkgs/id/apps/rogue-fov-dungeon/test-web.mjs after building the web target.
// Verifies the real Rogue FOV Dungeon WASM module (#26009): seeded init
// records/view, deterministic replay, checkpoint resume, and
// tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/rogue-fov-dungeon-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

app.reset(0);
const init0 = app.snapshot();
assert.ok(init0.startsWith("RFD1|0|"), `unexpected snapshot ${init0}`);
const rec0 = app.records();
assert.equal(rec0.app_result.app_id, "rogue-fov-dungeon");
assert.equal(rec0.app_result.outcome, "in_progress");
assert.equal(rec0.floor, 1);
assert.equal(rec0.floors, 5);
assert.equal(rec0.tick, 0);
assert.ok(app.view().includes("ROGUE FOV"));
assert.ok(app.view().includes("@"), "view must render the player glyph");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Waits always consume a tick; moves may be blocked by walls.
const route = "xxdxaxsxwx";
for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.ok(rec.tick >= 4, `expected at least the 4 wait ticks, got ${rec.tick}`);
assert.equal(rec.floor, 1);
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset returns to the seeded init.
app.update(1, "reset");
assert.equal(app.snapshot(), init0);
assert.equal(app.records().tick, 0);

// Replaying the same seed + inputs produces an identical snapshot.
app.reset(0);
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(0);
for (const key of route.slice(0, 4)) app.update(1, key);
const checkpoint = app.snapshot();
for (const key of route.slice(4)) app.update(1, key);
const direct = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const key of route.slice(4)) resumed.update(1, key);
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to seed 0.
for (const bad of [`${snap}q`, "RFD1|7|2|0000000000000000|xx", "RFD1|7|9|0000000000000000|", "RFD1", "bad", ""]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
  assert.equal(resumed.records().app_result.outcome, "in_progress");
}

console.log(`rogue-fov-dungeon web WASM verified: tick=${rec.tick} floor=${rec.floor} hp=${rec.hp} replay, checkpoint, tamper guard, records/view`);
