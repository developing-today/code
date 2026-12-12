// Run after the Roc realm build. Exercises the actual import-free binary,
// then the authoritative host with a controllable clock and real SQLite.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { Realm } from "../src/realms.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/realms.mjs");
const bytes = readFileSync("../id/apps/loomdeep/realm/realm.wasm");
const module = new WebAssembly.Module(bytes);
const world = 7;
const app = await WebWasmApp.instantiate(bytes, world);
for (let i = 1; i <= 128; i++) app.update(i, "join");
const roster = app.snapshot();
app.update(129, "join");
app.update(42, "day");
app.update(3, "go 5000 1");
assert.equal(app.snapshot(), roster);
assert.equal(app.records().sites.length, 128);
const plans = ["MFSMSJFGMFPJ", "FMVMBJMGFMPJ", "FMMGPJMF?FBJ", "FMFMBJMGFMPJ"];
for (let i = 1; i <= 128; i++) {
  app.update(i, plans[i % 4]);
  app.update(i, "link " + (i % 2 ? i + 1 : i - 1));
  app.update(i, "go 4094 3");
}
const start = performance.now();
const sample = [];
let replay;
for (let day = 1; day <= 10080; day++) {
  const before = performance.now();
  app.update(0, "day");
  sample.push(performance.now() - before);
  if (day === 5040) {
    replay = await WebWasmApp.instantiate(bytes, world);
    replay.restore(app.snapshot());
    assert.equal(replay.snapshot(), app.snapshot());
  } else if (replay) replay.update(0, "day");
}
const frame = app.records();
assert.equal(replay.snapshot(), app.snapshot());
assert.equal(frame.day, 10080);
assert.ok(frame.progress > 1000);
assert.ok(frame.sites.some(s => s.falls > 0));
assert.ok(frame.sites.every((s, i) => s.id === i + 1 && s.hp > 0 && s.hp <= 20));
assert.ok(app.snapshot().length < 32768);
sample.sort((a,b) => a-b);
console.log("REALM LOAD", {
  halls: frame.sites.length, days: frame.day, progress: frame.progress, bytes: app.snapshot().length,
  frame: app.recordsRaw().length, wasmMemory: app.ex.memory.buffer.byteLength,
  msIncludingReplay: Math.round(performance.now() - start), p95ms: sample[Math.floor(.95 * sample.length)],
});

const db = new DatabaseSync(":memory:");
let writes = 0;
let fail = false;
const sql = { exec(query, ...params) {
  if (query.startsWith("INSERT")) {
    if (fail) throw new Error("simulated write failure");
    writes++;
  }
  const rows = db.prepare(query).all(...params);
  return { toArray: () => rows };
} };
const cold = () => new Realm(sql, module, world);
let host = cold();
const actor = i => "u-" + i.toString(16).padStart(64, "0");
const now = 1_800_000_000_000;
const read = (index, time = now) => host.play(index ? actor(index) : "", null, time).json();
const send = (index, command, version, time = now) => host.play(actor(index), {command, version}, time);
assert.equal((await read(0)).nextAt, 0);
assert.equal(writes, 0);
for (let i = 1; i <= 128; i++) {
  const joined = await send(i, "join", 0).json();
  assert.equal(joined.me, i);
  assert.equal(joined.version, i);
}
assert.equal(send(129, "join", 0).status, 409);
const { nextAt, period } = await read(0);
assert.equal(send(1, "join", 0).status, 200);
assert.equal(writes, 128);
host = cold();
assert.equal((await read(120)).me, 120);
assert.equal((await read(2, nextAt - 1)).day, 0);
assert.equal((await read(2, nextAt)).day, 1);
assert.equal((await read(2, nextAt)).day, 1);
assert.equal(send(1, "aid 2", 1, nextAt).status, 200);
assert.equal(send(1, "aid 2", 1, nextAt).status, 409);
assert.equal(send(1, "aid 2", 129, nextAt).status, 422);
assert.equal((await read(1, nextAt)).sites[0].aid, 1);
const later = now + period * 500;
assert.equal(send(2, "link 1", 1, nextAt).status, 409);
assert.equal(send(2, "link 1", 2, later).status, 409);
host = cold();
let current = await read(2, later);
assert.equal(current.day + current.behind, 500);
assert.ok(current.behind > 0);
while (current.behind) current = await read(2, later);
assert.equal(current.day, 500);
assert.equal(current.nextAt, later + period);
assert.equal(current.sites[1].link, 0);
fail = true;
assert.ok(current.history.length <= 12 && current.history.some(row => row.event.includes("shared depth")));
assert.throws(() => send(2, "link 1", 2, later), /write failure/);
fail = false;
assert.deepEqual(await read(2, later), current);
const size = db.prepare("SELECT length(data) AS n FROM realm").get().n;
db.prepare("UPDATE realm SET data = replace(data,'LR1|7|500','LR1|7|bad')").run();
host = cold();
assert.throws(() => host.play("", null, later), /checkpoint/);
console.log("REALM CLOCK verified idempotence, 128 seats, recovery, order conflict, catch-up and failed writes", {size});
db.exec("DELETE FROM realm");
host = cold();
await send(1, "join", 0).json();
const future = now + 365 * 86400_000;
let visits = 0;
const resume = performance.now();
do {
  if (++visits > 100) assert.fail("slow recovery");
  host = cold();
  current = await read(1, future);
} while (current.behind);
assert.equal(current.day, 105120);
assert.equal(current.me, 1);
assert.equal(current.nextAt, future + period);
assert.ok(current.history.length <= 12);
console.log("REALM YEAR", { visits, day: current.day, ms: Math.round(performance.now() - resume) });
db.close();
