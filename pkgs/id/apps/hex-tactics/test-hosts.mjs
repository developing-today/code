// Reproduce the canonical shrine win across the shipped program, web and
// native terminal adapters. Synthetic local tapes; no network or public writes.
// Build all three app entrypoints before running this witness.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { open } from "../../examples/roc-web-wasm/test/continuation-fixtures.mjs";

const bytes = {
  plaza: await readFile(new URL("./program/hex-tactics.wasm", import.meta.url)),
  web: await readFile(new URL("./web/hex-tactics-web.wasm", import.meta.url)),
};
const terminal = fileURLToPath(new URL("./stdio/hex-tactics-stdio", import.meta.url));
const capture = app => ({
  snapshot: app.snapshot(), records: app.records(), view: app.view(),
});
const plaza = await open(bytes, "plaza", 4);
const initial = capture(plaza);
plaza.update(1, "move 0,2 0,0"); // infantry cannot move two cells
assert.equal(plaza.snapshot(), initial.snapshot);
plaza.update(1, "move 1,1 0,0"); // rider takes shrine
for (let i = 0; i < 2; i++) plaza.update(1, "end");
const checkpoint = capture(plaza);
assert.equal(checkpoint.records.shrine_holder, "A");
assert.equal(checkpoint.records.shrine_hold, 1);
assert.equal(checkpoint.records.outcome, "in_progress");

const web = await open(bytes, "web", 91);
web.restore(checkpoint.snapshot);
assert.deepEqual(capture(web), checkpoint);
for (let i = 0; i < 4; i++) {
  plaza.update(1, "end");
  web.update(1, "end");
  assert.deepEqual(capture(web), capture(plaza));
}
const final = capture(plaza);
assert.equal(final.records.shrine_holder, "A");
assert.equal(final.records.shrine_hold, 3);
assert.equal(final.records.app_result.outcome, "A");

const result = spawnSync(terminal, [], {
  input: ["restore " + checkpoint.snapshot, "records", "snapshot",
    "end", "end", "end", "end", "records", "snapshot", "quit", ""].join("\n"),
  encoding: "utf8", timeout: 20000, maxBuffer: 4 * 1024 * 1024,
});
assert.equal(result.error, undefined);
assert.equal(result.status, 0, result.stderr);
assert.ok(!result.stdout.includes("\x1b"), "stdio must remain plain text");
const records = [], snapshots = [];
for (const line of result.stdout.split("\n")) {
  const text = line.trim();
  if (!text.startsWith("{")) continue;
  const value = JSON.parse(text);
  if (value.app_id === "hex-tactics") records.push(value);
  else if (value.version === 1 && Array.isArray(value.history)) snapshots.push(text);
}
assert.deepEqual(records, [checkpoint.records, final.records]);
assert.deepEqual(snapshots, [checkpoint.snapshot, final.snapshot]);
assert.match(result.stdout, /WINNER: A/);
assert.match(result.stdout, /BYE hex-tactics/);

// The actual native terminal's final save is accepted by a cold Plaza host.
const reopened = await open(bytes, "plaza", 99);
reopened.restore(snapshots[1]);
assert.deepEqual(capture(reopened), final);
console.log("HEX_CROSS_HOST_SHRINE_OK", final.records.outcome, final.records.shrine_hold);

// Fresh init is a separate acceptance contract from migrating a checkpoint.
// The native host's explicit auto display mode passes seed 0 to roc_init.
const actions = ["move 0,2 0,0", "move 1,1 0,0", ...Array(6).fill("end")];
const freshPlaza = await open(bytes, "plaza", 0);
const freshWeb = await open(bytes, "web", 0);
const states = [capture(freshPlaza)];
assert.deepEqual(capture(freshWeb), states[0]);
for (const action of actions) {
  freshPlaza.update(1, action);
  freshWeb.update(1, action);
  const state = capture(freshPlaza);
  assert.deepEqual(capture(freshWeb), state);
  // Check every canonical checkpoint, not only the midway and final tapes.
  const restored = await open(bytes, "plaza", 99);
  restored.restore(state.snapshot);
  if (action === actions[0]) {
    // Invalid-input feedback is intentionally transient, not part of the
    // canonical move tape. All game records except the audio cue stay equal.
    assert.equal(state.snapshot, states[0].snapshot);
    assert.match(state.view, /Illegal move for infantry/);
    assert.deepEqual(state.records.audio_cues, ["invalid"]);
    const { audio_cues: ignoredInvalidCue, ...rejectedRecords } = state.records;
    const { audio_cues: ignoredInitialCue, ...initialRecords } = states[0].records;
    assert.deepEqual(rejectedRecords, initialRecords);
    assert.deepEqual(capture(restored), states[0]);
  } else {
    assert.deepEqual(capture(restored), state);
  }
  states.push(state);
}
assert.equal(states[1].snapshot, states[0].snapshot, "illegal action changes no canonical state");
assert.equal(states.at(-1).records.app_result.outcome, "A");
assert.equal(states.at(-1).records.shrine_hold, 3);

const freshTerminal = spawnSync(terminal, [], {
  env: { ...process.env, ID_DISPLAY: "auto" },
  input: ["records", "snapshot",
    ...actions.flatMap(action => [action, "records", "snapshot"]), "quit", ""].join("\n"),
  encoding: "utf8", timeout: 20000, maxBuffer: 4 * 1024 * 1024,
});
assert.equal(freshTerminal.error, undefined);
assert.equal(freshTerminal.status, 0, freshTerminal.stderr);
const freshRecords = [], freshSnapshots = [];
for (const line of freshTerminal.stdout.split("\n")) {
  const text = line.trim();
  if (!text.startsWith("{")) continue;
  const value = JSON.parse(text);
  if (value.app_id === "hex-tactics") freshRecords.push(value);
  else if (value.version === 1 && Array.isArray(value.history)) freshSnapshots.push(text);
}
assert.deepEqual(freshRecords, states.map(state => state.records));
assert.deepEqual(freshSnapshots, states.map(state => state.snapshot));
assert.match(freshTerminal.stdout, /WINNER: A/);
console.log("HEX_FRESH_HOSTS_OK", states.length);
