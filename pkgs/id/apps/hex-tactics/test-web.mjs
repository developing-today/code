// Usage: node pkgs/id/apps/hex-tactics/test-web.mjs after building the web target.
// Exercises the real Hex Tactics WASM module: geometry/terrain seed parity,
// illegal move rejection, 3-round shrine hold victory, bot execution,
// HistorySave snapshot/restore, tamper rejection, and id.backup/v2 records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/hex-tactics-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// Initial state at seed 4: hill at (1,-1), forest at (-1,1), 6 units (10 HP each).
app.reset(4);
let rec = app.records();
assert.equal(rec.app_id, "hex-tactics");
assert.equal(rec.round, 1);
assert.equal(rec.turn, "A");
assert.equal(rec.hp_a, 10);
assert.equal(rec.hp_b, 10);
assert.equal(rec.outcome, "in_progress");
assert.equal(rec.app_result.result_kind, "match");
assert.equal(rec.backup_manifest.schema, "id.backup/v2");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Illegal moves leave state unchanged.
const beforeSnap = app.snapshot();
app.update(1, "move 0,2 0,0"); // infantry cannot move 2
assert.equal(app.snapshot(), beforeSnap);
app.update(1, "move 0,2 -1,2"); // occupied by friendly archer
assert.equal(app.snapshot(), beforeSnap);
app.update(1, "move 0,2 0,4"); // off-board
assert.equal(app.snapshot(), beforeSnap);

// Rider captures shrine (0,0) in 1 move (distance 2).
app.update(1, "move 1,1 0,0");
rec = app.records();
assert.equal(rec.history_length, 1);
assert.ok(app.view().includes("Ar"));

// Snapshot/restore roundtrip matches exactly; tampered snapshot resets cleanly.
const saved = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(saved);
assert.equal(resumed.snapshot(), saved);
assert.equal(resumed.view(), app.view());

resumed.restore('{"version":1,"seed":4,"history":["move 1,1 0,0"],"hash":"0"}');
assert.equal(resumed.records().history_length, 0);
assert.equal(resumed.records().round, 1);

// 3-round shrine hold victory.
app.reset(4);
for (const cmd of ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"]) {
  app.update(1, cmd);
}
rec = app.records();
assert.equal(rec.shrine_holder, "A");
assert.equal(rec.shrine_hold, 3);
assert.equal(rec.outcome, "A");
assert.equal(rec.app_result.outcome, "A");

// Bot mode: toggle on and advance turns deterministically.
app.reset(5);
app.update(1, "move 1,1 0,0");
app.update(1, "bot");
assert.equal(app.records().bot_enabled, true);
app.update(1, "end");
rec = app.records();
assert.equal(rec.round, 2);
assert.equal(rec.turn, "A");
assert.ok(app.view().includes("vs Bot"));

console.log("hex-tactics web WASM verified: rules, shrine win, bot, HistorySave, and id.backup/v2");
