// Exercise the actual generated web guest, not a synthetic rendering record.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { parseView, WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const bytes = await readFile(new URL("../../id/apps/rain-harvest-calc/web/rain-harvest-calc-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes, 0n);
function verifyStage(expectedActions, text) {
  for (const raw of [app.view(), app.layout(80, 24), app.layout(45, 36)]) {
    const surface = JSON.parse(raw); // rejects any suffix outside the document
    assert.equal(surface.kind, "semantic");
    assert.equal(parseView(raw).kind, "semantic");
    assert.match(JSON.stringify(surface.root), text);
    const commands = surface.actions.map(action => action.action);
    assert.deepEqual(commands, expectedActions);
    assert.equal(new Set(surface.actions.map(action => action.id)).size, commands.length);
    assert.doesNotMatch(JSON.stringify(surface.root), /Buttons:\s*\[/);
  }
}

const lab = ["challenge", "example", "help", "reset"];
verifyStage(lab, /Goal: clear all 8 challenge jobs/);
app.update(1, "yield 100 25 85");
verifyStage(lab, /Catchment yield: 2125\.0 litres/);
const calculated = { snapshot: app.snapshot(), records: app.recordsRaw() };
const restored = await WebWasmApp.instantiate(bytes, 0n);
restored.restore(calculated.snapshot);
assert.equal(restored.snapshot(), calculated.snapshot);
assert.equal(restored.recordsRaw(), calculated.records);
app.update(1, "size 150 21");
verifyStage(lab, /Storage needed: 3150 litres/);
app.update(1, "challenge");
verifyStage(["+", "answer", "hint", "quit", "help"], /Goal: clear all 8 jobs/);
for (const amount of [900, 1400, 25, 2700, 9, 400, 7500, 5700]) app.update(1, "answer " + amount);
verifyStage(["next", "challenge", "quit", "help", "reset"], /CHALLENGE WON/);
console.log("RAIN_HARVEST_SEMANTIC_GUEST_OK");
