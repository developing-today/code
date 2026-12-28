// Usage: node pkgs/id/apps/cave-copter/test-web.mjs after building the web target.
// Verifies the real Cave Copter WASM module (#26109): the seed-0 winning
// route, deterministic replay, checkpoint resume, tampered-snapshot
// rejection, beat subscription, and replay-trace/graph records.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { routes } from "../../examples/roc-web-wasm/test/playthroughs.mjs";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/cave-copter-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// The seed-0 Normal winning route pinned in Game.roc's expect checks:
// x toggles the engine, each dot is one beat.
// Check the shared host/preview fixture against the Roc test route and
// independent golden results before delivering the same inputs to WASM.
const game = await readFile(new URL("./game/Game.roc", import.meta.url), "utf8");
const route = /^route_zero = "([x.]+)"$/m.exec(game)?.[1];
assert.ok(route, "missing seed-0 winning route in Game.roc");
assert.deepEqual(
  routes.filter(([id]) => id === "cave-copter"),
  [["cave-copter", route, "won", { p1: 2900, distance: 240 }]],
  "the shared seed-zero replay must match the reviewed winning flight",
);
const events = [...route].map((key) => (key === "." ? "tick" : key));

app.reset(0);
assert.ok(!JSON.stringify(app.wants()).includes("time.tick"), "no beat before play starts");
app.update(1, "x");
assert.equal(app.wants().subscribe?.[0], "time.tick:250");
app.reset(0);
for (const ev of events) app.update(1, ev);
const snap = app.snapshot();
const rec = app.records();
assert.equal(rec.distance, 240);
assert.equal(rec.score, 2900);
assert.equal(rec.p1, 2900);
assert.equal(rec.app_result.score, 2900);
assert.deepEqual(app.wants().subscribe, []);
assert.equal(rec.app_result.app_id, "cave-copter");
assert.equal(rec.app_result.outcome, "won");
assert.equal(rec.replay_trace.schema, "id.replay-overlay/v1");
assert.ok(Array.isArray(rec.graph_records.operations));
assert.ok(app.view().includes("CAVE COPTER"));
assert.ok(!app.view().includes("\x1b"), "view must have zero ANSI ESC bytes");

// Replaying the same seed + inputs produces an identical snapshot.
app.reset(0);
for (const ev of events) app.update(1, ev);
assert.equal(app.snapshot(), snap);
assert.deepEqual(app.records(), rec);

// Checkpoint resume matches direct execution.
app.reset(0);
for (const ev of events.slice(0, 40)) app.update(1, ev);
const checkpoint = app.snapshot();
const partial = app.records();
for (const ev of events.slice(40)) app.update(1, ev);
const direct = app.snapshot();
const resumed = await WebWasmApp.instantiate(bytes);
resumed.restore(checkpoint);
assert.equal(resumed.snapshot(), checkpoint);
assert.deepEqual(resumed.records(), partial);
assert.deepEqual(resumed.wants().subscribe, ["time.tick:250"]);
for (const ev of events.slice(40)) resumed.update(1, ev);
assert.equal(resumed.snapshot(), direct);
assert.deepEqual(resumed.records(), rec);

// A host clock must reproduce the manual flight, including graph records.
resumed.reset(0n);
let now = 0;
for (const key of route) {
  if (key === ".") {
    now += 250;
    resumed.sendHostEvent({ v: 1, cap: "time.tick", interval: 250, now });
  } else resumed.update(1, key);
}
assert.equal(resumed.snapshot(), snap);
assert.deepEqual(resumed.records(), rec);

// Tampered or malformed snapshots reset safely to seed 0.
app.reset(0);
const init0 = app.snapshot();
for (const bad of [`${snap}q`, "CC1104", "CC1002", "CC1", "bad", ""]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), init0, `expected reset to init(0) for ${JSON.stringify(bad)}`);
  assert.equal(resumed.records().distance, 0);
}

// Trace and graph inspect views render their JSON exports.
app.reset(0);
for (const ev of events) app.update(1, ev);
app.update(1, "trace");
assert.ok(app.view().includes('"attempts":['));
app.update(1, "graph");
assert.ok(app.view().includes("cave-copter:replay:seed0"));

console.log("cave-copter web WASM verified: winning route, replay, checkpoint, tamper guard, trace/graph");
