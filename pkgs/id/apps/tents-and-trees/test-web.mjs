// Usage: node pkgs/id/apps/tents-and-trees/test-web.mjs after building the web target.
// Verifies the real Tents and Trees WASM module (#26176): the seed-0 winning
// route pinned in Game.roc, deterministic replay, checkpoint resume,
// tampered-snapshot rejection, the completion record/view, and the
// arcade-quarter rules: paid capped hints, press-budget loss, no-refund
// undo, reset preserving difficulty, escalating next, junk notices with
// zero state change, and the verbatim Buttons row.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/tents-and-trees-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// The seed-0 Normal winning route pinned in Game.roc's expect checks.
const route = "xddxddddxaasxaaaasxdddddddxaaaaaassxddddddxaaaaaaassxddddxddsxaaaax";

app.reset(0);
assert.equal(app.records().app_result.outcome, "in_progress");
assert.ok(app.view().includes("TENTS AND TREES"));
for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.score, 620);
assert.equal(rec.presses, 12);
assert.equal(rec.trees, 12);
assert.equal(rec.hints, 0);
assert.equal(rec.app_result.app_id, "tents-and-trees");
assert.equal(rec.app_result.outcome, "won");
assert.ok(app.view().includes("Every tree has its tent!"));
assert.ok(app.view().includes("Grade: S"));
assert.ok(app.view().includes("GOAL:"));
assert.ok(app.view().includes("DANGER:"));
assert.ok(app.view().includes("Buttons: [next] [reset] [help]"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// A won game ignores further play keys; reset returns to the deal.
app.update(1, "x");
assert.equal(app.snapshot(), snap);
app.update(1, "reset");
assert.equal(app.records().app_result.outcome, "in_progress");

// Replaying the same seed + inputs produces an identical snapshot.
app.reset(0);
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(0);
for (const key of route.slice(0, 30)) app.update(1, key);
const checkpoint = app.snapshot();
for (const key of route.slice(30)) app.update(1, key);
const direct = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const key of route.slice(30)) resumed.update(1, key);
assert.equal(resumed.snapshot(), direct);
assert.equal(resumed.records().app_result.outcome, "won");

// Tampered or malformed snapshots reset safely to seed 0.
app.reset(0);
const init0 = app.snapshot();
for (const bad of [`${snap}q`, "TT1104", "TT1002", "TT1", "bad", ""]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
  assert.equal(resumed.records().app_result.outcome, "in_progress");
}

// Junk commands notice with zero state change; Buttons labels type verbatim.
app.reset(0);
const fresh = app.snapshot();
assert.ok(app.view().includes("Buttons: [w] [a] [s] [d] [x] [f] [hint] [v] [reset] [help]"));
app.update(1, "bogus");
assert.equal(app.snapshot(), fresh);
assert.ok(app.view().includes("Unknown command"));
app.update(1, "w");
assert.equal(app.snapshot(), fresh);
assert.ok(app.view().includes("Edge of the board"));
app.update(1, "[Hint]");
assert.equal(app.records().hints, 1);
assert.equal(app.records().presses, 1);
app.update(1, "x");
app.update(1, "undo");
assert.equal(app.records().presses, 2, "undo must not refund presses");
assert.equal(app.records().hints, 1, "undo must not refund hints");

// Hints are capped at three; the fourth refuses without state change.
app.reset(0);
for (const key of "hxhxhx") app.update(1, key);
const hintedSnap = app.snapshot();
app.update(1, "hint");
assert.equal(app.snapshot(), hintedSnap);
assert.ok(app.view().includes("No hints left"));

// Press-budget loss: 72 presses unsolved loses with grade F; undo cannot
// un-lose, reset preserves difficulty, next escalates to Hard.
app.reset(0);
for (let i = 0; i < 72; i++) app.update(1, "x");
assert.equal(app.records().app_result.outcome, "lost");
assert.ok(app.view().includes("Grade: F"));
assert.ok(app.view().includes("Buttons: [next] [reset] [help]"));
const lostSnap = app.snapshot();
app.update(1, "undo");
assert.equal(app.snapshot(), lostSnap);
assert.equal(app.records().app_result.outcome, "lost");
app.update(1, "next");
assert.equal(app.records().difficulty, 3);
assert.equal(app.records().app_result.outcome, "in_progress");
app.update(1, "x");
app.update(1, "reset");
assert.equal(app.records().difficulty, 3, "reset preserves difficulty");

// Next after a win escalates one difficulty.
app.reset(0);
for (const key of route) app.update(1, key);
app.update(1, "next");
assert.equal(app.records().difficulty, 3);
assert.equal(app.records().app_result.outcome, "in_progress");

console.log("tents-and-trees web WASM verified: winning route, replay, checkpoint, tamper guard, records/view, hints/budget/undo/reset/next/junk");
