// Run on Fleet with Node 24 after building apps/loomdeep/realm/realm.wasm.
// Oracle: a busy realm cannot change the checkpoint, clock, seat or
// conditional view of its neighbors. No network, real IDs or live bindings.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { Realm } from "../../id-explorer/src/realms.mjs";

if (process.argv.length !== 2) throw new Error("usage: node benches/loomdeep-neighbors.mjs");
const wasm = new WebAssembly.Module(readFileSync(new URL("../apps/loomdeep/realm/realm.wasm", import.meta.url)));
const actor = i => "u-" + i.toString(16).padStart(64, "0");
const now = 1_800_000_000_000;
const absence = 35 * 86_400_000;

function open(world) {
  let writes = 0;
  const db = new DatabaseSync(":memory:");
  const sql = { exec(query, ...args) {
    const rows = db.prepare(query).all(...args);
    if (query.startsWith("INSERT")) writes++;
    return { toArray: () => rows };
  }};
  const cold = () => new Realm(sql, wasm, world);
  let host = cold();
  return {
    world,
    writes: () => writes,
    raw: () => db.prepare("SELECT data FROM realm").get().data,
    restart() { host = cold(); },
    close() { db.close(); },
    play(...args) { return host.play(...args); },
  };
}

const rooms = [17,18,19,20].map(open);
const [active, ...quiet] = rooms;
const owner = actor(256);
const idle = [];
const deliveries = [];
let rounds = 0;
function revalidate() {
  for (const room of quiet) {
    const start = performance.now();
    const response = room.play(owner, null, now, room.tag);
    idle.push(performance.now() - start);
    assert.equal(response.status, 304);
    assert.equal(response.body, null);
  }
}

try {
  // Realm 17 spent 35 days asleep. The others have just reached 256.
  // All use the same synthetic owners and share the compiled module.
  for (const room of rooms) {
    const t = room === active ? now - absence : now;
    for (let i = 1; i <= 256; i++) {
      const joined = room.play(actor(i), {command:"join",version:0}, t);
      assert.equal(joined.status, 200);
      const state = await joined.json();
      assert.equal(state.world, room.world);
      assert.equal(state.me, i);
      assert.equal(state.version, i);
      room.tag = joined.headers.get("etag");
    }
    assert.equal(room.writes(), 256);
    room.original = room.raw();
  }
  assert.equal(new Set(rooms.map(room => room.tag)).size, 4);
  assert.equal(quiet[0].play(owner, null, now, active.tag).status, 200);
  assert.equal(quiet[0].play(actor(255), null, now, quiet[0].tag).status, 200);

  // An early order must not sneak through, although this request can
  // advance the shared clock. A client can retry after recovery.
  const early = {command:"go 1 1", version:256};
  assert.equal(active.play(owner, early, now).status, 409);
  let frame;
  let token;
  let bodies = 0;
  let day = 64;
  do {
    rounds++;
    if (rounds % 16 === 0) for (const room of rooms) room.restart();
    const response = active.play(owner, null, now, token, !!token);
    revalidate();
    const text = await response.text();
    bodies += Buffer.byteLength(text);
    const next = JSON.parse(text);
    day = Math.min(day + 64, 10080);
    assert.equal(next.behind, 10080 - day);
    if (response.status === 202) {
      assert.ok(next.nextTag && next.behind > 0);
      if (rounds !== 10) token = next.nextTag;
    } else {
      assert.equal(response.status, 200);
      assert.equal(next.day, day);
      assert.equal(next.me, 256);
      assert.equal(next.version, 256);
      assert.equal(next.world, 17);
      token = response.headers.get("etag");
      frame = next;
    }
    if (rounds === 11) assert.equal(response.status, 200, "lost progress reply needs a new map");
    assert.ok(rounds <= 157);
  } while (day < 10080);
  assert.equal(frame.day, 10080);
  assert.equal(frame.nextAt, now + frame.period);
  assert.equal(active.writes(), 256 + 158);

  // Four passes over all owners. Drop each acknowledgement, retry the
  // old version, then verify exactly one committed change after restart.
  for (let round = 0; round < 4; round++) {
    for (let id = 1; id <= 256; id++) {
      const seat = actor(id);
      const order = { command:"go " + (id + round) + " " + (100 + round), version:id + round * 256 };
      const before = performance.now();
      const response = active.play(seat, order, now);
      deliveries.push(performance.now() - before);
      assert.equal(response.status, 200);
      if (id % 64 === 0) active.restart();
      assert.equal(active.play(seat, order, now).status, 409);
      revalidate();
    }
  }
  active.restart();
  const end = await active.play(owner, null, now).json();
  assert.equal(end.version, 1280);
  assert.equal(end.day, 10080);
  assert.equal(active.writes(), 256 + 158 + 1024);
  for (const site of end.sites) {
    assert.equal(site.tx, site.id + 3);
    assert.equal(site.ty, 103);
  }
  for (const room of quiet) {
    assert.equal(room.writes(), 256);
    assert.equal(room.raw(), room.original);
  }
  const distribution = samples => {
    samples.sort((a,b) => a-b);
    return { count:samples.length, p95ms:samples[Math.ceil(.95*samples.length)-1], maxMs:samples.at(-1) };
  };
  console.log("ROOM ISOLATION", JSON.stringify({
    rooms: rooms.length, owners:256, halls:1024, days:day, recoveryReads:rounds, recoveryBytes:bodies,
    accepted:distribution(deliveries), refusedRetries:deliveries.length, quietReads:distribution(idle),
    quietWritesAfterSetup:0,
  }));
} finally {
  for (const room of rooms) room.close();
}
