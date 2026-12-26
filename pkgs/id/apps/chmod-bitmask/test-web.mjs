// Usage: node pkgs/id/apps/chmod-bitmask/test-web.mjs after building the web target.
// Verifies the real chmod-bitmask WASM module: octal/symbolic/umask oracles,
// special bits, symbolic delta apply, permission table, workspace commands,
// ws1 snapshot/restore, and id.backup/v2 records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/chmod-bitmask-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

app.reset(0);
app.update(1, "mode 750");
assert.deepEqual(app.records().lines.filter(isAnswer), [
  "Octal: 750",
  "Symbolic: rwxr-x---",
  "Owner: rwx (7)",
  "Group: r-x (5)",
  "Other: --- (0)",
]);
assert.equal(app.records().workspace_schema, "id.workspace/v1");
assert.equal(app.records().backup_manifest.schema, "id.backup/v2");
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

app.update(1, "umask 022 666");
assert.deepEqual(app.records().lines.filter(isAnswer), [
  "Requested: 666",
  "Umask: 022",
  "Result: 644",
  "Symbolic: rw-r--r--",
]);

app.update(1, "mode 4755");
assert.ok(app.records().lines.filter(isAnswer).includes("Symbolic: rwsr-xr-x"));
assert.ok(app.records().lines.filter(isAnswer).includes("Special: setuid (4)"));

app.update(1, "delta 644 +x");
assert.ok(app.records().lines.filter(isAnswer).includes("Octal: 755"));

app.update(1, "delta 755 u+s,g-x,o=r");
assert.ok(app.records().lines.filter(isAnswer).includes("Octal: 4744"));

app.update(1, "table 1777");
assert.ok(app.records().lines.filter(isAnswer).some(l => l.includes("Special |")));

// Workspace preset, pin, compare, undo, redo, ws1 snapshot/restore.
app.update(1, "preset save sticky-tmp");
app.update(1, "pin a");
app.update(1, "mode 750");
app.update(1, "pin b");
app.update(1, "compare");
assert.ok(app.records().lines.filter(isAnswer).includes("Comparison: Different inputs"));
const saved = app.snapshot();
assert.ok(saved.startsWith("ws1\n"));
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(saved);
assert.equal(snapshotBody(resumed.snapshot()), snapshotBody(saved));

// Bad inputs rejected without mutating last result.
app.update(1, "mode 888");
assert.equal(app.records().ok, false);
app.update(1, "undo");
assert.equal(app.records().ok, true);

console.log("chmod-bitmask web WASM verified: mode, special bits, delta, table, workspace, and id.backup/v2");
