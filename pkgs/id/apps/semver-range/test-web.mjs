// Usage: node pkgs/id/apps/semver-range/test-web.mjs after building the web target.
// Verifies the real SemVer Range WASM module (#26055): scripted checks,
// records/view, replay, checkpoint resume, and tampered-snapshot rejection.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/semver-range-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);
const route = [
  "check ^1.2.3 -- 1.2.3 1.9.0 2.0.0",
  "check ~1.2.3 -- 1.2.2 1.2.8 1.3.0",
];

app.reset(0);
const rec0 = app.records();
assert.equal(rec0.app_id, "semver-range");
assert.equal(rec0.ok, true);
assert.deepEqual(rec0.lines, ["Saved queries:", "None"]);
assert.equal(snapshotBody(app.snapshot()), "");
assert.ok(app.view().includes("SemVer Range Calculator"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

for (const key of route) app.update(1, key);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.ok, true);
assert.ok(rec.lines.includes("Range: ~1.2.3"));
assert.ok(rec.lines.includes("Highest: 1.2.8"));
assert.ok(rec.lines.includes("1.2.8: match"));
assert.ok(rec.lines.includes("1.3.0: outside range"));
assert.equal(snapshotBody(snap), route[1]);
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Reset clears the query and saved entries.
app.update(1, "reset");
assert.equal(snapshotBody(app.snapshot()), "");
assert.deepEqual(app.records().lines, ["Saved queries:", "None"]);

// Replaying the same inputs produces an identical snapshot.
for (const key of route) app.update(1, key);
assert.equal(app.snapshot(), snap);

// Checkpoint resume matches direct execution.
app.reset(0);
app.update(1, route[0]);
assert.ok(app.records().lines.includes("Highest: 1.9.0"));
const checkpoint = app.snapshot();
app.update(1, route[1]);
const direct = app.snapshot();
assert.equal(direct, snap);
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
resumed.update(1, route[1]);
assert.equal(resumed.snapshot(), direct);

// Tampered or malformed snapshots reset safely to the initial state.
for (const bad of [`${snapshotBody(snap)}q`, ...["{bad", "bad", ""]]) {
  resumed.restore(bad);
  assert.equal(snapshotBody(resumed.snapshot()), "", `expected reset for ${JSON.stringify(bad)}`);
}

console.log("semver-range web WASM verified: scripted checks, replay, checkpoint, tamper guard, records/view");
