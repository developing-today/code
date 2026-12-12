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
// Frontier oracle: changing the number of valleys must never give two
// founders the same tile. A cold restore must replay exactly like an
// uninterrupted guest, including while a large time debt is outstanding.
db.exec("DELETE FROM realm");
const frontier = () => new Realm(sql, module, 17);
host = frontier();
const reference = await WebWasmApp.instantiate(bytes, 17);
const latency = [];
const p95 = list => list.sort((a,b) => a-b)[Math.floor(list.length * .95)];
for (let i = 1; i <= 256; i++) {
  const t = performance.now();
  const joined = await send(i, "join", 0).json();
  latency.push(performance.now() - t);
  assert.equal(joined.me, i);
  assert.equal(joined.capacity, 256);
  reference.update(i, "join");
  if (i % 64 === 0) {
    host = frontier();
    assert.deepEqual((await read(i)).sites, reference.records().sites);
    console.log("FRONTIER JOIN", {halls: i, last64p95ms: p95(latency.splice(0))});
  }
}
const populated = await read(0);
assert.equal(new Set(populated.sites.map(s => [s.x, s.y].join(","))).size, 256);
assert.equal(send(257, "join", 0).status, 409);
reference.update(257, "join");
assert.equal(reference.records().sites.length, 256);
assert.equal(send(1, "link 2", 1).status, 200);
reference.update(1, "link 2");
assert.equal((await read(1)).version, 257);
assert.equal(send(129, "link 130", 257).status, 409);
assert.equal(send(256, "link 255", 256).status, 200);
reference.update(256, "link 255");
const owner = host.play(actor(256), null, now);
const tag = owner.headers.get("etag");
assert.ok(tag);
const fullBytes = (await owner.arrayBuffer()).byteLength;
const beforeIdle = writes;
host = frontier();
for (let i = 0; i < 4096; i++) {
  const idle = host.play(actor(256), null, now, tag);
  assert.equal(idle.status, 304);
  assert.equal(idle.body, null);
}
assert.equal(writes, beforeIdle);
assert.equal(host.play(actor(255), null, now, tag).status, 200);
fail = true;
assert.throws(() => send(256, "link 0", 512), /write failure/);
fail = false;
assert.equal(host.play(actor(256), null, now, tag).status, 304);
const original = db.prepare("SELECT data FROM realm").get().data;
const rewind = () => db.prepare("UPDATE realm SET data = ?").run(original);
let baselineBytes = 0;
const horizon = 10080;
const timings = [];
const future17 = now + horizon * period;
let days = 0;
while (days < horizon) {
  host = frontier();
  const t = performance.now();
  const advanced = host.play(actor(256), null, future17, tag);
  assert.equal(advanced.status, 200);
  const body = await advanced.text();
  const view = JSON.parse(body);
  baselineBytes += Buffer.byteLength(body);
  timings.push(performance.now() - t);
  const chunk = Math.min(64, horizon - days);
  days += chunk;
  assert.equal(view.me, 256);
  assert.equal(view.day, days);
  assert.equal(view.behind, horizon - days);
  for (let i = 0; i < chunk; i++) reference.update(0, "day");
  assert.deepEqual(view.sites, reference.records().sites);
}
const row = db.prepare("SELECT data FROM realm").get().data;
assert.equal(JSON.parse(row).checkpoint, reference.snapshot());
assert.ok(reference.snapshot().length <= 65536);
console.log("FRONTIER RECOVERY", JSON.stringify({
  days, halls: 256, passes: timings.length, coldPassP95ms: p95(timings),
  checkpointBytes: reference.snapshot().length, envelopeBytes: Buffer.byteLength(row),
  fullBytes, idlePolls: 4096, idleBodyBytes: 0, idleWrites: writes - beforeIdle - timings.length,
}));
// Repeat from the same bytes. A missing intermediate reply and changing
// account must each force a full map before the final checkpoint.
for (const debt of [63, 64, 65]) {
  rewind();
  const first = await frontier().play(actor(256), null, now + debt * period).json();
  assert.equal(first.day, Math.min(debt, 64));
  assert.equal(first.behind, Math.max(debt - 64, 0));
}
rewind();
let cursor;
let bytesSent = 0;
let progressReplies = 0;
let remaining = horizon;
for (let pass = 0; remaining > 0; pass++) {
  const who = pass === 8 ? 255 : 256;
  const response = frontier().play(actor(who), null, future17, cursor, !!cursor);
  const text = await response.text();
  bytesSent += Buffer.byteLength(text);
  const value = JSON.parse(text);
  remaining = Math.max(0, remaining - 64);
  assert.equal(value.behind, remaining);
  if (!remaining || [0, 5, 8, 9].includes(pass)) {
    assert.equal(response.status, 200);
    assert.equal(value.me, who);
    assert.equal(value.day, horizon - remaining);
    cursor = response.headers.get("etag");
    assert.ok(cursor);
    if (!remaining) assert.deepEqual(value.sites, reference.records().sites);
  } else {
    assert.equal(response.status, 202);
    assert.deepEqual(Object.keys(value).sort(), ["behind", "nextTag"]);
    assert.ok(value.nextTag && value.nextTag !== cursor);
    if (pass !== 4) cursor = value.nextTag; // Deliberately lose one reply.
    progressReplies++;
  }
}
const recovered = JSON.parse(db.prepare("SELECT data FROM realm").get().data);
const baseline = JSON.parse(row);
delete baseline.revision;
delete recovered.revision;
assert.deepEqual(recovered, baseline);
assert.ok(bytesSent < baselineBytes / 10);
console.log("FRONTIER TRANSFER", JSON.stringify({baselineBytes, bytesSent, progressReplies}));
// Large but valid late-game counters push the real LR1 text past the
// original 32 KiB limit. The same bytes must not open as a legacy world.
const high = 1_000_000_000_000;
const large = ["LR1", 20, high, ...Array.from({length:256}, (_, i) => {
  const hall = [i+1, 0, 0, plans[0], plans[0], 23, 23, 23, 20, 48, 48, high, 3].join(",");
  return [hall, 4095, 4095, 4095, 4095, i === 255 ? 255 : 256, high, high, high].join(":");
})].join("|");
assert.ok(large.length > 32768 && large.length <= 65536);
const edge = await WebWasmApp.instantiate(bytes, 20);
edge.restore(large);
assert.equal(edge.snapshot(), large);
edge.restore(large.replace("LR1|20|", "LR1|16|"));
assert.equal(edge.snapshot(), "LR1|1|0");
const wrong = JSON.parse(row);
wrong.members[128].version = 257;
db.prepare("UPDATE realm SET data = ?").run(JSON.stringify(wrong));
assert.throws(() => frontier().play("", null, future17), /envelope/);
console.log("FRONTIER LIMIT verified late-game bytes and rejected wrong seat stride", large.length);
db.close();
