// Use the browser runtime on the exact two guests the native integration test sees.
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("usage: node browser-oracle.mjs");
const samples = [];
for (const [name, inputs] of [
  ["study", [
    JSON.stringify({kind:"submit", form_id:"add_card", action_id:"add_card", values:{front:"Capital of Iceland",back:"Reykjavík"}}),
    "show", "remember"
  ]],
  ["checklist", ["add box1 Apples", "syncall"]]
]) {
  const bytes = await readFile(`../../apps/${name}/web/${name}-web.wasm`);
  const app = await WebWasmApp.instantiate(bytes, 0n);
  for (const input of inputs) {
    app.update(1, input);
    samples.push({view: JSON.parse(app.view()), records: app.records()});
  }
}
process.stdout.write(JSON.stringify(samples));
