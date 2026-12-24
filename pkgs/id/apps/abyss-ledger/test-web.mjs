// Oracle: the linked web guest must survive a panel round trip, movement,
// and a saved run restored into a newly instantiated WASM module.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const bytes=await readFile(new URL("./web/abyss-ledger-web.wasm",import.meta.url));
const app=await WebWasmApp.instantiate(bytes,77n);
assert.match(app.view(),/@/);
app.update(1,"shop");
assert.match(app.view(),/VESPERA/);
app.update(1,"map");
assert.match(app.view(),/@/);
app.update(1,"d");
const saved=app.snapshot();
const next=await WebWasmApp.instantiate(bytes,1n);
next.restore(saved);
assert.equal(next.view(),app.view());
next.update(1,"ledger");
assert.match(next.view(),/RUN HISTORY/);
console.log("Abyss WASM map, merchant, movement, history and save restore passed");
