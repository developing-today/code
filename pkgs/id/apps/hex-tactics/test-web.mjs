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

// 3-round shrine hold victory, including closing and reopening after each action.
app.reset(4);
let resumedMatch = await WebWasmApp.instantiate(bytes);
resumedMatch.restore(app.snapshot());
for (const cmd of ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"]) {
  app.update(1, cmd);
  resumedMatch.update(1, cmd);

  const uninterrupted = app.snapshot();
  assert.equal(resumedMatch.snapshot(), uninterrupted);
  const nextGuest = await WebWasmApp.instantiate(bytes);
  nextGuest.restore(resumedMatch.snapshot());
  assert.equal(nextGuest.snapshot(), uninterrupted);
  assert.deepEqual(nextGuest.records(), app.records());
  assert.equal(nextGuest.view(), app.view());
  resumedMatch = nextGuest;
}
assert.equal(resumedMatch.records().app_result.outcome, "A");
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

// Pause, Help, Esc, preview, MML, cues, scene, stage escalation, and overflow-safe restore.
app.reset(4);
app.update(1, "preview 1,1");
rec = app.records();
assert.equal(rec.music.theme, "tactics");
assert.ok(typeof rec.mml === "string" && rec.mml.length > 0);
assert.ok(Array.isArray(rec.audio_cues));
assert.equal(rec.scene.w, 15);
assert.equal(rec.scene.h, 15);
assert.ok(Array.isArray(rec.scene.layers) && rec.scene.layers.length === 1);
assert.ok(Array.isArray(rec.scene.entities) && rec.scene.entities.length === 6);
assert.ok(Array.isArray(rec.scene.beams) && rec.scene.beams.length >= 2);
assert.deepEqual(app.wants(), { subscribe: [], requests: [] });

app.update(1, "p");
assert.equal(app.records().paused, true);
assert.deepEqual(app.wants(), { subscribe: [], requests: [] });
const pausedSnap = app.snapshot();
app.update(1, "move 1,1 0,0");
assert.equal(app.records().hp_a, 10);
app.update(1, "?");
assert.equal(app.records().show_help, true);
assert.deepEqual(app.wants(), { subscribe: [], requests: [] });
assert.ok(app.view().includes("HEX TACTICS HELP"));
assert.ok(!app.view().includes("\x1b"));
app.update(1, "Escape");
assert.equal(app.records().show_help, false);
assert.equal(app.records().paused, true);
app.update(1, "\x1b");
assert.equal(app.records().paused, false);
assert.ok(!app.snapshot().toLowerCase().includes("escape"));
assert.ok(pausedSnap.length > 0);

// Overflow / negative restore safety.
app.restore('{"version":1,"seed":99999999999999999999,"history":[],"hash":"0"}');
assert.equal(app.records().seed, 0);
app.restore('{"version":1,"seed":-5,"history":[],"hash":"0"}');
assert.equal(app.records().seed, 0);

// Stage 2 & 3 selection, H1/H2/H3 save roundtrips & turn-1 UI tolerance.
app.reset(4);
app.update(1, "stage 2");
assert.equal(app.records().stage, 2);
assert.equal(app.records().hp_b, 11);
app.update(1, "reset");
const s2ResetSnap = app.snapshot();
resumed.restore(s2ResetSnap);
assert.equal(resumed.records().seed, 4);
assert.equal(resumed.records().stage, 2);
assert.equal(resumed.records().hp_b, 11);

app.reset(4);
app.update(1, "bot");
app.update(1, "reset");
const botResetSnap = app.snapshot();
resumed.restore(botResetSnap);
assert.equal(resumed.records().seed, 4);
assert.equal(resumed.records().bot_enabled, true);

app.reset(4);
app.update(1, "stage 2");
app.update(1, "bot");
app.update(1, "reset");
const bothResetSnap = app.snapshot();
resumed.restore(bothResetSnap);
assert.equal(resumed.records().seed, 4);
assert.equal(resumed.records().stage, 2);
assert.equal(resumed.records().bot_enabled, true);
assert.equal(resumed.records().hp_b, 11);

app.reset(4);
for (const cmd of ["move 1,1 0,0", "end", "end", "end", "end", "end", "end", "next"]) {
  app.update(1, cmd);
}
const nextSnap = app.snapshot();
resumed.restore(nextSnap);
assert.equal(resumed.records().seed, 5);
assert.equal(resumed.records().stage, 2);
assert.equal(resumed.records().hp_b, 11);

app.reset(4);
app.update(1, "move 1,1 0,0");
app.update(1, "preview 1,1");
const emptyPvSnap = app.snapshot();
resumed.restore(emptyPvSnap);
assert.equal(resumed.records().seed, 4);
assert.equal(resumed.records().history_length, 2);

app.reset(4);
app.update(1, "?");
app.update(1, "Escape");
app.update(1, "stage 2");
assert.equal(app.records().stage, 2);

app.reset(4);
app.update(1, "stage 3");
assert.equal(app.records().stage, 3);
assert.equal(app.records().hp_b, 12);

console.log("hex-tactics web WASM verified: rules, stages, shrine win, bot, pause/help/Esc, MML/cues/scene, HistorySave, and id.backup/v2");
