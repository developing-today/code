// Test actual calculator-independent Checklist guest sources, not a mocked player.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { WebWasmApp } from "../examples/roc-web-wasm/web/runtime.mjs";

const [, , olderPath, newerPath] = process.argv;
assert.equal(process.argv.length, 4, "usage: node test-checklist-save-guest-schemas.mjs OLD_WASM NEW_WASM");
const olderBytes = readFileSync(olderPath);
const newerBytes = readFileSync(newerPath);
assert.notDeepEqual(olderBytes, newerBytes, "guests must differ");

async function open(bytes) {
  const compiled = await WebAssembly.compile(bytes);
  assert.deepEqual(WebAssembly.Module.imports(compiled), []);
  const { exports } = await WebAssembly.instantiate(compiled, {});
  return new WebWasmApp(exports, exports.web_init(0n));
}

const read = app => JSON.parse(app.snapshot());
function withoutEditFields(raw) {
  const { selected_uid: _, editing: __, ...stable } = raw;
  return stable;
}
const old = await open(olderBytes);
old.update(1, "add m1 Milk");
assert.match(old.view(), /Milk/);
const oldRaw = old.snapshot();
const oldSaved = JSON.parse(oldRaw);
assert(!Object.hasOwn(oldSaved, "selected_uid"));
assert(!Object.hasOwn(oldSaved, "editing"));

const upgraded = await open(newerBytes);
upgraded.restore(oldRaw);
const migrated = read(upgraded);
assert.deepEqual(withoutEditFields(migrated), oldSaved);
assert.equal(migrated.selected_uid, "");
assert.equal(migrated.editing, false);
assert.match(upgraded.view(), /Milk/);
assert.equal(old.snapshot(), oldRaw);
console.log("CHECKLIST_COMMITTED_SCHEMA_UPGRADE_OK");

upgraded.update(1, "select m1");
upgraded.update(1, "begin_edit");
const newRaw = upgraded.snapshot();
const newSaved = JSON.parse(newRaw);
assert.equal(newSaved.selected_uid, "m1");
assert.equal(newSaved.editing, true);
const sameVersion = await open(newerBytes);
sameVersion.restore(newRaw);
assert.deepEqual(read(sameVersion), newSaved);
assert.match(sameVersion.view(), /Edit selected task/);

const downgrade = await open(olderBytes);
downgrade.restore(newRaw);
const downgraded = read(downgrade);
assert.deepEqual(downgraded, withoutEditFields(newSaved));
assert.match(downgrade.view(), /Milk/);
assert.equal(upgraded.snapshot(), newRaw, "older preview cannot replace the original newer save");
console.log("CHECKLIST_COMMITTED_SCHEMA_DOWNGRADE_DROPS_EDIT");
