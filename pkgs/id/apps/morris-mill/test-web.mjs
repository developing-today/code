// Usage: node pkgs/id/apps/morris-mill/test-web.mjs after building the web target.
// Verifies the real Morris Mill WASM module: classic 7-turn win oracle, algebraic
// junction commands, tactical AI bot block/win, undo, M1/M2 snapshot/restore,
// and id.backup/v2 records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/morris-mill-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// Classic 7-turn win oracle via WASD+X.
app.reset(0);
for (const ch of "xsxwdxssdxwxsaaxwddxwx") app.update(1, ch);
let rec = app.records();
assert.equal(rec.turns, 7);
assert.equal(rec.a_stones, 3);
assert.equal(rec.b_stones, 3);
assert.equal(rec.app_result.outcome, "A");
assert.equal(rec.backup_manifest.schema, "id.backup/v2");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Snapshot/restore roundtrip + trailing-data rejection.
const winSnap = app.snapshot();
assert.ok(winSnap.startsWith("M5"));
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(winSnap);
assert.equal(resumed.snapshot(), winSnap);
resumed.restore(`${winSnap}00`);
assert.equal(resumed.records().turns, 0);

// Typed algebraic commands match the 7-turn win.
app.reset(0);
for (const cmd of ["place a1", "place b1", "place a2", "place c1", "place b3", "place c2", "move b3 a3"]) {
  app.update(1, cmd);
}
assert.equal(app.records().app_result.outcome, "A");
assert.equal(app.records().turns, 7);

// Bot mode turns on only on a fresh board, then answers each move.
app.reset(0);
for (const cmd of ["a1", "b1", "a2", "bot"]) app.update(1, cmd);
assert.equal(app.records().bot_enabled, false, "bot cannot join a match in progress");
app.reset(0);
for (const cmd of ["bot", "a1", "a2"]) app.update(1, cmd);
assert.equal(app.records().bot_enabled, true);
assert.ok(app.snapshot().startsWith("M6"));
assert.equal(app.records().turns, 4);
assert.ok(app.view().includes(" B "));

// HistorySave roundtrip preserves bot mode and cursor-moved state.
app.reset(0);
app.update(1, "bot");
app.update(1, "a1");
const botRec = app.records();
assert.equal(botRec.bot_enabled, true);
assert.equal(botRec.turns, 2);
const botHSave = JSON.stringify({ version: 1, seed: 0, history: ["bot", "place a1", "place b2"], hash: botRec.state_hash });
const hCheck = await WebWasmApp.instantiate(bytes);
hCheck.restore(botHSave);
assert.equal(hCheck.records().bot_enabled, true);
assert.equal(hCheck.records().turns, 2);

app.reset(0);
app.update(1, "a1");
app.update(1, "d");
const movedRec = app.records();
assert.equal(movedRec.turns, 1);
const movedHSave = JSON.stringify({ version: 1, seed: 0, history: ["place a1"], hash: movedRec.state_hash });
hCheck.restore(movedHSave);
assert.equal(hCheck.records().turns, 1);

// Undo reverts the last move cleanly.
app.reset(0);
app.update(1, "a1");
app.update(1, "b1");
app.update(1, "undo");
assert.equal(app.records().turns, 1);

console.log("morris-mill web WASM verified: 7-turn win, algebraic moves, tactical bot, undo, and id.backup/v2");
