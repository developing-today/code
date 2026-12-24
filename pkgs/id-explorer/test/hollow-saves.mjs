// Usage: node test/hollow-saves.mjs (no arguments), after staging the
// Bell Hollow browser modules, runtime and town Wasm under built/try.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createSaves } from "../built/try/realms/hollow-saves.mjs";
import { createMine, step } from "../built/try/realms/mine-engine.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument " + process.argv[2]);
const bytes = readFileSync(new URL("../built/try/realms/hollow.wasm", import.meta.url));
const module = new WebAssembly.Module(bytes);
const slots = new Map();
let full = false, blocked = false;
const storage = {
  getItem(key) {
    if (blocked) throw new Error("Blocked");
    return slots.get(key) ?? null;
  },
  setItem(key, text) {
    if (full) throw new Error("Quota");
    slots.set(key, text);
  },
  removeItem(key) { slots.delete(key); },
};
const openTab = () => createSaves(storage, module);
const save = (tab, s) => tab.save(s.app, s.mine, s.mode);
const file = (tab, s) => tab.exportText(s.app, s.mine, s.mode);
const game = openTab();
assert.deepEqual(game.list().map(s => s.status), ["empty", "empty", "empty"]);
for (const i of [-1, 3, 0.5, "0", NaN]) assert.throws(() => game.open(i), RangeError);

// Oracle: three independent slots and a portable file reproduce town,
// cargo, player motion and creature state on the next frame in every mode.
const files = [];
for (const mode of [0, 1, 2]) {
  const s = game.open(mode);
  s.mode = mode;
  s.app.update(1, "use pulse");
  assert.equal(s.app.records().pulses, 0);
  s.mine = createMine(513 + mode, mode, s.app.records().layer);
  for (let i = 0; i < 20; i++) step(s.mine, {down:true}, s.app.records());
  save(game, s);
  files.push(file(game, s));
  const copy = openTab().open(mode);
  const portable = game.parse(files[mode]);
  assert.equal(file(game, copy), files[mode]);
  for (const state of [s, copy, portable]) step(state.mine, {right:true}, state.app.records());
  assert.equal(file(game, copy), file(game, s));
  assert.equal(file(game, portable), file(game, s));
}
assert.equal(slots.size, 3);
assert.deepEqual(game.list().map(s => s.mode), [0, 1, 2]);
for (const i of [2, 1, 0]) assert.equal(file(game, game.open(i)), files[i]);

// Oracle: even an interrupted write, denied read, stale reset or bad import
// leaves the last complete document readable by a new tab.
const second = openTab();
const old = second.open(0);
const returned = game.open(0);
returned.mine = null;
save(game, returned);
second.list();
assert.throws(() => save(second, old), /Another tab/);
assert.throws(() => second.reset(0), /Another tab/);
blocked = true;
const blind = openTab();
const hidden = blind.open(0);
blocked = false;
assert.throws(() => save(blind, hidden), /unavailable/);
full = true;
assert.throws(() => save(game, old), /full/);
full = false;
assert.equal(file(game, openTab().open(0)), file(game, returned));
save(game, old);
const before = new Map(slots);
const damaged = JSON.parse(files[0]);
damaged.mine.tiles[4] = (damaged.mine.tiles[4] + 1) % 10;
for (const bad of [files[0].slice(0,-1), "null", "", " ".repeat(131073), JSON.stringify(damaged)])
  assert.throws(() => game.parse(bad));

// Oracle: a consistent checksum cannot bypass validation by Roc or the
// active mine. Deliberately sign malformed documents like an external tool.
function repack(change) {
  const doc = JSON.parse(files[0]);
  change(doc);
  let n = 2166136261;
  for (const c of JSON.stringify([doc.town, doc.mode, doc.mine]))
    n = Math.imul(n ^ c.charCodeAt(0), 16777619);
  doc.checksum = (n >>> 0).toString(16).padStart(8, "0");
  return JSON.stringify(doc);
}
for (const change of [
  doc => { doc.town += "|42"; },
  doc => { doc.mode = 1; },
  doc => { doc.mine.tiles.pop(); },
  doc => { doc.mine.layer++; },
  doc => { doc.mine.bag.copper = 10000; },
]) assert.throws(() => game.parse(repack(change)), /damaged/);
assert.deepEqual(slots, before);

const key = [...slots.keys()].find(k => slots.get(k) === files[1]);
assert.ok(key);
slots.set(key, "damaged");
assert.equal(game.list()[1].status, "invalid");
assert.throws(() => game.open(1), /damaged/);
save(game, returned);
assert.equal(slots.get(key), "damaged");
assert.equal(game.reset(1).mine, null);
assert.equal(game.list()[1].status, "empty");
assert.equal(file(game, game.open(2)), files[2]);
const offline = createSaves(null, module);
const local = offline.open(0);
assert.throws(() => save(offline, local), /unavailable/);
assert.equal(file(offline, offline.parse(files[1])), files[1]);
console.log("HOLLOW SAVES verified all modes, active mine replay, stale tabs, blocked storage, corrupt saves and portable backups");
