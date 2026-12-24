// Browser-runtime ABI v1 oracle (`../roc-web-wasm/ABI.md`): drives the
// import-free `wasm32` guests built from `../../apps/study/web/main.roc` and
// `../../apps/checklist/web/main.roc` against `../roc-web-wasm/platform.roc`
// via `WebWasmApp` (`../roc-web-wasm/web/runtime.mjs`: `web_abi_version() -> 1`,
// `web_init`, `web_update`, `web_view`, `web_records`, `web_out_len`; see
// `README.md`) to compare JSON projections against the native test host.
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
