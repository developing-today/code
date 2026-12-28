import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {WebWasmApp} from "../../examples/roc-web-wasm/web/runtime.mjs";

// Exercise the optimized browser guest, including replay across instances.
const bytes = await readFile(new URL("./web/bloodline-ascent-web.wasm", import.meta.url));
const game = await WebWasmApp.instantiate(bytes, 314n);
assert.equal(game.snapshot(), "BA1:314:0:");
game.update(1, "n");
// Moves tape under their canonical name.
assert.equal(game.snapshot(), "BA1:314:1:north");
const copy = await WebWasmApp.instantiate(bytes, 0n);
copy.restore(game.snapshot());
assert.equal(copy.snapshot(), game.snapshot());
assert.deepEqual(copy.records(), game.records());
assert.equal(copy.view(), game.view());
copy.restore("BA1:00:0:");
assert.equal(copy.snapshot(), "BA1:0:0:");
console.log("Bloodline Ascent browser movement and restore passed");
