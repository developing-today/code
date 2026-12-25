// Run after building the 14 utility web modules (`../ABI.md` `web_*` ABI v1:
// `web_init`, `web_update`, `web_view`, `web_records`, `web_snapshot`,
// `web_restore`, aligned with `../../roc-world/ABI.md`). No DOM or service
// required.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../web/runtime.mjs";

// The same example should be available by typing and by touching the action.
const examples = {
  "bill-split": "split 42.50 3 18",
  "drive-time": "drive 22:15 180 60 30",
  "floor-pack": "floor 15 12 20 36.50 10",
  "focus-blocks": "focus 09:00 25 5 4",
  "paint-plan": "paint 420 2 350 10",
  "power-cost": "power 1500 4 30 16.5",
  "print-fit": "print 3600 2400 10 8",
  "reading-pace": "read 320 72 14 30",
  "recipe-scaler": "scale 4 6 1.5 cups flour",
  "sale-price": "sale 80 25 5.5",
  "savings-goal": "plan 500 125 8",
  "shift-hours": "shift 22:30 06:15 30 4",
  "trip-cost": "trip 300 30 3.5 2",
  "unit-price": "compare 3.75 12 6.50 24",
};

// Oracle: a rejected command cannot change saved data. Both help commands
// recover the last valid result. Reset reproduces a fresh instance.
for (const [id, sample] of Object.entries(examples)) {
  const url = new URL(`../../../apps/${id}/web/${id}-web.wasm`, import.meta.url);
  const app = await WebWasmApp.instantiate(await readFile(url));
  const view = () => JSON.parse(app.view());
  const actions = () => view().actions.map(a => a.action);
  const send = command => app.update(1, command);
  const initial = app.records();
  assert.equal(initial.app_id, id);
  assert.deepEqual(initial.lines, []);
  assert.deepEqual(actions(), ["example", "reset"], id);
  send("example");
  const saved = app.snapshot();
  const result = app.records();
  assert.ok(result.ok && result.lines.length > 0 && saved.length > 0, id);
  assert.deepEqual(actions(), ["example", "reset", "help"], id);

  // Pasted line breaks must never turn a harmless fragment into "reset".
  for (const command of ["re\nset", "re\rset", "help now", "é".repeat(81)]) {
    send(command);
    const rejected = app.records();
    assert.equal(rejected.ok, false, id);
    assert.equal(app.snapshot(), saved, id);
    assert.ok(actions().includes("help"), id);
    const nodes = view().root.children[0].children;
    const alert = nodes.find(node => node.kind === "alert");
    assert.equal(alert?.attrs?.kind, "error", id);
    const prior = nodes.findIndex(node => node.text === "Previous result");
    if (rejected.lines.length) assert.ok(prior > nodes.indexOf(alert), id);
    else assert.equal(prior, -1, id);
    assert.equal(alert.text, rejected.message, id);
    if (command.startsWith("re")) assert.match(alert.text, /one command at a time/i, id);
    if (command.startsWith("é")) assert.match(alert.text, /160/, id);
  }
  send("help");
  const help = app.records();
  assert.equal(help.ok, true, id);
  assert.deepEqual(help.lines, result.lines, id);
  assert.equal(app.snapshot(), saved, id);
  assert.ok(help.message.includes(sample), id);
  send(" ?\r\n");
  assert.deepEqual(app.records(), help, id);
  assert.equal(app.snapshot(), saved, id);
  send("reset");
  assert.deepEqual(app.records(), initial, id);
  assert.deepEqual(actions(), ["example", "reset"], id);
  send(sample);
  assert.deepEqual(app.records(), result, id);
  assert.equal(app.snapshot(), saved, id);
  send("reset");
  app.restore(saved);
  assert.equal(app.snapshot(), saved, id);
  assert.deepEqual(app.records().lines, result.lines, id);

  if (id === "recipe-scaler") {
    assert.match(help.message, /servings .*remove/);
    send("reset");
    for (const command of ["servings 2 3", "scale 2 3 4 eggs", "scale 2 3 1 cups flour"]) {
      send(command);
      const original = app.snapshot();
      const lines = app.records().lines;
      send("example");
      assert.equal(app.snapshot(), original, command);
      assert.deepEqual(app.records().lines, lines, command);
      assert.match(app.records().message, /unchanged/);
    }
  }
  console.log(`Verified ${id} actions, help, rejection and save/restore`);
}
