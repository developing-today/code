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

// The signed built-in preview runs outside the Store with no catalog.
// Verify its actual guest save through a fresh Wasm instance.
send("challenge");
send("answer id/photo-vault");
send("next");
const challenge = app.snapshot();
assert.ok(challenge.length > 0);
assert.match(app.view(), /Round 2\/6/);
const resumed = await WebWasmApp.instantiate(wasm);
resumed.restore(challenge);
assert.equal(resumed.snapshot(), challenge);
assert.equal(resumed.view(), app.view());
assert.deepEqual(resumed.records(), { app_id: "launchpad", selected: "", launch: "" });
for (const command of ["guess Sketch", "next", "hint", "answer private-guess", "restart"]) {
  send(command);
  resumed.update(1, command);
  const save = app.snapshot();
  assert.ok(!save.includes("private-guess"));
  assert.equal(resumed.snapshot(), save);
  resumed.restore(save);
  assert.equal(resumed.snapshot(), save);
  assert.equal(resumed.view(), app.view());
}
for (const bad of [challenge + " launch", challenge + " next", "LP1 7 0 start id/sketch", "LP1 " + "9".repeat(300)]) {
  resumed.restore(bad);
  assert.equal(resumed.snapshot(), "");
  assert.deepEqual(resumed.records(), { app_id: "launchpad", selected: "", launch: "" });
}
console.log("Verified catalog-free challenge restore, continuation and malformed saves");
