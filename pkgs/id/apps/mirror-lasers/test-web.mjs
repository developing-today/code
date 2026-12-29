// Usage: node pkgs/id/apps/mirror-lasers/test-web.mjs after building the web target.
// Verifies the real Mirror Lasers WASM module (#26000): the seed-0 route
// pinned in Game.roc (only the splitter-side crystal lit until cell 2 is
// rotated), deterministic replay, checkpoint resume, tampered-snapshot
// rejection, and the completion record/view.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/mirror-lasers-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// Seed 0 opening: crystal 21 lit, puzzle unsolved (Game.roc oracle).
app.reset(0);
let rec = app.records();
assert.equal(rec.seed, 0);
assert.equal(rec.tick, 0);
assert.deepEqual(rec.lit, [21]);
assert.equal(rec.solved, false);
assert.equal(rec.app_result.app_id, "mirror-lasers");
assert.equal(rec.app_result.outcome, "in_progress");
assert.ok(app.view().includes("Legend: S source"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");
const init0 = app.snapshot();

// Rotating cell 2 routes the beam to crystal 4 and solves the stage.
app.update(1, "rotate:2");
rec = app.records();
assert.equal(rec.tick, 1);
assert.deepEqual(rec.lit, [21, 4]);
assert.equal(rec.solved, true);
assert.equal(rec.app_result.outcome, "solved");
assert.ok(app.view().includes("Solved"));
const solvedSnap = app.snapshot();

// Reset returns to the opening; replaying seed + inputs is identical.
app.update(1, "reset");
assert.equal(app.snapshot(), init0);
app.update(1, "rotate:2");
assert.equal(app.snapshot(), solvedSnap);

// Checkpoint resume matches direct execution.
app.reset(0);
app.update(1, "rotate:2");
const checkpoint = app.snapshot();
app.update(1, "rotate:12");
const direct = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
resumed.update(1, "rotate:12");
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to seed 0.
for (const bad of [`${solvedSnap}q`, "not a snapshot", "{}", ""]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
  assert.equal(resumed.records().app_result.outcome, "in_progress");
}

console.log("mirror-lasers web WASM verified: seed-0 route, replay, checkpoint, tamper guard, records/view");
