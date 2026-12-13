// Run after building the 14 utility web modules. No DOM or service required.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../web/runtime.mjs";

const apps = [
  "bill-split", "drive-time", "floor-pack", "focus-blocks", "paint-plan",
  "power-cost", "print-fit", "reading-pace", "recipe-scaler", "sale-price",
  "savings-goal", "shift-hours", "trip-cost", "unit-price",
];

// Oracle: replaying a canonical save restores the same results. A rejected
// command cannot change saved data. Reset reproduces a fresh instance.
for (const id of apps) {
  const url = new URL(`../../../apps/${id}/web/${id}-web.wasm`, import.meta.url);
  const app = await WebWasmApp.instantiate(await readFile(url));
  const initial = app.records();
  assert.equal(initial.app_id, id);
  assert.deepEqual(initial.lines, []);
  const actions = JSON.parse(app.view()).actions;
  assert.deepEqual(actions.map(a => a.action), ["example", "reset"], id);
  app.update(1, actions[0].action);
  const saved = app.snapshot();
  const result = app.records();
  assert.ok(result.ok && result.lines.length > 0 && saved.length > 0, id);
  app.update(1, "é".repeat(81));
  assert.equal(app.records().ok, false, id);
  assert.equal(app.snapshot(), saved, id);
  app.update(1, actions[1].action);
  assert.deepEqual(app.records(), initial, id);
  app.restore(saved);
  assert.equal(app.snapshot(), saved, id);
  assert.deepEqual(app.records().lines, result.lines, id);
  console.log(`Verified ${id} actions, rejection and save/restore`);
}
