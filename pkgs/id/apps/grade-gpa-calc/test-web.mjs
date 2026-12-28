// Usage: node pkgs/id/apps/grade-gpa-calc/test-web.mjs after building the web target.
// Verifies the real grade-gpa-calc WASM module: needed/gpa oracles, plus/minus
// grades, cumulative GPA combiner, target solver, workspace commands, ws1
// snapshot/restore, id.backup/v2 records, and the challenge campaign
// (capitalised button labels, paid hints, undo that cannot refund).
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/grade-gpa-calc-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

app.reset(0);
app.update(1, "needed 82 40 90");
assert.deepEqual(app.records().lines, [
  "Needed on final: 102.0%",
  "Above 100%: the target is out of reach even with a perfect final.",
]);
assert.equal(app.records().workspace_schema, "id.workspace/v1");
assert.equal(app.records().backup_manifest.schema, "id.backup/v2");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

app.update(1, "needed 82 40 86");
assert.deepEqual(app.records().lines, ["Needed on final: 92.0%"]);

app.update(1, "gpa A 3 B 4");
assert.deepEqual(app.records().lines, [
  "Credits: 7",
  "Quality points: 24.0",
  "GPA: 3.43",
]);

app.update(1, "gpa A- 3 B+ 3 B- 4");
assert.deepEqual(app.records().lines, [
  "Credits: 10",
  "Quality points: 31.8",
  "GPA: 3.18",
]);

app.update(1, "cumul 3.50 60 A 3 B+ 3");
assert.deepEqual(app.records().lines, [
  "Term GPA: 3.65 (6 cr)",
  "Total credits: 66",
  "Cumulative GPA: 3.51",
]);

app.update(1, "target 3.40 60 15 3.50");
assert.deepEqual(app.records().lines, [
  "Required term GPA: 3.90",
  "Status: Achievable",
  "Total credits after term: 75",
]);

// Workspace preset, pin, compare, undo, redo, ws1 snapshot/restore.
app.update(1, "preset save fall-goal");
app.update(1, "pin a");
app.update(1, "gpa A 4");
app.update(1, "pin b");
app.update(1, "compare");
assert.ok(app.records().lines.includes("Comparison: Different inputs"));
const saved = app.snapshot();
assert.ok(saved.startsWith("ws1\n"));
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(saved);
assert.equal(snapshotBody(resumed.snapshot()), snapshotBody(saved));

// Bad inputs rejected cleanly.
app.update(1, "gpa E 3");
assert.equal(app.records().ok, false);
app.update(1, "undo");
assert.equal(app.records().ok, true);

// Challenge campaign: state-aware button labels verbatim, hint/undo
// cannot refund, quit advances the layout so answers cannot replay.
app.reset(0);
assert.ok(app.view().includes("Buttons: [Play] [Example] [Reset] [Help]"));
assert.ok(!app.view().includes("[Answer]"), "no dead Answer button while idle");
app.update(1, "Play");
assert.ok(app.view().includes("Job 1/8"));
assert.ok(app.view().includes("Buttons: [Answer] [+] [+10] [+100] [Hint] [Quit] [Reset] [Help]"));
assert.ok(!app.view().includes("[Play]"), "no dead Play button mid-job");
app.update(1, "Answer 1");
app.update(1, "Hint");
app.update(1, "Undo");
assert.ok(app.view().includes("Hints: 1/3"), "undo must not refund a paid hint");
assert.ok(app.view().includes("Tries: 2"), "undo must not refund a spent try");
app.update(1, "answer 70 junk");
assert.ok(app.view().includes("Tries: 2"), "junk input must not spend a try");
app.update(1, "Quit");
assert.ok(!app.view().includes("Job 1/8"));
app.update(1, "Play");
assert.ok(app.view().includes("Layout: 2/4"), "quit must advance the layout");
app.update(1, "Answer 70");
assert.ok(app.view().includes("Tries: 2"), "the old layout's answer must not clear the new layout");

console.log("grade-gpa-calc web WASM verified: needed, gpa, plus/minus, cumul, target, workspace, campaign, and id.backup/v2");
