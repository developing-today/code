// Oracle: compare the Roc ABI with a circular cursor over unique IDs.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../../examples/roc-web-wasm/web/runtime.mjs";

const wasm = await readFile(new URL("./launchpad-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(wasm);
const send = command => app.update(1, command);
function check(selected, launch = "") {
  assert.equal(app.snapshot(), selected);
  assert.deepEqual(app.records(), { app_id: "launchpad", selected, launch });
}

check("");
for (const command of ["prev", "next", "launch", "add\t\tUnknown", "add\tbroken"]) {
  send(command);
  check("");
}
const keys = ["user/glider", "group/glider", "7f".repeat(32)];
for (const key of keys) send("add\t" + key + "\tΔ Glider");
send("add\tuser/glider\tDuplicate");
assert.ok(!app.view().includes("Duplicate"));
assert.ok(app.view().includes("Δ Glider"));
assert.equal(JSON.parse(app.view()).kind, "semantic");
check(keys[0]);

for (let i = 0; i < keys.length; i++) {
  send("select\t" + keys[i]);
  check(keys[i]);
  send("launch");
  check(keys[i], keys[i]);
  send("select\tunknown");
  check(keys[i]);
  for (const delta of [1, -1]) {
    for (let step = 1; step <= keys.length; step++) {
      send(delta === 1 ? "next" : "prev");
      check(keys[(i + step * delta + keys.length) % keys.length]);
    }
  }
}

send("end");
check(keys[keys.length - 1]);
send("home");
check(keys[0]);
send("G");
check(keys[keys.length - 1]);
send("g");
check(keys[0]);

const saved = app.snapshot();
send("clear");
check("");
app.restore(saved);
send("launch");
check("");
for (const key of keys) send("add\t" + key + "\tGlider");
check(saved);
send("launch");
send("clear");
check("");
console.log("Verified Launchpad selection, launch intent and catalog replacement");
