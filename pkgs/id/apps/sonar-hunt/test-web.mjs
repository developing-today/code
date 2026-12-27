// Usage: node pkgs/id/apps/sonar-hunt/test-web.mjs after building the web target.
// Verifies the real Sonar Hunt WASM module (#26106): a scripted
// deterministic session, records/view, replay, checkpoint resume, and
// tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/sonar-hunt-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
const route = ["d", "d", "x", "s", "x", "a", "z", "w", "x"];

app.reset(0);
const rec0 = app.records();
assert.equal(rec0.app_result.outcome, "in_progress");
assert.equal(rec0.mode, "solo");
assert.equal(rec0.charges, 14);
assert.equal(rec0.solo_hp, 2);
assert.equal(rec0.last_band, "NONE");
assert.ok(app.view().includes("SONAR HUNT [SOLO]"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.app_result.app_id, "sonar-hunt");
assert.equal(rec.app_result.outcome, "in_progress");
assert.equal(rec.phase, "in_progress");
assert.equal(rec.mode, "solo");
assert.equal(rec.charges, 14);
assert.ok(rec.tick >= 3);
assert.notEqual(rec.last_band, "NONE");
assert.ok(app.snapshot().startsWith("SH1|"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset returns to the initial state for the same seed.
app.update(1, "reset");
assert.equal(app.records().app_result.outcome, "in_progress");
app.reset(0);
const initSnap = app.snapshot();
assert.equal(app.snapshot(), initSnap);

// Replaying the same seed + inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(0);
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
for (const bad of [`${snap}q`, ...["SH1", "SH1|bad", "bad", ""]]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
}

console.log("sonar-hunt web WASM verified: scripted session, replay, checkpoint, tamper guard, records/view");
