// Usage: node test-pilots.mjs. Both Wasm hosts must already be built.
// Oracles: narrow arena equality, palette and pose changes in actual styled
// cells, and gameplay parity between a dressed web pilot and a stock world.
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test-pilots.mjs");
globalThis.crypto ??= webcrypto;
const bytes = name => readFile(new URL(name, import.meta.url));
const web = await WebWasmApp.instantiate(await bytes("web/pacifism-web.wasm"), 888n);
const { instance } = await WebAssembly.instantiate(await bytes("program/pacifism.wasm"), {});
const ex = Object.fromEntries(Object.entries(instance.exports)
  .map(([k, v]) => [k.replace(/^plaza_/, "web_"), v]));
const world = new WebWasmApp(ex, ex.web_init(1n));
const initial = web.snapshot();
world.restore(initial);

const draw = (app, w, h) => JSON.parse(app.layout(w, h));
const portrait = () => {
  const panel = draw(web, 68, 22);
  assert.equal(panel.width, 68);
  assert.equal(panel.height, 22);
  for (const row of panel.rows) assert.equal([...row].length, panel.width);
  const ink = panel.styles.slice(3, 15).map(row => row.filter(s => s.x >= 42 && s.x < 66));
  assert(ink.flat().length > 0, "portrait must have styled pixels");
  return { ink, blocks: panel.rows.slice(3, 15).map(row => row.slice(42, 66)) };
};

const arena = draw(web, 40, 22);
assert.equal(arena.width, 40);
assert.equal(arena.height, 22);
const phone = draw(web, 40, 40);
assert.equal(phone.height, 40);
assert.deepEqual(phone.rows.slice(0, 22), arena.rows);
assert.match(phone.rows[22], /FLIGHT CREW/);
const original = portrait();
web.update(1, "c");
const swapped = portrait();
assert.notDeepEqual(swapped, original);
web.update(1, "v");
const recolored = portrait();
assert.notDeepEqual(recolored.ink, swapped.ink);
assert.deepEqual(draw(web, 40, 22), arena);
assert.deepEqual(web.records(), world.records());

const poses = new Set();
for (let i = 1; i <= 9; i++) {
  const tick = JSON.stringify({ cap: "time.tick", now: i * 100, interval: 100 });
  for (const host of [web, world]) {
    if (i <= 5) host.update(1, "d");
    host.update(0, tick);
  }
  assert.deepEqual(web.records(), world.records());
  assert.deepEqual(draw(web, 40, 22), draw(world, 40, 22));
  poses.add(JSON.stringify(portrait()));
}
assert(poses.size > 1, "visible animation");
world.restore(web.snapshot());
assert.equal(world.view(), web.view());
const stock = JSON.parse(initial);
for (const invalid of [{ pilot: "tree/oak", theme: "no-such-theme" }, {}]) {
  const { pilot, theme, ...legacy } = stock;
  web.restore(JSON.stringify({ ...legacy, ...invalid }));
  assert.equal(web.snapshot(), initial);
}
console.log("Verified pilot compatibility, animation, responsive layout and web/world parity.");

// Oracle: applying a Studio diff affects just the portrait and survives reload.
const { Library, diff } = await import("../../packages/id-sprites/web/assets.mjs");
const library = new Library();
const source = library.get("hero/scout");
const custom = structuredClone(source);
custom.frames[0].pixels[0] = "#ffc94c";
const patch = JSON.stringify(await diff(source, custom));
web.restore(initial);
web.update(1, patch);
const styled = web.snapshot();
assert.equal(JSON.parse(styled).skin_patch, patch);
world.restore(styled);
assert.equal(world.snapshot(), styled);
assert.deepEqual(draw(web, 40, 22), arena);
const wrong = library.get("creature/frog");
web.update(1, JSON.stringify(await diff(wrong,wrong)));
assert.equal(web.snapshot(),styled);

// The Wasm decoder must preserve even a long UTF-8 input after consuming
// its source. Compare the entire checkpoint byte-for-byte across hosts.
const dense = structuredClone(source);
for (const frame of dense.frames.slice(0, 3)) frame.pixels.fill("#ffc94c");
const longPatch = JSON.stringify(await diff(source, dense));
assert.ok(longPatch.length > 10000 && longPatch.length <= 24576);
web.update(1, longPatch);
assert.equal(JSON.parse(web.snapshot()).skin_patch, longPatch);
world.restore(web.snapshot());
assert.equal(world.snapshot(), web.snapshot());
assert.deepEqual(draw(web, 40, 22), arena);

for (const input of [longPatch.slice(0,-2), '  {"v":"IDSP2","base":"hero/scout"}', '{"cap":"time.tick"}']) {
  web.update(1,input);
  assert.equal(web.snapshot(),world.snapshot(),"unrecognized data must not move, reset or tick the game");
}

// Oracle: steering is one bounded vector per sample. Validate the actual
// guest coordinates, including values between text cells, on both hosts.
const stick = (dx, dy) => JSON.stringify({ cap: "steer", dx, dy });
for (const host of [web, world]) {
  host.restore(initial);
  for (const input of [
    stick(0, 0), stick(26, 26), stick(-37, 0), stick(1, 36),
    stick(2.5, 3), stick("3", 2), stick(1), stick(null, 1),
    '{"cap":"steer","dx":-9223372036854775808,"dy":1}',
  ]) {
    host.update(1, input);
    assert.equal(host.snapshot(), initial, input);
  }
  host.update(0, stick(25, -25));
  assert.equal(host.snapshot(), initial, "the clock is not a player");
  host.update(1, stick(25, -25));
  const moved = host.records();
  assert.deepEqual([moved.px, moved.py, moved.ticks], [1025, 975, 0]);
  assert.deepEqual(moved.gates, stock.gates);
  assert.deepEqual(moved.chasers, stock.chasers);
}

// Model the 25 ms held input before each 100 ms enemy tick. Restoring
// mid-flight must lead to the same crossing and exact future random stream.
for (const host of [web, world]) host.restore(initial);
for (let i = 1; i <= 13; i++) {
  for (const host of [web, world]) {
    host.update(1, stick(36, 0));
    if (i % 4 === 0) host.update(0, JSON.stringify({ cap: "time.tick", interval: 100, now: 25 * i }));
  }
  assert.equal(web.snapshot(), world.snapshot());
  if (i === 6) world.restore(web.snapshot());
}
const crossed = web.records();
assert.equal(crossed.px, 1468);
assert.equal(crossed.ticks, 3);
assert.equal(crossed.phase, "playing");
assert.equal(crossed.kills, 4);
assert.deepEqual(crossed.chasers, []);
assert.equal(crossed.score, 2250);
assert.deepEqual(crossed, world.records());

// A post and an enemy are both lethal between ticks, and a dead pilot
// cannot reverse out of contact before the next scheduled update.
for (const host of [web, world]) {
  for (const [px, py] of [[1430, 800], [1580, 1000]]) {
    host.restore(JSON.stringify({ ...stock, px, py }));
    host.update(1, stick(36, 0));
    const hit = host.records();
    assert.equal(hit.phase, "lost");
    assert.equal(hit.ticks, 0);
    host.update(1, stick(-36, 0));
    assert.deepEqual(host.records(), hit);
  }
}
console.log("Verified vector steering, contact between ticks and checkpoint parity.");
