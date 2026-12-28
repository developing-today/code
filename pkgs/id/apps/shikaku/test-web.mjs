// Usage: node pkgs/id/apps/shikaku/test-web.mjs after building the web target.
// Verifies the real Shikaku WASM module (#26170): the seed-0 winning
// route pinned in Game.roc, deterministic replay, checkpoint resume,
// tampered-snapshot rejection, and the completion record/view.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/shikaku-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// The seed-0 Normal winning route pinned in Game.roc's expect checks.
const route = "xdsssxdwwwxsxdwxssxdwwxssssxdwwwwxsssxdwwwxssxaaaaxsssxdwwxssxdddwwxsxaaaaaaxdsxddddwxssxawxsxddwxsxaaaaaaxdxdxdx";

app.reset(0);
assert.equal(app.records().app_result.outcome, "in_progress");
assert.ok(app.view().includes("SHIKAKU"));
for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
// 49 good cells x 10, plus the 500 + 10 x (45 - 30) solve bonus (Game.roc).
assert.equal(rec.score, 1140);
assert.equal(rec.presses, 30);
assert.equal(rec.clues, 15);
assert.equal(rec.app_result.app_id, "shikaku");
assert.equal(rec.app_result.outcome, "won");
assert.ok(app.view().includes("Every square is in a rectangle"));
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
for (const key of route.slice(0, 40)) app.update(1, key);
const checkpoint = app.snapshot();
for (const key of route.slice(40)) app.update(1, key);
const direct = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
for (const key of route.slice(40)) resumed.update(1, key);
assert.equal(resumed.snapshot(), direct);
assert.equal(resumed.records().app_result.outcome, "won");

// Tampered or malformed snapshots reset safely to seed 0.
app.reset(0);
const init0 = app.snapshot();
for (const bad of [`${snap}q`, "SK1104", "SK1002", "SK1", "bad", ""]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
  assert.equal(resumed.records().app_result.outcome, "in_progress");
}

console.log("shikaku web WASM verified: winning route, replay, checkpoint, tamper guard, records/view");
