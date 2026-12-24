// Usage: node test/realms.mjs (no arguments). Run after the Roc realm build. Exercises the actual import-free binary,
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

// Oracle: each guild total is the sum of accepted one-per-day pledges.
// Only current members share the delivery. A second simulation with the
// same world, seat and idle program isolates passive bonuses from terrain.
const empty = async () => WebWasmApp.instantiate(bytes, 64);
const guild = await empty();
const solo = await empty();
for (let i = 1; i <= 19; i++) {
  guild.update(i, "join");
  solo.update(i, "join");
  if (i <= 18) guild.update(i, "guild 8");
}
const site = (model, id) => model.records().sites[id - 1];
guild.update(1, "crest 63");
guild.update(1, "signal 3");
const selected = site(guild, 1);
assert.deepEqual([selected.guild, selected.guildAt, selected.crest, selected.signal, selected.signalUntil],
  [8, 12, 63, 3, 12]);
const before = guild.snapshot();
for (const order of ["guild 1", "guild 9", "signal 5", "crest 64"]) guild.update(1, order);
guild.update(19, "pledge");
assert.equal(guild.snapshot(), before);
for (let i = 1; i <= 18; i++) {
  guild.update(i, "pledge");
  const accepted = guild.snapshot();
  guild.update(i, "pledge");
  assert.equal(guild.snapshot(), accepted);
  const { guilds, sites } = guild.records();
  assert.equal(guilds.length, 8);
  assert.deepEqual(guilds[7], { id: 8, level: Math.floor(i / 6), progress: i % 6, goal: 6, total: i });
  assert.ok(guilds.slice(0, 7).every(g => g.total === 0));
  assert.equal(sites.reduce((n, s) => n + s.pledges, 0), i);
  assert.equal(sites[i - 1].pledgeAt, 1);
  if (i === 1) assert.deepEqual([sites[0].food, sites[0].ore], [12, 0]);
  if (i === 6) {
    assert.deepEqual([sites[0].food, sites[0].ore, sites[0].hp], [20, 8, 20]);
    assert.deepEqual([sites[6].food, sites[6].ore, sites[6].hp], [24, 12, 20]);
    assert.deepEqual(sites[18], site(solo, 19));
  }
}
guild.update(1, "NNNNNNNNNNNN");
guild.update(19, "guild 8");
guild.update(19, "NNNNNNNNNNNN");
solo.update(19, "NNNNNNNNNNNN");
for (let day = 1; day <= 12; day++) {
  guild.update(0, "day");
  solo.update(0, "day");
  const member = site(guild, 19);
  const neutral = site(solo, 19);
  const pulses = Math.floor(day / 6);
  assert.deepEqual([member.food - neutral.food, member.ore - neutral.ore, member.hp - neutral.hp],
    [pulses, pulses, Math.floor(day / 12)]);
  assert.equal(site(guild, 1).signal, day < 12 ? 3 : 0);
  guild.update(1, "guild 2");
  assert.equal(site(guild, 1).guild, day < 12 ? 8 : 2);
}
const saved = guild.snapshot();
const restored = await empty();
restored.restore(saved);
assert.equal(restored.snapshot(), saved);
assert.deepEqual(restored.records(), guild.records());
restored.update(1, "pledge");
assert.equal(restored.records().guilds[1].total, 1);
assert.equal(restored.records().guilds[7].total, 18);
console.log("REALM GUILDS verified contributions, rewards, passive tiers, crest, expiry and cooldown");

// Oracle: the highest world admits exactly 512 distinct founders. A full
// replay with simultaneous movement and links must match a cold restart.
const capacity = 512;
// LR1 could use any seat + n * 128 or seat + n * 256. The LR2 base
// keeps earlier pending orders distinct from newly available seats.
const versionFor = (seat, orders = 0) => 2 ** 46 + seat + capacity * orders;
const app = await empty();
const began = performance.now();
for (let i = 1; i <= capacity; i++) app.update(i, "join");
const elapsed = performance.now() - began;
const roster = app.snapshot();
const initial = app.records();
assert.equal(initial.world, 64);
assert.equal(new Set(initial.sites.map(s => s.x * 4096 + s.y)).size, capacity);
app.update(capacity + 1, "join");
app.update(42, "day");
app.update(3, "go 5000 1");
assert.equal(app.snapshot(), roster);
assert.equal(app.records().sites.length, capacity);
const plans = ["MFSMSJFGMFPJ", "FMVMBJMGFMPJ", "FMMGPJMF?FBJ", "FMFMBJMGFMPJ"];
for (let i = 1; i <= capacity; i++) {
  app.update(i, "guild " + (1 + (i - 1) % 8));
  app.update(i, "crest " + ((i - 1) % 64));
  app.update(i, "pledge");
  // Leave the first pair idle to exercise collapse and recovery.
  app.update(i, i <= 2 ? "NNNNNNNNNNNN" : plans[i % 4]);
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
    replay = await empty();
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
assert.ok(app.snapshot().length <= 160 * 1024);
assert.ok(frame.guilds.every(g => g.total === capacity / 8));
sample.sort((a,b) => a-b);
console.log("REALM LOAD", {
  joinMs: Math.round(elapsed), halls: frame.sites.length, days: frame.day, progress: frame.progress, bytes: app.snapshot().length,
  frame: app.recordsRaw().length, wasmMemory: app.ex.memory.buffer.byteLength,
  msIncludingReplay: Math.round(performance.now() - start), p95ms: sample[Math.floor(.95 * sample.length)],
});

// Oracle: the real SQLite checkpoint must commit commands atomically,
// reject a stale order and consume every elapsed day exactly once.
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
for (let i = 1; i <= capacity; i++) {
  const joined = await send(i, "join", 0).json();
  assert.equal(joined.me, i);
  assert.equal(joined.version, versionFor(i));
}
assert.equal(send(capacity + 1, "join", 0).status, 409);
assert.equal(send(129, "crest 12", 129).status, 409);
assert.equal(send(257, "crest 12", 257).status, 409);
const { nextAt, period } = await read(0);
assert.equal(send(1, "join", 0).status, 200);
assert.equal(writes, capacity);
host = cold();
assert.equal((await read(capacity)).me, capacity);
assert.equal((await read(1)).capacity, capacity);
assert.equal((await read(2, nextAt - 1)).day, 0);
assert.equal((await read(2, nextAt)).day, 1);
assert.equal((await read(2, nextAt)).day, 1);
assert.equal(send(1, "aid 2", versionFor(1), nextAt).status, 200);
assert.equal(send(1, "aid 2", versionFor(1), nextAt).status, 409);
assert.equal(send(1, "aid 2", versionFor(1, 1), nextAt).status, 422);
assert.equal((await read(1, nextAt)).sites[0].aid, 1);
const later = now + period * 500;
assert.equal(send(2, "link 1", versionFor(1), nextAt).status, 409);
assert.equal(send(2, "link 1", versionFor(2), later).status, 409);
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
assert.throws(() => send(2, "link 1", versionFor(2), later), /write failure/);
fail = false;
assert.deepEqual(await read(2, later), current);
const size = db.prepare("SELECT length(data) AS n FROM realm").get().n;
db.prepare("UPDATE realm SET data = replace(data,'LR2|7|500','LR2|7|bad')").run();
host = cold();
const corrupt = db.prepare("SELECT data FROM realm").get().data;
assert.match(corrupt, /LR2\|7\|bad/);
assert.throws(() => host.play("", null, later), /checkpoint/);
assert.equal(db.prepare("SELECT data FROM realm").get().data, corrupt);
console.log("REALM CLOCK verified idempotence, 512 seats, recovery, order conflict, catch-up and failed writes", {size});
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

// Oracle: a pre-guild save with one claimed seat and one accepted order
// still owns that seat, retaining course, clock and version across reload.
// A failed first mutation must leave the original row byte-for-byte intact.
db.exec("DELETE FROM realm");
const legacy = "LR1|7|0|1,0,0,FMFMBJMGFMPJ,FMFMBJMGFMPJ,0,6,3,16,16,4,0,0:1211:1841:7:10:0:0:0:0";
const old = JSON.stringify({ members: [{ id: actor(1), version: 129 }], nextAt, checkpoint: legacy });
db.prepare("INSERT INTO realm VALUES(1, ?)").run(old);
const stored = () => db.prepare("SELECT data FROM realm WHERE slot=1").get().data;
host = cold();
const original = await read(1);
assert.deepEqual([original.me, original.version, original.nextAt], [1, versionFor(1, 1), nextAt]);
const hall = original.sites[0];
assert.deepEqual([hall.x, hall.y, hall.tx, hall.ty, hall.guild, hall.pledges], [1211, 1841, 7, 10, 0, 0]);
assert.equal(send(1, "guild 1", 129).status, 409);
assert.equal(stored(), old);
fail = true;
assert.throws(() => send(1, "guild 1", versionFor(1, 1)), /write failure/);
fail = false;
assert.equal(stored(), old);
assert.deepEqual(await read(1), original);
assert.equal(send(1, "guild 1", versionFor(1, 1)).status, 200);
assert.match(JSON.parse(stored()).checkpoint, /^LR2\|7\|0\|/);
host = cold();
const upgraded = await read(1);
assert.deepEqual([upgraded.me, upgraded.version, upgraded.sites[0].guild], [1, versionFor(1, 2), 1]);
assert.equal((await read(2)).me, 0);
assert.equal((await read(1, nextAt)).day, 1);
assert.equal((await read(1, nextAt)).version, versionFor(1, 2));
console.log("REALM MIGRATION verified LR1 ownership, course, atomic LR2 upgrade and clock");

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
  assert.equal(joined.capacity, capacity);
  reference.update(i, "join");
  if (i % 64 === 0) {
    host = frontier();
    assert.deepEqual((await read(i)).sites, reference.records().sites);
    console.log("FRONTIER JOIN", {halls: i, last64p95ms: p95(latency.splice(0))});
  }
}
const populated = await read(0);
assert.equal(new Set(populated.sites.map(s => [s.x, s.y].join(","))).size, 256);
// Keep this replay at 256 halls for comparison with the pre-guild workload.
// A full 512-hall world and its join limit are exercised above.
assert.equal(send(1, "link 2", versionFor(1)).status, 200);
reference.update(1, "link 2");
assert.equal((await read(1)).version, versionFor(1, 1));
assert.equal(send(129, "link 130", versionFor(1, 1)).status, 409);
assert.equal(send(256, "link 255", versionFor(256)).status, 200);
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
assert.throws(() => send(256, "link 0", versionFor(256, 1)), /write failure/);
fail = false;
assert.equal(host.play(actor(256), null, now, tag).status, 304);
const replaySeed = stored();
const rewind = () => db.prepare("UPDATE realm SET data = ?").run(replaySeed);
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
const row = stored();
assert.equal(JSON.parse(row).checkpoint, reference.snapshot());
assert.ok(reference.snapshot().length <= 160 * 1024);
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
const recovered = JSON.parse(stored());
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
const emptySnapshot = (await WebWasmApp.instantiate(bytes, 1)).snapshot();
assert.equal(edge.snapshot(), emptySnapshot);

// Frontier LR1 used 256-seat strides. Preserve a UUID revision and all
// owners on a cold read, then migrate their order counts in one commit.
const frontierLegacy = JSON.stringify({
  members: Array.from({ length: 256 }, (_, i) => ({ id: actor(i + 1), version: i + 1 + 256 })),
  nextAt, checkpoint: large, revision: crypto.randomUUID(),
});
const replaceRow = data => db.prepare("UPDATE realm SET data = ?").run(data);
replaceRow(frontierLegacy);
const oldFrontier = () => new Realm(sql, module, 20);
host = oldFrontier();
assert.equal((await read(1)).version, versionFor(1, 1));
assert.equal((await read(256)).version, versionFor(256, 1));
assert.equal(send(1, "crest 42", 257).status, 409);
assert.equal(stored(), frontierLegacy);
assert.equal(send(256, "crest 42", versionFor(256, 1)).status, 200);
assert.match(JSON.parse(stored()).checkpoint, /^LR2\|20\|/);
host = oldFrontier();
const migrated = await read(256);
assert.equal(migrated.version, versionFor(256, 2));
assert.equal(migrated.sites[255].crest, 42);
assert.equal((await send(257, "join", 0).json()).version, versionFor(257));
assert.equal(send(257, "crest 42", 257).status, 409);

// Challenge the LR2 checkpoint with long counters in all 512 halls, well
// above the LR1 limit, and reject a ledger inconsistent with its pledges.
const late = ["LR2", 20, high, Array(8).fill(high * capacity / 8).join(","),
  ...Array.from({ length: capacity }, (_, i) => {
    const hall = [i + 1, 0, 0, plans[0], plans[0], 23, 23, 23, 20, 48, 48, high, 3].join(",");
    return [hall, 4095, 4095, 4095, 4095, i === 511 ? 511 : 512, high, high, high,
      i % 8 + 1, 63, 4, high + 12, high + 12, high, high].join(":");
  }),
].join("|");
assert.ok(late.length > 65536 && late.length <= 160 * 1024);
edge.restore(late);
assert.equal(edge.snapshot(), late);
edge.restore(late.replace(String(high * capacity / 8), "0"));
assert.equal(edge.snapshot(), emptySnapshot);
const wrong = JSON.parse(row);
wrong.members[128].version = versionFor(1, 1);
replaceRow(JSON.stringify(wrong));
assert.throws(() => frontier().play("", null, future17), /envelope/);
assert.equal(stored(), JSON.stringify(wrong));
console.log("FRONTIER LIMIT verified migration, late-game bytes and rejected wrong seat stride", large.length, late.length);
db.close();
