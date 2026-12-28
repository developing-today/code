import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { assertSemanticDocument } from "./semantic-document-contract.mjs";

const wasm = await readFile(new URL("../../id/apps/http-status-ref/web/http-status-ref-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(wasm, 0n);
const idle = ["play", "example", "help"];
const playing = ["1", "2", "3", "4", "quit"];
function stage(expected, label, text) {
  for (const raw of [app.view(), app.layout(40, 24)]) {
    const doc = assertSemanticDocument(raw, label);
    assert.deepEqual(doc.actions.map(a => a.action), expected);
    if (text) assert.match(JSON.stringify(doc.root), text);
    assert.doesNotMatch(JSON.stringify(doc.root), /Buttons:\s*\[/);
  }
}
stage(idle, "reference");
app.update(1, "status 429");
stage(idle, "status", /429 Too Many Requests/);
app.update(1, "header Cache-Control: max-age=60");
stage(idle, "header", /60-second/);
app.update(1, "play");
stage(playing, "challenge without credit", /404 belongs to which class/);
app.update(1, "3");
stage([...playing.slice(0, 4), "hint", "quit"], "challenge with credit");
app.update(1, "hint");
stage(playing, "challenge after paid hint");
const snapshot = app.snapshot();
const records = app.recordsRaw();
const again = await WebWasmApp.instantiate(wasm, 0n);
again.restore(snapshot);
assert.equal(again.snapshot(), snapshot);
assert.equal(again.recordsRaw(), records);
for (const command of ["2", "2", "2", "3", "2"]) app.update(1, command);
stage(["next", "play", "quit", "example"], "finished challenge", /Challenge won!/);
app.update(1, "quit");
stage(idle, "returned reference");
console.log("HTTP_STATUS_SEMANTIC_GUEST_OK");
